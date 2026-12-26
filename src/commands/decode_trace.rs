use std::io::{self, Write};

use anyhow::{Context, Result};
use chrono::DateTime;
use serde::Serialize;

use crate::cli::DecodeTraceArgs;
use crate::protocol;
use crate::report;
use crate::trace::{self, Direction, Frame, Options, Trace};

pub fn run(args: DecodeTraceArgs) -> Result<()> {
    let bytes = std::fs::read(&args.file)
        .with_context(|| format!("could not read {}", args.file.display()))?;
    let options = Options {
        handles: args.map.into_iter().collect(),
        connection: args.connection,
    };
    let trace = trace::decode(&bytes, &options)?;
    let mut out = io::stdout().lock();
    for frame in &trace.frames {
        let line = FrameLine::new(frame);
        if args.json {
            report::write_json_line(&mut out, &line)?;
        } else {
            line.write_text(&mut out)?;
        }
    }
    write_summary(&mut io::stderr().lock(), &trace)?;
    Ok(())
}

#[derive(Debug, Serialize)]
struct FrameLine {
    /// Phone wall clock as recorded, so it has no offset.
    timestamp: String,
    direction: Direction,
    connection: u16,
    handle: u16,
    channel: String,
    length: usize,
    hex: String,
}

impl FrameLine {
    fn new(frame: &Frame) -> Self {
        let timestamp = DateTime::from_timestamp(frame.seconds.into(), 0)
            .unwrap_or_default()
            .format("%Y-%m-%dT%H:%M:%S");
        Self {
            timestamp: format!("{timestamp}.{:06}", frame.micros),
            direction: frame.direction,
            connection: frame.connection,
            handle: frame.handle,
            channel: protocol::short_name(frame.channel),
            length: frame.value.len(),
            hex: hex::encode(&frame.value),
        }
    }

    fn write_text(&self, out: &mut impl Write) -> io::Result<()> {
        writeln!(
            out,
            "{}  {}  {}  {:>3}  {}",
            self.timestamp,
            arrow(self.direction),
            self.channel,
            self.length,
            self.hex
        )
    }
}

fn arrow(direction: Direction) -> &'static str {
    match direction {
        Direction::AppToRival => "app -> rival",
        Direction::RivalToApp => "rival -> app",
    }
}

fn write_summary(out: &mut impl Write, trace: &Trace) -> io::Result<()> {
    writeln!(out, "{} RIVAL frames", trace.frames.len())?;
    for (&(connection, handle), &channel) in &trace.learned {
        let name = protocol::short_name(channel);
        writeln!(
            out,
            "discovered on connection 0x{connection:04x}: --map {name}=0x{handle:04x}"
        )?;
    }
    for (&(connection, handle, direction), count) in &trace.unmapped {
        writeln!(
            out,
            "skipped {count} frames: connection 0x{connection:04x} handle 0x{handle:04x} {}",
            arrow(direction)
        )?;
    }
    if trace.truncated {
        writeln!(out, "warning: the capture ends inside a record")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn renders_a_frame() {
        let line = FrameLine::new(&Frame {
            seconds: 86_400,
            micros: 42,
            direction: Direction::RivalToApp,
            connection: 0x40,
            handle: 0x25,
            channel: protocol::RIVAL_CHANNELS[1],
            value: vec![0x00, 0x80],
        });
        let mut text = Vec::new();
        line.write_text(&mut text).expect("text");
        assert_eq!(
            String::from_utf8_lossy(&text),
            "1970-01-02T00:00:00.000042  rival -> app  e01c    2  0080\n"
        );
        let json = serde_json::to_value(&line).expect("json");
        assert_eq!(json["direction"], "rival_to_app");
        assert_eq!(json["channel"], "e01c");
    }

    #[test]
    fn summary_prints_a_reusable_map_and_skipped_handles() {
        let trace = Trace {
            learned: BTreeMap::from([((0x40, 0x25), protocol::RIVAL_CHANNELS[0])]),
            unmapped: BTreeMap::from([((0x41, 0x30, Direction::AppToRival), 3)]),
            truncated: true,
            ..Trace::default()
        };
        let mut out = Vec::new();
        write_summary(&mut out, &trace).expect("summary");
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("--map e019=0x0025"));
        assert!(text.contains("skipped 3 frames: connection 0x0041 handle 0x0030 app -> rival"));
        assert!(text.contains("ends inside a record"));
    }
}
