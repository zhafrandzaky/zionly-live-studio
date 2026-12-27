//! Detak utama: menggambar adegan aktif sekian kali per detik lalu membagikan hasilnya.
use crate::audio::{Effects, Media, MixConfig, Mixer, load_sound};
use crate::backdrop::{Cutout, Matte};
use crate::compose::{Layer, compose, crossfade, halvings, needs_prepare, prepare, slide};
use crate::effects::{Director, Shot};
use crate::face::{Face, Tracked};
use crate::frame::{Frame, Pool, halve};
use crate::retouch::{retouch, wear};
use crate::sources::Sources;
use crossbeam_channel::{Sender, TrySendError};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Weak};
use std::time::{Duration, Instant};
use zionly_domain::live::{Feed, LiveEvent};
use zionly_domain::model::{Backdrop, Chroma, FaceLook, Id, Item, Kind, Look, Orientation, Pose, Project, Scene, Transition};

pub struct VideoMsg {
    pub frame: Arc<Vec<u8>>,
    /// Berapa kali frame ini ditulis, untuk menutup frame yang terlewat.
    pub repeat: u32,
}

struct VideoSink {
    id: u64,
    tx: Sender<VideoMsg>,
    len: usize,
    orientation: Orientation,
    owed: u32,
    /// Frame terakhir yang tidak sempat masuk antrean.
    late: Option<Arc<Vec<u8>>>,
    dropped: u64,
}

#[derive(Default)]
pub struct VideoSinks(Mutex<Vec<VideoSink>>);

impl VideoSinks {
    pub fn add(&self, id: u64, tx: Sender<VideoMsg>, len: usize, orientation: Orientation) {
        self.0.lock().push(VideoSink { id, tx, len, orientation, owed: 0, late: None, dropped: 0 });
    }
    /// Melepas tujuan. Bila encoder tertinggal, sisa waktunya diisi dulu supaya video tidak lebih pendek dari suara.
    pub fn remove(&self, id: u64) {
        let gone: Vec<_> = self.0.lock().extract_if(.., |s| s.id == id).collect();
        for s in gone {
            if let Some(frame) = s.late {
                let _ = s.tx.send_timeout(VideoMsg { frame, repeat: s.owed }, Duration::from_secs(3));
            }
        }
    }
    /// Kosong setelah tujuannya dilepas, supaya hitungan terakhir tidak tertimpa nol.
    pub fn dropped(&self, id: u64) -> Option<u64> {
        self.0.lock().iter().find(|s| s.id == id).map(|s| s.dropped)
    }
    fn wants(&self, o: Orientation) -> bool {
        self.0.lock().iter().any(|s| s.orientation == o)
    }
    fn send(&self, orientation: Orientation, frame: &Arc<Vec<u8>>, ticks: u32) {
        self.0.lock().retain_mut(|s| {
            if s.orientation != orientation {
                return true;
            }
            let repeat = s.owed + ticks;
            if frame.len() != s.len {
                s.owed = repeat;
                return true;
            }
            match s.tx.try_send(VideoMsg { frame: frame.clone(), repeat }) {
                Ok(()) => {
                    s.owed = 0;
                    s.late = None;
                    s.dropped += ticks as u64 - 1;
                    true
                }
                Err(TrySendError::Full(m)) => {
                    s.owed = repeat;
                    s.late = Some(m.frame);
                    s.dropped += ticks as u64;
                    true
                }
                Err(TrySendError::Disconnected(_)) => false,
            }
        });
    }
}

#[derive(Clone)]
pub struct Preview {
    pub seq: u64,
    pub at: Instant,
    pub w: usize,
    pub h: usize,
    pub data: Arc<Vec<u8>>,
}

struct Canvas {
    w: usize,
    h: usize,
    data: Arc<Vec<u8>>,
}

/// Tirai untuk efek sorot.
static SHADE: LazyLock<Arc<Frame>> = LazyLock::new(|| Arc::new(Frame::solid(2, 2, [0, 0, 0, 255])));

type Layers = Vec<(Arc<Frame>, Pose, Look)>;

/// Isi kanvas: nomor gambar, posisi, dan tampilan tiap sumber.
type Signature = Vec<(u64, Pose, Look)>;

/// Kanvas satu orientasi. Gambar lama dipakai lagi selama tidak ada yang berubah.
#[derive(Default)]
struct View {
    pool: Pool,
    old: Vec<u8>,
    last: Option<(Signature, Arc<Vec<u8>>)>,
}

pub struct Engine {
    me: Weak<Engine>,
    pub feed: Arc<Mutex<Feed>>,
    pub project: Mutex<Project>,
    /// Pratinjau per orientasi. Yang bukan utama hanya terisi dalam mode dual.
    pub preview: Mutex<[Option<Preview>; 2]>,
    /// Potret kecil tiap adegan, diperbarui selama adegannya aktif.
    pub thumbs: Mutex<HashMap<Id, Preview>>,
    pub errors: Mutex<HashMap<Id, String>>,
    /// Sumber yang gambarnya jalan tetapi suaranya tidak bisa diambil.
    pub no_sound: Mutex<HashMap<Id, String>>,
    /// Item yang belum punya gambar sama sekali.
    pub waiting: Mutex<Vec<Id>>,
    pub render_ms: Mutex<f32>,
    pub sinks: Arc<VideoSinks>,
    pub mixer: Arc<Mixer>,
    /// Efek dinamis yang sedang berjalan.
    pub effects: Mutex<Director>,
    pub stop: AtomicBool,
    sounds: Mutex<HashMap<PathBuf, Arc<Vec<[f32; 2]>>>>,
}

/// Hasil filter yang disimpan per sumber dan per tingkat pengecilan, supaya kedua kanvas mode dual tidak saling menimpa.
#[derive(Default)]
struct Prepared {
    done: HashMap<(Id, u32), Filtered>,
    cutouts: HashMap<Id, Cutout>,
    faces: HashMap<Id, Tracked>,
}

struct Filtered {
    source: u64,
    filter: Filter,
    frame: Arc<Frame>,
    used: bool,
}

type Filter = (Option<Chroma>, Option<Backdrop>, Option<FaceLook>, [f32; 5], f32);

impl Prepared {
    fn get(&mut self, item: &Item, pose: &Pose, scale: f32, raw: Arc<Frame>) -> Arc<Frame> {
        let look = &item.look;
        let c = look.crop;
        let sw = raw.w as f32 * (1.0 - c[0] - c[2]);
        let sh = raw.h as f32 * (1.0 - c[1] - c[3]);
        let n = halvings(sw, pose.w * scale).min(halvings(sh, pose.h * scale));
        if !needs_prepare(&raw, look, n) {
            return raw;
        }
        let filter = (look.chroma, look.backdrop, look.face, look.tone(), look.sharpness);
        if let Some(f) = self.done.get_mut(&(item.id, n))
            && f.source == raw.id
            && f.filter == filter
        {
            f.used = true;
            return f.frame.clone();
        }
        let (face, retouched) = match look.face {
            Some(l) => self.face(item, &raw, &l),
            None => (None, None),
        };
        let shown = retouched.as_ref().unwrap_or(&raw);
        let mut frame = match look.backdrop.map(|_| self.cutout(item.id, &raw)).transpose() {
            Ok(matte) => prepare(shown, look, n, matte.as_deref()),
            Err(e) => {
                // Lebih aman kosong daripada memperlihatkan ruangan yang ingin disembunyikan.
                log::error!("hapus latar {}: {e:#}", item.name);
                Frame::solid(raw.w, raw.h, [0; 4])
            }
        };
        if let Some((face, l)) = face.zip(look.face) {
            wear(&mut frame, &face, l.mask, 0.5f32.powi(n as i32));
        }
        let frame = Arc::new(frame);
        self.done.insert((item.id, n), Filtered { source: raw.id, filter, frame: frame.clone(), used: true });
        frame
    }

    /// Wajah untuk dipasangi masker, dan gambar yang wajahnya sudah diubah.
    fn face(&mut self, item: &Item, raw: &Frame, look: &FaceLook) -> (Option<Arc<Face>>, Option<Frame>) {
        let tracked = match Tracked::follow(self.faces.remove(&item.id), raw) {
            Ok(t) => t,
            Err(e) => {
                log::error!("efek wajah {}: {e:#}", item.name);
                return (None, None);
            }
        };
        let face = if look.hide || look.mask.is_avatar() { tracked.cover() } else { tracked.face.clone() };
        self.faces.insert(item.id, tracked);
        let retouched = face.as_ref().and_then(|f| retouch(raw, f, look));
        (face, retouched)
    }

    fn cutout(&mut self, id: Id, raw: &Frame) -> anyhow::Result<Arc<Matte>> {
        let cut = Cutout::follow(self.cutouts.remove(&id), raw)?;
        let matte = cut.matte.clone();
        self.cutouts.insert(id, cut);
        Ok(matte)
    }

    /// Membuang hasil yang tidak dipakai sejak pemanggilan sebelumnya.
    fn sweep(&mut self) {
        self.done.retain(|_, f| std::mem::take(&mut f.used));
        self.cutouts.retain(|id, _| self.done.keys().any(|(k, _)| k == id));
        self.faces.retain(|id, _| self.done.keys().any(|(k, _)| k == id));
    }
}

impl Engine {
    pub fn start(project: Project) -> Arc<Self> {
        let e = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            feed: Arc::default(),
            project: Mutex::new(project),
            preview: Mutex::default(),
            thumbs: Mutex::default(),
            errors: Mutex::default(),
            no_sound: Mutex::default(),
            waiting: Mutex::default(),
            render_ms: Mutex::new(0.0),
            sinks: Arc::default(),
            mixer: Mixer::start(),
            effects: Mutex::default(),
            stop: AtomicBool::new(false),
            sounds: Mutex::default(),
        });
        let t = e.clone();
        std::thread::Builder::new().name("mesin".into()).spawn(move || t.run()).expect("thread mesin");
        e
    }

    /// Memutar efek suara. Berkas dibaca di latar pada pemutaran pertama lalu disimpan di memori.
    pub fn play_sound(&self, path: &Path, volume: f32) {
        if let Some(pcm) = self.sounds.lock().get(path) {
            return self.mixer.play(pcm.clone(), volume);
        }
        let (path, mixer, engine) = (path.to_owned(), self.mixer.clone(), self.me.clone());
        std::thread::spawn(move || match load_sound(&path) {
            Ok(pcm) => {
                let pcm = Arc::new(pcm);
                mixer.play(pcm.clone(), volume);
                if let Some(e) = engine.upgrade() {
                    let mut all = e.sounds.lock();
                    if all.len() >= 32 {
                        all.clear();
                    }
                    all.insert(path, pcm);
                }
            }
            Err(e) => log::warn!("efek suara {}: {e:#}", path.display()),
        });
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.mixer.stop();
    }

    fn run(&self) {
        let mut sources = Sources::default();
        let mut prepared = Prepared::default();
        let mut views = [View::default(), View::default()];
        let (mut fps, mut start, mut tick) = (0, Instant::now(), 0u64);
        let mut current: Id = 0;
        let mut transition: Option<(Id, Instant)> = None;
        let mut seq = 0u64;
        while !self.stop.load(Ordering::Relaxed) {
            let p = self.project.lock().clone();
            let now = Instant::now();
            if p.settings.fps != fps || now.saturating_duration_since(start).as_secs_f64() * fps as f64 > tick as f64 + fps as f64 * 5.0 {
                (fps, start, tick) = (p.settings.fps, now, 0);
            }

            if p.active != current {
                if current != 0 && p.settings.transition != Transition::Cut {
                    transition = Some((current, now));
                }
                current = p.active;
            }
            let len = Duration::from_millis(p.settings.transition_ms.clamp(50, 2000) as u64);
            if transition.is_some_and(|(_, t)| now - t >= len) {
                transition = None;
            }
            let leaving = transition.and_then(|(id, _)| p.scenes.iter().find(|s| s.id == id));

            // Kamera dan layar tetap menyala di semua adegan supaya pindah adegan tidak berkedip.
            // Video hanya diputar saat adegannya tampil. Sumber tersembunyi dimatikan.
            let on_air = |s: &Scene| s.id == p.active || leaving.is_some_and(|l| l.id == s.id);
            let wanted = p.scenes.iter().flat_map(|s| {
                let on = on_air(s);
                s.items.iter().filter(move |i| i.visible && (on || !matches!(i.kind, Kind::Video { .. })))
            });
            sources.sync(wanted, fps);
            if sources.gifts != p.gifts {
                sources.gifts.clone_from(&p.gifts);
            }
            if tick.is_multiple_of(fps as u64 * 5) {
                let exists = |id| p.scenes.iter().any(|s| s.items.iter().any(|i| i.id == id));
                sources.forget_missing(exists);
                prepared.sweep();
                self.thumbs.lock().retain(|id, _| p.scenes.iter().any(|s| s.id == *id));
            }

            let moving = transition.zip(leaving).map(|((_, t0), l)| (l, (now - t0).as_secs_f32() / len.as_secs_f32()));
            let main = p.orientation;
            let (canvas, fresh) = self.render(&mut views[main.index()], &p, main, moving, &mut sources, &mut prepared);
            let second = (p.settings.dual || self.sinks.wants(main.other()))
                .then(|| self.render(&mut views[main.other().index()], &p, main.other(), moving, &mut sources, &mut prepared));
            self.publish_status(&p, &mut sources);
            for row in std::mem::take(&mut sources.started) {
                if let LiveEvent::Gift { name, .. } = &row.event
                    && let Some(g) = p.gifts.iter().find(|g| g.gift.eq_ignore_ascii_case(name))
                    && let Some(s) = &g.sound
                {
                    self.play_sound(s, g.volume);
                }
            }
            let took = now.elapsed().as_secs_f32() * 1000.0;
            {
                let mut r = self.render_ms.lock();
                *r += (took - *r) * 0.05;
            }

            // Tunggu giliran, lalu bayar semua detak yang terlewat.
            let due = start + Duration::from_secs_f64(tick as f64 / fps as f64);
            let wait = due.saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
            let next = (start.elapsed().as_secs_f64() * fps as f64) as u64 + 1;
            let ticks = next.saturating_sub(tick).max(1);
            tick += ticks;
            self.sinks.send(main, &canvas.data, ticks as u32);
            seq += 1;
            match second {
                Some((c, fresh)) => {
                    self.sinks.send(main.other(), &c.data, ticks as u32);
                    if fresh {
                        self.publish_preview(&p, main.other(), &c, seq, false);
                    }
                }
                None => {
                    self.preview.lock()[main.other().index()] = None;
                    views[main.other().index()] = View::default();
                }
            }
            if fresh || self.preview.lock()[main.index()].is_none() {
                self.publish_preview(&p, main, &canvas, seq, transition.is_none());
            }
        }
    }

    /// Menggambar adegan aktif beserta transisinya. Nilai kedua menandai apakah gambarnya baru.
    fn render(
        &self,
        view: &mut View,
        p: &Project,
        orient: Orientation,
        moving: Option<(&Scene, f32)>,
        sources: &mut Sources,
        prepared: &mut Prepared,
    ) -> (Canvas, bool) {
        let (w, h) = self.canvas_size(p, orient);
        let scale = w as f32 / orient.size().0;
        let pose_of = |id| p.scene().items.iter().find(|i| i.id == id && i.visible)?.pose[orient.index()];
        let shot = self.effects.lock().shot(orient, Instant::now(), pose_of);
        let layers = self.collect(p.scene(), orient, scale, shot, sources, prepared);
        let signature: Signature = layers.iter().map(|(f, pose, look)| (f.id, *pose, *look)).collect();
        if moving.is_none()
            && let Some((s, c)) = &view.last
            && *s == signature
            && c.len() == w * h * 4
        {
            return (Canvas { w, h, data: c.clone() }, false);
        }
        let mut canvas = view.pool.take(w * h * 4);
        paint(&mut canvas, w, scale, &layers);
        view.last = None;
        if let Some((old, t)) = moving {
            view.old.resize(w * h * 4, 0);
            paint(
                &mut view.old,
                w,
                scale,
                &self.collect(old, orient, scale, shot.map(|s| Shot { spotlight: None, ..s }), sources, prepared),
            );
            match p.settings.transition {
                Transition::Slide => slide(&mut canvas, &view.old, w, t),
                _ => crossfade(&mut canvas, &view.old, t),
            }
            return (Canvas { w, h, data: view.pool.share(canvas) }, true);
        }
        view.old = Vec::new();
        let data = view.pool.share(canvas);
        view.last = Some((signature, data.clone()));
        (Canvas { w, h, data }, true)
    }

    /// Ukuran penuh hanya dipakai saat ada siaran atau rekaman. Untuk pratinjau, separuhnya cukup.
    fn canvas_size(&self, p: &Project, orient: Orientation) -> (usize, usize) {
        let (w, h) = p.canvas_px(orient);
        if self.sinks.wants(orient) { (w, h) } else { (w / 2, h / 2) }
    }

    fn collect(
        &self,
        scene: &Scene,
        orient: Orientation,
        scale: f32,
        shot: Option<Shot>,
        sources: &mut Sources,
        prepared: &mut Prepared,
    ) -> Layers {
        let mut ready: Layers = vec![];
        let mut lit = None;
        for item in scene.items.iter().filter(|i| i.visible) {
            let shown = sources.frame(item, &self.feed.lock());
            let native = item.kind.fixed_size().or(shown.as_ref().map(|(f, _)| (f.w, f.h)));
            let Some(native) = native else { continue };
            let mut item = item.clone();
            if item.sync_size(native, orient) {
                // Tulis balik hanya hasil penyesuaian, karena pengguna mungkin sedang mengubah item ini.
                let mut live = self.project.lock();
                if let Some(i) = live.scenes.iter_mut().flat_map(|s| &mut s.items).find(|i| i.id == item.id) {
                    i.sync_size(native, orient);
                }
            }
            let (Some((raw, opacity)), Some(pose)) = (shown, item.pose[orient.index()]) else { continue };
            // Alert, kotak chat, dan widget lain tetap di tempatnya supaya masih terbaca saat gambar diperbesar.
            let stays = |s: &Shot| item.kind.fixed_size().is_some() && s.target != Some(item.id);
            let pose = shot.filter(|s| !stays(s)).map_or(pose, |s| s.framing.apply(pose, orient));
            let f = prepared.get(&item, &pose, scale, raw);
            let mut look = item.look;
            look.opacity *= opacity;
            if shot.and_then(|s| s.spotlight).is_some_and(|(id, _)| id == item.id) {
                lit = Some((f, pose, look));
            } else {
                ready.push((f, pose, look));
            }
        }
        // Tirai gelap di atas semuanya, lalu sumber yang disorot di atas tirai.
        if let (Some(lit), Some((_, shade))) = (lit, shot.and_then(|s| s.spotlight)) {
            let (w, h) = orient.size();
            let look = Look { opacity: shade, ..Look::default() };
            ready.push((SHADE.clone(), Pose { cx: w / 2.0, cy: h / 2.0, w, h, rot: 0.0 }, look));
            ready.push(lit);
        }
        ready
    }

    fn publish_status(&self, p: &Project, sources: &mut Sources) {
        let mut errors = HashMap::new();
        let mut waiting = vec![];
        let mut media = vec![];
        let mut no_sound = HashMap::new();
        for i in p.scene().items.iter().filter(|i| i.visible) {
            if let Some(s) = sources.slot(i) {
                if let Some(e) = s.error.lock().clone() {
                    errors.insert(i.id, e);
                } else if s.frame.lock().is_none() {
                    waiting.push(i.id);
                }
                if i.kind.has_sound() {
                    media.push(Media { id: i.id, buf: s.audio.clone(), volume: i.volume, muted: i.muted, monitor: i.monitored() });
                    if let Some(e) = s.no_sound.lock().clone() {
                        no_sound.insert(i.id, e);
                    }
                }
            }
        }
        *self.errors.lock() = errors;
        *self.waiting.lock() = waiting;
        *self.no_sound.lock() = no_sound;
        let s = &p.settings;
        let effects = Effects { volume: s.effects_volume, muted: s.effects_muted, monitor: s.hear_effects };
        *self.mixer.config.lock() = MixConfig {
            inputs: p.audio.clone(),
            media,
            effects,
            headphones: s.headphones.clone(),
            headphones_volume: s.headphones_volume,
            master_volume: s.master_volume,
        };
    }

    fn publish_preview(&self, p: &Project, orient: Orientation, canvas: &Canvas, seq: u64, steady: bool) {
        // Pratinjau setengah ukuran sudah lebih tajam daripada luasnya di layar.
        let (hw, hh, half) = if canvas.w == p.canvas_px(orient).0 {
            let (w, h, data) = halve(&canvas.data, canvas.w, canvas.h);
            (w, h, Arc::new(data))
        } else {
            (canvas.w, canvas.h, canvas.data.clone())
        };
        // Potret kecil cukup diperbarui sekali per detik.
        let due = self.thumbs.lock().get(&p.active).is_none_or(|t| t.at.elapsed() > Duration::from_secs(1));
        if steady && due {
            let (tw, th, t) = halve(&half, hw, hh);
            let (tw, th, t) = halve(&t, tw, th);
            self.thumbs.lock().insert(p.active, Preview { seq, at: Instant::now(), w: tw, h: th, data: Arc::new(t) });
        }
        self.preview.lock()[orient.index()] = Some(Preview { seq, at: Instant::now(), w: hw, h: hh, data: half });
    }
}

fn paint(canvas: &mut [u8], w: usize, scale: f32, ready: &Layers) {
    let layers: Vec<_> = ready.iter().map(|(f, pose, look)| Layer { frame: f, pose: *pose, look: *look }).collect();
    compose(canvas, w, scale, &layers);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_encoder_still_gets_the_full_length() {
        let sinks = VideoSinks::default();
        let (tx, rx) = crossbeam_channel::bounded(2);
        sinks.add(1, tx, 4, Orientation::Portrait);
        for _ in 0..10 {
            sinks.send(Orientation::Portrait, &Arc::new(vec![0; 4]), 1);
        }
        let written = std::thread::spawn(move || rx.iter().map(|m| m.repeat).sum::<u32>());
        assert_eq!(sinks.dropped(1), Some(8));
        sinks.remove(1);
        assert_eq!(sinks.dropped(1), None);
        assert_eq!(written.join().ok(), Some(10));
    }
}
