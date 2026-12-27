# Menguji di komputer sendiri

Urutan ini memakan waktu sekitar sepuluh menit. Bila ada yang gagal, tekan **Salin laporan perangkat** di Pengaturan dan kirim bersama `aplikasi.log`.

## CachyOS dan Linux lain

```sh
sudo pacman -S --needed ffmpeg
tar xf zionly-live-studio-*-linux-x86_64.tar.gz
cd zionly-live-studio-*/ && ./pasang.sh
~/.local/bin/zionly-live-studio --periksa
```

Untuk distro lain, nama paketnya ada di [README](../README.md).

## Windows

```bat
winget install Gyan.FFmpeg
```

Tutup dan buka lagi Terminal, ekstrak paket Windows, lalu buka `zionly-live-studio.exe`.

## Yang perlu dicoba

1. **Panduan awal.** Pilih Dual dan Main game. Pilih kamera dan mikrofon, lalu jalankan uji performa.
2. **Gambar.** Kamera dan layar muncul di kedua kanvas. Di Wayland, dialog sistem meminta memilih layar.
3. **Sunting.** Pindah, ubah ukuran, putar, dan potong (Ctrl sambil menarik sisi) sebuah sumber. Tekan Ctrl+Z.
4. **Suara.** Level mikrofon bergerak saat bicara, dan level Suara komputer bergerak saat memutar musik. Colok headphone, pilih di kotak Dengarkan di, lalu tekan ikon headphone di kanal Mikrofon: suara Anda terdengar di headphone. Geser volumenya: yang berubah hanya yang Anda dengar. Cabut headphone, tunggu, lalu colok lagi: suaranya kembali sendiri. Ulangi dengan mikrofon dari headset yang sama. Rekam sebentar dan pastikan suaranya tidak dobel. Di Pengaturan audio mikrofon, pilih Hanya suara dekat, tekan Ukur suara saya, lalu bicara. Minta orang lain bicara dari jarak dua meter saat Anda diam: level Mikrofon harus tetap nol.
5. **Overlay dari tautan.** Tambah sumber Halaman web, tempel tautan overlay (misalnya dari Saweria), lalu kirim donasi uji dari situsnya. Gambar dan suaranya muncul, levelnya bergerak di kanalnya sendiri, dan tombol bisunya bekerja.
6. **Gift.** Di panel LIVE, buka ikon pengaturan chat. Di bagian Coba alert, tulis nama gift lalu tekan Kirim. Alert, kotak chat, dan panel menampilkan gambar dan nama gift itu.
7. **Jendela mengambang.** Tekan ikon jendela di panel LIVE, geser, lalu ubah latarnya lewat Atur. Latarnya harus tembus pandang dan chat tetap terbaca, baik saat jendela itu baru diklik maupun saat Anda memakai jendela lain. Menu Atur harus menutup saat Anda klik di luarnya. Di niri, bila latarnya terisi warna fokus, aktifkan `prefer-no-csd` di pengaturan niri lalu buka ulang Zionly. Buka game layar penuh: chat di jendela itu harus tetap berjalan.
8. **Rekam.** Rekam 30 detik, hentikan, lalu putar hasilnya di folder Zionly.
9. **Latar dan wajah.** Di pengaturan kamera, coba Latar kamera lalu Efek wajah. Masker harus mengikuti kepala.
10. **Efek dinamis.** Tekan Ctrl+Alt+F untuk memperbesar kamera, lalu tekan lagi untuk kembali.
11. **Putar ulang.** Nyalakan di Pengaturan, tunggu satu menit, lalu tekan Ulang.
12. **Ponsel Android**, bila ada. Pasang `adb`, aktifkan Debugging USB di ponsel, sambungkan kabel, tekan Izinkan di ponsel, lalu tambahkan sumber Ponsel Android. Setelah gambarnya muncul, tekan Lepas kabel, lanjut lewat Wi-Fi, lalu cabut kabelnya.
13. **iPhone**, bila ada. Pasang UxPlay, tambahkan sumber iPhone, lalu di iPhone buka Pusat Kontrol, Pencerminan Layar, dan pilih nama yang tertulis di Pengaturan sumber. Putar iPhone ke samping: gambarnya harus ikut berputar.
14. **Kamera virtual**, bila perlu. Nyalakan lewat ikon kamera di atas pratinjau, lalu pilih kameranya di aplikasi lain.
15. **LIVE.** Bila akun punya akses, tekan Mulai LIVE, isi judul, lalu tekan Buka TikTok. Periksa apakah judul terisi dan daftar topik muncul, lalu mulai LIVE dan sambungkan chat. Ini bagian yang paling perlu dicoba, karena belum pernah diuji dengan TikTok sungguhan.
16. **Atur penonton.** Selama LIVE dan chat tersambung, minta teman berkomentar dari akun lain. Klik komentarnya, pilih Bisukan, login sekali, lalu pilih lamanya di dropdown yang terbuka di menu itu. Pastikan komentar tidak tergeser. Periksa di ponsel teman itu bahwa ia tidak bisa berkomentar, lalu batalkan lewat ikon Kelola penonton. Ulangi untuk Jadikan moderator dan Blokir.

## Mencoba pull request

Setiap pull request menghasilkan paket yang bisa dicoba sebelum digabungkan.

**Periksa kodenya dulu bila berasal dari orang lain.** Lulus uji otomatis berarti programnya berjalan, bukan berarti aman. Program yang Anda buka bisa membaca semua berkas Anda, termasuk sesi login. Buka tab **Files changed**, dan perhatikan terutama:

- `build.rs`, `Cargo.toml`, `Cargo.lock`, dan `.cargo/`: kode atau dependensi baru yang ikut dijalankan
- `.github/` dan `packaging/`: perubahan pada cara paketnya dibuat
- alamat internet baru, dan kode yang membaca berkas atau menjalankan program lain
- berkas biner, yang isinya tidak bisa dibaca di sana

Bila ada bagian yang tidak Anda mengerti, jangan jalankan paketnya. Untuk kontributor baru, GitHub bisa menunggu Anda menekan **Approve and run** sebelum ujinya berjalan. Periksa kodenya sebelum menekan itu juga.

Mengunduhnya:

1. Login ke GitHub, buka pull request-nya, lalu buka tab **Checks** dan pilih **Periksa**.
2. Di bagian **Artifacts**, unduh `zionly-live-studio-pr-<nomor>-linux-x86_64` atau `zionly-live-studio-windows-x86_64`. Bila belum ada, tunggu pekerjaan `linux` atau `windows` selesai.

Di Linux, jalankan langsung tanpa memasang, dengan folder data terpisah supaya proyek dan sesi login Anda tidak terpakai:

```sh
unzip zionly-live-studio-pr-*-linux-x86_64.zip
tar xf zionly-live-studio-*-linux-x86_64.tar.gz
cd zionly-live-studio-*-linux-x86_64/
XDG_DATA_HOME="$PWD/data-uji" ./zionly-live-studio
```

Folder terpisah itu menjaga pengaturan Anda, tetapi bukan pelindung dari program yang berniat jahat.

Di Windows, tutup Zionly dan salin folder `%APPDATA%\zionly-live-studio` sebagai cadangan, lalu ekstrak dan buka `.exe`-nya. Paket percobaan memakai folder data yang sama dengan versi yang terpasang.

## Sudah diuji di mana

| Lingkungan | Yang diuji |
| --- | --- |
| Ubuntu 20.04 dan 24.04, Mint 22, Debian 11 dan 12, Fedora, Arch, CachyOS, openSUSE Tumbleweed (kontainer, X11 virtual) | Pasang dari arsip, rekam dua detik, buka aplikasi |
| Windows Server di GitHub Actions, FFmpeg 9.1 | Semua tes otomatis termasuk rekam dan siaran RTMP lokal, buka aplikasi, dan warna layar di balik jendela mengambang. Antarmukanya belum dicoba dengan tangan |
| Ubuntu 24.04, X11, tanpa GPU | Semua tes otomatis, antarmuka, rekam, siaran RTMP lokal, dua siaran potret dan lanskap bersamaan |
| FFmpeg 4.2, 6.1, dan 9.1 di Ubuntu 24.04 | Rekam potret dan lanskap bersamaan, siaran RTMP lokal, sambung ulang |
| Ubuntu 24.04, Wayland (sway), tanpa GPU | Antarmuka dan tangkapan lewat portal tiruan |

Belum diuji: KDE dan GNOME di Wayland, kamera, ponsel Android dan iPhone sungguhan, uxplay-windows bersama Zionly, kamera virtual di aplikasi lain, encoder GPU, laptop Windows sungguhan, dan LIVE TikTok sungguhan.
