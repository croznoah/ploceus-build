#!/bin/bash
# sheets.sh <run dir> <out dir> [ids...]: a 4-view picture of each finished design, to judge by eye.
run=$1; out=$2; shift 2; mkdir -p "$out"
B=${PLOCEUS_BIN:-$(cd "$(dirname "$0")/../.." && pwd)/target/release/ploceus}; export PLOCEUS_WARM=off
ids=${@:-$(cd "$run"; for f in *.weave; do echo "${f%.weave}"; done)}
echo $ids | tr ' ' '\n' | xargs -P4 -I{} sh -c "f='$run/{}.weave'; [ -d '$run/{}.files' ] && for x in '$run'/{}.files/*.weave; do :; done; '$B' render \"\$f\" '$out/{}.png' --view iso,iso-back,front,right > '$out/{}.txt' 2>&1"
ls "$out"
