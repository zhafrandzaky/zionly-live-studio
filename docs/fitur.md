# Daftar fitur

Daftar ini merangkum kemampuan TikTok LIVE Studio yang ditemukan dalam riset per Desember 2026 dan padanannya di Zionly. Situs bantuan TikTok tidak bisa dibaca secara otomatis, jadi sumbernya panduan pihak ketiga. Kemampuan yang berbeda per akun atau wilayah bisa terlewat.

Arti status:

- **Diuji**: berjalan di Linux dan hasilnya diperiksa, lewat tes otomatis atau dijalankan langsung.
- **Belum diuji**: kodenya ada, tetapi belum dicoba di keadaan nyata. Alasannya ditulis.
- **Belum dibuat**: masih dalam antrean.
- **Dibatasi TikTok**: tidak bisa dibuat dari luar aplikasi TikTok.

Semua yang khusus Windows belum pernah dijalankan di komputer Windows sungguhan.

## Mulai dan akun

| Kemampuan | Status | Catatan | Sumber |
| --- | --- | --- | --- |
| Panduan awal: jenis LIVE, kamera, mikrofon, uji performa | Diuji | Uji performa mengukur encoder, bukan internet | [1], [3] |
| Login TikTok di dalam aplikasi | Dibatasi TikTok | Login hanya di jendela TikTok, untuk mengambil key dan mengatur penonton | [1] |
| Ambil stream key dari halaman TikTok | Belum diuji | Membuka LIVE Producer. Diuji dengan halaman tiruan, belum dengan akun yang punya akses | [tiktok.md](tiktok.md) |
| Isi server dan stream key sendiri | Diuji | Ke server RTMP lokal | [7] |
| Judul dan topik LIVE | Belum diuji | Diisi di jendela Mulai LIVE, lalu diisikan ke halaman TikTok yang terbuka. Pilihan topik dibaca dari halaman itu. Lulus dengan halaman tiruan, belum dengan akun nyata. Bila halamannya tidak punya isian itu, Zionly mengatakannya. Key yang diketik sendiri tidak membawa keduanya, dan jendela itu menjelaskannya | [1], [3], [tiktok.md](tiktok.md) |
| Sampul LIVE | Dibatasi TikTok | Diisi di halaman TikTok | [1], [3] |
| Impor susunan dari OBS Studio | Diuji | Dengan berkas buatan yang mengikuti format OBS, belum dengan koleksi nyata. Suara dan filter lain tidak ikut, dan itu disebutkan setelah impor | [3] |
| Ringkasan setelah LIVE | Diuji | Durasi, penonton terbanyak, suka, pengikut, koin, frame hilang | [2] |

## Adegan dan kanvas

| Kemampuan | Status | Catatan | Sumber |
| --- | --- | --- | --- |
| Banyak adegan, ganti nama, gandakan, urutkan, hapus | Diuji | Lewat klik kanan pada adegan | [1], [4] |
| Templat adegan | Diuji | Ngobrol, game, dua kamera, jeda, kosong | [3] |
| Transisi langsung, memudar, bergeser | Diuji | Tes otomatis | [4] |
| Kanvas potret dan lanskap | Diuji | | [1], [5] |
| Mode dual dengan tata letak terpisah | Diuji | Rekam dua berkas, atau dua siaran bersamaan ke dua server lokal | [5] |
| Satu LIVE TikTok dengan potret dan lanskap | Belum diuji | Alamat kedua terisi sendiri bila TikTok memberikannya. Lihat [tiktok.md](tiktok.md) | [5] |
| Satu LIVE yang tampil di dua orientasi | Dibatasi TikTok | Hanya lewat aplikasi TikTok | [5] |
| Pindah, ubah ukuran, putar, potong, tempel ke tepi | Diuji | | [1], [4] |
| Salin, tempel, dan gandakan sumber | Diuji | Juga antar adegan | [4] |
| Kunci, sembunyikan, cermin | Diuji | Cermin lewat tes otomatis | [4] |
| Muat dan penuhi kanvas | Belum diuji | | [4] |
| Batalkan dan ulangi | Diuji | 60 langkah | |
| Panduan wilayah LIVE dan Untuk Anda | Diuji | Perkiraan, bukan ukuran resmi | [3] |
| Efek dinamis: fokus, sorot, zoom sekejap, getar | Diuji | Alert dan kotak chat tetap di tempatnya. Tes otomatis dan dilihat langsung | [3] |
| Ganti adegan otomatis | Diuji | Bergantian menurut waktu, adegannya bisa dipilih | [3] |

## Sumber

| Kemampuan | Status | Catatan | Sumber |
| --- | --- | --- | --- |
| Kamera dan capture card | Belum diuji | Tidak ada kamera di mesin uji | [1], [4] |
| Layar di X11 | Diuji | | [1] |
| Layar dan jendela di Wayland | Diuji | Dengan portal tiruan dan PipeWire asli, lewat memori biasa dan memori GPU. Memori GPU baru dicoba dengan driver perangkat lunak, belum dengan kartu grafis sungguhan | |
| Jendela di X11 | Diuji | | [1] |
| Layar dan jendela di Windows | Belum diuji | | [1] |
| Game layar penuh eksklusif | Belum diuji | Lewat sumber Layar, yang di Windows memakai Desktop Duplication, atau mode borderless. Zionly tidak menyusup ke proses game, karena bisa dianggap curang oleh anti-cheat | [4] |
| Gambar dan video, ulang, suara | Diuji | Tes otomatis | [1] |
| Teks, warna, gradasi | Diuji | | [1] |
| Halaman web dan overlay lewat tautan | Diuji | Tes otomatis dengan Chrome. Latar transparan, animasi, dan suara di kanal mixer sendiri. Tautan Saweria asli belum dicoba | [1], [4] |
| Layar, suara, dan kamera ponsel Android lewat USB atau Wi-Fi | Belum diuji | Butuh `adb` dan Debugging USB. Sampai 1920 piksel dan 60 fps. Tersambung sendiri saat dicolok; Wi-Fi disiapkan sekali lewat kabel atau kode. Kamera butuh Android 12, suara Android 11. Lulus tes otomatis dengan ponsel tiruan di FFmpeg 4.2, 6.1, dan 9.1, belum dengan ponsel sungguhan | [1], [4] |
| Kamera jaringan: RTSP, HTTP, RTMP, SRT | Diuji | Untuk kamera IP dan aplikasi kamera di Android atau iPhone. Tes otomatis lewat HTTP | [4] |
| Layar dan suara iPhone atau iPad | Belum diuji | Lewat AirPlay dengan UxPlay yang dipasang pengguna. Bisa di Wi-Fi yang sama, atau lewat kabel dengan Hotspot Pribadi. Jalur gambarnya lulus dengan kode UxPlay 1.68 dan 1.73 dan video uji, belum dengan iPhone sungguhan. Di Windows, uxplay-windows 2.0.0 berjalan dengan pengaturan Zionly di GitHub Actions | [1], [4], [UxPlay](https://github.com/FDH2/UxPlay) |
| Kamera virtual sebagai keluaran | Belum diuji | Linux lewat modul v4l2loopback, Windows lewat kamera virtual bawaan OBS Studio. Susunan datanya lulus tes otomatis, tetapi belum dicoba di aplikasi rapat | [4] |

## Gambar

| Kemampuan | Status | Catatan | Sumber |
| --- | --- | --- | --- |
| Kecerahan, kontras, saturasi, rona, suhu warna, ketajaman, filter siap pakai | Diuji | Tes otomatis | [3] |
| Green screen | Diuji | Tes otomatis | [3] |
| Hapus atau buramkan latar tanpa green screen | Diuji | Tes otomatis dengan foto, belum dengan kamera. Sekitar 18 ms per gambar 1080p | [3] |
| Efek wajah: haluskan kulit, cerahkan, tiruskan, besarkan mata, rona pipi, warna bibir, samarkan | Diuji | Tes otomatis dengan foto dan gambar, belum dengan kamera. Satu wajah per sumber. Sekitar 10 ms per gambar 720p | [3] |
| Masker dan avatar yang mengikuti kepala | Diuji | 8 masker dan 3 avatar buatan sendiri. Avatar mengikuti mata dan mulut. Belum dengan kamera | [3] |

## Audio

| Kemampuan | Status | Catatan | Sumber |
| --- | --- | --- | --- |
| Mikrofon dan suara komputer, volume sampai 200%, bisu, level | Diuji | Dengan PulseAudio dan PipeWire | [1], [4] |
| Peredam bising | Diuji | Tes otomatis | [4] |
| Mikrofon hanya suara dekat | Diuji | Dengan rekaman satu dan tiga orang lain yang ikut bicara, belum di ruangan sungguhan. Orang yang bicara sekeras pemakainya tetap bisa masuk | Zionly |
| Volume, bisu, dan pantauan sendiri untuk video, ponsel, overlay, serta efek dan gift | Diuji | Dengan PulseAudio | [1], [4] |
| Pilih speaker atau headphone untuk mendengarkan | Diuji | Dengan PulseAudio: penonton tetap mendengar sekali saat Suara komputer juga aktif. Di Windows belum dicoba dengan perangkat sungguhan | [4] |
| Volume mendengarkan dan volume hasil akhir | Diuji | Dengan PipeWire. Bila Suara komputer menangkap perangkat yang dipakai mendengarkan, volumenya ikut terdengar penonton | [4] |
| Pindah ke perangkat pengganti saat yang dipilih hilang, lalu kembali | Diuji | Dengan perangkat tiruan di PipeWire, belum dengan Bluetooth sungguhan. Suara bisa keluar dari speaker paling lama tiga detik sebelum pantauan mikrofon dijeda | Zionly |
| Daftar perangkat ikut berubah saat dicolok atau dilepas | Diuji | Dengan perangkat tiruan di PulseAudio | [4] |
| Mono dan tunda | Belum diuji | Perhitungannya ada di tes otomatis | [4] |
| Efek suara sendiri | Diuji | Tes otomatis | [3] |
| Peredam gema | Diuji | Tes otomatis dengan suara tiruan, belum dengan speaker dan mikrofon | [4] |

## Chat, gift, dan interaksi

| Kemampuan | Status | Catatan | Sumber |
| --- | --- | --- | --- |
| Panel chat, gift, pengikut, suka, penonton | Belum diuji | Diuji dengan data tiruan, belum dengan LIVE nyata | [2], [8] |
| Jendela mengambang, tembus pandang, selalu di atas | Diuji | Di niri, KWin, mutter, sway, X11, dan Windows Server, saat difokuskan maupun tidak. Hyprland belum dicoba. X11 tanpa kompositor tidak mengenal tembus pandang, jadi latarnya gelap. Wayland membatasi "selalu di atas" | [2] |
| Susunan jendela mengambang: gabung, atas bawah, atau berdampingan | Diuji | Urutan, ukuran, dan bagian yang tampil bisa diatur | [2] |
| Kartu khusus gift besar | Diuji | Batas koinnya bisa diatur | [2] |
| Klik tembus ke game | Diuji | Di sway. Mati lagi setiap jendelanya dibuka ulang, dan bisa dimatikan dari panel LIVE | [2] |
| Nama asli, koin, jumlah, dan pengirim gift | Diuji | Lewat Coba alert | [2] |
| Gambar sendiri per gift | Diuji | Lewat Coba alert | [2] |
| Suara sendiri per gift, dengan volumenya | Belum diuji | | [2] |
| Alert, kotak chat, target, peringkat | Diuji | Tes otomatis dan Coba alert | [1], [2] |
| Hitung mundur dan jam | Diuji | Tes otomatis | [1] |
| Polling lewat nomor di chat | Diuji | Tes otomatis | [2] |
| Sembunyikan kata | Diuji | Hanya di tampilan Zionly | [4] |
| Polling resmi, kotak harta, game interaktif | Dibatasi TikTok | | [2], [6] |
| Co-host, multi-guest, match, Play Together | Dibatasi TikTok | | [2], [6] |
| Bisukan (dengan lamanya), blokir, dan moderator dari komentar | Belum diuji | Berjalan di halaman resmi TikTok dengan login pengguna. Lulus di halaman tiruan | [4] |
| Kelola penonton: daftar dan pembatalan | Belum diuji | Lulus di halaman tiruan. Daftar dibaca dari TikTok selama LIVE | [4] |
| Sembunyikan penonton di Zionly saja | Diuji | Hilang dari panel, jendela mengambang, dan overlay | Zionly |

## Keluaran

| Kemampuan | Status | Catatan | Sumber |
| --- | --- | --- | --- |
| Siaran RTMP dan sambung ulang | Diuji | Server lokal | [7] |
| Siaran ke TikTok sungguhan | Belum diuji | Butuh akun dengan akses LIVE | [7] |
| Rekam MP4, terpisah dari siaran | Diuji | | [2] |
| 720p dan 1080p, 30 dan 60 fps | Diuji | 1080p30. 60 fps belum diukur | [4] |
| Encoder prosesor x264 | Diuji | | |
| Encoder NVIDIA, AMD, Intel, VA-API, Media Foundation | Belum diuji | Tidak ada GPU di mesin uji. Yang gagal otomatis dilewati | [4] |
| Rekaman HEVC | Diuji | Dengan x265. Siaran selalu H.264 | [4] |
| Status CPU, memori, bitrate, frame hilang | Diuji | | [4] |
| Pemberitahuan versi baru | Diuji | Dengan jawaban GitHub tiruan. Mengunduh dan memasangnya tetap dilakukan pengguna | Zionly |
| Pintasan global | Diuji | Di X11 saat jendela lain aktif. Di Wayland bergantung pada desktopnya | [4] |
| Putar ulang momen terakhir | Diuji | 30 detik sampai 5 menit, lewat tombol, pintasan, atau otomatis saat gift besar | [2] |

## Gambar gift

Ada 415 gambar asli Zionly di `assets/gifts`. Nama yang menyebut dua benda memakai dua gambar sekaligus.

Cakupannya diperiksa terhadap 979 nama gift yang ditemukan dari daftar publik pada 25 Desember 2026, termasuk nama Indonesia. Daftarnya ada di `crates/media/tests/data/nama-gift.txt`.

| Hasil | Jumlah |
| --- | --- |
| Punya gambar sesuai arti namanya | 909 |
| Ikon kado, karena memakai nama merek, maskot, tokoh, atau orang | 69 |
| Ikon kado, karena arti namanya tidak diketahui (Silver Champopo) | 1 |

Gift di luar daftar tetap mendapat gambar bila ada kata yang dikenali, dan ikon kado bila tidak. Nama asli, jumlah, dan nilai koinnya selalu tampil. Daftar gift TikTok berbeda per wilayah dan terus berubah.

Sumber nama: [Live Flyer](https://liveflyer.app/gifts), [TikZenx](https://tikzenx.com/gifts), [Coinvertify](https://coinvertify.com/tiktok-gifts), [TikMonitor](https://tikmonitor.com/gifts), [IDN Times](https://www.idntimes.com/), dan [Eraspace](https://eraspace.com/).

## Sumber riset

1. [iTechGuides](https://www.itechguides.com/)
2. [TikFinity: How to use TikTok LIVE Studio](https://blog.tikfinity.com/how-to-use-tiktok-live-studio)
3. [TokTutorials](https://toktutorials.com/)
4. [FrenzyFusion: TikTok LIVE Studio](https://frenzyfusion.com/guides/tiktok-live-studio) dan [Eklipse](https://blog.eklipse.gg/)
5. [TSL Agency: dual layout](https://tslagency.co.uk/)
6. [TikLiveGames](https://tiklivegames.io/)
7. [Restream: Connect TikTok](https://support.restream.io/en/articles/6721574-connect-tiktok-to-restream)
8. [TikTok-Live-Connector](https://github.com/zerodytrash/TikTok-Live-Connector) dan [Euler Stream](https://www.eulerstream.com/)
