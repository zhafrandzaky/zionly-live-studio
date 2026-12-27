//! Sumber gambar: proses tangkapan yang berjalan di latar dan gambar yang dibuat sendiri.
use crate::airplay;
use crate::audio::{ChanBuf, read_f32};
use crate::ffmpeg;
use crate::frame::{Frame, read_pnm};
use crate::gifts::GiftPictures;
use crate::phone;
use crate::platform;
use crate::text::{TextRenderer, gradient};
use crate::web;
use anyhow::{Context, Result};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::net::TcpListener;
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zionly_domain::live::{Feed, LiveEvent, Row};
use zionly_domain::model::{GiftMedia, Id, Item, Kind, Metric, now_ms};

/// Proses anak yang dihentikan saat nilainya dibuang.
pub struct Proc(pub Child);
impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Tempat thread tangkapan menaruh gambar terbaru.
#[derive(Default)]
pub struct Slot {
    pub frame: Mutex<Option<Arc<Frame>>>,
    pub error: Mutex<Option<String>>,
    pub audio: Arc<ChanBuf>,
    /// Gambarnya jalan, tetapi suaranya tidak bisa diambil.
    pub no_sound: Mutex<Option<String>>,
    pub stop: AtomicBool,
    child: Mutex<Option<Proc>>,
}

impl Slot {
    pub fn publish(&self, f: Frame) {
        *self.frame.lock() = Some(Arc::new(f));
        *self.error.lock() = None;
    }
    pub fn fail(&self, m: impl Into<String>) {
        let m = m.into();
        let mut e = self.error.lock();
        if e.as_ref() != Some(&m) {
            log::warn!("sumber: {m}");
        }
        *e = Some(m);
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    /// Menyimpan proses supaya bisa dihentikan dari luar.
    pub fn hold(&self, c: Child) {
        let mut slot = self.child.lock();
        *slot = Some(Proc(c));
        if self.stopped() {
            *slot = None;
        }
    }
    pub fn release(&self) {
        *self.child.lock() = None;
    }
}

struct Capture(Arc<Slot>);
impl Drop for Capture {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
        self.0.release();
    }
}

/// Kunci tangkapan. Item dengan kunci sama berbagi satu perangkat, jadi satu kamera bisa dipakai di banyak adegan.
pub fn capture_key(item: &Item) -> Option<String> {
    match &item.kind {
        k @ (Kind::Camera { .. }
        | Kind::Display { .. }
        | Kind::Image { .. }
        | Kind::Web { .. }
        | Kind::Phone { .. }
        | Kind::Iphone { .. }
        | Kind::Network { .. }) => Some(format!("{k:?}")),
        // Judul jendela bisa berubah sendiri (misalnya tab peramban), jadi hanya id yang menentukan.
        Kind::Window { id, .. } => Some(format!("Window {id}")),
        k @ (Kind::Video { .. } | Kind::Portal { .. }) => Some(format!("{} {k:?}", item.id)),
        _ => None,
    }
}

#[derive(Default)]
pub struct Sources {
    live: HashMap<String, Capture>,
    drawn: HashMap<Id, (String, Arc<Frame>)>,
    /// Alert yang sedang tampil per sumber: nomor kejadian dan waktu mulainya.
    alerts: HashMap<Id, (u64, Instant)>,
    pub gifts: Vec<GiftMedia>,
    pictures: GiftPictures,
    /// Kejadian yang alert-nya baru saja mulai tampil, untuk memutar suaranya.
    pub started: Vec<Row>,
    text: TextRenderer,
}

impl Sources {
    /// Menyalakan tangkapan yang dibutuhkan dan mematikan sisanya.
    pub fn sync<'a>(&mut self, items: impl Iterator<Item = &'a Item>, fps: u32) {
        let mut wanted = HashMap::new();
        for i in items {
            if let Some(k) = capture_key(i) {
                wanted.entry(k).or_insert(&i.kind);
            }
        }
        self.live.retain(|k, _| wanted.contains_key(k));
        for (k, kind) in wanted {
            self.live.entry(k).or_insert_with(|| {
                let slot = Arc::new(Slot::default());
                let (s, kind) = (slot.clone(), kind.clone());
                std::thread::Builder::new().name("sumber".into()).spawn(move || capture(&s, &kind, fps)).expect("thread sumber");
                Capture(slot)
            });
        }
    }

    pub fn slot(&self, item: &Item) -> Option<&Arc<Slot>> {
        self.live.get(&capture_key(item)?).map(|c| &c.0)
    }

    pub fn forget_missing(&mut self, exists: impl Fn(Id) -> bool) {
        self.drawn.retain(|id, _| exists(*id));
        self.alerts.retain(|id, _| exists(*id));
    }

    /// Gambar terbaru sebuah sumber dan tingkat kejelasannya (0..1).
    pub fn frame(&mut self, item: &Item, feed: &Feed) -> Option<(Arc<Frame>, f32)> {
        if capture_key(item).is_some() {
            return Some((self.slot(item)?.frame.lock().clone()?, 1.0));
        }
        let size = item.kind.fixed_size().unwrap_or((1, 1));
        let mut opacity = 1.0;
        let mut alert = None;
        // Kunci berisi semua yang memengaruhi tampilan, sehingga gambar hanya dibuat ulang saat perlu.
        let state = match &item.kind {
            Kind::Timer { done, .. } => {
                let left = timer_left(&item.kind);
                if left == 0 && !done.is_empty() { done.clone() } else { format_time(left.div_ceil(1000)) }
            }
            Kind::Clock { seconds, .. } => local_time(*seconds),
            Kind::Goal { metric, value, .. } => metric_value(*metric, *value, feed).to_string(),
            Kind::Alert { seconds, .. } => {
                let (row, alpha) = self.current_alert(item, feed, *seconds)?;
                opacity = alpha;
                let key = row.seq.to_string();
                alert = Some(row);
                key
            }
            Kind::ChatBox { .. } => feed.seq.to_string(),
            Kind::Ranking { .. } => feed.totals.diamonds.to_string(),
            Kind::Poll { .. } => format!("{:?}", feed.poll.counts()),
            _ => String::new(),
        };
        let key = match &item.kind {
            // Sisa waktu berubah terus; yang penting hanya teks yang tampil.
            Kind::Timer { style, .. } | Kind::Clock { style, .. } => format!("{state}{style:?}"),
            k => format!("{state}{k:?}"),
        };
        if let Some((k, f)) = self.drawn.get(&item.id)
            && *k == key
        {
            return Some((f.clone(), opacity));
        }
        let t = &mut self.text;
        let f = match &item.kind {
            Kind::Text { text, style } => t.render(text, style),
            Kind::Timer { style, .. } | Kind::Clock { style, .. } => t.render(&state, style),
            Kind::Color { a, b, angle } => gradient(*a, *b, *angle, 540, 960),
            Kind::Goal { label, metric, value, target, color, style } => {
                t.goal(size, label, metric_value(*metric, *value, feed), *target as u64, *color, style)
            }
            Kind::Alert { color, style, .. } => {
                let row = alert?;
                let picture = match &row.event {
                    LiveEvent::Gift { name, .. } => self.pictures.of(name, &self.gifts),
                    _ => None,
                };
                t.alert(size, &row, *color, style, picture.as_deref())
            }
            Kind::ChatBox { gifts, color, style, .. } => {
                let rows = feed.rows.iter().filter(|r| *gifts || matches!(r.event, LiveEvent::Chat { .. }));
                t.chat_box(size, rows, *color, style, |name| self.pictures.of(name, &self.gifts))
            }
            Kind::Ranking { rows, color, style } => t.ranking(size, &feed.ranking((*rows).clamp(1, 10) as usize), *color, style),
            Kind::Poll { question, options, color, style } => t.poll(size, question, options, &feed.poll.counts(), *color, style),
            _ => return None,
        };
        let f = Arc::new(f);
        self.drawn.insert(item.id, (key, f.clone()));
        Some((f, opacity))
    }

    /// Alert ditampilkan satu per satu, dengan muncul dan hilang yang halus.
    fn current_alert(&mut self, item: &Item, feed: &Feed, seconds: f32) -> Option<(Row, f32)> {
        const FADE: f32 = 0.25;
        let wanted = |r: &&Row| match (&item.kind, &r.event) {
            (Kind::Alert { gift, min_diamonds, .. }, LiveEvent::Gift { count, diamonds_each, .. }) => {
                *gift && count.saturating_mul(*diamonds_each) >= *min_diamonds
            }
            (Kind::Alert { follow, .. }, LiveEvent::Follow { .. }) => *follow,
            (Kind::Alert { share, .. }, LiveEvent::Share { .. }) => *share,
            _ => false,
        };
        let seconds = seconds.clamp(1.0, 30.0);
        let now = Instant::now();
        // Sumber yang baru dibuat tidak memutar ulang kejadian lama.
        let (seq, start) = *self.alerts.entry(item.id).or_insert((feed.seq, now - Duration::from_secs(60)));
        let age = (now - start).as_secs_f32();
        if age < seconds
            && let Some(r) = feed.alerts.iter().find(|r| r.seq == seq)
        {
            let alpha = (age / FADE).min((seconds - age) / FADE).clamp(0.05, 1.0);
            return Some((r.clone(), alpha));
        }
        let next = feed.alerts.iter().filter(wanted).find(|r| r.seq > seq)?;
        self.alerts.insert(item.id, (next.seq, now));
        if !self.started.iter().any(|r| r.seq == next.seq) {
            self.started.push(next.clone());
        }
        Some((next.clone(), 0.05))
    }
}

fn metric_value(m: Metric, manual: u32, feed: &Feed) -> u64 {
    match m {
        Metric::Manual => manual as u64,
        Metric::Follows => feed.totals.follows as u64,
        Metric::Likes => feed.totals.likes,
        Metric::Diamonds => feed.totals.diamonds,
    }
}

pub fn timer_left(k: &Kind) -> u64 {
    match k {
        Kind::Timer { ends_ms: Some(e), .. } => e.saturating_sub(now_ms()),
        Kind::Timer { left_ms, .. } => *left_ms,
        _ => 0,
    }
}

pub fn format_time(s: u64) -> String {
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

fn local_time(seconds: bool) -> String {
    let t = jiff::Zoned::now();
    t.strftime(if seconds { "%H:%M:%S" } else { "%H:%M" }).to_string()
}

pub(crate) const FIT: &str = "scale=w='min(1920,iw)':h='min(1920,ih)':force_original_aspect_ratio=decrease";

fn capture(slot: &Arc<Slot>, kind: &Kind, fps: u32) {
    match kind {
        Kind::Image { path } => match Frame::load(path) {
            Ok(f) => slot.publish(f),
            Err(e) => slot.fail(format!("Gambar tidak bisa dibuka: {e}")),
        },
        Kind::Web { url, width, height } => {
            let page = web::Page { url, size: (*width, *height) };
            retry(slot, |_| web::run(slot, &page, fps));
        }
        Kind::Phone { device, view, sound, quality } => {
            let ask = phone::Ask { view: *view, sound: *sound, quality: *quality, fps };
            retry(slot, |_| phone::run(slot, device, ask));
        }
        Kind::Iphone { sound, quality } => retry(slot, |_| airplay::run(slot, *sound, *quality, fps)),
        Kind::Network { url, sound } => retry(slot, |_| network(slot, url, *sound)),
        Kind::Portal { .. } => {
            if let Err(e) = portal(slot, fps) {
                slot.fail(format!("{e:#}"));
            }
        }
        Kind::Video { path, looped } => {
            if let Err(e) = video(slot, path, *looped)
                && !slot.stopped()
            {
                slot.fail(format!("Video tidak bisa diputar: {e:#}"));
            }
        }
        _ => retry(slot, |attempt| device(slot, kind, fps, attempt)),
    }
}

/// Mengulang sampai dihentikan, misalnya saat kamera dicabut lalu dipasang lagi.
fn retry(slot: &Slot, mut run: impl FnMut(usize) -> Result<()>) {
    let mut attempt = 0;
    while !slot.stopped() {
        let r = run(attempt);
        attempt += 1;
        if slot.stopped() {
            break;
        }
        if let Err(e) = r {
            slot.fail(format!("{e:#}"));
            *slot.frame.lock() = None;
        }
        let pause = if attempt < 4 { 200 } else { 2000 };
        let until = Instant::now() + Duration::from_millis(pause);
        while Instant::now() < until && !slot.stopped() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn last_line(mut r: impl Read) -> String {
    let mut s = String::new();
    let _ = r.by_ref().take(16384).read_to_string(&mut s);
    let _ = std::io::copy(&mut r, &mut std::io::sink());
    s.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("proses berhenti").trim().to_owned()
}

fn device(slot: &Slot, kind: &Kind, fps: u32, attempt: usize) -> Result<()> {
    let mut kind = kind.clone();
    if let Kind::Camera { device, .. } = &kind {
        anyhow::ensure!(!device.is_empty(), "Pilih kamera di pengaturan sumber ini");
    }
    anyhow::ensure!(ffmpeg::wait_available(), "FFmpeg belum terpasang");
    if let Kind::Window { id, title } = &mut kind {
        anyhow::ensure!(!id.is_empty() || !title.is_empty(), "Pilih jendela di pengaturan sumber ini");
        // Id jendela berganti setiap kali aplikasinya dibuka, jadi cocokkan judulnya bila perlu.
        let list = platform::windows();
        let w = list.iter().find(|w| w.id == *id).or(list.iter().find(|w| w.name == *title));
        let w = w.with_context(|| format!("Jendela \"{title}\" tidak sedang terbuka"))?;
        *id = w.id.clone();
        *title = w.name.clone();
    }
    let size = match &kind {
        Kind::Window { id, .. } => platform::window_size(id).map(|s| (id.clone(), s)),
        _ => None,
    };
    let choices = platform::capture_args(&kind, fps)?;
    let input = &choices[attempt % choices.len()];
    let mut c = ffmpeg::ffmpeg();
    c.args(["-fflags", "nobuffer"]).args(input).args(["-an", "-vf", FIT, "-pix_fmt", "rgba", "-f", "image2pipe", "-c:v", "pam", "pipe:1"]);
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (out, err) = (child.stdout.take().context("stdout")?, child.stderr.take().context("stderr")?);
    let err = std::thread::spawn(move || last_line(err));
    slot.hold(child);
    let mut r = BufReader::with_capacity(1 << 20, out);
    let mut n = 0u32;
    while let Ok(Some(mut f)) = read_pnm(&mut r) {
        // Isyarat alpha dari tangkapan layar tidak bermakna.
        if !f.opaque {
            f.data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
            f.opaque = true;
        }
        slot.publish(f);
        n += 1;
        if n.is_multiple_of(fps)
            && let Some((id, s)) = &size
            && platform::window_size(id).is_some_and(|now| now != *s)
        {
            slot.release();
            return Ok(());
        }
    }
    slot.release();
    anyhow::bail!("{}", explain(&kind, &err.join().unwrap_or_default()))
}

/// Mengubah pesan FFmpeg yang umum menjadi petunjuk. Pesan yang tidak dikenal tetap ditampilkan utuh.
fn explain(kind: &Kind, said: &str) -> String {
    let has = |words: &[&str]| words.iter().any(|w| said.contains(w));
    if !matches!(kind, Kind::Camera { .. }) {
        return format!("Tangkapan terhenti: {said}");
    }
    if has(&["No such file", "No such device", "Could not find video device"]) {
        "Kamera tidak ditemukan. Sambungkan lagi atau pilih kamera lain.".into()
    } else if has(&["busy", "Could not run graph"]) {
        "Kamera sedang dipakai aplikasi lain. Tutup aplikasi itu, lalu tunggu sebentar.".into()
    } else if has(&["Permission denied"]) {
        "Sistem tidak mengizinkan kamera dibuka. Periksa izin kamera untuk akun ini.".into()
    } else {
        format!("Kamera tidak bisa dibuka: {said}")
    }
}

fn portal(slot: &Slot, fps: u32) -> Result<()> {
    let platform::Portal { mut child, size: (w, h), session: _session } = platform::portal_capture(fps)?;
    let (mut out, err) = (child.stdout.take().context("stdout")?, child.stderr.take().context("stderr")?);
    let err = std::thread::spawn(move || last_line(err));
    slot.hold(child);
    let mut data = vec![0; w * h * 4];
    while out.read_exact(&mut data).is_ok() {
        slot.publish(Frame::new(w, h, data.clone()));
    }
    slot.release();
    anyhow::bail!("berbagi layar berakhir: {}", err.join().unwrap_or_default())
}

fn video(slot: &Arc<Slot>, path: &std::path::Path, looped: bool) -> Result<()> {
    anyhow::ensure!(path.is_file(), "berkas tidak ditemukan");
    let name = path.to_string_lossy();
    play(slot, &["-re", "-stream_loop", if looped { "-1" } else { "0" }, "-i", &name], true)
}

/// Kamera atau siaran dari alamat jaringan, misalnya kamera IP dan aplikasi kamera di ponsel.
fn network(slot: &Arc<Slot>, url: &str, sound: bool) -> Result<()> {
    const KNOWN: [&str; 7] = ["rtsp://", "rtsps://", "http://", "https://", "rtmp://", "rtmps://", "srt://"];
    let url = url.trim();
    anyhow::ensure!(!url.is_empty(), "Isi alamat kameranya di pengaturan sumber");
    let kind = KNOWN
        .iter()
        .find(|k| url.to_ascii_lowercase().starts_with(*k))
        .context("Alamat harus diawali rtsp://, http://, rtmp://, atau srt://")?;
    let mut input = vec!["-flags", "low_delay"];
    if kind.starts_with("rtsp") {
        // Lewat UDP, paket yang hilang membuat gambar rusak dan banyak router menahannya.
        input.extend(["-rtsp_transport", "tcp"]);
    }
    input.extend(["-i", url]);
    // Alamat bisa memuat sandi, jadi tidak ikut tampil atau tercatat.
    play(slot, &input, sound).map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace(url, "Kamera")))?;
    anyhow::bail!("Kamera terputus")
}

/// Memutar gambar, dan suaranya bila ada, sampai masukannya habis.
fn play(slot: &Arc<Slot>, input: &[&str], sound: bool) -> Result<()> {
    anyhow::ensure!(ffmpeg::wait_available(), "FFmpeg belum terpasang");
    let has_audio = sound && has_audio(slot, input)?;
    let mut c = ffmpeg::ffmpeg();
    c.args(input);
    c.args(["-map", "0:v:0", "-vf", FIT, "-r", "30", "-pix_fmt", "rgba", "-f", "image2pipe", "-c:v", "pam", "pipe:1"]);
    if has_audio {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("tcp://{}", listener.local_addr()?);
        c.args(["-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "f32le", &url]);
        let s = slot.clone();
        std::thread::spawn(move || {
            if let Some(conn) = accept(&listener, &s.stop, Duration::from_secs(10)) {
                read_f32(BufReader::new(conn), &s.audio);
            }
        });
    }
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (out, err) = (child.stdout.take().context("stdout")?, child.stderr.take().context("stderr")?);
    let err = std::thread::spawn(move || last_line(err));
    slot.hold(child);
    let mut r = BufReader::with_capacity(1 << 20, out);
    let mut any = false;
    while let Ok(Some(f)) = read_pnm(&mut r) {
        slot.publish(f);
        any = true;
    }
    slot.release();
    anyhow::ensure!(any, "{}", err.join().unwrap_or_default());
    Ok(())
}

/// Dijalankan lewat `slot` supaya bisa dihentikan selagi menunggu alamat yang tidak menjawab.
fn has_audio(slot: &Slot, input: &[&str]) -> Result<bool> {
    let mut c = ffmpeg::ffmpeg();
    let mut child = c.args(["-loglevel", "info"]).args(input).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    let err = child.stderr.take().context("stderr")?;
    slot.hold(child);
    let mut text = Vec::new();
    BufReader::new(err).read_to_end(&mut text)?;
    slot.release();
    Ok(String::from_utf8_lossy(&text).lines().any(|l| l.contains("Stream #") && l.contains("Audio:")))
}

/// Menerima satu koneksi dengan batas waktu.
pub fn accept(l: &TcpListener, stop: &AtomicBool, timeout: Duration) -> Option<std::net::TcpStream> {
    l.set_nonblocking(true).ok()?;
    let end = Instant::now() + timeout;
    while Instant::now() < end && !stop.load(Ordering::Relaxed) {
        if let Ok((s, _)) = l.accept() {
            s.set_nonblocking(false).ok()?;
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn camera_problems_say_what_to_do() {
        let camera = |device: &str| Kind::Camera { device: device.into(), width: 640, height: 480, fps: 30 };
        let empty = device(&Slot::default(), &camera(""), 30, 0).unwrap_err().to_string();
        assert!(empty.starts_with("Pilih kamera"), "{empty}");
        let missing = explain(&camera("/dev/video9"), "Error opening input files: No such file or directory");
        assert!(missing.starts_with("Kamera tidak ditemukan"), "{missing}");
        let odd = explain(&camera("/dev/video9"), "sesuatu yang baru");
        assert!(odd.contains("sesuatu yang baru"), "{odd}");
    }

    #[test]
    fn alerts_play_in_order_and_respect_the_filter() {
        let mut s = Sources::default();
        let kind = Kind::Alert {
            gift: true,
            follow: false,
            share: false,
            min_diamonds: 10,
            seconds: 1.0,
            color: [255; 4],
            style: Default::default(),
        };
        let item = Item::new(1, "a".into(), kind);
        let mut feed = Feed::default();
        let gift = |n: u32| LiveEvent::Gift {
            user: "u".into(),
            name: "G".into(),
            count: n,
            diamonds_each: 1,
            streak: n.to_string(),
            finished: true,
        };
        feed.apply(gift(50), 0, false);
        assert!(s.frame(&item, &feed).is_none(), "kejadian sebelum sumber dibuat tidak diputar");
        for e in [LiveEvent::Follow { user: "u".into() }, gift(9), gift(10), gift(20)] {
            feed.apply(e, 0, false);
        }
        assert!(s.frame(&item, &feed).is_some());
        assert_eq!(s.alerts[&1].0, 4);
        s.alerts.insert(1, (4, Instant::now() - Duration::from_secs(2)));
        assert!(s.frame(&item, &feed).is_some());
        assert_eq!(s.alerts[&1].0, 5);
        s.alerts.insert(1, (5, Instant::now() - Duration::from_secs(2)));
        assert!(s.frame(&item, &feed).is_none());
    }

    #[test]
    fn time_formats() {
        assert_eq!(format_time(65), "01:05");
        assert_eq!(format_time(3661), "1:01:01");
    }

    #[test]
    fn network_cameras_bring_picture_and_sound() {
        use std::io::Write;
        ffmpeg::locate("");
        let mut c = ffmpeg::ffmpeg();
        c.args(["-f", "lavfi", "-i", "testsrc=s=320x240:r=30", "-f", "lavfi", "-i", "sine", "-t", "1", "-c:v", "mpeg2video"]);
        let film = c.args(["-c:a", "mp2", "-f", "mpegts", "pipe:1"]).output().unwrap().stdout;
        assert!(!film.is_empty());
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://tamu:sandi@{}/kamera.ts", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let film = film.clone();
                std::thread::spawn(move || {
                    let _ = s.read(&mut [0; 4096]);
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n");
                    let _ = s.write_all(&film);
                });
            }
        });
        let slot = Arc::new(Slot::default());
        let e = network(&slot, &url, true).unwrap_err();
        assert_eq!(e.to_string(), "Kamera terputus");
        assert_eq!(slot.frame.lock().as_ref().map(|f| (f.w, f.h)), Some((320, 240)));
        assert!(slot.audio.waiting() > 0, "suara kamera tidak masuk");
        // Alamat yang salah dijelaskan tanpa membocorkan sandinya.
        let e = network(&slot, "http://tamu:sandi@127.0.0.1:9/", false).unwrap_err().to_string();
        assert!(!e.contains("sandi"), "{e}");
        assert!(network(&slot, "file:///etc/passwd", false).is_err());
    }
}
