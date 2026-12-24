//! Kamera virtual di Linux lewat modul kernel v4l2loopback.
use super::{Choice, cameras};
use anyhow::{Context, Result};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;

pub const VIRTUAL_CAMERA_HELP: &str = "Pasang paket v4l2loopback dari pengelola paket (v4l2loopback-dkms di Ubuntu, Mint, Debian, dan Arch), \
     lalu jalankan: sudo modprobe v4l2loopback exclusive_caps=1 card_label=\"Kamera Zionly\"";

const VIDIOC_QUERYCAP: u32 = 0x8068_5600;
const VIDIOC_S_FMT: u32 = 0xc0d0_5605;
const VIDIOC_S_PARM: u32 = 0xc0cc_5616;

/// Memanggil ioctl V4L2 dengan struktur berupa larik angka 32 bit.
fn v4l2<const N: usize>(f: &File, request: u32, data: &mut [u32; N]) -> std::io::Result<()> {
    // Nomor ioctl memuat ukuran struktur yang ditulis kernel; larik yang lebih kecil berarti memori lain tertimpa.
    assert_eq!((request >> 16 & 0x3fff) as usize, N * 4);
    // SAFETY: `f` terbuka selama pemanggilan, dan `data` berukuran persis seperti yang disebut nomor ioctl.
    let r = unsafe { libc::ioctl(f.as_raw_fd(), request as _, data.as_mut_ptr()) };
    if r < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

fn open_camera(device: &str) -> std::io::Result<File> {
    OpenOptions::new().read(true).write(true).open(device)
}

/// Perangkat v4l2loopback yang bisa diisi gambar.
pub fn virtual_cameras() -> Vec<Choice> {
    let mut all = cameras();
    all.retain(|c| {
        let mut cap = [0u32; 26];
        let known = open_camera(&c.id).and_then(|f| v4l2(&f, VIDIOC_QUERYCAP, &mut cap)).is_ok();
        let driver: Vec<u8> = cap[..4].iter().flat_map(|v| v.to_ne_bytes()).collect();
        known && driver.starts_with(b"v4l2 loopback")
    });
    all
}

/// Mengisi perangkat v4l2loopback. YUYV dipilih karena dikenali semua aplikasi yang memakai kamera.
pub struct CameraWriter {
    file: File,
    width: usize,
    nv12: Vec<u8>,
    yuyv: Vec<u8>,
}

impl CameraWriter {
    pub fn open(device: &str, w: usize, h: usize, fps: u32) -> Result<Self> {
        let file = open_camera(device).with_context(|| format!("{device} tidak bisa dibuka"))?;
        v4l2(&file, VIDIOC_S_FMT, &mut output_format(w as u32, h as u32)).with_context(|| {
            format!("{device} menolak ukuran {w}x{h}. Tutup aplikasi yang sedang memakai kamera virtual, lalu coba lagi")
        })?;
        // Tanpa ini gambar tetap jalan, hanya keterangan fps-nya yang tidak tepat.
        let mut rate = [0u32; 51];
        (rate[0], rate[3], rate[4]) = (2, 1, fps);
        if let Err(e) = v4l2(&file, VIDIOC_S_PARM, &mut rate) {
            log::warn!("{device} tidak menerima {fps} fps: {e}");
        }
        Ok(Self { file, width: w, nv12: vec![0; w * h * 3 / 2], yuyv: vec![0; w * h * 2] })
    }

    pub fn write(&mut self, rgba: &[u8]) -> Result<()> {
        crate::vcam::to_nv12(rgba, self.width, &mut self.nv12);
        pack_yuyv(&self.nv12, self.width, &mut self.yuyv);
        self.file.write_all(&self.yuyv).context("Kamera virtual tidak menerima gambar lagi")
    }
}

/// `v4l2_format` untuk keluaran video YUYV dengan warna BT.709.
fn output_format(w: u32, h: u32) -> [u32; 52] {
    let mut f = [0; 52];
    let pix = [w, h, u32::from_le_bytes(*b"YUYV"), 1, w * 2, w * h * 2, 3];
    f[0] = 2;
    f[2..9].copy_from_slice(&pix);
    f
}

fn pack_yuyv(nv12: &[u8], w: usize, out: &mut [u8]) {
    let (luma, chroma) = nv12.split_at(out.len() / 2);
    for (i, (o, y)) in out.chunks_exact_mut(w * 2).zip(luma.chunks_exact(w)).enumerate() {
        let uv = &chroma[i / 2 * w..][..w];
        for ((o, y), uv) in o.chunks_exact_mut(4).zip(y.chunks_exact(2)).zip(uv.chunks_exact(2)) {
            o.copy_from_slice(&[y[0], uv[0], y[1], uv[1]]);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn camera_frames_follow_the_v4l2_layout() {
        let f = output_format(1280, 720);
        // Letak menurut linux/videodev2.h: jenis di byte 0, isi `pix` mulai byte 8.
        assert_eq!((f[0], f[2], f[3], f[4], f[6], f[7]), (2, 1280, 720, 0x5659_5559, 2560, 1_843_200));
        let nv12 = [1, 2, 3, 4, 5, 6, 7, 8, 100, 200, 110, 210];
        let mut out = [0; 16];
        pack_yuyv(&nv12, 4, &mut out);
        assert_eq!(out, [1, 100, 2, 200, 3, 110, 4, 210, 5, 100, 6, 200, 7, 110, 8, 210]);
    }

    #[test]
    fn ordinary_files_are_not_cameras() {
        let f = tempfile::NamedTempFile::new().unwrap();
        let e = CameraWriter::open(&f.path().to_string_lossy(), 1280, 720, 30).err().unwrap();
        assert!(format!("{e:#}").contains("menolak"), "{e:#}");
    }
}
