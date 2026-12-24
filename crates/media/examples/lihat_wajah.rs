//! Melihat efek wajah pada satu gambar dan mengukur waktunya. Tanpa pengaturan, semua contoh ditulis ke folder keluar.
//!
//! `cargo run --release -p zionly-media --example lihat_wajah -- masuk.png folder`
use anyhow::{Context, Result};
use std::path::Path;
use std::time::Instant;
use zionly_domain::model::{FaceLook, Look, Mask};
use zionly_media::{compose::prepare, face::Tracked, frame::Frame, retouch};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, folder] = &args[..] else { anyhow::bail!("tulis gambar masuk dan folder keluar") };
    let f = Frame::load(Path::new(input))?;
    let _ = Tracked::follow(None, &f)?;
    let t = Instant::now();
    let face = Tracked::follow(None, &f)?.face.context("wajah tidak ditemukan")?;
    println!(
        "mengenali {:.1} ms, lebar {:.0}, mata {:.2}, mulut {:.2}, menoleh {:.2}",
        ms(t),
        face.width(),
        face.openness(zionly_media::face::at::LEFT_EYE),
        face.mouth(),
        face.yaw()
    );
    let none = FaceLook { smooth: 0.0, glow: 0.0, ..FaceLook::default() };
    let mut all = vec![
        ("asli".to_owned(), none),
        ("halus".into(), FaceLook { smooth: 1.0, glow: 0.5, ..none }),
        ("bentuk".into(), FaceLook { slim: 1.0, eyes: 1.0, ..none }),
        ("riasan".into(), FaceLook { lips: 0.9, blush: 0.9, ..none }),
        ("samar".into(), FaceLook { hide: true, ..none }),
    ];
    all.extend(Mask::ALL.iter().skip(1).map(|m| (m.label().to_owned(), FaceLook { mask: *m, ..none })));
    for (name, look) in all {
        let t = Instant::now();
        let changed = retouch::retouch(&f, &face, &look);
        let edit = ms(t);
        let mut out = prepare(changed.as_ref().unwrap_or(&f), &Look::default(), 0, None);
        let t = Instant::now();
        retouch::wear(&mut out, &face, look.mask, 1.0);
        println!("{name}: ubah {edit:.1} ms, masker {:.1} ms", ms(t));
        image::save_buffer(Path::new(folder).join(format!("{name}.png")), &out.data, out.w as u32, out.h as u32, image::ColorType::Rgba8)?;
    }
    Ok(())
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}
