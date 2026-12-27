#!/bin/sh
# Memasang arsip dari dist/, merekam sebentar, lalu membuka aplikasinya di layar virtual.
# Gagal bila rekaman tidak jadi atau aplikasi berhenti sendiri.
set -eu
export HOME=/tmp/rumah LIBGL_ALWAYS_SOFTWARE=1 DISPLAY=:9
mkdir -p "$HOME" && cd "$HOME"
tar -xzf /kode/dist/*.tar.gz
./zionly-live-studio-*/pasang.sh
test -s zionly-live-studio-*/LICENSE
test -s zionly-live-studio-*/LISENSI-KOMPONEN.txt
app="$HOME/.local/bin/zionly-live-studio"
"$app" --periksa | tee laporan.txt
grep -q "^Uji rekam *berhasil" laporan.txt
Xvfb :9 -screen 0 1440x900x24 > /dev/null 2>&1 &
sleep 2
"$app" &
pid=$!
sleep 12
cat "$HOME/.local/share/zionly-live-studio/aplikasi.log"
kill -0 "$pid"
echo "Aplikasi tetap berjalan."
