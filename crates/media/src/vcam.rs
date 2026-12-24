//! Kamera virtual: hasil akhir Zionly tampil sebagai kamera di aplikasi lain.
use crate::engine::{VideoMsg, VideoSinks};
use crate::output::next_id;
use crate::platform::CameraWriter;
use anyhow::Result;
use parking_lot::Mutex;
use rayon::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;
use zionly_domain::model::Orientation;

pub struct VirtualCamera {
    stop: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl VirtualCamera {
    pub fn start(device: String, (w, h): (usize, usize), fps: u32, orientation: Orientation, video: Arc<VideoSinks>) -> Self {
        let (stop, error) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        let (s, e) = (stop.clone(), error.clone());
        let thread = std::thread::Builder::new()
            .name("kamera-virtual".into())
            .spawn(move || {
                let id = next_id();
                let r = run(&device, (w, h), fps, orientation, &video, id, &s);
                video.remove(id);
                if let Err(err) = r {
                    log::warn!("kamera virtual: {err:#}");
                    *e.lock() = Some(format!("{err:#}"));
                }
            })
            .expect("thread kamera virtual");
        Self { stop, error, thread: Some(thread) }
    }

    /// Sebab kamera virtual berhenti sendiri.
    pub fn error(&self) -> Option<String> {
        self.error.lock().clone()
    }
}

impl Drop for VirtualCamera {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Ditunggu supaya perangkatnya sudah lepas saat dibuka lagi dengan ukuran lain.
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(
    device: &str,
    (w, h): (usize, usize),
    fps: u32,
    orientation: Orientation,
    video: &VideoSinks,
    id: u64,
    stop: &AtomicBool,
) -> Result<()> {
    let mut out = CameraWriter::open(device, w, h, fps)?;
    // Hanya gambar terbaru yang berguna bagi penonton kamera, jadi antreannya pendek.
    let (tx, rx) = crossbeam_channel::bounded::<VideoMsg>(2);
    video.add(id, tx, w * h * 4, orientation);
    while !stop.load(Ordering::Relaxed) {
        if let Ok(m) = rx.recv_timeout(Duration::from_millis(50)) {
            out.write(&m.frame)?;
        }
    }
    Ok(())
}

/// RGBA ke NV12 dengan rentang TV BT.709: satu bidang terang, lalu bidang warna setengah ukuran berisi U dan V bergantian.
pub fn to_nv12(rgba: &[u8], w: usize, out: &mut [u8]) {
    let h = rgba.len() / 4 / w;
    let (luma, chroma) = out.split_at_mut(w * h);
    luma.par_chunks_mut(w).zip(rgba.par_chunks(w * 4)).for_each(|(o, row)| {
        for (y, p) in o.iter_mut().zip(row.chunks_exact(4)) {
            *y = ((47 * p[0] as u32 + 157 * p[1] as u32 + 16 * p[2] as u32 + 128) / 256 + 16) as u8;
        }
    });
    chroma.par_chunks_mut(w).zip(rgba.par_chunks(w * 8)).for_each(|(o, rows)| {
        let (a, b) = rows.split_at(w * 4);
        for ((uv, a), b) in o.chunks_exact_mut(2).zip(a.chunks_exact(8)).zip(b.chunks_exact(8)) {
            let sum = |c: usize| a[c] as i32 + a[c + 4] as i32 + b[c] as i32 + b[c + 4] as i32;
            let (r, g, bl) = (sum(0), sum(1), sum(2));
            uv[0] = (((-26 * r - 86 * g + 112 * bl) + 512) / 1024 + 128) as u8;
            uv[1] = (((112 * r - 102 * g - 10 * bl) + 512) / 1024 + 128) as u8;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_colours_become_known_nv12() {
        let near = |got: &[u8], want: [u8; 3]| {
            assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 2), "{got:?} seharusnya {want:?}");
        };
        for (rgb, want) in [
            ([255, 255, 255], [235, 128, 128]),
            ([0, 0, 0], [16, 128, 128]),
            ([255, 0, 0], [63, 102, 240]),
            ([0, 255, 0], [173, 42, 26]),
            ([0, 0, 255], [32, 240, 118]),
        ] {
            let px = [rgb[0], rgb[1], rgb[2], 255].repeat(4 * 2);
            let mut out = vec![0; 4 * 2 * 3 / 2];
            to_nv12(&px, 4, &mut out);
            near(&[out[0], out[8], out[9]], want);
            near(&[out[7], out[10], out[11]], want);
        }
    }
}
