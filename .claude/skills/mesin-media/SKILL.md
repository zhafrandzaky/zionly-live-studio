---
name: mesin-media
description: Pakai saat mengubah tangkapan, penggabung gambar, mixer, encoder, rekaman, atau siaran RTMP.
---

# Mesin gambar dan suara

Baca `docs/arsitektur.md` untuk alurnya.

## Batasan yang harus dijaga

- Satu detak mesin tidak boleh menunggu sumber, encoder, atau jaringan.
- Durasi keluaran harus sama dengan waktu nyata. Detak yang terlewat dibayar lewat `ticks`, bukan dibuang.
- Kanal ke encoder terbatas. Yang tidak muat dihitung sebagai frame hilang.
- Stream key tidak boleh masuk log. Keluaran FFmpeg disaring sebelum dicatat.
- Ukuran kanvas tidak berubah selama ada keluaran.

## Menambah jenis sumber

1. Tambah varian `Kind` di `crates/domain/src/model.rs`, termasuk `label` dan `fixed_size` bila ukurannya tetap.
2. Tangani di `sources.rs`: gambar langsung untuk widget, atau thread yang mengisi `Slot` untuk tangkapan.
3. Tambah ikon dan nilai awal di `templates.rs`, kartu di `add_source`, dan properti di `props.rs`.
4. Tulis tes untuk hasil gambarnya, lalu perbarui `docs/fitur.md`.

## Menambah encoder

Tambah entri di `ENCODERS` dalam `ffmpeg.rs`. Aplikasi mencobanya sungguhan saat mulai, dan yang gagal tidak ditawarkan.

## Hal yang pernah menjebak

- `ashpd` dengan fitur `tokio` gagal di Wayland dengan pesan "Connection support is lacking". Pakai `async-io`.
- niri hanya memberi layar lewat memori GPU, dan menolak dengan "target not found" bila penerimanya tidak menawarkan modifier. Jangan kembali ke `pipewiresrc`, karena ia tidak bisa menawarkannya ke `videoconvert`.
- Format PipeWire dirundingkan sekali per sambungan. Bila satu tawaran ditolak, buat stream baru dengan tawaran berikutnya.
- Dua proses tidak bisa berbagi satu sambungan PipeWire. Minta `open_pipe_wire_remote` dua kali.
- Headset Bluetooth menghilang sekejap saat mikrofonnya dibuka, lalu kembali dengan nomor seri baru. Bandingkan nomor serinya, bukan namanya saja.
- Model `suara-dekat.onnx` tidak mengenali nada buatan sebagai suara orang. Uji dengan ucapan sungguhan di `crates/media/testdata`.
- Semua sink di jalur UxPlay harus `async=false`. Tanpa itu, sink yang belum mendapat data menahan seluruh jalurnya dan tidak ada gambar.
- Chrome berhenti menjawab `Page.captureScreenshot` bila jendelanya pendek dan halamannya diam. Jendelanya minimal 800x600, dan ukuran overlay diatur lewat `setDeviceMetricsOverride`.
- `Page.enable` tidak dijawab selama navigasi tertahan di `Fetch.requestPaused`. Panggil sebelum menavigasi.
- Server scrcpy hanya menerima `video_bit_rate` berupa angka. Akhiran seperti `16M` ditolak.

## Ukur sebelum dan sesudah

Pakai build rilis. Bandingkan waktu gambar di bilah atas dan CPU per thread (`top -H`). Thread `mesin` adalah penggabung gambar, `sumber` pembaca tangkapan, dan `keluaran` pengirim ke encoder.
