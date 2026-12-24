//! Teks dan bentuk dasar yang digambar menjadi [`Frame`].
use crate::frame::Frame;
use cosmic_text::{Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use zionly_domain::model::TextStyle;

pub const UI_FONT: &[u8] = include_bytes!("../../../assets/PlusJakartaSans.ttf");

pub struct TextRenderer {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Default for TextRenderer {
    fn default() -> Self {
        let mut fonts = FontSystem::new();
        fonts.db_mut().load_font_data(UI_FONT.to_vec());
        Self { fonts, cache: SwashCache::new() }
    }
}

/// Teks yang sudah digambar pada latar transparan (RGBA straight).
pub(crate) struct Layout {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl TextRenderer {
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<_> = self.fonts.db().faces().filter_map(|f| f.families.first().map(|n| n.0.clone())).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// `max_w` membuat teks panjang turun baris.
    pub(crate) fn layout(&mut self, text: &str, st: &TextStyle, max_w: Option<f32>) -> Layout {
        let size = st.size.clamp(8.0, 400.0);
        let mut buf = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.25));
        let attrs = Attrs::new().family(Family::Name(&st.font)).weight(if st.bold { Weight::BOLD } else { Weight::NORMAL });
        let align = [Align::Left, Align::Center, Align::Right][st.align.min(2) as usize];
        let text: String = text.chars().take(2000).collect();
        buf.set_size(max_w, None);
        buf.set_text(&text, &attrs, Shaping::Advanced, None);
        buf.shape_until_scroll(&mut self.fonts, false);
        let width = buf.layout_runs().map(|r| r.line_w).fold(1.0f32, f32::max).ceil().min(max_w.unwrap_or(3800.0));
        // Perataan butuh lebar yang diketahui, jadi susun ulang dengan lebar hasil ukur.
        buf.set_size(Some(width + 1.0), None);
        buf.set_text(&text, &attrs, Shaping::Advanced, Some(align));
        buf.shape_until_scroll(&mut self.fonts, false);
        let height = buf.layout_runs().map(|r| r.line_top + r.line_height).fold(size, f32::max).ceil().min(3800.0);
        let pad = size * 0.12;
        let (w, h) = ((width + pad * 2.0) as usize + 1, height as usize + 1);
        let mut px = vec![0u8; w * h * 4];
        let [r, g, b, a] = st.color;
        buf.draw(&mut self.fonts, &mut self.cache, Color::rgba(r, g, b, a), |x, y, bw, bh, c| {
            for yy in y..y + bh as i32 {
                for xx in x + pad as i32..x + pad as i32 + bw as i32 {
                    if xx >= 0 && yy >= 0 && (xx as usize) < w && (yy as usize) < h && c.a() > 0 {
                        let i = (yy as usize * w + xx as usize) * 4;
                        if c.a() >= px[i + 3] {
                            px[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
                        }
                    }
                }
            }
        });
        Layout { w, h, px }
    }

    pub fn render(&mut self, text: &str, st: &TextStyle) -> Frame {
        let l = self.layout(text, st, None);
        let o = st.outline.clamp(0.0, 40.0).ceil() as usize;
        let (w, h) = (l.w + o * 2, l.h + o * 2);
        let mut out = st.background.repeat(w * h);
        if o > 0 {
            let cover = dilate(&l, o, st.outline, w, h);
            for (p, a) in out.as_chunks_mut::<4>().0.iter_mut().zip(cover) {
                over(p, [st.outline_color[0], st.outline_color[1], st.outline_color[2]], a as u32 * st.outline_color[3] as u32 / 255);
            }
        }
        for y in 0..l.h {
            for x in 0..l.w {
                let s: [u8; 4] = l.px[(y * l.w + x) * 4..][..4].try_into().unwrap();
                let i = ((y + o) * w + x + o) * 4;
                over((&mut out[i..i + 4]).try_into().unwrap(), [s[0], s[1], s[2]], s[3] as u32);
            }
        }
        Frame::new(w, h, out)
    }
}

pub fn gradient(a: [u8; 4], b: [u8; 4], angle: f32, w: usize, h: usize) -> Frame {
    if a == b {
        return Frame::solid(w, h, a);
    }
    let (s, c) = angle.to_radians().sin_cos();
    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
    let len = (hw * s).abs() + (hh * c).abs();
    let mut px = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let t = (((x as f32 - hw) * s + (y as f32 - hh) * c) / len * 0.5 + 0.5).clamp(0.0, 1.0);
            px.extend((0..4).map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t + 0.5) as u8));
        }
    }
    Frame::new(w, h, px)
}

/// Alpha blending straight di atas straight.
pub(crate) fn over(d: &mut [u8; 4], s: [u8; 3], a: u32) {
    if a == 0 {
        return;
    }
    let da = d[3] as u32 * (255 - a) / 255;
    let out = a + da;
    for i in 0..3 {
        d[i] = ((s[i] as u32 * a + d[i] as u32 * da) / out) as u8;
    }
    d[3] = out as u8;
}

fn dilate(l: &Layout, o: usize, r: f32, w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    let o = o as i32;
    let kernel: Vec<(i32, i32, u32)> = (-o..=o)
        .flat_map(|y| (-o..=o).map(move |x| (x, y)))
        .filter_map(|(x, y)| {
            let k = (r - ((x * x + y * y) as f32).sqrt() + 1.0).clamp(0.0, 1.0);
            (k > 0.0).then_some((x, y, (k * 255.0) as u32))
        })
        .collect();
    for y in 0..l.h {
        for x in 0..l.w {
            let a = l.px[(y * l.w + x) * 4 + 3] as u32;
            if a > 0 {
                for &(dx, dy, k) in &kernel {
                    let i = (y as i32 + o + dy) as usize * w + (x as i32 + o + dx) as usize;
                    out[i] = out[i].max((a * k / 255) as u8);
                }
            }
        }
    }
    out
}

pub(crate) fn rounded(px: &mut [u8], w: usize, [x0, y0, x1, y1]: [f32; 4], r: f32, c: [u8; 4]) {
    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
    for y in y0 as usize..y1 as usize {
        for x in x0 as usize..x1 as usize {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let qx = (x0 + r - fx).max(fx - (x1 - r)).max(0.0);
            let qy = (y0 + r - fy).max(fy - (y1 - r)).max(0.0);
            let k = (r - (qx * qx + qy * qy).sqrt() + 0.5).clamp(0.0, 1.0);
            let i = (y * w + x) * 4;
            over((&mut px[i..i + 4]).try_into().unwrap(), [c[0], c[1], c[2]], (c[3] as f32 * k) as u32);
        }
    }
}

pub(crate) fn blit(px: &mut [u8], w: usize, l: &Layout, x0: usize, y0: usize, max_w: usize) {
    let h = px.len() / 4 / w;
    for y in 0..l.h.min(h.saturating_sub(y0)) {
        for x in 0..l.w.min(max_w).min(w.saturating_sub(x0)) {
            let s = &l.px[(y * l.w + x) * 4..][..4];
            let i = ((y + y0) * w + x + x0) * 4;
            over((&mut px[i..i + 4]).try_into().unwrap(), [s[0], s[1], s[2]], s[3] as u32);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn text_grows_with_length_and_has_ink() {
        let mut t = TextRenderer::default();
        let st = TextStyle::default();
        let (a, b) = (t.render("Hai", &st), t.render("Hai semuanya\nbaris dua", &st));
        assert!(b.w > a.w && b.h > a.h);
        assert!(a.data.chunks(4).any(|p| p[3] > 200));
        assert!(!a.opaque);
    }

    #[test]
    fn empty_text_does_not_panic() {
        let mut t = TextRenderer::default();
        t.render("", &TextStyle { outline: 40.0, ..Default::default() });
    }
}
