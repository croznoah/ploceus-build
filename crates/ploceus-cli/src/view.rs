//! Headless preview: a small CPU rasterizer for the agent's (and a person's) quick look.
//! Shaded faces from the display mesh, exact B-rep edges drawn on top. A sheet shows four
//! labelled views (iso, front, right, top) with axis arrows and, for one part, a millimetre
//! grid; a section plane cuts the part open (cut material is drawn red), and named features
//! can be highlighted. Writes a PNG with no dependencies.
//! The panels are drawn by `ploceus-render`: on the GPU (wgpu, offscreen) when there is one,
//! else the same frame on the CPU. This file projects, shades and labels them.

use ploceus_geom::math::Math;
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::{Body, FaceId, MeshParams, tessellate};
use ploceus_render::Frame;

const PALETTE: [[f32; 3]; 5] = [[0.36, 0.55, 0.80], [0.85, 0.55, 0.30], [0.45, 0.72, 0.45], [0.75, 0.45, 0.70], [0.30, 0.64, 0.64]];
/// Reference parts (what the design goes on or is for, not part of it) are drawn as a gray
/// see-through ghost, so the printed parts read first and what is inside them still shows.
const GHOST: [f32; 3] = [0.60, 0.63, 0.67];
const GHOST_ALPHA: f32 = 0.30;
const GHOST_INK: [f32; 3] = [0.50, 0.53, 0.58];
/// The studio shot's colour for a part the design gives none.
const STUDIO: [f32; 3] = [0.58, 0.71, 0.75];
const BG: [f32; 3] = [0.97, 0.97, 0.96];
const INK: [f32; 3] = [0.12, 0.13, 0.16];
const CUT: [f32; 3] = [0.86, 0.30, 0.28];
/// Bought hardware drawn where it goes, and where a section cuts it.
pub const STEEL: [f32; 3] = [0.70, 0.72, 0.75];
const STEEL_CUT: [f32; 3] = [0.33, 0.36, 0.41];
const HI: [f32; 3] = [0.98, 0.62, 0.10];
const DIM: [f32; 3] = [0.74, 0.77, 0.82];
const GRID: [f32; 3] = [0.86, 0.87, 0.89];
const AXIS: [[f32; 3]; 3] = [[0.85, 0.15, 0.15], [0.10, 0.60, 0.15], [0.15, 0.30, 0.90]];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Iso,
    IsoBack,
    Orbit(i32, i32), // (azimuth deg from -y toward +x, elevation deg)
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}

impl View {
    pub fn parse(s: &str) -> Option<View> {
        Some(match s {
            "iso" => View::Iso,
            "iso-back" | "isoback" => View::IsoBack,
            "front" => View::Front,
            "back" => View::Back,
            "left" => View::Left,
            "right" => View::Right,
            "top" => View::Top,
            "bottom" => View::Bottom,
            _ => return None,
        })
    }
    fn title(self) -> String {
        match self {
            View::Iso => "ISO (FROM +X -Y +Z)".into(),
            View::IsoBack => "ISO BACK (FROM -X +Y +Z)".into(),
            View::Orbit(az, el) => format!("ORBIT (AZ {az} DEG, EL {el} DEG)"),
            View::Front => "FRONT (LOOKING FROM -Y)".into(),
            View::Back => "BACK (LOOKING FROM +Y)".into(),
            View::Left => "LEFT (LOOKING FROM -X)".into(),
            View::Right => "RIGHT (LOOKING FROM +X)".into(),
            View::Top => "TOP (LOOKING DOWN FROM +Z)".into(),
            View::Bottom => "BOTTOM (LOOKING UP FROM -Z)".into(),
        }
    }
    /// (right, up, direction the camera looks).
    fn basis(self) -> (Vec3, Vec3, Vec3) {
        let x = v3(1.0, 0.0, 0.0);
        let y = v3(0.0, 1.0, 0.0);
        let z = v3(0.0, 0.0, 1.0);
        match self {
            View::Iso => {
                let d = v3(-1.0, 1.4, -1.0).normalized();
                let r = z.cross(-d).normalized();
                (r, (-d).cross(r).normalized(), d)
            }
            View::IsoBack => {
                let d = v3(1.0, -1.4, -1.0).normalized();
                let r = z.cross(-d).normalized();
                (r, (-d).cross(r).normalized(), d)
            }
            View::Orbit(az_deg, el_deg) => {
                let az = (az_deg as f64).to_radians();
                let el = (el_deg.clamp(-85, 85) as f64).to_radians();
                // Camera position: az=0 sits at -y (front), az=90 at +x (right), az=180 at +y (back).
                let cam = v3(az.dsin() * el.dcos(), -az.dcos() * el.dcos(), el.dsin());
                let d = -cam;
                let r = z.cross(cam).try_normalized().unwrap_or(x);
                (r, cam.cross(r).normalized(), d)
            }
            View::Front => (x, z, y),
            View::Back => (-x, z, -y),
            View::Left => (-y, z, x),
            View::Right => (y, z, -x),
            View::Top => (x, y, -z),
            View::Bottom => (x, -y, z),
        }
    }
    fn ortho(self) -> bool {
        !matches!(self, View::Iso | View::IsoBack | View::Orbit(_, _))
    }
}

/// A plane that cuts the parts open: the half nearer to the viewer is taken away.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub axis: usize,
    pub at: f64,
    /// Which half goes: what lies above `at` along the axis, or below.
    pub above: bool,
}

impl Section {
    pub fn parse(s: &str) -> Option<Section> {
        let (a, v) = s.split_once('=')?;
        let axis = match a.trim() {
            "x" => 0,
            "y" => 1,
            "z" => 2,
            _ => return None,
        };
        Some(Section { axis, at: v.trim().parse().ok()?, above: axis != 1 })
    }
    fn removed(&self, p: Vec3) -> bool {
        let c = [p.x, p.y, p.z][self.axis];
        if self.above { c > self.at } else { c < self.at }
    }
    /// With the half taken away that is nearer to who looks along `dir`: the other way round, the
    /// cut would face away.
    fn facing(self, dir: Vec3) -> Section {
        let along = [dir.x, dir.y, dir.z][self.axis];
        if along.abs() < 1e-6 { self } else { Section { above: along < 0.0, ..self } }
    }
    pub fn label(&self) -> String {
        let name = ["X", "Y", "Z"][self.axis];
        format!("SECTION {name}={} (NEARER HALF REMOVED, CUT MATERIAL RED)", num(self.at))
    }
}

pub struct Part<'a> {
    pub name: &'a str,
    pub body: &'a Body,
    pub reference: bool,
    /// The colour the design gives it (`color "galaxy black"` or `"#e8823a"`), else the palette's.
    pub color: Option<[f32; 3]>,
    /// A screw, nut or bearing of a `hardware` line: steel, and dark where a section cuts it.
    pub bought: bool,
}

impl Part<'_> {
    /// A `#rrggbb` colour as RGB in 0..1.
    pub fn rgb(hex: Option<&str>) -> Option<[f32; 3]> {
        let h = hex?.trim().trim_start_matches('#');
        let v = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6)?;
        Some([(v >> 16) & 255, (v >> 8) & 255, v & 255].map(|c| c as f32 / 255.0))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Engineering,
    Studio,
    Silhouette,
}

#[derive(Clone)]
pub struct Options {
    pub style: Style,
    pub section: Option<Section>,
    /// Features whose faces are drawn orange (or `part#12`: face 12 of that part); the rest fade.
    pub highlight: Vec<String>,
    pub header: String,
    /// Lines under the header: the design's look goals, to judge the picture against.
    pub looks: Vec<String>,
    /// Lay several parts out side by side instead of where they are (assembled).
    pub apart: bool,
    /// Optional 3D world point to centre the camera on (`--at x,y,z`).
    pub focus: Option<Vec3>,
    /// Optional camera zoom factor (`--zoom 4`; defaults to 3.0 when `focus` is set).
    pub zoom: Option<f64>,
}

struct Prepared {
    mesh: ploceus_kernel::Mesh,
    hot: Vec<bool>,
    offset: Vec3,
    /// Smooth normal at each triangle corner: averaged over the triangles of its B-rep face
    /// that meet there, so curved faces shade smoothly and the edges between faces stay sharp.
    normals: Vec<[Vec3; 3]>,
    /// How finely it was meshed (and its edges are sampled).
    params: MeshParams,
}

/// The backend and time of the last picture drawn (for `ploceus render`'s report line).
static LAST: std::sync::Mutex<Option<(&'static str, f64)>> = std::sync::Mutex::new(None);

/// "gpu" or "cpu", and the milliseconds the last render took (meshing included).
pub fn last_render() -> Option<(&'static str, f64)> {
    *LAST.lock().unwrap()
}

pub struct Image {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[f32; 3]>,
}

impl Image {
    fn new(w: usize, h: usize) -> Image {
        Image { w, h, rgb: vec![BG; w * h] }
    }
    fn set(&mut self, x: i64, y: i64, c: [f32; 3]) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.rgb[y as usize * self.w + x as usize] = c;
        }
    }
    pub fn to_png(&self) -> Vec<u8> {
        let rgb: Vec<u8> = self.rgb.iter().flat_map(|c| c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        png(&rgb, self.w, self.h)
    }
    /// Area-average downscale to fit within `max_w x max_h`, snapping dimensions to 28 px patches.
    /// Returns a cloned image unchanged if it already fits.
    pub fn downscale_max(&self, max_w: usize, max_h: usize) -> Image {
        if self.w == 0 || self.h == 0 || max_w == 0 || max_h == 0 {
            return Image { w: self.w, h: self.h, rgb: self.rgb.clone() };
        }
        let scale = (max_w as f64 / self.w as f64).min(max_h as f64 / self.h as f64);
        if scale >= 0.99 {
            return Image { w: self.w, h: self.h, rgb: self.rgb.clone() };
        }
        let nw = (((self.w as f64 * scale / 28.0).round() as usize) * 28).max(28).min(self.w);
        let nh = (((self.h as f64 * scale / 28.0).round() as usize) * 28).max(28).min(self.h);
        let mut out = Image::new(nw, nh);
        let sx = self.w as f64 / nw as f64;
        let sy = self.h as f64 / nh as f64;
        for y in 0..nh {
            let y0 = (y as f64 * sy).floor() as usize;
            let y1 = (((y + 1) as f64 * sy).ceil() as usize).min(self.h).max(y0 + 1);
            for x in 0..nw {
                let x0 = (x as f64 * sx).floor() as usize;
                let x1 = (((x + 1) as f64 * sx).ceil() as usize).min(self.w).max(x0 + 1);
                let mut acc = [0.0f32; 3];
                let mut n = 0.0f32;
                for yy in y0..y1 {
                    let row = &self.rgb[yy * self.w + x0..yy * self.w + x1];
                    for p in row {
                        acc[0] += p[0];
                        acc[1] += p[1];
                        acc[2] += p[2];
                        n += 1.0;
                    }
                }
                out.rgb[y * nw + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
            }
        }
        out
    }
}

fn wrap_header(s: &str, max_chars: usize) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    for w in s.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + w.len() > max_chars {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(w);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// One view, or the four-view sheet.
pub fn render(parts: &[Part], views: &[View], opts: &Options) -> Image {
    let t0 = std::time::Instant::now();
    let single = parts.len() == 1 || !opts.apart;
    let technical = opts.style == Style::Engineering;
    let (cols, rows, pw, ph): (usize, usize, usize, usize) = match views.len() {
        1 => (1, 1, 1300, 860),
        2 => (2, 1, 700, 500),
        _ => (2, 2, 700, 500),
    };
    let header_lines = if technical { wrap_header(&opts.header, ((cols * pw).saturating_sub(16) / 12).max(20)) } else { Vec::new() };
    let header_rows = header_lines.len().max(1);
    let header_h = if technical { 4 + 22 * (header_rows + opts.looks.len()) } else { 0 };
    let mut img = Image::new(cols * pw, rows * ph + header_h);
    if technical {
        for (i, l) in header_lines.iter().enumerate() {
            text(&mut img, 8, 7 + 22 * i, l, 2, INK);
        }
        for (i, l) in opts.looks.iter().enumerate() {
            let shown = match l.strip_prefix("  ") {
                Some(rest) => format!("          {rest}"),
                None => format!("LOOK FOR: {l}"),
            };
            text(&mut img, 8, 7 + 22 * (header_rows + i), &shown, 2, INK);
        }
    }
    let jobs: Vec<Job> = views
        .iter()
        .enumerate()
        .map(|(k, &view)| Job { px: (k % cols) * pw, py: header_h + (k / cols) * ph, pw, ph, view, opts: opts.clone(), single, parts: 0..parts.len() })
        .collect();
    let offsets = layout(parts, opts);
    let prepared = prepare(parts, &offsets, finest_pixel(parts, &offsets, &jobs), &opts.highlight);
    draw(&mut img, parts, &prepared, &jobs);
    if technical {
        for j in &jobs {
            // Panel frame.
            for x in j.px..j.px + j.pw {
                img.set(x as i64, j.py as i64, DIM);
            }
            for y in j.py..j.py + j.ph {
                img.set(j.px as i64, y as i64, DIM);
            }
        }
    }
    note_time(t0);
    img
}

fn note_time(t0: std::time::Instant) {
    *LAST.lock().unwrap() = Some((ploceus_render::last_used().unwrap_or_else(ploceus_render::backend).name(), t0.elapsed().as_secs_f64() * 1e3));
}

/// Where each part is drawn: several parts laid out along x with a gap (`apart`), else where
/// they are.
fn layout(parts: &[Part], opts: &Options) -> Vec<Vec3> {
    let mut out = Vec::new();
    let mut x = 0.0;
    for p in parts {
        let (lo, hi) = p.body.bounds().unwrap_or_default();
        let offset = if parts.len() == 1 || !opts.apart { v3(0.0, 0.0, 0.0) } else { v3(x - lo.x, -(lo.y + hi.y) / 2.0, -lo.z) };
        x += (hi.x - lo.x) + 0.15 * (hi.x - lo.x).max(10.0);
        out.push(offset);
    }
    out
}

/// Mesh every part as finely as the most zoomed-in panel needs: half a drawn pixel of chord
/// error there (2.6: display meshing follows the view; export and checks mesh on their own).
fn prepare(parts: &[Part], offsets: &[Vec3], pixel_mm: f64, highlight: &[String]) -> Vec<Prepared> {
    let params = ploceus_kernel::display::params_for_pixel(pixel_mm);
    let ix: Vec<usize> = (0..parts.len()).collect();
    let meshes = ploceus_kernel::par::map(&ix, |&k| tessellate(parts[k].body, &params));
    parts
        .iter()
        .zip(meshes)
        .zip(offsets)
        .map(|((p, mesh), &offset)| {
            let hot = (0..p.body.faces.len())
                .map(|i| {
                    let f = &p.body.faces[FaceId(i as u32).ix()];
                    // A feature's faces, or (`part#12`) one face by its index (`ploceus explain`).
                    std::iter::once(&f.tag).chain(f.merged.iter()).any(|t| highlight.iter().any(|h| *h == t.feature)) || highlight.iter().any(|h| h.strip_prefix(p.name).and_then(|r| r.strip_prefix('#')).is_some_and(|k| k == i.to_string()))
                })
                .collect();
            let normals = smooth_normals(&mesh);
            Prepared { mesh, hot, offset, normals, params }
        })
        .collect()
}

fn smooth_normals(mesh: &ploceus_kernel::Mesh) -> Vec<[Vec3; 3]> {
    let mut acc: std::collections::HashMap<(u32, u32), Vec3> = std::collections::HashMap::new();
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
        let n = (b - a).cross(c - a);
        for &i in t {
            *acc.entry((f.0, i)).or_insert(v3(0.0, 0.0, 0.0)) += n;
        }
    }
    mesh.triangles
        .iter()
        .zip(&mesh.tri_face)
        .map(|(t, f)| {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let flat = (b - a).cross(c - a).try_normalized().unwrap_or(v3(0.0, 0.0, 1.0));
            t.map(|i| acc.get(&(f.0, i)).and_then(|n| n.try_normalized()).filter(|n| n.dot(flat) > 0.2).unwrap_or(flat))
        })
        .collect()
}

/// One panel of a picture: where it goes, what it shows, how.
struct Job {
    px: usize,
    py: usize,
    pw: usize,
    ph: usize,
    view: View,
    opts: Options,
    single: bool,
    /// The parts (of the list drawn) in this panel.
    parts: std::ops::Range<usize>,
}

const SS: usize = 2;

/// Margins and supersampled size of a panel's drawing area.
struct Area {
    grid: bool,
    ml: usize,
    mb: usize,
    mt: usize,
    w: usize,
    h: usize,
}

fn area(j: &Job) -> Area {
    let grid = j.opts.style == Style::Engineering && j.single && j.view.ortho();
    let (ml, mb, mt) = (if grid { 58 } else { 10 }, if grid { 26 } else { 10 }, 26);
    Area { grid, ml, mb, mt, w: (j.pw - ml - 10) * SS, h: (j.ph - mb - mt) * SS }
}

/// A panel's camera: a view direction, an optional mild perspective (the product shot), and
/// the fit of every part's box to the panel.
struct Camera {
    right: Vec3,
    up: Vec3,
    dir: Vec3,
    persp: bool,
    centre: Vec3,
    distance: f64,
    low: Vec3,
    scale: f64,
    cx: f64,
    cy: f64,
    w: usize,
    h: usize,
    span: (f64, f64),
}

impl Camera {
    fn new(parts: &[Part], offsets: &[Vec3], view: View, opts: &Options, w: usize, h: usize) -> Camera {
        let (right, up, dir) = view.basis();
        // Mild perspective only on the product shot. Centre the camera on the assembly so an
        // origin far from the part cannot distort it.
        let persp = opts.style == Style::Studio && !view.ortho();
        let mut low = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut high = -low;
        for (part, off) in parts.iter().zip(offsets) {
            if let Some((a, b)) = part.body.bounds() {
                low = low.min(a + *off);
                high = high.max(b + *off);
            }
        }
        if !low.x.is_finite() {
            (low, high) = (v3(0.0, 0.0, 0.0), v3(1.0, 1.0, 1.0));
        }
        let centre = (low + high) * 0.5;
        let distance = (high - low).length().max(1.0) * 3.4;
        let mut cam = Camera { right, up, dir, persp, centre, distance, low, scale: 1.0, cx: 0.0, cy: 0.0, w, h, span: (1.0, 1.0) };
        // Fit every part's box to the panel.
        let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        for (p, off) in parts.iter().zip(offsets) {
            if let Some((a, c)) = p.body.bounds() {
                for k in 0..8 {
                    let q = v3(if k & 1 == 0 { a.x } else { c.x }, if k & 2 == 0 { a.y } else { c.y }, if k & 4 == 0 { a.z } else { c.z });
                    let (sx, sy, _) = cam.project(q + *off);
                    lo = (lo.0.min(sx), lo.1.min(sy));
                    hi = (hi.0.max(sx), hi.1.max(sy));
                }
            }
        }
        if !lo.0.is_finite() {
            (lo, hi) = ((0.0, 0.0), (1.0, 1.0));
        }
        cam.span = ((hi.0 - lo.0).max(1e-6), (hi.1 - lo.1).max(1e-6));
        let zoom = opts.zoom.unwrap_or(if opts.focus.is_some() { 3.0 } else { 1.0 }).clamp(0.25, 100.0);
        cam.scale = 0.9 * (w as f64 / cam.span.0).min(h as f64 / cam.span.1) * zoom;
        (cam.cx, cam.cy) = match opts.focus {
            Some(q) => {
                let (fx, fy, _) = cam.project(q);
                (fx, fy)
            }
            None => ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0),
        };
        cam
    }
    fn project(&self, p: Vec3) -> (f64, f64, f64) {
        if self.persp {
            let q = p - self.centre;
            let d = q.dot(self.dir);
            let k = self.distance / (self.distance + d);
            (q.dot(self.right) * k, q.dot(self.up) * k, d * k)
        } else {
            (p.dot(self.right), p.dot(self.up), p.dot(self.dir))
        }
    }
    fn to_px(&self, p: Vec3) -> (f64, f64, f64) {
        let (sx, sy, d) = self.project(p);
        ((sx - self.cx) * self.scale + self.w as f64 / 2.0, self.h as f64 / 2.0 - (sy - self.cy) * self.scale, d)
    }
    fn from_px(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.w as f64 / 2.0) / self.scale + self.cx, (self.h as f64 / 2.0 - y) / self.scale + self.cy)
    }
    /// Seen from the camera, does the triangle with normal `n` at `p` face away?
    fn back(&self, n: Vec3, p: Vec3) -> bool {
        if self.persp { n.dot(p - self.centre + self.dir * self.distance) >= 0.0 } else { n.dot(self.dir) >= 0.0 }
    }
}

/// The finest drawn pixel (mm) over the panels: what the meshes must resolve.
fn finest_pixel(parts: &[Part], offsets: &[Vec3], jobs: &[Job]) -> f64 {
    jobs.iter()
        .map(|j| {
            let a = area(j);
            let cam = Camera::new(&parts[j.parts.clone()], &offsets[j.parts.clone()], j.view, &j.opts, a.w, a.h);
            // Perspective magnifies the near side by up to distance / (distance - half the box).
            let near = if cam.persp { 1.3 } else { 1.0 };
            1.0 / (cam.scale * near)
        })
        .fold(f64::INFINITY, f64::min)
}

/// The colour a part is drawn in: its own (`color` in the design), else the palette's (the
/// studio shot of one part keeps a neutral blue-grey).
fn base_colour(parts: &[Part], k: usize, studio: bool) -> [f32; 3] {
    if let Some(c) = parts[k].color {
        return c;
    }
    if studio && parts.len() == 1 {
        return STUDIO;
    }
    let names = colour_names(parts);
    PART_COLOURS.iter().position(|c| *c == names[k]).map_or(GHOST, |i| PALETTE[i])
}

/// Studio light on a surface of colour `c`: a soft sky-and-ground (hemisphere) fill, a
/// wrapped key light, a rim and a gloss highlight.
fn studio_shade(c: [f32; 3], n: Vec3, light: Vec3, dir: Vec3) -> [f32; 3] {
    let key = (0.52 + 0.48 * n.dot(light)).max(0.0);
    let hemi = 0.5 + 0.5 * n.z;
    let fill = 0.2 + 0.15 * hemi;
    let rim = (1.0 + n.dot(dir)).clamp(0.0, 1.0).powi(4);
    let gloss = n.dot((light - dir).normalized()).max(0.0).powi(14);
    // The sky reflected in the surface: what lets a black part show its shape.
    let r = dir - n * (2.0 * dir.dot(n));
    let sheen = 0.03 + 0.07 * (0.5 + 0.5 * r.z);
    // Sky light is a touch cool, ground bounce a touch warm.
    let tint = [1.0 - 0.03 * hemi, 1.0, 1.0 + 0.04 * hemi - 0.02];
    [0, 1, 2].map(|i| (c[i] as f64 * (fill + 0.7 * key) * tint[i] as f64 + sheen + 0.12 * rim + 0.16 * gloss) as f32)
}

/// A dark filament colour lifted just enough that the black edges drawn on it still show.
fn engineering_tint(c: [f32; 3]) -> [f32; 3] {
    let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    if lum >= 0.3 {
        return c;
    }
    let t = (0.3 - lum) / (0.62 - lum);
    c.map(|v| v + (0.62 - v) * t)
}

/// The frame a panel draws (projected triangles, edges, grid, shadow), and what its labels
/// need afterwards.
fn plan(parts: &[Part], prep: &[Prepared], j: &Job) -> (Frame, Camera, Area, (Vec<(f64, f64)>, Vec<(f64, f64)>)) {
    let opts = &j.opts;
    let view = j.view;
    let ss = SS;
    let technical = opts.style == Style::Engineering;
    let studio = opts.style == Style::Studio;
    let a = area(j);
    let (w, h) = (a.w, a.h);
    let offsets: Vec<Vec3> = prep.iter().map(|p| p.offset).collect();
    let cam = Camera::new(parts, &offsets, view, opts, w, h);
    let (right, up, dir) = (cam.right, cam.up, cam.dir);
    // The studio's product shot is lit from the front-left, above (its shadow falls that way);
    // its flat views are each lit from the viewer's upper left, so no side is left in the dark.
    let light = if studio && view.ortho() {
        (right * -0.4 + up * 0.6 - dir * 0.7).normalized()
    } else if studio {
        v3(-0.52, -0.72, 1.0).normalized()
    } else {
        v3(0.4, -0.5, 0.9).normalized()
    };
    let mut f = Frame { w, h, ss, background: BG, ghost_alpha: GHOST_ALPHA, ..Default::default() };
    let px3 = |p: Vec3| {
        let (x, y, d) = cam.to_px(p);
        [x, y, d]
    };
    let arr = |p: Vec3| [p.x, p.y, p.z];

    if studio && cam.persp && dir.z < -0.05 {
        // The parts' footprint on the ground (light from above, a little behind), softened.
        let low = cam.low;
        let floor = |p: Vec3| {
            let (x, y, _) = cam.to_px(v3(p.x + 0.12 * (p.z - low.z), p.y + 0.16 * (p.z - low.z), low.z));
            [x, y]
        };
        let tris = prep.iter().flat_map(|pr| pr.mesh.triangles.iter().map(move |t| t.map(|i| floor(pr.mesh.positions[i as usize] + pr.offset)))).collect();
        f.shadow = Some(ploceus_render::Shadow { tris, radius: h / 36, strength: 0.22 });
    }

    // Grid lines at round millimetres, behind the part.
    let mut ticks: (Vec<(f64, f64)>, Vec<(f64, f64)>) = (Vec::new(), Vec::new());
    if a.grid {
        let (a0, b0) = cam.from_px(0.0, h as f64);
        let (a1, b1) = cam.from_px(w as f64, 0.0);
        let step = nice_step((a1 - a0).max(b1 - b0) / 8.0);
        let mut v = (a0 / step).ceil() * step;
        while v <= a1 {
            let x = (v - cam.cx) * cam.scale + w as f64 / 2.0;
            f.grid.push(ploceus_render::GridLine { vertical: true, at: x.max(0.0) as usize, color: GRID });
            ticks.0.push((x / ss as f64, v));
            v += step;
        }
        let mut v = (b0 / step).ceil() * step;
        while v <= b1 {
            let y = h as f64 / 2.0 - (v - cam.cy) * cam.scale;
            f.grid.push(ploceus_render::GridLine { vertical: false, at: y.max(0.0) as usize, color: GRID });
            ticks.1.push((y / ss as f64, v));
            v += step;
        }
    }

    let section = opts.section.map(|s| s.facing(dir));
    f.clip = section.map(|s| ploceus_render::Clip { axis: s.axis, at: s.at, above: s.above });
    let any_hot = !opts.highlight.is_empty();
    let bias = 0.004 * cam.span.0.max(cam.span.1);
    let ghosts = ghosted(parts);
    for (k, (p, pr)) in parts.iter().zip(prep).enumerate() {
        let ghost = ghosts && p.reference;
        let base = base_colour(parts, k, studio);
        let mesh = &pr.mesh;
        for (ti, t) in mesh.triangles.iter().enumerate() {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let n = (b - a).cross(c - a).normalized();
            let back = cam.back(n, a + pr.offset);
            if back && section.is_none() {
                continue;
            }
            let face = mesh.tri_face[ti];
            let shade = |n: Vec3| -> [f32; 3] {
                if opts.style == Style::Silhouette {
                    [0.0; 3]
                } else if studio {
                    studio_shade(base, n, light, dir)
                } else if ghost {
                    let shade = if back { 0.8 } else { (0.55 + 0.45 * n.dot(light).max(0.0)) as f32 };
                    GHOST.map(|x| (x * shade).min(1.0))
                } else if back {
                    if p.bought { STEEL_CUT } else { CUT }
                } else {
                    let shade = (0.35 + 0.65 * n.dot(light).max(0.0) + 0.15 * (-n.dot(dir))).min(1.1) as f32;
                    let tint = if !any_hot {
                        engineering_tint(base)
                    } else if pr.hot.get(face.ix()).copied().unwrap_or(false) {
                        HI
                    } else {
                        DIM
                    };
                    tint.map(|x| (x * shade).min(1.0))
                }
            };
            // Smooth shading on the faces the viewer sees; a cut-open inside is flat.
            let colors = if back { [shade(n); 3] } else { pr.normals[ti].map(shade) };
            // The far wall of what is cut, seen from inside, stands for its cut face: where that
            // wall lies on another part, it is in front of it.
            let nearer = if back { 0.05 * bias } else { 0.0 };
            let at = |q: Vec3| {
                let [x, y, d] = px3(q + pr.offset);
                [x, y, d - nearer]
            };
            let tri = ploceus_render::Tri { px: [a, b, c].map(at), world: [a, b, c].map(arr), colors };
            if ghost { f.ghost.push(tri) } else { f.solid.push(tri) }
        }
        // Exact edges, slightly in front so they win against their own faces. A ghost's edges
        // show where they are in front of the solid parts and of its own nearer surface.
        if !(ghost || technical) {
            continue;
        }
        let (ink, thick) = if ghost { (GHOST_INK, ss as f64 * 0.9) } else { (INK, ss as f64 * 1.2) };
        let body = p.body;
        for (i, e) in body.edges.iter().enumerate() {
            let fs = body.edge_faces(ploceus_kernel::EdgeId(i as u32));
            if fs.len() == 2 && body.surface_of(fs[0]).same_domain(body.surface_of(fs[1]), 1e-6) {
                continue;
            }
            let n = e.curve.segments_for(e.t1 - e.t0, pr.params.chord_tol, 0.08);
            let pt = |j: usize| e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / n as f64);
            for j in 1..=n {
                let (q0, q1) = (pt(j - 1), pt(j));
                if let Some(s) = &section
                    && (s.removed(q0) || s.removed(q1))
                {
                    continue;
                }
                let line = ploceus_render::Line { a: px3(q0 + pr.offset), b: px3(q1 + pr.offset), color: ink, thick, bias };
                if ghost { f.ghost_lines.push(line) } else { f.solid_lines.push(line) }
            }
        }
    }
    if studio {
        f.contact = Some(cam.scale);
    }
    // A silhouette keeps the shapes that overlap inside it readable: a light line where one
    // surface passes in front of another (a leg in front of the body, an ear in front of the head).
    if opts.style == Style::Silhouette {
        f.outline = Some(ploceus_render::Outline { scale: cam.scale, color: SILHOUETTE_LINE });
    }
    let _ = (right, up);
    (f, cam, a, ticks)
}

/// Draw the panels: every frame in one batch (on the GPU when there is one), then the labels.
fn draw(img: &mut Image, parts: &[Part], prep: &[Prepared], jobs: &[Job]) {
    let mut frames = Vec::with_capacity(jobs.len());
    let mut metas = Vec::with_capacity(jobs.len());
    for j in jobs {
        let (f, cam, a, ticks) = plan(&parts[j.parts.clone()], &prep[j.parts.clone()], j);
        frames.push(f);
        metas.push((cam, a, ticks));
    }
    let drawn = ploceus_render::render_all(&frames);
    for ((j, (cam, a, ticks)), r) in jobs.iter().zip(metas).zip(drawn) {
        label(img, &parts[j.parts.clone()], &prep[j.parts.clone()], j, &cam, &a, &ticks, &r);
    }
}

/// Put a drawn panel in the picture, with its title, grid numbers, axis arrows and part names.
#[allow(clippy::too_many_arguments)]
fn label(img: &mut Image, parts: &[Part], prep: &[Prepared], j: &Job, cam: &Camera, a: &Area, ticks: &(Vec<(f64, f64)>, Vec<(f64, f64)>), r: &ploceus_render::Rendered) {
    let (px, py, pw, ph) = (j.px, j.py, j.pw, j.ph);
    let (ox, oy) = (px + a.ml, py + a.mt);
    for y in 0..r.h {
        for x in 0..r.w {
            img.set((ox + x) as i64, (oy + y) as i64, r.rgb[y * r.w + x]);
        }
    }
    if j.opts.style != Style::Engineering {
        return;
    }
    let (grid, mb, ml, ss) = (a.grid, a.mb, a.ml, SS);
    let (right, up, dir) = (cam.right, cam.up, cam.dir);
    // Labels.
    text(img, px + 8, py + 7, &j.view.title(), 2, INK);
    if grid {
        let names = ["X", "Y", "Z"];
        let axis_name = |v: Vec3| {
            let i = if v.x.abs() > 0.5 { 0 } else if v.y.abs() > 0.5 { 1 } else { 2 };
            format!("{}{}", if [v.x, v.y, v.z][i] < 0.0 { "-" } else { "" }, names[i])
        };
        let mut last = -100i64;
        for (x, v) in &ticks.0 {
            let s = num(*v);
            let tx = ox as i64 + *x as i64 - (s.len() as i64 * 6) / 2;
            if tx > last + 8 {
                text(img, tx.max(0) as usize, py + ph - mb + 8, &s, 1, INK);
                last = tx + s.len() as i64 * 6;
            }
        }
        for (y, v) in &ticks.1 {
            let s = num(*v);
            text(img, px + ml - 6 - s.len() * 6, oy + *y as usize - 3, &s, 1, INK);
        }
        let hl = format!("{} MM ->", axis_name(right));
        text(img, px + pw - 12 - hl.len() * 6, py + 10, &hl, 1, AXIS[0]);
        let vl = format!("UP: {} MM", axis_name(up));
        text(img, px + pw - 12 - vl.len() * 6, py + 20, &vl, 1, AXIS[2]);
    } else if parts.len() > 1 && j.opts.apart {
        // Name each part under it, staggering labels vertically so adjacent parts never collide.
        let mut placed: Vec<(i64, i64, i64, i64)> = Vec::new();
        let label_h = 18i64;
        for (p, pr) in parts.iter().zip(prep) {
            if let Some((a, c)) = p.body.bounds() {
                let mid = (a + c) * 0.5 + pr.offset;
                let (x, _, _) = cam.to_px(mid);
                let (_, y, _) = cam.to_px(v3(mid.x, mid.y, a.z + pr.offset.z));
                let s = p.name.to_uppercase();
                let lw = s.len() as i64 * 12;
                let tx = ((ox as f64 + x / ss as f64) as i64 - lw / 2).clamp(px as i64 + 2, ((px + pw) as i64 - lw - 2).max(px as i64 + 2));
                let mut ty = ((oy as f64 + y / ss as f64 + 12.0) as i64).clamp(py as i64 + 24, ((py + ph) as i64 - label_h).max(py as i64 + 24));
                let collides = |y: i64, placed: &[(i64, i64, i64, i64)]| {
                    let (x0, x1, y0, y1) = (tx - 4, tx + lw + 4, y - 2, y + label_h);
                    placed.iter().any(|&(ax0, ay0, ax1, ay1)| x0 < ax1 && ax0 < x1 && y0 < ay1 && ay0 < y1)
                };
                for _ in 0..8 {
                    if !collides(ty, &placed) {
                        break;
                    }
                    let next = ty + label_h + 2;
                    if next + label_h <= (py + ph) as i64 {
                        ty = next;
                    } else {
                        ty = (ty - label_h - 2).max(py as i64 + 24);
                    }
                }
                placed.push((tx, ty, tx + lw, ty + label_h));
                text(img, tx as usize, ty as usize, &s, 2, INK);
            }
        }
    }
    axes(img, px + 40, py + ph - (if grid { mb + 40 } else { 40 }), right, up, dir);
}

/// The axis arrows: x red, y green, z blue, as they lie in this view.
fn axes(img: &mut Image, x0: usize, y0: usize, right: Vec3, up: Vec3, dir: Vec3) {
    let dirs = [v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, 0.0, 1.0)];
    let names = ["X", "Y", "Z"];
    let mut into = Vec::new();
    for i in 0..3 {
        let (sx, sy) = (dirs[i].dot(right), dirs[i].dot(up));
        let len = (sx * sx + sy * sy).sqrt();
        if len < 0.25 {
            into.push(format!("{} {}", names[i], if dirs[i].dot(dir) > 0.0 { "INTO" } else { "OUT OF" }));
            continue;
        }
        let (ex, ey) = (x0 as f64 + sx * 26.0, y0 as f64 - sy * 26.0);
        let steps = 40;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let (x, y) = (x0 as f64 + (ex - x0 as f64) * t, y0 as f64 + (ey - y0 as f64) * t);
            for d in -1..=1 {
                img.set(x as i64 + d, y as i64, AXIS[i]);
                img.set(x as i64, y as i64 + d, AXIS[i]);
            }
        }
        let (lx, ly) = (x0 as f64 + sx * 36.0 - 5.0, y0 as f64 - sy * 36.0 - 7.0);
        text(img, lx.max(0.0) as usize, ly.max(0.0) as usize, names[i], 2, AXIS[i]);
    }
    for (k, s) in into.iter().enumerate() {
        text(img, x0 + 48, y0 - 3 + k * 10, &format!("{s} PAGE"), 1, INK);
    }
}

fn nice_step(raw: f64) -> f64 {
    let p = 10f64.dpowf(raw.max(1e-9).dlog10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if m * p >= raw {
            return m * p;
        }
    }
    10.0 * p
}

pub const PART_COLOURS: [&str; 5] = ["BLUE", "ORANGE", "GREEN", "PURPLE", "TEAL"];

/// What each part is drawn as, in order: its own colour by name when the design gives one
/// (`GALAXY BLACK`, or `#E8823A`), else a palette colour for the parts being made (counted
/// without the reference parts), "GRAY GHOST" for reference parts. When everything shown is a
/// reference part it is drawn solid, in colour.
pub fn colour_names(parts: &[Part]) -> Vec<String> {
    let ghosts = ghosted(parts);
    let mut k = 0;
    parts
        .iter()
        .map(|p| {
            if ghosts && p.reference {
                "GRAY GHOST".to_string()
            } else {
                k += 1;
                match p.color {
                    Some(c) => {
                        let hex = format!("#{:02x}{:02x}{:02x}", (c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8);
                        ploceus_lang::filament::name_of(&hex).map_or(hex.clone(), str::to_string).to_uppercase()
                    }
                    None => PART_COLOURS[(k - 1) % 5].to_string(),
                }
            }
        })
        .collect()
}

fn ghosted(parts: &[Part]) -> bool {
    parts.iter().any(|p| !p.reference)
}

/// `ploceus docs colours`: the filament colours a part can be drawn in.
pub fn colours_doc() -> String {
    let mut o = String::from("FILAMENT COLOURS\n  part body material PLA color \"galaxy black\" {     // by name, or a hex colour: color \"#e8823a\"\n  Renders draw the part in it (studio style shows it as printed: soft light, ground shadow).\n\n");
    for (name, hex) in ploceus_lang::filament::FILAMENTS {
        o += &format!("  {name:<18} {hex}\n");
    }
    o
}

pub fn num(x: f64) -> String {
    let s = format!("{:.2}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

// ---- text: a 5 x 7 bitmap font, upper case ----

fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x11, 0x0A, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0, 0, 0, 0, 0, 0x0C, 0x0C],
        '-' => [0, 0, 0, 0x1F, 0, 0, 0],
        '+' => [0, 0x04, 0x04, 0x1F, 0x04, 0x04, 0],
        '#' => [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010],
        ':' => [0, 0x0C, 0x0C, 0, 0x0C, 0x0C, 0],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '/' => [0, 0x01, 0x02, 0x04, 0x08, 0x10, 0],
        ',' => [0, 0, 0, 0, 0x0C, 0x04, 0x08],
        '=' => [0, 0, 0x1F, 0, 0x1F, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 0x1F],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        _ => [0; 7],
    }
}

pub fn text(img: &mut Image, x: usize, y: usize, s: &str, scale: usize, col: [f32; 3]) {
    for (k, ch) in s.chars().enumerate() {
        let g = glyph(ch);
        let gx = x + k * 6 * scale;
        for (row, bits) in g.iter().enumerate() {
            for colm in 0..5 {
                if bits & (0x10 >> colm) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            img.set((gx + colm * scale + dx) as i64, (y + row * scale + dy) as i64, col);
                        }
                    }
                }
            }
        }
    }
}

/// Minimal PNG (RGB8, zlib-compressed).
pub fn png(rgb: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width * 3 + 1) * height);
    for y in 0..height {
        raw.push(0);
        raw.extend_from_slice(&rgb[y * width * 3..(y + 1) * width * 3]);
    }
    // Rendered views are mostly flat colour: compressing them keeps a sheet well under the
    // size an agent can attach (a stored PNG of 1400 x 1026 is 4.3 MB).
    let z = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = 0xffff_ffffu32;
    for &b in &out[start..] {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}

/// Project the mesh onto a fixed grid. Normalizing each axis separately
/// preserves area ratios and keeps thin profiles measurable.
pub fn coverage(body: &Body) -> [f64; 3] {
    const N: usize = 144;
    let (lo, hi) = body.bounds().unwrap_or_default();
    let mesh = tessellate(body, &MeshParams { chord_tol: 0.04, max_angle: 0.15 });
    let mut color = vec![BG; N * N];
    [View::Front, View::Right, View::Top].map(|view| {
        let (right, up, dir) = view.basis();
        let pixel = |p: Vec3| {
            let scaled = |axis: Vec3| (p - lo).dot(axis) * N as f64 / (hi - lo).dot(axis).max(1e-9);
            [scaled(right), scaled(up), p.dot(dir)]
        };
        let mut depth = vec![f64::INFINITY; N * N];
        for t in &mesh.triangles {
            let tri = t.map(|i| mesh.positions[i as usize]);
            let t = ploceus_render::Tri::flat(tri.map(pixel), tri.map(|p| [p.x, p.y, p.z]), BG);
            ploceus_render::cpu::fill_triangle(&mut color, &mut depth, N, N, &t, None);
        }
        depth.iter().filter(|d| d.is_finite()).count() as f64 * 100.0 / (N * N) as f64
    })
}

/// The inner contour lines drawn inside a silhouette's black fill.
const SILHOUETTE_LINE: [f32; 3] = [0.78, 0.78, 0.78];

/// The outline of a body seen from the front, the right and the top, as numbers
/// ([`ploceus_render::outline`]): what it fills of its hull, its notches and holes.
pub fn outlines(body: &Body) -> [Option<ploceus_render::outline::Stats>; 3] {
    let mesh = tessellate(body, &MeshParams { chord_tol: 0.04, max_angle: 0.15 });
    let pos: Vec<[f64; 3]> = mesh.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
    [View::Front, View::Right, View::Top].map(|view| {
        let (right, up, _) = view.basis();
        ploceus_render::outline::of_mesh(&pos, &mesh.triangles, [right.x, right.y, right.z], [up.x, up.y, up.z], 160)
    })
}

/// A single feedback image. The assembled view includes ghosted references,
/// while the product and projections show only the manufactured geometry.
pub fn review(parts: &[Part]) -> Image {
    let t0 = std::time::Instant::now();
    let mut img = Image::new(960, 704);
    let studio = Options { style: Style::Studio, section: None, highlight: vec![], header: String::new(), looks: vec![], apart: false, focus: None, zoom: None };
    let mut sorted: Vec<_> = parts.iter().map(|p| Part { name: p.name, body: p.body, reference: p.reference, color: p.color, bought: p.bought }).collect();
    sorted.sort_by_key(|p| p.reference);
    let count = sorted.iter().take_while(|p| !p.reference).count();
    let n = if count == 0 { sorted.len() } else { count };
    let all = 0..sorted.len();
    let silhouette = Options { style: Style::Silhouette, ..studio.clone() };
    let engineering = Options { style: Style::Engineering, ..studio.clone() };
    let (lo, hi) = sorted[0].body.bounds().unwrap_or_default();
    let cut = Options { section: Some(Section { axis: 0, at: (lo.x + hi.x) * 0.5, above: true }), ..engineering.clone() };
    let job = |px, py, pw, ph, view, opts: &Options, parts: std::ops::Range<usize>| Job { px, py, pw, ph, view, opts: opts.clone(), single: true, parts };
    let jobs = vec![
        job(0, 0, 560, 400, View::Iso, &studio, 0..n),
        job(560, 0, 400, 200, View::Front, &silhouette, 0..n),
        job(560, 200, 400, 200, View::Right, &silhouette, 0..n),
        job(0, 400, 480, 304, View::Front, &engineering, all.clone()),
        job(480, 400, 480, 304, View::Right, &cut, all),
    ];
    let offsets = vec![v3(0.0, 0.0, 0.0); sorted.len()];
    let prep = prepare(&sorted, &offsets, finest_pixel(&sorted, &offsets, &jobs), &[]);
    draw(&mut img, &sorted, &prep, &jobs);
    for (i, v) in [View::Front, View::Right].into_iter().enumerate() {
        text(&mut img, 574, 8 + i * 200, &v.title(), 1, INK);
    }
    note_time(t0);
    img
}

/// One column per alternative, identical cameras, independently fitted.
pub fn board(models: &[Vec<Part>]) -> Image {
    let t0 = std::time::Instant::now();
    let mut img = Image::new(models.len() * 460, 850);
    let studio = Options { style: Style::Studio, section: None, highlight: vec![], header: String::new(), looks: vec![], apart: false, focus: None, zoom: None };
    let silhouette = Options { style: Style::Silhouette, ..studio.clone() };
    let mut all: Vec<Part> = Vec::new();
    let mut jobs = Vec::new();
    for (k, parts) in models.iter().enumerate() {
        let x = k * 460;
        text(&mut img, x + 20, 14, ["A", "B", "C"][k.min(2)], 3, INK);
        if parts.is_empty() {
            text(&mut img, x + 20, 72, "NO SOLID", 2, INK);
            continue;
        }
        let range = all.len()..all.len() + parts.len();
        all.extend(parts.iter().map(|p| Part { name: p.name, body: p.body, reference: p.reference, color: p.color, bought: p.bought }));
        jobs.push(Job { px: x, py: 40, pw: 460, ph: 360, view: View::Iso, opts: studio.clone(), single: true, parts: range.clone() });
        for (i, v) in [View::Front, View::Right].into_iter().enumerate() {
            jobs.push(Job { px: x, py: 400 + i * 220, pw: 460, ph: 220, view: v, opts: silhouette.clone(), single: true, parts: range.clone() });
        }
    }
    if !jobs.is_empty() {
        let offsets = vec![v3(0.0, 0.0, 0.0); all.len()];
        let prep = prepare(&all, &offsets, finest_pixel(&all, &offsets, &jobs), &[]);
        draw(&mut img, &all, &prep, &jobs);
    }
    note_time(t0);
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_parts_are_ghosts_and_skip_the_palette() {
        let m = ploceus_eval::evaluate("reference shaft {\n  s = cylinder(d: 6, h: 20)\n}\npart knob material PLA {\n  k = cylinder(d: 30, h: 15)\n}\npart cap material PLA {\n  c = cylinder(d: 10, h: 5) on knob.k.top\n}\n");
        let parts: Vec<Part> = m.parts.iter().map(|p| Part { name: &p.name, body: p.body.as_ref().unwrap(), reference: p.outside(), color: Part::rgb(p.color.as_deref()), bought: p.bought }).collect();
        assert_eq!(colour_names(&parts), ["GRAY GHOST", "BLUE", "ORANGE"]);
        // Alone, a reference part is drawn solid.
        assert_eq!(colour_names(&parts[..1]), ["BLUE"]);
        // The ghost is blended: the knob's colour shows through where the shaft is in front.
        let img = render(
            &parts,
            &[View::Front],
            &Options { style: Style::Engineering, section: None, highlight: vec![], header: String::new(), looks: vec![], apart: false, focus: None, zoom: None },
        );
        assert!(img.rgb.iter().any(|c| (c[0] - c[1]).abs() < 0.04 && (c[1] - c[2]).abs() < 0.06 && c[0] > 0.55 && c[0] < 0.9), "no gray ghost pixels");
    }

    fn examples() -> Vec<std::path::PathBuf> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "weave") {
                    out.push(p);
                }
            }
        }
        out.sort();
        out
    }

    fn opts(style: Style) -> Options {
        Options { style, section: None, highlight: vec![], header: String::new(), looks: vec![], apart: false, focus: None, zoom: None }
    }

    fn compare(a: &Image, b: &Image) -> (f64, f64) {
        assert_eq!((a.w, a.h), (b.w, b.h));
        let (mut sum, mut far) = (0.0f64, 0usize);
        for (p, q) in a.rgb.iter().zip(&b.rgb) {
            let d = (0..3).map(|k| (p[k].clamp(0.0, 1.0) - q[k].clamp(0.0, 1.0)).abs()).fold(0.0f32, f32::max);
            sum += d as f64;
            if d > 0.15 {
                far += 1;
            }
        }
        (sum / a.rgb.len() as f64, far as f64 / a.rgb.len() as f64)
    }

    #[test]
    fn gpu_and_cpu_draw_the_same_sheets() {
        if ploceus_render::gpu::shared().is_none() {
            eprintln!("no GPU adapter: only the CPU draws here");
            return;
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pcb_enclosure.weave");
        let src = std::fs::read_to_string(&path).unwrap();
        let m = ploceus_eval::evaluate_in(&src, path.parent());
        let parts: Vec<Part> = m.parts.iter().filter_map(|p| Some(Part { name: &p.name, body: p.body.as_ref()?, reference: p.outside(), color: Part::rgb(p.color.as_deref()), bought: p.bought })).collect();
        let sheet = [View::Iso, View::Front, View::Right, View::Top];
        let mut cut = opts(Style::Engineering);
        cut.section = Some(Section { axis: 1, at: 0.0, above: false });
        for (o, views) in [(opts(Style::Engineering), &sheet[..]), (opts(Style::Studio), &sheet[..]), (cut, &sheet[1..2]), (opts(Style::Silhouette), &sheet[..])] {
            let t = std::time::Instant::now();
            let cpu = ploceus_render::with_backend(ploceus_render::Backend::Cpu, || render(&parts, views, &o));
            let tc = t.elapsed();
            let t = std::time::Instant::now();
            let gpu = ploceus_render::with_backend(ploceus_render::Backend::Gpu, || render(&parts, views, &o));
            let tg = t.elapsed();
            let (mean, share) = compare(&cpu, &gpu);
            eprintln!("{:?}: cpu {tc:?}, gpu {tg:?}; mean difference {mean:.4}, {:.2}% of pixels off by more than 0.15", o.style as u8, share * 100.0);
            assert!(mean < 0.006 && share < 0.02, "GPU and CPU pictures differ: mean {mean}, share {share}");
        }
        // Reviews and boards go through the same frames.
        let a = ploceus_render::with_backend(ploceus_render::Backend::Cpu, || review(&parts));
        let b = ploceus_render::with_backend(ploceus_render::Backend::Gpu, || review(&parts));
        let (mean, share) = compare(&a, &b);
        assert!(mean < 0.006 && share < 0.02, "review: mean {mean}, share {share}");
    }

    #[test]
    fn filament_colours_are_drawn_and_named() {
        let m = ploceus_eval::evaluate("part a material PLA color \"signal red\" {\n  b = box(30, 20, h: 10)\n}\npart b material PLA {\n  c = box(10, 10, h: 10) at {x: 40, y: 0, z: 0}\n}\n");
        assert_eq!(m.errors(), 0);
        let parts: Vec<Part> = m.parts.iter().map(|p| Part { name: &p.name, body: p.body.as_ref().unwrap(), reference: p.outside(), color: Part::rgb(p.color.as_deref()), bought: p.bought }).collect();
        assert_eq!(colour_names(&parts), ["SIGNAL RED", "ORANGE"]);
        for style in [Style::Engineering, Style::Studio] {
            let img = render(&parts, &[View::Front], &opts(style));
            let red = img.rgb.iter().filter(|c| c[0] > 0.45 && c[0] > 2.0 * c[1] && c[0] > 2.0 * c[2]).count();
            assert!(red > 2000, "{red} red pixels");
        }
    }

    #[test]
    fn studio_shot_reads_a_dark_filament_and_casts_a_shadow() {
        let m = ploceus_eval::evaluate("part a material PLA color \"galaxy black\" {\n  b = rounded_box(size(40, 30), h: 20, r: 6)\n}\n");
        let parts: Vec<Part> = m.parts.iter().map(|p| Part { name: &p.name, body: p.body.as_ref().unwrap(), reference: p.outside(), color: Part::rgb(p.color.as_deref()), bought: p.bought }).collect();
        let img = render(&parts, &[View::Iso], &opts(Style::Studio));
        let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        // The part: dark but not a black hole, its faces told apart.
        let dark: Vec<f32> = img.rgb.iter().map(|c| lum(*c)).filter(|l| *l < 0.4).collect();
        assert!(dark.len() > 50_000, "{}", dark.len());
        let lo = dark.iter().cloned().fold(1.0f32, f32::min);
        let hi = dark.iter().cloned().fold(0.0f32, f32::max);
        assert!(hi > 0.18 && hi - lo > 0.06, "faces not told apart: {lo}..{hi}");
        // The shadow: background pixels darkened, softly (several levels between).
        let bg = lum(BG);
        let shaded = img.rgb.iter().map(|c| lum(*c)).filter(|l| *l < bg - 0.02 && *l > bg - 0.25).count();
        assert!(shaded > 5_000, "{shaded} shadow pixels");
    }

    #[test]
    fn display_meshes_follow_the_view() {
        let m = ploceus_eval::evaluate("part a material PLA {\n  b = cylinder(d: 30, h: 10)\n  h = cut hole(d: 3) on b.top at {x: 8, y: 0} through\n}\n");
        let parts: Vec<Part> = m.parts.iter().map(|p| Part { name: &p.name, body: p.body.as_ref().unwrap(), reference: false, color: None, bought: false }).collect();
        let offsets = vec![v3(0.0, 0.0, 0.0)];
        let job = |pw: usize, ph: usize, zoom: Option<f64>| Job { px: 0, py: 0, pw, ph, view: View::Iso, opts: Options { zoom, ..opts(Style::Engineering) }, single: true, parts: 0..1 };
        let sheet = finest_pixel(&parts, &offsets, &[job(700, 500, None)]);
        let big = finest_pixel(&parts, &offsets, &[job(1300, 860, None)]);
        let zoomed = finest_pixel(&parts, &offsets, &[job(1300, 860, Some(8.0))]);
        let thumb = finest_pixel(&parts, &offsets, &[job(160, 120, None)]);
        assert!(thumb > sheet && sheet > big && big > zoomed, "{thumb} {sheet} {big} {zoomed}");
        assert!((big / zoomed - 8.0).abs() < 0.01);
        let tris = |px: f64| prepare(&parts, &offsets, px, &[])[0].mesh.triangles.len();
        assert!(tris(thumb) < tris(sheet) && tris(sheet) <= tris(big) && tris(big) < tris(zoomed), "{} {} {} {}", tris(thumb), tris(sheet), tris(big), tris(zoomed));
    }

    #[test]
    fn every_example_meshes_closed_at_every_view_quality() {
        for path in examples() {
            let src = std::fs::read_to_string(&path).unwrap();
            let m = ploceus_eval::evaluate_in(&src, path.parent());
            for p in &m.parts {
                let Some(b) = &p.body else { continue };
                for px in [0.01, 0.08, 0.5, 3.0] {
                    let mesh = ploceus_kernel::display::display_mesh(b, px);
                    assert!(mesh.is_watertight(), "{}: part {} open at {px} mm a pixel", path.display(), p.name);
                }
            }
        }
    }
}
