//! Penyedia Euler Stream: layanan pihak ketiga yang meneruskan kejadian LIVE lewat WebSocket.
use crate::feed::{Provider, Sink};
use crate::wire::{clean, control, gift, person, social};
use anyhow::{Result, bail};
use serde_json::Value;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};
use zionly_domain::live::{LiveEvent, Person};

const HOST: &str = "wss://ws.eulerstream.com";

pub struct Euler {
    base: String,
    key: String,
}

impl Euler {
    pub fn new(key: String) -> Self {
        Self { base: HOST.into(), key: key.trim().into() }
    }
}

impl Provider for Euler {
    fn run(&self, user: &str, stop: &AtomicBool, sink: Sink) -> Result<()> {
        if self.key.is_empty() || !self.key.chars().all(|c| c.is_ascii_alphanumeric() || "-_.~".contains(c)) {
            bail!("API key Euler Stream kosong atau tidak valid");
        }
        // Gagal hanya bila sudah pernah dipasang, dan itu tidak masalah.
        #[expect(deprecated, reason = "ring dipilih karena bisa dikompilasi silang ke Windows")]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let url = format!("{}/?uniqueId={user}&apiKey={}&features.bundleEvents=true&features.schemaVersion=v2", self.base, self.key);
        let (mut ws, _) = tungstenite::connect(&url).map_err(|e| {
            // Pesan kesalahan bisa memuat URL beserta API key.
            anyhow::anyhow!("Euler Stream tidak bisa dihubungi: {}", e.to_string().replace(&self.key, "•••"))
        })?;
        set_timeout(&ws)?;
        while !stop.load(Ordering::Relaxed) {
            match ws.read() {
                Ok(Message::Text(t)) => sink(decode(&t)),
                Ok(Message::Close(c)) => bail!("{}", close_reason(c.map_or(1000, |c| c.code.into()))),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => bail!("Sambungan Euler Stream putus: {}", e.to_string().replace(&self.key, "•••")),
            }
        }
        let _ = ws.close(None);
        Ok(())
    }
}

fn set_timeout(ws: &WebSocket<MaybeTlsStream<TcpStream>>) -> Result<()> {
    let tcp = match ws.get_ref() {
        MaybeTlsStream::Plain(s) => s,
        MaybeTlsStream::Rustls(s) => s.get_ref(),
        _ => return Ok(()),
    };
    tcp.set_read_timeout(Some(Duration::from_millis(250)))?;
    Ok(())
}

fn close_reason(code: u16) -> &'static str {
    match code {
        4005 => "LIVE sudah berakhir",
        4401 | 4403 => "API key Euler Stream ditolak",
        4404 => "Akun sedang tidak LIVE",
        4429 => "Terlalu banyak sambungan untuk API key ini",
        4555 => "Batas waktu sambungan Euler Stream tercapai",
        _ => "Euler Stream menutup sambungan",
    }
}

fn decode(text: &str) -> Vec<LiveEvent> {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return vec![] };
    let one = [v.clone()];
    let list = v["messages"].as_array().map_or(&one[..], |a| a);
    list.iter().filter_map(|m| decode_one(m["type"].as_str()?, &m["data"])).collect()
}

/// Bilangan 64-bit dikirim sebagai teks.
fn num(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_str()?.parse().ok()).or_else(|| v.as_bool().map(u64::from)).unwrap_or(0)
}

fn small(v: &Value) -> u32 {
    u32::try_from(num(v)).unwrap_or(0)
}

fn who(u: &Value) -> Option<Person> {
    let text = |k: &str| u[k].as_str().map(clean).unwrap_or_default();
    person(text("nickname"), text("uniqueId"))
}

fn decode_one(kind: &str, d: &Value) -> Option<LiveEvent> {
    let user = who(&d["user"]);
    Some(match kind {
        "WebcastChatMessage" => LiveEvent::Chat { user: user?, text: d["comment"].as_str().map(clean).filter(|t| !t.is_empty())? },
        "WebcastGiftMessage" => {
            let g = &d["giftDetails"];
            let title = clean(g["giftName"].as_str().unwrap_or_default());
            gift(
                user?,
                title,
                small(&d["repeatCount"]),
                small(&g["diamondCount"]),
                num(&d["giftId"]),
                num(&d["groupId"]),
                num(&g["giftType"]),
                num(&d["repeatEnd"]) != 0,
            )
        }
        "WebcastLikeMessage" => {
            LiveEvent::Like { user: user?, count: small(&d["likeCount"]).max(1), total: Some(num(&d["totalLikeCount"])).filter(|t| *t > 0) }
        }
        "WebcastMemberMessage" => LiveEvent::Join { user: user? },
        "WebcastSocialMessage" => {
            social(user?, num(&d["action"]), num(&d["shareType"]) > 0 || num(&d["shareCount"]) > 0, num(&d["followCount"]) > 0)?
        }
        "WebcastRoomUserSeqMessage" => LiveEvent::Viewers { now: small(&d["viewerCount"]) },
        "WebcastControlMessage" => control(num(&d["action"]))?,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUNDLE: &str = r#"{"messages":[
        {"type":"WebcastChatMessage","data":{"user":{"nickname":"Rani"},"comment":"halo"}},
        {"type":"WebcastGiftMessage","data":{"user":{"uniqueId":"budi"},"giftId":5655,"repeatCount":3,"groupId":"77","repeatEnd":1,"giftDetails":{"giftName":"Rose","giftType":1,"diamondCount":1}}},
        {"type":"WebcastSocialMessage","data":{"user":{"nickname":"Sari"},"action":"1"}},
        {"type":"WebcastRoomUserSeqMessage","data":{"viewerCount":12}},
        {"type":"roomInfo","data":{}}]}"#;

    #[test]
    fn reads_a_live_socket() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
        let base = format!("ws://{}", l.local_addr().expect("addr"));
        std::thread::spawn(move || {
            let (s, _) = l.accept().expect("accept");
            let mut c = tungstenite::accept(s).expect("handshake");
            c.send(Message::text(BUNDLE)).expect("send");
            let _ = c.close(Some(tungstenite::protocol::CloseFrame { code: 4404.into(), reason: "".into() }));
            while c.read().is_ok() {}
        });
        let mut got = vec![];
        let e = Euler { base, key: "kunci".into() }.run("rani", &AtomicBool::new(false), &mut |v| got.extend(v)).expect_err("ditutup");
        assert_eq!(e.to_string(), "Akun sedang tidak LIVE");
        assert_eq!(got.len(), 4);
        assert!(matches!(&got[1], LiveEvent::Gift { count: 3, finished: true, diamonds_each: 1, .. }));
        assert_eq!(got[2], LiveEvent::Follow { user: "Sari".into() });
    }

    #[test]
    fn tls_is_wired_up() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
        let base = format!("wss://{}", l.local_addr().expect("addr"));
        std::thread::spawn(move || l.accept());
        assert!(Euler { base, key: "kunci".into() }.run("rani", &AtomicBool::new(false), &mut |_| {}).is_err());
    }

    #[test]
    fn errors_hide_the_key() {
        let e = Euler { base: "ws://127.0.0.1:1".into(), key: "RAHASIA".into() }
            .run("rani", &AtomicBool::new(false), &mut |_| {})
            .expect_err("gagal");
        assert!(!format!("{e:#}").contains("RAHASIA"));
    }
}
