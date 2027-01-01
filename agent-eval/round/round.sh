#!/usr/bin/env bash
# round.sh <prompts.json> <round-name> [more run.py flags]: run prompts on a frozen copy of the binary and docs.
# PLOCEUS_BIN: another binary than target/release's (target/iter/ploceus, rebuilt in seconds).
# PLOCEUS_SIMULATION=off: strength, heat and motion checks are told as not solved, at once.
# What it makes goes under $PLOCEUS_ROUNDS (default ~/ploceus-rounds)/<round-name>.
set -eu
R=$(cd "$(dirname "$0")/../.." && pwd); T=${PLOCEUS_ROUNDS:-$HOME/ploceus-rounds}
f=$(realpath "$1"); name=$2; shift 2
mkdir -p "$T/$name/kit" "$T/$name/bin" "$T/tmp/work"
cp "${PLOCEUS_BIN:-$R/target/release/ploceus}" "$T/$name/bin/ploceus"
cp -r "$R/agent-eval/kit/." "$T/$name/kit/"
export PLOCEUS_EVAL_BIN=$T/$name/bin/ploceus PLOCEUS_EVAL_KIT=$T/$name/kit PLOCEUS_EVAL_WORK=$T/tmp/work TMPDIR=$T/tmp
exec python3 "$R/agent-eval/run.py" --tasks-file "$f" --label "$name" --model claude-opus-5-6 --effort medium \
  --budget 5 --timeout 2400 --no-judge --interview all --jobs "${JOBS:-2}" "$@"
