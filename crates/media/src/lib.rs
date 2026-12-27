//! Mesin gambar dan suara: tangkapan, penggabung, mixer, rekaman, dan siaran.
mod airplay;
pub mod audio;
pub mod backdrop;
pub mod compose;
pub mod effects;
pub mod engine;
pub mod face;
pub mod ffmpeg;
pub mod frame;
mod gift_motifs;
pub mod gifts;
mod h264;
pub mod near;
pub mod output;
pub mod phone;
pub mod platform;
pub mod replay;
pub mod retouch;
pub mod sources;
pub mod text;
pub mod vcam;
mod web;
mod web_sound;
pub mod widgets;

/// Waktu setempat untuk nama berkas, tanpa karakter yang dilarang Windows.
pub fn file_stamp() -> String {
    jiff::Zoned::now().strftime("%Y-%m-%d %H.%M.%S").to_string()
}
