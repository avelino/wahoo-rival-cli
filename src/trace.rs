//! Offline decoder for PacketLogger (`.pklg`) captures of the phone app traffic.
//!
//! Only frames on the RIVAL channels keep their payload. A phone capture holds
//! traffic of every Bluetooth device around, so the rest is only counted.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use uuid::Uuid;

use crate::protocol;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    AppToRival,
    RivalToApp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub seconds: u32,
    pub micros: u32,
    pub direction: Direction,
    pub connection: u16,
    pub handle: u16,
    pub channel: Uuid,
    pub value: Vec<u8>,
}

/// Value handles given by the user, for captures without GATT discovery.
#[derive(Debug, Default)]
pub struct Options {
    pub handles: BTreeMap<u16, Uuid>,
    pub connection: Option<u16>,
}

#[derive(Debug, Default)]
pub struct Trace {
    pub frames: Vec<Frame>,
    /// `(connection, handle)` to channel, learned from GATT discovery.
    pub learned: BTreeMap<(u16, u16), Uuid>,
    /// Writes and notifications on handles without a known channel.
    pub unmapped: BTreeMap<(u16, u16, Direction), usize>,
    /// The capture stopped in the middle of its last record.
    pub truncated: bool,
}

const RECORD_HEADER: usize = 13;
/// Timestamp and type, which the record length includes.
const RECORD_OVERHEAD: usize = 9;
/// An ACL packet is at most 64 KiB, so a larger record means a corrupt file.
const MAX_RECORD: usize = 0x1_0100;
const ATT_CHANNEL: u16 = 4;

struct Record<'a> {
    seconds: u32,
    micros: u32,
    kind: u8,
    payload: &'a [u8],
}

#[derive(Clone, Copy)]
enum Endian {
    Big,
    Little,
}

impl Endian {
    /// PacketLogger has written both byte orders. The first record tells which.
    fn detect(bytes: &[u8]) -> Result<Self> {
        [Self::Big, Self::Little]
            .into_iter()
            .find(|endian| {
                let length = endian.u32(bytes, 0).map(|n| n as usize);
                length.is_some_and(|n| (RECORD_OVERHEAD..=MAX_RECORD).contains(&n))
            })
            .context("not a PacketLogger .pklg capture")
    }

    fn u32(self, bytes: &[u8], at: usize) -> Option<u32> {
        let raw = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(match self {
            Self::Big => u32::from_be_bytes(raw),
            Self::Little => u32::from_le_bytes(raw),
        })
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let raw = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(raw))
}

/// Reads the record at `at`. `None` means the file ends inside it.
fn read_record(bytes: &[u8], at: usize, endian: Endian) -> Result<Option<(Record<'_>, usize)>> {
    let Some(length) = endian.u32(bytes, at).map(|n| n as usize) else {
        return Ok(None);
    };
    if !(RECORD_OVERHEAD..=MAX_RECORD).contains(&length) {
        bail!("corrupt capture: record length {length} at offset {at}");
    }
    let end = at + 4 + length;
    let (Some(seconds), Some(micros), Some(payload)) = (
        endian.u32(bytes, at + 4),
        endian.u32(bytes, at + 8),
        bytes.get(at + RECORD_HEADER..end),
    ) else {
        return Ok(None);
    };
    let record = Record {
        seconds,
        micros,
        kind: bytes[at + RECORD_HEADER - 1],
        payload,
    };
    Ok(Some((record, end)))
}

pub fn decode(bytes: &[u8], options: &Options) -> Result<Trace> {
    let endian = Endian::detect(bytes)?;
    let mut decoder = Decoder::new(options);
    let mut at = 0;
    while at < bytes.len() {
        let Some((record, next)) = read_record(bytes, at, endian)? else {
            decoder.trace.truncated = true;
            break;
        };
        decoder.record(&record);
        at = next;
    }
    check_map(&decoder.trace, options)?;
    Ok(decoder.trace)
}

/// Without a connection, a map could print the traffic of another device.
fn check_map(trace: &Trace, options: &Options) -> Result<()> {
    let links: BTreeSet<u16> = trace
        .frames
        .iter()
        .filter(|f| !trace.learned.contains_key(&(f.connection, f.handle)))
        .map(|f| f.connection)
        .collect();
    if options.connection.is_none() && links.len() > 1 {
        let links: Vec<String> = links.iter().map(|c| format!("0x{c:04x}")).collect();
        bail!(
            "several connections use the mapped handles, pick one with --connection: {}",
            links.join(", ")
        );
    }
    Ok(())
}

struct Decoder<'a> {
    options: &'a Options,
    /// Like `Trace::learned`, but forgotten when the link drops: the
    /// controller reuses connection handles for other devices.
    active: BTreeMap<(u16, u16), Uuid>,
    /// L2CAP PDUs still waiting for ACL fragments.
    partial: BTreeMap<(u16, Direction), Vec<u8>>,
    trace: Trace,
}

impl<'a> Decoder<'a> {
    fn new(options: &'a Options) -> Self {
        Self {
            options,
            active: BTreeMap::new(),
            partial: BTreeMap::new(),
            trace: Trace::default(),
        }
    }

    fn record(&mut self, record: &Record) {
        let direction = match record.kind {
            0x01 => return self.event(record.payload),
            0x02 => Direction::AppToRival,
            0x03 => Direction::RivalToApp,
            _ => return,
        };
        if let Some((connection, pdu)) = self.reassemble(record.payload, direction) {
            self.att(record, direction, connection, &pdu);
        }
    }

    fn event(&mut self, payload: &[u8]) {
        // Disconnection Complete: code, length, status, connection handle, reason.
        let (Some(0x05), Some(0)) = (payload.first(), payload.get(2)) else {
            return;
        };
        if let Some(handle) = u16_at(payload, 3) {
            let connection = handle & 0x0fff;
            self.active.retain(|key, _| key.0 != connection);
            self.partial.retain(|key, _| key.0 != connection);
        }
    }

    /// Returns the connection and the ATT PDU once its last fragment arrives.
    fn reassemble(&mut self, acl: &[u8], direction: Direction) -> Option<(u16, Vec<u8>)> {
        let header = u16_at(acl, 0)?;
        let data = acl.get(4..4 + usize::from(u16_at(acl, 2)?))?;
        let connection = header & 0x0fff;
        let key = (connection, direction);
        let is_continuation = (header >> 12) & 0b11 == 0b01;
        if is_continuation {
            self.partial.get_mut(&key)?.extend(data);
        } else {
            self.partial.insert(key, data.to_vec());
        }
        let buffer = self.partial.get(&key)?;
        let end = 4 + usize::from(u16_at(buffer, 0)?);
        if buffer.len() < end {
            return None;
        }
        let buffer = self.partial.remove(&key)?;
        (u16_at(&buffer, 2)? == ATT_CHANNEL).then(|| (connection, buffer[4..end].to_vec()))
    }

    fn att(&mut self, record: &Record, direction: Direction, connection: u16, pdu: &[u8]) {
        // Both ends run a GATT server. The channels live on the watch, so only
        // requests from the app and responses from the watch refer to them.
        match (direction, pdu.first()) {
            (Direction::RivalToApp, Some(0x09)) => self.discovery(connection, &pdu[1..]),
            // Write Command and Write Request, then Notification and Indication.
            (Direction::AppToRival, Some(0x52 | 0x12))
            | (Direction::RivalToApp, Some(0x1b | 0x1d)) => {
                if let (Some(handle), Some(value)) = (u16_at(pdu, 1), pdu.get(3..)) {
                    self.value(record, direction, (connection, handle), value);
                }
            }
            _ => {}
        }
    }

    /// Read By Type Response. Only 128-bit characteristic declarations matter:
    /// handle, properties, value handle and UUID, 21 bytes each.
    fn discovery(&mut self, connection: u16, body: &[u8]) {
        let Some((21, entries)) = body.split_first() else {
            return;
        };
        for entry in entries.as_chunks::<21>().0 {
            let (Some(handle), Ok(raw)) = (u16_at(entry, 3), entry[5..].try_into()) else {
                continue;
            };
            let uuid = Uuid::from_u128(u128::from_le_bytes(raw));
            if protocol::RIVAL_CHANNELS.contains(&uuid) {
                self.active.insert((connection, handle), uuid);
                self.trace.learned.insert((connection, handle), uuid);
            }
        }
    }

    fn channel(&self, (connection, handle): (u16, u16)) -> Option<Uuid> {
        let selected = self.options.connection.is_none_or(|c| c == connection);
        self.active
            .get(&(connection, handle))
            .or_else(|| self.options.handles.get(&handle).filter(|_| selected))
            .copied()
    }

    fn value(&mut self, record: &Record, direction: Direction, key: (u16, u16), value: &[u8]) {
        let (connection, handle) = key;
        let Some(channel) = self.channel(key) else {
            let count = self.trace.unmapped.entry((connection, handle, direction));
            *count.or_default() += 1;
            return;
        };
        self.trace.frames.push(Frame {
            seconds: record.seconds,
            micros: record.micros,
            direction,
            connection,
            handle,
            channel,
            value: value.to_vec(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::RIVAL_CHANNELS;

    const SENT: u8 = 2;
    const RECEIVED: u8 = 3;
    const EVENT: u8 = 1;
    const START: u16 = 0b10 << 12;
    const CONTINUE: u16 = 0b01 << 12;

    fn record(second: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = (payload.len() as u32 + 9).to_be_bytes().to_vec();
        out.extend(second.to_be_bytes());
        out.extend(7u32.to_be_bytes());
        out.push(kind);
        out.extend(payload);
        out
    }

    fn acl(connection: u16, flags: u16, data: &[u8]) -> Vec<u8> {
        let mut out = (connection | flags).to_le_bytes().to_vec();
        out.extend((data.len() as u16).to_le_bytes());
        out.extend(data);
        out
    }

    fn l2cap(channel: u16, pdu: &[u8]) -> Vec<u8> {
        let mut out = (pdu.len() as u16).to_le_bytes().to_vec();
        out.extend(channel.to_le_bytes());
        out.extend(pdu);
        out
    }

    fn att(second: u32, kind: u8, connection: u16, pdu: &[u8]) -> Vec<u8> {
        record(second, kind, &acl(connection, START, &l2cap(4, pdu)))
    }

    fn value_pdu(opcode: u8, handle: u16, value: &[u8]) -> Vec<u8> {
        let mut pdu = vec![opcode];
        pdu.extend(handle.to_le_bytes());
        pdu.extend(value);
        pdu
    }

    /// Read By Type Response with one 128-bit characteristic declaration.
    fn discovery(value_handle: u16, uuid: Uuid) -> Vec<u8> {
        let mut pdu = vec![0x09, 21];
        pdu.extend((value_handle - 1).to_le_bytes());
        pdu.push(0x14);
        pdu.extend(value_handle.to_le_bytes());
        pdu.extend(uuid.as_u128().to_le_bytes());
        pdu
    }

    fn mapped(handle: u16) -> Options {
        Options {
            handles: BTreeMap::from([(handle, RIVAL_CHANNELS[0])]),
            connection: None,
        }
    }

    fn values(trace: &Trace) -> Vec<&[u8]> {
        trace.frames.iter().map(|f| f.value.as_slice()).collect()
    }

    #[test]
    fn learns_channels_from_discovery_and_keeps_order_and_direction() {
        let bytes = [
            att(1, RECEIVED, 0x40, &discovery(0x25, RIVAL_CHANNELS[2])),
            att(2, SENT, 0x40, &value_pdu(0x52, 0x25, &[1, 2])),
            att(3, RECEIVED, 0x40, &value_pdu(0x1b, 0x25, &[3])),
        ]
        .concat();
        let trace = decode(&bytes, &Options::default()).expect("trace");
        assert_eq!(values(&trace), [&[1u8, 2][..], &[3]]);
        assert_eq!(
            trace.frames[0],
            Frame {
                seconds: 2,
                micros: 7,
                direction: Direction::AppToRival,
                connection: 0x40,
                handle: 0x25,
                channel: RIVAL_CHANNELS[2],
                value: vec![1, 2],
            }
        );
        assert_eq!(trace.frames[1].direction, Direction::RivalToApp);
        assert_eq!(trace.learned[&(0x40, 0x25)], RIVAL_CHANNELS[2]);
    }

    #[test]
    fn reassembles_acl_fragments_per_direction() {
        let whole = l2cap(4, &value_pdu(0x52, 0x25, &[1, 2, 3, 4, 5]));
        let bytes = [
            record(1, SENT, &acl(0x40, START, &whole[..3])),
            att(2, RECEIVED, 0x40, &value_pdu(0x1b, 0x25, &[9])),
            record(3, SENT, &acl(0x40, CONTINUE, &whole[3..8])),
            record(4, SENT, &acl(0x40, CONTINUE, &whole[8..])),
        ]
        .concat();
        let trace = decode(&bytes, &mapped(0x25)).expect("trace");
        assert_eq!(values(&trace), [&[9u8][..], &[1, 2, 3, 4, 5]]);
    }

    #[test]
    fn unmapped_handles_are_counted_without_payload() {
        let pdu = value_pdu(0x1b, 0x30, &[0xaa]);
        let bytes = [att(1, RECEIVED, 0x41, &pdu), att(2, RECEIVED, 0x41, &pdu)].concat();
        let trace = decode(&bytes, &Options::default()).expect("trace");
        assert!(trace.frames.is_empty());
        let key = (0x41, 0x30, Direction::RivalToApp);
        assert_eq!(trace.unmapped, BTreeMap::from([(key, 2)]));
    }

    #[test]
    fn discovery_does_not_leak_to_other_or_later_connections() {
        let write = value_pdu(0x52, 0x25, &[1]);
        let bytes = [
            att(1, RECEIVED, 0x40, &discovery(0x25, RIVAL_CHANNELS[0])),
            att(2, SENT, 0x41, &write),
            record(3, EVENT, &[0x05, 4, 0, 0x40, 0x00, 0x13]),
            att(4, SENT, 0x40, &write),
        ]
        .concat();
        let trace = decode(&bytes, &Options::default()).expect("trace");
        assert!(trace.frames.is_empty());
        assert_eq!(trace.unmapped.len(), 2);
    }

    #[test]
    fn connection_filter_limits_the_user_map() {
        let write = value_pdu(0x52, 0x25, &[1]);
        let bytes = [att(1, SENT, 0x40, &write), att(2, SENT, 0x41, &write)].concat();
        let options = Options {
            connection: Some(0x41),
            ..mapped(0x25)
        };
        let trace = decode(&bytes, &options).expect("trace");
        assert_eq!(trace.frames.len(), 1);
        assert_eq!(trace.frames[0].connection, 0x41);
    }

    /// The phone runs a GATT server too, and its handles overlap the watch ones.
    #[test]
    fn ignores_the_gatt_server_of_the_phone() {
        let bytes = [
            att(1, RECEIVED, 0x40, &discovery(0x25, RIVAL_CHANNELS[0])),
            att(2, SENT, 0x40, &value_pdu(0x1b, 0x25, &[1])),
            att(3, RECEIVED, 0x40, &value_pdu(0x12, 0x25, &[2])),
            att(4, SENT, 0x40, &discovery(0x30, RIVAL_CHANNELS[1])),
        ]
        .concat();
        let trace = decode(&bytes, &Options::default()).expect("trace");
        assert!(trace.frames.is_empty() && trace.unmapped.is_empty());
        assert_eq!(trace.learned.len(), 1);
    }

    #[test]
    fn ignores_other_l2cap_channels_and_att_opcodes() {
        let write = value_pdu(0x52, 0x25, &[1]);
        let bytes = [
            record(1, SENT, &acl(0x40, START, &l2cap(5, &write))),
            att(2, SENT, 0x40, &value_pdu(0x0a, 0x25, &[])),
        ]
        .concat();
        let trace = decode(&bytes, &mapped(0x25)).expect("trace");
        assert!(trace.frames.is_empty() && trace.unmapped.is_empty());
    }

    #[test]
    fn keeps_what_came_before_a_truncated_record() {
        let mut bytes = att(1, SENT, 0x40, &value_pdu(0x52, 0x25, &[1]));
        assert!(!decode(&bytes, &mapped(0x25)).expect("trace").truncated);
        bytes.extend(&record(2, SENT, &[0; 20])[..15]);
        let trace = decode(&bytes, &mapped(0x25)).expect("trace");
        assert_eq!(trace.frames.len(), 1);
        assert!(trace.truncated);
    }

    #[test]
    fn reads_little_endian_headers() {
        let mut bytes = att(1, SENT, 0x40, &value_pdu(0x52, 0x25, &[1]));
        for field in [0..4, 4..8, 8..12] {
            bytes[field].reverse();
        }
        let trace = decode(&bytes, &mapped(0x25)).expect("trace");
        assert_eq!((trace.frames[0].seconds, trace.frames[0].micros), (1, 7));
    }

    #[test]
    fn rejects_files_that_are_not_pklg() {
        for bytes in [&b""[..], b"btsnoop\0\0\0\0\x01\0\0\x03\xea", &[0; 40]] {
            assert!(decode(bytes, &Options::default()).is_err(), "{bytes:?}");
        }
    }

    #[test]
    fn malformed_payloads_never_panic() {
        let full = att(1, RECEIVED, 0x40, &discovery(0x25, RIVAL_CHANNELS[0]));
        let payload = &full[13..];
        for cut in 0..payload.len() {
            for kind in [EVENT, SENT, RECEIVED] {
                let bytes = record(1, kind, &payload[..cut]);
                decode(&bytes, &Options::default()).expect("trace");
            }
        }
        for pdu in [&[0x09u8, 0][..], &[0x09, 1, 0], &[0x52, 1], &[]] {
            decode(&att(1, SENT, 0x40, pdu), &Options::default()).expect("trace");
        }
    }

    #[test]
    fn a_map_needs_a_connection_when_two_links_use_its_handles() {
        let bytes = [
            att(1, RECEIVED, 0x40, &value_pdu(0x1b, 0x25, &[1])),
            att(2, RECEIVED, 0x41, &value_pdu(0x1b, 0x25, &[2])),
        ]
        .concat();
        let refused = decode(&bytes, &mapped(0x25))
            .expect_err("ambiguous")
            .to_string();
        assert!(
            refused.contains("0x0040") && refused.contains("0x0041"),
            "{refused}"
        );
        let options = Options {
            connection: Some(0x40),
            ..mapped(0x25)
        };
        assert_eq!(
            values(&decode(&bytes, &options).expect("trace")),
            [&[1u8][..]]
        );
    }
}
