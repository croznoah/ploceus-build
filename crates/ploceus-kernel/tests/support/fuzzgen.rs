//! Shared random-case generators for the kernel fuzz tests and the nightly fuzz runner
//! (`cargo run --release -p ploceus-kernel --example fuzz_nightly`).
//!
//! Every case is made from (family, seed, index) alone, so a failure found by any run is
//! reproduced by those three numbers and kept as a regression test in
//! `tests/fuzz_regressions.rs`.
//!
//! A case is a pair of bodies. Checking it runs union, intersect and subtract, each recorded
//! on its own (`check_ops`): each result must be a valid closed solid whose mesh is watertight
//! and agrees with its exact volume, and the volumes of the operations that succeeded must
//! obey vol(A ∪ B) + vol(A ∩ B) = vol(A) + vol(B), vol(A − B) = vol(A) − vol(A ∩ B) and
//! vol(A ∪ B) = vol(A − B) + vol(B). Families with an analytic twin (`Splines`) also compare
//! with it. In a random run a refusal in plain words is counted, never a failure; an invalid
//! body, a kernel bug message, a panic or a hang is a failure. A recorded case must come to
//! the one of four outcomes it is recorded as (`Expect`).

#![allow(dead_code)]

use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

pub struct Rng(pub u64);

impl Rng {
    /// The generator for one case: independent of every other case.
    pub fn for_case(family: Family, seed: u64, index: u64) -> Rng {
        let mut z = seed ^ (family as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ index.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        // splitmix64 finaliser, then never zero (xorshift).
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        Rng(z | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    pub fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[(self.next() % xs.len() as u64) as usize]
    }
    pub fn coin(&mut self) -> bool {
        self.next() & 1 == 1
    }
    /// Uniform in [lo, hi).
    pub fn real(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Prismatic shapes on a coarse grid (coplanar faces, coaxial cylinders, touching
    /// boundaries).
    Pairs = 1,
    /// Tori and balls, some tilted, against each other and the grid shapes.
    Round = 2,
    /// Ruled lofts against the grid shapes.
    Loft = 3,
    /// Near-coincident and tangent geometry: faces 1e-5 to 1e-2 mm apart, tangent
    /// cylinders and balls, grazing cuts.
    Near = 4,
    /// Spline surfaces against spline surfaces: both operands in exact NURBS form, compared
    /// with the analytic result, and smooth-outline extrusions against each other.
    Splines = 5,
    /// Lofts against lofts: ruled and smooth, on and off the grid.
    LoftLoft = 6,
}

impl Family {
    pub const ALL: [Family; 6] = [Family::Pairs, Family::Round, Family::Loft, Family::Near, Family::Splines, Family::LoftLoft];
    pub fn name(self) -> &'static str {
        match self {
            Family::Pairs => "pairs",
            Family::Round => "round",
            Family::Loft => "loft",
            Family::Near => "near",
            Family::Splines => "splines",
            Family::LoftLoft => "loftloft",
        }
    }
    pub fn parse(s: &str) -> Option<Family> {
        Family::ALL.into_iter().find(|f| f.name() == s)
    }
}

// ---------------------------------------------------------------------------------------
// Shapes

#[derive(Debug, Clone, Copy)]
pub enum Shape {
    Block { at: Vec3, w: f64, d: f64, h: f64 },
    Cyl { at: Vec3, r: f64, h: f64 },
    Rounded { at: Vec3, w: f64, d: f64, h: f64, r: f64 },
    Slot { at: Vec3, l: f64, w: f64, h: f64 },
    /// A cylinder lying along x or y, its axis at `at`, centred on it.
    Lying { at: Vec3, r: f64, l: f64, along_y: bool },
    /// A ball centred at `at`.
    Ball { at: Vec3, r: f64 },
    /// A torus about `tilt` through `at`.
    Torus { at: Vec3, major: f64, minor: f64, tilt: Vec3 },
    /// A ruled (or, with three outlines, smooth) loft standing at `at`.
    Loft { at: Vec3, h: f64, outlines: [(u8, f64, f64); 3], n: usize, smooth: bool },
    /// An extrusion of a closed smooth outline (spline sides) through `pts`, scaled by `s`.
    Blob { at: Vec3, s: f64, h: f64, k: u8 },
}

impl Shape {
    pub fn grid(g: &mut Rng) -> Shape {
        let at = v3(g.int(-4, 4) as f64 * 2.5, g.int(-4, 4) as f64 * 2.5, g.int(-2, 2) as f64 * 2.5);
        let h = g.int(1, 4) as f64 * 5.0;
        match g.int(0, 4) {
            0 => Shape::Block { at, w: g.int(1, 6) as f64 * 5.0, d: g.int(1, 6) as f64 * 5.0, h },
            1 => Shape::Cyl { at, r: g.pick(&[2.5, 5.0, 7.5, 10.0]), h },
            2 => Shape::Rounded { at, w: g.int(2, 6) as f64 * 5.0, d: g.int(2, 6) as f64 * 5.0, h, r: g.pick(&[2.5, 5.0]) },
            3 => Shape::Slot { at, l: g.int(3, 6) as f64 * 5.0, w: g.pick(&[5.0, 10.0]), h },
            _ => Shape::Lying { at: at + v3(0.0, 0.0, 5.0), r: g.pick(&[1.5, 2.5, 4.0, 5.0, 7.5]), l: g.int(2, 6) as f64 * 5.0, along_y: g.coin() },
        }
    }

    pub fn round(g: &mut Rng) -> Shape {
        let at = v3(g.int(-4, 4) as f64 * 2.0 + 0.3, g.int(-4, 4) as f64 * 2.0 - 0.2, g.int(-2, 2) as f64 * 2.0 + 0.1);
        if g.int(0, 2) == 0 {
            Shape::Ball { at, r: g.pick(&[3.0, 4.5, 6.0, 8.0]) }
        } else {
            let tilt = if g.coin() { Vec3::Z } else { v3(g.int(-3, 3) as f64 * 0.15, g.int(-3, 3) as f64 * 0.15, 1.0).normalized() };
            Shape::Torus { at, major: g.pick(&[6.0, 8.0, 10.0]), minor: g.pick(&[1.5, 2.0, 3.0]), tilt }
        }
    }

    /// A loft; `off_grid` moves it off the 2.5 mm grid and allows smooth three-outline lofts.
    pub fn loft(g: &mut Rng, off_grid: bool) -> Shape {
        let jitter = |g: &mut Rng| if off_grid { g.real(-1.3, 1.3) } else { 0.0 };
        let at = v3(g.int(-4, 4) as f64 * 2.5 + jitter(g), g.int(-4, 4) as f64 * 2.5 + jitter(g), g.int(-1, 4) as f64 * 5.0 + jitter(g));
        let outline = |g: &mut Rng| (g.int(0, 2) as u8, g.int(1, 6) as f64 * 5.0, g.int(1, 6) as f64 * 5.0);
        let outlines = [outline(g), outline(g), outline(g)];
        let n = if off_grid && g.coin() { 3 } else { 2 };
        Shape::Loft { at, h: g.int(1, 3) as f64 * 5.0, outlines, n, smooth: n == 3 && g.coin() }
    }

    pub fn blob(g: &mut Rng) -> Shape {
        let at = v3(g.real(-6.0, 6.0), g.real(-6.0, 6.0), g.real(-4.0, 4.0));
        Shape::Blob { at, s: g.real(0.6, 1.6), h: g.int(1, 4) as f64 * 4.0 + g.real(0.0, 1.0), k: g.int(0, 2) as u8 }
    }

    /// The shape with every length (and its place) scaled by `k` about the origin; None where
    /// the shape has a fixed size in it (a loft's rounded outline has a 2.5 mm corner).
    pub fn scaled(&self, k: f64) -> Option<Shape> {
        Some(match *self {
            Shape::Block { at, w, d, h } => Shape::Block { at: at * k, w: w * k, d: d * k, h: h * k },
            Shape::Cyl { at, r, h } => Shape::Cyl { at: at * k, r: r * k, h: h * k },
            Shape::Rounded { at, w, d, h, r } => Shape::Rounded { at: at * k, w: w * k, d: d * k, h: h * k, r: r * k },
            Shape::Slot { at, l, w, h } => Shape::Slot { at: at * k, l: l * k, w: w * k, h: h * k },
            Shape::Lying { at, r, l, along_y } => Shape::Lying { at: at * k, r: r * k, l: l * k, along_y },
            Shape::Ball { at, r } => Shape::Ball { at: at * k, r: r * k },
            Shape::Torus { at, major, minor, tilt } => Shape::Torus { at: at * k, major: major * k, minor: minor * k, tilt },
            Shape::Loft { outlines, .. } if outlines.iter().any(|o| o.0 == 1) => return None,
            Shape::Loft { at, h, outlines, n, smooth } => Shape::Loft { at: at * k, h: h * k, outlines: outlines.map(|(o, w, d)| (o, w * k, d * k)), n, smooth },
            Shape::Blob { at, s, h, k: kind } => Shape::Blob { at: at * k, s: s * k, h: h * k, k: kind },
        })
    }

    pub fn body(&self, name: &str) -> Option<Body> {
        let n = ExtrudeNames::new(name);
        let (at, prof, h) = match *self {
            Shape::Block { at, w, d, h } => (at, Profile::rect(w, d), h),
            Shape::Cyl { at, r, h } => (at, Profile::circle(r, "side"), h),
            Shape::Rounded { at, w, d, h, r } => (at, Profile::rounded_rect(w, d, r), h),
            Shape::Slot { at, l, w, h } => (at, Profile::slot(l, w), h),
            Shape::Lying { at, r, l, along_y } => {
                let axis = if along_y { Vec3::Y } else { Vec3::X };
                return extrude(&Frame::from_normal(at - axis * (l / 2.0), axis), &Profile::circle(r, "side"), l, &n).ok();
            }
            Shape::Ball { at, r } => {
                let segs = vec![
                    Seg::Arc { c: v2(0.0, 0.0), r, a0: -FRAC_PI_2, sweep: PI, role: "ball".into() },
                    Seg::Line { a: v2(0.0, r), b: v2(0.0, -r), role: "axis".into() },
                ];
                return revolve(&Frame::WORLD.offset(at), &Profile { outer: ProfileLoop { segs }, holes: vec![] }, TAU, &RevolveNames::new(name)).ok();
            }
            Shape::Torus { at, major, minor, tilt } => {
                let hint = if tilt.x.abs() > 0.9 { Vec3::Y } else { Vec3::X };
                let p = Profile { outer: circle_loop(v2(major, 0.0), minor, "tube"), holes: vec![] };
                return revolve(&Frame::new(at, tilt, hint), &p, TAU, &RevolveNames::new(name)).ok();
            }
            Shape::Loft { at, h, outlines, n, smooth } => {
                let prof = |(k, w, d): (u8, f64, f64)| match k {
                    0 => Profile::rect(w, d),
                    1 if w.min(d) > 5.0 => Profile::rounded_rect(w, d, 2.5),
                    1 => Profile::rect(w, d),
                    _ => Profile::circle(w / 2.0, "side"),
                };
                let sections: Vec<(Profile, Frame)> = (0..n).map(|k| (prof(outlines[k]), Frame::WORLD.offset(at + v3(0.0, 0.0, h * k as f64 / (n - 1) as f64)))).collect();
                return loft(&sections, smooth, &SweepNames::new(name)).ok();
            }
            Shape::Blob { at, s, h, k } => {
                let pts: &[(f64, f64)] = match k {
                    0 => &[(-8.0, -5.0), (0.0, -7.0), (8.0, -4.0), (9.0, 3.0), (1.0, 6.0), (-7.0, 4.0)],
                    1 => &[(-6.0, -6.0), (6.0, -5.0), (7.0, 6.0), (-5.0, 7.0)],
                    _ => &[(-9.0, 0.0), (-3.0, -4.0), (4.0, -3.0), (9.0, 1.0), (3.0, 5.0), (-4.0, 4.0)],
                };
                let pts: Vec<(ploceus_geom::Vec2, f64, bool)> = pts.iter().map(|&(x, y)| (v2(x * s, y * s), 0.0, true)).collect();
                (at, polygon_smooth(&pts).ok()?, h)
            }
        };
        extrude(&Frame::WORLD.offset(at), &prof, h, &n).ok()
    }
}

// ---------------------------------------------------------------------------------------
// Cases

pub struct Case {
    pub family: Family,
    pub seed: u64,
    pub index: u64,
    pub a: Body,
    pub b: Body,
    /// The analytic twins of `a` and `b`, when they are in spline form.
    pub twin: Option<(Body, Body)>,
    pub what: String,
}

/// Gaps and overlaps for near-coincident faces (mm): from the linear tolerance up.
pub const NEAR_GAPS: [f64; 14] = [1e-6, -1e-6, 3e-6, -3e-6, 1e-5, -1e-5, 3e-5, -3e-5, 1e-4, -1e-4, 1e-3, -1e-3, 1e-2, -1e-2];

fn near_shapes(g: &mut Rng) -> (Shape, Shape, String) {
    let d = g.pick(&NEAR_GAPS);
    let at = v3(g.int(-2, 2) as f64 * 2.5, g.int(-2, 2) as f64 * 2.5, 0.0);
    let block = Shape::Block { at, w: 20.0, d: 15.0, h: 10.0 };
    let kind = g.int(0, 8);
    let (sa, sb, how) = match kind {
        // A block whose top, side or end is `d` off the block's.
        0 => {
            let (w, dd, h) = (g.int(1, 4) as f64 * 5.0, g.int(1, 4) as f64 * 5.0, g.int(1, 3) as f64 * 5.0);
            let off = v3(g.int(-2, 2) as f64 * 2.5, g.int(-2, 2) as f64 * 2.5, 0.0);
            let b = match g.int(0, 2) {
                // Sitting on the top, `d` above it (d < 0: sunk into it).
                0 => Shape::Block { at: at + off + v3(0.0, 0.0, 10.0 + d), w, d: dd, h },
                // Standing beside the +x side.
                1 => Shape::Block { at: v3(at.x + 10.0 + w / 2.0 + d, at.y + off.y, g.int(-1, 1) as f64 * 2.5), w, d: dd, h },
                // Inside, its top `d` below or above the top (a near-flush pocket or boss).
                _ => Shape::Block { at: at + off * 0.5 + v3(0.0, 0.0, 10.0 - h + d), w: w.min(15.0), d: dd.min(10.0), h },
            };
            (block, b, "block faces")
        }
        // Parallel upright cylinders, `d` off tangent outside or inside.
        1 => {
            let (r1, r2) = (g.pick(&[3.0, 5.0, 7.5]), g.pick(&[2.0, 2.5, 4.0, 5.0]));
            let inside = g.coin() && r2 < r1;
            let dist = if inside { r1 - r2 + d } else { r1 + r2 + d };
            let ang = g.pick(&[0.0, FRAC_PI_2, 0.7, 2.1]);
            let c1 = Shape::Cyl { at, r: r1, h: 10.0 };
            let c2 = Shape::Cyl { at: at + v3(dist * ang.cos(), dist * ang.sin(), g.int(-1, 1) as f64 * 2.5), r: r2, h: 10.0 };
            (c1, c2, if inside { "cylinders inside tangent" } else { "cylinders tangent" })
        }
        // A ball resting on the top, `d` above it.
        2 => {
            let r = g.pick(&[2.5, 4.0, 6.0]);
            let p = v3(g.real(-6.0, 6.0), g.real(-4.0, 4.0), 10.0 + r + d);
            (block, Shape::Ball { at: at + p, r }, "ball on face")
        }
        // Balls `d` off touching.
        3 => {
            let (r1, r2) = (g.pick(&[3.0, 5.0, 6.5]), g.pick(&[2.0, 3.0, 5.0]));
            let dir = v3(g.real(-1.0, 1.0), g.real(-1.0, 1.0), g.real(-1.0, 1.0)).try_normalized().unwrap_or(Vec3::X);
            let inside = g.int(0, 3) == 0 && r2 < r1;
            let dist = if inside { r1 - r2 + d } else { r1 + r2 + d };
            (Shape::Ball { at, r: r1 }, Shape::Ball { at: at + dir * dist, r: r2 }, if inside { "balls inside tangent" } else { "balls tangent" })
        }
        // A cylinder lying on the top, `d` above it (tangent along a line).
        4 => {
            let r = g.pick(&[2.0, 3.0, 5.0]);
            let p = v3(g.real(-5.0, 5.0), g.real(-4.0, 4.0), 10.0 + r + d);
            (block, Shape::Lying { at: at + p, r, l: g.int(2, 6) as f64 * 5.0, along_y: g.coin() }, "cylinder on face")
        }
        // A grazing cut: a lying cylinder `d` off the block's top edge, at 45 degrees.
        5 => {
            let r = g.pick(&[2.0, 3.0, 5.0]);
            let s = (r + d) / 2f64.sqrt();
            let along_y = g.coin();
            let edge = if along_y { v3(at.x + 10.0, at.y, 10.0) } else { v3(at.x, at.y + 7.5, 10.0) };
            let out = if along_y { v3(s, 0.0, s) } else { v3(0.0, s, s) };
            (block, Shape::Lying { at: edge + out, r, l: 30.0, along_y }, "grazing edge")
        }
        // An upright cylinder `d` off the block's +x side (tangent along a line).
        6 => {
            let r = g.pick(&[2.5, 4.0, 5.0]);
            let p = v3(at.x + 10.0 + r + d, at.y + g.real(-5.0, 5.0), g.int(-1, 1) as f64 * 2.5);
            (block, Shape::Cyl { at: p, r, h: g.int(1, 3) as f64 * 5.0 }, "cylinder on side")
        }
        // Coaxial cylinders with radii or ends `d` apart.
        7 => {
            let r = g.pick(&[3.0, 5.0]);
            let c1 = Shape::Cyl { at, r, h: 10.0 };
            let c2 = if g.coin() { Shape::Cyl { at: at + v3(0.0, 0.0, 5.0), r: r + d, h: 10.0 } } else { Shape::Cyl { at: at + v3(0.0, 0.0, 10.0 + d), r: r * 0.6, h: 5.0 } };
            (c1, c2, "coaxial")
        }
        // A ball `d` off an upright cylinder's side.
        _ => {
            let (rc, rb) = (g.pick(&[3.0, 5.0]), g.pick(&[2.0, 3.0, 4.0]));
            let ang = g.real(0.0, TAU);
            let dist = rc + rb + d;
            (Shape::Cyl { at, r: rc, h: 10.0 }, Shape::Ball { at: at + v3(dist * ang.cos(), dist * ang.sin(), 5.0), r: rb }, "ball on cylinder")
        }
    };
    let what = format!("{how}, {d:e} mm apart: {sa:?} with {sb:?}");
    if g.coin() { (sa, sb, what) } else { (sb, sa, what) }
}

/// The shapes of case (family, seed, index): (a, b, what, spline form of each (curves too)).
pub fn case_shapes(family: Family, seed: u64, index: u64) -> (Shape, Shape, String, Option<(bool, bool)>) {
    let mut g = Rng::for_case(family, seed, index);
    match family {
        Family::Pairs => {
            let (a, b) = (Shape::grid(&mut g), Shape::grid(&mut g));
            (a, b, format!("{a:?} with {b:?}"), None)
        }
        Family::Round => {
            let a = Shape::round(&mut g);
            let b = if g.coin() { Shape::round(&mut g) } else { Shape::grid(&mut g) };
            (a, b, format!("{a:?} with {b:?}"), None)
        }
        Family::Loft => {
            let (a, b) = (Shape::grid(&mut g), Shape::loft(&mut g, false));
            (a, b, format!("{a:?} with {b:?}"), None)
        }
        Family::Near => {
            let (a, b, what) = near_shapes(&mut g);
            (a, b, what, None)
        }
        Family::Splines => {
            if g.int(0, 2) == 0 {
                let (a, b) = (Shape::blob(&mut g), Shape::blob(&mut g));
                (a, b, format!("{a:?} with {b:?}"), None)
            } else {
                let a = Shape::round(&mut g);
                let b = if g.coin() { Shape::round(&mut g) } else { Shape::grid(&mut g) };
                let curves = (g.coin(), g.coin());
                (a, b, format!("{a:?} with {b:?} (both as splines, curves {curves:?})"), Some(curves))
            }
        }
        Family::LoftLoft => {
            let off = g.coin();
            let a = Shape::loft(&mut g, off);
            let mut b = Shape::loft(&mut g, true);
            // Mostly overlapping: b starts near a.
            if let (Shape::Loft { at: pa, .. }, Shape::Loft { at, .. }) = (a, &mut b)
                && g.int(0, 3) != 0
            {
                *at = pa + v3(g.real(-8.0, 8.0), g.real(-8.0, 8.0), g.real(-6.0, 6.0));
            }
            (a, b, format!("{a:?} with {b:?}"), None)
        }
    }
}

/// The case (family, seed, index), or None where an operand could not be built (a loft the
/// kernel refuses to make, say).
pub fn make_case(family: Family, seed: u64, index: u64) -> Option<Case> {
    make_case_scaled(family, seed, index, 1.0)
}

/// Case (family, seed, index) with every length scaled by `k` about the origin (1: the case
/// itself). The metamorphic fuzz compares it with the case: a uniform scale must scale the
/// results (volume by k^3, area by k^2) and change nothing else.
pub fn make_case_scaled(family: Family, seed: u64, index: u64, k: f64) -> Option<Case> {
    let (sa, sb, what, twin_curves) = case_shapes(family, seed, index);
    let (sa, sb) = if k == 1.0 { (sa, sb) } else { (sa.scaled(k)?, sb.scaled(k)?) };
    let (a, b) = (sa.body("a")?, sb.body("b")?);
    let (a, b, twin) = match twin_curves {
        Some((ca, cb)) => (as_splines(&a, ca), as_splines(&b, cb), Some((a, b))),
        None => (a, b, None),
    };
    Some(Case { family, seed, index, a, b, twin, what })
}

// ---------------------------------------------------------------------------------------
// Checking

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Ok,
    /// Refused in plain words (the message).
    Refused(String),
    Failed(String),
}

pub fn valid(b: &Body) -> Result<(), String> {
    let r = check(b);
    if !r.is_valid() {
        return Err(format!("invalid: {}", r.problems.join("; ")));
    }
    let m = tessellate(b, &MeshParams::default());
    if !m.is_watertight() {
        if std::env::var_os("PLOCEUS_BOOL_DEBUG").is_some() {
            for (a, z, f) in m.open_edges() {
                eprintln!("open mesh edge {a:?} -> {z:?} on {} (face {})", b.faces[f.ix()].tag, f.ix());
            }
        }
        return Err("mesh not watertight".into());
    }
    let mp = mass_props(b);
    let (mv, ev) = (m.volume(), mp.volume);
    // Chords cut inside curved faces by at most the chord tolerance.
    if (mv - ev).abs() > 0.005 * ev.abs() + 2.0 * MeshParams::default().chord_tol * mp.area {
        return Err(format!("mesh volume {mv:.3} far from exact {ev:.3}"));
    }
    Ok(())
}

/// A refusal the kernel gives in plain words for a request it cannot do (as opposed to
/// failing at one it should).
pub fn plain_refusal(m: &str) -> bool {
    m == "the result is empty" || m.starts_with("cannot intersect") || m.starts_with("the result would have zero thickness") || m.starts_with("the shapes nearly touch") || m.starts_with("the shapes touch")
}

/// Volume of one operation's result (0 when empty), or the refusal.
pub fn op_vol(a: &Body, b: &Body, op: BoolOp) -> Result<Result<f64, String>, String> {
    // As a feature's boolean: a failure at an awkward touch is refused with a move that builds.
    match feature_boolean(a, b, op) {
        Ok(r) => {
            valid(&r).map_err(|e| format!("{op:?}: {e}"))?;
            Ok(Ok(mass_props(&r).volume))
        }
        Err(e) if e.message == "the result is empty" => Ok(Ok(0.0)),
        Err(e) if plain_refusal(&e.message) => Ok(Err(format!("{op:?}: {}", e.message))),
        Err(e) => Err(format!("{op:?}: {e}")),
    }
}

/// What one operation of a case came to.
#[derive(Debug, Clone, PartialEq)]
pub enum OpOutcome {
    /// A valid solid (its volume; 0 when the result is empty).
    Ok(f64),
    /// Refused in plain words (the message).
    Refused(String),
    /// An invalid solid or mesh, a kernel bug message, or a result that disagrees with the
    /// analytic twin.
    Failed(String),
}

/// Every operation of one case, each on its own, and the volume identities checked on the
/// operations that succeeded.
#[derive(Debug, Clone)]
pub struct CaseReport {
    pub ops: Vec<(BoolOp, OpOutcome)>,
    /// Volume identities that do not hold among the operations that succeeded.
    pub identities: Vec<String>,
}

pub const OPS: [BoolOp; 3] = [BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract];

impl CaseReport {
    pub fn op(&self, op: BoolOp) -> &OpOutcome {
        &self.ops.iter().find(|(o, _)| *o == op).expect("every operation runs").1
    }

    /// The failures: operations that failed, then identities that do not hold.
    pub fn failures(&self) -> Vec<String> {
        let mut f: Vec<String> = self.ops.iter().filter_map(|(op, o)| if let OpOutcome::Failed(e) = o { Some(format!("{op:?}: {e}")) } else { None }).collect();
        f.extend(self.identities.iter().cloned());
        f
    }

    /// The refusals, as "Op: message".
    pub fn refusals(&self) -> Vec<String> {
        self.ops.iter().filter_map(|(op, o)| if let OpOutcome::Refused(m) = o { Some(format!("{op:?}: {m}")) } else { None }).collect()
    }

    /// The case as one word: failed when anything failed, else refused when any operation
    /// refused (every refusal listed), else ok.
    pub fn outcome(&self) -> Outcome {
        let f = self.failures();
        if !f.is_empty() {
            return Outcome::Failed(f.join("; "));
        }
        let r = self.refusals();
        if !r.is_empty() {
            return Outcome::Refused(r.join("; "));
        }
        Outcome::Ok
    }
}

/// One operation of a case on its own: its result, valid and compared with the analytic twin
/// when the case has one.
pub fn check_op(c: &Case, op: BoolOp) -> OpOutcome {
    let v = match op_vol(&c.a, &c.b, op) {
        Err(e) => return OpOutcome::Failed(e.strip_prefix(&format!("{op:?}: ")).unwrap_or(&e).to_string()),
        Ok(Err(why)) => return OpOutcome::Refused(why.strip_prefix(&format!("{op:?}: ")).unwrap_or(&why).to_string()),
        Ok(Ok(v)) => v,
    };
    if let Some((ta, tb)) = &c.twin
        && let Ok(Ok(want)) = op_vol(ta, tb, op)
        && (want - v).abs() > 1e-6 * (want.abs() + 1.0)
    {
        return OpOutcome::Failed(format!("spline {v:.9} vs analytic {want:.9}"));
    }
    OpOutcome::Ok(v)
}

/// Every operation of the case, each recorded on its own (a refused or failed union does not
/// hide what the intersection does), and every volume identity whose operations all
/// succeeded: vol(A ∪ B) + vol(A ∩ B) = vol(A) + vol(B), vol(A − B) = vol(A) − vol(A ∩ B),
/// and vol(A ∪ B) = vol(A − B) + vol(B).
pub fn check_ops(c: &Case) -> CaseReport {
    let ops: Vec<(BoolOp, OpOutcome)> = OPS.iter().map(|&op| (op, check_op(c, op))).collect();
    let vol = |op: BoolOp| match &ops.iter().find(|(o, _)| *o == op).unwrap().1 {
        OpOutcome::Ok(v) => Some(*v),
        _ => None,
    };
    let mut identities = Vec::new();
    // `b` as the kernel runs it (a coaxial side within its resolution snapped onto `a`'s):
    // the results are exact for that operand.
    let (va, vb) = (mass_props(&c.a).volume, mass_props(&ploceus_kernel::boolean_operand(&c.a, &c.b)).volume);
    let tol = 1e-6 * (va + vb);
    let (u, i, s) = (vol(BoolOp::Union), vol(BoolOp::Intersect), vol(BoolOp::Subtract));
    if let (Some(u), Some(i)) = (u, i)
        && (u + i - va - vb).abs() > tol
    {
        identities.push(format!("union {u:.6} + intersect {i:.6} != {va:.6} + {vb:.6}"));
    }
    if let (Some(s), Some(i)) = (s, i)
        && (s - (va - i)).abs() > tol
    {
        identities.push(format!("subtract {s:.6} != {va:.6} - {i:.6}"));
    }
    // Only when the intersection refused: otherwise the two above already imply it.
    if let (Some(u), Some(s), None) = (u, s, i)
        && (u - (s + vb)).abs() > tol
    {
        identities.push(format!("union {u:.6} != subtract {s:.6} + {vb:.6}"));
    }
    CaseReport { ops, identities }
}

pub fn check_case(c: &Case) -> Outcome {
    check_ops(c).outcome()
}

// ---------------------------------------------------------------------------------------
// Recorded cases: what each is expected to come to

/// What a recorded case (a regression test, a known failure) must come to. A case is
/// recorded honestly as one of four, and the test fails when it comes to anything else, so
/// a case that improves or gets worse is noticed and recorded again.
#[derive(Clone, Copy, Debug)]
pub enum Expect {
    /// Every operation builds a valid solid and the identities hold. A refusal fails.
    Succeed,
    /// The listed operations must refuse, because their result would break the solid model
    /// (true zero thickness, a gap under the linear tolerance); the others must succeed.
    Refuse(&'static [BoolOp], &'static str),
    /// Valid geometry the kernel does not build yet: the listed operations refuse in plain
    /// words, the others succeed. Building it fails the test until it is recorded as
    /// `Succeed`.
    Unsupported(&'static [BoolOp], &'static str),
    /// A wrong result or an internal failure, on record until fixed: some operation fails.
    /// A case that no longer fails is recorded again as what it now is.
    Defect(&'static str),
}

impl Expect {
    pub fn word(&self) -> &'static str {
        match self {
            Expect::Succeed => "must-succeed",
            Expect::Refuse(..) => "must-refuse",
            Expect::Unsupported(..) => "known-unsupported",
            Expect::Defect(_) => "known-defect",
        }
    }
}

/// A refusal that says the result would not be a solid: zero thickness, or a gap the kernel
/// cannot tell from touching. What a must-refuse record must come to.
pub fn solid_model_refusal(m: &str) -> bool {
    m.starts_with("the result would have zero thickness") || m.starts_with("the shapes nearly touch")
}

/// `Ok` when the report is what the records say (one record per kind; an operation no
/// record names must succeed), else what differs.
pub fn judge(records: &[Expect], r: &CaseReport) -> Result<(), String> {
    let failures = r.failures();
    let now = match r.outcome() {
        Outcome::Ok => "every operation valid".to_string(),
        Outcome::Refused(m) => format!("refused: {m}"),
        Outcome::Failed(e) => format!("failed: {e}"),
    };
    if records.iter().any(|e| matches!(e, Expect::Defect(_))) {
        return if failures.is_empty() { Err(format!("known-defect no longer fails ({now}): record it as what it is now")) } else { Ok(()) };
    }
    if !failures.is_empty() {
        return Err(format!("failed: {}", failures.join("; ")));
    }
    let mut wrong = Vec::new();
    for (op, o) in &r.ops {
        let rec = records.iter().find_map(|e| match e {
            Expect::Refuse(ops, why) | Expect::Unsupported(ops, why) if ops.contains(op) => Some((e, *why)),
            _ => None,
        });
        match (rec, o) {
            (None, OpOutcome::Refused(m)) => wrong.push(format!("{op:?} must succeed, and refused: {m}")),
            // A must-refuse is right only for the reason it is recorded for: the result would not
            // be a solid. Refusing for another reason (a contact the kernel cannot settle) is a
            // known-unsupported case, recorded as must-refuse by mistake.
            (Some((Expect::Refuse(..), why)), OpOutcome::Refused(m)) if !solid_model_refusal(m) => {
                wrong.push(format!("{op:?} must refuse because the result would not be a solid ({why}), and refused for another reason: {m}"))
            }
            (Some((Expect::Refuse(..), why)), OpOutcome::Ok(_)) => wrong.push(format!("{op:?} built a result that must be refused ({why})")),
            (Some((_, why)), OpOutcome::Ok(_)) => wrong.push(format!("{op:?} was known-unsupported ({why}) and now builds: record it as must-succeed")),
            _ => {}
        }
    }
    if wrong.is_empty() { Ok(()) } else { Err(wrong.join("; ")) }
}

/// A recorded case: its name ("family seed index", what it once did), the two shapes, and,
/// when set, the curve flags that put both operands in spline form and compare with the
/// analytic twin.
pub type TwinCase = (&'static str, Shape, Shape, Option<(bool, bool)>);

/// The case's report, or why there is none (an operand no longer builds, a panic).
pub fn report_of(sa: &Shape, sb: &Shape, curves: Option<(bool, bool)>) -> Result<(CaseReport, String), String> {
    let (Some(a), Some(b)) = (sa.body("a"), sb.body("b")) else {
        return Err("an operand no longer builds".into());
    };
    let (a, b, twin) = match curves {
        Some((ca, cb)) => (as_splines(&a, ca), as_splines(&b, cb), Some((a, b))),
        None => (a, b, None),
    };
    let c = Case { family: Family::Pairs, seed: 0, index: 0, a, b, twin, what: format!("{sa:?} with {sb:?}") };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check_ops(&c))).map_err(|p| {
        let msg = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default();
        format!("panicked: {msg}")
    })?;
    Ok((r, c.what))
}

/// Checks each case (4 threads) against what it is recorded to come to: `default`, or its
/// entry in `records` (by exact name). Returns what differs, one line per case, and a line for
/// each record naming no case (a stale record is a lie too). `PLOCEUS_CASE=text` runs only the
/// cases whose name contains it.
pub fn run_recorded(cases: &[TwinCase], default: Expect, records: &[(&str, Expect)]) -> Vec<String> {
    // A record names a case exactly once per kind.
    let only = std::env::var("PLOCEUS_CASE").ok();
    let mut wrong: Vec<String> = records.iter().filter(|(n, _)| !cases.iter().any(|c| c.0 == *n)).map(|(n, _)| format!("{n}: recorded, but no such case")).collect();
    let found = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some((why, sa, sb, curves)) = cases.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    if only.as_deref().is_some_and(|o| !why.contains(o)) {
                        continue;
                    }
                    let mut expect: Vec<Expect> = records.iter().filter(|(n, _)| n == why).map(|r| r.1).collect();
                    if expect.is_empty() {
                        expect.push(default);
                    }
                    let defect = expect.iter().any(|e| matches!(e, Expect::Defect(_)));
                    let line = match report_of(sa, sb, *curves) {
                        Err(e) if defect && e.starts_with("panicked") => None,
                        Err(e) => Some(format!("{why}: {e}")),
                        Ok((r, what)) => {
                            for m in r.refusals() {
                                eprintln!("refused {why}: {m}");
                            }
                            judge(&expect, &r).err().map(|e| format!("{why}: {}: {e}\n    {what}", expect.iter().map(Expect::word).collect::<Vec<_>>().join("+")))
                        }
                    };
                    if let Some(l) = line {
                        found.lock().unwrap().push(l);
                    }
                }
            });
        }
    });
    wrong.extend(found.into_inner().unwrap());
    wrong.sort();
    wrong
}

/// The kinds of surface a body has, sorted ("cone+plane"): the geometry a failure signature
/// groups by.
pub fn surface_kinds(b: &Body) -> String {
    let mut k: Vec<&str> = b
        .faces
        .iter()
        .map(|f| match &b.surfaces[f.surface.0 as usize] {
            ploceus_geom::Surface::Plane { .. } => "plane",
            ploceus_geom::Surface::Cylinder { .. } => "cyl",
            ploceus_geom::Surface::Cone { .. } => "cone",
            ploceus_geom::Surface::Sphere { .. } => "sphere",
            ploceus_geom::Surface::Torus { .. } => "torus",
            ploceus_geom::Surface::Spline(_) => "spline",
        })
        .collect();
    k.sort();
    k.dedup();
    k.join("+")
}

/// Runs cases `0..n` of `family` from `seed`, panics caught; returns (checked, refused,
/// failures as "family seed index: what: why").
pub fn run_family(family: Family, seed: u64, n: u64) -> (usize, usize, Vec<String>) {
    let (mut ok, mut refused, mut failures) = (0, 0, Vec::new());
    for index in 0..n {
        if let Ok(only) = std::env::var("PLOCEUS_FUZZ_CASE")
            && only.parse::<u64>().ok() != Some(index)
        {
            continue;
        }
        let r = std::panic::catch_unwind(|| make_case(family, seed, index).map(|c| (check_case(&c), c.what)));
        match r {
            Err(_) => failures.push(format!("{} {seed:#x} {index}: panicked", family.name())),
            Ok(None) => refused += 1,
            Ok(Some((Outcome::Ok, _))) => ok += 1,
            Ok(Some((Outcome::Refused(why), what))) => {
                refused += 1;
                if std::env::var_os("PLOCEUS_FUZZ_WHY").is_some() {
                    eprintln!("refused {} {seed:#x} {index}: {what}: {why}", family.name());
                }
            }
            Ok(Some((Outcome::Failed(e), what))) => failures.push(format!("{} {seed:#x} {index}: {what}: {e}", family.name())),
        }
    }
    (ok, refused, failures)
}

/// `PLOCEUS_FUZZ` scaled by `div` (default 300 / div).
pub fn fuzz_count(div: u64) -> u64 {
    std::env::var("PLOCEUS_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(300u64) / div
}
