//! Mengambil alamat server dan stream key dari halaman LIVE resmi TikTok, serta mengisikan judul dan topiknya.
//!
//! Pengguna login dan menekan tombol LIVE sendiri di jendela peramban yang terlihat. Aplikasi hanya
//! membaca jawaban yang memang dikirim TikTok ke halaman itu. Akun yang tidak diberi stream key oleh
//! TikTok tetap tidak mendapatkannya di sini.
//!
//! Pengaturan penonton di `moderation` berjalan lewat peramban yang sama, karena sesi login hanya bisa dipakai satu peramban.
use crate::feed::normalize_user;
use crate::live_form::{Details, Field, Form};
use crate::moderation::{self, Ask, Status, Worker};
use anyhow::Result;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use zionly_browser::{Browser, Options};
use zionly_domain::live::{Person, Standing};

/// LIVE Producer, halaman resmi untuk siaran dari aplikasi lain. Hanya terbuka bagi akun yang diberi akses oleh TikTok.
const LIVE_PAGE: &str = "https://livecenter.tiktok.com/producer";
/// Jarak antar pemeriksaan formulir.
const LOOK: Duration = Duration::from_millis(700);

#[derive(Clone, PartialEq)]
pub struct Address {
    pub server: String,
    pub key: String,
}

/// Alamat siaran untuk satu LIVE.
#[derive(Clone, PartialEq, Debug)]
pub struct Credentials {
    pub main: Address,
    /// Kanvas lanskap, bila TikTok mengizinkan akun ini menyiarkan dua orientasi sekaligus. `main` lalu berisi potret.
    pub landscape: Option<Address>,
}

impl std::fmt::Debug for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Address {{ server: {:?}, key: ••• }}", self.server)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Opening,
    /// Jendela terbuka, menunggu pengguna login dan memulai LIVE di sana.
    Waiting,
    /// Dibuka untuk mengatur penonton, bukan untuk memulai LIVE.
    Visiting,
    /// TikTok mengalihkan dari LIVE Producer ke halaman lain. Biasanya akun ini tidak ditawari stream key.
    NotOffered,
    Found(Credentials),
    Failed(String),
    Closed,
}

/// Jendela TikTok yang sedang terbuka. Ditutup saat nilai ini dibuang.
pub struct Session {
    desk: Arc<Desk>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// Yang dibagi antara antarmuka dan thread jendela TikTok.
struct Desk {
    progress: Mutex<Progress>,
    want: Mutex<Details>,
    search: Mutex<Option<String>>,
    go: Mutex<Option<&'static str>>,
    visit: Mutex<Option<String>>,
    form: Mutex<Form>,
    open: AtomicBool,
    /// Dibuka untuk satu halaman saja, bukan untuk memulai LIVE.
    page_only: bool,
    /// Bekerja tanpa jendela, dengan login yang sudah tersimpan.
    hidden: bool,
    moderation: moderation::Desk,
}

impl Desk {
    fn new(want: Details) -> Self {
        Self {
            progress: Mutex::new(Progress::Opening),
            want: Mutex::new(want),
            search: Mutex::default(),
            go: Mutex::default(),
            visit: Mutex::default(),
            form: Mutex::default(),
            open: AtomicBool::new(true),
            page_only: false,
            hidden: false,
            moderation: moderation::Desk::default(),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Session {
    /// `old` adalah jendela sebelumnya. Profil login hanya bisa dipakai satu peramban, jadi yang baru menunggu yang lama tertutup.
    pub fn open(profile: PathBuf, want: Details, old: Option<Self>) -> Self {
        Self::start(profile, LIVE_PAGE.into(), Desk::new(want), old)
    }

    /// Peramban tanpa jendela untuk membisukan, memblokir, dan mengatur moderator.
    pub fn open_hidden(profile: PathBuf, old: Option<Self>) -> Self {
        Self::start(profile, "about:blank".into(), Desk { page_only: true, hidden: true, ..Desk::new(Details::default()) }, old)
    }

    /// Membuka jendela hanya untuk satu halaman, tanpa menyiapkan LIVE.
    pub fn open_page(profile: PathBuf, page: Page, old: Option<Self>) -> Self {
        Self::start(profile, page.0, Desk { page_only: true, ..Desk::new(Details::default()) }, old)
    }

    fn start(profile: PathBuf, url: String, desk: Desk, old: Option<Self>) -> Self {
        let desk = Arc::new(desk);
        let stop = Arc::new(AtomicBool::new(false));
        let (d, s) = (desk.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("tiktok-login".into())
            .spawn(move || {
                if let Some(t) = old.and_then(|mut o| o.close()) {
                    let _ = t.join();
                }
                let r = private_dir(&profile).and_then(|()| watch(&url, &profile, d.hidden, &s, &d));
                d.open.store(false, Ordering::Relaxed);
                d.moderation.fail(match &r {
                    Err(e) => format!("{e:#}"),
                    Ok(()) => "Halaman TikTok sudah ditutup.".into(),
                });
                let mut p = d.progress.lock();
                if !matches!(*p, Progress::Found(_)) {
                    *p = match r {
                        Err(e) if *p == Progress::Opening => Progress::Failed(format!("{e:#}")),
                        _ => Progress::Closed,
                    };
                }
            })
            .expect("thread login");
        Self { desk, stop, thread: Some(thread) }
    }

    fn close(&mut self) -> Option<JoinHandle<()>> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take()
    }

    /// Peramban ini tidak punya jendela, jadi tidak bisa dipakai login atau memulai LIVE.
    pub fn is_hidden(&self) -> bool {
        self.desk.hidden
    }

    /// Meminta satu tindakan. Permintaan sebelumnya yang belum selesai diganti.
    pub fn moderate(&self, ask: Ask, live: Page) {
        self.desk.moderation.ask(ask, live);
    }

    pub fn moderation(&self) -> Status {
        self.desk.moderation.status()
    }

    pub fn cancel_moderation(&self) {
        self.desk.moderation.cancel();
    }

    /// Daftar yang baru saja dibaca dari TikTok. Diberikan sekali saja.
    pub fn take_list(&self) -> Option<(Standing, Vec<Person>)> {
        self.desk.moderation.take_read()
    }

    /// Selama chat tersambung, peramban tersembunyi dibiarkan terbuka supaya tindakan berikutnya langsung jalan.
    pub fn keep_ready(&self, on: bool) {
        self.desk.moderation.keep.store(on, Ordering::Relaxed);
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

    /// Jendelanya masih ada, walau stream key sudah diterima.
    pub fn is_open(&self) -> bool {
        self.desk.open.load(Ordering::Relaxed)
    }

    /// Membuka halaman di tab tersendiri, supaya halaman LIVE yang sedang berjalan tidak tergantikan.
    pub fn visit(&self, page: Page) {
        *self.desk.visit.lock() = Some(page.0);
    }

    /// Menyiapkan LIVE di jendela yang tadinya dibuka untuk hal lain.
    pub fn prepare_live(&self) {
        *self.desk.go.lock() = Some(LIVE_PAGE);
    }
}

/// Halaman resmi TikTok yang punya tombol untuk membisukan atau memblokir penonton.
#[derive(Clone, PartialEq, Debug)]
pub struct Page(pub(crate) String);

impl Page {
    pub fn login() -> Self {
        Self("https://www.tiktok.com/login".into())
    }

    /// Profil penonton, tempat tombol Blokir. `None` bila nama akunnya tidak dikenal.
    pub fn profile(handle: &str) -> Option<Self> {
        Some(Self(format!("https://www.tiktok.com/@{}", normalize_user(handle)?)))
    }

    /// Halaman LIVE pengguna sendiri, tempat komentar bisa diklik untuk membisukan penulisnya.
    pub fn live(user: &str) -> Option<Self> {
        Some(Self(format!("https://www.tiktok.com/@{}/live", normalize_user(user)?)))
    }
}

/// Tujuan pengalihan untuk akun tanpa akses: unduhan LIVE Studio, atau beranda LIVE Center.
fn turned_away(url: &str) -> bool {
    let home = url.strip_prefix("https://livecenter.tiktok.com").is_some_and(|p| matches!(p.split(['?', '#']).next(), Some("" | "/")));
    home || url.contains("/studio/download")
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
    // Dibisukan supaya suara LIVE sendiri tidak masuk lagi ke siaran lewat Suara komputer.
    let mut b = Browser::launch(&Options { headless, profile, size: (1180, 860), mute: true, recordable: None }, stop)?;
    let page = b.first_page()?;
    let mut known = vec![page.clone()];
    b.call(Some(&page), "Network.enable", json!({}))?;
    b.call(Some(&page), "Page.enable", json!({}))?;
    // Tombol LIVE bisa membuka tab baru.
    b.call(None, "Target.setDiscoverTargets", json!({"discover": true}))?;
    b.navigate(&page, url)?;
    *out.lock() = if desk.page_only { Progress::Visiting } else { Progress::Waiting };
    // Tab yang dibuka untuk pengguna dipakai ulang, supaya tidak menumpuk.
    let mut aside = desk.page_only.then(|| page.clone());
    let mut json_replies: HashMap<String, ()> = HashMap::new();
    let mut attached: HashSet<String> = HashSet::new();
    let (mut filled, mut looked) = (Details::default(), Instant::now());
    let mut worker = Worker::new();
    while !stop.load(Ordering::Relaxed) {
        // Di peramban tersembunyi tab pertamanya kosong, jadi dipakai langsung.
        if let Some(made) = worker.step(&mut b, &desk.moderation, &page, desk.hidden)? {
            attached.insert(made);
        }
        if desk.page_only && !desk.hidden && worker.just_signed_in() {
            // Login sudah selesai, jadi jendelanya tidak perlu lagi menutupi layar.
            let w = b.call(Some(&page), "Browser.getWindowForTarget", json!({}))?;
            b.call(None, "Browser.setWindowBounds", json!({"windowId": w["windowId"], "bounds": {"windowState": "minimized"}}))?;
        }
        if desk.hidden && worker.idle(&desk.moderation) {
            break;
        }
        if let Some(to) = desk.go.lock().take() {
            if b.navigate(&page, to).is_err() {
                // Tab pertamanya sudah ditutup pengguna.
                b.call(None, "Target.createTarget", json!({"url": to}))?;
            }
            aside = aside.filter(|a| *a != page);
            let mut p = out.lock();
            if *p == Progress::Visiting {
                *p = Progress::Waiting;
            }
        }
        if let Some(to) = desk.visit.lock().take()
            && !aside.as_ref().is_some_and(|a| b.navigate(a, &to).is_ok())
        {
            let t = b.call(None, "Target.createTarget", json!({"url": to}))?;
            attached.insert(t["targetId"].as_str().unwrap_or_default().to_owned());
            let s = b.call(None, "Target.attachToTarget", json!({"targetId": t["targetId"], "flatten": true}))?;
            aside = s["sessionId"].as_str().map(str::to_owned);
        }
        if looked.elapsed() > LOOK && *out.lock() != Progress::Visiting {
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
                if turned_away(u) && !matches!(*p, Progress::Found(_) | Progress::Visiting) {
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
                if let Some(mut c) = r["body"].as_str().and_then(find_credentials) {
                    log::info!("stream key diterima dari halaman TikTok, alamat lanskap: {}", c.landscape.is_some());
                    let mut p = out.lock();
                    if let Progress::Found(old) = &*p
                        && old.main == c.main
                    {
                        // Jawaban berikutnya untuk LIVE yang sama tidak selalu mengulang alamat keduanya.
                        c.landscape = c.landscape.or(old.landscape.clone());
                    }
                    *p = Progress::Found(c);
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
    let (mut found, mut second) = (Found::default(), Found::default());
    found.visit(&v, 0, &mut second);
    let main = found.address()?;
    Some(Credentials { landscape: second.address().filter(|a| *a != main), main })
}

#[derive(Default)]
struct Found {
    server: Option<String>,
    key: Option<String>,
    push: Option<String>,
}

impl Found {
    fn address(self) -> Option<Address> {
        if let (Some(server), Some(key)) = (&self.server, &self.key) {
            return Some(Address { server: server.trim_end_matches('/').to_owned(), key: key.clone() });
        }
        split_push_url(&self.push?)
    }

    /// `second` menampung alamat kanvas lanskap, yang oleh TikTok ditaruh di bagian terpisah.
    fn visit(&mut self, v: &Value, depth: usize, second: &mut Self) {
        if depth > 10 {
            return;
        }
        match v {
            Value::Array(a) => a.iter().for_each(|v| self.visit(v, depth + 1, second)),
            Value::Object(o) => {
                for (k, v) in o {
                    let name = k.to_ascii_lowercase().replace('_', "");
                    if name == "multistreamurl" {
                        match v {
                            Value::String(s) if s.starts_with("rtmp") => second.push = Some(s.trim().to_owned()),
                            _ => second.visit(v, depth + 1, &mut Self::default()),
                        }
                        continue;
                    }
                    match v.as_str().map(str::trim) {
                        Some(s) if !s.is_empty() => {
                            let rtmp = s.starts_with("rtmp://") || s.starts_with("rtmps://");
                            let slot = match name.as_str() {
                                "streamurl" | "rtmpurl" if rtmp => &mut self.server,
                                "pushurl" | "rtmppushurl" if rtmp => &mut self.push,
                                "streamkey" => &mut self.key,
                                _ => continue,
                            };
                            slot.get_or_insert_with(|| s.to_owned());
                        }
                        _ => self.visit(v, depth + 1, second),
                    }
                }
            }
            _ => {}
        }
    }
}

fn split_push_url(url: &str) -> Option<Address> {
    let path_end = url.find('?').unwrap_or(url.len());
    let slash = url[..path_end].rfind('/')?;
    let (server, key) = (&url[..slash], &url[slash + 1..]);
    let has_app = server.split_once("://")?.1.contains('/');
    (has_app && !key.is_empty()).then(|| Address { server: server.into(), key: key.into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    const REPLY: &str = r#"{"status_code":0,"data":{"id_str":"768","stream_url":{"rtmp_push_url":"rtmp://push.contoh.com/stage/stream-213?c=ID&expire=6a&sign=c4","candidate_resolution":["HD1"]}}}"#;

    fn address(server: &str, key: &str) -> Address {
        Address { server: server.into(), key: key.into() }
    }

    fn only(main: Address) -> Credentials {
        Credentials { main, landscape: None }
    }

    fn want() -> Credentials {
        only(address("rtmp://push.contoh.com/stage", "stream-213?c=ID&expire=6a&sign=c4"))
    }

    #[test]
    fn knows_when_tiktok_turns_the_account_away() {
        for u in ["https://livecenter.tiktok.com/", "https://livecenter.tiktok.com?lang=id", "https://www.tiktok.com/live/studio/download"]
        {
            assert!(turned_away(u), "{u}");
        }
        for u in [LIVE_PAGE, "https://www.tiktok.com/login?redirect_url=https://livecenter.tiktok.com/", "about:blank"] {
            assert!(!turned_away(u), "{u}");
        }
    }

    #[test]
    fn finds_both_shapes() {
        assert_eq!(find_credentials(REPLY), Some(want()));
        let pair = r#"{"a":[{"stream_url":"rtmps://x.y/live/","stream_key":"k1"}]}"#;
        assert_eq!(find_credentials(pair), Some(only(address("rtmps://x.y/live", "k1"))));
        for none in ["", "rtmp", r#"{"rtmp_push_url":""}"#, r#"{"push_url":"rtmp://hanya-host/"}"#] {
            assert_eq!(find_credentials(none), None, "{none}");
        }
    }

    #[test]
    fn a_dual_live_brings_its_landscape_address() {
        let dual = r#"{"data":{"multi_stream_url":{"rtmp_push_url":"rtmp://p.co/stage/l-2?s=b"},"stream_url":{"rtmp_push_url":"rtmp://p.co/stage/p-1?s=a"}}}"#;
        let want = Credentials { main: address("rtmp://p.co/stage", "p-1?s=a"), landscape: Some(address("rtmp://p.co/stage", "l-2?s=b")) };
        assert_eq!(find_credentials(dual), Some(want));
        let empty = r#"{"stream_url":{"rtmp_push_url":"rtmp://p.co/stage/p-1"},"multi_stream_url":{"rtmp_push_url":""}}"#;
        assert_eq!(find_credentials(empty), Some(only(address("rtmp://p.co/stage", "p-1"))));
    }

    #[test]
    fn moderation_only_opens_real_accounts() {
        assert_eq!(Page::profile("Rani.id"), Some(Page("https://www.tiktok.com/@rani.id".into())));
        assert_eq!(Page::live("@rani.id"), Some(Page("https://www.tiktok.com/@rani.id/live".into())));
        for bad in ["", "Rani Cantik", "a/../b", "x?y=1&z"] {
            assert_eq!(Page::profile(bad).filter(|p| p.0 != "https://www.tiktok.com/@a"), None, "{bad}");
        }
    }

    /// Membuka profil penonton tidak boleh mengganti halaman tempat LIVE berjalan.
    #[test]
    fn moderation_uses_its_own_tab() {
        if no_browser() {
            return;
        }
        let seen = Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        let addr = serve(move |path| {
            log.lock().push(path.to_owned());
            // Halaman pertama melapor terus selama masih terbuka.
            let script = if path == "/" { "setInterval(()=>fetch('/masih-ada'),200)" } else { "" };
            ("text/html", format!("<h1>{path}</h1><script>{script}</script>"))
        });
        let count = |path: &str| seen.lock().iter().filter(|p| *p == path).count();
        let visit = |d: &Desk, path: &str| *d.visit.lock() = Some(format!("http://{addr}/{path}"));
        let before = std::cell::Cell::new(0);
        let desk = Desk::new(Details::default());
        until(
            addr,
            &desk,
            &[
                (&|_| {}, &|_| count("/masih-ada") > 0),
                (&|d| visit(d, "satu"), &|_| count("/satu") > 0),
                (&|d| visit(d, "dua"), &|_| count("/dua") > 0),
                (&|_| before.set(count("/masih-ada")), &|_| count("/masih-ada") > before.get() + 3),
            ],
        );
        assert_eq!(count("/"), 1, "halaman LIVE dimuat ulang");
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

    const LIVE: &str = include_str!("../tests/halaman-moderasi.html");
    const PROFILE: &str = r#"<button data-e2e="user-more">...</button><div id=x></div><script>
        const blocked = sessionStorage.getItem("b");
        const btn = (t, f) => { const b = document.createElement("button"); b.textContent = t; b.onclick = f; return b; };
        const flip = (to) => { sessionStorage.setItem("b", to); fetch("/hasil?profil" + location.pathname + (to ? "+blokir" : "+buka")); location.reload(); };
        if (blocked) { document.body.append(btn("Unblock", () => flip(""))); }
        document.querySelector("button").onclick = () => blocked || x.append(btn("Report"), btn("Block", () => {
            const d = document.createElement("div"); d.setAttribute("role", "dialog"); d.append(btn("Cancel"), btn("Block", () => flip("1"))); x.replaceChildren(d); }));
        </script>"#;

    fn person(name: &str, handle: &str) -> Person {
        Person { name: name.into(), handle: handle.into() }
    }

    /// Status akhir tiap permintaan, yang tercatat di halaman itu, dan daftar terakhir yang dibaca.
    type Moderated = (Vec<Status>, Vec<String>, Option<(Standing, Vec<Person>)>);

    /// Menjalankan permintaan satu per satu di halaman tiruan.
    fn moderate(query: &'static str, cookie: bool, asks: &[Ask]) -> Moderated {
        let log = Arc::new(Mutex::new(vec![]));
        let seen = log.clone();
        let addr = serve(move |path| {
            if let Some(r) = path.strip_prefix("/hasil?") {
                seen.lock().push(r.replace("%20", " "));
            }
            let set = if cookie { "<script>document.cookie='sessionid=uji'</script>" } else { "" };
            ("text/html", format!("{set}{}", if path.starts_with("/@") { PROFILE } else { LIVE }))
        });
        let desk = Desk { page_only: true, hidden: true, ..Desk::new(Details::default()) };
        let (stop, dir) = (AtomicBool::new(false), tempfile::tempdir().expect("tmp"));
        let mut out = vec![];
        std::thread::scope(|s| {
            s.spawn(|| watch(&format!("http://{addr}/login"), dir.path(), true, &stop, &desk));
            for a in asks {
                desk.moderation.ask(a.clone(), Page(format!("http://{addr}/live?{query}")));
                let end = Instant::now() + Duration::from_secs(50);
                let busy = |s: &Status| matches!(s, Status::Opening | Status::Working | Status::WaitingForComment);
                while Instant::now() < end && busy(&desk.moderation.status()) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                out.push(desk.moderation.status());
            }
            stop.store(true, Ordering::Relaxed);
        });
        (out, log.lock().clone(), desk.moderation.take_read())
    }

    fn act(standing: Standing, undo: bool, who: Person, length: Option<&str>) -> Ask {
        Ask::Act(moderation::Job { standing, undo, who, length: length.map(str::to_owned) })
    }

    #[test]
    fn mutes_the_right_person_for_the_chosen_time() {
        if no_browser() {
            return;
        }
        let rani = || person("Rani", "rani.id");
        let choices = Status::Choose(vec!["5 seconds".into(), "5 minutes".into(), "Duration of the LIVE".into()]);
        let (got, log, list) = moderate(
            "tanya",
            true,
            &[
                act(Standing::Muted, false, rani(), None),
                act(Standing::Muted, false, rani(), Some("5 minutes")),
                Ask::Read(Standing::Muted),
                act(Standing::Muted, true, rani(), None),
            ],
        );
        assert_eq!(got, [choices, Status::Done, Status::Done, Status::Done]);
        assert_eq!(log, ["bisu rani.id 5 minutes", "batal Muted rani.id"]);
        assert_eq!(list, Some((Standing::Muted, vec![rani()])));
    }

    /// Kartu yang hanya memuat nama tampilan tidak cukup, karena nama itu bisa dipakai siapa saja.
    #[test]
    fn an_unproven_account_is_left_alone() {
        if no_browser() {
            return;
        }
        let (got, log, _) = moderate("samar", true, &[act(Standing::Muted, false, person("Rani", "rani.id"), Some("5 minutes"))]);
        assert!(matches!(&got[..], [Status::Failed(why)] if why.contains("nama yang sama")), "{got:?}");
        assert!(log.is_empty(), "{log:?}");
    }

    #[test]
    fn mute_length_can_live_in_the_settings() {
        if no_browser() {
            return;
        }
        let budi = || person("Budi", "budi");
        let (got, log, _) =
            moderate("atur", true, &[act(Standing::Muted, false, budi(), None), act(Standing::Muted, false, budi(), Some("1 hour"))]);
        assert_eq!(got, [Status::Choose(vec!["30 seconds".into(), "1 hour".into()]), Status::Done]);
        assert_eq!(log, ["bisu budi 1 hour"]);
    }

    #[test]
    fn moderators_can_be_added_listed_and_removed() {
        if no_browser() {
            return;
        }
        let who = || person("Rani", "rani_lain");
        let (got, log, list) = moderate(
            "tanya",
            true,
            &[act(Standing::Moderator, false, who(), None), Ask::Read(Standing::Moderator), act(Standing::Moderator, true, who(), None)],
        );
        assert_eq!(got, [Status::Done, Status::Done, Status::Done]);
        assert_eq!(log, ["moderator rani_lain", "batal Moderators rani_lain"]);
        assert_eq!(list.map(|l| l.1.len()), Some(13));
    }

    #[test]
    fn blocks_on_the_profile_itself() {
        if no_browser() {
            return;
        }
        let who = || person("Rani", "rani.id");
        let (got, log, _) =
            moderate("tanya", true, &[act(Standing::Blocked, false, who(), None), act(Standing::Blocked, true, who(), None)]);
        assert_eq!(got, [Status::Done, Status::Done]);
        assert_eq!(log, ["profil/@rani.id+blokir", "profil/@rani.id+buka"]);
    }

    #[test]
    fn nothing_is_pressed_without_a_login() {
        if no_browser() {
            return;
        }
        let (got, log, _) = moderate("tanya", false, &[act(Standing::Muted, false, person("Budi", "budi"), None)]);
        assert_eq!(got, [Status::NeedsLogin]);
        assert!(log.is_empty(), "{log:?}");
    }
}
