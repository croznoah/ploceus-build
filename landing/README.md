# Ploceus Build landing page

Serve this directory as a static site: opened as a file, the page cannot load its scripts and
models. It uses relative URLs and local assets. There is no frontend build or package installation.

From the repository root, run the following command and open [the preview](http://127.0.0.1:4173/).

```sh
python3 -m http.server 4173 --bind 127.0.0.1 --directory landing
```

## Demo videos

The features are filmed in the real app. Each has a script in [films](films): what is opened, where
the pointer goes, what is clicked and typed, a line each with its time.

```sh
scripts/landing-films                # all of them
scripts/landing-films parts motion   # only these
```

It builds the app, opens its window for each film, and writes `videos/<name>.mp4` and a still
for before it plays, `videos/<name>.jpg`. It needs ffmpeg. The app runs on the film's own clock, so a film
comes out as smooth on a slow computer, and the same again but for a few frames here and there. That clock stops while the kernel
builds or solves: how long that took is not in the film. In `describe`, `language` and `strength` what the agent
does and says is in the script; what it makes is built and checked by the app.
[film.rs](../ui/src/app/film.rs) lists what a script can do. Positions are in points of a 1240 × 800
window, or of the film's own `# window:`, so film again and look after the app's layout changes. The page's part is
[videos.js](videos.js).

## The machine beside the headline

[designs/actuator.weave](designs/actuator.weave) is its design: a robot joint, open it in Ploceus Build to
change it. The page draws a mesh of it, [models/actuator.bin](models), which
[landing-models](../tools/landing-models) writes with the kernel: the parts and hardware, and how each
moves. After a change, from the repository root:

```sh
cargo run --release --manifest-path tools/landing-models/Cargo.toml -- landing/models
```

[scenes.js](scenes.js) places it and says how far each part goes as it comes apart (`APART`, by the
part's name: one that is not there stays put). [models.js](models.js) draws it lit, coloured and outlined
as in the app: a change to `fs_mesh` in [viewer.rs](../ui/src/viewer.rs) belongs there too.

[logo.js](logo.js) draws the mark at Get started as the app's welcome screen does: its shapes are those of
[logo.weave](../ui/assets/tour/logo.weave), its motion that of [mark.rs](../ui/src/mark.rs).

The prompt that the copy button gives is the hidden `#prompt` in [index.html](index.html).

## Visual assets

The page uses the repository's [bird icon](../icon.svg), Figtree, JetBrains Mono and
inline icons from [Lucide](../ui/src/lucide.rs) and [Simple Icons](../ui/src/brands.rs).
The font and Lucide licenses ship under `assets/`.

[glow.js](glow.js) is the light behind the features: `INKS` has each one's colors and `shape` its shape.

[mesh.js](mesh.js) renders the hero at one WebGL fragment per dither cell. The two
`mesh*.png` files are static frames for browsers without WebGL 2. Reduced motion freezes
the live shader. To update the fallback images after shader changes, use the browser
console at viewport widths 1440 and 390 with reduced motion enabled. Running the snippet
below triggers a fresh draw and saves the underlying grid at its native resolution.

```js
const canvas = document.querySelector('.mesh')
const gl = canvas.getContext('webgl2')
gl.drawArrays(gl.TRIANGLES, 0, 3)
const link = document.createElement('a')
link.href = canvas.toDataURL()
link.download = innerWidth <= 760 ? 'mesh-mobile.png' : 'mesh.png'
link.click()
```
