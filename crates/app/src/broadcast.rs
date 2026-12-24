//! Memulai dan menghentikan siaran serta rekaman, dan ringkasan setelahnya.
use std::path::PathBuf;
use std::time::{Duration, Instant};
use zionly_domain::live::Totals;
use zionly_domain::model::{Orientation, Project};
use zionly_media::engine::Engine;
use zionly_media::ffmpeg::Codec;
use zionly_media::output::{Config, Output, State, Stats, Target};
use zionly_media::platform;
use zionly_media::replay::Replay;
use zionly_media::vcam::VirtualCamera;

pub struct Summary {
    pub duration: Duration,
    pub sent_mb: f32,
    pub dropped: u64,
    pub totals: Totals,
    /// Penyebab bila siaran berakhir karena gagal.
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Broadcast {
    /// Siaran utama, lalu siaran kedua bila mode dual memakai tujuan tambahan.
    streams: Vec<Output>,
    recordings: Vec<Output>,
    live: bool,
    /// Penyimpan putar ulang dan pengaturan saat ia dimulai.
    replay: Option<(ReplayKey, Replay)>,
    /// Sebab putar ulang berhenti sendiri, supaya tidak dinyalakan berulang-ulang.
    replay_failed: Option<ReplayKey>,
    /// Pengguna menyalakan kamera virtual. Tidak disimpan, supaya gambar tidak terkirim sendiri saat aplikasi dibuka.
    pub camera_on: bool,
    camera: Option<(CameraKey, VirtualCamera)>,
}

/// Semua yang menuntut penyimpanan dimulai lagi bila berubah.
type ReplayKey = (Orientation, (usize, usize), u32, u32, u32, String, u32);

type CameraKey = (Orientation, (usize, usize), u32, String);

fn replay_key(p: &Project) -> ReplayKey {
    let s = &p.settings;
    let o = p.orientation;
    (o, p.canvas_px(o), s.fps, s.video_kbps, s.audio_kbps, s.encoder.clone(), s.replay_secs)
}

fn config(p: &Project, orientation: Orientation, codec: Codec) -> Config {
    let (w, h) = p.canvas_px(orientation);
    let s = &p.settings;
    Config { w, h, orientation, fps: s.fps, video_kbps: s.video_kbps, audio_kbps: s.audio_kbps, encoder: s.encoder.clone(), codec }
}

fn start(e: &Engine, p: &Project, o: Orientation, target: Target) -> Output {
    let codec = if p.settings.record_hevc && matches!(target, Target::File(_)) { Codec::Hevc } else { Codec::H264 };
    Output::start(target, config(p, o, codec), e.sinks.clone(), e.mixer.clone())
}

fn failure(s: &Stats) -> Option<String> {
    if let State::Failed(e) = &s.state { Some(e.clone()) } else { None }
}

impl Broadcast {
    /// `main` dan `second` berisi (server, stream key).
    pub fn go_live(&mut self, e: &Engine, p: &Project, main: (String, String), second: Option<(String, String)>) {
        let rtmp = |(server, key)| Target::Rtmp { server, key };
        self.streams = vec![start(e, p, p.orientation, rtmp(main))];
        self.streams.extend(second.map(|t| start(e, p, p.orientation.other(), rtmp(t))));
        self.live = true;
        if p.settings.record_while_live && !self.recording() {
            self.record(e, p);
        }
    }

    pub fn end_live(&self) {
        self.streams.iter().for_each(Output::stop);
    }

    pub fn record(&mut self, e: &Engine, p: &Project) {
        let stamp = zionly_media::file_stamp();
        let file = |name: String| Target::File(p.settings.record_dir.join(name));
        self.recordings = if p.settings.dual {
            [(Orientation::Portrait, "potret"), (Orientation::Landscape, "lanskap")]
                .map(|(o, tag)| start(e, p, o, file(format!("Zionly {stamp} {tag}.mp4"))))
                .into()
        } else {
            vec![start(e, p, p.orientation, file(format!("Zionly {stamp}.mp4")))]
        };
    }

    pub fn stop_recording(&self) {
        self.recordings.iter().for_each(Output::stop);
    }

    /// Menyalakan, mematikan, atau memulai ulang penyimpan putar ulang sesuai pengaturan. Mengembalikan pesan bila gagal.
    pub fn sync_replay(&mut self, e: &Engine, p: &Project) -> Option<String> {
        if p.settings.replay_secs == 0 {
            (self.replay, self.replay_failed) = (None, None);
            return None;
        }
        let key = replay_key(p);
        if self.replay_failed.as_ref() == Some(&key) {
            return None;
        }
        let error = match &self.replay {
            Some((k, r)) if *k == key => match r.state() {
                State::Failed(e) => e,
                State::Ended => "berhenti sendiri".into(),
                _ => return None,
            },
            _ => {
                self.replay = None;
                match Replay::start(config(p, p.orientation, Codec::H264), p.settings.replay_secs, e.sinks.clone(), e.mixer.clone()) {
                    Ok(r) => {
                        self.replay = Some((key, r));
                        return None;
                    }
                    Err(e) => format!("{e:#}"),
                }
            }
        };
        self.replay = None;
        self.replay_failed = Some(key);
        Some(error)
    }

    /// Menyamakan kamera virtual dengan pilihan pengguna dan ukuran kanvas. Mengembalikan pesan bila gagal.
    pub fn sync_camera(&mut self, e: &Engine, p: &Project) -> Option<String> {
        if !self.camera_on {
            self.camera = None;
            return None;
        }
        let (o, s) = (p.orientation, &p.settings);
        let key = (o, p.canvas_px(o), s.fps, s.camera_out.clone());
        let error = match &self.camera {
            Some((k, c)) if *k == key => c.error()?,
            _ => {
                // Perangkat harus dilepas dulu sebelum dibuka lagi dengan ukuran baru.
                self.camera = None;
                let all = platform::virtual_cameras();
                match all.iter().find(|c| c.id == s.camera_out).or(all.first()) {
                    Some(c) => {
                        let cam = VirtualCamera::start(c.id.clone(), key.1, s.fps, o, e.sinks.clone());
                        self.camera = Some((key, cam));
                        return None;
                    }
                    None => "perangkatnya tidak ditemukan".into(),
                }
            }
        };
        self.camera_on = false;
        self.camera = None;
        Some(error)
    }

    pub fn replay(&self) -> Option<&Replay> {
        self.replay.as_ref().map(|(_, r)| r)
    }

    pub fn on_air(&self) -> bool {
        self.live
    }
    pub fn recording(&self) -> bool {
        self.recordings.iter().any(Output::active)
    }
    pub fn recording_since(&self) -> Option<Instant> {
        self.recordings.first().filter(|r| r.active())?.stats.lock().since
    }
    pub fn stats(&self) -> Vec<Stats> {
        self.streams.iter().map(|s| s.stats.lock().clone()).collect()
    }
    /// Kanvas tidak boleh berganti ukuran selama ada keluaran.
    pub fn busy(&self) -> bool {
        self.live || self.recording()
    }

    /// Dipanggil tiap frame. Mengembalikan ringkasan sekali saat siaran benar-benar selesai.
    pub fn poll(&mut self, totals: Totals) -> Option<Summary> {
        if !self.live || self.streams.iter().any(Output::active) {
            return None;
        }
        self.live = false;
        let stats = self.stats();
        let main = stats.first()?;
        Some(Summary {
            duration: main.since.map(|t| t.elapsed()).unwrap_or_default(),
            sent_mb: stats.iter().map(|s| s.sent).sum::<u64>() as f32 / 1e6,
            dropped: main.dropped,
            totals,
            error: stats.iter().find_map(failure),
        })
    }

    /// Hasil rekaman yang baru selesai: lokasi berkas atau pesan kesalahan.
    pub fn finished_recordings(&mut self) -> Vec<Result<PathBuf, String>> {
        let (active, done): (Vec<_>, Vec<_>) = std::mem::take(&mut self.recordings).into_iter().partition(Output::active);
        self.recordings = active;
        done.into_iter().map(|r| failure(&r.stats.lock()).map_or_else(|| Ok(r.file.clone().unwrap_or_default()), Err)).collect()
    }

    /// Menutup semua keluaran dengan rapi sebelum aplikasi keluar.
    pub fn finish(&self, limit: Duration) {
        self.end_live();
        self.stop_recording();
        let end = Instant::now() + limit;
        while Instant::now() < end && self.streams.iter().chain(&self.recordings).any(Output::active) {
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
