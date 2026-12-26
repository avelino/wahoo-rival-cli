//! All Bluetooth I/O. `Session::send_config` is the only write.

use std::collections::BTreeSet;
use std::fmt;
use std::future::{Future, pending};
use std::pin::Pin;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use btleplug::api::Manager as _;
use btleplug::api::Peripheral as _;
use btleplug::api::{
    Central, CentralState, Characteristic, ScanFilter, Service, ValueNotification, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::Stream;
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

use crate::cli::DeviceArgs;
use crate::protocol::{self, DeviceInfo, Selector};

const STATE_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(30);
const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// Opcode and handle, in front of the value in every ATT write.
const ATT_HEADER: usize = 3;

const PERMISSION_HINT: &str = "On macOS, allow your terminal app in System Settings, \
    Privacy and Security, Bluetooth. On Linux, check that BlueZ is running";
const PHONE_HINT: &str = "the watch may need to be disconnected from the phone";

/// Ctrl-C outside of `monitor`.
#[derive(Debug)]
pub struct Interrupted;

impl fmt::Display for Interrupted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("interrupted")
    }
}

impl std::error::Error for Interrupted {}

/// Runs `operation` until it finishes or the user presses Ctrl-C.
pub async fn interruptible<T>(operation: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::select! {
        result = operation => result,
        signal = tokio::signal::ctrl_c() => {
            signal.context("could not listen for Ctrl-C")?;
            Err(Interrupted.into())
        }
    }
}

fn adapter_error(err: btleplug::Error) -> anyhow::Error {
    anyhow!("Bluetooth is not available: {err}. {PERMISSION_HINT}")
}

pub async fn adapter() -> Result<Adapter> {
    let manager = Manager::new().await.map_err(adapter_error)?;
    let adapters = manager.adapters().await.map_err(adapter_error)?;
    let Some(adapter) = adapters.into_iter().next() else {
        bail!("no Bluetooth adapter found. {PERMISSION_HINT}");
    };
    interruptible(wait_until_powered_on(&adapter)).await?;
    Ok(adapter)
}

/// macOS reports `Unknown` while the permission prompt is still open.
async fn wait_until_powered_on(adapter: &Adapter) -> Result<()> {
    let deadline = Instant::now() + STATE_TIMEOUT;
    let mut announced = false;
    loop {
        match adapter.adapter_state().await.map_err(adapter_error)? {
            CentralState::PoweredOn => return Ok(()),
            CentralState::PoweredOff => bail!("Bluetooth is powered off, turn it on and retry"),
            CentralState::Unknown if Instant::now() >= deadline => {
                bail!("Bluetooth did not become ready. {PERMISSION_HINT}")
            }
            CentralState::Unknown => {
                if !announced {
                    eprintln!("waiting for Bluetooth, answer the permission prompt if shown...");
                    announced = true;
                }
                sleep(Duration::from_millis(250)).await;
            }
        }
    }
}

pub struct Found {
    pub info: DeviceInfo,
    peripheral: Peripheral,
}

/// Scans for `duration`, or less when the peripheral `stop_id` shows up.
pub async fn scan(
    adapter: &Adapter,
    duration: Duration,
    stop_id: Option<&str>,
) -> Result<Vec<Found>> {
    adapter
        .start_scan(ScanFilter::default())
        .await
        .map_err(adapter_error)?;
    let found = match interruptible(wait_for(adapter, duration, stop_id)).await {
        Ok(()) => collect(adapter).await,
        Err(err) => Err(err),
    };
    if let Err(err) = adapter.stop_scan().await {
        eprintln!("warning: could not stop the scan: {err}");
    }
    found
}

async fn wait_for(adapter: &Adapter, duration: Duration, stop_id: Option<&str>) -> Result<()> {
    let search = async {
        let Some(id) = stop_id else {
            return pending::<Result<()>>().await;
        };
        loop {
            sleep(Duration::from_millis(500)).await;
            let peripherals = adapter.peripherals().await?;
            if peripherals
                .iter()
                .any(|p| p.id().to_string().eq_ignore_ascii_case(id))
            {
                return Ok(());
            }
        }
    };
    tokio::select! {
        result = search => result,
        () = sleep(duration) => Ok(()),
    }
}

async fn collect(adapter: &Adapter) -> Result<Vec<Found>> {
    let peripherals = adapter
        .peripherals()
        .await
        .context("could not list peripherals")?;
    let mut found = Vec::new();
    for peripheral in peripherals {
        let id = peripheral.id().to_string();
        let properties = match peripheral.properties().await {
            Ok(properties) => properties.unwrap_or_default(),
            Err(err) => {
                eprintln!("warning: no properties for {id}: {err}");
                continue;
            }
        };
        let info = DeviceInfo {
            id,
            name: properties.local_name,
            advertisement_name: properties.advertisement_name,
            rssi: properties.rssi,
            services: properties.services,
        };
        found.push(Found { info, peripheral });
    }
    Ok(found)
}

/// Finds the single device matching the arguments.
async fn find(args: &DeviceArgs, verbose: bool) -> Result<Found> {
    let adapter = adapter().await?;
    eprintln!("scanning for up to {}s...", args.timeout);
    let duration = Duration::from_secs(args.timeout);
    let found = scan(&adapter, duration, args.id.as_deref()).await?;
    if verbose {
        eprintln!("{} peripherals seen", found.len());
    }
    let infos: Vec<DeviceInfo> = found.iter().map(|f| f.info.clone()).collect();
    let selector = Selector::new(args.id.as_deref(), args.name.as_deref());
    let id = protocol::select_device(&infos, &selector)?.id.clone();
    let candidates = infos.iter().filter(|d| protocol::tier(d).is_some()).count();
    if selector == Selector::Best && candidates > 1 {
        eprintln!("note: {candidates} candidates seen, picked the closest match");
    }
    found
        .into_iter()
        .find(|f| f.info.id == id)
        .context("the selected device disappeared")
}

/// A connected device. The peripheral stays private so every write goes through
/// `send_config`.
pub struct Session {
    info: DeviceInfo,
    peripheral: Peripheral,
}

impl Session {
    /// Scans, connects and discovers services. Callers must call `close`.
    pub async fn open(args: &DeviceArgs, verbose: bool) -> Result<Self> {
        let Found { info, peripheral } = find(args, verbose).await?;
        let name = protocol::escape_control(info.display_name().unwrap_or("(no name)"));
        eprintln!("connecting to {name} ({})...", info.id);
        let session = Self { info, peripheral };
        if let Err(err) = interruptible(session.connect()).await {
            session.close().await;
            return Err(err);
        }
        Ok(session)
    }

    async fn connect(&self) -> Result<()> {
        self.peripheral
            .connect_with_timeout(CONNECT_TIMEOUT)
            .await
            .with_context(|| format!("could not connect, {PHONE_HINT}"))?;
        self.peripheral
            .discover_services_with_timeout(DISCOVERY_TIMEOUT)
            .await
            .with_context(|| format!("service discovery failed, {PHONE_HINT}"))
    }

    pub async fn close(&self) {
        match timeout(IO_TIMEOUT, self.peripheral.disconnect()).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => eprintln!("warning: disconnect failed: {err}"),
            Err(_) => eprintln!("warning: disconnect timed out"),
        }
    }

    pub fn device(&self) -> &DeviceInfo {
        &self.info
    }

    pub fn services(&self) -> BTreeSet<Service> {
        self.peripheral.services()
    }

    pub async fn is_connected(&self) -> bool {
        self.peripheral.is_connected().await.unwrap_or(false)
    }

    /// The error is a string because it ends up inside reports.
    pub async fn read(&self, characteristic: &Characteristic) -> Result<Vec<u8>, String> {
        match timeout(IO_TIMEOUT, self.peripheral.read(characteristic)).await {
            Ok(result) => result.map_err(|err| err.to_string()),
            Err(_) => Err("read timed out".to_string()),
        }
    }

    pub async fn subscribe(&self, characteristic: &Characteristic) -> Result<()> {
        timeout(IO_TIMEOUT, self.peripheral.subscribe(characteristic))
            .await
            .context("subscribe timed out")??;
        Ok(())
    }

    /// Largest value that fits in one write without response.
    pub fn max_write(&self) -> usize {
        usize::from(self.peripheral.mtu()).saturating_sub(ATT_HEADER)
    }

    /// Writes frames to the configuration channel, in order.
    pub async fn send_config(&self, frames: &[Vec<u8>]) -> Result<()> {
        let channel = self.config_channel()?;
        for frame in frames {
            let write = self
                .peripheral
                .write(&channel, frame, WriteType::WithoutResponse);
            timeout(IO_TIMEOUT, write)
                .await
                .context("write timed out")?
                .context("write failed")?;
        }
        Ok(())
    }

    pub fn config_channel(&self) -> Result<Characteristic> {
        self.rival_channel(protocol::CONFIG_CHANNEL)
    }

    pub fn rival_channel(&self, uuid: Uuid) -> Result<Characteristic> {
        self.peripheral
            .characteristics()
            .into_iter()
            .find(|c| c.service_uuid == protocol::RIVAL_SERVICE && c.uuid == uuid)
            .with_context(|| {
                let name = protocol::short_name(uuid);
                format!("this device has no RIVAL channel {name}")
            })
    }

    pub async fn unsubscribe(&self, characteristic: &Characteristic) -> Result<()> {
        timeout(IO_TIMEOUT, self.peripheral.unsubscribe(characteristic))
            .await
            .context("unsubscribe timed out")??;
        Ok(())
    }

    pub async fn notifications(
        &self,
    ) -> Result<Pin<Box<dyn Stream<Item = ValueNotification> + Send>>> {
        self.peripheral
            .notifications()
            .await
            .context("could not open the notification stream")
    }
}
