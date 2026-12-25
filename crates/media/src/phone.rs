//! Layar, kamera, dan suara ponsel Android lewat USB atau Wi-Fi. Program kecil dari scrcpy dijalankan di ponsel dengan `adb`,
//! lalu gambarnya mengalir sebagai H.264 lewat soket lokal. Tidak ada yang dipasang permanen di ponsel.
use crate::audio::stereo_s16;
use crate::ffmpeg;
use crate::h264::Screen;
use crate::platform::{ADB_HELP, Choice, choice};
use crate::sources::{Proc, Slot};
use anyhow::{Context, Result};
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use zionly_domain::model::{PhoneQuality, PhoneView};

const SERVER: &[u8] = include_bytes!("../../../assets/ponsel/scrcpy-server-4.0.jar");
/// Harus sama dengan berkas di atas; server menolak versi lain.
const VERSION: &str = "4.0";
const ON_PHONE: &str = "/data/local/tmp/zionly-ponsel.jar";
/// Jeda baca soket, supaya perintah berhenti cepat ditanggapi.
const TICK: Duration = Duration::from_millis(200);

/// `adb` di PATH, atau di folder bawaan Android Studio.
fn find_adb() -> Option<PathBuf> {
    let exe = format!("adb{}", std::env::consts::EXE_SUFFIX);
    let sdk = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].into_iter().filter_map(std::env::var_os).map(PathBuf::from);
    let usual = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Android/Sdk"));
    let home = std::env::var_os("HOME").map(|d| PathBuf::from(d).join("Android/Sdk"));
    let candidates = sdk.chain(usual).chain(home).map(|d| d.join("platform-tools").join(&exe));
    std::iter::once(PathBuf::from(&exe)).chain(candidates).find(|p| adb(p, &["version"]).is_ok())
}

/// Menjalankan `adb` sampai selesai dan mengembalikan keluarannya.
fn adb(path: &Path, args: &[&str]) -> Result<String> {
    let out = ffmpeg::command(path).args(args).stdin(Stdio::null()).output().context("adb tidak bisa dijalankan")?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
    anyhow::ensure!(out.status.success(), "adb: {}", text(&out.stderr));
    Ok(text(&out.stdout))
}

/// Isi `adb devices -l`: ponsel yang siap, dan apakah ada yang belum memberi izin.
fn parse_devices(text: &str) -> (Vec<Choice>, bool) {
    let mut locked = false;
    let ready = text.lines().skip_while(|l| !l.starts_with("List of devices")).skip(1).filter_map(|l| {
        let mut words = l.split_whitespace();
        let (id, state) = (words.next()?, words.next()?);
        locked |= state == "unauthorized";
        let model = words.find_map(|w| w.strip_prefix("model:")).unwrap_or(id).replace('_', " ");
        let name = if is_wifi(id) { format!("{model} (Wi-Fi)") } else { model };
        (state == "device").then(|| choice(id, name))
    });
    (ready.collect(), locked)
}

/// Ponsel yang tersambung, atau alasan mengapa tidak ada yang bisa dipakai.
pub fn phones() -> Result<Vec<Choice>> {
    let path = find_adb().context(ADB_HELP)?;
    let (ready, locked) = parse_devices(&adb(&path, &["devices", "-l"])?);
    if ready.is_empty() {
        anyhow::ensure!(!locked, "Buka kunci ponsel, lalu setujui \"Izinkan debugging USB\"");
        anyhow::bail!(
            "Belum ada ponsel. Pertama kali saja: di Setelan, Tentang ponsel, ketuk Nomor versi tujuh kali, lalu aktifkan Debugging USB di Opsi pengembang. Setelah itu colokkan kabelnya dan tekan Izinkan di ponsel"
        );
    }
    Ok(ready)
}

/// Ponsel di jaringan dikenali dari alamatnya, atau dari nama layanannya sejak Android 11.
pub fn is_wifi(id: &str) -> bool {
    id.contains(':') || id.contains("_adb-tls-connect")
}

/// Memindahkan ponsel yang sedang tercolok USB ke Wi-Fi, lalu mengembalikan alamat barunya.
pub fn move_to_wifi(id: &str) -> Result<String> {
    move_with(&find_adb().context(ADB_HELP)?, id)
}

fn move_with(path: &Path, id: &str) -> Result<String> {
    let routes = adb(path, &["-s", id, "shell", "ip", "-f", "inet", "addr", "show", "wlan0"])?;
    let ip = wifi_address(&routes).context("Ponsel belum tersambung ke Wi-Fi. Sambungkan ke Wi-Fi yang sama dengan komputer ini")?;
    adb(path, &["-s", id, "tcpip", "5555"])?;
    let address = format!("{ip}:5555");
    // Layanan di ponsel mulai ulang dulu, jadi percobaan pertama wajar gagal.
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        match join(path, &address) {
            Err(e) if Instant::now() > end => return Err(e),
            Err(_) => {}
            Ok(()) => return Ok(address),
        }
    }
}

fn wifi_address(text: &str) -> Option<&str> {
    let mut words = text.split_whitespace();
    words.find(|w| *w == "inet")?;
    words.next()?.split('/').next()
}

/// `adb connect` melaporkan kegagalan lewat tulisan, sedangkan kode keluarnya tetap berhasil.
fn join(path: &Path, address: &str) -> Result<()> {
    let said = adb(path, &["connect", address])?;
    let fine = said.contains("connected to") && !said.contains("cannot") && !said.contains("failed");
    anyhow::ensure!(fine, "Ponsel di {address} tidak menjawab. Pastikan Wi-Fi-nya sama dan proses debug nirkabel masih aktif");
    Ok(())
}

/// Menyambungkan ponsel tanpa kabel. Kode hanya diperlukan sekali, saat memasangkan ponsel dengan komputer ini.
pub fn connect_wifi(address: &str, code: &str) -> Result<String> {
    connect_with(&find_adb().context(ADB_HELP)?, address.trim(), code.trim())
}

fn connect_with(path: &Path, address: &str, code: &str) -> Result<String> {
    let (ip, port) = address.rsplit_once(':').unwrap_or((address, ""));
    let right = ip.parse::<std::net::IpAddr>().is_ok() && (port.is_empty() || port.parse::<u16>().is_ok());
    anyhow::ensure!(right, "Isi alamat seperti yang tertulis di ponsel, misalnya 192.168.1.20:37123");
    if code.is_empty() {
        let address = if port.is_empty() { format!("{ip}:5555") } else { address.to_owned() };
        return join(path, &address).map(|()| address);
    }
    let said = adb(path, &["pair", address, code]).unwrap_or_else(|e| format!("{e:#}"));
    anyhow::ensure!(
        said.contains("Successfully paired"),
        "Ponsel belum bisa dipasangkan. Di Proses debug nirkabel, buka lagi penyambungan dengan kode, lalu isi alamat dan kode yang baru ({})",
        said.trim_start_matches("adb: ")
    );
    // Port untuk memasangkan berbeda dengan port untuk menyambung, yang diumumkan ponsel di jaringan.
    let end = Instant::now() + Duration::from_secs(6);
    while Instant::now() < end {
        let list = adb(path, &["mdns", "services"]).unwrap_or_default();
        if let Some(a) = announced(&list, ip)
            && join(path, a).is_ok()
        {
            return Ok(a.to_owned());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    anyhow::bail!("Ponsel sudah dipasangkan. Sekarang kosongkan kode, lalu isi alamat yang tertulis di halaman Proses debug nirkabel")
}

/// Alamat menyambung milik ponsel dengan IP ini, dari `adb mdns services`.
fn announced<'a>(list: &'a str, ip: &str) -> Option<&'a str> {
    let line = list.lines().find(|l| l.contains("_adb-tls-connect") && l.contains(&format!("{ip}:")))?;
    line.split_whitespace().last()
}

/// Yang diminta dari ponsel.
#[derive(Clone, Copy)]
pub(crate) struct Ask {
    pub view: PhoneView,
    pub sound: bool,
    pub quality: PhoneQuality,
    pub fps: u32,
}

pub(crate) fn run(slot: &Arc<Slot>, device: &str, ask: Ask) -> Result<()> {
    anyhow::ensure!(ffmpeg::wait_available(), "FFmpeg belum terpasang");
    let mut found = phones();
    let listed = found.as_ref().is_ok_and(|l| l.iter().any(|c| c.id == device));
    if device.contains(':') && !listed {
        // Sambungan Wi-Fi hilang saat komputer atau ponsel dimatikan, jadi dicoba lagi dari alamat terakhirnya.
        join(&find_adb().context(ADB_HELP)?, device)?;
        found = phones();
    }
    let ready = found?;
    let id = ready.iter().find(|c| c.id == device).or(ready.first().filter(|_| device.is_empty()));
    let id = &id.context("Ponsel yang dipilih tidak tersambung")?.id;
    mirror(slot, &find_adb().context(ADB_HELP)?, id, ask)
}

/// Pilihan untuk server di ponsel. Tanpa kendali: Zionly hanya melihat, tidak menyentuh ponsel.
fn server_args(name: u32, Ask { view, sound, quality, fps }: Ask) -> Vec<String> {
    let mut v: Vec<String> = vec![format!("scid={name:08x}"), format!("audio={sound}"), format!("max_fps={fps}")];
    v.extend(["tunnel_forward=true", "control=false", "cleanup=false"].map(String::from));
    let (side, rate) = match quality {
        PhoneQuality::Full => (1920, 16_000_000),
        PhoneQuality::Light => (1280, 4_000_000),
    };
    v.extend([format!("max_size={side}"), format!("video_bit_rate={rate}")]);
    // Yang dipakai hanya panjang tiap paket, bukan nama ponsel dan keterangan lain.
    v.extend(["send_device_meta=false", "send_dummy_byte=false", "send_stream_meta=false"].map(String::from));
    if sound {
        // Suara mentah tidak perlu dibuka lagi oleh FFmpeg, jadi tidak menambah jeda.
        v.push("audio_codec=raw".into());
    }
    let facing = match view {
        PhoneView::Screen => return v,
        PhoneView::Back => "back",
        PhoneView::Front => "front",
    };
    v.extend(["video_source=camera".into(), format!("camera_facing={facing}"), "audio_source=mic".into()]);
    v
}

fn mirror(slot: &Arc<Slot>, path: &Path, id: &str, ask: Ask) -> Result<()> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let jar = tempfile::NamedTempFile::new()?;
    std::fs::write(jar.path(), SERVER)?;
    adb(path, &["-s", id, "push", &jar.path().to_string_lossy(), ON_PHONE])?;
    // Nama soket dibuat beda untuk tiap aplikasi dan tiap sumber.
    let name = (std::process::id() << 8 | (NEXT.fetch_add(1, Ordering::Relaxed) & 0xff)) & 0x7fff_ffff;
    let port = adb(path, &["-s", id, "forward", "tcp:0", &format!("localabstract:scrcpy_{name:08x}")])?;
    let _tunnel = Tunnel { adb: path, id, port: &port };
    let number: u16 = port.parse().context("adb tidak memberi nomor port")?;

    let mut c = ffmpeg::command(path);
    c.args(["-s", id, "shell", &format!("CLASSPATH={ON_PHONE}"), "app_process", "/", "com.genymobile.scrcpy.Server", VERSION]);
    let mut child = Proc(c.args(server_args(name, ask)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?);
    let (out, err) = (child.0.stdout.take().context("stdout")?, child.0.stderr.take().context("stderr")?);
    // Server menulis kesalahannya ke salah satu dari keduanya, tergantung versi Android.
    let said = std::thread::spawn(move || last_error(out.chain(err)));

    let result = connect(slot, number, &mut child).and_then(|video| {
        if ask.sound {
            // Berakhir sendiri: soketnya ditutup begitu server di ponsel berhenti.
            let s = stream(slot, TcpStream::connect(("127.0.0.1", number))?)?;
            let to = slot.clone();
            std::thread::spawn(move || {
                if let Err(e) = sound_from(BufReader::new(s), &to) {
                    log::warn!("suara ponsel: {e:#}");
                }
            });
        }
        decode(slot, BufReader::new(stream(slot, video)?), ask.fps)
    });
    drop(child);
    let said = said.join().ok().flatten();
    if slot.stopped() {
        return Ok(());
    }
    match said {
        Some(line) => anyhow::bail!("Ponsel: {line}"),
        None => result.and(Err(anyhow::anyhow!("Ponsel terputus"))),
    }
}

struct Tunnel<'a> {
    adb: &'a Path,
    id: &'a str,
    port: &'a str,
}
impl Drop for Tunnel<'_> {
    fn drop(&mut self) {
        if let Err(e) = adb(self.adb, &["-s", self.id, "forward", "--remove", &format!("tcp:{}", self.port)]) {
            // Biasanya karena kabelnya sudah dicabut, dan `adb` melepas salurannya sendiri.
            log::info!("saluran ponsel tidak dilepas: {e:#}");
        }
    }
}

fn last_error(r: impl Read) -> Option<String> {
    let lines = BufReader::new(r).lines().map_while(Result::ok);
    let line = lines.filter(|l| l.contains("ERROR") || l.contains("Exception")).last()?;
    Some(line.trim_start_matches("[server] ERROR: ").to_owned())
}

/// Menunggu server di ponsel siap. `adb` selalu menerima sambungan, lalu langsung menutupnya bila server belum mendengarkan.
fn connect(slot: &Slot, port: u16, server: &mut Proc) -> Result<TcpStream> {
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end && !slot.stopped() {
        let s = TcpStream::connect(("127.0.0.1", port))?;
        s.set_read_timeout(Some(TICK))?;
        match s.peek(&mut [0]) {
            Ok(1..) => return Ok(s),
            Err(e) if waiting(&e) => return Ok(s),
            _ => {}
        }
        anyhow::ensure!(server.0.try_wait()?.is_none(), "Program di ponsel berhenti sendiri");
        std::thread::sleep(Duration::from_millis(100));
    }
    anyhow::bail!("Ponsel tidak menjawab")
}

fn waiting(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted)
}

fn stream(slot: &Arc<Slot>, conn: TcpStream) -> Result<Stream> {
    conn.set_read_timeout(Some(TICK))?;
    Ok(Stream { conn, slot: slot.clone() })
}

/// Soket yang sabar menunggu data, tetapi berhenti begitu sumbernya dihapus.
struct Stream {
    conn: TcpStream,
    slot: Arc<Slot>,
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while !self.slot.stopped() {
            match self.conn.read(buf) {
                Err(e) if waiting(&e) => {}
                r => return r,
            }
        }
        Ok(0)
    }
}

/// Satu paket dari server: 8 byte waktu dan tanda, 4 byte panjang, lalu isinya. Kosong bila sambungannya berakhir.
fn packet(r: &mut impl Read) -> Result<Option<(bool, Vec<u8>)>> {
    const SETUP: u64 = 1 << 62;
    let mut head = [0; 12];
    if r.read_exact(&mut head).is_err() {
        return Ok(None);
    }
    let [a, b, c, d, e, f, g, h, len @ ..] = head;
    let len = u32::from_be_bytes(len) as usize;
    anyhow::ensure!(len < 1 << 26, "data dari ponsel tidak dikenali");
    let mut data = vec![0; len];
    if r.read_exact(&mut data).is_err() {
        return Ok(None);
    }
    Ok(Some((u64::from_be_bytes([a, b, c, d, e, f, g, h]) & SETUP != 0, data)))
}

fn sound_from(mut r: impl Read, slot: &Slot) -> Result<()> {
    while let Some((_, pcm)) = packet(&mut r)? {
        slot.audio.push(&stereo_s16(&pcm));
    }
    Ok(())
}

/// Meneruskan H.264 ke FFmpeg sampai ponsel terputus.
fn decode(slot: &Arc<Slot>, mut r: impl Read, fps: u32) -> Result<()> {
    let mut screen = Screen::new(slot, fps);
    while let Some((is_setup, data)) = packet(&mut r)? {
        if is_setup {
            screen.setup(&data)?;
        } else {
            screen.picture(&data)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn device_list_is_understood() {
        let text = "* daemon started successfully\nList of devices attached\n\
            R58N12 device usb:1-2 product:a51 model:SM_A515F device:a51 transport_id:1\n\
            192.168.1.20:5555 device product:a51 model:SM_A515F device:a51 transport_id:2\n\
            emulator-5554 offline\nZX1 unauthorized usb:1-3\n";
        let (ready, locked) = parse_devices(text);
        assert_eq!(ready, [choice("R58N12", "SM A515F"), choice("192.168.1.20:5555", "SM A515F (Wi-Fi)")]);
        assert!(locked);
        assert_eq!(parse_devices("List of devices attached\n"), (vec![], false));
    }

    /// Paket seperti yang dikirim server: satu paket ukuran, lalu satu paket per gambar.
    fn packets(size: &str, frames: u32) -> Vec<u8> {
        let src = format!("testsrc=s={size}:r=30");
        let mut c = ffmpeg::ffmpeg();
        c.args(["-f", "lavfi", "-i", &src, "-frames:v", &frames.to_string(), "-pix_fmt", "yuv420p"]);
        c.args(["-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-x264-params", "aud=1:slices=1:threads=1"]);
        let raw = c.args(["-f", "h264", "pipe:1"]).output().unwrap().stdout;
        let mark = [0, 0, 0, 1, 9];
        let starts: Vec<_> = (0..raw.len() - 5).filter(|&i| raw[i..i + 5] == mark).chain([raw.len()]).collect();
        assert_eq!(starts.len() as u32, frames + 1);
        let mut out = vec![];
        let mut add = |flags: u64, d: &[u8]| {
            out.extend(flags.to_be_bytes());
            out.extend((d.len() as u32).to_be_bytes());
            out.extend(d);
        };
        for (n, w) in starts.windows(2).enumerate() {
            let unit = &raw[w[0] + 6..w[1]];
            if n == 0 {
                // Keterangan ukuran dipisah dari gambar pertama, seperti yang dilakukan MediaCodec.
                let cut = (0..unit.len() - 5).find(|&i| unit[i..i + 3] == [0, 0, 1] && matches!(unit[i + 3] & 0x1f, 5 | 6)).unwrap();
                add(1 << 62, &unit[..cut]);
                add(0, &unit[cut..]);
            } else {
                add(0, unit);
            }
        }
        out
    }

    fn shown(slot: &Slot, w: usize) -> bool {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if slot.frame.lock().as_ref().is_some_and(|f| f.w == w) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[cfg(unix)]
    fn fake_adb(dir: &Path, answers: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let fake = dir.join("adb");
        let script = format!("#!/bin/sh\necho \"$*\" >> {}\ncase \"$*\" in\n{answers}\nesac\n", dir.join("log").display());
        std::fs::write(&fake, script).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Tes lain yang sedang membuat proses bisa menahan berkas ini sebentar.
        while adb(&fake, &["version"]).is_err() {
            std::thread::sleep(Duration::from_millis(5));
        }
        fake
    }

    #[cfg(unix)]
    #[test]
    fn a_plugged_phone_moves_to_wifi() {
        let dir = tempfile::tempdir().unwrap();
        let answers = "*'show wlan0') echo '24: wlan0: <UP> mtu 1500'; echo '    inet 192.168.1.20/24 brd 192.168.1.255 scope global wlan0';;\n\
            connect*) echo 'connected to 192.168.1.20:5555';;";
        assert_eq!(move_with(&fake_adb(dir.path(), answers), "HP1").unwrap(), "192.168.1.20:5555");
        let said = std::fs::read_to_string(dir.path().join("log")).unwrap();
        assert!(said.contains("-s HP1 tcpip 5555\nconnect 192.168.1.20:5555"), "{said}");
        let away = fake_adb(dir.path(), "*wlan0) echo '24: wlan0: <NO-CARRIER>';;");
        assert!(move_with(&away, "HP1").unwrap_err().to_string().contains("belum tersambung ke Wi-Fi"));
    }

    #[cfg(unix)]
    #[test]
    fn a_phone_pairs_with_a_code_and_connects_on_its_other_port() {
        let dir = tempfile::tempdir().unwrap();
        let answers = "'pair 192.168.1.20:41000 123456') echo 'Successfully paired to 192.168.1.20:41000 [guid=adb-X]';;\n\
            pair*) echo 'Failed: Wrong password' >&2; exit 1;;\n\
            mdns*) printf 'List of discovered mdns services\\nadb-Y\\t_adb-tls-connect._tcp\\t192.168.1.9:1\\n';\n\
            printf 'adb-X\\t_adb-tls-connect._tcp\\t192.168.1.20:37123\\n';;\n\
            connect*:37123) echo 'connected to 192.168.1.20:37123';;\n\
            connect*) echo 'failed to connect to 192.168.1.20:5555';;";
        let adb = fake_adb(dir.path(), answers);
        assert_eq!(connect_with(&adb, "192.168.1.20:41000", "123456").unwrap(), "192.168.1.20:37123");
        assert_eq!(connect_with(&adb, "192.168.1.20:37123", "").unwrap(), "192.168.1.20:37123");
        let fails = |a, c| connect_with(&adb, a, c).unwrap_err().to_string();
        assert!(fails("192.168.1.20:41000", "000000").contains("belum bisa dipasangkan"));
        assert!(fails("192.168.1.20", "").contains("tidak menjawab"));
        assert!(fails("ponsel saya", "").contains("Isi alamat"));
    }

    /// Dari `adb` sampai gambar dan suara, dengan `adb` tiruan dan tes ini sebagai ponselnya.
    #[cfg(unix)]
    #[test]
    fn a_phone_is_mirrored_from_start_to_end() {
        ffmpeg::locate("");
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let answers = format!("*'forward tcp:0'*) echo {};;\n*' shell '*) exec sleep 30;;", l.local_addr().unwrap().port());
        let fake = fake_adb(dir.path(), &answers);
        let slot = Arc::new(Slot::default());
        let s = slot.clone();
        let ask = Ask { view: PhoneView::Front, sound: true, quality: PhoneQuality::Light, fps: 30 };
        let t = std::thread::spawn(move || mirror(&s, &fake, "HP1", ask));
        let mut video = l.accept().unwrap().0;
        let mut sound = l.accept().unwrap().0;
        video.write_all(&packets("360x640", 2)).unwrap();
        sound.write_all(&[&[0; 8][..], &8u32.to_be_bytes(), &[0, 64, 0, 192, 0, 64, 0, 192]].concat()).unwrap();
        assert!(shown(&slot, 360), "{:?}", slot.error.lock());
        assert_eq!(slot.audio.waiting(), 2);
        slot.stop.store(true, Ordering::Relaxed);
        t.join().unwrap().unwrap();
        let said = std::fs::read_to_string(dir.path().join("log")).unwrap();
        assert!(said.contains("camera_facing=front") && said.contains("control=false"), "{said}");
        assert!(said.contains("forward --remove"), "saluran harus dilepas: {said}");
    }

    #[test]
    fn rotating_the_phone_changes_the_picture_size() {
        ffmpeg::locate("");
        let (tall, wide) = (packets("360x640", 3), packets("640x360", 1));
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut phone = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let conn = l.accept().unwrap().0;
        let slot = Arc::new(Slot::default());
        let s = slot.clone();
        let t = std::thread::spawn(move || decode(&s, BufReader::new(stream(&s, conn).unwrap()), 30));
        phone.write_all(&tall).unwrap();
        assert!(shown(&slot, 360), "gambar tegak tidak muncul");
        // Satu gambar saja sudah harus tampil, tanpa menunggu gambar berikutnya.
        phone.write_all(&wide).unwrap();
        assert!(shown(&slot, 640), "gambar mendatar tidak muncul");
        slot.stop.store(true, Ordering::Relaxed);
        t.join().unwrap().unwrap();
    }
}
