use super::{Choice, args, choice};
use crate::audio::{ChanBuf, Defaults};
use crate::ffmpeg;
use crate::frame::Frame;
use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, EnumDisplayMonitors, GetStockObject, HDC, HMONITOR, InvalidateRect};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_INBOUND;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GCLP_HBRBACKGROUND, GetWindowTextW, IsIconic, IsWindowVisible, SetClassLongPtrW,
};
use windows::core::{BOOL, HSTRING};
use zionly_domain::model::{AudioDevice, Kind};

pub const FFMPEG_HELP: &str = "Buka Terminal lalu jalankan: winget install Gyan.FFmpeg, kemudian mulai ulang aplikasi";

pub const ADB_HELP: &str = "Buka Terminal lalu jalankan: winget install Google.PlatformTools, kemudian mulai ulang aplikasi";

pub const AIRPLAY_HELP: &str = "Buka Terminal lalu jalankan: winget install leapbtw.uxplay, lalu buka uxplay-windows sekali dan setujui pemasangan Bonjour. Setelah itu keluarkan lewat ikonnya di dekat jam, kemudian coba lagi";
/// uxplay-windows hanya mau berjalan satu, dan memulai ulang dirinya setelah memasang Bonjour.
pub const AIRPLAY_STOPPED: &str = "uxplay-windows sudah berjalan sendiri. Klik kanan ikonnya di dekat jam, pilih Quit, lalu coba lagi. Di Windows hanya satu iPhone yang bisa tersambung";
/// Nama yang muncul di daftar Pencerminan Layar iPhone. uxplay-windows selalu memakai namanya sendiri.
pub const AIRPLAY_NAME: &str = "uxplay-windows";
pub const AIRPLAY_HIDDEN: &str = "Pastikan iPhone dan komputer berada di Wi-Fi yang sama, dan Wi-Fi itu bukan jaringan tamu. Saat Windows Firewall bertanya soal uxplay-windows, pilih Izinkan. Bila uxplay-windows sudah berjalan sendiri, keluarkan dulu lewat ikonnya di dekat jam.";
pub const AIRPLAY_FIREWALL: Option<&str> = None;
/// Penerima AirPlay yang mungkin terpasang.
pub fn airplay_programs() -> Vec<std::path::PathBuf> {
    let installed = std::env::var_os("ProgramFiles").map(|d| std::path::Path::new(&d).join("uxplay-windows/uxplay-windows.exe"));
    std::iter::once("uxplay.exe".into()).chain(installed).collect()
}

pub fn tie_to_us(_: &mut std::process::Command) {}

/// Saluran bernama tempat program lain menulis seolah ke berkas biasa.
pub struct Pipe {
    name: String,
    /// Selalu sudah siap disambungi, supaya penulis baru tidak ditolak selama yang lama masih dibaca.
    next: Mutex<OwnedHandle>,
}

impl Pipe {
    pub fn new() -> Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Garis miring biasa juga diterima Windows, dan tidak perlu digandakan di dalam perintah GStreamer.
        let name = format!("//./pipe/zionly-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let next = Mutex::new(Self::door(&name)?);
        Ok(Self { name, next })
    }
    fn door(name: &str) -> std::io::Result<OwnedHandle> {
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: namanya hidup selama panggilan, dan pegangan yang sah langsung dimiliki `OwnedHandle`.
        unsafe {
            let h = CreateNamedPipeW(&HSTRING::from(name), PIPE_ACCESS_INBOUND, mode, PIPE_UNLIMITED_INSTANCES, 0, 1 << 20, 0, None);
            if h.is_invalid() { Err(std::io::Error::last_os_error()) } else { Ok(OwnedHandle::from_raw_handle(h.0)) }
        }
    }
    pub fn address(&self) -> String {
        self.name.clone()
    }
    /// Menunggu penulis berikutnya. Bacaannya berakhir saat penulis itu selesai.
    pub fn accept(&self) -> std::io::Result<std::fs::File> {
        let mut next = self.next.lock();
        // SAFETY: pegangannya dijaga kunci di atas dan masih terbuka.
        if let Err(e) = unsafe { ConnectNamedPipe(HANDLE(next.as_raw_handle()), None) }
            && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
        {
            return Err(e.into());
        }
        Ok(std::mem::replace(&mut *next, Self::door(&self.name)?).into())
    }
}

pub fn is_wayland() -> bool {
    false
}

pub fn wants_desktop_frame() -> bool {
    false
}

/// Menghapus isi lama di belakang semua jendela aplikasi ini.
///
/// Gambar aplikasi ditumpuk Windows di atas kanvas bawaan jendela, dan kanvas yang belum pernah diisi tampil putih di
/// balik jendela yang tembus pandang. Hitam di kanvas itu berarti tembus pandang. Semua jendela memakai kelas yang sama,
/// jadi cukup diatur dari salah satunya, sebelum yang lain dibuat.
pub fn clear_behind_windows(window: isize) {
    let window = HWND(window as *mut _);
    // SAFETY: pegangan jendelanya milik aplikasi ini dan masih terbuka. Kuas bawaan sistem tidak perlu dilepas.
    unsafe {
        SetClassLongPtrW(window, GCLP_HBRBACKGROUND, GetStockObject(BLACK_BRUSH).0 as isize);
        let _ = InvalidateRect(Some(window), None, true);
    }
}

pub fn cameras() -> Vec<Choice> {
    let log = ffmpeg::stderr_of(&["-list_devices", "true", "-f", "dshow", "-i", "dummy"]);
    parse_dshow(&log)
}

fn parse_dshow(log: &str) -> Vec<Choice> {
    // Contoh: [dshow @ 0x..] "HD Webcam" (video)
    let mut section = "";
    let mut out = vec![];
    for l in log.lines() {
        if l.contains("DirectShow video devices") {
            section = "video";
        } else if l.contains("DirectShow audio devices") {
            section = "audio";
        }
        let mut parts = l.split('"');
        let (Some(_), Some(name), Some(tail)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let video = tail.contains("(video)") || (tail.trim().is_empty() && section == "video");
        if video && !l.contains("Alternative name") {
            out.push(choice(name, name));
        }
    }
    out
}

fn monitor_rects() -> Vec<RECT> {
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, out: LPARAM) -> BOOL {
        // SAFETY: `out` menunjuk Vec milik pemanggil selama enumerasi, `r` diberikan oleh Windows.
        unsafe { (*(out.0 as *mut Vec<RECT>)).push(*r) };
        true.into()
    }
    let mut v: Vec<RECT> = vec![];
    // SAFETY: pointer hanya dipakai selama panggilan sinkron ini.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize)) };
    v
}

pub fn displays() -> Vec<Choice> {
    monitor_rects()
        .iter()
        .enumerate()
        .map(|(i, r)| choice(i.to_string(), format!("Layar {} · {}×{}", i + 1, r.right - r.left, r.bottom - r.top)))
        .collect()
}

pub fn windows() -> Vec<Choice> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        // SAFETY: `out` menunjuk Vec milik pemanggil selama enumerasi.
        unsafe {
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && cloaked == 0 {
                let mut buf = [0u16; 512];
                let n = GetWindowTextW(h, &mut buf);
                if n > 0 {
                    let name = String::from_utf16_lossy(&buf[..n as usize]);
                    (*(out.0 as *mut Vec<Choice>)).push(choice((h.0 as usize).to_string(), name));
                }
            }
        }
        true.into()
    }
    let mut v: Vec<Choice> = vec![];
    // SAFETY: pointer hanya dipakai selama panggilan sinkron ini.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize)) };
    v
}

pub fn window_size(_: &str) -> Option<(u16, u16)> {
    None // gfxcapture menangani perubahan ukuran sendiri.
}

pub fn capture_args(kind: &Kind, fps: u32) -> Result<Vec<Vec<String>>> {
    let rate = fps.to_string();
    let lavfi = |g: String| args(["-f", "lavfi", "-i", &format!("{g},hwdownload,format=bgra,fps={fps}")]);
    let modern = ffmpeg::has_filter("gfxcapture");
    Ok(match kind {
        Kind::Camera { device, width, height, fps } => {
            let (size, rate, input) = (format!("{width}x{height}"), fps.to_string(), format!("video={device}"));
            let base = ["-f", "dshow", "-rtbufsize", "256M"];
            vec![
                [&base[..], &["-video_size", &size, "-framerate", &rate, "-vcodec", "mjpeg", "-i", &input]].concat(),
                [&base[..], &["-video_size", &size, "-framerate", &rate, "-i", &input]].concat(),
                [&base[..], &["-i", &input]].concat(),
            ]
            .into_iter()
            .map(|v| v.into_iter().map(String::from).collect())
            .collect()
        }
        Kind::Display { id, cursor } => {
            let i: usize = id.parse().unwrap_or(0);
            let c = *cursor as u8;
            let mut v = vec![];
            if modern {
                v.push(lavfi(format!("gfxcapture=monitor_idx={i}:capture_cursor={c}:max_framerate={fps}")));
            }
            if ffmpeg::has_filter("ddagrab") {
                v.push(lavfi(format!("ddagrab=output_idx={i}:draw_mouse={c}:framerate={fps}")));
            }
            let r = monitor_rects().get(i).copied().context("layar tidak ditemukan")?;
            let (x, y, size) = (r.left.to_string(), r.top.to_string(), format!("{}x{}", r.right - r.left, r.bottom - r.top));
            v.push(args([
                "-f",
                "gdigrab",
                "-draw_mouse",
                &c.to_string(),
                "-framerate",
                &rate,
                "-offset_x",
                &x,
                "-offset_y",
                &y,
                "-video_size",
                &size,
                "-i",
                "desktop",
            ]));
            v
        }
        Kind::Window { id, title } => {
            let mut v = vec![];
            if modern {
                v.push(lavfi(format!("gfxcapture=hwnd={id}:capture_cursor=0:max_framerate={fps}")));
            }
            v.push(args(["-f", "gdigrab", "-draw_mouse", "0", "-framerate", &rate, "-i", &format!("title={title}")]));
            v
        }
        _ => anyhow::bail!("bukan sumber tangkapan"),
    })
}

pub fn portal_capture(_: u32, _: &dyn Fn() -> bool, _: Arc<dyn Fn(Frame) + Send + Sync>) -> Result<()> {
    anyhow::bail!("hanya untuk Linux dengan Wayland")
}

pub fn wayland_check() -> Result<String> {
    anyhow::bail!("hanya untuk Linux dengan Wayland")
}

fn device_name(d: &cpal::Device) -> String {
    d.description().map(|d| d.name().to_owned()).unwrap_or_default()
}

pub fn audio_devices() -> Vec<(AudioDevice, String)> {
    let mut v = vec![
        (AudioDevice::Mic("default".into()), "Mikrofon bawaan".to_owned()),
        (AudioDevice::Desktop("default".into()), "Suara komputer (bawaan)".to_owned()),
    ];
    let host = cpal::default_host();
    for d in host.input_devices().into_iter().flatten() {
        let n = device_name(&d);
        v.push((AudioDevice::Mic(n.clone()), n));
    }
    for d in host.output_devices().into_iter().flatten() {
        let n = device_name(&d);
        v.push((AudioDevice::Desktop(n.clone()), format!("Suara dari {n}")));
    }
    v
}

/// Speaker dan headphone yang tersedia.
pub fn audio_outputs() -> Vec<Choice> {
    let all = cpal::default_host().output_devices().into_iter().flatten();
    all.map(|d| device_name(&d)).map(|n| choice(n.clone(), n)).collect()
}

pub fn default_audio() -> Defaults {
    let host = cpal::default_host();
    let name = |d: Option<cpal::Device>| d.map(|d| device_name(&d)).filter(|n| !n.is_empty());
    let inputs = host.input_devices().into_iter().flatten().map(|d| (device_name(&d), 0)).collect();
    let outputs = host.output_devices().into_iter().flatten().map(|d| (device_name(&d), 0)).collect();
    Defaults::new(name(host.default_input_device()), name(host.default_output_device()), inputs, outputs)
}

/// Nama perangkat keluaran di balik sebuah nama tangkapan.
pub fn output_of(capture: &str) -> &str {
    capture
}

/// Menahan thread perekam selama masih hidup.
pub struct AudioHandle(#[allow(dead_code)] crossbeam_channel::Sender<()>);

pub fn audio_capture(device: &AudioDevice, buf: Arc<ChanBuf>) -> Result<AudioHandle> {
    let (tx, rx) = crossbeam_channel::bounded::<()>(0);
    let device = device.clone();
    std::thread::spawn(move || {
        // Stream WASAPI dibuat dan dibuang di thread yang sama.
        match open_input(&device, buf.clone()) {
            Ok(_stream) => {
                let _ = rx.recv();
            }
            Err(e) => {
                log::warn!("audio {device:?}: {e:#}");
                buf.set_ended();
            }
        }
    });
    Ok(AudioHandle(tx))
}

fn open_input(device: &AudioDevice, buf: Arc<ChanBuf>) -> Result<cpal::Stream> {
    let host = cpal::default_host();
    // Membuka perangkat keluaran sebagai masukan = loopback WASAPI.
    let (dev, cfg) = match device {
        AudioDevice::Mic(n) => {
            let d = if n == "default" { host.default_input_device() } else { host.input_devices()?.find(|d| device_name(d) == *n) };
            let d = d.context("mikrofon tidak ditemukan")?;
            let c = d.default_input_config()?;
            (d, c)
        }
        AudioDevice::Desktop(n) => {
            let d = if n == "default" { host.default_output_device() } else { host.output_devices()?.find(|d| device_name(d) == *n) };
            let d = d.context("keluaran suara tidak ditemukan")?;
            let c = d.default_output_config()?;
            (d, c)
        }
    };
    let ch = cfg.channels() as usize;
    let mut rs = Resampler::new(cfg.sample_rate() as f64 / 48000.0);
    let end = buf.clone();
    let on_err = move |e: cpal::Error| {
        if !matches!(e.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied) {
            log::warn!("audio: {e}");
            end.set_ended();
        }
    };
    macro_rules! open {
        ($t:ty, $conv:expr) => {
            dev.build_input_stream(
                cfg.into(),
                move |d: &[$t], _: &_| {
                    let s = d.chunks_exact(ch).map(|f| [$conv(f[0]), $conv(f[(ch > 1) as usize])]);
                    buf.push(&rs.run(s));
                },
                on_err,
                None,
            )?
        };
    }
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => open!(f32, |v: f32| v),
        cpal::SampleFormat::I16 => open!(i16, |v: i16| v as f32 / 32768.0),
        cpal::SampleFormat::I32 => open!(i32, |v: i32| v as f32 / 2147483648.0),
        f => anyhow::bail!("format audio {f} belum didukung"),
    };
    stream.play()?;
    Ok(stream)
}

/// Pengubah laju sampel linear, cukup untuk 44,1 kHz ke 48 kHz.
struct Resampler {
    step: f64,
    pos: f64,
    last: [f32; 2],
}

impl Resampler {
    fn new(step: f64) -> Self {
        Self { step, pos: 0.0, last: [0.0; 2] }
    }
    fn run(&mut self, it: impl Iterator<Item = [f32; 2]>) -> Vec<[f32; 2]> {
        if self.step == 1.0 {
            return it.collect();
        }
        let mut out = vec![];
        for s in it {
            while self.pos < 1.0 {
                let t = self.pos as f32;
                out.push([self.last[0] + (s[0] - self.last[0]) * t, self.last[1] + (s[1] - self.last[1]) * t]);
                self.pos += self.step;
            }
            self.pos -= 1.0;
            self.last = s;
        }
        out
    }
}

/// Keluaran headphone untuk pemantauan.
pub struct Headphones {
    _keep: crossbeam_channel::Sender<()>,
    ring: Arc<Mutex<VecDeque<[f32; 2]>>>,
    lost: Arc<AtomicBool>,
}

impl Headphones {
    pub fn open(device: &str, _again: bool) -> Result<Self> {
        let device = device.to_owned();
        let ring = Arc::new(Mutex::new(VecDeque::new()));
        let (tx, rx) = crossbeam_channel::bounded::<()>(0);
        let lost = Arc::new(AtomicBool::new(false));
        let (r, l) = (ring.clone(), lost.clone());
        std::thread::spawn(move || match open_output(&device, r, l) {
            Ok(_s) => {
                let _ = rx.recv();
            }
            Err(e) => log::warn!("pemantauan audio: {e:#}"),
        });
        Ok(Self { _keep: tx, ring, lost })
    }
    pub fn play(&mut self, block: &[[f32; 2]]) {
        let mut r = self.ring.lock();
        r.extend(block);
        if r.len() > 9600 {
            r.drain(..7200);
        }
    }
    pub fn alive(&mut self) -> bool {
        Arc::strong_count(&self.ring) > 1 && !self.lost.load(Ordering::Relaxed)
    }
}

fn open_output(device: &str, ring: Arc<Mutex<VecDeque<[f32; 2]>>>, lost: Arc<AtomicBool>) -> Result<cpal::Stream> {
    let host = cpal::default_host();
    let dev = if device.is_empty() { host.default_output_device() } else { host.output_devices()?.find(|d| device_name(d) == device) };
    let dev = dev.context("tidak ada keluaran suara")?;
    let cfg = dev.default_output_config()?;
    anyhow::ensure!(cfg.sample_format() == cpal::SampleFormat::F32, "format keluaran belum didukung");
    let ch = cfg.channels() as usize;
    let mut rs = Resampler::new(48000.0 / cfg.sample_rate() as f64);
    let mut ready = VecDeque::new();
    let stream = dev.build_output_stream(
        cfg.into(),
        move |out: &mut [f32], _: &_| {
            for f in out.chunks_exact_mut(ch) {
                while ready.is_empty() {
                    let Some(s) = ring.lock().pop_front() else { break };
                    ready.extend(rs.run([s].into_iter()));
                }
                let s = ready.pop_front().unwrap_or_default();
                f.fill(0.0);
                f[0] = s[0];
                f[(ch > 1) as usize] = s[1];
            }
        },
        move |e: cpal::Error| {
            log::warn!("pemantauan audio: {e}");
            if matches!(e.kind(), cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated) {
                lost.store(true, Ordering::Relaxed);
            }
        },
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn dshow_lists_both_formats() {
        let new = "[dshow @ 1] \"HD Webcam\" (video)\n[dshow @ 1]   Alternative name \"@device\"\n[dshow @ 1] \"Mic\" (audio)";
        let old = "[dshow @ 1] DirectShow video devices\n[dshow @ 1]  \"Cam\"\n[dshow @ 1] DirectShow audio devices\n[dshow @ 1]  \"Mic\"";
        assert_eq!(parse_dshow(new), [choice("HD Webcam", "HD Webcam")]);
        assert_eq!(parse_dshow(old), [choice("Cam", "Cam")]);
    }

    #[test]
    fn resampler_keeps_duration() {
        let mut r = Resampler::new(44100.0 / 48000.0);
        let n = r.run(std::iter::repeat_n([0.5; 2], 44100)).len();
        assert!((47990..48010).contains(&n), "{n}");
    }
}
