//! Gambar gift asli Zionly. Digambar dari benda yang disebut namanya, bukan dari gambar milik TikTok.
//!
//! `assets/gifts/nama.txt` menghubungkan kata di dalam nama gift dengan gambarnya, jadi gift baru
//! seperti "Rose Bear" langsung mendapat beruang dan mawar. Gift bernama merek atau tokoh, dan nama
//! yang tidak dikenali, memakai ikon kado. Nama gift yang ditampilkan selalu nama aslinya.
use crate::frame::Frame;
use crate::gift_motifs::MOTIFS;
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use tiny_skia::{BlendMode, Pixmap, PixmapPaint, Transform};
use zionly_domain::model::GiftMedia;

/// Di bawah ukuran ini gambar kedua tidak terbaca, jadi tidak digambar.
const SECOND_FROM: u32 = 28;
const LONGEST_PHRASE: usize = 4;

/// Satu atau dua gambar yang mewakili sebuah gift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Art {
    pub main: &'static str,
    pub second: Option<&'static str>,
}

const NEUTRAL: Art = Art { main: "gift", second: None };

#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// Makhluk hidup: selalu gambar utama.
    Creature,
    Thing,
    /// Suasana: hanya gambar kedua bila ada benda lain.
    Mood,
}

/// Isi `nama.txt` setelah dibaca.
#[derive(Default)]
struct Names {
    neutral: Vec<Vec<&'static str>>,
    whole: HashMap<String, Art>,
    phrases: HashMap<&'static str, (Role, &'static str)>,
}

static NAMES: LazyLock<Names> = LazyLock::new(|| Names::read(include_str!("../../../assets/gifts/nama.txt")));

impl Names {
    fn read(text: &'static str) -> Self {
        let mut names = Self::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            if let Some((name, art)) = line.strip_prefix('=').and_then(|l| l.rsplit_once(": ")) {
                let (main, second) = art.split_once(" + ").map_or((art, None), |(a, b)| (a, Some(b)));
                names.whole.insert(words(name).join(" "), Art { main, second });
            } else if let Some((motif, list)) = line.split_once(": ") {
                let list = list.split(", ");
                let (role, motif) = match motif.split_at(1) {
                    ("*", m) => (Role::Creature, m),
                    ("~", m) => (Role::Mood, m),
                    _ => (Role::Thing, motif),
                };
                if motif == "netral" {
                    names.neutral.extend(list.map(|p| p.split(' ').collect()));
                } else {
                    names.phrases.extend(list.map(|p| (p, (role, motif))));
                }
            }
        }
        names
    }

    fn find(&self, name: &str) -> Option<Art> {
        let words = words(name);
        if let Some(art) = self.whole.get(&words.join(" ")) {
            return Some(*art);
        }
        let blocked = |p: &Vec<&str>| words.windows(p.len()).any(|w| w.iter().zip(p).all(|(w, p)| w == p || singular(w) == *p));
        if self.neutral.iter().any(blocked) {
            return None;
        }
        let found = self.scan(&words);
        // "Umbrella of Love" adalah payung, sedangkan "Heart Guitar" adalah gitar.
        let joint = words.iter().position(|w| matches!(w.as_str(), "of" | "in" | "on" | "for" | "with"));
        let head = |at: &usize| joint.is_none_or(|j| *at < j);
        let things = || found.iter().filter(|f| f.1 == Role::Thing);
        let main = (found.iter().find(|f| f.1 == Role::Creature))
            .or_else(|| things().rfind(|f| head(&f.0)))
            .or_else(|| things().next_back())
            .or(found.last())?
            .2;
        let others = || found.iter().filter(|f| f.2 != main);
        let second = others().rfind(|f| f.1 != Role::Mood).or_else(|| others().next_back()).map(|f| f.2);
        Some(Art { main, second })
    }

    /// Semua rangkaian kata yang dikenali beserta letaknya. Rangkaian terpanjang didahulukan.
    fn scan(&self, words: &[String]) -> Vec<(usize, Role, &'static str)> {
        let (mut found, mut at) = (Vec::new(), 0);
        while at < words.len() {
            let longest = LONGEST_PHRASE.min(words.len() - at);
            let hit = (1..=longest).rev().find_map(|n| {
                let phrase = words[at..at + n].join(" ");
                let known = self.phrases.get(phrase.as_str()).or_else(|| self.phrases.get(singular(&phrase)))?;
                Some((n, *known))
            });
            let step = hit.map_or(1, |(n, (role, motif))| {
                found.push((at, role, motif));
                n
            });
            at += step;
        }
        found
    }
}

/// Kata dalam huruf kecil. Tanda baca memisahkan kata, kecuali apostrof yang dibuang.
fn words(name: &str) -> Vec<String> {
    let plain: String = name
        .chars()
        .filter(|c| !matches!(c, '\'' | '\u{2019}'))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' => 'u',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    plain.split_whitespace().map(String::from).collect()
}

fn singular(word: &str) -> &str {
    word.strip_suffix('s').unwrap_or(word)
}

/// Gambar untuk sebuah nama gift.
pub fn art(name: &str) -> Art {
    NAMES.find(name).unwrap_or(NEUTRAL)
}

fn motif(name: &str) -> Option<&'static [u8]> {
    MOTIFS.binary_search_by_key(&name, |m| m.0).ok().map(|i| MOTIFS[i].1)
}

impl Art {
    pub fn draw(self, size: u32) -> Option<Frame> {
        let main = motif(self.main)?;
        let second = self.second.filter(|_| size >= SECOND_FROM).and_then(motif);
        let Some(second) = second else { return render_svg(main, size) };
        let mut map = Pixmap::new(size, size)?;
        draw_svg(&mut map, main, 0.0, 0.0, 0.86)?;
        let mut badge = Pixmap::new(size, size)?;
        draw_svg(&mut badge, second, 0.5, 0.5, 0.5)?;
        // Celah tipis di sekeliling gambar kedua memisahkannya dari gambar utama.
        let cut = PixmapPaint { blend_mode: BlendMode::DestinationOut, ..Default::default() };
        let gap = size as f32 * 0.022;
        for step in 0..12 {
            let (y, x) = (step as f32 * std::f32::consts::TAU / 12.0).sin_cos();
            map.draw_pixmap(0, 0, badge.as_ref(), &cut, Transform::from_translate(x * gap, y * gap), None);
        }
        map.draw_pixmap(0, 0, badge.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        Some(to_frame(&map))
    }
}

/// Gambar siap pakai untuk widget: gambar pilihan pengguna bila ada, selain itu gambar bawaan.
#[derive(Default)]
pub struct GiftPictures {
    own: HashMap<PathBuf, Option<Arc<Frame>>>,
    drawn: HashMap<Art, Option<Arc<Frame>>>,
}

impl GiftPictures {
    const SIDE: u32 = 192;
    const KEEP: usize = 32;

    pub fn of(&mut self, name: &str, media: &[GiftMedia]) -> Option<Arc<Frame>> {
        let own = media.iter().find(|g| g.gift.eq_ignore_ascii_case(name)).and_then(|g| g.image.as_ref());
        let own = own.and_then(|p| self.own.entry(p.clone()).or_insert_with(|| Frame::load(p).ok().map(Arc::new)).clone());
        own.or_else(|| {
            if self.drawn.len() >= Self::KEEP {
                self.drawn.clear();
            }
            let art = art(name);
            self.drawn.entry(art).or_insert_with(|| art.draw(Self::SIDE).map(Arc::new)).clone()
        })
    }
}

/// Letak dan skala dihitung sebagai bagian dari lebar kanvas.
fn draw_svg(map: &mut Pixmap, svg: &[u8], x: f32, y: f32, scale: f32) -> Option<()> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let side = map.width() as f32;
    let k = side * scale / tree.size().width().max(tree.size().height());
    resvg::render(&tree, Transform::from_scale(k, k).post_translate(x * side, y * side), &mut map.as_mut());
    Some(())
}

/// Menggambar SVG persegi pada ukuran yang diminta. Hasilnya RGBA tanpa premultiply.
pub fn render_svg(svg: &[u8], size: u32) -> Option<Frame> {
    let mut map = Pixmap::new(size, size)?;
    draw_svg(&mut map, svg, 0.0, 0.0, 1.0)?;
    Some(to_frame(&map))
}

fn to_frame(map: &Pixmap) -> Frame {
    let px = map.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    Frame::new(map.width() as usize, map.height() as usize, px.collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const KNOWN: &str = include_str!("../tests/data/nama-gift.txt");

    fn pair(name: &str) -> (&'static str, Option<&'static str>) {
        let a = art(name);
        (a.main, a.second)
    }

    #[test]
    fn every_motif_fills_the_canvas_without_being_cut() {
        for (name, svg) in MOTIFS {
            let f = render_svg(svg, 64).unwrap_or_else(|| panic!("{name}"));
            let solid = |x: usize, y: usize| f.data[(y * 64 + x) * 4 + 3] > 128;
            let area = (0..64 * 64).filter(|i| solid(i % 64, i / 64)).count();
            let edge = (0..64).flat_map(|i| [solid(i, 0), solid(i, 63), solid(0, i), solid(63, i)]).filter(|s| *s).count();
            assert!(area > 400, "{name}: hanya mengisi {area} titik");
            assert!(edge < 8, "{name}: {edge} titik terpotong di tepi");
        }
    }

    #[test]
    fn list_matches_the_files() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/gifts");
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| Some(e.unwrap().file_name().to_str()?.strip_suffix(".svg")?.to_string()))
            .collect();
        files.sort();
        assert_eq!(files, MOTIFS.iter().map(|m| m.0).collect::<Vec<_>>());
        let named = NAMES.phrases.values().map(|p| p.1);
        let named: Vec<_> = named.chain(NAMES.whole.values().flat_map(|a| [Some(a.main), a.second]).flatten()).collect();
        assert_eq!(named.iter().find(|n| motif(n).is_none()), None, "gambar di nama.txt tidak ada");
        assert_eq!(files.iter().find(|f| !named.contains(&f.as_str())), None, "gambar tidak dipakai nama.txt");
    }

    /// Nama tanpa gambar hanya boleh merek, tokoh, dan yang artinya tidak diketahui.
    #[test]
    fn known_gifts_have_art() {
        let missing: Vec<_> = KNOWN.lines().filter(|n| NAMES.find(n).is_none()).collect();
        let is_name =
            |n: &&&str| !NAMES.scan(&words(n)).is_empty() || words(n).iter().any(|w| NAMES.neutral.iter().any(|p| p[0] == singular(w)));
        let unknown: Vec<_> = missing.iter().filter(|n| !is_name(n)).collect();
        println!("{} nama, {} memakai ikon kado", KNOWN.lines().count(), missing.len());
        assert_eq!(unknown, [&"Silver Champopo"]);
    }

    #[test]
    fn picks_the_thing_that_was_named() {
        assert_eq!(pair("ROSE"), ("rose", None));
        assert_eq!(pair("Kembang Api"), ("fireworks", None));
        assert_eq!(pair("Rose Bear"), ("bear", Some("rose")));
        assert_eq!(pair("Heart Guitar"), ("guitar", Some("heart")));
        assert_eq!(pair("Umbrella of Love"), ("umbrella", Some("heart")));
        assert_eq!(pair("Cáncer I"), ("cancer", None));
        assert_eq!(pair("Hand Hearts"), ("hand-heart", None));
        assert_eq!(pair("Golden Sports Car"), ("gold-sports-car", None));
    }

    #[test]
    fn brands_characters_and_unknown_names_stay_neutral() {
        for name in ["TikTok", "TikTok Universe+", "Rosie the Rose Bean", "Tom's Hug", "Leon and Lion", "Gift 99", ""] {
            assert_eq!(art(name), NEUTRAL, "{name}");
        }
        assert!(NEUTRAL.draw(32).is_some());
    }

    #[test]
    fn second_motif_only_when_it_can_be_read() {
        let a = art("Rose Bear");
        let small = Art { second: None, ..a };
        assert_eq!(a.draw(20).unwrap().data, small.draw(20).unwrap().data);
        assert_ne!(a.draw(64).unwrap().data, small.draw(64).unwrap().data);
    }
}
