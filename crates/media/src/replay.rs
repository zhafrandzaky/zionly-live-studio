//! Putar ulang: beberapa menit terakhir selalu tersimpan sebagai potongan kecil, dan disatukan saat diminta.
use crate::audio::Mixer;
use crate::engine::VideoSinks;
use crate::ffmpeg;
use crate::output::{Config, Output, State, Target};
use anyhow::{Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Panjang satu potongan. Sama dengan jarak keyframe, karena potongan hanya bisa dimulai di sana.
pub const PIECE_SECS: u32 = 2;
const LIST: &str = "daftar.csv";

/// Opsi keluaran FFmpeg untuk potongan yang saling menimpa.
pub(crate) fn args(dir: &Path, seconds: u32) -> Vec<String> {
    let keep = seconds.div_ceil(PIECE_SECS) + 1;
    let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
    let mut v: Vec<String> = ["-f", "segment", "-segment_format", "mpegts", "-segment_list_type", "csv"].map(String::from).into();
    v.extend(["-segment_time".into(), PIECE_SECS.to_string(), "-segment_list".into(), file(LIST)]);
    // Sisa ruang memberi waktu menyalin potongan tertua sebelum ditimpa.
    v.extend(["-segment_list_size".into(), keep.to_string(), "-segment_wrap".into(), (keep + 5).to_string(), file("%03d.ts")]);
    v
}

/// Potongan yang sudah lengkap, dari yang tertua, beserta waktu berakhirnya.
fn pieces(dir: &Path) -> Vec<(PathBuf, f64)> {
    let text = std::fs::read_to_string(dir.join(LIST)).unwrap_or_default();
    let line = |l: &str| {
        let mut it = l.split(',');
        let name = it.next()?;
        Some((dir.join(name), it.nth(1)?.trim().parse().ok()?))
    };
    text.lines().filter_map(line).collect()
}

pub struct Replay {
    out: Output,
    dir: Arc<TempDir>,
    seconds: u32,
}

impl Replay {
    pub fn start(cfg: Config, seconds: u32, video: Arc<VideoSinks>, mixer: Arc<Mixer>) -> Result<Self> {
        let dir = Arc::new(tempfile::Builder::new().prefix("zionly-putar-ulang").tempdir().context("Folder sementara tidak bisa dibuat")?);
        let out = Output::start(Target::Pieces { dir: dir.clone(), seconds }, cfg, video, mixer);
        Ok(Self { out, dir, seconds })
    }

    pub fn state(&self) -> State {
        self.out.stats.lock().state.clone()
    }

    /// Menyimpan bagian terakhir ke `to`. Menunggu potongan yang sedang ditulis, jadi jalankan di luar antarmuka.
    pub fn saver(&self) -> impl FnOnce(&Path) -> Result<()> + Send + 'static {
        let (dir, seconds) = (self.dir.clone(), self.seconds);
        move |to| save(dir.path(), seconds, to)
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        self.out.stop();
    }
}

fn save(dir: &Path, seconds: u32, to: &Path) -> Result<()> {
    let last = |p: &[(PathBuf, f64)]| p.last().map_or(0.0, |p| p.1);
    let before = last(&pieces(dir));
    let deadline = Instant::now() + Duration::from_secs(PIECE_SECS as u64 * 3);
    let mut list = pieces(dir);
    while last(&list) <= before && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        list = pieces(dir);
    }
    anyhow::ensure!(!list.is_empty(), "Belum ada yang bisa disimpan. Coba lagi beberapa detik lagi.");
    let skip = list.len().saturating_sub(seconds.div_ceil(PIECE_SECS) as usize);
    std::fs::create_dir_all(to.parent().context("folder rekaman")?).context("Folder rekaman tidak bisa dibuat")?;

    // Potongan MPEG-TS dengan waktu yang berurutan boleh disambung langsung.
    let mut child = ffmpeg::ffmpeg()
        .args(["-f", "mpegts", "-i", "pipe:0", "-c", "copy", "-bsf:a", "aac_adtstoasc", "-movflags", "+faststart", "-n"])
        .arg(to)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("FFmpeg tidak bisa dijalankan")?;
    let mut pipe = child.stdin.take().context("stdin")?;
    let sent = list[skip..].iter().try_for_each(|(f, _)| std::fs::read(f).and_then(|d| pipe.write_all(&d)));
    drop(pipe);
    let done = child.wait_with_output()?;
    anyhow::ensure!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr).trim());
    sent.context("Potongan putar ulang tidak terbaca")
}
