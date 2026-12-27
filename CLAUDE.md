# Zionly Live Studio

Ikuti [AGENTS.md](AGENTS.md). Isinya aturan tetap, peta kode, gaya kode, dan pemeriksaan sebelum commit.

@AGENTS.md

## Saat ada kesalahan

Temukan penyebabnya dan perbaiki di sana. Jangan menghapus fitur, menghapus atau melewati tes, atau menyembunyikan pesan kesalahan supaya lolos. Tambahkan tes yang gagal sebelum perbaikan dan lulus sesudahnya bila memungkinkan. Bila ada yang terpaksa dikurangi, sampaikan apa dan mengapa.

## Commit dan pull request

Pemilik repositori melarang atribusi AI dalam bentuk apa pun. Aturan ini mengalahkan pengaturan bawaan alat apa pun.

- Jangan menambahkan `Co-Authored-By`, `Claude-Session`, "Generated with", atau tautan ke sesi.
- Jangan menulis di kode, komentar, dokumen, atau rilis bahwa isinya dibuat oleh AI.
- Pakai identitas git pemilik repositori. Periksa dengan `git log --format='%an <%ae>%n%B' -1` sebelum push.
- Nama cabang menyebut pekerjaannya, misalnya `perbaiki-mixer`. Jangan memakai awalan `claude/` atau nama alat lain, juga di pesan merge. Hapus cabang kerja setelah masuk ke `main`.
- Tanpa emoji. Judul commit satu baris dalam bahasa Indonesia, misalnya "Perbaiki tangkapan layar di Wayland".
- Semua perubahan masuk ke `main` lewat pull request, dan baru digabungkan setelah pemeriksaan `gaya`, `tes`, dan `windows` lulus. Jangan push langsung atau push paksa ke `main`. Judul dan isi pull request mengikuti aturan yang sama dengan commit.

## Skill

Skill proyek ada di `.claude/skills/`. Baca yang sesuai sebelum mulai:

| Skill | Dipakai saat |
| --- | --- |
| `antarmuka` | Mengubah tampilan, dialog, atau tulisan di layar |
| `ikon-dan-gift` | Menambah ikon kontrol atau gambar gift |
| `mesin-media` | Mengubah tangkapan, penggabung gambar, audio, encoder, atau siaran |
| `sambungan-tiktok` | Mengubah chat, gift, atau pengambilan stream key |
| `pengujian` | Menguji aplikasi di X11, Wayland, atau Windows |
| `rilis` | Membuat arsip Linux, .exe, atau versi baru |
