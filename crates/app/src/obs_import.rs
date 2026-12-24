//! Membaca berkas koleksi adegan OBS Studio dan mengubahnya menjadi adegan Zionly.
//!
//! OBS menyimpan letak sebagai titik jangkar ditambah skala terhadap ukuran asli sumber. Di sini semuanya dihitung
//! menjadi titik tengah dan ukuran jadi, lalu dipaskan ke kanvas potret dan lanskap.
use crate::templates;
use anyhow::{Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use zionly_domain::model::*;
use zionly_media::platform::{self, Choice};
use zionly_media::{ffmpeg, frame};

#[derive(Default, Debug)]
pub struct Report {
    pub scenes: usize,
    pub items: usize,
    /// Hal yang tidak ikut atau masih perlu diperiksa.
    pub notes: Vec<String>,
}

impl Report {
    fn note(&mut self, s: String) {
        if !self.notes.contains(&s) {
            self.notes.push(s);
        }
    }
}

/// Koleksi adegan OBS yang ada di komputer ini: nama dan berkasnya.
pub fn found() -> Vec<(String, PathBuf)> {
    let mut roots = vec![];
    if cfg!(windows) {
        roots.extend(std::env::var_os("APPDATA").map(PathBuf::from));
    } else if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push(std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from));
        roots.push(home.join(".var/app/com.obsproject.Studio/config"));
    }
    let mut out: Vec<_> = roots
        .iter()
        .filter_map(|r| std::fs::read_dir(r.join("obs-studio/basic/scenes")).ok())
        .flat_map(|d| d.flatten())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| Some((p.file_stem()?.to_string_lossy().replace('_', " "), p)))
        .collect();
    out.sort();
    out.dedup();
    out
}

pub fn load(path: &Path, p: &mut Project) -> Result<Report> {
    let text = std::fs::read_to_string(path).context("berkas tidak bisa dibaca")?;
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).context("isinya bukan berkas JSON")?;
    convert(&v, p)
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn num(v: &Value, key: &str, default: f32) -> f32 {
    v[key].as_f64().map_or(default, |n| n as f32)
}
fn flag(v: &Value, key: &str, default: bool) -> bool {
    v[key].as_bool().unwrap_or(default)
}
fn pair(v: &Value, key: &str) -> Option<(f32, f32)> {
    Some((v[key]["x"].as_f64()? as f32, v[key]["y"].as_f64()? as f32))
}
/// OBS menyimpan warna sebagai ABGR.
fn color(v: &Value, key: &str, default: u32) -> [u8; 4] {
    v[key].as_u64().map_or(default, |n| n as u32).to_le_bytes()
}

/// Letak satu sumber di dalam induknya. Skala negatif berarti dicerminkan.
#[derive(Clone, Copy, Debug)]
struct Place {
    center: (f32, f32),
    scale: (f32, f32),
    /// Derajat.
    rot: f32,
    /// Ukuran setelah dipotong, sebelum diskalakan.
    size: (f32, f32),
}

fn turn((x, y): (f32, f32), degrees: f32) -> (f32, f32) {
    let (s, c) = degrees.to_radians().sin_cos();
    (x * c - y * s, x * s + y * c)
}

/// Jarak titik tengah dari jangkar. Bit perataan OBS: 1 kiri, 2 kanan, 4 atas, 8 bawah.
fn from_anchor(align: u64, (w, h): (f32, f32)) -> (f32, f32) {
    let side = |low: u64, high: u64, n: f32| match (align & low != 0, align & high != 0) {
        (_, true) => -n / 2.0,
        (true, _) => n / 2.0,
        _ => 0.0,
    };
    (side(1, 2, w), side(4, 8, h))
}

impl Place {
    fn read(i: &Value, native: (f32, f32)) -> Self {
        let size = (
            (native.0 - num(i, "crop_left", 0.0) - num(i, "crop_right", 0.0)).max(1.0),
            (native.1 - num(i, "crop_top", 0.0) - num(i, "crop_bottom", 0.0)).max(1.0),
        );
        let pos = pair(i, "pos").unwrap_or_default();
        let rot = num(i, "rot", 0.0);
        let align = i["align"].as_u64().unwrap_or(5);
        let mut scale = pair(i, "scale").unwrap_or((1.0, 1.0));
        let bounds = pair(i, "bounds").filter(|b| b.0 > 0.0 && b.1 > 0.0);
        let kind = i["bounds_type"].as_u64().unwrap_or(0);
        let offset = match bounds {
            Some(b) if kind > 0 => {
                let (kx, ky) = (b.0 / size.0, b.1 / size.1);
                let k = match kind {
                    1 => (kx, ky),
                    3 => (kx.max(ky), kx.max(ky)),
                    4 => (kx, kx),
                    5 => (ky, ky),
                    6 => (kx.min(ky).min(1.0), kx.min(ky).min(1.0)),
                    _ => (kx.min(ky), kx.min(ky)),
                };
                scale = (k.0.copysign(scale.0), k.1.copysign(scale.1));
                // Isi menempel ke sisi kotak sesuai perataannya sendiri.
                let spare = (b.0 - size.0 * k.0, b.1 - size.1 * k.1);
                let (box_at, inside) = (from_anchor(align, b), from_anchor(i["bounds_align"].as_u64().unwrap_or(0), spare));
                (box_at.0 - inside.0, box_at.1 - inside.1)
            }
            _ => from_anchor(align, (size.0 * scale.0, size.1 * scale.1)),
        };
        let d = turn(offset, rot);
        Self { center: (pos.0 + d.0, pos.1 + d.1), scale, rot, size }
    }

    /// Letak `self` bila induknya sendiri diletakkan di `parent`.
    fn inside(self, parent: &Self) -> Self {
        let from_middle = (self.center.0 - parent.size.0 / 2.0, self.center.1 - parent.size.1 / 2.0);
        let d = turn((from_middle.0 * parent.scale.0, from_middle.1 * parent.scale.1), parent.rot);
        let mirrored = parent.scale.0 * parent.scale.1 < 0.0;
        Self {
            center: (parent.center.0 + d.0, parent.center.1 + d.1),
            scale: (self.scale.0 * parent.scale.0, self.scale.1 * parent.scale.1),
            rot: parent.rot + if mirrored { -self.rot } else { self.rot },
            size: self.size,
        }
    }

    /// Kanvas asal dimuat utuh di tengah kanvas tujuan.
    fn pose(&self, from: (f32, f32), to: Orientation) -> Pose {
        let (cw, ch) = to.size();
        let k = (cw / from.0).min(ch / from.1);
        Pose {
            cx: cw / 2.0 + (self.center.0 - from.0 / 2.0) * k,
            cy: ch / 2.0 + (self.center.1 - from.1 / 2.0) * k,
            w: self.size.0 * self.scale.0.abs() * k,
            h: self.size.1 * self.scale.1.abs() * k,
            rot: (self.rot + 180.0).rem_euclid(360.0) - 180.0,
        }
    }
}

struct Import<'a> {
    sources: Vec<&'a Value>,
    canvas: (f32, f32),
    cameras: Vec<Choice>,
    report: Report,
}

/// Hasil membaca satu sumber: jenisnya dan ukuran aslinya.
type Made = Option<(Kind, (f32, f32))>;

fn convert(v: &Value, p: &mut Project) -> Result<Report> {
    let list = |key: &str| v[key].as_array().map(Vec::as_slice).unwrap_or_default();
    let sources: Vec<&Value> = list("sources").iter().chain(list("groups")).collect();
    let scenes: Vec<&Value> = sources.iter().copied().filter(|s| text(s, "id") == "scene").collect();
    anyhow::ensure!(!scenes.is_empty(), "tidak ada adegan OBS di berkas ini");
    let named = list("scene_order").iter().filter_map(|o| scenes.iter().find(|s| s["name"] == o["name"]).copied());
    let mut order: Vec<&Value> = named.collect();
    for s in &scenes {
        if !order.iter().any(|o| std::ptr::eq(*o, *s)) {
            order.push(s);
        }
    }
    let first_item = |s: &&Value| s["settings"]["items"].as_array().and_then(|i| pair(i.first()?, "scale_ref"));
    let canvas = pair(v, "resolution")
        .or_else(|| scenes.iter().find_map(first_item))
        .filter(|c| c.0 >= 16.0 && c.1 >= 16.0)
        .unwrap_or((1920.0, 1080.0));
    let mut im = Import { sources, canvas, cameras: platform::cameras(), report: Report::default() };
    let mut active = None;
    for s in order {
        let mut items = vec![];
        im.scene(p, s, None, true, 0, &mut items);
        let id = p.new_id();
        if active.is_none() || s["name"] == v["current_scene"] {
            active = Some(id);
        }
        im.report.scenes += 1;
        im.report.items += items.len();
        p.scenes.push(Scene { id, name: text(s, "name").chars().take(40).collect(), items });
    }
    p.active = active.unwrap_or(p.active);
    p.orientation = if canvas.0 >= canvas.1 { Orientation::Landscape } else { Orientation::Portrait };
    Ok(im.report)
}

impl<'a> Import<'a> {
    fn source_of(&self, i: &Value) -> Option<&'a Value> {
        let uuid = text(i, "source_uuid");
        let same = |s: &&&Value| !uuid.is_empty() && text(s, "uuid") == uuid;
        self.sources.iter().find(same).or_else(|| self.sources.iter().find(|s| s["name"] == i["name"])).copied()
    }

    /// Isi adegan atau grup, dari belakang ke depan. Grup dan adegan di dalam adegan dilebur ke `out`.
    fn scene(&mut self, p: &mut Project, s: &'a Value, parent: Option<&Place>, visible: bool, depth: u32, out: &mut Vec<Item>) {
        for i in s["settings"]["items"].as_array().into_iter().flatten() {
            let name = text(i, "name");
            let Some(src) = self.source_of(i) else { continue };
            let shown = visible && flag(i, "visible", true);
            let put = |native| {
                let at = Place::read(i, native);
                parent.map_or(at, |up| at.inside(up))
            };
            if matches!(text(src, "id"), "scene" | "group") {
                // Batas kedalaman menjaga dari berkas rusak yang saling memuat.
                if depth < 8 {
                    let native = if text(src, "id") == "scene" { self.canvas } else { self.extent(src) };
                    self.scene(p, src, Some(&put(native)), shown, depth + 1, out);
                }
                continue;
            }
            let Some((kind, native)) = self.kind(p, src, name) else { continue };
            let at = put(native);
            let mut item = Item::new(p.new_id(), name.chars().take(40).collect(), kind);
            for o in [Orientation::Portrait, Orientation::Landscape] {
                item.pose[o.index()] = Some(at.pose(self.canvas, o));
            }
            // Warna digambar dengan ukuran tetap lalu direntangkan, jadi ukuran aslinya tidak berlaku.
            if !matches!(item.kind, Kind::Color { .. }) {
                let c = |key: &str, whole: f32| (num(i, key, 0.0) / whole).clamp(0.0, 0.95);
                item.look.crop = [c("crop_left", native.0), c("crop_top", native.1), c("crop_right", native.0), c("crop_bottom", native.1)];
                item.seen = Some(at.size);
            } else {
                item.seen = Some((540.0, 960.0));
            }
            (item.look.flip_h, item.look.flip_v) = (at.scale.0 < 0.0, at.scale.1 < 0.0);
            item.visible = shown;
            item.locked = flag(i, "locked", false);
            item.volume = num(src, "volume", 1.0).clamp(0.0, 2.0);
            item.muted = flag(src, "muted", false);
            self.filters(src, &mut item.look, name);
            out.push(item);
        }
    }

    /// Ukuran grup adalah batas terluar isinya.
    fn extent(&mut self, group: &'a Value) -> (f32, f32) {
        let mut far = (1.0f32, 1.0f32);
        for i in group["settings"]["items"].as_array().into_iter().flatten() {
            let Some(src) = self.source_of(i) else { continue };
            let at = Place::read(i, self.native(src));
            let (w, h) = (at.size.0 * at.scale.0.abs() / 2.0, at.size.1 * at.scale.1.abs() / 2.0);
            let (s, c) = at.rot.to_radians().sin_cos();
            far.0 = far.0.max(at.center.0 + w * c.abs() + h * s.abs());
            far.1 = far.1.max(at.center.1 + w * s.abs() + h * c.abs());
        }
        far
    }

    /// Ukuran asli sumber. Layar dan jendela dianggap sebesar kanvas, karena ukurannya baru diketahui saat ditangkap.
    fn native(&self, src: &Value) -> (f32, f32) {
        let s = &src["settings"];
        let id = text(src, "id");
        let sized = |w: f32, h: f32| (num(s, "width", w).max(1.0), num(s, "height", h).max(1.0));
        match id {
            "image_source" => frame::image_size(Path::new(text(s, "file"))).unwrap_or(self.canvas),
            "ffmpeg_source" => ffmpeg::video_size(Path::new(text(s, "local_file"))).unwrap_or(self.canvas),
            "browser_source" => sized(800.0, 600.0),
            "color_source" | "color_source_v2" => sized(400.0, 400.0),
            _ if id.starts_with("color_source") => sized(1920.0, 1080.0),
            _ if id.starts_with("text_") => {
                let size = num(&s["font"], "size", 256.0);
                let t = text(s, "text");
                let longest = t.lines().map(|l| l.chars().count()).max().unwrap_or(1).max(1);
                // Perkiraan; ukuran sebenarnya menyusul begitu teksnya digambar.
                (longest as f32 * size * 0.55, t.lines().count().max(1) as f32 * size * 1.2)
            }
            "dshow_input" | "v4l2_input" => {
                let (w, h) = camera_size(s);
                (w as f32, h as f32)
            }
            _ => self.canvas,
        }
    }

    fn kind(&mut self, p: &mut Project, src: &Value, name: &str) -> Made {
        let s = &src["settings"];
        let id = text(src, "id");
        let kind = match id {
            "image_source" => {
                let path = PathBuf::from(text(s, "file"));
                self.check(name, &path);
                Kind::Image { path }
            }
            "ffmpeg_source" if flag(s, "is_local_file", true) => {
                let path = PathBuf::from(text(s, "local_file"));
                self.check(name, &path);
                Kind::Video { path, looped: flag(s, "looping", false) }
            }
            "browser_source" if !flag(s, "is_local_file", false) => {
                let (w, h) = self.native(src);
                Kind::Web { url: text(s, "url").into(), width: w as u32, height: h as u32, mute: false }
            }
            "dshow_input" | "v4l2_input" | "pipewire-camera-source" | "av_capture_input" => {
                let device = self.camera(s);
                if device.is_empty() {
                    self.report.note(format!("{name}: pilih kameranya di pengaturan sumber."));
                }
                let (width, height) = camera_size(s);
                Kind::Camera { device, width, height, fps: 30 }
            }
            "monitor_capture" | "xshm_input" | "xshm_input_v2" | "pipewire-desktop-capture-source" | "pipewire-screen-capture-source" => {
                self.report.note(format!("{name}: periksa apakah layar yang ditangkap sudah benar."));
                templates::screen(p)
            }
            "window_capture" | "game_capture" | "xcomposite_input" | "pipewire-window-capture-source" => {
                self.report.note(format!("{name}: pilih lagi jendela atau gamenya di pengaturan sumber."));
                templates::window(p)
            }
            _ if id.starts_with("color_source") => {
                let c = color(s, "color", 0xFFFF_FFFF);
                Kind::Color { a: c, b: c, angle: 0.0 }
            }
            _ if id.starts_with("text_") => {
                if flag(s, "read_from_file", false) || flag(s, "from_file", false) {
                    self.report.note(format!("{name}: teks dari berkas tidak diperbarui otomatis di Zionly."));
                }
                Kind::Text { text: text(s, "text").into(), style: text_style(s) }
            }
            _ if ["wasapi", "pulse", "alsa", "coreaudio", "jack", "sndio", "pipewire-audio"].iter().any(|a| id.starts_with(a)) => {
                self.report.note("Sumber suara tidak ikut. Atur mikrofon dan suara komputer di mixer.".into());
                return None;
            }
            _ => {
                self.report.note(format!("{name}: jenis sumber ini belum didukung, jadi dilewati."));
                return None;
            }
        };
        let native = self.native(src);
        Some((kind, native))
    }

    fn check(&mut self, name: &str, path: &Path) {
        if !path.exists() {
            self.report.note(format!("{name}: berkasnya tidak ditemukan. Pilih lagi di pengaturan sumber."));
        }
    }

    /// Windows menyimpan "Nama:jalur perangkat", sedangkan Linux menyimpan berkas perangkatnya.
    fn camera(&self, s: &Value) -> String {
        let id = [text(s, "video_device_id"), text(s, "device_id")].into_iter().find(|d| !d.is_empty()).unwrap_or_default();
        let real = std::fs::canonicalize(id).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let name = id.split(':').next().unwrap_or_default().replace("#22", ":").replace("#23", "#");
        let hit = |c: &&Choice| c.id == id || c.id == real || (!name.is_empty() && c.name == name);
        let only = || self.cameras.first().filter(|_| self.cameras.len() == 1);
        self.cameras.iter().find(hit).or_else(only).map(|c| c.id.clone()).unwrap_or_default()
    }

    fn filters(&mut self, src: &Value, look: &mut Look, name: &str) {
        for f in src["filters"].as_array().into_iter().flatten().filter(|f| flag(f, "enabled", true)) {
            let s = &f["settings"];
            let id = text(f, "id");
            match id {
                "chroma_key_filter" | "chroma_key_filter_v2" => {
                    let key = match s["key_color_type"].as_str().unwrap_or("green") {
                        "blue" => [0, 0, 255],
                        "magenta" => [255, 0, 255],
                        "custom" => {
                            let c = color(s, "key_color", 0x0000_FF00);
                            [c[0], c[1], c[2]]
                        }
                        _ => [0, 255, 0],
                    };
                    look.chroma = Some(Chroma {
                        color: key,
                        tolerance: num(s, "similarity", 400.0) / 1000.0,
                        softness: (num(s, "smoothness", 80.0) / 1000.0).max(0.01),
                        ..Chroma::default()
                    });
                }
                "color_filter" | "color_filter_v2" => {
                    let contrast = num(s, "contrast", 0.0);
                    look.contrast =
                        if contrast < 0.0 && id.ends_with("v2") { 1.0 / (1.0 - contrast) } else { 1.0 + contrast }.clamp(0.0, 3.0);
                    look.brightness = num(s, "brightness", 0.0).clamp(-1.0, 1.0);
                    look.saturation = (1.0 + num(s, "saturation", 0.0)).clamp(0.0, 3.0);
                    look.hue = num(s, "hue_shift", 0.0);
                    // Versi lama memakai 0 sampai 100.
                    look.opacity =
                        if id.ends_with("v2") { num(s, "opacity", 1.0) } else { num(s, "opacity", 100.0) / 100.0 }.clamp(0.0, 1.0);
                }
                _ => {
                    let label = Some(text(f, "name")).filter(|n| !n.is_empty()).unwrap_or(id);
                    self.report.note(format!("{name}: filter \"{label}\" tidak ikut."));
                }
            }
        }
    }
}

fn camera_size(s: &Value) -> (u32, u32) {
    let size = match &s["resolution"] {
        Value::String(t) => t.split_once('x').and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?))),
        // V4L2: lebar di 16 bit atas, tinggi di 16 bit bawah. -1 berarti mengikuti perangkat.
        Value::Number(n) => n.as_u64().map(|n| ((n >> 16) as u32, (n & 0xFFFF) as u32)),
        _ => None,
    };
    size.filter(|(w, h)| (16..=7680).contains(w) && (16..=4320).contains(h)).unwrap_or((1280, 720))
}

fn text_style(s: &Value) -> TextStyle {
    let font = &s["font"];
    let gdi = s["color"].is_u64() || s["color1"].is_null();
    let faded = |mut c: [u8; 4], percent: f32| {
        c[3] = (percent.clamp(0.0, 100.0) * 2.55) as u8;
        c
    };
    TextStyle {
        font: font["face"].as_str().unwrap_or("Plus Jakarta Sans").into(),
        size: num(font, "size", 256.0).clamp(16.0, 300.0),
        bold: font["flags"].as_u64().unwrap_or(0) & 1 != 0 || text(font, "style").contains("Bold"),
        color: if gdi { faded(color(s, "color", 0xFFFF_FFFF), num(s, "opacity", 100.0)) } else { color(s, "color1", 0xFFFF_FFFF) },
        background: faded(color(s, "bk_color", 0), num(s, "bk_opacity", 0.0)),
        outline: if !flag(s, "outline", false) { 0.0 } else { num(s, "outline_size", 2.0).clamp(0.0, 20.0) },
        outline_color: if gdi { faded(color(s, "outline_color", 0x00FF_FFFF), num(s, "outline_opacity", 100.0)) } else { [0, 0, 0, 255] },
        align: match text(s, "align") {
            "center" => 1,
            "right" => 2,
            _ => 0,
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(name: &str, more: Value) -> Value {
        let mut v = json!({"name": name, "pos": {"x": 0.0, "y": 0.0}, "scale": {"x": 1.0, "y": 1.0}, "rot": 0.0, "align": 5,
            "bounds_type": 0, "visible": true, "locked": false});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    }

    fn sample() -> Value {
        json!({
            "current_scene": "Main", "resolution": {"x": 1920, "y": 1080},
            "scene_order": [{"name": "Jeda"}, {"name": "Main"}],
            "sources": [
                {"id": "scene", "name": "Main", "settings": {"items": [
                    item("Overlay", json!({"pos": {"x": 100.0, "y": 50.0}, "scale": {"x": 0.5, "y": 0.5}, "crop_left": 80})),
                    item("Kamera", json!({"pos": {"x": 1920.0, "y": 1080.0}, "align": 10, "bounds_type": 2, "bounds": {"x": 480.0, "y": 480.0}, "bounds_align": 0})),
                    item("Grup", json!({"pos": {"x": 200.0, "y": 100.0}, "scale": {"x": 2.0, "y": 2.0}, "visible": false})),
                    item("Mik", json!({})),
                ]}},
                {"id": "scene", "name": "Jeda", "settings": {"items": [item("Main", json!({"scale": {"x": -0.5, "y": 0.5}, "pos": {"x": 960.0, "y": 0.0}}))]}},
                {"id": "browser_source", "name": "Overlay", "settings": {"url": "https://contoh.test/a", "width": 800, "height": 600}, "volume": 0.5},
                {"id": "v4l2_input", "name": "Kamera", "settings": {"device_id": "/dev/tidak-ada", "resolution": (1280u32 << 16) | 720},
                 "filters": [{"id": "chroma_key_filter_v2", "enabled": true, "settings": {"similarity": 300}}, {"id": "mask_filter_v2", "name": "Masker"}]},
                {"id": "text_ft2_source_v2", "name": "Judul", "settings": {"text": "Halo", "color1": 0xFF0000FFu32, "font": {"face": "Arial", "size": 100, "flags": 1}}},
                {"id": "pulse_input_capture", "name": "Mik", "settings": {}},
            ],
            "groups": [{"id": "group", "name": "Grup", "settings": {"items": [
                item("Warna", json!({"pos": {"x": 10.0, "y": 20.0}})), item("Judul", json!({}))]}},
                {"id": "color_source_v3", "name": "Warna", "settings": {"color": 0xFF00FF00u32, "width": 100, "height": 40}}],
        })
    }

    fn near(p: Pose, want: [f32; 4]) {
        for (a, b) in [p.cx, p.cy, p.w, p.h].iter().zip(want) {
            assert!((a - b).abs() < 0.6, "{p:?} seharusnya {want:?}");
        }
    }

    #[test]
    fn scenes_keep_order_layout_and_look() {
        let mut p = Project::default();
        let before = p.scenes.len();
        let r = convert(&sample(), &mut p).unwrap();
        let (jeda, main) = (&p.scenes[before], &p.scenes[before + 1]);
        assert_eq!((r.scenes, jeda.name.as_str(), main.name.as_str(), p.active), (2, "Jeda", "Main", main.id));
        let names: Vec<_> = main.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Overlay", "Kamera", "Warna", "Judul"]);
        let wide = |i: usize| main.items[i].pose[Orientation::Landscape.index()].unwrap();
        // Potongan 80 piksel dari 800, lalu setengah ukuran dari sudut kiri atas.
        near(wide(0), [100.0 + 180.0, 50.0 + 150.0, 360.0, 300.0]);
        assert_eq!((main.items[0].look.crop[0], main.items[0].volume), (0.1, 0.5));
        // Muat dalam kotak 480x480 di sudut kanan bawah, isi di tengah kotak.
        near(wide(1), [1680.0, 840.0, 480.0, 270.0]);
        assert_eq!(main.items[1].look.chroma.unwrap().tolerance, 0.3);
        near(wide(2), [200.0 + 2.0 * 60.0, 100.0 + 2.0 * 40.0, 200.0, 80.0]);
        assert!(!main.items[2].visible && main.items[0].visible);
        assert!(matches!(&main.items[3].kind, Kind::Text { style, .. } if style.color == [255, 0, 0, 255] && style.bold));
        // Kanvas lanskap utuh di tengah kanvas potret.
        near(main.items[1].pose[Orientation::Portrait.index()].unwrap(), [945.0, 960.0 + 300.0 * 0.5625, 270.0, 151.9]);
        // Adegan di dalam adegan, setengah ukuran dan dicerminkan.
        near(jeda.items[1].pose[Orientation::Landscape.index()].unwrap(), [960.0 - 840.0, 420.0, 240.0, 135.0]);
        assert!(jeda.items[1].look.flip_h);
        for word in ["Masker", "suara", "pilih kameranya"] {
            assert!(r.notes.iter().any(|n| n.contains(word)), "{word}: {:?}", r.notes);
        }
    }

    #[test]
    fn a_scene_that_contains_itself_does_not_hang() {
        let v = json!({"sources": [{"id": "scene", "name": "A", "settings": {"items": [item("A", json!({}))]}}]});
        assert_eq!(convert(&v, &mut Project::default()).unwrap().items, 0);
        assert!(convert(&json!({"sources": []}), &mut Project::default()).is_err());
    }

    #[test]
    fn rotation_turns_around_the_anchor() {
        let at = Place::read(&item("x", json!({"pos": {"x": 500.0, "y": 500.0}, "rot": 90.0})), (200.0, 100.0));
        assert!((at.center.0 - 450.0).abs() < 0.01 && (at.center.1 - 600.0).abs() < 0.01, "{at:?}");
    }
}
