//! Mengendalikan Chrome, Chromium, atau Edge yang sudah terpasang lewat protokol DevTools.
//!
//! Peramban dijalankan apa adanya: tidak ada penyamaran dan tidak ada pemeriksaan situs yang dilewati.
mod leash;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::net::TcpStream;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

/// Hanya menerima alamat http dan https. Alamat tanpa skema dianggap https.
pub fn normalize_url(url: &str) -> Option<String> {
    let u = url.trim();
    if u.is_empty() || u.contains(char::is_whitespace) {
        return None;
    }
    if u.starts_with("https://") || u.starts_with("http://") {
        Some(u.to_owned())
    } else if u.contains("://") || u.starts_with("data:") || u.starts_with("javascript:") {
        None
    } else {
        Some(format!("https://{u}"))
    }
}

pub fn find() -> Option<PathBuf> {
    let mut paths: Vec<PathBuf> = vec![];
    if cfg!(windows) {
        for base in ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"].iter().filter_map(std::env::var_os) {
            for p in [r"Google\Chrome\Application\chrome.exe", r"Microsoft\Edge\Application\msedge.exe", r"Chromium\Application\chrome.exe"]
            {
                paths.push(PathBuf::from(&base).join(p));
            }
        }
    } else {
        let names = [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
            "microsoft-edge-stable",
            "brave-browser",
        ];
        for dir in std::env::split_paths(&std::env::var_os("PATH")?) {
            paths.extend(names.iter().map(|n| dir.join(n)));
        }
    }
    paths.into_iter().find(|p| p.is_file())
}

pub struct Options<'a> {
    pub headless: bool,
    /// Folder profil. Cookie disimpan dan dienkripsi oleh peramban sendiri di sini.
    pub profile: &'a Path,
    pub size: (u32, u32),
    pub mute: bool,
    /// Tab dengan judul ini boleh direkam suaranya oleh tab lain di peramban yang sama.
    pub recordable: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub struct Event {
    pub method: String,
    pub params: Value,
    pub session: Option<String>,
}

/// Satu sambungan ke peramban. Tiap thread memakai sambungannya sendiri supaya tidak saling menunggu.
pub struct Link<'a> {
    ws: WebSocket<TcpStream>,
    next: u64,
    events: VecDeque<Event>,
    stop: &'a AtomicBool,
}

pub struct Browser<'a> {
    child: Child,
    link: Link<'a>,
    port: u16,
    path: String,
}

impl<'a> Deref for Browser<'a> {
    type Target = Link<'a>;
    fn deref(&self) -> &Link<'a> {
        &self.link
    }
}

impl DerefMut for Browser<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.link
    }
}

impl Drop for Browser<'_> {
    fn drop(&mut self) {
        // Minta tutup baik-baik dulu supaya profil tersimpan utuh.
        let _ = self.send(None, "Browser.close", json!({}));
        let end = Instant::now() + Duration::from_secs(2);
        while Instant::now() < end {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct KillOnDrop(Option<Child>);
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Some(c) = &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl<'a> Browser<'a> {
    pub fn launch(opt: &Options, stop: &'a AtomicBool) -> Result<Self> {
        let exe = find().context("Butuh Chrome, Chromium, atau Edge yang terpasang")?;
        let port_file = opt.profile.join("DevToolsActivePort");
        let _ = std::fs::remove_file(&port_file);
        let mut c = Command::new(exe);
        c.args(["--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check"])
            .arg(format!("--user-data-dir={}", opt.profile.display()))
            .arg(format!("--window-size={},{}", opt.size.0, opt.size.1));
        if opt.headless {
            c.args(["--headless=new", "--hide-scrollbars", "--autoplay-policy=no-user-gesture-required"]);
        }
        if opt.mute {
            c.arg("--mute-audio");
        }
        if let Some(t) = opt.recordable {
            c.arg(format!("--auto-select-tab-capture-source-by-title={t}"));
        }
        #[cfg(target_os = "linux")]
        // SAFETY: geteuid tidak punya prasyarat. Chrome menolak jalan sebagai root dengan sandbox aktif.
        if unsafe { libc::geteuid() } == 0 {
            c.arg("--no-sandbox");
        }
        let child = leash::spawn(c.arg("about:blank").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()))?;
        let mut guard = KillOnDrop(Some(child));
        let started = Instant::now();
        let (port, path) = loop {
            anyhow::ensure!(!stop.load(Ordering::Relaxed), "dibatalkan");
            if let Ok(t) = std::fs::read_to_string(&port_file)
                && let Some((port, path)) = t.split_once('\n')
                && let Ok(port) = port.trim().parse::<u16>()
            {
                break (port, path.trim().to_owned());
            }
            // Di komputer yang sibuk atau baru menyala, peramban bisa butuh lebih dari 20 detik. Selama prosesnya hidup, ditunggu.
            let alive = guard.0.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
            let limit = Duration::from_secs(if alive { 60 } else { 20 });
            anyhow::ensure!(started.elapsed() < limit, "Peramban tidak mau mulai");
            std::thread::sleep(Duration::from_millis(50));
        };
        let link = Link::open(port, &path, stop)?;
        let child = guard.0.take().context("proses peramban")?;
        Ok(Self { child, link, port, path })
    }

    /// Sambungan tambahan untuk thread lain.
    pub fn link(&self) -> Result<Link<'a>> {
        Link::open(self.port, &self.path, self.link.stop)
    }
}

impl<'a> Link<'a> {
    fn open(port: u16, path: &str, stop: &'a AtomicBool) -> Result<Self> {
        let tcp = TcpStream::connect(("127.0.0.1", port))?;
        tcp.set_nodelay(true)?;
        let cfg = tungstenite::protocol::WebSocketConfig::default().max_message_size(Some(64 << 20)).max_frame_size(Some(64 << 20));
        let (ws, _) = tungstenite::client::client_with_config(format!("ws://127.0.0.1:{port}{path}"), tcp, Some(cfg))
            .map_err(|e| anyhow::anyhow!("peramban menolak sambungan: {e}"))?;
        ws.get_ref().set_read_timeout(Some(Duration::from_millis(100)))?;
        Ok(Self { ws, next: 0, events: VecDeque::new(), stop })
    }

    /// Tab pertama, siap diperintah. Mengembalikan id sesinya.
    pub fn first_page(&mut self) -> Result<String> {
        let t = self.call(None, "Target.getTargets", json!({}))?;
        let page = t["targetInfos"].as_array().and_then(|a| a.iter().find(|t| t["type"] == "page")).context("halaman tidak ada")?;
        self.attach(&page["targetId"])
    }

    /// Tab baru di belakang tab yang sedang tampil. Mengembalikan id sesinya.
    pub fn new_page(&mut self) -> Result<String> {
        let t = self.call(None, "Target.createTarget", json!({"url": "about:blank", "background": true}))?;
        self.attach(&t["targetId"])
    }

    fn attach(&mut self, target: &Value) -> Result<String> {
        let s = self.call(None, "Target.attachToTarget", json!({"targetId": target, "flatten": true}))?;
        Ok(s["sessionId"].as_str().context("sesi peramban")?.to_owned())
    }

    pub fn navigate(&mut self, session: &str, url: &str) -> Result<()> {
        let r = self.call(Some(session), "Page.navigate", json!({"url": url}))?;
        match r["errorText"].as_str() {
            Some(e) => bail!("Halaman tidak bisa dimuat: {e}"),
            None => Ok(()),
        }
    }

    /// Mengirim tanpa menunggu jawaban.
    pub fn send(&mut self, session: Option<&str>, method: &str, params: Value) -> Result<u64> {
        self.next += 1;
        let mut m = json!({"id": self.next, "method": method, "params": params});
        if let Some(s) = session {
            m["sessionId"] = json!(s);
        }
        self.ws.send(Message::text(m.to_string()))?;
        Ok(self.next)
    }

    fn read(&mut self) -> Result<Option<Value>> {
        match self.ws.read() {
            Ok(Message::Text(t)) => Ok(Some(serde_json::from_str(&t)?)),
            Ok(Message::Close(_)) => bail!("Peramban ditutup"),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(None),
            Err(_) => bail!("Peramban ditutup"),
        }
    }

    pub fn call(&mut self, session: Option<&str>, method: &str, params: Value) -> Result<Value> {
        let id = self.send(session, method, params)?;
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end {
            anyhow::ensure!(!self.stop.load(Ordering::Relaxed), "dibatalkan");
            let Some(mut v) = self.read()? else { continue };
            if v["id"] == json!(id) {
                if let Some(e) = v["error"]["message"].as_str() {
                    bail!("{method}: {e}");
                }
                return Ok(v["result"].take());
            }
            self.keep(v);
        }
        bail!("{method}: peramban tidak menjawab")
    }

    fn keep(&mut self, mut v: Value) {
        if let Some(method) = v["method"].as_str() {
            let method = method.to_owned();
            let session = v["sessionId"].as_str().map(str::to_owned);
            self.events.push_back(Event { method, params: v["params"].take(), session });
            // Yang tidak pernah dibaca tidak boleh menghabiskan memori.
            if self.events.len() > 5000 {
                self.events.pop_front();
            }
        }
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn discard_events(&mut self) {
        self.events.clear();
    }

    /// Kejadian berikutnya, atau `None` bila tidak ada dalam ~100 ms.
    pub fn event(&mut self) -> Result<Option<Event>> {
        if self.events.is_empty()
            && let Some(v) = self.read()?
        {
            self.keep(v);
        }
        Ok(self.events.pop_front())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses() {
        assert_eq!(normalize_url(" overlay.example/w?id=1 ").as_deref(), Some("https://overlay.example/w?id=1"));
        assert_eq!(normalize_url("http://a.b").as_deref(), Some("http://a.b"));
        for bad in ["", "file:///etc/passwd", "javascript:alert(1)", "data:text/html,x", "a b"] {
            assert_eq!(normalize_url(bad), None, "{bad}");
        }
    }
}
