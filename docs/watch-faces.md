# Watch faces

How the RIVAL draws its analog faces, what an image needs to fit, and how the watch installs images. This comes from static analysis of firmware 1.57.8 and 1.1.41. None of it was tried on a watch yet.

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
- The second hand, the date and the widgets are drawn by the firmware, over the background.

## What the preview assumes

- The pivot of a hand is the middle of its bottom edge.
- The hour hand moves with the minutes.
- Partly transparent pixels are blended linearly. Fully opaque or fully transparent pixels avoid the question.
- The display starts black.

## Update package

The official 1.57.8 package for hardware revision 6 is public. Its address is in the [manifest](https://bolt.wahoofitness.com/rnnr_hw06/version.json) that Wahoo publishes. The zip has an `update` folder with one folder per component and these files:

- `package.bin`: `format:u32` (3), `hardware:u32` (6), 4 unused bytes, then 14 records of `major:u16 minor:u16 patch:u16 pad:u16 crc32:u32 length:u32`, little endian. The order is package, MediaTek application, four GNSS files, nRF52 bootloader, nRF52 application, Epson application, Epson header, font list, fonts, image list, images.
- `package.crc32`: CRC-32 of `package.bin` and its length, both `u32`.

The `fonts` and `images` records cover every file of the matching `file_list.txt`, joined in list order. There is no signature.

`watchface build` starts from that package and changes only the images and the images record:

```sh
wahoo-rival-cli watchface build --package update --face faces/classic --images-version 1.0.24 --out new-update
```

## How the watch installs it

- The package goes in `/update` on the USB disk. The watch checks it after the disk is ejected. One missing or wrong file rejects the whole package.
- A component is installed when its version differs from the installed one, older versions included. A package from another release would replace the firmware, so `watchface build` accepts only the official 1.57.8.
- An images install sends all 43 images to the display chip again, whichever changed.
- The new version is stored at the end, even when an image failed. If the upload is cut before that, the images are hidden and the old version is still reported. A package with that same version is then skipped.

So before the first install, build a rescue package: no `--face`, and an images version that was never used, such as 1.0.99. It puts the official images back in both cases.

It is not known whether the watch still opens its USB disk with the images missing. Every way back depends on that.
