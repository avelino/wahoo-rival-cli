# wahoo-rival-cli

Inspect, and later configure, the discontinued Wahoo ELEMNT RIVAL watch over Bluetooth Low Energy. Everything runs locally, no account and no cloud.

## Status

v0.1 is read-only. It never writes a characteristic and never sends firmware or configuration commands. `monitor` subscribes to notifications, which is the only thing it changes on the watch.

Not tested on a RIVAL yet.

## Requirements

- macOS with Bluetooth permission granted to your terminal app (System Settings, Privacy and Security, Bluetooth)
- Linux needs BlueZ, plus `libdbus-1-dev` and `pkg-config` to build
- A current stable Rust toolchain

## Build

```sh
cargo build --release
```

The binary is at `target/release/wahoo-rival-cli`.

## First test, next to the watch

```sh
./target/release/wahoo-rival-cli scan --all --timeout 10
./target/release/wahoo-rival-cli info
./target/release/wahoo-rival-cli inspect --read --json --out rival-gatt.json
./target/release/wahoo-rival-cli monitor --duration 60
```

If the watch does not show up, disconnect it from the phone and try again. Use `--id` or `--name` when more than one device matches.

`rival-gatt.json` may contain the serial number, review it before sharing. Reading a protected characteristic may make macOS ask to pair.

## Protocol notes

See [docs/protocol.md](docs/protocol.md).

## Disclaimer

This project is not affiliated with, endorsed by or supported by Wahoo.
