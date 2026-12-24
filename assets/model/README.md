# Model pengenal gambar

Semuanya berasal dari [MediaPipe](https://github.com/google-ai-edge/mediapipe), hak cipta The MediaPipe Authors, lisensi [Apache 2.0](LISENSI.txt).

| Berkas | Asal | Masukan | Kegunaan |
| --- | --- | --- | --- |
| `latar-lebar.onnx` | Selfie Segmentation (landscape) | 256x144 | Memisahkan orang dari latar, gambar mendatar |
| `latar-tinggi.onnx` | Selfie Segmentation | 256x256 | Memisahkan orang dari latar, gambar tegak |
| `wajah-cari.onnx` | Face Detection (short range) | 128x128 | Menemukan wajah pertama kali |
| `wajah-titik.onnx` | Face Landmark | 192x192 | 468 titik wajah untuk efek |

Perubahannya: berkas `.tflite` dari paket Python `mediapipe` 0.10.15 dijadikan ONNX dengan [ubah.py](ubah.py). Bobotnya sama, hanya disimpan sebagai float32. Hasil model wajah sudah dibandingkan dengan aslinya, dan bedanya paling besar 0,0002 pada nilai sampai ratusan.
