//! Templat adegan dan nilai awal tiap jenis sumber.
use crate::icons::Icon;
use zionly_domain::model::*;
use zionly_media::platform;

const AMBER: [u8; 4] = [242, 177, 56, 255];
const BOTH: [Orientation; 2] = [Orientation::Portrait, Orientation::Landscape];

pub fn icon(k: &Kind) -> Icon {
    match k {
        Kind::Camera { .. } => Icon::Camera,
        Kind::Display { .. } | Kind::Portal { .. } => Icon::Screen,
        Kind::Window { .. } => Icon::Window,
        Kind::Phone { .. } => Icon::Phone,
        Kind::Iphone { .. } => Icon::Cast,
        Kind::Network { .. } => Icon::Network,
        Kind::Image { .. } => Icon::Image,
        Kind::Video { .. } => Icon::Film,
        Kind::Text { .. } => Icon::Text,
        Kind::Color { .. } => Icon::Palette,
        Kind::Web { .. } => Icon::Globe,
        Kind::Timer { .. } => Icon::Timer,
        Kind::Clock { .. } => Icon::Clock,
        Kind::Goal { .. } => Icon::Target,
        Kind::Alert { .. } => Icon::Alert,
        Kind::ChatBox { .. } => Icon::Chat,
        Kind::Ranking { .. } => Icon::Trophy,
        Kind::Poll { .. } => Icon::Poll,
    }
}

fn camera_number(n: usize) -> Kind {
    let device = platform::cameras().into_iter().nth(n).map(|c| c.id).unwrap_or_default();
    Kind::Camera { device, width: 1280, height: 720, fps: 30 }
}
pub fn camera() -> Kind {
    camera_number(0)
}
pub fn screen(p: &mut Project) -> Kind {
    if platform::is_wayland() {
        Kind::Portal { request: p.new_id() }
    } else {
        Kind::Display { id: platform::displays().into_iter().next().map(|d| d.id).unwrap_or_default(), cursor: true }
    }
}
/// Di Wayland pilihan jendela ada di dialog sistem yang sama dengan pilihan layar.
pub fn window(p: &mut Project) -> Kind {
    if platform::is_wayland() { screen(p) } else { Kind::Window { id: String::new(), title: String::new() } }
}
pub fn text(s: &str) -> Kind {
    Kind::Text { text: s.into(), style: TextStyle::default() }
}
pub fn timer() -> Kind {
    let style = TextStyle { size: 140.0, ..Default::default() };
    Kind::Timer { seconds: 300, left_ms: 300_000, ends_ms: None, done: "Sebentar lagi".into(), style }
}
pub fn goal() -> Kind {
    let label = "Target pengikut baru".into();
    Kind::Goal { label, metric: Metric::Follows, value: 0, target: 50, color: AMBER, style: TextStyle::default() }
}
pub fn alert() -> Kind {
    Kind::Alert { gift: true, follow: true, share: false, min_diamonds: 1, seconds: 5.0, color: AMBER, style: TextStyle::default() }
}
pub fn chat_box() -> Kind {
    Kind::ChatBox { rows: 7, gifts: true, color: AMBER, style: TextStyle { size: 32.0, bold: false, ..Default::default() } }
}
pub fn ranking() -> Kind {
    Kind::Ranking { rows: 5, color: AMBER, style: TextStyle::default() }
}
pub fn poll() -> Kind {
    let options = vec!["Lanjut main".into(), "Ganti game".into()];
    Kind::Poll { question: "Ketik nomornya di chat".into(), options, color: AMBER, style: TextStyle::default() }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Template {
    Empty,
    Talk,
    Gaming,
    TwoCameras,
    Break,
}

impl Template {
    pub const ALL: [Template; 5] = [Template::Empty, Template::Talk, Template::Gaming, Template::TwoCameras, Template::Break];

    pub fn name(self) -> &'static str {
        match self {
            Template::Empty => "Kosong",
            Template::Talk => "Ngobrol",
            Template::Gaming => "Main game",
            Template::TwoCameras => "Dua kamera",
            Template::Break => "Jeda",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Template::Empty => "Mulai tanpa sumber apa pun",
            Template::Talk => "Kamera penuh, alert, dan kotak chat",
            Template::Gaming => "Layar game, kamera kecil, alert, dan chat",
            Template::TwoCameras => "Dua kamera berbagi layar",
            Template::Break => "Latar warna, teks, dan hitung mundur",
        }
    }

    /// Kotak tiap sumber: x, y, lebar, tinggi sebagai pecahan kanvas. Dipakai untuk contoh gambar dan posisi awal.
    pub fn boxes(self, o: Orientation) -> &'static [[f32; 4]] {
        let tall = o == Orientation::Portrait;
        match self {
            Template::Empty => &[],
            Template::Talk if tall => &[[0.0, 0.0, 1.0, 1.0], [0.08, 0.1, 0.84, 0.1], [0.03, 0.64, 0.66, 0.26]],
            Template::Talk => &[[0.0, 0.0, 1.0, 1.0], [0.3, 0.05, 0.4, 0.16], [0.02, 0.44, 0.34, 0.47]],
            Template::Gaming if tall => {
                &[[0.0, 0.34, 1.0, 0.316], [0.0, 0.0, 1.0, 0.316], [0.08, 0.33, 0.84, 0.1], [0.03, 0.665, 0.66, 0.235]]
            }
            Template::Gaming => &[[0.0, 0.0, 1.0, 1.0], [0.76, 0.72, 0.22, 0.22], [0.3, 0.05, 0.4, 0.16], [0.02, 0.44, 0.34, 0.47]],
            Template::TwoCameras if tall => &[[0.0, 0.0, 1.0, 0.5], [0.0, 0.5, 1.0, 0.5]],
            Template::TwoCameras => &[[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.5, 1.0]],
            Template::Break if tall => &[[0.0, 0.0, 1.0, 1.0], [0.1, 0.38, 0.8, 0.06], [0.18, 0.46, 0.64, 0.12]],
            Template::Break => &[[0.0, 0.0, 1.0, 1.0], [0.25, 0.32, 0.5, 0.1], [0.3, 0.46, 0.4, 0.2]],
        }
    }

    pub fn build(self, p: &mut Project) -> Vec<Item> {
        let parts: Vec<(&str, Kind)> = match self {
            Template::Empty => vec![],
            Template::Talk => vec![("Kamera", camera()), ("Alert", alert()), ("Kotak chat", chat_box())],
            Template::Gaming => vec![("Layar game", screen(p)), ("Kamera", camera()), ("Alert", alert()), ("Kotak chat", chat_box())],
            Template::TwoCameras => vec![("Kamera 1", camera()), ("Kamera 2", camera_number(1))],
            Template::Break => vec![
                ("Latar", Kind::Color { a: [18, 23, 27, 255], b: [64, 44, 30, 255], angle: 20.0 }),
                ("Judul", text("Segera kembali")),
                ("Hitung mundur", timer()),
            ],
        };
        let mut items = vec![];
        for (n, (name, kind)) in parts.into_iter().enumerate() {
            let mut item = Item::new(p.new_id(), name.into(), kind);
            for o in BOTH {
                item.pose[o.index()] = Some(place(&item, self.boxes(o)[n], o));
            }
            items.push(item);
        }
        items
    }
}

/// Kamera dan layar menutup kotaknya, dan sisanya dipotong. Widget dan teks muat di dalamnya.
fn place(item: &Item, b: [f32; 4], o: Orientation) -> Pose {
    let (cw, ch) = o.size();
    let (w, h) = (b[2] * cw, b[3] * ch);
    let (cx, cy) = (b[0] * cw + w / 2.0, b[1] * ch + h / 2.0);
    let aspect = match &item.kind {
        Kind::Camera { .. } | Kind::Display { .. } | Kind::Portal { .. } | Kind::Window { .. } => 16.0 / 9.0,
        k => match k.fixed_size() {
            Some((a, b)) => a as f32 / b as f32,
            None => return Pose { cx, cy, w, h, rot: 0.0 },
        },
    };
    let cover = item.kind.fixed_size().is_none();
    let wide = (w, w / aspect);
    let (w, h) = if (wide.1 >= h) == cover { wide } else { (h * aspect, h) };
    Pose { cx, cy, w, h, rot: 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_have_one_box_per_item() {
        for t in Template::ALL {
            let n = t.build(&mut Project::default()).len();
            for o in BOTH {
                assert_eq!(t.boxes(o).len(), n, "{t:?}");
            }
        }
    }

    #[test]
    fn widgets_fit_and_cameras_cover_their_box() {
        let item = |k| Item::new(1, String::new(), k);
        let p = place(&item(chat_box()), [0.0, 0.0, 0.5, 0.5], Orientation::Portrait);
        assert!(p.w <= 540.1 && p.h <= 960.1);
        let c = place(&item(camera()), [0.0, 0.0, 1.0, 1.0], Orientation::Portrait);
        assert!(c.w >= 1080.0 && c.h >= 1919.9);
    }
}
