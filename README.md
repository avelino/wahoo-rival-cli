# wahoo-rival-cli

Configure the Wahoo ELEMNT RIVAL without the Wahoo app, and put your own watch face on it.

Wahoo discontinued the RIVAL. I still like mine and still use it, but I missed a few things, a different watch face being one of them. So I reverse engineered the Bluetooth protocol and the update package. Everything runs on your computer, no account and no cloud.

<img src="docs/images/classic-on-watch.jpg" width="400" alt="The classic face running on an ELEMNT RIVAL">

## Watch faces

These faces are in the repository, drawn here by `watchface preview` with the 64 colors of the watch:

| [classic](faces/classic) | [sport](faces/sport) | [minimal](faces/minimal) | [onyx](faces/onyx) |
| :---: | :---: | :---: | :---: |
| <img src="docs/images/classic.png" width="200" alt="Classic face, gold markers on navy"> | <img src="docs/images/sport.png" width="200" alt="Sport face, orange and white markers on black"> | <img src="docs/images/minimal.png" width="200" alt="Minimal face, thin white hands on black"> | <img src="docs/images/onyx.png" width="200" alt="Onyx face, gold hands and a gold date window on black"> |
| installed on a watch | preview only | preview only | preview only |

The watch adds the date, the second hand and the widgets on top. Colors look duller on the real display, as in the photo. See [Custom watch faces](#custom-watch-faces) to make or install one.

## Status

| Feature | State |
| --- | --- |
| Read device information, battery and settings | works |
| Change watch face, accent color, light mode, notification badge and five widgets | works, each write was read back from the watch |
| Preview a custom face | works, offline |
| Install a custom face | worked on one watch, read the risk below |

Tested on one ELEMNT RIVAL, hardware revision 6 and firmware 1.57.8. Over Bluetooth, the CLI only writes fields that were seen in a capture of the official app.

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

## Custom watch faces

A custom face replaces the images of Utility Analog. The firmware code stays the same.

To make one, copy a folder from [faces](faces) and edit its four PNG files, keeping their sizes. Then check the images and draw the face, offline:

```sh
wahoo-rival-cli watchface preview faces/classic --time 10:10 --out classic.png
```

To install it, `watchface build` puts the images in a copy of the official 1.57.8 update package. There is a copy in [firmware](firmware):

```sh
unzip firmware/RNNR_HW06_1.57.8.zip -d official
wahoo-rival-cli watchface build --package official/update --face faces/classic --images-version 1.0.24 --out new-update
```

You copy the result to the watch over USB and start the update on the watch. The CLI never does that part.

**A failed install may not be recoverable.** If it is interrupted, the watch can lose its images, and the way back was not tested. Read [docs/watch-faces.md](docs/watch-faces.md) before you install anything. It has the image format, the steps and the rescue package.

## Decode a phone capture

`decode-trace` reads a PacketLogger `.pklg` capture of the official app and prints the frames on the five RIVAL channels, in capture order and with their direction. It does not use Bluetooth.

```sh
./target/release/wahoo-rival-cli decode-trace capture.pklg --json
```

Traffic of other devices in the capture is counted on stderr, never printed. When the phone skipped GATT discovery, the channels are unknown: pass `--map e019=0x0025` once per channel, using a map that an earlier capture printed. If two connections use those handles, the command stops and asks for `--connection`. A Wahoo trainer that has the same channels is not told apart from the watch.

A capture holds private data. Keep it out of the repository, `.gitignore` already skips the usual extensions.

## Documentation

- [docs/protocol.md](docs/protocol.md): the Bluetooth protocol
- [docs/watch-faces.md](docs/watch-faces.md): the face images, the update package and how the watch installs it

## Disclaimer

This project is not affiliated with, endorsed by or supported by Wahoo. The file in [firmware](firmware) belongs to Wahoo and is not covered by the license of this project.
