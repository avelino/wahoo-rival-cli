# Protocol notes

## Goal and current status

The goal is to configure the Wahoo ELEMNT RIVAL (codename RNNR) locally over BLE. The watch runs an embedded RTOS on a MediaTek ARM Cortex-M SoC and its configuration protocol is not publicly documented.

v0.1 is read-only: it discovers the device, reads characteristics and listens to notifications. Nothing here has been checked against a real RIVAL yet.

## Standard GATT services

Source: [Bluetooth SIG Assigned Numbers](https://www.bluetooth.com/specifications/assigned-numbers/).

| Service | Characteristics |
| --- | --- |
| `0x180A` Device Information | `0x2A23` System ID, `0x2A24` Model Number String, `0x2A25` Serial Number String, `0x2A26` Firmware Revision String, `0x2A27` Hardware Revision String, `0x2A28` Software Revision String, `0x2A29` Manufacturer Name String, `0x2A50` PnP ID |
| `0x180F` Battery Service | `0x2A19` Battery Level |
| `0x180D` Heart Rate | `0x2A37` Heart Rate Measurement, `0x2A38` Body Sensor Location |
| `0x1814` Running Speed and Cadence | `0x2A53` RSC Measurement, `0x2A54` RSC Feature |
| `0x1805` Current Time Service | `0x2A2B` Current Time |

Descriptors: `0x2901` Characteristic User Description, `0x2902` Client Characteristic Configuration.

## Wahoo vendor UUIDs

All of them share the base `xxxxxxxx-0a7d-4ab3-97fa-f1500f9feb8b`. They were published for Wahoo trainers and fans and are **not confirmed on the RIVAL**. The CLI labels any other UUID with this suffix as `Wahoo vendor (unknown)`.

| Service | Characteristics | Seen on (not confirmed on RIVAL) | Source |
| --- | --- | --- | --- |
| `a026ee01` | `a026e002`, `a026e004` | KICKR SNAP, HEADWIND. Also labelled "Wahoo KICKR / ELEMNT Cycling Sensor" | cyclepower, motivation, bluewind, rfwatch |
| `a026ee03` | `a026e00a` | KICKR SNAP | GATT dump |
| not stated | `a026e005` | Wahoo trainer control | GoldenCheetah, incyclist |
| `a026ee0b` | `a026e037` | KICKR SNAP. Called "Wahoo advanced FTMS" | GATT dump, incyclist |
| `a026ee06` | `a026e023` | KICKR SNAP | GATT dump |
| `a026ee07` | not stated | "Wahoo Fitness Trainer Control" | rfwatch |
| `a026ee0c` | `a026e038` | HEADWIND | bluewind |

Firmware context only: the RIVAL update package (`fw.rom` with a MediaTek FOTA header) is described in [this gist](https://gist.github.com/Intyre/d72fc40df079611ed78a4d8c18e45858). It has no GATT UUIDs.

## What is unknown

- Which characteristics the RIVAL uses for configuration.
- How commands are framed.
- Whether bonding is required.

## JSON schema of `inspect --out`

`inspect --json` prints the same document. Every key is always present; optional ones are `null`. UUIDs are lowercase hyphenated 128-bit strings. `schema_version` changes when the shape does.

| Field | Type | Notes |
| --- | --- | --- |
| `schema_version` | integer | `1` |
| `timestamp` | string | RFC 3339 local time with milliseconds |
| `device.name` | string or null | Advertised or GAP name |
| `device.id` | string | Platform identifier, a CoreBluetooth UUID on macOS |
| `read_performed` | boolean | `true` with `--read` |
| `services[]` | array | |
| `services[].uuid` | string | |
| `services[].name` | string or null | Known label |
| `services[].kind` | string | `standard`, `wahoo_vendor` or `unknown` |
| `services[].primary` | boolean | |
| `services[].characteristics[]` | array | |
| `...characteristics[].uuid` | string | |
| `...characteristics[].name` | string or null | |
| `...characteristics[].kind` | string | Same values as services |
| `...characteristics[].properties` | array of strings | `BROADCAST`, `READ`, `WRITE_WITHOUT_RESPONSE`, `WRITE`, `NOTIFY`, `INDICATE`, `AUTHENTICATED_SIGNED_WRITES`, `EXTENDED_PROPERTIES` |
| `...characteristics[].descriptors[]` | array | |
| `...descriptors[].uuid` | string | |
| `...descriptors[].name` | string or null | |
| `...characteristics[].value` | object or null | `null` when not read or the read failed |
| `...value.hex` | string | Lowercase hex |
| `...value.utf8` | string or null | Only for printable text, trailing NULs removed |
| `...characteristics[].read_error` | string or null | |

## Mapping plan after the first live dump

1. Run `scan --all`, `info`, `inspect --read --json --out rival-gatt.json` and `monitor`.
2. Compare the vendor services with the table above.
3. Capture the phone app traffic with the Bluetooth HCI snoop log on Android and open it in Wireshark.
4. Change one setting at a time and diff the frames.
5. Only then design write commands.

## References

- [Bluetooth SIG Assigned Numbers](https://www.bluetooth.com/specifications/assigned-numbers/)
- [cyclepower](https://github.com/ddimmich/cyclepower), README GATT dump
- [motivation](https://github.com/laplante-sean/motivation), README dump
- [bluewind](https://github.com/octopusx/bluewind), `headwind/spec.py`
- [rfwatch](https://github.com/plusmalias/rfwatch), `core/src/main/resources/devices/uuid128.tsv`
- [GoldenCheetah](https://github.com/GoldenCheetah/GoldenCheetah), `src/Train/BT40Device.cpp`
- [incyclist/devices](https://github.com/incyclist/devices), `src/ble/wahoo/consts.ts`
- [RIVAL firmware package gist](https://gist.github.com/Intyre/d72fc40df079611ed78a4d8c18e45858)
