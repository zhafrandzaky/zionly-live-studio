//! Penggabung gambar di CPU: filter per sumber, transformasi, dan alpha blending.
use crate::frame::{Frame, pixel, pixel_mut};
use rayon::prelude::*;
use zionly_domain::model::{Look, Pose};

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
    halvings > 0 || !f.opaque || look.chroma.is_some() || look.has_tone() || look.sharpness > 0.0
}

/// Menerapkan warna dan chroma key, lalu mengubah ke premultiplied dan mengecilkan.
pub fn prepare(f: &Frame, look: &Look, halvings: u32) -> Frame {
    let mut data = f.data.clone();
    let tone = look.has_tone().then(|| Tone::new(look));
    let chroma = look.chroma.map(|c| {
        let [r, g, b] = c.color.map(|v| v as f32 / 255.0);
        (c, chroma_of(r, g, b))
    });
    data.par_chunks_mut(f.w.max(1) * 4).for_each(|row| {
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
    canvas.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        row.as_chunks_mut::<4>().0.fill([0, 0, 0, 255]);
        for l in layers {
            draw_row(row, w, y, scale, l);
        }
    });
}

fn draw_row(row: &mut [u8], w: usize, y: usize, scale: f32, l: &Layer) {
    let p = Pose { cx: l.pose.cx * scale, cy: l.pose.cy * scale, w: l.pose.w * scale, h: l.pose.h * scale, rot: l.pose.rot };
    let (hw, hh) = (p.w / 2.0, p.h / 2.0);
    if hw < 0.5 || hh < 0.5 || l.look.opacity <= 0.0 {
        return;
    }
    let (sin, cos) = p.rot.to_radians().sin_cos();
    // Koordinat lokal di x=0, lalu bertambah (cos, -sin) per piksel.
    let py = y as f32 + 0.5;
    let (lx0, ly0) = p.to_local(0.5, py);
    let (mut from, mut to) = (0.0f32, w as f32);
    for (start, step, half) in [(lx0, cos, hw), (ly0, -sin, hh)] {
        if step.abs() < 1e-6 {
            if start < -half || start >= half {
                return;
            }
        } else {
            let (a, b) = ((-half - start) / step, (half - start) / step);
            from = from.max(a.min(b));
            to = to.min(a.max(b));
        }
    }
    if to <= from {
        return;
    }
    let (x0, x1) = (from.ceil() as usize, (to.ceil() as usize).min(w));

    let f = l.frame;
    let c = l.look.crop;
    let (sw, sh) = (f.w as f32 * (1.0 - c[0] - c[2]), f.h as f32 * (1.0 - c[1] - c[3]));
    let (ox, oy) = (f.w as f32 * c[0], f.h as f32 * c[1]);
    let (mut kx, mut ky) = (sw / p.w, sh / p.h);
    if l.look.flip_h {
        kx = -kx;
    }
    if l.look.flip_v {
        ky = -ky;
    }
    let opacity = (l.look.opacity.clamp(0.0, 1.0) * 256.0) as u32;
    let radius = l.look.radius.clamp(0.0, 1.0) * hw.min(hh);

    // Jalur cepat: ukuran sama persis, tanpa efek.
    if f.opaque && opacity == 256 && radius == 0.0 && p.rot == 0.0 && c == [0.0; 4] && kx == 1.0 && ky == 1.0 {
        let left = p.cx - hw;
        let top = p.cy - hh;
        if left.fract() == 0.0 && top.fract() == 0.0 {
            let sy = (y as f32 - top) as usize;
            let sx = (x0 as f32 - left) as usize;
            let n = x1.saturating_sub(x0).min(f.w - sx.min(f.w));
            if sy < f.h {
                let i = (sy * f.w + sx) * 4;
                row[x0 * 4..(x0 + n) * 4].copy_from_slice(&f.data[i..i + n * 4]);
            }
            return;
        }
    }

    for x in x0..x1 {
        let (lx, ly) = (lx0 + cos * x as f32, ly0 - sin * x as f32);
        let mut cover = opacity;
        if radius > 0.0 {
            let (qx, qy) = (lx.abs() - (hw - radius), ly.abs() - (hh - radius));
            if qx > 0.0 && qy > 0.0 {
                let d = radius - (qx * qx + qy * qy).sqrt() + 0.5;
                if d <= 0.0 {
                    continue;
                }
                cover = (cover as f32 * d.min(1.0)) as u32;
            }
        }
        let sx = ox + sw / 2.0 + lx * kx - 0.5;
        let sy = oy + sh / 2.0 + ly * ky - 0.5;
        let s = sample(f, sx, sy);
        let d = pixel_mut(row, x * 4);
        if s[3] == 255 && cover == 256 {
            d[..3].copy_from_slice(&s[..3]);
        } else if s[3] > 0 {
            let inv = 65280 - s[3] as u32 * cover;
            for i in 0..3 {
                d[i] = ((s[i] as u32 * cover * 255 + d[i] as u32 * inv + 32640) / 65280).min(255) as u8;
            }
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
        let out = prepare(&f, &Look { chroma: Some(Default::default()), ..Look::default() }, 0);
        assert_eq!(out.data[3], 0);
        assert_eq!(out.data[7], 255);
        assert_eq!(out.data[4], 224);
    }

    #[test]
    fn tone_keeps_gray_and_turns_red_to_green() {
        let f = Frame::new(2, 1, vec![128, 128, 128, 255, 255, 0, 0, 255]);
        let out = prepare(&f, &Look { hue: 120.0, ..Look::default() }, 0);
        assert!(out.data[..3].iter().all(|v| v.abs_diff(128) <= 1), "{:?}", out.data);
        assert_eq!(pixel(&out.data, 4), [0, 255, 0, 255]);
        let warm = prepare(&f, &Look { warmth: 1.0, ..Look::default() }, 0);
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
}
