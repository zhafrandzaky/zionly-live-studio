//! Sambungan tidak resmi ke TikTok. Dipisah dari bagian lain supaya mudah diganti atau dilepas.
//!
//! TikTok tidak menyediakan API publik untuk LIVE, sehingga modul ini bisa berhenti bekerja
//! kapan saja saat TikTok mengubah halamannya.
pub mod credentials;
mod euler_feed;
pub mod feed;
pub mod live_form;
pub mod moderation;
mod page_feed;
mod wire;
