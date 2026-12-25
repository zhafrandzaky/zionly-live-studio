//! Membuka H.264 dari ponsel dengan jeda sekecil mungkin, lewat FFmpeg.
use crate::ffmpeg;
use crate::frame::read_pnm;
use crate::sources::{FIT, Proc, Slot};
use anyhow::{Context, Result};
use std::io::{BufReader, Write};
use std::process::{ChildStdin, Stdio};
use std::sync::Arc;
use std::thread::JoinHandle;

/// Layar ponsel yang sedang mengalir. Datanya Annex B, satu gambar tiap panggilan.
pub(crate) struct Screen {
    slot: Arc<Slot>,
    fps: u32,
    setup: Vec<u8>,
    now: Option<Decoder>,
}

impl Screen {
    pub fn new(slot: &Arc<Slot>, fps: u32) -> Self {
        Self { slot: slot.clone(), fps, setup: vec![], now: None }
    }

    /// Keterangan ukuran (SPS dan PPS). Boleh dikirim berulang.
    pub fn setup(&mut self, data: &[u8]) -> Result<()> {
        if data != self.setup {
            // Ukuran berganti, misalnya ponsel diputar. FFmpeg memaksa semua gambar ke ukuran pertama,
            // jadi tiap ukuran memakai prosesnya sendiri, dan yang lama diselesaikan dulu.
            drop(self.now.take());
            self.now = Some(Decoder::start(&self.slot, self.fps)?);
            self.setup = data.to_vec();
        }
        self.write(data)
    }

    pub fn picture(&mut self, data: &[u8]) -> Result<()> {
        // Penanda awal gambar berikutnya. Tanpa ini FFmpeg menahan tiap gambar sampai gambar sesudahnya tiba.
        const NEXT_PICTURE: [u8; 6] = [0, 0, 0, 1, 9, 0xf0];
        self.write(data)?;
        self.write(&NEXT_PICTURE)
    }

    fn write(&mut self, data: &[u8]) -> Result<()> {
        // Gambar sebelum keterangan ukuran tidak bisa dibuka, jadi dilewati.
        let Some(stdin) = self.now.as_mut().and_then(|d| d.stdin.as_mut()) else { return Ok(()) };
        stdin.write_all(data).context("FFmpeg berhenti membuka gambar ponsel")
    }
}

struct Decoder {
    stdin: Option<ChildStdin>,
    child: Proc,
    reader: Option<JoinHandle<()>>,
}

impl Decoder {
    fn start(slot: &Arc<Slot>, fps: u32) -> Result<Self> {
        let mut c = ffmpeg::ffmpeg();
        c.args(["-f", "h264", "-framerate", &fps.to_string(), "-probesize", "32", "-analyzeduration", "0"]);
        // Bukan `-fflags nobuffer`: itu membuang gambar pertama, padahal gambar berikutnya bergantung padanya.
        c.args(["-flags", "low_delay", "-i", "pipe:0"]);
        c.args(["-vf", FIT, "-pix_fmt", "rgba", "-f", "image2pipe", "-c:v", "pam", "pipe:1"]);
        let mut child = Proc(c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?);
        let stdin = child.0.stdin.take();
        let out = child.0.stdout.take().context("stdout")?;
        let slot = slot.clone();
        let reader = std::thread::spawn(move || {
            let mut r = BufReader::with_capacity(1 << 20, out);
            while let Ok(Some(f)) = read_pnm(&mut r) {
                slot.publish(f);
            }
        });
        Ok(Self { stdin, child, reader: Some(reader) })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // Menutup masukan membuat FFmpeg mengeluarkan gambar terakhir lalu berhenti sendiri.
        self.stdin = None;
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
        let _ = self.child.0.wait();
    }
}
