//! Panel LIVE: angka penonton, chat, gift, dan jendela mengambang.
use crate::app::App;
use crate::dialogs::Dialog;
use crate::icons::{self, Icon};
use crate::theme;
use eframe::egui::{self, Color32, RichText, ScrollArea, TextEdit, Ui, ViewportBuilder, ViewportCommand, ViewportId};
use zionly_domain::live::{Feed, FeedStatus, LiveEvent, Row};
use zionly_domain::model::*;
use zionly_media::widgets::group;
use zionly_tiktok::feed::{self, Source};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Filter {
    #[default]
    All,
    Chat,
    Gifts,
}

pub fn connect(app: &mut App, p: &Project) {
    let Some(user) = feed::normalize_user(&p.settings.chat.user) else {
        app.engine.feed.lock().status = FeedStatus::Failed("Nama pengguna TikTok belum benar".into());
        return;
    };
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
                });
            });
        }
        _ => {
            ui.label("Tampilkan chat dan gift dari LIVE Anda di sini.");
            let mut go = false;
            let size = [ui.available_width(), 30.0].into();
            ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                go = ui.button("Sambungkan").clicked();
                let r = ui.add(TextEdit::singleline(&mut c.user).hint_text("@namapengguna").desired_width(f32::INFINITY));
                go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut c.source, FeedKind::Page, "Halaman LIVE")
                    .on_hover_text("Membuka halaman LIVE publik di Chrome tanpa jendela. Tidak perlu akun atau API key.");
                ui.selectable_value(&mut c.source, FeedKind::Euler, "Euler Stream")
                    .on_hover_text("Layanan pihak ketiga, lebih ringan. Butuh API key dari eulerstream.com.");
            });
            if c.source == FeedKind::Euler {
                let r = ui.add(TextEdit::singleline(&mut app.api_key).password(true).hint_text("API key").desired_width(f32::INFINITY));
                if r.lost_focus()
                    && let Err(e) = crate::dialogs::save_api_key(&app.api_key)
                {
                    app.toast(format!("API key hanya diingat sampai aplikasi ditutup: {e}"), theme::ACCENT);
                }
            }
            ui.label(
                RichText::new(
                    "Sambungan ini tidak resmi. TikTok tidak menyediakan API publik untuk chat LIVE, jadi bisa berhenti sewaktu-waktu.",
                )
                .size(12.0)
                .color(theme::MUTED),
            );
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
        for (f, name) in [(Filter::All, "Semua"), (Filter::Chat, "Chat"), (Filter::Gifts, "Gift")] {
            ui.selectable_value(&mut app.filter, f, name);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            theme::stay_open_menu(ui, "Lainnya", |ui| {
                let c = &mut p.settings.chat;
                ui.checkbox(&mut c.show_joins, "Tampilkan yang bergabung");
                ui.checkbox(&mut c.show_likes, "Tampilkan suka");
                ui.add(egui::Slider::new(&mut c.font_size, 11.0..=24.0).max_decimals(0).text("Ukuran teks"));
                ui.separator();
                if ui.button("Kata yang disembunyikan").clicked() {
                    app.dialog = Some(Dialog::Blocked(p.settings.chat.blocked.join("\n")));
                    ui.close();
                }
                if ui.button("Gift saya").clicked() {
                    app.dialog = Some(Dialog::Gifts);
                    ui.close();
                }
                ui.menu_button("Kirim kejadian uji", |ui| {
                    ui.label(RichText::new("Untuk mencoba alert. Tidak masuk hitungan.").size(12.0).color(theme::MUTED));
                    let gift = |name: &str, count, each| LiveEvent::Gift {
                        user: "Penguji".into(),
                        name: name.into(),
                        count,
                        diamonds_each: each,
                        streak: String::new(),
                        finished: true,
                    };
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut app.test_gift)
                                .hint_text("Nama gift")
                                .desired_width(150.0)
                                .align(egui::Align2::LEFT_CENTER),
                        );
                        let name = app.test_gift.trim();
                        if ui.add_enabled(!name.is_empty(), egui::Button::new("Kirim gift")).clicked() {
                            app.engine.feed.lock().apply(gift(name, 5, 1), now_ms(), true);
                        }
                    });
                    for (label, e) in [
                        ("Pengikut baru", LiveEvent::Follow { user: "Penguji".into() }),
                        ("LIVE dibagikan", LiveEvent::Share { user: "Penguji".into() }),
                        ("Chat", LiveEvent::Chat { user: "Penguji".into(), text: "Halo, ini pesan uji".into() }),
                    ] {
                        if ui.button(label).clicked() {
                            app.engine.feed.lock().apply(e, now_ms(), true);
                        }
                    }
                });
            });
            if icons::toggle(ui, Icon::Popout, "Jendela chat mengambang", p.settings.chat.floating).clicked() {
                p.settings.chat.floating = !p.settings.chat.floating;
            }
        });
    });
    rows(ui, &app.engine.feed.lock(), &p.settings.chat, app.filter, "Chat akan muncul di sini setelah tersambung.");
}

fn wanted(r: &Row, c: &ChatPrefs, f: Filter) -> bool {
    match (&r.event, f) {
        (LiveEvent::Chat { .. }, f) => f != Filter::Gifts,
        (LiveEvent::Gift { .. }, f) => f != Filter::Chat,
        (_, Filter::Chat | Filter::Gifts) => false,
        (LiveEvent::Join { .. }, _) => c.show_joins,
        (LiveEvent::Like { .. }, _) => c.show_likes,
        _ => true,
    }
}

fn rows(ui: &mut Ui, feed: &Feed, c: &ChatPrefs, f: Filter, empty: &str) {
    ScrollArea::vertical().id_salt("chat").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let mut any = false;
        for r in feed.rows.iter().filter(|r| wanted(r, c, f)) {
            any = true;
            row(ui, r, c.font_size);
        }
        if !any {
            ui.label(RichText::new(empty).color(theme::MUTED));
        }
    });
}

fn row(ui: &mut Ui, r: &Row, size: f32) {
    let name = |u: &str, c: Color32| RichText::new(u).font(theme::bold(size)).color(c);
    let body = |t: String| RichText::new(t).size(size);
    if let LiveEvent::Gift { user, name: gift, count, diamonds_each, .. } = &r.event {
        egui::Frame::new().fill(theme::RAISED.gamma_multiply(0.85)).corner_radius(8).inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                icons::gift(ui, gift, size * 2.5);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(name(user, theme::ACCENT));
                        test_mark(ui, r);
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(gift).font(theme::bold(size)));
                        ui.label(RichText::new(format!("x{count}")).font(theme::bold(size + 2.0)).color(theme::ACCENT));
                        let coins = *count as u64 * *diamonds_each as u64;
                        if coins > 0 {
                            ui.label(RichText::new(format!("{} koin", group(coins))).size(size - 1.0).color(theme::MUTED));
                        }
                    });
                });
            });
        });
        return;
    }
    let (icon, user, text, color) = match &r.event {
        LiveEvent::Chat { user, text } => (None, user, text.clone(), theme::INFO),
        LiveEvent::Follow { user } => (Some(Icon::PersonPlus), user, "mulai mengikuti".into(), theme::OK),
        LiveEvent::Share { user } => (Some(Icon::Share), user, "membagikan LIVE".into(), theme::OK),
        LiveEvent::Like { user, count, .. } => (Some(Icon::Heart), user, format!("menyukai LIVE ({count})"), theme::MUTED),
        LiveEvent::Join { user } => (None, user, "bergabung".into(), theme::MUTED),
        _ => return,
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(i) = icon {
            icons::label(ui, i, size + 1.0, color);
        }
        ui.label(name(user, color));
        test_mark(ui, r);
        ui.label(body(text));
    });
}

fn test_mark(ui: &mut Ui, r: &Row) {
    if r.test {
        ui.label(RichText::new("uji").size(11.0).color(theme::MUTED));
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
    let mut closed_at = None;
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
            let bar = ui.horizontal(|ui| {
                icons::label(ui, Icon::Users, 15.0, theme::MUTED);
                ui.label(RichText::new(group(f.totals.viewers as u64)).font(theme::bold(13.0)));
                icons::label(ui, Icon::Coin, 15.0, theme::MUTED);
                ui.label(RichText::new(group(f.totals.diamonds)).font(theme::bold(13.0)));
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
                        ui.add(egui::Slider::new(&mut c.font_size, 11.0..=24.0).max_decimals(0).text("Teks"));
                        ui.checkbox(&mut c.float_on_top, "Selalu di atas");
                        ui.checkbox(&mut c.float_click_through, "Klik tembus ke game")
                            .on_hover_text("Matikan lagi dari Pengaturan di jendela utama");
                    });
                });
            });
            // Bilah atas menjadi pegangan untuk memindah jendela.
            let drag = ui.interact(
                bar.response.rect.with_max_x(bar.response.rect.right() - 90.0),
                ui.scope_id().with("geser"),
                egui::Sense::drag(),
            );
            if drag.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            rows(ui, &f, c, Filter::All, "Belum ada chat.");
        });
        if ctx.input(|i| i.viewport().close_requested()) {
            c.floating = false;
        }
        if !c.floating {
            closed_at = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min);
        }
    });
    app.float_at = closed_at.or(app.float_at);
}
