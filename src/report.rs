//! Output structures and their text and JSON rendering.

use std::cmp::Reverse;
use std::io::{self, Write};

use btleplug::api::Service;
use serde::Serialize;
use uuid::Uuid;

use crate::protocol::{self, Class, DeviceInfo};

/// Bump when the `inspect` JSON changes shape. See docs/protocol.md.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Serialize)]
pub struct ScanDevice {
    pub name: Option<String>,
    pub id: String,
    pub rssi: Option<i16>,
    pub services: Vec<Uuid>,
    pub candidate: bool,
}

/// Filters and sorts scan results: candidates first, by tier, then strongest signal.
pub fn scan_devices(devices: &[DeviceInfo], all: bool) -> Vec<ScanDevice> {
    let mut sorted: Vec<&DeviceInfo> = devices.iter().collect();
    sorted.sort_by_key(|device| {
        let tier = protocol::tier(device);
        // `None` orders before `Some`, so non-candidates need their own key.
        (tier.is_none(), tier, Reverse(device.rssi))
    });
    sorted
        .into_iter()
        .map(|device| ScanDevice {
            name: device.display_name().map(str::to_string),
            id: device.id.clone(),
            rssi: device.rssi,
            services: device.services.clone(),
            candidate: protocol::tier(device).is_some(),
        })
        .filter(|device| all || device.candidate)
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceRef {
    pub name: Option<String>,
    pub id: String,
}

impl DeviceRef {
    pub fn new(device: &DeviceInfo) -> Self {
        Self {
            name: device.display_name().map(str::to_string),
            id: device.id.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldStatus {
    Present,
    NotPresent,
    Error,
}

#[derive(Debug, Serialize)]
pub struct InfoField {
    pub uuid: Uuid,
    pub name: Option<&'static str>,
    pub status: FieldStatus,
    pub hex: Option<String>,
    pub value: Option<String>,
    pub error: Option<String>,
}

impl InfoField {
    /// `read` is `None` when the characteristic does not exist.
    pub fn new(uuid: Uuid, read: Option<Result<Vec<u8>, String>>) -> Self {
        let mut field = Self {
            uuid,
            name: protocol::classify(uuid).name,
            status: FieldStatus::NotPresent,
            hex: None,
            value: None,
            error: None,
        };
        match read {
            Some(Ok(bytes)) => {
                field.status = FieldStatus::Present;
                field.value = protocol::decode_info(uuid, &bytes);
                field.hex = Some(hex::encode(bytes));
            }
            Some(Err(error)) => {
                field.status = FieldStatus::Error;
                field.error = Some(error);
            }
            None => {}
        }
        field
    }
}

#[derive(Debug, Serialize)]
pub struct InfoReport {
    pub device: DeviceRef,
    pub fields: Vec<InfoField>,
}

#[derive(Debug, Serialize)]
pub struct InspectReport {
    pub schema_version: u32,
    pub timestamp: String,
    pub device: DeviceRef,
    pub read_performed: bool,
    pub services: Vec<ServiceReport>,
}

#[derive(Debug, Serialize)]
pub struct ServiceReport {
    pub uuid: Uuid,
    pub name: Option<&'static str>,
    pub kind: Class,
    pub primary: bool,
    pub characteristics: Vec<CharacteristicReport>,
}

#[derive(Debug, Serialize)]
pub struct CharacteristicReport {
    pub uuid: Uuid,
    pub name: Option<&'static str>,
    pub kind: Class,
    pub properties: Vec<&'static str>,
    pub descriptors: Vec<DescriptorReport>,
    pub value: Option<ValueReport>,
    pub read_error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DescriptorReport {
    pub uuid: Uuid,
    pub name: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct ValueReport {
    pub hex: String,
    pub utf8: Option<String>,
    /// Text output only, so the JSON schema does not change.
    #[serde(skip)]
    pub decoded: Option<String>,
}

impl ServiceReport {
    /// Characteristics keep the iteration order of `service.characteristics`.
    pub fn new(service: &Service) -> Self {
        let class = protocol::classify(service.uuid);
        let characteristics = service
            .characteristics
            .iter()
            .map(|characteristic| {
                let class = protocol::classify(characteristic.uuid);
                CharacteristicReport {
                    uuid: characteristic.uuid,
                    name: class.name,
                    kind: class.class,
                    properties: protocol::property_names(characteristic.properties),
                    descriptors: characteristic
                        .descriptors
                        .iter()
                        .map(|descriptor| DescriptorReport {
                            uuid: descriptor.uuid,
                            name: protocol::classify(descriptor.uuid).name,
                        })
                        .collect(),
                    value: None,
                    read_error: None,
                }
            })
            .collect();
        Self {
            uuid: service.uuid,
            name: class.name,
            kind: class.class,
            primary: service.primary,
            characteristics,
        }
    }
}

impl CharacteristicReport {
    pub fn set_read(&mut self, read: Result<Vec<u8>, String>) {
        match read {
            Ok(bytes) => {
                self.value = Some(ValueReport {
                    utf8: protocol::decode_text(&bytes),
                    decoded: protocol::decode_value(self.uuid, &bytes),
                    hex: hex::encode(bytes),
                });
            }
            Err(error) => self.read_error = Some(error),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct MonitorFrame {
    pub timestamp: String,
    pub elapsed_s: f64,
    pub service_uuid: Uuid,
    pub characteristic_uuid: Uuid,
    pub name: Option<&'static str>,
    pub length: usize,
    pub hex: String,
}

pub fn write_json(out: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut *out, value)?;
    writeln!(out)
}

/// One compact object per line, flushed so pipes see frames as they arrive.
pub fn write_json_line(out: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, value)?;
    writeln!(out)?;
    out.flush()
}

fn label(name: Option<&str>) -> String {
    name.map_or_else(|| "(no name)".to_string(), protocol::escape_control)
}

fn describe(uuid: Uuid) -> String {
    let class = protocol::classify(uuid);
    let mut text = uuid.to_string();
    if let Some(name) = class.name {
        text.push_str("  ");
        text.push_str(name);
    }
    if class.class == Class::WahooVendor {
        text.push_str("  [wahoo vendor]");
    }
    text
}

pub fn write_scan(out: &mut impl Write, devices: &[ScanDevice]) -> io::Result<()> {
    for device in devices {
        let rssi = device
            .rssi
            .map_or_else(|| "?".to_string(), |rssi| rssi.to_string());
        let candidate = if device.candidate { "yes" } else { "no" };
        writeln!(
            out,
            "{}  id={}  rssi={rssi}  candidate={candidate}",
            label(device.name.as_deref()),
            device.id
        )?;
        for uuid in &device.services {
            writeln!(out, "    service {}", describe(*uuid))?;
        }
    }
    Ok(())
}

fn write_device(out: &mut impl Write, device: &DeviceRef) -> io::Result<()> {
    let name = label(device.name.as_deref());
    writeln!(out, "device: {name}  id={}", device.id)
}

pub fn write_info(out: &mut impl Write, report: &InfoReport) -> io::Result<()> {
    write_device(out, &report.device)?;
    for field in &report.fields {
        let name = field.name.unwrap_or("unknown");
        let hex = field.hex.as_deref().unwrap_or_default();
        match (field.status, &field.value) {
            (FieldStatus::Present, Some(value)) => {
                writeln!(out, "{name}: {value}  (hex {hex})")?;
            }
            (FieldStatus::Present, None) => writeln!(out, "{name}: hex {hex}")?,
            (FieldStatus::NotPresent, _) => writeln!(out, "{name}: not present")?,
            (FieldStatus::Error, _) => {
                let error = field.error.as_deref().unwrap_or_default();
                writeln!(out, "{name}: read failed: {error}")?;
            }
        }
    }
    Ok(())
}

pub fn write_inspect(out: &mut impl Write, report: &InspectReport) -> io::Result<()> {
    write_device(out, &report.device)?;
    for service in &report.services {
        writeln!(out, "service {}", describe(service.uuid))?;
        for characteristic in &service.characteristics {
            write_characteristic(out, characteristic)?;
        }
    }
    Ok(())
}

fn write_characteristic(out: &mut impl Write, entry: &CharacteristicReport) -> io::Result<()> {
    let properties = entry.properties.join(", ");
    writeln!(out, "  char {}  [{properties}]", describe(entry.uuid))?;
    for descriptor in &entry.descriptors {
        writeln!(out, "    descriptor {}", describe(descriptor.uuid))?;
    }
    if let Some(value) = &entry.value {
        writeln!(out, "    value hex  {}", value.hex)?;
        if let Some(text) = &value.utf8 {
            writeln!(out, "    value utf8 {}", protocol::escape_control(text))?;
        }
        if let Some(decoded) = &value.decoded {
            writeln!(out, "    value decoded {decoded}")?;
        }
    }
    if let Some(error) = &entry.read_error {
        writeln!(out, "    read failed: {error}")?;
    }
    Ok(())
}

pub fn write_frame(out: &mut impl Write, frame: &MonitorFrame) -> io::Result<()> {
    writeln!(
        out,
        "{} +{:.3}s  {}  len={}  {}",
        frame.timestamp,
        frame.elapsed_s,
        describe(frame.characteristic_uuid),
        frame.length,
        frame.hex
    )?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use btleplug::api::{CharPropFlags, Characteristic, Descriptor, bleuuid::uuid_from_u16};
    use serde_json::json;

    use super::*;

    fn device(id: &str, name: &str, rssi: Option<i16>) -> DeviceInfo {
        DeviceInfo {
            id: id.to_string(),
            name: Some(name.to_string()),
            rssi,
            ..DeviceInfo::default()
        }
    }

    fn sample_service() -> Service {
        let service_uuid = uuid_from_u16(0x180f);
        let uuid = uuid_from_u16(0x2a19);
        let descriptor = Descriptor {
            uuid: uuid_from_u16(0x2902),
            service_uuid,
            characteristic_uuid: uuid,
        };
        let characteristic = Characteristic {
            uuid,
            service_uuid,
            properties: CharPropFlags::READ | CharPropFlags::NOTIFY,
            descriptors: BTreeSet::from([descriptor]),
        };
        Service {
            uuid: service_uuid,
            primary: true,
            characteristics: BTreeSet::from([characteristic]),
        }
    }

    #[test]
    fn scan_filters_and_sorts() {
        let devices = [
            device("far", "RIVAL", Some(-90)),
            device("loud", "Phone", Some(-10)),
            device("unknown", "RIVAL", None),
            device("near", "RIVAL", Some(-40)),
        ];
        let ids = |all| -> Vec<String> {
            scan_devices(&devices, all)
                .into_iter()
                .map(|d| d.id)
                .collect()
        };
        assert_eq!(ids(false), ["near", "far", "unknown"]);
        assert_eq!(ids(true), ["near", "far", "unknown", "loud"]);
    }

    #[test]
    fn scan_ranks_the_rival_above_stronger_wahoo_devices() {
        let mut vendor = device("vendor", "Sensor", Some(-10));
        vendor.services = vec![
            protocol::parse_uuid("a026ee01-0a7d-4ab3-97fa-f1500f9feb8b").expect("valid test UUID"),
        ];
        let mut ee06 = device("ee06", "Sensor", Some(-80));
        ee06.services = vec![protocol::RIVAL_SERVICE];
        let devices = [
            vendor,
            device("brand", "WAHOO", Some(-20)),
            ee06,
            device("watch", "ELEMNT RIVAL", Some(-90)),
        ];
        let ids: Vec<String> = scan_devices(&devices, false)
            .into_iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(ids, ["watch", "ee06", "brand", "vendor"]);
    }

    #[test]
    fn inspect_text_decodes_values_and_json_does_not() {
        for (short, byte, line) in [
            (0x2a19, 0x40, "value decoded 64%"),
            (0x2a38, 0x02, "value decoded Wrist"),
        ] {
            let mut service = ServiceReport::new(&sample_service());
            let entry = &mut service.characteristics[0];
            entry.uuid = uuid_from_u16(short);
            entry.set_read(Ok(vec![byte]));
            let mut out = Vec::new();
            assert!(write_characteristic(&mut out, entry).is_ok());
            assert!(String::from_utf8_lossy(&out).contains(line), "{line}");

            let value = serde_json::to_value(&entry.value).expect("serializable");
            let keys: Vec<&String> = value.as_object().expect("object").keys().collect();
            assert_eq!(keys, ["hex", "utf8"]);
        }
    }

    #[test]
    fn inspect_json_shape_is_stable() {
        let mut service = ServiceReport::new(&sample_service());
        service.characteristics[0].set_read(Ok(vec![0x41]));
        let report = InspectReport {
            schema_version: SCHEMA_VERSION,
            timestamp: "2026-01-31T10:00:00.000-03:00".to_string(),
            device: DeviceRef {
                name: None,
                id: "id-1".to_string(),
            },
            read_performed: true,
            services: vec![service],
        };
        let expected = json!({
            "schema_version": 1,
            "timestamp": "2026-01-31T10:00:00.000-03:00",
            "device": {"name": null, "id": "id-1"},
            "read_performed": true,
            "services": [{
                "uuid": "0000180f-0000-1000-8000-00805f9b34fb",
                "name": "Battery Service",
                "kind": "standard",
                "primary": true,
                "characteristics": [{
                    "uuid": "00002a19-0000-1000-8000-00805f9b34fb",
                    "name": "Battery Level",
                    "kind": "standard",
                    "properties": ["READ", "NOTIFY"],
                    "descriptors": [{
                        "uuid": "00002902-0000-1000-8000-00805f9b34fb",
                        "name": "Client Characteristic Configuration"
                    }],
                    "value": {"hex": "41", "utf8": "A"},
                    "read_error": null
                }]
            }]
        });
        assert_eq!(serde_json::to_value(&report).ok(), Some(expected));
    }

    #[test]
    fn binary_values_have_no_utf8() {
        let mut service = ServiceReport::new(&sample_service());
        service.characteristics[0].set_read(Ok(vec![0x00, 0xff]));
        let value = service.characteristics[0].value.as_ref();
        assert!(value.is_some_and(|v| v.hex == "00ff" && v.utf8.is_none()));
    }

    #[test]
    fn info_field_states() {
        let uuid = uuid_from_u16(0x2a19);
        assert_eq!(InfoField::new(uuid, None).status, FieldStatus::NotPresent);
        let failed = InfoField::new(uuid, Some(Err("boom".to_string())));
        assert_eq!(failed.status, FieldStatus::Error);
        let ok = InfoField::new(uuid, Some(Ok(vec![50])));
        assert_eq!(ok.value.as_deref(), Some("50%"));
        assert_eq!(ok.hex.as_deref(), Some("32"));
    }

    #[test]
    fn monitor_frame_is_one_json_line() {
        let frame = MonitorFrame {
            timestamp: "t".to_string(),
            elapsed_s: 1.5,
            service_uuid: uuid_from_u16(0x180d),
            characteristic_uuid: uuid_from_u16(0x2a37),
            name: Some("Heart Rate Measurement"),
            length: 2,
            hex: "0048".to_string(),
        };
        let mut out = Vec::new();
        assert!(write_json_line(&mut out, &frame).is_ok());
        let line = String::from_utf8_lossy(&out);
        assert_eq!(line.matches('\n').count(), 1);
        let expected = json!({
            "timestamp": "t",
            "elapsed_s": 1.5,
            "service_uuid": "0000180d-0000-1000-8000-00805f9b34fb",
            "characteristic_uuid": "00002a37-0000-1000-8000-00805f9b34fb",
            "name": "Heart Rate Measurement",
            "length": 2,
            "hex": "0048"
        });
        assert_eq!(serde_json::from_str(&line).ok(), Some(expected));
    }

    #[test]
    fn text_output_escapes_device_names() {
        let devices = scan_devices(&[device("a", "RIVAL\x1b[2J", None)], false);
        let mut out = Vec::new();
        assert!(write_scan(&mut out, &devices).is_ok());
        assert!(!out.contains(&0x1b));
    }
}
