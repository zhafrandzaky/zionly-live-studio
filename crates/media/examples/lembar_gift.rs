//! Membuat halaman berisi semua gambar gift untuk diperiksa berdampingan.
//!
//! `cargo run -p zionly-media --example lembar_gift -- <folder>`, lalu buka `index.html` di folder itu.
use anyhow::{Context, Result};
use std::collections::HashSet;
use std::fmt::Write;
use zionly_media::gifts;

const NAMES: &str = include_str!("../tests/data/nama-gift.txt");

fn main() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).context("Tulis folder tujuan.")?);
    std::fs::create_dir_all(&dir)?;
    let mut page = String::from(
        "<!doctype html><meta charset=utf-8><title>Gambar gift</title><style>\
         body{margin:16px;background:#232C33;color:#C9D4DC;font:12px sans-serif;display:grid;gap:14px 8px;\
         grid-template-columns:repeat(auto-fill,112px)}div{text-align:center}</style>",
    );
    let mut drawn = HashSet::new();
    for name in NAMES.lines() {
        let art = gifts::art(name);
        let file = format!("{}-{}", art.main, art.second.unwrap_or("saja"));
        if drawn.insert(art) {
            for size in [160, 24] {
                let f = art.draw(size).context("Gambar tidak bisa dibuat")?;
                let image = image::RgbaImage::from_raw(size, size, f.data.clone()).context("Ukuran gambar salah")?;
                image.save(dir.join(format!("{file}-{size}.png")))?;
            }
        }
        write!(page, "<div><img src=\"{file}-160.png\" width=80><img src=\"{file}-24.png\"><br>{name}</div>")?;
    }
    std::fs::write(dir.join("index.html"), page)?;
    println!("{} nama, {} gambar berbeda", NAMES.lines().count(), drawn.len());
    Ok(())
}
