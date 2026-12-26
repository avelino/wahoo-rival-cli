use std::path::Path;

use anyhow::{Context, Result, ensure};
use chrono::Timelike;

use crate::cli::PreviewArgs;
use crate::face::{self, Face};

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

/// Compares real paths, so another spelling or a symlink is caught too.
fn is_input(dir: &Path, out: &Path) -> bool {
    let Ok(out) = out.canonicalize() else {
        return false;
    };
    face::files(dir).any(|file| file.canonicalize().is_ok_and(|file| file == out))
}
