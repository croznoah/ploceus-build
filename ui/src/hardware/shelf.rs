//! Bought parts to look at: each built from its catalogue design, once, off the UI thread, and
//! kept. Cards and lists draw them with the small software rasteriser here, the 3D view puts
//! them where the design does.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use egui::{Color32, ColorImage};
use glam::{Mat3, Vec3, vec3};

#[derive(Clone, Copy)]
pub struct Mat {
    /// As written, for the 3D view.
    pub srgb: Color32,
    color: Vec3,
    rough: f32,
    metal: f32,
}

pub struct Tri {
    pub p: [Vec3; 3],
    pub n: [Vec3; 3],
    pub m: usize,
}

/// A bought part's triangles, z up, in the frame its design is built in.
pub struct Model {
    pub tris: Vec<Tri>,
    pub mats: Vec<Mat>,
    pub lo: Vec3,
    pub hi: Vec3,
}

// ---------------------------------------------------------------- workers

type Job = Box<dyn FnOnce() + Send>;

/// Run `job` on one of a few threads, the newest first: what was just scrolled into view.
pub fn later(job: impl FnOnce() + Send + 'static) {
    static JOBS: OnceLock<&'static (Mutex<Vec<Job>>, Condvar)> = OnceLock::new();
    let q = JOBS.get_or_init(|| {
        let q: &'static (Mutex<Vec<Job>>, Condvar) = Box::leak(Box::default());
        let n = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
        for _ in 0..n {
            let _ = std::thread::Builder::new().name("ploceus-hardware".into()).spawn(move || {
                loop {
                    let mut jobs = q.0.lock().unwrap();
                    let job = loop {
                        match jobs.pop() {
                            Some(j) => break j,
                            None => jobs = q.1.wait(jobs).unwrap(),
                        }
                    };
                    drop(jobs);
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                }
            });
        }
        q
    });
    q.0.lock().unwrap().push(Box::new(job));
    q.1.notify_one();
}

// ---------------------------------------------------------------- models

#[derive(Clone)]
pub enum Load {
    Building,
    Ready(Arc<Model>),
    /// It has no design, or that does not build.
    Nothing,
}

#[derive(Default)]
struct Shelf {
    models: HashMap<String, (Load, u64)>,
    /// Counts lookups, to know the least used.
    clock: u64,
}

/// Models kept: past this, those looked at longest ago go.
const KEEP: usize = 256;

fn shelf() -> &'static Mutex<Shelf> {
    static S: OnceLock<Mutex<Shelf>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// The model a design makes: building it if it is not there yet, and repainting when it is.
pub fn model(ctx: &egui::Context, design: &str, look: &[(String, String)]) -> Load {
    let mut s = shelf().lock().unwrap();
    s.clock += 1;
    let now = s.clock;
    if let Some((l, used)) = s.models.get_mut(design) {
        *used = now;
        return l.clone();
    }
    if design.starts_with(DRAWN) {
        return Load::Nothing;
    }
    if s.models.len() >= KEEP {
        let mut used: Vec<u64> = s.models.values().filter(|m| !matches!(m.0, Load::Building)).map(|m| m.1).collect();
        used.sort_unstable();
        if let Some(&old) = used.get(KEEP / 4) {
            s.models.retain(|_, m| m.1 > old || matches!(m.0, Load::Building));
        }
    }
    s.models.insert(design.to_string(), (Load::Building, now));
    drop(s);
    let (design, look, ctx) = (design.to_string(), look.to_vec(), ctx.clone());
    later(move || {
        let made = std::panic::catch_unwind(|| build(&design, &look)).ok().flatten();
        let load = made.map_or(Load::Nothing, |m| Load::Ready(Arc::new(m)));
        let mut s = shelf().lock().unwrap();
        let now = s.clock;
        s.models.insert(design, (load, now));
        drop(s);
        ctx.request_repaint();
    });
    Load::Building
}

/// How the name of a model starts that is not built from a design but drawn in this one.
const DRAWN: &str = "drawn:";

/// The model of a thing that these parts of the design are: what it is called here.
pub fn drawn(b: &crate::real::Build, parts: &[&'static str]) -> String {
    let key = format!("{DRAWN}{}:{}", b.revision, parts.join("+"));
    let mut s = shelf().lock().unwrap();
    s.clock += 1;
    let now = s.clock;
    if !s.models.contains_key(&key) {
        let load = of_parts(parts.iter().filter_map(|p| b.part(p))).map_or(Load::Nothing, |m| Load::Ready(Arc::new(m)));
        s.models.insert(key.clone(), (load, now));
    }
    key
}

fn of_parts<'a>(parts: impl Iterator<Item = &'a crate::real::Part>) -> Option<Model> {
    let mut m = Model { tris: vec![], mats: vec![], lo: Vec3::MAX, hi: Vec3::MIN };
    for p in parts {
        let p = p.solid();
        let (_, rough, metal) = material(p.material.as_deref().unwrap_or("steel"));
        let mut mat = |c: Color32| {
            m.mats.iter().position(|x| x.srgb == c && x.rough == rough).unwrap_or_else(|| {
                let ch = |v: u8| srgb_to_linear(v as f32 / 255.0);
                m.mats.push(Mat { srgb: c, color: vec3(ch(c.r()), ch(c.g()), ch(c.b())), rough, metal });
                m.mats.len() - 1
            })
        };
        let whole = p.color.map(&mut mat);
        let faces: Vec<usize> = p.look.iter().map(|c| mat(*c)).collect();
        for ((t, n), f) in p.tris.iter().zip(&p.normals).zip(&p.tri_face) {
            m.tris.push(Tri { p: *t, n: *n, m: faces.get(*f as usize).copied().or(whole).unwrap_or(0) });
        }
        (m.lo, m.hi) = (m.lo.min(p.lo), m.hi.max(p.hi));
    }
    (!m.tris.is_empty()).then_some(m)
}

/// What a feature is made of, by the innermost name `look` has: `body.insert` before `body`.
fn made_of<'a>(feature: &str, look: &'a [(String, String)]) -> &'a str {
    let whole = look.iter().find(|l| l.0.is_empty()).map_or("steel", |l| l.1.as_str());
    feature.rsplit('.').find_map(|n| look.iter().find(|l| l.0 == n)).map_or(whole, |l| l.1.as_str())
}

/// Colour, roughness and how much of a metal it is.
fn material(word: &str) -> (u32, f32, f32) {
    ploceus_eval::catalog::material(word).unwrap_or((0xbfc6d0, 0.32, 0.92))
}

/// A feature's colour, for the 3D view.
pub fn color_of(feature: &str, look: &[(String, String)]) -> Color32 {
    crate::theme::hex(material(made_of(feature, look)).0)
}

/// Build a design's one part, its faces coloured by what each feature is made of.
fn build(design: &str, look: &[(String, String)]) -> Option<Model> {
    let model = ploceus_eval::evaluate_in(design, None);
    if model.errors() > 0 {
        return None;
    }
    let body = model.parts.first()?.body.as_ref()?;
    let (lo, hi) = body.bounds()?;
    // Fine enough for a card, and for the 3D view at the size it has there.
    let chord_tol = ((hi - lo).length() / 1500.0).clamp(0.004, 0.05);
    let mesh = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol, max_angle: 0.2 });
    let v = |p: ploceus_geom::Vec3| vec3(p.x as f32, p.y as f32, p.z as f32);
    let pos: Vec<Vec3> = mesh.positions.iter().map(|p| v(*p)).collect();
    let mut mats: Vec<Mat> = vec![];
    let mut words: Vec<&str> = vec![];
    let of: Vec<usize> = body
        .faces
        .iter()
        .map(|f| {
            let word = made_of(&f.tag.feature, look);
            words.iter().position(|w| *w == word).unwrap_or_else(|| {
                let (hex, rough, metal) = material(word);
                let ch = |s: u32| srgb_to_linear(((hex >> s) & 255) as f32 / 255.0);
                words.push(word);
                mats.push(Mat { srgb: crate::theme::hex(hex), color: vec3(ch(16), ch(8), ch(0)), rough, metal });
                mats.len() - 1
            })
        })
        .collect();
    // Smooth normals inside a face, sharp between faces.
    let mut acc: HashMap<(u32, u32), Vec3> = HashMap::new();
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let n = (pos[t[1] as usize] - pos[t[0] as usize]).cross(pos[t[2] as usize] - pos[t[0] as usize]);
        for &i in t {
            *acc.entry((f.ix() as u32, i)).or_insert(Vec3::ZERO) += n;
        }
    }
    let tris = mesh
        .triangles
        .iter()
        .zip(&mesh.tri_face)
        .map(|(t, f)| {
            let p = t.map(|k| pos[k as usize]);
            let flat = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Z);
            Tri { p, n: t.map(|k| acc.get(&(f.ix() as u32, k)).map_or(flat, |n| n.normalize_or(flat))), m: of[f.ix()] }
        })
        .collect();
    Some(Model { tris, mats, lo: v(lo), hi: v(hi) })
}

/// The side to see it from at first: long things lie across the card, the rest are seen from
/// above and to one side.
pub fn pose(m: &Model) -> Mat3 {
    turn(m.hi - m.lo)
}

/// The same for something of size `d`, from the kernel's axes (z up) to the eye's.
pub fn side(d: Vec3) -> Mat3 {
    turn(d) * Y_UP
}

/// The kernel is z up; the camera is y up.
const Y_UP: Mat3 = Mat3::from_cols(Vec3::X, vec3(0.0, 0.0, -1.0), Vec3::Y);

fn turn(d: Vec3) -> Mat3 {
    if d.z > 1.6 * d.x.max(d.y) { euler_zxy(0.67, 0.0, 1.04) } else { Mat3::from_rotation_x(0.62) * Mat3::from_rotation_y(-0.6) }
}

/// three.js `rotation.set(x, y, z, "ZXY")`.
fn euler_zxy(x: f32, y: f32, z: f32) -> Mat3 {
    Mat3::from_rotation_z(z) * Mat3::from_rotation_x(x) * Mat3::from_rotation_y(y)
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}


// ---------------------------------------------------------------- rendering

/// three.js ACESFilmicToneMapping.
fn aces(c: Vec3, exposure: f32) -> Vec3 {
    let input = Mat3::from_cols_array(&[0.59719, 0.07600, 0.02840, 0.35458, 0.90834, 0.13383, 0.04823, 0.01566, 0.83777]);
    let output = Mat3::from_cols_array(&[1.60475, -0.10208, -0.00327, -0.53108, 1.10813, -0.07276, -0.07367, -0.00605, 1.07602]);
    let c = input * (c * exposure / 0.6);
    let fit = |v: f32| (v * (v + 0.0245786) - 0.000090537) / (v * (0.983729 * v + 0.432951) + 0.238081);
    let c = vec3(fit(c.x), fit(c.y), fit(c.z));
    (output * c).clamp(Vec3::ZERO, Vec3::ONE)
}

/// A stand-in for three's RoomEnvironment: a grey room lit by bright panels.
fn environment(d: Vec3, rough: f32) -> f32 {
    let lights = [(vec3(0.0, 1.0, 0.0), 6.0), (vec3(-0.75, 0.45, 0.5), 4.0), (vec3(0.8, 0.35, 0.45), 3.0), (vec3(0.1, 0.25, 1.0), 2.2), (vec3(0.0, 0.2, -1.0), 2.0)];
    let mut v = 0.42 + 0.38 * (d.y * 0.5 + 0.5);
    let sharp = 4.0 + (1.0 - rough) * 22.0;
    for (l, w) in lights {
        let k = d.dot(l.normalize()).max(0.0);
        v += w * k.powf(sharp) * 0.45;
    }
    v
}

fn shade(n: Vec3, m: &Mat) -> Vec3 {
    let v = Vec3::Z;
    let ndv = n.dot(v).max(0.0);
    let r = (2.0 * ndv * n - v).normalize_or(Vec3::Z);
    let light = vec3(-3.0, 5.0, 2.0).normalize();
    let ndl = n.dot(light).max(0.0);
    let spec_light = r.dot(light).max(0.0).powf(2.0 / (m.rough * m.rough * m.rough * m.rough).max(0.002) * 0.08 + 6.0);
    let env_i = 0.85;
    // Metal: the environment tinted by the base colour, with a little Fresnel lift.
    let f0 = Vec3::splat(0.04).lerp(m.color, m.metal);
    let fres = f0 + (Vec3::ONE - f0) * (1.0 - ndv).powi(5) * (1.0 - m.rough) * 0.6;
    let spec = fres * (environment(r, m.rough) * env_i + spec_light * 1.2 * 2.0);
    let diffuse = m.color * (1.0 - m.metal) * ((0.55 + 0.3 * n.y) * env_i + ndl * 1.2 * 0.6);
    diffuse + spec
}

pub fn render(size: [usize; 2], ppp: f32, model: Option<&Model>, rot: Mat3, bg: Color32) -> ColorImage {
    let [w, h] = size;
    // (Premultiplied, so a clear background leaves the part and its shadow alone.)
    let mut out = vec![bg.to_array().map(|v| v as f32 / 255.0); w * h];
    if let Some(model) = model {
        let ss = 2usize;
        let (sw, sh) = (w * ss, h * ss);
        let (col, alpha) = raster(model, rot, sw, sh);
        // Downsample, then the CSS drop-shadow(0 9px 7px #0002) under the part.
        let mut a_small = vec![0f32; w * h];
        let mut c_small = vec![Vec3::ZERO; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut ac = 0.0;
                let mut cc = Vec3::ZERO;
                for j in 0..ss {
                    for i in 0..ss {
                        let k = (y * ss + j) * sw + x * ss + i;
                        ac += alpha[k];
                        cc += col[k] * alpha[k];
                    }
                }
                a_small[y * w + x] = ac / (ss * ss) as f32;
                c_small[y * w + x] = cc / (ss * ss) as f32;
            }
        }
        let shadow = blur_shift(&a_small, w, h, (9.0 * ppp).round() as i64, 7.0 * ppp / 2.0);
        for k in 0..w * h {
            let sa = shadow[k] * (0x22 as f32 / 255.0);
            let o = &mut out[k];
            for c in &mut o[..3] {
                *c *= 1.0 - sa;
            }
            o[3] += sa * (1.0 - o[3]);
            let pa = a_small[k];
            let pc = c_small[k];
            o[0] = o[0] * (1.0 - pa) + pc.x;
            o[1] = o[1] * (1.0 - pa) + pc.y;
            o[2] = o[2] * (1.0 - pa) + pc.z;
            o[3] = o[3] * (1.0 - pa) + pa;
        }
    }
    let px: Vec<Color32> = out.iter().map(|c| Color32::from_rgba_premultiplied((c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8, (c[3] * 255.0).round() as u8)).collect();
    ColorImage::new([w, h], px)
}

/// Gaussian-ish blur (three box passes) of an alpha mask moved down by `dy`.
fn blur_shift(a: &[f32], w: usize, h: usize, dy: i64, sigma: f32) -> Vec<f32> {
    let mut m = vec![0f32; w * h];
    for y in 0..h as i64 {
        let sy = y - dy;
        if sy < 0 || sy >= h as i64 {
            continue;
        }
        m[y as usize * w..(y as usize + 1) * w].copy_from_slice(&a[sy as usize * w..(sy as usize + 1) * w]);
    }
    let r = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0).round().max(1.0) as i64;
    for _ in 0..3 {
        m = box_pass(&m, w, h, r, true);
        m = box_pass(&m, w, h, r, false);
    }
    m
}

fn box_pass(src: &[f32], w: usize, h: usize, r: i64, horiz: bool) -> Vec<f32> {
    let mut out = vec![0f32; w * h];
    let (n, lines) = if horiz { (w, h) } else { (h, w) };
    let idx = |line: usize, i: usize| if horiz { line * w + i } else { i * w + line };
    let norm = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        let mut acc = 0.0;
        for i in -r..=r {
            if i >= 0 && (i as usize) < n {
                acc += src[idx(line, i as usize)];
            }
        }
        for i in 0..n {
            out[idx(line, i)] = acc * norm;
            let add = i as i64 + r + 1;
            let sub = i as i64 - r;
            if add < n as i64 {
                acc += src[idx(line, add as usize)];
            }
            if sub >= 0 {
                acc -= src[idx(line, sub as usize)];
            }
        }
    }
    out
}

/// Z-buffered rasterisation of the model: shaded colour (tone mapped, sRGB) and coverage.
fn raster(model: &Model, rot: Mat3, w: usize, h: usize) -> (Vec<Vec3>, Vec<f32>) {
    let rot = rot * Y_UP;
    // Centre on the bounding box, scale its bounding sphere to radius 1.
    let (lo, hi) = (model.lo, model.hi);
    let centre = (lo + hi) / 2.0;
    let scale = 1.0 / ((hi - lo).length() / 2.0).max(1e-6);
    // Orthographic camera: 3.6 × 2.025 units on a 16:9 canvas, fitted inside the preview.
    let fit = (w as f32 / 640.0).min(h as f32 / 360.0);
    let unit = 640.0 * fit / 3.6;
    let (ox, oy) = (w as f32 / 2.0, h as f32 / 2.0);
    let mut depth = vec![f32::MIN; w * h];
    let mut col = vec![Vec3::ZERO; w * h];
    let mut alpha = vec![0f32; w * h];
    for tri in &model.tris {
        let p: [Vec3; 3] = tri.p.map(|q| rot * ((q - centre) * scale));
        let n: [Vec3; 3] = tri.n.map(|q| rot * q);
        let s: [Vec3; 3] = p.map(|q| vec3(ox + q.x * unit, oy - q.y * unit, q.z));
        let area = (s[1].x - s[0].x) * (s[2].y - s[0].y) - (s[2].x - s[0].x) * (s[1].y - s[0].y);
        if area.abs() < 1e-9 {
            continue;
        }
        let x0 = s.iter().map(|q| q.x).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let x1 = s.iter().map(|q| q.x).fold(f32::MIN, f32::max).ceil().min(w as f32 - 1.0);
        let y0 = s.iter().map(|q| q.y).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let y1 = s.iter().map(|q| q.y).fold(f32::MIN, f32::max).ceil().min(h as f32 - 1.0);
        if x1 < 0.0 || y1 < 0.0 {
            continue;
        }
        let mat = &model.mats[tri.m];
        for y in y0..=y1 as usize {
            for x in x0..=x1 as usize {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((s[1].x - px) * (s[2].y - py) - (s[2].x - px) * (s[1].y - py)) / area;
                let w1 = ((s[2].x - px) * (s[0].y - py) - (s[0].x - px) * (s[2].y - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 {
                    continue;
                }
                let z = w0 * s[0].z + w1 * s[1].z + w2 * s[2].z;
                let k = y * w + x;
                if z <= depth[k] {
                    continue;
                }
                depth[k] = z;
                let mut nn = (n[0] * w0 + n[1] * w1 + n[2] * w2).normalize_or(Vec3::Z);
                // DoubleSide: back faces are lit from the viewer's side.
                if nn.z < 0.0 {
                    nn = -nn;
                }
                let c = aces(shade(nn, mat), 0.85);
                col[k] = vec3(linear_to_srgb(c.x), linear_to_srgb(c.y), linear_to_srgb(c.z));
                alpha[k] = 1.0;
            }
        }
    }
    (col, alpha)
}
