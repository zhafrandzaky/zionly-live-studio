//! Widget LIVE: target, alert, kotak chat, peringkat, dan polling.
use crate::frame::Frame;
use crate::text::{Layout, TextRenderer, blit, rounded};
use std::sync::Arc;
use zionly_domain::live::{LiveEvent, Row};
use zionly_domain::model::TextStyle;

const PANEL: [u8; 4] = [17, 22, 27, 226];
const TRACK: [u8; 4] = [255, 255, 255, 38];
const MUTED: [u8; 4] = [255, 255, 255, 170];

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new((w, h): (usize, usize)) -> Self {
        Self { w, h, px: vec![0; w * h * 4] }
    }
    fn panel(size: (usize, usize)) -> Self {
        let mut c = Self::new(size);
        c.rect([0.0, 0.0, size.0 as f32, size.1 as f32], 26.0, PANEL);
        c
    }
    fn rect(&mut self, r: [f32; 4], radius: f32, color: [u8; 4]) {
        rounded(&mut self.px, self.w, r, radius, color);
    }
    fn bar(&mut self, r: [f32; 4], fraction: f32, color: [u8; 4]) {
        let radius = (r[3] - r[1]) / 2.0;
        self.rect(r, radius, TRACK);
        if fraction > 0.0 {
            let w = ((r[2] - r[0]) * fraction.min(1.0)).max(radius * 2.0);
            self.rect([r[0], r[1], r[0] + w, r[3]], radius, color);
        }
    }
    fn put(&mut self, l: &Layout, x: usize, y: usize, max_w: usize) {
        blit(&mut self.px, self.w, l, x, y, max_w);
    }
    /// Menempatkan gambar di dalam kotak `side` x `side` tanpa mengubah proporsinya.
    fn picture(&mut self, f: &Frame, x: usize, y: usize, side: usize) {
        let k = side as f32 / f.w.max(f.h) as f32;
        let (w, h) = (((f.w as f32 * k) as usize).max(1), ((f.h as f32 * k) as usize).max(1));
        // Rata-rata semua titik asal yang tertutup, dengan bobot kejelasan supaya tepinya tidak menghitam.
        let span = |i: usize, to: usize, from: usize| i * from / to..((i + 1) * from).div_ceil(to);
        let mut px = Vec::with_capacity(w * h * 4);
        for (py, x) in (0..h).flat_map(|py| (0..w).map(move |px| (py, px))) {
            let (rows, cols) = (span(py, h, f.h), span(x, w, f.w));
            let count = (rows.len() * cols.len()) as u32;
            let mut sum = [0u32; 4];
            for i in rows.flat_map(|sy| cols.clone().map(move |sx| (sy * f.w + sx) * 4)) {
                let a = u32::from(f.data[i + 3]);
                for (s, v) in sum.iter_mut().zip(&f.data[i..i + 3]) {
                    *s += u32::from(*v) * a;
                }
                sum[3] += a;
            }
            let a = sum[3].max(1);
            px.extend([sum[0] / a, sum[1] / a, sum[2] / a, sum[3] / count].map(|v| v as u8));
        }
        let l = Layout { w, h, px };
        self.put(&l, x + (side - w) / 2, y + (side - h) / 2, w);
    }
    fn finish(self) -> Frame {
        Frame::new(self.w, self.h, self.px)
    }
}

fn flat(st: &TextStyle, size: f32, color: [u8; 4], bold: bool) -> TextStyle {
    TextStyle { size, color, bold, align: 0, outline: 0.0, background: [0; 4], ..st.clone() }
}

impl TextRenderer {
    pub fn goal(&mut self, size: (usize, usize), label: &str, value: u64, target: u64, color: [u8; 4], st: &TextStyle) -> Frame {
        let mut c = Canvas::panel(size);
        let num = self.layout(&format!("{} / {}", group(value), group(target)), &flat(st, 40.0, st.color, true), None);
        let name = self.layout(label, &flat(st, 40.0, st.color, true), None);
        let right = size.0.saturating_sub(28 + num.w);
        c.put(&name, 24, 26, right.saturating_sub(40));
        c.put(&num, right, 26, num.w);
        c.bar([32.0, 104.0, size.0 as f32 - 32.0, 134.0], value as f32 / target.max(1) as f32, color);
        c.finish()
    }

    pub fn alert(&mut self, size: (usize, usize), row: &Row, color: [u8; 4], st: &TextStyle, picture: Option<&Frame>) -> Frame {
        let mut c = Canvas::panel(size);
        c.rect([0.0, 0.0, 14.0, size.1 as f32], 7.0, color);
        let (user, line, icon) = match &row.event {
            LiveEvent::Gift { user, name, count, diamonds_each, .. } => (user, gift_line(name, *count, *diamonds_each), Icon::Gift),
            LiveEvent::Share { user } => (user, "membagikan LIVE ini".to_owned(), Icon::Share),
            LiveEvent::Follow { user } => (user, "mulai mengikuti".to_owned(), Icon::Person),
            _ => return c.finish(),
        };
        match picture {
            Some(p) => c.picture(p, 44, 40, 120),
            None => icon.draw(&mut c, 52.0, 48.0, color),
        }
        let room = size.0 - 200;
        let who = self.fit(&sender(&user.name, row.test), &flat(st, 54.0, st.color, true), room);
        let what = self.fit(&line, &flat(st, 38.0, MUTED, false), room);
        c.put(&who, 176, 30, room);
        c.put(&what, 176, 108, room);
        c.finish()
    }

    /// Satu baris yang dikecilkan bila kepanjangan, supaya nama gift dan jumlahnya tetap terbaca utuh.
    fn fit(&mut self, text: &str, st: &TextStyle, room: usize) -> Layout {
        let line = self.layout(text, st, None);
        if line.w <= room {
            return line;
        }
        let size = (st.size * room as f32 / line.w as f32 * 0.98).max(st.size * 0.5);
        self.layout(text, &TextStyle { size, ..st.clone() }, None)
    }

    /// Baris terbaru di bawah; baris yang tidak muat dibuang dari atas.
    pub fn chat_box<'a>(
        &mut self,
        size: (usize, usize),
        rows: impl DoubleEndedIterator<Item = &'a Row>,
        color: [u8; 4],
        st: &TextStyle,
        mut picture: impl FnMut(&str) -> Option<Arc<Frame>>,
    ) -> Frame {
        let mut c = Canvas::new(size);
        let mut bottom = size.1;
        for r in rows.rev() {
            let (user, text, icon) = match &r.event {
                LiveEvent::Chat { user, text } => (user, text.clone(), None),
                LiveEvent::Gift { user, name, count, diamonds_each, .. } => (user, gift_line(name, *count, *diamonds_each), picture(name)),
                _ => continue,
            };
            let ts = st.size.clamp(18.0, 44.0);
            let side = (ts * 1.9) as usize;
            let left = if icon.is_some() { side + 26 } else { 16 };
            let who = self.layout(&sender(&user.name, r.test), &flat(st, ts * 0.8, color, true), None);
            let body = self.layout(&short(&text, 160), &flat(st, ts, st.color, st.bold), Some(size.0.saturating_sub(left + 40) as f32));
            let h = who.h + body.h + 16;
            if h + 10 > bottom {
                break;
            }
            let top = bottom - h;
            let w = (left + who.w.max(body.w) + 20).min(size.0);
            c.rect([0.0, top as f32, w as f32, bottom as f32], 18.0, PANEL);
            if let Some(icon) = icon {
                c.picture(&icon, 14, top + h.saturating_sub(side) / 2, side);
            }
            c.put(&who, left, top + 8, size.0 - left - 16);
            c.put(&body, left, top + 8 + who.h, size.0 - left - 16);
            bottom = top - 10;
        }
        c.finish()
    }

    pub fn ranking(&mut self, size: (usize, usize), rows: &[(String, u64)], color: [u8; 4], st: &TextStyle) -> Frame {
        let mut c = Canvas::panel(size);
        let title = self.layout("Pemberi gift teratas", &flat(st, 34.0, st.color, true), None);
        c.put(&title, 24, 24, size.0 - 48);
        for (i, (user, d)) in rows.iter().enumerate() {
            let y = 88 + i * 76;
            c.rect([28.0, y as f32 + 4.0, 80.0, y as f32 + 56.0], 14.0, if i == 0 { color } else { TRACK });
            let n = self.layout(&(i + 1).to_string(), &flat(st, 30.0, st.color, true), None);
            c.put(&n, 54 - (n.w / 2).min(50), y + 10, 60);
            let num = self.layout(&group(*d), &flat(st, 32.0, st.color, true), None);
            let right = size.0 - 24 - num.w.min(size.0 / 2);
            c.put(&num, right, y + 9, num.w);
            let who = self.layout(&short(user, 30), &flat(st, 32.0, st.color, false), None);
            c.put(&who, 92, y + 9, right.saturating_sub(104));
        }
        c.finish()
    }

    pub fn poll(
        &mut self,
        size: (usize, usize),
        question: &str,
        options: &[String],
        counts: &[u32],
        color: [u8; 4],
        st: &TextStyle,
    ) -> Frame {
        let mut c = Canvas::panel(size);
        let q = self.layout(question, &flat(st, 40.0, st.color, true), None);
        c.put(&q, 24, 24, size.0 - 48);
        let total: u32 = counts.iter().sum();
        for (i, o) in options.iter().take(6).enumerate() {
            let y = 100 + i * 96;
            let n = counts.get(i).copied().unwrap_or(0);
            let part = n as f32 / total.max(1) as f32;
            let name = self.layout(&format!("{}. {o}", i + 1), &flat(st, 32.0, st.color, false), None);
            let pct = self.layout(&format!("{}%", (part * 100.0).round()), &flat(st, 32.0, st.color, true), None);
            let right = size.0 - 24 - pct.w;
            c.put(&pct, right, y, pct.w);
            c.put(&name, 24, y, right.saturating_sub(40));
            c.bar([32.0, y as f32 + 52.0, size.0 as f32 - 32.0, y as f32 + 68.0], part, color);
        }
        c.finish()
    }
}

enum Icon {
    Gift,
    Share,
    Person,
}

impl Icon {
    /// Ikon asli Zionly dalam kotak 96 px, disusun dari bidang membulat.
    fn draw(self, c: &mut Canvas, x: f32, y: f32, color: [u8; 4]) {
        c.rect([x, y, x + 104.0, y + 104.0], 30.0, color);
        let ink = [17, 22, 27, 255];
        let mut r = |a: f32, b: f32, w: f32, h: f32, k: f32, col: [u8; 4]| c.rect([x + a, y + b, x + a + w, y + b + h], k, col);
        match self {
            Icon::Gift => {
                r(24.0, 36.0, 56.0, 16.0, 5.0, ink);
                r(28.0, 56.0, 48.0, 28.0, 6.0, ink);
                r(34.0, 20.0, 17.0, 17.0, 8.0, ink);
                r(53.0, 20.0, 17.0, 17.0, 8.0, ink);
                r(48.0, 36.0, 8.0, 48.0, 0.0, color);
            }
            Icon::Person => {
                r(37.0, 20.0, 30.0, 30.0, 15.0, ink);
                r(24.0, 56.0, 56.0, 28.0, 14.0, ink);
            }
            Icon::Share => {
                r(20.0, 40.0, 24.0, 24.0, 12.0, ink);
                r(60.0, 18.0, 24.0, 24.0, 12.0, ink);
                r(60.0, 62.0, 24.0, 24.0, 12.0, ink);
                for i in 0..12 {
                    let t = i as f32 / 11.0;
                    r(30.0 + 36.0 * t, 48.0 - 20.0 * t, 7.0, 7.0, 3.5, ink);
                    r(30.0 + 36.0 * t, 49.0 + 20.0 * t, 7.0, 7.0, 3.5, ink);
                }
            }
        }
    }
}

/// Kejadian uji selalu ditandai, juga di gambar siaran, supaya penonton tidak mengiranya sungguhan.
fn sender(user: &str, test: bool) -> String {
    let name = short(user, 24);
    if test { format!("{name} (uji)") } else { name }
}

/// Nama gift selalu persis seperti yang dikirim TikTok, lengkap dengan jumlah dan nilai koinnya.
pub fn gift_line(name: &str, count: u32, each: u32) -> String {
    let coins = count as u64 * each as u64;
    if coins == 0 { format!("mengirim {name} x{count}") } else { format!("mengirim {name} x{count} ({} koin)", group(coins)) }
}

fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_owned() } else { s.chars().take(max - 1).chain(['…']).collect() }
}

/// Angka dengan titik ribuan, seperti kebiasaan di Indonesia.
pub fn group(n: u64) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_gift_lines_shrink_to_fit() {
        let (mut t, st) = (TextRenderer::default(), flat(&TextStyle::default(), 38.0, MUTED, false));
        let line = "mengirim Look! Meteor Shower Rosie the Rose Bean x99 (296.901 koin)";
        assert!(t.layout(line, &st, None).w > 700);
        assert!(t.fit(line, &st, 700).w <= 700);
    }

    #[test]
    fn numbers_are_grouped() {
        assert_eq!([0, 999, 1000, 1234567].map(group), ["0", "999", "1.000", "1.234.567"]);
    }

    #[test]
    fn gift_line_keeps_the_exact_name() {
        assert_eq!(gift_line("Rosa", 12, 100), "mengirim Rosa x12 (1.200 koin)");
        assert_eq!(gift_line("Gift 99", 1, 0), "mengirim Gift 99 x1");
    }

    #[test]
    fn widgets_survive_extreme_content() {
        let (mut t, st) = (TextRenderer::default(), TextStyle::default());
        let long = "panjang sekali ".repeat(40);
        let e = LiveEvent::Gift {
            user: long.as_str().into(),
            name: long.clone(),
            count: u32::MAX,
            diamonds_each: 1,
            streak: "".into(),
            finished: true,
        };
        assert_eq!((sender("Budi", true), sender("Budi", false)), ("Budi (uji)".into(), "Budi".into()));
        let row = |event| Row { seq: 1, at_ms: 0, event, test: false };
        let rows = [row(LiveEvent::Chat { user: long.as_str().into(), text: long.clone() }), row(e.clone())];
        t.goal((900, 168), &long, u64::MAX, 0, [255; 4], &st);
        assert_eq!(t.alert((900, 200), &row(e), [255; 4], &st, Some(&Frame::solid(3, 900, [9; 4]))).w, 900);
        t.chat_box((760, 1200), rows.iter(), [255; 4], &st, |_| Some(Arc::new(Frame::solid(192, 192, [9; 4]))));
        t.ranking((640, 172), &[(long.clone(), u64::MAX)], [255; 4], &st);
        t.poll((820, 216), &long, std::slice::from_ref(&long), &[], [255; 4], &st);
    }
}
