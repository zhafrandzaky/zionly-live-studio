# Model

## Pengenal gambar

Semuanya berasal dari [MediaPipe](https://github.com/google-ai-edge/mediapipe), hak cipta The MediaPipe Authors, lisensi [Apache 2.0](LISENSI.txt).

| Berkas | Asal | Masukan | Kegunaan |
| --- | --- | --- | --- |
| `latar-lebar.onnx` | Selfie Segmentation (landscape) | 256x144 | Memisahkan orang dari latar, gambar mendatar |
| `latar-tinggi.onnx` | Selfie Segmentation | 256x256 | Memisahkan orang dari latar, gambar tegak |
| `wajah-cari.onnx` | Face Detection (short range) | 128x128 | Menemukan wajah pertama kali |
| `wajah-titik.onnx` | Face Landmark | 192x192 | 468 titik wajah untuk efek |

Perubahannya: berkas `.tflite` dari paket Python `mediapipe` 0.10.15 dijadikan ONNX dengan [ubah.py](ubah.py). Bobotnya sama, hanya disimpan sebagai float32. Hasil model wajah sudah dibandingkan dengan aslinya, dan bedanya paling besar 0,0002 pada nilai sampai ratusan.

## Pemisah suara

| Berkas | Asal | Masukan | Kegunaan |
| --- | --- | --- | --- |
| `suara-dekat.onnx` | [Hush](https://github.com/pulp-vision/Hush) oleh Weya AI | Ciri suara 0 sampai 8 kHz, tiap 10 ms | Memisahkan suara utama dari suara orang lain dan bising |

Model ini juga berlisensi [Apache 2.0](LISENSI.txt). Perubahannya: tiga berkas ONNX aslinya disatukan dengan [ubah-suara.py](ubah-suara.py), dan ingatannya dijadikan masukan dan keluaran supaya bisa dijalankan sepotong demi sepotong. Bobotnya sama. Hasilnya sudah dibandingkan dengan contoh keluaran resminya, dengan korelasi 0,9999.

Menurut [daftar pembuatnya](https://github.com/pulp-vision/Hush/blob/main/DATASETS.md), sebagian rekaman bising untuk melatihnya berlisensi nonkomersial (ESC-50) atau lisensi riset (DNS Challenge). Rekaman itu tidak ikut disebarkan, dan modelnya sendiri diterbitkan pembuatnya dengan Apache 2.0.
