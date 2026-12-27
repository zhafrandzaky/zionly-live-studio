//! Pemakaian prosesor dan memori, serta laporan `--periksa`.
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use zionly_domain::model::{Orientation, Project};
use zionly_media::engine::Engine;
use zionly_media::output::{Config, Output, State, Target};
use zionly_media::{ffmpeg, platform};

pub struct Usage {
    sys: System,
    last: Option<Instant>,
    /// Persen dari seluruh prosesor komputer, termasuk FFmpeg dan peramban milik aplikasi.
    pub cpu: f32,
    pub memory_mb: u64,
    /// Bagian `memory_mb` untuk aplikasinya sendiri. Sisanya FFmpeg dan peramban.
    pub own_mb: u64,
}

impl Default for Usage {
    fn default() -> Self {
        Self { sys: System::new(), last: None, cpu: 0.0, memory_mb: 0, own_mb: 0 }
    }
}

impl Usage {
    pub fn update(&mut self) {
        if self.last.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.last = Some(Instant::now());
        let what = ProcessRefreshKind::nothing().with_cpu().with_memory();
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
        let (mut cpu, mut memory) = (0.0, 0);
        for (pid, p) in self.sys.processes() {
            // Di Linux setiap thread ikut terdaftar; hitung prosesnya saja.
            if p.thread_kind().is_none() && self.is_ours(*pid) {
                cpu += p.cpu_usage();
                let used = shared_evenly(*pid).unwrap_or(p.memory());
                memory += used;
                if pid.as_u32() == std::process::id() {
                    self.own_mb = used >> 20;
                }
            }
        }
        self.cpu = cpu / std::thread::available_parallelism().map_or(1.0, |n| n.get() as f32);
        self.memory_mb = memory >> 20;
    }

    fn is_ours(&self, pid: Pid) -> bool {
        let me = Pid::from_u32(std::process::id());
        std::iter::successors(Some(pid), |p| self.sys.process(*p)?.parent()).take(8).any(|p| p == me)
    }
}

/// Memori proses dengan bagian yang dipakai bersama dibagi rata (PSS), dalam bita.
/// Tanpa ini memori peramban terhitung berkali-kali. Hanya ada di Linux.
fn shared_evenly(pid: Pid) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("Pss:"))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
}

/// Ringkasan perangkat dan komponen, untuk mencari sebab masalah. Tidak memuat akun atau kunci.
/// Merekam dua detik gambar dan suara sungguhan ke berkas sementara, lewat jalur yang sama dengan tombol Rekam.
fn record_check() -> anyhow::Result<()> {
    let path = std::env::temp_dir().join(format!("zionly-uji-{}.mp4", std::process::id()));
    let engine = Engine::start(Project::default());
    let project = engine.project.lock().clone();
    let (w, h) = project.canvas_px(Orientation::Portrait);
    let cfg = Config {
        w,
        h,
        orientation: Orientation::Portrait,
        fps: 30,
        video_kbps: 2500,
        audio_kbps: 128,
        encoder: String::new(),
        codec: Default::default(),
    };
    let out = Output::start(Target::File(path.clone()), cfg, engine.sinks.clone(), engine.mixer.clone());
    let wait = |secs, done: fn(&State) -> bool| {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            let state = out.stats.lock().state.clone();
            if done(&state) || Instant::now() > end {
                return state;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    if wait(20, |s| matches!(s, State::Running | State::Failed(_))) == State::Running {
        std::thread::sleep(Duration::from_secs(2));
    }
    out.stop();
    let end = wait(20, |s| matches!(s, State::Ended | State::Failed(_)));
    engine.shutdown();
    let size = std::fs::metadata(&path).map_or(0, |m| m.len());
    let _ = std::fs::remove_file(&path);
    match end {
        State::Ended if size > 0 => Ok(()),
        State::Failed(e) => anyhow::bail!(e),
        s => anyhow::bail!("berhenti pada {s:?}, ukuran berkas {size}"),
    }
}

pub fn report(wayland: bool) -> String {
    let mut out = String::new();
    let mut line = |k: &str, v: String| out += &format!("{k:<18} {v}\n");
    let names = |v: Vec<platform::Choice>| {
        if v.is_empty() { "tidak ada".into() } else { v.into_iter().map(|c| c.name).collect::<Vec<_>>().join(", ") }
    };
    line("Versi", env!("CARGO_PKG_VERSION").into());
    line("Sesi", if wayland { "Wayland".into() } else { std::env::consts::OS.into() });
    match ffmpeg::locate("") {
        Some(v) => {
            line("FFmpeg", v);
            ffmpeg::detect_encoders();
            let list: Vec<_> = ffmpeg::encoders(Default::default()).unwrap_or_default().iter().map(|e| e.name).collect();
            line("Encoder H.264", if list.is_empty() { "tidak ada yang berfungsi".into() } else { list.join(", ") });
            line("Uji rekam", record_check().map_or_else(|e| format!("GAGAL: {e:#}"), |()| "berhasil".into()));
        }
        None => line("FFmpeg", format!("tidak ditemukan. {}", platform::FFMPEG_HELP)),
    }
    line("Peramban", zionly_browser::find().map_or("tidak ditemukan".into(), |p| p.display().to_string()));
    line("Kamera", names(platform::cameras()));
    if wayland {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "tidak diketahui".into());
        line("Layar", format!("lewat portal desktop, desktop {desktop}"));
        line("Tangkapan Wayland", platform::wayland_check().unwrap_or_else(|e| format!("tidak bisa: {e:#}")));
    } else {
        line("Layar", names(platform::displays()));
    }
    line("Audio", platform::audio_devices().into_iter().map(|(_, n)| n).collect::<Vec<_>>().join(", "));
    out
}
