//! Deterministic generator for compact embedded Sample Projects Gallery JPEG thumbnails (`M144`).
//!
//! Downscales every `docs/images/samples/<slug>/thumb.png` referenced by `SAMPLE_CATALOG`
//! to exact `320x198` baseline JPEG (`Q82`) under `crates/chip-gui/assets/sample_thumbs/<slug>.jpg`.
//!
//! Run from the repository root:
//! `cargo run --locked -p chip-gui --example generate_sample_thumbs`

#![deny(unsafe_code)]

use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

use chip_gui::panels::welcome_gallery::SAMPLE_CATALOG;
use image::{ColorType, codecs::jpeg::JpegEncoder, imageops::FilterType};

const THUMB_WIDTH: u32 = 320;
const THUMB_HEIGHT: u32 = 198;
const JPEG_QUALITY: u8 = 82;

fn repo_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .map_err(|e| format!("failed to resolve repo root: {e}"))
}

fn generate_one(src_png: &Path, dst_jpg: &Path) -> Result<usize, String> {
    let img =
        image::open(src_png).map_err(|e| format!("failed to open {}: {e}", src_png.display()))?;
    let resized = img
        .resize_exact(THUMB_WIDTH, THUMB_HEIGHT, FilterType::Lanczos3)
        .to_rgb8();

    let mut out_bytes = Vec::with_capacity(16 * 1024);
    let mut encoder = JpegEncoder::new_with_quality(Cursor::new(&mut out_bytes), JPEG_QUALITY);
    encoder
        .encode(
            resized.as_raw(),
            THUMB_WIDTH,
            THUMB_HEIGHT,
            ColorType::Rgb8.into(),
        )
        .map_err(|e| format!("failed to encode JPEG for {}: {e}", dst_jpg.display()))?;

    fs::write(dst_jpg, &out_bytes)
        .map_err(|e| format!("failed to write {}: {e}", dst_jpg.display()))?;
    Ok(out_bytes.len())
}

fn run() -> Result<(), String> {
    let root = repo_root()?;
    let src_root = root.join("docs/images/samples");
    let dst_root = root.join("crates/chip-gui/assets/sample_thumbs");
    fs::create_dir_all(&dst_root)
        .map_err(|e| format!("failed to create {}: {e}", dst_root.display()))?;

    let mut total_bytes = 0usize;
    let mut count = 0usize;
    for spec in SAMPLE_CATALOG {
        let slug = spec.id.cli_slug();
        let src_png = src_root.join(slug).join("thumb.png");
        let dst_jpg = dst_root.join(format!("{slug}.jpg"));
        let len = generate_one(&src_png, &dst_jpg)?;
        total_bytes += len;
        count += 1;
        println!("  {slug:<30} -> {:>6} bytes", len);
    }

    println!(
        "Generated {count} sample thumbnails ({THUMB_WIDTH}x{THUMB_HEIGHT}, JPEG Q{JPEG_QUALITY}) in {} ({:.1} KB total).",
        dst_root.display(),
        total_bytes as f64 / 1024.0
    );
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
