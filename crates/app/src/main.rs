#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Zionly Live Studio: titik masuk aplikasi.
mod app;
mod broadcast;
mod chat_view;
mod combo;
mod dialogs;
mod hotkeys;
mod icons;
mod live_panel;
mod mixer;
mod moderation;
mod near_voice;
mod obs_import;
mod phones;
mod preview;
mod props;
mod sidebar;
mod system;
mod templates;
mod theme;
mod update;

use eframe::egui;
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, wgpu};
use std::sync::Arc;
use zionly_domain::model::{Project, data_dir};

const HELP: &str = "Zionly Live Studio

Pemakaian: zionly-live-studio [pilihan]
  --x11       jalankan lewat X11/XWayland (jendela chat bisa selalu di atas)
  --periksa   periksa FFmpeg, encoder, peramban, dan perangkat, lalu keluar
  --versi     tampilkan versi";

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--versi") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--help") || has("-h") {
        println!("{HELP}");
        return Ok(());
    }
    // Harus dibaca sebelum lingkungan diubah di bawah.
    let wayland = zionly_media::platform::is_wayland();
    if has("--periksa") {
        print!("{}", system::report(wayland));
        return Ok(());
    }
    start_log();
    let path = data_dir().join("proyek.json");
    let (project, first_run, warning) = load(&path);
    if cfg!(target_os = "linux") && (has("--x11") || project.settings.x11) && std::env::var_os("DISPLAY").is_some() {
        // SAFETY: belum ada thread lain yang berjalan pada titik ini.
        unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Zionly Live Studio")
            .with_app_id("id.zionly.LiveStudio")
            .with_inner_size([1360.0, 840.0])
            .with_min_inner_size([1040.0, 660.0])
            // eframe menentukan dukungan tembus pandang semua jendela dari sini. Tanpa ini latar jendela chat
            // mengambang menjadi hitam di Wayland dan Windows. Jendela utama tetap buram karena tertutup panelnya.
            .with_transparent(true)
            .with_icon(icons::app_icon()),
        wgpu_options: graphics(),
        ..Default::default()
    };
    eframe::run_native(
        "Zionly Live Studio",
        options,
        Box::new(move |cc| {
            let app = app::App::new(cc, project, path, first_run, warning);
            Ok(Box::new(app::Shell::new(app)))
        }),
    )
}

/// Pengaturan bawaan egui meminta batas yang tidak dimiliki driver lama, sehingga jendela gagal dibuka.
/// Batas yang diminta diturunkan ke kemampuan kartu grafis yang ada.
fn graphics() -> WgpuConfiguration {
    let mut config = eframe::NativeOptions::default().wgpu_options;
    if let WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        // Bawaannya, DirectX 12 menggambar langsung ke jendela dan membuang tembus pandangnya.
        setup.instance_descriptor.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
        if cfg!(windows) {
            setup.native_adapter_selector = Some(Arc::new(see_through_adapter));
        }
        let wanted = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| {
            let info = adapter.get_info();
            log::info!("kartu grafis: {} lewat {}", info.name, info.backend);
            let mut desc = wanted(adapter);
            desc.required_limits = desc.required_limits.or_worse_values_from(&adapter.limits());
            desc
        });
    }
    config
}

/// Di Windows, Vulkan dan OpenGL sering tidak bisa membuat jendela tembus pandang walau kartu grafisnya sama.
fn see_through_adapter(all: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>) -> Result<wgpu::Adapter, String> {
    use wgpu::{CompositeAlphaMode, DeviceType};
    let order = |a: &&wgpu::Adapter| {
        let kind = a.get_info().device_type;
        let alpha = surface.is_none_or(|s| {
            let modes = s.get_capabilities(a).alpha_modes;
            modes.contains(&CompositeAlphaMode::PreMultiplied) || modes.contains(&CompositeAlphaMode::PostMultiplied)
        });
        let speed = match kind {
            DeviceType::DiscreteGpu => 0,
            DeviceType::IntegratedGpu => 1,
            _ => 2,
        };
        (kind == DeviceType::Cpu, !alpha, speed)
    };
    all.iter()
        .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
        .min_by_key(order)
        .cloned()
        .ok_or_else(|| "Tidak ada kartu grafis yang bisa dipakai. Perbarui driver kartu grafis, lalu coba lagi.".into())
}

/// Mengembalikan proyek, apakah ini pertama kali dibuka, dan peringatan bila ada.
fn load(path: &std::path::Path) -> (Project, bool, Option<String>) {
    if !path.exists() {
        return (Project::default(), true, None);
    }
    match Project::load(path) {
        Ok(p) => (p, false, None),
        Err(e) => {
            // Berkas yang tidak terbaca disimpan, tidak ditimpa.
            let kept = path.with_extension("rusak.json");
            let _ = std::fs::rename(path, &kept);
            (Project::default(), false, Some(format!("Proyek lama tidak bisa dibuka ({e:#}). Salinannya ada di {}.", kept.display())))
        }
    }
}

fn start_log() {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let cfg = simplelog::ConfigBuilder::new().add_filter_allow_str("zionly").build();
    if let Ok(f) = std::fs::File::create(dir.join("aplikasi.log")) {
        let _ = simplelog::WriteLogger::init(log::LevelFilter::Info, cfg, f);
    }
}
