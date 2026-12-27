//! Format data PipeWire ("SPA pod"): kepala berisi panjang dan jenis, lalu isinya, dibulatkan ke delapan bita.

pub const PARAM_FORMAT: u32 = 4;
/// Susunan memori GPU baris demi baris.
pub const LINEAR: u64 = 0;

const ID: u32 = 3;
const INT: u32 = 4;
const LONG: u32 = 5;
const RECTANGLE: u32 = 10;
const FRACTION: u32 = 11;
const OBJECT: u32 = 15;
const CHOICE: u32 = 19;
const OBJECT_FORMAT: u32 = 0x40003;
const OBJECT_BUFFERS: u32 = 0x40004;
const OBJECT_META: u32 = 0x40005;

const MEDIA_TYPE: u32 = 1;
const MEDIA_SUBTYPE: u32 = 2;
const VIDEO_FORMAT: u32 = 0x20001;
const VIDEO_MODIFIER: u32 = 0x20002;
const VIDEO_SIZE: u32 = 0x20003;
const VIDEO_RATE: u32 = 0x20004;
const VIDEO_MAX_RATE: u32 = 0x20005;

const MANDATORY: u32 = 1 << 3;
/// Biarkan kompositor yang memilih satu dari beberapa susunan.
const DONT_FIXATE: u32 = 1 << 4;

const RANGE: u32 = 1;
const ENUM: u32 = 3;
const FLAGS: u32 = 4;

/// Susunan warna yang diterima.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Video {
    pub id: u32,
    pub fourcc: u32,
    pub blue_first: bool,
    pub alpha: bool,
}

const fn video(id: u32, code: &[u8; 4], blue_first: bool, alpha: bool) -> Video {
    Video { id, fourcc: u32::from_le_bytes(*code), blue_first, alpha }
}

/// BGRx, RGBx, BGRA, lalu RGBA.
pub const VIDEO: [Video; 4] =
    [video(8, b"XR24", true, false), video(7, b"XB24", false, false), video(12, b"AR24", true, true), video(11, b"AB24", false, true)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Format {
    pub video: Video,
    pub size: (usize, usize),
    /// Ada bila gambarnya berada di memori GPU.
    pub modifier: Option<u64>,
}

/// Disimpan sebagai `u64` supaya letaknya di memori selalu kelipatan delapan.
pub struct Pod(Vec<u64>);

impl Pod {
    pub fn as_ptr(&self) -> *const u64 {
        self.0.as_ptr()
    }
}

struct Builder(Vec<u8>);

impl Builder {
    fn new(object: u32, param: u32) -> Self {
        let mut b = Self(vec![]);
        b.words(&[0, OBJECT, object, param]);
        b
    }

    fn words(&mut self, w: &[u32]) {
        self.0.extend(w.iter().flat_map(|v| v.to_ne_bytes()));
    }

    fn value(mut self, key: u32, flags: u32, kind: u32, body: &[u8]) -> Self {
        self.words(&[key, flags, body.len() as u32, kind]);
        self.0.extend(body);
        self.0.resize(self.0.len().next_multiple_of(8), 0);
        self
    }

    fn id(self, key: u32, v: u32) -> Self {
        self.value(key, 0, ID, &v.to_ne_bytes())
    }

    fn int(self, key: u32, v: u32) -> Self {
        self.value(key, 0, INT, &v.to_ne_bytes())
    }

    /// Nilai pertama adalah pilihan utama, sisanya daftar atau batasnya.
    fn choice(self, key: u32, flags: u32, how: u32, kind: u32, values: &[Vec<u8>]) -> Self {
        let mut body: Vec<u8> = [how, 0, values[0].len() as u32, kind].iter().flat_map(|v| v.to_ne_bytes()).collect();
        body.extend(values.iter().flatten());
        self.value(key, flags, CHOICE, &body)
    }

    fn done(mut self) -> Pod {
        let len = self.0.len() as u32 - 8;
        self.0[..4].copy_from_slice(&len.to_ne_bytes());
        Pod(self.0.as_chunks::<8>().0.iter().map(|b| u64::from_ne_bytes(*b)).collect())
    }
}

fn pair(a: u32, b: u32) -> Vec<u8> {
    [a.to_ne_bytes(), b.to_ne_bytes()].concat()
}

/// Format yang bisa diterima. Tanpa `modifiers` berarti memori biasa.
pub fn offer(formats: &[u32], modifiers: &[u64], fps: u32) -> Pod {
    let mut b = Builder::new(OBJECT_FORMAT, 3).id(MEDIA_TYPE, 2).id(MEDIA_SUBTYPE, 1);
    b = match formats {
        [one] => b.id(VIDEO_FORMAT, *one),
        [first, ..] => {
            let all: Vec<_> = std::iter::once(first).chain(formats).map(|f| f.to_ne_bytes().to_vec()).collect();
            b.choice(VIDEO_FORMAT, 0, ENUM, ID, &all)
        }
        [] => b,
    };
    b = match modifiers {
        [] => b,
        [one] => b.value(VIDEO_MODIFIER, MANDATORY, LONG, &one.to_ne_bytes()),
        [first, ..] => {
            let all: Vec<_> = std::iter::once(first).chain(modifiers).map(|m| m.to_ne_bytes().to_vec()).collect();
            b.choice(VIDEO_MODIFIER, MANDATORY | DONT_FIXATE, ENUM, LONG, &all)
        }
    };
    b.choice(VIDEO_SIZE, 0, RANGE, RECTANGLE, &[pair(1920, 1080), pair(1, 1), pair(16384, 16384)])
        .choice(VIDEO_RATE, 0, RANGE, FRACTION, &[pair(0, 1), pair(0, 1), pair(1000, 1)])
        .choice(VIDEO_MAX_RATE, 0, RANGE, FRACTION, &[pair(fps, 1), pair(1, 1), pair(fps, 1)])
        .done()
}

/// Jenis memori buffer yang diminta sesudah formatnya disepakati.
pub fn buffers(gpu: bool) -> Pod {
    let types: u32 = if gpu { 1 << 3 } else { 1 << 1 | 1 << 2 };
    let int = |v: u32| v.to_ne_bytes().to_vec();
    Builder::new(OBJECT_BUFFERS, 5)
        .choice(1, 0, RANGE, INT, &[int(4), int(2), int(16)])
        .choice(6, 0, FLAGS, INT, &[int(types), int(types)])
        .done()
}

/// Keterangan tambahan yang diminta ikut di setiap buffer.
pub fn meta(kind: u32, size: u32) -> Pod {
    Builder::new(OBJECT_META, 6).id(1, kind).int(2, size).done()
}

/// Membaca format yang disepakati. `None` bila isinya bukan gambar yang dikenal.
pub fn read_format(pod: &[u8]) -> Option<Format> {
    let word = |b: &[u8], i: usize| Some(u32::from_ne_bytes(*b.get(i..)?.first_chunk()?));
    let (mut video, mut size, mut modifier) = (None, None, None);
    let mut at = 16;
    while let Some(key) = word(pod, at) {
        let (len, mut kind) = (word(pod, at + 8)? as usize, word(pod, at + 12)?);
        let mut body = pod.get(at + 16..at + 16 + len)?;
        // Pilihan berisi satu nilai utama di depan, sesudah kepalanya sendiri.
        if kind == CHOICE {
            kind = word(body, 12)?;
            body = &body[16..];
        }
        match (key, kind) {
            (VIDEO_FORMAT, ID) => video = VIDEO.iter().find(|v| Some(v.id) == word(body, 0)).copied(),
            (VIDEO_SIZE, RECTANGLE) => size = Some((word(body, 0)? as usize, word(body, 4)? as usize)),
            (VIDEO_MODIFIER, LONG) => modifier = Some(u64::from_ne_bytes(*body.first_chunk()?)),
            _ => {}
        }
        at += 16 + len.next_multiple_of(8);
    }
    let size = size.filter(|s| s.0 > 0 && s.1 > 0 && s.0 <= 16384 && s.1 <= 16384)?;
    Some(Format { video: video?, size, modifier })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn bytes(p: &Pod) -> Vec<u8> {
        p.0.iter().flat_map(|v| v.to_ne_bytes()).collect()
    }

    #[test]
    fn reads_back_what_it_offers() {
        for (modifiers, expected) in [(vec![], None), (vec![LINEAR], Some(LINEAR)), (vec![7, 9], Some(7))] {
            let b = bytes(&offer(&[8, 12], &modifiers, 30));
            assert_eq!(b.len(), 8 + u32::from_ne_bytes(*b.first_chunk().unwrap()) as usize);
            assert_eq!(read_format(&b), Some(Format { video: VIDEO[0], size: (1920, 1080), modifier: expected }));
        }
    }

    #[test]
    fn ignores_broken_or_unknown_formats() {
        let b = bytes(&offer(&[8], &[], 30));
        for cut in 0..80 {
            assert_eq!(read_format(&b[..cut]), None, "{cut}");
        }
        assert_eq!(read_format(&bytes(&offer(&[999], &[], 30))), None);
    }
}
