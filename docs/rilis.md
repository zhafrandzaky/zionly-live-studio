# Membangun dan merilis

## Linux

`packaging/linux/bangun.sh` membuat `dist/zionly-live-studio-<versi>-linux-x86_64.tar.gz`. Skrip ini memakai `cargo-zigbuild` untuk menargetkan glibc 2.28, jadi hasilnya sama dari distro mana pun dibangun.

Berkas hasilnya hanya terhubung ke glibc. X11, Wayland, OpenGL, PipeWire, dan xkbcommon dimuat saat berjalan, dan semuanya sudah ada di setiap desktop. FFmpeg dan peramban dipanggil sebagai program terpisah.

Setelah mengubah dependensi, periksa:

```sh
objdump -p zionly-live-studio | grep NEEDED
objdump -T zionly-live-studio | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1
```

Pustaka baru di daftar pertama, atau versi di atas 2.28 di daftar kedua, berarti ada distro yang tertinggal.

`packaging/arch/PKGBUILD` membangun paket untuk Arch dan turunannya.

## Windows

```sh
cargo build --release
```

Dari Linux: `rustup target add x86_64-pc-windows-gnu`, pasang mingw-w64, lalu `cargo build --release --target x86_64-pc-windows-gnu`. Hasilnya satu `.exe` tanpa DLL tambahan. Berkasnya belum ditandatangani, jadi SmartScreen memperingatkan pengguna.

## GitHub Actions

- **Periksa** berjalan di setiap push ke `main` dan setiap pull request: format, clippy, lisensi dependensi, catatan rilis, dan tes di Linux dan Windows. Artifacts-nya berisi `.exe`, dan di pull request juga arsip Linux. Cara mencobanya ada di [pengujian.md](pengujian.md#mencoba-pull-request).
- **Paket** dijalankan manual dari tab Actions, dan otomatis saat rilis. Isinya membangun arsip Linux, lalu membuka aplikasinya di sembilan distro.
- **Rilis** berjalan di setiap push ke `main`, tetapi langsung berhenti bila nomor versi di `Cargo.toml` tidak naik. Bila naik, ia menjalankan Periksa dan Paket, membangun paket Windows, lalu membuat tag `v<versi>` dan menerbitkan rilisnya. Satu saja yang gagal, tidak ada yang terbit.

## Nomor versi

Nomornya terdiri dari tiga angka, misalnya 0.6.0:

- **Angka terakhir** naik untuk perbaikan bug: 0.6.0 menjadi 0.6.1.
- **Angka tengah** naik untuk fitur baru, dan angka terakhir kembali ke nol: 0.6.1 menjadi 0.7.0.
- **1.0.0** dipakai saat pemilik repositori menganggap Zionly sudah stabil.

Nomornya tidak naik sendiri saat pull request digabungkan. Beberapa perbaikan bisa dikumpulkan di "Belum dirilis" dulu, lalu diterbitkan bersama dengan satu kenaikan nomor.

## Menerbitkan versi

Sebelum nomornya dinaikkan di `main`, pemilik repositori mencoba hasil bangunannya dan menyetujuinya. Rilis yang sudah terbit terlihat orang lain dan tidak bisa benar-benar ditarik.

1. Ganti `version` di `Cargo.toml` dan `pkgver` di `packaging/arch/PKGBUILD`, lalu jalankan `cargo check` supaya `Cargo.lock` ikut berubah.
2. Di `CHANGELOG.md`, ganti judul "Belum dirilis" dengan nomor versinya. Isinya menjadi catatan rilis. `packaging/catatan-rilis.sh` menampilkan hasilnya dan memeriksa nomornya.
3. Kirim sebagai pull request, lalu gabungkan ke `main` setelah semua pemeriksaannya lulus. Rilis terbit sendiri setelah semua uji lulus.

Bila gagal karena gangguan sesaat, tekan **Re-run failed jobs**. Bila perlu perbaikan, gabungkan perbaikannya, lalu jalankan alur Rilis secara manual di `main`. Dijalankan manual di cabang lain, alur ini membangun semuanya tanpa menerbitkan.

Aplikasi yang sudah terpasang membaca rilis terbaru dari GitHub (`crates/app/src/update.rs`). Akhiran nama paket, `-linux-x86_64.tar.gz` dan `-windows-x86_64.zip`, dipakai untuk memilih unduhannya, jadi jangan diubah sendiri-sendiri.

## Lisensi di dalam paket

`packaging/lisensi/kumpulkan.sh` mengumpulkan lisensi semua pustaka Rust ke `LISENSI-KOMPONEN.txt` memakai `cargo-about`. Skrip ini gagal bila ada lisensi di luar daftar `about.toml`. Sebelum menambah lisensi ke daftar itu, pastikan cocok dengan GPL-3.0.
