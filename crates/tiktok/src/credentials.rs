//! Mengambil alamat server dan stream key dari halaman LIVE resmi TikTok, serta mengisikan judul dan topiknya.
//!
//! Pengguna login dan menekan tombol LIVE sendiri di jendela peramban yang terlihat. Aplikasi hanya
//! membaca jawaban yang memang dikirim TikTok ke halaman itu. Akun yang tidak diberi stream key oleh
//! TikTok tetap tidak mendapatkannya di sini.
use crate::live_form::{Details, Field, Form};
use anyhow::Result;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zionly_browser::{Browser, Options};

const LIVE_PAGE: &str = "https://www.tiktok.com/tiktokstudio/live";
/// Halaman resmi untuk siaran dari aplikasi lain. Hanya terbuka bagi akun yang diberi akses oleh TikTok.
const PRODUCER_PAGE: &str = "https://livecenter.tiktok.com/producer";
/// Jarak antar pemeriksaan formulir.
const LOOK: Duration = Duration::from_millis(700);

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
    desk: Arc<Desk>,
    stop: Arc<AtomicBool>,
}

/// Yang dibagi antara antarmuka dan thread jendela TikTok.
struct Desk {
    progress: Mutex<Progress>,
    want: Mutex<Details>,
    search: Mutex<Option<String>>,
    go: Mutex<Option<&'static str>>,
    form: Mutex<Form>,
}

impl Desk {
    fn new(want: Details) -> Self {
        Self {
            progress: Mutex::new(Progress::Opening),
            want: Mutex::new(want),
            search: Mutex::default(),
            go: Mutex::default(),
            form: Mutex::default(),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Session {
    pub fn open(profile: PathBuf, want: Details) -> Self {
        let desk = Arc::new(Desk::new(want));
        let stop = Arc::new(AtomicBool::new(false));
        let (d, s) = (desk.clone(), stop.clone());
        std::thread::Builder::new()
            .name("tiktok-login".into())
            .spawn(move || {
                let r = private_dir(&profile).and_then(|()| watch(LIVE_PAGE, &profile, false, &s, &d));
                let mut p = d.progress.lock();
                if !matches!(*p, Progress::Found(_)) {
                    *p = match r {
                        Err(e) if *p == Progress::Opening => Progress::Failed(format!("{e:#}")),
                        _ => Progress::Closed,
                    };
                }
            })
            .expect("thread login");
        Self { desk, stop }
    }

    pub fn progress(&self) -> Progress {
        self.desk.progress.lock().clone()
    }

    /// Isian yang harus ada di halaman TikTok. Hanya perubahan yang diisikan, jadi suntingan pengguna di sana tidak tertimpa.
    pub fn want(&self, d: Details) {
        *self.desk.want.lock() = d;
    }

    pub fn form(&self) -> Form {
        self.desk.form.lock().clone()
    }

    /// Mencari topik lewat pencarian di halaman TikTok. Hasilnya ditambahkan ke daftar.
    pub fn search_topics(&self, text: &str) {
        *self.desk.search.lock() = Some(text.to_owned());
    }

    /// Pindah ke halaman LIVE Producer di jendela yang sama.
    pub fn open_producer(&self) {
        *self.desk.go.lock() = Some(PRODUCER_PAGE);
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

fn watch(url: &str, profile: &Path, headless: bool, stop: &AtomicBool, desk: &Desk) -> Result<()> {
    let out = &desk.progress;
    let mut b = Browser::launch(&Options { headless, profile, size: (1180, 860), mute: false }, stop)?;
    let page = b.first_page()?;
    let mut known = vec![page.clone()];
    b.call(Some(&page), "Network.enable", json!({}))?;
    b.call(Some(&page), "Page.enable", json!({}))?;
    // Tombol LIVE bisa membuka tab baru.
    b.call(None, "Target.setDiscoverTargets", json!({"discover": true}))?;
    b.navigate(&page, url)?;
    *out.lock() = Progress::Waiting;
    let mut json_replies: HashMap<String, ()> = HashMap::new();
    let mut attached: HashSet<String> = HashSet::new();
    let (mut filled, mut looked) = (Details::default(), Instant::now());
    while !stop.load(Ordering::Relaxed) {
        if let Some(to) = desk.go.lock().take() {
            b.navigate(&page, to)?;
        }
        if looked.elapsed() > LOOK {
            tend_form(&mut b, &known, desk, &mut filled);
            looked = Instant::now();
        }
        let Some(e) = b.event()? else { continue };
        let id = e.params["requestId"].as_str().unwrap_or_default().to_owned();
        match e.method.as_str() {
            "Target.targetCreated" => {
                let t = &e.params["targetInfo"];
                let target = t["targetId"].as_str().unwrap_or_default().to_owned();
                if t["type"] == "page" && t["attached"] == false && attached.insert(target.clone()) {
                    let s = b.call(None, "Target.attachToTarget", json!({"targetId": target, "flatten": true}))?;
                    if let Some(s) = s["sessionId"].as_str() {
                        known.push(s.to_owned());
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
                let Some(s) = e.session.as_deref().filter(|s| known.iter().any(|k| k == s)) else { continue };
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

/// Mencocokkan formulir di halaman dengan yang diminta pengguna, sekali untuk tiap perubahan.
fn tend_form(b: &mut Browser, pages: &[String], desk: &Desk, filled: &mut Details) {
    let mut form = desk.form.lock().clone();
    // Tab terbaru didahulukan. Tab yang sudah ditutup atau sedang berpindah halaman wajar gagal diperiksa.
    let Some(page) = pages.iter().rev().find(|p| form.look(b, p).unwrap_or(false)) else {
        *desk.form.lock() = Form { topics: form.topics, ..Form::default() };
        *filled = Details::default();
        return;
    };
    let want = desk.want.lock().clone();
    let search = desk.search.lock().take();
    let read = !form.read && form.topic != Field::Unseen;
    let title = !want.title.is_empty() && want.title != filled.title && form.title != Field::Unseen;
    let topic = !want.topic.is_empty() && want.topic != filled.topic && form.topic != Field::Unseen;
    if read || title || topic || search.is_some() {
        *desk.form.lock() = Form { busy: true, ..form.clone() };
        let mut work = || {
            if title {
                form.set_title(b, page, &want.title)?;
            }
            if read || search.is_some() {
                form.read_topics(b, page, search.as_deref().unwrap_or_default())?;
            }
            if topic {
                form.set_topic(b, page, &want.topic)?;
            }
            anyhow::Ok(())
        };
        if let Err(e) = work() {
            log::warn!("{e:#}");
        }
        form.read |= read;
        *filled = want;
    }
    *desk.form.lock() = form;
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

    /// Situs kecil di komputer ini. Satu thread per sambungan: peramban kadang membuka sambungan cadangan tanpa mengirim apa pun.
    fn serve(page: impl Fn(&str) -> (&'static str, String) + Clone + Send + 'static) -> std::net::SocketAddr {
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
        let addr = l.local_addr().expect("addr");
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let page = page.clone();
                std::thread::spawn(move || {
                    let mut buf = [0; 4096];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let (kind, body) = page(req.split(' ').nth(1).unwrap_or_default());
                    let head = format!("Content-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close", body.len());
                    let _ = write!(s, "HTTP/1.1 200 OK\r\n{head}\r\n\r\n{body}");
                });
            }
        });
        addr
    }

    fn no_browser() -> bool {
        let none = zionly_browser::find().is_none();
        if none {
            assert!(std::env::var_os("CI").is_none(), "uji otomatis wajib punya peramban");
            eprintln!("dilewati: tidak ada peramban");
        }
        none
    }

    /// Tindakan pengguna, lalu keadaan yang harus tercapai.
    type Step<'a> = (&'a dyn Fn(&Desk), &'a dyn Fn(&Desk) -> bool);

    /// Menjalankan jendela sampai syaratnya terpenuhi, atau 25 detik.
    fn until(addr: std::net::SocketAddr, desk: &Desk, steps: &[Step]) {
        let dir = tempfile::tempdir().expect("tmp");
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| watch(&format!("http://{addr}/"), dir.path(), true, &stop, desk));
            for (n, (act, done)) in steps.iter().enumerate() {
                act(desk);
                let end = Instant::now() + Duration::from_secs(25);
                while Instant::now() < end && !done(desk) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                if !done(desk) {
                    stop.store(true, Ordering::Relaxed);
                    panic!("langkah {n} tidak selesai: {:?}", desk.form.lock());
                }
            }
            stop.store(true, Ordering::Relaxed);
        });
    }

    /// Formulir tiruan: judul berbatas, dan topik di daftar yang baru termuat saat digulir serta bisa dicari.
    const FORM: &str = include_str!("../tests/formulir-live.html");

    #[test]
    fn fills_title_and_topic_from_the_pages_own_list() {
        if no_browser() {
            return;
        }
        let addr = serve(|_| ("text/html", FORM.into()));
        let desk = Desk::new(Details { title: "Main bareng malam ini".into(), topic: String::new() });
        let idle = |d: &Desk| !d.form.lock().busy;
        let holds = |f: &Field, s: &str| *f == Field::Holds(s.into());
        until(
            addr,
            &desk,
            &[
                (&|_| {}, &|d| {
                    let f = d.form.lock().clone();
                    f.read && holds(&f.title, "Main bareng malam ini") && f.topics.len() == 60 && f.can_search
                }),
                (&|d| d.want.lock().topic = "Topik 47".into(), &|d| idle(d) && holds(&d.form.lock().topic, "Topik 47")),
                // Hanya ada di hasil pencarian, tidak di daftar yang digulir.
                (&|d| *d.search.lock() = Some("Kuliner".into()), &|d| d.form.lock().topics.iter().any(|t| t == "Kuliner Nusantara")),
                (&|d| d.want.lock().topic = "Kuliner Nusantara".into(), &|d| holds(&d.form.lock().topic, "Kuliner Nusantara")),
                (&|d| d.want.lock().topic = "Tidak Ada".into(), &|d| d.form.lock().topic == Field::Refused("Kuliner Nusantara".into())),
                (&|d| d.want.lock().title = "x".repeat(150), &|d| holds(&d.form.lock().title, &"x".repeat(100))),
            ],
        );
    }

    #[test]
    fn a_page_without_the_form_is_reported_as_such() {
        if no_browser() {
            return;
        }
        let addr = serve(|_| ("text/html", "<h1>Live</h1><input placeholder=Search><button>Go LIVE</button>".into()));
        let desk = Desk::new(Details { title: "Judul".into(), topic: "Musik".into() });
        let start = Instant::now();
        until(addr, &desk, &[(&|_| {}, &|d| *d.progress.lock() == Progress::Waiting && start.elapsed() > Duration::from_secs(4))]);
        assert_eq!(*desk.form.lock(), Form::default());
    }

    /// Halaman lokal dengan tombol yang membuka tab baru, lalu tab itu menerima jawaban JSON.
    #[test]
    fn captures_reply_in_a_new_tab() {
        if no_browser() {
            return;
        }
        let addr = serve(|path| match path {
            "/create" => ("application/json", REPLY.into()),
            "/live" => ("text/html", "<script>setTimeout(()=>fetch('/create'),1200)</script>".into()),
            _ => ("text/html", "<a id=a target=_blank rel=opener href=/live>LIVE</a><script>setTimeout(()=>a.click(),300)</script>".into()),
        });
        let dir = tempfile::tempdir().expect("tmp");
        // Di pemakaian nyata tab dibuka oleh klik pengguna; di sini klik dibuat skrip, jadi popup diizinkan.
        std::fs::create_dir(dir.path().join("Default")).expect("profil");
        let prefs = r#"{"profile":{"default_content_setting_values":{"popups":1}}}"#;
        std::fs::write(dir.path().join("Default/Preferences"), prefs).expect("profil");
        let (stop, desk) = (AtomicBool::new(false), Desk::new(Details::default()));
        let out = &desk.progress;
        std::thread::scope(|s| {
            s.spawn(|| watch(&format!("http://{addr}/"), dir.path(), true, &stop, &desk));
            let end = Instant::now() + Duration::from_secs(25);
            while Instant::now() < end && !matches!(*out.lock(), Progress::Found(_)) {
                std::thread::sleep(Duration::from_millis(50));
            }
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(*out.lock(), Progress::Found(want()));
    }
}
