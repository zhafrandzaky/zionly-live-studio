//! Warna, huruf, dan ukuran. Nilainya dijelaskan di DESIGN.md.
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle, Vec2};
use eframe::egui::{
    PopupCloseBehavior,
    containers::menu::{MenuButton, MenuConfig},
};
use std::sync::Arc;

pub const BASE: Color32 = Color32::from_rgb(18, 23, 27);
pub const PANEL: Color32 = Color32::from_rgb(25, 32, 38);
pub const RAISED: Color32 = Color32::from_rgb(35, 44, 51);
pub const HOVER: Color32 = Color32::from_rgb(46, 57, 65);
pub const TRACK: Color32 = Color32::from_rgb(70, 85, 95);
pub const LINE: Color32 = Color32::from_rgb(45, 56, 64);
pub const TEXT: Color32 = Color32::from_rgb(233, 238, 240);
/// Kejadian yang kurang penting daripada chat, tetapi tetap harus terbaca di jendela tembus pandang.
pub const SOFT: Color32 = Color32::from_rgb(200, 210, 215);
pub const MUTED: Color32 = Color32::from_rgb(154, 170, 179);
pub const ACCENT: Color32 = Color32::from_rgb(242, 177, 56);
pub const LIVE: Color32 = Color32::from_rgb(255, 91, 69);
pub const OK: Color32 = Color32::from_rgb(79, 195, 138);
pub const INFO: Color32 = Color32::from_rgb(93, 177, 224);

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("tebal".into()))
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, weight) in [("jakarta", 500.0), ("jakarta-tebal", 700.0)] {
        let mut data = FontData::from_static(zionly_media::text::UI_FONT);
        data.tweak.coords.push(b"wght", weight);
        fonts.font_data.insert(name.into(), Arc::new(data));
    }
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, first) in [(FontFamily::Proportional, "jakarta"), (FontFamily::Name("tebal".into()), "jakarta-tebal")] {
        let list = std::iter::once(first.to_owned()).chain(fallback.iter().cloned()).collect();
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(style);
}

fn style(s: &mut egui::Style) {
    s.text_styles = [
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Heading, bold(18.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    s.spacing.item_spacing = Vec2::new(8.0, 8.0);
    s.spacing.button_padding = Vec2::new(10.0, 6.0);
    s.spacing.interact_size.y = 28.0;
    s.spacing.window_margin = Margin::same(18);
    s.spacing.slider_width = 130.0;
    // Gagang gulir tetap terlihat, supaya jelas masih ada isi di bawah.
    s.spacing.scroll.dormant_handle_opacity = 0.5;
    s.spacing.scroll.floating_allocated_width = 10.0;
    let v = &mut s.visuals;
    v.slider_trailing_fill = true;
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = BASE;
    v.faint_bg_color = RAISED;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = INFO;
    v.warn_fg_color = ACCENT;
    v.error_fg_color = LIVE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    let w = &mut v.widgets;
    for (w, fill) in [(&mut w.inactive, RAISED), (&mut w.hovered, HOVER), (&mut w.active, HOVER), (&mut w.open, HOVER)] {
        // `bg_fill` dipakai rel slider dan kotak centang, jadi harus terlihat di atas RAISED.
        w.bg_fill = TRACK;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.2, TEXT);
        w.corner_radius = CornerRadius::same(7);
        w.expansion = 0.0;
    }
    // Fokus papan ketik harus terlihat.
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, MUTED);
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
}

/// egui hanya melihat klik di jendelanya sendiri, jadi klik di jendela atau aplikasi lain dikenali dari hilangnya fokus.
pub fn close_menus_when_left(ctx: &egui::Context) {
    let left = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false))));
    if left && egui::Popup::is_any_open(ctx) {
        egui::Popup::close_all(ctx);
    }
}

/// Menu yang tetap terbuka saat isinya diklik, supaya slider dan centang bisa diatur berturut-turut.
/// Tombol yang harus menutup menu memanggil `ui.close()`.
pub fn stay_open_menu(ui: &mut egui::Ui, label: &str, body: impl FnOnce(&mut egui::Ui)) {
    let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    MenuButton::new(label).config(config).ui(ui, body);
}

/// Menu yang terbuka lewat klik kiri maupun kanan, di tempat kursor. Tetap terbuka sampai diklik di luar,
/// jadi isinya yang memanggil `ui.close()`.
pub fn click_menu(resp: &egui::Response, body: impl FnOnce(&mut egui::Ui)) {
    let open = (resp.clicked() || resp.secondary_clicked()).then_some(egui::SetOpenCommand::Bool(true));
    egui::Popup::context_menu(resp)
        .open_memory(open)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        // Saat isinya memanjang, menu cukup bergeser secukupnya, bukan berpindah ke sisi lain kursor.
        .align_alternatives(&[])
        .show(body);
}

/// Menu klik kanan yang tetap terbuka saat isinya diklik, supaya nama di dalamnya bisa diketik.
pub fn stay_open_context_menu(resp: &egui::Response, body: impl FnOnce(&mut egui::Ui)) {
    egui::Popup::context_menu(resp).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(body);
}
