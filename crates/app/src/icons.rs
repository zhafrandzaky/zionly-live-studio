//! Ikon SVG asli Zionly dan tombol yang memakainya.
use crate::theme;
use eframe::egui::{self, Color32, ColorImage, Rect, Response, Role, Sense, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo};
use std::collections::HashMap;
use std::sync::Arc;
use zionly_media::gifts;

macro_rules! icons {
    ($($id:ident = $file:literal),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Icon { $($id),* }
        impl Icon {
            fn svg(self) -> &'static [u8] {
                match self { $(Icon::$id => include_bytes!(concat!("../../../assets/icons/", $file, ".svg"))),* }
            }
            #[cfg(test)]
            const ALL: &'static [Icon] = &[$(Icon::$id),*];
        }
    };
}

icons! {
    Mic = "mic", MicOff = "mic-off", Speaker = "speaker", SpeakerOff = "speaker-off", Headphones = "headphones",
    Camera = "camera", Screen = "screen", Window = "window", Image = "image", Film = "film", Text = "text",
    Palette = "palette", Globe = "globe", Timer = "timer", Clock = "clock", Target = "target", Alert = "alert",
    Chat = "chat", Trophy = "trophy", Poll = "poll", Plus = "plus", Close = "close", Trash = "trash",
    Eye = "eye", EyeOff = "eye-off", Lock = "lock", Unlock = "unlock", Sliders = "sliders", Record = "record",
    Stop = "stop", Live = "live", Heart = "heart", PersonPlus = "person-plus", Users = "users", Share = "share",
    Coin = "coin", Popout = "popout", Wave = "wave", Portrait = "portrait", Landscape = "landscape", Dual = "dual",
    Fit = "fit", Fill = "fill", Flip = "flip", Warning = "warning", Undo = "undo", Redo = "redo", Key = "key", Play = "play",
    Replay = "replay", Plug = "plug", Phone = "phone", Cast = "cast", Network = "network", Focus = "focus", CameraOut = "camera-out", Loop = "loop", Download = "download", Up = "up", Down = "down",
}

#[derive(Clone, Default)]
struct Cache(Arc<parking_lot::Mutex<HashMap<String, TextureHandle>>>);

fn texture(ctx: &egui::Context, key: String, draw: impl FnOnce() -> Option<zionly_media::frame::Frame>) -> Option<TextureHandle> {
    let cache = ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(egui::Id::NULL).clone());
    if let Some(t) = cache.0.lock().get(&key) {
        return Some(t.clone());
    }
    let f = draw()?;
    let t = ctx.load_texture(&key, ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.data), TextureOptions::LINEAR);
    cache.0.lock().insert(key, t.clone());
    Some(t)
}

pub const UV: Rect = Rect { min: egui::Pos2::ZERO, max: egui::pos2(1.0, 1.0) };

fn pixels(ui: &Ui, size: f32) -> u32 {
    (size * ui.ctx().pixels_per_point()).round().clamp(8.0, 256.0) as u32
}

pub fn paint(ui: &Ui, icon: Icon, rect: Rect, color: Color32) {
    let px = pixels(ui, rect.width());
    if let Some(t) = texture(ui.ctx(), format!("ikon {icon:?} {px}"), || gifts::render_svg(icon.svg(), px)) {
        ui.painter().image(t.id(), rect, UV, color);
    }
}

/// Ikon sebaris dengan teks.
pub fn label(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint(ui, icon, r, color);
    resp
}

/// Gambar gift berdasarkan nama aslinya.
pub fn gift(ui: &mut Ui, name: &str, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_gift(ui, name, r);
}

pub fn paint_gift(ui: &Ui, name: &str, r: Rect) {
    let px = pixels(ui, r.width());
    let art = gifts::art(name);
    if let Some(t) = texture(ui.ctx(), format!("gift {art:?} {px}"), || art.draw(px)) {
        ui.painter().image(t.id(), r, UV, Color32::WHITE);
    }
}

/// Tombol ikon yang membuka menu. Menunya tetap terbuka sampai diklik di luar.
/// `on` menandai bahwa yang diatur menu ini sedang aktif.
pub fn menu(ui: &mut Ui, icon: Icon, tip: &str, on: bool, body: impl FnOnce(&mut Ui)) {
    let resp = toggle(ui, icon, tip, on);
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(270.0);
        ui.spacing_mut().button_padding = egui::vec2(9.0, 5.0);
        // Setinggi ruang yang ada, supaya jarang perlu digulir.
        let room = (ui.ctx().content_rect().bottom() - ui.cursor().top() - 24.0).max(240.0);
        egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).show(ui, |ui| {
            // Menu bawaan meratakan teks kiri dan kanan, yang membuat jarak antar kata renggang.
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), body);
        });
    });
}

/// Tombol ikon persegi. `tip` juga menjadi nama untuk pembaca layar.
pub fn button(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    tinted(ui, icon, tip, theme::TEXT, false)
}

pub fn toggle(ui: &mut Ui, icon: Icon, tip: &str, on: bool) -> Response {
    tinted(ui, icon, tip, if on { theme::ACCENT } else { theme::TEXT }, on)
}

pub fn tinted(ui: &mut Ui, icon: Icon, tip: &str, color: Color32, selected: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, tip));
    let fill = match (resp.hovered(), selected) {
        (true, _) => theme::HOVER,
        (_, true) => theme::RAISED,
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(r, 7.0, fill);
    if resp.has_focus() {
        ui.painter().rect_stroke(r, 7.0, (1.5, theme::ACCENT), egui::StrokeKind::Inside);
    }
    paint(ui, icon, r.shrink(5.0), if enabled { color } else { color.gamma_multiply(0.4) });
    resp.on_hover_text(tip)
}

/// Tombol dengan ikon dan tulisan. `fill` = (latar, tulisan), atau `None` untuk tombol biasa.
pub fn wide(ui: &mut Ui, icon: Icon, text: &str, fill: Option<(Color32, Color32)>, min_w: f32) -> Response {
    let font = if fill.is_some() { theme::bold(14.0) } else { egui::FontId::proportional(14.0) };
    let (bg, fg) = fill.unwrap_or((theme::RAISED, theme::TEXT));
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let size = Vec2::new((galley.size().x + 46.0).max(min_w), 34.0);
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    let k = if enabled { 1.0 } else { 0.4 };
    let bg = if resp.hovered() { bg.lerp_to_gamma(Color32::WHITE, 0.1) } else { bg };
    ui.painter().rect_filled(r, 8.0, bg.gamma_multiply(k));
    if resp.has_focus() {
        ui.painter().rect_stroke(r, 8.0, (1.5, theme::TEXT), egui::StrokeKind::Inside);
    }
    let x = r.center().x - (galley.size().x + 24.0) / 2.0;
    paint(ui, icon, Rect::from_center_size(egui::pos2(x + 8.0, r.center().y), Vec2::splat(17.0)), fg.gamma_multiply(k));
    ui.painter().galley(egui::pos2(x + 24.0, r.center().y - galley.size().y / 2.0), galley, fg);
    resp
}

pub fn logo(ui: &mut Ui, size: f32) {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Zionly Live Studio"));
    resp.on_hover_text(concat!("Zionly Live Studio ", env!("CARGO_PKG_VERSION")));
    let r = r.expand(size * 0.14);
    let px = pixels(ui, r.width());
    if let Some(t) = texture(ui.ctx(), format!("logo {px}"), || gifts::render_svg(include_bytes!("../../../assets/brand/mark.svg"), px)) {
        ui.painter().image(t.id(), r, UV, Color32::WHITE);
    }
}

pub fn app_icon() -> egui::IconData {
    let f = gifts::render_svg(include_bytes!("../../../assets/brand/icon.svg"), 128);
    f.map_or_else(egui::IconData::default, |f| egui::IconData { width: 128, height: 128, rgba: f.data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws() {
        for i in Icon::ALL {
            let f = gifts::render_svg(i.svg(), 48).unwrap_or_else(|| panic!("{i:?}"));
            assert!(f.data.chunks(4).any(|p| p[3] > 200), "{i:?}");
        }
    }
}
