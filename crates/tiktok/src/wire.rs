//! Membaca pesan webcast (protobuf). Hanya bidang yang dipakai aplikasi yang diurai.
use std::io::Read;
use zionly_domain::live::{LiveEvent, Person};

const MAX_UNPACKED: u64 = 16 << 20;

enum Val<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

/// Iterator bidang protobuf. Berhenti pada data rusak, tidak pernah panik.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for i in 0..10 {
            let (&b, rest) = self.0.split_first()?;
            self.0 = rest;
            v |= ((b & 0x7f) as u64) << (i * 7);
            if b < 0x80 {
                return Some(v);
            }
        }
        None
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u32, Val<'a>);
    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let tag = self.varint()?;
        let val = match tag & 7 {
            0 => Val::Int(self.varint()?),
            1 => Val::Bytes(self.take(8)?),
            2 => {
                let n = usize::try_from(self.varint()?).ok()?;
                Val::Bytes(self.take(n)?)
            }
            5 => Val::Bytes(self.take(4)?),
            _ => return None,
        };
        Some((u32::try_from(tag >> 3).ok()?, val))
    }
}

#[derive(Clone, Copy)]
struct Msg<'a>(&'a [u8]);

impl<'a> Msg<'a> {
    fn bytes(self, n: u32) -> Option<&'a [u8]> {
        Fields(self.0).filter_map(|(k, v)| if let (true, Val::Bytes(b)) = (k == n, v) { Some(b) } else { None }).last()
    }
    fn int(self, n: u32) -> u64 {
        Fields(self.0).filter_map(|(k, v)| if let (true, Val::Int(i)) = (k == n, v) { Some(i) } else { None }).last().unwrap_or(0)
    }
    fn msg(self, n: u32) -> Msg<'a> {
        Msg(self.bytes(n).unwrap_or(&[]))
    }
    fn text(self, n: u32) -> String {
        clean(&String::from_utf8_lossy(self.bytes(n).unwrap_or(&[])))
    }
    fn count(self, n: u32) -> u32 {
        u32::try_from(self.int(n)).unwrap_or(0)
    }
    fn user(self, n: u32) -> Option<Person> {
        let u = self.msg(n);
        person(u.text(3), u.text(38))
    }
}

/// Teks dari penonton: buang karakter kendali dan batasi panjangnya.
pub fn clean(s: &str) -> String {
    let s: String =
        s.chars().filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(500).collect();
    s.trim().to_owned()
}

/// Nama akun dipakai sebagai nama tampilan bila yang satu itu kosong.
pub fn person(name: String, handle: String) -> Option<Person> {
    let name = if name.is_empty() { handle.clone() } else { name };
    (!name.is_empty()).then_some(Person { name, handle })
}

/// Satu bingkai WebSocket dari halaman LIVE.
pub fn decode_push_frame(raw: &[u8]) -> Vec<LiveEvent> {
    let f = Msg(raw);
    let kind = f.text(7);
    if !kind.is_empty() && kind != "msg" {
        return vec![];
    }
    let Some(payload) = f.bytes(8) else { return vec![] };
    if payload.starts_with(&[0x1f, 0x8b]) {
        let mut out = vec![];
        let ok = flate2::read::GzDecoder::new(payload).take(MAX_UNPACKED).read_to_end(&mut out).is_ok();
        if ok { decode_batch(&out) } else { vec![] }
    } else {
        decode_batch(payload)
    }
}

/// Kumpulan pesan, dari WebSocket maupun jawaban HTTP pertama.
pub fn decode_batch(raw: &[u8]) -> Vec<LiveEvent> {
    Fields(raw)
        .filter_map(|(n, v)| if let (1, Val::Bytes(b)) = (n, v) { Some(Msg(b)) } else { None })
        .filter_map(|m| decode_message(&m.text(1), m.msg(2)))
        .collect()
}

fn decode_message(kind: &str, m: Msg) -> Option<LiveEvent> {
    let named = |n| m.user(n);
    Some(match kind {
        "WebcastChatMessage" => LiveEvent::Chat { user: named(2)?, text: Some(m.text(3)).filter(|t| !t.is_empty())? },
        "WebcastGiftMessage" => {
            let g = m.msg(15);
            gift(named(7)?, g.text(16), m.count(5), g.count(12), m.int(2), m.int(11), g.int(11), m.int(9) != 0)
        }
        "WebcastLikeMessage" => LiveEvent::Like { user: named(5)?, count: m.count(2).max(1), total: Some(m.int(3)).filter(|t| *t > 0) },
        "WebcastMemberMessage" => LiveEvent::Join { user: named(2)? },
        "WebcastSocialMessage" => social(named(2)?, m.int(4), m.int(3) > 0 || m.int(8) > 0, m.int(6) > 0)?,
        "WebcastRoomUserSeqMessage" => LiveEvent::Viewers { now: m.count(3) },
        "WebcastControlMessage" => control(m.int(2))?,
        _ => return None,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn gift(user: Person, name: String, count: u32, diamonds: u32, id: u64, group: u64, gift_type: u64, ended: bool) -> LiveEvent {
    let name = if name.is_empty() { format!("Gift {id}") } else { name };
    // Hanya jenis 1 yang bisa beruntun; jumlahnya final setelah rangkaian berakhir.
    LiveEvent::Gift {
        user,
        name,
        count: count.max(1),
        diamonds_each: diamonds,
        streak: format!("{id}/{group}"),
        finished: gift_type != 1 || ended,
    }
}

pub fn social(user: Person, action: u64, shared: bool, followed: bool) -> Option<LiveEvent> {
    if action == 1 || (followed && !shared) {
        Some(LiveEvent::Follow { user })
    } else if shared || action == 3 {
        Some(LiveEvent::Share { user })
    } else {
        None
    }
}

pub fn control(action: u64) -> Option<LiveEvent> {
    // 3 = berakhir, 4 = dihentikan oleh TikTok.
    matches!(action, 3 | 4).then_some(LiveEvent::Ended)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    /// Bingkai uji dibuat oleh pustaka protobuf lain, bukan oleh kode ini. Lihat `testdata/README.md`.
    fn fixture() -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.decode(include_str!("../testdata/push_frame.b64").trim()).expect("fixture")
    }

    #[test]
    fn decodes_independent_fixture() {
        let e = decode_push_frame(&fixture());
        let s = String::from;
        let u = |name: &str| Person { name: name.into(), handle: name.to_lowercase() };
        assert_eq!(
            e,
            [
                LiveEvent::Chat { user: u("Rani"), text: s("halo kak 👋") },
                LiveEvent::Gift { user: u("budi88"), name: s("Rose"), count: 5, diamonds_each: 1, streak: s("5655/77"), finished: false },
                LiveEvent::Gift { user: u("budi88"), name: s("Rose"), count: 7, diamonds_each: 1, streak: s("5655/77"), finished: true },
                LiveEvent::Like { user: u("Rani"), count: 15, total: Some(1200) },
                LiveEvent::Join { user: u("Sari") },
                LiveEvent::Follow { user: u("Sari") },
                LiveEvent::Share { user: u("Rani") },
                LiveEvent::Viewers { now: 321 },
                LiveEvent::Ended,
            ]
        );
    }

    #[test]
    fn damaged_frames_never_panic() {
        let good = fixture();
        for n in 0..good.len() {
            decode_push_frame(&good[..n]);
            let mut bad = good.clone();
            bad[n] ^= 0xff;
            decode_push_frame(&bad);
            decode_batch(&bad);
        }
    }
}
