//! Memisahkan orang dari latarnya tanpa green screen, untuk menghapus atau memburamkan latar.
use crate::frame::Frame;
use anyhow::{Context, Result};
use rayon::prelude::*;
use rten::{Model, ModelOptions, RunOptions, ThreadPool};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Model yang terpasang untuk satu bentuk gambar.
struct Net {
    model: Model,
    w: usize,
    h: usize,
}

impl Net {
    fn load(data: &'static [u8], w: usize, h: usize) -> Result<Self> {
        let model = ModelOptions::with_all_ops().prepack_weights(true).load_static_slice(data).context("model pemisah latar")?;
        Ok(Self { model, w, h })
    }
}

static WIDE: LazyLock<Result<Net>> = LazyLock::new(|| Net::load(include_bytes!("../../../assets/model/latar-lebar.onnx"), 256, 144));
static TALL: LazyLock<Result<Net>> = LazyLock::new(|| Net::load(include_bytes!("../../../assets/model/latar-tinggi.onnx"), 256, 256));
/// Dua thread cukup untuk model sekecil ini. Kolam bawaan memakai semua inti prosesor.
pub(crate) static POOL: LazyLock<Arc<ThreadPool>> = LazyLock::new(|| Arc::new(ThreadPool::with_num_threads(2)));

/// Peta orang beresolusi kecil. Setiap titik menyimpan garis lurus dari terang piksel ke kejelasan,
/// sehingga tepinya mengikuti tepi gambar asli saat dibesarkan (guided filter).
pub struct Matte {
    w: usize,
    h: usize,
    line: Vec<[f32; 2]>,
}

/// Riwayat satu sumber, supaya tepi tidak bergetar antar gambar.
pub struct Cutout {
    source: u64,
    mask: Vec<f32>,
    at: Instant,
    pub matte: Arc<Matte>,
}

impl Cutout {
    /// Memperbarui peta bila gambarnya baru.
    pub fn follow(last: Option<Cutout>, f: &Frame) -> Result<Cutout> {
        if let Some(c) = last.as_ref()
            && c.source == f.id
        {
            return last.context("riwayat kosong");
        }
        let net = if f.w > f.h { &*WIDE } else { &*TALL };
        let net = net.as_ref().map_err(|e| anyhow::anyhow!("{e:#}"))?;
        let rgb = shrink(f, net.w, net.h);
        let mut mask = person(net, &rgb)?;
        // Riwayat yang sudah lama berasal dari gambar lain, misalnya saat sumbernya baru dinyalakan lagi.
        if let Some(c) = last.filter(|c| c.mask.len() == mask.len() && c.at.elapsed() < Duration::from_millis(500)) {
            for (new, old) in mask.iter_mut().zip(&c.mask) {
                // Perubahan kecil diredam, perubahan besar langsung diikuti supaya gerakan tidak berbayang.
                let keep = 0.6 * (1.0 - ((*new - old).abs() * 2.5).min(1.0));
                *new += (old - *new) * keep;
            }
        }
        let matte = Arc::new(Matte { w: net.w, h: net.h, line: guide(&rgb, &mask, net.w, net.h) });
        Ok(Cutout { source: f.id, mask, at: Instant::now(), matte })
    }
}

/// Kejelasan orang (0..1) per titik.
fn person(net: &Net, rgb: &[[f32; 3]]) -> Result<Vec<f32>> {
    let mut planes = vec![0.0; rgb.len() * 3];
    for (i, px) in rgb.iter().enumerate() {
        for c in 0..3 {
            planes[c * rgb.len() + i] = px[c];
        }
    }
    let input = NdTensor::from_data([1, 3, net.h, net.w], planes);
    let options = RunOptions::default().with_thread_pool(Some(POOL.clone()));
    let out = net.model.run_one(input.view().into(), Some(options))?;
    let out: NdTensorView<f32, 4> = out.as_view().try_into()?;
    Ok(out.iter().map(|v| v.clamp(0.0, 1.0)).collect())
}

/// Mengecilkan gambar dengan rata-rata beberapa titik per kotak.
fn shrink(f: &Frame, w: usize, h: usize) -> Vec<[f32; 3]> {
    const TAPS: usize = 3;
    let mut out = vec![[0.0; 3]; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, px) in row.iter_mut().enumerate() {
            for t in 0..TAPS * TAPS {
                let sx = ((x * TAPS + t % TAPS) * 2 + 1) * f.w / (w * TAPS * 2);
                let sy = ((y * TAPS + t / TAPS) * 2 + 1) * f.h / (h * TAPS * 2);
                let i = (sy * f.w + sx) * 4;
                for (sum, v) in px.iter_mut().zip(&f.data[i..i + 3]) {
                    *sum += *v as f32;
                }
            }
            *px = px.map(|v| v / (255.0 * (TAPS * TAPS) as f32));
        }
    });
    out
}

pub(crate) fn luma([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Guided filter: di setiap jendela kecil, kejelasan didekati dengan `a * terang + b`.
fn guide(rgb: &[[f32; 3]], mask: &[f32], w: usize, h: usize) -> Vec<[f32; 2]> {
    const RADIUS: usize = 3;
    const SMOOTH: f32 = 0.002;
    let stats: Vec<[f32; 4]> = rgb
        .iter()
        .zip(mask)
        .map(|(px, m)| {
            let l = luma(*px);
            [l, *m, l * l, l * m]
        })
        .collect();
    let line: Vec<[f32; 2]> = blur(&stats, w, h, RADIUS)
        .iter()
        .map(|[l, m, ll, lm]| {
            let a = (lm - l * m) / (ll - l * l + SMOOTH);
            [a, m - a * l]
        })
        .collect();
    blur(&line, w, h, RADIUS)
}

/// Rata-rata kotak, dikerjakan per baris lalu per kolom.
pub(crate) fn blur<const N: usize>(src: &[[f32; N]], w: usize, h: usize, r: usize) -> Vec<[f32; N]> {
    let pass = |src: &[[f32; N]], len: usize, count: usize, step: usize, jump: usize| {
        let mut out = vec![[0.0; N]; src.len()];
        for line in 0..count {
            let at = |i: usize| line * jump + i * step;
            let mut sum = [0.0f32; N];
            let mut n = 0.0;
            for i in 0..len + r {
                if i < len {
                    let v = src[at(i)];
                    (0..N).for_each(|c| sum[c] += v[c]);
                    n += 1.0;
                }
                if i > 2 * r {
                    let v = src[at(i - 2 * r - 1)];
                    (0..N).for_each(|c| sum[c] -= v[c]);
                    n -= 1.0;
                }
                if i >= r {
                    out[at(i - r)] = sum.map(|v| v / n);
                }
            }
        }
        out
    };
    pass(&pass(src, w, h, 1, w), h, w, w, 1)
}

/// Dua titik tetangga dan bobot titik kedua untuk membesarkan `small` titik menjadi `big`.
pub(crate) fn between(i: usize, big: usize, small: usize) -> (usize, usize, f32) {
    let p = ((i as f32 + 0.5) * small as f32 / big as f32 - 0.5).clamp(0.0, (small - 1) as f32);
    let a = p as usize;
    (a, (a + 1).min(small - 1), p - a as f32)
}

pub(crate) fn mix<const N: usize>(a: [f32; N], b: [f32; N], t: f32) -> [f32; N] {
    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t)
}

impl Matte {
    /// Kejelasan setiap piksel pada satu baris gambar asli. `tighten` positif mempersempit tepi.
    pub fn row(&self, y: usize, h: usize, pixels: &[u8], tighten: f32, out: &mut Vec<f32>) {
        let (y0, y1, ty) = between(y, h, self.h);
        let line: Vec<[f32; 2]> = (0..self.w).map(|x| mix(self.line[y0 * self.w + x], self.line[y1 * self.w + x], ty)).collect();
        let w = pixels.len() / 4;
        let low = 0.3 + 0.25 * tighten;
        out.clear();
        out.extend(pixels.as_chunks::<4>().0.iter().enumerate().map(|(x, px)| {
            let (x0, x1, tx) = between(x, w, self.w);
            let [a, b] = mix(line[x0], line[x1], tx);
            let v = a * luma([px[0], px[1], px[2]].map(|v| v as f32 / 255.0)) + b;
            let t = ((v - low) / 0.4).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }));
    }
}

/// Salinan kecil yang buram untuk mengisi latar.
pub struct Haze {
    w: usize,
    h: usize,
    data: Vec<[f32; 3]>,
}

impl Haze {
    /// Orangnya dikeluarkan dari rata-rata supaya warnanya tidak bocor menjadi bayangan di sekeliling tubuh.
    pub fn new(f: &Frame, matte: &Matte, strength: f32) -> Self {
        let (w, h) = (matte.w, matte.h);
        let rgb = shrink(f, w, h);
        let r = 1 + (strength.clamp(0.0, 1.0) * 14.0) as usize;
        let mut data: Vec<[f32; 4]> = rgb
            .iter()
            .zip(&matte.line)
            .map(|(px, [a, b])| {
                let k = (1.0 - (a * luma(*px) + b)).clamp(0.02, 1.0);
                [px[0] * k, px[1] * k, px[2] * k, k]
            })
            .collect();
        for _ in 0..2 {
            data = blur(&data, w, h, r);
        }
        Self { w, h, data: data.iter().map(|[r, g, b, k]| [r, g, b].map(|v| v / k)).collect() }
    }

    pub fn row(&self, y: usize, w: usize, h: usize, out: &mut Vec<[f32; 3]>) {
        let (y0, y1, ty) = between(y, h, self.h);
        out.clear();
        out.extend((0..w).map(|x| {
            let (x0, x1, tx) = between(x, w, self.w);
            let at = |x: usize, y: usize| self.data[y * self.w + x];
            mix(mix(at(x0, y0), at(x1, y0), tx), mix(at(x0, y1), at(x1, y1), tx), ty)
        }));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn blur_keeps_a_flat_field_and_the_average() {
        let flat = vec![[0.5f32]; 12 * 7];
        assert!(blur(&flat, 12, 7, 3).iter().all(|v| (v[0] - 0.5).abs() < 1e-5));
        let mut dot = vec![[0.0f32]; 11 * 11];
        dot[60] = [1.0];
        let b = blur(&dot, 11, 11, 2);
        assert!((b[60][0] - 1.0 / 25.0).abs() < 1e-5 && b[0][0].abs() < 1e-5);
    }

    #[test]
    fn person_stays_and_wall_goes() {
        let f = Frame::load(std::path::Path::new("tests/data/orang.jpg")).unwrap();
        let c = Cutout::follow(None, &f).unwrap();
        let alpha = |x: usize, y: usize| {
            let mut row = vec![];
            c.matte.row(y * f.h / 100, f.h, &f.data[y * f.h / 100 * f.w * 4..][..f.w * 4], 0.0, &mut row);
            row[x * f.w / 100]
        };
        assert!(alpha(45, 22) > 0.95 && alpha(45, 80) > 0.95, "wajah {} badan {}", alpha(45, 22), alpha(45, 80));
        assert!(alpha(92, 10) < 0.05 && alpha(75, 30) < 0.05, "dinding {} {}", alpha(92, 10), alpha(75, 30));
    }

    #[test]
    fn empty_room_has_no_person() {
        for (w, h) in [(640, 360), (360, 640)] {
            let c = Cutout::follow(None, &Frame::solid(w, h, [90, 110, 120, 255])).unwrap();
            let mut row = vec![];
            c.matte.row(h / 2, h, &[90, 110, 120, 255].repeat(w), 0.0, &mut row);
            assert!(row.iter().all(|v| *v < 0.1), "{:?}", row.iter().cloned().fold(0.0, f32::max));
        }
    }
}
