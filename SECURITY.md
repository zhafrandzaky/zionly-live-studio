# Keamanan

## Melaporkan celah

Jangan menulis celah keamanan di Issues, karena semua orang bisa membacanya sebelum diperbaiki.

Kirim lewat [formulir laporan tertutup](https://github.com/zhafrandzaky/zionly-live-studio/security/advisories/new). Hanya Anda dan pengelola yang bisa membacanya. Sertakan:

- versi Zionly dan sistem operasinya
- langkah untuk mengulanginya
- akibatnya bagi pengguna

Jangan sertakan stream key, API key, atau sesi login yang masih berlaku. Bila perbaikannya sudah terbit, laporannya bisa diumumkan bersama nama Anda, kecuali Anda tidak mau disebut.

## Versi yang diperbaiki

Hanya rilis terbaru. Zionly masih di bawah 1.0, jadi versi lama tidak mendapat perbaikan terpisah.

## Yang paling penting dilaporkan

- Stream key, API key, atau sesi login TikTok yang bocor ke log, berkas proyek, laporan perangkat, atau jaringan
- Halaman web, chat, atau berkas proyek yang bisa menjalankan program atau membaca berkas
- Berkas rilis yang berbeda dari kode di tag-nya

## Yang sudah diketahui

- Selama siaran, stream key terlihat di daftar proses komputer itu, karena FFmpeg menerimanya sebagai argumen. Penjelasannya ada di [docs/tiktok.md](docs/tiktok.md).
- Berkas `.exe` belum ditandatangani, jadi SmartScreen memperingatkan.
