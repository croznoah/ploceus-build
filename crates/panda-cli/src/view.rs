//! Headless preview: a small CPU rasterizer for the agent's (and a person's) quick look.
//! Shaded faces from the display mesh, exact B-rep edges drawn on top. A sheet shows four
//! labelled views (iso, front, right, top) with axis arrows and, for one part, a millimetre
//! grid; a section plane cuts the part open (cut material is drawn red), and named features
//! can be highlighted. Writes a PNG with no dependencies.
//! (The interactive wgpu renderer is a separate milestone.)

use panda_geom::{Vec3, v3};
use panda_kernel::{Body, FaceId, MeshParams, tessellate};

const PALETTE: [[f32; 3]; 5] = [[0.36, 0.55, 0.80], [0.85, 0.55, 0.30], [0.45, 0.72, 0.45], [0.75, 0.45, 0.70], [0.30, 0.64, 0.64]];
/// Reference parts (bought or existing objects the design fits around) are drawn as a gray
/// see-through ghost, so the printed parts read first and what is inside them still shows.
const GHOST: [f32; 3] = [0.60, 0.63, 0.67];
const GHOST_ALPHA: f32 = 0.30;
const GHOST_INK: [f32; 3] = [0.50, 0.53, 0.58];
const BG: [f32; 3] = [0.97, 0.97, 0.96];
const INK: [f32; 3] = [0.12, 0.13, 0.16];
const CUT: [f32; 3] = [0.86, 0.30, 0.28];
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
                let cam = v3(az.sin() * el.cos(), -az.cos() * el.cos(), el.sin());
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

/// A plane that cuts the parts open: the half toward the iso viewer (+x, -y or +z of the
/// plane) is taken away.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub axis: usize,
    pub at: f64,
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
        Some(Section { axis, at: v.trim().parse().ok()? })
    }
    fn removed(&self, p: Vec3) -> bool {
        let c = [p.x, p.y, p.z][self.axis];
        match self.axis {
            1 => c < self.at,
            _ => c > self.at,
        }
    }
    pub fn label(&self) -> String {
        let name = ["X", "Y", "Z"][self.axis];
        let side = ["+X", "-Y", "+Z"][self.axis];
        format!("SECTION {name}={} ({side} HALF REMOVED, CUT MATERIAL RED)", num(self.at))
    }
}

pub struct Part<'a> {
    pub name: &'a str,
    pub body: &'a Body,
    pub reference: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Engineering,
    Studio,
    Silhouette,
}

pub struct Options {
    pub style: Style,
    pub section: Option<Section>,
    /// Features whose faces are drawn orange; the rest fade.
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
    mesh: panda_kernel::Mesh,
    hot: Vec<bool>,
    offset: Vec3,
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
    let prepared = prepare(parts, opts);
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
    for (k, &v) in views.iter().enumerate() {
        let (cx, cy) = ((k % cols) * pw, header_h + (k / cols) * ph);
        panel(&mut img, cx, cy, pw, ph, parts, &prepared, v, opts, single);
        if !technical {
            continue;
        }
        // Panel frame.
        for x in cx..cx + pw {
            img.set(x as i64, cy as i64, DIM);
        }
        for y in cy..cy + ph {
            img.set(cx as i64, y as i64, DIM);
        }
    }
    img
}

fn prepare(parts: &[Part], opts: &Options) -> Vec<Prepared> {
    // Lay several parts out along x with a gap; one part stays where it is.
    let mut out = Vec::new();
    let mut x = 0.0;
    for p in parts {
        let (lo, hi) = p.body.bounds().unwrap_or_default();
        let offset = if parts.len() == 1 || !opts.apart { v3(0.0, 0.0, 0.0) } else { v3(x - lo.x, -(lo.y + hi.y) / 2.0, -lo.z) };
        x += (hi.x - lo.x) + 0.15 * (hi.x - lo.x).max(10.0);
        let mesh = tessellate(p.body, &MeshParams { chord_tol: 0.02, max_angle: 0.15 });
        let hot = (0..p.body.faces.len())
            .map(|i| {
                let f = &p.body.faces[FaceId(i as u32).ix()];
                std::iter::once(&f.tag).chain(f.merged.iter()).any(|t| opts.highlight.iter().any(|h| *h == t.feature))
            })
            .collect();
        out.push(Prepared { mesh, hot, offset });
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn panel(img: &mut Image, px: usize, py: usize, pw: usize, ph: usize, parts: &[Part], prep: &[Prepared], view: View, opts: &Options, single: bool) {
    let (right, up, dir) = view.basis();
    let ss = 2;
    let technical = opts.style == Style::Engineering;
    let studio = opts.style == Style::Studio;
    let grid = technical && single && view.ortho();
    let (ml, mb, mt) = (if grid { 58 } else { 10 }, if grid { 26 } else { 10 }, 26);
    let (w, h) = ((pw - ml - 10) * ss, (ph - mb - mt) * ss);
    let light = if studio { v3(-0.52, -0.72, 1.0).normalized() } else { v3(0.4, -0.5, 0.9).normalized() };
    // Mild perspective only on the product shot. Centre the camera on the
    // assembly so an origin far from the part cannot distort it.
    let mut low = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = -low;
    for (part, pr) in parts.iter().zip(prep) {
        if let Some((a, b)) = part.body.bounds() {
            let (a, b) = (a + pr.offset, b + pr.offset);
            low = low.min(a);
            high = high.max(b);
        }
    }
    let centre = (low + high) * 0.5;
    let distance = (high - low).length().max(1.0) * 3.4;
    let project = |p: Vec3| {
        if studio && view == View::Iso {
            let q = p - centre;
            let d = q.dot(dir);
            let k = distance / (distance + d);
            (q.dot(right) * k, q.dot(up) * k, d * k)
        } else {
            (p.dot(right), p.dot(up), p.dot(dir))
        }
    };

    // Fit every part's box to the panel.
    let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    for (p, pr) in parts.iter().zip(prep) {
        if let Some((a, c)) = p.body.bounds() {
            for k in 0..8 {
                let q = v3(if k & 1 == 0 { a.x } else { c.x }, if k & 2 == 0 { a.y } else { c.y }, if k & 4 == 0 { a.z } else { c.z });
                let (sx, sy, _) = project(q + pr.offset);
                lo = (lo.0.min(sx), lo.1.min(sy));
                hi = (hi.0.max(sx), hi.1.max(sy));
            }
        }
    }
    let span = ((hi.0 - lo.0).max(1e-6), (hi.1 - lo.1).max(1e-6));
    let zoom = opts.zoom.unwrap_or(if opts.focus.is_some() { 3.0 } else { 1.0 }).clamp(0.25, 100.0);
    let scale = 0.9 * (w as f64 / span.0).min(h as f64 / span.1) * zoom;
    let (cx, cy) = match opts.focus {
        Some(q) => {
            let (fx, fy, _) = project(q);
            (fx, fy)
        }
        None => ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0),
    };
    let to_px = |p: Vec3| {
        let (sx, sy, d) = project(p);
        ((sx - cx) * scale + w as f64 / 2.0, h as f64 / 2.0 - (sy - cy) * scale, d)
    };
    let from_px = |x: f64, y: f64| ((x - w as f64 / 2.0) / scale + cx, (h as f64 / 2.0 - y) / scale + cy);

    let mut color = vec![BG; w * h];
    let mut depth = vec![f64::INFINITY; w * h];

    if studio && view == View::Iso {
        // Project the actual mesh onto the ground and soften the footprint.
        let floor = |p: Vec3| to_px(v3(p.x + 0.12 * (p.z - low.z), p.y + 0.16 * (p.z - low.z), low.z));
        for pr in prep {
            for tri in &pr.mesh.triangles {
                fill_triangle(&mut color, &mut depth, w, h, tri.map(|i| pr.mesh.positions[i as usize]), pr.offset, &floor, BG, None);
            }
        }
        let mut mask: Vec<f32> = depth.iter().map(|z| if z.is_finite() { 1.0 } else { 0.0 }).collect();
        let mut tmp = vec![0.0; mask.len()];
        let r = h / 36;
        for _ in 0..3 {
            for (len, stride, lines, step) in [(w, 1, h, w), (h, w, w, 1)] {
                for line in 0..lines {
                    let at = |i: usize| line * step + i * stride;
                    let mut sum: f32 = (0..r).map(|i| mask[at(i)]).sum();
                    for i in 0..len {
                        if i + r < len {
                            sum += mask[at(i + r)];
                        }
                        if i > r {
                            sum -= mask[at(i - r - 1)];
                        }
                        tmp[at(i)] = sum / (2 * r + 1) as f32;
                    }
                }
                std::mem::swap(&mut mask, &mut tmp);
            }
        }
        for (c, a) in color.iter_mut().zip(mask) {
            *c = BG.map(|v| v * (1.0 - 0.22 * a));
        }
        depth.fill(f64::INFINITY);
    }

    // Grid lines at round millimetres, behind the part.
    let mut ticks: (Vec<(f64, f64)>, Vec<(f64, f64)>) = (Vec::new(), Vec::new());
    if grid {
        let (a0, b0) = from_px(0.0, h as f64);
        let (a1, b1) = from_px(w as f64, 0.0);
        let step = nice_step((a1 - a0).max(b1 - b0) / 8.0);
        let mut v = (a0 / step).ceil() * step;
        while v <= a1 {
            let x = (v - cx) * scale + w as f64 / 2.0;
            for y in 0..h {
                color[y * w + (x as usize).min(w - 1)] = GRID;
            }
            ticks.0.push((x / ss as f64, v));
            v += step;
        }
        let mut v = (b0 / step).ceil() * step;
        while v <= b1 {
            let y = h as f64 / 2.0 - (v - cy) * scale;
            for x in 0..w {
                color[(y as usize).min(h - 1) * w + x] = GRID;
            }
            ticks.1.push((y / ss as f64, v));
            v += step;
        }
    }

    let section = opts.section;
    let any_hot = !opts.highlight.is_empty();
    let bias = 0.004 * span.0.max(span.1);
    let ghosts = ghosted(parts);
    let names = colour_names(parts);
    // Reference parts go into their own buffers (nearest surface only) and are blended over
    // the solid parts afterwards.
    let mut gcolor = vec![GHOST; if ghosts { w * h } else { 0 }];
    let mut gdepth = vec![f64::INFINITY; if ghosts { w * h } else { 0 }];
    let order: Vec<usize> = (0..parts.len()).filter(|&k| !(ghosts && parts[k].reference)).chain((0..parts.len()).filter(|&k| ghosts && parts[k].reference)).collect();
    for k in order {
        let (p, pr) = (&parts[k], &prep[k]);
        let ghost = ghosts && p.reference;
        let base = PART_COLOURS.iter().position(|c| *c == names[k]).map_or(GHOST, |i| PALETTE[i]);
        let mesh = &pr.mesh;
        for (ti, t) in mesh.triangles.iter().enumerate() {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let n = (b - a).cross(c - a).normalized();
            let back = if studio && view == View::Iso { n.dot(a + pr.offset - centre + dir * distance) >= 0.0 } else { n.dot(dir) >= 0.0 };
            if back && section.is_none() {
                continue;
            }
            let face = mesh.tri_face[ti];
            let col = if opts.style == Style::Silhouette {
                [0.0; 3]
            } else if studio {
                let key = (0.52 + 0.48 * n.dot(light)).max(0.0);
                let rim = (1.0 + n.dot(dir)).clamp(0.0, 1.0).powi(4);
                let gloss = n.dot((light - dir).normalized()).max(0.0).powi(14);
                [0.58, 0.71, 0.75].map(|v| (v * (0.18 + 0.92 * key) + 0.12 * rim + 0.16 * gloss) as f32)
            } else if ghost {
                let shade = if back { 0.8 } else { (0.55 + 0.45 * n.dot(light).max(0.0)) as f32 };
                GHOST.map(|x| (x * shade).min(1.0))
            } else if back {
                CUT
            } else {
                let shade = (0.35 + 0.65 * n.dot(light).max(0.0) + 0.15 * (-n.dot(dir))).min(1.1) as f32;
                let tint = if !any_hot {
                    base
                } else if pr.hot.get(face.ix()).copied().unwrap_or(false) {
                    HI
                } else {
                    DIM
                };
                tint.map(|x| (x * shade).min(1.0))
            };
            let off = pr.offset;
            if ghost {
                fill_triangle(&mut gcolor, &mut gdepth, w, h, [a, b, c], off, &to_px, col, section.as_ref());
            } else {
                fill_triangle(&mut color, &mut depth, w, h, [a, b, c], off, &to_px, col, section.as_ref());
            }
        }
        // A ghost's edges show where they are in front of the solid parts and of its own
        // nearer surface; they are drawn after the blend, below.
        if ghost || !technical {
            continue;
        }
        // Exact edges, slightly in front so they win against their own faces.
        let body = p.body;
        for (i, e) in body.edges.iter().enumerate() {
            let fs = body.edge_faces(panda_kernel::EdgeId(i as u32));
            if fs.len() == 2 && body.surface_of(fs[0]).same_domain(body.surface_of(fs[1]), 1e-6) {
                continue;
            }
            let n = e.curve.segments_for(e.t1 - e.t0, 0.02, 0.08);
            let pt = |j: usize| e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / n as f64);
            for j in 1..=n {
                let (q0, q1) = (pt(j - 1), pt(j));
                if let Some(s) = &section
                    && (s.removed(q0) || s.removed(q1))
                {
                    continue;
                }
                draw_line(&mut color, &depth, w, h, to_px(q0 + pr.offset), to_px(q1 + pr.offset), bias, INK, ss as f64 * 1.2);
            }
        }
    }

    // Blend the ghosts over the solid parts where they are nearer, then draw their edges.
    if ghosts {
        for i in 0..w * h {
            if gdepth[i] < depth[i] {
                let a = GHOST_ALPHA;
                color[i] = [0, 1, 2].map(|j| color[i][j] * (1.0 - a) + gcolor[i][j] * a);
            }
        }
        let front: Vec<f64> = depth.iter().zip(&gdepth).map(|(a, b)| a.min(*b)).collect();
        for (p, pr) in parts.iter().zip(prep).filter(|(p, _)| p.reference) {
            let body = p.body;
            for (i, e) in body.edges.iter().enumerate() {
                let fs = body.edge_faces(panda_kernel::EdgeId(i as u32));
                if fs.len() == 2 && body.surface_of(fs[0]).same_domain(body.surface_of(fs[1]), 1e-6) {
                    continue;
                }
                let n = e.curve.segments_for(e.t1 - e.t0, 0.02, 0.08);
                let pt = |j: usize| e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / n as f64);
                for j in 1..=n {
                    let (q0, q1) = (pt(j - 1), pt(j));
                    if let Some(s) = &section
                        && (s.removed(q0) || s.removed(q1))
                    {
                        continue;
                    }
                    draw_line(&mut color, &front, w, h, to_px(q0 + pr.offset), to_px(q1 + pr.offset), bias, GHOST_INK, ss as f64 * 0.9);
                }
            }
        }
    }

    if studio {
        // Screen-space contact shading. Opposed samples cancel the slope
        // of flat surfaces, leaving creases and recessed details. A pair reaching across a
        // depth step much deeper than its radius (a silhouette in front of a far surface)
        // is not a crease: its weight fades to nothing, or each silhouette would darken
        // bands offset by each radius, ghost copies of its outline. Such a step instead gets
        // a thin line on its far side, right against the silhouette, which keeps a flat top
        // apart from a flat floor behind it.
        // Rows are independent (depth is only read): split them over the cores.
        let depth = &depth;
        let shade_row = |y: usize, row: &mut [[f32; 3]]| {
            for (x, c) in row.iter_mut().enumerate() {
                let i = y * w + x;
                let z = depth[i];
                if !z.is_finite() {
                    continue;
                }
                let mut shade = 0.0;
                for r in [h / 100, h / 36, h / 16] {
                    if x < r || y < r || x + r >= w || y + r >= h {
                        continue;
                    }
                    for delta in [r, r * w, r * (w + 1), r * (w - 1)] {
                        let a = depth[i - delta];
                        let b = depth[i + delta];
                        if a.is_finite() && b.is_finite() {
                            let reach = (z - a).max(z - b) * scale / r as f64;
                            let fade = (2.0 - reach).clamp(0.0, 1.0);
                            shade += ((2.0 * z - a - b) * scale / r as f64).clamp(0.0, 1.0) * fade;
                        }
                    }
                }
                let mut line = 0.0f64;
                if x >= ss && y >= ss && x + ss < w && y + ss < h {
                    for delta in [ss, ss * w, ss * (w + 1), ss * (w - 1)] {
                        for q in [depth[i - delta], depth[i + delta]] {
                            if q.is_finite() {
                                line = line.max(((z - q) * scale / (4 * ss) as f64 - 1.0).clamp(0.0, 1.0));
                            }
                        }
                    }
                }
                *c = c.map(|v| v * (1.0 - 0.035 * shade as f32) * (1.0 - 0.22 * line as f32));
            }
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
        let band = h.div_ceil(threads).max(1);
        std::thread::scope(|sc| {
            for (k, chunk) in color.chunks_mut(band * w).enumerate() {
                let shade_row = &shade_row;
                sc.spawn(move || {
                    for (j, row) in chunk.chunks_mut(w).enumerate() {
                        shade_row(k * band + j, row);
                    }
                });
            }
        });
    }
    // Downsample into the panel.
    let (ox, oy) = (px + ml, py + mt);
    for y in 0..h / ss {
        for x in 0..w / ss {
            let mut acc = [0.0f32; 3];
            for dy in 0..ss {
                for dx in 0..ss {
                    let c = color[(y * ss + dy) * w + x * ss + dx];
                    for i in 0..3 {
                        acc[i] += c[i] / (ss * ss) as f32;
                    }
                }
            }
            img.set((ox + x) as i64, (oy + y) as i64, acc);
        }
    }

    if !technical {
        return;
    }
    // Labels.
    text(img, px + 8, py + 7, &view.title(), 2, INK);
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
    } else if parts.len() > 1 && opts.apart {
        // Name each part under it, staggering labels vertically so adjacent parts never collide.
        let mut placed: Vec<(i64, i64, i64, i64)> = Vec::new();
        let label_h = 18i64;
        for (p, pr) in parts.iter().zip(prep) {
            if let Some((a, c)) = p.body.bounds() {
                let mid = (a + c) * 0.5 + pr.offset;
                let (x, _, _) = to_px(mid);
                let (_, y, _) = to_px(v3(mid.x, mid.y, a.z + pr.offset.z));
                let s = p.name.to_uppercase();
                let lw = s.len() as i64 * 12;
                let tx = ((ox as f64 + x / ss as f64) as i64 - lw / 2).clamp(px as i64 + 2, (px + pw) as i64 - lw - 2);
                let mut ty = ((oy as f64 + y / ss as f64 + 12.0) as i64).clamp(py as i64 + 24, (py + ph) as i64 - label_h);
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
    let p = 10f64.powf(raw.max(1e-9).log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if m * p >= raw {
            return m * p;
        }
    }
    10.0 * p
}

pub const PART_COLOURS: [&str; 5] = ["BLUE", "ORANGE", "GREEN", "PURPLE", "TEAL"];

/// What each part is drawn as, in order: a palette colour for the parts being made (counted
/// without the reference parts), "GRAY GHOST" for reference parts. When everything shown is a
/// reference part it is drawn solid, in colour.
pub fn colour_names(parts: &[Part]) -> Vec<&'static str> {
    let ghosts = ghosted(parts);
    let mut k = 0;
    parts
        .iter()
        .map(|p| {
            if ghosts && p.reference {
                "GRAY GHOST"
            } else {
                k += 1;
                PART_COLOURS[(k - 1) % 5]
            }
        })
        .collect()
}

fn ghosted(parts: &[Part]) -> bool {
    parts.iter().any(|p| !p.reference)
}

pub fn num(x: f64) -> String {
    let s = format!("{:.2}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

#[allow(clippy::too_many_arguments)]
fn fill_triangle(
    color: &mut [[f32; 3]],
    depth: &mut [f64],
    w: usize,
    h: usize,
    world: [Vec3; 3],
    off: Vec3,
    to_px: &dyn Fn(Vec3) -> (f64, f64, f64),
    col: [f32; 3],
    section: Option<&Section>,
) {
    let [a, b, c] = world.map(|p| to_px(p + off));
    let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    if area.abs() < 1e-12 {
        return;
    }
    if let Some(s) = section
        && world.iter().all(|p| s.removed(*p))
    {
        return;
    }
    let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
    let x1 = (a.0.max(b.0).max(c.0).ceil().max(0.0) as usize).min(w.saturating_sub(1));
    let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
    let y1 = (a.1.max(b.1).max(c.1).ceil().max(0.0) as usize).min(h.saturating_sub(1));
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let w0 = ((b.0 - px) * (c.1 - py) - (b.1 - py) * (c.0 - px)) / area;
            let w1 = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-9 || w1 < -1e-9 || w2 < -1e-9 {
                continue;
            }
            if let Some(s) = section {
                let p = world[0] * w0 + world[1] * w1 + world[2] * w2;
                if s.removed(p) {
                    continue;
                }
            }
            let d = w0 * a.2 + w1 * b.2 + w2 * c.2;
            let i = y * w + x;
            if d < depth[i] {
                depth[i] = d;
                color[i] = col;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line(color: &mut [[f32; 3]], depth: &[f64], w: usize, h: usize, a: (f64, f64, f64), b: (f64, f64, f64), bias: f64, ink: [f32; 3], thick: f64) {
    let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let steps = (len * 2.0).ceil().max(1.0) as usize;
    let r = (thick / 2.0).ceil() as i64;
    for s in 0..=steps {
        let t = s as f64 / steps as f64;
        let (x, y, d) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
        for dy in -r..=r {
            for dx in -r..=r {
                if ((dx * dx + dy * dy) as f64).sqrt() > thick / 2.0 {
                    continue;
                }
                let (px, py) = (x as i64 + dx, y as i64 + dy);
                if px < 0 || py < 0 || px >= w as i64 || py >= h as i64 {
                    continue;
                }
                let i = py as usize * w + px as usize;
                if d - bias <= depth[i] {
                    color[i] = ink;
                }
            }
        }
    }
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
            (scaled(right), scaled(up), p.dot(dir))
        };
        let mut depth = vec![f64::INFINITY; N * N];
        for t in &mesh.triangles {
            let tri = t.map(|i| mesh.positions[i as usize]);
            fill_triangle(&mut color, &mut depth, N, N, tri, v3(0.0, 0.0, 0.0), &pixel, BG, None);
        }
        depth.iter().filter(|d| d.is_finite()).count() as f64 * 100.0 / (N * N) as f64
    })
}

/// A single feedback image. The assembled view includes ghosted references,
/// while the product and projections show only the manufactured geometry.
pub fn review(parts: &[Part]) -> Image {
    let mut img = Image::new(960, 704);
    let mut opts = Options { style: Style::Studio, section: None, highlight: vec![], header: String::new(), looks: vec![], apart: false, focus: None, zoom: None };
    let mut sorted: Vec<_> = parts.iter().map(|p| Part { name: p.name, body: p.body, reference: p.reference }).collect();
    sorted.sort_by_key(|p| p.reference);
    let prep = prepare(&sorted, &opts);
    let count = sorted.iter().take_while(|p| !p.reference).count();
    let n = if count == 0 { sorted.len() } else { count };
    let product = &sorted[..n];
    panel(&mut img, 0, 0, 560, 400, product, &prep[..n], View::Iso, &opts, true);
    opts.style = Style::Silhouette;
    for (i, v) in [View::Front, View::Right].into_iter().enumerate() {
        panel(&mut img, 560, 200*i, 400, 200, product, &prep[..n], v, &opts, true);
        text(&mut img, 574, 8+i*200, &v.title(), 1, INK);
    }
    opts.style = Style::Engineering;
    panel(&mut img, 0, 400, 480, 304, &sorted, &prep, View::Front, &opts, true);
    let (lo, hi) = product[0].body.bounds().unwrap_or_default();
    opts.section = Some(Section { axis: 0, at: (lo.x + hi.x)*0.5 });
    panel(&mut img, 480, 400, 480, 304, &sorted, &prep, View::Right, &opts, true);
    img
}

/// One column per alternative, identical cameras, independently fitted.
pub fn board(models: &[Vec<Part>]) -> Image {
    let mut img = Image::new(models.len() * 460, 850);
    for (k, parts) in models.iter().enumerate() {
        let x = k * 460;
        text(&mut img, x + 20, 14, ["A", "B", "C"][k], 3, INK);
        if parts.is_empty() {
            text(&mut img, x + 20, 72, "NO SOLID", 2, INK);
            continue;
        }
        let mut opts = Options { style: Style::Studio, section: None, highlight: vec![], header: String::new(), looks: vec![], apart: false, focus: None, zoom: None };
        let prep = prepare(parts, &opts);
        panel(&mut img, x, 40, 460, 360, parts, &prep, View::Iso, &opts, true);
        opts.style = Style::Silhouette;
        for (i, v) in [View::Front, View::Right].into_iter().enumerate() {
            panel(&mut img, x, 400 + i * 220, 460, 220, parts, &prep, v, &opts, true);
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_parts_are_ghosts_and_skip_the_palette() {
        let m = panda_eval::evaluate("reference shaft {\n  s = cylinder(d: 6, h: 20)\n}\npart knob {\n  k = cylinder(d: 30, h: 15)\n}\npart cap {\n  c = cylinder(d: 10, h: 5) on knob.k.top\n}\n");
        let parts: Vec<Part> = m.parts.iter().map(|p| Part { name: &p.name, body: p.body.as_ref().unwrap(), reference: p.reference }).collect();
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
}
