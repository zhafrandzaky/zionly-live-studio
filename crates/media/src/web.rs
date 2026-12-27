//! Sumber halaman web, digambar oleh peramban tanpa jendela.
use crate::frame::Frame;
use crate::sources::Slot;
use crate::web_sound;
use anyhow::{Context, Result};
use base64::Engine;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{Scope, ScopedJoinHandle};
use std::time::{Duration, Instant};
use zionly_browser::{Browser, Options, normalize_url};

pub struct Page<'a> {
    pub url: &'a str,
    pub size: (u32, u32),
}

pub fn run(slot: &Slot, page: &Page, fps: u32) -> Result<()> {
    let url = normalize_url(page.url).context("Alamat harus diawali http:// atau https://")?;
    let done = AtomicBool::new(false);
    std::thread::scope(|threads| {
        let r = with_sound(slot, page, threads, &done).and_then(|(mut b, tab, sound)| {
            b.navigate(&tab, &url)?;
            draw(slot, &mut b, &tab, fps, &|| sound.as_ref().is_some_and(|s| s.is_finished()))
        });
        done.store(true, Ordering::Relaxed);
        r
    })
}

type Listener<'s> = Option<ScopedJoinHandle<'s, Result<()>>>;

/// Peramban dengan tab kosong yang suaranya sudah mengalir ke mixer. Bila suaranya tidak bisa diambil,
/// halamannya dibuka tanpa suara supaya tidak keluar lewat jalan yang tidak bisa dibisukan.
fn with_sound<'s, 'e>(
    slot: &'e Slot,
    page: &Page,
    threads: &'s Scope<'s, 'e>,
    done: &'e AtomicBool,
) -> Result<(Session<'e>, String, Listener<'s>)> {
    let (b, tab) = open(slot, page, true)?;
    let (tx, rx) = crossbeam_channel::bounded(1);
    let link = b.link()?;
    let sound = threads.spawn(move || web_sound::listen(link, &slot.audio, &tx, done));
    match rx.recv()? {
        Ok(()) => {
            *slot.no_sound.lock() = None;
            Ok((b, tab, Some(sound)))
        }
        Err(e) if slot.stopped() => Err(e),
        Err(e) => {
            log::warn!("suara halaman web: {e:#}");
            *slot.no_sound.lock() = Some(format!("{e:#}"));
            drop(b);
            let (b, tab) = open(slot, page, false)?;
            Ok((b, tab, None))
        }
    }
}

/// Peramban beserta profil sementaranya. Urutannya penting: peramban ditutup sebelum profilnya dihapus.
struct Session<'a> {
    browser: Browser<'a>,
    _profile: tempfile::TempDir,
}

impl<'a> std::ops::Deref for Session<'a> {
    type Target = Browser<'a>;
    fn deref(&self) -> &Browser<'a> {
        &self.browser
    }
}

impl std::ops::DerefMut for Session<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.browser
    }
}

fn open<'a>(slot: &'a Slot, page: &Page, sound: bool) -> Result<(Session<'a>, String)> {
    let profile = tempfile::Builder::new().prefix("zionly-web-").tempdir()?;
    // Nama folder ini acak, jadi halaman lain tidak bisa menebak judul yang boleh direkam.
    let title = profile.path().file_name().unwrap_or_default().to_string_lossy();
    // Di jendela yang pendek, Chrome berhenti menjawab permintaan foto begitu halamannya diam.
    let window = (page.size.0.max(800), page.size.1.max(600));
    let opt = Options { headless: true, profile: profile.path(), size: window, mute: !sound, recordable: sound.then_some(&*title) };
    let mut b = Browser::launch(&opt, &slot.stop)?;
    let tab = b.first_page()?;
    let s = Some(tab.as_str());
    b.call(s, "Page.enable", json!({}))?;
    let (w, h) = page.size;
    b.call(s, "Emulation.setDeviceMetricsOverride", json!({"width": w, "height": h, "deviceScaleFactor": 1, "mobile": false}))?;
    b.call(s, "Emulation.setDefaultBackgroundColorOverride", json!({"color": {"r": 0, "g": 0, "b": 0, "a": 0}}))?;
    b.call(s, "Runtime.evaluate", json!({"expression": format!("document.title = '{title}'")}))?;
    Ok((Session { browser: b, _profile: profile }, tab))
}

fn draw(slot: &Slot, b: &mut Browser, tab: &str, fps: u32, sound_lost: &dyn Fn() -> bool) -> Result<()> {
    let s = Some(tab);
    // Gambar diambil satu per satu: transparansi terjaga dan antrean tidak pernah menumpuk.
    let active = Duration::from_secs_f32(1.0 / fps.min(30) as f32);
    let shot = json!({"format": "png", "optimizeForSpeed": true, "captureBeyondViewport": false});
    let opened = Instant::now();
    let mut last = String::new();
    let mut still = 0u32;
    while !slot.stopped() {
        anyhow::ensure!(!sound_lost(), "Suara halaman terputus");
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

    fn normal(slot: &Slot, page: &Page) -> Result<()> {
        run(slot, page, 30)
    }

    /// Jalan cadangan saat suara halaman tidak bisa diambil.
    fn silent(slot: &Slot, page: &Page) -> Result<()> {
        let (mut b, tab) = open(slot, page, false)?;
        b.navigate(&tab, page.url)?;
        draw(slot, &mut b, &tab, 30, &|| false)
    }

    /// Menjalankan halaman uji sampai `enough` puas. Batasnya lebih lama daripada waktu tunggu peramban untuk mulai.
    fn watch(show: fn(&Slot, &Page) -> Result<()>, body: &'static str, mut enough: impl FnMut(&Slot) -> bool) {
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
                    let _ = write!(
                        s,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        let slot = std::sync::Arc::new(Slot::default());
        let s = slot.clone();
        let t = std::thread::spawn(move || show(&s, &Page { url: &format!("http://{addr}/"), size: (200, 100) }));
        let end = Instant::now() + Duration::from_secs(90);
        let mut seen = false;
        while Instant::now() < end && !seen && !t.is_finished() {
            seen = enough(&slot);
            std::thread::sleep(Duration::from_millis(50));
        }
        slot.stop.store(true, Ordering::Relaxed);
        let r = t.join().unwrap();
        assert!(seen, "{r:?}, suara: {:?}", slot.no_sound.lock());
    }

    #[test]
    fn transparent_page_renders() {
        watch(normal, "<body style='margin:0'><div style='width:50px;height:50px;background:#f00'></div>", |slot| {
            slot.frame
                .lock()
                .as_ref()
                .is_some_and(|f| f.data[..4] == [255, 0, 0, 255] && f.data[199 * 4 + 3] == 0 && (f.w, f.h) == (200, 100))
        });
    }

    #[test]
    fn quiet_banner_still_shows_the_next_alert() {
        // Lebih lama daripada batas tunggu jawaban peramban, jadi foto yang macet ketahuan di sini.
        let later = "<body style='margin:0'><script>setTimeout(()=>document.body.style.background='#0f0',17000)</script>";
        watch(silent, later, |slot| slot.frame.lock().as_ref().is_some_and(|f| f.data[..4] == [0, 255, 0, 255]));
    }

    #[test]
    fn page_sound_reaches_the_mixer() {
        const TONE: &str = "<script>const a=new AudioContext(),o=a.createOscillator(),g=a.createGain();\
                            g.gain.value=.25;o.connect(g).connect(a.destination);o.start()</script>";
        let mut loud = 0;
        watch(normal, TONE, |slot| {
            loud += slot.audio.drain().iter().filter(|s| s[0].abs() > 0.15).count();
            loud > 48_000 / 4
        });
    }
}
