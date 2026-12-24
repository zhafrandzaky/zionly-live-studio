//! Ikon gift asli Zionly. Digambar dari benda yang disebut namanya, bukan dari gambar milik TikTok.
//!
//! Gift tanpa gambar, dan gift bernama merek atau tokoh, memakai ikon kado netral. Nama gift yang
//! ditampilkan selalu nama aslinya.
use crate::frame::Frame;
use resvg::{tiny_skia, usvg};

macro_rules! svg {
    ($n:literal) => {
        include_bytes!(concat!("../../../assets/gifts/", $n, ".svg"))
    };
}

const FALLBACK: &[u8] = svg!("gift");

/// Nama gift (huruf kecil, tanpa spasi dan tanda baca) dan gambarnya.
const ICONS: &[(&[&str], &[u8])] = &[
    (&["rose", "rosa", "mawar", "flower", "bunga"], svg!("rose")),
    (&["heart", "hati", "love", "loveyou", "hearts", "heartme"], svg!("heart")),
    (&["handhearts", "handheart", "hearthands"], svg!("heart-hands")),
    (&["fingerheart"], svg!("finger-heart")),
    (&["icecreamcone", "icecream", "eskrim"], svg!("ice-cream")),
    (&["thumbsup", "jempol"], svg!("thumbs-up")),
    (&["doughnut", "donut", "donat"], svg!("doughnut")),
    (&["cap", "topi", "hat"], svg!("cap")),
    (&["papercrane", "bangaukertas", "crane"], svg!("paper-crane")),
    (&["sunglasses", "kacamata", "kacamatahitam"], svg!("sunglasses")),
    (&["confetti", "konfeti", "party", "partypopper"], svg!("confetti")),
    (&["perfume", "parfum"], svg!("perfume")),
    (&["star", "bintang", "stars"], svg!("star")),
    (&["football", "soccer", "sepakbola", "bola"], svg!("football")),
    (&["mic", "microphone", "mikrofon", "goldenmic"], svg!("microphone")),
    (&["coffee", "kopi", "cupofcoffee"], svg!("coffee")),
    (&["cakeslice", "cake", "kue", "birthdaycake"], svg!("cake")),
    (&["rainbow", "pelangi"], svg!("rainbow")),
    (&["lightning", "lightningbolt", "petir"], svg!("lightning")),
    (&["crown", "mahkota"], svg!("crown")),
    (&["whale", "paus", "whalediving"], svg!("whale")),
    (&["lion", "singa"], svg!("lion")),
    (&["rocket", "roket"], svg!("rocket")),
    (&["castle", "istana", "kastel"], svg!("castle")),
    (&["balloon", "balon", "balloons"], svg!("balloon")),
    (&["gem", "diamond", "berlian", "permata"], svg!("gem")),
    (&["swan", "angsa"], svg!("swan")),
    (&["fireworks", "firework", "kembangapi"], svg!("fireworks")),
    (&["car", "sportscar", "racingcar", "mobil", "mobilbalap"], svg!("car")),
    (&["train", "kereta", "keretaapi"], svg!("train")),
    (&["galaxy", "galaksi"], svg!("galaxy")),
    (&["moneygun", "pistoluang"], svg!("money-gun")),
    (&["gamecontroller", "controller", "gamepad"], svg!("game")),
    (&["bear", "teddybear", "beruang"], svg!("bear")),
];

fn find(name: &str) -> Option<&'static [u8]> {
    let key: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    ICONS.iter().find(|(names, _)| names.contains(&key.as_str())).map(|(_, svg)| *svg)
}

/// Apakah gift ini punya gambar sendiri.
pub fn has_icon(name: &str) -> bool {
    find(name).is_some()
}

pub fn icon(name: &str, size: u32) -> Option<Frame> {
    render_svg(find(name).unwrap_or(FALLBACK), size)
}

/// Menggambar SVG persegi pada ukuran yang diminta. Hasilnya RGBA tanpa premultiply.
pub fn render_svg(svg: &[u8], size: u32) -> Option<Frame> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let mut map = tiny_skia::Pixmap::new(size, size)?;
    let k = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut map.as_mut());
    let px = map.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    Some(Frame::new(size as usize, size as usize, px.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws() {
        for (names, svg) in ICONS {
            let f = render_svg(svg, 64).unwrap_or_else(|| panic!("{names:?}"));
            assert!(f.data.chunks(4).filter(|p| p[3] > 200).count() > 300, "{names:?}");
        }
    }

    #[test]
    fn names_match_loosely_and_brands_stay_neutral() {
        assert!(has_icon("Ice Cream Cone") && has_icon("ROSE") && has_icon("Kembang Api"));
        assert!(!has_icon("TikTok") && !has_icon("Gift 99") && !has_icon(""));
        assert!(icon("TikTok", 32).is_some());
    }
}
