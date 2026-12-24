# Model pemisah latar

`latar-lebar.onnx` (256x144, untuk gambar mendatar) dan `latar-tinggi.onnx` (256x256, untuk gambar tegak) berasal dari model Selfie Segmentation milik [MediaPipe](https://github.com/google-ai-edge/mediapipe), hak cipta The MediaPipe Authors, lisensi [Apache 2.0](LISENSI.txt).

Perubahannya: berkas `.tflite` dari paket Python `mediapipe` 0.10.15 dijadikan ONNX dengan [ubah.py](ubah.py). Bobotnya sama, hanya disimpan sebagai float32.
