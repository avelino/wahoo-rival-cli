# Watch faces

How the RIVAL draws its analog faces, and what an image needs to fit. This comes from static analysis of firmware 1.1.41, the only version available so far. The watch it was compared with runs 1.57.8, so check it again before installing anything.

The CLI cannot install a face. `watchface preview` works offline.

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

## Installing

Not supported. The firmware installs images through the same update package that carries the rest of the firmware, and it installs any component whose version differs from the installed one, older versions included. A wrong package could downgrade the watch.
