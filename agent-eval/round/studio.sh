#!/bin/bash
# studio.sh <run dir> <out dir> [--opts "render options"]: one studio picture of each design and a sheet of them all.
run=$1; out=$2; opts=${4:---view iso}; mkdir -p "$out"
B=${PLOCEUS_BIN:-$(cd "$(dirname "$0")/../.." && pwd)/target/release/ploceus}; export PLOCEUS_WARM=off
find "$run" -maxdepth 1 -name '*.weave' -printf '%f\n' | sort | sed 's/\.weave$//' | xargs -P5 -I{} sh -c "timeout 60 '$B' render '$run/{}.weave' '$out/{}.png' --style studio $opts > '$out/{}.txt' 2>&1"
cd "$out" && montage -label '%t' [a-z]*.png -tile 4x -geometry 460x460+4+4 sheet.jpg 2>&1 | head -2
