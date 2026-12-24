//! Pratinjau kanvas: memilih, memindah, mengubah ukuran, memotong, dan memutar sumber.
use crate::app::App;
use crate::hotkeys::Trick;
use crate::icons::{self, Icon};
use crate::theme;
use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureId, TextureOptions, Ui,
    Vec2, pos2, vec2,
};
use std::collections::HashMap;
use std::time::Instant;
use zionly_domain::model::*;
use zionly_media::engine::Preview;
use zionly_media::platform;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab {
    Move,
    /// Arah pegangan: -1, 0, atau 1 per sumbu.
    Size(f32, f32),
    Rotate,
}

struct Drag {
    grab: Grab,
    id: Id,
    orient: Orientation,
    start: Item,
    from: Pos2,
}

#[derive(Default)]
pub struct View {
    canvas: [Option<(u64, TextureHandle)>; 2],
    thumbs: HashMap<Id, (u64, TextureHandle)>,
    drag: Option<Drag>,
    guides: Vec<(bool, f32)>,
    changed: bool,
    /// Ruang pratinjau, dan letak sumber yang dipilih di tiap kanvas.
    pub area: Option<Rect>,
    pub chosen: [Option<Rect>; 2],
}

fn image(p: &Preview) -> ColorImage {
    ColorImage::from_rgba_premultiplied([p.w, p.h], &p.data)
}

impl View {
    pub fn thumb(&mut self, ctx: &egui::Context, id: Id, p: &Preview) -> TextureId {
        let e = self.thumbs.entry(id).or_insert_with(|| (p.seq, ctx.load_texture("potret", image(p), TextureOptions::LINEAR)));
        if e.0 != p.seq {
            e.1.set(image(p), TextureOptions::LINEAR);
            e.0 = p.seq;
        }
        e.1.id()
    }
    /// Apakah gambar kanvas berubah pada frame terakhir.
    pub fn moving(&self) -> bool {
        self.changed || self.drag.is_some()
    }
}

pub fn show(app: &mut App, ui: &mut Ui, p: &mut Project) {
    toolbar(app, ui, p);
    app.preview.changed = false;
    let area = ui.available_rect_before_wrap();
    app.preview.area = Some(area);
    app.preview.chosen = [None; 2];
    if p.settings.dual {
        // Lebar dibagi sesuai proporsi supaya kedua kanvas sama tinggi bila muat.
        let left = area.width() * 0.3;
        let (a, b) = area.split_left_right_at_x(area.left() + left.max(180.0));
        canvas(app, ui, p, a.shrink2(vec2(6.0, 0.0)), Orientation::Portrait);
        canvas(app, ui, p, b.shrink2(vec2(6.0, 0.0)), Orientation::Landscape);
    } else {
        let o = p.orientation;
        canvas(app, ui, p, area, o);
    }
}

fn toolbar(app: &mut App, ui: &mut Ui, p: &mut Project) {
    ui.horizontal(|ui| {
        let o = p.orientation;
        let item = app.selected.and_then(|id| p.item_mut(id)).filter(|i| !i.locked);
        let gone = ui.add_enabled_ui(item.is_some(), |ui| {
            let fit = icons::button(ui, Icon::Fit, "Muat di dalam kanvas").clicked();
            let fill = icons::button(ui, Icon::Fill, "Penuhi kanvas").clicked();
            let flip = icons::button(ui, Icon::Flip, "Cerminkan").clicked();
            let gone = icons::button(ui, Icon::Trash, "Hapus sumber (Delete)").clicked();
            if let Some(i) = item {
                if fit || fill {
                    i.fit(o, fill);
                }
                if flip {
                    i.look.flip_h = !i.look.flip_h;
                }
            }
            gone
        });
        if gone.inner {
            app.remove_selected(p);
        }
        effects(app, ui, p);
        camera_out(app, ui, p);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let name = |g| match g {
                Guide::Off => "Tanpa panduan",
                Guide::Live => "Panduan LIVE",
                Guide::ForYou => "Panduan Untuk Anda",
            };
            egui::ComboBox::from_id_salt("panduan").selected_text(name(p.settings.guide)).width(160.0).show_ui(ui, |ui| {
                for g in [Guide::Off, Guide::Live, Guide::ForYou] {
                    ui.selectable_value(&mut p.settings.guide, g, name(g));
                }
            });
            if p.settings.dual {
                let side = if o == Orientation::Portrait { "potret" } else { "lanskap" };
                ui.label(RichText::new(format!("Kanvas utama: {side}")).color(theme::MUTED))
                    .on_hover_text("Kanvas utama yang dikirim saat LIVE. Klik kanvas lain untuk menjadikannya utama saat tidak siaran.");
            }
        });
    });
}

/// Efek dinamis. Berjalan di gambar yang disiarkan, tanpa mengubah susunan adegan.
fn effects(app: &mut App, ui: &mut Ui, p: &mut Project) {
    let (focus, light) = app.engine.effects.lock().held();
    icons::menu(ui, Icon::Focus, "Efek dinamis", focus.is_some() || light.is_some(), |ui| {
        ui.label(RichText::new("Efek dinamis").font(theme::bold(13.5)));
        ui.add(
            egui::Label::new(
                RichText::new("Untuk sumber yang dipilih, atau kamera bila tidak ada yang dipilih.").size(12.0).color(theme::MUTED),
            )
            .wrap(),
        );
        for (trick, name, about, on) in [
            (Trick::Focus, "Fokus", "Memperbesar sumber sampai memenuhi kanvas (Ctrl+Alt+F)", focus.is_some()),
            (Trick::Spotlight, "Sorot", "Menggelapkan yang lain (Ctrl+Alt+S)", light.is_some()),
            (Trick::Punch, "Zoom sekejap", "Mendekat cepat lalu kembali (Ctrl+Alt+Z)", false),
            (Trick::Shake, "Getar", "Untuk reaksi kaget (Ctrl+Alt+G)", false),
        ] {
            if ui.selectable_label(on, name).on_hover_text(about).clicked() {
                app.play(p, trick);
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Kembali sendiri setelah");
            let hold = egui::DragValue::new(&mut p.settings.effect_hold)
                .range(0..=120)
                .custom_formatter(|n, _| if n == 0.0 { "tidak".into() } else { format!("{n} detik") });
            ui.add(hold).on_hover_text("Berlaku untuk Fokus dan Sorot. Geser ke 0 supaya bertahan sampai ditekan lagi.");
        });
    });
    if (focus.is_some() || light.is_some()) && ui.button("Hentikan efek").clicked() {
        app.engine.effects.lock().stop(Instant::now());
    }
}

fn camera_out(app: &mut App, ui: &mut Ui, p: &mut Project) {
    icons::menu(ui, Icon::CameraOut, "Kamera virtual", app.cast.camera_on, |ui| {
        ui.label(RichText::new("Kamera virtual").font(theme::bold(13.5)));
        let about = "Tampilan Zionly bisa dipilih sebagai kamera di aplikasi lain, misalnya rapat video. Suaranya tidak ikut.";
        ui.add(egui::Label::new(RichText::new(about).size(12.0).color(theme::MUTED)).wrap());
        let found = app.devices.lock().camera_out.clone();
        if found.is_empty() {
            ui.add_space(4.0);
            ui.add(egui::Label::new(platform::VIRTUAL_CAMERA_HELP).wrap().selectable(true));
            if ui.button("Periksa lagi").clicked() {
                app.refresh_devices();
            }
            return;
        }
        let at = found.iter().position(|c| c.id == p.settings.camera_out).unwrap_or(0);
        if found.len() > 1 {
            egui::ComboBox::from_id_salt("kamera-virtual").selected_text(&found[at].name).width(ui.available_width()).show_ui(ui, |ui| {
                for c in &found {
                    ui.selectable_value(&mut p.settings.camera_out, c.id.clone(), &c.name);
                }
            });
        }
        let text = if app.cast.camera_on { "Matikan" } else { "Nyalakan" };
        if ui.button(text).clicked() {
            app.cast.camera_on = !app.cast.camera_on;
        }
        if app.cast.camera_on {
            ui.add(egui::Label::new(format!("Pilih \"{}\" di aplikasi tujuan.", found[at].name)).wrap());
        }
    });
}

fn canvas(app: &mut App, ui: &mut Ui, p: &mut Project, area: Rect, orient: Orientation) {
    let (cw, ch) = orient.size();
    let k = ((area.width() - 28.0) / cw).min((area.height() - 28.0) / ch).max(0.02);
    let rect = Rect::from_center_size(area.center(), vec2(cw, ch) * k);
    let resp = ui.interact(area, ui.scope_id().with(("kanvas", orient.index())), Sense::click_and_drag());
    let main = p.orientation == orient;
    let view = app.engine.preview.lock()[orient.index()].clone();
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
    if let Some(v) = view {
        let slot = &mut app.preview.canvas[orient.index()];
        match slot {
            Some((seq, t)) if *seq != v.seq => {
                t.set(image(&v), TextureOptions::LINEAR);
                *seq = v.seq;
                app.preview.changed = true;
            }
            Some(_) => {}
            None => *slot = Some((v.seq, ui.ctx().load_texture("kanvas", image(&v), TextureOptions::LINEAR))),
        }
        if let Some((_, t)) = &app.preview.canvas[orient.index()] {
            ui.painter().image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
    }
    let edge = if p.settings.dual && main { theme::ACCENT } else { theme::LINE };
    ui.painter().rect_stroke(rect, 0.0, (1.0, edge), StrokeKind::Outside);
    if p.scene().items.is_empty() {
        let t = "Kanvas kosong";
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t, theme::bold(16.0), theme::MUTED);
    }
    if orient == Orientation::Portrait {
        guides(ui, rect, p.settings.guide);
    }
    let map = Map { rect, k };
    if app.engine.effects.lock().held().0.is_some() {
        // Gambar sedang diperbesar, jadi letak pegangan tidak cocok dengan yang terlihat.
        app.preview.drag = None;
        return;
    }
    placeholders(app, ui, p, &map, orient);
    interact(app, ui, p, &resp, &map, orient);
    app.preview.chosen[orient.index()] = app
        .selected
        .and_then(|id| p.scene().items.iter().find(|i| i.id == id))
        .and_then(|i| i.pose[orient.index()])
        .map(|s| Rect::from_points(&map.corners(&s)).intersect(rect));
}

struct Map {
    rect: Rect,
    k: f32,
}
impl Map {
    fn screen(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + vec2(x, y) * self.k
    }
    fn canvas(&self, p: Pos2) -> Pos2 {
        ((p - self.rect.min) / self.k).to_pos2()
    }
    fn corners(&self, p: &Pose) -> [Pos2; 4] {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
            let (a, b) = p.to_canvas(x * p.w / 2.0, y * p.h / 2.0);
            self.screen(a, b)
        })
    }
}

/// Wilayah yang biasanya tertutup tombol dan tulisan di ponsel. Perkiraan, bukan ukuran resmi.
fn guides(ui: &Ui, r: Rect, g: Guide) {
    let zones: &[[f32; 4]] = match g {
        Guide::Off => return,
        Guide::Live => &[[0.0, 0.0, 1.0, 0.09], [0.0, 0.62, 0.72, 0.29], [0.0, 0.92, 1.0, 0.08]],
        Guide::ForYou => &[[0.0, 0.0, 1.0, 0.08], [0.84, 0.42, 0.16, 0.42], [0.0, 0.8, 0.8, 0.2]],
    };
    for z in zones {
        let a = r.min + vec2(z[0] * r.width(), z[1] * r.height());
        let b = Rect::from_min_size(a, vec2(z[2] * r.width(), z[3] * r.height())).shrink(2.0);
        let pts = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
        ui.painter().extend(egui::Shape::dashed_line(&pts, Stroke::new(1.0, Color32::from_white_alpha(110)), 5.0, 5.0));
    }
}

/// Bingkai untuk sumber yang sedang tidak menampilkan apa pun, supaya tetap bisa diatur.
fn placeholders(app: &App, ui: &Ui, p: &Project, map: &Map, o: Orientation) {
    let errors = app.engine.errors.lock();
    for i in p.scene().items.iter().filter(|i| i.visible) {
        let Some(pose) = i.pose[o.index()] else { continue };
        let error = errors.contains_key(&i.id);
        if !error && !matches!(i.kind, Kind::Alert { .. } | Kind::ChatBox { .. }) {
            continue;
        }
        let c = map.corners(&pose);
        let color = if error { theme::LIVE } else { Color32::from_white_alpha(90) };
        ui.painter().extend(egui::Shape::dashed_line(&[c[0], c[1], c[2], c[3], c[0]], Stroke::new(1.0, color), 4.0, 4.0));
        ui.painter().text(c[0] + vec2(1.0, -2.0), egui::Align2::LEFT_BOTTOM, &i.name, egui::FontId::proportional(11.0), color);
    }
}

fn handles(p: &Pose, map: &Map) -> Vec<(Grab, Pos2)> {
    let mut v = vec![];
    for (hx, hy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)] {
        let (x, y) = p.to_canvas(hx * p.w / 2.0, hy * p.h / 2.0);
        v.push((Grab::Size(hx, hy), map.screen(x, y)));
    }
    let (x, y) = p.to_canvas(0.0, -p.h / 2.0 - 26.0 / map.k);
    v.push((Grab::Rotate, map.screen(x, y)));
    v
}

fn interact(app: &mut App, ui: &mut Ui, p: &mut Project, resp: &egui::Response, map: &Map, o: Orientation) {
    let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
    let pose_of = |i: &Item| i.pose[o.index()];
    let selected = app.selected.and_then(|id| p.scene().items.iter().find(|i| i.id == id).cloned());
    let shown = selected.as_ref().filter(|i| i.visible).and_then(|i| pose_of(i).map(|s| (i, s)));
    let grab_at = |at: Pos2| {
        let (i, s) = shown?;
        (!i.locked).then(|| handles(&s, map).into_iter().find(|(_, h)| h.distance(at) < 9.0).map(|h| h.0))?
    };
    let hit = |at: Pos2| {
        let c = map.canvas(at);
        p.scene().items.iter().rev().find(|i| i.visible && pose_of(i).is_some_and(|s| s.contains(c.x, c.y))).cloned()
    };

    if let Some(at) = pointer
        && app.preview.drag.is_none()
    {
        if let Some(g) = grab_at(at) {
            ui.ctx().set_cursor_icon(match g {
                Grab::Rotate => CursorIcon::Grab,
                Grab::Size(x, y) if x * y > 0.0 => CursorIcon::ResizeNwSe,
                Grab::Size(x, y) if x * y < 0.0 => CursorIcon::ResizeNeSw,
                Grab::Size(_, 0.0) => CursorIcon::ResizeHorizontal,
                _ => CursorIcon::ResizeVertical,
            });
        } else if hit(at).is_some_and(|i| !i.locked) {
            ui.ctx().set_cursor_icon(CursorIcon::Move);
        }
    }

    if resp.secondary_clicked()
        && let Some(at) = pointer
    {
        app.selected = hit(at).map(|i| i.id);
    }
    let press = ui.input(|i| i.pointer.press_origin()).filter(|_| resp.drag_started() || resp.clicked());
    if let Some(at) = press.filter(|a| resp.rect.contains(*a)) {
        let grab = grab_at(at);
        let target = if grab.is_some() { selected.clone() } else { hit(at) };
        app.selected = target.as_ref().map(|i| i.id);
        if let Some(i) = target.filter(|i| resp.drag_started() && !i.locked) {
            app.preview.drag = Some(Drag { grab: grab.unwrap_or(Grab::Move), id: i.id, orient: o, start: i, from: map.canvas(at) });
        }
        if p.settings.dual && !app.cast.busy() {
            p.orientation = o;
        }
    }

    if let Some(id) = app.selected {
        theme::stay_open_context_menu(resp, |ui| {
            if ui.button("Pengaturan").clicked() {
                app.open_props(id);
                ui.close();
            }
            if ui.button("Salin").clicked() {
                if let Some(i) = p.item_mut(id).cloned() {
                    app.copy(ui.ctx(), i);
                }
                ui.close();
            }
            if ui.button("Hapus").clicked() {
                app.remove_selected(p);
                ui.close();
            }
        });
    }

    app.preview.guides.clear();
    if let Some(d) = app.preview.drag.take_if(|d| d.orient == o) {
        if let (Some(at), Some(i)) = (pointer, p.item_mut(d.id)) {
            // Banyak desktop Linux memakai Alt+tarik untuk memindah jendela, jadi Ctrl juga berlaku.
            let (alt, shift) = ui.input(|i| (i.modifiers.alt || i.modifiers.command, i.modifiers.shift));
            let to = map.canvas(at);
            match d.grab {
                Grab::Move => {
                    let mut pose = d.start.pose[o.index()].unwrap_or(Pose { cx: 0.0, cy: 0.0, w: 1.0, h: 1.0, rot: 0.0 });
                    pose.cx += to.x - d.from.x;
                    pose.cy += to.y - d.from.y;
                    if !alt {
                        app.preview.guides = snap(&mut pose, o, 8.0 / map.k);
                    }
                    i.pose[o.index()] = Some(pose);
                }
                Grab::Size(hx, hy) if alt && hx * hy == 0.0 => crop(i, &d.start, o, (hx, hy), to),
                Grab::Size(hx, hy) => {
                    if let Some(s) = d.start.pose[o.index()] {
                        i.pose[o.index()] = Some(resize(&s, (hx, hy), to, shift));
                    }
                }
                Grab::Rotate => {
                    if let Some(s) = &mut i.pose[o.index()] {
                        let a = (to.x - s.cx).atan2(-(to.y - s.cy)).to_degrees();
                        let step = if shift { 15.0 } else { 1.0 };
                        let a = (a / step).round() * step;
                        s.rot = if a.abs() < 3.0 { 0.0 } else { a };
                    }
                }
            }
        }
        if ui.input(|i| i.pointer.any_down()) {
            app.preview.drag = Some(d);
        }
    }

    for (vertical, at) in &app.preview.guides {
        let (cw, ch) = o.size();
        let line = if *vertical { [map.screen(*at, 0.0), map.screen(*at, ch)] } else { [map.screen(0.0, *at), map.screen(cw, *at)] };
        ui.painter().line_segment(line, Stroke::new(1.0, theme::INFO));
    }
    let now = app.selected.and_then(|id| p.scene().items.iter().find(|i| i.id == id));
    if let Some((i, s)) = now.filter(|i| i.visible).and_then(|i| pose_of(i).map(|s| (i, s))) {
        let c = map.corners(&s);
        let stroke = Stroke::new(1.5, if i.locked { theme::MUTED } else { theme::ACCENT });
        ui.painter().add(egui::Shape::closed_line(c.to_vec(), stroke));
        if !i.locked {
            let hs = handles(&s, map);
            ui.painter().line_segment([hs[4].1, hs[8].1], stroke);
            for (g, at) in hs {
                if g == Grab::Rotate {
                    ui.painter().circle(at, 5.0, theme::BASE, stroke);
                } else {
                    ui.painter().rect(Rect::from_center_size(at, Vec2::splat(8.0)), 2.0, theme::BASE, stroke, StrokeKind::Middle);
                }
            }
        }
    }
}

/// Menempel ke tepi dan tengah kanvas. Mengembalikan garis bantu (tegak?, posisi).
fn snap(p: &mut Pose, o: Orientation, reach: f32) -> Vec<(bool, f32)> {
    let (cw, ch) = o.size();
    // Kotak pembatas setelah diputar.
    let (s, c) = p.rot.to_radians().sin_cos();
    let bw = (p.w * c).abs() + (p.h * s).abs();
    let bh = (p.w * s).abs() + (p.h * c).abs();
    let mut lines = vec![];
    for (vertical, center, size, len) in [(true, &mut p.cx, bw, cw), (false, &mut p.cy, bh, ch)] {
        let options = [(len / 2.0, len / 2.0), (size / 2.0, 0.0), (len - size / 2.0, len)];
        let best = options.into_iter().min_by(|a, b| (a.0 - *center).abs().total_cmp(&(b.0 - *center).abs()));
        if let Some((to, line)) = best.filter(|b| (b.0 - *center).abs() < reach) {
            *center = to;
            lines.push((vertical, line));
        }
    }
    lines
}

/// Sisi seberang tetap di tempat. Sudut menjaga proporsi kecuali `free`.
fn resize(s: &Pose, (hx, hy): (f32, f32), to: Pos2, free: bool) -> Pose {
    const MIN: f32 = 16.0;
    let (lx, ly) = s.to_local(to.x, to.y);
    let (ax, ay) = (-hx * s.w / 2.0, -hy * s.h / 2.0);
    let mut w = if hx == 0.0 { s.w } else { ((lx - ax) * hx).max(MIN) };
    let mut h = if hy == 0.0 { s.h } else { ((ly - ay) * hy).max(MIN) };
    if hx != 0.0 && hy != 0.0 && !free {
        let k = (w / s.w).max(h / s.h);
        (w, h) = (s.w * k, s.h * k);
    }
    let (cx, cy) = s.to_canvas(ax + hx * w / 2.0, ay + hy * h / 2.0);
    Pose { cx, cy, w, h, rot: s.rot }
}

/// Memotong satu sisi sambil membiarkan sisa gambar di tempatnya.
fn crop(i: &mut Item, start: &Item, o: Orientation, (hx, hy): (f32, f32), to: Pos2) {
    let (Some(s), Some(seen)) = (start.pose[o.index()], start.seen) else { return };
    let c = start.look.crop;
    let (lx, ly) = s.to_local(to.x, to.y);
    let (size, at, keep, dir, flip) =
        if hx != 0.0 { (s.w, lx, 1.0 - c[0] - c[2], hx, start.look.flip_h) } else { (s.h, ly, 1.0 - c[1] - c[3], hy, start.look.flip_v) };
    // Sisi gambar asli yang terkena, setelah memperhitungkan cermin.
    let low = (dir < 0.0) != flip;
    let axis = if hx != 0.0 { 0 } else { 1 };
    let side = if low { axis } else { axis + 2 };
    let full = size / keep;
    // Batas: tidak melewati gambar asli dan tersisa sedikitnya 5%.
    let inset = (size / 2.0 - at * dir).clamp(-c[side] * full, size - full * 0.05);
    i.look.crop = c;
    i.look.crop[side] = c[side] + inset / full;
    let left = size - inset;
    let shift = -dir * inset / 2.0;
    let (cx, cy) = if hx != 0.0 { s.to_canvas(shift, 0.0) } else { s.to_canvas(0.0, shift) };
    let (w, h) = if hx != 0.0 { (left, s.h) } else { (s.w, left) };
    i.pose = start.pose;
    let k = left / size;
    // Orientasi lain ikut mengecil di sumbu yang sama supaya gambarnya tidak gepeng.
    if let Some(other) = &mut i.pose[o.other().index()] {
        if hx != 0.0 { other.w *= k } else { other.h *= k }
    }
    i.pose[o.index()] = Some(Pose { cx, cy, w, h, rot: s.rot });
    i.seen = Some(if hx != 0.0 { (seen.0 * k, seen.1) } else { (seen.0, seen.1 * k) });
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Pose = Pose { cx: 100.0, cy: 100.0, w: 80.0, h: 40.0, rot: 0.0 };

    #[test]
    fn corner_keeps_ratio_and_anchor() {
        let r = resize(&P, (1.0, 1.0), pos2(220.0, 130.0), false);
        assert!((r.w / r.h - 2.0).abs() < 1e-3);
        assert!((r.cx - r.w / 2.0 - 60.0).abs() < 1e-3 && (r.cy - r.h / 2.0 - 80.0).abs() < 1e-3);
    }

    #[test]
    fn rotated_resize_keeps_the_opposite_corner() {
        let s = Pose { rot: 30.0, ..P };
        let before = s.to_canvas(-40.0, -20.0);
        let r = resize(&s, (1.0, 1.0), pos2(190.0, 190.0), true);
        let after = r.to_canvas(-r.w / 2.0, -r.h / 2.0);
        assert!((before.0 - after.0).abs() < 1e-2 && (before.1 - after.1).abs() < 1e-2);
    }

    #[test]
    fn crop_moves_only_one_side_and_survives_sync() {
        let o = Orientation::Landscape;
        let mut i = Item::new(1, "x".into(), Kind::Image { path: "".into() });
        i.sync_size((800, 400), o);
        i.pose[1] = Some(P);
        let start = i.clone();
        crop(&mut i, &start, o, (-1.0, 0.0), pos2(80.0, 100.0));
        let q = i.pose[1].unwrap_or(P);
        assert!((i.look.crop[0] - 0.25).abs() < 1e-4);
        assert!((q.w - 60.0).abs() < 1e-3 && (q.cx + q.w / 2.0 - 140.0).abs() < 1e-3);
        i.sync_size((800, 400), o);
        let r = i.pose[1].unwrap_or(P);
        assert!((r.h - q.h).abs() < 0.01 && (r.w - q.w).abs() < 0.01);
    }

    #[test]
    fn snaps_to_center() {
        let mut p = Pose { cx: 545.0, cy: 300.0, ..P };
        assert_eq!(snap(&mut p, Orientation::Portrait, 8.0), [(true, 540.0)]);
        assert_eq!(p.cx, 540.0);
    }
}
