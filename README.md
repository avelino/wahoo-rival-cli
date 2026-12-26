# wahoo-rival-cli

Inspect and configure the discontinued Wahoo ELEMNT RIVAL watch over Bluetooth Low Energy. Everything runs locally, no account and no cloud.

## Status

The CLI reads the watch and changes a few settings: watch face, accent color, light mode, notification badge and five widgets. It only writes fields that were seen in a capture of the official app, and it never sends firmware.

Tested on an ELEMNT RIVAL with firmware 1.57.8. Each write was read back over a new connection and then reverted.

The GATT map is confirmed on an ELEMNT RIVAL with hardware revision 6 and firmware 1.57.8.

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

On a device with the RIVAL vendor service `a026ee06`, `monitor` subscribes only to the NOTIFY characteristics of that service. Use `--all` for every NOTIFY and INDICATE characteristic, such as heart rate and battery, or `--char <UUID>` for a single one. A device without `ee06` is monitored on all of them.

If the watch does not show up, disconnect it from the phone and try again. Use `--id` or `--name` when more than one device matches.

`rival-gatt.json` may contain the serial number, review it before sharing. Reading a protected characteristic may make macOS ask to pair.

## Change settings

The settings live in `~/.config/wahoo-rival.toml`. The `set` commands edit that file, and `config sync` writes the differences to the watch.

```sh
wahoo-rival-cli config pull                      # watch to file
wahoo-rival-cli color set red                    # file only
wahoo-rival-cli watchface set utility-digital
wahoo-rival-cli widget set heart-rate on
wahoo-rival-cli config set light-mode auto
wahoo-rival-cli config set notification-badge off
wahoo-rival-cli config sync --dry-run            # print the frames
wahoo-rival-cli config sync                      # file to watch
```

```toml
watch_face = "simple-analog"
accent_color = "blue"
light_mode = "auto"
notification_badge = false

[widgets]
battery = false
heart-rate = true
```

A key that is not in the file is left alone on the watch. You can edit the file by hand, comments are kept.

`sync` waits for the watch to acknowledge each write and to send the new value back. `--dry-run` still connects and asks for the current settings, because it has to know what differs. `config dump` prints what the watch has now. With `--raw` it also prints every field as hex, which can include private data.

The watch talks to one phone or computer at a time. Turn Bluetooth off on the phone first. After a command ends, the watch can take a few seconds to show up again. If it is not found, retry with a longer `--timeout`.

## Preview a custom face

`watchface preview` checks the images of a custom Utility Analog face and draws it as a PNG, in the 64 colors of the watch. It works offline and sends nothing to the watch.

```sh
wahoo-rival-cli watchface preview faces/classic --time 10:10 --out classic.png
```

[faces](faces) has three examples: `minimal`, `sport` and `classic`. To make your own, copy one of them and edit the four PNG files, keeping their sizes. [docs/watch-faces.md](docs/watch-faces.md) has the format.

`watchface build` puts the images in a copy of the official 1.57.8 update package. It has not been tried on a watch yet, and a failed install may not be recoverable. Read the same document first.

## Decode a phone capture

`decode-trace` reads a PacketLogger `.pklg` capture of the official app and prints the frames on the five RIVAL channels, in capture order and with their direction. It does not use Bluetooth.

```sh
./target/release/wahoo-rival-cli decode-trace capture.pklg --json
```

Traffic of other devices in the capture is counted on stderr, never printed. When the phone skipped GATT discovery, the channels are unknown: pass `--map e019=0x0025` once per channel, using a map that an earlier capture printed. If two connections use those handles, the command stops and asks for `--connection`. A Wahoo trainer that has the same channels is not told apart from the watch.

A capture holds private data. Keep it out of the repository, `.gitignore` already skips the usual extensions.

## Protocol notes

See [docs/protocol.md](docs/protocol.md).

## Disclaimer

This project is not affiliated with, endorsed by or supported by Wahoo.
