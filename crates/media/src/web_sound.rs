//! Suara halaman web, direkam oleh tab pendamping di peramban yang sama.
//!
//! Cara ini sama di Linux dan Windows, dan suaranya tidak bercampur dengan suara komputer.
use crate::audio::{ChanBuf, stereo_s16};
use anyhow::{Context, Result, bail, ensure};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crossbeam_channel::Sender;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use zionly_browser::Link;

/// Tidak pernah dibuka lewat jaringan: isinya diberikan langsung. Perekaman hanya diizinkan di alamat tepercaya.
const HELPER: &str = "http://localhost/pendamping-zionly";

/// Merekam sampai `done`. `ready` menerima satu kabar begitu rekaman siap atau gagal.
pub fn listen(mut link: Link, buf: &ChanBuf, ready: &Sender<Result<()>>, done: &AtomicBool) -> Result<()> {
    let started = start(&mut link);
    let ok = started.is_ok();
    let _ = ready.send(started);
    while ok && !done.load(Ordering::Relaxed) {
        let Some(e) = link.event()? else { continue };
        if e.method == "Runtime.bindingCalled" {
            let pcm = STANDARD.decode(e.params["payload"].as_str().unwrap_or_default())?;
            ensure!(!pcm.is_empty(), "Suara halaman terputus");
            buf.push(&stereo_s16(&pcm));
        }
    }
    Ok(())
}

fn start(link: &mut Link) -> Result<()> {
    let tab = link.new_page()?;
    let s = Some(tab.as_str());
    link.call(s, "Page.enable", json!({}))?;
    link.call(s, "Fetch.enable", json!({"patterns": [{"urlPattern": HELPER}]}))?;
    link.send(s, "Page.navigate", json!({"url": HELPER}))?;
    let asked = loop {
        if let Some(e) = link.event()?
            && e.method == "Fetch.requestPaused"
        {
            break e.params["requestId"].clone();
        }
        ensure!(!link.stopped(), "dibatalkan");
    };
    let page = STANDARD.encode("<title>Pendamping Zionly</title>");
    let head = json!([{"name": "Content-Type", "value": "text/html"}]);
    link.call(s, "Fetch.fulfillRequest", json!({"requestId": asked, "responseCode": 200, "responseHeaders": head, "body": page}))?;
    while link.event()?.is_none_or(|e| e.method != "Page.loadEventFired") {
        ensure!(!link.stopped(), "dibatalkan");
    }
    link.call(s, "Runtime.addBinding", json!({"name": "kirimSuara"}))?;
    let ask = json!({"expression": include_str!("web_sound.js"), "userGesture": true, "awaitPromise": true, "returnByValue": true});
    let r = link.call(s, "Runtime.evaluate", ask)?;
    if let Some(e) = r["exceptionDetails"]["exception"]["description"].as_str() {
        bail!("{}", e.lines().next().unwrap_or_default());
    }
    let state = r["result"]["value"].as_str().context("perekam tidak menjawab")?;
    ensure!(state == "running", "perekam {state}");
    Ok(())
}
