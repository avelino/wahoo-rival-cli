# Watch faces

How the RIVAL draws its analog faces, what an image needs to fit, and how the watch installs images. This comes from static analysis of firmware 1.57.8 and 1.1.41. Two images installs worked on one ELEMNT RIVAL with hardware revision 6 and firmware 1.57.8: the official images under a new version, then `faces/classic`. An interrupted install and the way back from it were not tried.

The CLI prepares files on the computer. It never copies them to the watch.

## Images

The faces are code in the firmware. The parts that can be replaced are PNG files:

| File | Size | Use |
| --- | --- | --- |
| `uaback.png` | 240x240 | Utility Analog, background |
| `ua-hour.png` | 16x80 | Utility Analog, hour hand |
| `ua-min.png` | 16x118 | Utility Analog, minute hand |
| `ua-cap.png` | 24x24 | Utility Analog, cap over the hands |
| `sa-hour.png` | 12x80 | Simple Analog, hour hand |
| `sa-min.png` | 12x119 | Simple Analog, minute hand |

`watchface preview` covers the four `ua` files. The digital faces use no images.

- PNG must be 8-bit RGBA. The firmware does not convert other formats.
- The watch keeps two bits per channel, alpha included. Each value is cut, not rounded: 0 to 63 becomes 0, 64 to 127 becomes 85, 128 to 191 becomes 170, the rest becomes 255. That gives 64 colors.
- Hands are drawn pointing at 12. They turn around the center of the display, which is at (120, 120).
- The firmware creates the background, the minute hand, the hour hand, the second hand and the cap, in this order.
- The second hand, the date and the widgets are drawn by the firmware, over the background. With all widgets off, the date covers the mark at 3.

## What the preview assumes

- The pivot of a hand is the middle of its bottom edge.
- The hour hand moves with the minutes.
- Partly transparent pixels are blended linearly. Fully opaque or fully transparent pixels avoid the question.
- The display starts black.

## Update package

The official 1.57.8 package for hardware revision 6 is public. Its address is in the [manifest](https://bolt.wahoofitness.com/rnnr_hw06/version.json) that Wahoo publishes. An unmodified copy is in [firmware](../firmware), in case the download goes away. To check a copy from anywhere else:

```
file    RNNR_HW06_1.57.8.zip
size    7134589 bytes
sha256  2c44a84697e26a0f8e1f6ae5d91fb9695e9306aa55cdc83688779aca256682f9
```

The zip has an `update` folder with one folder per component and these files:

- `package.bin`: `format:u32` (3), `hardware:u32` (6), 4 unused bytes, then 14 records of `major:u16 minor:u16 patch:u16 pad:u16 crc32:u32 length:u32`, little endian. The order is package, MediaTek application, four GNSS files, nRF52 bootloader, nRF52 application, Epson application, Epson header, font list, fonts, image list, images.
- `package.crc32`: CRC-32 of `package.bin` and its length, both `u32`.

The `fonts` and `images` records cover every file of the matching `file_list.txt`, joined in list order. There is no signature.

`watchface build` starts from that package and changes only the images and the images record:

```sh
wahoo-rival-cli watchface build --package update --face faces/classic --images-version 1.0.24 --out new-update
```

## Install steps

These are the steps that worked, on hardware revision 6 with firmware 1.57.8. Charge the watch and sync your workouts first.

1. Build a rescue package and keep it: no `--face`, and an images version that was never used, such as 1.0.99.
2. Build the package with your face, with an images version that differs from the installed one. Firmware 1.57.8 comes with 1.0.22.
3. Connect the watch over USB and back up its `update` folder.
4. Delete `update/package.crc32` on the watch, copy the new files, then copy the new `package.crc32` last. On macOS, delete the `._*` files it leaves in `update`.
5. Compare the folder on the watch with the one you built, then eject the disk and unplug the cable.
6. Select "Update now" in the settings menu of the watch. Leave it alone until it restarts and shows the time.
7. Select Utility Analog with `watchface set utility-analog` and `config sync`.

## How the watch installs it

- The package goes in `/update` on the USB disk. The watch checks it after the disk is ejected, then offers "Update now". It restarts once at the end. One missing or wrong file rejects the whole package.
- A component is installed when its version differs from the installed one, older versions included. A package from another release would replace the firmware, so `watchface build` accepts only the official 1.57.8.
- An images install sends all 43 images to the display chip again, whichever changed.
- The new version is stored at the end, even when an image failed. If the upload is cut before that, the images are hidden and the old version is still reported. A package with that same version is then skipped.

That is why the rescue package needs a version that was never used. It should put the official images back in both cases, but it was not tried.

It is not known whether the watch still opens its USB disk with the images missing. Every way back depends on that.
