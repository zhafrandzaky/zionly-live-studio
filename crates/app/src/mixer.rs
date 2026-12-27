//! Audio mixer di bagian bawah.
use crate::app::App;
use crate::dialogs::Dialog;
use crate::icons::{self, Icon};
use crate::{templates, theme};
use eframe::egui::{self, ComboBox, Rect, RichText, ScrollArea, Sense, Slider, Ui, Vec2};
use std::sync::atomic::Ordering;
use zionly_domain::model::*;
use zionly_media::audio::{EFFECTS, to_db};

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

/// Persen mengikuti pendengaran seperti pengatur volume sistem: 100% suara asli, 200% sekitar dua kali lebih keras dari itu.
fn percent(gain: f32) -> f32 {
    gain.max(0.0).cbrt() * 100.0
}

fn gain(percent: f32) -> f32 {
    // Mudah kembali ke suara asli tanpa menggeser terlalu teliti.
    let p = if (percent - 100.0).abs() < 2.0 { 100.0 } else { percent };
    (p / 100.0).powi(3)
}

/// Penggeser volume yang sama di seluruh aplikasi.
pub fn volume(ui: &mut Ui, v: &mut f32, tip: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.spacing_mut().slider_width = 56.0;
        icons::label(ui, Icon::Speaker, 15.0, theme::MUTED);
        let mut p = percent(*v).min(200.0);
        let text = |p: f64, _: std::ops::RangeInclusive<usize>| if p < 0.5 { "mati".into() } else { format!("{p:.0}%") };
        let r = ui.add(Slider::new(&mut p, 0.0..=200.0).custom_formatter(text));
        if r.changed() {
            *v = gain(p);
        }
        r.on_hover_text(format!("{tip}\n100% suara asli, 200% paling keras"));
    });
}

const REPLACED: &str = "Perangkat pilihan Anda sedang tidak terpasang, jadi memakai penggantinya. Kembali sendiri saat tersambung lagi.";
const VIEWERS: &str = "Volume ke penonton";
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
    channel_name(ui, name);
}

fn channel_name(ui: &mut Ui, name: &str) {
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
    let failed = app.engine.mixer.headphones_failed.load(Ordering::Relaxed);
    let replaced = app.engine.mixer.headphones_replaced.load(Ordering::Relaxed);
    let list = app.devices.lock().outputs.clone();
    let (name, color) = match list.iter().find(|c| c.id == *chosen) {
        _ if replaced => ("Pengganti sementara", theme::ACCENT),
        _ if chosen.is_empty() => (DEFAULT, theme::TEXT),
        Some(c) => (c.name.as_str(), theme::TEXT),
        None => {
            // Mungkin baru dicolok, jadi daftarnya perlu dibaca ulang.
            app.find_audio(ui.ctx());
            ("Tidak terpasang", theme::LIVE)
        }
    };
    let text = RichText::new(name).color(if failed { theme::LIVE } else { color });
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
    } else if replaced {
        "Perangkat pilihan Anda sedang tidak terpasang, jadi suaranya keluar di perangkat bawaan sistem. Mikrofon dijeda dari sini supaya tidak mendengung. Semuanya kembali sendiri saat perangkatnya tersambung lagi."
    } else {
        "Speaker atau headphone untuk mendengarkan suara dari Zionly"
    });
}

/// Volume di telinga pengguna. Hanya berpengaruh ke siaran bila perangkatnya sendiri sedang ditangkap.
pub fn listening_volume(app: &App, ui: &mut Ui, v: &mut f32) {
    let captured = !app.engine.mixer.already_heard.lock().is_empty();
    let tip = if captured {
        "Volume yang Anda dengar. Penonton ikut mendengar perubahannya, karena kanal Suara komputer menangkap perangkat ini"
    } else {
        "Volume yang Anda dengar saja, suara ke penonton tetap"
    };
    volume(ui, v, tip);
}

/// Hasil akhir, dan Dengarkan di bila dipakai, tetap terlihat selama lebarnya cukup. Kanal lainnya bisa digeser.
pub fn show(app: &mut App, ui: &mut Ui, p: &mut Project) {
    let one = STRIP + 20.0 + ui.spacing().item_spacing.x;
    let taken = if p.listening() { 2.0 * one } else { one };
    let pinned = ui.available_width() > taken + 2.0 * one;
    let width = ui.available_width() - if pinned { taken } else { 0.0 };
    ui.allocate_ui(Vec2::new(width, ui.available_height()), |ui| channels(app, ui, p, pinned));
    if pinned {
        results(app, ui, p);
    }
}

/// Hasil campuran dan yang didengar sendiri.
fn results(app: &mut App, ui: &mut Ui, p: &mut Project) {
    strip(ui, |ui| {
        let m = *app.engine.mixer.master.lock();
        ui.horizontal(|ui| {
            title(ui, Icon::Live, "Hasil akhir");
            if m <= 0.001 {
                ui.label(RichText::new("hening").size(12.0).color(theme::MUTED));
            }
        });
        meter(ui, m, STRIP);
        volume(ui, &mut p.settings.master_volume, "Volume semua suara ke penonton dan rekaman");
    });
    if !p.listening() {
        return;
    }
    strip(ui, |ui| {
        ui.horizontal(|ui| title(ui, Icon::Headphones, "Dengarkan di"));
        meter(ui, *app.engine.mixer.ears.lock(), STRIP);
        listening_volume(app, ui, &mut p.settings.headphones_volume);
        headphones(app, ui, &mut p.settings.headphones, STRIP);
    });
}

fn channels(app: &mut App, ui: &mut Ui, p: &mut Project, pinned: bool) {
    let levels = app.engine.mixer.levels.lock().clone();
    let failed = app.engine.mixer.failed.lock().clone();
    let replaced = app.engine.mixer.replaced.lock().clone();
    let already = app.engine.mixer.already_heard.lock().clone();
    let no_sound = app.engine.no_sound.lock().clone();
    let level = |id: Id| levels.get(&id).copied().unwrap_or(0.0);
    // Roda tetikus biasa juga menggeser kanal ke samping.
    ui.style_mut().always_scroll_the_only_direction = true;
    ScrollArea::horizontal().id_salt("mixer").auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            for a in &mut p.audio {
                strip(ui, |ui| {
                    let mic = matches!(a.device, AudioDevice::Mic(_));
                    let look = if mic { (Icon::Mic, Icon::MicOff) } else { SPEAKER };
                    ui.horizontal(|ui| {
                        ui.set_max_width(STRIP);
                        if replaced.contains(&a.id) {
                            icons::label(ui, look.0, 17.0, theme::ACCENT).on_hover_text(REPLACED);
                            channel_name(ui, &a.name);
                        } else {
                            title(ui, look.0, &a.name);
                        }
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
                    volume(ui, &mut a.volume, VIEWERS);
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
                    volume(ui, &mut i.volume, VIEWERS);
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
                    volume(ui, &mut s.effects_volume, VIEWERS);
                    ui.horizontal(|ui| {
                        switches(ui, SPEAKER, &mut s.effects_muted, &mut s.hear_effects, false);
                        if effects && icons::button(ui, Icon::Stop, "Hentikan efek").clicked() {
                            app.engine.mixer.stop_effects();
                        }
                    });
                });
            }
            if !pinned {
                results(app, ui, p);
            }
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
                    near_only: false,
                    near_limit: zionly_domain::model::near_limit(),
                    delay_ms: 0,
                    monitor: false,
                });
                app.dialog = Some(Dialog::Audio(id));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_survives_the_slider() {
        assert_eq!((gain(100.0), gain(0.0), gain(200.0)), (1.0, 0.0, 8.0));
        assert_eq!(gain(101.0), 1.0);
        for g in [0.1, 0.5, 1.0, 3.98] {
            assert!((gain(percent(g)) - g).abs() < 0.001, "{g}");
        }
    }
}
