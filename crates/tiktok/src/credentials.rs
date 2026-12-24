//! Mengambil alamat server dan stream key dari halaman LIVE resmi TikTok.
//!
//! Pengguna login dan menekan tombol LIVE sendiri di jendela peramban yang terlihat. Aplikasi hanya
//! membaca jawaban yang memang dikirim TikTok ke halaman itu. Akun yang tidak diberi stream key oleh
//! TikTok tetap tidak mendapatkannya di sini.
use anyhow::Result;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use zionly_browser::{Browser, Options};

const LIVE_PAGE: &str = "https://www.tiktok.com/tiktokstudio/live";

#[derive(Clone, PartialEq)]
pub struct Credentials {
    pub server: String,
    pub key: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Credentials {{ server: {:?}, key: ••• }}", self.server)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Opening,
    /// Jendela terbuka, menunggu pengguna login dan memulai LIVE di sana.
    Waiting,
    /// TikTok mengarahkan ke unduhan LIVE Studio: akun ini tidak ditawari stream key.
    NotOffered,
    Found(Credentials),
    Failed(String),
    Closed,
}

/// Jendela TikTok yang sedang terbuka. Ditutup saat nilai ini dibuang.
pub struct Session {
    pub progress: Arc<Mutex<Progress>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Session {
    pub fn open(profile: PathBuf) -> Self {
        let progress = Arc::new(Mutex::new(Progress::Opening));
        let stop = Arc::new(AtomicBool::new(false));
        let (p, s) = (progress.clone(), stop.clone());
        std::thread::Builder::new()
            .name("tiktok-login".into())
            .spawn(move || {
                let r = private_dir(&profile).and_then(|()| watch(LIVE_PAGE, &profile, false, &s, &p));
                let mut p = p.lock();
                if !matches!(*p, Progress::Found(_)) {
                    *p = match r {
                        Err(e) if *p == Progress::Opening => Progress::Failed(format!("{e:#}")),
                        _ => Progress::Closed,
                    };
                }
            })
            .expect("thread login");
        Self { progress, stop }
    }
}

/// Folder profil hanya boleh dibaca oleh pemiliknya karena berisi sesi login.
fn private_dir(p: &Path) -> Result<()> {
    std::fs::create_dir_all(p)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Menghapus sesi login TikTok dari komputer ini.
pub fn forget_login(profile: &Path) -> Result<()> {
    if profile.is_dir() {
        std::fs::remove_dir_all(profile)?;
    }
    Ok(())
}

fn watch(url: &str, profile: &Path, headless: bool, stop: &AtomicBool, out: &Mutex<Progress>) -> Result<()> {
    let mut b = Browser::launch(&Options { headless, profile, size: (1180, 860), mute: false }, stop)?;
    let page = b.first_page()?;
    let mut known: HashSet<String> = HashSet::from([page.clone()]);
    b.call(Some(&page), "Network.enable", json!({}))?;
    b.call(Some(&page), "Page.enable", json!({}))?;
    // Tombol LIVE bisa membuka tab baru.
    b.call(None, "Target.setDiscoverTargets", json!({"discover": true}))?;
    b.navigate(&page, url)?;
    *out.lock() = Progress::Waiting;
    let mut json_replies: HashMap<String, ()> = HashMap::new();
    let mut attached: HashSet<String> = HashSet::new();
    while !stop.load(Ordering::Relaxed) {
        let Some(e) = b.event()? else { continue };
        let id = e.params["requestId"].as_str().unwrap_or_default().to_owned();
        match e.method.as_str() {
            "Target.targetCreated" => {
                let t = &e.params["targetInfo"];
                let target = t["targetId"].as_str().unwrap_or_default().to_owned();
                if t["type"] == "page" && t["attached"] == false && attached.insert(target.clone()) {
                    let s = b.call(None, "Target.attachToTarget", json!({"targetId": target, "flatten": true}))?;
                    if let Some(s) = s["sessionId"].as_str() {
                        known.insert(s.to_owned());
                        b.send(Some(s), "Network.enable", json!({}))?;
                        b.send(Some(s), "Page.enable", json!({}))?;
                    }
                }
            }
            "Page.frameNavigated" if e.params["frame"]["parentId"].is_null() => {
                let u = e.params["frame"]["url"].as_str().unwrap_or_default();
                let mut p = out.lock();
                if u.contains("/studio/download") && !matches!(*p, Progress::Found(_)) {
                    *p = Progress::NotOffered;
                } else if *p == Progress::NotOffered {
                    *p = Progress::Waiting;
                }
            }
            "Network.responseReceived" => {
                let r = &e.params["response"];
                if r["mimeType"].as_str().is_some_and(|m| m.contains("json")) && r["url"].as_str().is_some_and(trusted) {
                    json_replies.insert(id, ());
                }
            }
            "Network.loadingFinished" if json_replies.remove(&id).is_some() => {
                let Some(s) = e.session.as_deref().filter(|s| known.contains(*s)) else { continue };
                let Ok(r) = b.call(Some(s), "Network.getResponseBody", json!({"requestId": id})) else { continue };
                if let Some(c) = r["body"].as_str().and_then(find_credentials) {
                    log::info!("stream key diterima dari halaman TikTok");
                    *out.lock() = Progress::Found(c);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn trusted(url: &str) -> bool {
    let host = url.split_once("://").and_then(|x| x.1.split(['/', '?', ':']).next()).unwrap_or_default();
    host == "tiktok.com" || host.ends_with(".tiktok.com") || (cfg!(test) && host == "127.0.0.1")
}

/// Mencari alamat RTMP di jawaban JSON dan memisahkan server dari key-nya.
fn find_credentials(body: &str) -> Option<Credentials> {
    if body.len() > 1 << 20 || !body.contains("rtmp") {
        return None;
    }
    let v: Value = serde_json::from_str(body).ok()?;
    let mut found = Found::default();
    found.visit(&v, 0);
    if let (Some(server), Some(key)) = (&found.server, &found.key) {
        return Some(Credentials { server: server.trim_end_matches('/').to_owned(), key: key.clone() });
    }
    split_push_url(&found.push?)
}

#[derive(Default)]
struct Found {
    server: Option<String>,
    key: Option<String>,
    push: Option<String>,
}

impl Found {
    fn visit(&mut self, v: &Value, depth: usize) {
        if depth > 10 {
            return;
        }
        match v {
            Value::Array(a) => a.iter().for_each(|v| self.visit(v, depth + 1)),
            Value::Object(o) => {
                for (k, v) in o {
                    match v.as_str().map(str::trim) {
                        Some(s) if !s.is_empty() => {
                            let rtmp = s.starts_with("rtmp://") || s.starts_with("rtmps://");
                            let slot = match k.to_ascii_lowercase().replace('_', "").as_str() {
                                "streamurl" | "rtmpurl" if rtmp => &mut self.server,
                                "pushurl" | "rtmppushurl" if rtmp => &mut self.push,
                                "streamkey" => &mut self.key,
                                _ => continue,
                            };
                            slot.get_or_insert_with(|| s.to_owned());
                        }
                        _ => self.visit(v, depth + 1),
                    }
                }
            }
            _ => {}
        }
    }
}

fn split_push_url(url: &str) -> Option<Credentials> {
    let path_end = url.find('?').unwrap_or(url.len());
    let slash = url[..path_end].rfind('/')?;
    let (server, key) = (&url[..slash], &url[slash + 1..]);
    let has_app = server.split_once("://")?.1.contains('/');
    (has_app && !key.is_empty()).then(|| Credentials { server: server.into(), key: key.into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    const REPLY: &str = r#"{"status_code":0,"data":{"id_str":"768","stream_url":{"rtmp_push_url":"rtmp://push.contoh.com/stage/stream-213?c=ID&expire=6a&sign=c4","candidate_resolution":["HD1"]}}}"#;

    fn want() -> Credentials {
        Credentials { server: "rtmp://push.contoh.com/stage".into(), key: "stream-213?c=ID&expire=6a&sign=c4".into() }
    }

    #[test]
    fn finds_both_shapes() {
        assert_eq!(find_credentials(REPLY), Some(want()));
        let pair = r#"{"a":[{"stream_url":"rtmps://x.y/live/","stream_key":"k1"}]}"#;
        assert_eq!(find_credentials(pair), Some(Credentials { server: "rtmps://x.y/live".into(), key: "k1".into() }));
        for none in ["", "rtmp", r#"{"rtmp_push_url":""}"#, r#"{"push_url":"rtmp://hanya-host/"}"#] {
            assert_eq!(find_credentials(none), None, "{none}");
        }
    }

    #[test]
    fn debug_hides_the_key() {
        assert!(!format!("{:?}", Progress::Found(want())).contains("sign"));
    }

    #[test]
    fn only_tiktok_hosts() {
        assert!(trusted("https://webcast.tiktok.com/webcast/room/create/"));
        for u in ["https://tiktok.com.jahat.id/x", "https://nottiktok.com/", "https://jahat.id/?u=.tiktok.com"] {
            assert!(!trusted(u), "{u}");
        }
    }

    /// Halaman lokal dengan tombol yang membuka tab baru, lalu tab itu menerima jawaban JSON.
    #[test]
    fn captures_reply_in_a_new_tab() {
        if zionly_browser::find().is_none() {
            assert!(std::env::var_os("CI").is_none(), "uji otomatis wajib punya peramban");
            eprintln!("dilewati: tidak ada peramban");
            return;
        }
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
        let addr = l.local_addr().expect("addr");
        // Satu thread per sambungan: peramban kadang membuka sambungan cadangan tanpa mengirim apa pun.
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut buf = [0; 4096];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let (kind, body) = if req.starts_with("GET /create") {
                        ("application/json", REPLY)
                    } else if req.starts_with("GET /live") {
                        ("text/html", "<script>setTimeout(()=>fetch('/create'),1200)</script>")
                    } else {
                        ("text/html", "<a id=a target=_blank rel=opener href=/live>LIVE</a><script>setTimeout(()=>a.click(),300)</script>")
                    };
                    let _ = write!(
                        s,
                        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        let dir = tempfile::tempdir().expect("tmp");
        // Di pemakaian nyata tab dibuka oleh klik pengguna; di sini klik dibuat skrip, jadi popup diizinkan.
        std::fs::create_dir(dir.path().join("Default")).expect("profil");
        let prefs = r#"{"profile":{"default_content_setting_values":{"popups":1}}}"#;
        std::fs::write(dir.path().join("Default/Preferences"), prefs).expect("profil");
        let (stop, out) = (AtomicBool::new(false), Mutex::new(Progress::Opening));
        std::thread::scope(|s| {
            s.spawn(|| watch(&format!("http://{addr}/"), dir.path(), true, &stop, &out));
            let end = Instant::now() + Duration::from_secs(25);
            while Instant::now() < end && !matches!(*out.lock(), Progress::Found(_)) {
                std::thread::sleep(Duration::from_millis(50));
            }
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(*out.lock(), Progress::Found(want()));
    }
}
