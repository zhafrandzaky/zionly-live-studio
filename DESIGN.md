# Desain Zionly

Zionly dipakai sambil bermain atau berbicara ke penonton, sering di ruangan gelap dan hanya dilirik. Tampilannya harus tenang, dan satu hal yang paling penting langsung terbaca: sedang LIVE atau tidak.

## Ciri khas

- **Meja kendali, bukan dasbor.** Pratinjau di tengah, adegan dan sumber di kiri, mixer dan tombol siaran di bawah, chat dan gift di kanan.
- **Lampu tally.** Warna koral hanya berarti LIVE, berhenti, atau kesalahan. Titik koral di logo adalah lampu yang sama.
- **Logo tanpa nama.** Bilah atas hanya memuat logo, karena nama lengkap sudah ada di judul jendela. Nama dan versinya muncul saat kursor di atas logo dan di Pengaturan.
- **Amber untuk pilihan.** Yang sedang dipilih atau aktif berwarna amber. Jangan memakai amber untuk hiasan.

## Warna

Nilainya ada di `crates/app/src/theme.rs`.

| Nama | Nilai | Untuk |
| --- | --- | --- |
| BASE | `#12171B` | Area pratinjau, isian teks, tulisan di atas warna terang |
| PANEL | `#192026` | Panel dan dialog |
| RAISED | `#232C33` | Tombol, kartu, baris terpilih |
| HOVER | `#2E3941` | Kursor di atas elemen |
| LINE | `#2D3840` | Garis pemisah |
| TRACK | `#46555F` | Rel slider dan kotak centang |
| TEXT | `#E9EEF0` | Tulisan utama |
| MUTED | `#9AAAB3` | Keterangan. Kontrasnya tetap di atas 4,5:1 pada PANEL |
| SOFT | `#C8D2D7` | Aktivitas di chat, misalnya pengikut baru. Lebih tenang dari teks utama, tetap terbaca di latar tembus pandang |
| ACCENT | `#F2B138` | Pilihan aktif, tombol utama di dialog, rekaman |
| LIVE | `#FF5B45` | LIVE, akhiri, kesalahan |
| OK | `#4FC38A` | Tersambung, level suara aman |
| INFO | `#5DB1E0` | Nama pengirim chat, garis bantu |

## Huruf

Plus Jakarta Sans untuk semuanya: tebal 500 untuk isi dan 700 untuk judul. Ukuran 18 untuk judul dialog, 14 untuk isi dan tombol, 12 sampai 12,5 untuk keterangan. Tidak ada huruf kapital semua kecuali LIVE dan REC.

## Ukuran dan bentuk

- Jarak dasar 8. Tepi panel 12, tepi dialog 20.
- Sudut 7 sampai 9 untuk tombol dan kartu, 12 untuk dialog. Pratinjau bersudut siku, karena itu gambar yang dikirim.
- Tinggi sasaran klik paling kecil 28.
- Tidak ada bayangan hias, gradasi hias, atau kartu di dalam kartu.

## Ikon

Kisi 24, garis 1,8, ujung bulat, putih, lalu diwarnai saat digambar. Bentuknya mengikuti kebiasaan umum, misalnya mikrofon untuk mikrofon, dan digambar sendiri. Setiap tombol ikon wajib punya keterangan, yang juga dibacakan pembaca layar.

Gambar gift memakai kisi 64 dan menggambarkan arti namanya: Rose adalah mawar. Berbeda dari ikon kontrol, gambar gift timbul, dengan cahaya dari kiri atas, gradasi, bayangan, dan kilau. Nama yang menyebut dua benda mendapat dua gambar, yang kedua lebih kecil di kanan bawah. Gift bernama merek, maskot, atau tokoh memakai ikon kado netral dengan nama aslinya.

## Tulisan

- Bahasa Indonesia sehari-hari, memakai "Anda".
- Tombol menyebut hasilnya: "Mulai LIVE", "Tambah sumber", "Simpan".
- Kesalahan menyebut apa yang terjadi dan apa yang bisa dilakukan. Contoh: "Alamat server harus diawali rtmp:// atau rtmps://".
- Tampilan kosong memberi langkah pertama, bukan hiasan.
- Batasan disebut di tempatnya, misalnya bahwa sambungan chat tidak resmi.
- Baris chat ringkas dan sejajar: kolom ikon di kiri, teks di tengah, koin di kanan. Kartu hanya untuk gift besar.
- Di jendela mengambang, setiap baris punya alas gelap paling sedikit 72%, supaya terbaca di atas gambar apa pun.
- Volume ditulis dalam persen, dari 0 sampai 200%, dengan ikon speaker di kiri penggesernya. 100% adalah suara asli. Semua penggeser volume memakai `mixer::volume`.
- Hasil akhir tetap terlihat di kanan mixer bila lebarnya cukup, sedangkan kanal lain bisa digeser. Dengarkan di menyusul di sebelahnya hanya selama ada ikon headphone yang aktif.
- Bilah atas jendela mengambang sampai ke tepi jendela, tanpa celah di sudutnya.
- Menu menutup saat klik di luarnya atau saat jendelanya kehilangan fokus (`theme::close_menus_when_left`).
- Menu komentar membuka pilihan lanjutannya di bawah tombolnya sendiri. Setelah dipilih, keadaannya tampil sebagai ikon kecil di atas chat, jadi komentar tidak pernah tergeser.
- Pengaturan diletakkan di sebelah hal yang diaturnya: sambungan di sebelah Sambungkan, isi chat di baris tab, dan pengaturan sumber lewat tombol di barisnya. Memilih sumber tidak pernah menutupi chat.

## Gerak

Yang bergerak hanya isi: gambar kanvas, level suara, transisi adegan, dan alert di kanvas. Panel dan dialog muncul langsung.

## Overlay di siaran

Widget dibuat untuk kanvas 1080 dan harus terbaca di layar ponsel. Teks alert paling kecil sekitar 40 piksel, dengan latar gelap yang cukup pekat. Warna, huruf, dan ukurannya bisa diubah pengguna.
