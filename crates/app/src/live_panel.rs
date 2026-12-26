//! Panel LIVE: angka penonton, chat, gift, dan jendela mengambang.
use crate::app::App;
use crate::chat_view::{self, Skin};
use crate::dialogs::Dialog;
use crate::icons::{self, Icon};
use crate::moderation::{self, Now};
use crate::theme;
use eframe::egui::{self, RichText, TextEdit, Ui, ViewportBuilder, ViewportCommand, ViewportId};
use zionly_domain::live::{Feed, FeedStatus, LiveEvent};
use zionly_domain::model::*;
use zionly_media::widgets::group;
use zionly_tiktok::feed::{self, Source};

pub fn connect(app: &mut App, p: &Project) {
    let Some(user) = feed::normalize_user(&p.settings.chat.user) else {
        app.engine.feed.lock().status = FeedStatus::Failed("Nama pengguna TikTok belum benar".into());
        return;
    };
    if p.settings.chat.source == FeedKind::Euler && app.api_key.trim().is_empty() {
        app.engine.feed.lock().status =
            FeedStatus::Failed("Isi API key Euler Stream dulu lewat ikon steker di sebelah tombol Sambungkan".into());
        return;
    }
    let source = match p.settings.chat.source {
        FeedKind::Page => Source::Page,
        FeedKind::Euler => Source::Euler { api_key: app.api_key.clone() },
    };
    app.engine.feed.lock().reset();
    app.feed = Some(feed::connect(source, user, app.engine.feed.clone()));
}

pub fn disconnect(app: &mut App) {
    app.feed = None;
    app.engine.feed.lock().status = FeedStatus::Off;
}

fn totals(ui: &mut Ui, f: &Feed) {
    let t = f.totals;
    ui.columns(4, |c| {
        for (ui, (icon, n, tip)) in c.iter_mut().zip([
            (Icon::Users, t.viewers as u64, "Penonton saat ini"),
            (Icon::Heart, t.likes, "Suka"),
            (Icon::PersonPlus, t.follows as u64, "Pengikut baru"),
            (Icon::Coin, t.diamonds, "Koin dari gift"),
        ]) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                icons::label(ui, icon, 16.0, theme::MUTED);
                ui.label(RichText::new(group(n)).font(theme::bold(14.0)));
            })
            .response
            .on_hover_text(tip);
        }
    });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::bold(13.0)));
}

/// Tombol di dalam menu, dengan alas supaya tidak terbaca sebagai pilihan menu.
fn raised(text: &str) -> egui::Button<'_> {
    egui::Button::new(text).fill(theme::RAISED)
}

fn hint(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(theme::MUTED)).wrap());
}

const CONNECTION_TIP: &str = "Pengaturan sambungan: cara membaca chat LIVE";

/// Cara membaca chat dan gift, beserta penjelasannya.
fn connection(app: &mut App, ui: &mut Ui, c: &mut ChatPrefs) {
    heading(ui, "Cara menyambung");
    let idle = matches!(app.engine.feed.lock().status, FeedStatus::Off | FeedStatus::Failed(_));
    ui.add_enabled_ui(idle, |ui| {
        ui.radio_value(&mut c.source, FeedKind::Page, "Otomatis (disarankan)");
        hint(ui, "Membaca halaman LIVE publik Anda lewat Chrome di latar. Tanpa akun atau API key.");
        ui.radio_value(&mut c.source, FeedKind::Euler, "Lewat Euler Stream (butuh API key)");
        hint(ui, "Lebih ringan, tetapi datanya melewati server pihak ketiga.");
        if c.source == FeedKind::Euler {
            let r = ui.add(
                TextEdit::singleline(&mut app.api_key)
                    .password(true)
                    .hint_text("API key dari eulerstream.com")
                    .desired_width(f32::INFINITY),
            );
            if r.lost_focus()
                && let Err(e) = crate::dialogs::save_api_key(&app.api_key)
            {
                app.toast(format!("API key hanya diingat sampai aplikasi ditutup: {e}"), theme::ACCENT);
            }
        }
    });
    hint(ui, "Keduanya tidak resmi, karena TikTok tidak menyediakan API publik untuk chat LIVE. Sambungan bisa berhenti sewaktu-waktu.");
    if !idle {
        hint(ui, "Putuskan dulu untuk mengganti cara menyambung.");
    }
}

/// Menu di sebelah tombol jendela mengambang: isi chat, lalu tombol uji yang terpisah.
fn options(app: &mut App, ui: &mut Ui, p: &mut Project) {
    heading(ui, "Yang ditampilkan");
    chat_view::content_options(ui, &mut p.settings.chat);
    ui.separator();
    if ui.button("Kata yang disembunyikan").clicked() {
        app.dialog = Some(Dialog::Blocked(p.settings.chat.blocked.join("\n")));
        ui.close();
    }
    if ui.button("Gift saya").clicked() {
        app.dialog = Some(Dialog::Gifts);
        ui.close();
    }
    ui.separator();
    heading(ui, "Coba alert");
    hint(ui, "Melihat contoh alert, chat, dan gift tanpa harus LIVE. Ditandai \"uji\" dan tidak masuk hitungan.");
    if app.cast.on_air() {
        ui.add(
            egui::Label::new(
                RichText::new("Anda sedang LIVE. Penonton ikut melihat contoh ini di alert dan kotak chat.").color(theme::ACCENT),
            )
            .wrap(),
        );
    }
    let gift = |user: &str, name: &str, count, each| LiveEvent::Gift {
        user: user.into(),
        name: name.into(),
        count,
        diamonds_each: each,
        streak: String::new(),
        finished: true,
    };
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.test_gift).hint_text("Nama gift").desired_width(120.0).align(egui::Align2::LEFT_CENTER));
        ui.add(egui::DragValue::new(&mut app.test_coins).range(1..=50_000).suffix(" koin")).on_hover_text("Nilai satu gift");
        let name = app.test_gift.trim();
        if ui.add_enabled(!name.is_empty(), raised("Kirim")).clicked() {
            app.engine.feed.lock().apply(gift("Penguji", name, 1, app.test_coins), now_ms(), true);
        }
    });
    if ui
        .add(raised("Isi contoh percakapan"))
        .on_hover_text("Beberapa chat, gift, dan pengikut sekaligus untuk mengatur tampilan")
        .clicked()
    {
        let chat = |user: &str, text: &str| LiveEvent::Chat { user: user.into(), text: text.into() };
        let mut feed = app.engine.feed.lock();
        for e in [
            chat("Rani", "Halo semuanya, baru bisa gabung"),
            gift("Budi", "Rose", 5, 1),
            LiveEvent::Follow { user: "Sari".into() },
            chat("Dimas", "Main map yang tadi lagi dong, seru banget lihat strateginya"),
            chat("Lina", "Suaranya jelas"),
            gift("Rani", "Doughnut", 1, 30),
            LiveEvent::Like { user: "Yoga".into(), count: 45, total: None },
            gift("Lina", "Lion", 1, 29_999),
            chat("Budi", "Wah, Lion!"),
            LiveEvent::Share { user: "Dimas".into() },
            gift("Yoga", "Finger Heart", 3, 5),
            chat("Sari", "Mulai jam berapa besok?"),
        ] {
            feed.apply(e, now_ms(), true);
        }
    }
    ui.horizontal(|ui| {
        for (label, e) in [
            ("Chat", LiveEvent::Chat { user: "Penguji".into(), text: "Halo, ini pesan uji".into() }),
            ("Pengikut", LiveEvent::Follow { user: "Penguji".into() }),
            ("Dibagikan", LiveEvent::Share { user: "Penguji".into() }),
        ] {
            if ui.add(raised(label)).clicked() {
                app.engine.feed.lock().apply(e, now_ms(), true);
            }
        }
    });
}

pub fn show(app: &mut App, ui: &mut Ui, p: &mut Project) {
    let status = app.engine.feed.lock().status.clone();
    let c = &mut p.settings.chat;
    match &status {
        FeedStatus::Connected | FeedStatus::Connecting => {
            ui.horizontal(|ui| {
                let (color, text) = if status == FeedStatus::Connected { (theme::OK, "Tersambung") } else { (theme::ACCENT, "Menyambung") };
                icons::label(ui, Icon::Live, 16.0, color);
                ui.add(
                    egui::Label::new(RichText::new(format!("{text} @{}", c.user.trim_start_matches('@'))).color(theme::MUTED)).truncate(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Putuskan").clicked() {
                        disconnect(app);
                    }
                    icons::menu(ui, Icon::Plug, CONNECTION_TIP, false, |ui| connection(app, ui, c));
                });
            });
        }
        _ => {
            ui.label("Tampilkan chat dan gift dari LIVE Anda di sini.");
            let mut go = false;
            let size = [ui.available_width(), 30.0].into();
            ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                go = ui.button("Sambungkan").clicked();
                icons::menu(ui, Icon::Plug, CONNECTION_TIP, false, |ui| connection(app, ui, c));
                let r = ui.add(TextEdit::singleline(&mut c.user).hint_text("@namapengguna").desired_width(f32::INFINITY));
                go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            if let FeedStatus::Failed(e) = &status {
                ui.add(egui::Label::new(RichText::new(e).color(theme::LIVE)).wrap());
            }
            if go {
                connect(app, p);
            }
        }
    }
    ui.add_space(2.0);
    totals(ui, &app.engine.feed.lock());
    ui.separator();
    ui.horizontal(|ui| {
        // Cukup rapat untuk empat ikon pada panel tersempit.
        ui.spacing_mut().item_spacing.x = 3.0;
        for (f, name) in [(None, "Semua"), (Some(Lane::Chat), "Chat"), (Some(Lane::Gifts), "Gift")] {
            ui.selectable_value(&mut app.filter, f, name);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::toggle(ui, Icon::Popout, "Jendela chat mengambang", p.settings.chat.floating).clicked() {
                p.settings.chat.floating = !p.settings.chat.floating;
            }
            icons::menu(ui, Icon::Sliders, "Pengaturan chat: isi yang tampil dan Coba alert", false, |ui| options(app, ui, p));
            if icons::toggle(ui, Icon::Users, "Kelola penonton: dibisukan, diblokir, dan moderator", app.people.open).clicked() {
                app.people.open = !app.people.open;
            }
            moderation::badge(app, ui, &p.settings.chat.user);
        });
    });
    let c = &p.settings.chat;
    let skin = Skin { size: c.font_size, big_gift: c.big_gift, see_through: None };
    let wish = chat_view::tab(ui, &app.engine.feed.lock(), c, app.filter, skin, &Now::of(app, &c.records));
    if let Some(w) = wish {
        moderation::act(app, p, w);
    }
}

const FLOAT_SIZE: egui::Vec2 = egui::vec2(320.0, 460.0);

/// Jendela terpisah yang bisa ditaruh di atas game.
pub fn floating(app: &mut App, ctx: &egui::Context, p: &mut Project) {
    let id = ViewportId::from_hash_of("chat-mengambang");
    if app.float_at.is_none() {
        // Di atas pratinjau, bukan di pojok pilihan sistem yang bisa menutupi daftar sumber. Wayland tidak memberi letak jendela.
        app.float_at = ctx.input(|i| i.viewport().outer_rect).map(|r| r.right_top() + egui::vec2(-FLOAT_SIZE.x - 360.0, 130.0));
    }
    let start = app.float_at;
    let (mut closed_at, mut wish) = (None, None);
    let c = &mut p.settings.chat;
    let level = if c.float_on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
    let mut builder = ViewportBuilder::default()
        .with_title("Chat Zionly")
        .with_app_id("id.zionly.LiveStudio")
        .with_inner_size(FLOAT_SIZE)
        .with_min_inner_size([220.0, 200.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_window_level(level)
        .with_mouse_passthrough(c.float_click_through);
    if let Some(at) = start {
        builder = builder.with_position(at);
    }
    let feed = app.engine.feed.clone();
    ctx.show_viewport_immediate(id, builder, |ui, _| {
        let ctx = ui.ctx().clone();
        let fill = theme::BASE.gamma_multiply(c.float_opacity);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(fill).corner_radius(10).inner_margin(10)).show(ui, |ui| {
            let f = feed.lock();
            let skin = Skin { size: c.font_size, big_gift: c.big_gift, see_through: Some(c.float_opacity) };
            let bar = egui::Frame::new().fill(skin.backing()).corner_radius(6).inner_margin(2).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::button(ui, Icon::Close, "Kembalikan ke jendela utama").clicked() {
                            c.floating = false;
                        }
                        theme::stay_open_menu(ui, "Atur", |ui| {
                            ui.add(
                                egui::Slider::new(&mut c.float_opacity, 0.0..=1.0)
                                    .text("Latar")
                                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                            );
                            chat_view::layout_options(ui, &mut c.float_layout);
                            ui.separator();
                            ui.checkbox(&mut c.float_on_top, "Selalu di atas");
                            ui.checkbox(&mut c.float_click_through, "Klik tembus ke game")
                                .on_hover_text("Matikan lagi dari Pengaturan di jendela utama");
                        });
                        moderation::badge(app, ui, &c.user);
                        let grip = ui.available_rect_before_wrap();
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| match app.people.notice() {
                            // Kabar singkat menggantikan angka sebentar, supaya chat tidak tergeser.
                            Some((text, color)) => {
                                ui.add(egui::Label::new(RichText::new(text).font(theme::bold(13.0)).color(color)).truncate());
                            }
                            None => {
                                for (icon, n) in [(Icon::Users, f.totals.viewers as u64), (Icon::Coin, f.totals.diamonds)] {
                                    icons::label(ui, icon, 15.0, theme::MUTED);
                                    ui.label(RichText::new(group(n)).font(theme::bold(13.0)));
                                }
                            }
                        });
                        grip
                    })
                    .inner
                })
                .inner
            });
            // Bilah atas menjadi pegangan untuk memindah jendela.
            let drag = ui.interact(bar.response.rect.with_max_x(bar.inner.right()), ui.scope_id().with("geser"), egui::Sense::drag());
            if drag.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            let mut layout = c.float_layout.clone();
            wish = chat_view::arranged(ui, &f, c, &mut layout, skin, &Now::of(app, &c.records));
            c.float_layout = layout;
        });
        if ctx.input(|i| i.viewport().close_requested()) {
            c.floating = false;
        }
        if !c.floating {
            closed_at = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min);
        }
    });
    app.float_at = closed_at.or(app.float_at);
    if let Some(w) = wish {
        moderation::act(app, p, w);
    }
}
