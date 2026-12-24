# Membangun dan merilis

## Linux

`packaging/linux/bangun.sh` membuat `dist/zionly-live-studio-<versi>-linux-x86_64.tar.gz`. Skrip ini memakai `cargo-zigbuild` untuk menargetkan glibc 2.28, jadi hasilnya sama dari distro mana pun dibangun.

Berkas hasilnya hanya terhubung ke glibc. X11, Wayland, OpenGL, dan xkbcommon dimuat saat berjalan, dan semuanya sudah ada di setiap desktop. FFmpeg, GStreamer, dan peramban dipanggil sebagai program terpisah.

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

- **Periksa** berjalan di setiap push: format, clippy, tes di Linux dan Windows. Artifacts-nya berisi `.exe`.
- **Paket** dijalankan manual dari tab Actions, dan otomatis saat rilis. Isinya membangun arsip Linux, lalu membuka aplikasinya di sembilan distro.
- **Rilis** berjalan saat tag `v*` di-push dan membuat draf rilis.
