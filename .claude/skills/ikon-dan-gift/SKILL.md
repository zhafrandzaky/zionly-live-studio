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

- `viewBox="0 0 64 64"`, dua sampai lima bidang warna, tanpa garis tepi, tanpa teks.
- Bentuk utama mengisi sekitar 52 satuan dan harus dikenali pada 32 piksel.
- Hindari warna yang menyatu dengan latar `#232C33`.
- Daftarkan di `ICONS` dalam `crates/media/src/gifts.rs`: nama Inggris dan Indonesia, huruf kecil, tanpa spasi dan tanda baca.
- Tambahkan namanya ke bagian "Gambar gift" di `docs/fitur.md`.

Gift bernama merek, logo, maskot, tokoh, atau orang tidak diberi gambar. Biarkan memakai `gift.svg`. Nama aslinya selalu ditampilkan, dan tidak pernah dipetakan ke gift lain.

## Periksa

```sh
cargo test -p zionly-media gifts
cargo test -p zionly-live-studio icons
```

Lalu buka aplikasi dan kirim kejadian uji dari panel LIVE, menu Lainnya.
