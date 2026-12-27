//! Membaca data yang diterima halaman LIVE publik di peramban lokal.
//!
//! Halaman dibuka tanpa login di profil sementara. Tidak ada tanda tangan yang dibuat sendiri dan
//! tidak ada pemeriksaan yang dilewati: bila TikTok meminta verifikasi, sambungan gagal dengan pesan.
use crate::feed::{Provider, Sink};
use crate::wire;
use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zionly_browser::{Browser, Options};

pub struct Page;

const FIRST_DATA: Duration = Duration::from_secs(40);
/// Halaman sesekali dimuat ulang karena memori tab terus tumbuh pada LIVE yang panjang.
const QUIET_LIMIT: Duration = Duration::from_secs(90);

impl Provider for Page {
    fn run(&self, user: &str, stop: &AtomicBool, sink: Sink) -> Result<()> {
        watch(&format!("https://www.tiktok.com/@{user}/live"), stop, sink)
    }
}

pub(crate) fn watch(url: &str, stop: &AtomicBool, sink: Sink) -> Result<()> {
    let profile = tempfile::Builder::new().prefix("zionly-live-").tempdir()?;
    let mut b =
        Browser::launch(&Options { headless: true, profile: profile.path(), size: (1000, 700), mute: true, recordable: None }, stop)?;
    let page = b.first_page()?;
    prepare(&mut b, &page)?;
    b.call(Some(&page), "Page.enable", json!({}))?;
    b.navigate(&page, url)?;
    let mut sockets: HashSet<String> = HashSet::new();
    let mut batches: HashSet<String> = HashSet::new();
    let started = Instant::now();
    let mut last: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        match last {
            None if started.elapsed() > FIRST_DATA => {
                bail!("Tidak ada data LIVE. Pastikan akun sedang LIVE dan bisa dibuka tanpa login, atau pakai Euler Stream.")
            }
            Some(t) if t.elapsed() > QUIET_LIMIT => bail!("Halaman LIVE berhenti mengirim data"),
            _ => {}
        }
        let Some(e) = b.event()? else { continue };
        let session = e.session.as_deref();
        let id = e.params["requestId"].as_str().unwrap_or_default().to_owned();
        match e.method.as_str() {
            // Soket bisa dibuka dari worker, jadi worker ikut diamati.
            "Target.attachedToTarget" => {
                if let Some(s) = e.params["sessionId"].as_str() {
                    let s = s.to_owned();
                    let _ = prepare(&mut b, &s);
                    let _ = b.send(Some(&s), "Runtime.runIfWaitingForDebugger", json!({}));
                }
            }
            "Network.webSocketCreated" => {
                if e.params["url"].as_str().is_some_and(is_webcast) {
                    sockets.insert(id);
                }
            }
            "Network.webSocketClosed" => {
                sockets.remove(&id);
            }
            "Network.webSocketFrameReceived" if sockets.contains(&id) => {
                let r = &e.params["response"];
                if r["opcode"].as_u64() == Some(2)
                    && let Some(raw) = r["payloadData"].as_str().and_then(|d| STANDARD.decode(d).ok())
                {
                    last = Some(Instant::now());
                    sink(wire::decode_push_frame(&raw));
                }
            }
            "Network.responseReceived" => {
                if e.params["response"]["url"].as_str().is_some_and(|u| is_webcast(u) && u.contains("/im/fetch")) {
                    batches.insert(id);
                }
            }
            "Network.loadingFinished" if batches.remove(&id) => {
                let r = b.call(session, "Network.getResponseBody", json!({"requestId": id}));
                if let Ok(r) = r
                    && r["base64Encoded"] == true
                    && let Some(raw) = r["body"].as_str().and_then(|d| STANDARD.decode(d).ok())
                {
                    last = Some(Instant::now());
                    sink(wire::decode_batch(&raw));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn prepare(b: &mut Browser, session: &str) -> Result<()> {
    b.call(Some(session), "Network.enable", json!({})).context("jaringan")?;
    // Hanya data yang dibutuhkan; video tidak diunduh supaya hemat prosesor dan kuota.
    let media = ["*.flv*", "*.m3u8*", "*.mp4*", "*.ts?*"];
    let _ = b.send(Some(session), "Network.setBlockedURLs", json!({"urls": media}));
    let _ = b.send(Some(session), "Target.setAutoAttach", json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true}));
    Ok(())
}

fn is_webcast(url: &str) -> bool {
    url.contains("/webcast/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use zionly_domain::live::LiveEvent;

    /// Halaman lokal yang membuka WebSocket seperti halaman LIVE, sehingga seluruh jalur ikut diuji.
    #[test]
    fn reads_frames_from_a_page() {
        if zionly_browser::find().is_none() {
            assert!(std::env::var_os("CI").is_none(), "uji otomatis wajib punya peramban");
            eprintln!("dilewati: tidak ada peramban");
            return;
        }
        let ws = TcpListener::bind("127.0.0.1:0").expect("port");
        let http = TcpListener::bind("127.0.0.1:0").expect("port");
        let (wa, ha) = (ws.local_addr().expect("addr"), http.local_addr().expect("addr"));
        std::thread::spawn(move || {
            for s in ws.incoming().flatten() {
                let Ok(mut c) = tungstenite::accept(s) else { continue };
                let raw = STANDARD.decode(include_str!("../testdata/push_frame.b64").trim()).expect("fixture");
                let _ = c.send(tungstenite::Message::binary(raw));
                while c.read().is_ok() {}
            }
        });
        // Satu thread per sambungan: peramban kadang membuka sambungan cadangan tanpa mengirim apa pun.
        std::thread::spawn(move || {
            for mut s in http.incoming().flatten() {
                std::thread::spawn(move || {
                    let _ = s.read(&mut [0; 4096]);
                    let b = format!("<script>new WebSocket('ws://{wa}/webcast/im/push/')</script>");
                    let _ = write!(
                        s,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
                        b.len()
                    );
                });
            }
        });
        let stop = AtomicBool::new(false);
        let mut got = vec![];
        watch(&format!("http://{ha}/"), &stop, &mut |e| {
            got.extend(e);
            stop.store(true, Ordering::Relaxed);
        })
        .expect("sambungan");
        assert_eq!(got.len(), 9);
        assert!(matches!(&got[0], LiveEvent::Chat { user, .. } if user.name == "Rani"));
    }
}
