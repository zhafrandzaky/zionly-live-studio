---
name: ikon-dan-gift
description: Pakai saat menambah atau memperbaiki ikon kontrol, gambar gift, atau logo Zionly.
---

# Ikon dan gambar gift

Semua gambar dibuat dari nol. Jangan membuka, menjiplak, atau memakai gambar gift, ikon, maupun animasi TikTok sebagai acuan. Acuannya hanya arti namanya dan benda sehari-hari.

## Ikon kontrol (`assets/icons`)

- `viewBox="0 0 24 24"`, garis putih 1,8, ujung dan sambungan bulat, tanpa isian kecuali titik kecil.
- Sisakan tepi 2 sampai 3 satuan. Harus terbaca pada 17 piksel.
- Daftarkan di makro `icons!` dalam `crates/app/src/icons.rs`. Tes `every_icon_draws` memeriksanya.

## Gambar gift (`assets/gifts`)

Setiap berkas SVG adalah satu benda. `nama.txt` di folder yang sama menghubungkan kata di dalam nama gift dengan benda itu, jadi "Rose Bear" otomatis menjadi beruang dengan mawar kecil di sudutnya.

Gaya gambar:

- `viewBox="0 0 64 64"`. Bentuk utama mengisi sekitar 52 satuan, tidak menyentuh tepi, dan dikenali pada 24 piksel.
- Cahaya selalu dari kiri atas. Isian memakai gradasi dari warna terang ke warna dasar lalu ke warna gelap keunguan, ditambah tepi terang di kiri atas, tepi gelap di kanan bawah, dan satu kilau putih. Salin susunan `defs` dari gambar yang mirip, misalnya `apple.svg` untuk benda bulat atau `bear.svg` untuk wajah.
- Bayangan lembut di dasar memakai `radialGradient` yang sama di semua berkas.
- Tanpa teks. Hindari warna yang menyatu dengan latar `#232C33`.

Menambah gift:

1. Bila bendanya sudah ada, cukup tambahkan katanya di `nama.txt`. Penjelasan formatnya ada di awal berkas itu.
2. Bila belum ada, buat SVG baru, tambahkan namanya (urut abjad) di `crates/media/src/gift_motifs.rs`, lalu di `nama.txt`.
3. Tambahkan nama giftnya ke `crates/media/tests/data/nama-gift.txt` supaya ikut diperiksa.

Gift bernama merek, logo, maskot, tokoh, atau orang ditulis di baris `netral` dan memakai `gift.svg`. Nama aslinya selalu ditampilkan, dan tidak pernah dipetakan ke gift lain.

## Masker wajah (`assets/masks`)

- `viewBox="0 0 400 400"`: lebar wajah 160, titik tengah kedua mata tepat di (200,200), garis bibir di sekitar y 268.
- Avatar terdiri dari lima berkas: `kepala`, `mata`, `kedip`, `mulut`, dan `buka`. Semuanya memakai kanvas yang sama.
- Daftarkan di `Mask` (`crates/domain/src/model.rs`) dan `parts` (`crates/media/src/retouch.rs`).
- Lihat hasilnya: `cargo run -p zionly-media --example lihat_wajah -- foto.png folder`. Pakai gambar wajah buatan atau foto sendiri.

## Periksa

```sh
cargo test -p zionly-media gifts
cargo run -p zionly-media --example lembar_gift -- /tmp/lembar   # lalu buka /tmp/lembar/index.html
cargo test -p zionly-live-studio icons
```

Lalu buka aplikasi dan kirim gift dengan nama itu dari panel LIVE, ikon pengaturan chat, bagian Coba alert.
