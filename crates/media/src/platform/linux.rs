use super::{Choice, Portal, args, choice};
use crate::audio::{ChanBuf, Defaults, read_f32};
use crate::ffmpeg;
use crate::sources::Proc;
use anyhow::{Context, Result};
use std::io::{BufReader, Write};
use std::os::fd::AsRawFd;
use std::process::{Command, Stdio};
use std::sync::Arc;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
use zionly_domain::model::{AudioDevice, Kind};

pub const FFMPEG_HELP: &str = "Pasang lewat pengelola paket, misalnya: sudo apt install ffmpeg";

pub const ADB_HELP: &str = "Pasang adb lewat pengelola paket: android-tools di Arch dan Fedora, atau adb di Ubuntu, Mint, dan Debian";

pub const AIRPLAY_HELP: &str =
    "Pasang UxPlay dulu: paket uxplay di Ubuntu, Mint, Debian, dan Fedora, atau uxplay dari AUR di Arch dan CachyOS";
pub const AIRPLAY_STOPPED: &str = "Penerima AirPlay berhenti sendiri";
/// Nama yang muncul di daftar Pencerminan Layar iPhone.
pub const AIRPLAY_NAME: &str = "Zionly Live Studio";
pub const AIRPLAY_HIDDEN: &str = "Pastikan iPhone dan komputer berada di Wi-Fi yang sama, dan Wi-Fi itu bukan jaringan tamu. Bila firewall aktif, buka jalurnya di Terminal:";
pub const AIRPLAY_FIREWALL: Option<&str> =
    Some("sudo ufw allow 5353/udp && sudo ufw allow 35100:35111/tcp && sudo ufw allow 35100:35111/udp");
/// Penerima AirPlay yang mungkin terpasang.
pub fn airplay_programs() -> Vec<std::path::PathBuf> {
    vec!["uxplay".into()]
}

/// Menghentikan program bila aplikasi ini berakhir mendadak, supaya tidak tertinggal di latar.
pub fn tie_to_us(c: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: antara fork dan exec hanya ada satu panggilan sistem, tanpa alokasi memori maupun kunci.
    unsafe {
        c.pre_exec(|| match libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error()),
        });
    }
}

/// Saluran bernama tempat program lain menulis seolah ke berkas biasa.
pub struct Pipe {
    dir: tempfile::TempDir,
    /// Pembaca yang selalu terbuka. Tanpa ini, penulis yang datang di sela pergantian pembaca akan dihentikan sistem.
    _reader: std::fs::File,
}

impl Pipe {
    pub fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let path = std::ffi::CString::new(dir.path().join("p").into_os_string().into_encoded_bytes())?;
        // SAFETY: `path` adalah teks C yang sah dan hidup selama panggilan.
        anyhow::ensure!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) } == 0, std::io::Error::last_os_error());
        let mut o = std::fs::OpenOptions::new();
        std::os::unix::fs::OpenOptionsExt::custom_flags(o.read(true), libc::O_NONBLOCK);
        let _reader = o.open(dir.path().join("p"))?;
        Ok(Self { dir, _reader })
    }
    pub fn address(&self) -> String {
        self.dir.path().join("p").to_string_lossy().into_owned()
    }
    /// Menunggu penulis berikutnya. Bacaannya berakhir saat penulis itu selesai.
    pub fn accept(&self) -> std::io::Result<std::fs::File> {
        std::fs::File::open(self.address())
    }
}

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn cameras() -> Vec<Choice> {
    let mut v: Vec<_> = std::fs::read_dir("/sys/class/video4linux")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| std::fs::read_to_string(e.path().join("index")).is_ok_and(|i| i.trim() == "0"))
        .map(|e| {
            let dev = format!("/dev/{}", e.file_name().to_string_lossy());
            let name = std::fs::read_to_string(e.path().join("name")).unwrap_or_default();
            choice(&dev, format!("{} ({dev})", name.trim()))
        })
        .collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

struct Monitor {
    name: String,
    x: i16,
    y: i16,
    w: u16,
    h: u16,
}

fn x11_monitors() -> Result<Vec<Monitor>> {
    let (c, n) = x11rb::connect(None)?;
    let root = c.setup().roots[n].root;
    let reply = c.randr_get_monitors(root, true)?.reply()?;
    reply
        .monitors
        .iter()
        .map(|m| {
            let name = String::from_utf8_lossy(&c.get_atom_name(m.name)?.reply()?.name).into_owned();
            Ok(Monitor { name, x: m.x, y: m.y, w: m.width, h: m.height })
        })
        .collect()
}

pub fn displays() -> Vec<Choice> {
    let list = x11_monitors().unwrap_or_default();
    list.iter().enumerate().map(|(i, m)| choice(&m.name, format!("Layar {} · {}×{}", i + 1, m.w, m.h))).collect()
}

fn x11_windows() -> Result<Vec<Choice>> {
    let (c, n) = x11rb::connect(None)?;
    let root = c.setup().roots[n].root;
    let atom = |s: &str| -> Result<u32> { Ok(c.intern_atom(false, s.as_bytes())?.reply()?.atom) };
    let (list, net_name, utf8) = (atom("_NET_CLIENT_LIST")?, atom("_NET_WM_NAME")?, atom("UTF8_STRING")?);
    let mut ids: Vec<Window> =
        c.get_property(false, root, list, AtomEnum::WINDOW, 0, 4096)?.reply()?.value32().map(|v| v.collect()).unwrap_or_default();
    if ids.is_empty() {
        ids = c.query_tree(root)?.reply()?.children;
    }
    let mut out = vec![];
    for w in ids {
        let mut name = c.get_property(false, w, net_name, utf8, 0, 1024)?.reply()?.value;
        if name.is_empty() {
            name = c.get_property(false, w, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 1024)?.reply()?.value;
        }
        if !name.is_empty() {
            out.push(choice(w.to_string(), String::from_utf8_lossy(&name)));
        }
    }
    Ok(out)
}

pub fn windows() -> Vec<Choice> {
    x11_windows().unwrap_or_default()
}

pub fn window_size(id: &str) -> Option<(u16, u16)> {
    let (c, _) = x11rb::connect(None).ok()?;
    let g = c.get_geometry(id.parse::<Window>().ok()?).ok()?.reply().ok()?;
    Some((g.width, g.height))
}

/// Daftar argumen masukan FFmpeg untuk dicoba berurutan.
pub fn capture_args(kind: &Kind, fps: u32) -> Result<Vec<Vec<String>>> {
    let rate = fps.to_string();
    let display = || std::env::var("DISPLAY").context("tidak ada layar X11; pakai sumber Layar (Wayland)");
    Ok(match kind {
        Kind::Camera { device, width, height, fps } => {
            let (size, rate) = (format!("{width}x{height}"), fps.to_string());
            vec![
                args(["-f", "v4l2", "-input_format", "mjpeg", "-video_size", &size, "-framerate", &rate, "-i", device]),
                args(["-f", "v4l2", "-video_size", &size, "-framerate", &rate, "-i", device]),
                args(["-f", "v4l2", "-i", device]),
            ]
        }
        Kind::Display { id, cursor } => {
            let list = x11_monitors()?;
            let m = list.iter().find(|m| m.name == *id).or(list.first()).context("layar tidak ditemukan")?;
            let input = format!("{}+{},{}", display()?, m.x, m.y);
            let size = format!("{}x{}", m.w, m.h);
            vec![args([
                "-f",
                "x11grab",
                "-draw_mouse",
                if *cursor { "1" } else { "0" },
                "-framerate",
                &rate,
                "-video_size",
                &size,
                "-i",
                &input,
            ])]
        }
        Kind::Window { id, .. } => {
            vec![args(["-f", "x11grab", "-draw_mouse", "0", "-framerate", &rate, "-window_id", id, "-i", &display()?])]
        }
        _ => anyhow::bail!("bukan sumber tangkapan"),
    })
}

/// Meminta izin lewat portal desktop, lalu membaca gambar dari PipeWire memakai GStreamer.
/// Hanya elemen dari GStreamer inti, paket base, dan plugin PipeWire yang dipakai, supaya berjalan di distro mana pun.
pub fn portal_capture(fps: u32) -> Result<Portal> {
    use ashpd::desktop::screencast::*;
    let (node, probe_fd, fd, keep) = pollster::block_on(async {
        let proxy = Screencast::new().await?;
        let session = proxy.create_session(Default::default()).await?;
        proxy
            .select_sources(
                &session,
                SelectSourcesOptions::default().set_cursor_mode(CursorMode::EMBEDDED).set_sources(SourceType::MONITOR | SourceType::WINDOW),
            )
            .await?;
        let streams = proxy.start(&session, None, Default::default()).await?.response()?;
        let node = streams.streams().first().context("tidak ada layar yang dipilih")?.pipe_wire_node_id();
        // Satu sambungan PipeWire tidak bisa dipakai dua proses, jadi minta dua.
        let probe_fd = proxy.open_pipe_wire_remote(&session, Default::default()).await?;
        let fd = proxy.open_pipe_wire_remote(&session, Default::default()).await?;
        anyhow::Ok((node, probe_fd, fd, (session, proxy)))
    })
    .context("izin berbagi layar tidak diberikan")?;

    let out = gst("-v", &probe_fd, node, &["num-buffers=1", "!", "fakesink"]).output().context(GST_HELP)?;
    let log = String::from_utf8_lossy(&out.stdout);
    let native = caps_size(&log).with_context(|| {
        let why = String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("PipeWire tidak mengirim gambar").to_owned();
        if why.contains("no element") { format!("{GST_HELP}. {why}") } else { why }
    })?;
    let size = limit(native);
    let caps = format!("video/x-raw,format=RGBA,framerate={fps}/1,width={},height={},pixel-aspect-ratio=1/1", size.0, size.1);
    let chain = ["!", "videorate", "!", "videoconvert", "!", "videoscale", "add-borders=true", "!", &caps, "!", "fdsink", "fd=1"];
    let child = gst("-q", &fd, node, &[&["do-timestamp=true"][..], &chain].concat()).spawn().context(GST_HELP)?;
    Ok(Portal { child, size, session: Box::new((fd, keep)) })
}

const GST_HELP: &str = "tangkapan layar di Wayland butuh gst-launch-1.0, GStreamer base, dan plugin PipeWire untuk GStreamer";

/// `mode`: `-v` mencetak format gambar ke stdout, `-q` membiarkan stdout untuk gambarnya saja.
fn gst(mode: &str, fd: &std::os::fd::OwnedFd, node: u32, rest: &[&str]) -> std::process::Command {
    use std::os::unix::process::CommandExt;
    let raw = fd.as_raw_fd();
    let mut c = ffmpeg::command("gst-launch-1.0");
    c.args([mode, "pipewiresrc"]).arg(format!("fd={raw}")).arg(format!("path={node}")).args(rest);
    // SAFETY: fcntl aman dipanggil di antara fork dan exec; fd tetap terbuka sampai spawn selesai.
    unsafe {
        c.pre_exec(move || if libc::fcntl(raw, libc::F_SETFD, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}

/// Mencari "width=(int)1920, height=(int)1080" di keluaran gst-launch -v.
fn caps_size(log: &str) -> Option<(usize, usize)> {
    let number = |key: &str| {
        let rest = &log[log.find(key)? + key.len()..];
        rest[..rest.find(|c: char| !c.is_ascii_digit())?].parse::<usize>().ok().filter(|n| *n > 0)
    };
    Some((number("width=(int)")?, number("height=(int)")?))
}

/// Sisi panjang paling besar 1920 dan ukurannya genap, sama seperti sumber lain.
fn limit((w, h): (usize, usize)) -> (usize, usize) {
    let k = (1920.0 / w.max(h) as f64).min(1.0);
    let even = |n: usize| ((n as f64 * k) as usize / 2 * 2).max(2);
    (even(w), even(h))
}

pub fn audio_devices() -> Vec<(AudioDevice, String)> {
    let mut v = vec![
        (AudioDevice::Mic("default".into()), "Mikrofon bawaan".to_owned()),
        (AudioDevice::Desktop("default".into()), "Suara komputer (bawaan)".to_owned()),
    ];
    for (_, c) in pulse_list("-sources") {
        let dev = if c.id.ends_with(".monitor") { AudioDevice::Desktop(c.id) } else { AudioDevice::Mic(c.id) };
        v.push((dev, c.name));
    }
    v
}

/// Speaker dan headphone yang tersedia.
pub fn audio_outputs() -> Vec<Choice> {
    pulse_list("-sinks").into_iter().map(|d| d.1).collect()
}

pub fn default_audio() -> Defaults {
    // `pactl` jauh lebih ringan daripada FFmpeg, tetapi tidak selalu terpasang.
    let info = Command::new("pactl").arg("info").env("LC_ALL", "C").stderr(Stdio::null()).output();
    if let Ok(o) = info
        && o.status.success()
    {
        return parse_defaults(&String::from_utf8_lossy(&o.stdout));
    }
    let first = |ask| pulse_list(ask).into_iter().find(|d| d.0).map(|d| d.1.id);
    Defaults { mic: first("-sources"), output: first("-sinks") }
}

fn parse_defaults(info: &str) -> Defaults {
    let find = |key: &str| info.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim().to_owned());
    Defaults { mic: find("Default Source:"), output: find("Default Sink:") }
}

/// Nama perangkat keluaran di balik sebuah nama tangkapan.
pub fn output_of(capture: &str) -> &str {
    capture.strip_suffix(".monitor").unwrap_or(capture)
}

/// Daftar perangkat dari server suara. Nilai pertama menandai perangkat bawaan.
fn pulse_list(ask: &str) -> Vec<(bool, Choice)> {
    let out = ffmpeg::ffmpeg().args([ask, "pulse"]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(pulse_device).collect()).unwrap_or_default()
}

/// Contoh baris: `* alsa_input.pci [Nama perangkat] (none)`
fn pulse_device(line: &str) -> Option<(bool, Choice)> {
    let (id, rest) = line.trim_start_matches(['*', ' ']).split_once(" [")?;
    let name = rest.rsplit_once(']').map_or(rest, |r| r.0);
    Some((line.starts_with('*'), choice(id, name)))
}

/// Mulai merekam satu perangkat audio. Berhenti saat nilai kembalian dibuang.
pub fn audio_capture(device: &AudioDevice, buf: Arc<ChanBuf>) -> Result<Proc> {
    let name = match device {
        AudioDevice::Mic(d) if d == "default" => "@DEFAULT_SOURCE@",
        AudioDevice::Desktop(d) if d == "default" => "@DEFAULT_MONITOR@",
        AudioDevice::Mic(d) | AudioDevice::Desktop(d) => d,
    };
    let mut child = ffmpeg::ffmpeg()
        .args(["-f", "pulse", "-fragment_size", "3840", "-ac", "2", "-ar", "48000", "-i", name])
        .args(["-ac", "2", "-ar", "48000", "-f", "f32le", "-flush_packets", "1", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let out = child.stdout.take().context("stdout")?;
    std::thread::spawn(move || {
        read_f32(BufReader::new(out), &buf);
        buf.set_ended();
    });
    Ok(Proc(child))
}

/// Keluaran headphone untuk pemantauan.
pub struct Headphones {
    child: Proc,
    tx: crossbeam_channel::Sender<Vec<[f32; 2]>>,
}

impl Headphones {
    pub fn open(device: &str) -> Result<Self> {
        let device = if device.is_empty() { "@DEFAULT_SINK@" } else { device };
        let mut child = ffmpeg::ffmpeg()
            .args(["-fflags", "nobuffer", "-probesize", "32", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0"])
            .args(["-f", "pulse", "-name", "Zionly Live Studio", "-device", device, "-buffer_duration", "60", "Pantauan"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let mut stdin = child.stdin.take().context("stdin")?;
        let (tx, rx) = crossbeam_channel::bounded::<Vec<[f32; 2]>>(16);
        std::thread::spawn(move || {
            for block in rx {
                let bytes: Vec<u8> = block.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
                if stdin.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child: Proc(child), tx })
    }
    pub fn play(&mut self, block: &[[f32; 2]]) {
        let _ = self.tx.try_send(block.to_vec());
    }
    pub fn alive(&mut self) -> bool {
        matches!(self.child.0.try_wait(), Ok(None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_audio_devices() {
        assert_eq!(pulse_device("* usb.stereo [Headset [USB] Pro] (none)"), Some((true, choice("usb.stereo", "Headset [USB] Pro"))));
        assert_eq!(pulse_device("  pci.monitor [Monitor of Speaker] (none)"), Some((false, choice("pci.monitor", "Monitor of Speaker"))));
        assert_eq!(pulse_device("Auto-detected sinks for pulse:"), None);
        let d = parse_defaults("Server Name: x\nDefault Sink: usb.stereo\nDefault Source: usb.mic\n");
        assert_eq!((d.output.as_deref(), d.mic.as_deref()), (Some("usb.stereo"), Some("usb.mic")));
    }

    #[test]
    fn reads_capture_size() {
        let log =
            "/GstPipeWireSrc:pipewiresrc0.GstPad:src: caps = video/x-raw, format=(string)BGRx, width=(int)2560, height=(int)1440, x=1\n";
        assert_eq!(caps_size(log), Some((2560, 1440)));
        assert_eq!(caps_size("tanpa caps"), None);
        assert_eq!((limit((2560, 1440)), limit((801, 601))), ((1920, 1080), (800, 600)));
    }
}
