//! Efek wajah: menghaluskan kulit, mengubah bentuk, riasan, menyamarkan, dan masker yang mengikuti kepala.
use crate::backdrop::{between, blur, luma, mix};
use crate::face::{Face, at, distance, middle};
use crate::frame::Frame;
use crate::gifts::render_svg;
use parking_lot::Mutex;
use rayon::prelude::*;
use resvg::tiny_skia;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use zionly_domain::model::{FaceLook, Mask};

type Point = [f32; 2];

const OVAL: [usize; 36] = [
    10, 338, 297, 332, 284, 251, 389, 356, 454, 323, 361, 288, 397, 365, 379, 378, 400, 377, 152, 148, 176, 149, 150, 136, 172, 58, 132,
    93, 234, 127, 162, 21, 54, 103, 67, 109,
];
const LIPS: [usize; 20] = [61, 146, 91, 181, 84, 17, 314, 405, 321, 375, 291, 409, 270, 269, 267, 0, 37, 39, 40, 185];
const MOUTH: [usize; 20] = [78, 95, 88, 178, 87, 14, 317, 402, 318, 324, 308, 415, 310, 311, 312, 13, 82, 81, 80, 191];
const LEFT_EYE: [usize; 16] = [33, 7, 163, 144, 145, 153, 154, 155, 133, 173, 157, 158, 159, 160, 161, 246];
const RIGHT_EYE: [usize; 16] = [263, 249, 390, 373, 374, 380, 381, 382, 362, 398, 384, 385, 386, 387, 388, 466];
const LEFT_BROW: [usize; 10] = [70, 63, 105, 66, 107, 55, 65, 52, 53, 46];
const RIGHT_BROW: [usize; 10] = [300, 293, 334, 296, 336, 285, 295, 282, 283, 276];
/// Titik rahang yang ditarik ke dalam, kiri lalu kanan.
const JAW: [[usize; 3]; 2] = [[132, 172, 150], [361, 397, 379]];
const CHEEKS: [usize; 2] = [205, 425];

/// Bagian gambar di sekitar wajah.
struct Area {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Area {
    fn of(face: &Face, f: &Frame) -> Option<Self> {
        let pad = face.width() * 0.3;
        let edge = |i: usize, limit: usize| {
            let v = face.points.iter().map(|p| p[i]);
            let (low, high) = v.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
            let start = (low - pad).clamp(0.0, limit as f32) as usize;
            (start, ((high + pad).clamp(0.0, limit as f32) as usize).saturating_sub(start))
        };
        let ((x, w), (y, h)) = (edge(0, f.w), edge(1, f.h));
        (w >= 16 && h >= 16).then_some(Self { x, y, w, h })
    }
}

/// Peta kecil di atas area wajah: bagian kulit, bibir, warna rata-rata, dan seberapa kuat detailnya dipertahankan.
struct Maps {
    w: usize,
    h: usize,
    data: Vec<[f32; 6]>,
}

const SKIN: usize = 0;
const LIP: usize = 1;
const KEEP: usize = 5;

impl Maps {
    fn new(f: &Frame, a: &Area, face: &Face) -> Self {
        // Cukup sekitar 200 titik: yang dicari hanya warna rata-rata, bukan detailnya.
        let step = (a.w.max(a.h) as f32 / 200.0).max(1.0);
        let (w, h) = ((a.w as f32 / step) as usize, (a.h as f32 / step) as usize);
        let soft = |v: Vec<[f32; 1]>, share: f32| blur(&v, w, h, ((face.width() / step * share) as usize).max(1));
        let fill = |shapes: &[(&[usize], f32)]| fill(face, a, step, w, h, shapes);
        let holes: [(&[usize], f32); 6] =
            [(&OVAL, 1.0), (&LIPS, 0.0), (&LEFT_EYE, 0.0), (&RIGHT_EYE, 0.0), (&LEFT_BROW, 0.0), (&RIGHT_BROW, 0.0)];
        let skin = soft(fill(&holes), 0.03);
        let lips = soft(fill(&[(&LIPS, 1.0), (&MOUTH, 0.0)]), 0.008);
        let small: Vec<[f32; 5]> = (0..w * h)
            .map(|i| {
                let (x, y) = (a.x + ((i % w) as f32 * step) as usize, a.y + ((i / w) as f32 * step) as usize);
                let [r, g, b] = pixel(f, x.min(f.w - 1), y.min(f.h - 1));
                let l = luma([r, g, b]);
                [r, g, b, l, l * l]
            })
            .collect();
        let mean = blur(&small, w, h, ((face.width() / step * 0.035) as usize).max(2));
        let data = (0..w * h).map(|i| {
            let [r, g, b, l, ll] = mean[i];
            let varied = (ll - l * l).max(0.0);
            // Tepi yang jelas dipertahankan, bintik dan pori diratakan.
            [skin[i][0], lips[i][0], r, g, b, varied / (varied + 0.0016)]
        });
        Self { w, h, data: data.collect() }
    }
}

fn pixel(f: &Frame, x: usize, y: usize) -> [f32; 3] {
    let i = (y * f.w + x) * 4;
    [f.data[i], f.data[i + 1], f.data[i + 2]].map(|v| v as f32 / 255.0)
}

/// Menggambar beberapa bentuk berurutan ke peta kecil.
fn fill(face: &Face, a: &Area, step: f32, w: usize, h: usize, shapes: &[(&[usize], f32)]) -> Vec<[f32; 1]> {
    let empty = || vec![[0.0]; w * h];
    let Some(mut map) = tiny_skia::Pixmap::new(w as u32, h as u32) else { return empty() };
    for (shape, value) in shapes {
        let mut path = tiny_skia::PathBuilder::new();
        for (n, i) in shape.iter().enumerate() {
            let [x, y] = face.points[*i];
            let (x, y) = ((x - a.x as f32) / step, (y - a.y as f32) / step);
            if n == 0 { path.move_to(x, y) } else { path.line_to(x, y) }
        }
        path.close();
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(tiny_skia::Color::from_rgba(*value, *value, *value, 1.0).unwrap_or(tiny_skia::Color::BLACK));
        if let Some(p) = path.finish() {
            map.fill_path(&p, &paint, tiny_skia::FillRule::Winding, Default::default(), None);
        }
    }
    map.pixels().iter().map(|p| [p.red() as f32 / 255.0]).collect()
}

/// Tarikan setempat pada gambar: setiap titik keluaran mengambil warna dari tempat yang sedikit bergeser.
enum Pull {
    /// Mendorong isi di sekitar titik sejauh vektor.
    Push { at: Point, by: Point, radius: f32 },
    /// Membesarkan isi di sekitar titik.
    Grow { at: Point, amount: f32, radius: f32 },
}

impl Pull {
    fn source(&self, p: Point) -> Point {
        let (center, radius) = match self {
            Pull::Push { at, radius, .. } | Pull::Grow { at, radius, .. } => (*at, *radius),
        };
        let d = distance(p, center) / radius;
        if d >= 1.0 {
            return p;
        }
        let near = (1.0 - d * d).powi(2);
        match self {
            Pull::Push { by, .. } => [p[0] - by[0] * near, p[1] - by[1] * near],
            Pull::Grow { amount, .. } => {
                let k = 1.0 - amount * near;
                [center[0] + (p[0] - center[0]) * k, center[1] + (p[1] - center[1]) * k]
            }
        }
    }
}

fn pulls(face: &Face, look: &FaceLook) -> Vec<Pull> {
    let (w, p) = (face.width(), &face.points);
    let mut v = vec![];
    if look.slim > 0.0 {
        let nose = p[at::NOSE_TIP];
        for i in JAW.into_iter().flatten() {
            let (dx, dy) = (nose[0] - p[i][0], nose[1] - p[i][1]);
            let k = look.slim * 0.03 * w / dx.hypot(dy).max(1.0);
            v.push(Pull::Push { at: p[i], by: [dx * k, dy * k], radius: w * 0.24 });
        }
    }
    if look.eyes > 0.0 {
        for e in [at::LEFT_EYE, at::RIGHT_EYE] {
            v.push(Pull::Grow { at: face.eye(e), amount: look.eyes * 0.22, radius: w * 0.2 });
        }
    }
    v
}

/// Mengubah piksel wajah. Masker digambar terpisah lewat [`wear`], sesudah latarnya dihapus.
pub fn retouch(f: &Frame, face: &Face, look: &FaceLook) -> Option<Frame> {
    let paint = [look.smooth, look.glow, look.lips, look.blush].iter().any(|v| *v > 0.0);
    let bend = pulls(face, look);
    if !look.hide && !paint && bend.is_empty() {
        return None;
    }
    let area = Area::of(face, f)?;
    let mut data = f.data.clone();
    if look.hide {
        cover(&mut data, f, &area, face);
        return Some(Frame::new(f.w, f.h, data));
    }
    if paint {
        make_up(&mut data, f, &area, face, look);
    }
    if !bend.is_empty() {
        let from = Frame::new(f.w, f.h, data.clone());
        each_row(&mut data, f.w, &area, |y, row| {
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let here = [(area.x + x) as f32, (area.y + y) as f32];
                let there = bend.iter().fold(here, |p, b| b.source(p));
                if there != here {
                    let c = bilinear(&from, there[0], there[1]);
                    (0..3).for_each(|i| px[i] = (c[i] + 0.5) as u8);
                }
            }
        });
    }
    Some(Frame::new(f.w, f.h, data))
}

fn each_row(data: &mut [u8], width: usize, a: &Area, draw: impl Fn(usize, &mut [u8]) + Sync) {
    let rows = data[a.y * width * 4..(a.y + a.h) * width * 4].par_chunks_mut(width * 4);
    rows.enumerate().for_each(|(y, row)| draw(y, &mut row[a.x * 4..(a.x + a.w) * 4]));
}

fn make_up(data: &mut [u8], f: &Frame, a: &Area, face: &Face, look: &FaceLook) {
    let maps = Maps::new(f, a, face);
    let lip = look.lip_color.map(|v| v as f32 / 255.0);
    let cheeks = CHEEKS.map(|i| face.points[i]);
    let reach = face.width() * 0.24;
    each_row(data, f.w, a, |y, row| {
        let (y0, y1, ty) = between(y, a.h, maps.h);
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x0, x1, tx) = between(x, a.w, maps.w);
            let at = |x: usize, y: usize| maps.data[y * maps.w + x];
            let m = mix(mix(at(x0, y0), at(x1, y0), tx), mix(at(x0, y1), at(x1, y1), tx), ty);
            if m[SKIN] < 0.004 && m[LIP] < 0.004 {
                continue;
            }
            let mut c = [px[0], px[1], px[2]].map(|v| v as f32 / 255.0);
            let even = look.smooth * m[SKIN] * (1.0 - m[KEEP]);
            c = std::array::from_fn(|i| c[i] + (m[2 + i] - c[i]) * even);
            c = c.map(|v| v + (1.0 - v) * v * 0.45 * look.glow * m[SKIN]);
            if look.blush > 0.0 {
                let here = [(a.x + x) as f32, (a.y + y) as f32];
                let near: f32 = cheeks.iter().map(|p| (1.0 - (distance(here, *p) / reach).powi(2)).max(0.0).powi(2)).sum();
                c = mix(c, [c[0], c[1] * 0.68, c[2] * 0.74], near.min(1.0) * look.blush * m[SKIN]);
            }
            if look.lips > 0.0 {
                // Terang-gelap bibir dipertahankan, hanya warnanya yang diganti.
                let light = (luma(c) / luma(lip).max(0.05)).min(1.5);
                let tint = lip.map(|v| (v * (0.5 + 0.5 * light)).min(1.0));
                c = mix(c, tint, look.lips * 0.8 * m[LIP]);
            }
            (0..3).for_each(|i| px[i] = (c[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        }
    });
}

/// Kotak-kotak besar yang tidak bisa dikembalikan menjadi wajah semula.
fn cover(data: &mut [u8], f: &Frame, a: &Area, face: &Face) {
    let cell = ((face.width() / 6.0) as usize).max(4);
    let center = middle(face.points[at::FOREHEAD], face.points[at::CHIN]);
    let reach = distance(face.points[at::FOREHEAD], face.points[at::CHIN]).max(face.width()) * 0.72;
    let across = a.w.div_ceil(cell);
    let tiles: Vec<[u8; 3]> = (0..across * a.h.div_ceil(cell))
        .into_par_iter()
        .map(|i| {
            let (cx, cy) = (a.x + i % across * cell, a.y + i / across * cell);
            let (mut sum, mut n) = ([0u32; 3], 0);
            for y in (cy..(cy + cell).min(f.h)).step_by(2) {
                for x in (cx..(cx + cell).min(f.w)).step_by(2) {
                    let p = (y * f.w + x) * 4;
                    (0..3).for_each(|c| sum[c] += f.data[p + c] as u32);
                    n += 1;
                }
            }
            sum.map(|v| (v / n.max(1)) as u8)
        })
        .collect();
    each_row(data, f.w, a, |y, row| {
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (tx, ty) = (x / cell, y / cell);
            // Seluruh kotak ikut tertutup atau tidak, supaya tepinya tidak memotong bagian wajah.
            let mid = [(a.x + tx * cell + cell / 2) as f32, (a.y + ty * cell + cell / 2) as f32];
            if distance(mid, center) < reach {
                px[..3].copy_from_slice(&tiles[ty * across + tx]);
            }
        }
    });
}

fn bilinear(f: &Frame, x: f32, y: f32) -> [f32; 4] {
    let (x, y) = (x.clamp(0.0, (f.w - 1) as f32), y.clamp(0.0, (f.h - 1) as f32));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(f.w - 1), (y0 + 1).min(f.h - 1));
    let at = |x: usize, y: usize| -> [f32; 4] {
        let i = (y * f.w + x) * 4;
        std::array::from_fn(|c| f.data[i + c] as f32)
    };
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    mix(mix(at(x0, y0), at(x1, y0), tx), mix(at(x0, y1), at(x1, y1), tx), ty)
}

macro_rules! art {
    ($n:literal) => {
        include_bytes!(concat!("../../../assets/masks/", $n, ".svg"))
    };
}

/// Satu lapis masker. Kanvasnya 400 x 400, dengan lebar wajah 160 dan titik tengah kedua mata di pusatnya.
struct Part {
    svg: &'static [u8],
    /// Pergeseran saat menoleh, dalam lebar wajah. Bagian depan wajah bergeser lebih jauh, jadi terasa berisi.
    shift: f32,
    /// Tinggi relatif terhadap garis mulut, untuk mulut yang membuka.
    open: f32,
}

const CANVAS: f32 = 400.0;
const FACE: f32 = 160.0;
/// Garis bibir atas pada kanvas masker.
const MOUTH_LINE: f32 = 268.0;

fn parts(mask: Mask, face: &Face) -> Vec<Part> {
    let still = |svg: &'static [u8]| vec![Part { svg, shift: 0.0, open: 1.0 }];
    let head = |[base, eyes, blink, smile, open]: [&'static [u8]; 5]| {
        let awake = face.openness(at::LEFT_EYE).max(face.openness(at::RIGHT_EYE)) > 0.25;
        let mouth = face.mouth();
        let front = |svg, open| Part { svg, shift: 0.16, open };
        vec![
            Part { svg: base, shift: 0.0, open: 1.0 },
            front(if awake { eyes } else { blink }, 1.0),
            if mouth > 0.12 { front(open, 0.35 + mouth) } else { front(smile, 1.0) },
        ]
    };
    match mask {
        Mask::None => vec![],
        Mask::Shades => still(art!("kacamata")),
        Mask::HeartShades => still(art!("kacamata-hati")),
        Mask::Cat => still(art!("kucing")),
        Mask::Bunny => still(art!("kelinci")),
        Mask::Crown => still(art!("mahkota")),
        Mask::PartyHat => still(art!("topi-pesta")),
        Mask::Mustache => still(art!("kumis")),
        Mask::Flowers => still(art!("mahkota-bunga")),
        Mask::CatHead => head([
            art!("kepala-kucing-kepala"),
            art!("kepala-kucing-mata"),
            art!("kepala-kucing-kedip"),
            art!("kepala-kucing-mulut"),
            art!("kepala-kucing-buka"),
        ]),
        Mask::BearHead => head([
            art!("kepala-beruang-kepala"),
            art!("kepala-beruang-mata"),
            art!("kepala-beruang-kedip"),
            art!("kepala-beruang-mulut"),
            art!("kepala-beruang-buka"),
        ]),
        Mask::RobotHead => head([
            art!("kepala-robot-kepala"),
            art!("kepala-robot-mata"),
            art!("kepala-robot-kedip"),
            art!("kepala-robot-mulut"),
            art!("kepala-robot-buka"),
        ]),
    }
}

/// Gambar masker yang sudah jadi, per berkas dan ukuran. Ukurannya kelipatan dua, jadi jumlahnya sedikit.
fn picture(svg: &'static [u8], size: f32) -> Option<Arc<Frame>> {
    type Key = (usize, u32);
    static DONE: LazyLock<Mutex<HashMap<Key, Option<Arc<Frame>>>>> = LazyLock::new(Default::default);
    let size = (size.max(1.0) as u32).next_power_of_two().clamp(64, 2048);
    DONE.lock().entry((svg.as_ptr() as usize, size)).or_insert_with(|| render_svg(svg, size).map(Arc::new)).clone()
}

/// Memasang masker di gambar premultiplied yang sudah dikecilkan sebesar `scale` dari gambar asal.
pub fn wear(f: &mut Frame, face: &Face, mask: Mask, scale: f32) {
    // Avatar sedikit lebih besar supaya rambut ikut tertutup.
    let unit = face.width() * scale / FACE * if mask.is_avatar() { 1.12 } else { 1.0 };
    let eyes = middle(face.eye(at::LEFT_EYE), face.eye(at::RIGHT_EYE)).map(|v| v * scale);
    let (sin, cos) = face.roll().sin_cos();
    for part in parts(mask, face) {
        let Some(art) = picture(part.svg, unit * CANVAS) else { continue };
        let side = part.shift * face.yaw() * FACE;
        let texel = art.w as f32 / CANVAS;
        // Lingkaran yang pasti memuat kanvas masker pada kemiringan berapa pun.
        let reach = unit * CANVAS * 0.75;
        let edge = |c: f32, limit: usize| {
            let start = (c - reach).clamp(0.0, limit as f32) as usize;
            (start, ((c + reach).clamp(0.0, limit as f32) as usize).saturating_sub(start))
        };
        let ((x0, w), (y0, h)) = (edge(eyes[0], f.w), edge(eyes[1], f.h));
        let width = f.w;
        each_row(&mut f.data, width, &Area { x: x0, y: y0, w, h }, |y, row| {
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (dx, dy) = ((x0 + x) as f32 + 0.5 - eyes[0], (y0 + y) as f32 + 0.5 - eyes[1]);
                let u = (dx * cos + dy * sin) / unit + CANVAS / 2.0 - side;
                let v = (dy * cos - dx * sin) / unit + CANVAS / 2.0;
                let v = MOUTH_LINE + (v - MOUTH_LINE) / part.open;
                if !(0.0..CANVAS).contains(&u) || !(0.0..CANVAS).contains(&v) {
                    continue;
                }
                let c = bilinear(&art, u * texel - 0.5, v * texel - 0.5);
                if c[3] > 0.0 {
                    let rest = 1.0 - c[3] / 255.0;
                    (0..4).for_each(|i| px[i] = (c[i] + px[i] as f32 * rest + 0.5).min(255.0) as u8);
                }
            }
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::face::Tracked;

    const NONE: FaceLook = FaceLook {
        smooth: 0.0,
        glow: 0.0,
        slim: 0.0,
        eyes: 0.0,
        lips: 0.0,
        lip_color: [196, 48, 72],
        blush: 0.0,
        mask: Mask::None,
        hide: false,
    };

    fn photo() -> (Frame, Arc<Face>) {
        let f = Frame::load(std::path::Path::new("tests/data/orang.jpg")).unwrap();
        let face = Tracked::follow(None, &f).unwrap().face.unwrap();
        (f, face)
    }

    /// Rata-rata perubahan warna di sekitar satu titik.
    fn change(a: &Frame, b: &Frame, p: Point) -> f32 {
        let around = (-2..=2).flat_map(|y| (-2..=2).map(move |x| (x, y)));
        let one = |(x, y): (i32, i32)| {
            let (a, b) = [a, b].map(|f| pixel(f, (p[0] as i32 + x) as usize, (p[1] as i32 + y) as usize)).into();
            (0..3).map(|c| (a[c] - b[c]).abs()).sum::<f32>()
        };
        around.map(one).sum::<f32>() / 25.0
    }

    #[test]
    fn each_effect_touches_its_own_part() {
        let (f, face) = photo();
        assert!(retouch(&f, &face, &NONE).is_none(), "tanpa efek gambarnya tidak perlu disalin");
        let corner = [5.0, 5.0];
        let lips = face.points[17];
        let cheek = face.points[CHEEKS[0]];
        let painted = retouch(&f, &face, &FaceLook { lips: 1.0, ..NONE }).unwrap();
        assert!(change(&f, &painted, middle(lips, face.points[at::LIP_BOTTOM])) > 0.05);
        assert!(change(&f, &painted, cheek) < 0.01 && change(&f, &painted, corner) == 0.0);
        let blushed = retouch(&f, &face, &FaceLook { blush: 1.0, ..NONE }).unwrap();
        assert!(change(&f, &blushed, cheek) > 0.05 && change(&f, &blushed, corner) == 0.0);
        let hidden = retouch(&f, &face, &FaceLook { hide: true, ..NONE }).unwrap();
        let eye = face.points[at::LEFT_EYE[2]];
        assert!(change(&f, &hidden, eye) > 0.05 && change(&f, &hidden, corner) == 0.0);
        assert_eq!(Tracked::follow(None, &hidden).unwrap().face.map(|_| ()), None, "wajah yang disamarkan masih dikenali");
    }

    #[test]
    fn smoothing_flattens_skin_but_keeps_eyes() {
        let (f, face) = photo();
        let out = retouch(&f, &face, &FaceLook { smooth: 1.0, ..NONE }).unwrap();
        let rough = |f: &Frame, p: Point| {
            let l: Vec<f32> = (0..64).map(|i| luma(pixel(f, p[0] as usize + i % 8, p[1] as usize + i / 8))).collect();
            let mean = l.iter().sum::<f32>() / 64.0;
            l.iter().map(|v| (v - mean).powi(2)).sum::<f32>()
        };
        let cheek = face.points[CHEEKS[1]];
        assert!(rough(&out, cheek) < rough(&f, cheek), "pipi tidak menjadi lebih rata");
        let eye = face.eye(at::LEFT_EYE);
        assert!(change(&f, &out, eye) < 0.02, "mata ikut dihaluskan");
    }

    #[test]
    fn every_mask_covers_its_place() {
        let (f, face) = photo();
        for mask in Mask::ALL {
            let mut out = Frame::new(f.w, f.h, f.data.clone());
            wear(&mut out, &face, mask, 1.0);
            let touched = out.data != f.data;
            assert_eq!(touched, mask != Mask::None, "{}", mask.label());
            if mask.is_avatar() {
                assert!(change(&f, &out, face.points[at::NOSE_TIP]) > 0.05, "{}", mask.label());
            }
        }
    }
}
