//! Rekaman dan siaran. Setiap keluaran punya proses FFmpeg sendiri dan bisa menyambung ulang.
use crate::audio::{AudioMsg, Mixer};
use crate::engine::{VideoMsg, VideoSinks};
use crate::ffmpeg::{self, Codec};
use crate::replay;
use crate::sources::{Proc, accept};
use anyhow::{Context, Result};
use parking_lot::Mutex;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use zionly_domain::model::Orientation;

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Connecting,
    Running,
    Reconnecting { attempt: u32, reason: String },
    Finishing,
    Ended,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Stats {
    pub state: State,
    pub since: Option<Instant>,
    pub kbps: f32,
    pub sent: u64,
    pub dropped: u64,
}

pub enum Target {
    Rtmp {
        server: String,
        key: String,
    },
    File(PathBuf),
    /// Potongan bergilir untuk putar ulang.
    Pieces {
        dir: Arc<TempDir>,
        seconds: u32,
    },
}

pub struct Config {
    pub w: usize,
    pub h: usize,
    pub orientation: Orientation,
    pub fps: u32,
    pub video_kbps: u32,
    pub audio_kbps: u32,
    pub encoder: String,
    pub codec: Codec,
}

pub struct Output {
    pub stats: Arc<Mutex<Stats>>,
    pub file: Option<PathBuf>,
    stop: Arc<AtomicBool>,
}

/// Menggabungkan alamat server dan stream key. Kesalahan dijelaskan dalam bahasa pengguna.
pub fn rtmp_url(server: &str, key: &str) -> Result<String, &'static str> {
    let (s, k) = (server.trim().trim_end_matches('/'), key.trim().trim_start_matches('/'));
    let lower = s.to_ascii_lowercase();
    if !(lower.starts_with("rtmp://") || lower.starts_with("rtmps://")) {
        return Err("Alamat server harus diawali rtmp:// atau rtmps://");
    }
    if k.is_empty() {
        return Err("Stream key belum diisi");
    }
    if s.contains(char::is_whitespace) || k.contains(char::is_whitespace) {
        return Err("Alamat atau stream key mengandung spasi");
    }
    Ok(format!("{s}/{k}"))
}

static NEXT: AtomicU64 = AtomicU64::new(1);
/// Nomor baru untuk satu tujuan gambar dan suara.
pub(crate) fn next_id() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}
const MAX_ATTEMPTS: u32 = 10;

impl Output {
    pub fn start(target: Target, cfg: Config, video: Arc<VideoSinks>, mixer: Arc<Mixer>) -> Self {
        let stats = Arc::new(Mutex::new(Stats { state: State::Connecting, since: None, kbps: 0.0, sent: 0, dropped: 0 }));
        let stop = Arc::new(AtomicBool::new(false));
        let file = if let Target::File(p) = &target { Some(p.clone()) } else { None };
        let (st, sp) = (stats.clone(), stop.clone());
        std::thread::Builder::new()
            .name("keluaran".into())
            .spawn(move || {
                let end = supervise(&target, &cfg, &video, &mixer, &st, &sp);
                let mut s = st.lock();
                s.kbps = 0.0;
                s.state = match end {
                    Ok(()) => State::Ended,
                    Err(e) => State::Failed(format!("{e:#}")),
                };
                log::info!("keluaran selesai: {:?}", s.state);
            })
            .expect("thread keluaran");
        Self { stats, file, stop }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let mut s = self.stats.lock();
        if !matches!(s.state, State::Ended | State::Failed(_)) {
            s.state = State::Finishing;
        }
    }

    pub fn active(&self) -> bool {
        !matches!(self.stats.lock().state, State::Ended | State::Failed(_))
    }
}

fn supervise(target: &Target, cfg: &Config, video: &VideoSinks, mixer: &Mixer, st: &Mutex<Stats>, stop: &AtomicBool) -> Result<()> {
    anyhow::ensure!(ffmpeg::available(), "FFmpeg belum terpasang");
    match target {
        Target::File(path) => {
            std::fs::create_dir_all(path.parent().context("folder rekaman")?).context("Folder rekaman tidak bisa dibuat")?;
            let part = path.with_extension("rekam.mp4");
            let r = run_once(&file_args(&part, cfg.codec), None, cfg, video, mixer, st, stop);
            // Berkas kerja sudah bisa diputar sendiri; penataan ulang hanya mempercepat pembukaan.
            finalize(&part, path)?;
            r
        }
        Target::Pieces { dir, seconds } => run_once(&replay::args(dir.path(), *seconds), None, cfg, video, mixer, st, stop),
        Target::Rtmp { server, key } => {
            let url = rtmp_url(server, key).map_err(anyhow::Error::msg)?;
            let out = ["-f", "flv", "-flvflags", "no_duration_filesize", "-rw_timeout", "10000000", &url].map(String::from);
            let mut attempt = 0;
            loop {
                let started = Instant::now();
                let was_live = st.lock().since;
                let r = run_once(&out, Some(key.trim()), cfg, video, mixer, st, stop);
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let reason = r.err().map_or("Koneksi terputus".into(), |e| format!("{e:#}"));
                let live = st.lock().since;
                // Gagal sejak awal hampir selalu berarti alamat atau key salah: jangan diulang diam-diam.
                anyhow::ensure!(live.is_some(), "{reason}");
                attempt = if started.elapsed() > Duration::from_secs(60) || was_live.is_none() { 1 } else { attempt + 1 };
                anyhow::ensure!(attempt <= MAX_ATTEMPTS, "Tidak bisa tersambung lagi: {reason}");
                log::warn!("siaran terputus ({reason}), percobaan {attempt}");
                {
                    let mut s = st.lock();
                    s.kbps = 0.0;
                    s.state = State::Reconnecting { attempt, reason };
                }
                let until = Instant::now() + Duration::from_secs((1u64 << attempt.min(4)).min(15));
                while Instant::now() < until {
                    if stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
}

fn file_args(path: &Path, codec: Codec) -> Vec<String> {
    let mut v: Vec<String> = ["-movflags", "+frag_keyframe+empty_moov+default_base_moof", "-f", "mp4", "-y"].map(String::from).into();
    if codec == Codec::Hevc {
        // Tanpa tanda ini pemutar milik Apple menolak membukanya.
        v.extend(["-tag:v", "hvc1"].map(String::from));
    }
    v.push(path.to_string_lossy().into_owned());
    v
}

fn finalize(part: &Path, path: &Path) -> Result<()> {
    if !part.is_file() {
        return Ok(());
    }
    let ok = ffmpeg::ffmpeg()
        .arg("-n")
        .arg("-i")
        .arg(part)
        .args(["-c", "copy", "-movflags", "+faststart"])
        .arg(path)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        std::fs::remove_file(part)?;
    } else {
        let _ = std::fs::remove_file(path);
        std::fs::rename(part, path)?;
    }
    Ok(())
}

fn run_once(
    out: &[String],
    secret: Option<&str>,
    cfg: &Config,
    video: &VideoSinks,
    mixer: &Mixer,
    st: &Mutex<Stats>,
    stop: &AtomicBool,
) -> Result<()> {
    let enc = ffmpeg::pick_encoder(&cfg.encoder, cfg.codec)
        .with_context(|| format!("Tidak ada encoder {} yang berfungsi di komputer ini", cfg.codec.name()))?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let audio_url = format!("tcp://{}", listener.local_addr()?);
    let mut c = ffmpeg::ffmpeg();
    // Tanpa `-stats_period`: FFmpeg di bawah 4.4 tidak mengenalnya, dan bawaannya sudah setengah detik.
    c.args(["-progress", "pipe:1"]).args(ffmpeg::pre_args(enc));
    // Hanya opsi masukan yang ada di semua versi. FFmpeg 9 menolak `-thread_queue_size` di sini.
    c.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", cfg.w, cfg.h), "-r", &cfg.fps.to_string(), "-i", "pipe:0"]);
    c.args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i", &audio_url]);
    c.args(["-map", "0:v", "-map", "1:a"]).args(ffmpeg::video_args(enc, cfg.video_kbps, cfg.fps));
    c.args(["-c:a", "aac", "-b:a", &format!("{}k", cfg.audio_kbps)]);
    c.args(out);
    let mut child =
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().context("FFmpeg tidak bisa dijalankan")?;
    let mut stdin = child.stdin.take().context("stdin")?;
    let progress = BufReader::new(child.stdout.take().context("stdout")?);
    let errors = BufReader::new(child.stderr.take().context("stderr")?);
    let mut child = Proc(child);

    let id = next_id();
    let (vtx, vrx) = crossbeam_channel::bounded::<VideoMsg>(4);
    let (atx, arx) = crossbeam_channel::bounded::<AudioMsg>(500);
    let dropped0 = st.lock().dropped;
    let sent0 = st.lock().sent;
    let done = AtomicBool::new(false);

    let result = std::thread::scope(|s| {
        s.spawn(move || {
            for m in vrx {
                for _ in 0..m.repeat {
                    if stdin.write_all(&m.frame).is_err() {
                        return;
                    }
                }
            }
        });
        let done = &done;
        s.spawn(move || {
            let Some(mut conn) = accept(&listener, done, Duration::from_secs(20)) else { return };
            let quiet = [0u8; 1920];
            for m in arx {
                let mut left = m.silence * 4;
                while left > 0 {
                    let n = left.min(quiet.len());
                    if conn.write_all(&quiet[..n]).is_err() {
                        return;
                    }
                    left -= n;
                }
                if conn.write_all(&m.pcm).is_err() {
                    return;
                }
            }
        });
        s.spawn(move || {
            let mut window: std::collections::VecDeque<(Instant, u64)> = Default::default();
            let mut frames = 0u64;
            for l in progress.lines().map_while(Result::ok) {
                let Some((k, v)) = l.split_once('=') else { continue };
                match k {
                    "frame" => frames = v.trim().parse().unwrap_or(0),
                    "total_size" => {
                        let size: u64 = v.trim().parse().unwrap_or(0);
                        if frames == 0 || size == 0 {
                            continue;
                        }
                        let now = Instant::now();
                        window.push_back((now, size));
                        while window.len() > 2 && now - window[0].0 > Duration::from_secs(4) {
                            window.pop_front();
                        }
                        let (t0, s0) = window[0];
                        let secs = (now - t0).as_secs_f32();
                        let mut s = st.lock();
                        s.sent = sent0 + size;
                        if secs > 0.3 {
                            s.kbps = (size - s0.min(size)) as f32 * 8.0 / 1000.0 / secs;
                        }
                        if !matches!(s.state, State::Finishing) {
                            s.state = State::Running;
                            s.since.get_or_insert(now);
                        }
                    }
                    _ => {}
                }
            }
        });
        let errs = s.spawn(move || {
            let mut last = String::new();
            for l in errors.split(b'\n').map_while(Result::ok) {
                let l = redact(&String::from_utf8_lossy(&l), secret);
                if !l.trim().is_empty() {
                    log::warn!("ffmpeg: {}", l.trim());
                    last = l.trim().to_owned();
                }
            }
            last
        });

        // Gambar dan suara didaftarkan bersamaan supaya mulai dari titik waktu yang sama.
        video.add(id, vtx, cfg.w * cfg.h * 4, cfg.orientation);
        mixer.add_sink(id, atx);
        let mut deadline = None;
        // Antrean yang penuh selagi FFmpeg menyala bukan gambar yang hilang dari siaran.
        let mut warmup = 0;
        let status = loop {
            if let Some(code) = child.0.try_wait()? {
                break Some(code);
            }
            let dropped = video.dropped(id);
            {
                let mut s = st.lock();
                if matches!(s.state, State::Running | State::Finishing) {
                    s.dropped = dropped0 + dropped.saturating_sub(warmup);
                } else {
                    warmup = dropped;
                }
            }
            if stop.load(Ordering::Relaxed) && deadline.is_none() {
                video.remove(id);
                mixer.remove_sink(id);
                deadline = Some(Instant::now() + Duration::from_secs(if secret.is_some() { 6 } else { 20 }));
            }
            if deadline.is_some_and(|d| Instant::now() > d) {
                let _ = child.0.kill();
                break None;
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        video.remove(id);
        mixer.remove_sink(id);
        done.store(true, Ordering::Relaxed);
        let _ = child.0.kill();
        let last = errs.join().unwrap_or_default();
        anyhow::ensure!(status.is_some(), "Keluaran tidak selesai tepat waktu");
        anyhow::ensure!(status.is_some_and(|s| s.success()), "{}", friendly(&last));
        Ok(())
    });
    if stop.load(Ordering::Relaxed) && secret.is_some() { Ok(()) } else { result }
}

fn redact(line: &str, secret: Option<&str>) -> String {
    match secret {
        Some(k) if !k.is_empty() => line.replace(k, "•••"),
        _ => line.to_owned(),
    }
}

fn friendly(err: &str) -> String {
    let e = err.to_ascii_lowercase();
    // Di Windows, FFmpeg menulis kesalahan jaringan sebagai angka saja.
    let code = |list: &[i32]| list.iter().any(|n| e.contains(&format!("error number -{n} ")));
    let hint = if e.contains("connection refused")
        || e.contains("timed out")
        || e.contains("resolve")
        || e.contains("unreachable")
        || code(&[107, 110, 118, 138, 10051, 10060, 10061, 10065])
    {
        "Server tidak bisa dihubungi. Periksa alamat server dan internet."
    } else if e.contains("input/output error")
        || e.contains("broken pipe")
        || e.contains("reset")
        || e.contains("end of file")
        || code(&[106, 108, 10053, 10054])
    {
        "Server menutup koneksi. Stream key mungkin salah atau sudah kedaluwarsa."
    } else if e.contains("no space left") {
        "Penyimpanan penuh."
    } else if e.contains("permission denied") {
        "Tidak ada izin menulis ke folder ini."
    } else if err.is_empty() {
        "Keluaran berhenti tanpa pesan."
    } else {
        return err.to_owned();
    };
    if err.is_empty() { hint.into() } else { format!("{hint} ({err})") }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn rtmp_urls() {
        assert_eq!(rtmp_url(" rtmps://a.b/live/ ", " kunci?x=1 ").unwrap(), "rtmps://a.b/live/kunci?x=1");
        assert!(rtmp_url("https://a.b", "k").is_err());
        assert!(rtmp_url("rtmp://a.b/live", " ").is_err());
        assert!(rtmp_url("rtmp://a.b/live", "a b").is_err());
    }

    #[test]
    fn network_errors_are_explained_on_every_system() {
        for e in ["Error opening output files: Error number -138 occurred", "x: Connection refused"] {
            assert!(friendly(e).starts_with("Server tidak bisa dihubungi"), "{e}");
        }
        assert!(friendly("Error writing trailer: Error number -10053 occurred").starts_with("Server menutup koneksi"));
    }

    #[test]
    fn key_never_reaches_the_log() {
        let l = redact("rtmp://a/live/RAHASIA: Input/output error", Some("RAHASIA"));
        assert!(!l.contains("RAHASIA"));
        assert!(friendly(&l).contains("Stream key mungkin salah"));
    }
}
