//! Sambungan chat dan gift. Panel hanya mengenal [`Handle`]; penyedianya bisa ditambah atau diganti.
use crate::{euler_feed::Euler, page_feed::Page};
use anyhow::Result;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zionly_domain::live::{Feed, FeedStatus, LiveEvent};

pub enum Source {
    /// Membuka halaman LIVE publik di peramban lokal dan membaca datanya di sana.
    Page,
    /// Layanan pihak ketiga Euler Stream. Ringan, tetapi butuh API key milik pengguna.
    Euler { api_key: String },
}

/// Menerima kejadian dari penyedia. Kiriman kosong berarti tersambung tetapi belum ada kejadian.
pub(crate) type Sink<'a> = &'a mut dyn FnMut(Vec<LiveEvent>);

pub(crate) trait Provider: Send {
    /// Berjalan sampai LIVE berakhir, sambungan putus, atau `stop` dinyalakan.
    fn run(&self, user: &str, stop: &AtomicBool, sink: Sink) -> Result<()>;
}

/// Sambungan berhenti saat nilai ini dibuang.
pub struct Handle(Arc<AtomicBool>);

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Menerima `nama`, `@nama`, atau tautan profil.
pub fn normalize_user(s: &str) -> Option<String> {
    let s = s.trim();
    let s = s.split_once("tiktok.com/").map_or(s, |x| x.1);
    let s = s.trim_start_matches('@').split(['/', '?']).next()?.to_lowercase();
    let ok = (2..=24).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    ok.then_some(s)
}

pub fn connect(source: Source, user: String, feed: Arc<Mutex<Feed>>) -> Handle {
    let provider: Box<dyn Provider> = match source {
        Source::Page => Box::new(Page),
        Source::Euler { api_key } => Box::new(Euler::new(api_key)),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::Builder::new().name("live".into()).spawn(move || supervise(&*provider, &user, &s, &feed)).expect("thread live");
    Handle(stop)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

const MAX_RETRIES: u32 = 6;

fn supervise(p: &dyn Provider, user: &str, stop: &AtomicBool, feed: &Mutex<Feed>) {
    let set = |s: FeedStatus| {
        if !stop.load(Ordering::Relaxed) {
            feed.lock().status = s;
        }
    };
    let mut retries = 0;
    set(FeedStatus::Connecting);
    loop {
        let (mut connected, mut ended) = (false, false);
        let r = p.run(user, stop, &mut |events| {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let mut f = feed.lock();
            f.status = FeedStatus::Connected;
            connected = true;
            for e in events {
                ended |= e == LiveEvent::Ended;
                f.apply(e, now_ms(), false);
            }
        });
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if ended {
            return set(FeedStatus::Off);
        }
        let reason = r.err().map_or("Sambungan terputus".to_owned(), |e| format!("{e:#}"));
        log::warn!("chat LIVE: {reason}");
        retries = if connected { 1 } else { retries + 1 };
        // Tidak pernah tersambung sama sekali: tampilkan alasannya, jangan mencoba diam-diam.
        if !connected && retries == 1 || retries > MAX_RETRIES {
            return set(FeedStatus::Failed(reason));
        }
        set(FeedStatus::Connecting);
        let until = Instant::now() + Duration::from_secs((1 << retries).min(30));
        while Instant::now() < until {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_names() {
        for s in ["Rani.id", "@rani.id", "https://www.tiktok.com/@rani.id/live?x=1"] {
            assert_eq!(normalize_user(s).as_deref(), Some("rani.id"));
        }
        for s in ["", "a", "a b", "nama&apiKey=1", "https://contoh.id/x y"] {
            assert_eq!(normalize_user(s), None);
        }
    }
}
