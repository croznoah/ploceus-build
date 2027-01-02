# Ploceus UI (Rust)

The desktop app: [egui](https://github.com/emilk/egui)/eframe 0.38 on wgpu, with every
control custom-painted (it began as a port of a web app, so its sizes and motion are written
as CSS values). It runs on macOS (Apple silicon), Windows
and Linux (Wayland and X11). Real pieces: `.weave` files open, build and
rebuild with the kernel (`src/real.rs`, `src/explorer.rs`); the chat runs Ploceus's
agent, your own Claude Code, Codex or Antigravity (see [Agent](#agent)); and the
agent's research browser (see [Research browser](#research-browser)). The stage
panels (Checks, motion, Assembly, builds, export, printer) read the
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
  painter calls that use CSS numbers directly.
- An idle window doesn't redraw, and the viewer only re-renders when the camera,
  size or scene changes.
- One codebase for all three platforms through winit; no system webview.
- Agent pictures (`ploceus render`, the MCP `build`) are drawn by `crates/ploceus-render`:
  headless wgpu on the same wgpu version as this app, with a CPU fallback that draws
  the same frame. The viewer's own meshes
  use the kernel's view-dependent display quality (`ploceus_kernel::display`, see `real.rs`).

## Layout

| File | What |
|---|---|
| `main.rs` | Window setup (frameless except on macOS, which keeps its traffic lights) |
| `app.rs` | `App` state, routing (Drive or editor), menus, toasts, screenshot harness |
| `app/film.rs` | Demo videos: plays a script of what somebody does and films it |
| `system_theme.rs` | Whether the desktop is dark, for the System theme (Linux: asked of the settings portal) |
| `theme.rs` | `app.css` tokens (light/dark), fonts, shadows, `color-mix`, theme shades |
| `widgets.rs` | Buttons, pills, segmented, tabs, toggles, fields, menus, text helpers |
| `icons.rs`, `lucide.rs` | Lucide icons rasterised with resvg at device resolution and tinted |
| `chrome.rs` | Window drag regions, window controls, resize edges |
| `home.rs`, `drive_thumbs.rs` | Home screen (New, Open, Import and the recent designs) and its design thumbnails |
| `settings.rs` | Settings: General, Agents and About |
| `reset.rs` | Settings › General › Reset: deletes what Ploceus keeps, and restarts it as new |
| `prefs.rs` | What Settings › General keeps, and the chat's size (`preferences.json` in the settings folder) |
| `alerts.rs`, `awake.rs` | Desktop notifications and chimes; keeping the computer from sleeping |
| `tutorial.rs`, `tutorial/desk.rs`, `tutorial/art.rs` | The first-run tour: its welcome and card, what its stops show, and the picture beside the agents on the last. Its designs (`assets/tour/`) are open in an `App` of its own, from a temporary folder, and drawn by the editor's own views |
| `rename.rs` | The Rename dialog (from the menu, or a design tab's own: right-click it) |
| `blur.rs` | GPU gaussian blur (downsample + separable gaussian) for CSS `backdrop-filter` |
| `backdrop.rs` | Blurred backdrops: cards over the 3D view, and the page behind modals |
| `editor.rs` | Editor shell: design tabs, chat card, divider, stage card (Model … Files, History). A new design is its chat alone, centered, until its first part is there; then the chat goes to its place and the stage comes in |
| `chat.rs` | Chat pane (laid out like Claude Code's desktop app), thread list and composer |
| `shows.rs`, `chat/shows.rs` | What the agent can show of the design (its `show` tool): the view the canvas goes to, and the card of it in the reply, or the line that the canvas went there. A card draws the model's own controls: while the chat is drawn the model lends it its state, and has it back after, so there is one of each control |
| `history.rs` | The History pane: the design's git repository, with its commits, branches, and push and pull |
| `save_bar.rs` | The right end of the bar over a design: its branch and how that stands with the remote, how much is not saved, and Save, or once it is saved Push or Pull |
| `changes.rs` | What is not saved, file by file and line by line, and how Files shows it |
| `explorer.rs`, `explorer/` | The Files tab: the design's folder as a tree, with what is not saved and what is out of date said on each file, the editor or the file as it looks beside it, and under the tree the open file's details or, of a `.weave` file, its last build with how many errors and warnings it has, and what it holds. Those are underlined in the text, and said where the pointer rests on them |
| `pages.rs` | The window with its pages down the side that Settings is |
| `model_view.rs` | Model tab: toolbar, view cube, section, clicking parts and faces, showing the open part alone; and Parts, Motion and Checks, which share its camera, section and hidden parts |
| `model_view/deck.rs` | The one card at the left of the Model tab: the switch between Parts, Motion and Checks on its top line, folding it to that line, and how it goes from what one of the three shows to the next |
| `model_view/fit.rs` | Framing the model in the room beside the card, and keeping it fitted as that room changes |
| `model_view/menu.rs` | The parts menu: every part, the design's groups of them (`group` lines), each a row that opens a page and shows them alone, and a page for each part with its size and its features, each with a menu to rename, copy or delete it |
| `model_view/lent.rs` | The page of a part and the sliders of a design's numbers, as the chat has them |
| `model_view/measure.rs` | What a feature, a face or two faces measure (size, area, diameter, distance, angle), and the dimensions drawn on the model |
| `model_view/ruler.rs`, `model_view/solids.rs`, `model_view/tools.rs` | The ruler, which measures between points (or straight across, square to an edge or a side), along edges and from side to side; what is in the way of its lines; the cards of the tools |
| `model_view/hand.rs` | Editing on the model: sizes typed over or dragged, sides pulled, holes moved, undo and redo, and what is said when a change goes wrong; the half of a part that goes out of the way for the foam or lattice inside it to be seen; and when the sizes show (while the pointer is on what is selected, and a moment after it is) |
| `model_view/hand/` | `trace.rs` finds the number in the `.weave` a size comes from, by trying; `write.rs` changes the text (a shape that is added can be cut out, and back); `numbers.rs` finds the numbers of any feature, `sizes.rs` those the agent names for a slider, and `adjust.rs` is the pill they are all changed on ("Change numbers" in its menu); `bar.rs` draws that pill; `made.rs` is the menus of what a part is made of and how it is printed, and `paint.rs` the card its color is picked on (what a material comes in is one list there, in the order of the rainbow), with `dropper.rs` to pick one from anywhere on the screen; `scrub.rs` is a number dragged from side to side, on the model, on the pill or on the part's card; `edge.rs` pulls the side at an edge, one way or the other by its two arrows, and `slide.rs` keeps the side across from it where it is; `moves.rs` is the handle a feature is moved by, with its three arrows (one of several, all of a pattern, or with what a part begins with all of that part); `others.rs` is what else goes by a number that is changed: it is lit, with where it was in dashes, and said by name, before it is taken hold of as well as while it is; `ahead.rs` is how far what is dragged is from where it is built so far (while a hand is on it `real.rs` builds the shapes alone, and the checks once it rests or lets go); `step.rs` is how far a number goes at a time; `flat.rs` is a flat side and the places on it, `rows.rs` the menu of a feature |
| `viewer/morph.rs` | A part on its way from one build to the next, so that a change of size is seen to happen |
| `viewer/nudge.rs` | What is dragged, drawn where the pointer has it before it is built there |
| `model_view/reveal.rs` | Which parts to see through so that what the parts menu is on can be seen |
| `assembly.rs` | Motion: the card with the design's joints (or that nothing moves yet), posed through `ploceus_eval::motion`, W0570 ranges marked |
| `simulation.rs` (Checks), `browser.rs` | Checks, drawn over the Model tab's view; the Browser tab |
| `assemble.rs` | The Assembly tab. `assemble/plan.rs` sorts a build's parts by how each is made and what is bought, off the UI thread, and lays the printed ones on beds; its three pages are `make.rs` and `beds.rs` (Make: the beds, and what is cut, bent or machined), `buy.rs` (Buy: the shopping list, with the browser beside it for a thing's page or to look for one; "Use this page" writes the page into the design) and `guide.rs` (Build: the steps, which come from `ploceus_eval::guide`, by the design's `assembly { }` or worked out from its shapes). `sites.rs` gives a link its site's name and icon: about 75 names are known, the rest and every icon are asked of the site itself and kept for 90 days. `marks.rs` is where two glued parts touch, drawn on them in 3D. `dialog.rs` is a part's window (the part to turn, what is wrong with it, and its drawing by `sheet.rs` and its files, or of a bought one its sizes and where it goes; the parts menu opens that one too) and what an export writes, `files.rs` what it exports, `kept.rs` what it keeps between runs (`assembly.json` in the settings folder: what is ticked off, the print colour, bed and file type) |
| `hardware.rs` | What a design buys, as the parts menu and the Assembly tab show it: pictures drawn on worker threads by `hardware/shelf.rs` when first seen and kept; a click opens one in the window made parts have, with what `hardware/detail.rs` says of it: its sizes, where it goes, and the part in 3D |
| `portal.rs` | What the desktop's portal asks for on Linux: a file, where to save one, a color |
| `files.rs` | File icons, size labels and Ploceus syntax colours for the Files tab (which lists the design's real folder), and shared CSS-like motion |
| `export.rs` | Export ▸ STL, 3MF, STEP, DXF, Drawing and Everything, on a worker thread, by what the Assembly tab exports with (`assemble/files.rs`). Every file goes into `exports/` beside the design, in a folder for what it is for |
| `exports.rs` | What was exported from a design, for the Files tab: whether the design has moved on from a file, exporting it again, a ZIP to send and copying to USB. `exports/record.rs` is what a file says of itself (what it is for, the design and version, its parts as they were), written into the STEP, DXF, 3MF, ZIP and PDF and into `exports/exports.json`, which is made again from the files when it is lost; `exports/look.rs` reads a file to show it; `exports/usb.rs` finds USB drives and copies to them (Linux by `udisksctl`, macOS by `diskutil`, not on Windows; `PLOCEUS_USB=<folder>` stands in for a drive) |
| `viewer.rs` | wgpu renderer: lighting, edges, bed, section, thumbnails |
| `models.rs` | Meshes for the 3D view (the kernel's) and their feature edges |
| `access.rs` | The model and effort new messages run on |
| `endpoint.rs` | The custom endpoint: its address, key and models |
| `providers.rs` | Claude Code, Codex and Antigravity: which are installed and signed in, their models, and the sign-in rows Settings and the tour share |
| `browser_setup.rs` | Asks for, installs and removes Chromium |
| `browser_engine.rs` | Starts and stops the browser process, talks to it, reads its frames |
| `agent_browser.rs` | The agent's browser tools: search, open, read, act, screenshot, download |
| `agent_tools.rs`, `agent_tools/images.rs` | The agent's tools that live in the app, served to it as the MCP server `app` over HTTP on 127.0.0.1 (a random token per run): the browser tools, `download` (into `refs/`, in the shell's folder and the design's), `view_image` (crop, pixel grid, PDF pages), `compare` (the design's edges over a reference image at its scale) and `rectify` (a photo made true-scale) |
| `browser/` | `ploceus-browser`, the Chromium (CEF) process; `browser/src/proto.rs` is shared with the app |
| `agent.rs` | The agent: its venv setup, and the sidecar process each chat talks to |
| `agent/` | `ploceus_agent.py`, the sidecar, `providers/` (one file per agent), `workbench.py` (its shell), its tests and `requirements.txt` |

## Checks

Open `examples/loaded_bracket.weave` from the repository root and switch the Model tab to
**Checks**, at the top of the card over the model. It lists each question the build answers
(Strength, Fatigue, Printability, Fit & clearance, Size & weight, Heat, Heat stress,
Parts together, Flexing, Vibration, Material to spare, Stability, Water, Motion, and
Other when the design has such checks), what needs
attention first. Each is **Failed**, **Warning**, **Passed**, **Measured** (known, with
nothing to hold it to) or **Not tested** (nothing asks for it, or the check could not run,
and why). `simulation/answers.rs` sorts every check and warning into its
row and words the answers. Its test fails when a check in `ploceus_eval::codes`
has no row.

Click a row for its page; the arrow at the card's top folds the card to the switch. **Strength**
(`simulation/strength.rs`) shows one load case at a time: its safety factor and
largest displacement beside what the design's checks ask for, and the places most
stressed, named after the feature they are on. The model is coloured by a 3D solve
run on a worker, with the load, what holds it, and the place picked marked over it
(`simulation/viewport.rs`). The scale under it switches between stress and
displacement, goes to the peak, and plays the bending. Under **Assumptions** are the
load, the face it pushes on and the face that holds the part, to read and to hide in the
view. The safety factor comes from the
build (`Model::strength`), which can use a formula; **Simulation details** has how
the 3D solve was made and what it noted. **Export report** writes a PDF with a picture of the view (`simulation/report.rs`), into the design's `exports` folder.
**Printability** turns the model to show what needs support.

**Fatigue** and **Heat** colour the model too (`simulation/field.rs`). Fatigue takes the
stress solve of the check's load case and shows how much of its limit each place uses:
one over the check's factor, so 100% lasts just as long as asked. Heat shows the
temperatures the build found (`Model::heat`) on the parts' own faces, and lists the hottest
place of each part, settled or as it warms and cools.

**Vibration**, **Heat stress**, **Parts together**, **Flexing** and **Material to spare**
(`simulation/study.rs`) each run a study of their own (`ploceus_eval::studies`), as the check
picked on the page asks for it, or as fits the design when it has none. `study.rs` turns a result
into colours, a headline, figures and marked places. The rest of the pages answer with one number
and have no colours.

Keep the pages short: cards (`panel::cards`), tags and rows, not paragraphs. The agent explains.

While the agent's commands simulate something, the chat says what, in line (`chat/sims.rs`): only
what is worked on now, not what waits its turn. The commands note it in a folder the app names in
`PLOCEUS_RUNNING` (`ploceus_eval::running`). The pill of the command opens to it, and once it is
over is a pill again, marked with how it went, which folds away with the rest of the work
(`chat/build.rs`). How each simulation came out is in Checks, not in the chat. **Ask agent**, and
what the chat offers when a load case fails (`chat/strength.rs`), fill the composer.

How the parts print (the printer's build volume, infill, walls, and each part's material and side
on the bed) is in the `.weave` source: the agent writes it, or the Files tab. What Checks changes is
written there too (`simulation/source.rs`), and the design rebuilds. Infill and walls count in strength, weight and heat. A design that gives no
infill is taken as solid.

Completed solves are stored under `simulation-v1` in the app configuration
directory, grouped by the design's file path. Reopening Strength restores the
latest matching solve for the part, case, source revision and engine (`runs::ENGINE`,
which moves on when the engine's answers change). Moving a design
to a new path starts a separate history.

## Agent

The chat's agent is the user's own Claude Code, Codex or Antigravity: Ploceus runs the program
installed on the computer, unmodified, on its own sign-in, and gives it Ploceus's prompt and tools.
`agent/ploceus_agent.py` is the sidecar between them, one process per chat, speaking JSON lines
over stdin/stdout (the protocol is at the top of the script). Each has a file in `agent/providers/`:

| Agent | How it is run | Install |
|---|---|---|
| Claude | `claude`, through the Claude Agent SDK for Python | [Claude Code](https://code.claude.com/docs/en/setup) |
| Codex | `codex app-server` (JSON-RPC) | [Codex CLI](https://learn.chatgpt.com/docs/codex/cli) |
| Antigravity | `agy acp` (Agent Client Protocol), 1.5.26 or newer | [Antigravity CLI](https://antigravity.google/docs/getting-started) |

- **Sign-in.** Settings › Agents (or the tour's last step) shows which are installed and signed in.
  **Sign in** runs that program's own sign-in, in the browser (`claude auth login`, Codex's
  `account/login/start`, `agy login`); one done in a terminal counts too. Ploceus never sees a
  password, and never reads, keeps or passes on their tokens. The one thing it relays is the one-time
  code Claude's page may show, to Claude Code.
- **Custom endpoint.** Settings › Agents › Custom endpoint takes an address, a key and model names,
  for OpenRouter (**Use OpenRouter** fills in its address), a company gateway, or a model server on
  this computer or network. Claude Code or Codex does the work, so one of them must be installed
  (not signed in): Claude Code for an endpoint that speaks Anthropic's Messages API, Codex for
  OpenAI's Responses API. The program runs with settings of its own
  (`<agent folder>/endpoint/`), so your Claude or ChatGPT sign-in is never sent there. The key is
  kept in `<config dir>/ploceus-build/endpoint.json`, readable only by you, and goes only to that
  address. Plain `http://` works for this computer and its network only. How well another
  company's model works in these programs varies.
- **Setup.** The first time, the app makes a venv of its own (`~/.local/share/Ploceus/agent/venv`,
  or the macOS/Windows equivalents) and installs `agent/requirements.txt` into it. Nothing goes
  into the system Python. It needs Python 3.10+ (`PLOCEUS_PYTHON` picks one).
- **Tools.** All three work through the same `shell` (`agent/workbench.py`) and the app's tools,
  both MCP servers. Their own commands, file edits and the user's other MCP servers are off or
  turned down, so a design is always changed, built and checked the same way. The prompt is
  `agent-eval/kit/system_freehand.md`, and the topic docs `agent-eval/kit/skills/`.
- **The shell is not a sandbox.** Commands run as you, without asking, in a copy of the design
  folder; changed `.weave` files are saved back. They have time, CPU and memory limits, and API
  keys are kept out of their environment, but they can reach your files and the network. The agent
  reads web pages, and a page could try to talk it into something: keep that in mind with pages
  you do not trust. It needs Bash (on Windows, Git for Windows').
- **Folder.** It works on the design's folder. A new design has one of Ploceus's own
  (`~/.local/share/Ploceus/unsaved/` on Linux) until it is saved, and is then in the folder picked
  for it. What the agent writes counts as not saved until Save: Don't save puts the files back.
- **Commits.** Each change the agent makes to a design with a git repository of its own is a commit,
  with a message the agent writes (the app's `commit` tool). It is asked for one if a turn is about
  to end without it; what a stopped or broken-off turn leaves is committed by the app under the
  prompt. What the user changes by hand is a commit of its own, made as it is saved, as the next turn
  starts or as History opens. A folder that is part of another repository, or not in git, is never committed to.
- **Models.** The picker under the chat box opens on the models used lately, with a tab for each
  agent, a search over all of them (arrows and Enter work), and the effort levels the picked model
  itself lists. A level it does not have falls back to its usual one. Changing to another agent in a chat starts a new session there, told what was said
  so far.
- **In the chat.** Thinking and replies stream in, and so does what a shell command prints,
  with every agent. With Claude (and a custom endpoint through it) a command also shows while it
  is being written; Codex and Antigravity hand theirs over whole. A message sent while
  Ploceus works steers it or waits until it finishes, as Settings › General says;
  Ctrl+Enter does the other. A waiting message can be sent at once or removed, and
  goes by itself after a turn that ended well or was stopped, not after an error.
  Esc or the stop button interrupts it, and ends the command it is running (what that saved
  so far stays). Each build or
  write of the design rebuilds the model at once. Tool calls with no text
  between them fold into one line ("Edited design.weave, built it 3 times")
  that opens to each call. A turn ends with its time, its cost at API prices
  (Claude only; not charged on a subscription), the model that ran and the clock.
  The sidecar's stderr goes to `sidecar.log` beside the venv
  (`PLOCEUS_AGENT_TRACE=1` prints the events to the app's stderr).
- **Saved chats.** A design's chats, with the agent's session id, are kept beside
  its file in `.ploceus/<file>.chats.json` and come back when it opens; the next
  message resumes the session. If that session is gone, a new
  one starts, told what was said, and the chat says so.
- **Packaging.** `ui/dist.sh [dir]` builds both workspaces in release and
  assembles `dist/`: `ploceus-build`, `ploceus` (and `ploceus-browser` if built),
  `agent/` and `kit/`. The app finds them beside itself first, so the folder runs
  from anywhere.

| Variable | Effect |
|---|---|
| `PLOCEUS_AGENT_HOME=dir` | The agent's data folder (venv, staged kit, log) |
| `PLOCEUS_AGENT_SCRIPT`, `PLOCEUS_KIT`, `PLOCEUS_BIN` | Where the sidecar, the kit and `ploceus` are (default: beside the executable, else this source tree; build `ploceus` with `cargo build --release` at the root) |
| `PLOCEUS_CLAUDE`, `PLOCEUS_CODEX`, `PLOCEUS_AGY` | The programs to run (default: on PATH, else where their installers put them) |

```bash
"$HOME/.local/share/Ploceus/agent/venv/bin/python" -m unittest ui/agent/test_ploceus_agent.py   # protocol tests, no network
```

## Research browser

The agent looks up parts, datasheets and dimensions on the web, so the app
carries a real Chromium, embedded through [CEF](https://bitbucket.org/chromiumembedded/cef)
(the `cef` crate, pinned in `browser/Cargo.toml` and `browser/src/proto.rs`).

- **Setup.** Nothing is downloaded until the user says so. When an agent first
  searches, opens a page or downloads a file, it is told to end its turn, and its
  chat asks whether to install the browser. The answer starts the agent's next turn:
  "Go on without the browser." at once, or "The browser is installed. Go on." when it
  is. Any other message takes the question away until the agent asks again. The
  Browser tab and Settings (Agents) can install it too, and Settings removes it (all
  but its profile, which has the user's sign-ins). The app downloads CEF's minimal
  build for the platform (Linux 340 MB, macOS arm 141 MB, Windows 181 MB) from CEF's
  CDN, checks its SHA-1 while streaming and unpacking it, and installs it under the
  app's data folder (`~/.local/share/Ploceus/browser`, `~/Library/Application
  Support/Ploceus/browser`, `%LOCALAPPDATA%\Ploceus\browser`). On
  Linux it strips libcef's debug info (1.4 GB → 480 MB).
  Without a window (`--tools-server`) there is no one to ask: it installs, and the
  agent's call waits up to 40 s at a time.
  EasyList and EasyPrivacy are fetched too, and refreshed weekly, for the ad
  blocker. A build without `ploceus-browser` downloads nothing and says it has no
  browser.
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
| `PLOCEUS_BROWSER_SETUP_FAKE=ask` (or `1`, `failed`) | Show every chat the question, the install half way, or failed (`PLOCEUS_SCENE=editor-chat-browser`) |
| `ploceus-build --browse "open URL ;; type! 1 words ;; shot out.jpg"` | Run agent browser steps headless and print what the agent would read; steps are `open`, `read`, `search`, `click`, `type`, `type!` (type and submit), `enter`, `scroll`, `back`, `forward`, `download DIR REFS`, `shot FILE`, `wait S` |
| `PLOCEUS_ACT=browse:URL` | In a screenshot run, open a page in the Browser tab (`PLOCEUS_SHOT_DELAY=s` waits for it) |
| `ploceus-build --tools-server` | Serve the agent's app tools without a window: prints `{"url", "token"}` and serves until stdin closes. Give both to the sidecar as `PLOCEUS_TOOLS_URL` and `PLOCEUS_TOOLS_TOKEN` (the app does this itself) |

Chromium's sandbox confines the page processes (renderers, GPU, utilities),
so a hostile page cannot reach the user's files, on every platform:

- **Linux:** Chromium's namespace sandbox. Renderers run in their own user
  namespace under a seccomp filter; no setuid helper is installed. Ubuntu 23.10 and
  later allow that only to programs with an AppArmor profile, so the .deb installs one
  (`linux/apparmor`) for `/opt/ploceus/ploceus-browser`, which runs from there and
  loads Chromium from the user's data folder. From a plain folder on such a system
  the browser does not start, and says why.
- **Windows:** CEF's sandbox launcher. The browser is also built as a library,
  `ploceus_browser.dll`. At setup, CEF's `bootstrap.exe` is copied beside it as
  `ploceus_browser.exe`; that launcher sets up the sandbox, loads the DLL and calls
  its `RunWinMain`. Ship `ploceus_browser.dll` beside `ploceus-build.exe` (cargo
  builds it next to `ploceus-browser.exe`). Without it the plain `ploceus-browser.exe`
  runs, unsandboxed. When the app is code-signed, sign the DLL with the same
  certificate.
- **macOS:** each helper app loads `libcef_sandbox.dylib` from the framework
  and enters the sandbox before anything else. Setup builds the `Ploceus
  Browser.app` bundle that puts the framework where the helpers find it, and signs it
  on the user's Mac: without that, macOS calls the bundle of a release "damaged".

If the sandbox pieces are missing, the browser still runs, and the app prints
`[browser] running without Chromium's sandbox` to stderr.

Not done yet:

- On Windows the browser runs through its sandbox launcher, without `--no-sandbox`,
  but the Integrity column in Process Explorer has not been looked at: it should
  show the renderers as Untrusted (or AppContainer).
- On Linux, pages render through X11 (XWayland on Wayland desktops), because
  Chromium's Wayland backend ignores the pixel density offscreen pages report.
  With no display at all they render headless.

## Screenshots

`PLOCEUS_SHOT=out.png` renders for a few frames, saves a screenshot and quits;
`PLOCEUS_SCENE` puts the UI in a named state and `PLOCEUS_THEME=dark` (or `system`) switches theme.
In shot mode the window is zoomed to 1560 points wide, so shots line up with each other.

```bash
PLOCEUS_SCENE=editor-gearbox PLOCEUS_SHOT=/tmp/shot.png cargo run
```

Scenes: `drive-list`, `drive-menu`, `drive-sort`, `drive-starred`, `settings`, `settings-agents`, `settings-about`,
`editor-chat`, `editor-chat-build-<state>` (a build's card: `building`, `good`, `warnings`, `checks`, `failed`, `slow`, `memory`, `unsaid`, `stopped`, `rendered`, `again`; `PLOCEUS_CHAT_T_MS=<ms>` holds the chat's clock there, and the build ends at 1000), `editor-threads`, `editor-history`,
`editor-gearbox` (opens the first two `PLOCEUS_OPEN` designs), `editor-new`, `editor-new-nochat`,
`panel-assembly`, `panel-motion`, `panel-simulation`, `panel-browser`, `panel-code` (or `panel-files`),
`model-section`,
`model-explode`, `menu-model-picker[-<tab>]`, `tutorial[-<stop, from 0>]`,
`rename`, `rename-exit`. Editor scenes open the designs given in `PLOCEUS_OPEN`
(design 1 is the first; a scene containing `enclosure` opens the first three);
with none, the app stays on Home. There are no sample designs.

Other hooks:

- `PLOCEUS_ACT=a,b:arg`: actions run once the scene has settled (frame 32), e.g.
  `theme`, `settings[:agents|about]`, `layout` (assembled / exploded), `explode`, `section`,
  `tutorial`, `rename`, `tab-menu:0` (the first design tab's menu). In the parts menu: `part:<part>[.<feature>]` and `face:<part>.<face>[+<part>.<face>]` open a part's page
  and measure the feature or faces, `group:<group>` opens a group's, `back`, `compare` and `search:<text>` press its buttons, and `hover:<part>[.<feature>]` acts as
  pointing at a row of it, which lights it up on the model.
- `PLOCEUS_FREEZE=<s>`: every animation reports `s` seconds since it started, to
  capture motion mid-way. `PLOCEUS_ANIM_FREEZE=<s>` is the per-module variant
  used by the Rename dialog, history and browser
  (see each module for details).
- `PLOCEUS_TOUR=1` shows the first-run tour even if it was seen (the flag is
  `tutorial-seen` in the config dir: `~/.config/ploceus-build`,
  `~/Library/Application Support/ploceus-build` or `%APPDATA%\ploceus-build`). It
  never shows by itself in screenshot runs.
- `PLOCEUS_BENCH=1` prints `first-frame` on stdout once the first frame has been
  presented, for timing startup from outside.
- `PLOCEUS_INPUT="ms:move:x:y,ms:down[:right],ms:up[:right],ms:wheel:dy,ms:swipe:dy,ms:lift,ms:text:abc,ms:paste-image:/tmp/reference.png,ms:key:Enter,ms:key:cmd+S"` plays input at
  milliseconds after launch (positions in points), for testing hover, drag and
  their motion without a real mouse. `PLOCEUS_FRAMELOG=1` prints every frame's time
  (and the window size), and `PLOCEUS_EXIT_MS=<ms>` closes the window.
- Extra `PLOCEUS_ACT` actions: `maximize` (the window), `new`, `save`, `close` and `quit` (as their buttons), `type:param a = 1` (a line more in the design, not saved), `blank` (a design with no file yet), `wrote:design.weave` (as if the agent wrote it one), `wait:ms` (what follows comes that much later).
- `tab:simulation` then `check:<page>` opens a page of Checks (`strength`, `print`), `check:case:<name>` a load case, and
  `assume`, `details`, `checks`, `all`, `fold`, `metric`, `moved` or `add` what is on it (`check:assume`), `part:arm` or `first` the page of a part (`check:part:arm`), `go:2` clicks the locator of the third place listed, `mark:2` its row, `hide:1` hides the second load or support under Assumptions, `open:2` what is behind the third check.
  For a study: `warming`, `cooling`, `left`, `spot:2` (the third place), `at:0.6` (so far through), `of:1` (the second check).
  `chat:shows=fit+size` puts a chat beside it that shows those checks, a section and its joints; `parts:lid` in it shows a
  part, `sizes:wall:lid_t` sliders for those numbers, `exploded` the exploded view.
  `chat:strength` puts a chat about what the design holds beside it, with its own solved numbers; `chat:again` the one
  after it was made to hold.
- `PLOCEUS_AGENTS=none` (or `all`) has no agent signed in (or Codex too) in a scene.
- `PLOCEUS_SHOT_MS=17000,17100` takes a picture at each of those milliseconds after launch, as `out-0.png`, `out-1.png`: motion seen in one run. With `PLOCEUS_SHOT_BUSY=1` it does not wait for a build to finish: how building looks. `PLOCEUS_SHOT_AFTER=5` waits that many seconds after it: what Checks works out from it.
- `PLOCEUS_FILM=demo.film` with `PLOCEUS_SHOT=out.mkv` films a scripted demo, on a clock of its own (`src/app/film.rs` has what a script can do; `scripts/landing-films` runs the landing page's).
- `PLOCEUS_WINDOW=1036x660` takes the screenshot in a window of that size.
- `assembly:make`, `assembly:buy` and `assembly:build` open the pages of Assembly;
  `assembly:bed=2` a bed, `:glide=0.4` stopped that far on its way open, `:color=1` all in one colour, `:stl`, `:size=1` another bed, `:part=3` a part's window (then `:sheet=2` its drawing opened up, that near, `:page=2`, `:drawing` in a narrow window, `:turn=60`, `:formats` the Export menu),
  `:ready=2` ticks the first two things to buy, `:open=2` opens the page of the second (or looks for it), and `:use=https://…` then makes that its page. `assembly:step=6` is the guide at a step, `:at=6.3` part of the way through it, `:play=6` playing it, `:finish` the end, `:steps` the list in a narrow window. `:export` exports what the page shows, `:usb` copies it to a drive (`PLOCEUS_USB=folder` is one).
- `part-details:0` opens the first bought part, `locate:0` shows it where it sits in the model.
- `files:open=notes.md` (a file of the folder, or a folder to unfold), `files:line=12` (the cursor there), `files:tree` (over the file in a narrow window), `files:fold` (what is under the tree), `files:menu=exports`, `files:problem` (to the next problem, as a click on the counts), `files:zoom=2` (a picture or a PDF that near).
- Opened files: acts wait until they have built. `joint:lid=60` opens Motion with that joint moved. `tab:assembly` (or `model`, `files`, `history`) switches the stage tab; `tab:motion` and `tab:simulation` are the Model tab switched to Motion and Checks.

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

In a folder with `npm install @lucide/svelte @fontsource-variable/figtree
@fontsource-variable/jetbrains-mono`:

- Icons: `node tools/icons.mjs <folder>/node_modules src/lucide.rs [Name ...]` writes the icons
  `src/lucide.rs` already has, and any named after it (`ArrowUp`).
- Fonts: egui needs static instances of the variable fonts:
  `uv run --with fonttools --with brotli tools/fonts.py <folder>/node_modules assets/fonts`.
