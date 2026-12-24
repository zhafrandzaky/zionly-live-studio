//! Kamera virtual di Windows. Windows hanya menerima kamera dari komponen yang terdaftar di sistem, jadi gambar
//! dititipkan ke kamera virtual bawaan OBS Studio lewat memori bersama yang dibacanya.
use super::{Choice, choice};
use anyhow::{Context, Result};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile,
};
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::{PCWSTR, w};

pub const VIRTUAL_CAMERA_HELP: &str = "Pasang OBS Studio (winget install OBSProject.OBSStudio) beserta kamera virtualnya. \
     Zionly memakai kamera itu, dan OBS tidak perlu dibuka.";

const NAME: PCWSTR = w!("OBSVirtualCamVideo");
const FILTER: PCWSTR = w!("CLSID\\{A3FCE0F5-3493-419F-958A-ABA1250EC20B}\\InprocServer32");

// Letak isi memori bersama, dalam byte. Tiga gambar bergantian supaya pembaca tidak melihat gambar setengah jadi.
const WRITTEN: usize = 0;
const READABLE: usize = 4;
const STATE: usize = 8;
const OFFSETS: usize = 12;
const WIDTH: usize = 28;
const HEIGHT: usize = 32;
const INTERVAL: usize = 40;
const HEADER: usize = 96;
const FRAME_HEADER: usize = 32;
const STARTING: u32 = 1;
const READY: u32 = 2;
const STOPPING: u32 = 3;

pub fn virtual_cameras() -> Vec<Choice> {
    // SAFETY: hanya menanyakan keberadaan nilai; tidak ada penunjuk keluaran.
    let found = unsafe { RegGetValueW(HKEY_CLASSES_ROOT, FILTER, PCWSTR::null(), RRF_RT_REG_SZ, None, None, None) };
    if found.is_ok() { vec![choice("obs", "OBS Virtual Camera")] } else { vec![] }
}

/// Mengisi kamera virtual. Pembacanya menyesuaikan ukuran sendiri.
pub struct CameraWriter {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    size: (usize, usize),
    count: u32,
    since: Instant,
}

impl CameraWriter {
    pub fn open(_: &str, w: usize, h: usize, fps: u32) -> Result<Self> {
        Self::create(NAME, w, h, fps)
    }

    fn create(name: PCWSTR, w: usize, h: usize, fps: u32) -> Result<Self> {
        let total = HEADER + 3 * stride(w, h);
        // SAFETY: nama berakhir nol dan hidup selama program; hasilnya diperiksa sebelum dipakai.
        let handle = unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, total as u32, name) }
            .context("Memori kamera virtual tidak bisa dibuat")?;
        // SAFETY: dibaca langsung setelah CreateFileMappingW di thread yang sama.
        let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        // SAFETY: `handle` baru saja dibuat dan sah.
        let view = if taken { Default::default() } else { unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, total) } };
        let me = Self { handle, view, size: (w, h), count: 0, since: Instant::now() };
        anyhow::ensure!(
            !taken,
            "Kamera virtual sedang dipakai OBS Studio. Matikan dulu di sana, atau tutup aplikasi yang memakai kamera itu"
        );
        anyhow::ensure!(!me.view.Value.is_null(), "Memori kamera virtual tidak bisa dibuka");
        for i in 0..3 {
            me.set(OFFSETS + i * 4, (HEADER + i * stride(w, h)) as u32);
        }
        me.set(WIDTH, w as u32);
        me.set(HEIGHT, h as u32);
        // Jarak antar gambar dalam satuan 100 nanodetik, 64 bit.
        me.set(INTERVAL, 10_000_000 / fps.max(1));
        me.set(STATE, STARTING);
        Ok(me)
    }

    fn set(&self, at: usize, value: u32) {
        // SAFETY: `at` selalu di dalam kepala memori bersama, kelipatan empat, dan `view` sah selama `self` hidup.
        unsafe { AtomicU32::from_ptr(self.view.Value.cast::<u8>().add(at).cast()) }.store(value, Ordering::Release);
    }

    pub fn write(&mut self, rgba: &[u8]) -> Result<()> {
        let (w, h) = self.size;
        anyhow::ensure!(rgba.len() == w * h * 4, "ukuran gambar kamera virtual berubah");
        self.count = self.count.wrapping_add(1);
        self.set(WRITTEN, self.count);
        let at = HEADER + (self.count % 3) as usize * stride(w, h);
        // SAFETY: bidang ke-n berada di dalam pemetaan yang dibuat dengan ukuran `HEADER + 3 * stride`,
        // dan hanya penulis ini yang mengubahnya.
        let slot = unsafe { std::slice::from_raw_parts_mut(self.view.Value.cast::<u8>().add(at), FRAME_HEADER + w * h * 3 / 2) };
        slot[..8].copy_from_slice(&(self.since.elapsed().as_nanos() as u64).to_ne_bytes());
        crate::vcam::to_nv12(rgba, w, &mut slot[FRAME_HEADER..]);
        self.set(READABLE, self.count);
        self.set(STATE, READY);
        Ok(())
    }
}

impl Drop for CameraWriter {
    fn drop(&mut self) {
        // SAFETY: keduanya dibuat oleh `create` dan hanya dilepas di sini.
        unsafe {
            if !self.view.Value.is_null() {
                self.set(STATE, STOPPING);
                let _ = UnmapViewOfFile(self.view);
            }
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Jarak antar gambar, dibulatkan ke 32 byte.
fn stride(w: usize, h: usize) -> usize {
    (w * h * 3 / 2 + FRAME_HEADER).next_multiple_of(32)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use windows::Win32::System::Memory::{FILE_MAP_READ, OpenFileMappingW};

    /// Membaca dari sisi lain, seperti yang dilakukan kamera virtual.
    #[test]
    fn a_reader_sees_the_latest_frame() {
        let name = w!("ZionlyUjiKamera");
        let (w, h) = (64, 36);
        let mut c = CameraWriter::create(name, w, h, 30).unwrap();
        assert!(CameraWriter::create(name, w, h, 30).is_err(), "penulis kedua harus ditolak");
        c.write(&[0, 0, 0, 255].repeat(w * h)).unwrap();
        c.write(&[255, 255, 255, 255].repeat(w * h)).unwrap();
        // SAFETY: pemetaan dibuat di atas dan masih hidup sampai akhir tes.
        unsafe {
            let m = OpenFileMappingW(FILE_MAP_READ.0, false, name).unwrap();
            let v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
            let at = |o: usize| v.Value.cast::<u8>().add(o).cast::<u32>().read_volatile();
            assert_eq!([at(STATE), at(READABLE), at(WIDTH), at(HEIGHT)], [READY, 2, 64, 36]);
            let frame = at(OFFSETS + 2 * 4) as usize + FRAME_HEADER;
            assert_eq!(*v.Value.cast::<u8>().add(frame), 235);
            drop(c);
            assert_eq!(at(STATE), STOPPING);
            let _ = UnmapViewOfFile(v);
            let _ = CloseHandle(m);
        }
    }
}
