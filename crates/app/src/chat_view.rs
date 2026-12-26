//! Isi chat: baris ringkas, kartu gift, dan pembagian kolom. Dipakai panel LIVE dan jendela mengambang.
use crate::icons::{self, Icon};
use crate::moderation::{self, Wish};
use crate::theme;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align2, Color32, FontId, Galley, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::sync::Arc;
use zionly_domain::live::{Feed, LiveEvent, Record, Row};
use zionly_domain::model::*;
use zionly_media::widgets::group;

/// Tampilan yang membedakan panel dan jendela mengambang.
#[derive(Clone, Copy)]
pub struct Skin {
    pub size: f32,
    /// Gift mulai nilai koin ini memakai kartu.
    pub big_gift: u32,
    /// Kepekatan latar jendela, atau `None` bila latarnya selalu gelap.
    pub see_through: Option<f32>,
}

impl Skin {
    /// Alas tiap baris dan bilah. Di jendela yang tembus pandang, tulisan tetap terbaca di atas gambar yang terang.
    pub fn backing(&self) -> Color32 {
        const LEAST: f32 = 0.72;
        match self.see_through {
            Some(o) if o < LEAST => theme::BASE.gamma_multiply(1.0 - (1.0 - LEAST) / (1.0 - o)),
            _ => Color32::TRANSPARENT,
        }
    }

    fn text(&self, ui: &Ui, at: Pos2, g: &Arc<Galley>) {
        if self.see_through.is_some() {
            for (x, y) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                ui.painter().galley_with_override_text_color(at + egui::vec2(x, y), g.clone(), theme::BASE.gamma_multiply(0.8));
            }
        }
        ui.painter().galley(at, g.clone(), theme::TEXT);
    }
}

enum Lead<'a> {
    /// Huruf awal nama, karena sambungan tidak membawa foto profil.
    Initial(&'a str),
    Gift(&'a str),
    Icon(Icon, Color32),
}

/// Cara gift ditampilkan di sebuah daftar.
#[derive(Clone, Copy, PartialEq)]
enum Gifts {
    /// Baris "mengirim ..." di antara chat.
    Mixed,
    /// Kolom khusus gift, jadi kata "mengirim" tidak perlu.
    Lane,
    Cards,
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Line,
    Card,
    /// Kartu bergaris untuk gift besar di antara chat.
    Highlight,
}

fn lane_of(e: &LiveEvent, c: &ChatPrefs) -> Option<Lane> {
    match e {
        LiveEvent::Chat { .. } => Some(Lane::Chat),
        LiveEvent::Gift { .. } => Some(Lane::Gifts),
        LiveEvent::Follow { .. } => c.show_follows.then_some(Lane::Activity),
        LiveEvent::Share { .. } => c.show_shares.then_some(Lane::Activity),
        LiveEvent::Join { .. } => c.show_joins.then_some(Lane::Activity),
        LiveEvent::Like { .. } => c.show_likes.then_some(Lane::Activity),
        LiveEvent::Viewers { .. } | LiveEvent::Ended => None,
    }
}

/// Kejadian yang tampil beserta jumlahnya. Gift yang sama berturut-turut dari orang yang sama digabung.
fn collect<'a>(feed: &'a Feed, c: &ChatPrefs, wanted: impl Fn(Lane) -> bool) -> Vec<(&'a Row, u32)> {
    let mut out: Vec<(&Row, u32)> = vec![];
    for r in feed.rows.iter().filter(|r| lane_of(&r.event, c).is_some_and(&wanted)) {
        let LiveEvent::Gift { user, name, count, .. } = &r.event else {
            out.push((r, 0));
            continue;
        };
        match out.last_mut() {
            Some((last, n))
                if last.test == r.test && matches!(&last.event, LiveEvent::Gift { user: u, name: g, .. } if u == user && g == name) =>
            {
                (*last, *n) = (r, *n + count);
            }
            _ => out.push((r, *count)),
        }
    }
    out
}

/// Satu daftar yang selalu menempel ke kejadian terbaru.
fn list(ui: &mut Ui, id: &str, rows: &[(&Row, u32)], skin: Skin, gifts: Gifts, empty: &str, known: &[Record]) -> Option<Wish> {
    // Gagang gulir hanya muncul saat dipakai, supaya tidak menutupi nilai koin.
    let scroll = &mut ui.spacing_mut().scroll;
    scroll.dormant_handle_opacity = 0.0;
    scroll.floating_allocated_width = 0.0;
    ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if rows.is_empty() {
                ui.label(RichText::new(empty).size(skin.size - 1.0).color(theme::MUTED));
            }
            rows.iter().fold(None, |wish, (r, count)| row(ui, r, *count, skin, gifts, known).or(wish))
        })
        .inner
}

/// Isi panel LIVE: semua kejadian, atau satu jenis saja. Tab Gift selalu memakai kartu.
pub fn tab(ui: &mut Ui, feed: &Feed, c: &ChatPrefs, only: Option<Lane>, skin: Skin) -> Option<Wish> {
    let empty = only.map_or("Chat akan muncul di sini setelah tersambung.", Lane::empty);
    list(
        ui,
        "panel",
        &collect(feed, c, |l| only.is_none_or(|o| o == l)),
        skin,
        if only.is_some() { Gifts::Cards } else { Gifts::Mixed },
        empty,
        &c.records,
    )
}

/// Isi jendela mengambang, mengikuti susunan pilihan pengguna.
pub fn arranged(ui: &mut Ui, feed: &Feed, c: &ChatPrefs, layout: &mut ChatLayout, skin: Skin) -> Option<Wish> {
    let shown: Vec<usize> = (0..layout.slots.len()).filter(|i| layout.slots[*i].on).collect();
    if shown.is_empty() {
        ui.label(RichText::new("Semua bagian disembunyikan. Nyalakan lagi lewat Atur.").color(theme::MUTED));
        return None;
    }
    if layout.arrange == Arrange::Merged {
        let on = |l| layout.slots.iter().any(|s| s.on && s.lane == l);
        return list(ui, "gabung", &collect(feed, c, on), skin, Gifts::Mixed, Lane::Chat.empty(), &c.records);
    }

    const GAP: f32 = 9.0;
    const LEAST: f32 = 0.15;
    let across = layout.arrange == Arrange::Columns;
    let area = ui.available_rect_before_wrap();
    let length = if across { area.width() } else { area.height() } - GAP * (shown.len() - 1) as f32;
    let sum: f32 = shown.iter().map(|i| layout.slots[*i].share).sum();
    let mut at = 0.0;
    let mut wish = None;
    for (n, &i) in shown.iter().enumerate() {
        let len = length * layout.slots[i].share / sum;
        let part = |from: f32, len: f32| {
            if across {
                Rect::from_min_size(area.min + egui::vec2(from, 0.0), egui::vec2(len, area.height()))
            } else {
                Rect::from_min_size(area.min + egui::vec2(0.0, from), egui::vec2(area.width(), len))
            }
        };
        let lane = layout.slots[i].lane;
        ui.scope_builder(egui::UiBuilder::new().max_rect(part(at, len)).id_salt(lane.name()), |ui| {
            ui.set_clip_rect(part(at, len).intersect(ui.clip_rect()));
            let title = ui.painter().layout_no_wrap(lane.name().into(), theme::bold(12.0), theme::SOFT);
            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 18.0), Sense::hover());
            let plate = Rect::from_min_size(r.min, title.size() + egui::vec2(12.0, 2.0));
            ui.painter().rect_filled(plate, 5.0, skin.backing());
            skin.text(ui, r.min + egui::vec2(if skin.see_through.is_some() { 6.0 } else { 0.0 }, 1.0), &title);
            wish = list(ui, "kolom", &collect(feed, c, |l| l == lane), skin, Gifts::Lane, lane.empty(), &c.records).or(wish.take());
        });
        at += len;
        let Some(&next) = shown.get(n + 1) else { break };
        let grip = part(at, GAP);
        let resp = ui.interact(grip, ui.scope_id().with(("batas", n)), Sense::drag());
        let active = resp.hovered() || resp.dragged();
        if active {
            ui.ctx().set_cursor_icon(if across { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
        }
        let line = Stroke::new(1.0, if active { theme::ACCENT } else { theme::LINE });
        if across {
            ui.painter().vline(grip.center().x, grip.y_range(), line);
        } else {
            ui.painter().hline(grip.x_range(), grip.center().y, line);
        }
        let moved = if across { resp.drag_delta().x } else { resp.drag_delta().y } / length * sum;
        let (a, b) = (layout.slots[i].share + moved, layout.slots[next].share - moved);
        if moved != 0.0 && a.min(b) >= LEAST * sum {
            (layout.slots[i].share, layout.slots[next].share) = (a, b);
        }
        at += GAP;
    }
    wish
}

/// Pilihan susunan jendela mengambang. Ada di menu Atur jendela itu dan di Pengaturan.
pub fn layout_options(ui: &mut Ui, l: &mut ChatLayout) {
    ui.spacing_mut().button_padding = egui::vec2(7.0, 5.0);
    ui.horizontal(|ui| {
        for (a, name) in [(Arrange::Merged, "Digabung"), (Arrange::Stacked, "Atas bawah"), (Arrange::Columns, "Berdampingan")] {
            ui.selectable_value(&mut l.arrange, a, name);
        }
    });
    let apart = l.arrange != Arrange::Merged;
    let mut swap = None;
    let last = l.slots.len() - 1;
    for (i, s) in l.slots.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.checkbox(&mut s.on, s.lane.name());
            if apart {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut step = |ui: &mut Ui, icon, tip, ok, to| {
                        if ui.add_enabled_ui(ok, |ui| icons::button(ui, icon, tip)).inner.clicked() {
                            swap = Some((i, to));
                        }
                    };
                    step(ui, Icon::Down, "Pindah ke belakang", i < last, i + 1);
                    step(ui, Icon::Up, "Pindah ke depan", i > 0, i.saturating_sub(1));
                });
            }
        });
    }
    if let Some((a, b)) = swap {
        l.slots.swap(a, b);
    }
    if apart {
        ui.label(RichText::new("Geser garis pembatas untuk mengubah ukurannya.").size(12.0).color(theme::MUTED));
    }
    if ui.add_enabled(*l != ChatLayout::default(), egui::Button::new("Kembalikan ke awal")).clicked() {
        *l = ChatLayout::default();
    }
}

/// Pilihan isi yang berlaku untuk panel dan jendela mengambang.
pub fn content_options(ui: &mut Ui, c: &mut ChatPrefs) {
    egui::Grid::new("isi chat").num_columns(2).spacing([16.0, 2.0]).show(ui, |ui| {
        ui.checkbox(&mut c.show_follows, "Pengikut baru");
        ui.checkbox(&mut c.show_shares, "Dibagikan");
        ui.end_row();
        ui.checkbox(&mut c.show_likes, "Suka");
        ui.checkbox(&mut c.show_joins, "Bergabung");
        ui.end_row();
    });
    ui.horizontal(|ui| {
        ui.label("Kartu untuk gift mulai");
        ui.add(egui::DragValue::new(&mut c.big_gift).range(1..=50_000).suffix(" koin"));
    });
    ui.add(egui::Slider::new(&mut c.font_size, 11.0..=24.0).max_decimals(0).text("Ukuran teks"));
}

fn row(ui: &mut Ui, r: &Row, count: u32, skin: Skin, gifts: Gifts, known: &[Record]) -> Option<Wish> {
    let mut job = LayoutJob::default();
    // Jarak antar kata memakai spasi sungguhan, karena hanya di sana baris boleh dipotong.
    let mut put = |text: &str, font: FontId, color: Color32| {
        job.append(text, 0.0, TextFormat { valign: egui::Align::Center, ..TextFormat::simple(font, color) });
    };
    let size = skin.size;
    let (bold, plain) = (theme::bold(size), FontId::proportional(size));
    let (lead, user, tint) = match &r.event {
        LiveEvent::Chat { user, .. } => (Lead::Initial(&user.name), user, theme::INFO),
        LiveEvent::Gift { user, name, .. } => (Lead::Gift(name), user, theme::ACCENT),
        LiveEvent::Follow { user } => (Lead::Icon(Icon::PersonPlus, theme::OK), user, theme::SOFT),
        LiveEvent::Share { user } => (Lead::Icon(Icon::Share, theme::OK), user, theme::SOFT),
        LiveEvent::Like { user, .. } => (Lead::Icon(Icon::Heart, theme::SOFT), user, theme::SOFT),
        LiveEvent::Join { user } => (Lead::Icon(Icon::Users, theme::SOFT), user, theme::SOFT),
        LiveEvent::Viewers { .. } | LiveEvent::Ended => return None,
    };
    put(&user.name, bold.clone(), tint);
    if r.test {
        put("  uji", FontId::proportional(11.0), theme::MUTED);
    }
    let mut coins = 0;
    let mut shape = Shape::Line;
    match &r.event {
        LiveEvent::Chat { text, .. } => put(&format!("  {text}"), plain, theme::TEXT),
        LiveEvent::Gift { name, diamonds_each, .. } => {
            coins = count as u64 * *diamonds_each as u64;
            if gifts == Gifts::Cards {
                shape = Shape::Card;
            } else if coins >= skin.big_gift.max(1) as u64 {
                shape = Shape::Highlight;
            }
            if shape == Shape::Line {
                put(if gifts == Gifts::Mixed { " mengirim " } else { " " }, plain, theme::TEXT);
                put(name, bold, theme::TEXT);
            } else {
                put("\n", plain, theme::TEXT);
                put(name, bold, theme::TEXT);
            }
            put(&format!(" x{count}"), theme::bold(size + 1.0), theme::ACCENT);
        }
        LiveEvent::Follow { .. } => put(" mulai mengikuti", plain, theme::SOFT),
        LiveEvent::Share { .. } => put(" membagikan LIVE", plain, theme::SOFT),
        LiveEvent::Like { count, .. } => put(&format!(" menyukai LIVE ({})", group(*count as u64)), plain, theme::SOFT),
        LiveEvent::Join { .. } => put(" bergabung", plain, theme::SOFT),
        LiveEvent::Viewers { .. } | LiveEvent::Ended => {}
    }
    let line = job.text.replace('\n', " ");
    let resp = draw(ui, &lead, job, coins, shape, skin, r.seq);
    let mut wish = None;
    theme::click_menu(&resp, |ui| wish = moderation::menu(ui, user, &line, known));
    wish
}

fn draw(ui: &mut Ui, lead: &Lead, mut job: LayoutJob, coins: u64, shape: Shape, skin: Skin, seq: u64) -> egui::Response {
    let size = skin.size;
    let card = shape != Shape::Line;
    let (pad, column) = if card { (egui::vec2(8.0, 7.0), size * 2.6) } else { (egui::vec2(4.0, 3.0), size * 1.7) };
    let width = ui.available_width();
    // Di kolom yang sempit nama dan jumlahnya lebih penting daripada nilai koin.
    let price = (coins > 0 && width > size * 13.0)
        .then(|| ui.painter().layout_no_wrap(group(coins), FontId::proportional(size - 1.0), theme::SOFT));
    let price_width = price.as_ref().map_or(0.0, |g| g.size().x + size + 11.0);
    job.wrap.max_width = (width - pad.x * 2.0 - column - 8.0 - price_width).max(size * 3.0);
    let plain = job.text.clone();
    let text = ui.painter().layout_job(job);
    let height = text.size().y.max(column) + pad.y * 2.0;
    let (_, r) = ui.allocate_space(Vec2::new(width, height));
    // Dikenali lewat nomor kejadiannya, supaya menu tidak berpindah ke orang lain saat chat bergerak.
    let resp = ui.interact(r, ui.scope_id().with(("baris", seq)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &plain));
    if !ui.is_rect_visible(r) {
        return resp;
    }

    let p = ui.painter();
    match shape {
        Shape::Line => p.rect_filled(r, 6.0, skin.backing()),
        Shape::Card | Shape::Highlight => p.rect_filled(r, 8.0, theme::RAISED.gamma_multiply(0.9)),
    };
    if resp.hovered() || resp.has_focus() {
        p.rect_filled(r, 6.0, theme::HOVER.gamma_multiply(0.6));
    }
    if shape == Shape::Highlight {
        p.rect_stroke(r, 8.0, Stroke::new(1.5, theme::ACCENT), StrokeKind::Inside);
    }

    // Ikon sejajar dengan baris pertama bila teksnya panjang.
    let top = r.min + pad;
    let spot = Rect::from_min_size(top, Vec2::splat(column));
    match lead {
        Lead::Gift(name) => icons::paint_gift(ui, name, spot),
        Lead::Icon(icon, color) => icons::paint(ui, *icon, Rect::from_center_size(spot.center(), Vec2::splat(size * 1.2)), *color),
        Lead::Initial(user) => {
            let (letter, color) = initial(user);
            p.circle_filled(spot.center(), column / 2.0 - 1.0, color);
            p.text(spot.center(), Align2::CENTER_CENTER, letter, theme::bold(size * 0.85), theme::BASE);
        }
    }
    let first = text.rows.first().map_or(size, |r| r.rect().height());
    let drop = if card { (column - text.size().y).max(0.0) / 2.0 } else { ((column - first) / 2.0).max(0.0) };
    skin.text(ui, top + egui::vec2(column + 8.0, drop), &text);
    if let Some(g) = price {
        let at = egui::pos2(r.right() - pad.x - g.size().x, spot.center().y - g.size().y / 2.0);
        let coin = Rect::from_center_size(egui::pos2(at.x - size / 2.0 - 3.0, spot.center().y), Vec2::splat(size));
        icons::paint(ui, Icon::Coin, coin, theme::SOFT);
        skin.text(ui, at, &g);
    }
    resp
}

/// Huruf awal dan warna yang tetap untuk setiap pengguna.
fn initial(user: &str) -> (String, Color32) {
    const COLORS: [Color32; 6] = [
        Color32::from_rgb(125, 190, 226),
        Color32::from_rgb(134, 208, 168),
        Color32::from_rgb(230, 178, 120),
        Color32::from_rgb(208, 160, 214),
        Color32::from_rgb(236, 150, 146),
        Color32::from_rgb(172, 182, 232),
    ];
    let letter = user.chars().find(|c| c.is_alphanumeric()).map_or("?".into(), |c| c.to_uppercase().collect());
    let sum = user.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    (letter, COLORS[sum as usize % COLORS.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gift(user: &str, name: &str, count: u32) -> LiveEvent {
        LiveEvent::Gift { user: user.into(), name: name.into(), count, diamonds_each: 1, streak: String::new(), finished: true }
    }

    #[test]
    fn repeated_gifts_share_a_row_until_something_else_happens() {
        let mut f = Feed::default();
        for e in [gift("a", "Rose", 1), gift("a", "Rose", 4), gift("b", "Rose", 1), gift("a", "Rose", 1)] {
            f.apply(e, 0, false);
        }
        f.apply(LiveEvent::Chat { user: "a".into(), text: "halo".into() }, 0, false);
        f.apply(gift("a", "Rose", 2), 0, false);
        let c = ChatPrefs::default();
        let counts = |rows: Vec<(&Row, u32)>| rows.iter().map(|r| r.1).collect::<Vec<_>>();
        assert_eq!(counts(collect(&f, &c, |_| true)), [5, 1, 1, 0, 2]);
        // Tanpa chat di antaranya, dua kiriman terakhir berdampingan lagi.
        assert_eq!(counts(collect(&f, &c, |l| l == Lane::Gifts)), [5, 1, 3]);
    }

    #[test]
    fn joins_and_likes_follow_their_switches() {
        let mut f = Feed::default();
        f.apply(LiveEvent::Join { user: "a".into() }, 0, false);
        f.apply(LiveEvent::Follow { user: "a".into() }, 0, false);
        let mut c = ChatPrefs::default();
        assert_eq!(collect(&f, &c, |_| true).len(), 1);
        c.show_joins = true;
        assert_eq!(collect(&f, &c, |_| true).len(), 2);
        assert_eq!(collect(&f, &c, |l| l == Lane::Chat).len(), 0);
    }

    #[test]
    fn rows_stay_backed_when_the_window_is_clear() {
        let skin = |o| Skin { size: 14.0, big_gift: 100, see_through: o };
        assert_eq!(skin(None).backing(), Color32::TRANSPARENT);
        assert!(skin(Some(0.0)).backing().a() >= 150);
        assert_eq!(skin(Some(0.8)).backing(), Color32::TRANSPARENT);
    }
}
