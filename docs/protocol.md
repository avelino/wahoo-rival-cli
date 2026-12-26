# Protocol notes

## Goal and current status

The goal is to configure the Wahoo ELEMNT RIVAL (codename RNNR) locally over BLE. The watch runs an embedded RTOS on a MediaTek ARM Cortex-M SoC and its configuration protocol is not publicly documented. What follows comes from captures of the official iPhone app.

The settings channel is decoded well enough to change the watch face, accent color, light mode, notification badge and five widgets. The GATT map below is confirmed on a real ELEMNT RIVAL with Hardware Revision `6` and Firmware Revision `1.57.8`. Other revisions may differ.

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
| `a026ee06` Wahoo ELEMNT RIVAL vendor | `a026e019` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | settings, see [Settings channel](#settings-channel-e019) |
| `a026ee06` | `a026e01c` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | unknown, see [Other channels](#other-channels) |
| `a026ee06` | `a026e022` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | unknown, see [Other channels](#other-channels) |
| `a026ee06` | `a026e023` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | workout summaries, probable |
| `a026ee06` | `a026e036` | WRITE_WITHOUT_RESPONSE, NOTIFY | CCCD | files |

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

## Settings channel e019

Integers are little endian. Every value below was seen in a capture. The app writes without response, in values of up to 182 bytes. No checksum was found. Writing from a Mac worked without pairing.

### Frames

| First byte | Layout | Meaning |
| --- | --- | --- |
| `15` | `15 seq index data` | Fragment of a message, more follow |
| `16` | `16 seq index data` | Last fragment |
| `17` | `17 seq index status` | Ack from the watch. `index` is the last fragment, status `00` is success |
| `18` | `18 00`, answered with `18 00 00` | Opens the session. The watch then sends all its settings |

The watch ignores `18 00` until all five channels of `ee06` have notifications enabled.

`index` starts at 0. The app increments `seq` per message. The watch uses 0 in the messages it starts.

### Messages

```
message   = kind:u8 section*
section   = count:u16 node*
node      = kind:u8 index:u16 count:u16 field* count:u16 timestamp*
field     = id:u16 length:u16 value
timestamp = id:u16 time:u32
```

`kind` was always 0. The app sends 12 sections and the watch 10. Section 0 holds the user profile and section 1 the watch. In both, node `ffff` holds the general settings. The other nodes of section 1 are workout profiles.

This grammar parses and rebuilds all 90 messages of the captures without a byte of difference.

### Changing a setting

The app sends one message with one field in section 1, node `ffff`. This one sets the accent color to red:

```
app   160900000000010000ffff01003b00010005 and 22 zero bytes
watch 17090000
watch 16000000010000ffff00000000010000ffff01003b00010005 and zero bytes
```

The ack took about 100 ms and the echo with the stored value about 500 ms.

### Known fields, section 1, node `ffff`

| Id | Length | Setting | Values |
| --- | --- | --- | --- |
| `0x39` | 214 | Watch face block | See below |
| `0x3b` | 1 | Accent color | 0 blue, 2 green, 3 yellow, 4 orange, 5 red, 6 purple, 7 gray |
| `0x61` | 1 | Light mode | 0 off, 1 on, 2 auto. Missing from the settings until it is changed once |

`0x39` is a list of nodes with the same layout as above. The app always writes the whole block.

| Node | Field | Meaning |
| --- | --- | --- |
| First | 1 | Watch face: 0 Utility Analog, 1 Simple Analog, 2 Utility Digital, 3 Simple Digital |
| First | 6 | Notification badge, 0 or 1 |
| Others | 1 | Widget: 1 world clock, 2 steps, 4 workout calories, 6 battery, 10 heart rate. 5, 7, 8 and 9 exist and were not tested |
| Others | 4 | Widget enabled, 0 or 1 |

The world clock node also carries the city code and the UTC offset in seconds.

## Other channels

- `e036`: files. The app sends `02 00000001 00`, a path such as `0:/daily` and `00 ff`. The watch answers with `.fit` and `.summary` file names in numbered fragments. The file names contain the watch name.
- `e023`: the app sends `02` and the watch answers with entries that contain workout names.
- `e01c`: the watch sends `00800000ffff` once per minute.
- `e022`: the app sends `02` and the watch answers `0200` and `0300`.

## What is unknown

- The role of `e01c` and `e022`.
- Most field ids. Some of them hold private data, such as location.
- What the watch does with an invalid value.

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

Capturing the official app talking to the watch is how the channels were mapped.

- **iPhone, with macOS:** install the Bluetooth logging profile for iOS from Apple on the iPhone, connect it to the Mac by USB and record with PacketLogger, part of Additional Tools for Xcode.
- **Android:** enable the Bluetooth HCI snoop log in Developer options, reproduce the action and open the log in Wireshark.

`pymobiledevice3 btlogger capture.pklg` writes the same format as PacketLogger and needs the same logging profile on the iPhone. `wahoo-rival-cli decode-trace capture.pklg` then prints the frames per channel. It does not read Android HCI snoop logs.

Change one setting at a time (watch face, accent color, one widget) and diff the frames per channel. Captures can contain serial numbers and device identifiers, so redact them before sharing.

## References

- [Bluetooth SIG Assigned Numbers](https://www.bluetooth.com/specifications/assigned-numbers/)
- [cyclepower](https://github.com/ddimmich/cyclepower), README GATT dump
- [motivation](https://github.com/laplante-sean/motivation), README dump
- [bluewind](https://github.com/octopusx/bluewind), `headwind/spec.py`
- [rfwatch](https://github.com/plusmalias/rfwatch), `core/src/main/resources/devices/uuid128.tsv`
- [GoldenCheetah](https://github.com/GoldenCheetah/GoldenCheetah), `src/Train/BT40Device.cpp`
- [incyclist/devices](https://github.com/incyclist/devices), `src/ble/wahoo/consts.ts`
- [RIVAL firmware package gist](https://gist.github.com/Intyre/d72fc40df079611ed78a4d8c18e45858)
