//! Dialog: sumber baru, siaran, pengaturan, audio, efek suara, gift, dan panduan awal.
use crate::app::App;
use crate::broadcast::Summary;
use crate::combo::Combo;
use crate::icons::{self, Icon};
use crate::props::{pick, row};
use crate::templates::{self, Template};
use crate::{hotkeys, obs_import, theme};
use eframe::egui::{self, ComboBox, DragValue, Rect, RichText, ScrollArea, Sense, Slider, TextEdit, Ui, Vec2, vec2};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use zionly_domain::live::FeedStatus;
use zionly_domain::model::*;
use zionly_media::ffmpeg::Codec;
use zionly_media::output::rtmp_url;
use zionly_media::widgets::group;
use zionly_media::{ffmpeg, platform};
use zionly_tiktok::credentials::{Address, Credentials, Progress, Session, forget_login};
use zionly_tiktok::live_form::{Details, Field, Form};

/// Hasil uji performa: nama encoder dan kecepatannya, atau `None` bila gagal.
type Bench = Arc<parking_lot::Mutex<Option<Option<(&'static str, f32)>>>>;

#[derive(Default)]
pub struct Testing(Option<Bench>);

#[derive(Default)]
pub struct Wizard {
    step: usize,
    template: Option<Template>,
    test: Testing,
}

pub enum Dialog {
    Wizard(Wizard),
    NewScene,
    ImportObs(ObsImport),
    AddSource,
    GoLive,
    ConfirmEnd,
    ConfirmQuit,
    Quit,
    Settings(Testing),
    Audio(Id),
    Sounds,
    Gifts,
    Blocked(String),
    Summary(Summary),
}

enum Next {
    Stay,
    Close,
    Go(Dialog),
}

fn entry() -> Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new("zionly-live-studio", "euler-api-key")
}
pub fn load_api_key() -> String {
    entry().and_then(|e| e.get_password()).unwrap_or_default()
}
/// Disimpan di brankas kata sandi sistem operasi, bukan di berkas proyek.
pub fn save_api_key(k: &str) -> Result<(), String> {
    let r = entry().and_then(|e| if k.trim().is_empty() { e.delete_credential() } else { e.set_password(k.trim()) });
    match r {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn show(app: &mut App, ctx: &egui::Context, p: &mut Project) {
    let Some(mut d) = app.dialog.take() else { return };
    let width = match d {
        Dialog::AddSource | Dialog::Wizard(_) => 620.0,
        Dialog::Settings(_) | Dialog::GoLive => 560.0,
        _ => 440.0,
    };
    let r = egui::Modal::new(egui::Id::unique(std::mem::discriminant(&d)))
        .frame(egui::Frame::window(&ctx.global_style()).inner_margin(20))
        .show(ctx, |ui| {
            ui.set_width(width);
            match &mut d {
                Dialog::Wizard(w) => wizard(app, ui, p, w),
                Dialog::NewScene => new_scene(ui, p),
                Dialog::ImportObs(o) => import_obs(app, ui, p, o),
                Dialog::AddSource => add_source(app, ui, p),
                Dialog::GoLive => go_live(app, ui, p),
                Dialog::ConfirmEnd => confirm(
                    ui,
                    "Akhiri LIVE?",
                    "Siaran ke TikTok akan berhenti. Rekaman tetap berjalan bila sedang aktif.",
                    "Akhiri LIVE",
                    || app.cast.end_live(),
                ),
                Dialog::ConfirmQuit => {
                    let mut quit = false;
                    let n = confirm(
                        ui,
                        "Siaran atau rekaman masih berjalan",
                        "Keluar akan menghentikannya. Rekaman tetap disimpan.",
                        "Hentikan dan keluar",
                        || quit = true,
                    );
                    if quit { Next::Go(Dialog::Quit) } else { n }
                }
                Dialog::Quit => Next::Stay,
                Dialog::Settings(t) => settings(app, ui, p, t),
                Dialog::Audio(id) => audio(app, ui, p, *id),
                Dialog::Sounds => sounds(app, ui, p),
                Dialog::Gifts => gifts(app, ui, p),
                Dialog::Blocked(t) => blocked(ui, p, t),
                Dialog::Summary(s) => summary(ui, s),
            }
        });
    let keep_open = matches!(d, Dialog::Wizard(_) | Dialog::Quit | Dialog::Summary(_));
    let dismissed = r.should_close() && !keep_open;
    // Dialog yang dibuka dari dalam dialog lain didahulukan.
    if app.dialog.is_none() {
        app.dialog = match r.inner {
            Next::Go(d) => Some(d),
            Next::Stay if !dismissed => Some(d),
            _ => None,
        };
    }
    // Jendela untuk menyiapkan LIVE ditutup bersama dialognya. Yang dipakai untuk mengatur penonton dibiarkan.
    let unused = |l: &Session| !l.is_hidden() && !matches!(l.progress(), Progress::Found(_) | Progress::Visiting);
    if app.dialog.is_none() && app.errand.is_none() && !app.cast.on_air() && app.login.as_ref().is_some_and(unused) {
        app.login = None;
    }
}

fn heading(ui: &mut Ui, t: &str) {
    ui.heading(t);
    ui.add_space(6.0);
}

fn note(ui: &mut Ui, t: &str) {
    ui.add(egui::Label::new(RichText::new(t).size(12.5).color(theme::MUTED)).wrap());
}

/// Baris tombol di kanan bawah. Tingginya tetap, supaya dialog tidak ikut memanjang.
fn buttons<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(12.0);
    let size = vec2(ui.available_width(), 34.0);
    ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), body).inner
}

fn main_button(text: &str, color: egui::Color32) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).font(theme::bold(14.0)).color(theme::BASE)).fill(color).min_size(vec2(96.0, 32.0))
}

/// Mengembalikan (tombol utama, batal).
fn actions(ui: &mut Ui, main: &str, enabled: bool, danger: bool) -> (bool, bool) {
    buttons(ui, |ui| {
        let go = ui.add_enabled(enabled, main_button(main, if danger { theme::LIVE } else { theme::ACCENT })).clicked();
        (go, ui.add(egui::Button::new("Batal").min_size(vec2(72.0, 32.0))).clicked())
    })
}

fn done(ui: &mut Ui) -> Next {
    if buttons(ui, |ui| ui.add(egui::Button::new("Selesai").min_size(vec2(96.0, 32.0))).clicked()) { Next::Close } else { Next::Stay }
}

fn confirm(ui: &mut Ui, title: &str, text: &str, yes: &str, run: impl FnOnce()) -> Next {
    heading(ui, title);
    ui.label(text);
    match actions(ui, yes, true, true) {
        (true, _) => {
            run();
            Next::Close
        }
        (_, true) => Next::Close,
        _ => Next::Stay,
    }
}

fn template_card(ui: &mut Ui, t: Template, o: Orientation, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(112.0, 138.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, t.name()));
    ui.painter().rect_filled(r, 9.0, if resp.hovered() || on { theme::HOVER } else { theme::RAISED });
    if on || resp.has_focus() {
        ui.painter().rect_stroke(r, 9.0, (1.5, theme::ACCENT), egui::StrokeKind::Inside);
    }
    let (cw, ch) = o.size();
    let k = (92.0 / cw).min(94.0 / ch);
    let c = Rect::from_center_size(r.center_top() + vec2(0.0, 58.0), vec2(cw, ch) * k);
    ui.painter().rect_filled(c, 3.0, theme::BASE);
    let tones = [theme::LINE, theme::MUTED, theme::ACCENT, theme::INFO];
    for (n, b) in t.boxes(o).iter().enumerate() {
        let a = c.min + vec2(b[0] * c.width(), b[1] * c.height());
        ui.painter().rect_filled(Rect::from_min_size(a, vec2(b[2] * c.width(), b[3] * c.height())).shrink(1.0), 2.0, tones[n % 4]);
    }
    ui.painter().text(
        r.center_bottom() - vec2(0.0, 14.0),
        egui::Align2::CENTER_CENTER,
        t.name(),
        egui::FontId::proportional(13.0),
        theme::TEXT,
    );
    resp.on_hover_text(t.about()).clicked()
}

fn new_scene(ui: &mut Ui, p: &mut Project) -> Next {
    heading(ui, "Adegan baru");
    ui.label("Pilih susunan awal. Semuanya bisa diubah nanti.");
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        for t in Template::ALL {
            if template_card(ui, t, p.orientation, false) {
                chosen = Some(t);
            }
        }
    });
    ui.add_space(6.0);
    if ui.button("Impor dari OBS Studio").on_hover_text("Membawa adegan dan letak sumbernya ke sini").clicked() {
        return Next::Go(Dialog::ImportObs(ObsImport { found: obs_import::found(), done: None }));
    }
    let Some(t) = chosen else { return Next::Stay };
    let items = t.build(p);
    let id = p.new_id();
    p.scenes.push(Scene { id, name: if t == Template::Empty { format!("Adegan {}", p.scenes.len() + 1) } else { t.name().into() }, items });
    p.active = id;
    Next::Close
}

pub struct ObsImport {
    found: Vec<(String, PathBuf)>,
    done: Option<obs_import::Report>,
}

fn import_obs(app: &mut App, ui: &mut Ui, p: &mut Project, o: &mut ObsImport) -> Next {
    heading(ui, "Impor dari OBS Studio");
    if let Some(r) = &o.done {
        ui.label(format!("{} adegan dan {} sumber sudah masuk. Adegan lama Anda tetap ada.", r.scenes, r.items));
        if !r.notes.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new("Perlu diperiksa").font(theme::bold(13.5)));
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| r.notes.iter().for_each(|n| note(ui, n)));
        }
        return done(ui);
    }
    ui.add(egui::Label::new("Pilih koleksi adegan. Berkas OBS hanya dibaca dan tidak diubah.").wrap());
    ui.add_space(4.0);
    let mut chosen = None;
    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        for (name, path) in &o.found {
            if source_card(ui, Icon::Screen, name, "Koleksi adegan OBS") {
                chosen = Some(path.clone());
            }
        }
    });
    if o.found.is_empty() {
        note(ui, "OBS tidak ditemukan di komputer ini. Di OBS, buka Koleksi Adegan, Ekspor, lalu pilih berkas hasilnya di sini.");
    }
    let close = buttons(ui, |ui| {
        let close = ui.add(egui::Button::new("Batal").min_size(vec2(72.0, 32.0))).clicked();
        if ui.add(egui::Button::new("Pilih berkas").min_size(vec2(110.0, 32.0))).clicked() {
            chosen = rfd::FileDialog::new().add_filter("Koleksi adegan OBS", &["json"]).pick_file();
        }
        close
    });
    if let Some(path) = chosen {
        match obs_import::load(&path, p) {
            Ok(r) => {
                app.selected = None;
                o.done = Some(r);
            }
            Err(e) => app.toast(format!("Tidak bisa diimpor: {e}"), theme::LIVE),
        }
    }
    if close { Next::Close } else { Next::Stay }
}

fn source_card(ui: &mut Ui, icon: Icon, name: &str, about: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(198.0, 58.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    ui.painter().rect_filled(r, 9.0, if resp.hovered() { theme::HOVER } else { theme::RAISED });
    if resp.has_focus() {
        ui.painter().rect_stroke(r, 9.0, (1.5, theme::ACCENT), egui::StrokeKind::Inside);
    }
    icons::paint(ui, icon, Rect::from_center_size(r.left_center() + vec2(26.0, 0.0), Vec2::splat(24.0)), theme::ACCENT);
    let x = r.left() + 50.0;
    ui.painter().text(egui::pos2(x, r.center().y - 9.0), egui::Align2::LEFT_CENTER, name, theme::bold(13.5), theme::TEXT);
    ui.painter().text(egui::pos2(x, r.center().y + 10.0), egui::Align2::LEFT_CENTER, about, egui::FontId::proportional(11.5), theme::MUTED);
    resp.clicked()
}

fn add_source(app: &mut App, ui: &mut Ui, p: &mut Project) -> Next {
    heading(ui, "Tambah sumber");
    let mut add: Option<(Option<String>, Kind)> = None;
    let group_of = |ui: &mut Ui, title: &str| {
        ui.label(RichText::new(title).font(theme::bold(13.5)).color(theme::MUTED));
    };
    let browse = |kind: &str, ext: &[&str]| {
        let f = rfd::FileDialog::new().add_filter(kind, ext).pick_file()?;
        Some((f.file_stem().map(|s| s.to_string_lossy().chars().take(40).collect::<String>()), f))
    };
    group_of(ui, "Tangkapan");
    ui.horizontal_wrapped(|ui| {
        if source_card(ui, Icon::Camera, "Kamera", "Webcam, capture card") {
            add = Some((None, templates::camera()));
        }
        if source_card(ui, Icon::Screen, "Layar", "Seluruh layar") {
            add = Some((None, templates::screen(p)));
        }
        if source_card(ui, Icon::Window, "Jendela atau game", "Satu aplikasi saja") {
            add = Some((None, templates::window(p)));
        }
        if source_card(ui, Icon::Phone, "Ponsel Android", "USB atau Wi-Fi") {
            add = Some((None, Kind::Phone { device: String::new(), view: PhoneView::Screen, sound: true, quality: PhoneQuality::Full }));
        }
        if source_card(ui, Icon::Cast, "iPhone atau iPad", "Wi-Fi atau kabel") {
            add = Some((None, Kind::Iphone { sound: true, quality: PhoneQuality::Full }));
        }
        if source_card(ui, Icon::Network, "Kamera jaringan", "Kamera IP, RTSP, SRT") {
            add = Some((None, Kind::Network { url: String::new(), sound: true }));
        }
    });
    group_of(ui, "Media");
    ui.horizontal_wrapped(|ui| {
        if source_card(ui, Icon::Image, "Gambar", "PNG, JPG, WebP, GIF")
            && let Some((n, path)) = browse("Gambar", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
        {
            add = Some((n, Kind::Image { path }));
        }
        if source_card(ui, Icon::Film, "Video", "Berulang, dengan suara")
            && let Some((n, path)) = browse("Video", &["mp4", "mkv", "webm", "mov", "avi", "gif"])
        {
            add = Some((n, Kind::Video { path, looped: true }));
        }
        if source_card(ui, Icon::Globe, "Halaman web", "Overlay lewat tautan") {
            add = Some((None, Kind::Web { url: String::new(), width: 800, height: 600 }));
        }
        if source_card(ui, Icon::Text, "Teks", "Judul atau info") {
            add = Some((None, templates::text("Teks baru")));
        }
        if source_card(ui, Icon::Palette, "Warna", "Latar polos atau gradasi") {
            add = Some((None, Kind::Color { a: [38, 70, 83, 255], b: [18, 23, 27, 255], angle: 160.0 }));
        }
    });
    group_of(ui, "Widget LIVE");
    ui.horizontal_wrapped(|ui| {
        for (icon, name, about, kind) in [
            (Icon::Alert, "Alert", "Gift dan pengikut baru", templates::alert as fn() -> Kind),
            (Icon::Chat, "Kotak chat", "Chat penonton di layar", templates::chat_box),
            (Icon::Target, "Target", "Pengikut, suka, atau koin", templates::goal),
            (Icon::Trophy, "Peringkat gift", "Pemberi gift teratas", templates::ranking),
            (Icon::Poll, "Polling chat", "Pilih lewat nomor di chat", templates::poll),
            (Icon::Timer, "Hitung mundur", "Sebelum mulai atau jeda", templates::timer),
        ] {
            if source_card(ui, icon, name, about) {
                add = Some((None, kind()));
            }
        }
        if source_card(ui, Icon::Clock, "Jam", "Waktu setempat") {
            add = Some((None, Kind::Clock { seconds: false, style: TextStyle::default() }));
        }
    });
    let full = p.scene().items.len() >= 40;
    if let Some((name, kind)) = add {
        if full {
            app.toast("Satu adegan paling banyak 40 sumber", theme::LIVE);
        } else {
            // Ponsel masih harus disambungkan dari sisi ponselnya, jadi petunjuknya langsung dibuka.
            let phone = matches!(kind, Kind::Phone { .. } | Kind::Iphone { .. });
            app.add_item(p, name, kind);
            if let Some(id) = app.selected.filter(|_| phone) {
                app.open_props(id);
            }
        }
        return Next::Close;
    }
    done(ui)
}

fn wanted(p: &Project) -> Details {
    Details { title: p.settings.live_title.trim().to_owned(), topic: p.settings.live_topic.clone() }
}

/// Judul dan topik. Yang tampil sebagai terisi selalu dibaca ulang dari halaman TikTok.
fn details(app: &App, ui: &mut Ui, p: &mut Project, found: Option<&Progress>) {
    let form = app.login.as_ref().map(|l| l.form()).unwrap_or_default();
    let mut typing = false;
    row(ui, "Judul LIVE", |ui| {
        let r = ui.add(TextEdit::singleline(&mut p.settings.live_title).char_limit(100).desired_width(400.0));
        typing = r.has_focus();
    });
    fate(ui, "Judul", &form.title, p.settings.live_title.trim(), form.busy, found);
    let open = matches!(found, Some(Progress::Waiting | Progress::Found(_)));
    let empty = match (open, form.topic != Field::Unseen, form.read) {
        (false, ..) => "Pilihannya dibaca dari TikTok. Tekan Buka TikTok di bawah.",
        (_, false, _) => "Halaman TikTok belum menampilkan pilihan topik.",
        (_, _, false) => "Membaca pilihan topik dari TikTok",
        _ if form.topics.is_empty() => "Daftarnya tidak bisa dibaca. Pilih topiknya di jendela TikTok.",
        _ if form.busy => "Mencari di TikTok",
        _ => "Tidak ada topik yang cocok",
    };
    row(ui, "Topik LIVE", |ui| {
        let combo = Combo { salt: "topik", options: &form.topics, hint: "Pilih atau ketik untuk mencari", empty, width: 400.0 };
        let typed = combo.show(ui, &mut p.settings.live_topic);
        search_there(app, ui, &form, typed);
    });
    fate(ui, "Topik", &form.topic, &p.settings.live_topic, form.busy, found);
    if let Some(l) = app.login.as_ref().filter(|_| !typing) {
        l.want(wanted(p));
    }
    if open {
        ui.ctx().request_repaint_after(Duration::from_millis(300));
    }
}

/// Mencari di halaman TikTok setelah pengguna berhenti mengetik sebentar.
fn search_there(app: &App, ui: &Ui, form: &Form, typed: Option<String>) {
    const PAUSE: f64 = 0.6;
    let id = egui::Id::unique("cari-topik");
    let now = ui.input(|i| i.time);
    if let Some(t) = typed {
        ui.data_mut(|d| d.insert_temp(id, (t, now)));
    }
    let due = ui.data(|d| d.get_temp::<(String, f64)>(id)).filter(|(_, at)| now - at > PAUSE);
    if let Some((text, _)) = due {
        ui.data_mut(|d| d.remove::<(String, f64)>(id));
        if let Some(l) = app.login.as_ref().filter(|_| form.can_search && text.trim().chars().count() >= 2) {
            l.search_topics(text.trim());
        }
    }
}

fn fate(ui: &mut Ui, name: &str, now: &Field, want: &str, busy: bool, found: Option<&Progress>) {
    let (text, color) = match (now, found) {
        (_, None | Some(Progress::Visiting | Progress::Opening | Progress::Closed | Progress::Failed(_))) => return,
        (Field::Unseen, Some(Progress::NotOffered)) => {
            (format!("TikTok tidak menyediakan isian {} di web untuk akun ini.", name.to_lowercase()), theme::LIVE)
        }
        (Field::Unseen, Some(Progress::Found(_))) => {
            (format!("{name} belum terisi, karena isiannya tidak ada di halaman TikTok. Isi langsung di TikTok."), theme::LIVE)
        }
        (Field::Unseen, _) => (format!("Halaman TikTok belum menampilkan isian {}.", name.to_lowercase()), theme::MUTED),
        (Field::Holds(v), _) if !want.is_empty() && v == want => (format!("{name} sudah terisi di TikTok"), theme::OK),
        (Field::Holds(_), _) if busy => ("Mengisi di TikTok".into(), theme::MUTED),
        (Field::Holds(v), _) => {
            let there = if v.is_empty() { "kosong" } else { v };
            (format!("Di TikTok sekarang: {there}"), if want.is_empty() { theme::MUTED } else { theme::ACCENT })
        }
        (Field::Refused(v), _) if v.is_empty() => (format!("TikTok tidak menerima {} ini", name.to_lowercase()), theme::LIVE),
        (Field::Refused(v), _) => (format!("TikTok tidak menerima {} ini. Yang tertulis di sana: {v}", name.to_lowercase()), theme::LIVE),
    };
    row(ui, "", |ui| {
        ui.add(egui::Label::new(RichText::new(text).size(12.5).color(color)).wrap());
    });
}

fn open_tiktok(app: &mut App, p: &Project, found: Option<&Progress>) {
    match app.login.as_ref().filter(|l| l.is_open() && !l.is_hidden()) {
        // Jendelanya sudah terbuka untuk mengatur penonton.
        Some(l) if found == Some(&Progress::Visiting) => l.prepare_live(),
        _ => app.login = Some(Session::open(data_dir().join("profil-tiktok"), wanted(p), app.login.take())),
    }
}

/// Key yang diketik tidak membawa judul dan topik, jadi pengguna diarahkan mengisinya di TikTok.
fn manual_details(app: &mut App, ui: &mut Ui, p: &Project, found: Option<&Progress>) {
    if matches!(found, Some(Progress::Found(_))) {
        return;
    }
    note(
        ui,
        "Key yang diketik sendiri hanya membawa gambar dan suara, tanpa judul dan topik. \
         Isi keduanya di TikTok sebelum key dibuat, atau minta pemilik akunnya mengisi.",
    );
    let open = matches!(found, Some(Progress::Opening | Progress::Waiting | Progress::NotOffered));
    let button = ui.add_enabled_ui(!open, |ui| icons::wide(ui, Icon::Globe, "Isi judul dan topik di TikTok", None, 0.0)).inner;
    if button.clicked() {
        open_tiktok(app, p, found);
    }
    note(
        ui,
        match found {
            Some(Progress::Opening | Progress::Waiting) => "Lanjutkan di jendela TikTok. Pilih topiknya di bagian atas jendela ini.",
            Some(Progress::NotOffered) => "TikTok tidak membuka LIVE Producer untuk akun ini. Pakai akun pemilik key.",
            Some(Progress::Failed(_)) => "TikTok gagal dibuka. Penyebabnya tertulis di samping tombol Buka TikTok.",
            _ => "Login dengan akun pemilik key. TikTok bisa memberi key baru, dan isian di atas akan diganti dengan key itu.",
        },
    );
}

/// Semua yang perlu diisi sebelum LIVE.
fn ingredients(app: &mut App, ui: &mut Ui, p: &mut Project, found: Option<&Progress>) {
    details(app, ui, p, found);
    ui.separator();
    ui.label(RichText::new("Stream key dari akun TikTok").font(theme::bold(14.0)));
    ui.label("Zionly membuka LIVE Producer, halaman resmi TikTok. Login dan mulai LIVE di sana. Bila TikTok memberi stream key, isian di bawah terisi sendiri.");
    ui.horizontal(|ui| {
        let open = matches!(found, Some(Progress::Opening | Progress::Waiting | Progress::NotOffered));
        if open {
            if ui.button("Tutup jendela TikTok").clicked() {
                app.login = None;
            }
        } else if icons::wide(ui, Icon::Key, "Buka TikTok", None, 0.0).clicked() {
            open_tiktok(app, p, found);
        }
        let (text, color) = match found {
            None | Some(Progress::Closed | Progress::Visiting) => ("", theme::MUTED),
            Some(Progress::Opening) => ("Membuka peramban", theme::MUTED),
            Some(Progress::Waiting) => ("Menunggu Anda memulai LIVE di jendela TikTok", theme::ACCENT),
            Some(Progress::NotOffered) => {
                ("TikTok tidak membuka LIVE Producer. Bila Anda sudah login, biasanya akun ini belum diberi stream key", theme::LIVE)
            }
            Some(Progress::Found(Credentials { landscape: Some(_), .. })) => ("Alamat potret dan lanskap diterima", theme::OK),
            Some(Progress::Found(_)) => ("Stream key diterima", theme::OK),
            Some(Progress::Failed(e)) => (e.as_str(), theme::LIVE),
        };
        ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
    });
    if !p.settings.dual && matches!(found, Some(Progress::Found(Credentials { landscape: Some(_), .. }))) {
        note(ui, "TikTok juga memberi alamat untuk kanvas lanskap. Nyalakan mode Dual sebelum mulai bila ingin mengirim keduanya.");
    }
    if let Some(l) = app.login.as_ref().filter(|_| matches!(found, Some(Progress::Waiting | Progress::NotOffered)))
        && ui.link("Buka lagi LIVE Producer").clicked()
    {
        l.prepare_live();
    }
    note(
        ui,
        "Cara ini tidak resmi dan bisa berhenti bekerja saat TikTok mengubah halamannya. Login tersimpan di komputer ini saja dan bisa dihapus dari Pengaturan.",
    );
    ui.separator();
    ui.label(RichText::new("Atau isi sendiri").font(theme::bold(14.0)));
    row(ui, "Alamat server", |ui| {
        ui.add(TextEdit::singleline(&mut p.settings.server).hint_text("rtmp://").desired_width(400.0));
    });
    row(ui, "Stream key", |ui| {
        ui.add(TextEdit::singleline(&mut app.key).password(true).desired_width(400.0));
    });
    note(ui, "Stream key tidak disimpan. Jangan tunjukkan ke siapa pun.");
    manual_details(app, ui, p, found);
    if p.settings.dual {
        ui.separator();
        let side = |o| if o == Orientation::Portrait { "potret" } else { "lanskap" };
        ui.label(RichText::new(format!("Tujuan kedua untuk kanvas {} (opsional)", side(p.orientation.other()))).font(theme::bold(14.0)));
        note(
            ui,
            &format!(
                "Isian di atas menerima kanvas {}. Satu key hanya membawa satu gambar. Bila TikTok memberi alamat kedua untuk LIVE yang sama, \
                 isian ini terisi sendiri. Bila tidak, isi dengan server dan key akun atau platform lain, atau biarkan kosong.",
                side(p.orientation)
            ),
        );
        row(ui, "Alamat server", |ui| {
            ui.add(TextEdit::singleline(&mut app.second.0).hint_text("rtmp://").desired_width(400.0));
        });
        row(ui, "Stream key", |ui| {
            ui.add(TextEdit::singleline(&mut app.second.1).password(true).desired_width(400.0));
        });
    }
    if wants_second(app, p) {
        let each = p.settings.video_kbps + p.settings.audio_kbps;
        note(
            ui,
            &format!(
                "Dua siaran butuh unggahan stabil sekitar {:.1} Mbps dan menjalankan dua encoder sekaligus. Bila tersendat, turunkan resolusi atau bitrate di Pengaturan.",
                (each * 2) as f32 * 1.25 / 1000.0
            ),
        );
    }
    ui.separator();
    ui.checkbox(&mut p.settings.record_while_live, "Rekam juga ke komputer");
    if app.engine.feed.lock().status == FeedStatus::Off {
        ui.checkbox(&mut p.settings.chat.connect_on_live, "Sambungkan chat setelah LIVE mulai");
        if p.settings.chat.connect_on_live {
            row(ui, "Akun", |ui| {
                ui.add(TextEdit::singleline(&mut p.settings.chat.user).hint_text("@namapengguna"));
            });
        }
    }
}

fn wants_second(app: &App, p: &Project) -> bool {
    p.settings.dual && !(app.second.0.trim().is_empty() && app.second.1.trim().is_empty())
}

/// Alamat untuk siaran utama dan siaran kedua. TikTok memberi potret lebih dulu, sedangkan siaran utama mengikuti kanvas utama.
fn by_canvas(c: &Credentials, dual: bool, main: Orientation) -> (&Address, Option<&Address>) {
    match (&c.landscape, main) {
        (Some(l), Orientation::Landscape) if dual => (l, Some(&c.main)),
        (Some(l), Orientation::Portrait) if dual => (&c.main, Some(l)),
        _ => (&c.main, None),
    }
}

/// Menyalin alamat dari TikTok ke isian, sekali saja, supaya yang diketik pengguna sesudahnya tidak tertimpa.
fn take_addresses(app: &mut App, p: &mut Project, c: &Credentials) {
    let now = (c.clone(), p.settings.dual, p.orientation);
    if app.taken.as_ref() == Some(&now) {
        return;
    }
    let (main, second) = by_canvas(c, p.settings.dual, p.orientation);
    p.settings.server.clone_from(&main.server);
    app.key.clone_from(&main.key);
    if let Some(a) = second {
        app.second = (a.server.clone(), a.key.clone());
    }
    app.taken = Some(now);
}

fn go_live(app: &mut App, ui: &mut Ui, p: &mut Project) -> Next {
    heading(ui, "Mulai LIVE");
    let found = app.login.as_ref().filter(|l| !l.is_hidden()).map(|l| l.progress());
    if let Some(Progress::Found(c)) = &found {
        take_addresses(app, p, c);
    }
    // Di jendela yang pendek isinya digulir, supaya tombol Mulai LIVE tidak pernah terpotong.
    let room = (ui.ctx().content_rect().height() - 210.0).max(200.0);
    ScrollArea::vertical().max_height(room).show(ui, |ui| ingredients(app, ui, p, found.as_ref()));
    let main = rtmp_url(&p.settings.server, &app.key);
    let second = wants_second(app, p);
    let check = main.and(if second { rtmp_url(&app.second.0, &app.second.1) } else { Ok(String::new()) });
    let problem = if !ffmpeg::available() { Some("FFmpeg belum terpasang") } else { check.err() };
    if let Some(e) = problem {
        ui.label(RichText::new(e).color(theme::ACCENT));
    }
    match actions(ui, "Mulai LIVE", problem.is_none(), true) {
        (true, _) => {
            app.cast.go_live(&app.engine, p, (p.settings.server.clone(), app.key.clone()), second.then(|| app.second.clone()));
            app.chat_after_live = app.feed.is_none() && p.settings.chat.connect_on_live && !p.settings.chat.user.trim().is_empty();
            Next::Close
        }
        (_, true) => Next::Close,
        _ => Next::Stay,
    }
}

fn quality(ui: &mut Ui, p: &mut Project, busy: bool, t: &mut Testing) {
    let s = &mut p.settings;
    ui.add_enabled_ui(!busy, |ui| {
        row(ui, "Resolusi", |ui| {
            for (v, n) in [(720, "720p"), (1080, "1080p")] {
                ui.selectable_value(&mut s.short_side, v, n);
            }
            ui.separator();
            for v in [30, 60] {
                ui.selectable_value(&mut s.fps, v, format!("{v} fps"));
            }
        });
        row(ui, "Bitrate video", |ui| {
            ui.add(Slider::new(&mut s.video_kbps, 1000..=10000).step_by(250.0).suffix(" kbps"));
        });
        row(ui, "Bitrate audio", |ui| {
            for v in [96, 128, 192] {
                ui.selectable_value(&mut s.audio_kbps, v, format!("{v} kbps"));
            }
        });
        row(ui, "Encoder", |ui| {
            let list = ffmpeg::encoders(Codec::H264);
            let name = |id: &str| list.iter().flatten().find(|e| e.id == id).map_or("Otomatis", |e| e.name);
            ComboBox::from_id_salt("encoder").selected_text(name(&s.encoder)).width(200.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut s.encoder, String::new(), "Otomatis");
                for e in list.iter().flatten() {
                    ui.selectable_value(&mut s.encoder, e.id.into(), e.name);
                }
            });
        });
    });
    let (w, h) = p.canvas_px(p.orientation);
    let fps = p.settings.fps as f32;
    ui.horizontal(|ui| {
        let running = t.0.as_ref().is_some_and(|b| b.lock().is_none());
        if ui.add_enabled(!running && !busy && ffmpeg::available(), egui::Button::new("Uji performa")).clicked() {
            let slot = Bench::default();
            t.0 = Some(slot.clone());
            let (enc, ctx) = (p.settings.encoder.clone(), ui.ctx().clone());
            std::thread::spawn(move || {
                let r = ffmpeg::benchmark(&enc, w, h);
                *slot.lock() = Some(r);
                ctx.request_repaint();
            });
        }
        let Some(b) = &t.0 else { return };
        match *b.lock() {
            None => {
                ui.spinner();
            }
            Some(None) => {
                ui.label(RichText::new("Uji gagal dijalankan").color(theme::LIVE));
            }
            Some(Some((name, speed))) => {
                let k = speed / fps;
                let (text, c) = if k > 2.0 {
                    ("lancar", theme::OK)
                } else if k > 1.2 {
                    ("pas-pasan, pertimbangkan 720p", theme::ACCENT)
                } else {
                    ("terlalu berat, turunkan resolusi", theme::LIVE)
                };
                ui.label(RichText::new(format!("{name}: {speed:.0} fps, {text}")).color(c));
            }
        }
    });
}

fn settings(app: &mut App, ui: &mut Ui, p: &mut Project, t: &mut Testing) -> Next {
    heading(ui, "Pengaturan");
    let busy = app.cast.busy();
    let part = |ui: &mut Ui, s: &str| {
        ui.add_space(8.0);
        ui.label(RichText::new(s).font(theme::bold(14.0)));
    };
    ScrollArea::vertical().max_height(480.0).auto_shrink([false, true]).show(ui, |ui| {
        part(ui, "Kualitas siaran dan rekaman");
        if busy {
            note(ui, "Tidak bisa diubah selama siaran atau rekaman berjalan.");
        }
        quality(ui, p, busy, t);
        let s = &mut p.settings;
        part(ui, "Rekaman");
        row(ui, "Folder", |ui| {
            if ui.button("Pilih").clicked()
                && let Some(d) = rfd::FileDialog::new().pick_folder()
            {
                s.record_dir = d;
            }
            ui.add(egui::Label::new(s.record_dir.display().to_string()).truncate());
        });
        row(ui, "Format", |ui| {
            for (v, n) in [(false, "H.264"), (true, "HEVC")] {
                ui.add_enabled_ui(!busy, |ui| ui.selectable_value(&mut s.record_hevc, v, n));
            }
        });
        if s.record_hevc && ffmpeg::encoders(Codec::Hevc).is_some_and(|e| e.is_empty()) {
            ui.label(RichText::new("Komputer ini tidak punya encoder HEVC yang berfungsi.").size(12.0).color(theme::LIVE));
        } else if s.record_hevc {
            note(ui, "Berkas lebih kecil, tetapi lebih berat bila tanpa GPU. Siaran tetap memakai H.264.");
        }
        row(ui, "Putar ulang", |ui| {
            for (v, n) in [(0, "Mati"), (30, "30 dtk"), (60, "1 mnt"), (120, "2 mnt"), (300, "5 mnt")] {
                ui.selectable_value(&mut s.replay_secs, v, n);
            }
        });
        if s.replay_secs > 0 {
            row(ui, "Simpan otomatis", |ui| {
                let mut on = s.replay_gift > 0;
                if ui.checkbox(&mut on, "saat gift mulai").changed() {
                    s.replay_gift = if on { 100 } else { 0 };
                }
                if on {
                    ui.add(egui::DragValue::new(&mut s.replay_gift).range(1..=50000).suffix(" koin"));
                }
            });
            note(ui, "Momen terakhir disimpan terus-menerus di folder sementara, jadi prosesor bekerja seperti saat merekam.");
        }
        part(ui, "Pindah adegan");
        row(ui, "Transisi", |ui| {
            for (v, n) in [(Transition::Cut, "Langsung"), (Transition::Fade, "Memudar"), (Transition::Slide, "Bergeser")] {
                ui.selectable_value(&mut s.transition, v, n);
            }
        });
        row(ui, "Lama", |ui| {
            ui.add_enabled(s.transition != Transition::Cut, Slider::new(&mut s.transition_ms, 100..=1500).suffix(" ms"));
        });
        part(ui, "Suara");
        row(ui, "Dengarkan di", |ui| {
            crate::mixer::headphones(app, ui, &mut s.headphones, 270.0);
        });
        row(ui, "Volume dengar", |ui| crate::mixer::listening_volume(app, ui, &mut s.headphones_volume));
        note(ui, "Speaker atau headphone untuk suara yang ikon headphone-nya menyala di mixer. Penonton tetap mendengarnya sekali, juga bila kanal Suara komputer menangkap perangkat yang sama.");
        part(ui, "Jendela chat mengambang");
        row(ui, "Latar", |ui| {
            ui.add(Slider::new(&mut s.chat.float_opacity, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
        });
        row(ui, "Susunan", |ui| {
            ui.vertical(|ui| crate::chat_view::layout_options(ui, &mut s.chat.float_layout));
        });
        ui.checkbox(&mut s.chat.float_on_top, "Selalu di atas");
        ui.add_enabled(s.chat.floating, egui::Checkbox::new(&mut app.float_pass, "Klik tembus ke game"))
            .on_disabled_hover_text("Buka dulu jendela mengambangnya");
        if platform::is_wayland() || s.x11 {
            ui.checkbox(&mut s.x11, "Jalankan lewat XWayland (berlaku setelah aplikasi dibuka ulang)");
            note(ui, "Wayland tidak mengizinkan aplikasi menaruh dirinya selalu di atas. XWayland bisa, tetapi tulisan mungkin kurang tajam pada layar dengan skala besar.");
        }
        part(ui, "Pintasan global");
        ui.checkbox(&mut s.hotkeys, "Aktif");
        for (k, v) in hotkeys::HELP {
            ui.horizontal(|ui| {
                ui.label(RichText::new(*k).font(theme::bold(12.5)));
                ui.label(RichText::new(*v).size(12.5).color(theme::MUTED));
            });
        }
        if platform::is_wayland() {
            note(ui, "Di Wayland pintasan hanya terbaca saat jendela Zionly atau jendela X11 sedang aktif.");
        }
        part(ui, "Komponen");
        row(ui, "FFmpeg", |ui| match app.ffmpeg.lock().clone() {
            Some(Some(v)) => {
                ui.add(egui::Label::new(v).truncate());
            }
            Some(None) => {
                ui.label(RichText::new("belum terpasang").color(theme::LIVE));
            }
            None => {
                ui.spinner();
            }
        });
        row(ui, "Lokasi sendiri", |ui| {
            ui.add(TextEdit::singleline(&mut s.ffmpeg).hint_text("kosongkan untuk otomatis").desired_width(260.0)).on_hover_text("Dipakai setelah aplikasi dibuka ulang");
        });
        if ui.button("Salin laporan perangkat").on_hover_text("Versi, encoder, kamera, layar, dan audio. Tanpa akun atau kunci.").clicked() {
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || ctx.copy_text(crate::system::report(platform::is_wayland())));
            app.toast("Laporan disalin dalam beberapa detik, lalu tinggal ditempel", theme::OK);
        }
        part(ui, "Akun TikTok di komputer ini");
        if ui.button("Hapus sesi login TikTok").clicked() {
            app.login = None;
            app.key.clear();
            match forget_login(&data_dir().join("profil-tiktok")) {
                Ok(()) => app.toast("Sesi login TikTok dihapus", theme::OK),
                Err(e) => app.toast(format!("Sesi belum terhapus, tutup jendela TikTok lalu coba lagi: {e}"), theme::LIVE),
            }
        }
        part(ui, "Versi");
        ui.checkbox(&mut p.settings.check_updates, "Beri tahu bila ada versi baru");
        note(ui, "Zionly bertanya ke GitHub setiap kali dibuka. Data akun dan proyek tidak ikut dikirim.");
        app.updates.settings(ui);
        ui.add_space(8.0);
        note(ui, concat!("Zionly Live Studio ", env!("CARGO_PKG_VERSION"), ". Bukan produk TikTok dan tidak berafiliasi dengan TikTok."));
        note(ui, "Perangkat lunak bebas berlisensi GPL-3.0, tanpa jaminan apa pun. Anda boleh memakai, mengubah, dan membagikannya dengan lisensi yang sama.");
        ui.hyperlink_to("Kode sumber dan lisensi", crate::update::REPO);
    });
    done(ui)
}

fn device_name(d: &AudioDevice, list: &[(AudioDevice, String)]) -> String {
    list.iter().find(|x| x.0 == *d).map_or_else(|| "Perangkat tidak terpasang".into(), |x| x.1.clone())
}

const MIC: &str = "Mikrofon";
const COMPUTER: &str = "Suara komputer";

fn audio(app: &mut App, ui: &mut Ui, p: &mut Project, id: Id) -> Next {
    app.find_audio(ui.ctx());
    if !p.audio.iter().any(|a| a.id == id) {
        return Next::Close;
    }
    heading(ui, "Pengaturan audio");
    let room = (ui.ctx().content_rect().height() - 170.0).max(200.0);
    ScrollArea::vertical().max_height(room).show(ui, |ui| channel(app, ui, p, id));
    done(ui)
}

fn channel(app: &mut App, ui: &mut Ui, p: &mut Project, id: Id) {
    let list = app.devices.lock().audio.clone();
    let heard = app.engine.mixer.already_heard.lock().contains(&id);
    let Some(a) = p.audio.iter_mut().find(|a| a.id == id) else { return };
    row(ui, "Nama", |ui| {
        ui.add(TextEdit::singleline(&mut a.name).char_limit(30));
    });
    let mic = matches!(a.device, AudioDevice::Mic(_));
    row(ui, "Jenis", |ui| {
        for (to_mic, text) in [(true, MIC), (false, COMPUTER)] {
            if ui.selectable_label(mic == to_mic, text).clicked() && mic != to_mic {
                a.device = if to_mic { AudioDevice::Mic("default".into()) } else { AudioDevice::Desktop("default".into()) };
                // Nama bawaan ikut berganti supaya tidak menyesatkan. Nama buatan pengguna dibiarkan.
                if [MIC, COMPUTER, "Mikrofon tambahan"].contains(&a.name.as_str()) {
                    a.name = text.into();
                }
            }
        }
    });
    row(ui, "Perangkat", |ui| {
        ComboBox::from_id_salt("audio").selected_text(device_name(&a.device, &list)).width(270.0).truncate().show_ui(ui, |ui| {
            let mic = matches!(a.device, AudioDevice::Mic(_));
            for (d, n) in list.iter().filter(|x| matches!(x.0, AudioDevice::Mic(_)) == mic) {
                ui.selectable_value(&mut a.device, d.clone(), n);
            }
        });
    });
    row(ui, "Volume", |ui| crate::mixer::volume(ui, &mut a.volume, "Volume ke penonton"));
    row(ui, "Tunda suara", |ui| {
        ui.add(DragValue::new(&mut a.delay_ms).range(0..=5000).suffix(" ms"))
            .on_hover_text("Menyamakan suara dengan gambar kamera yang terlambat");
    });
    let mic = matches!(a.device, AudioDevice::Mic(_));
    row(ui, "Redam", |ui| {
        let near = mic && a.near_only;
        let choices = [
            (false, false, "Mati", "Suara diteruskan apa adanya."),
            (true, false, "Bising latar", "Membuang bunyi seperti kipas, AC, dan dengung. Suara orang lain tetap masuk."),
            (false, true, "Hanya suara dekat", "Membuang bising, dan suara orang lain yang lebih pelan daripada suara Anda."),
        ];
        for (noise, others, text, help) in choices {
            let on = near == others && (near || a.denoise == noise);
            if (mic || !others) && ui.selectable_label(on, text).on_hover_text(help).clicked() {
                (a.denoise, a.near_only) = (noise, others);
            }
        }
    });
    if mic && a.near_only {
        crate::near_voice::limit(app, ui, a);
    }
    if mic {
        ui.checkbox(&mut a.no_echo, "Redam gema dari speaker")
            .on_hover_text("Membuang suara komputer yang ikut tertangkap mikrofon. Tidak perlu bila memakai headphone.");
    }
    ui.checkbox(&mut a.mono, "Jadikan mono");
    if heard {
        note(ui, "Suara ini sudah terdengar di perangkat yang Anda pakai mendengarkan.");
    } else {
        ui.checkbox(&mut a.monitor, "Dengarkan di headphone");
        note(ui, "Pakai headphone, karena lewat speaker suaranya bisa mendengung.");
    }
    row(ui, "Dengarkan di", |ui| {
        crate::mixer::headphones(app, ui, &mut p.settings.headphones, 270.0);
    });
    row(ui, "Volume dengar", |ui| crate::mixer::listening_volume(app, ui, &mut p.settings.headphones_volume));
    if p.audio.len() > 1 {
        ui.add_space(6.0);
        if ui.button("Hapus kanal ini").clicked() {
            p.audio.retain(|a| a.id != id);
        }
    }
}

const SOUND: &[&str] = &["mp3", "wav", "ogg", "m4a", "flac", "opus"];

fn sounds(app: &mut App, ui: &mut Ui, p: &mut Project) -> Next {
    heading(ui, "Efek suara");
    if p.sounds.is_empty() {
        ui.label("Tambahkan berkas suara, lalu putar kapan saja saat LIVE.");
    }
    let mut gone = None;
    ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
        for s in &mut p.sounds {
            ui.horizontal(|ui| {
                if icons::tinted(ui, Icon::Play, "Putar", theme::ACCENT, false).clicked() {
                    app.engine.play_sound(&s.path, s.volume);
                }
                ui.add(TextEdit::singleline(&mut s.name).char_limit(30).desired_width(150.0));
                crate::mixer::volume(ui, &mut s.volume, "Volume efek ini");
                if icons::button(ui, Icon::Trash, "Hapus dari daftar").clicked() {
                    gone = Some(s.id);
                }
            });
        }
    });
    p.sounds.retain(|s| Some(s.id) != gone);
    ui.horizontal(|ui| {
        if icons::wide(ui, Icon::Plus, "Tambah suara", None, 0.0).clicked() {
            for path in rfd::FileDialog::new().add_filter("Suara", SOUND).pick_files().unwrap_or_default() {
                let id = p.new_id();
                let name = path.file_stem().map(|s| s.to_string_lossy().chars().take(30).collect()).unwrap_or_default();
                p.sounds.push(Sound { id, name, path, volume: 0.8 });
            }
        }
        if ui.button("Hentikan semua").clicked() {
            app.engine.mixer.stop_effects();
        }
    });
    ui.checkbox(&mut p.settings.hear_effects, "Putar juga di headphone saya");
    done(ui)
}

fn gifts(app: &App, ui: &mut Ui, p: &mut Project) -> Next {
    heading(ui, "Gift saya");
    ui.label("Atur gambar dan suara sendiri untuk gift tertentu. Nama harus sama dengan nama gift di TikTok.");
    let mut gone = None;
    ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
        for (n, g) in p.gifts.iter_mut().enumerate() {
            let row = ui.horizontal(|ui| {
                icons::gift(ui, &g.gift, 26.0);
                ui.add(TextEdit::singleline(&mut g.gift).hint_text("Nama gift").char_limit(60).desired_width(120.0));
                let mut choose = |label: &str, slot: &mut Option<std::path::PathBuf>, kind: &str, ext: &[&str]| {
                    let name = slot.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned());
                    if ui.add_sized([96.0, 28.0], egui::Button::new(name.unwrap_or_else(|| label.into())).truncate()).clicked() {
                        *slot = rfd::FileDialog::new().add_filter(kind, ext).pick_file();
                    }
                };
                choose("Gambar", &mut g.image, "Gambar", &["png", "jpg", "jpeg", "webp"]);
                choose("Suara", &mut g.sound, "Suara", SOUND);
                if icons::button(ui, Icon::Trash, "Hapus").clicked() {
                    gone = Some(n);
                }
            });
            if let Some(sound) = &g.sound {
                ui.horizontal(|ui| {
                    ui.add_space(row.response.rect.height() + 4.0);
                    if icons::button(ui, Icon::Play, "Dengarkan contohnya").clicked() {
                        app.engine.play_sound(sound, g.volume);
                    }
                    crate::mixer::volume(ui, &mut g.volume, "Volume suara gift ini");
                });
            }
        }
    });
    gone.map(|n| p.gifts.remove(n));
    if icons::wide(ui, Icon::Plus, "Tambah gift", None, 0.0).clicked() {
        p.gifts.push(GiftMedia { gift: String::new(), image: None, sound: None, volume: 1.0 });
    }
    note(ui, "Gift lain memakai gambar bawaan Zionly sesuai namanya, atau ikon kado bila belum ada gambarnya.");
    done(ui)
}

fn blocked(ui: &mut Ui, p: &mut Project, text: &mut String) -> Next {
    heading(ui, "Kata yang disembunyikan");
    ui.label("Satu kata atau frasa per baris.");
    ui.add(TextEdit::multiline(text).desired_rows(8).desired_width(f32::INFINITY));
    note(ui, "Chat yang memuatnya hilang dari panel dan overlay Zionly saja, tidak di TikTok.");
    match actions(ui, "Simpan", true, false) {
        (true, _) => {
            let words: Vec<String> = text.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect();
            p.settings.chat.blocked = words;
            Next::Close
        }
        (_, true) => Next::Close,
        _ => Next::Stay,
    }
}

fn summary(ui: &mut Ui, s: &Summary) -> Next {
    heading(ui, if s.error.is_some() { "LIVE terhenti" } else { "LIVE selesai" });
    if let Some(e) = &s.error {
        ui.add(egui::Label::new(RichText::new(e).color(theme::LIVE)).wrap());
        ui.add_space(6.0);
    }
    let t = s.totals;
    egui::Grid::new("ringkasan").num_columns(2).spacing([40.0, 8.0]).show(ui, |ui| {
        for (k, v) in [
            ("Durasi", zionly_media::sources::format_time(s.duration.as_secs())),
            ("Penonton terbanyak", group(t.peak as u64)),
            ("Suka", group(t.likes)),
            ("Pengikut baru", group(t.follows as u64)),
            ("Koin dari gift", group(t.diamonds)),
            ("Data terkirim", format!("{:.0} MB", s.sent_mb)),
            ("Frame hilang", group(s.dropped)),
        ] {
            ui.label(RichText::new(k).color(theme::MUTED));
            ui.label(RichText::new(v).font(theme::bold(14.0)));
            ui.end_row();
        }
    });
    if t.peak == 0 {
        note(ui, "Angka penonton dan gift hanya terisi bila chat tersambung selama LIVE.");
    }
    done(ui)
}

fn wizard(app: &mut App, ui: &mut Ui, p: &mut Project, w: &mut Wizard) -> Next {
    // Tinggi tetap, supaya tombolnya tidak berpindah antar langkah.
    ui.set_height(360.0);
    let titles = ["Apa yang akan Anda siarkan?", "Kamera dan mikrofon", "Kualitas"];
    ui.horizontal(|ui| {
        icons::logo(ui, 22.0);
        ui.label(RichText::new(format!("Langkah {} dari 3", w.step + 1)).color(theme::MUTED));
    });
    heading(ui, titles[w.step]);
    match w.step {
        0 => {
            ui.horizontal(|ui| {
                for (o, d, icon, n) in [
                    (Orientation::Portrait, false, Icon::Portrait, "Potret"),
                    (Orientation::Landscape, false, Icon::Landscape, "Lanskap"),
                    (Orientation::Portrait, true, Icon::Dual, "Dual"),
                ] {
                    let on = p.settings.dual == d && (d || p.orientation == o);
                    let fill = on.then_some((theme::ACCENT, theme::BASE));
                    if icons::wide(ui, icon, n, fill, 110.0).clicked() {
                        p.settings.dual = d;
                        p.orientation = o;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for t in Template::ALL {
                    if template_card(ui, t, p.orientation, w.template == Some(t)) {
                        w.template = Some(t);
                    }
                }
            });
        }
        1 => {
            let d = app.devices.lock().clone();
            let cameras = p
                .scene_mut()
                .items
                .iter_mut()
                .filter_map(|i| if let Kind::Camera { device, .. } = &mut i.kind { Some((i.id, device)) } else { None });
            let mut any = false;
            for (id, device) in cameras {
                any = true;
                row(ui, "Kamera", |ui| {
                    pick(ui, &format!("kamera{id}"), &d.cameras, device);
                });
            }
            if !any {
                note(ui, "Susunan ini tidak memakai kamera. Kamera bisa ditambahkan nanti dari daftar Sumber.");
            }
            let levels = app.engine.mixer.levels.lock().clone();
            for a in p.audio.iter_mut().filter(|a| matches!(a.device, AudioDevice::Mic(_))) {
                row(ui, "Mikrofon", |ui| {
                    ComboBox::from_id_salt(a.id).selected_text(device_name(&a.device, &d.audio)).width(270.0).truncate().show_ui(
                        ui,
                        |ui| {
                            for (dev, n) in d.audio.iter().filter(|x| matches!(x.0, AudioDevice::Mic(_))) {
                                ui.selectable_value(&mut a.device, dev.clone(), n);
                            }
                        },
                    );
                });
                let l = levels.get(&a.id).copied().unwrap_or(0.0);
                let ok = l > 0.01;
                ui.label(RichText::new(if ok { "Suara terdengar" } else { "Coba bicara untuk menguji mikrofon" }).color(if ok {
                    theme::OK
                } else {
                    theme::MUTED
                }));
                ui.checkbox(&mut a.denoise, "Redam bising latar");
            }
        }
        _ => {
            ui.label("Bitrate 4000 kbps butuh kecepatan unggah sekitar 7 Mbps. Jalankan uji untuk memastikan komputer ini sanggup.");
            quality(ui, p, false, &mut w.test);
        }
    }
    let mut next = Next::Stay;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Max), |ui| {
        let last = w.step == 2;
        let ready = w.step > 0 || w.template.is_some();
        if ui.add_enabled(ready, main_button(if last { "Mulai pakai" } else { "Lanjut" }, theme::ACCENT)).clicked() {
            if w.step == 0
                && let Some(t) = w.template
            {
                let items = t.build(p);
                let s = p.scene_mut();
                s.items = items;
                let (id, empty) = (s.id, t == Template::Empty);
                if !empty && let Some(s) = p.scenes.iter_mut().find(|s| s.id == id) {
                    s.name = t.name().into();
                }
                if let Some(n) = p.scenes.iter().position(|s| s.id != id && s.items.is_empty()) {
                    p.scenes[n].items = Template::Break.build(p);
                }
            }
            if last {
                next = Next::Close;
            }
            w.step = (w.step + 1).min(2);
        }
        if w.step > 0 && ui.button("Kembali").clicked() {
            w.step -= 1;
        }
        if ui.button("Lewati").clicked() {
            next = Next::Close;
        }
    });
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_canvas_gets_its_own_address() {
        let at = |key: &str| Address { server: "rtmp://a.b/c".into(), key: key.into() };
        let both = Credentials { main: at("potret"), landscape: Some(at("lanskap")) };
        let keys = |c: &Credentials, dual, o| {
            let (main, second) = by_canvas(c, dual, o);
            (main.key.clone(), second.map(|a| a.key.clone()))
        };
        assert_eq!(keys(&both, true, Orientation::Portrait), ("potret".into(), Some("lanskap".into())));
        assert_eq!(keys(&both, true, Orientation::Landscape), ("lanskap".into(), Some("potret".into())));
        assert_eq!(keys(&both, false, Orientation::Landscape), ("potret".into(), None));
        let one = Credentials { landscape: None, ..both };
        assert_eq!(keys(&one, true, Orientation::Landscape), ("potret".into(), None));
    }
}
