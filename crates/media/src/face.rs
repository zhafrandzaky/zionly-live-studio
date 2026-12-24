//! Menemukan satu wajah dan mengikuti 468 titiknya dari gambar ke gambar.
use crate::backdrop::POOL;
use crate::frame::Frame;
use anyhow::{Context, Result};
use rten::{Model, ModelOptions, RunOptions};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

type Point = [f32; 2];

fn load(data: &'static [u8]) -> Result<Model> {
    ModelOptions::with_all_ops().prepack_weights(true).load_static_slice(data).context("model wajah")
}
static FINDER: LazyLock<Result<Model>> = LazyLock::new(|| load(include_bytes!("../../../assets/model/wajah-cari.onnx")));
static POINTS: LazyLock<Result<Model>> = LazyLock::new(|| load(include_bytes!("../../../assets/model/wajah-titik.onnx")));
const FINDER_SIZE: usize = 128;
const POINTS_SIZE: usize = 192;
pub const COUNT: usize = 468;

/// Nomor titik yang dipakai di luar modul ini. Kiri dan kanan menurut gambar, bukan menurut orangnya.
pub mod at {
    pub const FOREHEAD: usize = 10;
    pub const CHIN: usize = 152;
    pub const LEFT_SIDE: usize = 234;
    pub const RIGHT_SIDE: usize = 454;
    pub const NOSE_TIP: usize = 1;
    pub const LIP_TOP: usize = 13;
    pub const LIP_BOTTOM: usize = 14;
    /// Sudut luar, sudut dalam, kelopak atas, kelopak bawah.
    pub const LEFT_EYE: [usize; 4] = [33, 133, 159, 145];
    pub const RIGHT_EYE: [usize; 4] = [263, 362, 386, 374];
}

/// Titik-titik wajah dalam piksel gambar asal.
pub struct Face {
    pub points: Vec<Point>,
}

pub fn middle(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}
pub fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Face {
    pub fn eye(&self, e: [usize; 4]) -> Point {
        middle(self.points[e[0]], self.points[e[1]])
    }
    /// Kemiringan kepala dalam radian.
    pub fn roll(&self) -> f32 {
        let (a, b) = (self.eye(at::LEFT_EYE), self.eye(at::RIGHT_EYE));
        (b[1] - a[1]).atan2(b[0] - a[0])
    }
    /// Lebar wajah menghadap depan. Saat menoleh lebar yang tampak menyusut, jadi tingginya ikut dipakai.
    pub fn width(&self) -> f32 {
        let p = &self.points;
        distance(p[at::LEFT_SIDE], p[at::RIGHT_SIDE]).max(distance(p[at::FOREHEAD], p[at::CHIN]) * 0.8)
    }
    /// 0 = mata tertutup, 1 = terbuka biasa.
    pub fn openness(&self, e: [usize; 4]) -> f32 {
        let p = &self.points;
        let ratio = distance(p[e[2]], p[e[3]]) / distance(p[e[0]], p[e[1]]).max(1.0);
        ((ratio - 0.12) / 0.14).clamp(0.0, 1.0)
    }
    /// 0 = mulut tertutup, 1 = terbuka lebar.
    pub fn mouth(&self) -> f32 {
        let p = &self.points;
        (distance(p[at::LIP_TOP], p[at::LIP_BOTTOM]) / self.width() / 0.22).clamp(0.0, 1.0)
    }
    /// Arah menoleh: -1 = ke kiri gambar, 1 = ke kanan gambar.
    pub fn yaw(&self) -> f32 {
        let p = &self.points;
        let (l, r) = (distance(p[at::NOSE_TIP], p[at::LEFT_SIDE]), distance(p[at::NOSE_TIP], p[at::RIGHT_SIDE]));
        ((l - r) / (l + r).max(1.0) * 1.6).clamp(-1.0, 1.0)
    }
}

/// Kotak miring di gambar asal yang dilihat model.
#[derive(Clone, Copy)]
struct Window {
    center: Point,
    side: f32,
    roll: f32,
}

impl Window {
    /// Titik (0..1, 0..1) di dalam kotak menjadi piksel gambar asal.
    fn place(&self, u: f32, v: f32) -> Point {
        let (sin, cos) = self.roll.sin_cos();
        let (x, y) = ((u - 0.5) * self.side, (v - 0.5) * self.side);
        [self.center[0] + x * cos - y * sin, self.center[1] + x * sin + y * cos]
    }

    /// Isi kotak sebagai tiga bidang warna `n` x `n`. Bagian di luar gambar menjadi hitam.
    fn sample(&self, f: &Frame, n: usize, scale: f32, add: f32) -> NdTensor<f32, 4> {
        // Beberapa contoh per titik, supaya wajah besar tidak bergerigi saat dikecilkan.
        let taps = ((self.side / n as f32).round() as usize).clamp(1, 4);
        let mut planes = vec![add; 3 * n * n];
        let step = 1.0 / (n * taps) as f32;
        for y in 0..n {
            for x in 0..n {
                let mut sum = [0.0; 3];
                for t in 0..taps * taps {
                    let u = ((x * taps + t % taps) as f32 + 0.5) * step;
                    let v = ((y * taps + t / taps) as f32 + 0.5) * step;
                    let [px, py] = self.place(u, v);
                    if px >= 0.0 && py >= 0.0 && (px as usize) < f.w && (py as usize) < f.h {
                        let i = (py as usize * f.w + px as usize) * 4;
                        (0..3).for_each(|c| sum[c] += f.data[i + c] as f32);
                    }
                }
                for (c, s) in sum.iter().enumerate() {
                    planes[c * n * n + y * n + x] += s * scale / (255 * taps * taps) as f32;
                }
            }
        }
        NdTensor::from_data([1, 3, n, n], planes)
    }
}

fn run(model: &'static LazyLock<Result<Model>>, input: &NdTensor<f32, 4>) -> Result<[Vec<f32>; 2]> {
    let model = model.as_ref().map_err(|e| anyhow::anyhow!("{e:#}"))?;
    let ids = model.output_ids();
    let first = *model.input_ids().first().context("masukan model")?;
    let options = RunOptions::default().with_thread_pool(Some(POOL.clone()));
    let out = model.run(vec![(first, input.view().into())], ids, Some(options))?;
    let mut flat = out.into_iter().map(|v| -> Result<Vec<f32>> {
        let t: rten_tensor::Tensor<f32> = v.try_into()?;
        Ok(t.to_vec())
    });
    Ok([flat.next().context("keluaran model")??, flat.next().context("keluaran model")??])
}

fn chance(logit: f32) -> f32 {
    1.0 / (1.0 + (-logit).exp())
}

/// Mencari wajah paling jelas di seluruh gambar.
fn find(f: &Frame) -> Result<Option<Window>> {
    let whole = Window { center: [f.w as f32 / 2.0, f.h as f32 / 2.0], side: f.w.max(f.h) as f32, roll: 0.0 };
    let [boxes, scores] = run(&FINDER, &whole.sample(f, FINDER_SIZE, 2.0, -1.0))?;
    let Some((best, score)) = scores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)) else { return Ok(None) };
    if chance(*score) < 0.6 {
        return Ok(None);
    }
    // Dua kotak acuan per sel di kisi 16x16, lalu enam per sel di kisi 8x8.
    let (cell, grid) = if best < 512 { (best / 2, 16) } else { ((best - 512) / 6, 8) };
    let anchor = [(cell % grid) as f32 + 0.5, (cell / grid) as f32 + 0.5].map(|v| v / grid as f32);
    let raw = boxes.get(best * 16..best * 16 + 16).context("kotak wajah")?;
    let size = FINDER_SIZE as f32;
    let point = |i: usize| whole.place(raw[i] / size + anchor[0], raw[i + 1] / size + anchor[1]);
    let (left, right) = (point(4), point(6));
    let side = raw[2].max(raw[3]) / size * whole.side * 1.5;
    Ok(Some(Window { center: point(0), side, roll: (right[1] - left[1]).atan2(right[0] - left[0]) }))
}

/// Titik wajah di dalam kotak, atau `None` bila di sana bukan wajah.
fn landmarks(f: &Frame, w: &Window) -> Result<Option<Vec<Point>>> {
    let [raw, there] = run(&POINTS, &w.sample(f, POINTS_SIZE, 1.0, 0.0))?;
    if chance(*there.first().context("tanda wajah")?) < 0.5 {
        return Ok(None);
    }
    anyhow::ensure!(raw.len() == COUNT * 3, "jumlah titik wajah tidak sesuai");
    let n = POINTS_SIZE as f32;
    Ok(Some(raw.as_chunks::<3>().0.iter().map(|[x, y, _]| w.place(x / n, y / n)).collect()))
}

/// Riwayat satu sumber. Setelah wajah ditemukan, kotak berikutnya diambil dari titik-titik terakhir.
pub struct Tracked {
    source: u64,
    at: Instant,
    pub face: Option<Arc<Face>>,
    /// Wajah terakhir yang terlihat dan kapan.
    seen: Option<(Arc<Face>, Instant)>,
}

impl Tracked {
    /// Tempat wajah untuk disamarkan. Tetap ditutup sebentar bila wajahnya luput dikenali, supaya tidak berkedip terbuka.
    pub fn cover(&self) -> Option<Arc<Face>> {
        self.seen.as_ref().filter(|(_, t)| t.elapsed() < Duration::from_secs(2)).map(|(f, _)| f.clone())
    }

    pub fn follow(last: Option<Tracked>, f: &Frame) -> Result<Tracked> {
        if last.as_ref().is_some_and(|t| t.source == f.id) {
            return last.context("riwayat kosong");
        }
        let seen = last.as_ref().and_then(|t| t.seen.clone());
        let last = last.filter(|t| t.at.elapsed() < Duration::from_millis(500)).and_then(|t| t.face);
        let mut found = match &last {
            Some(face) => landmarks(f, &around(face))?,
            None => None,
        };
        let kept = found.is_some();
        if found.is_none()
            && let Some(w) = find(f)?
        {
            found = landmarks(f, &w)?;
        }
        let face = found.map(|mut points| {
            if let Some(last) = last.filter(|_| kept) {
                steady(&mut points, &last);
            }
            Arc::new(Face { points })
        });
        let now = Instant::now();
        let seen = face.clone().map(|f| (f, now)).or(seen);
        Ok(Tracked { source: f.id, at: now, face, seen })
    }
}

/// Kotak untuk gambar berikutnya, sedikit lebih besar dari wajahnya.
fn around(face: &Face) -> Window {
    let roll = face.roll();
    let (sin, cos) = roll.sin_cos();
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    for [x, y] in &face.points {
        for (i, v) in [x * cos + y * sin, y * cos - x * sin].into_iter().enumerate() {
            low[i] = low[i].min(v);
            high[i] = high[i].max(v);
        }
    }
    let [u, v] = middle(low, high);
    let side = (high[0] - low[0]).max(high[1] - low[1]) * 1.5;
    Window { center: [u * cos - v * sin, u * sin + v * cos], side, roll }
}

/// Meredam getaran kecil. Gerakan besar langsung diikuti supaya efek tidak tertinggal.
fn steady(points: &mut [Point], last: &Face) {
    let unit = last.width().max(1.0);
    for (new, old) in points.iter_mut().zip(&last.points) {
        let keep = 0.7 * (1.0 - (distance(*new, *old) / unit * 40.0).min(1.0));
        *new = [new[0] + (old[0] - new[0]) * keep, new[1] + (old[1] - new[1]) * keep];
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn photo() -> Frame {
        Frame::load(std::path::Path::new("tests/data/orang.jpg")).unwrap()
    }

    #[test]
    fn points_land_on_the_face_and_stay() {
        let f = photo();
        let t = Tracked::follow(None, &f).unwrap();
        let face = t.face.clone().unwrap();
        let share = |i: usize| [face.points[i][0] / f.w as f32, face.points[i][1] / f.h as f32];
        for (i, want) in [(at::NOSE_TIP, [0.45, 0.24]), (at::CHIN, [0.46, 0.34])] {
            assert!(distance(share(i), want) < 0.05, "titik {i} di {:?}, seharusnya dekat {want:?}", share(i));
        }
        // Gambar yang sama lagi, kali ini lewat jalur mengikuti.
        let again = Tracked::follow(Some(t), &photo()).unwrap().face.unwrap();
        assert!(distance(again.points[at::NOSE_TIP], face.points[at::NOSE_TIP]) < face.width() * 0.03);
    }

    #[test]
    fn empty_wall_has_no_face() {
        assert!(Tracked::follow(None, &Frame::solid(640, 360, [120, 110, 100, 255])).unwrap().face.is_none());
    }
}
