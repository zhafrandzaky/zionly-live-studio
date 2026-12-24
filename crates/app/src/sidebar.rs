//! Daftar adegan dan sumber di sisi kiri.
use crate::app::App;
use crate::dialogs::Dialog;
use crate::icons::{self, Icon};
use crate::{templates, theme};
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, ScrollArea, Sense, Ui, Vec2};
use zionly_domain::model::*;

/// Judul dengan tombol tambah di kanan. `more` menggambar tombol lain di kirinya.
fn header(ui: &mut Ui, title: &str, add: &str, more: impl FnOnce(&mut Ui)) -> bool {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(theme::bold(14.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let add = icons::button(ui, Icon::Plus, add).clicked();
            more(ui);
            add
        })
        .inner
    })
    .inner
}

/// Ganti adegan otomatis: seberapa lama dan adegan mana saja.
fn rotation(ui: &mut Ui, p: &mut Project) {
    let r = &mut p.settings.rotation;
    icons::menu(ui, Icon::Loop, "Ganti adegan otomatis", r.on, |ui| {
        ui.checkbox(&mut r.on, "Ganti adegan otomatis");
        ui.horizontal(|ui| {
            ui.label("Setiap");
            ui.add(egui::DragValue::new(&mut r.secs).range(3..=3600).suffix(" detik"));
        });
        ui.separator();
        ui.label(RichText::new("Adegan yang ikut").font(theme::bold(13.5)));
        for s in &p.scenes {
            let mut on = !r.skip.contains(&s.id);
            if ui.checkbox(&mut on, &s.name).changed() {
                r.skip.retain(|id| *id != s.id);
                if !on {
                    r.skip.push(s.id);
                }
            }
        }
    });
}

pub fn show(app: &mut App, ui: &mut Ui, p: &mut Project) {
    if header(ui, "Adegan", "Tambah adegan", |ui| rotation(ui, p)) {
        app.dialog = Some(Dialog::NewScene);
    }
    let h = (ui.available_height() * 0.42).max(150.0);
    ScrollArea::vertical()
        .id_salt("adegan")
        .max_height(h)
        .min_scrolled_height(h)
        .auto_shrink([false, false])
        .show(ui, |ui| scenes(app, ui, p));
    ui.separator();
    if header(ui, "Sumber", "Tambah sumber", |_| ()) {
        app.refresh_devices();
        app.dialog = Some(Dialog::AddSource);
    }
    if p.scene().items.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new("Adegan ini masih kosong. Tambahkan kamera, layar, atau widget untuk memulai.").color(theme::MUTED));
        ui.add_space(4.0);
        if icons::wide(ui, Icon::Plus, "Tambah sumber", None, ui.available_width()).clicked() {
            app.refresh_devices();
            app.dialog = Some(Dialog::AddSource);
        }
        return;
    }
    ScrollArea::vertical().id_salt("sumber").auto_shrink([false, false]).show(ui, |ui| sources(app, ui, p));
}

fn scenes(app: &mut App, ui: &mut Ui, p: &mut Project) {
    enum Do {
        Delete(usize),
        Duplicate(usize),
        Move(usize, usize),
        Rename(Id, String),
    }
    let mut todo = None;
    let count = p.scenes.len();
    let thumbs = app.engine.thumbs.lock().clone();
    for (n, s) in p.scenes.clone().into_iter().enumerate() {
        let on = s.id == p.active;
        let (r, resp) = ui.allocate_exact_size(Vec2::new((ui.available_width() - 6.0).max(80.0), 52.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &s.name));
        let fill = if on {
            theme::RAISED
        } else if resp.hovered() {
            theme::HOVER
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(r, 8.0, fill);
        if on {
            ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(3.0, r.height())), 2.0, theme::ACCENT);
        }
        let frame = Rect::from_min_size(r.min + Vec2::new(10.0, 6.0), Vec2::new(62.0, 40.0));
        ui.painter().rect_filled(frame, 4.0, theme::BASE);
        if let Some(t) = thumbs.get(&s.id) {
            let tex = app.preview.thumb(ui.ctx(), s.id, t);
            let k = (frame.width() / t.w as f32).min(frame.height() / t.h as f32);
            let at = Rect::from_center_size(frame.center(), Vec2::new(t.w as f32, t.h as f32) * k);
            ui.painter().image(tex, at, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        let text = Rect::from_min_max(frame.right_top() + Vec2::new(10.0, 0.0), r.right_bottom() - Vec2::new(30.0, 6.0));
        let clip = ui.painter().with_clip_rect(text);
        let font = if on { theme::bold(14.0) } else { egui::FontId::proportional(14.0) };
        clip.text(text.left_center(), egui::Align2::LEFT_CENTER, &s.name, font, theme::TEXT);
        if n < 9 {
            ui.painter().text(
                r.right_center() - Vec2::new(12.0, 0.0),
                egui::Align2::CENTER_CENTER,
                (n + 1).to_string(),
                egui::FontId::proportional(12.0),
                theme::MUTED,
            );
        }
        if resp.clicked() {
            p.active = s.id;
            app.selected = None;
        }
        theme::stay_open_context_menu(&resp, |ui| {
            let mut name = s.name.clone();
            if ui.add(egui::TextEdit::singleline(&mut name).char_limit(40)).changed() {
                todo = Some(Do::Rename(s.id, name));
            }
            if ui.button("Gandakan").clicked() {
                todo = Some(Do::Duplicate(n));
                ui.close();
            }
            if n > 0 && ui.button("Naikkan").clicked() {
                todo = Some(Do::Move(n, n - 1));
                ui.close();
            }
            if n + 1 < count && ui.button("Turunkan").clicked() {
                todo = Some(Do::Move(n, n + 1));
                ui.close();
            }
            if count > 1 && ui.button("Hapus adegan").clicked() {
                todo = Some(Do::Delete(n));
                ui.close();
            }
        });
    }
    match todo {
        Some(Do::Delete(n)) => {
            let gone = p.scenes.remove(n);
            if gone.id == p.active {
                p.active = p.scenes[n.min(p.scenes.len() - 1)].id;
            }
            app.toast(format!("Adegan \"{}\" dihapus. Ctrl+Z untuk mengembalikan.", gone.name), theme::MUTED);
        }
        Some(Do::Duplicate(n)) => {
            let mut s = p.scenes[n].clone();
            s.id = p.new_id();
            s.name = format!("{} salinan", s.name);
            for i in &mut s.items {
                i.id = p.new_id();
            }
            p.scenes.insert(n + 1, s);
        }
        Some(Do::Move(a, b)) => p.scenes.swap(a, b),
        Some(Do::Rename(id, name)) => {
            if let Some(s) = p.scenes.iter_mut().find(|s| s.id == id) {
                s.name = name;
            }
        }
        None => {}
    }
}

fn sources(app: &mut App, ui: &mut Ui, p: &mut Project) {
    let errors = app.engine.errors.lock().clone();
    let waiting = app.engine.waiting.lock().clone();
    let mut swap = None;
    let mut delete = false;
    let mut paste = false;
    let len = p.scene().items.len();
    // Yang paling depan ditampilkan paling atas.
    for n in (0..len).rev() {
        let i = &mut p.scene_mut().items[n];
        let on = app.selected == Some(i.id);
        let w = (ui.available_width() - 6.0).max(80.0);
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &i.name));
        let fill = if on {
            theme::RAISED
        } else if resp.hovered() {
            theme::HOVER
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(r, 7.0, fill);
        let error = errors.get(&i.id);
        let color = if !i.visible { theme::MUTED.gamma_multiply(0.6) } else { theme::TEXT };
        let ic = Rect::from_center_size(r.left_center() + Vec2::new(17.0, 0.0), Vec2::splat(18.0));
        let (icon, tint) = if error.is_some() { (Icon::Warning, theme::LIVE) } else { (templates::icon(&i.kind), color) };
        icons::paint(ui, icon, ic, tint);
        let text = Rect::from_min_max(r.min + Vec2::new(34.0, 0.0), r.max - Vec2::new(94.0, 0.0));
        let shown = if waiting.contains(&i.id) { format!("{} (memuat)", i.name) } else { i.name.clone() };
        let line = egui::WidgetText::from(shown).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            text.width(),
            egui::FontId::proportional(14.0),
        );
        let cut = line.elided;
        ui.painter().galley_with_override_text_color(egui::pos2(text.left(), text.center().y - line.size().y / 2.0), line, color);
        let buttons = Rect::from_min_max(egui::pos2(r.right() - 92.0, r.top() + 4.0), r.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(buttons).layout(Layout::left_to_right(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icons::toggle(ui, Icon::Sliders, "Pengaturan sumber", app.props && on).clicked() {
                if app.props && on {
                    app.props = false;
                } else {
                    app.open_props(i.id);
                }
            }
            let (icon, tip) = if i.locked { (Icon::Lock, "Buka kunci posisi") } else { (Icon::Unlock, "Kunci posisi") };
            if icons::tinted(ui, icon, tip, if i.locked { theme::ACCENT } else { theme::MUTED }, false).clicked() {
                i.locked = !i.locked;
            }
            let (icon, tip) = if i.visible { (Icon::Eye, "Sembunyikan") } else { (Icon::EyeOff, "Tampilkan") };
            if icons::tinted(ui, icon, tip, if i.visible { theme::TEXT } else { theme::MUTED }, false).clicked() {
                i.visible = !i.visible;
            }
        });
        let resp = match error {
            Some(e) => resp.on_hover_text(e),
            None if cut => resp.on_hover_text(&i.name),
            None => resp,
        };
        if resp.clicked() || resp.secondary_clicked() {
            app.selected = Some(i.id);
        }
        if resp.double_clicked() {
            app.open_props(i.id);
        }
        theme::stay_open_context_menu(&resp, |ui| {
            ui.add(egui::TextEdit::singleline(&mut i.name).char_limit(40));
            if ui.button("Pengaturan").clicked() {
                app.open_props(i.id);
                ui.close();
            }
            if n + 1 < len && ui.button("Majukan ke depan").clicked() {
                swap = Some((n, n + 1));
                ui.close();
            }
            if n > 0 && ui.button("Mundurkan ke belakang").clicked() {
                swap = Some((n, n - 1));
                ui.close();
            }
            if ui.button("Salin").clicked() {
                app.copy(ui.ctx(), i.clone());
                ui.close();
            }
            if app.clipboard.is_some() && ui.button("Tempel").clicked() {
                paste = true;
                ui.close();
            }
            if ui.button("Hapus").clicked() {
                i.locked = false;
                delete = true;
                ui.close();
            }
        });
    }
    if let Some((a, b)) = swap {
        p.scene_mut().items.swap(a, b);
    }
    if delete {
        app.remove_selected(p);
    }
    if paste {
        app.paste(p);
    }
}
