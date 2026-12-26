use std::path::Path;

use anyhow::{Context, Result, ensure};
use chrono::Timelike;

use crate::cli::{BuildArgs, PreviewArgs};
use crate::face::{self, Face};
use crate::package::Package;

/// `package.crc32` of the only package whose installer was analysed.
const OFFICIAL_1_57_8: u32 = 0x0f86_814e;

pub fn preview(args: &PreviewArgs) -> Result<()> {
    let face = Face::load(&args.dir)?;
    ensure!(
        !is_input(&args.dir, &args.out),
        "{} is an image of the face, choose another --out",
        args.out.display()
    );
    let display = face.render(args.time.hour(), args.time.minute());
    let mut png = Vec::new();
    face::write_png(&mut png, &display, args.scale.into())?;
    std::fs::write(&args.out, png)
        .with_context(|| format!("cannot write {}", args.out.display()))?;

    println!("{}", args.out.display());
    let loss = face.loss();
    if loss.recolored > 0 {
        eprintln!(
            "note: {} pixels use colors outside the 64 of the watch, the preview shows the result",
            loss.recolored
        );
    }
    if loss.translucent > 0 {
        eprintln!(
            "note: {} pixels are partly transparent, how the watch blends them is an estimate",
            loss.translucent
        );
    }
    Ok(())
}

pub fn build(args: &BuildArgs) -> Result<()> {
    let mut package = Package::load(&args.package)?;
    ensure!(
        package.checksum() == OFFICIAL_1_57_8,
        "{} is not the official 1.57.8 package (it says {})",
        args.package.display(),
        package.version()
    );
    let images = match &args.face {
        Some(dir) => read_images(dir)?,
        None => Vec::new(),
    };
    package.replace_images(images, args.images_version)?;
    package.write(&args.out)?;
    ensure!(
        Package::load(&args.out)? == package,
        "{} was not written correctly, do not use it",
        args.out.display()
    );
    println!("{}", args.out.display());
    eprintln!(
        "package {} with images {}",
        package.version(),
        package.images_version()
    );
    Ok(())
}

fn read_images(dir: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    Face::load(dir)?;
    face::files(dir)
        .map(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let bytes =
                std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
            Ok((name.into_owned(), bytes))
        })
        .collect()
}

/// Compares real paths, so another spelling or a symlink is caught too.
fn is_input(dir: &Path, out: &Path) -> bool {
    let Ok(out) = out.canonicalize() else {
        return false;
    };
    face::files(dir).any(|file| file.canonicalize().is_ok_and(|file| file == out))
}
