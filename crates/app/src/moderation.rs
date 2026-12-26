//! Tindakan terhadap seorang penonton: membisukan, memblokir, dan moderator di TikTok, atau menyembunyikannya di Zionly saja.
//!
//! Satu klik pengguna menjalankan satu tindakan. Yang tercatat berhasil hanya yang dipastikan halaman TikTok.
use crate::app::App;
use crate::theme;
use eframe::egui::{self, RichText, ScrollArea, TextEdit, Ui};
use std::time::Instant;
use zionly_domain::live::{Person, Record, Standing};
use zionly_domain::model::{Project, data_dir, now_ms};
use zionly_tiktok::credentials::{Page, Progress, Session};
use zionly_tiktok::moderation::{Ask, Job, Status, lasting};

/// Pilihan yang diambil pengguna dari menu sebuah baris chat.
pub enum Wish {
    Hide(Person),
    TikTok { standing: Standing, undo: bool, who: Person },
}

/// Permintaan ke TikTok yang belum selesai.
pub struct Errand {
    ask: Ask,
    /// Menunggu pengguna memastikan.
    confirm: bool,
    /// Jendela TikTok dibuka hanya untuk login.
    login: bool,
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
}

impl Default for People {
    fn default() -> Self {
        Self { open: false, tab: Tab::TikTok(Standing::Muted), search: String::new(), read: vec![] }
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

/// Isi menu sebuah baris. Yang berlaku di TikTok dipisah dari yang hanya mengubah tampilan Zionly.
pub fn menu(ui: &mut Ui, who: &Person, line: &str, records: &[Record]) -> Option<Wish> {
    let mut wish = None;
    ui.set_max_width(215.0);
    ui.add(egui::Label::new(RichText::new(&who.name).font(theme::bold(14.0))).truncate());
    if !who.handle.is_empty() {
        small(ui, &format!("@{}", who.handle));
    }
    ui.separator();
    ui.label(RichText::new("Di TikTok").font(theme::bold(12.5)));
    ui.add_enabled_ui(!who.handle.is_empty(), |ui| {
        for standing in [Standing::Muted, Standing::Blocked, Standing::Moderator] {
            let undo = records.iter().any(|r| r.standing == standing && r.who.is(who));
            if ui.button(verb(standing, undo)).clicked() {
                wish = Some(Wish::TikTok { standing, undo, who: who.clone() });
            }
        }
    });
    if who.handle.is_empty() {
        small(ui, "Nama akunnya tidak diketahui.");
    }
    ui.separator();
    ui.label(RichText::new("Hanya di Zionly").font(theme::bold(12.5)));
    if ui.button("Sembunyikan").clicked() {
        wish = Some(Wish::Hide(who.clone()));
    }
    small(ui, "Hilang dari panel dan overlay Zionly. Di TikTok komentarnya tetap terlihat.");
    ui.separator();
    if ui.button("Salin").clicked() {
        ui.ctx().copy_text(line.to_owned());
    }
    wish
}

pub fn act(app: &mut App, p: &mut Project, wish: Wish) {
    match wish {
        Wish::Hide(who) => {
            app.toast(format!("{} disembunyikan di Zionly. Batalkan lewat Kelola penonton.", who.name), theme::OK);
            let hidden = &mut p.settings.chat.hidden;
            if !hidden.iter().any(|h| h.is(&who)) {
                hidden.push(who);
            }
        }
        Wish::TikTok { standing, undo, who } => {
            // Bisukan sudah punya langkah kedua, yaitu memilih lamanya. Pembatalan tidak perlu dipastikan.
            let confirm = !undo && standing != Standing::Muted;
            let ask = Ask::Act(Job { standing, undo, who, length: None });
            if confirm {
                stop(app);
                app.errand = Some(Errand { ask, confirm, login: false });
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
    app.errand = Some(Errand { ask, confirm: false, login: false });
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
    app.errand = Some(Errand { ask, confirm: false, login: true });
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
    app.toast(format!("{} {} di TikTok", name(&j.who), outcome(j.standing, j.undo)), theme::OK);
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

enum Press {
    Send(Ask),
    SignIn,
    ByHand,
    Stop,
}

/// Kartu permintaan yang sedang berjalan: pilihan, keadaannya, atau sebab gagalnya.
pub fn card(app: &mut App, ui: &mut Ui, user: &str) {
    let Some(e) = &app.errand else { return };
    let status = app.login.as_ref().map_or(Status::Idle, |l| l.moderation());
    let title = match &e.ask {
        Ask::Act(j) => format!("{} {}", verb(j.standing, j.undo), name(&j.who)),
        Ask::Read(_) => "Memuat daftar dari TikTok".into(),
    };
    let mut press = None;
    egui::Frame::new().fill(theme::RAISED).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(title).font(theme::bold(13.5))).truncate());
        let say = |ui: &mut Ui, text: &str, color| {
            ui.add(egui::Label::new(RichText::new(text).size(12.5).color(color)).wrap());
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
        if let (true, Ask::Act(j)) = (e.confirm, &e.ask) {
            say(
                ui,
                match j.standing {
                    Standing::Blocked => {
                        "Orang ini tidak bisa lagi menonton LIVE atau berinteraksi dengan akun Anda, sampai blokirnya dibuka."
                    }
                    _ => "Moderator bisa membisukan dan memblokir penonton di LIVE Anda.",
                },
                theme::TEXT,
            );
            return buttons(ui, vec![(verb(j.standing, false), Press::Send(e.ask.clone())), ("Batal", Press::Stop)]);
        }
        let hand = "Buka di TikTok";
        match &status {
            Status::NeedsLogin if e.login => {
                say(ui, "Selesaikan login di jendela TikTok. Sesudah itu permintaan ini berjalan sendiri.", theme::TEXT);
                buttons(ui, vec![("Batal", Press::Stop)]);
            }
            Status::NeedsLogin => {
                say(
                    ui,
                    "Login sekali di jendela TikTok, dengan akun yang sedang LIVE. Berikutnya semua berjalan tanpa jendela.",
                    theme::TEXT,
                );
                small(ui, RISK);
                buttons(ui, vec![("Login ke TikTok", Press::SignIn), ("Batal", Press::Stop)]);
            }
            Status::Choose(lengths) => {
                say(ui, "Berapa lama? Pilihan ini dibaca dari TikTok.", theme::TEXT);
                let Ask::Act(j) = &e.ask else { return };
                let with = |l: &String| Press::Send(Ask::Act(Job { length: Some(l.clone()), ..j.clone() }));
                buttons(ui, lengths.iter().map(|l| (l.as_str(), with(l))).chain([("Batal", Press::Stop)]).collect());
            }
            Status::Failed(why) => {
                say(ui, why, theme::LIVE);
                buttons(ui, vec![("Coba lagi", Press::Send(e.ask.clone())), (hand, Press::ByHand), ("Tutup", Press::Stop)]);
            }
            Status::Unsure => {
                say(ui, "Tombolnya sudah ditekan, tetapi TikTok tidak memperlihatkan hasilnya. Periksa langsung di TikTok.", theme::ACCENT);
                buttons(ui, vec![(hand, Press::ByHand), ("Tutup", Press::Stop)]);
            }
            _ => {
                let text = match status {
                    Status::Working => "Menjalankan di TikTok",
                    Status::WaitingForComment => {
                        "Komentarnya tidak ada lagi di halaman TikTok. Zionly menunggu orang ini berkomentar lagi."
                    }
                    _ => "Membuka TikTok di belakang layar",
                };
                say(ui, text, theme::MUTED);
                buttons(ui, vec![("Batal", Press::Stop)]);
            }
        }
    });
    ui.add_space(4.0);
    let ask = e.ask.clone();
    match press {
        Some(Press::Send(a)) => send(app, user, a),
        Some(Press::SignIn) => sign_in(app, user, ask),
        Some(Press::ByHand) => by_hand(app, user, &ask),
        Some(Press::Stop) => stop(app),
        None => {}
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

    #[test]
    fn a_list_from_tiktok_replaces_only_its_own_kind() {
        let rec =
            |handle: &str, standing, until_ms| Record { who: Person { name: handle.into(), handle: handle.into() }, standing, until_ms };
        let mut all = vec![rec("a", Standing::Muted, Some(5)), rec("b", Standing::Muted, None), rec("c", Standing::Blocked, None)];
        merge(&mut all, Standing::Muted, vec![rec("a", Standing::Muted, None).who, rec("d", Standing::Muted, None).who]);
        assert_eq!(all, [rec("c", Standing::Blocked, None), rec("a", Standing::Muted, Some(5)), rec("d", Standing::Muted, None)]);
    }
}
