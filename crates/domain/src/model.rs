//! Data proyek: adegan, sumber, audio, dan pengaturan. Semuanya bisa disimpan ke JSON.
use crate::live::{Person, Record};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub type Id = u64;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Orientation {
    Portrait,
    Landscape,
}

impl Orientation {
    /// Ukuran acuan kanvas. Semua posisi sumber memakai satuan ini.
    pub fn size(self) -> (f32, f32) {
        match self {
            Self::Portrait => (1080.0, 1920.0),
            Self::Landscape => (1920.0, 1080.0),
        }
    }
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Portrait => "Potret",
            Self::Landscape => "Lanskap",
        }
    }
    pub fn other(self) -> Self {
        match self {
            Self::Portrait => Self::Landscape,
            Self::Landscape => Self::Portrait,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Pose {
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    /// Derajat, searah jarum jam.
    pub rot: f32,
}

impl Pose {
    /// Mengubah titik kanvas ke koordinat lokal (berpusat di tengah sumber, tanpa rotasi).
    pub fn to_local(&self, x: f32, y: f32) -> (f32, f32) {
        let (s, c) = self.rot.to_radians().sin_cos();
        let (dx, dy) = (x - self.cx, y - self.cy);
        (dx * c + dy * s, -dx * s + dy * c)
    }
    pub fn to_canvas(&self, lx: f32, ly: f32) -> (f32, f32) {
        let (s, c) = self.rot.to_radians().sin_cos();
        (self.cx + lx * c - ly * s, self.cy + lx * s + ly * c)
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (lx, ly) = self.to_local(x, y);
        lx.abs() <= self.w / 2.0 && ly.abs() <= self.h / 2.0
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub font: String,
    pub size: f32,
    pub bold: bool,
    pub color: [u8; 4],
    pub background: [u8; 4],
    pub outline: f32,
    pub outline_color: [u8; 4],
    /// 0 kiri, 1 tengah, 2 kanan.
    pub align: u8,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font: "Plus Jakarta Sans".into(),
            size: 72.0,
            bold: true,
            color: [255; 4],
            background: [0; 4],
            outline: 0.0,
            outline_color: [0, 0, 0, 255],
            align: 1,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Camera {
        device: String,
        width: u32,
        height: u32,
        fps: u32,
    },
    Display {
        id: String,
        cursor: bool,
    },
    Window {
        id: String,
        title: String,
    },
    /// Layar lewat portal PipeWire, untuk sesi Wayland. Angka berubah = minta izin ulang.
    Portal {
        request: u64,
    },
    /// Ponsel Android lewat USB atau Wi-Fi. Perangkat kosong berarti ponsel pertama yang tersambung.
    Phone {
        device: String,
        view: PhoneView,
        sound: bool,
        #[serde(default)]
        quality: PhoneQuality,
    },
    /// Layar iPhone atau iPad lewat AirPlay.
    Iphone {
        sound: bool,
        quality: PhoneQuality,
    },
    /// Kamera IP atau aplikasi kamera yang memberi alamat RTSP, HTTP, RTMP, atau SRT.
    Network {
        url: String,
        sound: bool,
    },
    Image {
        path: PathBuf,
    },
    Video {
        path: PathBuf,
        looped: bool,
    },
    Text {
        text: String,
        style: TextStyle,
    },
    Color {
        a: [u8; 4],
        b: [u8; 4],
        angle: f32,
    },
    Web {
        url: String,
        width: u32,
        height: u32,
    },
    Timer {
        seconds: u64,
        left_ms: u64,
        #[serde(skip)]
        ends_ms: Option<u64>,
        done: String,
        style: TextStyle,
    },
    Clock {
        seconds: bool,
        style: TextStyle,
    },
    Goal {
        label: String,
        metric: Metric,
        value: u32,
        target: u32,
        color: [u8; 4],
        style: TextStyle,
    },
    /// Muncul sebentar saat ada gift, pengikut baru, atau LIVE dibagikan.
    Alert {
        gift: bool,
        follow: bool,
        share: bool,
        min_diamonds: u32,
        seconds: f32,
        color: [u8; 4],
        style: TextStyle,
    },
    ChatBox {
        rows: u32,
        gifts: bool,
        color: [u8; 4],
        style: TextStyle,
    },
    Ranking {
        rows: u32,
        color: [u8; 4],
        style: TextStyle,
    },
    /// Penonton memilih dengan mengetik nomor pilihan di chat.
    Poll {
        question: String,
        options: Vec<String>,
        color: [u8; 4],
        style: TextStyle,
    },
}

/// Angka yang diikuti widget target.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Metric {
    Manual,
    Follows,
    Likes,
    Diamonds,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum PhoneView {
    #[default]
    Screen,
    Back,
    Front,
}

/// Besarnya gambar yang diminta dari ponsel.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum PhoneQuality {
    /// Sisi panjang 1920 piksel, sama dengan kanvas siaran terbesar.
    #[default]
    Full,
    /// Lebih kecil, untuk Wi-Fi yang lambat atau komputer yang sibuk.
    Light,
}

impl Kind {
    pub fn label(&self) -> &'static str {
        match self {
            Kind::Camera { .. } => "Kamera",
            Kind::Display { .. } => "Layar",
            Kind::Window { .. } => "Jendela atau game",
            Kind::Portal { .. } => "Layar (Wayland)",
            Kind::Phone { .. } => "Ponsel Android",
            Kind::Iphone { .. } => "iPhone",
            Kind::Network { .. } => "Kamera jaringan",
            Kind::Image { .. } => "Gambar",
            Kind::Video { .. } => "Video",
            Kind::Text { .. } => "Teks",
            Kind::Color { .. } => "Warna",
            Kind::Web { .. } => "Halaman web",
            Kind::Timer { .. } => "Hitung mundur",
            Kind::Clock { .. } => "Jam",
            Kind::Goal { .. } => "Target",
            Kind::Alert { .. } => "Alert",
            Kind::ChatBox { .. } => "Kotak chat",
            Kind::Ranking { .. } => "Peringkat gift",
            Kind::Poll { .. } => "Polling chat",
        }
    }
    /// Sumber yang membawa suaranya sendiri.
    pub fn has_sound(&self) -> bool {
        matches!(
            self,
            Kind::Video { .. }
                | Kind::Web { .. }
                | Kind::Phone { sound: true, .. }
                | Kind::Iphone { sound: true, .. }
                | Kind::Network { sound: true, .. }
        )
    }
    /// Ukuran di kanvas mengikuti isinya, bukan bingkai yang tetap.
    pub fn grows_with_content(&self) -> bool {
        matches!(self, Kind::Text { .. } | Kind::Timer { .. } | Kind::Clock { .. })
    }
    /// Ukuran tetap untuk widget yang isinya datang dan pergi.
    pub fn fixed_size(&self) -> Option<(usize, usize)> {
        match self {
            Kind::Goal { .. } => Some((900, 168)),
            Kind::Alert { .. } => Some((900, 200)),
            Kind::ChatBox { rows, .. } => Some((760, (*rows).clamp(2, 20) as usize * 84)),
            Kind::Ranking { rows, .. } => Some((640, 96 + (*rows).clamp(1, 10) as usize * 76)),
            Kind::Poll { options, .. } => Some((820, 120 + options.len().clamp(1, 6) * 96)),
            _ => None,
        }
    }
    fn fills_canvas(&self) -> bool {
        matches!(self, Kind::Display { .. } | Kind::Window { .. } | Kind::Portal { .. } | Kind::Color { .. } | Kind::Web { .. })
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Chroma {
    pub color: [u8; 3],
    pub tolerance: f32,
    pub softness: f32,
    pub spill: f32,
}

impl Default for Chroma {
    fn default() -> Self {
        Self { color: [0, 200, 60], tolerance: 0.28, softness: 0.12, spill: 0.6 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum BackdropMode {
    Remove,
    Blur,
}

/// Pemisahan orang dari latarnya tanpa green screen.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Backdrop {
    pub mode: BackdropMode,
    /// Kekuatan buram, 0..1.
    pub blur: f32,
    /// -1 = tepi melebar, 1 = tepi menyempit.
    pub edge: f32,
}

impl Default for Backdrop {
    fn default() -> Self {
        Self { mode: BackdropMode::Remove, blur: 0.5, edge: 0.0 }
    }
}

/// Yang ditempelkan di wajah. Tiga terakhir menutup seluruh kepala dan mengikuti mata serta mulut.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Mask {
    #[default]
    None,
    Shades,
    HeartShades,
    Cat,
    Bunny,
    Crown,
    PartyHat,
    Mustache,
    Flowers,
    CatHead,
    BearHead,
    RobotHead,
}

impl Mask {
    pub const ALL: [Mask; 12] = [
        Mask::None,
        Mask::Shades,
        Mask::HeartShades,
        Mask::Cat,
        Mask::Bunny,
        Mask::Crown,
        Mask::PartyHat,
        Mask::Mustache,
        Mask::Flowers,
        Mask::CatHead,
        Mask::BearHead,
        Mask::RobotHead,
    ];
    /// Menutup seluruh kepala.
    pub fn is_avatar(self) -> bool {
        matches!(self, Mask::CatHead | Mask::BearHead | Mask::RobotHead)
    }
    pub fn label(self) -> &'static str {
        match self {
            Mask::None => "Tanpa",
            Mask::Shades => "Kacamata hitam",
            Mask::HeartShades => "Kacamata hati",
            Mask::Cat => "Telinga kucing",
            Mask::Bunny => "Telinga kelinci",
            Mask::Crown => "Mahkota",
            Mask::PartyHat => "Topi pesta",
            Mask::Mustache => "Kumis",
            Mask::Flowers => "Mahkota bunga",
            Mask::CatHead => "Avatar kucing",
            Mask::BearHead => "Avatar beruang",
            Mask::RobotHead => "Avatar robot",
        }
    }
}

/// Efek untuk satu wajah di gambar. Semua kekuatan 0..1.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FaceLook {
    pub smooth: f32,
    pub glow: f32,
    pub slim: f32,
    pub eyes: f32,
    pub lips: f32,
    pub lip_color: [u8; 3],
    pub blush: f32,
    pub mask: Mask,
    /// Menyamarkan wajah dengan kotak-kotak besar.
    pub hide: bool,
}

impl Default for FaceLook {
    fn default() -> Self {
        Self {
            smooth: 0.4,
            glow: 0.2,
            slim: 0.0,
            eyes: 0.0,
            lips: 0.0,
            lip_color: [196, 48, 72],
            blush: 0.0,
            mask: Mask::None,
            hide: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub opacity: f32,
    /// 0 = siku, 1 = lingkaran/kapsul.
    pub radius: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    /// Kiri, atas, kanan, bawah. Pecahan dari ukuran asli.
    pub crop: [f32; 4],
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// Putaran rona dalam derajat.
    pub hue: f32,
    /// -1 = kebiruan, 1 = kekuningan.
    pub warmth: f32,
    pub sharpness: f32,
    pub chroma: Option<Chroma>,
    pub backdrop: Option<Backdrop>,
    #[serde(default)]
    pub face: Option<FaceLook>,
}

impl Look {
    /// Pengaturan yang mengubah warna, selain chroma key.
    pub fn tone(&self) -> [f32; 5] {
        [self.brightness, self.contrast, self.saturation, self.hue, self.warmth]
    }
    pub fn has_tone(&self) -> bool {
        self.tone() != Look::default().tone()
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            radius: 0.0,
            flip_h: false,
            flip_v: false,
            crop: [0.0; 4],
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            hue: 0.0,
            warmth: 0.0,
            sharpness: 0.0,
            chroma: None,
            backdrop: None,
            face: None,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: Id,
    pub name: String,
    pub kind: Kind,
    pub look: Look,
    /// Tata letak terpisah untuk potret dan lanskap. `None` sampai ukuran asli diketahui.
    pub pose: [Option<Pose>; 2],
    pub visible: bool,
    pub locked: bool,
    #[serde(default = "one")]
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
    /// Diputar juga di headphone. Kosong berarti mengikuti bawaan jenisnya.
    #[serde(default)]
    pub monitor: Option<bool>,
    /// Ukuran terpotong terakhir, untuk menjaga proporsi saat isi berubah.
    #[serde(default)]
    pub seen: Option<(f32, f32)>,
}

fn one() -> f32 {
    1.0
}

impl Item {
    pub fn new(id: Id, name: String, kind: Kind) -> Self {
        Self {
            id,
            name,
            kind,
            look: Look::default(),
            pose: [None; 2],
            visible: true,
            locked: false,
            volume: 1.0,
            muted: false,
            monitor: None,
            seen: None,
        }
    }

    /// Alert donasi perlu didengar penyiar, sedangkan video dan ponsel baru diputar bila diminta.
    pub fn monitored(&self) -> bool {
        self.monitor.unwrap_or(matches!(self.kind, Kind::Web { .. }))
    }

    /// Menyesuaikan ke kanvas: `fill` menutup seluruh kanvas dan memotong kelebihannya.
    pub fn fit(&mut self, orient: Orientation, fill: bool) {
        let Some((w, h)) = self.seen else { return };
        let (cw, ch) = orient.size();
        let (a, b) = (cw / w, ch / h);
        let k = if fill { a.max(b) } else { a.min(b) };
        self.pose[orient.index()] = Some(Pose { cx: cw / 2.0, cy: ch / 2.0, w: w * k, h: h * k, rot: 0.0 });
    }

    /// Menyesuaikan posisi dengan ukuran asli sumber. Mengembalikan true bila ada yang berubah.
    pub fn sync_size(&mut self, native: (usize, usize), orient: Orientation) -> bool {
        let c = self.look.crop;
        let now = ((native.0 as f32 * (1.0 - c[0] - c[2])).max(1.0), (native.1 as f32 * (1.0 - c[1] - c[3])).max(1.0));
        let mut changed = false;
        if let Some(old) = self.seen
            && old != now
        {
            let (rw, rh) = (now.0 / old.0, now.1 / old.1);
            for (o, p) in [Orientation::Portrait, Orientation::Landscape].into_iter().zip(&mut self.pose) {
                let Some(p) = p else { continue };
                if self.kind.grows_with_content() {
                    p.w *= rw;
                    p.h *= rh;
                } else if matches!(self.kind, Kind::Phone { .. } | Kind::Iphone { .. }) {
                    // Ponsel yang diputar tetap mengisi bagian kanvas yang sama besar, dan kembali seperti semula.
                    let (cw, ch) = o.size();
                    let share = (p.w / cw).max(p.h / ch);
                    let k = share * (cw / now.0).min(ch / now.1);
                    (p.w, p.h) = (now.0 * k, now.1 * k);
                } else {
                    p.h *= rh / rw;
                }
            }
            changed = true;
        }
        if self.seen != Some(now) {
            if self.seen.is_none() && !matches!(self.kind, Kind::Color { .. }) {
                // Posisi dari templat baru berupa kotak; sesuaikan dengan proporsi aslinya.
                let cover = matches!(self.kind, Kind::Camera { .. }) || self.kind.fills_canvas();
                for p in self.pose.iter_mut().flatten() {
                    let (kw, kh) = (p.w / now.0, p.h / now.1);
                    let k = if cover { kw.max(kh) } else { kw.min(kh) };
                    (p.w, p.h) = (now.0 * k, now.1 * k);
                }
            }
            self.seen = Some(now);
            changed = true;
        }
        let slot = &mut self.pose[orient.index()];
        if slot.is_none() {
            let (cw, ch) = orient.size();
            let max = if self.kind.fills_canvas() { 1.0 } else { 0.8 };
            let fit = (cw * max / now.0).min(ch * max / now.1);
            let scale = if self.kind.grows_with_content() { fit.min(1.0) } else { fit };
            *slot = Some(Pose { cx: cw / 2.0, cy: ch / 2.0, w: now.0 * scale, h: now.1 * scale, rot: 0.0 });
            changed = true;
        }
        changed
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Scene {
    pub id: Id,
    pub name: String,
    /// Urutan gambar: indeks 0 paling belakang.
    pub items: Vec<Item>,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum AudioDevice {
    Mic(String),
    Desktop(String),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct AudioInput {
    pub id: Id,
    pub name: String,
    pub device: AudioDevice,
    pub volume: f32,
    pub muted: bool,
    pub mono: bool,
    pub denoise: bool,
    /// Membuang suara komputer yang ikut tertangkap mikrofon.
    #[serde(default)]
    pub no_echo: bool,
    /// Hanya menangkap suara dekat dari mikrofon ini. Menggantikan `denoise`.
    #[serde(default)]
    pub near_only: bool,
    /// Suara (dB) yang lebih pelan dari ini dianggap bukan suara dekat.
    #[serde(default = "near_limit")]
    pub near_limit: f32,
    pub delay_ms: u32,
    pub monitor: bool,
}

/// Cukup rendah supaya mikrofon yang pelan pun tidak terpotong sebelum diukur.
pub fn near_limit() -> f32 {
    -55.0
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Sound {
    pub id: Id,
    pub name: String,
    pub path: PathBuf,
    pub volume: f32,
}

/// Gambar dan suara pilihan pengguna untuk satu gift, dicocokkan lewat nama aslinya.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct GiftMedia {
    pub gift: String,
    pub image: Option<PathBuf>,
    pub sound: Option<PathBuf>,
    #[serde(default = "full_volume")]
    pub volume: f32,
}

fn full_volume() -> f32 {
    1.0
}

/// Panduan area yang tertutup tombol dan chat di aplikasi penonton.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Guide {
    Off,
    Live,
    ForYou,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FeedKind {
    Page,
    Euler,
}

/// Bagian isi chat yang bisa dipisah.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Lane {
    Chat,
    Gifts,
    /// Pengikut baru, dibagikan, suka, dan bergabung.
    Activity,
}

impl Lane {
    pub fn name(self) -> &'static str {
        match self {
            Lane::Chat => "Chat",
            Lane::Gifts => "Gift",
            Lane::Activity => "Aktivitas",
        }
    }
    pub fn empty(self) -> &'static str {
        match self {
            Lane::Chat => "Belum ada chat.",
            Lane::Gifts => "Belum ada gift.",
            Lane::Activity => "Belum ada aktivitas.",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Arrange {
    Merged,
    Stacked,
    Columns,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct LaneSlot {
    pub lane: Lane,
    pub on: bool,
    /// Bagian ruang dibanding yang lain.
    pub share: f32,
}

/// Tata letak isi chat. Urutan `slots` adalah urutan tampilnya.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ChatLayout {
    pub arrange: Arrange,
    pub slots: [LaneSlot; 3],
}

impl Default for ChatLayout {
    fn default() -> Self {
        let slot = |lane, share| LaneSlot { lane, on: true, share };
        Self { arrange: Arrange::Merged, slots: [slot(Lane::Chat, 1.4), slot(Lane::Gifts, 1.0), slot(Lane::Activity, 0.8)] }
    }
}

/// Pengaturan panel chat.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatPrefs {
    pub user: String,
    pub source: FeedKind,
    /// Kata dan penonton yang disembunyikan dari tampilan Zionly. Tidak berpengaruh di TikTok.
    pub blocked: Vec<String>,
    pub hidden: Vec<Person>,
    /// Yang dibisukan, diblokir, dan moderator di TikTok, sejauh yang diketahui Zionly.
    pub records: Vec<Record>,
    pub show_follows: bool,
    pub show_shares: bool,
    pub show_joins: bool,
    pub show_likes: bool,
    pub font_size: f32,
    pub connect_on_live: bool,
    /// Jendela chat mengambang.
    pub floating: bool,
    pub float_opacity: f32,
    pub float_on_top: bool,
    /// Susunan isi jendela mengambang. Panel utama terlalu sempit untuk dibagi.
    pub float_layout: ChatLayout,
    /// Gift mulai nilai koin ini tampil sebagai kartu di antara chat.
    pub big_gift: u32,
}

impl Default for ChatPrefs {
    fn default() -> Self {
        Self {
            user: String::new(),
            source: FeedKind::Page,
            blocked: vec![],
            hidden: vec![],
            records: vec![],
            show_follows: true,
            show_shares: true,
            show_joins: false,
            show_likes: true,
            font_size: 14.0,
            connect_on_live: true,
            floating: false,
            float_opacity: 0.8,
            float_on_top: true,
            float_layout: ChatLayout::default(),
            big_gift: 100,
        }
    }
}

/// Berpindah adegan sendiri, misalnya untuk bergantian antara dua kamera.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Rotation {
    pub on: bool,
    pub secs: u32,
    /// Adegan yang tidak ikut bergantian.
    pub skip: Vec<Id>,
}

impl Default for Rotation {
    fn default() -> Self {
        Self { on: false, secs: 20, skip: vec![] }
    }
}

impl Rotation {
    /// Adegan berikutnya menurut urutan daftar, atau `None` bila tidak ada tujuan lain.
    pub fn next(&self, scenes: &[Scene], active: Id) -> Option<Id> {
        let at = scenes.iter().position(|s| s.id == active)?;
        let after = scenes[at + 1..].iter().chain(&scenes[..at]);
        after.map(|s| s.id).find(|id| !self.skip.contains(id))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Transition {
    Cut,
    Fade,
    Slide,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Sisi pendek kanvas: 720 atau 1080.
    pub short_side: u32,
    pub fps: u32,
    pub video_kbps: u32,
    pub audio_kbps: u32,
    /// Nama encoder FFmpeg, atau kosong untuk otomatis.
    pub encoder: String,
    pub record_dir: PathBuf,
    pub record_while_live: bool,
    pub live_title: String,
    pub live_topic: String,
    /// Rekaman memakai HEVC. Siaran selalu H.264 karena itu yang diterima TikTok.
    pub record_hevc: bool,
    /// Panjang putar ulang dalam detik, atau 0 bila mati.
    pub replay_secs: u32,
    /// Simpan putar ulang otomatis saat ada gift dengan nilai koin sebesar ini, atau 0 bila mati.
    pub replay_gift: u32,
    /// Mode dual: kanvas potret dan lanskap aktif bersamaan, masing-masing dengan tata letaknya.
    pub dual: bool,
    pub transition: Transition,
    pub transition_ms: u32,
    pub ffmpeg: String,
    pub server: String,
    pub guide: Guide,
    pub hear_effects: bool,
    pub effects_volume: f32,
    pub effects_muted: bool,
    /// Perangkat untuk mendengarkan suara dari Zionly. Kosong berarti bawaan sistem.
    pub headphones: String,
    /// Volume di headphone saja, tidak memengaruhi siaran.
    pub headphones_volume: f32,
    /// Volume seluruh suara ke penonton dan rekaman.
    pub master_volume: f32,
    pub chat: ChatPrefs,
    pub hotkeys: bool,
    /// Lama fokus dan sorot bertahan dalam detik, atau 0 sampai ditekan lagi.
    pub effect_hold: u32,
    /// Perangkat kamera virtual pilihan pengguna. Kosong berarti yang pertama ditemukan.
    pub camera_out: String,
    pub rotation: Rotation,
    /// Letak panel pengaturan sumber setelah digeser pengguna, dalam titik layar.
    pub props_at: Option<[f32; 2]>,
    /// Linux: jalankan lewat XWayland supaya jendela mengambang bisa selalu di atas.
    pub x11: bool,
    /// Tanya ke GitHub saat aplikasi dibuka apakah ada versi baru.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            short_side: 1080,
            fps: 30,
            video_kbps: 4000,
            audio_kbps: 128,
            encoder: String::new(),
            record_dir: dirs::video_dir().or_else(dirs::home_dir).unwrap_or_default().join("Zionly"),
            record_while_live: false,
            live_title: String::new(),
            live_topic: String::new(),
            record_hevc: false,
            replay_secs: 0,
            replay_gift: 0,
            dual: false,
            transition: Transition::Fade,
            transition_ms: 300,
            ffmpeg: String::new(),
            server: String::new(),
            guide: Guide::Live,
            hear_effects: false,
            effects_volume: 1.0,
            effects_muted: false,
            headphones: String::new(),
            headphones_volume: 1.0,
            master_volume: 1.0,
            chat: ChatPrefs::default(),
            hotkeys: true,
            effect_hold: 0,
            camera_out: String::new(),
            rotation: Rotation::default(),
            props_at: None,
            x11: false,
            check_updates: true,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub next_id: Id,
    pub orientation: Orientation,
    pub scenes: Vec<Scene>,
    pub active: Id,
    pub audio: Vec<AudioInput>,
    #[serde(default)]
    pub sounds: Vec<Sound>,
    #[serde(default)]
    pub gifts: Vec<GiftMedia>,
    pub settings: Settings,
}

impl Default for Project {
    fn default() -> Self {
        let scene = |id, name: &str| Scene { id, name: name.into(), items: vec![] };
        let audio = |id, name: &str, device| AudioInput {
            id,
            name: name.into(),
            device,
            volume: 1.0,
            muted: false,
            mono: false,
            denoise: false,
            no_echo: false,
            near_only: false,
            near_limit: near_limit(),
            delay_ms: 0,
            monitor: false,
        };
        Self {
            version: 1,
            next_id: 10,
            orientation: Orientation::Portrait,
            scenes: vec![scene(1, "Utama"), scene(2, "Segera kembali")],
            active: 1,
            audio: vec![
                audio(3, "Mikrofon", AudioDevice::Mic("default".into())),
                audio(4, "Suara komputer", AudioDevice::Desktop("default".into())),
            ],
            sounds: vec![],
            gifts: vec![],
            settings: Settings::default(),
        }
    }
}

impl Project {
    pub fn new_id(&mut self) -> Id {
        self.next_id += 1;
        self.next_id
    }
    pub fn scene(&self) -> &Scene {
        self.scenes.iter().find(|s| s.id == self.active).unwrap_or(&self.scenes[0])
    }
    /// Apakah ada suara yang sedang diputar ulang ke headphone atau speaker pengguna.
    pub fn listening(&self) -> bool {
        self.settings.hear_effects
            || self.audio.iter().any(|a| a.monitor)
            || self.scene().items.iter().any(|i| i.visible && i.kind.has_sound() && i.monitored())
    }
    pub fn scene_mut(&mut self) -> &mut Scene {
        let i = self.scenes.iter().position(|s| s.id == self.active).unwrap_or(0);
        &mut self.scenes[i]
    }
    pub fn item_mut(&mut self, id: Id) -> Option<&mut Item> {
        self.scene_mut().items.iter_mut().find(|i| i.id == id)
    }
    pub fn canvas_px(&self, orient: Orientation) -> (usize, usize) {
        let s = self.settings.short_side as usize;
        let long = s * 16 / 9;
        match orient {
            Orientation::Portrait => (s, long),
            Orientation::Landscape => (long, s),
        }
    }

    /// Memperbaiki berkas yang diedit tangan atau rusak sebagian.
    fn repair(mut self) -> Self {
        if self.scenes.is_empty() {
            self.scenes = Self::default().scenes;
        }
        if !self.scenes.iter().any(|s| s.id == self.active) {
            self.active = self.scenes[0].id;
        }
        let top = self
            .scenes
            .iter()
            .flat_map(|s| s.items.iter().map(|i| i.id).chain([s.id]))
            .chain(self.audio.iter().map(|a| a.id))
            .chain(self.sounds.iter().map(|a| a.id))
            .max();
        self.next_id = self.next_id.max(top.unwrap_or(0));
        let s = &mut self.settings;
        s.short_side = if s.short_side <= 720 { 720 } else { 1080 };
        s.fps = if s.fps > 30 { 60 } else { 30 };
        s.video_kbps = s.video_kbps.clamp(500, 20000);
        s.audio_kbps = s.audio_kbps.clamp(64, 320);
        self
    }

    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let mut raw: serde_json::Value = serde_json::from_str(&text).context("isi proyek tidak bisa dibaca")?;
        mute_old_pages(&mut raw);
        let p: Project = serde_json::from_value(raw).context("isi proyek tidak bisa dibaca")?;
        anyhow::ensure!(p.version == 1, "versi proyek {} belum didukung", p.version);
        Ok(p.repair())
    }

    /// Menulis ke berkas sementara lalu mengganti, supaya proyek tidak rusak bila komputer mati.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let dir = path.parent().context("lokasi proyek tidak valid")?;
        std::fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut tmp, self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
}

/// Sampai versi 0.4, halaman web dibisukan di pengaturannya sendiri, bukan di mixer.
fn mute_old_pages(project: &mut serde_json::Value) {
    fn list<'a>(v: &'a mut serde_json::Value, key: &str) -> impl Iterator<Item = &'a mut serde_json::Value> {
        v.get_mut(key).and_then(|l| l.as_array_mut()).into_iter().flatten()
    }
    for i in list(project, "scenes").flat_map(|s| list(s, "items")) {
        if i["kind"]["Web"]["mute"] == true {
            i["muted"] = true.into();
        }
    }
}

pub fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| ".".into()).join("zionly-live-studio")
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn item(kind: Kind) -> Item {
        Item::new(1, "x".into(), kind)
    }

    #[test]
    fn fill_covers_and_fit_stays_inside() {
        let mut i = item(Kind::Image { path: "".into() });
        i.sync_size((1600, 900), Orientation::Portrait);
        i.fit(Orientation::Portrait, true);
        assert!(i.pose[0].is_some_and(|p| p.w >= 1080.0 && p.h >= 1919.9));
        i.fit(Orientation::Portrait, false);
        assert!(i.pose[0].is_some_and(|p| p.w <= 1080.1 && p.h <= 1920.0));
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/proyek.json");
        let mut p = Project::default();
        p.scenes[0].items.push(item(Kind::Text { text: "halo".into(), style: TextStyle::default() }));
        p.save(&path).unwrap();
        assert_eq!(Project::load(&path).unwrap(), p);
    }

    #[test]
    fn pages_muted_in_old_projects_stay_muted() {
        let web = |mute| serde_json::json!({"Web": {"url": "https://contoh.test", "width": 800, "height": 600, "mute": mute}});
        let mut raw = serde_json::to_value(Project::default()).unwrap();
        for mute in [true, false] {
            let mut i = serde_json::to_value(item(Kind::Clock { seconds: true, style: TextStyle::default() })).unwrap();
            i["kind"] = web(mute);
            i.as_object_mut().unwrap().remove("monitor");
            raw["scenes"][0]["items"].as_array_mut().unwrap().push(i);
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("proyek.json");
        std::fs::write(&path, raw.to_string()).unwrap();
        let p = Project::load(&path).unwrap();
        let n = p.scenes[0].items.len();
        let seen: Vec<_> = p.scenes[0].items[n - 2..].iter().map(|i| (i.muted, i.monitored())).collect();
        assert_eq!(seen, [(true, true), (false, true)]);
    }

    #[test]
    fn listening_follows_what_can_be_heard() {
        let mut p = Project::default();
        p.scene_mut().items.clear();
        assert!(!p.listening());
        p.audio[0].monitor = true;
        assert!(p.listening());
        p.audio[0].monitor = false;
        p.settings.hear_effects = true;
        assert!(p.listening());
        p.settings.hear_effects = false;
        // Overlay dari tautan didengarkan sejak awal, tetapi tidak saat disembunyikan.
        p.scene_mut().items.push(item(Kind::Web { url: "https://contoh.test".into(), width: 400, height: 300 }));
        assert!(p.listening());
        p.scene_mut().items[0].visible = false;
        assert!(!p.listening());
    }

    #[test]
    fn broken_project_is_repaired() {
        let p = Project { scenes: vec![], active: 99, ..Project::default() }.repair();
        assert_eq!(p.active, p.scenes[0].id);
    }

    #[test]
    fn camera_keeps_aspect_when_cropped() {
        let mut i = item(Kind::Camera { device: "".into(), width: 1280, height: 720, fps: 30 });
        i.sync_size((1280, 720), Orientation::Portrait);
        let p = i.pose[0].unwrap();
        assert!((p.w / p.h - 16.0 / 9.0).abs() < 0.01 && p.w <= 1080.0);
        i.look.crop = [0.25, 0.0, 0.25, 0.0];
        i.sync_size((1280, 720), Orientation::Portrait);
        let q = i.pose[0].unwrap();
        assert!((q.w / q.h - 8.0 / 9.0).abs() < 0.01);
        assert!(i.pose[1].is_none());
    }

    #[test]
    fn pose_round_trips_through_rotation() {
        let p = Pose { cx: 100.0, cy: 50.0, w: 40.0, h: 20.0, rot: 37.0 };
        let (x, y) = p.to_canvas(12.0, -7.0);
        let (lx, ly) = p.to_local(x, y);
        assert!((lx - 12.0).abs() < 1e-3 && (ly + 7.0).abs() < 1e-3);
        assert!(p.contains(x, y));
    }

    #[test]
    fn first_size_keeps_proportions_of_template_boxes() {
        let first = |kind| {
            let mut i = Item::new(1, String::new(), kind);
            i.pose[0] = Some(Pose { cx: 540.0, cy: 960.0, w: 800.0, h: 100.0, rot: 0.0 });
            i.sync_size((400, 100), Orientation::Portrait);
            i.pose[0].map(|p| (p.w, p.h))
        };
        assert_eq!(first(Kind::Text { text: String::new(), style: TextStyle::default() }), Some((400.0, 100.0)));
        assert_eq!(first(Kind::Camera { device: String::new(), width: 1, height: 1, fps: 1 }), Some((800.0, 200.0)));
    }

    #[test]
    fn a_rotated_phone_keeps_its_share_of_the_canvas() {
        let mut i = Item::new(1, String::new(), Kind::Iphone { sound: false, quality: PhoneQuality::Full });
        i.sync_size((900, 1600), Orientation::Portrait);
        i.fit(Orientation::Portrait, false);
        let size = |i: &Item| i.pose[0].map(|p| (p.w.round(), p.h.round()));
        assert_eq!(size(&i), Some((1080.0, 1920.0)));
        i.sync_size((1600, 900), Orientation::Portrait);
        assert_eq!(size(&i), Some((1080.0, 608.0)));
        i.sync_size((900, 1600), Orientation::Portrait);
        assert_eq!(size(&i), Some((1080.0, 1920.0)));
    }

    #[test]
    fn rotation_follows_the_list_and_skips_scenes() {
        let scene = |id| Scene { id, name: String::new(), items: vec![] };
        let all = [scene(1), scene(2), scene(3)];
        let mut r = Rotation::default();
        assert_eq!([1, 2, 3].map(|a| r.next(&all, a)), [Some(2), Some(3), Some(1)]);
        r.skip = vec![2];
        assert_eq!([1, 2, 3].map(|a| r.next(&all, a)), [Some(3), Some(3), Some(1)]);
        r.skip = vec![2, 3];
        assert_eq!(r.next(&all, 1), None);
    }
}
