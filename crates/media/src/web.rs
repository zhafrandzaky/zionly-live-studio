//! Sumber halaman web, digambar oleh peramban tanpa jendela.
use crate::frame::Frame;
use crate::sources::Slot;
use anyhow::{Context, Result};
use base64::Engine;
use serde_json::json;
use std::time::{Duration, Instant};
use zionly_browser::{Browser, Options, normalize_url};

pub struct Page<'a> {
    pub url: &'a str,
    pub size: (u32, u32),
    pub mute: bool,
}

pub fn run(slot: &Slot, page: &Page, fps: u32) -> Result<()> {
    let url = normalize_url(page.url).context("Alamat harus diawali http:// atau https://")?;
    let profile = tempfile::Builder::new().prefix("zionly-web-").tempdir()?;
    let mut b = Browser::launch(&Options { headless: true, profile: profile.path(), size: page.size, mute: page.mute }, &slot.stop)?;
    let tab = b.first_page()?;
    let s = Some(tab.as_str());
    b.call(s, "Page.enable", json!({}))?;
    let (w, h) = page.size;
    b.call(s, "Emulation.setDeviceMetricsOverride", json!({"width": w, "height": h, "deviceScaleFactor": 1, "mobile": false}))?;
    b.call(s, "Emulation.setDefaultBackgroundColorOverride", json!({"color": {"r": 0, "g": 0, "b": 0, "a": 0}}))?;
    b.navigate(&tab, &url)?;
    // Gambar diambil satu per satu: transparansi terjaga dan antrean tidak pernah menumpuk.
    let active = Duration::from_secs_f32(1.0 / fps.min(30) as f32);
    let shot = json!({"format": "png", "optimizeForSpeed": true, "captureBeyondViewport": false});
    let opened = Instant::now();
    let mut last = String::new();
    let mut still = 0u32;
    while !slot.stopped() {
        let t = Instant::now();
        let r = match b.call(s, "Page.captureScreenshot", shot.clone()) {
            // Tab sempat tidak bisa difoto saat berpindah dari halaman kosong.
            Err(_) if last.is_empty() && opened.elapsed() < Duration::from_secs(10) && !slot.stopped() => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            r => r?,
        };
        b.discard_events();
        let data = r["data"].as_str().context("gambar halaman kosong")?;
        if data == last {
            still += 1;
        } else {
            let png = base64::engine::general_purpose::STANDARD.decode(data)?;
            let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png)?.into_rgba8();
            slot.publish(Frame::new(img.width() as usize, img.height() as usize, img.into_raw()));
            last = data.to_owned();
            still = 0;
        }
        // Halaman yang diam diperiksa lebih jarang supaya prosesor tidak terbuang.
        let gap = if still > 30 { Duration::from_millis(150) } else { active };
        std::thread::sleep(gap.saturating_sub(t.elapsed()));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn transparent_page_renders() {
        if zionly_browser::find().is_none() {
            assert!(std::env::var_os("CI").is_none(), "uji otomatis wajib punya peramban");
            eprintln!("dilewati: tidak ada peramban");
            return;
        }
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        // Peramban kadang membuka sambungan cadangan tanpa mengirim apa pun. Sambungan ini menirunya.
        let _idle = std::net::TcpStream::connect(addr).unwrap();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                std::thread::spawn(move || {
                    let _ = s.read(&mut [0; 4096]);
                    let b = "<body style='margin:0'><div style='width:50px;height:50px;background:#f00'></div>";
                    let _ = write!(
                        s,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
                        b.len()
                    );
                });
            }
        });
        let slot = std::sync::Arc::new(Slot::default());
        let s = slot.clone();
        let t = std::thread::spawn(move || run(&s, &Page { url: &format!("http://{addr}/"), size: (200, 100), mute: true }, 30));
        let end = Instant::now() + Duration::from_secs(30);
        let mut seen = false;
        while Instant::now() < end && !seen && !t.is_finished() {
            if let Some(f) = slot.frame.lock().clone() {
                seen = f.data[..4] == [255, 0, 0, 255] && f.data[199 * 4 + 3] == 0 && (f.w, f.h) == (200, 100);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        slot.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let r = t.join().unwrap();
        assert!(seen, "{r:?}");
    }
}
