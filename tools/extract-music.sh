#!/usr/bin/env bash
# Cuts DJ Stevie J's sets out of YOUR copy of the game for the Club VYB mod.
# Usage: tools/extract-music.sh GAME_FOLDER [OUTPUT_FOLDER]
# Needs vicerpf (https://github.com/0x000NULL/vicerpf) and ffmpeg with libopus.
# Set VICERPF=/path/to/vicerpf if it is not on PATH. The game folder is only read.
set -euo pipefail

game=${1:?Usage: $0 GAME_FOLDER [OUTPUT_FOLDER]}
out=${2:-${XDG_DATA_HOME:-$HOME/.local/share}/PengVIn/mods/.pengvin/data/vise/user-scripts/club_vyb_audio}
vicerpf=${VICERPF:-vicerpf}
for tool in "$vicerpf" ffmpeg; do
    command -v "$tool" >/dev/null || { echo "Missing program: $tool" >&2; exit 1; }
done
[ -f "$game/audio.rpf" ] || { echo "No audio.rpf in: $game" >&2; exit 1; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
echo "Reading the game's audio..."
"$vicerpf" convert "$game/audio.rpf/sfx/core.radiostation.club_vyb_stevie_j.rpf" -r -o "$tmp/raw" </dev/null

# name, id of the music stream (the other two streams of each set are crowd noise), start, end, parts, seconds per part
while read -r name id start end parts len; do
    src=$(find "$tmp/raw" -name "*_$id.opus" -print -quit)
    [ -n "$src" ] || { echo "Set $name ($id) not found: a different game version?" >&2; exit 1; }
    ffmpeg -v error -nostdin -y -i "$src" -ar 48000 -c:a pcm_s16le \
        -af "atrim=start=$start:end=$end,asetpts=PTS-STARTPTS,volume=5.5dB,alimiter=limit=0.95:level=false:attack=3:release=60" \
        "$tmp/$name.wav"
    mkdir -p "$tmp/new"
    for ((i = 1; i <= parts; i++)); do
        from=$(awk "BEGIN { print ($i - 1) * $len }")
        to=""
        ((i == parts)) || to=":end=$(awk "BEGIN { print $i * $len }")"
        ffmpeg -v error -nostdin -y -i "$tmp/$name.wav" -af "atrim=start=$from$to,asetpts=PTS-STARTPTS" \
            -c:a libopus -b:a 128k "$tmp/new/vyb_${name}_$(printf %02d "$i").opus"
    done
    echo "$name: $parts parts"
done <<'SETS'
set03 01ae6157 0 303 5 60
p3 0dbfce2a 2.2 131.1 2 64.5
party 0582dfac 0 781.4 13 60
main 16b32680 6.0 1207.4 20 60
SETS

mkdir -p "$out"
cp "$tmp"/new/*.opus "$out/"
echo "Done: $out"
