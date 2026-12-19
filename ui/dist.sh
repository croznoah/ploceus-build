#!/usr/bin/env bash
# Assemble a runnable Panda Build folder: ui/dist.sh [out-dir]   (default: dist/ at the repo root)
#
#   dist/panda-build        the app
#   dist/panda              the kernel's CLI (build, render, mcp) the agent drives
#   dist/panda-browser      the research browser, if it was built (cargo build -p panda-browser)
#   dist/agent/             the agent sidecar (panda_agent.py, requirements.txt)
#   dist/kit/               the agent's system prompt and skills
#
# The app looks for these beside itself before the source tree, so the folder runs
# from anywhere. Its Python venv and the browser's Chromium are set up at first use
# in the app's data folder, not here.
set -euo pipefail

ui="$(cd "$(dirname "$0")" && pwd)"
repo="$(dirname "$ui")"
out="${1:-$repo/dist}"
exe=""
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) exe=".exe" ;; esac

echo "Building the kernel CLI (release)..."
cargo build --release --manifest-path "$repo/Cargo.toml" -p panda-cli
echo "Building the app (release)..."
cargo build --release --manifest-path "$ui/Cargo.toml"

rm -rf "$out"
mkdir -p "$out/agent" "$out/kit"
cp "$ui/target/release/panda-build$exe" "$out/"
cp "$repo/target/release/panda$exe" "$out/"
if [ -f "$ui/target/release/panda-browser$exe" ]; then
  cp "$ui/target/release/panda-browser$exe" "$out/"
else
  echo "note: no panda-browser build (cargo build --release -p panda-browser in ui/); the app runs without the research browser" >&2
fi
cp "$ui/agent/panda_agent.py" "$ui/agent/workbench.py" "$ui/agent/requirements.txt" "$out/agent/"
# -L: the skills are copied, not linked back into the source tree.
cp -RL "$repo/agent-eval/kit/skills" "$out/kit/"
cp "$repo/agent-eval/kit/system_freehand.md" "$out/kit/"

echo "Assembled $out:"
(cd "$out" && find . -maxdepth 2 | sort)
