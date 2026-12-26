use anyhow::Result;
use btleplug::api::bleuuid::uuid_from_u16;

use crate::ble::{self, Session};
use crate::cli::InfoArgs;
use crate::protocol::INFO_FIELDS;
use crate::report::{self, DeviceRef, InfoField, InfoReport};

pub async fn run(args: InfoArgs, verbose: bool) -> Result<()> {
    let session = Session::open(&args.device, verbose).await?;
    let fields = ble::interruptible(read_fields(&session)).await;
    session.close().await;
    let report = InfoReport {
        device: DeviceRef::new(session.device()),
        fields: fields?,
    };
    let mut out = std::io::stdout().lock();
    if args.json {
        report::write_json(&mut out, &report)?;
    } else {
        report::write_info(&mut out, &report)?;
    }
    Ok(())
}

async fn read_fields(session: &Session) -> Result<Vec<InfoField>> {
    let services = session.services();
    let mut fields = Vec::new();
    for (service, characteristic) in INFO_FIELDS {
        let service = uuid_from_u16(service);
        let uuid = uuid_from_u16(characteristic);
        let found = services
            .iter()
            .filter(|s| s.uuid == service)
            .flat_map(|s| &s.characteristics)
            .find(|c| c.uuid == uuid);
        let read = match found {
            Some(found) => Some(session.read(found).await),
            None => None,
        };
        fields.push(InfoField::new(uuid, read));
    }
    Ok(fields)
}
