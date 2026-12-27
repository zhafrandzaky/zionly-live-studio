//! Mixer audio 48 kHz stereo. Setiap 10 ms satu blok dicampur dan dikirim ke semua keluaran.
use crate::near::{self, NearVoice};
use crate::platform;
use crossbeam_channel::{Sender, TrySendError};
use nnnoiseless::DenoiseState;
use parking_lot::Mutex;
use sonora::config::EchoCanceller;
use sonora::{AudioProcessing, Config, StreamConfig};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zionly_domain::model::{AudioDevice, AudioInput, Id};

pub const BLOCK: usize = 480;
pub(crate) type Stereo = [f32; 2];
/// Cadangan sebelum mulai dimainkan, untuk meredam pengiriman yang tidak rata.
const PREBUFFER: usize = BLOCK * 4;
const MAX_BACKLOG: usize = BLOCK * 20;

/// Antrean sampel dari satu perangkat ke mixer.
#[derive(Default)]
pub struct ChanBuf {
    ring: Mutex<(VecDeque<Stereo>, bool)>,
    ended: AtomicBool,
}

impl ChanBuf {
    pub fn push(&self, s: &[Stereo]) {
        let mut r = self.ring.lock();
        r.0.extend(s);
        if r.0.len() > MAX_BACKLOG {
            let cut = r.0.len() - PREBUFFER;
            r.0.drain(..cut);
        }
    }
    fn pop(&self, out: &mut [Stereo; BLOCK]) {
        let mut r = self.ring.lock();
        let (q, playing) = &mut *r;
        if !*playing && q.len() >= PREBUFFER {
            *playing = true;
        }
        if *playing {
            for o in out.iter_mut() {
                match q.pop_front() {
                    Some(s) => *o = s,
                    None => {
                        *playing = false;
                        break;
                    }
                }
            }
        }
    }
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.ring.lock().0.len()
    }
    #[cfg(test)]
    pub fn drain(&self) -> Vec<Stereo> {
        self.ring.lock().0.drain(..).collect()
    }
    pub fn set_ended(&self) {
        self.ended.store(true, Ordering::Relaxed);
    }
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }
}

pub fn read_f32(mut r: impl Read, buf: &ChanBuf) {
    let mut raw = [0u8; 1920];
    while r.read_exact(&mut raw).is_ok() {
        let s: Vec<Stereo> = raw
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| [f32::from_le_bytes([b[0], b[1], b[2], b[3]]), f32::from_le_bytes([b[4], b[5], b[6], b[7]])])
            .collect();
        buf.push(&s);
    }
}

/// Suara 16 bit dua kanal, urutan byte kecil dulu.
pub fn stereo_s16(raw: &[u8]) -> Vec<Stereo> {
    let one = |a, b| i16::from_le_bytes([a, b]) as f32 / 32768.0;
    raw.as_chunks::<4>().0.iter().map(|&[a, b, c, d]| [one(a, b), one(c, d)]).collect()
}

/// Potongan audio untuk encoder. `silence` = sampel hening yang harus ditulis dulu.
pub struct AudioMsg {
    pub silence: usize,
    pub pcm: Arc<Vec<u8>>,
}

struct Sink {
    id: u64,
    tx: Sender<AudioMsg>,
    missed: usize,
}

pub struct Media {
    pub id: Id,
    pub buf: Arc<ChanBuf>,
    pub volume: f32,
    pub muted: bool,
    pub monitor: bool,
}

/// Efek suara dan suara gift, satu kanal bersama.
pub struct Effects {
    pub volume: f32,
    pub muted: bool,
    pub monitor: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Self { volume: 1.0, muted: false, monitor: false }
    }
}

pub struct MixConfig {
    pub inputs: Vec<AudioInput>,
    pub media: Vec<Media>,
    pub effects: Effects,
    /// Perangkat untuk mendengarkan. Kosong berarti bawaan sistem.
    pub headphones: String,
    pub headphones_volume: f32,
    pub master_volume: f32,
}

impl Default for MixConfig {
    fn default() -> Self {
        Self {
            inputs: vec![],
            media: vec![],
            effects: Effects::default(),
            headphones: String::new(),
            headphones_volume: 1.0,
            master_volume: 1.0,
        }
    }
}

/// Perangkat bawaan sistem saat ini. `None` bila belum diketahui.
#[derive(Default, Clone, PartialEq)]
pub struct Defaults {
    pub mic: Option<String>,
    pub output: Option<String>,
    /// Perangkat yang terpasang beserta nomornya. Nomornya berganti saat perangkat dibuat ulang,
    /// misalnya Bluetooth yang pindah ke mode telepon. Selalu 0 bila sistem tidak memberi nomor.
    pub inputs: Vec<(String, u32)>,
    pub outputs: Vec<(String, u32)>,
    /// Yang baru saja hilang. Bluetooth hilang sekejap saat berganti mode, jadi belum dianggap terputus.
    blinking: Vec<String>,
}

impl Defaults {
    pub fn new(mic: Option<String>, output: Option<String>, inputs: Vec<(String, u32)>, outputs: Vec<(String, u32)>) -> Self {
        Self { mic, output, inputs, outputs, blinking: vec![] }
    }

    fn after(mut self, before: &Self) -> Self {
        let gone = before.all().filter(|d| !self.all().any(|now| now.0 == d.0));
        self.blinking = gone.map(|d| d.0.clone()).collect();
        self
    }

    fn all(&self) -> impl Iterator<Item = &(String, u32)> {
        self.inputs.iter().chain(&self.outputs)
    }

    fn installed(&self, name: &str) -> bool {
        let unknown = self.inputs.is_empty() && self.outputs.is_empty();
        unknown || self.blinking.iter().any(|b| b == name) || self.all().any(|d| d.0 == name)
    }

    /// Perangkat yang dipakai kanal saat ini: pilihan pengguna selama terpasang, atau penggantinya.
    fn usable(&self, d: &AudioDevice) -> AudioDevice {
        let (AudioDevice::Mic(name) | AudioDevice::Desktop(name)) = d;
        if name == "default" || self.installed(name) {
            return d.clone();
        }
        // Tanpa mikrofon, sistem menunjuk suara komputer sebagai masukan bawaan. Itu bukan pengganti mikrofon.
        let is_mic = |n: &String| platform::output_of(n) == n;
        match d {
            AudioDevice::Desktop(_) => AudioDevice::Desktop("default".into()),
            AudioDevice::Mic(_) if self.mic.as_ref().is_some_and(is_mic) => AudioDevice::Mic("default".into()),
            AudioDevice::Mic(_) => self.inputs.iter().find(|i| is_mic(&i.0)).map_or_else(|| d.clone(), |i| AudioDevice::Mic(i.0.clone())),
        }
    }

    /// Perangkat untuk mendengarkan saat ini. Kosong berarti bawaan sistem.
    fn usable_output<'a>(&self, headphones: &'a str) -> &'a str {
        if self.installed(headphones) { headphones } else { "" }
    }

    fn of(&self, d: &AudioDevice) -> Option<&String> {
        match d {
            AudioDevice::Mic(n) if n == "default" => self.mic.as_ref(),
            AudioDevice::Desktop(n) if n == "default" => self.output.as_ref(),
            _ => None,
        }
    }

    /// Nomor perangkat untuk mendengarkan saat ini.
    fn listening(&self, headphones: &str) -> Option<u32> {
        let name = if headphones.is_empty() { self.output.as_deref()? } else { headphones };
        self.outputs.iter().find(|s| s.0 == name).map(|s| s.1)
    }

    /// Nomor perangkat yang direkam sebuah kanal saat ini.
    fn recording(&self, d: &AudioDevice) -> Option<u32> {
        let found = match d {
            AudioDevice::Desktop(n) if n == "default" => {
                let output = self.output.as_deref()?;
                self.inputs.iter().find(|s| s.0 != output && platform::output_of(&s.0) == output)
            }
            AudioDevice::Mic(n) if n == "default" => self.inputs.iter().find(|s| Some(&s.0) == self.mic.as_ref()),
            AudioDevice::Mic(n) | AudioDevice::Desktop(n) => self.inputs.iter().find(|s| s.0 == *n),
        };
        found.map(|s| s.1)
    }

    /// Apakah kanal ini menangkap perangkat yang dipakai untuk mendengarkan.
    fn captures(&self, d: &AudioDevice, headphones: &str) -> bool {
        let AudioDevice::Desktop(d) = d else { return false };
        let name = |n: &str| if n.is_empty() || n == "default" { None } else { Some(platform::output_of(n).to_owned()) };
        match (name(d), name(headphones)) {
            (None, None) => true,
            (Some(a), Some(b)) => a == b,
            (Some(a), None) | (None, Some(a)) => self.output.as_ref() == Some(&a),
        }
    }
}

/// Kanal level untuk efek suara.
pub const EFFECTS: Id = 0;

struct Playing {
    pcm: Arc<Vec<Stereo>>,
    pos: usize,
    volume: f32,
}

#[derive(Default)]
pub struct Mixer {
    pub config: Mutex<MixConfig>,
    /// Puncak level per kanal (0..1+), menurun perlahan.
    pub levels: Mutex<HashMap<Id, f32>>,
    /// Kuat suara dekat (dB) sebelum gerbangnya, untuk kanal yang memakainya.
    pub voices: Mutex<HashMap<Id, f32>>,
    pub master: Mutex<f32>,
    /// Puncak level di perangkat untuk mendengarkan.
    pub ears: Mutex<f32>,
    /// Perangkat yang gagal dibuka.
    pub failed: Mutex<Vec<Id>>,
    /// Kanal yang menangkap perangkat untuk mendengarkan, jadi sudah terdengar dengan sendirinya.
    pub already_heard: Mutex<Vec<Id>>,
    /// Kanal yang perangkat pilihannya tidak terpasang dan sedang memakai penggantinya.
    pub replaced: Mutex<Vec<Id>>,
    /// Perangkat untuk mendengarkan tidak bisa dibuka.
    pub headphones_failed: AtomicBool,
    /// Perangkat pilihan untuk mendengarkan tidak terpasang, jadi suaranya keluar di bawaan sistem.
    pub headphones_replaced: AtomicBool,
    defaults: Mutex<Defaults>,
    effects: Mutex<Vec<Playing>>,
    sinks: Mutex<Vec<Sink>>,
    stop: AtomicBool,
}

/// Peredam gema untuk satu mikrofon.
struct Echo {
    apm: AudioProcessing,
    /// Mikrofon ditahan sebentar supaya suara speaker selalu tiba lebih dulu daripada gemanya.
    held: VecDeque<f32>,
}

impl Echo {
    const HOLD: usize = BLOCK * 3;

    fn new() -> Self {
        let mono = StreamConfig::new(48_000, 1);
        let config = Config { echo_canceller: Some(EchoCanceller::default()), ..Config::default() };
        let apm = AudioProcessing::builder().config(config).capture_config(mono).render_config(mono).build();
        Self { apm, held: VecDeque::from(vec![0.0; Self::HOLD]) }
    }

    fn run(&mut self, b: &mut [Stereo; BLOCK], speaker: &[Stereo; BLOCK]) {
        let mono = |b: &[Stereo; BLOCK]| -> [f32; BLOCK] { std::array::from_fn(|i| (b[i][0] + b[i][1]) * 0.5) };
        self.held.extend(mono(b));
        let mic: Vec<f32> = self.held.drain(..BLOCK).collect();
        let mut out = [0.0; BLOCK];
        let heard = self.apm.process_render_f32(&[&mono(speaker)], &mut [&mut out]);
        if let Err(e) = heard.and_then(|()| self.apm.process_capture_f32(&[&mic], &mut [&mut out])) {
            log::error!("peredam gema: {e:?}");
            out.copy_from_slice(&mic);
        }
        for (s, v) in b.iter_mut().zip(out) {
            *s = [v; 2];
        }
    }
}

/// Pemisah suara dekat dan kuat suara terakhirnya (dB).
struct Near {
    voice: Box<NearVoice>,
    level: f32,
}

struct Channel {
    /// Pilihan pengguna, dan yang benar-benar terbuka.
    device: AudioDevice,
    using: AudioDevice,
    /// Perangkat bawaan yang sebenarnya terbuka, untuk mengetahui saat sistem menggantinya.
    real: Option<String>,
    serial: Option<u32>,
    buf: Arc<ChanBuf>,
    #[allow(dead_code)]
    handle: Box<dyn std::any::Any>,
    opened: Instant,
    echo: Option<Box<Echo>>,
    denoise: Option<[Box<DenoiseState<'static>>; 2]>,
    near: Option<Near>,
    delay: VecDeque<Stereo>,
}

/// Membuka `using`, yaitu perangkat pilihan pengguna atau penggantinya.
fn open(device: &AudioDevice, using: &AudioDevice) -> Channel {
    let buf = Arc::new(ChanBuf::default());
    let handle: Box<dyn std::any::Any> = match platform::audio_capture(using, buf.clone()) {
        Ok(h) => Box::new(h),
        Err(e) => {
            log::warn!("audio {using:?}: {e:#}");
            buf.set_ended();
            Box::new(())
        }
    };
    Channel {
        device: device.clone(),
        using: using.clone(),
        real: None,
        serial: None,
        buf,
        handle,
        opened: Instant::now(),
        echo: None,
        denoise: None,
        near: None,
        delay: VecDeque::new(),
    }
}

impl Channel {
    /// Membuka penggantinya bila perangkatnya hilang, kembali bila sudah ada, atau membuka ulang
    /// bila sistem pindah ke bawaan lain, misalnya saat headphone dicolok.
    fn keep_open(&mut self, defaults: &Defaults) {
        let usable = defaults.usable(&self.device);
        if usable != self.using {
            log::info!("audio {:?}: memakai {usable:?}", self.device);
            *self = open(&self.device, &usable);
        }
        let now = defaults.of(&self.using);
        let serial = defaults.recording(&self.using);
        let moved = self.real.is_some() && now.is_some() && self.real.as_ref() != now;
        // Server suara memindahkan rekaman ke perangkat lain saat perangkatnya hilang, dan tidak selalu mengembalikannya.
        let moved = moved || serial.is_some() && self.serial.is_some() && self.serial != serial;
        if moved || self.buf.ended() && self.opened.elapsed() > Duration::from_secs(3) {
            *self = open(&self.device, &usable);
        }
        if let Some(n) = now {
            self.real = Some(n.clone());
        }
        self.serial = serial.or(self.serial);
    }
}

/// Tujuan suara tiap kanal: siaran, headphone, atau keduanya.
struct Route {
    mix: [Stereo; BLOCK],
    ears: [Stereo; BLOCK],
    monitoring: bool,
    /// Suara di headphone kembali ke siaran lewat kanal Suara komputer.
    returns: bool,
}

impl Route {
    fn send(&mut self, b: &[Stereo; BLOCK], monitored: bool) {
        if monitored {
            self.monitoring = true;
            add(&mut self.ears, b);
        }
        // Yang akan kembali lewat Suara komputer tidak dikirim langsung, supaya penonton tidak mendengarnya dua kali.
        if !(monitored && self.returns) {
            add(&mut self.mix, b);
        }
    }
}

/// Peredam gema, mono, peredam bising atau suara orang lain, dan penundaan untuk satu blok. `speaker` adalah suara komputer pada saat yang sama.
fn process(ch: &mut Channel, cfg: &AudioInput, b: &mut [Stereo; BLOCK], speaker: Option<&[Stereo; BLOCK]>) {
    if let (true, Some(speaker)) = (cfg.no_echo, speaker) {
        ch.echo.get_or_insert_with(|| Box::new(Echo::new())).run(b, speaker);
    } else {
        ch.echo = None;
    }
    if cfg.mono {
        for s in b.iter_mut() {
            *s = [(s[0] + s[1]) * 0.5; 2];
        }
    }
    // Suara komputer berisi banyak suara yang semuanya diinginkan, jadi hanya untuk mikrofon.
    if cfg.near_only && matches!(cfg.device, AudioDevice::Mic(_)) {
        let near = ch.near.get_or_insert_with(|| Near { voice: Box::default(), level: near::QUIETEST });
        near.level = near.voice.run(b, cfg.near_limit);
        ch.denoise = None;
    } else {
        ch.near = None;
    }
    if cfg.denoise && ch.near.is_none() {
        let st = ch.denoise.get_or_insert_with(|| [DenoiseState::new(), DenoiseState::new()]);
        for (c, st) in st.iter_mut().enumerate() {
            let input: [f32; BLOCK] = std::array::from_fn(|i| b[i][c] * 32768.0);
            let mut out = [0.0; BLOCK];
            st.process_frame(&mut out, &input);
            for (s, o) in b.iter_mut().zip(out) {
                s[c] = o / 32768.0;
            }
        }
    } else {
        ch.denoise = None;
    }
    let want = cfg.delay_ms.min(5000) as usize * 48;
    while ch.delay.len() < want {
        ch.delay.push_front([0.0; 2]);
    }
    let extra = ch.delay.len() - want;
    ch.delay.drain(..extra);
    if want > 0 {
        for s in b.iter_mut() {
            ch.delay.push_back(*s);
            *s = ch.delay.pop_front().unwrap_or_default();
        }
    }
}

/// Perangkat untuk mendengarkan yang sedang terbuka, beserta keadaannya saat dibuka.
struct Monitor {
    out: platform::Headphones,
    chosen: String,
    default: Option<String>,
    serial: Option<u32>,
}

impl Monitor {
    /// Suaranya tidak lagi keluar di perangkat yang seharusnya.
    fn misplaced(&self, headphones: &str, now: &Defaults) -> bool {
        self.chosen != headphones
            || (headphones.is_empty() && self.default.is_some() && self.default != now.output)
            || (self.serial.is_some() && self.serial != now.listening(headphones))
    }
}

/// Mencegah pecah saat beberapa sumber keras bersamaan.
struct Limiter(f32);
impl Limiter {
    fn run(&mut self, b: &mut [Stereo]) {
        const CEILING: f32 = 0.97;
        for s in b {
            let peak = s[0].abs().max(s[1].abs());
            self.0 = (self.0 + 0.00002).min(1.0);
            if peak * self.0 > CEILING {
                self.0 = CEILING / peak;
            }
            s[0] *= self.0;
            s[1] *= self.0;
        }
    }
}

fn peak(b: &[Stereo]) -> f32 {
    b.iter().flatten().fold(0.0, |a, v| a.max(v.abs()))
}

impl Mixer {
    pub fn start() -> Arc<Self> {
        let m = Arc::new(Self::default());
        let t = m.clone();
        std::thread::Builder::new().name("mixer".into()).spawn(move || t.run()).expect("thread mixer");
        let t = m.clone();
        std::thread::Builder::new().name("perangkat suara".into()).spawn(move || t.follow_defaults()).expect("thread perangkat");
        m
    }

    /// Mencatat perangkat bawaan sistem tiap tiga detik.
    fn follow_defaults(&self) {
        while !self.stop.load(Ordering::Relaxed) {
            let now = platform::default_audio();
            let mut last = self.defaults.lock();
            *last = now.after(&last);
            drop(last);
            std::thread::park_timeout(Duration::from_secs(3));
        }
    }
    pub fn play(&self, pcm: Arc<Vec<[f32; 2]>>, volume: f32) {
        let mut e = self.effects.lock();
        if e.len() < 16 {
            e.push(Playing { pcm, pos: 0, volume });
        }
    }
    pub fn stop_effects(&self) {
        self.effects.lock().clear();
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    pub fn add_sink(&self, id: u64, tx: Sender<AudioMsg>) {
        self.sinks.lock().push(Sink { id, tx, missed: 0 });
    }
    pub fn remove_sink(&self, id: u64) {
        self.sinks.lock().retain(|s| s.id != id);
    }

    fn run(&self) {
        let mut chans: HashMap<Id, Channel> = HashMap::new();
        // Suara komputer untuk peredam gema, bila pengguna tidak memasukkannya ke mixer.
        let mut speaker: Option<Channel> = None;
        let (mut limiter, mut ears_limiter) = (Limiter(1.0), Limiter(1.0));
        let mut monitor: Option<Monitor> = None;
        let mut monitor_retry = Instant::now();
        let mut start = Instant::now();
        let mut n: u64 = 0;
        while !self.stop.load(Ordering::Relaxed) {
            let due = start + Duration::from_millis(n * 10);
            let now = Instant::now();
            if due > now {
                std::thread::sleep(due - now);
            } else if now - due > Duration::from_secs(5) {
                // Komputer baru bangun dari tidur: jangan mengejar menit yang hilang.
                start = now;
                n = 0;
            }
            n += 1;

            let mut out = Route { mix: [[0.0; 2]; BLOCK], ears: [[0.0; 2]; BLOCK], monitoring: false, returns: false };
            let mut levels = vec![];
            let (mut failed, mut replaced) = (vec![], vec![]);
            let defaults = self.defaults.lock().clone();
            let (headphones, volumes, pause_mics);
            {
                let cfg = self.config.lock();
                headphones = defaults.usable_output(&cfg.headphones).to_owned();
                // Penggantinya mungkin speaker, dan mikrofon yang diputar di speaker akan mendengung.
                pause_mics = headphones != cfg.headphones;
                volumes = (cfg.master_volume, cfg.headphones_volume);
                let already: Vec<Id> =
                    cfg.inputs.iter().filter(|i| defaults.captures(&defaults.usable(&i.device), &headphones)).map(|i| i.id).collect();
                let opened = |i: &AudioInput| chans.get(&i.id).is_some_and(|c| !c.buf.ended());
                out.returns =
                    monitor.is_some() && cfg.inputs.iter().any(|i| already.contains(&i.id) && !i.muted && i.volume > 0.0 && opened(i));
                chans.retain(|id, c| cfg.inputs.iter().any(|i| i.id == *id && i.device == c.device));
                let default = AudioDevice::Desktop("default".into());
                let wants_speaker = cfg.inputs.iter().any(|i| i.no_echo);
                let own = cfg.inputs.iter().find(|i| i.device == default).map(|i| i.id);
                let mut heard = [[0.0; 2]; BLOCK];
                if wants_speaker && own.is_none() {
                    let ch = speaker.get_or_insert_with(|| open(&default, &default));
                    ch.keep_open(&defaults);
                    ch.buf.pop(&mut heard);
                } else {
                    speaker = None;
                }
                // Suara komputer diambil lebih dulu, karena mikrofon membutuhkannya.
                let (first, rest): (Vec<_>, Vec<_>) = cfg.inputs.iter().partition(|i| Some(i.id) == own);
                for i in first.into_iter().chain(rest) {
                    let ch = chans.entry(i.id).or_insert_with(|| open(&i.device, &defaults.usable(&i.device)));
                    if ch.buf.ended() {
                        failed.push(i.id);
                    }
                    if ch.using != ch.device {
                        replaced.push(i.id);
                    }
                    ch.keep_open(&defaults);
                    let mut b = [[0.0; 2]; BLOCK];
                    ch.buf.pop(&mut b);
                    if Some(i.id) == own {
                        heard = b;
                    }
                    let monitored = i.monitor && !already.contains(&i.id) && !(pause_mics && matches!(i.device, AudioDevice::Mic(_)));
                    // Mikrofon yang didengarkan sendiri ada di suara speaker, jadi peredam gema akan ikut membuangnya.
                    let hears_itself = monitored && defaults.captures(&default, &headphones);
                    process(ch, i, &mut b, (!hears_itself).then_some(&heard));
                    b.iter_mut().flatten().for_each(|s| *s *= if i.muted { 0.0 } else { i.volume });
                    levels.push((i.id, peak(&b)));
                    out.send(&b, monitored);
                }
                // Dua sumber bisa berbagi satu tangkapan, misalnya overlay yang sama. Suaranya diambil sekali saja.
                let mut taken: Vec<(&Arc<ChanBuf>, [Stereo; BLOCK])> = vec![];
                for m in &cfg.media {
                    let mut b = match taken.iter().find(|t| Arc::ptr_eq(t.0, &m.buf)) {
                        Some(t) => t.1,
                        None => {
                            let mut b = [[0.0; 2]; BLOCK];
                            m.buf.pop(&mut b);
                            taken.push((&m.buf, b));
                            b
                        }
                    };
                    b.iter_mut().flatten().for_each(|s| *s *= if m.muted { 0.0 } else { m.volume });
                    levels.push((m.id, peak(&b)));
                    out.send(&b, m.monitor);
                }
                let mut b = [[0.0; 2]; BLOCK];
                self.effects.lock().retain_mut(|p| {
                    for (o, s) in b.iter_mut().zip(&p.pcm[p.pos..]) {
                        o[0] += s[0] * p.volume;
                        o[1] += s[1] * p.volume;
                    }
                    p.pos = (p.pos + BLOCK).min(p.pcm.len());
                    p.pos < p.pcm.len()
                });
                b.iter_mut().flatten().for_each(|s| *s *= if cfg.effects.muted { 0.0 } else { cfg.effects.volume });
                levels.push((EFFECTS, peak(&b)));
                out.send(&b, cfg.effects.monitor);
                *self.already_heard.lock() = already;
            }
            let Route { mut mix, mut ears, monitoring, .. } = out;
            mix.iter_mut().flatten().for_each(|s| *s *= volumes.0);
            limiter.run(&mut mix);
            ears.iter_mut().flatten().for_each(|s| *s *= volumes.1);
            ears_limiter.run(&mut ears);

            if !monitoring || monitor.as_ref().is_some_and(|m| m.misplaced(&headphones, &defaults)) {
                monitor = None;
                monitor_retry = Instant::now();
                self.headphones_failed.store(false, Ordering::Relaxed);
            }
            if monitoring && monitor.is_none() && Instant::now() >= monitor_retry {
                let again = self.headphones_failed.load(Ordering::Relaxed);
                match platform::Headphones::open(&headphones, again) {
                    Ok(out) => {
                        let (default, serial) = (defaults.output.clone(), defaults.listening(&headphones));
                        monitor = Some(Monitor { out, chosen: headphones.clone(), default, serial });
                    }
                    Err(e) => {
                        if !again {
                            log::warn!("pemantauan: {e:#}");
                        }
                        self.headphones_failed.store(true, Ordering::Relaxed);
                    }
                }
                monitor_retry = Instant::now() + Duration::from_secs(3);
            }
            if let Some(m) = &mut monitor {
                m.out.play(&ears);
                if m.default.is_none() {
                    m.default.clone_from(&defaults.output);
                }
                m.serial = m.serial.or_else(|| defaults.listening(&headphones));
                if n.is_multiple_of(100) {
                    let alive = m.out.alive();
                    self.headphones_failed.store(!alive, Ordering::Relaxed);
                    if !alive {
                        monitor = None;
                    }
                }
            }

            {
                let mut l = self.levels.lock();
                l.retain(|id, _| levels.iter().any(|x| x.0 == *id));
                for (id, p) in levels {
                    let e = l.entry(id).or_default();
                    *e = p.max(*e * 0.94);
                }
                let mut m = self.master.lock();
                *m = peak(&mix).max(*m * 0.94);
                let mut m = self.ears.lock();
                *m = if monitor.is_some() { peak(&ears).max(*m * 0.94) } else { 0.0 };
                *self.failed.lock() = failed;
                *self.replaced.lock() = replaced;
                self.headphones_replaced.store(pause_mics, Ordering::Relaxed);
                *self.voices.lock() = chans.iter().filter_map(|(id, c)| Some((*id, c.near.as_ref()?.level))).collect();
            }

            let mut sinks = self.sinks.lock();
            if !sinks.is_empty() {
                let pcm: Vec<u8> = mix.iter().flatten().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
                let pcm = Arc::new(pcm);
                sinks.retain_mut(|s| match s.tx.try_send(AudioMsg { silence: s.missed, pcm: pcm.clone() }) {
                    Ok(()) => {
                        s.missed = 0;
                        true
                    }
                    Err(TrySendError::Full(_)) => {
                        s.missed += BLOCK;
                        true
                    }
                    Err(TrySendError::Disconnected(_)) => false,
                });
            }
        }
    }
}

fn add(a: &mut [Stereo], b: &[Stereo]) {
    for (a, b) in a.iter_mut().zip(b) {
        a[0] += b[0];
        a[1] += b[1];
    }
}

/// Memuat berkas suara ke memori. Dibatasi 60 detik supaya hemat memori.
pub fn load_sound(path: &std::path::Path) -> anyhow::Result<Vec<Stereo>> {
    let out = crate::ffmpeg::ffmpeg()
        .arg("-i")
        .arg(path)
        .args(["-vn", "-t", "60", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"])
        .stdin(std::process::Stdio::null())
        .output()?;
    anyhow::ensure!(out.status.success() && !out.stdout.is_empty(), "berkas suara tidak bisa dibaca");
    let f = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    Ok(out.stdout.as_chunks::<8>().0.iter().map(|b| [f(&b[..4]), f(&b[4..])]).collect())
}

pub fn to_db(v: f32) -> f32 {
    if v <= 0.001 { -60.0 } else { (20.0 * v.log10()).max(-60.0) }
}
pub fn from_db(db: f32) -> f32 {
    if db <= -59.9 { 0.0 } else { 10f32.powf(db / 20.0) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn chan() -> (Channel, AudioInput) {
        let device = AudioDevice::Mic("uji".into());
        let c = Channel {
            device: device.clone(),
            using: device.clone(),
            real: None,
            serial: None,
            buf: Arc::default(),
            handle: Box::new(()),
            opened: Instant::now(),
            echo: None,
            denoise: None,
            near: None,
            delay: VecDeque::new(),
        };
        let i = AudioInput {
            id: 1,
            name: "".into(),
            device,
            volume: 1.0,
            muted: false,
            mono: false,
            denoise: false,
            no_echo: false,
            near_only: false,
            near_limit: -55.0,
            delay_ms: 0,
            monitor: false,
        };
        (c, i)
    }

    #[test]
    fn knows_when_the_headphone_is_captured() {
        let known = Defaults { output: Some("speaker".into()), ..Defaults::default() };
        let desktop = |n: &str| AudioDevice::Desktop(n.into());
        for (device, headphones, same) in [
            (desktop("default"), "", true),
            (desktop("default"), "speaker", true),
            (desktop("default"), "headphone", false),
            (desktop("headphone"), "headphone", true),
            (desktop("headphone"), "", false),
            (AudioDevice::Mic("default".into()), "", false),
        ] {
            assert_eq!(known.captures(&device, headphones), same, "{device:?} {headphones}");
        }
        assert!(!Defaults::default().captures(&desktop("default"), "headphone"), "belum diketahui");
    }

    fn devices(mic: &str, inputs: &[(&str, u32)], outputs: &[(&str, u32)]) -> Defaults {
        let list = |l: &[(&str, u32)]| l.iter().map(|d| (d.0.to_owned(), d.1)).collect();
        Defaults::new(Some(mic.into()), Some("laptop".into()), list(inputs), list(outputs))
    }

    #[test]
    fn falls_back_and_returns() {
        let (mic, laptop) = (|n: &str| AudioDevice::Mic(n.into()), ("laptop", 1));
        let there = || devices("built-in", &[("built-in", 3), ("tws-mic", 4)], &[laptop, ("tws", 7)]);
        let gone = || devices("built-in", &[("built-in", 3)], &[laptop]);
        assert_eq!((there().usable(&mic("tws-mic")), there().usable_output("tws")), (mic("tws-mic"), "tws"));

        let blink = gone().after(&there());
        assert_eq!((blink.usable(&mic("tws-mic")), blink.usable_output("tws")), (mic("tws-mic"), "tws"), "hilang sekejap");
        let gone = gone().after(&blink);
        assert_eq!((gone.usable(&mic("tws-mic")), gone.usable_output("tws")), (mic("default"), ""));
        assert_eq!(there().after(&gone).usable(&mic("tws-mic")), mic("tws-mic"));

        // Komputer tanpa mikrofon internal memakai mikrofon luar yang ada.
        let external = devices("built-in", &[("usb", 5)], &[laptop]);
        assert_eq!(external.usable(&mic("default")), mic("default"));
        #[cfg(target_os = "linux")]
        {
            let external = devices("laptop.monitor", &[("laptop.monitor", 2), ("usb", 5)], &[laptop]);
            assert_eq!(external.usable(&mic("tws-mic")), mic("usb"), "suara komputer bukan mikrofon");
        }
        assert_eq!(Defaults::default().usable(&mic("tws-mic")), mic("tws-mic"), "daftar belum diketahui");
    }

    #[test]
    fn notices_devices_that_came_back_as_new() {
        let at = |serial| devices("built-in", &[("laptop.monitor", 2), ("tws-mic", serial)], &[("laptop", 1), ("tws", serial)]);
        assert_eq!((at(7).listening("tws"), at(9).listening("tws"), at(9).listening("")), (Some(7), Some(9), Some(1)));
        assert_eq!(at(9).recording(&AudioDevice::Mic("tws-mic".into())), Some(9));
        #[cfg(target_os = "linux")]
        assert_eq!(at(9).recording(&AudioDevice::Desktop("default".into())), Some(2));
    }

    #[test]
    fn viewers_hear_each_channel_once() {
        let b = [[0.5; 2]; BLOCK];
        for (monitored, returns, viewers, ears) in
            [(false, false, 0.5, 0.0), (false, true, 0.5, 0.0), (true, false, 0.5, 0.5), (true, true, 0.0, 0.5)]
        {
            let mut r = Route { mix: [[0.0; 2]; BLOCK], ears: [[0.0; 2]; BLOCK], monitoring: false, returns };
            r.send(&b, monitored);
            assert_eq!((r.mix[0][0], r.ears[0][0], r.monitoring), (viewers, ears, monitored));
        }
    }

    #[test]
    fn delay_shifts_by_exact_samples() {
        let (mut c, mut i) = chan();
        i.delay_ms = 5;
        let mut b = [[0.0; 2]; BLOCK];
        b[0] = [1.0; 2];
        process(&mut c, &i, &mut b, Some(&[[0.0; 2]; BLOCK]));
        assert_eq!(b.iter().position(|s| s[0] == 1.0), Some(240));
    }

    #[test]
    fn mono_averages() {
        let (mut c, mut i) = chan();
        i.mono = true;
        let mut b = [[1.0, 0.0]; BLOCK];
        process(&mut c, &i, &mut b, Some(&[[0.0; 2]; BLOCK]));
        assert_eq!(b[9], [0.5, 0.5]);
    }

    #[test]
    fn denoise_reduces_steady_noise() {
        let (mut c, mut i) = chan();
        i.denoise = true;
        let mut seed = 1u32;
        let (mut before, mut after) = (0.0, 0.0);
        for n in 0..200 {
            let mut b = [[0.0f32; 2]; BLOCK];
            for s in &mut b {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *s = [((seed >> 16) as f32 / 65536.0 - 0.5) * 0.05; 2];
            }
            let e = |b: &[Stereo]| b.iter().map(|s| s[0] * s[0]).sum::<f32>();
            let raw = e(&b);
            process(&mut c, &i, &mut b, Some(&[[0.0; 2]; BLOCK]));
            if n > 100 {
                before += raw;
                after += e(&b);
            }
        }
        assert!(after < before * 0.4, "{before} -> {after}");
    }

    #[test]
    fn near_only_is_for_microphones() {
        let (mut c, mut i) = chan();
        i.near_only = true;
        i.near_limit = -10.0;
        let mut b = [[0.1; 2]; BLOCK];
        process(&mut c, &i, &mut b, None);
        assert_eq!(b, [[0.0; 2]; BLOCK]);
        i.device = AudioDevice::Desktop("uji".into());
        let mut b = [[0.1; 2]; BLOCK];
        process(&mut c, &i, &mut b, None);
        assert_eq!(b, [[0.1; 2]; BLOCK]);
    }

    #[test]
    fn echo_goes_and_voice_stays() {
        let (mut c, mut i) = chan();
        i.no_echo = true;
        let mut seed = 7u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as f32 / 65536.0 - 0.5
        };
        // Speaker terdengar lagi di mikrofon 60 ms kemudian dengan kekuatan 40%.
        let mut air = VecDeque::from(vec![0.0f32; 48 * 60]);
        let power = |b: &[Stereo]| b.iter().map(|s| s[0] * s[0]).sum::<f32>();
        let (mut echo, mut left, mut voice, mut kept) = (0.0, 0.0, 0.0, 0.0);
        let mut smooth = 0.0;
        for n in 0..1200 {
            // Keras lemahnya berubah-ubah seperti musik.
            let loud = if (n / 25) % 3 == 2 { 0.05 } else { 0.5 };
            let speaker: [Stereo; BLOCK] = std::array::from_fn(|_| {
                smooth += (noise() * loud - smooth) * 0.3;
                [smooth; 2]
            });
            let talking = n >= 800;
            let mut b = [[0.0; 2]; BLOCK];
            for (k, (s, out)) in b.iter_mut().zip(&speaker).enumerate() {
                air.push_back(out[0]);
                let t = (n * BLOCK + k) as f32 / 48_000.0;
                let v = if talking { (t * 220.0 * std::f32::consts::TAU).sin() * (0.6 + 0.4 * (t * 25.0).sin()) * 0.25 } else { 0.0 };
                *s = [air.pop_front().unwrap() * 0.4 + v; 2];
            }
            let raw = power(&b);
            process(&mut c, &i, &mut b, Some(&speaker));
            match n {
                500..800 => (echo, left) = (echo + raw, left + power(&b)),
                900.. => (voice, kept) = (voice + raw, kept + power(&b)),
                _ => {}
            }
        }
        assert!(left < echo * 0.01, "gema {echo} -> {left}");
        assert!(kept > voice * 0.3, "suara {voice} -> {kept}");
    }

    #[test]
    fn limiter_never_clips() {
        let mut b = vec![[2.5, -0.5]; 1000];
        Limiter(1.0).run(&mut b);
        assert!(peak(&b) <= 0.971);
    }

    #[test]
    fn backlog_is_bounded_and_prebuffered() {
        let c = ChanBuf::default();
        let mut out = [[0.0; 2]; BLOCK];
        c.push(&[[1.0; 2]; BLOCK]);
        c.pop(&mut out);
        assert_eq!(out[0], [0.0; 2]);
        c.push(&vec![[1.0; 2]; 100_000]);
        assert!(c.ring.lock().0.len() <= MAX_BACKLOG);
        c.pop(&mut out);
        assert_eq!(out[0], [1.0; 2]);
    }

    #[test]
    fn db_round_trip() {
        assert!((to_db(from_db(-12.0)) + 12.0).abs() < 0.01);
        assert_eq!(from_db(-60.0), 0.0);
    }
}
