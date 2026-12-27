# Arsitektur

Zionly adalah satu aplikasi yang dibagi menjadi lima crate. Bentuk monolit modular dipilih karena gambar dan suara berpindah antar bagian puluhan kali per detik. Memecahnya menjadi layanan terpisah menambah salinan data, jeda, dan proses yang harus dipasang pengguna, tanpa keuntungan bagi aplikasi desktop.

Bagian yang memang perlu terisolasi berjalan sebagai proses sendiri: FFmpeg dan peramban. Bila salah satunya macet, hanya sumber itu yang gagal lalu dicoba lagi.

```
app ──> media ──> domain
 │        └─────> browser
 └────> tiktok ─> domain, browser
```

## Alur gambar

1. Setiap sumber punya satu `Slot` berisi frame terakhir. Thread sumber mengisinya; mesin hanya membaca yang terbaru.
2. `Engine::run` berdetak sesuai fps. Ia mengumpulkan frame, menerapkan filter sekali per frame sumber (`prepare`), lalu menggambar kanvas dengan rayon.
3. Bila susunan dan nomor frame sama seperti sebelumnya, kanvas lama dipakai lagi.
4. Kanvas dikirim ke setiap keluaran lewat kanal terbatas. Detak yang terlewat dibayar dengan mengulang frame, jadi durasi video tetap benar.
5. Antarmuka mengambil pratinjau setengah ukuran. Tanpa keluaran, kanvas memang digambar pada ukuran itu.

Setiap sumber menyimpan dua posisi, untuk potret dan lanskap. Mode dual menggambar dua kanvas dari sumber yang sama, jadi kamera tetap hanya dibuka sekali.

## Alur suara

Semua masukan diubah menjadi stereo 48 kHz. Mixer bekerja per 10 ms: mono, peredam bising (RNNoise lewat `nnnoiseless`) atau suara orang lain, tunda, volume, lalu dijumlahkan dan dibatasi. Hasilnya dikirim ke setiap keluaran, dan ke headphone untuk kanal yang dipantau. Volume hasil akhir dan volume mendengarkan terpisah, jadi yang didengar sendiri tidak mengubah suara ke penonton.

Pilihan "Hanya suara dekat" (`near.rs`) bekerja dua tahap. Model Hush lebih dulu memisahkan suara utama dari suara orang lain dan bising. Model ini menganggap siapa pun yang terdengar sendirian sebagai suara utama, jadi gerbang sesudahnya menutup saat yang tersisa lebih pelan dari batas milik pengguna. Model bekerja pada 0 sampai 8 kHz, dan nada di atasnya mengikuti pita teratas supaya suara tidak terdengar tertutup. Jeda tambahannya 20 ms, dengan beban sekitar 0,6 ms prosesor untuk setiap 10 ms suara.

Suara di headphone bisa tertangkap lagi oleh kanal Suara komputer. Bila kanal itu menangkap perangkat yang sama, suara yang dipantau tidak dikirim langsung ke siaran, jadi penonton mendengarnya tepat sekali (`Route` di `audio.rs`). Kanal yang dibisukan tidak terdengar di mana pun. Perangkat bawaan sistem diperiksa tiap tiga detik, dan kanal yang memakainya dibuka ulang saat bawaannya berganti.

Perangkat pilihan pengguna dipakai selama terpasang. Bila hilang, mixer memakai penggantinya, lalu kembali saat perangkat itu terpasang lagi (`Defaults` dan `Channel` di `audio.rs`). Headset Bluetooth sering menghilang sekejap saat mikrofonnya mulai dipakai, dan kembali dengan nomor seri baru, jadi keluaran yang terlanjur dipindahkan sistem ke speaker lain dibuka ulang. Selama perangkat mendengarkan digantikan, mikrofon tidak dipantau supaya tidak mendengung.

Suara halaman web direkam oleh tab pendamping di peramban yang sama (`web_sound.rs`) lewat rekaman tab milik peramban, lalu masuk ke mixer sebagai kanal sendiri. Cara ini sama di Linux dan Windows, dan tidak memutar suaranya ke speaker. Tab pendamping memakai sambungan DevTools sendiri supaya tidak menunggu pengambilan gambar. Bila peramban menolak, halamannya dibuka tanpa suara dan mixer menyebutkan sebabnya.

## Keluaran

Satu proses FFmpeg per keluaran. Video masuk lewat stdin, suara lewat TCP lokal. Rekaman ditulis sebagai MP4 terfragmentasi (`*.rekam.mp4`) supaya tetap bisa dibuka bila komputer mati, lalu dirapikan menjadi `.mp4` biasa. Siaran yang terputus dicoba ulang sampai sepuluh kali.

Efek wajah bekerja di gambar asal sebelum latar dihapus: `face.rs` menemukan wajah lalu mengikuti 468 titiknya, dan `retouch.rs` mengubah pikselnya. Masker digambar paling akhir supaya bagian di luar tubuh tidak ikut terhapus bersama latar. Gambarnya ada di `assets/masks` dengan kanvas 400x400, lebar wajah 160, dan titik tengah mata di pusat.

Kamera virtual memakai antrean gambar yang sama, tanpa FFmpeg dan tanpa suara. Di Linux gambarnya ditulis ke perangkat v4l2loopback. Windows hanya menerima kamera dari komponen yang terdaftar di sistem, jadi gambar dititipkan ke kamera virtual OBS Studio lewat memori bersama yang dibaca kamera itu.

## Tangkapan

| Sumber | Linux X11 | Linux Wayland | Windows |
| --- | --- | --- | --- |
| Layar | FFmpeg x11grab | Portal desktop dan PipeWire | FFmpeg ddagrab, atau gdigrab |
| Jendela | FFmpeg x11grab | Dialog portal | FFmpeg gfxcapture (FFmpeg 8.1+), atau gdigrab |
| Kamera | v4l2 | v4l2 | DirectShow |
| Ponsel Android | Server scrcpy lewat `adb` | sama | sama |
| iPhone atau iPad | UxPlay (AirPlay), lewat pipa bernama | sama | uxplay-windows, lewat named pipe |
| Kamera jaringan | FFmpeg | sama | sama |
| Suara | PulseAudio atau PipeWire | sama | WASAPI |

Di Wayland, `platform/pipewire.rs` menerima layar langsung dari PipeWire. Tawaran formatnya dicoba berurutan: memori biasa, memori GPU yang dibuka lewat EGL (`gpu_frame.rs`), lalu memori GPU yang tersusun baris demi baris. Urutan ini perlu karena setiap desktop berbeda: niri hanya memberi memori GPU, sedangkan sway tanpa GPU hanya memberi memori biasa. Pustaka PipeWire dan EGL dimuat saat berjalan, jadi aplikasinya tetap terbuka di komputer yang tidak memilikinya.

## Jendela

Jendela utama dan jendela chat mengambang memakai `App` yang sama lewat `Shell` di `app.rs`. Wayland tidak meminta gambar baru untuk jendela yang tidak terlihat, misalnya saat tertutup game. Karena itu jendela mengambang menggambar dirinya sendiri, dan pekerjaan berkala seperti pintasan, ganti adegan otomatis, dan simpan otomatis berada di `App::logic`, bukan di fungsi yang menggambar.

Tembus pandang bergantung pada tiga hal. eframe menentukannya untuk semua jendela dari jendela utama, jadi jendela utama ikut ditandai tembus pandang walau tertutup panelnya. Di Windows, gambarnya harus lewat DirectX 12 dengan DirectComposition, karena jalur lain membuang tembus pandangnya; `see_through_adapter` di `main.rs` memilihnya. Di niri, jendela tanpa bingkai diisi warna fokus dari belakang, jadi bingkainya diserahkan ke niri lewat `platform::wants_desktop_frame`. niri hanya menerimanya bila `prefer-no-csd` aktif di pengaturannya.

Server scrcpy (`assets/ponsel`, Apache 2.0, berkas asli rilis 4.0 dengan SHA-256 `84924bd5...3210f3a`) dikirim ke folder sementara ponsel dan berhenti saat sumbernya dihapus. Zionly hanya menerima gambar dan suara; kendali ponsel dimatikan.

UxPlay berlisensi GPL, jadi tidak disertakan dan tidak ditautkan: pengguna memasangnya sendiri, dan Zionly menjalankannya sebagai program terpisah. `airplay.rs` memberinya berkas pengaturan lewat `UXPLAYRC` yang mengarahkan H.264 mentah dan suara PCM ke dua pipa bernama. H.264 dibuka oleh `h264.rs`, yang juga dipakai ponsel Android. Setiap iPhone memakai tiga port mulai 35100, ditambah mDNS di 5353/udp. uxplay-windows hanya mau berjalan satu, jadi di Windows hanya satu iPhone.

## Data

Proyek disimpan di `proyek.json` dua detik setelah perubahan terakhir, lewat berkas sementara lalu diganti sekaligus. Berkas yang tidak terbaca diganti nama, bukan ditimpa. Stream key tidak pernah ditulis.

## Thread

Antarmuka, mesin, mixer, satu thread per sumber, dua per keluaran, dan satu untuk sambungan LIVE. Data bersama dilindungi `parking_lot::Mutex` yang dipegang sesingkat mungkin. Perubahan dari antarmuka ditulis ke proyek hanya bila memang ada yang berubah.
