//! Melihat hasil pemisahan latar pada satu gambar dan mengukur waktunya.
//!
//! `cargo run --release -p zionly-media --example lihat_latar -- masuk.png keluar.png [buram]`
use anyhow::{Context, Result};
use std::path::Path;
use std::time::Instant;
use zionly_domain::model::{Backdrop, BackdropMode, Look};
use zionly_media::{backdrop::Cutout, compose::prepare, frame::Frame};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output, rest @ ..] = &args[..] else { anyhow::bail!("tulis gambar masuk dan keluar") };
    let mode = if rest.is_empty() { BackdropMode::Remove } else { BackdropMode::Blur };
    let f = Frame::load(Path::new(input))?;
    let look = Look { backdrop: Some(Backdrop { mode, ..Backdrop::default() }), ..Look::default() };
    drop(Cutout::follow(None, &f)?);
    let rounds = 30;
    let (mut split, mut paint) = (0.0, 0.0);
    let mut out = None;
    for _ in 0..rounds {
        let t = Instant::now();
        let c = Cutout::follow(None, &f)?;
        split += t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        out = Some(prepare(&f, &look, 0, Some(&c.matte)));
        paint += t.elapsed().as_secs_f64() * 1000.0;
    }
    println!("{}x{}: kenali {:.1} ms, gambar {:.1} ms", f.w, f.h, split / rounds as f64, paint / rounds as f64);
    let out = out.context("kosong")?;
    image::save_buffer(output, &out.data, out.w as u32, out.h as u32, image::ColorType::Rgba8)?;
    Ok(())
}
