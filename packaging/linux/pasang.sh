#!/bin/sh
# Memasang Zionly Live Studio dari arsip ini untuk pengguna sekarang, tanpa sudo.
# Pakai "./pasang.sh hapus" untuk mencopot. Proyek dan rekaman tidak ikut terhapus.
set -eu
cd "$(dirname "$0")"
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
share="${XDG_DATA_HOME:-$HOME/.local/share}"
app=id.zionly.LiveStudio

if [ "${1:-}" = hapus ]; then
    rm -f "$bin/zionly-live-studio" "$share/applications/$app.desktop" \
        "$share/icons/hicolor/scalable/apps/$app.svg"
    echo "Zionly Live Studio sudah dicopot."
    exit 0
fi

mkdir -p "$bin" "$share/applications" "$share/icons/hicolor/scalable/apps"
install -m 755 zionly-live-studio "$bin/zionly-live-studio"
sed "s|^Exec=.*|Exec=\"$bin/zionly-live-studio\"|" "$app.desktop" > "$share/applications/$app.desktop"
install -m 644 "$app.svg" "$share/icons/hicolor/scalable/apps/$app.svg"
echo "Terpasang. Buka Zionly Live Studio dari menu aplikasi, atau jalankan:"
echo "  $bin/zionly-live-studio"

if ! command -v ffmpeg > /dev/null; then
    echo
    echo "FFmpeg belum ada, padahal dibutuhkan untuk kamera, layar, rekaman, dan siaran:"
    if command -v apt > /dev/null; then echo "  sudo apt install ffmpeg"
    elif command -v pacman > /dev/null; then echo "  sudo pacman -S ffmpeg"
    elif command -v dnf > /dev/null; then echo "  sudo dnf install ffmpeg (dari RPM Fusion)"
    elif command -v zypper > /dev/null; then echo "  sudo zypper install ffmpeg"
    else echo "  pasang paket ffmpeg dari pengelola paket distro Anda"; fi
fi
