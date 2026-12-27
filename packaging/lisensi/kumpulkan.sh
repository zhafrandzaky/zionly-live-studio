#!/bin/sh
# Mengumpulkan lisensi semua pustaka ke satu berkas. Gagal bila ada yang tidak cocok dengan GPL-3.0.
# Pemakaian: kumpulkan.sh <berkas hasil>
set -eu
versi=0.9.3
if ! cargo about --version 2> /dev/null | grep -q " $versi$"; then
    cargo install cargo-about --version "$versi" --locked --features cli
fi
cargo about generate --locked --fail --manifest-path "$(dirname "$0")/../../Cargo.toml" \
    --config "$(dirname "$0")/../../about.toml" --output-file "$1" "$(dirname "$0")/komponen.hbs"
