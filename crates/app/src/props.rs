//! Pengaturan sumber yang dipilih.
use crate::app::{App, Devices};
use crate::icons::{self, Icon};
use crate::theme;
use eframe::egui::{self, Color32, ComboBox, DragValue, Pos2, Rect, RichText, ScrollArea, Slider, TextEdit, Ui};
use zionly_domain::model::*;
use zionly_media::platform::Choice;

pub fn color(ui: &mut Ui, c: &mut [u8; 4]) {
    let mut v = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
    if ui.color_edit_button_srgba(&mut v).changed() {
        *c = v.to_srgba_unmultiplied();
    }
}

pub fn row(ui: &mut Ui, name: &str, body: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size([104.0, 28.0].into(), egui::Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), theme::MUTED);
        body(ui);
    });
}

fn section(ui: &mut Ui, name: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(name).font(theme::bold(13.5)));
}

pub fn pick(ui: &mut Ui, id: &str, list: &[Choice], current: &mut String) -> Option<String> {
    let name = list.iter().find(|c| c.id == *current).map_or(if current.is_empty() { "Pilih" } else { current.as_str() }, |c| &c.name);
    let mut chosen = None;
    ComboBox::from_id_salt(id).selected_text(name).width(170.0).truncate().show_ui(ui, |ui| {
        if list.is_empty() {
            ui.label("Tidak ada yang ditemukan");
        }
        for c in list {
            if ui.selectable_label(c.id == *current, &c.name).clicked() {
                chosen = Some(c.name.clone());
                current.clone_from(&c.id);
            }
        }
    });
    chosen
}

const WIDTH: f32 = 310.0;
const MARGIN: f32 = 14.0;

/// Sisi pratinjau yang paling sedikit menutupi sumber yang sedang diatur. Bila sama, sisi kiri, dekat daftar sumber.
fn free_side(area: Rect, chosen: &[Option<Rect>]) -> Pos2 {
    let w = WIDTH + 2.0 * MARGIN;
    let covered = |at: Pos2| -> f32 {
        let panel = Rect::from_min_size(at, [w, area.height()].into());
        chosen.iter().flatten().map(|c| c.intersect(panel)).filter(Rect::is_positive).map(|c| c.area()).sum()
    };
    let (left, right) = (area.min, Pos2::new((area.right() - w).max(area.left()), area.top()));
    if covered(right) < covered(left) { right } else { left }
}

/// Panel mengambang untuk satu sumber. Tidak menggeser atau mengunci bagian lain, supaya hasilnya langsung terlihat
/// dan tombol siaran tetap bisa ditekan.
pub fn window(app: &mut App, ctx: &egui::Context, p: &mut Project) {
    let mut open = true;
    // Batas bawahnya di atas mixer.
    let area = app.preview.area.unwrap_or(ctx.content_rect());
    let room = (area.height() - 78.0).max(240.0);
    let mut w = egui::Window::new(RichText::new("Pengaturan sumber").font(theme::bold(14.0)))
        .id(egui::Id::unique("pengaturan-sumber"))
        .frame(egui::Frame::window(&ctx.global_style()).inner_margin(MARGIN))
        .open(&mut open)
        .collapsible(false)
        .resizable(false);
    if app.props_last.is_none() {
        w = w.current_pos(p.settings.props_at.map_or_else(|| free_side(area, &app.preview.chosen), Pos2::from));
    }
    let shown = w.show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.set_max_height(room);
        show(app, ui, p);
    });
    if let Some(r) = shown {
        let at = r.response.rect.min;
        if app.props_last.is_some_and(|last| last != at) && ctx.input(|i| i.pointer.is_decidedly_dragging()) {
            p.settings.props_at = Some(at.into());
        }
        app.props_last = Some(at);
    }
    app.props &= open;
}

fn show(app: &mut App, ui: &mut Ui, p: &mut Project) {
    let o = p.orientation.index();
    let Some(id) = app.selected else {
        ui.add(
            egui::Label::new(
                RichText::new("Pilih sumber di daftar atau klik langsung di pratinjau untuk mengatur isinya.").color(theme::MUTED),
            )
            .wrap(),
        );
        return;
    };
    let devices = app.devices.lock().clone();
    let error = app.engine.errors.lock().get(&id).cloned();
    let fresh = p.next_id + 1;
    let Some(i) = p.item_mut(id) else { return };
    let mut used_id = false;
    ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        ui.add(TextEdit::singleline(&mut i.name).char_limit(40).desired_width(f32::INFINITY).font(egui::TextStyle::Heading));
        ui.label(RichText::new(i.kind.label()).size(12.0).color(theme::MUTED));
        if let Some(e) = error {
            ui.horizontal(|ui| {
                icons::label(ui, Icon::Warning, 16.0, theme::LIVE);
                ui.add(egui::Label::new(RichText::new(e).color(theme::LIVE)).wrap());
            });
        }
        used_id = content(app, ui, i, &devices, fresh);
        look(ui, i);
        if let Some(pose) = &mut i.pose[o] {
            section(ui, "Posisi");
            ui.add_enabled_ui(!i.locked, |ui| {
                row(ui, "Tengah", |ui| {
                    ui.add(DragValue::new(&mut pose.cx).speed(1.0).max_decimals(0).prefix("X "));
                    ui.add(DragValue::new(&mut pose.cy).speed(1.0).max_decimals(0).prefix("Y "));
                });
                row(ui, "Ukuran", |ui| {
                    let ratio = pose.h / pose.w.max(1.0);
                    if ui.add(DragValue::new(&mut pose.w).speed(1.0).range(8.0..=8000.0).max_decimals(0).prefix("L ")).changed() {
                        pose.h = pose.w * ratio;
                    }
                    if ui.add(DragValue::new(&mut pose.h).speed(1.0).range(8.0..=8000.0).max_decimals(0).prefix("T ")).changed() {
                        pose.w = pose.h / ratio;
                    }
                });
                row(ui, "Putar", |ui| {
                    ui.add(Slider::new(&mut pose.rot, -180.0..=180.0).max_decimals(0).suffix("°"));
                });
            });
        }
    });
    if used_id {
        p.next_id = fresh;
    }
}

fn style(ui: &mut Ui, s: &mut TextStyle, full: bool) {
    section(ui, "Gaya teks");
    row(ui, "Warna", |ui| {
        color(ui, &mut s.color);
        ui.checkbox(&mut s.bold, "Tebal");
    });
    row(ui, "Jenis huruf", |ui| {
        ui.add(TextEdit::singleline(&mut s.font).desired_width(160.0)).on_hover_text("Nama huruf yang terpasang di komputer ini");
    });
    if full {
        row(ui, "Ukuran", |ui| {
            ui.add(Slider::new(&mut s.size, 16.0..=300.0).max_decimals(0));
        });
        row(ui, "Rata", |ui| {
            for (n, t) in ["Kiri", "Tengah", "Kanan"].iter().enumerate() {
                ui.selectable_value(&mut s.align, n as u8, *t);
            }
        });
        row(ui, "Latar", |ui| color(ui, &mut s.background));
        row(ui, "Garis tepi", |ui| {
            color(ui, &mut s.outline_color);
            ui.spacing_mut().slider_width = 84.0;
            ui.add(Slider::new(&mut s.outline, 0.0..=20.0).max_decimals(0));
        });
    }
}

/// Mengembalikan true bila `fresh` dipakai sebagai id baru.
fn content(app: &App, ui: &mut Ui, i: &mut Item, d: &Devices, fresh: Id) -> bool {
    section(ui, "Isi");
    let mut used = false;
    let refresh = |ui: &mut Ui| {
        if ui.small_button("Muat ulang daftar").clicked() {
            app.refresh_devices();
        }
    };
    match &mut i.kind {
        Kind::Camera { device, width, height, fps } => {
            row(ui, "Perangkat", |ui| {
                pick(ui, "kamera", &d.cameras, device);
            });
            row(ui, "Resolusi", |ui| {
                ComboBox::from_id_salt("res").selected_text(format!("{width}×{height}")).show_ui(ui, |ui| {
                    for (w, h) in [(640, 480), (1280, 720), (1920, 1080)] {
                        if ui.selectable_label(*width == w, format!("{w}×{h}")).clicked() {
                            (*width, *height) = (w, h);
                        }
                    }
                });
                ComboBox::from_id_salt("fps").selected_text(format!("{fps} fps")).width(60.0).show_ui(ui, |ui| {
                    ui.selectable_value(fps, 30, "30 fps");
                    ui.selectable_value(fps, 60, "60 fps");
                });
            });
            ui.label(RichText::new("Capture card dan kamera virtual OBS juga muncul di daftar ini.").size(12.0).color(theme::MUTED));
            refresh(ui);
        }
        Kind::Display { id, cursor } => {
            row(ui, "Layar", |ui| {
                pick(ui, "layar", &d.displays, id);
            });
            ui.checkbox(cursor, "Tampilkan kursor");
            refresh(ui);
        }
        Kind::Window { id, title } => {
            row(ui, "Jendela", |ui| {
                if let Some(t) = pick(ui, "jendela", &d.windows, id) {
                    *title = t;
                }
            });
            refresh(ui);
        }
        Kind::Portal { request } => {
            ui.label(RichText::new("Pilihan layar atau jendela diatur lewat dialog sistem.").color(theme::MUTED));
            if ui.button("Pilih layar lagi").clicked() {
                *request = fresh;
                used = true;
            }
        }
        Kind::Phone { device, view, sound } => {
            let found = app.phones.lock().clone();
            match &found {
                Some(Ok(list)) => {
                    row(ui, "Ponsel", |ui| {
                        // Kosong berarti ponsel pertama, jadi namanya langsung ditampilkan.
                        let mut shown =
                            if device.is_empty() { list.first().map(|c| c.id.clone()).unwrap_or_default() } else { device.clone() };
                        if pick(ui, "ponsel", list, &mut shown).is_some() {
                            *device = shown;
                        }
                    });
                }
                Some(Err(why)) => {
                    ui.add(egui::Label::new(why).wrap().selectable(true));
                }
                None => app.find_phones(),
            }
            if ui.small_button("Cari lagi").clicked() {
                app.find_phones();
            }
            row(ui, "Tampilkan", |ui| {
                let name = |v| match v {
                    PhoneView::Screen => "Layar",
                    PhoneView::Back => "Kamera belakang",
                    PhoneView::Front => "Kamera depan",
                };
                ComboBox::from_id_salt("tampilan-ponsel").selected_text(name(*view)).width(170.0).show_ui(ui, |ui| {
                    for v in [PhoneView::Screen, PhoneView::Back, PhoneView::Front] {
                        ui.selectable_value(view, v, name(v));
                    }
                });
            });
            ui.checkbox(sound, if *view == PhoneView::Screen { "Suara ponsel" } else { "Mikrofon ponsel" });
            let about = if *view == PhoneView::Screen {
                "Suara butuh Android 11 ke atas, dan ponselnya sendiri menjadi senyap."
            } else {
                "Kamera butuh Android 12 ke atas."
            };
            ui.add(egui::Label::new(RichText::new(about).size(12.0).color(theme::MUTED)).wrap());
        }
        Kind::Network { url, sound } => {
            address(ui, url, "rtsp://192.168.1.20:8554/live");
            ui.checkbox(sound, "Dengan suara");
            let about = "Alamatnya ada di aplikasi kamera ponsel atau buku panduan kamera IP. Alamat ini tersimpan di berkas proyek, termasuk sandinya bila ada.";
            ui.add(egui::Label::new(RichText::new(about).size(12.0).color(theme::MUTED)).wrap());
        }
        Kind::Image { path } => file(ui, path, "Gambar", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]),
        Kind::Video { path, looped } => {
            file(ui, path, "Video", &["mp4", "mkv", "webm", "mov", "avi", "gif"]);
            ui.checkbox(looped, "Ulangi terus");
        }
        Kind::Text { text, style: s } => {
            ui.add(TextEdit::multiline(text).desired_rows(3).desired_width(f32::INFINITY));
            style(ui, s, true);
        }
        Kind::Color { a, b, angle } => {
            row(ui, "Warna", |ui| {
                color(ui, a);
                color(ui, b);
            });
            row(ui, "Arah gradasi", |ui| {
                ui.add(Slider::new(angle, 0.0..=360.0).max_decimals(0).suffix("°"));
            });
        }
        Kind::Web { url, width, height, mute } => {
            address(ui, url, "https://");
            row(ui, "Ukuran", |ui| {
                ui.add(DragValue::new(width).range(64..=1920));
                ui.add(DragValue::new(height).range(64..=1920));
            });
            ui.checkbox(mute, "Bisukan halaman");
            ui.label(RichText::new("Suara halaman masuk lewat kanal Suara komputer. Halaman web memakai prosesor dan memori lebih banyak daripada widget bawaan.").size(12.0).color(theme::MUTED));
        }
        Kind::Timer { seconds, left_ms, ends_ms, done, style: s } => {
            row(ui, "Durasi", |ui| {
                let (mut m, mut sec) = (*seconds / 60, *seconds % 60);
                let a = ui.add(DragValue::new(&mut m).range(0..=599).suffix(" mnt")).changed();
                let b = ui.add(DragValue::new(&mut sec).range(0..=59).suffix(" dtk")).changed();
                if a || b {
                    *seconds = m * 60 + sec;
                    *left_ms = *seconds * 1000;
                    *ends_ms = None;
                }
            });
            ui.horizontal(|ui| {
                match *ends_ms {
                    Some(e) => {
                        if ui.button("Jeda").clicked() {
                            *left_ms = e.saturating_sub(now_ms());
                            *ends_ms = None;
                        }
                    }
                    None => {
                        if ui.button("Mulai").clicked() {
                            if *left_ms == 0 {
                                *left_ms = *seconds * 1000;
                            }
                            *ends_ms = Some(now_ms() + *left_ms);
                        }
                    }
                }
                if ui.button("Ulang dari awal").clicked() {
                    *left_ms = *seconds * 1000;
                    *ends_ms = None;
                }
            });
            row(ui, "Saat habis", |ui| {
                ui.add(TextEdit::singleline(done).hint_text("00:00").desired_width(160.0));
            });
            style(ui, s, true);
        }
        Kind::Clock { seconds, style: s } => {
            ui.checkbox(seconds, "Tampilkan detik");
            style(ui, s, true);
        }
        Kind::Goal { label, metric, value, target, color: c, style: s } => {
            row(ui, "Judul", |ui| {
                ui.add(TextEdit::singleline(label).desired_width(160.0));
            });
            row(ui, "Mengikuti", |ui| {
                let name = |m| match m {
                    Metric::Manual => "Diisi sendiri",
                    Metric::Follows => "Pengikut baru",
                    Metric::Likes => "Suka",
                    Metric::Diamonds => "Koin dari gift",
                };
                ComboBox::from_id_salt("metrik").selected_text(name(*metric)).show_ui(ui, |ui| {
                    for m in [Metric::Follows, Metric::Likes, Metric::Diamonds, Metric::Manual] {
                        ui.selectable_value(metric, m, name(m));
                    }
                });
            });
            if *metric == Metric::Manual {
                row(ui, "Angka", |ui| {
                    ui.add(DragValue::new(value));
                    if ui.button("+1").clicked() {
                        *value = value.saturating_add(1);
                    }
                });
            }
            row(ui, "Target", |ui| {
                ui.add(DragValue::new(target).range(1..=100_000_000));
            });
            row(ui, "Warna bar", |ui| color(ui, c));
            style(ui, s, false);
        }
        Kind::Alert { gift, follow, share, min_diamonds, seconds, color: c, style: s } => {
            ui.checkbox(gift, "Gift");
            ui.add_enabled_ui(*gift, |ui| {
                row(ui, "Nilai minimal", |ui| {
                    ui.add(DragValue::new(min_diamonds).suffix(" koin"));
                });
            });
            ui.checkbox(follow, "Pengikut baru");
            ui.checkbox(share, "LIVE dibagikan");
            row(ui, "Lama tampil", |ui| {
                ui.add(Slider::new(seconds, 2.0..=15.0).max_decimals(0).suffix(" dtk"));
            });
            row(ui, "Warna", |ui| color(ui, c));
            ui.label(RichText::new("Gambar dan suara per gift diatur di panel LIVE, menu Gift saya.").size(12.0).color(theme::MUTED));
            style(ui, s, false);
        }
        Kind::ChatBox { rows, gifts, color: c, style: s } => {
            row(ui, "Tinggi", |ui| {
                ui.add(Slider::new(rows, 2..=20).suffix(" baris"));
            });
            row(ui, "Ukuran teks", |ui| {
                ui.add(Slider::new(&mut s.size, 18.0..=44.0).max_decimals(0));
            });
            ui.checkbox(gifts, "Tampilkan gift");
            row(ui, "Warna nama", |ui| color(ui, c));
            style(ui, s, false);
        }
        Kind::Ranking { rows, color: c, style: s } => {
            row(ui, "Jumlah", |ui| {
                ui.add(Slider::new(rows, 1..=10).suffix(" orang"));
            });
            row(ui, "Warna", |ui| color(ui, c));
            style(ui, s, false);
        }
        Kind::Poll { question, options, color: c, style: s } => {
            ui.add(TextEdit::singleline(question).desired_width(f32::INFINITY));
            let mut gone = None;
            let removable = options.len() > 2;
            for (n, opt) in options.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("{}.", n + 1));
                    ui.add(TextEdit::singleline(opt).desired_width(190.0));
                    if removable && icons::button(ui, Icon::Close, "Hapus pilihan").clicked() {
                        gone = Some(n);
                    }
                });
            }
            gone.map(|n| options.remove(n));
            if options.len() < 6 && ui.button("Tambah pilihan").clicked() {
                options.push(String::new());
            }
            let mut feed = app.engine.feed.lock();
            ui.horizontal(|ui| {
                if feed.poll.open && feed.poll.options == options.len() {
                    if ui.button("Tutup polling").clicked() {
                        feed.poll.open = false;
                    }
                    ui.label(RichText::new(format!("{} suara", feed.poll.counts().iter().sum::<u32>())).color(theme::OK));
                } else if ui.button("Mulai polling baru").clicked() {
                    feed.poll.start(options.len());
                }
            });
            row(ui, "Warna bar", |ui| color(ui, c));
            style(ui, s, false);
        }
    }
    used
}

/// Alamat baru dipakai setelah selesai diketik, supaya halaman tidak dimuat di setiap huruf.
fn address(ui: &mut Ui, url: &mut String, hint: &str) {
    let id = ui.scope_id().with("alamat");
    let mut draft = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| url.clone());
    let r = ui.add(TextEdit::singleline(&mut draft).hint_text(hint).desired_width(f32::INFINITY));
    if r.lost_focus() {
        draft.trim().clone_into(url);
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, draft));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
}

pub fn file(ui: &mut Ui, path: &mut std::path::PathBuf, kind: &str, ext: &[&str]) {
    let name = path.file_name().map_or("Belum dipilih".into(), |n| n.to_string_lossy().into_owned());
    ui.add(egui::Label::new(name).truncate());
    if ui.button("Pilih berkas").clicked()
        && let Some(f) = rfd::FileDialog::new().add_filter(kind, ext).pick_file()
    {
        *path = f;
    }
}

fn percent(ui: &mut Ui, value: &mut f32) -> egui::Response {
    ui.add(Slider::new(value, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)))
}

fn face(ui: &mut Ui, look: &mut Option<FaceLook>) {
    let mut on = look.is_some();
    if ui.checkbox(&mut on, "Aktif").changed() {
        *look = on.then(FaceLook::default);
    }
    let Some(f) = look else { return };
    let note = |ui: &mut Ui, t: &str| {
        ui.add(egui::Label::new(RichText::new(t).size(12.0).color(theme::MUTED)).wrap());
    };
    ui.checkbox(&mut f.hide, "Samarkan wajah");
    if f.hide {
        note(
            ui,
            "Wajah ditutup kotak-kotak besar. Jangan diandalkan untuk merahasiakan identitas: wajah yang menoleh jauh atau baru masuk gambar bisa luput sesaat.",
        );
        return;
    }
    for (value, name) in [
        (&mut f.smooth, "Haluskan kulit"),
        (&mut f.glow, "Cerahkan"),
        (&mut f.slim, "Tiruskan"),
        (&mut f.eyes, "Besarkan mata"),
        (&mut f.blush, "Rona pipi"),
        (&mut f.lips, "Warna bibir"),
    ] {
        row(ui, name, |ui| {
            percent(ui, value);
        });
    }
    if f.lips > 0.0 {
        row(ui, "", |ui| {
            ui.color_edit_button_srgb(&mut f.lip_color);
        });
    }
    row(ui, "Masker", |ui| {
        ComboBox::from_id_salt("masker").selected_text(f.mask.label()).width(170.0).show_ui(ui, |ui| {
            for m in Mask::ALL {
                ui.selectable_value(&mut f.mask, m, m.label());
            }
        });
    });
    note(ui, "Mengikuti satu wajah yang paling jelas. Pemakaian prosesor bertambah selama aktif.");
}

fn look(ui: &mut Ui, i: &mut Item) {
    use Kind::{Alert, ChatBox, Clock, Color, Goal, Poll, Ranking, Text, Timer};
    // Gambar yang dibuat aplikasi sendiri tidak memuat orang atau green screen.
    let drawn = matches!(
        i.kind,
        Text { .. }
            | Color { .. }
            | Timer { .. }
            | Clock { .. }
            | Goal { .. }
            | Alert { .. }
            | ChatBox { .. }
            | Ranking { .. }
            | Poll { .. }
    );
    let l = &mut i.look;
    section(ui, "Tampilan");
    row(ui, "Kejelasan", |ui| {
        percent(ui, &mut l.opacity);
    });
    row(ui, "Sudut bulat", |ui| {
        percent(ui, &mut l.radius);
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut l.flip_h, "Cermin");
        ui.checkbox(&mut l.flip_v, "Balik atas bawah");
    });
    egui::CollapsingHeader::new("Potong").id_salt("potong").show(ui, |ui| {
        for (n, name) in ["Kiri", "Atas", "Kanan", "Bawah"].iter().enumerate() {
            let max = 0.95 - l.crop[(n + 2) % 4];
            row(ui, name, |ui| {
                ui.add(Slider::new(&mut l.crop[n], 0.0..=max.max(0.0)).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
            });
        }
        ui.label(RichText::new("Bisa juga dengan menahan Ctrl atau Alt sambil menarik sisi di pratinjau.").size(12.0).color(theme::MUTED));
    });
    egui::CollapsingHeader::new("Filter warna").id_salt("warna").show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            // Kecerahan, kontras, saturasi, rona, suhu warna.
            for (name, tone) in [
                ("Asli", [0.0, 1.0, 1.0, 0.0, 0.0]),
                ("Cerah", [0.06, 1.08, 1.1, 0.0, 0.0]),
                ("Hangat", [0.02, 1.05, 1.1, 0.0, 0.35]),
                ("Sejuk", [0.02, 1.05, 1.0, 0.0, -0.3]),
                ("Pekat", [0.0, 1.2, 1.3, 0.0, 0.0]),
                ("Lembut", [0.05, 0.88, 0.85, 0.0, 0.1]),
                ("Hitam putih", [0.0, 1.1, 0.0, 0.0, 0.0]),
            ] {
                if ui.selectable_label(l.tone() == tone, name).clicked() {
                    [l.brightness, l.contrast, l.saturation, l.hue, l.warmth] = tone;
                }
            }
        });
        row(ui, "Kecerahan", |ui| {
            ui.add(Slider::new(&mut l.brightness, -0.5..=0.5).max_decimals(2));
        });
        row(ui, "Kontras", |ui| {
            ui.add(Slider::new(&mut l.contrast, 0.0..=2.0).max_decimals(2));
        });
        row(ui, "Saturasi", |ui| {
            ui.add(Slider::new(&mut l.saturation, 0.0..=2.0).max_decimals(2));
        });
        row(ui, "Suhu warna", |ui| {
            ui.add(Slider::new(&mut l.warmth, -1.0..=1.0).max_decimals(2)).on_hover_text("Kiri lebih biru, kanan lebih kuning");
        });
        row(ui, "Rona", |ui| {
            ui.add(Slider::new(&mut l.hue, -180.0..=180.0).max_decimals(0).suffix("°"));
        });
        row(ui, "Ketajaman", |ui| {
            percent(ui, &mut l.sharpness);
        });
    });
    if drawn {
        return;
    }
    egui::CollapsingHeader::new("Latar kamera").id_salt("latar").show(ui, |ui| {
        let now = l.backdrop.map(|b| b.mode);
        ui.horizontal(|ui| {
            for (mode, name) in [(None, "Asli"), (Some(BackdropMode::Blur), "Buram"), (Some(BackdropMode::Remove), "Hapus")] {
                if ui.selectable_label(now == mode, name).clicked() {
                    l.backdrop = mode.map(|mode| Backdrop { mode, ..l.backdrop.unwrap_or_default() });
                }
            }
        });
        if let Some(b) = &mut l.backdrop {
            if b.mode == BackdropMode::Blur {
                row(ui, "Kekuatan", |ui| {
                    percent(ui, &mut b.blur);
                });
            }
            row(ui, "Tepi", |ui| {
                ui.add(Slider::new(&mut b.edge, -1.0..=1.0)).on_hover_text("Kiri melebar, kanan menyempit");
            });
            ui.label(
                RichText::new("Mengenali orang di gambar tanpa green screen. Pemakaian prosesor bertambah selama aktif.")
                    .size(12.0)
                    .color(theme::MUTED),
            );
        }
    });
    egui::CollapsingHeader::new("Efek wajah").id_salt("wajah").show(ui, |ui| face(ui, &mut l.face));
    egui::CollapsingHeader::new("Hapus latar warna (green screen)").id_salt("kunci").show(ui, |ui| {
        let mut on = l.chroma.is_some();
        if ui.checkbox(&mut on, "Aktif").changed() {
            l.chroma = on.then(Chroma::default);
        }
        if let Some(c) = &mut l.chroma {
            row(ui, "Warna latar", |ui| {
                ui.color_edit_button_srgb(&mut c.color);
            });
            row(ui, "Toleransi", |ui| {
                ui.add(Slider::new(&mut c.tolerance, 0.02..=0.6));
            });
            row(ui, "Kehalusan", |ui| {
                ui.add(Slider::new(&mut c.softness, 0.0..=0.4));
            });
            row(ui, "Pantulan", |ui| {
                percent(ui, &mut c.spill);
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_opens_beside_the_source() {
        let area = Rect::from_min_max([280.0, 60.0].into(), [1060.0, 680.0].into());
        let at = |x0: f32, x1: f32| Some(Rect::from_min_max([x0, 200.0].into(), [x1, 400.0].into()));
        assert_eq!(free_side(area, &[None, at(300.0, 500.0)]).x, area.right() - WIDTH - 2.0 * MARGIN);
        assert_eq!(free_side(area, &[None, at(850.0, 1050.0)]), area.min);
        assert_eq!(free_side(area, &[None, None]), area.min);
        assert_eq!(free_side(area, &[None, at(280.0, 1060.0)]), area.min);
    }
}
