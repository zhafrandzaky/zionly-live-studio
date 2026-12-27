//! Batas "Hanya suara dekat": seberapa keras suara harus terdengar supaya dianggap milik pemakai mikrofon.
use crate::app::App;
use crate::theme;
use eframe::egui::{Id, Rect, RichText, Sense, Ui, Vec2, pos2, vec2};
use std::time::Duration;
use zionly_domain::model::{AudioInput, near_limit};
use zionly_media::near;

/// Batas terkeras yang bisa dipilih (dB). Lebih dari ini suara biasa pun ikut terpotong.
const LOUDEST: f32 = -10.0;
/// Lama mengukur (detik).
const LISTEN: f64 = 4.0;

/// Pengukuran suara yang sedang berjalan atau baru selesai.
#[derive(Clone)]
enum Measure {
    Listening { since: f64, levels: Vec<f32> },
    Done,
    TooQuiet,
}

pub fn limit(app: &App, ui: &mut Ui, a: &mut AudioInput) {
    let level = app.engine.mixer.voices.lock().get(&a.id).copied().unwrap_or(near::QUIETEST);
    let key = Id::unique(("ukur suara", a.id));
    let mut state = ui.data(|d| d.get_temp::<Measure>(key));
    let now = ui.input(|i| i.time);
    // Dialognya ditutup di tengah pengukuran, jadi catatannya tidak lengkap.
    if matches!(&state, Some(Measure::Listening { since, .. }) if now - since > LISTEN + 1.0) {
        state = None;
        ui.data_mut(|d| d.remove::<Measure>(key));
    }
    if let Some(Measure::Listening { since, levels }) = &mut state {
        levels.push(level);
        if now - *since > LISTEN {
            state = Some(match near::limit_for(levels) {
                Some(v) => {
                    a.near_limit = v.clamp(near::QUIETEST, LOUDEST);
                    Measure::Done
                }
                None => Measure::TooQuiet,
            });
        }
    }
    ui.add_space(4.0);
    bar(ui, level, &mut a.near_limit);
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 14.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new("lebih peka").size(12.0).color(theme::MUTED));
            ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                ui.label(RichText::new("lebih ketat").size(12.0).color(theme::MUTED));
            });
        });
    });
    let (text, color) = match &state {
        Some(Measure::Listening { since, .. }) => {
            let left = (LISTEN - (now - since)).ceil().max(1.0);
            (format!("Bicara seperti biasa, {left:.0} detik lagi"), theme::ACCENT)
        }
        Some(Measure::Done) => ("Batasnya sudah disesuaikan dengan suara Anda.".into(), theme::OK),
        Some(Measure::TooQuiet) => ("Suara Anda belum terdengar. Dekatkan mikrofon, lalu ukur lagi.".into(), theme::ACCENT),
        None if a.near_limit == near_limit() => ("Ukur dulu, lalu geser batasnya bila perlu.".into(), theme::MUTED),
        None => ("Ukur lagi bila mikrofonnya diganti.".into(), theme::MUTED),
    };
    ui.horizontal(|ui| {
        let listening = matches!(state, Some(Measure::Listening { .. }));
        if ui.add_enabled(!listening, eframe::egui::Button::new("Ukur suara saya")).clicked() {
            state = Some(Measure::Listening { since: now, levels: vec![] });
        }
        ui.label(RichText::new(text).size(12.5).color(color));
    });
    let help = "Geser ke kanan bila orang lain masih terdengar, ke kiri bila suara Anda terpotong. Orang yang bicara sekeras Anda tetap bisa masuk.";
    ui.add(eframe::egui::Label::new(RichText::new(help).size(12.5).color(theme::MUTED)).wrap());
    ui.add_space(4.0);
    if let Some(s) = state {
        ui.data_mut(|d| d.insert_temp(key, s));
    }
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

/// Kekuatan suara sekarang, dengan batas yang bisa digeser di atasnya.
fn bar(ui: &mut Ui, level: f32, limit: &mut f32) {
    let (r, grab) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click_and_drag());
    let span = LOUDEST - near::QUIETEST;
    if let Some(p) = grab.interact_pointer_pos() {
        *limit = (near::QUIETEST + (p.x - r.left()) / r.width() * span).round().clamp(near::QUIETEST, LOUDEST);
    }
    let x = |db: f32| r.left() + ((db - near::QUIETEST) / span).clamp(0.0, 1.0) * r.width();
    let track = Rect::from_center_size(r.center(), Vec2::new(r.width(), 8.0));
    let paint = ui.painter();
    paint.rect_filled(track, 4.0, theme::BASE);
    let heard = level >= *limit;
    if level > near::QUIETEST {
        let fill = Rect::from_min_max(track.min, pos2(x(level), track.max.y));
        paint.rect_filled(fill, 4.0, if heard { theme::OK } else { theme::MUTED });
    }
    let handle = Rect::from_center_size(pos2(x(*limit), r.center().y), Vec2::new(4.0, 20.0));
    paint.rect_filled(handle, 2.0, if grab.hovered() || grab.dragged() { theme::ACCENT } else { theme::TEXT });
    grab.on_hover_cursor(eframe::egui::CursorIcon::ResizeHorizontal).on_hover_text(if heard {
        "Suara diteruskan"
    } else {
        "Terlalu pelan, tidak diteruskan"
    });
}
