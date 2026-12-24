use super::{Choice, args, choice};
use crate::audio::{ChanBuf, read_f32};
use crate::ffmpeg;
use crate::sources::Proc;
use anyhow::{Context, Result};
use std::io::{BufReader, Write};
use std::process::{Child, Stdio};
use std::sync::Arc;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
use zionly_domain::model::{AudioDevice, Kind};

pub const FFMPEG_HELP: &str = "Pasang lewat pengelola paket, misalnya: sudo apt install ffmpeg";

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
pub fn portal_capture(fps: u32) -> Result<(Child, Box<dyn std::any::Any + Send>)> {
    use ashpd::desktop::screencast::*;
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;
    let (node, fd, session, proxy) = pollster::block_on(async {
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
        let fd = proxy.open_pipe_wire_remote(&session, Default::default()).await?;
        anyhow::Ok((node, fd, session, proxy))
    })
    .context("izin berbagi layar tidak diberikan")?;
    let raw = fd.as_raw_fd();
    let mut c = ffmpeg::command("gst-launch-1.0");
    c.args(["-q", "pipewiresrc"]).arg(format!("fd={raw}")).arg(format!("path={node}")).args([
        "do-timestamp=true",
        "!",
        "videorate",
        "!",
        &format!("video/x-raw,framerate={fps}/1"),
        "!",
        "videoconvert",
        "!",
        "video/x-raw,format=RGB",
        "!",
        "pnmenc",
        "!",
        "fdsink",
        "fd=1",
    ]);
    // SAFETY: fcntl aman dipanggil di antara fork dan exec; fd tetap terbuka sampai spawn selesai.
    unsafe {
        c.pre_exec(move || if libc::fcntl(raw, libc::F_SETFD, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    let child = c
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("butuh paket gstreamer1.0-tools dan gstreamer1.0-pipewire")?;
    Ok((child, Box::new((fd, session, proxy))))
}

pub fn audio_devices() -> Vec<(AudioDevice, String)> {
    let mut v = vec![
        (AudioDevice::Mic("default".into()), "Mikrofon bawaan".to_owned()),
        (AudioDevice::Desktop("default".into()), "Suara komputer (bawaan)".to_owned()),
    ];
    let out = ffmpeg::ffmpeg().args(["-sources", "pulse"]).output();
    for line in out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default().lines() {
        // Contoh: "* alsa_input.pci [Nama perangkat] (none)"
        let line = line.trim_start_matches(['*', ' ']);
        let Some((id, rest)) = line.split_once(" [") else { continue };
        let name = rest.rsplit_once(']').map_or(rest, |r| r.0);
        let dev = if id.ends_with(".monitor") { AudioDevice::Desktop(id.into()) } else { AudioDevice::Mic(id.into()) };
        v.push((dev, name.to_owned()));
    }
    v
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
    pub fn open() -> Result<Self> {
        let mut child = ffmpeg::ffmpeg()
            .args(["-fflags", "nobuffer", "-probesize", "32", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0"])
            .args(["-f", "pulse", "-buffer_duration", "60", "Zionly"])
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
