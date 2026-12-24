//! Penggabung gambar di CPU: filter per sumber, transformasi, dan alpha blending.
use crate::backdrop::{Haze, Matte};
use crate::frame::{Frame, pixel};
use rayon::prelude::*;
use zionly_domain::model::{BackdropMode, Look, Pose};

/// Satu sumber yang siap digambar. `frame` sudah premultiplied (lihat [`prepare`]).
pub struct Layer<'a> {
    pub frame: &'a Frame,
    pub pose: Pose,
    pub look: Look,
}

/// Berapa kali gambar sebaiknya dikecilkan separuh sebelum digambar pada lebar tujuan.
pub fn halvings(src: f32, dst: f32) -> u32 {
    if dst <= 0.0 { 0 } else { (src / dst).log2().floor().clamp(0.0, 5.0) as u32 }
}

pub fn needs_prepare(f: &Frame, look: &Look, halvings: u32) -> bool {
    halvings > 0
        || !f.opaque
        || look.chroma.is_some()
        || look.backdrop.is_some()
        || look.face.is_some()
        || look.has_tone()
        || look.sharpness > 0.0
}

/// Menerapkan warna, chroma key, dan pemisahan latar, lalu mengubah ke premultiplied dan mengecilkan.
pub fn prepare(f: &Frame, look: &Look, halvings: u32, matte: Option<&Matte>) -> Frame {
    let mut data = f.data.clone();
    let tone = look.has_tone().then(|| Tone::new(look));
    let chroma = look.chroma.map(|c| {
        let [r, g, b] = c.color.map(|v| v as f32 / 255.0);
        (c, chroma_of(r, g, b))
    });
    let cut = look.backdrop.zip(matte);
    let haze = cut.filter(|(b, _)| b.mode == BackdropMode::Blur).map(|(b, m)| Haze::new(f, m, b.blur));
    data.par_chunks_mut(f.w.max(1) * 4).enumerate().for_each_init(Default::default, |(alpha, back), (y, row)| {
        if let Some((b, m)) = cut {
            m.row(y, f.h, row, b.edge, alpha);
            if let Some(haze) = &haze {
                haze.row(y, f.w, f.h, back);
            }
            for (x, (px, a)) in row.as_chunks_mut::<4>().0.iter_mut().zip(alpha.iter()).enumerate() {
                match back.get(x) {
                    Some(b) => (0..3).for_each(|c| px[c] = (b[c] * 255.0 * (1.0 - a) + px[c] as f32 * a + 0.5) as u8),
                    None => px[3] = (px[3] as f32 * a + 0.5) as u8,
                }
            }
        }
        for px in row.as_chunks_mut::<4>().0 {
            let mut a = px[3] as f32 / 255.0;
            if tone.is_some() || chroma.is_some() {
                let [mut r, mut g, mut b] = [px[0], px[1], px[2]].map(|v| v as f32 / 255.0);
                if let Some((c, key)) = chroma {
                    let (cb, cr) = chroma_of(r, g, b);
                    let d = ((cb - key.0).powi(2) + (cr - key.1).powi(2)).sqrt();
                    let t = ((d - c.tolerance) / c.softness.max(0.001)).clamp(0.0, 1.0);
                    a *= t;
                    // Tekan sisa pantulan warna kunci di tepi objek.
                    let k = c.color;
                    if k[1] >= k[0] && k[1] >= k[2] {
                        g -= (g - r.max(b)).max(0.0) * c.spill;
                    } else if k[2] >= k[0] {
                        b -= (b - r.max(g)).max(0.0) * c.spill;
                    }
                }
                if let Some(t) = &tone {
                    [r, g, b] = t.apply([r, g, b]);
                }
                px[0] = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                px[1] = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                px[2] = (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                px[3] = (a * 255.0 + 0.5) as u8;
            }
            if px[3] != 255 {
                let a = px[3] as u32;
                for c in &mut px[..3] {
                    *c = ((*c as u32 * a + 127) / 255) as u8;
                }
            }
        }
    });
    let mut out = Frame::new(f.w, f.h, data);
    for _ in 0..halvings {
        out = out.halve();
    }
    if look.sharpness > 0.0 { sharpen(&out, look.sharpness) } else { out }
}

/// Semua pengaturan warna digabung menjadi satu perkalian matriks dan satu penjumlahan.
struct Tone {
    rows: [[f32; 3]; 3],
    add: f32,
}

impl Tone {
    fn new(l: &Look) -> Self {
        const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
        let (sin, cos) = l.hue.to_radians().sin_cos();
        let third = 1.0f32 / 3.0;
        let side = third.sqrt() * sin;
        // Rona: putaran mengelilingi sumbu abu-abu, jadi abu-abu tidak berubah.
        let (a, b, c) = (cos + third * (1.0 - cos), third * (1.0 - cos) - side, third * (1.0 - cos) + side);
        let turn = [[a, b, c], [c, a, b], [b, c, a]];
        let gain = [1.0 + 0.25 * l.warmth, 1.0, 1.0 - 0.25 * l.warmth];
        let mut rows = [[0.0; 3]; 3];
        for (i, row) in rows.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                let hue = |k: usize| turn[k][j] * gain[j];
                let luma: f32 = (0..3).map(|k| LUMA[k] * hue(k)).sum();
                *v = (luma + (hue(i) - luma) * l.saturation) * l.contrast;
            }
        }
        Self { rows, add: 0.5 - 0.5 * l.contrast + l.brightness }
    }
    #[inline]
    fn apply(&self, [r, g, b]: [f32; 3]) -> [f32; 3] {
        self.rows.map(|m| m[0] * r + m[1] * g + m[2] * b + self.add)
    }
}

/// Mempertegas selisih tiap piksel dengan empat tetangganya. Alpha tidak berubah.
fn sharpen(f: &Frame, amount: f32) -> Frame {
    let k = (amount.clamp(0.0, 1.0) * 256.0) as i32;
    let mut data = f.data.clone();
    data.par_chunks_mut(f.w * 4).enumerate().filter(|(y, _)| *y > 0 && *y + 1 < f.h).for_each(|(y, row)| {
        let line = |y: usize| &f.data[y * f.w * 4..(y + 1) * f.w * 4];
        let (up, mid, down) = (line(y - 1), line(y), line(y + 1));
        for i in 4..row.len().saturating_sub(4) {
            if i % 4 == 3 {
                continue;
            }
            let around = up[i] as i32 + down[i] as i32 + mid[i - 4] as i32 + mid[i + 4] as i32;
            let sharp = mid[i] as i32 + (((4 * mid[i] as i32 - around) * k) >> 9);
            // Warna premultiplied tidak boleh melebihi alpha.
            row[i] = sharp.clamp(0, mid[i | 3] as i32) as u8;
        }
    });
    Frame::new(f.w, f.h, data)
}

fn chroma_of(r: f32, g: f32, b: f32) -> (f32, f32) {
    (-0.1146 * r - 0.3854 * g + 0.5 * b, 0.5 * r - 0.4542 * g - 0.0458 * b)
}

/// Menggambar layer berurutan ke kanvas RGBA opaque. `scale` = piksel kanvas per satuan acuan.
pub fn compose(canvas: &mut [u8], w: usize, scale: f32, layers: &[Layer]) {
    let layers: Vec<Placed> = layers.iter().filter_map(|l| Placed::new(l, scale)).collect();
    canvas.par_chunks_mut(w * 4).enumerate().for_each_init(Scratch::default, |scratch, (y, row)| {
        let Scratch { spans, line } = scratch;
        // Dari atas ke bawah: bagian yang tertutup layer pekat di atasnya tidak perlu digambar.
        spans.clear();
        for (n, l) in layers.iter().enumerate().rev() {
            let Some((mut from, mut to)) = l.span(y, w) else { continue };
            for (_, a, b) in spans.iter().filter(|(over, ..)| layers[*over].hides(y)) {
                if *a <= from {
                    from = from.max(*b);
                }
                if *b >= to {
                    to = to.min(*a);
                }
            }
            if from < to {
                spans.push((n, from, to));
            }
        }
        row.as_chunks_mut::<4>().0.fill([0, 0, 0, 255]);
        for (n, from, to) in spans.iter().rev() {
            layers[*n].draw(row, y, *from, *to, line);
        }
    });
}

/// Ruang kerja per thread, supaya tidak ada alokasi per baris.
#[derive(Default)]
struct Scratch {
    /// Nomor layer dengan awal dan akhir bagian yang terlihat pada baris ini.
    spans: Vec<(usize, usize, usize)>,
    line: Vec<u8>,
}

/// Layer yang ukurannya sudah dihitung dalam piksel kanvas.
struct Placed<'a> {
    f: &'a Frame,
    p: Pose,
    sin: f32,
    cos: f32,
    half: (f32, f32),
    /// Titik tengah bagian yang dipakai dari gambar asal, dan langkahnya per piksel kanvas.
    center: (f32, f32),
    step: (f32, f32),
    opacity: u32,
    radius: f32,
}

impl<'a> Placed<'a> {
    fn new(l: &Layer<'a>, scale: f32) -> Option<Self> {
        let p = Pose { cx: l.pose.cx * scale, cy: l.pose.cy * scale, w: l.pose.w * scale, h: l.pose.h * scale, rot: l.pose.rot };
        let half = (p.w / 2.0, p.h / 2.0);
        let opacity = (l.look.opacity.clamp(0.0, 1.0) * 256.0) as u32;
        if half.0 < 0.5 || half.1 < 0.5 || opacity == 0 {
            return None;
        }
        let (f, c) = (l.frame, l.look.crop);
        let (sin, cos) = if p.rot == 0.0 { (0.0, 1.0) } else { p.rot.to_radians().sin_cos() };
        let (sw, sh) = (f.w as f32 * (1.0 - c[0] - c[2]), f.h as f32 * (1.0 - c[1] - c[3]));
        let flip = |on: bool, v: f32| if on { -v } else { v };
        Some(Self {
            f,
            sin,
            cos,
            half,
            center: (f.w as f32 * c[0] + sw / 2.0, f.h as f32 * c[1] + sh / 2.0),
            step: (flip(l.look.flip_h, sw / p.w), flip(l.look.flip_v, sh / p.h)),
            opacity,
            radius: l.look.radius.clamp(0.0, 1.0) * half.0.min(half.1),
            p,
        })
    }

    /// Koordinat lokal piksel pertama pada baris `y`. Per piksel bertambah (cos, -sin).
    fn origin(&self, y: usize) -> (f32, f32) {
        self.p.to_local(0.5, y as f32 + 0.5)
    }

    /// Baris ini lurus: tanpa putaran dan tidak kena sudut bulat.
    fn straight(&self, y: usize) -> bool {
        self.sin == 0.0 && self.cos == 1.0 && (self.radius == 0.0 || self.origin(y).1.abs() <= self.half.1 - self.radius)
    }

    /// Menutup penuh apa pun yang ada di bawahnya pada baris ini.
    fn hides(&self, y: usize) -> bool {
        self.f.opaque && self.opacity == 256 && self.straight(y)
    }

    fn span(&self, y: usize, w: usize) -> Option<(usize, usize)> {
        let (lx, ly) = self.origin(y);
        let (mut from, mut to) = (0.0f32, w as f32);
        for (start, step, half) in [(lx, self.cos, self.half.0), (ly, -self.sin, self.half.1)] {
            if step.abs() < 1e-6 {
                if start < -half || start >= half {
                    return None;
                }
            } else {
                let (a, b) = ((-half - start) / step, (half - start) / step);
                from = from.max(a.min(b));
                to = to.min(a.max(b));
            }
        }
        let (x0, x1) = (from.ceil() as usize, (to.max(0.0).ceil() as usize).min(w));
        (x0 < x1).then_some((x0, x1))
    }

    fn draw(&self, row: &mut [u8], y: usize, x0: usize, x1: usize, line: &mut Vec<u8>) {
        if self.straight(y) { self.draw_straight(row, y, x0, x1, line) } else { self.draw_any(row, y, x0, x1) }
    }

    /// Dua baris asal dicampur sekaligus, lalu tiap piksel tinggal satu campuran mendatar.
    fn draw_straight(&self, row: &mut [u8], y: usize, x0: usize, x1: usize, line: &mut Vec<u8>) {
        const ONE: f64 = (1u64 << 32) as f64;
        let f = self.f;
        let (lx, ly) = self.origin(y);
        let sy = (self.center.1 + ly * self.step.1 - 0.5).clamp(0.0, (f.h - 1) as f32);
        let sx = self.center.0 as f64 + (lx as f64 + x0 as f64) * self.step.0 as f64 - 0.5;
        let (mut u, du, last) = ((sx * ONE) as i64, (self.step.0 as f64 * ONE) as i64, ((f.w - 1) as i64) << 32);
        let end = u + du * (x1 - x0 - 1) as i64;
        let lo = (u.min(end).clamp(0, last) >> 32) as usize;
        let hi = ((u.max(end).clamp(0, last) >> 32) as usize + 1).min(f.w - 1);

        let (yi, t) = (sy as usize, (sy.fract() * 256.0) as u16);
        let src = |y: usize| &f.data[(y * f.w + lo) * 4..(y * f.w + hi + 1) * 4];
        let top = src(yi);
        let dst = &mut row[x0 * 4..x1 * 4];
        let plain = f.opaque && self.opacity == 256;
        if plain && t == 0 && du == 1 << 32 && u & 0xFFFF_FFFF == 0 && u >= 0 && end <= last {
            dst.copy_from_slice(&top[..dst.len()]);
            return;
        }
        line.clear();
        if t == 0 {
            line.extend_from_slice(top);
        } else {
            let mix = |(a, b): (&u8, &u8)| ((*a as u16 * (256 - t) + *b as u16 * t + 128) >> 8) as u8;
            line.extend(top.iter().zip(src((yi + 1).min(f.h - 1))).map(mix));
        }
        // Di tepi gambar tidak ada tetangga kanan, jadi piksel terakhir digandakan.
        line.extend_from_within(line.len() - 4..);
        let line = line.as_chunks::<4>().0;
        for d in dst.as_chunks_mut::<4>().0 {
            let at = u.clamp(0, last);
            let i = (at >> 32) as usize - lo;
            let s = lerp(u32::from_le_bytes(line[i]), u32::from_le_bytes(line[i + 1]), (at >> 24) as u32 & 255).to_le_bytes();
            if plain {
                *d = s;
            } else {
                blend(d, s, self.opacity);
            }
            u += du;
        }
    }

    fn draw_any(&self, row: &mut [u8], y: usize, x0: usize, x1: usize) {
        let ((lx0, ly0), radius) = (self.origin(y), self.radius);
        for (x, d) in row.as_chunks_mut::<4>().0.iter_mut().enumerate().take(x1).skip(x0) {
            let (lx, ly) = (lx0 + self.cos * x as f32, ly0 - self.sin * x as f32);
            let mut cover = self.opacity;
            if radius > 0.0 {
                let (qx, qy) = (lx.abs() - (self.half.0 - radius), ly.abs() - (self.half.1 - radius));
                if qx > 0.0 && qy > 0.0 {
                    let edge = radius - (qx * qx + qy * qy).sqrt() + 0.5;
                    if edge <= 0.0 {
                        continue;
                    }
                    cover = (cover as f32 * edge.min(1.0)) as u32;
                }
            }
            let (sx, sy) = (self.center.0 + lx * self.step.0 - 0.5, self.center.1 + ly * self.step.1 - 0.5);
            blend(d, sample(self.f, sx, sy), cover);
        }
    }
}

/// Menimpa piksel dengan warna premultiplied. `cover` 256 berarti penuh.
#[inline]
fn blend(d: &mut [u8; 4], s: [u8; 4], cover: u32) {
    if s[3] == 255 && cover == 256 {
        *d = s;
    } else if s[3] > 0 {
        let inv = 65280 - s[3] as u32 * cover;
        for i in 0..3 {
            d[i] = ((s[i] as u32 * cover * 255 + d[i] as u32 * inv + 32640) / 65280).min(255) as u8;
        }
    }
}

/// Bilinear dengan bobot 8 bit.
#[inline]
fn sample(f: &Frame, x: f32, y: f32) -> [u8; 4] {
    let x = x.clamp(0.0, (f.w - 1) as f32);
    let y = y.clamp(0.0, (f.h - 1) as f32);
    let (xi, yi) = (x as usize, y as usize);
    let (fx, fy) = (((x - xi as f32) * 256.0) as u32, ((y - yi as f32) * 256.0) as u32);
    let i = (yi * f.w + xi) * 4;
    let dx = if xi + 1 < f.w { 4 } else { 0 };
    let dy = if yi + 1 < f.h { f.w * 4 } else { 0 };
    let px = |i: usize| u32::from_le_bytes(pixel(&f.data, i));
    lerp(lerp(px(i), px(i + dx), fx), lerp(px(i + dy), px(i + dx + dy), fx), fy).to_le_bytes()
}

/// Mencampur empat kanal sekaligus: dua kanal per perkalian, dengan sela 8 bit di antaranya.
#[inline]
fn lerp(a: u32, b: u32, t: u32) -> u32 {
    const M: u32 = 0x00FF_00FF;
    const HALF: u32 = 0x0080_0080;
    let mix = |a: u32, b: u32| (a & M) * (256 - t) + (b & M) * t + HALF;
    (mix(a, b) >> 8 & M) | (mix(a >> 8, b >> 8) & !M)
}

/// Memudar dari `a` ke `out`; `t` = 1 berarti sepenuhnya `out`.
pub fn crossfade(out: &mut [u8], a: &[u8], t: f32) {
    let t = (t.clamp(0.0, 1.0) * 256.0) as u32;
    out.par_chunks_mut(1 << 16).zip(a.par_chunks(1 << 16)).for_each(|(o, a)| {
        for (o, a) in o.iter_mut().zip(a) {
            *o = ((*o as u32 * t + *a as u32 * (256 - t)) >> 8) as u8;
        }
    });
}

/// Menggeser: gambar lama keluar ke kiri, yang baru masuk dari kanan.
pub fn slide(out: &mut [u8], a: &[u8], w: usize, t: f32) {
    let t = t.clamp(0.0, 1.0);
    let shift = ((1.0 - (1.0 - t).powi(3)) * w as f32) as usize * 4;
    out.par_chunks_mut(w * 4).zip(a.par_chunks(w * 4)).for_each(|(o, a)| {
        let len = o.len();
        o.copy_within(0..shift, len - shift);
        o[..len - shift].copy_from_slice(&a[shift..]);
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];

    fn pose(cx: f32, cy: f32, w: f32, h: f32, rot: f32) -> Pose {
        Pose { cx, cy, w, h, rot }
    }
    fn render(l: &[Layer]) -> Vec<u8> {
        let mut c = vec![0; 10 * 10 * 4];
        compose(&mut c, 10, 1.0, l);
        c
    }
    fn at(c: &[u8], x: usize, y: usize) -> [u8; 4] {
        c[(y * 10 + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn places_and_clips() {
        let f = Frame::solid(4, 4, RED);
        for look in [Look::default(), Look { radius: 0.01, ..Look::default() }] {
            let c = render(&[Layer { frame: &f, pose: pose(0.0, 5.0, 4.0, 4.0, 0.0), look }]);
            assert_eq!(at(&c, 0, 5), RED);
            assert_eq!(at(&c, 1, 4), RED);
            assert_eq!(at(&c, 2, 5), [0, 0, 0, 255]);
            assert_eq!(at(&c, 0, 2), [0, 0, 0, 255]);
        }
    }

    #[test]
    fn off_canvas_is_harmless() {
        let f = Frame::solid(4, 4, RED);
        for (x, y) in [(-50.0, 5.0), (50.0, 5.0), (5.0, -50.0), (5.0, 50.0)] {
            for rot in [0.0, 33.0, 90.0] {
                let c = render(&[Layer { frame: &f, pose: pose(x, y, 4.0, 4.0, rot), look: Look::default() }]);
                assert!(c.chunks(4).all(|p| p == [0, 0, 0, 255]));
            }
        }
    }

    #[test]
    fn rotation_swaps_sides() {
        let f = Frame::solid(8, 2, RED);
        let c = render(&[Layer { frame: &f, pose: pose(5.0, 5.0, 8.0, 2.0, 90.0), look: Look::default() }]);
        assert_eq!(at(&c, 5, 2), RED);
        assert_eq!(at(&c, 2, 5), [0, 0, 0, 255]);
    }

    #[test]
    fn flip_and_crop() {
        let f = Frame::new(2, 1, [RED, [0, 0, 255, 255]].concat());
        let full = pose(5.0, 5.0, 10.0, 10.0, 0.0);
        let c = render(&[Layer { frame: &f, pose: full, look: Look { flip_h: true, ..Look::default() } }]);
        assert_eq!(at(&c, 0, 5), [0, 0, 255, 255]);
        let c = render(&[Layer { frame: &f, pose: full, look: Look { crop: [0.5, 0.0, 0.0, 0.0], ..Look::default() } }]);
        assert_eq!(at(&c, 9, 5), [0, 0, 255, 255]);
    }

    #[test]
    fn lerp_mixes_each_channel_alone() {
        let (a, b) = ([0, 255, 10, 200], [255, 0, 10, 100]);
        let at = |t| lerp(u32::from_le_bytes(a), u32::from_le_bytes(b), t).to_le_bytes();
        assert_eq!((at(0), at(256), at(128)), (a, b, [128, 128, 10, 150]));
    }

    #[test]
    fn half_opacity_blends() {
        let f = Frame::solid(10, 10, [200, 100, 50, 255]);
        let c = render(&[Layer { frame: &f, pose: pose(5.0, 5.0, 10.0, 10.0, 0.0), look: Look { opacity: 0.5, ..Look::default() } }]);
        assert_eq!(at(&c, 5, 5), [100, 50, 25, 255]);
    }

    #[test]
    fn chroma_removes_green_keeps_skin() {
        let f = Frame::new(2, 1, vec![0, 200, 60, 255, 224, 172, 140, 255]);
        let out = prepare(&f, &Look { chroma: Some(Default::default()), ..Look::default() }, 0, None);
        assert_eq!(out.data[3], 0);
        assert_eq!(out.data[7], 255);
        assert_eq!(out.data[4], 224);
    }

    #[test]
    fn tone_keeps_gray_and_turns_red_to_green() {
        let f = Frame::new(2, 1, vec![128, 128, 128, 255, 255, 0, 0, 255]);
        let out = prepare(&f, &Look { hue: 120.0, ..Look::default() }, 0, None);
        assert!(out.data[..3].iter().all(|v| v.abs_diff(128) <= 1), "{:?}", out.data);
        assert_eq!(pixel(&out.data, 4), [0, 255, 0, 255]);
        let warm = prepare(&f, &Look { warmth: 1.0, ..Look::default() }, 0, None);
        assert!(warm.data[0] > 150 && warm.data[2] < 105);
    }

    #[test]
    fn sharpen_raises_edges_only() {
        let mut data = [100, 100, 100, 255].repeat(25);
        data[12 * 4..12 * 4 + 3].fill(140);
        let out = sharpen(&Frame::new(5, 5, data), 1.0);
        assert!(out.data[12 * 4] > 200 && out.data[11 * 4] < 100);
        assert_eq!((out.data[6 * 4], out.data[12 * 4 + 3]), (100, 255));
    }

    #[test]
    fn transitions_end_on_new_scene() {
        let (new, old) = (vec![9u8; 400], vec![1u8; 400]);
        let mut o = new.clone();
        crossfade(&mut o, &old, 1.0);
        assert_eq!(o, new);
        slide(&mut o, &old, 10, 1.0);
        assert_eq!(o, new);
        slide(&mut o, &old, 10, 0.0);
        assert_eq!(o, old);
    }

    /// Jalur cepat dan pelewatan bagian tertutup harus menghasilkan gambar yang sama dengan jalur umum.
    #[test]
    fn fast_path_matches_general_path() {
        let noise = |w: usize, h: usize, a: u8| {
            let px = |i: usize| if i % 4 == 3 { a } else { ((i * 7919) % 251) as u8 % a.max(1) };
            Frame::new(w, h, (0..w * h * 4).map(px).collect())
        };
        let (big, small, glass) = (noise(90, 70, 255), noise(13, 9, 255), noise(20, 20, 128));
        let looks = [
            Look::default(),
            Look { flip_h: true, crop: [0.1, 0.2, 0.3, 0.0], ..Look::default() },
            Look { flip_v: true, opacity: 0.6, ..Look::default() },
            Look { radius: 0.7, ..Look::default() },
        ];
        for (n, look) in looks.into_iter().enumerate() {
            let shift = n as f32 * 3.3;
            let layers = [
                Layer { frame: &big, pose: pose(50.0, 40.0, 90.0, 70.0, 0.0), look: Look::default() },
                Layer { frame: &small, pose: pose(40.5 + shift, 33.0, 70.3, 41.7, 0.0), look },
                Layer { frame: &glass, pose: pose(70.0, 50.0, 33.0, 60.0, 0.0), look },
                Layer { frame: &small, pose: pose(12.0 + shift, 20.0, 30.0, 30.0, 0.0), look },
            ];
            let mut fast = vec![0; 100 * 80 * 4];
            compose(&mut fast, 100, 1.0, &layers);
            let mut general = [0, 0, 0, 255].repeat(100 * 80);
            for l in &layers {
                let l = Placed::new(l, 1.0).unwrap();
                for (y, row) in general.chunks_mut(400).enumerate() {
                    if let Some((a, b)) = l.span(y, 100) {
                        l.draw_any(row, y, a, b);
                    }
                }
            }
            let worst = fast.iter().zip(&general).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(worst <= Some(3), "tampilan {n}: selisih {worst:?}");
        }
    }
}
