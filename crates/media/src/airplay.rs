//! Layar dan suara iPhone atau iPad lewat AirPlay. Penerimanya UxPlay, program terpisah yang dipasang pengguna:
//! Zionly menjalankannya, lalu membaca gambar dan suaranya dari dua saluran bernama.
use crate::audio::stereo_s16;
use crate::ffmpeg;
use crate::h264::Screen;
use crate::platform::{self, AIRPLAY_HELP, AIRPLAY_STOPPED, Pipe};
use crate::sources::{Proc, Slot};
use anyhow::{Context, Result};
use crossbeam_channel::{RecvTimeoutError, bounded};
use parking_lot::Mutex;
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use zionly_domain::model::PhoneQuality;

/// Nama yang muncul di daftar Pencerminan Layar.
const NAME: &str = "Zionly Live Studio";
/// Port tetap supaya bisa dibuka di firewall. Tiap iPhone memakai tiga port berurutan, TCP dan UDP.
const FIRST_PORT: u16 = 35100;
/// Selisih waktu terpanjang di dalam satu gambar. Lebih lama dari ini berarti gambarnya sudah utuh.
const QUIET: Duration = Duration::from_millis(3);

/// Tempat untuk beberapa iPhone sekaligus; tiap penerima butuh nama dan port sendiri.
static PLACES: Mutex<[bool; 4]> = Mutex::new([false; 4]);

struct Place(usize);
impl Place {
    fn take() -> Result<Self> {
        let mut all = PLACES.lock();
        let i = all.iter().position(|used| !used).context("Paling banyak empat iPhone sekaligus")?;
        all[i] = true;
        Ok(Self(i))
    }
    fn name(&self) -> String {
        if self.0 == 0 { NAME.into() } else { format!("{NAME} {}", self.0 + 1) }
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        PLACES.lock()[self.0] = false;
    }
}

pub(crate) fn run(slot: &Arc<Slot>, sound: bool, quality: PhoneQuality, fps: u32) -> Result<()> {
    anyhow::ensure!(ffmpeg::wait_available(), "FFmpeg belum terpasang");
    let place = Place::take()?;
    let (video, audio) = (Pipe::new()?, Pipe::new()?);
    // Lewat berkas, bukan argumen: dengan begitu pengaturan UxPlay milik pengguna tidak terpakai dan tidak berubah.
    let settings = tempfile::NamedTempFile::new()?;
    std::fs::write(settings.path(), receiver_settings(&place, sound, quality, fps, &video.address(), &audio.address()))?;
    let child = start(platform::airplay_programs(), &settings)?;
    receive(slot, child, &video, &audio, fps)
}

/// Isi berkas pengaturan UxPlay, satu pilihan tiap baris.
fn receiver_settings(place: &Place, sound: bool, quality: PhoneQuality, fps: u32, video: &str, audio: &str) -> String {
    // Kotak persegi: iPhone tegak maupun mendatar sama-sama mendapat sisi panjang 1920.
    let size = match quality {
        PhoneQuality::Full => "1920x1920",
        PhoneQuality::Light => "1920x1080",
    };
    // H.264 ditulis apa adanya, tanpa dibuka UxPlay. `appsrc` yang tidak pernah berisi hanya mengisi sisa rangkaian
    // milik UxPlay. Semua elemennya ada di paket GStreamer paling dasar, termasuk yang dibawa uxplay-windows.
    let sink = |to: &str| format!("filesink location={to} buffer-mode=unbuffered async=false");
    let picture = format!("video/x-h264,stream-format=avc3,alignment=au ! {} appsrc is-live=true", sink(video));
    let sound = if sound {
        format!("\"audioconvert ! audioresample ! audio/x-raw,format=S16LE,rate=48000,channels=2 ! {}\"", sink(audio))
    } else {
        "0".into()
    };
    let port = FIRST_PORT + 3 * place.0 as u16;
    let mut s = format!("n \"{}\"\nnh\np {port}\ns {size}@60\nfps {fps}\nvsync no\nnohold\n", place.name());
    s += &format!("vd \"{picture}\"\nvs \"fakesink async=false\"\nas {sound}\n");
    if place.0 > 0 {
        // Alamat perangkat harus berbeda supaya iPhone tidak menganggapnya penerima yang sama.
        s += "m\n";
    }
    s
}

fn start(programs: Vec<PathBuf>, settings: &tempfile::NamedTempFile) -> Result<Child> {
    for p in programs {
        let mut c = ffmpeg::command(p);
        platform::tie_to_us(&mut c);
        c.env("UXPLAYRC", settings.path()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        match c.spawn() {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            r => return r.context("UxPlay tidak bisa dijalankan"),
        }
    }
    anyhow::bail!(AIRPLAY_HELP)
}

/// Menerima sampai sumbernya dihapus atau UxPlay berhenti. Selama belum ada iPhone, sumbernya kosong tanpa kesalahan.
fn receive(slot: &Arc<Slot>, mut child: Child, video: &Pipe, audio: &Pipe, fps: u32) -> Result<()> {
    let (out, err) = (child.stdout.take().context("stdout")?, child.stderr.take().context("stderr")?);
    let mut child = Proc(child);
    let said = Mutex::new(None);
    let done = AtomicBool::new(false);
    *slot.error.lock() = None;
    std::thread::scope(|s| {
        for r in [Box::new(out) as Box<dyn Read + Send>, Box::new(err)] {
            let said = &said;
            s.spawn(move || {
                for line in BufReader::new(r).split(b'\n').map_while(Result::ok) {
                    let line = String::from_utf8_lossy(&line);
                    log::debug!("uxplay: {line}");
                    if let Some(why) = explain(&line) {
                        said.lock().get_or_insert(why);
                    }
                }
            });
        }
        let pictures = s.spawn(|| {
            while let Some(f) = next_writer(video, &done) {
                show(slot, f, fps)?;
                *slot.frame.lock() = None;
            }
            anyhow::Ok(())
        });
        let sounds = s.spawn(|| {
            while let Some(f) = next_writer(audio, &done) {
                listen(slot, f);
            }
        });
        while !slot.stopped() && !pictures.is_finished() && matches!(child.0.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(child);
        done.store(true, Ordering::Relaxed);
        // Membuka saluran sebagai penulis membangunkan thread yang masih menunggu.
        while !(pictures.is_finished() && sounds.is_finished()) {
            for pipe in [video, audio] {
                let _ = wake(pipe);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        pictures.join().unwrap_or(Ok(()))
    })?;
    if slot.stopped() {
        return Ok(());
    }
    anyhow::bail!(said.into_inner().unwrap_or_else(|| AIRPLAY_STOPPED.into()))
}

fn wake(pipe: &Pipe) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, libc::O_NONBLOCK);
    o.open(pipe.address()).map(drop)
}

fn next_writer(pipe: &Pipe, done: &AtomicBool) -> Option<std::fs::File> {
    let f = pipe.accept().inspect_err(|e| log::warn!("saluran iPhone: {e}")).ok()?;
    (!done.load(Ordering::Relaxed)).then_some(f)
}

/// Penyebab umum UxPlay gagal, dengan jalan keluarnya.
fn explain(line: &str) -> Option<String> {
    let has = |s: &str| line.contains(s);
    if has("No DNS-SD Server") || has("avahi-daemon") {
        return Some("Penemuan jaringan belum aktif. Jalankan: sudo systemctl enable --now avahi-daemon".into());
    }
    if has("Required gstreamer plugin") {
        return Some("Plugin GStreamer untuk UxPlay belum lengkap. Pasang gst-plugins-bad dan gst-libav".into());
    }
    if has("Address already in use") || has("Error initializing raop") {
        return Some("Port AirPlay sedang dipakai. Tutup UxPlay lain yang masih berjalan".into());
    }
    let (_, why) = line.split_once("ERROR")?;
    let why = why.trim_matches([':', '*', ' ']);
    (!why.is_empty() && why != "stopping").then(|| format!("UxPlay: {why}"))
}

/// Suara mentah 48 kHz stereo.
fn listen(slot: &Slot, mut r: impl Read) {
    let (mut buf, mut have) = ([0; 8192], 0);
    while let Ok(n @ 1..) = r.read(&mut buf[have..]) {
        have += n;
        let whole = have / 4 * 4;
        slot.audio.push(&stereo_s16(&buf[..whole]));
        buf.copy_within(whole..have, 0);
        have -= whole;
    }
}

/// Satu unit H.264 dengan panjang di depannya. Kosong bila iPhone berhenti mengirim.
fn unit(r: &mut impl Read) -> Result<Option<Vec<u8>>> {
    let mut len = [0; 4];
    if r.read_exact(&mut len).is_err() {
        return Ok(None);
    }
    let len = u32::from_be_bytes(len) as usize;
    anyhow::ensure!((2..1 << 26).contains(&len), "data dari iPhone tidak dikenali");
    let mut data = vec![0; len];
    Ok(r.read_exact(&mut data).is_ok().then_some(data))
}

fn show(slot: &Arc<Slot>, from: impl Read + Send + 'static, fps: u32) -> Result<()> {
    let (tx, rx) = bounded(256);
    // Berakhir sendiri: salurannya ditutup saat iPhone berhenti atau UxPlay dihentikan.
    std::thread::spawn(move || {
        let mut r = BufReader::with_capacity(1 << 18, from);
        loop {
            match unit(&mut r) {
                Ok(Some(u)) => {
                    if tx.send(u).is_err() {
                        break;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    log::warn!("gambar iPhone: {e:#}");
                    break;
                }
            }
        }
    });
    let mut p = Pictures { screen: Screen::new(slot, fps), setup: vec![], resized: false, picture: vec![], whole: false };
    loop {
        // Gambar langsung diteruskan begitu utuh, tanpa menunggu gambar berikutnya.
        let r = if p.whole { rx.recv_timeout(QUIET) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match r {
            Ok(u) => p.add(&u)?,
            Err(RecvTimeoutError::Timeout) => p.flush()?,
            Err(RecvTimeoutError::Disconnected) => return p.flush(),
        }
    }
}

/// Menyusun unit H.264 menjadi gambar.
struct Pictures {
    screen: Screen,
    setup: Vec<u8>,
    /// Ada keterangan ukuran yang belum diteruskan.
    resized: bool,
    picture: Vec<u8>,
    /// Sudah berisi potongan gambar, jadi boleh diteruskan.
    whole: bool,
}

impl Pictures {
    fn add(&mut self, unit: &[u8]) -> Result<()> {
        let kind = unit[0] & 0x1f;
        let slice = matches!(kind, 1..=5);
        // Potongan pertama sebuah gambar selalu dimulai dari blok nol, yang ditulis sebagai satu bit bernilai 1.
        if self.whole && (!slice || unit[1] & 0x80 != 0) {
            self.flush()?;
        }
        let to = match kind {
            7 => {
                self.setup.clear();
                &mut self.setup
            }
            8 => &mut self.setup,
            9 => return Ok(()),
            _ => &mut self.picture,
        };
        to.extend([0, 0, 0, 1]);
        to.extend(unit);
        self.whole |= slice;
        self.resized |= matches!(kind, 7 | 8);
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        if self.whole {
            if self.resized {
                self.screen.setup(&self.setup)?;
                self.resized = false;
            }
            self.screen.picture(&self.picture)?;
            self.picture.clear();
            self.whole = false;
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::Instant;

    /// Unit H.264 dengan panjang di depannya, seperti yang ditulis UxPlay.
    fn units(size: &str, frames: u32) -> Vec<u8> {
        let mut c = ffmpeg::ffmpeg();
        c.args(["-f", "lavfi", "-i", &format!("testsrc=s={size}:r=30"), "-frames:v", &frames.to_string(), "-pix_fmt", "yuv420p"]);
        c.args(["-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-x264-params", "slices=2:threads=1"]);
        let raw = c.args(["-f", "h264", "pipe:1"]).output().unwrap().stdout;
        let mut out = vec![];
        let starts: Vec<_> = (0..raw.len() - 3).filter(|&i| raw[i..i + 3] == [0, 0, 1]).chain([raw.len() + 1]).collect();
        for w in starts.windows(2) {
            // Kode awal bisa tiga atau empat byte; nol di ujung unit bukan bagian isinya.
            let mut unit = &raw[w[0] + 3..(w[1] - 1).min(raw.len())];
            while let [rest @ .., 0] = unit {
                unit = rest;
            }
            out.extend((unit.len() as u32).to_be_bytes());
            out.extend(unit);
        }
        out
    }

    fn until(what: impl Fn() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if what() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// Program apa saja yang hidup lama, sebagai pengganti UxPlay.
    fn stand_in() -> Child {
        let mut c = ffmpeg::ffmpeg();
        c.args(["-re", "-f", "lavfi", "-i", "anullsrc", "-t", "60", "-f", "null", "-"]);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
    }

    #[test]
    fn an_iphone_can_connect_rotate_leave_and_come_back() {
        ffmpeg::locate("");
        let slot = Arc::new(Slot::default());
        let (video, audio) = (Pipe::new().unwrap(), Pipe::new().unwrap());
        let (to_video, to_audio) = (video.address(), audio.address());
        let s = slot.clone();
        let t = std::thread::spawn(move || receive(&s, stand_in(), &video, &audio, 30));
        let width = |w| until(|| slot.frame.lock().as_ref().is_some_and(|f| f.w == w));
        // Dibuka seperti berkas biasa, sama dengan cara GStreamer menulisnya.
        let open = |to: &str| {
            let end = Instant::now() + Duration::from_secs(10);
            loop {
                match std::fs::File::create(to) {
                    Err(_) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
                    r => return r.unwrap(),
                }
            }
        };
        let mut phone = open(&to_video);
        phone.write_all(&units("360x640", 2)).unwrap();
        assert!(width(360), "gambar tegak tidak muncul");
        // Satu gambar saja sudah harus tampil, tanpa menunggu gambar berikutnya.
        phone.write_all(&units("640x360", 1)).unwrap();
        assert!(width(640), "gambar mendatar tidak muncul");
        let mut sound = open(&to_audio);
        sound.write_all(&[0, 64, 0, 192, 0, 64]).unwrap();
        sound.write_all(&[0, 192]).unwrap();
        assert!(until(|| slot.audio.waiting() == 2), "suara tidak masuk");
        drop((phone, sound));
        assert!(until(|| slot.frame.lock().is_none()), "gambar terakhir masih tertinggal");
        open(&to_video).write_all(&units("360x640", 1)).unwrap();
        slot.stop.store(true, Ordering::Relaxed);
        t.join().unwrap().unwrap();
    }

    #[test]
    fn each_iphone_gets_its_own_name_and_ports() {
        let (a, b) = (Place(0), Place(2));
        let text = |p: &Place| receiver_settings(p, true, PhoneQuality::Full, 60, "/v", "/a");
        assert!(text(&a).contains("n \"Zionly Live Studio\"\n") && text(&a).contains("p 35100\n"));
        assert!(text(&b).contains("n \"Zionly Live Studio 3\"\n") && text(&b).contains("p 35106\n") && text(&b).ends_with("m\n"));
        std::mem::forget((a, b));
    }

    #[test]
    fn common_receiver_failures_say_what_to_do() {
        let says = |l| explain(l).unwrap_or_default();
        assert!(says("*** ERROR: No DNS-SD Server found (DNSServiceRegister call returned)").contains("avahi-daemon"));
        assert!(says("Required gstreamer plugin 'videoparsersbad' not found").contains("gst-plugins-bad"));
        assert_eq!(says("*** ERROR: stopping"), "");
    }
}
