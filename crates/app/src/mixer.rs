//! Audio mixer di bagian bawah.
use crate::app::App;
use crate::dialogs::Dialog;
use crate::icons::{self, Icon};
use crate::{templates, theme};
use eframe::egui::{self, Rect, RichText, ScrollArea, Sense, Slider, Ui, Vec2};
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

pub fn show(app: &mut App, ui: &mut Ui, p: &mut Project) {
    let levels = app.engine.mixer.levels.lock().clone();
    let failed = app.engine.mixer.failed.lock().clone();
    let level = |id: Id| levels.get(&id).copied().unwrap_or(0.0);
    ScrollArea::horizontal().id_salt("mixer").auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            for a in &mut p.audio {
                strip(ui, |ui| {
                    let mic = matches!(a.device, AudioDevice::Mic(_));
                    ui.horizontal(|ui| {
                        ui.set_max_width(STRIP);
                        title(ui, if mic { Icon::Mic } else { Icon::Speaker }, &a.name);
                    });
                    if failed.contains(&a.id) {
                        ui.add(egui::Label::new(RichText::new("Tidak bisa dibuka").size(12.0).color(theme::LIVE)).truncate())
                            .on_hover_text(
                                "Perangkat ini tidak bisa dibuka. Periksa sambungannya atau pilih perangkat lain di pengaturan audio.",
                            );
                    } else {
                        meter(ui, level(a.id), STRIP);
                    }
                    volume(ui, &mut a.volume);
                    ui.horizontal(|ui| {
                        let (on, off) = if mic { (Icon::Mic, Icon::MicOff) } else { (Icon::Speaker, Icon::SpeakerOff) };
                        let tip = if a.muted { "Bunyikan" } else { "Bisukan" };
                        if icons::tinted(ui, if a.muted { off } else { on }, tip, if a.muted { theme::LIVE } else { theme::TEXT }, a.muted)
                            .clicked()
                        {
                            a.muted = !a.muted;
                        }
                        if icons::toggle(ui, Icon::Headphones, "Dengarkan di headphone", a.monitor).clicked() {
                            a.monitor = !a.monitor;
                        }
                        if icons::button(ui, Icon::Sliders, "Pengaturan audio").clicked() {
                            app.refresh_devices();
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
                    meter(ui, level(i.id), STRIP);
                    volume(ui, &mut i.volume);
                    if icons::tinted(
                        ui,
                        if i.muted { Icon::SpeakerOff } else { Icon::Speaker },
                        if i.muted { "Bunyikan" } else { "Bisukan" },
                        if i.muted { theme::LIVE } else { theme::TEXT },
                        i.muted,
                    )
                    .clicked()
                    {
                        i.muted = !i.muted;
                    }
                });
            }
            strip(ui, |ui| {
                ui.horizontal(|ui| title(ui, Icon::Wave, "Hasil akhir"));
                let m = *app.engine.mixer.master.lock();
                meter(ui, m, STRIP);
                ui.label(RichText::new(if m > 0.001 { format!("{:.0} dB", to_db(m)) } else { "hening".into() }).color(theme::MUTED));
                if level(EFFECTS) > 0.001 && ui.button("Hentikan efek").clicked() {
                    app.engine.mixer.stop_effects();
                }
            });
            if icons::button(ui, Icon::Plus, "Tambah kanal audio").clicked() {
                app.refresh_devices();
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
