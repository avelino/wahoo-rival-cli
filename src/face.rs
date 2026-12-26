//! Custom images of the Utility Analog face: checks and an offline preview.
//!
//! Sizes, pixel format and layout come from firmware 1.1.41, see
//! `docs/watch-faces.md`.

use std::fs::File;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

/// Width and height of the display.
pub const DISPLAY: usize = 240;
const CENTER: f32 = DISPLAY as f32 / 2.0;

const BACKGROUND: Part = Part::new("uaback.png", 240, 240);
const HOUR: Part = Part::new("ua-hour.png", 16, 80);
const MINUTE: Part = Part::new("ua-min.png", 16, 118);
const CAP: Part = Part::new("ua-cap.png", 24, 24);

type Rgb = [u8; 3];
type Rgba = [u8; 4];

#[derive(Debug, Clone, Copy)]
struct Part {
    file: &'static str,
    width: usize,
    height: usize,
}

impl Part {
    const fn new(file: &'static str, width: usize, height: usize) -> Self {
        Self {
            file,
            width,
            height,
        }
    }
}

#[derive(Debug)]
struct Image {
    width: usize,
    height: usize,
    pixels: Vec<Rgba>,
}

#[derive(Debug)]
pub struct Face {
    background: Image,
    hour: Image,
    minute: Image,
    cap: Image,
}

/// What the watch will not show as drawn.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Loss {
    /// Visible pixels whose color is not one of the 64 of the watch.
    pub recolored: usize,
    /// Pixels that stay partly transparent, whose blending is an estimate.
    pub translucent: usize,
}

impl Face {
    /// Loads the four images, or reports every image that does not fit.
    pub fn load(dir: &Path) -> Result<Self> {
        let mut problems = Vec::new();
        let mut load = |part: Part| {
            read_image(&dir.join(part.file), part)
                .map_err(|err| problems.push(format!("  {}: {err:#}", part.file)))
                .ok()
        };
        let images = (load(BACKGROUND), load(HOUR), load(MINUTE), load(CAP));
        let (Some(background), Some(hour), Some(minute), Some(cap)) = images else {
            bail!(
                "{} is not a valid face\n{}",
                dir.display(),
                problems.join("\n")
            );
        };
        Ok(Self {
            background,
            hour,
            minute,
            cap,
        })
    }

    pub fn loss(&self) -> Loss {
        let mut loss = Loss::default();
        for image in [&self.background, &self.hour, &self.minute, &self.cap] {
            for &[r, g, b, a] in &image.pixels {
                let alpha = quantize(a);
                let changed = [r, g, b].iter().any(|&value| quantize(value) != value);
                loss.recolored += usize::from(alpha > 0 && changed);
                loss.translucent += usize::from(alpha > 0 && alpha < 255);
            }
        }
        loss
    }

    /// The display at a time of day, row by row.
    pub fn render(&self, hour: u32, minute: u32) -> Vec<Rgb> {
        let minutes = (hour % 12 * 60 + minute) as f32;
        let mut display = vec![[0; 3]; DISPLAY * DISPLAY];
        let mut draw = |image: &Image, pivot: (f32, f32), degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            for (i, below) in display.iter_mut().enumerate() {
                let x = (i % DISPLAY) as f32 + 0.5 - CENTER;
                let y = (i / DISPLAY) as f32 + 0.5 - CENTER;
                let source = (x * cos + y * sin + pivot.0, y * cos - x * sin + pivot.1);
                if let Some(pixel) = image.at(source) {
                    *below = blend(pixel, *below);
                }
            }
        };
        // Same order as the firmware. Hands turn around the middle of their base.
        draw(&self.background, self.background.middle(), 0.0);
        draw(&self.minute, self.minute.base(), minute as f32 * 6.0);
        draw(&self.hour, self.hour.base(), minutes * 0.5);
        draw(&self.cap, self.cap.middle(), 0.0);
        display
    }
}

impl Image {
    fn at(&self, (x, y): (f32, f32)) -> Option<Rgba> {
        let (x, y) = (x.floor(), y.floor());
        let inside = x >= 0.0 && y >= 0.0 && x < self.width as f32 && y < self.height as f32;
        inside.then(|| self.pixels[y as usize * self.width + x as usize])
    }

    fn middle(&self) -> (f32, f32) {
        (self.width as f32 / 2.0, self.height as f32 / 2.0)
    }

    fn base(&self) -> (f32, f32) {
        (self.width as f32 / 2.0, self.height as f32)
    }
}

/// The image files a face is made of.
pub fn files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    [BACKGROUND, HOUR, MINUTE, CAP]
        .into_iter()
        .map(move |part| dir.join(part.file))
}

/// Checks the header before reading any pixel, so the size is bounded.
fn read_image(path: &Path, part: Part) -> Result<Image> {
    let file = File::open(path).context("cannot open")?;
    let mut reader = png::Decoder::new(BufReader::new(file))
        .read_info()
        .context("cannot read as PNG")?;
    let info = reader.info();
    let (width, height) = (info.width as usize, info.height as usize);
    ensure!(
        (width, height) == (part.width, part.height),
        "is {width}x{height}, must be {}x{}",
        part.width,
        part.height
    );
    ensure!(
        info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight,
        "must be 8-bit RGBA, the watch does not convert other formats"
    );
    let mut bytes = vec![0; width * height * 4];
    reader
        .next_frame(&mut bytes)
        .context("cannot read the pixels")?;
    let (pixels, _) = bytes.as_chunks::<4>();
    Ok(Image {
        width,
        height,
        pixels: pixels.to_vec(),
    })
}

/// The value the watch keeps: two bits per channel, cut, not rounded.
fn quantize(value: u8) -> u8 {
    (value >> 6) * 85
}

fn blend([r, g, b, a]: Rgba, below: Rgb) -> Rgb {
    let alpha = u16::from(quantize(a));
    let mix = |above: u8, below: u8| {
        let sum = u16::from(quantize(above)) * alpha + u16::from(below) * (255 - alpha);
        quantize((sum / 255) as u8)
    };
    [mix(r, below[0]), mix(g, below[1]), mix(b, below[2])]
}

/// Writes the display as a PNG, enlarged, with what is outside the round
/// screen transparent.
pub fn write_png(out: impl Write, display: &[Rgb], scale: usize) -> Result<()> {
    let side = DISPLAY * scale;
    let mut bytes = Vec::with_capacity(side * side * 4);
    for i in 0..side * side {
        let (x, y) = (i % side / scale, i / side / scale);
        let [r, g, b] = display[y * DISPLAY + x];
        let distance = (x as f32 + 0.5 - CENTER).hypot(y as f32 + 0.5 - CENTER);
        bytes.extend(if distance <= CENTER {
            [r, g, b, 255]
        } else {
            [0; 4]
        });
    }
    let mut encoder = png::Encoder::new(out, side as u32, side as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&bytes)?;
    writer.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = [255, 0, 0, 255];
    const GREEN: Rgba = [0, 255, 0, 255];
    const BLUE: Rgba = [0, 0, 255, 255];
    const WHITE: Rgba = [255, 255, 255, 255];
    const CLEAR: Rgba = [0; 4];

    fn image(part: Part, color: Rgba) -> Image {
        Image {
            width: part.width,
            height: part.height,
            pixels: vec![color; part.width * part.height],
        }
    }

    fn face() -> Face {
        Face {
            background: image(BACKGROUND, BLUE),
            hour: image(HOUR, RED),
            minute: image(MINUTE, GREEN),
            cap: image(CAP, WHITE),
        }
    }

    fn at(display: &[Rgb], x: usize, y: usize) -> Rgb {
        display[y * DISPLAY + x]
    }

    fn encode(path: &Path, width: u32, height: u32, color: png::ColorType) {
        let file = File::create(path).expect("create");
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let len = width as usize * height as usize * color.samples();
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(&vec![255; len]).expect("pixels");
    }

    /// A folder with four valid images, removed on drop.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("rival-face-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("create folder");
            for part in [BACKGROUND, HOUR, MINUTE, CAP] {
                let (width, height) = (part.width as u32, part.height as u32);
                encode(&dir.join(part.file), width, height, png::ColorType::Rgba);
            }
            Self(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn colors_are_cut_to_two_bits() {
        let cases = [
            (0, 0),
            (63, 0),
            (64, 85),
            (127, 85),
            (128, 170),
            (191, 170),
            (192, 255),
            (255, 255),
        ];
        for (input, expected) in cases {
            assert_eq!(quantize(input), expected, "{input}");
        }
    }

    #[test]
    fn hands_point_at_the_time() {
        let display = face().render(3, 0);
        assert_eq!(at(&display, 120, 10), [0, 255, 0], "minute hand up");
        assert_eq!(at(&display, 190, 120), [255, 0, 0], "hour hand right");
        assert_eq!(at(&display, 50, 120), [0, 0, 255], "nothing left");
        assert_eq!(at(&display, 120, 190), [0, 0, 255], "nothing down");

        let display = face().render(18, 15);
        assert_eq!(at(&display, 230, 120), [0, 255, 0], "minute hand right");
        assert_eq!(
            at(&display, 115, 190),
            [255, 0, 0],
            "hour hand just past six"
        );
        assert_eq!(at(&display, 120, 50), [0, 0, 255], "nothing up");
    }

    #[test]
    fn cap_covers_hour_hand_which_covers_minute_hand() {
        let display = face().render(0, 0);
        assert_eq!(at(&display, 120, 120), [255; 3]);
        assert_eq!(at(&display, 120, 60), [255, 0, 0]);
        assert_eq!(at(&display, 120, 20), [0, 255, 0]);
    }

    #[test]
    fn transparent_pixels_show_what_is_below_and_blends_stay_in_palette() {
        let mut face = face();
        face.background = image(BACKGROUND, CLEAR);
        assert_eq!(at(&face.render(0, 0), 60, 60), [0; 3], "black display");

        face.background = image(BACKGROUND, WHITE);
        face.cap = image(CAP, [0, 0, 0, 128]);
        face.hour = image(HOUR, CLEAR);
        face.minute = image(MINUTE, CLEAR);
        assert_eq!(at(&face.render(0, 0), 120, 120), [85; 3]);
    }

    #[test]
    fn loss_counts_only_visible_pixels() {
        assert_eq!(face().loss(), Loss::default());
        let mut face = face();
        face.cap.pixels[0] = [200, 0, 0, 255];
        face.cap.pixels[1] = [200, 0, 0, 10];
        face.cap.pixels[2] = [255, 0, 0, 128];
        let expected = Loss {
            recolored: 1,
            translucent: 1,
        };
        assert_eq!(face.loss(), expected);
    }

    #[test]
    fn loads_a_valid_folder() {
        let folder = Folder::new("valid");
        let face = Face::load(&folder.0).expect("valid face");
        assert_eq!(at(&face.render(0, 0), 60, 60), [255; 3]);
    }

    #[test]
    fn bundled_faces_show_as_drawn() {
        let faces = Path::new(env!("CARGO_MANIFEST_DIR")).join("faces");
        for name in ["minimal", "sport", "classic"] {
            let face = Face::load(&faces.join(name)).expect(name);
            assert_eq!(face.loss(), Loss::default(), "{name}");
        }
    }

    #[test]
    fn reports_every_bad_image_at_once() {
        let folder = Folder::new("bad");
        let path = |part: Part| folder.0.join(part.file);
        encode(&path(HOUR), 16, 81, png::ColorType::Rgba);
        encode(&path(MINUTE), 16, 118, png::ColorType::Rgb);
        std::fs::write(path(BACKGROUND), b"not a png").expect("write");
        std::fs::remove_file(path(CAP)).expect("remove");
        let message = format!("{:#}", Face::load(&folder.0).expect_err("bad face"));
        for expected in [
            "uaback.png: ",
            "ua-hour.png: is 16x81, must be 16x80",
            "ua-min.png: must be 8-bit RGBA",
            "ua-cap.png: ",
        ] {
            assert!(
                message.contains(expected),
                "{expected} missing in {message}"
            );
        }
    }

    #[test]
    fn rejects_a_truncated_image() {
        let folder = Folder::new("truncated");
        let path = folder.0.join(BACKGROUND.file);
        let bytes = std::fs::read(&path).expect("read");
        std::fs::write(&path, &bytes[..bytes.len() / 2]).expect("write");
        assert!(Face::load(&folder.0).is_err());
    }

    #[test]
    fn png_is_scaled_and_round() {
        let display = face().render(0, 0);
        let mut bytes = Vec::new();
        write_png(&mut bytes, &display, 2).expect("encode");
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().expect("info");
        let mut pixels = vec![0; reader.output_buffer_size().expect("size")];
        let info = reader.next_frame(&mut pixels).expect("frame");
        assert_eq!((info.width, info.height), (480, 480));
        let pixel = |x: usize, y: usize| pixels[(y * 480 + x) * 4..][..4].to_vec();
        assert_eq!(pixel(0, 0), CLEAR);
        assert_eq!(pixel(240, 240), WHITE);
        assert_eq!(pixel(241, 41), GREEN);
        assert_eq!(pixel(100, 240), BLUE);
    }
}
