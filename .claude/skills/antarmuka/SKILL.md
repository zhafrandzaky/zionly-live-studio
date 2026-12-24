---
name: antarmuka
description: Pakai saat mengubah tampilan, dialog, panel, atau tulisan di Zionly Live Studio (egui).
---

# Mengubah antarmuka

Baca `DESIGN.md` dulu. Warna, huruf, dan ukuran hanya diambil dari `crates/app/src/theme.rs`.

## Letak kode

| Bagian | Berkas |
| --- | --- |
| Susunan layar, bilah atas, pintasan, simpan otomatis | `app.rs` |
| Adegan dan sumber | `sidebar.rs` |
| Kanvas, pegangan, potong, garis bantu | `preview.rs` |
| Panel pengaturan sumber | `props.rs` |
| Mixer | `mixer.rs` |
| Chat, gift, jendela mengambang | `live_panel.rs` |
| Semua dialog dan panduan awal | `dialogs.rs` |
| Ikon dan tombol | `icons.rs` |

## Aturan egui yang sering terlewat

- Antarmuka bekerja pada salinan `Project`. Ubah `p`, jangan `engine.project`. `after_frame` menulisnya bila berubah.
- Jangan memegang `lock()` saat menggambar bagian lain yang mengunci data yang sama.
- Baris berisi isian dan tombol: pakai tata letak kanan ke kiri, tombol dulu, lalu isian selebar sisanya. Menebak lebar tombol membuat panel melebar.
- `Layout::right_to_left(Align::Center)` memakan seluruh tinggi yang tersisa. Di dialog pakai `buttons()`, yang tingginya tetap.
- Ukuran dari `available_width() - x` harus dibatasi dengan `.max(..)`. Pengelola jendela petak bisa memberi jendela yang sangat sempit.
- `widgets.inactive.bg_fill` dipakai rel slider dan kotak centang, sedangkan tombol memakai `weak_bg_fill`.
- Dialog baru: tambah varian `Dialog`, tangani di `show`, dan tutup dengan `Next::Close`.

## Tulisan

Bahasa Indonesia sehari-hari, "Anda", kalimat pendek. Tombol memakai kata kerja. Kesalahan menyebut langkah berikutnya. Tanpa emoji dan tanpa istilah dalam kode seperti "sink" atau "slot".

## Selesai bila

- Dilihat langsung pada 1040x660 dan 1440x900, dalam mode potret, lanskap, dan dual.
- Keadaan kosong, memuat, gagal, dan teks panjang sudah dicoba.
- Setiap tombol ikon punya keterangan dan fokus papan ketiknya terlihat.
