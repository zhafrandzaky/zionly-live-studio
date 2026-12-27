//! Mikrofon yang hanya menangkap suara dekat: model Hush memisahkan suara utama dari suara orang
//! lain, lalu gerbang menutup saat yang tersisa terlalu pelan untuk pemakai mikrofon.
//!
//! Gerbangnya perlu karena model menganggap siapa pun yang terdengar sendirian sebagai suara utama.
use crate::audio::{BLOCK, Stereo};
use anyhow::{Context, Result};
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use rten::{Model, ModelOptions, NodeId, RunOptions, ThreadPool};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use std::array::from_fn;
use std::collections::VecDeque;
use std::f32::consts::FRAC_PI_2;
use std::sync::{Arc, LazyLock};

/// Kekuatan suara (dB) terendah yang dibedakan. Batas di sini berarti gerbangnya hampir selalu terbuka.
pub const QUIETEST: f32 = -70.0;

const WINDOW: usize = BLOCK * 2;
/// Model mengenal suara sampai 8 kHz. Lebar tiap titik sama dengan aslinya (50 Hz), jadi suara
/// 48 kHz tidak perlu diturunkan dulu dan nada tingginya tidak hilang.
const KNOWN: usize = 161;
const BINS: usize = BLOCK + 1;
/// Pita frekuensi yang makin lebar ke atas, mengikuti pendengaran manusia.
const BANDS: [usize; 32] = [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 6, 7, 7, 8, 8, 10, 12, 12, 14, 16, 18];
/// Titik terbawah diperbaiki lebih teliti, dengan menggabungkan beberapa potongan terakhir.
const FINE: usize = 64;
const ORDER: usize = 5;
/// Potongan yang dilihat lapisan pertama model.
const PAST: usize = 3;
const STATES: usize = 5;
/// Seberapa lambat rata-rata pembanding mengikuti suara, sama seperti saat model dilatih.
const SLOW: f32 = 0.99;

struct Net {
    model: Model,
    inputs: [NodeId; 2 + STATES],
    outputs: [NodeId; 3 + STATES],
}

static NET: LazyLock<Result<Net>> = LazyLock::new(|| {
    let data = include_bytes!("../../../assets/model/suara-dekat.onnx");
    let model = ModelOptions::with_all_ops().prepack_weights(true).load_static_slice(data).context("model suara dekat")?;
    const STATE: [&str; STATES] = ["enc_0", "erb_dec_0", "df_dec_0", "df_dec_1", "df_dec_2"];
    let names = |fixed: &[&str], end: &str| -> Vec<String> {
        fixed.iter().map(|s| (*s).to_string()).chain(STATE.iter().map(|s| format!("{s}_{end}"))).collect()
    };
    let find = |names: Vec<String>| names.iter().map(|n| model.node_id(n).with_context(|| n.clone())).collect::<Result<Vec<_>>>();
    let inputs = find(names(&["feat_erb", "feat_spec"], "awal"))?;
    let outputs = find(names(&["m", "coefs", "lsnr"], "akhir"))?;
    let wrong = |_| anyhow::anyhow!("susunan model suara dekat tidak dikenali");
    Ok(Net { inputs: inputs.try_into().map_err(wrong)?, outputs: outputs.try_into().map_err(wrong)?, model })
});
/// Satu thread cukup, dan membaginya justru lebih lambat untuk model sekecil ini.
static POOL: LazyLock<Arc<ThreadPool>> = LazyLock::new(|| Arc::new(ThreadPool::with_num_threads(1)));

/// Hasil model untuk satu potongan.
struct Answer {
    bands: [f32; 32],
    /// Pengali untuk tiap potongan terakhir, per titik.
    fine: Vec<[Complex32; ORDER]>,
    /// Perkiraan suara utama dibanding gangguannya (dB).
    clarity: f32,
}

pub struct NearVoice {
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    /// Paruh pertama jendela berikutnya, dan ekor keluaran yang belum dijumlahkan.
    before: [f32; BLOCK],
    tail: [f32; BLOCK],
    band_mean: [f32; 32],
    fine_mean: [f32; FINE],
    bands_seen: VecDeque<[f32; 32]>,
    fine_seen: VecDeque<[Complex32; FINE]>,
    spectra: VecDeque<[Complex32; FINE]>,
    states: [NdTensor<f32, 3>; STATES],
    gate: Gate,
    failed: bool,
}

impl Default for NearVoice {
    fn default() -> Self {
        let mut plan = RealFftPlanner::new();
        // Nilai awal berasal dari cara model dilatih.
        let ramp = |a: f32, b: f32, i: usize, n: usize| a + (b - a) * i as f32 / (n - 1) as f32;
        Self {
            forward: plan.plan_fft_forward(WINDOW),
            inverse: plan.plan_fft_inverse(WINDOW),
            window: (0..WINDOW)
                .map(|i| {
                    let s = (FRAC_PI_2 * (i as f32 + 0.5) / BLOCK as f32).sin();
                    (FRAC_PI_2 * s * s).sin()
                })
                .collect(),
            before: [0.0; BLOCK],
            tail: [0.0; BLOCK],
            band_mean: from_fn(|i| ramp(-60.0, -90.0, i, 32)),
            fine_mean: from_fn(|i| ramp(0.001, 0.0001, i, FINE)),
            bands_seen: VecDeque::from([[0.0; 32]; PAST]),
            fine_seen: VecDeque::from([[Complex32::ZERO; FINE]; PAST]),
            spectra: VecDeque::from([[Complex32::ZERO; FINE]; ORDER]),
            states: from_fn(|_| NdTensor::zeros([1, 1, 256])),
            gate: Gate::default(),
            failed: false,
        }
    }
}

impl NearVoice {
    /// Mengganti satu blok dengan suara dekatnya saja. `limit` adalah suara terpelan (dB) yang
    /// masih dianggap milik pemakai mikrofon. Hasilnya kekuatan suara itu (dB), untuk ditampilkan.
    pub fn run(&mut self, b: &mut [Stereo; BLOCK], limit: f32) -> f32 {
        let mut voice: [f32; BLOCK] = from_fn(|i| (b[i][0] + b[i][1]) * 0.5);
        if !self.failed
            && let Err(e) = self.separate(&mut voice)
        {
            log::error!("suara dekat: {e:#}");
            self.failed = true;
        }
        let level = self.gate.run(&mut voice, limit);
        for (s, v) in b.iter_mut().zip(voice) {
            *s = [v; 2];
        }
        level
    }

    fn separate(&mut self, voice: &mut [f32; BLOCK]) -> Result<()> {
        let mut wave: Vec<f32> = self.before.iter().chain(voice.iter()).zip(&self.window).map(|(s, w)| s * w).collect();
        self.before = *voice;
        let mut spectrum = self.forward.make_output_vec();
        self.forward.process(&mut wave, &mut spectrum)?;
        for s in &mut spectrum {
            *s /= WINDOW as f32;
        }
        slide(&mut self.spectra, from_fn(|i| spectrum[i]));
        self.look(&spectrum);
        let answer = self.ask()?;
        self.apply(&answer, &mut spectrum);

        // Kedua ujungnya selalu nyata. Sisa hitungan membuat FFT menolaknya.
        spectrum[0].im = 0.0;
        spectrum[BINS - 1].im = 0.0;
        self.inverse.process(&mut spectrum, &mut wave)?;
        for (i, out) in voice.iter_mut().enumerate() {
            *out = wave[i] * self.window[i] + self.tail[i];
            self.tail[i] = wave[BLOCK + i] * self.window[BLOCK + i];
        }
        Ok(())
    }

    /// Menyiapkan ciri suara yang dikenal model: kuat tiap pita dan bentuk titik terbawah, keduanya
    /// dibandingkan dengan rata-rata beberapa saat terakhir.
    fn look(&mut self, spectrum: &[Complex32]) {
        let mut start = 0;
        let bands = from_fn(|i| {
            let part = &spectrum[start..start + BANDS[i]];
            start += BANDS[i];
            let power = part.iter().map(|s| s.norm_sqr()).sum::<f32>() / part.len() as f32;
            let db = (power + 1e-10).log10() * 10.0;
            self.band_mean[i] = db * (1.0 - SLOW) + self.band_mean[i] * SLOW;
            (db - self.band_mean[i]) / 40.0
        });
        let fine = from_fn(|i| {
            self.fine_mean[i] = spectrum[i].norm() * (1.0 - SLOW) + self.fine_mean[i] * SLOW;
            // Mikrofon yang lama senyap membuat rata-ratanya nol.
            spectrum[i] / self.fine_mean[i].max(1e-12).sqrt()
        });
        slide(&mut self.bands_seen, bands);
        slide(&mut self.fine_seen, fine);
    }

    fn ask(&mut self) -> Result<Answer> {
        let net = NET.as_ref().map_err(|e| anyhow::anyhow!("{e:#}"))?;
        let bands = NdTensor::from_data([1, 1, PAST, 32], self.bands_seen.iter().flatten().copied().collect::<Vec<_>>());
        let part = |pick: fn(&Complex32) -> f32| self.fine_seen.iter().flatten().map(pick);
        let fine = NdTensor::from_data([1, 2, PAST, FINE], part(|c| c.re).chain(part(|c| c.im)).collect::<Vec<_>>());
        let mut inputs = vec![(net.inputs[0], bands.view().into()), (net.inputs[1], fine.view().into())];
        inputs.extend(net.inputs[2..].iter().zip(&self.states).map(|(id, s)| (*id, s.view().into())));
        let options = RunOptions::default().with_thread_pool(Some(POOL.clone()));
        let [bands, fine, clarity, states @ ..] = net.model.run_n(inputs, net.outputs, Some(options))?;
        let states: [_; STATES] = states;
        for (state, new) in self.states.iter_mut().zip(states) {
            *state = new.try_into()?;
        }
        let bands: NdTensor<f32, 4> = bands.try_into()?;
        let fine: NdTensor<f32, 4> = fine.try_into()?;
        let clarity: NdTensor<f32, 3> = clarity.try_into()?;
        Ok(Answer {
            bands: from_fn(|i| bands[[0, 0, 0, i]]),
            fine: (0..FINE).map(|f| from_fn(|o| Complex32::new(fine[[0, 0, f, o * 2]], fine[[0, 0, f, o * 2 + 1]]))).collect(),
            clarity: clarity[[0, 0, 0]],
        })
    }

    fn apply(&self, answer: &Answer, spectrum: &mut [Complex32]) {
        /// Di bawah ini model yakin tidak ada suara utama.
        const NOTHING: f32 = -15.0;
        if answer.clarity < NOTHING {
            spectrum.fill(Complex32::ZERO);
            return;
        }
        let mut start = 0;
        for (n, gain) in BANDS.iter().zip(answer.bands) {
            for s in &mut spectrum[start..start + n] {
                *s *= gain;
            }
            start += n;
        }
        // Di atas 8 kHz mengikuti pita teratas yang dikenal, supaya desis huruf s tetap ada.
        let top = answer.bands[26..].iter().sum::<f32>() / 6.0;
        for s in &mut spectrum[KNOWN..] {
            *s *= top;
        }
        for (i, s) in spectrum[..FINE].iter_mut().enumerate() {
            *s = self.spectra.iter().zip(answer.fine[i]).map(|(past, by)| past[i] * by).sum();
        }
    }
}

fn slide<T>(list: &mut VecDeque<T>, new: T) {
    list.pop_front();
    list.push_back(new);
}

/// Gerbang yang menutup saat suara lebih pelan dari batasnya.
struct Gate {
    /// Suara ditahan satu blok supaya gerbang sudah terbuka saat awal kata tiba.
    held: [f32; BLOCK],
    level: f32,
    open_for: usize,
    gain: f32,
}

impl Default for Gate {
    fn default() -> Self {
        Self { held: [0.0; BLOCK], level: QUIETEST, open_for: 0, gain: 0.0 }
    }
}

impl Gate {
    /// Tetap terbuka selama jeda antar kata (blok).
    const HOLD: usize = 30;

    fn run(&mut self, b: &mut [f32; BLOCK], limit: f32) -> f32 {
        let power = b.iter().map(|s| s * s).sum::<f32>() / BLOCK as f32;
        let now = 10.0 * (power + 1e-10).log10();
        self.level = now.max(self.level - 1.0).max(QUIETEST);
        if now >= limit {
            self.open_for = Self::HOLD;
        } else {
            self.open_for = self.open_for.saturating_sub(1);
        }
        std::mem::swap(&mut self.held, b);
        // Membuka dalam 10 ms dan menutup dalam 100 ms, supaya tidak terdengar bunyi klik.
        let (goal, step) = if self.open_for > 0 { (1.0, 1.0 / BLOCK as f32) } else { (0.0, 0.1 / BLOCK as f32) };
        for s in b {
            self.gain += (goal - self.gain).clamp(-step, step);
            *s *= self.gain;
        }
        self.level
    }
}

/// Batas gerbang dari kekuatan suara (dB) yang tercatat selama pengguna berbicara biasa.
/// `None` bila tidak ada suara yang cukup keras untuk diukur.
pub fn limit_for(levels: &[f32]) -> Option<f32> {
    /// Suku kata yang pelan masih terdengar, sedangkan suara dari jauh biasanya lebih rendah lagi.
    const MARGIN: f32 = 14.0;
    let mut sorted = levels.to_vec();
    sorted.sort_by(f32::total_cmp);
    let loud = *sorted.get(sorted.len() * 8 / 10)?;
    (loud > -50.0).then(|| (loud - MARGIN).round())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Blok ke-`n` dari nada sederhana sekuat `loud`.
    fn tone(n: usize, loud: f32) -> [f32; BLOCK] {
        from_fn(|i| ((n * BLOCK + i) as f32 * 0.03).sin() * loud)
    }

    fn power(b: &[f32]) -> f32 {
        b.iter().map(|s| s * s).sum::<f32>()
    }

    #[test]
    fn gate_passes_near_voice_and_drops_far_voice() {
        let mut gate = Gate::default();
        let mut last = |loud: f32| {
            let mut b = [0.0; BLOCK];
            for n in 0..60 {
                b = tone(n, loud);
                gate.run(&mut b, -30.0);
            }
            power(&b)
        };
        assert!((last(0.2) - power(&tone(58, 0.2))).abs() < 0.01);
        assert_eq!(last(0.01), 0.0);
    }

    #[test]
    fn gate_stays_open_between_words() {
        let mut gate = Gate::default();
        for n in 0..10 {
            gate.run(&mut tone(n, 0.2), -30.0);
        }
        for n in 0..20 {
            gate.run(&mut tone(n, 0.01), -30.0);
        }
        assert_eq!(gate.gain, 1.0);
    }

    #[test]
    fn limit_sits_below_normal_speech() {
        let levels: Vec<f32> = (0..100).map(|i| if i % 3 == 0 { -45.0 } else { -25.0 }).collect();
        assert_eq!(limit_for(&levels), Some(-39.0));
        assert_eq!(limit_for(&[-65.0; 50]), None);
        assert_eq!(limit_for(&[]), None);
    }

    /// Ucapan sungguhan, dinaikkan ke 48 kHz. Nada buatan tidak dikenali model sebagai suara orang.
    fn speech() -> Vec<f32> {
        let raw = include_bytes!("../testdata/suara.pcm");
        let low: Vec<f32> = raw.as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0).collect();
        low.windows(2).flat_map(|w| [0.0, 1.0, 2.0].map(|t| w[0] + (w[1] - w[0]) * t / 3.0)).collect()
    }

    #[test]
    fn voice_stays_and_noise_goes() {
        let speech = speech();
        let blocks = speech.len() / BLOCK;
        let mut near = NearVoice::default();
        let mut seed = 1u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            ((seed >> 16) as f32 / 65536.0 - 0.5) * 0.02
        };
        let (mut spoken, mut heard, mut quiet, mut left) = (0.0, 0.0, 0.0, 0.0);
        for n in 0..blocks + 100 {
            let mut b: [Stereo; BLOCK] = from_fn(|i| [speech.get(n * BLOCK + i).copied().unwrap_or(0.0) + noise(); 2]);
            let raw = power(&b.map(|s| s[0]));
            near.run(&mut b, QUIETEST);
            let after = power(&b.map(|s| s[0]));
            if n < blocks {
                (spoken, heard) = (spoken + raw, heard + after);
            } else if n > blocks + 50 {
                (quiet, left) = (quiet + raw, left + after);
            }
        }
        assert!(!near.failed);
        assert!((0.7..1.1).contains(&(heard / spoken)), "suara: {spoken} -> {heard}");
        assert!(left < quiet * 0.02, "bising: {quiet} -> {left}");
    }
}
