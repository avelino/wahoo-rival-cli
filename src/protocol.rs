//! Pure protocol knowledge: UUID table, matching rules and value decoding.

use std::fmt;

use btleplug::api::{CharPropFlags, bleuuid::uuid_from_u16};
use serde::Serialize;
use uuid::Uuid;

/// Lower 96 bits shared by every Wahoo vendor UUID.
const WAHOO_SUFFIX: u128 = 0x0a7d_4ab3_97fa_f150_0f9f_eb8b;
/// Lower 96 bits of the Bluetooth base UUID.
const SIG_SUFFIX: u128 = 0x0000_1000_8000_0080_5f9b_34fb;
const SUFFIX_MASK: u128 = (1 << 96) - 1;

pub const WAHOO_UNKNOWN: &str = "Wahoo vendor (unknown)";

pub const DEVICE_INFORMATION: u16 = 0x180a;
pub const BATTERY_SERVICE: u16 = 0x180f;
const SYSTEM_ID: u16 = 0x2a23;
const PNP_ID: u16 = 0x2a50;
const BATTERY_LEVEL: u16 = 0x2a19;
const BODY_SENSOR_LOCATION: u16 = 0x2a38;

/// Vendor service of the ELEMNT RIVAL. The KICKR SNAP exposes it too.
pub const RIVAL_SERVICE: Uuid = wahoo(0xa026_ee06);
/// Channel that reads and writes the settings of the watch.
pub const CONFIG_CHANNEL: Uuid = wahoo(0xa026_e019);
/// NOTIFY channels of `RIVAL_SERVICE`. See docs/protocol.md for their roles.
pub const RIVAL_CHANNELS: [Uuid; 5] = [
    CONFIG_CHANNEL,
    wahoo(0xa026_e01c),
    wahoo(0xa026_e022),
    wahoo(0xa026_e023),
    wahoo(0xa026_e036),
];

/// `(service, characteristic)` pairs read by `info`.
pub const INFO_FIELDS: [(u16, u16); 9] = [
    (DEVICE_INFORMATION, 0x2a29),
    (DEVICE_INFORMATION, 0x2a24),
    (DEVICE_INFORMATION, 0x2a25),
    (DEVICE_INFORMATION, 0x2a26),
    (DEVICE_INFORMATION, 0x2a27),
    (DEVICE_INFORMATION, 0x2a28),
    (DEVICE_INFORMATION, SYSTEM_ID),
    (DEVICE_INFORMATION, PNP_ID),
    (BATTERY_SERVICE, BATTERY_LEVEL),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttributeKind {
    Service,
    Characteristic,
    Descriptor,
}

struct Known {
    uuid: Uuid,
    name: &'static str,
    kind: AttributeKind,
}

const fn known(uuid: Uuid, name: &'static str, kind: AttributeKind) -> Known {
    Known { uuid, name, kind }
}

const fn sig_service(short: u16, name: &'static str) -> Known {
    known(uuid_from_u16(short), name, AttributeKind::Service)
}

const fn sig_char(short: u16, name: &'static str) -> Known {
    known(uuid_from_u16(short), name, AttributeKind::Characteristic)
}

const fn sig_descriptor(short: u16, name: &'static str) -> Known {
    known(uuid_from_u16(short), name, AttributeKind::Descriptor)
}

const fn wahoo(prefix: u32) -> Uuid {
    Uuid::from_u128(((prefix as u128) << 96) | WAHOO_SUFFIX)
}

const fn wahoo_service(prefix: u32, name: &'static str) -> Known {
    known(wahoo(prefix), name, AttributeKind::Service)
}

const fn wahoo_char(prefix: u32, name: &'static str) -> Known {
    known(wahoo(prefix), name, AttributeKind::Characteristic)
}

/// The ee06 service and its five channels are confirmed on an ELEMNT RIVAL
/// (hardware revision 6, firmware 1.57.8). The other vendor entries come from
/// Wahoo trainers and fans.
static KNOWN: &[Known] = &[
    sig_service(DEVICE_INFORMATION, "Device Information"),
    sig_char(SYSTEM_ID, "System ID"),
    sig_char(0x2a24, "Model Number String"),
    sig_char(0x2a25, "Serial Number String"),
    sig_char(0x2a26, "Firmware Revision String"),
    sig_char(0x2a27, "Hardware Revision String"),
    sig_char(0x2a28, "Software Revision String"),
    sig_char(0x2a29, "Manufacturer Name String"),
    sig_char(PNP_ID, "PnP ID"),
    sig_service(BATTERY_SERVICE, "Battery Service"),
    sig_char(BATTERY_LEVEL, "Battery Level"),
    sig_service(0x180d, "Heart Rate"),
    sig_char(0x2a37, "Heart Rate Measurement"),
    sig_char(BODY_SENSOR_LOCATION, "Body Sensor Location"),
    sig_service(0x1814, "Running Speed and Cadence"),
    sig_char(0x2a53, "RSC Measurement"),
    sig_char(0x2a54, "RSC Feature"),
    sig_service(0x1805, "Current Time Service"),
    sig_char(0x2a2b, "Current Time"),
    sig_descriptor(0x2901, "Characteristic User Description"),
    sig_descriptor(0x2902, "Client Characteristic Configuration"),
    wahoo_service(0xa026_ee01, "Wahoo vendor service ee01"),
    wahoo_char(0xa026_e002, "Wahoo vendor characteristic e002"),
    wahoo_char(0xa026_e004, "Wahoo vendor characteristic e004"),
    wahoo_service(0xa026_ee03, "Wahoo vendor service ee03"),
    wahoo_char(0xa026_e00a, "Wahoo vendor characteristic e00a"),
    wahoo_char(0xa026_e005, "Wahoo trainer control"),
    wahoo_service(0xa026_ee0b, "Wahoo advanced FTMS"),
    wahoo_char(0xa026_e037, "Wahoo vendor characteristic e037"),
    wahoo_service(0xa026_ee06, "Wahoo ELEMNT RIVAL vendor service ee06"),
    wahoo_char(0xa026_e019, "Wahoo RIVAL channel e019 (configuration)"),
    wahoo_char(0xa026_e01c, "Wahoo RIVAL channel e01c (role unknown)"),
    wahoo_char(0xa026_e022, "Wahoo RIVAL channel e022 (role unknown)"),
    wahoo_char(0xa026_e023, "Wahoo RIVAL channel e023 (workouts, probable)"),
    wahoo_char(0xa026_e036, "Wahoo RIVAL channel e036 (files)"),
    wahoo_service(0xa026_ee07, "Wahoo Fitness Trainer Control"),
    wahoo_service(0xa026_ee0c, "Wahoo vendor service ee0c"),
    wahoo_char(0xa026_e038, "Wahoo vendor characteristic e038"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Standard,
    WahooVendor,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    pub class: Class,
    pub name: Option<&'static str>,
}

pub fn classify(uuid: Uuid) -> Classification {
    let value = uuid.as_u128();
    let listed = KNOWN.iter().find(|k| k.uuid == uuid).map(|k| k.name);
    let (class, name) = if value & SUFFIX_MASK == WAHOO_SUFFIX {
        (Class::WahooVendor, listed.or(Some(WAHOO_UNKNOWN)))
    } else if value & SUFFIX_MASK == SIG_SUFFIX && value >> 112 == 0 {
        (Class::Standard, listed)
    } else {
        (Class::Unknown, None)
    };
    Classification { class, name }
}

/// The 16 bits that tell vendor UUIDs apart, as in `e019`.
pub fn short_name(uuid: Uuid) -> String {
    format!("{:04x}", (uuid.as_u128() >> 96) as u16)
}

fn is_vendor_service(uuid: Uuid) -> bool {
    classify(uuid).class == Class::WahooVendor
        && KNOWN
            .iter()
            .any(|k| k.uuid == uuid && k.kind == AttributeKind::Service)
}

/// Accepts the 16-bit short form (`2a37`, `0x2a37`) or the hyphenated 128-bit form.
pub fn parse_uuid(input: &str) -> Result<Uuid, String> {
    let text = input.trim();
    let short = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    if short.len() == 4 && short.bytes().all(|b| b.is_ascii_hexdigit()) {
        return u16::from_str_radix(short, 16)
            .map(uuid_from_u16)
            .map_err(|err| err.to_string());
    }
    match Uuid::try_parse(text) {
        Ok(uuid) if text.len() == 36 => Ok(uuid),
        _ => Err(format!(
            "invalid UUID '{input}': use 4 hex digits (2a37) or the full 128-bit form"
        )),
    }
}

/// What a scan learned about one peripheral.
#[derive(Debug, Clone, Default)]
pub struct DeviceInfo {
    pub id: String,
    pub name: Option<String>,
    pub advertisement_name: Option<String>,
    pub rssi: Option<i16>,
    pub services: Vec<Uuid>,
}

impl DeviceInfo {
    pub fn display_name(&self) -> Option<&str> {
        self.name.as_deref().or(self.advertisement_name.as_deref())
    }

    fn name_contains(&self, pattern: &str) -> bool {
        let pattern = pattern.to_lowercase();
        [&self.name, &self.advertisement_name]
            .into_iter()
            .flatten()
            .any(|name| name.to_lowercase().contains(&pattern))
    }
}

/// How strongly a device looks like the watch. Lower is better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Watch,
    /// Advertises `RIVAL_SERVICE`. Below `Watch` so a trainer that also has it
    /// does not make a named RIVAL ambiguous.
    WatchService,
    Brand,
    VendorService,
}

pub fn tier(device: &DeviceInfo) -> Option<Tier> {
    let named = |keywords: [&str; 2]| keywords.iter().any(|k| device.name_contains(k));
    if named(["RIVAL", "RNNR"]) {
        Some(Tier::Watch)
    } else if device.services.contains(&RIVAL_SERVICE) {
        Some(Tier::WatchService)
    } else if named(["ELEMNT", "WAHOO"]) {
        Some(Tier::Brand)
    } else if device.services.iter().copied().any(is_vendor_service) {
        Some(Tier::VendorService)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selector {
    Id(String),
    Name(String),
    Best,
}

impl Selector {
    pub fn new(id: Option<&str>, name: Option<&str>) -> Self {
        match (id, name) {
            (Some(id), _) => Self::Id(id.to_string()),
            (None, Some(name)) => Self::Name(name.to_string()),
            (None, None) => Self::Best,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SelectError {
    NoMatch,
    Ambiguous(Vec<String>),
}

impl fmt::Display for SelectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoMatch => write!(
                f,
                "no matching device found. Run `scan --all` to see what is nearby. \
                 The watch may need to be disconnected from the phone to advertise"
            ),
            Self::Ambiguous(devices) => {
                write!(f, "several devices match, pick one with --id:")?;
                devices.iter().try_for_each(|d| write!(f, "\n  {d}"))
            }
        }
    }
}

impl std::error::Error for SelectError {}

/// Picks exactly one device. RSSI never breaks a tie, to avoid connecting to the wrong one.
pub fn select_device<'a>(
    devices: &'a [DeviceInfo],
    selector: &Selector,
) -> Result<&'a DeviceInfo, SelectError> {
    let matches: Vec<&DeviceInfo> = match selector {
        Selector::Id(id) => devices
            .iter()
            .filter(|d| d.id.eq_ignore_ascii_case(id))
            .collect(),
        Selector::Name(name) => devices.iter().filter(|d| d.name_contains(name)).collect(),
        Selector::Best => {
            let best = devices.iter().filter_map(tier).min();
            devices
                .iter()
                .filter(|d| best.is_some() && tier(d) == best)
                .collect()
        }
    };
    match matches.as_slice() {
        [] => Err(SelectError::NoMatch),
        [device] => Ok(*device),
        many => Err(SelectError::Ambiguous(
            many.iter()
                .map(|d| {
                    let name = d.display_name().unwrap_or("(no name)");
                    format!("{}  id={}", escape_control(name), d.id)
                })
                .collect(),
        )),
    }
}

/// Keeps radio-supplied text from injecting terminal escape sequences.
pub fn escape_control(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// UTF-8 text without trailing NULs, or `None` when the bytes are not printable.
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().rposition(|&b| b != 0)? + 1;
    let text = std::str::from_utf8(&bytes[..end]).ok()?;
    (!text.chars().any(char::is_control)).then(|| text.to_string())
}

fn decode_battery(bytes: &[u8]) -> Option<String> {
    match bytes {
        &[percent] if percent <= 100 => Some(format!("{percent}%")),
        _ => None,
    }
}

fn decode_pnp_id(bytes: &[u8]) -> Option<String> {
    let &[source, v0, v1, p0, p1, r0, r1] = bytes else {
        return None;
    };
    let vendor = u16::from_le_bytes([v0, v1]);
    let product = u16::from_le_bytes([p0, p1]);
    let version = u16::from_le_bytes([r0, r1]);
    Some(format!(
        "source {source}, vendor 0x{vendor:04x}, product 0x{product:04x}, version 0x{version:04x}"
    ))
}

fn decode_body_sensor_location(bytes: &[u8]) -> Option<String> {
    let &[code] = bytes else {
        return None;
    };
    let location = match code {
        0x00 => "Other",
        0x01 => "Chest",
        0x02 => "Wrist",
        0x03 => "Finger",
        0x04 => "Hand",
        0x05 => "Ear Lobe",
        0x06 => "Foot",
        _ => return Some(format!("reserved (0x{code:02x})")),
    };
    Some(location.to_string())
}

/// Meaning of a binary characteristic value, shown by `inspect` text output.
pub fn decode_value(uuid: Uuid, bytes: &[u8]) -> Option<String> {
    if uuid == uuid_from_u16(BATTERY_LEVEL) {
        decode_battery(bytes)
    } else if uuid == uuid_from_u16(BODY_SENSOR_LOCATION) {
        decode_body_sensor_location(bytes)
    } else {
        None
    }
}

/// Human value for a characteristic read by `info`. `None` means show hex only.
pub fn decode_info(uuid: Uuid, bytes: &[u8]) -> Option<String> {
    if uuid == uuid_from_u16(BATTERY_LEVEL) {
        decode_battery(bytes)
    } else if uuid == uuid_from_u16(PNP_ID) {
        decode_pnp_id(bytes)
    } else if uuid == uuid_from_u16(SYSTEM_ID) {
        None
    } else {
        decode_text(bytes)
    }
}

pub fn property_names(flags: CharPropFlags) -> Vec<&'static str> {
    [
        (CharPropFlags::BROADCAST, "BROADCAST"),
        (CharPropFlags::READ, "READ"),
        (
            CharPropFlags::WRITE_WITHOUT_RESPONSE,
            "WRITE_WITHOUT_RESPONSE",
        ),
        (CharPropFlags::WRITE, "WRITE"),
        (CharPropFlags::NOTIFY, "NOTIFY"),
        (CharPropFlags::INDICATE, "INDICATE"),
        (
            CharPropFlags::AUTHENTICATED_SIGNED_WRITES,
            "AUTHENTICATED_SIGNED_WRITES",
        ),
        (CharPropFlags::EXTENDED_PROPERTIES, "EXTENDED_PROPERTIES"),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.contains(*flag))
    .map(|(_, name)| name)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str) -> DeviceInfo {
        DeviceInfo {
            id: id.to_string(),
            name: Some(name.to_string()),
            ..DeviceInfo::default()
        }
    }

    fn uuid(text: &str) -> Uuid {
        Uuid::parse_str(text).expect("valid test UUID")
    }

    #[test]
    fn candidate_by_each_name_keyword() {
        for name in ["my rival", "Elemnt 12", "WAHOO x", "rnnr-1"] {
            assert!(tier(&device("a", name)).is_some(), "{name}");
        }
        let advertised = DeviceInfo {
            advertisement_name: Some("RIVAL".to_string()),
            ..DeviceInfo::default()
        };
        assert_eq!(tier(&advertised), Some(Tier::Watch));
    }

    #[test]
    fn candidate_by_vendor_service_only() {
        let mut other = device("a", "Sensor");
        assert_eq!(tier(&other), None);
        other.services = vec![uuid("a026e005-0a7d-4ab3-97fa-f1500f9feb8b")];
        assert_eq!(tier(&other), None, "a characteristic is not a service");
        other.services = vec![uuid("a026ee01-0a7d-4ab3-97fa-f1500f9feb8b")];
        assert_eq!(tier(&other), Some(Tier::VendorService));
    }

    #[test]
    fn rival_service_ranks_above_other_wahoo_devices() {
        let mut unnamed = device("AB-1", "Sensor");
        unnamed.services = vec![uuid("a026ee06-0a7d-4ab3-97fa-f1500f9feb8b")];
        assert_eq!(tier(&unnamed), Some(Tier::WatchService));
        assert!(Tier::WatchService < Tier::Brand);
        assert!(Tier::WatchService < Tier::VendorService);

        let mut trainer = device("AB-2", "WAHOO KICKR");
        trainer.services = unnamed.services.clone();
        let watch = device("AB-3", "ELEMNT RIVAL");
        assert_eq!(tier(&watch), Some(Tier::Watch));
        let devices = [trainer, watch];
        let best = select_device(&devices, &Selector::Best);
        assert_eq!(best.map(|d| d.id.as_str()), Ok("AB-3"));
    }

    #[test]
    fn classifies_rival_vendor_uuids() {
        let cases = [
            ("a026ee06", "Wahoo ELEMNT RIVAL vendor service ee06"),
            ("a026e019", "Wahoo RIVAL channel e019 (configuration)"),
            ("a026e01c", "Wahoo RIVAL channel e01c (role unknown)"),
            ("a026e022", "Wahoo RIVAL channel e022 (role unknown)"),
            ("a026e023", "Wahoo RIVAL channel e023 (workouts, probable)"),
            ("a026e036", "Wahoo RIVAL channel e036 (files)"),
        ];
        for (prefix, name) in cases {
            let found = classify(uuid(&format!("{prefix}-0a7d-4ab3-97fa-f1500f9feb8b")));
            assert_eq!(found.class, Class::WahooVendor, "{prefix}");
            assert_eq!(found.name, Some(name));
        }
    }

    #[test]
    fn shortens_channel_names() {
        let names = RIVAL_CHANNELS.map(short_name);
        assert_eq!(names, ["e019", "e01c", "e022", "e023", "e036"]);
    }

    #[test]
    fn decodes_binary_values() {
        let battery = uuid_from_u16(BATTERY_LEVEL);
        assert_eq!(decode_value(battery, &[0x40]), Some("64%".to_string()));
        let location = uuid_from_u16(BODY_SENSOR_LOCATION);
        assert_eq!(decode_value(location, &[0x02]), Some("Wrist".to_string()));
        assert_eq!(
            decode_value(location, &[0x07]),
            Some("reserved (0x07)".to_string())
        );
        assert_eq!(decode_value(location, &[]), None);
        assert_eq!(decode_value(location, &[2, 2]), None);
        assert_eq!(decode_value(uuid_from_u16(0x2a54), &[0, 0]), None);
    }

    #[test]
    fn select_by_id_and_name() {
        let devices = [device("AB-1", "RIVAL one"), device("AB-2", "Phone")];
        let by_id = select_device(&devices, &Selector::Id("ab-2".to_string()));
        assert_eq!(by_id.map(|d| d.id.as_str()), Ok("AB-2"));
        let partial = select_device(&devices, &Selector::Id("AB".to_string()));
        assert_eq!(partial.err(), Some(SelectError::NoMatch));
        let by_name = select_device(&devices, &Selector::Name("pho".to_string()));
        assert_eq!(by_name.map(|d| d.id.as_str()), Ok("AB-2"));
    }

    #[test]
    fn select_default_prefers_the_highest_tier() {
        let devices = [device("1", "WAHOO HR"), device("2", "ELEMNT RIVAL")];
        let best = select_device(&devices, &Selector::Best);
        assert_eq!(best.map(|d| d.id.as_str()), Ok("2"));
        let none = [device("3", "Phone")];
        let missing = select_device(&none, &Selector::Best);
        assert_eq!(missing.err(), Some(SelectError::NoMatch));
    }

    #[test]
    fn select_reports_ambiguity_with_ids() {
        let devices = [device("1", "RIVAL a"), device("2", "RIVAL b")];
        for selector in [Selector::Best, Selector::Name("rival".to_string())] {
            let err = select_device(&devices, &selector).expect_err("ambiguous");
            let message = err.to_string();
            assert!(message.contains("id=1") && message.contains("id=2"));
        }
    }

    #[test]
    fn classifies_uuids() {
        let battery = classify(uuid("0000180f-0000-1000-8000-00805f9b34fb"));
        assert_eq!(battery.class, Class::Standard);
        assert_eq!(battery.name, Some("Battery Service"));
        assert_eq!(classify(uuid_from_u16(0x180f)), battery);
        assert_eq!(classify(uuid_from_u16(0x1234)).name, None);

        let listed = classify(uuid("a026e005-0a7d-4ab3-97fa-f1500f9feb8b"));
        assert_eq!(listed.class, Class::WahooVendor);
        assert_eq!(listed.name, Some("Wahoo trainer control"));
        let unlisted = classify(uuid("a026ffff-0a7d-4ab3-97fa-f1500f9feb8b"));
        assert_eq!(unlisted.name, Some(WAHOO_UNKNOWN));

        let other = classify(uuid("12345678-1234-1234-1234-123456789abc"));
        assert_eq!(other.class, Class::Unknown);
    }

    #[test]
    fn parses_short_and_long_uuids() {
        let expected = uuid_from_u16(0x2a37);
        for input in [
            "2a37",
            "2A37",
            "0x2a37",
            "00002A37-0000-1000-8000-00805F9B34FB",
        ] {
            assert_eq!(parse_uuid(input), Ok(expected), "{input}");
        }
        for input in ["", "2a3", "2a375", "+a37", "zzzz"] {
            assert!(parse_uuid(input).is_err(), "{input}");
        }
    }

    #[test]
    fn decodes_values() {
        assert_eq!(decode_text(b"Wahoo\0\0"), Some("Wahoo".to_string()));
        assert_eq!(decode_text(b"\0\0"), None);
        assert_eq!(decode_text(&[0xff, 0x00, 0x01]), None);
        assert_eq!(decode_text(b"a\x1b[2J"), None);
        let battery = uuid_from_u16(BATTERY_LEVEL);
        assert_eq!(decode_info(battery, &[87]), Some("87%".to_string()));
        assert_eq!(decode_info(battery, &[1, 2]), None);
        let pnp = decode_info(uuid_from_u16(PNP_ID), &[1, 0x34, 0x12, 2, 0, 3, 0]);
        assert!(pnp.is_some_and(|text| text.contains("vendor 0x1234")));
        assert_eq!(decode_info(uuid_from_u16(SYSTEM_ID), b"abcdefgh"), None);
    }

    #[test]
    fn formats_properties_in_fixed_order() {
        let flags = CharPropFlags::NOTIFY | CharPropFlags::READ;
        assert_eq!(property_names(flags), ["READ", "NOTIFY"]);
        assert_eq!(property_names(CharPropFlags::all()).len(), 8);
        assert!(property_names(CharPropFlags::empty()).is_empty());
    }

    #[test]
    fn escapes_control_characters() {
        assert_eq!(escape_control("a\x1bb\n"), "a\\u{1b}b\\n");
    }
}
