//! Membisukan, memblokir, dan mengatur moderator lewat halaman resmi TikTok yang terbuka dengan login pengguna.
//!
//! TikTok tidak punya API untuk ini. Setiap tindakan berasal dari satu klik pengguna, dan hanya dilaporkan berhasil
//! bila halamannya memperlihatkan hasilnya. Permintaan verifikasi dari TikTok tidak dilewati.
use crate::credentials::Page;
use anyhow::Result;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zionly_browser::Browser;
use zionly_domain::live::{Person, Standing};

const SCRIPT: &str = include_str!("moderation.js");
/// Halaman LIVE diberi waktu untuk memuat chat sebelum tombolnya dianggap tidak ada.
const SETTLE: Duration = Duration::from_secs(20);
/// Lama menunggu penonton berkomentar lagi bila komentarnya sudah tidak ada di halaman.
const COMMENT: Duration = Duration::from_secs(300);
const RETRY: Duration = Duration::from_millis(1500);
const LOGIN: Duration = Duration::from_millis(500);
/// Peramban tersembunyi ditutup setelah lama tidak dipakai dan chat tidak tersambung.
const IDLE: Duration = Duration::from_secs(180);

#[derive(Clone, PartialEq, Debug)]
pub struct Job {
    pub standing: Standing,
    /// Membatalkan, misalnya membuka blokir.
    pub undo: bool,
    pub who: Person,
    /// Lama bisu, persis seperti tulisan di TikTok.
    pub length: Option<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Ask {
    Act(Job),
    Read(Standing),
}

#[derive(Clone, Default, PartialEq, Debug)]
pub enum Status {
    #[default]
    Idle,
    /// Membuka halaman TikTok.
    Opening,
    Working,
    /// Belum ada login TikTok di profil Zionly.
    NeedsLogin,
    /// Komentar penonton ini belum terlihat di halaman TikTok.
    WaitingForComment,
    /// Pilihan lama bisu dari TikTok. Permintaannya dikirim ulang beserta pilihannya.
    Choose(Vec<String>),
    Done,
    /// Tindakan dijalankan, tetapi halaman tidak memperlihatkan hasilnya.
    Unsure,
    Failed(String),
}

#[derive(Default)]
pub(crate) struct Desk {
    ask: Mutex<Option<(Ask, Instant)>>,
    status: Mutex<Status>,
    /// Daftar yang baru dibaca dari TikTok, menunggu diambil antarmuka.
    read: Mutex<Option<(Standing, Vec<Person>)>>,
    /// Alamat halaman LIVE pengguna.
    live: Mutex<Option<String>>,
    /// Chat tersambung, jadi peramban tersembunyi dibiarkan siap.
    pub(crate) keep: AtomicBool,
}

impl Desk {
    pub(crate) fn ask(&self, ask: Ask, live: Page) {
        *self.live.lock() = Some(live.0);
        *self.status.lock() = Status::Opening;
        *self.ask.lock() = Some((ask, Instant::now()));
    }
    pub(crate) fn cancel(&self) {
        *self.ask.lock() = None;
        *self.status.lock() = Status::Idle;
    }
    pub(crate) fn status(&self) -> Status {
        self.status.lock().clone()
    }
    pub(crate) fn take_read(&self) -> Option<(Standing, Vec<Person>)> {
        self.read.lock().take()
    }
    pub(crate) fn fail(&self, why: String) {
        if self.ask.lock().take().is_some() {
            *self.status.lock() = Status::Failed(why);
        }
    }
    /// Selesai, kecuali pengguna sudah membatalkan atau meminta hal lain sementara itu.
    fn finish(&self, ask: &Ask, status: Status) {
        let mut now = self.ask.lock();
        if now.as_ref().is_some_and(|(a, _)| a == ask) {
            *now = None;
            *self.status.lock() = status;
        }
    }
    fn show(&self, ask: &Ask, status: Status) {
        if self.ask.lock().as_ref().is_some_and(|(a, _)| a == ask) {
            *self.status.lock() = status;
        }
    }
}

/// Jawaban skrip halaman.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Seen {
    sure: bool,
    /// Tombol yang dicari tidak ada.
    missing: bool,
    /// Orangnya tidak ada di halaman atau daftar.
    absent: bool,
    /// Ada nama yang sama, tetapi akunnya tidak bisa dipastikan.
    doubt: bool,
    choose: Option<Vec<String>>,
    set: bool,
    people: Option<Vec<Person>>,
}

/// Lama bisu dari tulisan di TikTok, untuk menampilkan sisa waktunya. `None` bila tanpa batas waktu yang jelas.
pub fn lasting(label: &str) -> Option<Duration> {
    let low = label.to_lowercase();
    let at = low.find(|c: char| c.is_ascii_digit())?;
    let end = low[at..].find(|c: char| !c.is_ascii_digit()).map_or(low.len(), |n| at + n);
    let n: u64 = low[at..end].parse().ok()?;
    let unit = low[end..].trim();
    let secs = match unit {
        u if u.starts_with("jam") || u.starts_with('h') && !u.starts_with("hari") => 3600,
        u if u.starts_with("hari") || u.starts_with("day") => 86_400,
        u if u.starts_with('m') => 60,
        u if u.starts_with('s') || u.starts_with("de") || u.starts_with("dt") => 1,
        _ => return None,
    };
    n.checked_mul(secs).map(Duration::from_secs)
}

/// Menjalankan permintaan di peramban yang sedang terbuka. Tabnya terpisah dari halaman untuk memulai LIVE.
pub(crate) struct Worker {
    tab: Option<String>,
    at: String,
    loaded: Instant,
    tried: Instant,
    used: Instant,
    /// Lama bisu ternyata diatur lewat pengaturan, bukan ditanyakan setiap kali.
    lengths: Option<Vec<String>>,
    signed_in: bool,
}

impl Worker {
    pub(crate) fn new() -> Self {
        let now = Instant::now();
        Self { tab: None, at: String::new(), loaded: now, tried: now, used: now, lengths: None, signed_in: false }
    }

    /// Pengguna baru saja selesai login. Benar sekali saja.
    pub(crate) fn just_signed_in(&mut self) -> bool {
        std::mem::take(&mut self.signed_in)
    }

    /// Benar bila peramban tersembunyi ini sudah tidak dibutuhkan.
    pub(crate) fn idle(&self, desk: &Desk) -> bool {
        self.used.elapsed() > IDLE && !desk.keep.load(Ordering::Relaxed)
    }

    /// `first` adalah tab pertama peramban, yang boleh dipakai bila `adopt`. Selain itu dibuat tab baru dan id-nya dikembalikan.
    pub(crate) fn step(&mut self, b: &mut Browser, desk: &Desk, first: &str, adopt: bool) -> Result<Option<String>> {
        let Some((ask, since)) = desk.ask.lock().clone() else { return Ok(None) };
        self.used = Instant::now();
        let Some(live) = desk.live.lock().clone() else { return Ok(None) };
        if self.tab.is_none() || desk.status() == Status::NeedsLogin {
            if self.tried.elapsed() < LOGIN {
                return Ok(None);
            }
            self.tried = Instant::now();
            // Diperiksa sebelum membuka apa pun, supaya halaman login yang sedang diisi pengguna tidak terganggu.
            if !signed_in(b, first, &live).unwrap_or(false) {
                desk.show(&ask, Status::NeedsLogin);
                return Ok(None);
            }
            self.signed_in = desk.status() == Status::NeedsLogin;
            desk.show(&ask, Status::Opening);
        }
        let mut made = None;
        if self.tab.is_none() {
            self.tab = Some(match adopt {
                true => first.to_owned(),
                false => {
                    let t = b.call(None, "Target.createTarget", json!({"url": "about:blank", "background": true}))?;
                    made = t["targetId"].as_str().map(str::to_owned);
                    let s = b.call(None, "Target.attachToTarget", json!({"targetId": t["targetId"], "flatten": true}))?;
                    s["sessionId"].as_str().unwrap_or_default().to_owned()
                }
            });
            self.at.clear();
        }
        let tab = self.tab.clone().unwrap_or_default();
        if let Err(e) = self.serve(b, desk, &tab, &ask, since) {
            log::warn!("moderasi: {e:#}");
            // Tabnya mungkin ditutup pengguna, jadi permintaan berikutnya mulai dari tab baru.
            self.tab = None;
            desk.finish(&ask, Status::Failed("Halaman TikTok tidak menjawab. Coba lagi.".into()));
        }
        Ok(made)
    }

    fn serve(&mut self, b: &mut Browser, desk: &Desk, tab: &str, ask: &Ask, since: Instant) -> Result<()> {
        let profile = match ask {
            Ask::Act(j) if j.standing == Standing::Blocked => Some(&j.who.handle),
            _ => None,
        };
        let on_profile = profile.is_some();
        let Some(live) = desk.live.lock().clone() else { return Ok(()) };
        let url = match profile {
            // Situsnya sama dengan halaman LIVE.
            Some(handle) => {
                let site = live.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
                format!("{site}/@{handle}")
            }
            None => live,
        };
        if self.at != url {
            desk.show(ask, Status::Opening);
            // Tab yang tidak terlihat tetap dianggap aktif, supaya halamannya tidak diperlambat peramban.
            b.call(Some(tab), "Emulation.setFocusEmulationEnabled", json!({"enabled": true}))?;
            b.call(Some(tab), "Network.enable", json!({}))?;
            let video = ["*.flv*", "*.m3u8*", "*.mp4*", "*.ts?*"];
            b.call(Some(tab), "Network.setBlockedURLs", json!({"urls": video}))?;
            b.navigate(tab, &url)?;
            self.at = url;
            self.loaded = Instant::now();
            self.tried = Instant::now();
            return Ok(());
        }
        if self.tried.elapsed() < RETRY {
            return Ok(());
        }
        // Sesi bisa dicabut TikTok kapan saja.
        if !signed_in(b, tab, &self.at)? {
            desk.show(ask, Status::NeedsLogin);
            self.at.clear();
            return Ok(());
        }
        desk.show(ask, Status::Working);
        let seen = self.run(b, tab, ask, on_profile);
        self.tried = Instant::now();
        let seen = match seen {
            // Profil bisa dimuat ulang begitu tindakannya berlaku. Pemeriksaan berikutnya melihat tombol kebalikannya.
            Err(e) if on_profile && since.elapsed() < SETTLE * 2 => {
                log::info!("profil dimuat ulang: {e:#}");
                return Ok(());
            }
            r => r?,
        };
        let early = self.loaded.elapsed() < SETTLE;
        let status = match ask {
            _ if seen.missing && early => return Ok(()),
            Ask::Read(standing) => match seen.people {
                Some(people) => {
                    *desk.read.lock() = Some((*standing, people));
                    Status::Done
                }
                None => Status::Failed(
                    "Daftarnya tidak ditemukan di halaman TikTok. Pastikan Anda login dengan akun yang LIVE dan LIVE sedang berlangsung."
                        .into(),
                ),
            },
            Ask::Act(_) if seen.sure => Status::Done,
            Ask::Act(_) if seen.choose.as_ref().is_some_and(|c| !c.is_empty()) => Status::Choose(seen.choose.unwrap_or_default()),
            Ask::Act(j) if seen.missing => Status::Failed(match j.standing {
                Standing::Blocked => "Tombolnya tidak ditemukan di profil TikTok orang ini.".into(),
                _ => "Tombolnya tidak ditemukan. Pastikan Anda login dengan akun yang sedang LIVE.".to_owned(),
            }),
            Ask::Act(_) if seen.doubt => Status::Failed(
                "Ada penonton lain dengan nama yang sama, dan TikTok tidak memperlihatkan nama akunnya. Tidak ada yang diubah.".into(),
            ),
            Ask::Act(j) if seen.absent && j.undo => Status::Failed("Orang ini tidak ada di daftar TikTok.".into()),
            Ask::Act(_) if seen.absent && since.elapsed() < COMMENT => {
                if !early {
                    desk.show(ask, Status::WaitingForComment);
                }
                return Ok(());
            }
            Ask::Act(_) if seen.absent => Status::Failed("Komentar orang ini tidak muncul lagi di halaman TikTok.".into()),
            Ask::Act(_) => Status::Unsure,
        };
        desk.finish(ask, status);
        Ok(())
    }

    fn run(&mut self, b: &mut Browser, tab: &str, ask: &Ask, on_profile: bool) -> Result<Seen> {
        let j = match ask {
            Ask::Read(s) => return evaluate(b, tab, "list", json!({"standing": s})),
            Ask::Act(j) => j,
        };
        let with = json!({
            "name": j.who.name, "handle": j.who.handle, "standing": j.standing, "undo": j.undo, "length": j.length.as_deref().unwrap_or_default(),
        });
        if on_profile {
            return evaluate(b, tab, "profile", with);
        }
        if j.undo {
            return evaluate(b, tab, "undo", with);
        }
        if j.standing == Standing::Muted {
            // Bila lamanya diatur lewat pengaturan TikTok, pilihannya harus dipasang sebelum membisukan.
            if self.lengths.is_none() {
                self.lengths = evaluate(b, tab, "lengths", json!({}))?.choose;
            }
            let known = self.lengths.clone().unwrap_or_default();
            match &j.length {
                None if !known.is_empty() => return Ok(Seen { choose: Some(known), ..Seen::default() }),
                Some(l) if known.contains(l) && !evaluate(b, tab, "lengths", with.clone())?.set => {
                    anyhow::bail!("lama bisu tidak bisa dipasang");
                }
                _ => {}
            }
        }
        evaluate(b, tab, "card", with)
    }
}

fn evaluate(b: &mut Browser, tab: &str, task: &str, with: serde_json::Value) -> Result<Seen> {
    let code = format!("({SCRIPT})({}, {with})", json!(task));
    let r = b.call(Some(tab), "Runtime.evaluate", json!({"expression": code, "awaitPromise": true, "returnByValue": true}))?;
    if let Some(e) = r["exceptionDetails"]["exception"]["description"].as_str() {
        anyhow::bail!("{e}");
    }
    Ok(serde_json::from_value(r["result"]["value"].clone())?)
}

/// Hanya memeriksa ada tidaknya sesi. Isinya tidak pernah dibaca lebih jauh atau dicatat.
fn signed_in(b: &mut Browser, tab: &str, url: &str) -> Result<bool> {
    let r = b.call(Some(tab), "Network.getCookies", json!({"urls": [url]}))?;
    Ok(r["cookies"].as_array().is_some_and(|c| c.iter().any(|c| c["name"] == "sessionid" && c["value"] != "")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_lengths_become_time() {
        let secs = |s| lasting(s).map(|d| d.as_secs());
        for (label, want) in [
            ("30 seconds", 30),
            ("5 detik", 5),
            ("1 minute", 60),
            ("5 menit", 300),
            ("1 hour", 3600),
            ("2 jam", 7200),
            ("1 hari", 86_400),
            ("1h", 3600),
        ] {
            assert_eq!(secs(label), Some(want), "{label}");
        }
        for open in ["Duration of the LIVE", "Permanen", "", "5"] {
            assert_eq!(secs(open), None, "{open}");
        }
    }
}
