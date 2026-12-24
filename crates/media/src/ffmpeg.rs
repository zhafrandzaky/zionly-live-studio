//! Menemukan dan menjalankan FFmpeg, serta memilih encoder.
use parking_lot::{Condvar, Mutex, RwLock};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

static PATH: RwLock<Option<PathBuf>> = RwLock::new(None);
/// Bernilai true setelah pencarian pertama selesai, apa pun hasilnya.
static SEARCHED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Mencari FFmpeg: pilihan pengguna, folder aplikasi, lalu PATH. Mengembalikan versinya.
pub fn locate(custom: &str) -> Option<String> {
    let found = search(custom);
    *SEARCHED.0.lock() = true;
    SEARCHED.1.notify_all();
    found
}

fn search(custom: &str) -> Option<String> {
    let exe = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(&exe)));
    let candidates =
        (!custom.trim().is_empty()).then(|| PathBuf::from(custom.trim())).into_iter().chain(beside).chain([PathBuf::from(&exe)]);
    for c in candidates {
        if let Some(v) = version(&c) {
            *PATH.write() = Some(c);
            return Some(v);
        }
    }
    *PATH.write() = None;
    None
}

fn version(path: &Path) -> Option<String> {
    let out = command(path).arg("-version").stdin(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v = text.strip_prefix("ffmpeg version ")?.split_whitespace().next()?;
    Some(v.to_owned())
}

pub fn available() -> bool {
    PATH.read().is_some()
}

/// Seperti [`available`], tetapi menunggu pencarian pertama. Sumber bisa menyala lebih dulu daripada pencarian itu.
pub fn wait_available() -> bool {
    let mut done = SEARCHED.0.lock();
    SEARCHED.1.wait_while_for(&mut done, |done| !*done, Duration::from_secs(10));
    drop(done);
    available()
}

/// Perintah FFmpeg dengan log ringkas. Argumen selalu dikirim langsung, tanpa shell.
pub fn ffmpeg() -> Command {
    let path = PATH.read().clone().unwrap_or_else(|| "ffmpeg".into());
    let mut c = command(path);
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    c
}

/// Menjalankan FFmpeg sampai selesai dan mengembalikan stderr.
pub fn stderr_of(args: &[&str]) -> String {
    let path = PATH.read().clone().unwrap_or_else(|| "ffmpeg".into());
    command(path)
        .arg("-hide_banner")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stderr).into_owned())
        .unwrap_or_default()
}

/// Ukuran gambar sebuah berkas video.
pub fn video_size(path: &std::path::Path) -> Option<(f32, f32)> {
    if !path.is_file() {
        return None;
    }
    parse_size(&stderr_of(&["-i", path.to_str()?]))
}

/// Contoh: `Stream #0:0: Video: h264 (High), yuv420p(tv), 1280x720 [SAR 1:1 DAR 16:9], 30 fps`
fn parse_size(log: &str) -> Option<(f32, f32)> {
    let line = log.lines().find(|l| l.contains(" Video: "))?;
    line.split([',', ' ']).find_map(|w| {
        let (a, b) = w.split_once('x')?;
        let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
        (a >= 16 && b >= 16).then_some((a as f32, b as f32))
    })
}

pub fn has_filter(name: &str) -> bool {
    static ALL: OnceLock<String> = OnceLock::new();
    ALL.get_or_init(|| ffmpeg().arg("-filters").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default())
        .split_whitespace()
        .any(|w| w == name)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Codec {
    #[default]
    H264,
    /// Berkas lebih kecil pada mutu yang sama, hanya untuk rekaman.
    Hevc,
}

impl Codec {
    pub fn name(self) -> &'static str {
        match self {
            Codec::H264 => "H.264",
            Codec::Hevc => "HEVC",
        }
    }
}

pub struct Encoder {
    pub id: &'static str,
    pub name: &'static str,
    pre: &'static [&'static str],
    filter: &'static str,
    args: &'static [&'static str],
}

const ENCODERS: &[Encoder] = &[
    Encoder {
        id: "h264_nvenc",
        name: "NVIDIA NVENC",
        pre: &[],
        filter: "format=nv12",
        args: &["-preset", "p4", "-tune", "ll", "-rc", "cbr"],
    },
    Encoder { id: "h264_amf", name: "AMD AMF", pre: &[], filter: "format=nv12", args: &["-usage", "lowlatency", "-rc", "cbr"] },
    Encoder { id: "h264_qsv", name: "Intel Quick Sync", pre: &[], filter: "format=nv12", args: &["-preset", "veryfast"] },
    #[cfg(target_os = "linux")]
    Encoder {
        id: "h264_vaapi",
        name: "VA-API (GPU)",
        pre: &["-vaapi_device", "/dev/dri/renderD128"],
        filter: "format=nv12,hwupload",
        args: &["-rc_mode", "CBR"],
    },
    #[cfg(windows)]
    Encoder {
        id: "h264_mf",
        name: "Media Foundation (GPU)",
        pre: &[],
        filter: "format=nv12",
        // Tanpa GPU, versi prosesornya kalah bagus dari x264.
        args: &["-rate_control", "cbr", "-hw_encoding", "1"],
    },
    Encoder {
        id: "libx264",
        name: "x264 (prosesor)",
        pre: &[],
        filter: "format=yuv420p",
        args: &["-preset", "veryfast", "-tune", "zerolatency", "-profile:v", "high"],
    },
    Encoder { id: "libopenh264", name: "OpenH264 (prosesor)", pre: &[], filter: "format=yuv420p", args: &[] },
    Encoder {
        id: "hevc_nvenc",
        name: "NVIDIA NVENC",
        pre: &[],
        filter: "format=nv12",
        args: &["-preset", "p4", "-tune", "ll", "-rc", "cbr"],
    },
    Encoder { id: "hevc_amf", name: "AMD AMF", pre: &[], filter: "format=nv12", args: &["-usage", "lowlatency", "-rc", "cbr"] },
    Encoder { id: "hevc_qsv", name: "Intel Quick Sync", pre: &[], filter: "format=nv12", args: &["-preset", "veryfast"] },
    #[cfg(target_os = "linux")]
    Encoder {
        id: "hevc_vaapi",
        name: "VA-API (GPU)",
        pre: &["-vaapi_device", "/dev/dri/renderD128"],
        filter: "format=nv12,hwupload",
        args: &["-rc_mode", "CBR"],
    },
    #[cfg(windows)]
    Encoder {
        id: "hevc_mf",
        name: "Media Foundation (GPU)",
        pre: &[],
        filter: "format=nv12",
        args: &["-rate_control", "cbr", "-hw_encoding", "1"],
    },
    Encoder {
        id: "libx265",
        name: "x265 (prosesor)",
        pre: &[],
        filter: "format=yuv420p",
        // x265 menulis catatannya sendiri ke stderr di luar kendali `-loglevel`.
        args: &["-preset", "ultrafast", "-x265-params", "log-level=error"],
    },
];

/// Encoder yang benar-benar berhasil mengodekan gambar uji di komputer ini.
static WORKING: Mutex<Option<Vec<&'static Encoder>>> = Mutex::new(None);

pub fn detect_encoders() {
    let found: Vec<_> = std::thread::scope(|s| {
        let jobs: Vec<_> = ENCODERS.iter().map(|e| (e, s.spawn(|| try_encoder(e, "color=black:s=640x360:r=30", 5).is_some()))).collect();
        jobs.into_iter().filter_map(|(e, j)| j.join().unwrap_or(false).then_some(e)).collect()
    });
    log::info!("encoder yang berfungsi: {:?}", found.iter().map(|e| e.id).collect::<Vec<_>>());
    *WORKING.lock() = Some(found);
}

impl Encoder {
    pub fn codec(&self) -> Codec {
        if self.id.starts_with("hevc") || self.id == "libx265" { Codec::Hevc } else { Codec::H264 }
    }
}

/// Encoder yang berfungsi untuk satu format, atau `None` bila pemeriksaannya belum selesai.
pub fn encoders(codec: Codec) -> Option<Vec<&'static Encoder>> {
    Some(WORKING.lock().as_ref()?.iter().copied().filter(|e| e.codec() == codec).collect())
}

/// Mengikuti pilihan pengguna. Untuk HEVC, dipakai encoder dari perangkat yang sama dengan pilihan H.264-nya.
pub fn pick_encoder(wanted: &str, codec: Codec) -> Option<&'static Encoder> {
    if WORKING.lock().is_none() {
        detect_encoders();
    }
    let list = encoders(codec)?;
    let device = ENCODERS.iter().find(|e| e.id == wanted).map(|e| e.name);
    list.iter().find(|e| Some(e.name) == device).or(list.first()).copied()
}

fn try_encoder(e: &Encoder, src: &str, frames: u32) -> Option<f32> {
    let start = std::time::Instant::now();
    let ok = ffmpeg()
        .args(e.pre)
        .args(["-f", "lavfi", "-i", src, "-frames:v", &frames.to_string()])
        .args(video_args(e, 2000, 30))
        .args(["-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    ok.then(|| frames as f32 / start.elapsed().as_secs_f32())
}

/// Kecepatan encoder (frame per detik) pada ukuran kanvas tertentu.
pub fn benchmark(encoder: &str, w: usize, h: usize) -> Option<(&'static str, f32)> {
    let e = pick_encoder(encoder, Codec::H264)?;
    Some((e.name, try_encoder(e, &format!("testsrc2=s={w}x{h}:r=30"), 150)?))
}

pub fn pre_args(e: &Encoder) -> &'static [&'static str] {
    e.pre
}

pub fn video_args(e: &Encoder, kbps: u32, fps: u32) -> Vec<String> {
    let rate = format!("{kbps}k");
    let mut v = vec!["-vf".into(), format!("scale=out_color_matrix=bt709:out_range=tv,{}", e.filter), "-c:v".into(), e.id.into()];
    v.extend(e.args.iter().map(|s| s.to_string()));
    v.extend(["-b:v", &rate, "-maxrate", &rate, "-bufsize", &format!("{}k", kbps * 2)].map(String::from));
    v.extend(["-g", &(fps * 2).to_string(), "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"].map(String::from));
    // Sebagian encoder tidak mencatat ruang warna di dalam videonya, sehingga pemutar menebak dan merah menjadi pudar.
    let filter = if e.codec() == Codec::Hevc { "hevc_metadata" } else { "h264_metadata" };
    let tags = "colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0";
    v.extend(["-bsf:v".into(), format!("{filter}={tags}")]);
    v
}
