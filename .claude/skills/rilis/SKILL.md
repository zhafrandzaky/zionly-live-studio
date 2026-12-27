---
name: rilis
description: Pakai saat membuat arsip Linux, berkas .exe Windows, atau menerbitkan versi baru Zionly Live Studio.
---

# Merilis versi

1. Pastikan alur Periksa di GitHub Actions hijau pada commit yang akan dirilis.
2. Naikkan `version` di `Cargo.toml` dan `pkgver` di `packaging/arch/PKGBUILD`, lalu jalankan `cargo check` supaya `Cargo.lock` ikut berubah.
3. Perbarui status di `docs/fitur.md`, dan ganti judul "Belum dirilis" di `CHANGELOG.md` dengan nomor versinya.
4. Jalankan alur Rilis secara manual di cabang kerja. Di luar `main`, semuanya dibangun tanpa diterbitkan. Unduh hasilnya, lalu buka di Linux dan Windows.
5. Minta persetujuan pemilik repositori. Begitu nomor versi naik di `main`, rilis langsung terbit, terlihat orang lain, dan tidak bisa benar-benar ditarik.
6. Gabungkan pull request-nya ke `main`, lalu pastikan rilisnya terbit beserta kedua paketnya.

Catatan rilis ditulis untuk pengguna: apa yang baru, apa yang diperbaiki, apa yang belum bisa. Tanpa emoji dan tanpa atribusi AI.

Rincian portabilitas ada di `docs/rilis.md`.
