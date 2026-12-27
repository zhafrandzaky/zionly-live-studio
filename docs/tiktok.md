# TikTok: apa yang bisa, apa yang tidak, dan risikonya

TikTok tidak menyediakan API publik untuk LIVE. [Daftar produk developernya](https://developers.tiktok.com/) tidak mencantumkan chat, gift, atau stream key LIVE. Semua cara di bawah ini tidak resmi, kecuali mengisi stream key sendiri.

## Stream key

| Cara | Status | Risiko |
| --- | --- | --- |
| Isi server dan key sendiri | Resmi. Selalu bisa bila akun punya aksesnya. | Tidak ada tambahan |
| Tombol Buka TikTok | Tidak resmi. Membuka [LIVE Producer](https://livecenter.tiktok.com/producer), halaman TikTok yang asli, di jendela peramban; pengguna login dan memulai LIVE sendiri. Zionly hanya membaca jawaban halaman itu. | Bisa rusak saat TikTok mengubah halaman. TikTok dapat menganggapnya pelanggaran ketentuan. |

Repositori `tiktok-stream-key-generator` juga punya cara lain: memanggil alamat internal TikTok dengan identitas aplikasi TikTok LIVE Studio. Cara itu sengaja tidak dipakai. Ia mengaku sebagai aplikasi resmi untuk meminta key yang tidak ditawarkan kepada akun tersebut, sehingga melewati syarat akses TikTok dan membahayakan akun pengguna.

Akses LIVE Producer terpisah dari LIVE di ponsel, jadi akun yang bisa LIVE di ponsel belum tentu mendapat stream key. Akun tanpa akses [dialihkan ke beranda LIVE Center](https://upstream.so/blog/tiktok-stream-key/) atau ke unduhan LIVE Studio. Zionly mengatakannya apa adanya bila itu terjadi.

Yang disimpan:

- Sesi login ada di profil peramban terpisah, di folder data Zionly pada komputer itu. Bisa dihapus dari Pengaturan.
- Stream key hanya ada di memori. Selama siaran, key juga terlihat di daftar proses komputer, karena FFmpeg menerimanya sebagai argumen. Jangan siaran dari komputer yang dipakai bersama orang yang tidak dipercaya.

## Judul dan topik LIVE

TikTok tidak menyediakan cara resmi untuk mengirimnya dari aplikasi lain. Zionly mengisikan keduanya di halaman TikTok yang dibuka lewat tombol Buka TikTok, di jendela yang terlihat dan dengan login pengguna sendiri. Kodenya ada di `live_form.rs` dan `live_form.js`.

- Pilihan topik dibaca dari halaman itu, dengan menggulir daftarnya dan memakai pencariannya bila ada. Zionly tidak punya daftar topik sendiri.
- Status di jendela Mulai LIVE dibaca ulang dari halaman, jadi "terisi" berarti nilainya memang ada di sana.
- Bila isiannya tidak ditemukan, Zionly mengatakannya, dan pengguna mengisinya langsung di jendela TikTok.
- Zionly tidak menekan tombol mulai LIVE di halaman itu.
- Stream key yang diketik sendiri tidak membawa judul dan topik. Keduanya dipilih di halaman TikTok sebelum key dibuat, jadi tombol Isi judul dan topik di TikTok membuka halaman yang sama dengan Buka TikTok dan butuh login akun pemilik key. Restream menulis bahwa [judul tidak bisa diubah setelah siaran dimulai](https://support.restream.io/en/articles/6721574-connect-tiktok-to-restream). Untuk topik belum ada sumber yang memastikannya.

Risikonya sama dengan tombol Buka TikTok: bisa rusak saat halaman berubah, dan TikTok dapat menganggapnya otomasi yang tidak diizinkan.

## Dua orientasi dalam satu LIVE

TikTok LIVE Studio mengirim dua gambar ke satu ruang LIVE lewat dua alamat: potret dan lanskap. Penonton di ponsel melihat potret, dan layar lebar melihat lanskap. Alamat kedua (`multi_stream_url`) hanya diberikan kepada akun yang diizinkan.

- Mode Dual mengirim kedua kanvas bersamaan. Masing-masing butuh alamat dan key sendiri, satu encoder, dan bitrate unggah sendiri.
- Bila jawaban halaman TikTok memuat alamat kedua, Zionly mengisi keduanya sesuai kanvasnya.
- Belum ada bukti bahwa halaman web TikTok memberikan alamat kedua. Alat yang memperolehnya mengaku sebagai aplikasi TikTok LIVE Studio, dan cara itu tidak dipakai di sini.
- Tanpa alamat kedua dari TikTok, kanvas satunya bisa dikirim ke akun atau platform lain.
- Jalan resminya adalah kemitraan dengan TikTok, seperti yang dimiliki Streamlabs.

Sumber: [TSL Agency](https://tslagency.co.uk/how-to-get-a-dual-layout-on-tiktok-live-studio/), [kode TikTokStreamKeyGenerator](https://github.com/Loukious/TikTokStreamKeyGenerator), [Streamlabs](https://support.streamlabs.com/hc/en-us/articles/24730717904795-Streamlabs-Announces-Integration-With-TikTok).

## Bisukan, blokir, dan moderator

TikTok tidak punya API untuk ini, tetapi [bantuan resminya](https://support.tiktok.com/en/live-gifts-wallet/tiktok-live/moderating-on-tiktok-live) menyebut semuanya tersedia di halaman web LIVE. Zionly menekan tombol di halaman itu, di peramban tanpa jendela, dengan login pengguna. Kodenya ada di `moderation.rs` dan `moderation.js`.

- Satu klik pengguna menjalankan satu tindakan. Tidak ada tindakan massal atau yang berjalan sendiri.
- Login cukup sekali, di jendela yang terlihat. Peramban tidak menyamar, dan verifikasi dari TikTok tidak dilewati.
- Nama tampilan bisa kembar, jadi nama akunnya harus cocok sebelum tombol apa pun ditekan. Bila tidak bisa dipastikan, tidak ada yang diubah.
- Lama bisu dibaca dari halaman TikTok. Zionly tidak punya daftar sendiri.
- Berhasil berarti halamannya memperlihatkan hasilnya, misalnya tombolnya berubah menjadi pembatal. Selain itu pengguna diminta memeriksa di TikTok.
- Membisukan dan menjadikan moderator membutuhkan komentar orang itu di halaman LIVE. Bila sudah tidak ada, Zionly menunggu komentar berikutnya paling lama lima menit.
- Memblokir berjalan di profil orang itu, jadi tidak bergantung pada komentar.
- Peramban tersembunyi ditutup tiga menit setelah dipakai, kecuali chat masih tersambung.

Risikonya: TikTok dapat menganggapnya otomasi dan membatasi akun, dan cara ini rusak bila halamannya berubah.

## Chat dan gift

| Cara | Kelebihan | Kekurangan |
| --- | --- | --- |
| Halaman LIVE | Tanpa akun dan API key | Menjalankan Chrome tanpa jendela, jadi lebih berat. Bisa dihentikan captcha atau perubahan halaman. |
| Euler Stream | Ringan dan stabil | Layanan pihak ketiga. Butuh API key dan punya batas pemakaian. Nama akun yang ditonton diketahui layanan itu. |

Keduanya hanya membaca LIVE yang bisa dilihat siapa saja. Zionly tidak mengirim chat, dan bagian ini tidak memakai login pengguna untuk membacanya. Bila captcha muncul, Zionly berhenti dan memberi tahu.

Kode kedua cara ini ada di `crates/tiktok` dan mengisi `Feed` yang sama, jadi sumber baru bisa ditambahkan tanpa mengubah antarmuka.

## Yang tidak bisa dibuat dari luar aplikasi TikTok

- Login dan pemeriksaan akses LIVE di dalam Zionly
- Sampul LIVE. Isi saat memulai LIVE di halaman TikTok.
- Co-host, multi-guest, dan match
- Kotak harta, game interaktif resmi, dan langganan
- Analitik resmi

## Status uji

Pembaca pesan diuji dengan data buatan yang mengikuti format TikTok dan Euler Stream, serta halaman tiruan di Chrome sungguhan. Sambungan ke LIVE TikTok yang nyata, pengambilan stream key, alamat siaran kedua, pengisian judul serta topik, dan pengaturan penonton dengan akun nyata **belum diuji**.
