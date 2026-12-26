//! Tindakan terhadap seorang penonton: membisukan, memblokir, dan moderator di TikTok, atau menyembunyikannya di Zionly saja.
//!
//! Satu klik pengguna menjalankan satu tindakan. Yang tercatat berhasil hanya yang dipastikan halaman TikTok.
use crate::app::App;
use crate::icons::{self, Icon};
use crate::theme;
use eframe::egui::{self, Color32, RichText, ScrollArea, TextEdit, Ui};
use std::cell::Cell;
use std::time::{Duration, Instant};
use zionly_domain::live::{Person, Record, Standing};
use zionly_domain::model::{Project, data_dir, now_ms};
use zionly_tiktok::credentials::{Page, Progress, Session};
use zionly_tiktok::moderation::{Ask, Job, Status, lasting};

/// Pilihan yang diambil pengguna dari menu sebuah baris chat.
pub enum Wish {
    Hide(Person),
    TikTok {
        standing: Standing,
        undo: bool,
        who: Person,
    },
    /// Jawaban untuk permintaan yang sudah terbuka di menu itu.
    Next(Press),
}

/// Langkah berikutnya untuk permintaan yang sedang terbuka.
pub enum Press {
    Send(Ask),
    SignIn,
    ByHand,
    Stop,
}

/// Permintaan ke TikTok yang belum selesai.
pub struct Errand {
    ask: Ask,
    /// Menunggu pengguna memastikan.
    confirm: bool,
    /// Jendela TikTok dibuka hanya untuk login.
    login: bool,
    /// Tetap berjalan walau menunya ditutup sebelum pengguna memutuskan.
    stays: bool,
    /// Sudah diberitahukan bahwa pengguna perlu melihatnya.
    told: bool,
    /// Berapa frame berlalu sejak permintaan ini terakhir tampil di menu komentarnya.
    unseen: Cell<u8>,
}

impl Errand {
    fn new(ask: Ask) -> Self {
        Self { ask, confirm: false, login: false, stays: false, told: false, unseen: Cell::new(0) }
    }

    /// Belum ada yang diputuskan pengguna, jadi boleh dilupakan begitu menunya ditutup.
    fn undecided(&self) -> bool {
        self.confirm || matches!(&self.ask, Ask::Act(j) if j.standing == Standing::Muted && !j.undo && j.length.is_none())
    }

    fn in_menu(&self) -> bool {
        self.unseen.get() < 2
    }

    fn busy(&self, status: &Status) -> bool {
        !self.undecided() && matches!(status, Status::Idle | Status::Opening | Status::Working | Status::WaitingForComment)
    }

    fn title(&self) -> String {
        match &self.ask {
            Ask::Act(j) => format!("{} {}", verb(j.standing, j.undo), name(&j.who)),
            Ask::Read(_) => "Memuat daftar dari TikTok".into(),
        }
    }
}

/// Keadaan yang dibutuhkan menu komentar.
pub struct Now<'a> {
    records: &'a [Record],
    errand: Option<&'a Errand>,
    status: Status,
    lengths: &'a [String],
}

impl<'a> Now<'a> {
    pub fn of(app: &'a App, records: &'a [Record]) -> Self {
        Self { records, errand: app.errand.as_ref(), status: status(app), lengths: &app.people.lengths }
    }
}

fn status(app: &App) -> Status {
    app.login.as_ref().map_or(Status::Idle, |l| l.moderation())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    TikTok(Standing),
    Hidden,
}

/// Jendela Kelola penonton.
pub struct People {
    pub open: bool,
    pub tab: Tab,
    search: String,
    /// Kapan tiap daftar terakhir dibaca dari TikTok.
    read: Vec<(Standing, Instant)>,
    /// Pilihan lama bisu yang terakhir dibaca dari TikTok, supaya berikutnya langsung tampil.
    lengths: Vec<String>,
    notice: Option<(String, Color32, Instant)>,
}

impl People {
    /// Kabar terbaru untuk jendela mengambang, yang tidak memuat pesan jendela utama.
    pub fn notice(&self) -> Option<(&str, Color32)> {
        self.notice.as_ref().filter(|n| n.2.elapsed() < Duration::from_secs(6)).map(|n| (n.0.as_str(), n.1))
    }
}

impl Default for People {
    fn default() -> Self {
        Self { open: false, tab: Tab::TikTok(Standing::Muted), search: String::new(), read: vec![], lengths: vec![], notice: None }
    }
}

const RISK: &str = "Cara ini tidak resmi. TikTok bisa menganggapnya otomasi dan membatasi akun.";

fn verb(s: Standing, undo: bool) -> &'static str {
    match (s, undo) {
        (Standing::Muted, false) => "Bisukan",
        (Standing::Muted, true) => "Batalkan bisu",
        (Standing::Blocked, false) => "Blokir",
        (Standing::Blocked, true) => "Buka blokir",
        (Standing::Moderator, false) => "Jadikan moderator",
        (Standing::Moderator, true) => "Hapus dari moderator",
    }
}

fn outcome(s: Standing, undo: bool) -> &'static str {
    match (s, undo) {
        (Standing::Muted, false) => "sudah dibisukan",
        (Standing::Muted, true) => "bisa berkomentar lagi",
        (Standing::Blocked, false) => "sudah diblokir",
        (Standing::Blocked, true) => "tidak diblokir lagi",
        (Standing::Moderator, false) => "sekarang moderator",
        (Standing::Moderator, true) => "bukan moderator lagi",
    }
}

fn name(who: &Person) -> String {
    if who.handle.is_empty() { who.name.clone() } else { format!("@{}", who.handle) }
}

/// Keterangan kecil di bawah tombol.
fn small(ui: &mut Ui, text: &str) {
    // Tata letak menu meratakan tulisan ke kedua sisi, jadi arahnya ditetapkan di sini.
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(theme::MUTED)).wrap());
    });
}

/// Jendela mengambang bisa lebih sempit daripada menunya.
fn menu_width(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().width() - 28.0).clamp(120.0, 230.0)
}

/// Isi menu sebuah baris. Yang berlaku di TikTok dipisah dari yang hanya mengubah tampilan Zionly.
/// Pilihan lanjutannya terbuka di bawah tombolnya, supaya chat tidak tergeser.
pub fn menu(ui: &mut Ui, who: &Person, line: &str, now: &Now) -> Option<Wish> {
    ui.set_max_width(menu_width(ui));
    let room = (ui.ctx().content_rect().height() - 28.0).max(80.0);
    ScrollArea::vertical().max_height(room).min_scrolled_height(room).show(ui, |ui| items(ui, who, line, now)).inner
}

fn items(ui: &mut Ui, who: &Person, line: &str, now: &Now) -> Option<Wish> {
    let mut wish = None;
    ui.add(egui::Label::new(RichText::new(&who.name).font(theme::bold(14.0))).truncate());
    if !who.handle.is_empty() {
        small(ui, &format!("@{}", who.handle));
    }
    ui.separator();
    ui.label(RichText::new("Di TikTok").font(theme::bold(12.5)));
    let busy = now.errand.filter(|e| e.busy(&now.status));
    ui.add_enabled_ui(!who.handle.is_empty() && busy.is_none(), |ui| {
        for standing in [Standing::Muted, Standing::Blocked, Standing::Moderator] {
            let undo = now.records.iter().any(|r| r.standing == standing && r.who.is(who));
            let open = now
                .errand
                .filter(|e| e.undecided() && matches!(&e.ask, Ask::Act(j) if j.standing == standing && j.undo == undo && j.who.is(who)));
            let button = ui.button(verb(standing, undo));
            if !undo {
                let at = egui::pos2(button.rect.right() - 12.0, button.rect.center().y);
                let icon = if open.is_some() { Icon::Up } else { Icon::Down };
                icons::paint(ui, icon, egui::Rect::from_center_size(at, egui::Vec2::splat(14.0)), theme::MUTED);
            }
            if button.clicked() {
                wish = Some(match open {
                    Some(_) => Wish::Next(Press::Stop),
                    None => Wish::TikTok { standing, undo, who: who.clone() },
                });
                if undo {
                    ui.close();
                }
            }
            let Some(e) = open else { continue };
            e.unseen.set(0);
            let press = egui::Frame::new().fill(theme::RAISED).corner_radius(8.0).inner_margin(8.0).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                body(ui, e, now)
            });
            if let Some(press) = press.inner {
                // Setelah lamanya dipilih atau tindakannya dipastikan, tidak ada lagi yang perlu dijawab di sini.
                let decided = matches!(&press, Press::Send(a) if e.confirm || *a != e.ask);
                if decided || matches!(press, Press::ByHand) {
                    ui.close();
                }
                wish = Some(Wish::Next(press));
            }
        }
    });
    if who.handle.is_empty() {
        small(ui, "Nama akunnya tidak diketahui.");
    } else if let Some(e) = busy {
        small(ui, &format!("Menunggu permintaan sebelumnya: {}. Klik lingkaran di atas chat untuk membatalkannya.", e.title()));
    }
    ui.separator();
    ui.label(RichText::new("Hanya di Zionly").font(theme::bold(12.5)));
    if ui.button("Sembunyikan").clicked() {
        wish = Some(Wish::Hide(who.clone()));
        ui.close();
    }
    small(ui, "Hilang dari panel dan overlay Zionly. Di TikTok komentarnya tetap terlihat.");
    ui.separator();
    if ui.button("Salin").clicked() {
        ui.ctx().copy_text(line.to_owned());
        ui.close();
    }
    wish
}

pub fn act(app: &mut App, p: &mut Project, wish: Wish) {
    match wish {
        Wish::Next(press) => next(app, &p.settings.chat.user, press),
        Wish::Hide(who) => {
            app.toast(format!("{} disembunyikan di Zionly. Batalkan lewat Kelola penonton.", who.name), theme::OK);
            let hidden = &mut p.settings.chat.hidden;
            if !hidden.iter().any(|h| h.is(&who)) {
                hidden.push(who);
            }
        }
        Wish::TikTok { standing, undo, who } => {
            let status = status(app);
            if let Some(e) = app.errand.as_ref().filter(|e| e.busy(&status)) {
                let text = format!("Tunggu atau batalkan dulu permintaan sebelumnya: {}", e.title());
                return app.toast(text, theme::ACCENT);
            }
            // Pilihan lama bisu yang sudah pernah dibaca langsung tampil tanpa membuka TikTok lagi. Pembatalan tidak perlu dipastikan.
            let confirm = !undo && (standing != Standing::Muted || !app.people.lengths.is_empty());
            let ask = Ask::Act(Job { standing, undo, who, length: None });
            if confirm {
                stop(app);
                app.errand = Some(Errand { confirm, ..Errand::new(ask) });
            } else {
                send(app, &p.settings.chat.user, ask);
            }
        }
    }
}

fn profile() -> std::path::PathBuf {
    data_dir().join("profil-tiktok")
}

fn send(app: &mut App, user: &str, ask: Ask) {
    let Some(live) = Page::live(user) else {
        app.errand = None;
        return app.toast("Isi nama pengguna TikTok Anda dulu di panel LIVE", theme::LIVE);
    };
    let session = match app.login.take() {
        Some(l) if l.is_open() => l,
        old => Session::open_hidden(profile(), old),
    };
    session.moderate(ask.clone(), live);
    app.login = Some(session);
    app.errand = Some(Errand::new(ask));
}

/// Membatalkan yang belum dijalankan.
fn stop(app: &mut App) {
    if let Some(l) = &app.login {
        l.cancel_moderation();
    }
    app.errand = None;
}

/// Jendela login. Permintaannya dibawa serta, lalu berjalan sendiri begitu login selesai.
fn sign_in(app: &mut App, user: &str, ask: Ask) {
    let Some(live) = Page::live(user) else { return };
    let session = Session::open_page(profile(), Page::login(), app.login.take());
    session.moderate(ask.clone(), live);
    app.login = Some(session);
    app.errand = Some(Errand { login: true, ..Errand::new(ask) });
}

/// Halaman TikTok tempat pengguna bisa menyelesaikannya sendiri.
fn by_hand(app: &mut App, user: &str, ask: &Ask) {
    let page = match ask {
        Ask::Act(j) if j.standing == Standing::Blocked => Page::profile(&j.who.handle),
        _ => Page::live(user),
    };
    let Some(page) = page else { return };
    match app.login.as_ref().filter(|l| l.is_open() && !l.is_hidden()) {
        Some(l) => l.visit(page),
        None => app.login = Some(Session::open_page(profile(), page, app.login.take())),
    }
    app.errand = None;
}

/// Mencatat hasil dari TikTok. Dipanggil sekali tiap frame.
pub fn tick(app: &mut App, p: &mut Project, connected: bool) {
    let records = &mut p.settings.chat.records;
    let now = now_ms();
    records.retain(|r| r.until_ms.is_none_or(|t| t > now));
    follow(app);
    let Some(l) = &app.login else { return };
    l.keep_ready(connected);
    if let Some((standing, people)) = l.take_list() {
        merge(records, standing, people);
        app.people.read.retain(|r| r.0 != standing);
        app.people.read.push((standing, Instant::now()));
    }
    if l.moderation() != Status::Done {
        return;
    }
    let Some(e) = app.errand.take_if(|e| !e.confirm) else { return };
    l.cancel_moderation();
    if e.login && l.progress() == Progress::Visiting {
        app.login = Some(Session::open_hidden(profile(), app.login.take()));
    }
    let Ask::Act(j) = e.ask else { return };
    records.retain(|r| r.standing != j.standing || !r.who.is(&j.who));
    if !j.undo {
        let until_ms = j.length.as_deref().and_then(lasting).map(|d| now + d.as_millis() as u64);
        records.push(Record { who: j.who.clone(), standing: j.standing, until_ms });
    }
    let text = format!("{} {}", name(&j.who), outcome(j.standing, j.undo));
    app.toast(format!("{text} di TikTok"), theme::OK);
    app.people.notice = Some((text, theme::OK, Instant::now()));
}

/// Melupakan pilihan yang menunya ditutup, dan mengabarkan sekali bila permintaan yang tidak sedang terlihat butuh perhatian.
fn follow(app: &mut App) {
    let status = status(app);
    if let Status::Choose(lengths) = &status
        && app.people.lengths != *lengths
    {
        app.people.lengths.clone_from(lengths);
    }
    let Some(e) = &mut app.errand else { return };
    let unseen = e.unseen.get().saturating_add(1);
    e.unseen.set(unseen);
    // Login dan menunggu komentar bisa lama, jadi keduanya tetap berjalan walau menunya ditutup.
    e.stays |= e.login || status == Status::WaitingForComment;
    if e.undecided() && !e.stays {
        if unseen > 3 {
            stop(app);
        }
        return;
    }
    if e.told || e.in_menu() || app.people.open {
        return;
    }
    let title = e.title();
    let (text, brief, color) = match &status {
        Status::Failed(why) => (format!("{title} gagal. {why}"), format!("Gagal: {title}"), theme::LIVE),
        Status::Unsure => {
            (format!("{title}: hasilnya tidak terlihat. Periksa di TikTok."), format!("Periksa di TikTok: {title}"), theme::ACCENT)
        }
        Status::NeedsLogin if !e.login => (format!("{title}: login ke TikTok dulu"), "Login ke TikTok dulu".into(), theme::ACCENT),
        Status::Choose(_) => (format!("{title}: pilih lamanya"), format!("Pilih lamanya: {title}"), theme::ACCENT),
        _ => return,
    };
    e.told = true;
    app.toast(text, color);
    app.people.notice = Some((brief, color, Instant::now()));
}

/// Daftar dari TikTok menggantikan catatan Zionly, kecuali sisa waktunya yang tidak ikut terbaca.
fn merge(records: &mut Vec<Record>, standing: Standing, people: Vec<Person>) {
    let (old, mut kept): (Vec<_>, Vec<_>) = std::mem::take(records).into_iter().partition(|r| r.standing == standing);
    kept.extend(people.into_iter().map(|who| {
        let until_ms = old.iter().find(|r| r.who.is(&who)).and_then(|r| r.until_ms);
        Record { who, standing, until_ms }
    }));
    *records = kept;
}

/// Isi permintaan yang sedang berjalan: pilihan, keadaannya, atau sebab gagalnya.
fn body(ui: &mut Ui, e: &Errand, now: &Now) -> Option<Press> {
    let mut press = None;
    ui.spacing_mut().button_padding = egui::vec2(9.0, 5.0);
    let say = |ui: &mut Ui, text: &str, color| {
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add(egui::Label::new(RichText::new(text).size(12.5).color(color)).wrap());
        });
    };
    let mut buttons = |ui: &mut Ui, list: Vec<(&str, Press)>| {
        ui.horizontal_wrapped(|ui| {
            for (text, then) in list {
                if ui.add(egui::Button::new(text).fill(theme::HOVER)).clicked() {
                    press = Some(then);
                }
            }
        });
    };
    let hand = "Buka di TikTok";
    match (&e.ask, &now.status) {
        (Ask::Act(j), _) if e.confirm && j.standing == Standing::Muted => press = lengths(ui, j, now.lengths),
        (Ask::Act(j), _) if e.confirm => {
            let text = match j.standing {
                Standing::Blocked => "Orang ini tidak bisa lagi menonton LIVE atau berinteraksi dengan akun Anda, sampai blokirnya dibuka.",
                _ => "Moderator bisa membisukan dan memblokir penonton di LIVE Anda.",
            };
            say(ui, text, theme::TEXT);
            buttons(ui, vec![(verb(j.standing, false), Press::Send(e.ask.clone())), ("Batal", Press::Stop)]);
        }
        (_, Status::NeedsLogin) if e.login => {
            say(ui, "Selesaikan login di jendela TikTok. Sesudah itu permintaan ini berjalan sendiri.", theme::TEXT);
            buttons(ui, vec![("Batal", Press::Stop)]);
        }
        (_, Status::NeedsLogin) => {
            say(ui, "Login sekali di jendela TikTok, dengan akun yang sedang LIVE. Berikutnya semua berjalan tanpa jendela.", theme::TEXT);
            small(ui, RISK);
            buttons(ui, vec![("Login ke TikTok", Press::SignIn), ("Batal", Press::Stop)]);
        }
        (Ask::Act(j), Status::Choose(list)) => press = lengths(ui, j, list),
        (_, Status::Failed(why)) => {
            say(ui, why, theme::LIVE);
            buttons(ui, vec![("Coba lagi", Press::Send(e.ask.clone())), (hand, Press::ByHand), ("Tutup", Press::Stop)]);
        }
        (_, Status::Unsure) => {
            say(ui, "Tombolnya sudah ditekan, tetapi TikTok tidak memperlihatkan hasilnya. Periksa langsung di TikTok.", theme::ACCENT);
            buttons(ui, vec![(hand, Press::ByHand), ("Tutup", Press::Stop)]);
        }
        (_, status) => {
            let text = match status {
                Status::WaitingForComment => "Komentarnya tidak ada lagi di halaman TikTok. Zionly menunggu orang ini berkomentar lagi.",
                _ if e.undecided() => "Membaca pilihan waktu dari TikTok",
                Status::Working => "Menjalankan di TikTok",
                _ => "Membuka TikTok di belakang layar",
            };
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(theme::ACCENT));
                say(ui, text, theme::SOFT);
            });
            buttons(ui, vec![("Batal", Press::Stop)]);
        }
    }
    press
}

/// Pilihan lama bisu, persis seperti tulisan di TikTok.
fn lengths(ui: &mut Ui, j: &Job, list: &[String]) -> Option<Press> {
    let mut press = None;
    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for l in list {
            if ui.add(egui::Button::selectable(false, l)).clicked() {
                press = Some(Press::Send(Ask::Act(Job { length: Some(l.clone()), ..j.clone() })));
            }
        }
    });
    press
}

fn next(app: &mut App, user: &str, press: Press) {
    let Some(ask) = app.errand.as_ref().map(|e| e.ask.clone()) else { return };
    match press {
        Press::Send(a) => send(app, user, a),
        Press::SignIn => sign_in(app, user, ask),
        Press::ByHand => by_hand(app, user, &ask),
        Press::Stop => stop(app),
    }
}

/// Permintaan yang sedang berjalan, di dalam jendela Kelola penonton.
fn card(app: &mut App, ui: &mut Ui, user: &str) {
    let Some(e) = app.errand.as_ref().filter(|e| !e.in_menu()) else { return };
    let now = Now::of(app, &[]);
    let press = egui::Frame::new().fill(theme::RAISED).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(e.title()).font(theme::bold(13.5))).truncate());
        body(ui, e, &now)
    });
    ui.add_space(4.0);
    if let Some(press) = press.inner {
        next(app, user, press);
    }
}

/// Tanda kecil untuk permintaan yang masih berjalan setelah menunya ditutup. Diklik untuk melihat keadaannya atau membatalkan.
pub fn badge(app: &mut App, ui: &mut Ui, user: &str) {
    let Some(e) = app.errand.as_ref().filter(|e| !e.in_menu()) else { return };
    let now = Now::of(app, &[]);
    let color = match &now.status {
        Status::Failed(_) => Some(theme::LIVE),
        Status::Unsure | Status::Choose(_) => Some(theme::ACCENT),
        Status::NeedsLogin if !e.login => Some(theme::ACCENT),
        _ => None,
    };
    let title = e.title();
    let resp = match color {
        Some(color) => icons::tinted(ui, Icon::Warning, &title, color, false),
        None => {
            let resp = icons::tinted(ui, Icon::Clock, &title, Color32::TRANSPARENT, false);
            egui::Spinner::new().color(theme::ACCENT).paint_at(ui, resp.rect.shrink(6.0));
            resp
        }
    };
    let press = egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(menu_width(ui));
        ui.add(egui::Label::new(RichText::new(&title).font(theme::bold(13.5))).truncate());
        let press = body(ui, e, &now);
        if press.is_some() {
            ui.close();
        }
        press
    });
    if let Some(press) = press.and_then(|r| r.inner) {
        next(app, user, press);
    }
}

fn left(until_ms: u64) -> String {
    let secs = until_ms.saturating_sub(now_ms()) / 1000;
    match secs {
        0..60 => format!("sisa {secs} detik"),
        60..3600 => format!("sisa {} menit", secs.div_ceil(60)),
        _ => format!("sisa {} jam", secs.div_ceil(3600)),
    }
}

/// Kelola penonton: siapa saja yang dibisukan, diblokir, moderator, atau disembunyikan, dan tombol untuk membatalkannya.
pub fn window(app: &mut App, ctx: &egui::Context, p: &mut Project) {
    let mut open = true;
    egui::Window::new(RichText::new("Kelola penonton").font(theme::bold(14.0)))
        .id(egui::Id::unique("kelola-penonton"))
        .frame(egui::Frame::window(&ctx.global_style()).inner_margin(14))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_pos(ctx.content_rect().center() - egui::vec2(180.0, 230.0))
        .show(ctx, |ui| {
            ui.set_width(360.0);
            people(app, ui, p);
        });
    app.people.open &= open;
}

fn people(app: &mut App, ui: &mut Ui, p: &mut Project) {
    ui.horizontal(|ui| {
        for (tab, text) in [
            (Tab::TikTok(Standing::Muted), "Dibisukan"),
            (Tab::TikTok(Standing::Blocked), "Diblokir"),
            (Tab::TikTok(Standing::Moderator), "Moderator"),
            (Tab::Hidden, "Disembunyikan"),
        ] {
            ui.selectable_value(&mut app.people.tab, tab, text);
        }
    });
    ui.add(TextEdit::singleline(&mut app.people.search).hint_text("Cari nama").desired_width(f32::INFINITY));
    ui.add_space(4.0);
    card(app, ui, &p.settings.chat.user);

    let tab = app.people.tab;
    let c = &p.settings.chat;
    let all: Vec<(Person, Option<u64>)> = match tab {
        Tab::TikTok(s) => c.records.iter().filter(|r| r.standing == s).map(|r| (r.who.clone(), r.until_ms)).collect(),
        Tab::Hidden => c.hidden.iter().map(|w| (w.clone(), None)).collect(),
    };
    let wanted = app.people.search.trim().trim_start_matches('@').to_lowercase();
    let mut undo = None;
    ScrollArea::vertical().auto_shrink([false, false]).max_height(260.0).show(ui, |ui| {
        let mut shown = all.iter().filter(|(w, _)| [&w.name, &w.handle].iter().any(|n| n.to_lowercase().contains(&wanted))).peekable();
        if shown.peek().is_none() {
            small(ui, if all.is_empty() { "Belum ada." } else { "Tidak ada nama yang cocok." });
        }
        for (who, until) in shown {
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 38.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = match tab {
                    Tab::TikTok(Standing::Moderator) => "Hapus",
                    Tab::TikTok(s) => verb(s, true),
                    Tab::Hidden => "Tampilkan lagi",
                };
                if ui.button(text).clicked() {
                    undo = Some(who.clone());
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add(egui::Label::new(&who.name).truncate());
                    let account = (!who.handle.is_empty()).then(|| format!("@{}", who.handle));
                    let detail: Vec<_> = account.into_iter().chain(until.map(left)).collect();
                    ui.add(egui::Label::new(RichText::new(detail.join(", ")).size(12.0).color(theme::MUTED)).truncate());
                });
            });
        }
    });
    ui.separator();
    match tab {
        Tab::Hidden => small(ui, "Hanya berlaku di panel dan overlay Zionly. Gift dan sukanya tetap dihitung."),
        Tab::TikTok(s) => {
            let read = app.people.read.iter().find(|r| r.0 == s).map(|r| r.1.elapsed().as_secs() / 60);
            let text = match read {
                Some(0) => "Baru saja dimuat dari TikTok.".to_owned(),
                Some(n) => format!("Dimuat dari TikTok {n} menit lalu."),
                None => "Berisi yang dilakukan lewat Zionly. Tekan Muat dari TikTok untuk melihat semuanya, selama Anda LIVE.".to_owned(),
            };
            small(ui, &text);
            if ui.add_enabled(app.errand.is_none(), egui::Button::new("Muat dari TikTok")).clicked() {
                send(app, &p.settings.chat.user, Ask::Read(s));
            }
        }
    }
    if let Some(who) = undo {
        match tab {
            Tab::TikTok(standing) => act(app, p, Wish::TikTok { standing, undo: true, who }),
            Tab::Hidden => p.settings.chat.hidden.retain(|h| *h != who),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errand(standing: Standing, undo: bool, length: Option<&str>) -> Errand {
        let who = Person { name: "Rani".into(), handle: "rani".into() };
        Errand::new(Ask::Act(Job { standing, undo, who, length: length.map(Into::into) }))
    }

    #[test]
    fn only_unanswered_requests_are_forgotten_with_their_menu() {
        assert!(errand(Standing::Muted, false, None).undecided());
        assert!(Errand { confirm: true, ..errand(Standing::Blocked, false, None) }.undecided());
        assert!(!errand(Standing::Muted, false, Some("5 menit")).undecided());
        assert!(!errand(Standing::Muted, true, None).undecided());
        assert!(!errand(Standing::Blocked, false, None).undecided());
    }

    #[test]
    fn a_running_request_is_not_replaced() {
        let e = errand(Standing::Muted, false, Some("5 menit"));
        assert!(e.busy(&Status::WaitingForComment));
        assert!(!e.busy(&Status::Failed(String::new())));
        assert!(!errand(Standing::Muted, false, None).busy(&Status::Opening));
    }

    #[test]
    fn a_list_from_tiktok_replaces_only_its_own_kind() {
        let rec =
            |handle: &str, standing, until_ms| Record { who: Person { name: handle.into(), handle: handle.into() }, standing, until_ms };
        let mut all = vec![rec("a", Standing::Muted, Some(5)), rec("b", Standing::Muted, None), rec("c", Standing::Blocked, None)];
        merge(&mut all, Standing::Muted, vec![rec("a", Standing::Muted, None).who, rec("d", Standing::Muted, None).who]);
        assert_eq!(all, [rec("c", Standing::Blocked, None), rec("a", Standing::Muted, Some(5)), rec("d", Standing::Muted, None)]);
    }
}
