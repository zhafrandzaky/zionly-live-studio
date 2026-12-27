//! Audio mixer di bagian bawah.
use crate::app::App;
use crate::dialogs::Dialog;
use crate::icons::{self, Icon};
use crate::{templates, theme};
use eframe::egui::{self, ComboBox, Rect, RichText, ScrollArea, Sense, Slider, Ui, Vec2};
use std::sync::atomic::Ordering;
use zionly_domain::model::*;
use zionly_media::audio::{EFFECTS, from_db, to_db};

fn meter(ui: &mut Ui, level: f32, w: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
    ui.painter().rect_filled(r, 3.0, theme::BASE);
    let t = (to_db(level) + 60.0) / 60.0;
    if t > 0.0 {
        let c = if t > 0.97 {
            theme::LIVE
        } else if t > 0.85 {
            theme::ACCENT
        } else {
            theme::OK
        };
        ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width() * t.min(1.0), 6.0)), 3.0, c);
    }
}

fn volume(ui: &mut Ui, v: &mut f32) {
    let mut db = to_db(*v);
    let text = |d: f64, _: std::ops::RangeInclusive<usize>| if d <= -59.9 { "mati".into() } else { format!("{d:.0} dB") };
    ui.spacing_mut().slider_width = 78.0;
    if ui.add(Slider::new(&mut db, -60.0..=12.0).custom_formatter(text)).changed() {
        *v = from_db(db);
    }
}

const STRIP: f32 = 142.0;

fn strip(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(theme::RAISED).corner_radius(9).inner_margin(10).show(ui, |ui| {
        ui.set_width(STRIP);
        ui.set_height(112.0);
        ui.vertical(body);
    });
}

fn title(ui: &mut Ui, icon: Icon, name: &str) {
    icons::label(ui, icon, 17.0, theme::MUTED);
    ui.add(egui::Label::new(RichText::new(name).font(theme::bold(13.0))).truncate());
}

/// Tombol bisu dan dengarkan. `heard` berarti suaranya sudah terdengar tanpa diputar ulang.
fn switches(ui: &mut Ui, (on, off): (Icon, Icon), muted: &mut bool, monitor: &mut bool, heard: bool) {
    let (icon, tip, color) = if *muted { (off, "Bunyikan", theme::LIVE) } else { (on, "Bisukan", theme::TEXT) };
    if icons::tinted(ui, icon, tip, color, *muted).clicked() {
        *muted = !*muted;
    }
    if heard {
        ui.add_enabled_ui(false, |ui| {
            icons::tinted(ui, Icon::Headphones, "Dengarkan di headphone", theme::MUTED, false)
                .on_disabled_hover_text("Sudah terdengar di perangkat yang Anda pakai mendengarkan");
        });
    } else if icons::toggle(ui, Icon::Headphones, "Dengarkan di headphone", *monitor).clicked() {
        *monitor = !*monitor;
    }
}

const SPEAKER: (Icon, Icon) = (Icon::Speaker, Icon::SpeakerOff);

fn trouble(ui: &mut Ui, text: &str, why: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(theme::LIVE)).truncate()).on_hover_text(why);
}

/// Pilihan speaker atau headphone untuk mendengarkan. Daftarnya mengikuti perangkat yang sedang terpasang.
pub fn headphones(app: &mut App, ui: &mut Ui, chosen: &mut String, width: f32) {
    const DEFAULT: &str = "Bawaan sistem";
    let list = app.devices.lock().outputs.clone();
    let name = match list.iter().find(|c| c.id == *chosen) {
        _ if chosen.is_empty() => DEFAULT,
        Some(c) => &c.name,
        None => "Tidak terpasang",
    };
    let failed = app.engine.mixer.headphones_failed.load(Ordering::Relaxed);
    let text = RichText::new(name).color(if failed || name == "Tidak terpasang" { theme::LIVE } else { theme::TEXT });
    let r = ComboBox::from_id_salt("dengarkan-di").selected_text(text).width(width).height(300.0).truncate().show_ui(ui, |ui| {
        ui.selectable_value(chosen, String::new(), DEFAULT);
        for c in &list {
            ui.selectable_value(chosen, c.id.clone(), &c.name);
        }
    });
    if r.inner.is_some() {
        app.find_audio(ui.ctx());
    }
    r.response.on_hover_text(if failed {
        "Perangkat ini tidak bisa dibuka. Periksa sambungannya atau pilih yang lain."
    } else {
        "Speaker atau headphone untuk mendengarkan suara dari Zionly"
    });
}

pub fn show(app: &mut App, ui: &mut Ui, p: &mut Project) {
    let levels = app.engine.mixer.levels.lock().clone();
    let failed = app.engine.mixer.failed.lock().clone();
    let already = app.engine.mixer.already_heard.lock().clone();
    let no_sound = app.engine.no_sound.lock().clone();
    let level = |id: Id| levels.get(&id).copied().unwrap_or(0.0);
    ScrollArea::horizontal().id_salt("mixer").auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            for a in &mut p.audio {
                strip(ui, |ui| {
                    let mic = matches!(a.device, AudioDevice::Mic(_));
                    let look = if mic { (Icon::Mic, Icon::MicOff) } else { SPEAKER };
                    ui.horizontal(|ui| {
                        ui.set_max_width(STRIP);
                        title(ui, look.0, &a.name);
                    });
                    if failed.contains(&a.id) {
                        trouble(
                            ui,
                            "Tidak bisa dibuka",
                            "Perangkat ini tidak bisa dibuka. Periksa sambungannya atau pilih perangkat lain di pengaturan audio.",
                        );
                    } else {
                        meter(ui, level(a.id), STRIP);
                    }
                    volume(ui, &mut a.volume);
                    ui.horizontal(|ui| {
                        switches(ui, look, &mut a.muted, &mut a.monitor, already.contains(&a.id));
                        if icons::button(ui, Icon::Sliders, "Pengaturan audio").clicked() {
                            app.dialog = Some(Dialog::Audio(a.id));
                        }
                    });
                });
            }
            for i in p.scene_mut().items.iter_mut().filter(|i| i.visible && i.kind.has_sound()) {
                strip(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_max_width(STRIP);
                        title(ui, templates::icon(&i.kind), &i.name);
                    });
                    if let Some(why) = no_sound.get(&i.id) {
                        let help = "Halamannya tampil tanpa suara. Perbarui Chrome atau Edge, lalu buka ulang Zionly.";
                        trouble(ui, "Suara tidak bisa diambil", &format!("{help} Sebabnya: {why}"));
                    } else {
                        meter(ui, level(i.id), STRIP);
                    }
                    volume(ui, &mut i.volume);
                    let mut monitor = i.monitored();
                    ui.horizontal(|ui| switches(ui, SPEAKER, &mut i.muted, &mut monitor, false));
                    if monitor != i.monitored() {
                        i.monitor = Some(monitor);
                    }
                });
            }
            let effects = level(EFFECTS) > 0.001;
            if effects || !p.sounds.is_empty() || p.gifts.iter().any(|g| g.sound.is_some()) {
                let s = &mut p.settings;
                strip(ui, |ui| {
                    ui.horizontal(|ui| title(ui, Icon::Wave, "Efek dan gift"));
                    meter(ui, level(EFFECTS), STRIP);
                    volume(ui, &mut s.effects_volume);
                    ui.horizontal(|ui| {
                        switches(ui, SPEAKER, &mut s.effects_muted, &mut s.hear_effects, false);
                        if effects && icons::button(ui, Icon::Stop, "Hentikan efek").clicked() {
                            app.engine.mixer.stop_effects();
                        }
                    });
                });
            }
            strip(ui, |ui| {
                let m = *app.engine.mixer.master.lock();
                ui.horizontal(|ui| {
                    title(ui, Icon::Live, "Hasil akhir");
                    let text = if m > 0.001 { format!("{:.0} dB", to_db(m)) } else { "hening".into() };
                    ui.label(RichText::new(text).size(12.0).color(theme::MUTED));
                });
                meter(ui, m, STRIP);
                ui.label(RichText::new("Dengarkan di").size(12.0).color(theme::MUTED));
                headphones(app, ui, &mut p.settings.headphones, STRIP);
            });
            if icons::button(ui, Icon::Plus, "Tambah kanal audio").clicked() {
                let id = p.new_id();
                let device = AudioDevice::Mic("default".into());
                p.audio.push(AudioInput {
                    id,
                    name: "Mikrofon tambahan".into(),
                    device,
                    volume: 1.0,
                    muted: false,
                    mono: false,
                    denoise: false,
                    no_echo: false,
                    delay_ms: 0,
                    monitor: false,
                });
                app.dialog = Some(Dialog::Audio(id));
            }
        });
    });
}
