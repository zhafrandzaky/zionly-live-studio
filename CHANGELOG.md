# Catatan perubahan

Perubahan yang belum dirilis ditulis paling atas dengan judul "Belum dirilis". Saat nomor versi dinaikkan, judul itu diganti dengan nomornya, dan isinya menjadi catatan rilis di GitHub.

## Belum dirilis

- Jendela Mulai LIVE menjelaskan bahwa stream key yang diketik sendiri tidak membawa judul dan topik. Tombol **Isi judul dan topik di TikTok** di bawahnya membuka LIVE Producer untuk mengisinya.
- Sumber halaman web, chat, dan Buka TikTok tidak lagi gagal saat peramban butuh lebih dari 20 detik untuk terbuka, misalnya di komputer yang sedang sibuk.

## 0.6.0

Rilis umum pertama Zionly Live Studio, studio siaran langsung untuk Linux dan Windows. Daftar lengkap kemampuannya ada di [docs/fitur.md](https://github.com/zhafrandzaky/zionly-live-studio/blob/main/docs/fitur.md), dan cara memasangnya di [README](https://github.com/zhafrandzaky/zionly-live-studio#readme).

### Yang baru

- Mikrofon bisa disetel **Hanya suara dekat**, supaya suara orang lain di sekitar Anda tidak ikut masuk. Batasnya diukur dari suara Anda sendiri di Pengaturan audio.
- Tangkapan layar berjalan di niri dan desktop Wayland lain yang membagikan layar lewat memori GPU. GStreamer tidak lagi dibutuhkan.
- Semua penggeser volume memakai persen dan bisa sampai 200%. Yang Anda dengar, hasil akhir, dan suara tiap gift punya volume sendiri.
- Saat headphone, TWS, atau mikrofon terputus, Zionly memakai perangkat lain, lalu kembali saat tersambung lagi. Suara tidak lagi hilang saat mikrofon TWS dipakai.
- Mikrofon dan suara komputer dipilih dari daftar terpisah.
- Jendela chat mengambang tembus pandang di Wayland dan Windows, juga saat sedang dipakai, dan tetap berjalan saat jendela utama tertutup game.
- Di niri, jendela chat mengambang terbuka kecil dan tidak lagi terisi warna fokus.
- Menu menutup saat Anda klik di luarnya, termasuk di bilah atas jendela mengambang dan di aplikasi lain.
- Kotak Dengarkan di hanya tampil saat ada suara yang sedang didengarkan.
- Klik tembus ke game mati lagi setiap jendela mengambang dibuka, dan bisa dimatikan dari panel LIVE.
- Tombol Buka TikTok membuka LIVE Producer. Sebelumnya yang terbuka halaman penonton.
- Keterangan memori memisahkan Zionly dari FFmpeg dan peramban.

### Yang perlu diketahui

- Siaran dari komputer butuh stream key dari TikTok, dan tidak semua akun diberi. Akun yang bisa LIVE dari ponsel belum tentu punya.
- Pembacaan chat dan gift serta pengaturan penonton tidak resmi dari TikTok, dan belum diuji di LIVE sungguhan.
- Di Windows, aplikasinya baru diuji otomatis. Berkasnya belum ditandatangani, jadi SmartScreen menampilkan peringatan.

## 0.5.0

- Setiap overlay dari tautan, serta efek suara dan suara gift, punya kanal sendiri di mixer: volume, bisu, dan pantauan.
- Speaker atau headphone untuk mendengarkan bisa dipilih, dan penonton tidak mendengar suaranya dua kali.
- Daftar perangkat suara ikut berubah saat headphone dicolok atau dilepas.
- Pemberitahuan di bilah atas bila ada versi baru, dengan tombol unduh. Bisa dimatikan di Pengaturan.
- Kode Zionly sekarang berlisensi GPL-3.0. Lisensi semua komponen ikut di dalam paket.

## 0.4.1

- Pilihan lama bisu terbuka di menu komentar, tanpa menutupi atau menggeser chat.

## 0.4.0

- Bisukan, blokir, atau jadikan moderator langsung dari komentar, dan batalkan lewat Kelola penonton. Belum diuji dengan akun TikTok nyata.
- Siarkan kanvas potret dan lanskap ke dua alamat sekaligus.

## 0.3.0

- Layar dan suara iPhone atau iPad lewat AirPlay, dengan UxPlay yang dipasang sendiri.
- Ponsel Android lewat Wi-Fi, selain USB.
- Judul dan topik LIVE diisi di Zionly, lalu diisikan ke halaman TikTok.

## 0.2.0

- Layar, kamera, dan suara ponsel Android lewat USB, dan kamera jaringan.
- Hapus atau buramkan latar kamera, efek wajah, masker, dan avatar.
- Kamera virtual, efek dinamis, ganti adegan otomatis, dan impor dari OBS Studio.
- Rekaman HEVC, putar ulang momen terakhir, dan peredam gema.
- Susunan jendela chat mengambang bisa diatur.

## 0.1.0

- Versi awal: adegan, sumber, overlay, mixer, panel chat dan gift, rekaman, serta siaran RTMP.
