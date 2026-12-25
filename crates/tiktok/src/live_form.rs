//! Judul dan topik LIVE, diisikan ke formulir resmi yang sedang terbuka di jendela TikTok.
//!
//! Yang dilaporkan selalu dibaca ulang dari halaman itu. Tidak ada daftar topik bawaan: semuanya dari TikTok.
use anyhow::Result;
use serde::Deserialize;
use serde_json::json;
use zionly_browser::Browser;

const SCRIPT: &str = include_str!("live_form.js");

/// Isian yang diminta pengguna. Kosong berarti tidak diisi.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub title: String,
    pub topic: String,
}

/// Nasib satu isian di halaman TikTok.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Field {
    /// Halaman yang terbuka belum memperlihatkan isian ini.
    #[default]
    Unseen,
    /// Isinya sekarang di halaman TikTok.
    Holds(String),
    /// Sudah dicoba, tetapi isinya di halaman TikTok berbeda.
    Refused(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    pub title: Field,
    pub topic: Field,
    /// Pilihan topik dari halaman TikTok. Kosong sampai berhasil dibaca.
    pub topics: Vec<String>,
    /// Sudah dicoba dibaca, berhasil atau tidak.
    pub read: bool,
    /// Halamannya punya pencarian topik sendiri.
    pub can_search: bool,
    /// Sedang membaca, mencari, atau mengisi.
    pub busy: bool,
}

#[derive(Debug, Deserialize)]
struct Seen {
    title: Option<String>,
    limit: Option<usize>,
    topic: Option<String>,
    topics: Option<Vec<String>>,
    search: bool,
}

fn ask(b: &mut Browser, page: &str, task: &str, wanted: &str) -> Result<Seen> {
    let code = format!("({SCRIPT})({}, {})", json!(task), json!(wanted));
    let r = b.call(Some(page), "Runtime.evaluate", json!({"expression": code, "awaitPromise": true, "returnByValue": true}))?;
    if let Some(e) = r["exceptionDetails"]["exception"]["description"].as_str() {
        anyhow::bail!("formulir LIVE: {e}");
    }
    Ok(serde_json::from_value(r["result"]["value"].clone())?)
}

impl Form {
    fn note(&mut self, s: &Seen) {
        let show = |now: &Field, value: &Option<String>| match (now, value) {
            (_, None) => Field::Unseen,
            // Penolakan tetap ditunjukkan sampai isinya di halaman berubah.
            (Field::Refused(old), Some(v)) if old == v => now.clone(),
            (_, Some(v)) => Field::Holds(v.clone()),
        };
        self.title = show(&self.title, &s.title);
        self.topic = show(&self.topic, &s.topic);
    }

    /// Melihat halaman tanpa mengubah apa pun. Benar bila halaman ini memuat formulirnya.
    pub(crate) fn look(&mut self, b: &mut Browser, page: &str) -> Result<bool> {
        let s = ask(b, page, "look", "")?;
        let here = s.title.is_some() || s.topic.is_some();
        if here {
            self.note(&s);
        }
        Ok(here)
    }

    pub(crate) fn set_title(&mut self, b: &mut Browser, page: &str, title: &str) -> Result<()> {
        let s = ask(b, page, "title", title)?;
        self.note(&s);
        if let Some(now) = s.title {
            // Halaman boleh memotong judul sesuai batasnya sendiri; pengguna tetap diberi tahu isinya.
            let cut: String = title.chars().take(s.limit.unwrap_or(usize::MAX)).collect();
            self.title = if now == title || now == cut.trim() { Field::Holds(now) } else { Field::Refused(now) };
        }
        Ok(())
    }

    /// Membaca pilihan topik, atau mencarinya lewat pencarian milik halaman itu.
    pub(crate) fn read_topics(&mut self, b: &mut Browser, page: &str, search: &str) -> Result<()> {
        let s = ask(b, page, "topics", search)?;
        self.note(&s);
        self.can_search = s.search;
        for t in s.topics.unwrap_or_default() {
            if !self.topics.contains(&t) {
                self.topics.push(t);
            }
        }
        Ok(())
    }

    pub(crate) fn set_topic(&mut self, b: &mut Browser, page: &str, topic: &str) -> Result<()> {
        let s = ask(b, page, "topic", topic)?;
        self.note(&s);
        if let Some(now) = s.topic {
            self.topic = if now.contains(topic) { Field::Holds(topic.to_owned()) } else { Field::Refused(now) };
        }
        Ok(())
    }
}
