# Ploceus UI (Rust)

A 1:1 port of the Electron/Svelte app in `~/Documents/panda-build` to Rust:
[egui](https://github.com/emilk/egui)/eframe 0.38 on wgpu, with every control
custom-painted to match the old CSS. It runs on macOS (Apple silicon), Windows
and Linux (Wayland and X11). Real pieces: `.weave` files open, build and
rebuild with the kernel (`src/real.rs`, `src/code.rs`); the chat runs Ploceus's
agent, Claude through the Claude Agent SDK (see [Agent](#agent)); and the
agent's research browser (see [Research browser](#research-browser)). The stage
panels (Simulation, Parameters, motion, Hardware, builds, export, printer) read the
real build; designs only ever come from `.weave` files.

This crate is its own cargo workspace (own `Cargo.lock` and `target/`), so it
never touches the kernel/language crates in the repository root.

```bash
cd ui
cargo run                 # debug (deps are optimised, so it stays smooth)
cargo run --release
```

## Why egui + wgpu

- The 3D viewport renders straight into a wgpu texture (`src/viewer.rs`) that
  egui composites, with no copy back to the CPU and no webview.
- Immediate mode makes a fully custom look cheap: every widget here is a few
  painter calls that port the old CSS numbers directly.
- An idle window doesn't redraw, and the viewer only re-renders when the camera,
  size or scene changes.
- One codebase for all three platforms through winit; no system webview.
- Agent pictures (`ploceus render`, the MCP `build`) are drawn by `crates/ploceus-render`:
  headless wgpu on the same wgpu version as this app, with a CPU fallback that draws
  the same frame. To draw them in the app on the device it already has, make one
  renderer from the eframe render state,
  `real::agent_renderer(rs)` (which is
  `ploceus_render::gpu::Gpu::from_device` on the eframe device and queue), and
  call its `render_all` with `ploceus_render::Frame`s. The frames of the agent's
  sheets (projection, shading, edges, grid, labels) are built in
  `crates/ploceus-cli/src/view.rs`; moving that file into a library crate is the
  step left before the app can draw the very same sheets. The viewer's own meshes
  use the kernel's view-dependent display quality (`ploceus_kernel::display`, see `real.rs`).

## Layout

| File | What |
|---|---|
| `main.rs` | Window setup (frameless except on macOS, which keeps its traffic lights) |
| `app.rs` | `App` state, routing (Drive or editor), menus, toasts, screenshot harness |
| `theme.rs` | `app.css` tokens (light/dark), fonts, shadows, `color-mix`, theme shades |
| `widgets.rs` | Buttons, pills, segmented, tabs, toggles, fields, menus, text helpers |
| `icons.rs`, `lucide.rs` | Lucide icons rasterised with resvg at device resolution and tinted |
| `chrome.rs` | Window drag regions, window controls, resize edges |
| `drive.rs`, `drive_thumbs.rs` | Home screen and its design thumbnails |
| `settings.rs` | Settings dialog |
| `tutorial.rs`, `rename.rs` | The first-run tour and the Rename dialog |
| `blur.rs` | GPU gaussian blur (downsample + separable gaussian) for CSS `backdrop-filter` |
| `backdrop.rs` | Blurred backdrops: cards over the 3D view, and the page behind modals |
| `editor.rs` | Editor shell: design tabs, chat card, divider, stage card (Model … Files, History, Properties) |
| `chat.rs` | Chat pane (laid out like Claude Code's desktop app), thread list and composer |
| `history.rs`, `properties.rs` | The other side panes |
| `model_view.rs` | Model tab: toolbar, view cube, parts list, builds, measure, section |
| `params.rs`, `assembly.rs` | Parameters panel (the source's `param` lines, edits written back, range check) and the motion card (the design's joints posed through `ploceus_eval::motion`, W0570 ranges marked) |
| `simulation.rs`, `browser.rs`, `hardware.rs` | The other stage tabs (Hardware: the design's `hardware` lines as the build checked them, with the standard library's screw and nut models) |
| `files.rs` | File icons, size labels and Ploceus syntax colours for the Code tab (which lists the design's real folder), and shared CSS-like motion |
| `export.rs` | Export ▸ STL, 3MF, STEP: what `ploceus build --stl/--3mf/--step` writes, on a worker thread, into `exports/` beside the design |
| `viewer.rs` | wgpu renderer: lighting after the old three.js viewer, edges, bed, section, thumbnails |
| `models.rs` | Meshes for the 3D view (the kernel's) and their feature edges |
| `access.rs` | The agent's keys (0600 files in the config dir) and its model choice |
| `browser_setup.rs` | Downloads and installs Chromium on first launch |
| `browser_engine.rs` | Starts and stops the browser process, talks to it, reads its frames |
| `agent_browser.rs` | The agent's browser tools: search, open, read, act, screenshot, download |
| `agent_tools.rs`, `agent_tools/images.rs` | The agent's tools that live in the app, served to it as the MCP server `app` over HTTP on 127.0.0.1 (a random token per run): the browser tools, `download` (into `refs/`, in the shell's `/work` and the design folder), `view_image` (crop, pixel grid, PDF pages), `compare` (the design's edges over a reference image at its scale), `rectify` (a photo made true-scale) and `plan_parts` (boxes on the canvas until the parts are built) |
| `browser/` | `ploceus-browser`, the Chromium (CEF) process; `browser/src/proto.rs` is shared with the app |
| `agent.rs` | The agent: its venv setup, and the sidecar process each chat talks to |
| `agent/` | `ploceus_agent.py`, the sidecar (Claude Agent SDK for Python), its tests and `requirements.txt` |

## Simulation

Open `examples/cantilever_hook.weave` or `examples/loaded_bracket.weave` from
the repository root and select **Simulation**. Drag the divider to resize the
panel and double-click to reset it. **Setup** shows loads, supports and materials.
Click a face to inspect it or prefill the load test form. **Review in chat**
prepares a draft. **Add to the design** writes a movement check to the source.

**Results** shows the build's checks. Select a check to see its details and
location when available. For a supported, loaded part, opening Results also
runs a separate standard FEA study on a worker. Select surface stress or
displacement, hover to sample, click to pin a reading, or use the mesh and
section controls. Playback scales the static displacement vectors. The
legend and probe always report the solved values at full load.

Surface maxima include sharp-edge peaks. A design check can use a reduced
model, a different case or a filtered peak. Expand the check for its basis.
The fine study button leaves the design unchanged. **Runs** lists saved
structural results by part. Choose **Current setup** to return to the current
design. The title below the part switches between available load cases.
Earlier revisions show the saved surface without the current design's checks.
**Compare runs** compares the selected field with the latest other run for
that part. **Export report** saves Markdown in the design's `exports` folder.

Completed studies are stored under `simulation-v1` in the app configuration
directory, grouped by the design's file path. Reopening Results restores the
latest matching study for the part, case and source revision. Moving a design
to a new path starts a separate history.

## Agent

The chat's agent is Claude, run through the official Claude Agent SDK for
Python as a sidecar: `agent/ploceus_agent.py`, one process per chat, speaking JSON
lines over stdin/stdout (the protocol is at the top of the script).

- **Setup.** When a chat first opens, the app makes a venv of its own
  (`~/.local/share/Ploceus/agent/venv`, or the macOS/Windows equivalents)
  and installs `agent/requirements.txt` into it; the SDK brings its own Claude
  Code CLI. Nothing goes into the system Python. It needs Python 3.10+
  (`PLOCEUS_PYTHON` picks one).
- **The agent is the one the tests use.** `agent-eval/kit/system.md` is its
  system prompt and `agent-eval/kit/skills/` its skills (loaded from a staged
  folder, so nothing is added to the design's folder), `ploceus mcp` its `build`
  tool, with the tools and permissions of `agent-eval/run.py` (Read, Write,
  Edit, Glob, Skill, and Bash for `ploceus` only). It works in the design's
  folder; a design with no file gets `~/Documents/Ploceus/<date>-<id>/` and
  takes the `design.weave` the agent writes.
- **Models.** Sonnet (default) or Opus, or GPT, Gemini and Mistral through
  OpenRouter, with Low, Medium, High or Extra (`xhigh`) effort.
  The picker names the versions the aliases resolve to ("Sonnet 5.5"), asked of
  the first sidecar with no model call.
- **Sign-in.** A key saved in Settings › Model access (or the tour's last step):
  a `claude setup-token` token or an Anthropic API key, kept in
  `<config dir>/ploceus-build/claude-token`, and an OpenRouter key in
  `openrouter-key` beside it, each 0600 (`src/access.rs`), handed to the sidecar
  in its environment. Else `CLAUDE_CODE_OAUTH_TOKEN` or `ANTHROPIC_API_KEY`; else
  `~/.config/ploceus-eval/oauth-token`; else the Claude CLI's own login. Keys are
  never printed or logged. Settings' model and effort (`agent.json` there) are
  what new messages run on.
- **In the chat.** Thinking, replies and tool calls stream in; Enter while
  Ploceus works steers it, Esc or the stop button interrupts it. Each build or
  write of the design rebuilds the model at once. Tool calls with no text
  between them fold into one line ("Edited design.weave, built it 3 times")
  that opens to each call. A turn ends with its time, its cost at API prices
  (not charged on a subscription), the model Claude reported and the clock.
  The sidecar's stderr goes to `sidecar.log` beside the venv
  (`PLOCEUS_AGENT_TRACE=1` prints the events to the app's stderr).
- **Saved chats.** A design's chats, with Claude's session id, are kept beside
  its file in `.ploceus/<file>.chats.json` and come back when it opens; the next
  message resumes the session. If Claude's session store no longer has it, a new
  session starts and the chat says so.
- **Packaging.** `ui/dist.sh [dir]` builds both workspaces in release and
  assembles `dist/`: `ploceus-build`, `ploceus` (and `ploceus-browser` if built),
  `agent/` and `kit/`. The app finds them beside itself first, so the folder runs
  from anywhere.

| Variable | Effect |
|---|---|
| `PLOCEUS_AGENT_HOME=dir` | The agent's data folder (venv, staged kit, log) |
| `PLOCEUS_AGENT_SCRIPT`, `PLOCEUS_KIT`, `PLOCEUS_BIN` | Where the sidecar, the kit and `ploceus` are (default: beside the executable, else this source tree; build `ploceus` with `cargo build --release` at the root) |
| `PLOCEUS_DESIGNS=dir` | Where folders for new designs go |

```bash
"$HOME/.local/share/Ploceus/agent/venv/bin/python" -m unittest ui/agent/test_ploceus_agent.py   # protocol tests, no network
```

## Research browser

The agent looks up parts, datasheets and dimensions on the web, so the app
carries a real Chromium, embedded through [CEF](https://bitbucket.org/chromiumembedded/cef)
(the `cef` crate, pinned in `browser/Cargo.toml` and `browser/src/proto.rs`).

- **Setup.** On first launch the app downloads CEF's minimal build for the
  platform (Linux 340 MB, macOS arm 141 MB, Windows 181 MB) from CEF's CDN,
  checks its SHA-1 while streaming and unpacking it, and installs it under the
  app's data folder (`~/.local/share/Ploceus/browser`, `~/Library/Application
  Support/Ploceus/browser`, `%LOCALAPPDATA%\Ploceus\browser`). On
  Linux it strips libcef's debug info (1.4 GB → 480 MB). Drive shows progress, or
  a "Try again" if it fails; the rest of the app works meanwhile. EasyList and
  EasyPrivacy are fetched too, and refreshed weekly, for the ad blocker.
- **Lazy.** Nothing runs until the agent or the Browser tab needs a page. The
  browser then runs as its own process (`ploceus-browser`, plus Chromium's
  helpers, about 400 MB), and it quits after 10 minutes unused. The next use
  starts it again (in a fraction of a second) and reopens the last page. Cookies
  persist in the profile, so sites that challenged it once (eBay, Cloudflare)
  usually let it straight in afterwards.
- **A real browser.** Offscreen rendering with the GPU, a persistent profile,
  no automation flags or DevTools protocol: page scripts run through the
  renderer's own V8 context, and clicks and typing go in as real input events
  (key down, character, key up), so pages see what a person would do. Bot
  checks that pass on their own (Cloudflare's wait page, eBay's) are waited out.
  Downloads go through the browser's own network stack and cookies.
- **Process boundary.** The app and `ploceus-browser` speak newline-delimited JSON
  over stdin/stdout (`browser/src/proto.rs`); frames come through a shared memory
  file (`/dev/shm` on Linux) guarded by a sequence number. If the app goes away,
  the browser sees its stdin close and quits.
- **Browser tab.** Shows the live page; the user can click, scroll and type in it
  at any time, for example to sign in or pass a check the agent cannot.

```bash
cargo build --release -p ploceus-browser   # the browser process (also fetches CEF for dev runs)
cargo build --release                    # the app
```

In a dev build, cef-dll-sys has already put CEF next to `target/release/`, so the
app uses that and downloads nothing. Hooks for testing:

| Variable / flag | Effect |
|---|---|
| `PLOCEUS_BROWSER_HOME=dir` | Use `dir` instead of the app's data folder (runtime, profile, lists) |
| `PLOCEUS_BROWSER_SETUP_FAKE=1` | Pretend to download, to see the setup states |
| `ploceus-build --browse "open URL ;; type! 1 words ;; shot out.jpg"` | Run agent browser steps headless and print what the agent would read; steps are `open`, `read`, `search`, `click`, `type`, `type!` (type and submit), `enter`, `scroll`, `back`, `forward`, `download DIR REFS`, `shot FILE`, `wait S` |
| `PLOCEUS_ACT=browse:URL` | In a screenshot run, open a page in the Browser tab (`PLOCEUS_SHOT_DELAY=s` waits for it) |
| `ploceus-build --tools-server` | Serve the agent's app tools without a window: prints `{"url", "token"}` and serves until stdin closes. Give both to the sidecar as `PLOCEUS_TOOLS_URL` and `PLOCEUS_TOOLS_TOKEN` (the app does this itself) |
| `PLOCEUS_ACT=plan:parts.json` | In a screenshot run, show a `plan_parts` list on the open design |

Chromium's sandbox confines the page processes (renderers, GPU, utilities),
so a hostile page cannot reach the user's files, on every platform:

- **Linux:** Chromium's namespace sandbox. Renderers run in their own user
  namespace under a seccomp filter; no setuid helper is installed.
- **Windows:** CEF's sandbox launcher. The browser is also built as a library,
  `ploceus_browser.dll`. At setup, CEF's `bootstrap.exe` is copied beside it as
  `ploceus_browser.exe`; that launcher sets up the sandbox, loads the DLL and calls
  its `RunWinMain`. Ship `ploceus_browser.dll` beside `ploceus-build.exe` (cargo
  builds it next to `ploceus-browser.exe`). Without it the plain `ploceus-browser.exe`
  runs, unsandboxed. When the app is code-signed, sign the DLL with the same
  certificate.
- **macOS:** each helper app loads `libcef_sandbox.dylib` from the framework
  and enters the sandbox before anything else. Setup builds the `Ploceus
  Browser.app` bundle that puts the framework where the helpers find it.

If the sandbox pieces are missing, the browser still runs, and the app prints
`[browser] running without Chromium's sandbox` to stderr.

Not done yet:

- Windows and macOS have been type-checked from Linux
  (`cargo check --target … --features cef/dox` for the browser) but not built
  or run on either. The first run on each should confirm the browser starts
  sandboxed: that stderr line must be absent, and on Windows Process Explorer's
  Integrity column shows the renderers as Untrusted (or AppContainer); on macOS
  Activity Monitor's Sandbox column shows Yes for the helpers.
- macOS release builds will need the helper apps signed and notarized along
  with the app.
- On Linux, pages render through X11 (XWayland on Wayland desktops), because
  Chromium's Wayland backend ignores the pixel density offscreen pages report.
  With no display at all they render headless.

## Screenshots

`PLOCEUS_SHOT=out.png` renders for a few frames, saves a screenshot and quits;
`PLOCEUS_SCENE` puts the UI in a named state and `PLOCEUS_THEME=dark` switches theme.
In shot mode the window is zoomed to 1560 points wide so shots line up with
the old app's 1560×980 captures.

```bash
PLOCEUS_SCENE=editor-gearbox-properties PLOCEUS_SHOT=/tmp/shot.png cargo run
```

Scenes: `drive-list`, `drive-menu`, `drive-sort`, `drive-starred`, `settings`,
`editor-chat`, `editor-threads`, `editor-history`, `editor-properties`,
`editor-gearbox[-properties]` (opens the first two `PLOCEUS_OPEN` designs), `editor-new`, `editor-new-nochat`,
`panel-hardware`, `panel-simulation`, `panel-browser`, `panel-code` (or `panel-files`),
`panel-params`, `model-measure`, `model-section`,
`model-explode`, `menu-model-picker`, `menu-context`, `tutorial[-<step>[-<variant>]]`,
`rename`, `rename-exit`. Editor scenes open the designs given in `PLOCEUS_OPEN`
(design 1 is the first; a scene containing `enclosure` opens the first three);
with none, the app stays on Home. There are no sample designs.

Other hooks:

- `PLOCEUS_ACT=a,b:arg`: actions run once the scene has settled (frame 32), e.g.
  `theme`, `layout` (assembled / exploded), `explode`, `measure`, `measure-faces:<part>.<face>+…`, `section`, `build`, `params`,
  `tutorial`, `rename`. The builds card lists this session's builds of the open file (what started each, what it changed, checks passed): `earlier[:n]` shows an earlier one. `focus:<PARAM>` acts as hovering a parameter (the parts it
  doesn't shape fade), `features:<part>` opens a part's feature list.
- `PLOCEUS_FREEZE=<s>`: every animation reports `s` seconds since it started, to
  capture motion mid-way. `PLOCEUS_ANIM_FREEZE=<s>` is the per-module variant
  used by the tour, Rename dialog, history, browser and parameters panel
  (see each module for details).
- `PLOCEUS_TOUR=1` shows the first-run tour even if it was seen (the flag is
  `tutorial-seen` in the config dir: `~/.config/ploceus-build`,
  `~/Library/Application Support/ploceus-build` or `%APPDATA%\ploceus-build`). It
  never shows by itself in screenshot runs.
- `PLOCEUS_BENCH=1` prints `first-frame` on stdout once the first frame has been
  presented, for timing startup from outside.
- `PLOCEUS_INPUT="ms:move:x:y,ms:down,ms:up,ms:wheel:dy,ms:swipe:dy,ms:lift,ms:text:abc,ms:paste-image:/tmp/reference.png,ms:key:Enter"` plays input at
  milliseconds after launch (positions in points), for testing hover, drag and
  their motion without a real mouse. `PLOCEUS_FRAMELOG=1` prints every frame's time
  (and the window size), and `PLOCEUS_EXIT_MS=<ms>` closes the window.
- Extra `PLOCEUS_ACT` actions: `maximize` (the window) and `bed` (turn the print bed
  on for every design; it is off by default).
- Opened files: acts wait until they have built. `param:w=48` sets a parameter as
  typing it would (rewrites the source and rebuilds), `param:ranges` runs the range
  check, `joint:lid=60` opens the motion card with that joint moved. `tab:hardware` (or `simulation`, `code`, `history`) switches the stage tab.

## Backdrop blur

CSS `backdrop-filter: blur(r)` is a gaussian with σ = r over what is behind.

- Over the 3D view, a card calls `widgets::backdrop_blur` (or `card_blur`) with
  its CSS radius. The view keeps a blurred copy of its texture per radius asked
  for in the last two passes, and recomputes it only when the view re-renders.
  The card draws that texture clipped to its rounded rect.
- Behind Settings and Rename, `backdrop::modal_backdrop` draws
  the page blurred by 6px under the scrim. The page's own shapes are re-rendered
  at half resolution into a texture and blurred, only when they change, so the
  backdrop stays live (a theme switch shows through without a flash). The tour has no blur: a plain dark shadow, which fades
  with its open and close animation.
- `blur.rs` downsamples by 2–8× so σ lands at 2–4 texels, then runs two
  gaussian passes. Idle frames cost nothing.

`tools/cmp.py old.png new.png x0 y0 x1 y1 out.png` stacks the same region of an
old and a new shot for comparison.

## Regenerating assets

- Icons: `node tools/icons.mjs ~/Documents/panda-build src/lucide.rs` pulls every
  Lucide icon the old renderer imports from its `node_modules`.
- Fonts: Figtree and JetBrains Mono are variable fonts in the old app; egui needs
  static instances, made with
  `uv run --with fonttools --with brotli tools/fonts.py ~/Documents/panda-build/node_modules assets/fonts`.
