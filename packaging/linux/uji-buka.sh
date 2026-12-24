#!/bin/sh
# Memasang arsip dari dist/ lalu membuka aplikasinya di layar virtual. Gagal bila aplikasi berhenti sendiri.
set -eu
export HOME=/tmp/rumah LIBGL_ALWAYS_SOFTWARE=1 DISPLAY=:9
mkdir -p "$HOME" && cd "$HOME"
tar -xzf /kode/dist/*.tar.gz
./zionly-live-studio-*/pasang.sh
app="$HOME/.local/bin/zionly-live-studio"
"$app" --periksa
Xvfb :9 -screen 0 1440x900x24 > /dev/null 2>&1 &
sleep 2
"$app" &
pid=$!
sleep 12
cat "$HOME/.local/share/zionly-live-studio/aplikasi.log"
kill -0 "$pid"
echo "Aplikasi tetap berjalan."
