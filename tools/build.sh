#!/usr/bin/env bash
# Builds the plugin and packs dist/club-vyb-free-roam.zip, laid out like PengVIn's mods folder.
set -euo pipefail
cd "$(dirname "$0")/.."
export RUSTFLAGS="--remap-path-prefix=$PWD=. --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=rustup"
cargo build --release --locked --manifest-path plugin/Cargo.toml
rm -rf dist
mods=dist/pack/mods
mkdir -p "$mods/club-vyb-screens" "$mods/.pengvin/data/vise/user-scripts"
cp plugin/target/release/libclub_vyb_screens.so plugin/mod.toml "$mods/club-vyb-screens/"
cp scripts/*.luau "$mods/.pengvin/data/vise/user-scripts/"
cp README.md README.pl.md LICENSE tools/extract-music.sh dist/pack/
cp -r docs dist/pack/
(cd dist/pack && python3 -m zipfile -c ../club-vyb-free-roam.zip mods README.md README.pl.md LICENSE extract-music.sh docs)
echo "dist/club-vyb-free-roam.zip"
