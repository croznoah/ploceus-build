//! The 3D viewer: a small wgpu renderer drawing into an offscreen texture that
//! egui shows as an image. It re-renders only when the camera, size or scene
//! changes, so an idle model costs nothing. Lighting follows the old three.js
//! viewer (hemisphere 1.6, key 2.2, fill 0.7; Z up; 32° field of view).

pub mod morph;
mod nudge;
pub use nudge::{Nudge, Way, axis, round};

use std::collections::HashMap;

use egui::Color32;
use egui_wgpu::wgpu;
use glam::{Mat4, Vec3, vec3};
use wgpu::util::DeviceExt;

use crate::data::ModelKind;
use crate::models::{self, ModelPart};

const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const SLOT: u64 = 256;
const SHADOW_TAPS: usize = 16;
/// Uniform slots for per-part draws (offset, tint), after the shadow taps.
const MAX_PARTS: usize = 512;
/// Faces drawn again highlighted (a load's, what a check points at).
const MAX_HIGHLIGHTS: usize = 6;
/// Groups of faces lit together (what the parts menu shows, and what fades after it).
const MAX_GLOWS: usize = 24;
/// Parts that are seen as they were (see [`Ghost`]).
const MAX_GHOSTS: usize = 64;
/// The base slot, the shadow taps (of a thumbnail, or on a bed), the parts, the bed, the highlights, the glows and their outlines,
/// then what is bought, a slot for each part it is in, the ghosts, then the bed's lines over the parts.
const SLOTS: usize = 1 + SHADOW_TAPS + MAX_PARTS + 1 + MAX_HIGHLIGHTS + 2 * MAX_GLOWS + MAX_PARTS + MAX_GHOSTS + 1;
/// How strongly the bed's lines show over the parts, seen from below through the bed.
const BED_OVER: f32 = 0.35;
/// How far the shadow of a part goes on the bed (mm), and how dark it is.
const BED_SHADOW: (f32, f32) = (6.0, 0.6);

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    bg: [f32; 4],
    /// Per-part rotation (a quaternion xyzw; all zero draws unrotated), applied before `offset`.
    rot: [f32; 4],
    /// x: light undersides like tops, y: width px, z: height px, w: clip plane enabled
    params: [f32; 4],
    /// xy: clip-space shadow offset (px), z: alpha per tap; for a part, x: how far its lines are pulled
    /// to the eye (depth), z: how wide its edges are in a capture (px). w: how much of the tint is plain colour
    jitter: [f32; 4],
    clip: [f32; 4],
    /// Per-part translation (xyz).
    offset: [f32; 4],
    /// rgb mixed over the part's colour by `a`.
    tint: [f32; 4],
    /// x: draw reference parts opaque; y: how far faces are pushed out along their normals (mm); z, w: the part's heights.
    extra: [f32; 4],
    /// x: this part's opacity (faces), y: its edges' opacity; w: below 0 its inside is as its outside.
    fade: [f32; 4],
    /// rgb laid over the tint as far as `sweep` has come, by `a`.
    over: [f32; 4],
    /// The plane that is coming across: its normal, and where along that it is.
    sweep: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TriVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineVertex {
    pos: [f32; 3],
    color: [f32; 4],
}

const SHADER: &str = r#"
struct U {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    bg: vec4<f32>,
    rot: vec4<f32>,
    params: vec4<f32>,
    jitter: vec4<f32>,
    clip: vec4<f32>,
    offset: vec4<f32>,
    tint: vec4<f32>,
    extra: vec4<f32>,
    fade: vec4<f32>,
    over: vec4<f32>,
    sweep: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;

struct MIn { @location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) color: vec4<f32> };
struct MOut { @builtin(position) clip: vec4<f32>, @location(0) normal: vec3<f32>, @location(1) color: vec4<f32>, @location(2) world: vec3<f32>, @location(3) bary: vec3<f32> };

// Rotate by the part's quaternion (zero: unchanged).
fn qrot(v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(u.rot.xyz, v);
    return v + u.rot.w * t + cross(u.rot.xyz, t);
}

@vertex fn vs_mesh(v: MIn, @builtin(vertex_index) idx: u32) -> MOut {
    var o: MOut;
    o.bary = vec3<f32>(0.0);
    o.bary[idx % 3u] = 1.0;
    // Field buffers use the normal slot for nodal displacement in mm.
    let p = qrot(v.pos) + u.offset.xyz + v.normal * u.extra.y;
    o.clip = u.view_proj * vec4<f32>(p, 1.0);
    o.normal = qrot(v.normal);
    o.color = v.color;
    o.world = p;
    return o;
}


fn clipped(p: vec3<f32>) -> bool {
    return u.params.w > 0.5 && dot(p, u.clip.xyz) > u.clip.w;
}

@fragment fn fs_mesh(i: MOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if (clipped(i.world)) { discard; }
    // (Its edge is a pixel wide.)
    let come = dot(i.world, u.sweep.xyz);
    let ahead = max(fwidth(come), 0.000001);
    var wire = 1.0;
    if (u.fade.z > 0.0) {
        let px = i.bary / max(fwidth(i.bary), vec3<f32>(0.000001));
        wire = mix(1.0 - 0.68 * u.fade.z, 1.0, smoothstep(0.0, 1.2, min(px.x, min(px.y, px.z))));
    }
    if (u.fade.w > 0.5) {
        let n = normalize(cross(dpdx(i.world), dpdy(i.world)));
        let light = 0.72 + 0.28 * abs(dot(n, normalize(vec3<f32>(-2.0, -4.0, 6.0))));
        // Its colours come in over the plain shape's.
        let shown = clamp(u.fade.w * 2.0 - 1.0, 0.0, 1.0);
        let c = mix(vec3<f32>(0.474, 0.552, 0.672), i.color.rgb, shown);
        return vec4<f32>(c * light * mix(1.0, wire, shown), 1.0);
    }
    // (What is dragged may be off what it stood on until that is built: that is no cut.)
    let open = u.fade.w < -0.5 && u.params.w < 0.5;
    if (!front && !open) {
        // Interior exposed by a section cut shows as gray.
        return vec4<f32>(0.254, 0.266, 0.296, 1.0) * select(i.color.a, 1.0, u.extra.x > 0.5) * u.fade.x;
    }
    var n = normalize(i.normal);
    if (!front) { n = -n; }
    // Lit from below as from above, to show an underside.
    if (u.params.x > 0.5) { n.z = abs(n.z); }
    // Under what sweeps over it, where that has come.
    let swept = u.over.a * clamp((u.sweep.w - come) / ahead + 0.5, 0.0, 1.0);
    let tint = mix(u.tint, vec4<f32>(u.over.rgb, 0.95), swept);
    var base = mix(i.color.rgb, tint.rgb, tint.a);
    var alpha = i.color.a;
    if (u.extra.x > 0.5) { alpha = 1.0; }
    alpha *= u.fade.x;
    // Bright enough that an underside keeps its part's colour.
    let ground = vec3<f32>(0.76, 0.78, 0.82);
    let hemi = mix(ground, vec3<f32>(1.0), 0.5 * n.z + 0.5) * 1.6;
    let lk = normalize(vec3<f32>(1.0, -1.4, 2.0));
    let lf = normalize(vec3<f32>(-1.5, 1.0, 0.6));
    let nk = max(dot(n, lk), 0.0);
    let direct = 2.2 * nk + 0.7 * max(dot(n, lf), 0.0);
    var c = base * (hemi + vec3<f32>(direct)) / 3.14159;
    let v = normalize(u.eye.xyz - i.world);
    let h = normalize(lk + v);
    c += vec3<f32>(pow(max(dot(n, h), 0.0), 9.0) * 0.16 * nk);
    // Lit faces keep their colour in the shade.
    c = mix(c, tint.rgb, mix(u.jitter.w, 0.57, swept));
    return vec4<f32>(c * alpha * wire, alpha);
}

@fragment fn fs_flat(i: MOut) -> @location(0) vec4<f32> {
    return vec4<f32>(i.color.rgb * i.color.a, i.color.a);
}

// (Clearer from over it than along it.)
@fragment fn fs_water(i: MOut) -> @location(0) vec4<f32> {
    if (clipped(i.world)) { discard; }
    let n = normalize(cross(dpdx(i.world), dpdy(i.world)));
    let over = abs(dot(n, normalize(u.eye.xyz - i.world)));
    let c = mix(i.color.rgb * 1.35 + vec3<f32>(0.10, 0.13, 0.15), i.color.rgb, over);
    let a = mix(0.84, 0.62, over) * i.color.a;
    return vec4<f32>(c * a, a);
}

@vertex fn vs_shadow(v: MIn) -> MOut {
    var o: MOut;
    let c = u.view_proj * vec4<f32>(v.pos, 1.0);
    let px = vec2<f32>(2.0 / u.params.y, -2.0 / u.params.z);
    o.clip = vec4<f32>(c.xy + u.jitter.xy * px * c.w, c.z, c.w);
    o.normal = v.normal;
    o.color = v.color;
    o.world = v.pos;
    return o;
}

@fragment fn fs_shadow(i: MOut) -> @location(0) vec4<f32> {
    let a = u.jitter.z;
    return vec4<f32>(u.tint.rgb * a, a);
}

// A part's shadow on the bed under it: the part laid flat, moved `u.jitter.xy` mm, at a depth of its
// own behind everything, so that each of the copies darkens a place once.
@vertex fn vs_plate_shadow(v: MIn) -> MOut {
    var o: MOut;
    let p = vec3<f32>(v.pos.xy + u.jitter.xy, 0.0);
    let c = u.view_proj * vec4<f32>(p, 1.0);
    o.clip = vec4<f32>(c.xy, u.jitter.w * c.w, c.w);
    o.normal = v.normal;
    o.color = v.color;
    o.world = p;
    return o;
}

@fragment fn fs_plate_shadow(i: MOut) -> @location(0) vec4<f32> {
    if (any(abs(i.world.xy) > u.clip.xy)) { discard; }
    return vec4<f32>(0.0, 0.0, 0.0, u.jitter.z);
}

// A line as wide as `half_width` px on each side. Each corner has its own end in `pos` and
// the line's other end in the normal slot; pulled a hair towards the eye, so the half over the
// next face shows too.
const half_width: f32 = 1.1;
@vertex fn vs_outline(v: MIn, @builtin(vertex_index) idx: u32) -> LOut {
    var o: LOut;
    let p = qrot(v.pos) + u.offset.xyz;
    let a = u.view_proj * vec4<f32>(p, 1.0);
    let b = u.view_proj * vec4<f32>(qrot(v.normal) + u.offset.xyz, 1.0);
    let half = u.params.yz * 0.5;
    var d = b.xy / b.w * half - a.xy / a.w * half;
    if (length(d) < 0.0001) { d = vec2<f32>(1.0, 0.0); } else { d = normalize(d); }
    let k = idx % 6u;
    let side = select(1.0, -1.0, k == 1u || k == 5u);
    let w = half_width * u.extra.y;
    let off = (vec2<f32>(-d.y, d.x) * side - d * 0.5) * w / half;
    o.clip = vec4<f32>(a.xy + off * a.w, a.z - u.jitter.x * a.w, a.w);
    o.color = v.color;
    o.world = p;
    return o;
}

@fragment fn fs_outline(i: LOut) -> @location(0) vec4<f32> {
    if (clipped(i.world)) { discard; }
    return vec4<f32>(i.color.rgb * i.color.a, i.color.a);
}

// Where something was: its edges in dashes that go by the screen, seen through whatever is before them.
struct GOut { @builtin(position) clip: vec4<f32>, @location(0) color: vec4<f32>, @location(1) world: vec3<f32>, @location(2) @interpolate(flat) flat_way: f32 };
@vertex fn vs_ghost(v: MIn, @builtin(vertex_index) idx: u32) -> GOut {
    var o: GOut;
    let p = qrot(v.pos) + u.offset.xyz;
    let a = u.view_proj * vec4<f32>(p, 1.0);
    let b = u.view_proj * vec4<f32>(qrot(v.normal) + u.offset.xyz, 1.0);
    let half = u.params.yz * 0.5;
    var d = b.xy / b.w * half - a.xy / a.w * half;
    if (length(d) < 0.0001) { d = vec2<f32>(1.0, 0.0); } else { d = normalize(d); }
    let k = idx % 6u;
    let side = select(1.0, -1.0, k == 1u || k == 5u);
    let off = vec2<f32>(-d.y, d.x) * side * 0.65 * u.jitter.y / half;
    o.clip = vec4<f32>(a.xy + off * a.w, a.z, a.w);
    o.color = v.color;
    o.world = p;
    o.flat_way = select(0.0, 1.0, abs(d.x) >= abs(d.y));
    return o;
}

@fragment fn fs_ghost(i: GOut) -> @location(0) vec4<f32> {
    if (clipped(i.world)) { discard; }
    let at = select(i.clip.y, i.clip.x, i.flat_way > 0.5) / max(u.jitter.y, 0.01);
    if (fract(at / 7.0) > 0.6) { discard; }
    let a = i.color.a * u.fade.x;
    return vec4<f32>(i.color.rgb * a, a);
}

struct LIn { @location(0) pos: vec3<f32>, @location(1) color: vec4<f32> };
struct LOut { @builtin(position) clip: vec4<f32>, @location(0) color: vec4<f32>, @location(1) world: vec3<f32> };

// An edge as a quad `u.jitter.z` px wide, for a capture, whose pixels are finer than the screen's.
struct EIn { @location(0) a: vec3<f32>, @location(1) color: vec4<f32>, @location(2) b: vec3<f32> };
@vertex fn vs_edge(v: EIn, @builtin(vertex_index) k: u32) -> LOut {
    var o: LOut;
    var pa = qrot(v.a) + u.offset.xyz;
    var pb = qrot(v.b) + u.offset.xyz;
    var a = u.view_proj * vec4<f32>(pa, 1.0);
    var b = u.view_proj * vec4<f32>(pb, 1.0);
    // Cut at the near plane, as a line would be: behind the eye it has no direction on screen.
    if (a.z < 0.0 && b.z > 0.0) {
        let t = a.z / (a.z - b.z);
        a = mix(a, b, t);
        pa = mix(pa, pb, t);
    } else if (b.z < 0.0 && a.z > 0.0) {
        let t = b.z / (b.z - a.z);
        b = mix(b, a, t);
        pb = mix(pb, pa, t);
    }
    let half = u.params.yz * 0.5;
    var d = b.xy / b.w * half - a.xy / a.w * half;
    if (length(d) < 0.0001) { d = vec2<f32>(1.0, 0.0); } else { d = normalize(d); }
    let far = k == 2u || k == 4u || k == 5u;
    let side = select(-1.0, 1.0, k == 1u || k == 2u || k == 4u);
    let c = select(a, b, far);
    let off = vec2<f32>(-d.y, d.x) * side * 0.5 * u.jitter.z / half;
    o.clip = vec4<f32>(c.xy + off * c.w, c.z - u.jitter.x * c.w, c.w);
    o.color = v.color;
    o.world = select(pa, pb, far);
    return o;
}

@vertex fn vs_line(v: LIn) -> LOut {
    var o: LOut;
    let p = qrot(v.pos) + u.offset.xyz;
    o.clip = u.view_proj * vec4<f32>(p, 1.0);
    o.color = v.color;
    o.world = p;
    return o;
}

@fragment fn fs_line(i: LOut) -> @location(0) vec4<f32> {
    if (clipped(i.world)) { discard; }
    let a = i.color.a * u.fade.y;
    return vec4<f32>(mix(i.color.rgb, u.tint.rgb, u.jitter.w) * a, a);
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

struct BOut { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32> };

@vertex fn vs_bg(@builtin(vertex_index) i: u32) -> BOut {
    var o: BOut;
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    o.clip = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

// A solid fill in the theme's viewer colour.
@fragment fn fs_bg(i: BOut) -> @location(0) vec4<f32> {
    return vec4<f32>(to_linear(u.bg.rgb), 1.0);
}
"#;

/// sRGB Color32 → linear rgba with straight alpha.
fn lin(c: Color32, alpha: f32) -> [f32; 4] {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    [f(c.r()), f(c.g()), f(c.b()), alpha]
}

fn srgb(c: Color32) -> [f32; 4] {
    [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
}

// ---------------------------------------------------------------- camera

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    /// Past a quarter turn either way it has gone over the top or the bottom, and is upside down.
    pub pitch: f32,
    pub dist: f32,
    pub target: Vec3,
    /// Vertical field of view in degrees.
    pub fov: f32,
    /// Where the target is drawn: from the middle of the view, as shares of half its width and
    /// height (right and up). For a view with a card over one side of it.
    pub shift: glam::Vec2,
}

impl Camera {
    /// The old viewer's iso direction [1, -1, 0.8].
    pub fn iso() -> Self {
        Self { yaw: -45f32.to_radians(), pitch: (0.8f32 / 2f32.sqrt()).atan(), dist: 200.0, target: Vec3::ZERO, fov: 32.0, shift: glam::Vec2::ZERO }
    }

    pub fn dir(&self) -> Vec3 {
        vec3(self.pitch.cos() * self.yaw.cos(), self.pitch.cos() * self.yaw.sin(), self.pitch.sin())
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.dir() * self.dist
    }

    /// What is to the right in the view, and up. (Not from the world's up: that turns round at the
    /// top and the bottom.)
    pub fn right(&self) -> Vec3 {
        vec3(-self.yaw.sin(), self.yaw.cos(), 0.0)
    }

    pub fn up(&self) -> Vec3 {
        self.dir().cross(self.right())
    }

    /// Whether it is upside down.
    pub fn over(&self) -> bool {
        self.pitch.cos() < -1e-3
    }

    pub(crate) fn vfov(&self, aspect: f32) -> f32 {
        let half = (self.fov / 2.0).to_radians();
        2.0 * (half.tan() / aspect.min(1.0)).atan()
    }

    /// Frame the box so its bounding sphere fills the view with some margin.
    pub fn fit(&mut self, lo: Vec3, hi: Vec3, aspect: f32, margin: f32) {
        self.target = (lo + hi) / 2.0;
        let r = (hi - lo).length() / 2.0;
        let half = self.vfov(aspect) / 2.0;
        let half_h = (half.tan() * aspect).atan().min(half);
        self.dist = r / half_h.sin() * margin;
    }

    /// `fit` into the part `free` of a view `size` big, with the box in the middle of that part.
    pub fn fit_in(&mut self, lo: Vec3, hi: Vec3, size: egui::Vec2, free: egui::Rect, margin: f32) {
        self.target = (lo + hi) / 2.0;
        let half = (self.vfov(size.x / size.y) / 2.0).tan() * free.width().min(free.height()) / size.y;
        self.dist = (hi - lo).length() / 2.0 / half.atan().sin() * margin;
        self.shift = Self::shift_to(size, free);
    }

    /// Looking from `dir`.
    pub fn from_dir(dir: Vec3) -> Self {
        let d = dir.normalize_or(Self::iso().dir());
        Self { yaw: d.y.atan2(d.x), pitch: d.z.clamp(-1.0, 1.0).asin(), ..Self::iso() }
    }

    /// As near as these points fit the part `free` of a view `size` big, seen as it looks now, and
    /// in the middle of it.
    pub fn frame(&mut self, points: &[Vec3], size: egui::Vec2, free: egui::Rect) {
        // (A small thing by itself does not fill the view.)
        self.frame_near(points, size, free, 40.0);
    }

    /// `frame`, but no nearer than `nearest`.
    pub fn frame_near(&mut self, points: &[Vec3], size: egui::Vec2, free: egui::Rect, nearest: f32) {
        let (lo, hi) = points.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        if points.is_empty() || free.width() < 8.0 || free.height() < 8.0 {
            return;
        }
        self.fit_in(lo, hi, size, free, 1.2);
        let half = glam::vec2(free.width() / size.x, free.height() / size.y);
        for _ in 0..8 {
            let vp = self.view_proj(size.x / size.y);
            let (a, b) = points.iter().fold((glam::Vec2::MAX, glam::Vec2::MIN), |(a, b), p| {
                let n = vp.project_point3(*p).truncate();
                (a.min(n), b.max(n))
            });
            let off = (a + b) / 2.0 - self.shift;
            self.pan(-off.x * size.x / 2.0, off.y * size.y / 2.0, size);
            let k = ((b - a) / 2.0 / half).max_element();
            self.dist *= k.clamp(0.2, 5.0);
        }
        self.dist = self.dist.max(nearest);
    }

    /// The `shift` that puts the target in the middle of `free`.
    pub fn shift_to(size: egui::Vec2, free: egui::Rect) -> glam::Vec2 {
        let c = free.center().to_vec2() / size * 2.0 - egui::Vec2::splat(1.0);
        glam::vec2(c.x, -c.y)
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = look_at_rh(self.eye(), self.target, self.up());
        let near = (self.dist * 0.02).max(0.05);
        let proj = perspective_rh(self.vfov(aspect), aspect, near, self.dist * 50.0 + 2000.0);
        Mat4::from_translation(self.shift.extend(0.0)) * proj * view
    }

    /// Turn round `about`, which stays where it is in the view. There is no end to it: it goes over
    /// the top and the bottom, and on round.
    pub fn turn(&mut self, about: Vec3, yaw: f32, pitch: f32) {
        let off = self.target - about;
        let (x, y, z) = (off.dot(self.right()), off.dot(self.up()), off.dot(self.dir()));
        self.yaw += yaw;
        self.pitch = half_turn(self.pitch + pitch);
        self.target = about + self.right() * x + self.up() * y + self.dir() * z;
    }

    /// Move with a pointer drag in points, in a view `size` big.
    pub fn pan(&mut self, dx: f32, dy: f32, size: egui::Vec2) {
        let h = size.y.max(1.0);
        let per_px = 2.0 * self.dist * (self.vfov(size.x.max(1.0) / h) / 2.0).tan() / h;
        self.target += (-self.right() * dx + self.up() * dy) * per_px;
    }

    /// Nearer to `at` or further from it, which stays where it is in the view. It is never passed.
    pub fn zoom_to(&mut self, at: Vec3, factor: f32) {
        let dist = (self.dist * factor).clamp(5.0, 20000.0);
        self.target = at + (self.target - at) * (dist / self.dist);
        self.dist = dist;
    }

    /// What is under a point of a view `size` big, as deep as the target is.
    fn at_depth(&self, at: egui::Pos2, size: egui::Vec2) -> Vec3 {
        let (o, d) = self.ray(at, size);
        let n = self.dir();
        let k = (self.target - o).dot(n) / d.dot(n);
        if k.is_finite() { o + d * k } else { self.target }
    }

    /// Project a world point into a rect of `size` (points), y down.
    pub fn project(&self, p: Vec3, size: egui::Vec2) -> Option<egui::Pos2> {
        let c = self.view_proj(size.x / size.y) * p.extend(1.0);
        if c.w <= 0.0 {
            return None;
        }
        let n = c.truncate() / c.w;
        Some(egui::pos2((n.x * 0.5 + 0.5) * size.x, (0.5 - n.y * 0.5) * size.y))
    }

    /// The world-space ray through a point of a rect of `size` (points, y down).
    pub fn ray(&self, at: egui::Pos2, size: egui::Vec2) -> (Vec3, Vec3) {
        let inv = self.view_proj(size.x / size.y).inverse();
        let nx = at.x / size.x * 2.0 - 1.0;
        let ny = 1.0 - at.y / size.y * 2.0;
        let a = inv * glam::vec4(nx, ny, 0.0, 1.0);
        let b = inv * glam::vec4(nx, ny, 1.0, 1.0);
        let (a, b) = (a.truncate() / a.w, b.truncate() / b.w);
        (a, (b - a).normalize_or_zero())
    }

    /// Turn to one of the named views of the view cube (front, right, top, ...).
    pub fn face(&mut self, name: &str) {
        let (yaw, pitch) = match name {
            "front" => (-std::f32::consts::FRAC_PI_2, 0.0),
            "back" => (std::f32::consts::FRAC_PI_2, 0.0),
            "right" => (0.0, 0.0),
            "left" => (std::f32::consts::PI, 0.0),
            "top" => (-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
            "bottom" => (-std::f32::consts::FRAC_PI_2, -std::f32::consts::FRAC_PI_2),
            _ => return,
        };
        self.yaw = yaw;
        self.pitch = pitch;
    }
}

/// An angle as at most half a turn either way.
pub(crate) fn half_turn(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

/// Clip space of a `crop` of a view `size` big, from the whole view's.
fn crop_proj(crop: egui::Rect, size: egui::Vec2) -> Mat4 {
    let at = crop.center().to_vec2() / size * 2.0 - egui::Vec2::splat(1.0);
    Mat4::from_scale(vec3(size.x / crop.width(), size.y / crop.height(), 1.0)) * Mat4::from_translation(vec3(-at.x, at.y, 0.0))
}

fn look_at_rh(eye: Vec3, center: Vec3, up: Vec3) -> Mat4 {
    let f = (center - eye).normalize();
    let s = f.cross(up).normalize_or(Vec3::X);
    let u = s.cross(f);
    Mat4::from_cols(
        glam::vec4(s.x, u.x, -f.x, 0.0),
        glam::vec4(s.y, u.y, -f.y, 0.0),
        glam::vec4(s.z, u.z, -f.z, 0.0),
        glam::vec4(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

/// Right-handed perspective with a 0..1 depth range (wgpu).
fn perspective_rh(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let h = 1.0 / (fov_y / 2.0).tan();
    let w = h / aspect;
    let r = far / (near - far);
    Mat4::from_cols(
        glam::vec4(w, 0.0, 0.0, 0.0),
        glam::vec4(0.0, h, 0.0, 0.0),
        glam::vec4(0.0, 0.0, r, -1.0),
        glam::vec4(0.0, 0.0, r * near, 0.0),
    )
}

// ---------------------------------------------------------------- GPU model

struct GpuPart {
    name: &'static str,
    reference: bool,
    lo: Vec3,
    hi: Vec3,
    /// The points that can be outermost in a thumbnail (see [`outline`]).
    outline: Vec<Vec3>,
    tris: wgpu::Buffer,
    tri_n: u32,
    edges: wgpu::Buffer,
    edge_n: u32,
    /// Real parts: (B-rep face, first vertex, vertex count) in `tris`.
    faces: Vec<(u32, u32, u32)>,
}

pub struct GpuModel {
    parts: Vec<GpuPart>,
    pub lo: Vec3,
    pub hi: Vec3,
    /// Bounds of every part, references included.
    pub all_lo: Vec3,
    pub all_hi: Vec3,
}

/// The edges of a part.
const EDGE_INK: Color32 = Color32::from_rgb(0x1a, 0x14, 0x10);

/// The triangles of a part in its own colors.
fn colored(p: &ModelPart) -> Vec<TriVertex> {
    let (color, alpha) = own_color(p);
    let mut verts = tri_vertices(p, color, alpha);
    for &(f, first, n) in p.faces.iter().filter(|_| !p.look.is_empty()) {
        let c = lin(p.look[f as usize], alpha);
        verts[first as usize * 3..(first + n) as usize * 3].iter_mut().for_each(|v| v.color = c);
    }
    verts
}

fn own_color(p: &ModelPart) -> (Color32, f32) {
    match p.color {
        Some(c) => (c, if p.reference { 0.28 } else { 1.0 }),
        None if p.reference => (Color32::from_rgb(0x9a, 0xa0, 0xaa), 0.28),
        None => (crate::models::DEFAULT_COLOR, 1.0),
    }
}

fn tri_vertices(parts: &ModelPart, color: Color32, alpha: f32) -> Vec<TriVertex> {
    let mut out = vec![];
    for (m, shade) in &parts.meshes {
        let c = if *shade == 1.0 { color } else { Color32::from_rgb((color.r() as f32 * shade) as u8, (color.g() as f32 * shade) as u8, (color.b() as f32 * shade) as u8) };
        let col = lin(c, alpha);
        let smooth = m.normals.len() == m.tris.len();
        for (i, t) in m.tris.iter().enumerate() {
            let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero().to_array();
            for (k, v) in t.iter().enumerate() {
                let n = if smooth { m.normals[i][k].to_array() } else { n };
                out.push(TriVertex { pos: v.to_array(), normal: n, color: col });
            }
        }
    }
    out
}

/// A printer's bed: how thick it is, how round its corners are, and how far its shadow reaches, mm.
pub const PLATE: f32 = 4.0;
const PLATE_ROUND: f32 = 5.0;
const PLATE_SHADOW: f32 = 9.0;

/// A printer's bed `w` by `d` as it is drawn, its top at z = 0.
struct Plate {
    /// Its shadow first, then the plate with the marks at its corners.
    tris: wgpu::Buffer,
    shadow_n: u32,
    tri_n: u32,
    /// A 10 mm grid, every fifth line stronger, and its edge.
    lines: wgpu::Buffer,
    line_n: u32,
}

/// A rectangle with round corners, `out` larger all round, anticlockwise.
fn plate_outline(w: f32, d: f32, out: f32) -> Vec<glam::Vec2> {
    const N: usize = 8;
    let r = PLATE_ROUND.min(w / 2.0).min(d / 2.0);
    let (x, y) = (w / 2.0 - r, d / 2.0 - r);
    [(x, y), (-x, y), (-x, -y), (x, -y)]
        .iter()
        .enumerate()
        .flat_map(|(k, &(x, y))| (0..=N).map(move |i| glam::vec2(x, y) + glam::Vec2::from_angle((k as f32 + i as f32 / N as f32) * std::f32::consts::FRAC_PI_2) * (r + out)))
        .collect()
}

fn plate(device: &wgpu::Device, dark: bool, [w, d]: [f32; 2]) -> Plate {
    let hex = |d: u32, l: u32| crate::theme::hex(if dark { d } else { l });
    let mut tris: Vec<TriVertex> = vec![];
    let mut tri = |p: [(glam::Vec2, f32); 3], c: [[f32; 4]; 3]| {
        tris.extend(p.iter().zip(c).map(|((q, z), color)| TriVertex { pos: [q.x, q.y, *z], normal: [0.0, 0.0, 1.0], color }));
    };
    let rim = plate_outline(w, d, 0.0);
    let n = rim.len();
    // Rings round it, each fainter than the last.
    let ink = |k: f32| lin(Color32::BLACK, if dark { 0.42 } else { 0.16 } * (1.0 - k) * (1.0 - k));
    const RINGS: usize = 6;
    // (It falls a little to the front.)
    let fall = glam::vec2(0.6, -2.4);
    for r in 0..RINGS {
        let (a, b) = (r as f32 / RINGS as f32, (r + 1) as f32 / RINGS as f32);
        let (p, q) = (plate_outline(w, d, a * PLATE_SHADOW), plate_outline(w, d, b * PLATE_SHADOW));
        for i in 0..n {
            let j = (i + 1) % n;
            let at = |v: glam::Vec2| (v + fall, -PLATE);
            tri([at(p[i]), at(q[i]), at(q[j])], [ink(a), ink(b), ink(b)]);
            tri([at(p[i]), at(q[j]), at(p[j])], [ink(a), ink(b), ink(a)]);
        }
    }
    // (Under it, where the shadow has moved out from.)
    let under = plate_outline(w, d, 0.0);
    for i in 1..n - 1 {
        tri([0, i, i + 1].map(|k| (under[k] + fall, -PLATE)), [ink(0.0); 3]);
    }
    let shadow_n = tris.len() as u32;
    let mut tri = |p: [(glam::Vec2, f32); 3], c: [f32; 4]| {
        tris.extend(p.iter().map(|(q, z)| TriVertex { pos: [q.x, q.y, *z], normal: [0.0, 0.0, 1.0], color: c }));
    };
    let side = lin(hex(0x2b2a2d, 0xcfcfd3), 1.0);
    for i in 0..n {
        let j = (i + 1) % n;
        tri([(rim[i], 0.0), (rim[i], -PLATE), (rim[j], -PLATE)], side);
        tri([(rim[i], 0.0), (rim[j], -PLATE), (rim[j], 0.0)], side);
    }
    let top = lin(hex(0x3b3a3e, 0xebebee), 1.0);
    for i in 1..n - 1 {
        tri([(rim[0], 0.0), (rim[i], 0.0), (rim[i + 1], 0.0)], top);
    }
    // The marks at its corners.
    let mark = lin(hex(0xb6b5ba, 0x919197), 1.0);
    let (inset, long, wide) = (5.0, 10.0, 0.8);
    for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        let c = glam::vec2(sx * (w / 2.0 - inset), sy * (d / 2.0 - inset));
        for (a, b) in [(long, wide), (wide, long)] {
            let q = [glam::Vec2::ZERO, glam::vec2(-sx * a, 0.0), glam::vec2(-sx * a, -sy * b), glam::vec2(0.0, -sy * b)].map(|v| (c + v, 0.0));
            tri([q[0], q[1], q[2]], mark);
            tri([q[0], q[2], q[3]], mark);
        }
    }
    let mut lines = vec![];
    let mut line = |a: glam::Vec2, b: glam::Vec2, color: [f32; 4]| lines.extend([a, b].map(|q| LineVertex { pos: [q.x, q.y, 0.0], color }));
    let minor = lin(hex(0x4b4a4f, 0xdbdbdf), 1.0);
    let major = lin(hex(0x5d5c62, 0xc8c8cd), 1.0);
    for (across, along, up) in [(w, d, false), (d, w, true)] {
        let count = ((across / 2.0 - 1.0) / 10.0) as i32;
        for k in -count..=count {
            let (x, y) = (k as f32 * 10.0, along / 2.0 - 1.0);
            let q = |x: f32, y: f32| if up { glam::vec2(y, x) } else { glam::vec2(x, y) };
            line(q(x, -y), q(x, y), if k % 5 == 0 { major } else { minor });
        }
    }
    let edge = lin(hex(0x6b6a70, 0xb8b8be), 1.0);
    for i in 0..n {
        line(rim[i], rim[(i + 1) % n], edge);
    }
    Plate { shadow_n, tri_n: tris.len() as u32, tris: buffer(device, &tris), line_n: lines.len() as u32, lines: buffer(device, &lines) }
}

// ---------------------------------------------------------------- render target

pub struct Target {
    pub size: [u32; 2],
    /// Held so the texture outlives every view of it.
    _color: wgpu::Texture,
    color_view: wgpu::TextureView,
    /// The same texture as gamma-space Rgba8Unorm, for egui.
    egui_view: wgpu::TextureView,
    msaa_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    pub tex: Option<egui::TextureId>,
}

impl Target {
    /// GPU rows are padded to 256 bytes, even for an odd-width viewport.
    pub(crate) fn snapshot(&self, rs: &egui_wgpu::RenderState) -> Option<image::RgbaImage> {
        let [w, h] = self.size;
        let stride = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = rs.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport readback"),
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = rs.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            self._color.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(h) } },
            self._color.size(),
        );
        let index = rs.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        rs.device.poll(wgpu::PollType::Wait { submission_index: Some(index), timeout: Some(std::time::Duration::from_secs(2)) }).ok()?;
        rx.try_recv().ok()?.ok()?;
        let mapped = buffer.slice(..).get_mapped_range().ok()?;
        let mut out = image::RgbaImage::new(w, h);
        for (src, dst) in mapped.chunks_exact(stride as usize).zip(out.chunks_exact_mut(w as usize * 4)) {
            dst.copy_from_slice(&src[..dst.len()]);
        }
        Some(out)
    }

    fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let ext = wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 };
        let mk = |format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("viewer"),
                size: ext,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                // egui samples textures as gamma-space Rgba8Unorm.
                view_formats: if format == COLOR_FORMAT { &[wgpu::TextureFormat::Rgba8Unorm] } else { &[] },
            })
        };
        let color = mk(COLOR_FORMAT, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
        let msaa = mk(COLOR_FORMAT, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let depth = mk(DEPTH_FORMAT, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        Self {
            size,
            color_view: color.create_view(&Default::default()),
            egui_view: color.create_view(&wgpu::TextureViewDescriptor { format: Some(wgpu::TextureFormat::Rgba8Unorm), ..Default::default() }),
            _color: color,
            msaa_view: msaa.create_view(&Default::default()),
            depth_view: depth.create_view(&Default::default()),
            tex: None,
        }
    }
}

// ---------------------------------------------------------------- renderer

/// An unindexed analysis surface. Camera motion and playback reuse the same buffer.
#[derive(Clone, PartialEq, Debug)]
pub struct FieldSurface {
    vertices: wgpu::Buffer,
    count: u32,
}

impl FieldSurface {
    pub fn new(device: &wgpu::Device, nodes: impl Iterator<Item = (Vec3, Vec3, Color32)>) -> Self {
        let vertices: Vec<_> = nodes.map(|(p, d, c)| TriVertex { pos: p.to_array(), normal: d.to_array(), color: lin(c, 1.0) }).collect();
        Self { vertices: buffer(device, &vertices), count: vertices.len() as u32 }
    }
    /// The same, seen through.
    pub fn new_clear(device: &wgpu::Device, nodes: impl Iterator<Item = (Vec3, Vec3, Color32)>, k: f32) -> Self {
        let vertices: Vec<_> = nodes.map(|(p, d, c)| TriVertex { pos: p.to_array(), normal: d.to_array(), color: lin(c, k) }).collect();
        Self { vertices: buffer(device, &vertices), count: vertices.len() as u32 }
    }
}

/// Some sides of a part as they were, in dashes and faintly filled.
#[derive(Clone, PartialEq, Debug)]
pub struct Ghost {
    part: &'static str,
    fill: wgpu::Buffer,
    fill_n: u32,
    lines: wgpu::Buffer,
    line_n: u32,
}

impl Ghost {
    pub fn new(device: &wgpu::Device, p: &crate::real::Part, faces: &[u32]) -> Self {
        const INK: Color32 = Color32::from_rgb(0x4b, 0x5b, 0x78);
        let own: std::collections::HashSet<u32> = faces.iter().copied().collect();
        let (ink, clear) = (lin(INK, 0.9), lin(INK, 0.16));
        let fill: Vec<TriVertex> = p.tris.iter().zip(&p.normals).zip(&p.tri_face).filter(|(_, f)| own.contains(f)).flat_map(|((t, n), _)| [0, 1, 2].map(|i| TriVertex { pos: t[i].to_array(), normal: n[i].to_array(), color: clear })).collect();
        let on = p.edges.iter().zip(&p.edge_faces).filter(|(_, f)| f.iter().any(|f| own.contains(f)));
        let lines: Vec<TriVertex> = on.flat_map(|(e, _)| wide(e, ink)).collect();
        Self { part: p.name, fill_n: fill.len() as u32, line_n: lines.len() as u32, fill: buffer(device, &fill), lines: buffer(device, &lines) }
    }
}

/// Two triangles for a line, each corner with the other end where a normal goes.
fn wide([a, b]: &[Vec3; 2], color: [f32; 4]) -> [TriVertex; 6] {
    [(a, b), (a, b), (b, a), (a, b), (b, a), (b, a)].map(|(p, q)| TriVertex { pos: p.to_array(), normal: q.to_array(), color })
}

#[derive(Clone, PartialEq, Debug)]
pub struct RenderOpts {
    pub wire: f32,
    pub field: Option<(FieldSurface, f32)>,
    /// Water on it.
    pub water: Option<FieldSurface>,
    /// How dark the solve's mesh is drawn over it, 0..1.
    pub field_mesh: f32,
    /// How far the field's colours are in, over the plain shape: 0..1.
    pub field_in: f32,
    /// Bought parts drawn where they go: the part each is in, and moves with.
    pub bought: Vec<(&'static str, FieldSurface)>,
    /// They are there though the parts they are in are not.
    pub bought_alone: bool,
    /// Paint the viewer background colour (otherwise transparent).
    pub background: Option<Color32>,
    /// A printer's bed under it, this wide and deep (mm), its middle at the origin.
    pub plate: Option<[f32; 2]>,
    pub dark: bool,
    pub edges: bool,
    pub hidden: Vec<&'static str>,
    /// Drop shadow (thumbnails): offset y and blur in px.
    pub shadow: Option<(f32, f32)>,
    /// How dark that is, 0..1.
    pub shadow_dark: f32,
    /// Its colour (linear).
    pub shadow_ink: [f32; 3],
    /// Section plane: normal and offset (keep the side where dot(p, n) <= d).
    pub clip: Option<(Vec3, f32)>,
    /// Per-part translations (print layout, exploded view, joint poses).
    pub offsets: Vec<(&'static str, Vec3)>,
    /// Per-part rotations (joint poses), applied before the translation.
    pub rotations: Vec<(&'static str, glam::Quat)>,
    /// Per-part colour overlays: colour and amount.
    pub tints: Vec<(&'static str, Color32, f32)>,
    /// Draw reference parts solid (part previews).
    pub opaque_refs: bool,
    /// Light undersides as brightly as tops (a view from below).
    pub light_below: bool,
    /// Per-part opacity (focus dimming, layout cross-fades); 1 when absent.
    pub opacity: Vec<(&'static str, f32)>,
    /// B-rep faces of real parts drawn again in a colour: part, face, colour, amount.
    pub highlights: Vec<(&'static str, u32, Color32, f32)>,
    /// Faces of a part lit as one: part, faces, colour, amount. Seen even where the part is faint.
    pub glows: Vec<(&'static str, Vec<u32>, Color32, f32)>,
    /// A stronger colour that comes over the glows, and how much of it there is: up to a plane, by its
    /// normal and where along that it is.
    pub sweep: Option<(Color32, f32, Vec3, f32)>,
    /// The edges round faces of a real part, drawn as heavier lines: part, faces, colour, amount.
    pub outlines: Vec<(&'static str, Vec<u32>, Color32, f32)>,
    /// Pixels to a point, for the outlines' width.
    pub pixels: f32,
    /// Parts on their way from the last build to this one, drawn as far as they have come.
    pub bent: Vec<(&'static str, morph::Bent)>,
    /// What is not where it was, as it was; and how much of that there is.
    pub ghosts: (Vec<Ghost>, f32),
}

/// Where the triangles of each side of a part are, in what is drawn of it.
fn faces_in<'a>(o: &'a RenderOpts, p: &'a GpuPart) -> &'a [(u32, u32, u32)] {
    bent(o, p.name).map_or(&p.faces, |b| &b.faces)
}

fn bent<'a>(o: &'a RenderOpts, name: &str) -> Option<&'a morph::Bent> {
    o.bent.iter().find(|b| b.0 == name).map(|b| &b.1)
}

fn part_opacity(o: &RenderOpts, name: &str) -> f32 {
    o.opacity.iter().find(|(n, _)| *n == name).map(|(_, a)| a.clamp(0.0, 1.0)).unwrap_or(1.0)
}

impl Default for RenderOpts {
    fn default() -> Self {
        Self {
            background: None,
            plate: None,
            dark: false,
            edges: true,
            hidden: vec![],
            shadow: None,
            shadow_dark: 0.14,
            shadow_ink: [0.0168, 0.0137, 0.0395],
            clip: None,
            offsets: vec![],
            rotations: vec![],
            tints: vec![],
            opaque_refs: false,
            light_below: false,
            opacity: vec![],
            highlights: vec![],
            glows: vec![],
            sweep: None,
            outlines: vec![],
            pixels: 1.0,
            bent: vec![],
            ghosts: (vec![], 0.0),
            wire: 0.0,
            field_mesh: 0.0,
            field_in: 1.0,
            field: None,
            water: None,
            bought: vec![],
            bought_alone: false,
        }
    }
}

pub struct Renderer {
    /// The backdrop blur, shared with the page behind modals.
    pub blur: crate::blur::Blur,
    mesh: wgpu::RenderPipeline,
    see_through: wgpu::RenderPipeline,
    /// The same triangles again over a solid pass (highlighted faces).
    overlay: wgpu::RenderPipeline,
    flat: wgpu::RenderPipeline,
    water: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    /// The lines' buffers again, each line drawn with a width.
    wide_lines: wgpu::RenderPipeline,
    outline: wgpu::RenderPipeline,
    ghost: wgpu::RenderPipeline,
    bg: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    plate_shadow: wgpu::RenderPipeline,
    /// Printers' beds, by theme and size.
    plates: HashMap<(bool, [u32; 2]), Plate>,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    models: HashMap<(ModelKind, u32), GpuModel>,
}

impl Renderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("viewer"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("viewer"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Uniforms>() as u64),
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("viewer"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewer uniforms"),
            size: SLOT * SLOTS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewer"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &uniforms, offset: 0, size: wgpu::BufferSize::new(std::mem::size_of::<Uniforms>() as u64) }),
            }],
        });
        let tri_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<TriVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4],
        };
        let line_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<LineVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
        };
        // (Both ends of a line at once.)
        let wide_layout = wgpu::VertexBufferLayout {
            array_stride: 2 * std::mem::size_of::<LineVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: std::mem::size_of::<LineVertex>() as u64, shader_location: 2 },
            ],
        };
        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let pipe = |label: &str,
                    vs: &str,
                    fs: &str,
                    buffers: &[Option<wgpu::VertexBufferLayout>],
                    topology: wgpu::PrimitiveTopology,
                    cull: Option<wgpu::Face>,
                    depth_write: bool,
                    compare: wgpu::CompareFunction,
                    bias: wgpu::DepthBiasState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), buffers, compilation_options: Default::default() },
                primitive: wgpu::PrimitiveState { topology, cull_mode: cull, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias,
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState { format: COLOR_FORMAT, blend, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::CompareFunction as C;
        use wgpu::PrimitiveTopology as P;
        let offset = wgpu::DepthBiasState { constant: 2, slope_scale: 1.0, clamp: 0.0 };
        let none = wgpu::DepthBiasState::default();
        Self {
            blur: crate::blur::Blur::new(device),
            // Back faces stay so a section cut shows the interior in gray.
            mesh: pipe("mesh", "vs_mesh", "fs_mesh", &[Some(tri_layout.clone())], P::TriangleList, None, true, C::Less, offset),
            see_through: pipe("see-through", "vs_mesh", "fs_mesh", &[Some(tri_layout.clone())], P::TriangleList, Some(wgpu::Face::Back), false, C::Less, none),
            overlay: pipe("overlay", "vs_mesh", "fs_mesh", &[Some(tri_layout.clone())], P::TriangleList, Some(wgpu::Face::Back), false, C::LessEqual, offset),
            flat: pipe("flat", "vs_mesh", "fs_flat", &[Some(tri_layout.clone())], P::TriangleList, None, false, C::Less, none),
            water: pipe("water", "vs_mesh", "fs_water", &[Some(tri_layout.clone())], P::TriangleList, None, false, C::Less, none),
            lines: pipe("lines", "vs_line", "fs_line", &[Some(line_layout)], P::LineList, None, false, C::LessEqual, none),
            wide_lines: pipe("wide lines", "vs_edge", "fs_line", &[Some(wide_layout)], P::TriangleList, None, false, C::LessEqual, none),
            bg: pipe("bg", "vs_bg", "fs_bg", &[], P::TriangleList, None, false, C::Always, none),
            outline: pipe("outline", "vs_outline", "fs_outline", &[Some(tri_layout.clone())], P::TriangleList, None, false, C::LessEqual, none),
            ghost: pipe("ghost", "vs_ghost", "fs_ghost", &[Some(tri_layout.clone())], P::TriangleList, None, false, C::Always, none),
            plate_shadow: pipe("plate shadow", "vs_plate_shadow", "fs_plate_shadow", &[Some(tri_layout.clone())], P::TriangleList, None, true, C::Less, none),
            plates: HashMap::new(),
            shadow: pipe("shadow", "vs_shadow", "fs_shadow", &[Some(tri_layout)], P::TriangleList, Some(wgpu::Face::Back), false, C::Always, none),
            uniforms,
            bind,
            models: HashMap::new(),
        }
    }

    /// Upload (once) the model of `kind`: each part in the colour its design gives it, else
    /// `DEFAULT_COLOR`. (`theme` only keys the cache.)
    pub fn model(&mut self, device: &wgpu::Device, kind: ModelKind, theme: Color32) -> &GpuModel {
        let key = (kind, u32::from_be_bytes(theme.to_array()));
        self.models.entry(key).or_insert_with(|| {
            let parts = models::build(kind);
            let (lo, hi) = models::bounds(&parts);
            let edge_c = lin(EDGE_INK, 0.55);
            let gpu_parts: Vec<GpuPart> = parts
                .iter()
                .map(|p| {
                    let verts = colored(p);
                    let meshes: Vec<&models::Mesh> = p.meshes.iter().map(|(m, _)| m).collect();
                    let edges: Vec<LineVertex> = if p.reference {
                        vec![]
                    } else {
                        p.edges
                            .clone()
                            .unwrap_or_else(|| models::feature_edges(&meshes, 28.0))
                            .iter()
                            .flat_map(|e| [LineVertex { pos: e[0].to_array(), color: edge_c }, LineVertex { pos: e[1].to_array(), color: edge_c }])
                            .collect()
                    };
                    let (plo, phi) = models::bounds(std::slice::from_ref(p));
                    GpuPart {
                        name: p.name,
                        reference: p.reference,
                        lo: plo,
                        hi: phi,
                        outline: outline(p),
                        tri_n: verts.len() as u32,
                        tris: buffer(device, &verts),
                        edge_n: edges.len() as u32,
                        edges: buffer(device, &edges),
                        faces: p.faces.iter().map(|&(f, first, n)| (f, first * 3, n * 3)).collect(),
                    }
                })
                .collect();
            let (mut all_lo, mut all_hi) = (lo, hi);
            for p in &gpu_parts {
                let p: &GpuPart = p;
                all_lo = all_lo.min(p.lo);
                all_hi = all_hi.max(p.hi);
            }
            GpuModel { parts: gpu_parts, lo, hi, all_lo, all_hi }
        })
    }

    /// Draw `model` into `target` (resized to `size` px) and return the egui texture.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        rs: &egui_wgpu::RenderState,
        target: &mut Option<Target>,
        size: [u32; 2],
        kind: ModelKind,
        theme: Color32,
        cam: &Camera,
        o: &RenderOpts,
    ) -> egui::TextureId {
        let device = &rs.device;
        let size = [size[0].clamp(1, 8192), size[1].clamp(1, 8192)];
        if target.as_ref().is_none_or(|t| t.size != size) {
            let mut t = Target::new(device, size);
            let mut r = rs.renderer.write();
            let id = match target.as_ref().and_then(|old| old.tex) {
                Some(id) => {
                    r.update_egui_texture_from_wgpu_texture(device, &t.egui_view, wgpu::FilterMode::Linear, id);
                    id
                }
                None => r.register_native_texture(device, &t.egui_view, wgpu::FilterMode::Linear),
            };
            t.tex = Some(id);
            *target = Some(t);
        }
        let t = target.as_ref().unwrap();
        let proj = cam.view_proj(size[0] as f32 / size[1] as f32);
        self.draw(rs, t, kind, theme, proj, cam.eye(), o, None);
        t.tex.unwrap()
    }

    /// Draw `crop` (pixels) of what a view showed again, at `size`: sharp however small it is.
    /// None when it can't be: the design was rebuilt meanwhile, or the GPU did not answer.
    pub fn capture(&mut self, rs: &egui_wgpu::RenderState, scene: &Scene, crop: egui::Rect, size: [u32; 2]) -> Option<image::RgbaImage> {
        if !self.models.contains_key(&(scene.kind, u32::from_be_bytes(scene.theme.to_array()))) {
            return None;
        }
        let whole = egui::vec2(scene.size[0] as f32, scene.size[1] as f32);
        // Lines as heavy as on the screen, whatever screen the picture is seen at about the size of.
        let px = (size[0].max(size[1]) as f32 / 1024.0).max(1.0);
        let o = RenderOpts { pixels: px, ..scene.opts.clone() };
        let target = Target::new(&rs.device, size);
        let proj = crop_proj(crop, whole) * scene.cam.view_proj(whole.x / whole.y);
        self.draw(rs, &target, scene.kind, scene.theme, proj, scene.cam.eye(), &o, Some((px, whole.x / crop.width())));
        target.snapshot(rs)
    }

    /// Draw `kind` into `t`. `close`, for a capture: how wide its edges are (px), and how many times
    /// closer it is than the camera has it.
    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, rs: &egui_wgpu::RenderState, t: &Target, kind: ModelKind, theme: Color32, proj: Mat4, eye: Vec3, o: &RenderOpts, close: Option<(f32, f32)>) {
        let (edges, zoom) = (close.map(|c| c.0), close.map_or(1.0, |c| c.1));
        let device = &rs.device;
        let size = t.size;
        self.model(device, kind, theme);
        let key = (kind, u32::from_be_bytes(theme.to_array()));
        // A bed's buffers, per theme and size.
        let plate_key = o.plate.map(|p| (o.dark, p.map(f32::to_bits)));
        if let (Some(k), Some(p)) = (plate_key, o.plate) {
            self.plates.entry(k).or_insert_with(|| plate(device, o.dark, p));
        }
        let plate = plate_key.and_then(|k| self.plates.get(&k));
        let model = &self.models[&key];
        let base = Uniforms {
            view_proj: proj.to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            bg: o.background.map(srgb).unwrap_or_default(),
            rot: [0.0; 4],
            params: [if o.light_below { 1.0 } else { 0.0 }, size[0] as f32, size[1] as f32, if o.clip.is_some() { 1.0 } else { 0.0 }],
            jitter: [0.0; 4],
            clip: o.clip.map(|(n, d)| n.extend(d).to_array()).unwrap_or_default(),
            offset: [0.0; 4],
            tint: [0.0; 4],
            extra: [if o.opaque_refs { 1.0 } else { 0.0 }, 0.0, model.lo.z, model.hi.z],
            fade: [1.0, 1.0, 0.0, 0.0],
            over: [0.0; 4],
            sweep: [0.0; 4],
        };
        let mut slots = vec![0u8; (SLOT as usize) * SLOTS];
        let put = |slots: &mut Vec<u8>, i: usize, u: &Uniforms| {
            let b = bytemuck::bytes_of(u);
            slots[i * SLOT as usize..i * SLOT as usize + b.len()].copy_from_slice(b);
        };
        let mut surface = base;
        if let Some((_, scale)) = &o.field {
            surface.extra[1] = *scale;
            surface.fade[2] = o.field_mesh;
            surface.fade[3] = 0.5 + 0.5 * o.field_in.clamp(0.01, 1.0);
        }
        put(&mut slots, 0, &surface);
        if let Some((dy, blur)) = o.shadow {
            // A soft silhouette: jittered copies on a disc, together `shadow_dark` opaque.
            let a = 1.0 - (1.0 - o.shadow_dark).powf(1.0 / SHADOW_TAPS as f32);
            for i in 0..SHADOW_TAPS {
                let ang = i as f32 * 2.399963;
                let r = blur * 0.55 * ((i as f32 + 0.5) / SHADOW_TAPS as f32).sqrt();
                let mut u = base;
                u.jitter = [ang.cos() * r, dy + ang.sin() * r, a, 0.0];
                u.tint = [o.shadow_ink[0], o.shadow_ink[1], o.shadow_ink[2], 0.0];
                put(&mut slots, i + 1, &u);
            }
        }
        // One slot per part: its offset and tint.
        let part_slot = |i: usize| ((1 + SHADOW_TAPS + i.min(MAX_PARTS - 1)) as u64 * SLOT) as u32;
        for (i, gp) in model.parts.iter().enumerate().take(MAX_PARTS) {
            let mut u = base;
            if let Some((_, off)) = o.offsets.iter().find(|(n, _)| *n == gp.name) {
                u.offset = off.extend(0.0).to_array();
            }
            if let Some((_, q)) = o.rotations.iter().find(|(n, _)| *n == gp.name) {
                u.rot = q.to_array();
            }
            if let Some((_, c, a)) = o.tints.iter().find(|(n, _, _)| *n == gp.name) {
                let l = lin(*c, 1.0);
                u.tint = [l[0], l[1], l[2], *a];
            }
            u.jitter = [LINE_PULL / zoom, 0.0, edges.unwrap_or_default(), 0.0];
            let f = part_opacity(o, gp.name);
            // Edges dim a little less than faces (`setFocus`: 0.15 vs 0.12).
            u.fade = [f, if f < 1.0 { 1.0 - (1.0 - f) * (0.85 / 0.88) } else { 1.0 }, o.wire, if bent(o, gp.name).is_some_and(|b| b.open) { -1.0 } else { 0.0 }];
            put(&mut slots, 1 + SHADOW_TAPS + i, &u);
        }
        let hl_base = 1 + SHADOW_TAPS + MAX_PARTS + 1;
        // What is bought moves with the part it is in, in its own colour.
        let bought_base = hl_base + MAX_HIGHLIGHTS + 2 * MAX_GLOWS;
        let bought_slot = |i: usize| ((bought_base + i.min(MAX_PARTS - 1)) as u64 * SLOT) as u32;
        if !o.bought.is_empty() {
            for (i, _) in model.parts.iter().enumerate().take(MAX_PARTS).filter(|(_, p)| o.bought.iter().any(|b| b.0 == p.name)) {
                let mut u: Uniforms = bytemuck::pod_read_unaligned(&slots[(1 + SHADOW_TAPS + i) * SLOT as usize..][..std::mem::size_of::<Uniforms>()]);
                u.tint = [0.0; 4];
                // (Its own is not seen through.)
                u.fade[0] = 1.0;
                put(&mut slots, bought_base + i, &u);
            }
        }
        let bed_slot = ((1 + SHADOW_TAPS + MAX_PARTS) as u64 * SLOT) as u32;
        if let Some(size) = o.plate {
            let mut u = base;
            // A section cuts the parts, not the bed.
            u.params[3] = 0.0;
            let (reach, dark) = BED_SHADOW;
            let dark = if o.dark { dark } else { dark * 0.5 };
            let a = 1.0 - (1.0 - dark).powf(1.0 / SHADOW_TAPS as f32);
            for i in 0..SHADOW_TAPS {
                let to = glam::Vec2::from_angle(i as f32 * 2.399963) * reach * ((i as f32 + 0.5) / SHADOW_TAPS as f32).sqrt();
                let mut u = u;
                u.jitter = [to.x + 0.6, to.y - 1.8, a, 0.99999 - i as f32 * 2e-6];
                u.clip = [size[0] / 2.0, size[1] / 2.0, 0.0, 0.0];
                put(&mut slots, i + 1, &u);
            }
            put(&mut slots, 1 + SHADOW_TAPS + MAX_PARTS, &u);
            u.jitter = [LINE_PULL / zoom, 0.0, edges.unwrap_or(1.0), 0.0];
            u.fade[1] = BED_OVER;
            if o.dark {
                // The dark bed's own lines would be lost on a part.
                u.tint = lin(Color32::from_rgb(0xa0, 0xa0, 0xa8), 1.0);
                u.jitter[3] = 1.0;
                u.fade[1] = 0.12;
            }
            put(&mut slots, SLOTS - 1, &u);
        }
        // Highlighted faces: the part's own slot, tinted.
        let mut highlights: Vec<(usize, u32, u32, &GpuPart)> = vec![];
        for (k, (name, faces, c, amount)) in o.glows.iter().take(MAX_GLOWS).enumerate() {
            let Some((i, gp)) = model.parts.iter().enumerate().find(|(_, p)| p.name == *name) else { continue };
            if o.hidden.contains(name) {
                continue;
            }
            let mut u: Uniforms = bytemuck::pod_read_unaligned(&slots[(1 + SHADOW_TAPS + i.min(MAX_PARTS - 1)) * SLOT as usize..][..std::mem::size_of::<Uniforms>()]);
            let l = lin(*c, 1.0);
            u.tint = [l[0], l[1], l[2], *amount];
            u.jitter[3] = 0.6 * amount.min(1.0);
            // As it fades out, a faint part's feature goes with the part.
            u.fade[0] = u.fade[0].max(amount.min(1.0).sqrt());
            if let Some((c, k, n, at)) = o.sweep {
                (u.over, u.sweep) = (lin(c, k), n.extend(at).to_array());
                u.fade[0] = u.fade[0].max(k);
            }
            let slot = hl_base + MAX_HIGHLIGHTS + k;
            put(&mut slots, slot, &u);
            highlights.extend(faces_in(o, gp).iter().filter(|f| faces.contains(&f.0)).map(|&(_, first, n)| (slot, first, n, gp)));
        }
        for (k, (name, face, c, amount)) in o.highlights.iter().take(MAX_HIGHLIGHTS).enumerate() {
            let Some((i, gp)) = model.parts.iter().enumerate().find(|(_, p)| p.name == *name) else { continue };
            let Some(&(_, first, n)) = faces_in(o, gp).iter().find(|f| f.0 == *face) else { continue };
            if o.hidden.contains(name) {
                continue;
            }
            let mut u: Uniforms = bytemuck::pod_read_unaligned(&slots[(1 + SHADOW_TAPS + i.min(MAX_PARTS - 1)) * SLOT as usize..][..std::mem::size_of::<Uniforms>()]);
            let l = lin(*c, 1.0);
            u.tint = [l[0], l[1], l[2], *amount];
            put(&mut slots, hl_base + k, &u);
            highlights.push((hl_base + k, first, n, gp));
        }
        // Outlined faces: two triangles to each piece of the edges round them.
        let real = if o.outlines.is_empty() { None } else { crate::real::get(kind) };
        let mut outlines: Vec<(usize, wgpu::Buffer, u32)> = vec![];
        for (k, (name, faces, c, amount)) in o.outlines.iter().take(MAX_GLOWS).enumerate() {
            let Some((i, _)) = model.parts.iter().enumerate().find(|(_, p)| p.name == *name) else { continue };
            let Some(part) = real.as_ref().and_then(|b| b.part(name)).filter(|_| !o.hidden.contains(name)) else { continue };
            let faces: std::collections::HashSet<u32> = faces.iter().copied().collect();
            let color = lin(*c, *amount);
            let verts: Vec<TriVertex> = bent(o, name)
                .map_or(&part.edges, |b| &*b.edges)
                .iter()
                .zip(&part.edge_faces)
                .filter(|(_, f)| f.iter().any(|f| faces.contains(f)))
                .flat_map(|(e, _)| wide(e, color))
                .collect();
            if verts.is_empty() {
                continue;
            }
            let mut u: Uniforms = bytemuck::pod_read_unaligned(&slots[(1 + SHADOW_TAPS + i.min(MAX_PARTS - 1)) * SLOT as usize..][..std::mem::size_of::<Uniforms>()]);
            u.extra[1] = o.pixels;
            let slot = hl_base + MAX_HIGHLIGHTS + MAX_GLOWS + k;
            put(&mut slots, slot, &u);
            outlines.push((slot, buffer(device, &verts), verts.len() as u32));
        }
        // Where things were: by the place of the part each is of.
        let mut ghosts: Vec<(u32, &Ghost)> = vec![];
        for (k, g) in o.ghosts.0.iter().take(MAX_GHOSTS).enumerate().filter(|_| o.ghosts.1 > 0.0) {
            let Some((i, _)) = model.parts.iter().enumerate().find(|(_, p)| p.name == g.part && !o.hidden.contains(&p.name)) else { continue };
            let mut u: Uniforms = bytemuck::pod_read_unaligned(&slots[(1 + SHADOW_TAPS + i.min(MAX_PARTS - 1)) * SLOT as usize..][..std::mem::size_of::<Uniforms>()]);
            (u.tint, u.extra[0], u.jitter) = ([0.0; 4], 0.0, [0.0, o.pixels, 0.0, 0.0]);
            u.fade = [o.ghosts.1, 1.0, 0.0, 0.0];
            let slot = bought_base + MAX_PARTS + k;
            put(&mut slots, slot, &u);
            ghosts.push(((slot as u64 * SLOT) as u32, g));
        }
        rs.queue.write_buffer(&self.uniforms, 0, &slots);

        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("viewer") });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&t.color_view),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind, &[0]);
            if o.background.is_some() {
                pass.set_pipeline(&self.bg);
                pass.draw(0..3, 0..1);
            }
            let tri_n = |p: &GpuPart| bent(o, p.name).map_or(p.tri_n, |b| b.tri_n);
            let tris = |p: &GpuPart| bent(o, p.name).map_or(&p.tris, |b| &b.tris).clone();
            let shown = |p: &&GpuPart| !o.hidden.contains(&p.name);
            if o.shadow.is_some() {
                pass.set_pipeline(&self.shadow);
                for i in 0..SHADOW_TAPS {
                    pass.set_bind_group(0, &self.bind, &[((i + 1) as u64 * SLOT) as u32]);
                    for p in model.parts.iter().filter(shown).filter(|p| !p.reference) {
                        pass.set_vertex_buffer(0, tris(p).slice(..));
                        pass.draw(0..tri_n(p), 0..1);
                    }
                }
                pass.set_bind_group(0, &self.bind, &[0]);
            }
            if let Some(p) = plate {
                // (Painted over each other from the back: seen from above, its top hides the rest.)
                let above = eye.z > 0.0;
                pass.set_bind_group(0, &self.bind, &[bed_slot]);
                pass.set_pipeline(&self.flat);
                pass.set_vertex_buffer(0, p.tris.slice(..));
                pass.draw(if above { 0 } else { p.shadow_n }..p.tri_n, 0..1);
                pass.set_pipeline(if edges.is_some() { &self.wide_lines } else { &self.lines });
                pass.set_vertex_buffer(0, p.lines.slice(..));
                match edges {
                    Some(_) => pass.draw(0..6, 0..p.line_n / 2),
                    None => pass.draw(0..p.line_n, 0..1),
                }
                if above {
                    pass.set_pipeline(&self.plate_shadow);
                    for i in 0..SHADOW_TAPS {
                        pass.set_bind_group(0, &self.bind, &[((i + 1) as u64 * SLOT) as u32]);
                        for p in model.parts.iter().filter(shown).filter(|p| !p.reference) {
                            pass.set_vertex_buffer(0, tris(p).slice(..));
                            pass.draw(0..tri_n(p), 0..1);
                        }
                    }
                }
            }
            let parts: Vec<(usize, &GpuPart)> = model.parts.iter().enumerate().filter(|(_, p)| shown(p) && part_opacity(o, p.name) > 0.0).collect();
            // A part fading (`setFocus`, a layout cross-fade) stops hiding what is
            // behind it: it goes with the see-through pass.
            let solid = |p: &GpuPart| (!p.reference || o.opaque_refs) && part_opacity(o, p.name) >= 1.0;
            pass.set_pipeline(&self.mesh);
            if let Some((field, _)) = &o.field {
                pass.set_bind_group(0, &self.bind, &[0]);
                pass.set_vertex_buffer(0, field.vertices.slice(..));
                pass.draw(0..field.count, 0..1);
            }
            for (i, p) in parts.iter().filter(|(_, p)| solid(p)) {
                pass.set_bind_group(0, &self.bind, &[part_slot(*i)]);
                pass.set_vertex_buffer(0, tris(p).slice(..));
                pass.draw(0..tri_n(p), 0..1);
            }
            // Bought parts: solid, however faint the part they are in.
            pass.set_pipeline(&self.mesh);
            for (host, s) in &o.bought {
                // (A part faded out, or nearly, takes its hardware with it.)
                let Some((i, _)) = model.parts.iter().enumerate().find(|(_, p)| p.name == *host && (o.bought_alone || !o.hidden.contains(host) && part_opacity(o, &p.name) > 0.1)) else { continue };
                pass.set_bind_group(0, &self.bind, &[bought_slot(i)]);
                pass.set_vertex_buffer(0, s.vertices.slice(..));
                pass.draw(0..s.count, 0..1);
            }
            // (Those of a part that can be seen through go over it, below.)
            let light = |pass: &mut wgpu::RenderPass, over: bool| {
                pass.set_pipeline(&self.overlay);
                for (slot, first, n, p) in highlights.iter().filter(|h| solid(h.3) != over) {
                    pass.set_bind_group(0, &self.bind, &[(*slot as u64 * SLOT) as u32]);
                    pass.set_vertex_buffer(0, tris(p).slice(..));
                    pass.draw(*first..*first + *n, 0..1);
                }
            };
            light(&mut pass, false);
            if o.edges {
                pass.set_pipeline(if edges.is_some() { &self.wide_lines } else { &self.lines });
                for (i, p) in parts.iter().filter(|(_, p)| p.edge_n > 0) {
                    pass.set_bind_group(0, &self.bind, &[part_slot(*i)]);
                    pass.set_vertex_buffer(0, bent(o, p.name).map_or(&p.edges, |b| &b.lines).slice(..));
                    match edges {
                        Some(_) => pass.draw(0..6, 0..p.edge_n / 2),
                        None => pass.draw(0..p.edge_n, 0..1),
                    }
                }
            }
            if let Some(w) = &o.water {
                pass.set_pipeline(&self.water);
                pass.set_bind_group(0, &self.bind, &[0]);
                pass.set_vertex_buffer(0, w.vertices.slice(..));
                pass.draw(0..w.count, 0..1);
            }
            {
                pass.set_pipeline(&self.see_through);
                for (i, p) in parts.iter().filter(|(_, p)| !solid(p)) {
                    pass.set_bind_group(0, &self.bind, &[part_slot(*i)]);
                    pass.set_vertex_buffer(0, tris(p).slice(..));
                    pass.draw(0..tri_n(p), 0..1);
                }
            }
            light(&mut pass, true);
            // From below, the bed is in front of the parts: its lines go over them, faintly, and the
            // plate stays clear.
            if let Some(p) = plate.filter(|_| eye.z < 0.0) {
                pass.set_bind_group(0, &self.bind, &[((SLOTS - 1) as u64 * SLOT) as u32]);
                pass.set_pipeline(&self.wide_lines);
                pass.set_vertex_buffer(0, p.lines.slice(..));
                pass.draw(0..6, 0..p.line_n / 2);
            }
            for (slot, g) in &ghosts {
                pass.set_bind_group(0, &self.bind, &[*slot]);
                pass.set_pipeline(&self.see_through);
                pass.set_vertex_buffer(0, g.fill.slice(..));
                pass.draw(0..g.fill_n, 0..1);
                pass.set_pipeline(&self.ghost);
                pass.set_vertex_buffer(0, g.lines.slice(..));
                pass.draw(0..g.line_n, 0..1);
            }
            pass.set_pipeline(&self.outline);
            for (slot, buf, n) in &outlines {
                pass.set_bind_group(0, &self.bind, &[(*slot as u64 * SLOT) as u32]);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
        }
        rs.queue.submit([enc.finish()]);
    }

    /// Drop the GPU models of designs no longer shown (an old build of a file).
    pub fn forget(&mut self, kind: ModelKind) {
        self.models.retain(|k, _| k.0 != kind);
    }

    /// Bounds of every part, references included (`contentBox`).
    pub fn content_bounds(&self, kind: ModelKind, theme: Color32) -> Option<(Vec3, Vec3)> {
        self.models.get(&(kind, u32::from_be_bytes(theme.to_array()))).map(|m| (m.all_lo, m.all_hi))
    }

    /// Every part's name, whether it is a reference, and its bounds.
    pub fn parts_info(&mut self, device: &wgpu::Device, kind: ModelKind, theme: Color32) -> Vec<(&'static str, bool, Vec3, Vec3)> {
        self.model(device, kind, theme).parts.iter().map(|p| (p.name, p.reference, p.lo, p.hi)).collect()
    }
}

fn buffer<T: bytemuck::Pod>(device: &wgpu::Device, data: &[T]) -> wgpu::Buffer {
    let bytes: &[u8] = if data.is_empty() { &[0u8; 16] } else { bytemuck::cast_slice(data) };
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("viewer mesh"), contents: bytes, usage: wgpu::BufferUsages::VERTEX })
}

// ---------------------------------------------------------------- a viewport widget

/// How far lines with a width are pulled to the eye, in depth: over the face beside them, and not
/// so far that hidden ones show.
const LINE_PULL: f32 = 0.00004;

/// All that a render of a view depends on.
#[derive(Clone, PartialEq)]
pub struct Scene {
    pub cam: Camera,
    /// Pixels.
    pub size: [u32; 2],
    kind: ModelKind,
    theme: Color32,
    opts: RenderOpts,
}

impl Scene {
    /// Without what is behind it, and the triangles it is drawn in.
    pub fn bare(mut self) -> Scene {
        (self.opts.background, self.opts.wire) = (None, 0.0);
        self
    }
}

/// One on-screen 3D view: its camera, target texture and redraw bookkeeping.
pub struct View {
    pub cam: Camera,
    pub target: Option<Target>,
    pub fitted: bool,
    /// What the target shows.
    pub last: Option<Scene>,
    /// The coast after a drag: orbit and pan (pointer points) still to apply.
    /// Each 60th of a second applies `DAMPING` of it and keeps the rest.
    inertia: (egui::Vec2, egui::Vec2),
    /// The drag under way: whether it pans, and how fast it goes.
    drag: Option<(bool, Speed)>,
    /// What the view turns round, and whether it was upside down as the drag began: what is dragged
    /// goes with the pointer then too, and does not turn back half way.
    grip: (Vec3, bool),
    /// The middle of what is drawn, and how far it reaches from there.
    middle: Option<(Vec3, f32)>,
    /// What the wheel is zooming to, and when it last did.
    toward: Option<(Vec3, f64)>,
    /// Blurred copies of the last render for surfaces over it, per CSS blur px.
    blurs: Vec<(f32, Option<crate::blur::Blurred>, bool)>,
    /// Publish the blurred copies for `backdrop::paint` (off for a view that
    /// only cross-fades over another).
    pub backdrop: bool,
    /// It is being changed by hand right now: the next build will be here soon.
    pub in_hand: bool,
    /// The pointer is on a handle over it: it is not on the view, which zooms all the same.
    pub under: bool,
    /// What is dragged is this much further than it is built.
    pub nudge: Option<Nudge>,
    held: Option<(ModelKind, Vec<u32>, nudge::Held)>,
    nudged: Option<(ModelKind, Nudge, morph::Bent)>,
    /// The build that is shown, and how it comes to be from the last one.
    build: Option<(ModelKind, std::sync::Arc<crate::real::Build>)>,
    morph: Option<morph::Morph>,
    /// The picture of the last one that goes out over this one: from where it was taken, and since
    /// when it does. (Kept after that, for the next.)
    old: Option<(Target, Camera, f64)>,
}

impl Default for View {
    fn default() -> Self {
        Self { cam: Camera::iso(), target: None, fitted: false, last: None, inertia: Default::default(), drag: None, grip: Default::default(), middle: None, toward: None, blurs: vec![], backdrop: true, in_hand: false, under: false, nudge: None, held: None, nudged: None, build: None, morph: None, old: None }
    }
}

/// This frame's vertical scroll in points, straight from the wheel and trackpad
/// events (egui's `smooth_scroll_delta` spreads a wheel notch over several frames).
pub fn wheel_y(i: &egui::InputState) -> f32 {
    i.raw
        .events
        .iter()
        .map(|e| match e {
            egui::Event::MouseWheel { unit, delta, .. } => match unit {
                egui::MouseWheelUnit::Point => delta.y,
                egui::MouseWheelUnit::Line => delta.y * 40.0,
                egui::MouseWheelUnit::Page => delta.y * i.viewport_rect().height(),
            },
            _ => 0.0,
        })
        .sum()
}

/// Two or more fingers on a touch screen this frame: how far they moved
/// together (points) and how much they spread (> 1 apart, < 1 together).
pub fn two_fingers(i: &egui::InputState) -> Option<(egui::Vec2, f32)> {
    i.multi_touch().filter(|m| m.num_touches >= 2).map(|m| (m.translation_delta, m.zoom_delta))
}

/// How much a trackpad was pinched this frame (> 1 apart, < 1 together).
fn pinched(i: &egui::InputState) -> f32 {
    i.raw.events.iter().map(|e| if let egui::Event::Zoom(z) = e { *z } else { 1.0 }).product()
}

/// Whether the wheel, a pinch or a touch gesture moves the camera this frame.
pub fn gesturing(i: &egui::InputState) -> bool {
    wheel_y(i) != 0.0 || pinched(i) != 1.0 || two_fingers(i).is_some_and(|(d, z)| d != egui::Vec2::ZERO || z != 1.0)
}

/// OrbitControls `dampingFactor`: how fast the coast after a drag dies away.
const DAMPING: f32 = 0.09;
/// How far a released drag coasts, in 60ths of a second at its last speed.
const COAST: f32 = 3.0;
/// Radians a point of a drag turns the view.
const TURN: f32 = 0.008;

/// How fast a drag goes, in points per 60th of a second: over its last few frames, as one alone
/// can have none of it or twice as much.
#[derive(Clone, Copy, Default)]
struct Speed {
    v: egui::Vec2,
    moved: f64,
}

impl Speed {
    fn step(&mut self, d: egui::Vec2, dt: f32, now: f64) {
        self.v += (d / (dt * 60.0) - self.v) * (1.0 - (-dt / 0.03).exp());
        if d != egui::Vec2::ZERO {
            self.moved = now;
        }
    }

    /// What is left to coast. Nothing after holding still: no frames may have been drawn since.
    fn coast(&self, now: f64) -> egui::Vec2 {
        if now - self.moved > 0.06 { egui::Vec2::ZERO } else { self.v * COAST }
    }
}

/// The parts drawn, and where they are.
fn drawn<'a>(b: &'a crate::real::Build, o: &'a RenderOpts) -> impl Iterator<Item = (&'a crate::real::Part, glam::Quat, Vec3)> {
    b.parts.iter().filter(|p| !o.hidden.contains(&p.name) && part_opacity(o, p.name) > 0.1).map(|p| {
        let turn = o.rotations.iter().find(|x| x.0 == p.name).map_or(glam::Quat::IDENTITY, |x| x.1);
        (p, turn, o.offsets.iter().find(|x| x.0 == p.name).map_or(Vec3::ZERO, |x| x.1))
    })
}

/// The middle of the parts drawn, and how far they reach from it.
fn middle(b: &crate::real::Build, o: &RenderOpts) -> Option<(Vec3, f32)> {
    let corners = |(p, turn, off): (&crate::real::Part, glam::Quat, Vec3)| {
        let (lo, hi) = (p.lo, p.hi);
        (0..8).map(move |i| turn * vec3(if i & 1 > 0 { hi.x } else { lo.x }, if i & 2 > 0 { hi.y } else { lo.y }, if i & 4 > 0 { hi.z } else { lo.z }) + off)
    };
    let (lo, hi) = drawn(b, o).filter(|p| !p.0.reference).flat_map(corners).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
    (lo.x <= hi.x).then(|| ((lo + hi) / 2.0, (hi - lo).length() / 2.0))
}

/// Where a ray first meets a part drawn.
fn surface(b: &crate::real::Build, o: &RenderOpts, from: Vec3, d: Vec3) -> Option<Vec3> {
    let mut near = f32::MAX;
    for (p, turn, off) in drawn(b, o) {
        let back = turn.inverse();
        let (f, d) = (back * (from - off), back * d);
        let clip = o.clip.map(|(n, k)| (back * n, k - n.dot(off)));
        let (a, z) = ((p.lo - 0.01 - f) / d, (p.hi + 0.01 - f) / d);
        if a.min(z).max_element() > a.max(z).min_element().min(near) {
            continue;
        }
        near = p.tris.iter().filter_map(|t| crate::simulation::intersection(*t, f, d, clip)).fold(near, |n, h| n.min(h.0));
    }
    (near < f32::MAX).then(|| from + d * near)
}

impl View {
    /// One whose camera is set by who shows it.
    pub fn aimed(backdrop: bool) -> Self {
        Self { fitted: true, backdrop, ..Default::default() }
    }

    /// Not coasting on from a drag.
    pub fn still(&self) -> bool {
        self.inertia == Default::default()
    }

    /// A drag that turns it begins, on `at` if that is on the design. The design turns round its
    /// middle; from near, where that is out of sight or far behind, round what was taken hold of.
    fn take(&mut self, at: impl FnOnce(&Camera) -> Option<Vec3>) {
        let far = self.middle.filter(|(m, r)| self.cam.eye().distance(*m) > 2.0 * r && (*m - self.cam.eye()).dot(self.cam.dir()) < 0.0);
        self.grip = (far.map(|m| m.0).or_else(|| at(&self.cam)).unwrap_or(self.cam.target), self.cam.over());
    }

    /// A drag of the view cube begins.
    pub fn take_cube(&mut self) {
        self.stop_tween();
        self.take(|_| None);
    }

    /// Turn with a drag of `d` points, `by` radians a point.
    pub fn turn(&mut self, d: egui::Vec2, by: f32) {
        let (about, over) = self.grip;
        self.cam.turn(about, if over { d.x } else { -d.x } * by, d.y * by);
    }

    /// Zoom to what is under `at`, a point of the view. (The same all through one turn of the wheel.)
    fn zoom_at(&mut self, at: egui::Pos2, size: egui::Vec2, factor: f32, now: f64, b: Option<&crate::real::Build>, o: &RenderOpts) {
        let same = self.toward.filter(|(p, t)| now - t < 0.4 && self.cam.project(*p, size).is_some_and(|p| p.distance(at) < 1.5));
        let to = same.map(|s| s.0).unwrap_or_else(|| {
            let (from, d) = self.cam.ray(at, size);
            b.and_then(|b| surface(b, o, from, d)).unwrap_or_else(|| self.cam.at_depth(at, size))
        });
        self.toward = Some((to, now));
        self.cam.zoom_to(to, factor);
    }

    /// Render if anything changed, then paint into `rect`. Handles orbit/pan/zoom on `resp`.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        renderer: &mut Renderer,
        rs: &egui_wgpu::RenderState,
        rect: egui::Rect,
        resp: &egui::Response,
        kind: ModelKind,
        theme: Color32,
        o: RenderOpts,
    ) {
        let ppp = ui.ctx().pixels_per_point();
        let size = [(rect.width() * ppp).round() as u32, (rect.height() * ppp).round() as u32];
        renderer.model(&rs.device, kind, theme);
        if !self.fitted {
            self.cam = self.framed(renderer, kind, theme, Camera::iso().dir());
            self.fitted = true;
        }
        // A drag moves the camera with the pointer, frame by frame; letting go
        // leaves a little motion (the last moment's speed) that coasts to a stop.
        // Shift + drag pans, as in other 3D viewers.
        let shift = ui.input(|i| i.modifiers.shift);
        let (dt, now) = ui.input(|i| (i.stable_dt.clamp(1.0 / 240.0, 0.1), i.time));
        let build = crate::real::get(kind);
        let build = build.as_deref();
        self.middle = build.and_then(|b| middle(b, &o));
        let local = |p: egui::Pos2| (p - rect.min).to_pos2();
        // A touch screen: one finger orbits (it drives the pointer), two or more
        // dragged together pan, moving the model with them, and pinching zooms.
        let touch = if resp.hovered() || resp.dragged() { ui.input(two_fingers) } else { None };
        if let Some((d, z)) = touch {
            self.inertia = Default::default();
            if d != egui::Vec2::ZERO {
                self.cam.pan(d.x, d.y, rect.size());
            }
            if z != 1.0 && z.is_finite() && z > 0.0 {
                let at = ui.input(|i| i.multi_touch().map(|m| m.center_pos)).unwrap_or(rect.center());
                self.zoom_at(local(at), rect.size(), 1.0 / z, now, build, &o);
            }
        }
        let orbiting = touch.is_none() && resp.dragged_by(egui::PointerButton::Primary) && !shift;
        let panning = resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) || (shift && resp.dragged_by(egui::PointerButton::Primary));
        let panning = panning && touch.is_none();
        if orbiting || panning {
            let d = resp.drag_delta();
            self.inertia = Default::default();
            if self.drag.is_none_or(|g| g.0 != panning) {
                if orbiting {
                    let at = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
                    self.take(|cam| {
                        let (from, d) = cam.ray(local(at?), rect.size());
                        surface(build?, &o, from, d)
                    });
                }
                self.drag = Some((panning, Speed::default()));
            }
            if let Some((_, s)) = &mut self.drag {
                s.step(d, dt, now);
            }
            if orbiting {
                self.turn(d, TURN);
            } else {
                self.cam.pan(d.x, d.y, rect.size());
            }
        } else if let Some((pan, s)) = self.drag.take() {
            if touch.is_none() {
                let left = s.coast(now);
                self.inertia = if pan { (egui::Vec2::ZERO, left) } else { (left, egui::Vec2::ZERO) };
                ui.ctx().request_repaint();
            }
        } else if resp.is_pointer_button_down_on() {
            // A hand on it stops it.
            self.inertia = Default::default();
        } else if self.inertia.0 != egui::Vec2::ZERO || self.inertia.1 != egui::Vec2::ZERO {
            let keep = (1.0 - DAMPING).powf(dt * 60.0);
            let (o_now, p_now) = (self.inertia.0 * (1.0 - keep), self.inertia.1 * (1.0 - keep));
            self.turn(o_now, TURN);
            self.cam.pan(p_now.x, p_now.y, rect.size());
            self.inertia.0 *= keep;
            self.inertia.1 *= keep;
            // Stop once what is left would move the model well under a pixel.
            if self.inertia.0.length() < 0.06 && self.inertia.1.length() < 0.1 {
                self.inertia = Default::default();
            } else {
                ui.ctx().request_repaint();
            }
        }
        // Zoom follows the wheel or trackpad as it turns: the raw scroll, not egui's
        // eased copy of it (which trails the wheel over several frames).
        if let Some(at) = resp.hover_pos().or_else(|| ui.input(|i| i.pointer.hover_pos()).filter(|_| self.under)) {
            let by = ui.input(|i| (-wheel_y(i) * 0.0015).exp() / pinched(i).max(0.01));
            if by != 1.0 {
                self.zoom_at(local(at), rect.size(), by, now, build, &o);
            }
        }
        // A new build of what was shown: it goes over into it.
        let mut o = o;
        if self.build.as_ref().is_none_or(|b| b.0 != kind) {
            let next = crate::real::get(kind).map(|b| (kind, b));
            let was = std::mem::replace(&mut self.build, next);
            let on = self.morph.take();
            if let (Some((_, was)), Some((_, is))) = (&was, &self.build)
                && crate::widgets::freeze().is_none()
            {
                let takes = if self.in_hand { morph::SOON } else { morph::TAKES };
                // (What was seen there before it was built is there already.)
                let there = self.nudge.is_some() || self.nudged.is_some();
                self.morph = if there { None } else { morph::Morph::new(was, on.as_ref(), is, |n| !o.hidden.contains(&n), now, takes) };
                // (No fade while it follows the pointer: that would trail behind.)
                if self.morph.is_none() && !there && !self.in_hand && self.last.as_ref().is_some_and(|l| l.cam == self.cam && l.size == size) && let Some(t) = self.target.take() {
                    let spare = self.old.replace((t, self.cam, now));
                    self.target = spare.map(|s| s.0).filter(|t| t.size == size);
                }
            }
        }
        if self.morph.as_ref().is_some_and(|m| m.over(now)) {
            self.morph = None;
        }
        if let Some(m) = &self.morph {
            let parts = models::build(kind);
            o.bent = m.bent(&rs.device, now, |name, face| parts.iter().find(|p| p.name == name).map_or([1.0; 4], |p| {
                let (color, alpha) = own_color(p);
                lin(p.look.get(face as usize).copied().unwrap_or(color), alpha)
            }), lin(EDGE_INK, 0.55));
            ui.ctx().request_repaint();
        }
        match (self.nudge.take(), build) {
            (Some(n), Some(b)) if !n.by.none() && let Some(p) = b.part(n.part) => {
                if self.nudged.as_ref().is_none_or(|x| x.0 != kind || x.1 != n) {
                    if self.held.as_ref().is_none_or(|h| h.0 != kind || h.1 != n.faces) {
                        self.held = Some((kind, n.faces.clone(), nudge::Held::of(p, &n.faces)));
                    }
                    let whole = if p.reference { 0.28 } else { 1.0 };
                    let look = |face: u32| lin(p.look.get(face as usize).copied().or(p.color).unwrap_or(crate::models::DEFAULT_COLOR), whole);
                    let bent = self.held.as_ref().map(|h| h.2.bent(&rs.device, p, &n, look, lin(EDGE_INK, 0.55)));
                    self.nudged = bent.map(|x| (kind, n, x));
                }
                o.bent.retain(|x| x.0 != p.name);
                o.bent.extend(self.nudged.as_ref().map(|x| (p.name, x.2.clone())));
            }
            _ => (self.held, self.nudged) = (None, None),
        }
        let key = Scene { cam: self.cam, size, kind, theme, opts: o.clone() };
        let rendered = self.last.as_ref() != Some(&key) || self.target.is_none();
        let tex = if rendered {
            let id = renderer.render(rs, &mut self.target, size, kind, theme, &self.cam, &o);
            self.last = Some(key);
            id
        } else {
            self.target.as_ref().unwrap().tex.unwrap()
        };
        ui.painter().image(tex, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        if let Some((old, cam, since)) = &self.old {
            let k = 1.0 - crate::widgets::css_ease(((now - since) as f32 / morph::TAKES).min(1.0));
            if k > 0.0 && *cam == self.cam && old.size == size && let Some(tex) = old.tex {
                ui.painter().image(tex, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(k));
                ui.ctx().request_repaint();
            }
        }
        if self.backdrop {
            self.update_blurs(ui.ctx(), renderer, rs, rect, rendered);
        }
    }

    /// Keep a blurred copy of the render for each blur radius surfaces over the
    /// view asked for lately, remade only when the view re-rendered, and publish them.
    fn update_blurs(&mut self, ctx: &egui::Context, renderer: &Renderer, rs: &egui_wgpu::RenderState, rect: egui::Rect, rendered: bool) {
        let wanted = crate::backdrop::wanted(ctx);
        self.blurs.retain(|(css, _, _)| wanted.contains(css));
        if rendered {
            for b in &mut self.blurs {
                b.2 = false;
            }
        }
        for css in wanted {
            if !self.blurs.iter().any(|b| b.0 == css) {
                self.blurs.push((css, None, false));
            }
        }
        let Some(t) = &self.target else { return };
        let ppp = ctx.pixels_per_point();
        for (css, slot, fresh) in &mut self.blurs {
            if !*fresh {
                renderer.blur.run(rs, &t.egui_view, t.size, *css * ppp, slot);
                *fresh = true;
            }
        }
        let list: Vec<(f32, &crate::blur::Blurred)> = self.blurs.iter().filter_map(|(css, b, _)| b.as_ref().map(|b| (*css, b))).collect();
        crate::backdrop::publish_viewer(ctx, rect, &list);
    }

    /// `frameAll`: the camera that frames the content from `dir`.
    pub fn framed(&self, renderer: &Renderer, kind: ModelKind, theme: Color32, dir: Vec3) -> Camera {
        let mut cam = Camera::iso();
        let d = dir.normalize();
        cam.yaw = d.y.atan2(d.x);
        cam.pitch = d.z.clamp(-1.0, 1.0).asin();
        let (lo, hi) = renderer.content_bounds(kind, theme).filter(|_| kind != ModelKind::Empty).unwrap_or((Vec3::splat(-50.0), Vec3::splat(50.0)));
        cam.target = (lo + hi) / 2.0;
        let radius = ((hi - lo).length() / 2.0).max(15.0);
        cam.dist = radius / 16f32.to_radians().sin() * 1.18;
        cam
    }

    /// Stop the damped motion left by a drag (a glide or the view cube takes over).
    pub fn stop_tween(&mut self) {
        self.inertia = Default::default();
        self.toward = None;
    }
}

/// Room around a thumbnail's design for its drop shadow, in points at the size it is rendered.
/// It is outside the picture's size: whoever draws it lets it spill over ([`thumb_rect`]).
pub const THUMB_PAD: f32 = 10.0;

/// Where to draw a thumbnail of `size` so that the design itself fills `rect` as far as its shape
/// allows, touching two opposite sides and centred between the others.
pub fn thumb_rect(size: egui::Vec2, rect: egui::Rect) -> egui::Rect {
    let s = (rect.width() / size.x).min(rect.height() / size.y);
    egui::Rect::from_center_size(rect.center(), size * s).expand(THUMB_PAD * s)
}

/// The few points of a part that can be outermost, on any side, when a thumbnail's camera looks at
/// it: the furthest along each side's direction, leant by the angles perspective can see it at.
fn outline(p: &ModelPart) -> Vec<Vec3> {
    let fwd = -Camera::iso().dir();
    let right = fwd.cross(Vec3::Z).normalize();
    let up = right.cross(fwd);
    let dirs: Vec<Vec3> = [right, -right, up, -up].iter().flat_map(|&s| (0..9).map(move |i| (i as f32 * 2.5).to_radians()).map(move |a| s * a.cos() - fwd * a.sin())).collect();
    let mut best = vec![(f32::MIN, Vec3::ZERO); dirs.len()];
    for v in p.meshes.iter().flat_map(|(m, _)| m.tris.iter().flatten()) {
        for (b, d) in best.iter_mut().zip(&dirs) {
            let k = v.dot(*d);
            if k > b.0 {
                *b = (k, *v);
            }
        }
    }
    best.into_iter().filter(|b| b.0 > f32::MIN).map(|b| b.1).collect()
}

/// A thumbnail's camera and size in pixels, for a design with these outermost points: its longer
/// side is `size_pt` points, and [`THUMB_PAD`] is left around it.
fn frame_thumb(points: &[Vec3], from: Camera, size_pt: f32, ppp: f32) -> (Camera, [u32; 2]) {
    let (lo, hi) = points.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let mut cam = from;
    cam.fit(lo, hi, 1.0, 1.0);
    let ext = |cam: &Camera| {
        let vp = cam.view_proj(1.0);
        points.iter().fold((glam::Vec2::splat(f32::MAX), glam::Vec2::splat(f32::MIN)), |(a, b), p| {
            let n = vp.project_point3(*p).truncate();
            (a.min(n), b.max(n))
        })
    };
    // In a square view: centre the outline and move in until its longer side fills the picture,
    // repeating because perspective shifts it as the camera moves.
    let full = size_pt + 2.0 * THUMB_PAD;
    let centre = |cam: &mut Camera| {
        for _ in 0..3 {
            let (a, b) = ext(cam);
            let c = (a + b) / 2.0;
            cam.pan(-c.x * 500.0, c.y * 500.0, egui::Vec2::splat(1000.0));
        }
    };
    for _ in 0..6 {
        centre(&mut cam);
        let (a, b) = ext(&cam);
        cam.dist *= ((b - a).max_element() / 2.0 * full / size_pt).max(1e-3);
    }
    centre(&mut cam);
    // Then cut the shorter side down to the outline.
    let (a, b) = ext(&cam);
    let side = full * ppp;
    let px = |d: f32| ((d / 2.0 * side + 2.0 * THUMB_PAD * ppp).round() as u32).max(1);
    let size = [px(b.x - a.x), px(b.y - a.y)];
    let half = (cam.fov / 2.0).to_radians().tan();
    // (`fov` is the narrower side's: see `vfov`.)
    cam.fov = 2.0 * (half * size[0].min(size[1]) as f32 / side).atan().to_degrees();
    (cam, size)
}

impl Renderer {
    /// Render a transparent thumbnail of a design, cropped to its outline, with a soft drop shadow
    /// (CSS `drop-shadow(0 9px 7px #231f3824)` at 1x) in the [`THUMB_PAD`] around it. Its longer side
    /// is `size_pt` points. Returns its target and the design's size in points, without the pad.
    pub fn thumbnail(&mut self, rs: &egui_wgpu::RenderState, kind: ModelKind, theme: Color32, size_pt: f32, ppp: f32) -> (Target, egui::Vec2) {
        self.thumbnail_of(rs, kind, theme, size_pt, ppp, &[])
    }

    /// The same of some parts of a design, in the view of `cam`, all that they have in `points`.
    #[allow(clippy::too_many_arguments)]
    pub fn thumbnail_from(&mut self, rs: &egui_wgpu::RenderState, kind: ModelKind, theme: Color32, points: &[Vec3], cam: Camera, size_pt: f32, ppp: f32, shadow: f32, o: RenderOpts) -> (Target, egui::Vec2) {
        let (cam, [w_px, h_px]) = frame_thumb(if points.is_empty() { &[Vec3::ZERO, Vec3::ONE] } else { points }, cam, size_pt, ppp);
        let mut target = None;
        let o = RenderOpts { shadow: Some((5.4 * ppp * shadow, 7.0 * ppp * shadow)), opaque_refs: true, ..o };
        self.render(rs, &mut target, [w_px, h_px], kind, theme, &cam, &o);
        (target.unwrap(), egui::vec2(w_px as f32, h_px as f32) / ppp - egui::Vec2::splat(2.0 * THUMB_PAD))
    }

    /// A thumbnail of one part (the parts list), or of the whole design.
    pub fn thumbnail_of(&mut self, rs: &egui_wgpu::RenderState, kind: ModelKind, theme: Color32, size_pt: f32, ppp: f32, solo: &[&str]) -> (Target, egui::Vec2) {
        // (What is drawn below: the parts of `solo`, or all but the references.)
        // One of several small bodies far apart is seen from close by.
        let one = if let [n] = solo { Some(*n) } else { None };
        let near = one.and_then(|n| crate::real::closeup(&crate::real::get(kind)?.part(n)?.tris));
        let points: Vec<Vec3> = near.map(|t| t.into_iter().flatten().collect()).unwrap_or_else(|| self.model(&rs.device, kind, theme).parts.iter().filter(|p| if solo.is_empty() { !p.reference } else { solo.contains(&p.name) }).flat_map(|p| p.outline.iter().copied()).collect());
        let (cam, [w_px, h_px]) = frame_thumb(if points.is_empty() { &[Vec3::ZERO, Vec3::ONE] } else { &points }, Camera::iso(), size_pt, ppp);
        let mut target = None;
        // Reference parts (a downtube, a motor) stay out of thumbnails.
        let parts = &self.models[&(kind, u32::from_be_bytes(theme.to_array()))].parts;
        let hidden = parts.iter().filter(|p| if solo.is_empty() { p.reference } else { !solo.contains(&p.name) }).map(|p| p.name).collect();
        let o = RenderOpts {
            hidden,
            shadow: if !solo.is_empty() { Some((2.0 * ppp, 1.0 * ppp)) } else { Some((9.0 * ppp * 0.6, 7.0 * ppp)) },
            opaque_refs: !solo.is_empty(),
            ..Default::default()
        };
        self.render(rs, &mut target, [w_px, h_px], kind, theme, &cam, &o);
        (target.unwrap(), egui::vec2(w_px as f32, h_px as f32) / ppp - egui::Vec2::splat(2.0 * THUMB_PAD))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crop_is_the_same_view_closer() {
        let cam = Camera::iso();
        let size = egui::vec2(800.0, 500.0);
        let crop = egui::Rect::from_min_size(egui::pos2(300.0, 200.0), egui::vec2(120.0, 60.0));
        let p = vec3(4.0, -7.0, 3.0);
        let on_screen = cam.project(p, size).unwrap();
        let c = crop_proj(crop, size) * cam.view_proj(size.x / size.y) * p.extend(1.0);
        let n = c.truncate() / c.w;
        let at = crop.min + egui::vec2((n.x * 0.5 + 0.5) * crop.width(), (0.5 - n.y * 0.5) * crop.height());
        assert!(at.distance(on_screen) < 0.01, "{at:?} {on_screen:?}");
    }

    fn near(a: egui::Pos2, b: egui::Pos2) {
        assert!(a.distance(b) < 0.1, "{a:?} {b:?}");
    }

    #[test]
    fn the_view_turns_over_the_top_and_the_bottom_and_on_round() {
        for way in [1.0, -1.0] {
            let mut cam = Camera::iso();
            let start = cam;
            let mut over = 0;
            for _ in 0..360 {
                let (right, up) = (cam.right(), cam.up());
                cam.turn(Vec3::ZERO, 0.0, way * 1f32.to_radians());
                // (Nothing jumps as it goes over.)
                assert!(right.distance(cam.right()) < 0.02 && up.distance(cam.up()) < 0.02, "at {}", cam.pitch.to_degrees());
                assert!(cam.view_proj(1.5).is_finite());
                over += cam.over() as u32;
            }
            assert!((175..185).contains(&over), "{over}");
            assert!((cam.pitch - start.pitch).abs() < 1e-3 && cam.target.length() < 1e-2);
        }
        // Straight down is straight down.
        let mut top = Camera::iso();
        top.face("top");
        assert!(top.dir().distance(Vec3::Z) < 1e-5 && top.up().distance(Vec3::Y) < 1e-5 && !top.over());
    }

    #[test]
    fn what_is_dragged_goes_with_the_pointer_upside_down_too() {
        let size = egui::vec2(800.0, 500.0);
        for pitch in [0.5f32, 2.6, -0.5, -2.6] {
            let mut v = View { cam: Camera { pitch, ..Camera::iso() }, ..Default::default() };
            let front = v.cam.dir() * 20.0;
            let was = v.cam.project(front, size).unwrap();
            v.take(|_| None);
            v.turn(egui::vec2(10.0, 0.0), TURN);
            assert!(v.cam.project(front, size).unwrap().x > was.x + 1.0, "to the side at {pitch}");
            let was = v.cam.project(front, size).unwrap();
            v.turn(egui::vec2(0.0, 10.0), TURN);
            assert!(v.cam.project(front, size).unwrap().y > was.y + 1.0, "down at {pitch}");
        }
    }

    #[test]
    fn it_turns_round_and_zooms_to_what_stays_where_it_is() {
        let size = egui::vec2(500.0, 800.0);
        let cam = Camera { shift: glam::vec2(0.2, -0.1), ..Camera::iso() };
        let p = vec3(14.0, -9.0, 6.0);
        let at = cam.project(p, size).unwrap();
        let mut c = cam;
        c.turn(p, 1.1, 2.0);
        near(c.project(p, size).unwrap(), at);
        let mut c = cam;
        for _ in 0..200 {
            c.zoom_to(p, 0.9);
            near(c.project(p, size).unwrap(), at);
            assert!((c.eye() - p).dot(c.dir()) > 0.0, "it went through it");
        }
        // Over nothing, what is under the pointer stays there as well; and a pan goes with it.
        let mut c = cam;
        let q = c.at_depth(egui::pos2(60.0, 700.0), size);
        c.zoom_to(q, 0.5);
        near(c.project(q, size).unwrap(), egui::pos2(60.0, 700.0));
        let mut c = cam;
        let was = c.project(c.target, size).unwrap();
        let t = c.target;
        c.pan(30.0, -20.0, size);
        near(c.project(t, size).unwrap(), was + egui::vec2(30.0, -20.0));
    }

    #[test]
    fn the_design_turns_round_its_middle_and_from_near_round_what_is_held() {
        let (mid, held) = (vec3(5.0, 0.0, 0.0), vec3(5.0, -9.0, 2.0));
        let mut v = View { middle: Some((mid, 20.0)), ..Default::default() };
        v.take(|_| Some(held));
        assert_eq!(v.grip.0, mid);
        v.cam.dist = 25.0;
        v.take(|_| Some(held));
        assert_eq!(v.grip.0, held);
        v.take(|_| None);
        assert_eq!(v.grip.0, v.cam.target);
    }

    #[test]
    fn a_drag_coasts_unless_it_was_held_still() {
        let mut s = Speed::default();
        for i in 0..20 {
            // (Every other frame has all of the movement.)
            s.step(egui::vec2(if i % 2 == 0 { 8.0 } else { 0.0 }, 0.0), 1.0 / 120.0, i as f64 / 120.0);
        }
        let left = s.coast(20.0 / 120.0).x;
        assert!((8.0 * COAST * 0.7..8.0 * COAST * 1.3).contains(&left), "{left}");
        assert_eq!(s.coast(1.0), egui::Vec2::ZERO);
    }

    /// Tall, flat, wide and round designs all touch the picture's sides, less the shadow's room.
    #[test]
    fn thumbnails_fit_the_outline() {
        let boxed = |x: f32, y: f32, z: f32| (0..8).map(|i| vec3(if i & 1 == 0 { 0.0 } else { x }, if i & 2 == 0 { 0.0 } else { y }, if i & 4 == 0 { 0.0 } else { z })).collect::<Vec<_>>();
        for (points, tall) in [(boxed(6.0, 6.0, 120.0), true), (boxed(200.0, 200.0, 2.0), false), (boxed(300.0, 5.0, 5.0), false), (boxed(20.0, 20.0, 20.0), true)] {
            let (cam, [w, h]) = frame_thumb(&points, Camera::iso(), 64.0, 2.0);
            assert_eq!(w.max(h), 168, "the longer side: 64 pt and the pad at 2x");
            assert_eq!(h >= w, tall, "{w}x{h}");
            let vp = cam.view_proj(w as f32 / h as f32);
            let at: Vec<glam::Vec2> = points.iter().map(|p| (vp.project_point3(*p).truncate() * 0.5 + 0.5) * glam::vec2(w as f32, h as f32)).collect();
            let (lo, hi) = at.iter().fold((at[0], at[0]), |(a, b), p| (a.min(*p), b.max(*p)));
            for (gap, side) in [(lo.x, "left"), (lo.y, "bottom"), (w as f32 - hi.x, "right"), (h as f32 - hi.y, "top")] {
                assert!((gap - 20.0).abs() < 0.8, "{side} of {w}x{h}: {gap} px");
            }
        }
    }
}
