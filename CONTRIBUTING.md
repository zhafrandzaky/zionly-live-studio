# Berkontribusi

Terima kasih sudah mau membantu. Laporan bug, hasil uji di perangkat Anda, terjemahan, gambar, dan kode semuanya berguna.

## Tanpa menulis kode

- **Bug atau usulan:** isi [formulirnya](https://github.com/zhafrandzaky/zionly-live-studio/issues/new/choose). Cari dulu apakah sudah ada yang menulisnya.
- **Hasil uji:** banyak fitur belum pernah dicoba di perangkat sungguhan. Daftarnya ada di [docs/fitur.md](docs/fitur.md) dengan status "Belum diuji", dan urutan mencobanya di [docs/pengujian.md](docs/pengujian.md).
- **Celah keamanan:** jangan lewat Issues. Ikuti [SECURITY.md](SECURITY.md).

## Menyiapkan kode

Butuh Git, [Rust lewat rustup](https://rustup.rs), dan FFmpeg 4.2 ke atas di PATH. Versi Rust yang tepat terpasang sendiri dari `rust-toolchain.toml`. Chrome atau Chromium dibutuhkan untuk tes halaman web.

```sh
git clone https://github.com/zhafrandzaky/zionly-live-studio
cd zionly-live-studio
cargo run
```

Baca dulu:

| Dokumen | Isinya |
| --- | --- |
| [AGENTS.md](AGENTS.md) | Aturan tetap, peta kode, dan gaya kode. Berlaku untuk semua orang |
| [docs/arsitektur.md](docs/arsitektur.md) | Alur gambar, suara, dan keluaran |
| [DESIGN.md](DESIGN.md) | Warna, ukuran, ikon, dan cara menulis di layar |
| [docs/tiktok.md](docs/tiktok.md) | Yang boleh dan tidak boleh dilakukan ke TikTok |

## Mengirim perubahan

1. Untuk perubahan besar, buka usulan fitur dulu supaya arahnya disepakati sebelum Anda bekerja.
2. Fork repositori ini dan buat cabang dari `main`.
3. Kerjakan satu hal per pull request. Perbaikan bug sebaiknya disertai tes yang gagal sebelum diperbaiki.
4. Jalankan pemeriksaannya:

   ```sh
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

5. Tulis perubahannya di [CHANGELOG.md](CHANGELOG.md), bagian "Belum dirilis" di paling atas (buat bila belum ada), dengan bahasa untuk pengguna. Perubahan yang tidak terasa oleh pengguna tidak perlu ditulis.
6. Buka pull request dan isi formulirnya. Perubahan tampilan disertai gambar sebelum dan sesudah.
7. Setelah pemeriksaannya selesai, paket Linux dan Windows dari perubahan Anda bisa diunduh dan [dicoba](docs/pengujian.md#mencoba-pull-request).

Jangan mengubah nomor versi. Nomor itu yang memicu rilis, jadi pengelola yang menaikkannya.

## Aturan yang sering terlewat

- Pakai identitas git Anda sendiri. Anda bertanggung jawab atas semua yang Anda kirim, dengan alat apa pun menulisnya.
- Jangan mencantumkan alat bantu sebagai penulis di kode, dokumen, nama cabang, commit, atau pull request. `Co-Authored-By` hanya untuk orang.
- Tanpa emoji di antarmuka, kode, dokumen, dan commit.
- Gambar dan ikon harus buatan sendiri atau berlisensi bebas yang cocok dengan GPL-3.0. Jangan memakai atau meniru aset TikTok.
- Komentar, dokumen, dan judul commit memakai bahasa Indonesia. Nama di dalam kode memakai bahasa Inggris. Issues boleh ditulis dalam bahasa Inggris.
- Jangan menempelkan stream key, API key, atau nama akun orang lain di Issues, log, maupun tes.

## Lisensi

Zionly berlisensi [GPL-3.0](LICENSE). Dengan mengirim perubahan, Anda setuju perubahan itu dibagikan dengan lisensi yang sama. Hak ciptanya tetap milik Anda.

Dependensi baru harus berlisensi yang cocok dengan GPL-3.0. Daftar yang diterima ada di `about.toml`, dan pemeriksaan otomatis menolak yang lain.

Semua yang ikut serta mengikuti [kode etik](CODE_OF_CONDUCT.md).
