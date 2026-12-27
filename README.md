<p align="center">
  <img src="assets/brand/icon-256.png" width="104" alt="Logo Zionly">
</p>

<h1 align="center">Zionly Live Studio</h1>

Studio siaran langsung native untuk Linux dan Windows, ditulis dengan Rust. Fungsi dan alur kerjanya mengikuti kebutuhan streamer TikTok LIVE: adegan, sumber, overlay, chat, gift, rekaman, dan siaran potret, lanskap, atau keduanya sekaligus.

Zionly bukan produk TikTok dan tidak berafiliasi dengan TikTok. Logo, ikon, gambar gift, dan tampilannya dibuat sendiri.

## Yang bisa dilakukan

- Adegan dengan templat, transisi, pergantian otomatis, dan impor dari OBS Studio
- Kamera, capture card, layar, jendela, gambar, video, teks, warna, dan halaman web
- Layar, kamera, dan suara ponsel Android lewat USB atau Wi-Fi
- Layar dan suara iPhone atau iPad lewat AirPlay, di Wi-Fi yang sama atau lewat kabel
- Kamera jaringan (RTSP, HTTP, RTMP, SRT)
- Alert gift dan pengikut baru, kotak chat, target, peringkat gift, polling chat, hitung mundur, dan jam
- Pindah, ubah ukuran, potong, dan putar langsung di pratinjau; filter warna dan green screen
- Hapus atau buramkan latar kamera tanpa green screen
- Efek wajah, masker, dan avatar yang mengikuti kepala
- Efek dinamis: fokus, sorot, zoom sekejap, dan getar
- Overlay dari tautan, misalnya Saweria atau layanan lain untuk OBS, dengan latar transparan dan suaranya
- Audio mixer: volume dan bisu untuk setiap sumber yang bersuara, peredam bising, gema, dan suara orang lain, tunda suara, mono, dan pantauan di headphone pilihan
- Mode dual: kanvas potret dan lanskap aktif bersamaan dengan tata letak masing-masing, dan bisa disiarkan ke dua tujuan sekaligus
- Panel chat dan gift, dan jendela chat mengambang yang bisa tembus pandang
- Bisukan, blokir, atau jadikan moderator langsung dari komentar, dan batalkan lewat Kelola penonton
- Putar ulang momen terakhir, juga otomatis saat ada gift besar
- Kamera virtual untuk aplikasi rapat dan aplikasi lain
- Rekam MP4 (H.264 atau HEVC) dan siaran RTMP atau RTMPS yang menyambung ulang sendiri
- Encoder NVIDIA, AMD, Intel, VA-API, Media Foundation, atau x264

Daftar lengkap beserta status ujinya ada di [docs/fitur.md](docs/fitur.md).

## Pasang di Linux

Butuh prosesor x86_64, glibc 2.28 ke atas, dan FFmpeg 4.2 ke atas. Itu mencakup Ubuntu 20.04, Linux Mint 20, Debian 11, dan Fedora 32 ke atas, serta Arch, CachyOS, Manjaro, dan openSUSE Tumbleweed terbaru.

1. Unduh `zionly-live-studio-*-linux-x86_64.tar.gz` dari [halaman Releases](https://github.com/zhafrandzaky/zionly-live-studio/releases).
2. Ekstrak, lalu jalankan `./pasang.sh`. Tidak perlu sudo.
3. Buka Zionly Live Studio dari menu aplikasi.

Untuk mencopot, jalankan `./pasang.sh hapus`.

Satu-satunya paket yang wajib ada adalah `ffmpeg`. Di Fedora, ambil dari RPM Fusion.

Tangkapan layar di Wayland memakai PipeWire dan portal desktop, yang sudah ada di GNOME, KDE, dan sebagian besar desktop lain. Bila dialog pilihan layar tidak muncul, pasang portal untuk desktop Anda, misalnya `xdg-desktop-portal-gnome` untuk niri atau `xdg-desktop-portal-wlr` untuk sway.

Chrome, Chromium, Edge, atau Brave dibutuhkan untuk sumber halaman web, chat LIVE, dan pengambilan stream key. Fitur lain berjalan tanpa peramban. Chromium versi Snap dan Flatpak tidak bisa dipakai karena dibatasi dari folder data aplikasi.

Pengguna Arch juga bisa membangun paketnya sendiri dengan `cd packaging/arch && makepkg -si`.

### Tambahan yang hanya dibutuhkan fitur tertentu

| Fitur | Linux | Windows |
| --- | --- | --- |
| Ponsel Android | `android-tools` di Arch dan Fedora, `adb` di Ubuntu, Mint, dan Debian | `winget install Google.PlatformTools` |
| iPhone atau iPad | `uxplay` di Ubuntu, Mint, Debian, dan Fedora, atau `uxplay` dari AUR di Arch dan CachyOS. Layanan `avahi-daemon` harus menyala | `winget install leapbtw.uxplay`, buka sekali, setujui pemasangan Bonjour, lalu keluarkan lewat ikonnya di dekat jam |
| Kamera virtual | `v4l2loopback-dkms`, lalu `sudo modprobe v4l2loopback exclusive_caps=1 card_label="Kamera Zionly"` | OBS Studio terpasang beserta kamera virtualnya |

### Memasang overlay dari tautan

1. Salin tautan overlay dari dashboard layanannya, yaitu tautan yang biasanya ditempel di Browser Source OBS.
2. Di Zionly, tekan tombol tambah di Sumber, pilih Halaman web, lalu tempel tautannya. Samakan ukurannya dengan yang dianjurkan layanan itu.
3. Atur letaknya di kanvas, serta volume dan bisunya di mixer.

Tautan seperti ini biasanya memuat kunci akun Anda, jadi jangan dibagikan atau ditampilkan saat LIVE.

### Wayland

Di sesi Wayland, layar dan jendela dipilih lewat dialog dari desktop. Dua hal dibatasi oleh Wayland, bukan oleh Zionly:

- Jendela chat tidak bisa menaruh dirinya selalu di atas. Di KDE, klik kanan judul jendela lalu pilih Keep Above. Cara lain: nyalakan "Jalankan lewat XWayland" di Pengaturan, lalu buka ulang aplikasi.
- Pintasan global hanya terbaca saat jendela Zionly atau aplikasi X11 sedang aktif.

## Pasang di Windows

Butuh Windows 10 versi 1903 ke atas, 64-bit.

1. Buka Terminal dan jalankan `winget install Gyan.FFmpeg`.
2. Unduh `zionly-live-studio-*-windows-x86_64.zip` dari [halaman Releases](https://github.com/zhafrandzaky/zionly-live-studio/releases) dan ekstrak ke folder mana saja.
3. Buka `zionly-live-studio.exe`.

SmartScreen akan memperingatkan karena berkasnya belum ditandatangani. Pilih "More info", lalu "Run anyway".

## Memperbarui

Bila ada rilis baru, tombol berisi nomor versinya muncul di bilah atas. Unduh dari sana, lalu ulangi langkah pemasangan. Proyek dan pengaturan tidak ikut terhapus. Untuk mengetahuinya, Zionly bertanya ke GitHub setiap kali dibuka. Ini bisa dimatikan di Pengaturan, bagian Versi. Perubahan tiap versi ada di [CHANGELOG.md](CHANGELOG.md).

## Memulai LIVE di TikTok

TikTok harus memberi akun Anda akses LIVE dengan stream key. Zionly tidak bisa membukakan akses itu.

1. Tekan **Mulai LIVE**, lalu isi judul dan topik.
2. Tekan **Buka TikTok**. Zionly membuka [LIVE Producer](https://livecenter.tiktok.com/producer), halaman resmi TikTok, lalu Anda login di sana. Zionly mengisikan judul dan topik di halaman itu bila isiannya tersedia, dan menunjukkan mana yang benar-benar terisi. Setelah itu, mulai LIVE di sana. Bila TikTok memberi stream key, isiannya terisi sendiri. Cara ini tidak resmi dan bisa berhenti bekerja.
3. Atau tempel alamat server dan stream key yang Anda punya. Cara ini selalu bisa dipakai, tetapi judul dan topiknya harus diisi di TikTok sebelum key dibuat, karena key hanya membawa gambar dan suara.

Sambungan chat dan gift juga tidak resmi. Baca risikonya di [docs/tiktok.md](docs/tiktok.md).

## Bila ada masalah

Jalankan `zionly-live-studio --periksa`, atau tekan **Salin laporan perangkat** di Pengaturan. Isinya versi FFmpeg, encoder, kamera, layar, dan audio, tanpa akun atau kunci. Log ada di:

- Linux: `~/.local/share/zionly-live-studio/aplikasi.log`
- Windows: `%APPDATA%\zionly-live-studio\aplikasi.log`

## Membangun dari kode

Butuh Rust 1.95 ke atas dan FFmpeg.

```sh
cargo run --release
cargo test --workspace
```

Baca [AGENTS.md](AGENTS.md) sebelum mengubah kode, dan [DESIGN.md](DESIGN.md) sebelum mengubah tampilan. Dokumen lain ada di [docs/](docs/).

## Ikut membantu

Laporan bug, hasil uji di perangkat Anda, dan perubahan kode diterima. Mulai dari [CONTRIBUTING.md](CONTRIBUTING.md). Celah keamanan dilaporkan secara tertutup lewat [SECURITY.md](SECURITY.md).

## Lisensi

Zionly Live Studio berlisensi [GPL-3.0](LICENSE). Anda boleh memakai, mempelajari, mengubah, dan membagikannya, juga secara komersial. Bila Anda membagikan versi yang diubah, kodenya harus ikut dibuka dengan lisensi yang sama. Tidak ada jaminan apa pun.

Komponen pihak lain tetap memakai lisensinya sendiri. Huruf Plus Jakarta Sans memakai [SIL Open Font License](assets/PlusJakartaSans-OFL.txt). Model pemisah latar dari MediaPipe dan model suara dekat dari Weya AI memakai [lisensi Apache 2.0](assets/model/README.md), dan server scrcpy juga [Apache 2.0](assets/ponsel/LISENSI.txt). Lisensi pustaka Rust ikut di dalam setiap paket rilis.
