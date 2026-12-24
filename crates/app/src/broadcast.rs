//! Memulai dan menghentikan siaran serta rekaman, dan ringkasan setelahnya.
use std::path::PathBuf;
use std::time::{Duration, Instant};
use zionly_domain::live::Totals;
use zionly_domain::model::{Orientation, Project};
use zionly_media::engine::Engine;
use zionly_media::output::{Config, Output, State, Stats, Target};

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
}

fn config(p: &Project, orientation: Orientation) -> Config {
    let (w, h) = p.canvas_px(orientation);
    let s = &p.settings;
    Config { w, h, orientation, fps: s.fps, video_kbps: s.video_kbps, audio_kbps: s.audio_kbps, encoder: s.encoder.clone() }
}

fn start(e: &Engine, p: &Project, o: Orientation, target: Target) -> Output {
    Output::start(target, config(p, o), e.sinks.clone(), e.mixer.clone())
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
