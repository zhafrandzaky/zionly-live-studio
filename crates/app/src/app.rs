//! Keadaan aplikasi dan susunan layar utama.
use crate::broadcast::Broadcast;
use crate::dialogs::Dialog;
use crate::hotkeys::{Action, Hotkeys, Trick};
use crate::icons::{self, Icon};
use crate::system::Usage;
use crate::update::Updates;
use crate::{dialogs, live_panel, mixer, moderation, phones, preview, props, sidebar, theme};
use eframe::egui::{self, Align, Color32, Key, Layout, Modifiers, Panel, RichText, Ui};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use zionly_domain::live::{FeedStatus, LiveEvent};
use zionly_domain::model::*;
use zionly_media::effects::Effect;
use zionly_media::engine::Engine;
use zionly_media::output::State;
use zionly_media::{ffmpeg, phone, platform};
use zionly_tiktok::credentials::{Credentials, Session};
use zionly_tiktok::feed::Handle;

/// Daftar perangkat, dibaca di latar karena bisa makan waktu.
#[derive(Default, Clone)]
pub struct Devices {
    pub cameras: Vec<platform::Choice>,
    pub displays: Vec<platform::Choice>,
    pub windows: Vec<platform::Choice>,
    pub audio: Vec<(AudioDevice, String)>,
    /// Speaker dan headphone untuk mendengarkan.
    pub outputs: Vec<platform::Choice>,
    /// Perangkat yang bisa menerima gambar Zionly sebagai kamera virtual.
    pub camera_out: Vec<platform::Choice>,
}

type Phones = Result<Vec<platform::Choice>, String>;
type ReplayResult = Result<PathBuf, String>;

pub struct App {
    pub engine: Arc<Engine>,
    pub path: PathBuf,
    pub selected: Option<Id>,
    /// Panel pengaturan sumber sedang terbuka. Isinya mengikuti sumber yang dipilih.
    pub props: bool,
    /// Letak panel itu pada frame terakhir. Kosong bila baru dibuka, jadi letaknya masih harus ditentukan.
    pub props_last: Option<egui::Pos2>,
    pub dialog: Option<Dialog>,
    pub cast: Broadcast,
    pub feed: Option<Handle>,
    pub login: Option<Session>,
    pub errand: Option<moderation::Errand>,
    pub people: moderation::People,
    pub devices: Arc<parking_lot::Mutex<Devices>>,
    /// Ponsel Android yang siap, atau alasan tidak ada yang bisa dipakai. `None` sampai dibutuhkan,
    /// karena mencarinya menyalakan layanan `adb` di latar.
    pub phones: Arc<parking_lot::Mutex<Option<Phones>>>,
    pub phones_at: Option<Instant>,
    pub audio_at: Option<Instant>,
    pub wireless: phones::Wireless,
    pub clipboard: Option<Item>,
    /// Stream key hanya ada di memori dan tidak pernah disimpan.
    pub key: String,
    pub second: (String, String),
    /// Alamat dari TikTok yang sudah disalin ke isian, beserta susunan kanvas saat itu.
    pub taken: Option<(Credentials, bool, Orientation)>,
    pub api_key: String,
    pub ffmpeg: Arc<parking_lot::Mutex<Option<Option<String>>>>,
    pub preview: preview::View,
    pub usage: Usage,
    pub updates: Updates,
    /// Sambungkan chat begitu siaran benar-benar berjalan.
    pub chat_after_live: bool,
    /// Tab panel LIVE: semua, atau satu jenis saja.
    pub filter: Option<Lane>,
    /// Putar ulang yang selesai disimpan.
    replays: (Sender<ReplayResult>, Receiver<ReplayResult>),
    /// Kejadian terakhir yang sudah diperiksa untuk putar ulang otomatis.
    seen_event: u64,
    /// Adegan yang sedang ditunggu gilirannya dan sejak kapan.
    rotated: (Id, Instant),
    /// Letak jendela chat mengambang selama aplikasi terbuka.
    pub float_at: Option<egui::Pos2>,
    /// Bingkai jendela mengambang digambar desktop, bukan ditiadakan.
    pub float_framed: bool,
    /// Kapan jendela mengambang dibuka, dalam detik sejak aplikasi berjalan.
    pub float_since: Option<f64>,
    /// Klik menembus jendela mengambang. Tidak disimpan, supaya jendela yang baru dibuka selalu bisa diklik.
    pub float_pass: bool,
    /// Nama gift yang diketik di menu Coba alert.
    pub test_gift: String,
    /// Nilai koin gift uji.
    pub test_coins: u32,
    pub toasts: Vec<(String, Color32, Instant)>,
    history: History,
    saved: Project,
    dirty_since: Option<Instant>,
    quitting: bool,
}

/// Riwayat untuk batalkan dan ulangi. Hanya isi adegan dan audio, bukan pengaturan.
#[derive(Default)]
struct History {
    past: Vec<Snapshot>,
    future: Vec<Snapshot>,
    now: Option<Snapshot>,
}

#[derive(Clone, PartialEq)]
struct Snapshot {
    scenes: Vec<Scene>,
    active: Id,
    audio: Vec<AudioInput>,
}

impl Snapshot {
    fn of(p: &Project) -> Self {
        Self { scenes: p.scenes.clone(), active: p.active, audio: p.audio.clone() }
    }
    fn restore(self, p: &mut Project) {
        (p.scenes, p.active, p.audio) = (self.scenes, self.active, self.audio);
    }
    /// Pindah adegan saja tidak dihitung sebagai suntingan.
    fn same_content(&self, o: &Self) -> bool {
        self.scenes == o.scenes && self.audio == o.audio
    }
}

impl History {
    fn record(&mut self, p: &Project) {
        let s = Snapshot::of(p);
        match &mut self.now {
            Some(now) if now.same_content(&s) => now.active = s.active,
            Some(now) => {
                self.past.push(std::mem::replace(now, s));
                self.future.clear();
                if self.past.len() > 60 {
                    self.past.remove(0);
                }
            }
            None => self.now = Some(s),
        }
    }
    fn step(&mut self, p: &mut Project, back: bool) -> bool {
        let (from, to) = if back { (&mut self.past, &mut self.future) } else { (&mut self.future, &mut self.past) };
        let Some(s) = from.pop() else { return false };
        to.extend(self.now.replace(s.clone()));
        s.restore(p);
        true
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext, project: Project, path: PathBuf, first_run: bool, warning: Option<String>) -> Self {
        theme::apply(&cc.egui_ctx);
        #[cfg(windows)]
        clear_behind_windows(cc);
        let found = Arc::new(parking_lot::Mutex::new(None));
        let (f, custom, ctx) = (found.clone(), project.settings.ffmpeg.clone(), cc.egui_ctx.clone());
        std::thread::spawn(move || {
            let v = ffmpeg::locate(&custom);
            let ok = v.is_some();
            *f.lock() = Some(v);
            ctx.request_repaint();
            if ok {
                ffmpeg::detect_encoders();
            }
        });
        let engine = Engine::start(project.clone());
        let mut app = Self {
            engine,
            path,
            selected: None,
            rotated: (0, Instant::now()),
            props: false,
            props_last: None,
            dialog: first_run.then(|| Dialog::Wizard(Default::default())),
            cast: Broadcast::default(),
            feed: None,
            login: None,
            errand: None,
            people: Default::default(),
            devices: Arc::default(),
            clipboard: None,
            phones: Default::default(),
            phones_at: None,
            audio_at: None,
            wireless: Default::default(),
            key: String::new(),
            second: Default::default(),
            taken: None,
            api_key: dialogs::load_api_key(),
            ffmpeg: found,
            preview: Default::default(),
            usage: Usage::default(),
            updates: Updates::default(),
            chat_after_live: false,
            filter: None,
            replays: std::sync::mpsc::channel(),
            seen_event: 0,
            float_at: None,
            float_framed: zionly_media::platform::wants_desktop_frame(),
            float_since: None,
            float_pass: false,
            test_gift: "Rose".into(),
            test_coins: 1,
            toasts: vec![],
            history: History::default(),
            saved: project,
            dirty_since: None,
            quitting: false,
        };
        if let Some(w) = warning {
            app.toast(w, theme::LIVE);
        }
        app.refresh_devices();
        if app.saved.settings.check_updates {
            app.updates.check(&cc.egui_ctx);
        }
        app
    }

    pub fn toast(&mut self, text: impl Into<String>, color: Color32) {
        self.toasts.push((text.into(), color, Instant::now()));
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn refresh_devices(&self) {
        let d = self.devices.clone();
        std::thread::spawn(move || {
            let new = Devices {
                cameras: platform::cameras(),
                displays: platform::displays(),
                windows: platform::windows(),
                audio: platform::audio_devices(),
                outputs: platform::audio_outputs(),
                camera_out: platform::virtual_cameras(),
            };
            *d.lock() = new;
        });
    }

    /// Memperbarui daftar perangkat suara selama pilihannya terlihat, supaya headphone yang baru dicolok muncul sendiri.
    pub fn find_audio(&mut self, ctx: &egui::Context) {
        const EVERY: Duration = Duration::from_secs(2);
        ctx.request_repaint_after(EVERY);
        if self.audio_at.is_some_and(|t| t.elapsed() < EVERY) || Arc::strong_count(&self.devices) > 1 {
            return;
        }
        self.audio_at = Some(Instant::now());
        let (d, ctx) = (self.devices.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (audio, outputs) = (platform::audio_devices(), platform::audio_outputs());
            let mut d = d.lock();
            (d.audio, d.outputs) = (audio, outputs);
            ctx.request_repaint();
        });
    }

    /// Mencari ponsel di latar, paling sering tiap tiga detik, supaya ponsel yang baru dicolok muncul sendiri.
    pub fn find_phones(&mut self, ctx: &egui::Context) {
        const EVERY: Duration = Duration::from_secs(3);
        ctx.request_repaint_after(EVERY);
        // Hitungan di atas satu berarti pencarian sebelumnya belum selesai.
        if self.phones_at.is_some_and(|t| t.elapsed() < EVERY) || Arc::strong_count(&self.phones) > 1 {
            return;
        }
        self.phones_at = Some(Instant::now());
        let (list, ctx) = (self.phones.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = phone::phones().map_err(|e| format!("{e:#}"));
            *list.lock() = Some(found);
            ctx.request_repaint();
        });
    }

    pub fn open_props(&mut self, id: Id) {
        self.selected = Some(id);
        if !self.props {
            self.props_last = None;
        }
        self.props = true;
    }

    pub fn add_item(&mut self, p: &mut Project, name: Option<String>, kind: Kind) {
        let base = name.unwrap_or_else(|| kind.label().to_owned());
        let taken = |n: &str| p.scene().items.iter().any(|i| i.name == n);
        let mut name = base.clone();
        let mut n = 2;
        while taken(&name) {
            name = format!("{base} {n}");
            n += 1;
        }
        let id = p.new_id();
        p.scene_mut().items.push(Item::new(id, name, kind));
        // Sumber baru biasanya langsung perlu diisi, misalnya memilih kamera atau berkas.
        self.open_props(id);
    }

    /// Nama sumber ikut ditaruh di papan klip sistem, karena egui hanya mengirim perintah tempel bila papan klip berisi teks.
    pub fn copy(&mut self, ctx: &egui::Context, i: Item) {
        ctx.copy_text(if i.name.is_empty() { "Zionly".to_owned() } else { i.name.clone() });
        self.clipboard = Some(i);
    }

    pub fn paste(&mut self, p: &mut Project) {
        if let Some(i) = self.clipboard.clone() {
            self.insert_copy(p, i);
        }
    }

    fn insert_copy(&mut self, p: &mut Project, mut i: Item) {
        i.id = p.new_id();
        for pose in i.pose.iter_mut().flatten() {
            pose.cx += 24.0;
            pose.cy += 24.0;
        }
        let id = i.id;
        p.scene_mut().items.push(i);
        self.selected = Some(id);
    }

    pub fn remove_selected(&mut self, p: &mut Project) {
        if let Some(id) = self.selected.take() {
            p.scene_mut().items.retain(|i| i.id != id || i.locked);
        }
    }

    pub fn toggle_record(&mut self, p: &Project) {
        if self.cast.recording() {
            self.cast.stop_recording();
        } else if ffmpeg::available() {
            self.cast.record(&self.engine, p);
        } else {
            self.toast("Rekaman butuh FFmpeg", theme::LIVE);
        }
    }

    /// Menyimpan beberapa detik terakhir. Hasilnya diberitahukan lewat pesan.
    pub fn save_replay(&mut self, p: &Project) {
        let Some(r) = self.cast.replay() else {
            return self.toast("Putar ulang belum aktif. Nyalakan di Pengaturan, bagian Rekaman.", theme::ACCENT);
        };
        let save = r.saver();
        let file = p.settings.record_dir.join(format!("Zionly {} putar ulang.mp4", zionly_media::file_stamp()));
        let tx = self.replays.0.clone();
        std::thread::spawn(move || {
            let _ = tx.send(save(&file).map(|()| file).map_err(|e| format!("{e:#}")));
        });
    }

    /// Gift besar menyimpan momennya sendiri.
    fn catch_moments(&mut self, p: &Project) {
        let (newest, big) = {
            let f = self.engine.feed.lock();
            let least = p.settings.replay_gift as u64;
            let big = f.alerts.iter().rev().take_while(|r| r.seq > self.seen_event).filter(|r| !r.test).any(|r| {
                matches!(&r.event, LiveEvent::Gift { count, diamonds_each, finished: true, .. } if *count as u64 * *diamonds_each as u64 >= least)
            });
            (f.alerts.back().map_or(0, |r| r.seq), big && least > 0)
        };
        self.seen_event = newest;
        if big && self.cast.replay().is_some() {
            self.save_replay(p);
        }
    }

    /// Efek berlaku untuk sumber yang dipilih, atau kamera paling depan bila tidak ada yang dipilih.
    pub fn play(&mut self, p: &Project, t: Trick) {
        let seen = || p.scene().items.iter().rev().filter(|i| i.visible);
        let camera = || seen().find(|i| matches!(i.kind, Kind::Camera { .. })).or_else(|| seen().find(|i| i.kind.fixed_size().is_none()));
        let target = seen().find(|i| Some(i.id) == self.selected).or_else(camera).map(|i| i.id);
        let effect = match (t, target) {
            (Trick::Shake, _) => Effect::Shake,
            (Trick::Focus, Some(id)) => Effect::Focus(id),
            (Trick::Spotlight, Some(id)) => Effect::Spotlight(id),
            (Trick::Punch, Some(id)) => Effect::Punch(id),
            (_, None) => return self.toast("Adegan ini belum punya sumber untuk diberi efek", theme::MUTED),
        };
        let hold = Some(p.settings.effect_hold).filter(|s| *s > 0).map(|s| Duration::from_secs(s as u64));
        self.engine.effects.lock().play(effect, hold, Instant::now());
    }

    /// Ganti adegan otomatis. Hitungannya dimulai lagi setiap adegan berganti, juga bila pengguna yang menggantinya.
    fn rotate(&mut self, p: &mut Project) {
        if self.rotated.0 != p.active || !p.settings.rotation.on {
            self.rotated = (p.active, Instant::now());
        }
        if self.rotated.1.elapsed().as_secs() >= p.settings.rotation.secs.max(3) as u64
            && let Some(id) = p.settings.rotation.next(&p.scenes, p.active)
        {
            p.active = id;
            self.rotated = (id, Instant::now());
        }
    }

    fn act(&mut self, p: &mut Project, a: Action) {
        match a {
            Action::Scene(i) => {
                if let Some(s) = p.scenes.get(i) {
                    p.active = s.id;
                }
            }
            Action::MuteMics => {
                let mics = |a: &&mut AudioInput| matches!(a.device, AudioDevice::Mic(_));
                let any_open = p.audio.iter().any(|a| matches!(a.device, AudioDevice::Mic(_)) && !a.muted);
                p.audio.iter_mut().filter(mics).for_each(|a| a.muted = any_open);
            }
            Action::Record => self.toggle_record(p),
            Action::Replay => self.save_replay(p),
            Action::Effect(t) => self.play(p, t),
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, p: &mut Project) {
        if self.dialog.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let hit = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || hit(Modifiers::COMMAND, Key::Y) {
            self.history.step(p, false);
        } else if hit(Modifiers::COMMAND, Key::Z) {
            self.history.step(p, true);
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
            && let Some(i) = self.selected.and_then(|id| p.item_mut(id).cloned())
        {
            self.copy(ctx, i);
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) {
            self.paste(p);
        }
        if hit(Modifiers::COMMAND, Key::D)
            && let Some(i) = self.selected.and_then(|id| p.item_mut(id).cloned())
        {
            self.insert_copy(p, i);
        }
        if hit(Modifiers::NONE, Key::Delete) {
            self.remove_selected(p);
        }
        if self.props && hit(Modifiers::NONE, Key::Escape) {
            self.props = false;
        }
        let step = if ctx.input(|i| i.modifiers.shift) { 20.0 } else { 2.0 };
        let o = p.orientation.index();
        for (k, dx, dy) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, -1.0), (Key::ArrowDown, 0.0, 1.0)]
        {
            if ctx.input(|i| i.key_pressed(k))
                && let Some(i) = self.selected.and_then(|id| p.item_mut(id)).filter(|i| !i.locked)
                && let Some(pose) = &mut i.pose[o]
            {
                pose.cx += dx * step;
                pose.cy += dy * step;
            }
        }
    }

    fn top_bar(&mut self, ui: &mut Ui, p: &mut Project) {
        ui.horizontal_centered(|ui| {
            icons::logo(ui, 24.0);
            ui.add_space(10.0);
            let busy = self.cast.busy();
            ui.add_enabled_ui(!busy, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let dual = p.settings.dual;
                let why = if busy { " (tidak bisa diganti saat siaran atau rekaman)" } else { "" };
                for (icon, name, o, d) in [
                    (Icon::Portrait, "Potret", Orientation::Portrait, false),
                    (Icon::Landscape, "Lanskap", Orientation::Landscape, false),
                    (Icon::Dual, "Dual: potret dan lanskap bersamaan", p.orientation, true),
                ] {
                    let on = if d { dual } else { !dual && p.orientation == o };
                    if icons::toggle(ui, icon, &format!("{name}{why}"), on).clicked() {
                        p.settings.dual = d;
                        p.orientation = o;
                    }
                }
            });
            ui.separator();
            let (can_undo, can_redo) = (!self.history.past.is_empty(), !self.history.future.is_empty());
            if ui.add_enabled_ui(can_undo, |ui| icons::button(ui, Icon::Undo, "Batalkan (Ctrl+Z)")).inner.clicked() {
                self.history.step(p, true);
            }
            if ui.add_enabled_ui(can_redo, |ui| icons::button(ui, Icon::Redo, "Ulangi (Ctrl+Shift+Z)")).inner.clicked() {
                self.history.step(p, false);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icons::button(ui, Icon::Sliders, "Pengaturan").clicked() {
                    self.refresh_devices();
                    self.dialog = Some(Dialog::Settings(Default::default()));
                }
                // Selama LIVE bilah ini untuk keadaan siaran, dan memperbarui aplikasi harus menunggu.
                if !busy {
                    self.updates.notice(ui);
                }
                ui.separator();
                self.status(ui, p);
            });
        });
    }

    fn status(&mut self, ui: &mut Ui, p: &Project) {
        self.usage.update();
        let render = *self.engine.render_ms.lock();
        let budget = 1000.0 / p.settings.fps as f32;
        let small = |s: String, c| RichText::new(s).size(12.5).color(c);
        ui.label(small(format!("Memori {} MB", self.usage.memory_mb), theme::MUTED)).on_hover_text(format!(
            "Zionly {} MB. FFmpeg dan peramban yang sedang dipakainya, termasuk jendela TikTok, {} MB",
            self.usage.own_mb,
            self.usage.memory_mb.saturating_sub(self.usage.own_mb)
        ));
        ui.label(small(format!("CPU {:.0}%", self.usage.cpu), if self.usage.cpu > 80.0 { theme::LIVE } else { theme::MUTED }));
        if render > budget {
            ui.label(small(format!("Gambar {render:.0} ms"), theme::LIVE))
                .on_hover_text("Penggabungan gambar lebih lambat dari frame rate. Turunkan resolusi atau kurangi sumber.");
        }
        let stats = self.cast.stats();
        for (i, s) in stats.iter().enumerate().filter(|_| self.cast.on_air()) {
            let side = [p.orientation, p.orientation.other()][i.min(1)].name();
            let (text, c) = match &s.state {
                State::Connecting => ("Menyambung".to_owned(), theme::ACCENT),
                State::Running => (format!("{:.0} kbps · {} frame hilang", s.kbps, s.dropped), theme::OK),
                State::Reconnecting { attempt, .. } => (format!("Menyambung ulang, percobaan {attempt}"), theme::ACCENT),
                State::Finishing => ("Mengakhiri".into(), theme::MUTED),
                State::Ended => ("Selesai".into(), theme::MUTED),
                State::Failed(_) => ("Terputus".into(), theme::LIVE),
            };
            let r = ui.label(small(if stats.len() > 1 { format!("{side}: {text}") } else { text }, c));
            if let State::Reconnecting { reason, .. } | State::Failed(reason) = &s.state {
                r.on_hover_text(reason);
            }
        }
        if let Some(t) = self.cast.stats().first().and_then(|s| s.since).filter(|_| self.cast.on_air()) {
            ui.label(RichText::new(clock(t)).font(theme::bold(14.0)));
            badge(ui, "LIVE", theme::LIVE);
        }
        if let Some(t) = self.cast.recording_since() {
            ui.label(RichText::new(clock(t)).font(theme::bold(14.0)));
            badge(ui, "REC", theme::ACCENT);
        }
    }

    fn deck(&mut self, ui: &mut Ui, p: &mut Project) {
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            let w = ui.available_width();
            ui.add_space(4.0);
            if self.cast.on_air() {
                let ending = self.cast.stats().iter().all(|s| s.state == State::Finishing);
                let r =
                    ui.add_enabled_ui(!ending, |ui| icons::wide(ui, Icon::Stop, "Akhiri LIVE", Some((theme::LIVE, theme::BASE)), w)).inner;
                if r.clicked() {
                    self.dialog = Some(Dialog::ConfirmEnd);
                }
            } else if icons::wide(ui, Icon::Live, "Mulai LIVE", Some((theme::LIVE, theme::BASE)), w).clicked() {
                self.dialog = Some(Dialog::GoLive);
            }
            let rec = self.cast.recording();
            let (icon, text) = if rec { (Icon::Stop, "Hentikan rekaman") } else { (Icon::Record, "Rekam") };
            if icons::wide(ui, icon, text, None, w).clicked() {
                self.toggle_record(p);
            }
            let sounds = |app: &mut Self| app.dialog = Some(Dialog::Sounds);
            if p.settings.replay_secs == 0 {
                if icons::wide(ui, Icon::Wave, "Efek suara", None, w).clicked() {
                    sounds(self);
                }
                return;
            }
            let half = (w - ui.spacing().item_spacing.x) / 2.0;
            ui.horizontal(|ui| {
                let tip = format!("Simpan {} detik terakhir (Ctrl+Alt+P)", p.settings.replay_secs);
                if icons::wide(ui, Icon::Replay, "Ulang", None, half).on_hover_text(tip).clicked() {
                    self.save_replay(p);
                }
                if icons::wide(ui, Icon::Wave, "Efek", None, half).on_hover_text("Efek suara").clicked() {
                    sounds(self);
                }
            });
        });
    }

    fn banner(&mut self, ui: &mut Ui) {
        if *self.ffmpeg.lock() == Some(None) {
            egui::Frame::new().fill(theme::RAISED).corner_radius(8).inner_margin(10).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    icons::label(ui, Icon::Warning, 18.0, theme::ACCENT);
                    ui.label("FFmpeg belum ditemukan, jadi kamera, layar, rekaman, dan siaran belum bisa dipakai.");
                    ui.label(RichText::new(platform::FFMPEG_HELP).color(theme::MUTED));
                    if ui.button("Periksa lagi").clicked() {
                        let (f, custom) = (self.ffmpeg.clone(), self.engine.project.lock().settings.ffmpeg.clone());
                        *f.lock() = None;
                        std::thread::spawn(move || {
                            *f.lock() = Some(ffmpeg::locate(&custom));
                            if ffmpeg::available() {
                                ffmpeg::detect_encoders();
                            }
                        });
                    }
                });
            });
        }
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        self.toasts.retain(|t| t.2.elapsed() < Duration::from_secs(8));
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("pesan")).anchor(egui::Align2::CENTER_TOP, [0.0, 58.0]).order(egui::Order::Foreground).show(
            ctx,
            |ui| {
                let mut close = None;
                for (i, (t, c, _)) in self.toasts.iter().enumerate() {
                    egui::Frame::new().fill(theme::RAISED).stroke((1.0, *c)).corner_radius(8).inner_margin(10).show(ui, |ui| {
                        ui.set_max_width(560.0);
                        ui.horizontal(|ui| {
                            if icons::button(ui, Icon::Close, "Tutup pesan").clicked() {
                                close = Some(i);
                            }
                            ui.add(egui::Label::new(t).wrap());
                        });
                    });
                }
                close.map(|i| self.toasts.remove(i));
            },
        );
    }

    /// Menjalankan perubahan proyek dari satu jendela, lalu menyerahkannya ke mesin.
    pub fn edit(&mut self, change: impl FnOnce(&mut Self, &mut Project)) {
        let before = self.engine.project.lock().clone();
        let mut p = before.clone();
        change(self, &mut p);
        // Tulis hanya bila antarmuka mengubah sesuatu, supaya penyesuaian dari mesin tidak tertimpa.
        if p != before {
            let mut live = self.engine.project.lock();
            let synced = std::mem::replace(&mut *live, p);
            // Ukuran yang baru diketahui mesin selama frame ini dibawa ikut.
            for old in synced.scenes.iter().flat_map(|s| &s.items) {
                if let Some(i) = live.scenes.iter_mut().flat_map(|s| &mut s.items).find(|i| i.id == old.id && i.seen.is_none()) {
                    i.seen = old.seen;
                    for (a, b) in i.pose.iter_mut().zip(old.pose) {
                        *a = a.or(b);
                    }
                }
            }
        }
    }

    fn autosave(&mut self) {
        let p = self.engine.project.lock().clone();
        self.engine.feed.lock().hide(&p.settings.chat.blocked, &p.settings.chat.hidden);
        if p != self.saved {
            let since = *self.dirty_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(2) {
                self.save(p);
            }
        }
    }

    fn save(&mut self, p: Project) {
        if let Err(e) = p.save(&self.path) {
            self.toast(format!("Proyek gagal disimpan: {e:#}"), theme::LIVE);
        }
        self.saved = p;
        self.dirty_since = None;
    }

    fn poll_outputs(&mut self) {
        let totals = self.engine.feed.lock().totals;
        if let Some(s) = self.cast.poll(totals) {
            self.dialog = Some(Dialog::Summary(s));
        }
        let p = self.engine.project.lock().clone();
        if ffmpeg::available()
            && let Some(e) = self.cast.sync_replay(&self.engine, &p)
        {
            self.toast(format!("Putar ulang berhenti: {e}"), theme::LIVE);
        }
        if let Some(e) = self.cast.sync_camera(&self.engine, &p) {
            self.toast(format!("Kamera virtual berhenti: {e}"), theme::LIVE);
        }
        self.catch_moments(&p);
        while let Ok(r) = self.replays.1.try_recv() {
            match r {
                Ok(f) => self.toast(format!("Putar ulang tersimpan di {}", f.display()), theme::OK),
                Err(e) => self.toast(format!("Putar ulang gagal disimpan: {e}"), theme::LIVE),
            }
        }
        for r in self.cast.finished_recordings() {
            match r {
                Ok(f) => self.toast(format!("Rekaman tersimpan di {}", f.display()), theme::OK),
                Err(e) => self.toast(format!("Rekaman gagal: {e}"), theme::LIVE),
            }
        }
    }
}

pub fn clock(since: Instant) -> String {
    zionly_media::sources::format_time(since.elapsed().as_secs())
}

fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), theme::bold(12.0), theme::BASE);
    let (r, _) = ui.allocate_exact_size(galley.size() + egui::vec2(14.0, 6.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 5.0, color);
    ui.painter().galley(r.min + egui::vec2(7.0, 3.0), galley, theme::BASE);
}

/// TikTok perlu beberapa detik sebelum halaman LIVE-nya tersedia.
fn settled(s: &zionly_media::output::Stats) -> bool {
    s.state == State::Running && s.since.is_some_and(|t| t.elapsed() > Duration::from_secs(12))
}

/// Aplikasi yang dipakai bersama oleh jendela utama dan jendela chat mengambang.
///
/// Wayland tidak meminta gambar baru untuk jendela yang tidak terlihat, misalnya saat tertutup game. Karena itu
/// jendela mengambang menggambar dirinya sendiri, dan pekerjaan berkala ada di `logic` yang tetap berjalan.
pub struct Shell {
    app: Arc<parking_lot::Mutex<App>>,
    /// Disimpan di sini karena Windows mengikatnya ke thread jendela utama.
    hotkeys: Option<Hotkeys>,
    hotkeys_on: bool,
}

impl Shell {
    pub fn new(app: App) -> Self {
        let hotkeys_on = app.engine.project.lock().settings.hotkeys;
        let hotkeys = hotkeys_on.then(Hotkeys::register).and_then(|r| r.map_err(|e| log::warn!("pintasan global: {e}")).ok());
        Self { app: Arc::new(parking_lot::Mutex::new(app)), hotkeys, hotkeys_on }
    }

    /// Tombol yang baru ditekan, sesudah pintasan dipasang atau dilepas menurut pengaturan.
    fn pressed(&mut self, app: &mut App) -> Vec<Action> {
        let on = app.engine.project.lock().settings.hotkeys;
        if on != self.hotkeys_on {
            self.hotkeys_on = on;
            let failed = |e| app.toast(format!("Pintasan tidak bisa dipasang: {e}"), theme::LIVE);
            self.hotkeys = on.then(Hotkeys::register).and_then(|r| r.map_err(failed).ok());
        }
        self.hotkeys.as_ref().map(Hotkeys::poll).unwrap_or_default()
    }
}

#[cfg(windows)]
fn clear_behind_windows(cc: &eframe::CreationContext) {
    use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
    if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
        zionly_media::platform::clear_behind_windows(h.hwnd.get());
    }
}

impl eframe::App for Shell {
    /// Berlaku untuk semua jendela. Jendela utama tertutup penuh oleh panelnya, sedangkan jendela mengambang harus
    /// tetap tembus pandang.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let shared = self.app.clone();
        let mut app = shared.lock();
        let pressed = self.pressed(&mut app);
        app.logic(ctx, pressed);
    }

    fn ui(&mut self, root: &mut Ui, _: &mut eframe::Frame) {
        theme::close_menus_when_left(root.ctx());
        self.app.lock().ui(root);
        live_panel::floating(&self.app, root.ctx());
    }

    fn on_exit(&mut self) {
        self.app.lock().on_exit();
    }
}

impl App {
    /// Pekerjaan berkala. Tidak boleh menggambar, dan masukan dari `ctx` belum tentu baru.
    fn logic(&mut self, ctx: &egui::Context, pressed: Vec<Action>) {
        if ctx.input(|i| i.viewport().close_requested()) && self.cast.busy() && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::ConfirmQuit);
        }
        self.poll_outputs();
        self.edit(|app, p| {
            if app.chat_after_live && app.cast.stats().first().is_some_and(settled) {
                app.chat_after_live = false;
                live_panel::connect(app, p);
            }
            for a in pressed {
                app.act(p, a);
            }
            app.rotate(p);
            let connected = app.engine.feed.lock().status == FeedStatus::Connected;
            moderation::tick(app, p, connected);
        });
        self.autosave();
        // Pratinjau mengikuti laju kanvas; saat jendela tidak terlihat, cukup sesekali.
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true));
        let connected = self.engine.feed.lock().status == FeedStatus::Connected;
        let ms = match (hidden, self.preview.moving() || connected) {
            (true, _) => 500,
            (false, true) => 33,
            (false, false) => 66,
        };
        ctx.request_repaint_after(Duration::from_millis(ms));
    }

    fn ui(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        self.edit(|app, p| app.windows(root, p));
        self.show_toasts(&ctx);
        if !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() {
            let p = self.engine.project.lock().clone();
            self.history.record(&p);
        }
    }

    /// Isi jendela utama beserta panel dan dialognya.
    fn windows(&mut self, root: &mut Ui, p: &mut Project) {
        let ctx = root.ctx().clone();
        if self.selected.is_some_and(|id| !p.scene().items.iter().any(|i| i.id == id)) {
            self.selected = None;
        }
        self.shortcuts(&ctx, p);

        let pad = |x, y| egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(x, y));
        Panel::top("atas").exact_size(50.0).frame(pad(14, 4)).show(root, |ui| self.top_bar(ui, p));
        Panel::left("kiri").exact_size(268.0).frame(pad(12, 12)).show(root, |ui| sidebar::show(self, ui, p));
        Panel::right("kanan").default_size(330.0).size_range(320.0..=460.0).frame(pad(12, 12)).show(root, |ui| {
            // Tanpa ini lebar panel mengikuti isinya, lalu melompat saat isi chat berubah.
            ui.set_min_width(ui.available_width());
            live_panel::show(self, ui, p);
        });
        Panel::bottom("bawah").exact_size(172.0).frame(pad(12, 10)).show(root, |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 200.0).max(80.0);
                let h = ui.available_height();
                ui.allocate_ui_with_layout([w, h].into(), Layout::left_to_right(Align::Min), |ui| mixer::show(self, ui, p));
                self.deck(ui, p);
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BASE).inner_margin(12)).show(root, |ui| {
            self.banner(ui);
            preview::show(self, ui, p);
        });
        if self.props {
            props::window(self, &ctx, p);
        }
        if self.people.open {
            moderation::window(self, &ctx, p);
        }
        dialogs::show(self, &ctx, p);
        if matches!(self.dialog, Some(Dialog::Quit)) {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn on_exit(&mut self) {
        self.cast.camera_on = false;
        self.cast.finish(Duration::from_secs(20));
        self.feed = None;
        self.login = None;
        let p = self.engine.project.lock().clone();
        self.save(p);
        self.engine.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo() {
        let (mut h, mut p) = (History::default(), Project::default());
        h.record(&p);
        p.scenes[0].name = "Satu".into();
        h.record(&p);
        p.active = 2;
        h.record(&p);
        assert_eq!(h.past.len(), 1, "pindah adegan bukan suntingan");
        assert!(h.step(&mut p, true));
        assert_eq!(p.scenes[0].name, "Utama");
        assert!(!h.step(&mut p, true));
        assert!(h.step(&mut p, false));
        assert_eq!(p.scenes[0].name, "Satu");
    }
}
