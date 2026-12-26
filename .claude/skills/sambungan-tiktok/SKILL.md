---
name: sambungan-tiktok
description: Pakai saat mengubah chat LIVE, gift, angka penonton, pengambilan stream key, judul dan topik LIVE, atau bisukan, blokir, dan moderator.
---

# Sambungan TikTok

Baca `docs/tiktok.md` dulu. Semua kodenya tinggal di `crates/tiktok` dan hanya mengisi `Feed`.

## Yang tidak boleh dilakukan

- Mengaku sebagai aplikasi TikTok, misalnya memanggil alamat internal dengan `aid` milik LIVE Studio.
- Menyamarkan otomasi, menyelesaikan atau melewati captcha, atau mengakali syarat akses LIVE.
- Meminta kata sandi TikTok di jendela Zionly. Login hanya di halaman TikTok yang asli.
- Mencatat stream key, cookie, API key, atau isi jawaban TikTok.
- Menyalin kode berlisensi AGPL atau yang tidak jelas lisensinya.

## Menambah cara baca baru

1. Buat modul baru di samping `page_feed.rs` dan `euler_feed.rs`.
2. Ubah pesannya menjadi `LiveEvent`, lalu panggil `Feed::apply(event, waktu, false)`.
3. Tambah varian `Source` di `feed.rs` dan `FeedKind` di `domain`.
4. Jelaskan di antarmuka siapa yang menerima data pengguna.

## Judul dan topik

`live_form.js` berjalan di halaman TikTok yang terlihat dan hanya mengisi yang diminta pengguna. Jangan menambah daftar topik tetap, jangan menekan tombol mulai LIVE, dan laporkan "terisi" hanya setelah nilainya dibaca ulang. Halaman tiruannya ada di `crates/tiktok/tests/formulir-live.html`.

## Bisukan, blokir, dan moderator

`moderation.js` menekan tombol di halaman resmi, satu tindakan untuk satu klik pengguna. Saat mengubahnya:

- Jangan menekan apa pun sebelum nama akun di kartu itu cocok. Nama tampilan bisa kembar.
- Jangan menganggap tulisan di daftar komentar sebagai jawaban TikTok.
- Laporkan berhasil hanya bila halamannya memperlihatkan hasilnya.
- Jangan menambah tindakan massal, tindakan otomatis, atau daftar lama bisu buatan sendiri.

Halaman tiruannya ada di `crates/tiktok/tests/halaman-moderasi.html`. Profil login hanya bisa dipakai satu peramban, jadi semuanya lewat `credentials::Session`.

## Aturan gift

- Nama, nilai koin, dan jumlah diambil dari kejadian aslinya. Jangan ditebak.
- Gift beruntun digabung lewat `streak` dan hanya dihitung sekali saat `finished`.

## Uji

`testdata/push_frame.b64` dibuat dari definisi pesan, bukan dari LIVE orang. Sebelum menulis "Diuji" di `docs/fitur.md`, coba pada LIVE nyata milik penguji sendiri. Kejadian dari menu uji selalu ditandai `test` dan tidak mengubah hitungan.
