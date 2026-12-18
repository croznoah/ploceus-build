# Panda Build UI (Rust)

A 1:1 port of the Electron/Svelte app in `~/Documents/panda-build` to Rust:
[egui](https://github.com/emilk/egui)/eframe 0.38 on wgpu, with every control
custom-painted to match the old CSS. It runs on macOS (Apple silicon), Windows
and Linux (Wayland and X11). Everything shown is **dummy data**
(`src/data.rs` and each panel's own module); nothing talks to the kernel or the
agent yet.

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
| `editor.rs` | Editor shell: design tabs, side card, divider, stage card |
| `chat.rs` | Chat pane, thread list and composer |
| `history.rs`, `properties.rs` | The other side panes |
| `model_view.rs` | Model tab: toolbar, view cube, parts list, builds, measure, section |
| `params.rs`, `assembly.rs` | Parameters panel and exploded-view card |
| `simulation.rs`, `browser.rs`, `files.rs`, `hardware.rs` | The other stage tabs |
| `viewer.rs` | wgpu renderer: lighting after the old three.js viewer, edges, bed, section, thumbnails |
| `models.rs` | Procedural dummy meshes for each design |

## Screenshots

`PANDA_SHOT=out.png` renders for a few frames, saves a screenshot and quits;
`PANDA_SCENE` puts the UI in a named state and `PANDA_THEME=dark` switches theme.
In shot mode the window is zoomed to 1560 points wide so shots line up with
the old app's 1560×980 captures.

```bash
PANDA_SCENE=editor-gearbox-properties PANDA_SHOT=/tmp/shot.png cargo run
```

Scenes: `drive-list`, `drive-menu`, `drive-sort`, `drive-starred`, `settings`,
`editor-chat`, `editor-threads`, `editor-history`, `editor-properties`,
`editor-gearbox[-properties]`, `editor-new`, `editor-new-nochat`,
`panel-hardware`, `panel-simulation`, `panel-browser`, `panel-files`,
`panel-params`, `model-measure`, `model-section`, `model-print`,
`model-explode`, `menu-model-picker`, `menu-context`, `tutorial[-<step>[-<variant>]]`,
`rename`, `rename-exit`. An editor scene containing `enclosure` opens the PCB
enclosure (two builds).

Other hooks:

- `PANDA_ACT=a,b:arg`: actions run once the scene has settled (frame 32), e.g.
  `theme`, `layout`, `measure`, `section`, `changes`, `build`, `params`,
  `tutorial`, `rename`. The builds card has dummy states: `earlier[:n]` shows an
  earlier build, `new-build` lands a build (its step scales in), `live` pulses
  the next step. `focus:<PARAM>` acts as hovering a parameter (the parts it
  doesn't shape fade), `features:<part>` opens a part's feature list.
- `PANDA_FREEZE=<s>`: every animation reports `s` seconds since it started, to
  capture motion mid-way. `PANDA_ANIM_FREEZE=<s>` is the per-module variant
  used by the tour, Rename dialog, history, files, browser and parameters panel
  (see each module for details).
- `PANDA_TOUR=1` shows the first-run tour even if it was seen (the flag is
  `tutorial-seen` in the config dir: `~/.config/panda-build`,
  `~/Library/Application Support/panda-build` or `%APPDATA%\panda-build`). It
  never shows by itself in screenshot runs.
- `PANDA_BENCH=1` prints `first-frame` on stdout once the first frame has been
  presented, for timing startup from outside.
- `PANDA_INPUT="ms:move:x:y,ms:down,ms:up,ms:wheel:dy"` plays pointer events at
  milliseconds after launch (positions in points), for testing hover, drag and
  their motion without a real mouse. `PANDA_FRAMELOG=1` prints every frame's time
  (and the window size), and `PANDA_EXIT_MS=<ms>` closes the window.
- Extra `PANDA_ACT` actions: `maximize` (the window) and `bed` (turn the print bed
  on for every design; it is off by default).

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
