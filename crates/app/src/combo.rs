//! Kolom pilihan yang sekaligus menjadi tempat mengetik: daftarnya terbuka di bawah dan menyempit mengikuti ketikan.
use crate::theme;
use eframe::egui::{self, Key, Popup, PopupCloseBehavior, RichText, ScrollArea, SetOpenCommand, TextEdit, Ui};

const ROW: f32 = 28.0;
/// Sebanyak ini yang terlihat; sisanya digulir.
const VISIBLE: f32 = 8.0;

#[derive(Clone, Default)]
struct Typing {
    text: String,
    /// Pilihan yang sedang disorot dengan tombol panah.
    at: usize,
}

pub struct Combo<'a> {
    pub salt: &'a str,
    pub options: &'a [String],
    pub hint: &'a str,
    /// Yang ditulis saat tidak ada pilihan yang cocok.
    pub empty: &'a str,
    pub width: f32,
}

impl Combo<'_> {
    /// Mengembalikan ketikan yang baru berubah, supaya bisa dicarikan di tempat lain.
    pub fn show(self, ui: &mut Ui, chosen: &mut String) -> Option<String> {
        let id = ui.make_persistent_id(self.salt);
        let popup = id.with("daftar");
        let open = Popup::is_id_open(ui.ctx(), popup);
        let mut t: Typing = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        if open {
            // Panah dan Enter dipakai daftar, jadi diambil sebelum kolom teks membacanya.
            ui.input_mut(|i| {
                t.at = (t.at + i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowDown))
                    .saturating_sub(i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowUp));
            });
        }
        let mut closed = chosen.clone();
        let (text, hint) =
            if open { (&mut t.text, if chosen.is_empty() { self.hint } else { chosen.as_str() }) } else { (&mut closed, self.hint) };
        let r = ui.add(TextEdit::singleline(text).id(id).hint_text(hint).char_limit(60).desired_width(self.width));
        let typed = (open && r.changed()).then(|| t.text.clone());
        if typed.is_some() {
            t.at = 0;
        }
        let mut command = None;
        if !open && (r.gained_focus() || r.clicked()) {
            t = Typing::default();
            command = Some(SetOpenCommand::Bool(true));
        }
        let matching = matching(self.options, &t.text);
        t.at = t.at.min(matching.len().saturating_sub(1));
        let mut picked = None;
        if open && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            picked = matching.get(t.at).copied();
            command = Some(SetOpenCommand::Bool(false));
        } else if open && (ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Tab))) {
            command = Some(SetOpenCommand::Bool(false));
        }
        let shown = Popup::from_response(&r)
            .id(popup)
            .open_memory(command)
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .width(r.rect.width())
            .gap(4.0)
            .show(|ui| {
                ui.set_width(r.rect.width() - 12.0);
                if matching.is_empty() {
                    ui.add(egui::Label::new(RichText::new(self.empty).color(theme::MUTED)).wrap());
                    return;
                }
                ScrollArea::vertical().max_height(ROW * VISIBLE).show_rows(
                    ui,
                    ROW - ui.spacing().item_spacing.y,
                    matching.len(),
                    |ui, rows| {
                        for n in rows {
                            let name = matching[n];
                            let on = n == t.at || name == chosen;
                            let size = [ui.available_width(), ROW - ui.spacing().item_spacing.y];
                            let b = egui::Button::selectable(on, (name, egui::Atom::grow())).truncate();
                            if ui.add_sized(size, b).clicked() {
                                picked = Some(name);
                            }
                        }
                    },
                );
            });
        if let Some(name) = picked {
            name.clone_into(chosen);
            Popup::close_id(ui.ctx(), popup);
            ui.memory_mut(|m| m.surrender_focus(id));
        } else if open && shown.is_some_and(|p| p.response.clicked_elsewhere()) && !r.clicked() {
            Popup::close_id(ui.ctx(), popup);
        }
        ui.data_mut(|d| d.insert_temp(id, t));
        typed
    }
}

/// Yang diawali ketikan didahulukan, lalu yang memuatnya di tengah.
fn matching<'a>(options: &'a [String], typed: &str) -> Vec<&'a str> {
    let typed = typed.trim().to_lowercase();
    let rank = |o: &&str| o.to_lowercase().find(&typed).map(|at| usize::from(at > 0));
    let mut v: Vec<_> = options.iter().map(String::as_str).filter(|o| rank(o).is_some()).collect();
    v.sort_by_key(rank);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_narrows_the_list_without_losing_its_order() {
        let all = ["Game", "Musik", "Main game", "Gaya hidup"].map(String::from);
        assert_eq!(matching(&all, ""), ["Game", "Musik", "Main game", "Gaya hidup"]);
        assert_eq!(matching(&all, " ga"), ["Game", "Gaya hidup", "Main game"]);
        assert!(matching(&all, "xyz").is_empty());
    }
}
