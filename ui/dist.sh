#!/usr/bin/env bash
# Assemble a runnable Ploceus folder: ui/dist.sh [out-dir]   (default: dist/ at the repo root)
#
#   dist/ploceus-build        the app
#   dist/ploceus              the kernel's CLI (build, render, mcp) the agent drives
#   dist/ploceus-browser      the research browser, if it was built (cargo build -p ploceus-browser)
#   dist/agent/             the agent sidecar (ploceus_agent.py, providers/, requirements.txt)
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
cargo build --release --manifest-path "$repo/Cargo.toml" -p ploceus-cli
echo "Building the app (release)..."
cargo build --release --manifest-path "$ui/Cargo.toml"

rm -rf "$out"
mkdir -p "$out/agent" "$out/kit"
cp "$ui/target/release/ploceus-build$exe" "$out/"
cp "$repo/target/release/ploceus$exe" "$out/"
if [ -f "$ui/target/release/ploceus-browser$exe" ]; then
  cp "$ui/target/release/ploceus-browser$exe" "$out/"
else
  echo "note: no ploceus-browser build (cargo build --release -p ploceus-browser in ui/); the app runs without the research browser" >&2
fi
cp "$ui/agent/ploceus_agent.py" "$ui/agent/workbench.py" "$ui/agent/requirements.txt" "$out/agent/"
mkdir -p "$out/agent/providers"
cp "$ui"/agent/providers/*.py "$out/agent/providers/"
cp "$repo/LICENSE" "$out/"
cp -R "$repo/licenses" "$out/licenses"
cp "$ui"/assets/fonts/*-OFL.txt "$out/licenses/"
# -L: the skills are copied, not linked back into the source tree.
cp -RL "$repo/agent-eval/kit/skills" "$out/kit/"
cp "$repo/agent-eval/kit/system_freehand.md" "$out/kit/"

echo "Assembled $out:"
(cd "$out" && find . -maxdepth 2 | sort)
