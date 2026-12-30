# Ploceus

CAD made to be written, by people and by AI models. You describe a part in a short `.weave` file;
Ploceus builds an exact solid, checks it against what you asked for, and says in plain text what
it made and what is wrong. Parts can be machined, bent from sheet, cut, moulded, cast or printed.

![A two-part sensor box, taken apart](docs/images/sensor_box.png)

```
design box "A box for a small circuit board"

param wall = 2 in 1.6..4

part box material PETG {
  body   = rounded_box(50, 40, h: 18, r: 3)
  cavity = cut pocket(inset: wall, depth: 16) on body.top
  posts  = add cylinder(d: 6, h: 4) on cavity.floor at corners(34, 24)
  pilots = cut hole(M2 tap, depth: 5) on posts.top
}

check volume(box.cavity) >= 20 ml
```

Everything is written from scratch in Rust: the language, the geometry kernel, the renderer and
the simulations.

- **Exact solids.** Planes, cylinders, cones, spheres, tori and splines, with real fillets, not
  a mesh. Exports STEP, STL and 3MF.
- **Designs from other programs.** Import reads STEP, IGES, BREP, FreeCAD, STL, 3MF, OBJ, PLY, AMF and
  DXF, each solid a part with its name, colour and material, and Ploceus fills in what they leave out.
- **Flat patterns.** A bent part is unfolded for the laser: a DXF with its bend lines, and a
  drawing with a table of the bends.
- **Real materials.** Over 70 metals, plastics, woods, composites, rubbers, ceramics and filaments, each number with
  its source, or your own. Weight, strength and heat follow the material, and `made: machined`
  checks that a cutter reaches every face, `made: sheet` that no bend cracks.
- **A catalogue of bought parts.** Over 300 kinds in 7,000 sizes, from screws and bearings to
  motors, rails, switches and boards, each with its source. `cut hole(608 bearing)` cuts the
  right hole, `hardware 608 bearing x2 at arm.seats` lists it and checks it fits, and
  `ploceus hardware` searches them. Each is written in Ploceus itself (`crates/ploceus-eval/std`).
- **Names, not coordinates.** `on cavity.floor`, `edges(k.bottom, bore)`: faces and edges are
  named after the feature that made them and keep their names through edits.
- **Checks in the design.** Strength, stiffness, wall thickness, printability, fit, hinges and
  gears, heat, vibration, assemblies, stability and more. What the shape tells is checked on every build; what has to be
  simulated runs with `ploceus test`. A check that could not be answered says so.
- **The same result everywhere.** A design gives the same solid, to the last bit, on Linux, macOS
  and Windows.
- **Refusals that help.** When a shape cannot be built, the error says where, why, and what to
  change.

> Ploceus is young and changes often. Simulation results are estimates from published material
> data: test anything that could hurt someone or break something. [How far to trust
> them](docs/accuracy.md) says what has been compared with what, and how closely.

## Try it

You need [Rust](https://rustup.rs) 1.95 or newer.

```sh
git clone https://github.com/croznoah/ploceus-build
cd ploceus-build
cargo build --release -p ploceus-cli
target/release/ploceus build examples/sensor_box.weave --stl out
target/release/ploceus render examples/sensor_box.weave box.png --style studio --view iso
```

On Windows the program is `target\release\ploceus.exe`. `ploceus docs` prints the language
reference, `ploceus docs topics` lists its chapters, and [examples/](examples) has designs to
start from.

### The app

A desktop editor with a 3D view, checks and an AI agent that writes designs with you. A
[release](https://github.com/croznoah/ploceus-build/releases) has a `.dmg` for a Mac with Apple silicon, an installer
for Windows, and a `.deb`, `.rpm` and `.tar.gz` for Linux. Or from source:

```sh
cd ui
cargo run --release
```

The agent is your own Claude Code, Codex or Antigravity, on your own plan: install one and sign in
from Settings, or give it OpenRouter or another endpoint there. It also needs Python 3.10 or newer. See
[ui/README.md](ui/README.md).

### With your own AI agent

`ploceus mcp` is an MCP server whose `build` tool builds a design and returns the checks. The
prompt and skills the app's agent uses are in [agent-eval/kit](agent-eval/kit).

## What it sends over the network

The command-line program sends nothing. The app downloads the agent's Python packages and, the first
time an agent needs its research browser and you agree, Chromium and two ad-block lists. When you use the agent, your
messages, the design and any pictures you attach go to the provider you chose, through its own program, and the agent's
browser visits the pages it looks up. Nothing goes to the Ploceus project.

## What is where

| Folder | What |
|---|---|
| `crates/ploceus-lang` | The language: parser and error messages |
| `crates/ploceus-geom`, `crates/ploceus-kernel` | Curves, surfaces and solids; booleans, fillets, meshes, STEP |
| `crates/ploceus-eval` | Builds a design and runs its checks |
| `crates/ploceus-sim` | Strength, heat, airflow, water and motion |
| `crates/ploceus-render`, `crates/ploceus-drawing` | Pictures; engineering drawings |
| `crates/ploceus-cli` | The `ploceus` command |
| `ui` | The desktop app |
| [`landing`](landing/README.md) | The landing page, and how to refresh its videos and 3D designs |
| `examples` | Designs to learn from |
| `corpus` | Over a thousand designs that every kernel change is tested on |
| `agent-eval` | Tests of how well AI models write designs, and what we learned |
| `docs` | [The original design](docs/design.md), [developer tools](docs/agent-dev.md), [kernel speed](docs/kernel-speed.md) |

To help, read [CONTRIBUTING.md](CONTRIBUTING.md).

## History

Started in December 2026. The first version of the language and the kernel was committed on
18 December.

## License

[MIT](LICENSE). Fonts, icons and one library are other people's: [licenses/](licenses/README.md).
