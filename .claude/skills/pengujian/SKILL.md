---
name: pengujian
description: Pakai saat menguji Zionly Live Studio di X11, Wayland, atau Windows, atau saat mencari penyebab kerusakan.
---

# Menguji aplikasi

Langkah uji untuk orang ada di `docs/pengujian.md`. Yang di bawah ini untuk uji tanpa layar.

## Tes otomatis

```sh
cargo test --workspace
```

`crates/media/tests/keluaran.rs` merekam dan menyiarkan sungguhan ke server RTMP lokal, jadi FFmpeg harus terpasang. Tes halaman web dan sambungan TikTok butuh Chrome atau Chromium.

## X11 tanpa layar

```sh
export DISPLAY=:77 XDG_DATA_HOME=/tmp/zionly-uji LIBGL_ALWAYS_SOFTWARE=1
Xvfb :77 -screen 0 1440x900x24 & openbox &
cargo run
```

Klik dengan `xdotool` dan potret dengan `import -window root`. Pakai `XDG_DATA_HOME` terpisah supaya proyek pengguna tidak tersentuh. Butuh kompositor seperti `picom` untuk melihat tembus pandang.

## Wayland tanpa layar

Jalankan sway dengan `WLR_BACKENDS=headless WLR_RENDERER=pixman` di dalam `dbus-run-session`, bersama `pipewire`, `wireplumber`, dan `xdg-desktop-portal`. Portal wlr tidak bisa menangkap dari pixman, jadi untuk uji gambar pakai portal tiruan yang mengembalikan node dari program yang membagikan gambar lewat PipeWire. Uji juga dengan node yang hanya menawarkan memori GPU, seperti niri. Pindahkan jendela utama ke ruang kerja lain (`swaymsg move container to workspace 2`) untuk memastikan jendela mengambang tetap hidup.

Jendela tembus pandang diuji di lebih dari satu kompositor, karena masing-masing menggambar bingkai dan fokusnya sendiri. niri, mutter (`--nested`), dan KWin (`--x11-display`) bisa berjalan di dalam sway atau Xvfb. Periksa saat jendelanya difokuskan dan saat tidak. Untuk Windows ada `packaging/windows/uji-jendela-mengambang.ps1`, yang dijalankan alur Periksa.

## Server RTMP lokal

```sh
ffmpeg -listen 1 -i rtmp://127.0.0.1:1936/live/kunci -c copy terima.flv
```

Isi server `rtmp://127.0.0.1:1936/live` dan key `kunci`. Hentikan perintahnya untuk melihat sambung ulang.

## Melaporkan hasil

Tulis apa yang dijalankan dan apa yang terlihat. Yang tidak dicoba ditulis tidak dicoba, lalu perbarui `docs/fitur.md`.
