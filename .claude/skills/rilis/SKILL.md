---
name: rilis
description: Pakai saat membuat arsip Linux, berkas .exe Windows, atau menerbitkan versi baru Zionly Live Studio.
---

# Merilis versi

1. Pastikan alur Periksa di GitHub Actions hijau pada commit yang akan dirilis.
2. Naikkan `version` di `Cargo.toml` dan `pkgver` di `packaging/arch/PKGBUILD`, lalu jalankan `cargo check` supaya `Cargo.lock` ikut berubah.
3. Perbarui status di `docs/fitur.md`.
4. Minta persetujuan pemilik repositori. Rilis terlihat orang lain dan tidak bisa benar-benar ditarik.
5. Buat tag `v<versi>` dan push. Alur Rilis membangun arsip Linux, `.exe`, dan draf rilis.
6. Unduh dari draf, buka di Linux dan Windows, baru terbitkan.

Catatan rilis ditulis untuk pengguna: apa yang baru, apa yang diperbaiki, apa yang belum bisa. Tanpa emoji dan tanpa atribusi AI.

Rincian portabilitas ada di `docs/rilis.md`.
