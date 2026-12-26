# Protocol notes

## Goal and current status

The goal is to configure the Wahoo ELEMNT RIVAL (codename RNNR) locally over BLE. The watch runs an embedded RTOS on a MediaTek ARM Cortex-M SoC and its configuration protocol is not publicly documented.

v0.1 is read-only: it discovers the device, reads characteristics and listens to notifications. The GATT map below is confirmed on a real ELEMNT RIVAL with Hardware Revision `6` and Firmware Revision `1.57.8`. Other revisions may differ.

## Confirmed GATT map

ELEMNT RIVAL, hardware revision 6, firmware 1.57.8. CCCD is `0x2902` (`00002902-0000-1000-8000-00805f9b34fb`).

| Service | Characteristic | Properties | Descriptors | Observed value or meaning |
| --- | --- | --- | --- | --- |
| `0x180A` Device Information | `0x2A25` Serial Number String | READ | none | redacted |
| `0x180A` | `0x2A26` Firmware Revision String | READ | none | `1.57.8` |
| `0x180A` | `0x2A27` Hardware Revision String | READ | none | `6` |
| `0x180A` | `0x2A29` Manufacturer Name String | READ | none | `Wahoo Fitness` |
| `0x180D` Heart Rate | `0x2A37` Heart Rate Measurement | NOTIFY | CCCD | heart rate |
| `0x180D` | `0x2A38` Body Sensor Location | READ | none | `0x02`, Wrist |
| `0x180F` Battery Service | `0x2A19` Battery Level | READ, NOTIFY | CCCD | 1 byte, uint8 percentage |
| `0x1814` Running Speed and Cadence | `0x2A53` RSC Measurement | NOTIFY | CCCD | running speed and cadence |
| `0x1814` | `0x2A54` RSC Feature | READ | none | 2 bytes, `0x0000` |
| `a026ee06` Wahoo ELEMNT RIVAL vendor | `a026e019` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | role unknown |
| `a026ee06` | `a026e01c` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | role unknown |
| `a026ee06` | `a026e022` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | role unknown |
| `a026ee06` | `a026e023` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | role unknown |
| `a026ee06` | `a026e036` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | role unknown |

The `a026` UUIDs use the Wahoo base shown under [Wahoo vendor UUIDs](#wahoo-vendor-uuids).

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

All of them share the base `xxxxxxxx-0a7d-4ab3-97fa-f1500f9feb8b`. Apart from `a026ee06`, which is in the [confirmed map](#confirmed-gatt-map), they were published for Wahoo trainers and fans and are **not confirmed on the RIVAL**. The CLI labels any other UUID with this suffix as `Wahoo vendor (unknown)`.

| Service | Characteristics | Seen on | Source |
| --- | --- | --- | --- |
| `a026ee01` | `a026e002`, `a026e004` | KICKR SNAP, HEADWIND. Also labelled "Wahoo KICKR / ELEMNT Cycling Sensor" | cyclepower, motivation, bluewind, rfwatch |
| `a026ee03` | `a026e00a` | KICKR SNAP | GATT dump |
| not stated | `a026e005` | Wahoo trainer control | GoldenCheetah, incyclist |
| `a026ee0b` | `a026e037` | KICKR SNAP. Called "Wahoo advanced FTMS" | GATT dump, incyclist |
| `a026ee06` | `a026e023` | KICKR SNAP. Confirmed on RIVAL with four more channels | GATT dump, RIVAL dump |
| `a026ee07` | not stated | "Wahoo Fitness Trainer Control" | rfwatch |
| `a026ee0c` | `a026e038` | HEADWIND | bluewind |

Firmware context only: the RIVAL update package (`fw.rom` with a MediaTek FOTA header) is described in [this gist](https://gist.github.com/Intyre/d72fc40df079611ed78a4d8c18e45858). It has no GATT UUIDs.

## What is unknown

- The role of each ee06 channel: `e019`, `e01c`, `e022`, `e023` and `e036`.
- Which of them carry configuration.
- How frames are built and which opcodes exist.
- Whether writes require bonding.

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

The `value decoded` line for Battery Level and Body Sensor Location exists only in the text output.

## Capturing the phone app traffic

Capturing the official app talking to the watch is how each channel can be mapped.

- **iPhone, with macOS:** install the Bluetooth logging profile for iOS from Apple on the iPhone, connect it to the Mac by USB and record with PacketLogger, part of Additional Tools for Xcode.
- **Android:** enable the Bluetooth HCI snoop log in Developer options, reproduce the action and open the log in Wireshark.

Change one setting at a time (watch face, accent color, one widget) and diff the frames per channel. Captures can contain serial numbers and device identifiers, so redact them before sharing.

## Mapping plan

The first live dump is done and gave the [confirmed map](#confirmed-gatt-map). Next:

1. Capture the phone app traffic as described above.
2. Change one setting at a time and diff the frames on each ee06 channel.
3. Document the framing and the role of each channel.
4. Only then design write commands.

## References

- [Bluetooth SIG Assigned Numbers](https://www.bluetooth.com/specifications/assigned-numbers/)
- [cyclepower](https://github.com/ddimmich/cyclepower), README GATT dump
- [motivation](https://github.com/laplante-sean/motivation), README dump
- [bluewind](https://github.com/octopusx/bluewind), `headwind/spec.py`
- [rfwatch](https://github.com/plusmalias/rfwatch), `core/src/main/resources/devices/uuid128.tsv`
- [GoldenCheetah](https://github.com/GoldenCheetah/GoldenCheetah), `src/Train/BT40Device.cpp`
- [incyclist/devices](https://github.com/incyclist/devices), `src/ble/wahoo/consts.ts`
- [RIVAL firmware package gist](https://gist.github.com/Intyre/d72fc40df079611ed78a4d8c18e45858)
