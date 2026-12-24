//! Gambar RGBA 8-bit yang dibagikan antar thread tanpa disalin.
use std::io::{self, BufRead, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub struct Frame {
    /// Unik per gambar, dipakai sebagai kunci cache.
    pub id: u64,
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
    pub opaque: bool,
}

impl Frame {
    pub fn new(w: usize, h: usize, data: Vec<u8>) -> Self {
        assert_eq!(data.len(), w * h * 4);
        // Sengaja tanpa henti lebih awal supaya loop-nya bisa divektorkan.
        let opaque = data.chunks(4096).all(|c| c.as_chunks::<4>().0.iter().fold(255u8, |a, p| a & p[3]) == 255);
        Self { id: NEXT_ID.fetch_add(1, Ordering::Relaxed), w, h, data, opaque }
    }

    pub fn solid(w: usize, h: usize, c: [u8; 4]) -> Self {
        Self::new(w, h, c.repeat(w * h))
    }

    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        let mut img = image::ImageReader::open(path)?.with_guessed_format()?.decode()?;
        if img.width() > 3840 || img.height() > 3840 {
            img = img.thumbnail(3840, 3840);
        }
        let img = img.into_rgba8();
        Ok(Self::new(img.width() as usize, img.height() as usize, img.into_raw()))
    }

    /// Setengah ukuran dengan rata-rata 2x2. Masukan harus premultiplied atau opaque.
    pub fn halve(&self) -> Frame {
        let (w, h, data) = halve(&self.data, self.w, self.h);
        Frame { id: NEXT_ID.fetch_add(1, Ordering::Relaxed), w, h, data, opaque: self.opaque }
    }
}

/// Ukuran gambar dari kepala berkasnya, tanpa membuka seluruh isinya.
pub fn image_size(path: &std::path::Path) -> Option<(f32, f32)> {
    let (w, h) = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
    Some((w as f32, h as f32))
}

pub fn halve(src: &[u8], sw: usize, sh: usize) -> (usize, usize, Vec<u8>) {
    use rayon::prelude::*;
    let (w, h) = ((sw / 2).max(1), (sh / 2).max(1));
    let mut out = vec![0u8; w * h * 4];
    let (x2, y2) = ((sw > 1) as usize * 4, (sh > 1) as usize * sw * 4);
    out.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        if x2 > 0 && y2 > 0 {
            // Jalur umum: dua baris asal, dua piksel sekali jalan.
            let line = |y: usize| src[y * sw * 4..(y + 1) * sw * 4].as_chunks::<8>().0;
            for (d, (a, b)) in row.as_chunks_mut::<4>().0.iter_mut().zip(line(y * 2).iter().zip(line(y * 2 + 1))) {
                for c in 0..4 {
                    d[c] = ((a[c] as u16 + a[c + 4] as u16 + b[c] as u16 + b[c + 4] as u16 + 2) / 4) as u8;
                }
            }
            return;
        }
        for x in 0..w {
            let i = (y * 2 * sw + x * 2) * 4;
            for c in 0..4 {
                let s = src[i + c] as u16 + src[i + x2 + c] as u16 + src[i + y2 + c] as u16 + src[i + x2 + y2 + c] as u16;
                row[x * 4 + c] = ((s + 2) / 4) as u8;
            }
        }
    });
    (w, h, out)
}

const MAX_SIDE: usize = 8192;

/// Satu piksel RGBA mulai dari bita ke-`i`.
#[inline]
pub(crate) fn pixel(data: &[u8], i: usize) -> [u8; 4] {
    let d = &data[i..i + 4];
    [d[0], d[1], d[2], d[3]]
}

#[inline]
#[expect(clippy::unwrap_used, reason = "potongannya selalu tepat empat bita")]
pub(crate) fn pixel_mut(data: &mut [u8], i: usize) -> &mut [u8; 4] {
    (&mut data[i..i + 4]).try_into().unwrap()
}

/// Membaca satu gambar PAM (P7, RGBA) atau PPM (P6, RGB). `None` di akhir aliran.
pub fn read_pnm(r: &mut impl BufRead) -> io::Result<Option<Frame>> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_owned());
    let mut magic = [0u8; 2];
    match r.read_exact(&mut magic) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        e => e?,
    }
    let check = |w: usize, h: usize| {
        if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE { Err(bad("ukuran gambar tidak wajar")) } else { Ok(()) }
    };
    match &magic {
        b"P7" => {
            let (mut w, mut h, mut depth) = (0, 0, 0);
            loop {
                let mut line = String::new();
                if r.by_ref().take(256).read_line(&mut line)? == 0 {
                    return Err(bad("header PAM terpotong"));
                }
                let mut it = line.split_whitespace();
                let key = it.next().unwrap_or("");
                let val = it.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                match key {
                    "WIDTH" => w = val,
                    "HEIGHT" => h = val,
                    "DEPTH" => depth = val,
                    "ENDHDR" => break,
                    _ => {}
                }
            }
            check(w, h)?;
            if depth != 4 {
                return Err(bad("PAM harus RGBA"));
            }
            let mut data = vec![0; w * h * 4];
            r.read_exact(&mut data)?;
            Ok(Some(Frame::new(w, h, data)))
        }
        b"P6" => {
            let mut nums = [0usize; 3];
            for n in &mut nums {
                let mut started = false;
                loop {
                    let mut b = [0u8];
                    r.read_exact(&mut b)?;
                    match b[0] {
                        d @ b'0'..=b'9' => {
                            started = true;
                            *n = n.saturating_mul(10).saturating_add((d - b'0') as usize);
                        }
                        b'#' if !started => {
                            r.skip_until(b'\n')?;
                        }
                        _ if started => break,
                        _ => {}
                    }
                }
            }
            let [w, h, max] = nums;
            check(w, h)?;
            if max != 255 {
                return Err(bad("PPM harus 8-bit"));
            }
            let mut rgb = vec![0; w * h * 3];
            r.read_exact(&mut rgb)?;
            let mut data = vec![255; w * h * 4];
            for (d, s) in data.as_chunks_mut::<4>().0.iter_mut().zip(rgb.as_chunks::<3>().0) {
                d[..3].copy_from_slice(s);
            }
            Ok(Some(Frame::new(w, h, data)))
        }
        _ => Err(bad("bukan gambar PNM")),
    }
}

/// Kolam buffer kanvas supaya tidak mengalokasikan ~8 MB setiap frame.
#[derive(Default)]
pub struct Pool(Vec<Arc<Vec<u8>>>);

impl Pool {
    pub fn take(&mut self, len: usize) -> Vec<u8> {
        if let Some(i) = self.0.iter_mut().position(|a| Arc::get_mut(a).is_some())
            && let Some(mut v) = Arc::into_inner(self.0.swap_remove(i))
        {
            // Lepaskan memori yang tersisa dari ukuran kanvas sebelumnya.
            if v.capacity() > len * 2 {
                return vec![0; len];
            }
            v.resize(len, 0);
            return v;
        }
        vec![0; len]
    }

    pub fn share(&mut self, v: Vec<u8>) -> Arc<Vec<u8>> {
        let a = Arc::new(v);
        if self.0.len() < 12 {
            self.0.push(a.clone());
        }
        a
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn pam_then_ppm_then_eof() {
        let mut s = b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n\x01\x02\x03\x04".to_vec();
        s.extend(b"P6\n# catatan\n2 1\n255\n\x01\x02\x03\x04\x05\x06");
        let mut r = &s[..];
        let a = read_pnm(&mut r).unwrap().unwrap();
        assert_eq!((a.w, a.h, a.opaque, &a.data[..]), (1, 1, false, &[1, 2, 3, 4][..]));
        let b = read_pnm(&mut r).unwrap().unwrap();
        assert_eq!((b.w, b.h, b.opaque, &b.data[..]), (2, 1, true, &[1, 2, 3, 255, 4, 5, 6, 255][..]));
        assert!(read_pnm(&mut r).unwrap().is_none());
    }

    #[test]
    fn absurd_size_is_rejected() {
        let mut r = &b"P6 99999999 99999999 255 "[..];
        assert!(read_pnm(&mut r).is_err());
    }

    #[test]
    fn halve_single_pixel_side() {
        let f = Frame::solid(1, 5, [10, 20, 30, 255]).halve();
        assert_eq!((f.w, f.h, f.data[0]), (1, 2, 10));
    }
}
