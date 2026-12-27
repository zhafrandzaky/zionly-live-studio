//! Mencari versi baru di halaman rilis GitHub. Hanya memberi tahu: memasangnya tetap keputusan pengguna.
use crate::icons::{self, Icon};
use crate::theme;
use anyhow::{Context, Result};
use eframe::egui::{self, Align, Layout, OpenUrl, RichText, Ui};
use parking_lot::Mutex;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

pub const REPO: &str = env!("CARGO_PKG_REPOSITORY");
const LATEST: &str = "https://api.github.com/repos/zhafrandzaky/zionly-live-studio/releases/latest";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Akhiran nama berkas rilis untuk sistem ini. Harus sama dengan nama yang dibuat alur Rilis.
const PACKAGE: &str = if cfg!(windows) { "-windows-x86_64.zip" } else { "-linux-x86_64.tar.gz" };

#[derive(Clone, PartialEq, Debug)]
pub struct Release {
    version: String,
    page: String,
    /// Kosong bila rilisnya tidak punya paket untuk sistem ini.
    file: Option<String>,
}

#[derive(Clone, Default)]
enum Status {
    #[default]
    Unknown,
    Checking,
    Current,
    Newer(Release),
    Failed(String),
}

#[derive(Clone, Default)]
pub struct Updates(Arc<Mutex<Status>>);

impl Updates {
    pub fn check(&self, ctx: &egui::Context) {
        {
            let mut status = self.0.lock();
            if matches!(*status, Status::Checking) {
                return;
            }
            *status = Status::Checking;
        }
        let (slot, ctx) = (self.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = match newer(LATEST) {
                Ok(Some(r)) => Status::Newer(r),
                Ok(None) => Status::Current,
                Err(e) => {
                    log::warn!("pemeriksaan versi baru: {e:#}");
                    Status::Failed(format!("{e:#}"))
                }
            };
            *slot.lock() = found;
            ctx.request_repaint();
        });
    }

    /// Tombol di bilah atas. Tidak tampil bila tidak ada versi baru.
    pub fn notice(&self, ui: &mut Ui) {
        let Status::Newer(r) = self.0.lock().clone() else { return };
        let button = icons::wide(ui, Icon::Download, &format!("Versi {}", r.version), None, 0.0);
        // Popup biasa, bukan menu, supaya tombol di dalamnya tetap terlihat sebagai tombol.
        egui::Popup::from_toggle_button_response(&button).layout(Layout::top_down(Align::Min)).show(|ui| {
            ui.set_width(250.0);
            ui.label(format!("Versi {} sudah tersedia. Anda memakai {CURRENT}.", r.version));
            links(ui, &r);
        });
        button.on_hover_text("Ada versi baru");
    }

    /// Isi bagian Versi di Pengaturan.
    pub fn settings(&self, ui: &mut Ui) {
        let status = self.0.lock().clone();
        ui.horizontal(|ui| {
            let checking = matches!(status, Status::Checking);
            if ui.add_enabled(!checking, egui::Button::new("Periksa versi baru")).clicked() {
                self.check(ui.ctx());
            }
            match &status {
                Status::Unknown => {}
                Status::Checking => {
                    ui.spinner();
                }
                Status::Current => {
                    ui.label(RichText::new("Ini versi terbaru").color(theme::OK));
                }
                Status::Newer(r) => {
                    ui.label(format!("Versi {} sudah tersedia", r.version));
                }
                Status::Failed(e) => {
                    ui.label(RichText::new("Belum bisa diperiksa. Pastikan internet tersambung, lalu coba lagi.").color(theme::LIVE))
                        .on_hover_text(e);
                }
            }
        });
        if let Status::Newer(r) = &status {
            links(ui, r);
        }
    }
}

fn links(ui: &mut Ui, r: &Release) {
    ui.horizontal(|ui| {
        if let Some(file) = &r.file
            && ui.button("Unduh").clicked()
        {
            ui.ctx().open_url(OpenUrl::new_tab(file));
        }
        if ui.button("Lihat perubahannya").clicked() {
            ui.ctx().open_url(OpenUrl::new_tab(&r.page));
        }
    });
}

/// Rilis terbaru bila lebih baru dari aplikasi ini.
fn newer(url: &str) -> Result<Option<Release>> {
    #[expect(deprecated, reason = "ring dipilih karena bisa dikompilasi silang ke Windows")]
    let ring = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder()
        // Sertifikat dari sistem, supaya jaringan kantor dan antivirus yang memasang sertifikatnya sendiri tetap bisa dipakai.
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(ring))
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(concat!("zionly-live-studio/", env!("CARGO_PKG_VERSION")))
        .tls_config(tls)
        .build()
        .into();
    let answer: Value = match agent.get(url).call() {
        Ok(mut r) => r.body_mut().read_json().context("jawaban GitHub tidak terbaca")?,
        // GitHub menjawab 404 selama belum ada rilis yang terbit.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(e).context("GitHub tidak bisa dihubungi"),
    };
    let release = read(&answer).context("jawaban GitHub tidak dikenali")?;
    Ok((number(&release.version) > number(CURRENT)).then_some(release))
}

fn read(v: &Value) -> Option<Release> {
    // Alamat dibuka di peramban, jadi hanya yang berasal dari repositori ini yang diterima.
    let ours = |v: &Value| v.as_str().filter(|u| u.starts_with(&format!("{REPO}/releases/"))).map(str::to_owned);
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_owned();
    number(&version)?;
    let file = v["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(PACKAGE)));
    Some(Release { version, page: ours(&v["html_url"])?, file: file.and_then(|a| ours(&a["browser_download_url"])) })
}

/// "1.10.0" menjadi angka, supaya 1.10 dianggap lebih baru dari 1.9.
fn number(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Server yang menjawab satu permintaan.
    fn serve(status: &'static str, body: String) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0; 4096]);
            write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        url
    }

    fn answer(tag: &str, base: &str) -> String {
        let file = |n: &str| serde_json::json!({ "name": n, "browser_download_url": format!("{base}/releases/download/{tag}/{n}") });
        serde_json::json!({
            "tag_name": tag,
            "html_url": format!("{base}/releases/tag/{tag}"),
            "assets": [file("zionly-9-linux-x86_64.tar.gz"), file("zionly-9-windows-x86_64.zip")],
        })
        .to_string()
    }

    #[test]
    fn offers_the_package_for_this_system() {
        let r = newer(&serve("200 OK", answer("v999.0.0", REPO))).unwrap().unwrap();
        assert_eq!(r.version, "999.0.0");
        assert!(r.file.unwrap().ends_with(PACKAGE));
    }

    #[test]
    fn silent_without_a_newer_release() {
        for tag in [format!("v{CURRENT}"), "v0.0.1".into()] {
            assert_eq!(newer(&serve("200 OK", answer(&tag, REPO))).unwrap(), None, "{tag}");
        }
        assert_eq!(newer(&serve("404 Not Found", "{}".into())).unwrap(), None);
    }

    #[test]
    fn refuses_other_addresses_and_broken_answers() {
        assert!(newer(&serve("200 OK", answer("v999.0.0", "https://jahat.id"))).is_err());
        assert!(newer(&serve("200 OK", "bukan json".into())).is_err());
        assert!(newer(&serve("500 Internal Server Error", String::new())).is_err());
    }

    #[test]
    fn compares_numbers_not_text() {
        assert!(number("0.10.0") > number("0.9.9"));
        assert_eq!(number("1.0"), None);
        assert_eq!(number("1.0.0-uji"), None);
    }
}
