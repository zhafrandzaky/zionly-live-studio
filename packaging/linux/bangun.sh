#!/bin/sh
# Membangun arsip Linux yang berjalan di glibc 2.28 ke atas, dari distro mana pun.
set -eu
cd "$(dirname "$0")/../.."
target=x86_64-unknown-linux-gnu
versi=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
nama="zionly-live-studio-$versi-linux-x86_64"

if ! command -v cargo-zigbuild > /dev/null; then
    python3 -m venv target/zig
    PATH="$PWD/target/zig/bin:$PATH"
    pip install --quiet ziglang==0.13.0 cargo-zigbuild==0.25.1
fi
rustup target add "$target"
cargo zigbuild --release --locked --target "$target.2.28"

folder="dist/$nama"
rm -rf "$folder"
mkdir -p "$folder"
cp "${CARGO_TARGET_DIR:-target}/$target/release/zionly-live-studio" packaging/linux/pasang.sh \
    packaging/linux/id.zionly.LiveStudio.desktop README.md LICENSE "$folder/"
cp assets/brand/icon.svg "$folder/id.zionly.LiveStudio.svg"
cp assets/PlusJakartaSans-OFL.txt "$folder/LISENSI-HURUF.txt"
cp assets/model/LISENSI.txt "$folder/LISENSI-MODEL.txt"
cp assets/ponsel/LISENSI.txt "$folder/LISENSI-SCRCPY.txt"
cp packaging/lisensi/SONORA.txt "$folder/LISENSI-SONORA.txt"
packaging/lisensi/kumpulkan.sh "$folder/LISENSI-KOMPONEN.txt"
tar -C dist -czf "dist/$nama.tar.gz" "$nama"
rm -rf "$folder"
echo "dist/$nama.tar.gz"
