#!/usr/bin/env bash
# Builds the mod and packs dist/club-vyb-free-roam-<version>-linux-x86_64.zip with one folder for PengVIn's mods folder.
set -euo pipefail
cd "$(dirname "$0")/.."
export RUSTFLAGS="--remap-path-prefix=$PWD=. --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=rustup"
cargo build --release --locked
version=$(sed -n 's/^version = "\(.*\)"/\1/p' mod.toml)
zip=club-vyb-free-roam-$version-linux-x86_64.zip
rm -rf dist
mkdir -p dist/club-vyb-screens
cp target/release/libclub_vyb_screens.so mod.toml README.md LICENSE THIRD-PARTY.md dist/club-vyb-screens/
cp -r docs dist/club-vyb-screens/
(cd dist && python3 -m zipfile -c "$zip" club-vyb-screens && sha256sum "$zip" && stat -c '%s bytes' "$zip")
