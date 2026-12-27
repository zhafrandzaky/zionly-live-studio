#!/bin/sh
# Menampilkan catatan untuk versi di Cargo.toml dari CHANGELOG.md.
# Gagal bila catatannya belum ditulis atau nomor di PKGBUILD berbeda, supaya rilis tidak terbit setengah jadi.
set -eu
cd "$(dirname "$0")/.."
versi=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if ! grep -qx "pkgver=$versi" packaging/arch/PKGBUILD; then
    echo "pkgver di packaging/arch/PKGBUILD belum $versi" >&2
    exit 1
fi
catatan=$(awk -v judul="## $versi" '/^## /{ambil = ($0 == judul); next} ambil' CHANGELOG.md | sed '/./,$!d')
if [ -z "$catatan" ]; then
    echo "CHANGELOG.md belum punya bagian \"## $versi\"" >&2
    exit 1
fi
printf '%s\n' "$catatan"
