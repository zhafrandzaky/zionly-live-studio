//! Pengaturan sumber ponsel: memilih ponsel Android, menyambungkannya tanpa kabel, dan petunjuk untuk iPhone.
use crate::app::App;
use crate::props::{pick, row};
use crate::theme;
use eframe::egui::{self, Color32, ComboBox, RichText, TextEdit, Ui};
use parking_lot::Mutex;
use std::sync::Arc;
use zionly_domain::model::{PhoneQuality, PhoneView};
use zionly_media::{phone, platform};

/// Penyambungan ponsel Android lewat Wi-Fi yang sedang diisi pengguna.
#[derive(Default)]
pub struct Wireless {
    address: String,
    code: String,
    step: Arc<Mutex<Step>>,
}

#[derive(Default, PartialEq)]
enum Step {
    #[default]
    Idle,
    Busy,
    /// Alamat ponsel yang baru tersambung.
    Done(String),
    Failed(String),
}

impl Wireless {
    fn run(&self, ctx: &egui::Context, work: impl FnOnce() -> anyhow::Result<String> + Send + 'static) {
        *self.step.lock() = Step::Busy;
        let (step, ctx) = (self.step.clone(), ctx.clone());
        std::thread::spawn(move || {
            *step.lock() = match work() {
                Ok(id) => Step::Done(id),
                Err(e) => Step::Failed(format!("{e:#}")),
            };
            ctx.request_repaint();
        });
    }
}

fn note(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(theme::MUTED)).wrap());
}

fn quality(ui: &mut Ui, now: &mut PhoneQuality, full: &str, light: &str) {
    row(ui, "Kualitas", |ui| {
        let shown = if *now == PhoneQuality::Full { full } else { light };
        ComboBox::from_id_salt("kualitas-ponsel").selected_text(shown).width(170.0).show_ui(ui, |ui| {
            ui.selectable_value(now, PhoneQuality::Full, full);
            ui.selectable_value(now, PhoneQuality::Light, light);
        });
    });
}

pub fn android(app: &mut App, ui: &mut Ui, device: &mut String, view: &mut PhoneView, sound: &mut bool, size: &mut PhoneQuality) {
    app.find_phones(ui.ctx());
    let found = app.phones.lock().clone();
    match &found {
        Some(Ok(list)) => {
            // Kosong berarti ponsel pertama, jadi namanya langsung ditampilkan.
            let mut shown = if device.is_empty() { list.first().map(|c| c.id.clone()).unwrap_or_default() } else { device.clone() };
            row(ui, "Ponsel", |ui| {
                if pick(ui, "ponsel", list, &mut shown).is_some() {
                    device.clone_from(&shown);
                }
            });
            let plugged = list.iter().any(|c| c.id == shown) && !phone::is_wifi(&shown);
            if plugged && *app.wireless.step.lock() != Step::Busy && ui.button("Lepas kabel, lanjut lewat Wi-Fi").clicked() {
                app.wireless.run(ui.ctx(), move || phone::move_to_wifi(&shown));
            }
        }
        Some(Err(why)) => {
            ui.add(egui::Label::new(why).wrap().selectable(true));
        }
        None => {
            ui.label("Mencari ponsel");
        }
    }
    without_cable(app, ui, device);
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
    quality(ui, size, "Full HD 1080p", "HD 720p, lebih ringan");
    ui.checkbox(sound, if *view == PhoneView::Screen { "Suara ponsel" } else { "Mikrofon ponsel" });
    let about = if *view == PhoneView::Screen {
        "Suara butuh Android 11 ke atas, dan ponselnya sendiri menjadi senyap."
    } else {
        "Kamera butuh Android 12 ke atas."
    };
    note(ui, about);
}

/// Langsung lewat Wi-Fi, tanpa pernah mencolok kabel.
fn without_cable(app: &mut App, ui: &mut Ui, device: &mut String) {
    let step = std::mem::take(&mut *app.wireless.step.lock());
    let busy = step == Step::Busy;
    let failed = if let Step::Failed(e) = &step { Some(e.clone()) } else { None };
    if let Step::Done(id) = step {
        *device = id;
        app.wireless.code.clear();
        app.phones_at = None;
    } else {
        *app.wireless.step.lock() = step;
    }
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Menyambungkan lewat Wi-Fi");
        });
    }
    if let Some(e) = failed {
        ui.add(egui::Label::new(RichText::new(e).color(theme::LIVE)).wrap().selectable(true));
    }
    egui::CollapsingHeader::new("Sambungkan tanpa kabel").id_salt("tanpa-kabel").show(ui, |ui| {
        note(
            ui,
            "Android 11 ke atas, di Wi-Fi yang sama. Di ponsel, buka Opsi pengembang, Proses debug nirkabel, lalu sambungkan perangkat dengan kode. Isi alamat dan kode yang tampil di sana.",
        );
        let w = &mut app.wireless;
        row(ui, "Alamat", |ui| {
            ui.add(TextEdit::singleline(&mut w.address).hint_text("192.168.1.20:37123").desired_width(160.0));
        });
        row(ui, "Kode", |ui| {
            ui.add(TextEdit::singleline(&mut w.code).hint_text("6 angka").char_limit(6).desired_width(80.0));
        });
        if ui.add_enabled(!busy && !w.address.trim().is_empty(), egui::Button::new("Sambungkan")).clicked() {
            let (address, code) = (w.address.clone(), w.code.clone());
            w.run(ui.ctx(), move || phone::connect_wifi(&address, &code));
        }
        note(ui, "Kode hanya perlu sekali. Sesudahnya, kosongkan kode dan isi alamat dari halaman yang sama.");
    });
}

pub fn iphone(ui: &mut Ui, waiting: bool, sound: &mut bool, size: &mut PhoneQuality) {
    let step = |ui: &mut Ui, title: &str, text: &str| {
        ui.label(RichText::new(title).font(theme::bold(13.0)));
        ui.add(egui::Label::new(text).wrap());
        ui.add_space(4.0);
    };
    if waiting {
        ui.label(RichText::new("Siap. Menunggu iPhone tersambung").color(theme::ACCENT));
    }
    let name = platform::AIRPLAY_NAME;
    step(ui, "Lewat Wi-Fi yang sama", &format!("Di iPhone, buka Pusat Kontrol, pilih Pencerminan Layar, lalu pilih {name}."));
    step(
        ui,
        "Lewat kabel",
        "Colokkan iPhone, pilih Percaya, lalu nyalakan Hotspot Pribadi. Setelah itu langkahnya sama. Gambar lewat kabel dan tidak memakai kuota.",
    );
    quality(ui, size, "Full HD", "Standar, lebih ringan");
    ui.checkbox(sound, "Suara iPhone");
    note(ui, "Aplikasi yang dilindungi, seperti layanan film, tampil hitam. Itu aturan dari iPhone.");
    egui::CollapsingHeader::new(format!("{name} tidak muncul di iPhone")).id_salt("iphone-tidak-muncul").show(ui, |ui| {
        ui.add(egui::Label::new(platform::AIRPLAY_HIDDEN).wrap());
        if let Some(command) = platform::AIRPLAY_FIREWALL {
            egui::Frame::new().fill(Color32::from_black_alpha(60)).inner_margin(8.0).corner_radius(6.0).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(command).monospace().size(11.5)).wrap().selectable(true));
            });
            if ui.small_button("Salin perintah").clicked() {
                ui.ctx().copy_text(command.to_owned());
            }
        }
    });
}
