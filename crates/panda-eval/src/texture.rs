//! Surface textures that follow a face: `knurl` (straight or diamond grooves), `dimples`
//! (spherical hollows) and `bumps` (spherical caps), spread over the whole face they are put
//! on (`grip = cut knurl(pitch: 1.2, depth: 0.4) on knob.side`).
//!
//! However many copies, the texture costs one boolean (two for a diamond knurl): the copies
//! are laid out so they never touch each other and are put in one tool body side by side.
//! Grooves on round faces are straight along the generator (exact planes) or helical (one
//! groove wrapped onto the face, then turned round the axis for the others).

use crate::Fail;
use crate::expr::{Args, R};
use crate::freeform::Spec;
use crate::value::{Shape, ShapeKind, Value};
use crate::wrap::FaceGeom;
use panda_geom::{Frame, Vec2, Vec3, v2, v3};
use panda_kernel::profile::{ProfileLoop, Seg};
use panda_kernel::{BoolOp, Body, ExtrudeNames, Profile, RevolveNames, boolean};
use panda_lang::Diag;
use panda_lang::diag::Span;
use panda_lang::units::{Dim, trim};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

/// Functions this module evaluates.
pub const NAMES: &[&str] = &["knurl", "dimples", "bumps"];

/// The most copies one texture makes.
const MAX_COPIES: usize = 4000;

#[derive(Clone, Debug)]
pub enum TextureSpec {
    /// V grooves (90 degrees) `pitch` apart, `depth` deep; `angle` from the face's length
    /// (0: straight grooves; otherwise a diamond of grooves at +angle and -angle). Unset:
    /// a 30 degree diamond on a flat face, straight grooves on a round one.
    Knurl { pitch: f64, depth: f64, angle: Option<f64> },
    /// Spherical hollows `d` across at the face and `depth` deep, `pitch` apart.
    Dimples { d: f64, depth: f64, pitch: f64 },
    /// Spherical caps `d` across at the face and `h` high, `pitch` apart.
    Bumps { d: f64, h: f64, pitch: f64 },
}

fn err(msg: impl Into<String>, span: Span) -> Diag {
    Diag::error("E0664", msg, span)
}

fn example(n: &str) -> &'static str {
    match n {
        "knurl" => "e.g. `grip = cut knurl(pitch: 1.2, depth: 0.4) on knob.side` (`angle: 30 deg` for a diamond on a flat face)",
        "dimples" => "e.g. `dimples = cut dimples(d: 3, depth: 0.6) on ball.side` (`pitch:` sets how far apart)",
        _ => "e.g. `grip = add bumps(d: 2, h: 0.6) on handle.side` (`pitch:` sets how far apart)",
    }
}

/// Evaluate a call to one of `NAMES`.
pub(crate) fn call(n: &str, a: &mut Args, s: Span) -> R<Value> {
    let spec = match n {
        "knurl" => {
            let pitch = a.req_len("pitch", Some(0))?;
            let depth = a.req_len("depth", None)?;
            let angle = match a.take(Some("angle"), None) {
                None => None,
                Some((Value::Num(x, None), _)) => Some(x.to_radians()),
                Some((Value::Num(x, Some(d)), _)) if d == Dim::ANGLE => Some(x),
                Some((v, vs)) => return Err(Fail::D(err(format!("`angle` is the grooves' angle to the face's length, got {}", v.describe()), vs).fix(example(n)))),
            };
            a.finish(&["pitch", "depth", "angle"])?;
            if !(pitch > 0.0 && depth > 0.0) {
                return Err(Fail::D(err("a knurl needs a positive `pitch` and `depth`", s).fix(example(n))));
            }
            if let Some(angle) = angle
                && !(angle >= 0.0 && angle <= 60f64.to_radians() + 1e-12)
            {
                return Err(Fail::D(err(format!("the grooves' `angle` is 0 (straight) to 60 degrees, got {}", trim(angle.to_degrees())), s).fix("30 deg is the usual diamond knurl")));
            }
            // A 90 degree groove is twice its depth wide at the face: leave a land between grooves.
            if 2.0 * depth > 0.75 * pitch {
                return Err(Fail::D(
                    err(format!("grooves {} deep are {} wide at the face: {} apart leaves no ridge between them", trim(depth), trim(2.0 * depth), trim(pitch)), s)
                        .fix(format!("make `depth` at most {} or `pitch` at least {}", trim((0.375 * pitch * 100.0).floor() / 100.0), trim((depth / 0.375 * 100.0).ceil() / 100.0))),
                ));
            }
            TextureSpec::Knurl { pitch, depth, angle }
        }
        "dimples" | "bumps" => {
            let d = a.req_len("d", Some(0))?;
            let h = if n == "dimples" { a.req_len("depth", None)? } else { a.req_len("h", None)? };
            let pitch = a.len("pitch", None)?.unwrap_or(d * 1.5);
            a.finish(&["d", "depth", "h", "pitch"])?;
            if !(d > 0.0 && h > 0.0) {
                return Err(Fail::D(err(format!("{n} need a positive `d` and {}", if n == "dimples" { "`depth`" } else { "`h`" }), s).fix(example(n))));
            }
            if h > d / 2.0 + 1e-9 {
                return Err(Fail::D(err(format!("{n} {} across can be at most {} {}", trim(d), trim(d / 2.0), if n == "dimples" { "deep (a half ball)" } else { "high (a half ball)" }), s).fix(format!("make it {} or less, or `d` larger", trim(d / 2.0)))));
            }
            if pitch < d * 1.2 || pitch < d + 0.4 {
                let need = (d * 1.2).max(d + 0.4);
                return Err(Fail::D(err(format!("{n} {} across {} apart touch each other", trim(d), trim(pitch)), s).fix(format!("make `pitch` at least {}", trim((need * 100.0).ceil() / 100.0)))));
            }
            if n == "dimples" { TextureSpec::Dimples { d, depth: h, pitch } } else { TextureSpec::Bumps { d, h, pitch } }
        }
        _ => unreachable!(),
    };
    let desc = match &spec {
        TextureSpec::Knurl { pitch, depth, angle: None } => format!("knurl pitch {} depth {}", trim(*pitch), trim(*depth)),
        TextureSpec::Knurl { pitch, depth, angle: Some(angle) } if *angle == 0.0 => format!("knurl pitch {} depth {} straight", trim(*pitch), trim(*depth)),
        TextureSpec::Knurl { pitch, depth, angle: Some(angle) } => format!("knurl pitch {} depth {} diamond {} deg", trim(*pitch), trim(*depth), trim((angle.to_degrees() * 10.0).round() / 10.0)),
        TextureSpec::Dimples { d, depth, pitch } => format!("dimples d{} depth {} pitch {}", trim(*d), trim(*depth), trim(*pitch)),
        TextureSpec::Bumps { d, h, pitch } => format!("bumps d{} h{} pitch {}", trim(*d), trim(*h), trim(*pitch)),
    };
    Ok(Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Texture(Arc::new(spec)))), h: None, desc })))
}

/// The texture a shape stands for, if it is one.
pub(crate) fn spec(sh: &Shape) -> Option<&TextureSpec> {
    match &sh.kind {
        ShapeKind::Freeform(f) => match f.as_ref() {
            Spec::Texture(t) => Some(t),
            _ => None,
        },
        _ => None,
    }
}

/// Warnings about a texture too fine for the printer (W0661).
pub(crate) fn notes(sh: &Shape, path: &str, span: Span) -> Vec<Diag> {
    let Some(t) = spec(sh) else { return Vec::new() };
    let pr = crate::printer::current();
    let (relief, detail, what) = match *t {
        TextureSpec::Knurl { pitch, depth, .. } => (depth, pitch - 2.0 * depth, "ridges between the grooves"),
        TextureSpec::Dimples { d, depth, .. } => (depth, d, "dimples"),
        TextureSpec::Bumps { d, h, .. } => (h, d, "bumps"),
    };
    // One warning (the digest keeps one per line and code), with each fact and its fix.
    let (rel_arg, det_fix) = match *t {
        // (With the depth it is to have, if that is raised too.)
        TextureSpec::Knurl { depth, .. } => ("depth", format!("`pitch: {}` or more", trim(((pr.min_wall() + 2.0 * depth.max(2.0 * pr.layer)) * 100.0).ceil() / 100.0))),
        TextureSpec::Dimples { .. } => ("depth", format!("`d: {}` or more", trim(pr.min_wall()))),
        TextureSpec::Bumps { .. } => ("h", format!("`d: {}` or more", trim(pr.min_wall()))),
    };
    let mut facts = Vec::new();
    let mut fixes = Vec::new();
    if relief < 2.0 * pr.layer - 1e-9 {
        facts.push(format!("the texture is {} mm deep, under two {} mm layers: it will barely show in the print", trim(relief), trim(pr.layer)));
        fixes.push(format!("`{rel_arg}: {}` or more", trim(2.0 * pr.layer)));
    }
    if detail < pr.min_wall() - 1e-9 {
        facts.push(format!("the {what} are {} mm across, under the {} mm the nozzle draws cleanly", trim((detail * 100.0).round() / 100.0), trim(pr.min_wall())));
        fixes.push(det_fix);
    }
    if facts.is_empty() {
        return Vec::new();
    }
    vec![Diag::warning("W0661", facts.join("; and "), span).path(path.to_string()).fix(format!("make it coarser: {}", fixes.join(" and ")))]
}

/// A spherical cap of radius `rho` with its pole at the origin, reaching `c` up +z (cut flat
/// there): the tool for one dimple or bump.
fn cap(rho: f64, c: f64, name: &str, role: &str) -> Result<Body, String> {
    let c = c.min(2.0 * rho);
    let mut segs = Vec::new();
    if c >= 2.0 * rho - 1e-9 {
        segs.push(Seg::Arc { c: v2(0.0, rho), r: rho, a0: -FRAC_PI_2, sweep: PI, role: role.into() });
    } else {
        let th = ((c - rho) / rho).asin();
        segs.push(Seg::Arc { c: v2(0.0, rho), r: rho, a0: -FRAC_PI_2, sweep: th + FRAC_PI_2, role: role.into() });
        segs.push(Seg::Line { a: v2(rho * th.cos(), c), b: v2(0.0, c), role: "top".into() });
    }
    segs.push(Seg::Line { a: v2(0.0, c), b: v2(0.0, 0.0), role: "axis".into() });
    let p = Profile { outer: ProfileLoop { segs }, holes: vec![] };
    panda_kernel::revolve(&Frame::WORLD, &p, TAU, &RevolveNames::new(name)).map_err(|e| e.message)
}

/// A straight 90 degree groove `depth` deep, `len` long, along the frame's y from its origin,
/// reaching `lift` out of the face: its section in the frame's x (across) and z (out).
fn groove(fr: &Frame, depth: f64, lift: f64, len: f64, name: &str) -> Result<Body, String> {
    let half = depth + lift;
    let pts = [(v2(0.0, -depth), 0.0), (v2(half, lift), 0.0), (v2(-half, lift), 0.0)];
    let prof = panda_kernel::polygon(&pts)?;
    // Extruded along the frame's y: the section's x is across (-x keeps it right-handed), its
    // y out of the face.
    let ex = Frame { origin: fr.origin, x: -fr.x, y: fr.z, z: fr.y };
    panda_kernel::extrude(&ex, &prof, len, &ExtrudeNames { feature: name, top: "end", bottom: "start" }).map_err(|e| e.message)
}

/// Copies of `base` at each frame (taken as a placement of base's own origin), side by side
/// in one body, numbered.
fn copies(base: &Body, frames: &[Frame]) -> Body {
    let mut out = Body::default();
    for (k, f) in frames.iter().enumerate() {
        let mut b = base.placed(f);
        for face in &mut b.faces {
            face.tag.instance = k as u32 + 1;
        }
        panda_kernel::text::append(&mut out, &b);
    }
    out
}

/// How much a face curves away from (convex) or up into (concave) its tangent plane over a
/// half width `w`: how far a tool must reach past the face to clear it.
fn sag(geom: &FaceGeom, w: f64) -> f64 {
    let r = match *geom {
        FaceGeom::Flat { .. } => return 0.0,
        FaceGeom::Round { radius, slope, h0, h1, .. } => (radius + slope * h0).abs().min((radius + slope * h1).abs()).max(1e-3),
        FaceGeom::Ball { minor, .. } => minor,
        FaceGeom::Free { bend, .. } => bend,
    };
    if w >= r { r } else { r - (r * r - w * w).sqrt() }
}

/// The texture's tool on one face, and what it is for the digest.
/// `keep(p, n)`: whether the face is there at p (normal n), with material behind it.
/// `body`: the part so far, for where grooves must stop short of other features.
pub(crate) fn build(t: &TextureSpec, geom: &FaceGeom, cutting: bool, name: &str, keep: &dyn Fn(Vec3, Vec3) -> bool, body: &Body, span: Span) -> R<(Body, String)> {
    let kernel = |m: String| Fail::D(Diag::error("E0664", m, span));
    match *t {
        TextureSpec::Knurl { .. } | TextureSpec::Dimples { .. } if !cutting => {
            return Err(Fail::D(err(format!("{} are cut into the face", if matches!(t, TextureSpec::Knurl { .. }) { "knurl grooves" } else { "dimples" }), span).fix("write `cut` before it")));
        }
        TextureSpec::Bumps { .. } if cutting => return Err(Fail::D(err("bumps stand out of the face", span).fix("write `add` before it; `dimples` are the hollow kind"))),
        _ => {}
    }
    match *t {
        TextureSpec::Dimples { d, depth, pitch } | TextureSpec::Bumps { d, h: depth, pitch } => {
            let dimple = matches!(t, TextureSpec::Dimples { .. });
            // The ball through the rim (d across) and the pole (depth in or out).
            let rho = (d * d / 4.0 + depth * depth) / (2.0 * depth);
            let reach = sag(geom, d / 2.0 + 0.5) + 0.3;
            let c = depth + reach;
            let wide = if c >= rho { rho } else { (rho * rho - (rho - c) * (rho - c)).sqrt() };
            if 2.0 * wide >= pitch - 0.05 {
                return Err(Fail::D(
                    err(format!("on this face the {} reach {} across where they clear it: {} apart they would touch", if dimple { "dimples" } else { "bumps" }, trim((2.0 * wide * 100.0).round() / 100.0), trim(pitch)), span)
                        .fix(format!("make `pitch` at least {}", trim(((2.0 * wide + 0.1) * 100.0).ceil() / 100.0))),
                ));
            }
            let role = if dimple { "dimple" } else { "bump" };
            let base = cap(rho, c, name, role).map_err(kernel)?;
            // Each spot and points round its rim must lie on the face.
            let rim = d / 2.0 + 0.2;
            let spots: Vec<Frame> = spots(geom, d, pitch, span)?
                .into_iter()
                .filter(|f| keep(f.origin, f.z) && (0..6).all(|j| {
                    let a = j as f64 * PI / 3.0;
                    let q = geom.nearest(f.origin + (f.x * a.cos() + f.y * a.sin()) * rim);
                    keep(q.origin, q.z)
                }))
                .collect();
            if spots.is_empty() {
                return Err(Fail::D(err("no room for one on the face (edges, holes or other features are in the way everywhere)", span).fix("make `d` and `pitch` smaller")));
            }
            // Each copy: the pole `depth` into (dimple) or out of (bump) the face, the cap
            // reaching back across it.
            let frames: Vec<Frame> = spots
                .iter()
                .map(|f| if dimple { Frame::new(f.origin - f.z * depth, f.z, f.x) } else { Frame::new(f.origin + f.z * depth, -f.z, f.x) })
                .collect();
            let tool = copies(&base, &frames);
            Ok((tool, format!(": {} {}, one {}", frames.len(), if dimple { "dimples" } else { "bumps" }, if dimple { "cut" } else { "join" })))
        }
        TextureSpec::Knurl { pitch, depth, angle } => {
            let round = matches!(geom, FaceGeom::Round { .. });
            let angle = angle.unwrap_or(if round { 0.0 } else { 30f64.to_radians() });
            if round && angle != 0.0 {
                // Crossing helical grooves meet in thousands of curved intersections: too slow
                // to build exactly for now.
                return Err(Fail::D(
                    err("diamond knurling goes on flat faces for now; on a round face the grooves run straight", span)
                        .fix("leave out `angle` (or write `angle: 0`) for straight grooves round it"),
                ));
            }
            knurl(geom, pitch, depth, angle, name, keep, body, span)
        }
    }
}

/// Where dimples or bumps go: frames on the face (z out), `pitch` apart in staggered rows,
/// clear of its edges.
fn spots(geom: &FaceGeom, d: f64, pitch: f64, span: Span) -> R<Vec<Frame>> {
    let edge = d / 2.0 + 0.3;
    let row = pitch * 3f64.sqrt() / 2.0;
    let mut out = Vec::new();
    match geom {
        FaceGeom::Flat { frame, lo, hi, area, outline } => {
            // A round face (its area that of the circle in its box): kept inside the circle.
            let (w, dd) = (hi.x - lo.x, hi.y - lo.y);
            let round = outline.is_none() && (w - dd).abs() < 1e-6 * w.max(1.0) && (area - PI * w * w / 4.0).abs() < 1e-3 * area.max(1e-9);
            let centre = (*lo + *hi) * 0.5;
            let (x0, x1, y0, y1) = (lo.x + edge, hi.x - edge, lo.y + edge, hi.y - edge);
            if x1 < x0 || y1 < y0 {
                return Err(Fail::D(err("the face is too small for one", span)));
            }
            let rows = ((y1 - y0) / row).floor() as usize + 1;
            let ys = (y1 - y0 - (rows - 1) as f64 * row) / 2.0 + y0;
            for k in 0..rows {
                let y = ys + k as f64 * row;
                let off = if k % 2 == 1 { pitch / 2.0 } else { 0.0 };
                let n = ((x1 - x0 - off) / pitch).floor().max(-1.0) as i64 + 1;
                if n <= 0 {
                    continue;
                }
                let xs = (x1 - x0 - off - (n - 1) as f64 * pitch) / 2.0 + x0 + off;
                for i in 0..n {
                    let p = v2(xs + i as f64 * pitch, y);
                    if let Some(poly) = outline
                        && !(0..8).all(|j| inside(poly, p + v2((j as f64 * PI / 4.0).cos(), (j as f64 * PI / 4.0).sin()) * edge))
                    {
                        continue;
                    }
                    if round && p.distance(centre) > w / 2.0 - edge {
                        continue;
                    }
                    out.push(Frame { origin: frame.to_world(v3(p.x, p.y, 0.0)), ..*frame });
                }
            }
        }
        // All the way round, or part of the way (a D-shaped shaft, half a cylinder): spots
        // all round, and those off the face are dropped where they are kept (`build`).
        FaceGeom::Round { slope, h0, h1, radius, .. } => {
            let gl = (1.0 + slope * slope).sqrt();
            let (a, b) = (h0.min(*h1) + edge / gl, h0.max(*h1) - edge / gl);
            if b < a {
                return Err(Fail::D(err("the face is too short for one", span)));
            }
            let dh = row / gl;
            let rows = ((b - a) / dh).floor() as usize + 1;
            let hs = (b - a - (rows - 1) as f64 * dh) / 2.0 + a;
            for k in 0..rows {
                let h = hs + k as f64 * dh;
                let r = (radius + slope * h).abs();
                let n = (TAU * r / pitch).floor() as usize;
                if n < 3 {
                    continue;
                }
                let off = if k % 2 == 1 { PI / n as f64 } else { 0.0 };
                for i in 0..n {
                    out.push(geom.frame_at(off + TAU * i as f64 / n as f64, h));
                }
            }
        }
        FaceGeom::Free { .. } => return Err(Fail::D(err("textures go on flat, cylinder, cone and ball faces", span))),
        FaceGeom::Ball { major, minor, lat, full, .. } => {
            let torus = *major > 0.0;
            let (mut a, mut b) = if torus && *full { (-PI, PI) } else { *lat };
            // An unbounded range is the whole ball (pole to pole) or the whole tube.
            let lim = if torus { PI } else { FRAC_PI_2 };
            (a, b) = (a.max(-lim), b.min(lim));
            // A margin at an edge, none at a pole or round a whole tube.
            let m = edge / minor;
            let ring = torus && *full;
            if !ring && a > -FRAC_PI_2 + 1e-9 {
                a += m;
            }
            if !ring && b < FRAC_PI_2 - 1e-9 {
                b -= m;
            }
            if b < a {
                return Err(Fail::D(err("the face is too small for one", span)));
            }
            let dl = row / minor;
            let rows = if ring { ((b - a) / dl).floor().max(1.0) as usize } else { ((b - a) / dl).floor() as usize + 1 };
            let ls = if ring { a } else { (b - a - (rows - 1) as f64 * dl) / 2.0 + a };
            let dl = if ring { (b - a) / rows as f64 } else { dl };
            for k in 0..rows {
                let l = ls + k as f64 * dl;
                let rc = major + minor * l.cos();
                if rc < pitch / 2.0 {
                    // At a pole: one.
                    out.push(geom.frame_at(0.0, l));
                    continue;
                }
                let n = (TAU * rc / pitch).floor() as usize;
                if n < 1 {
                    continue;
                }
                let off = if k % 2 == 1 { PI / n as f64 } else { 0.0 };
                for i in 0..n {
                    out.push(geom.frame_at(off + TAU * i as f64 / n as f64, l));
                }
            }
        }
    }
    if out.is_empty() {
        return Err(Fail::D(err("the face is too small for one at this size", span).fix("make `d` and `pitch` smaller")));
    }
    if out.len() > MAX_COPIES {
        return Err(Fail::D(err(format!("that is {} copies, more than {MAX_COPIES}", out.len()), span).fix("make `pitch` larger")));
    }
    Ok(out)
}

fn inside(poly: &[Vec2], p: Vec2) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            c = !c;
        }
    }
    c
}

/// Knurl grooves over a face: one set of parallel grooves (straight), or two crossing sets
/// joined into one tool (diamond).
///
/// Each groove runs only where the face is under the whole of it. Where the face ends at an
/// edge the part falls away from (its rim, a hole), the groove runs out past it; where
/// something stands up from the face (a boss, a wall, a flange), it stops short of it.
#[allow(clippy::too_many_arguments)]
fn knurl(geom: &FaceGeom, pitch: f64, depth: f64, angle: f64, name: &str, keep: &dyn Fn(Vec3, Vec3) -> bool, body: &Body, span: Span) -> R<(Body, String)> {
    let kernel = |m: String| Fail::D(Diag::error("E0664", m, span));
    let run = depth + 0.5;
    let mut sets: Vec<Body> = Vec::new();
    let mut count = 0;
    let mut stopped = 0;
    // Is the face under a groove at this frame (z out of the face), the whole width `w`?
    let under = |f: &Frame, w: f64| -> bool {
        [0.0, -1.0, 1.0].iter().all(|&k| {
            let q = if k == 0.0 { *f } else { geom.nearest(f.origin + f.x * (k * w)) };
            keep(q.origin, q.z)
        })
    };
    // Does something stand up from the face past a groove's end (at frame `f`, the groove
    // running along `dir`), within `run` of it?
    let standing = |f: &Frame, dir: Vec3, w: f64, lift: f64, reach: f64| -> bool {
        let n = ((reach / 0.3).ceil() as usize).clamp(3, 400);
        (0..=n).map(|k| 0.05 + (reach - 0.05).max(0.0) * k as f64 / n as f64).any(|t| {
            [0.0, -1.0, 1.0].iter().any(|&k| {
                let q = geom.nearest(f.origin + dir * t + f.x * (k * w));
                crate::inside_body(body, q.origin + q.z * (0.5 * lift))
            })
        })
    };
    let signs: &[f64] = if angle == 0.0 { &[1.0] } else { &[1.0, -1.0] };
    let mut partial = false;
    match geom {
        FaceGeom::Flat { frame, lo, hi, .. } => {
            let lift = 0.3;
            for &sg in signs {
                let a = sg * angle;
                // Along d, spaced along nrm; each clipped to the face's box (with run-out).
                let d = v2(a.sin(), a.cos());
                let nrm = v2(a.cos(), -a.sin());
                let (x0, x1, y0, y1) = (lo.x - run, hi.x + run, lo.y - run, hi.y + run);
                let corners = [v2(lo.x, lo.y), v2(hi.x, lo.y), v2(hi.x, hi.y), v2(lo.x, hi.y)];
                let (c0, c1) = corners.iter().map(|c| c.dot(nrm)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
                let n = ((c1 - c0) / pitch).floor() as i64;
                let start = (c0 + c1) / 2.0 - n as f64 * pitch / 2.0;
                let mut frames = Vec::new();
                for k in 0..=n {
                    let c = start + k as f64 * pitch;
                    // The line p = nrm c + d s, clipped to the box.
                    let base = nrm * c;
                    let (mut s0, mut s1) = (f64::NEG_INFINITY, f64::INFINITY);
                    for (p, dd, lo_, hi_) in [(base.x, d.x, x0, x1), (base.y, d.y, y0, y1)] {
                        if dd.abs() < 1e-12 {
                            if p < lo_ || p > hi_ {
                                s0 = 1.0;
                                s1 = 0.0;
                            }
                        } else {
                            let (ta, tb) = ((lo_ - p) / dd, (hi_ - p) / dd);
                            s0 = s0.max(ta.min(tb));
                            s1 = s1.min(ta.max(tb));
                        }
                    }
                    if s1 - s0 < 1e-6 {
                        continue;
                    }
                    let x = frame.x * nrm.x + frame.y * nrm.y;
                    let y = frame.x * d.x + frame.y * d.y;
                    let at = |s: f64| {
                        let p = base + d * s;
                        Frame { origin: frame.to_world(v3(p.x, p.y, 0.0)), x, y, z: frame.z }
                    };
                    let w = depth + lift;
                    let (pieces, n_stop) = clip_runs(s0, s1, &|s| under(&at(s), w), &|s, sg, r| standing(&at(s), y * sg, w, lift, r), run);
                    stopped += n_stop;
                    for (a, b) in pieces {
                        frames.push((at(a), b - a));
                    }
                }
                let mut set = Body::default();
                for (k, (f, len)) in frames.iter().enumerate() {
                    let mut g = groove(f, depth, lift, *len, name).map_err(kernel)?;
                    for face in &mut g.faces {
                        face.tag.instance = (count + k) as u32 + 1;
                    }
                    panda_kernel::text::append(&mut set, &g);
                }
                count += frames.len();
                sets.push(set);
            }
        }
        // Part of the way round too: a groove goes only where the face is under all of it.
        FaceGeom::Round { radius, slope, h0, h1, full, .. } => {
            partial = !full;
            let (ha, hb) = (h0.min(*h1), h0.max(*h1));
            let rmin = (radius + slope * ha).abs().min((radius + slope * hb).abs());
            let gl = (1.0 + slope * slope).sqrt();
            let lift = sag(geom, depth + 0.5) + 0.3;
            for &sg in signs {
                let a = sg * angle;
                let n = (TAU * rmin * a.cos() / pitch).floor() as usize;
                if n < 3 {
                    return Err(Fail::D(err(format!("a round face {} across has room for fewer than 3 grooves {} apart", trim(2.0 * rmin), trim(pitch)), span).fix("make `pitch` smaller")));
                }
                // Straight down the generator (straight only: see `build`), each groove
                // clipped to where the face is under it.
                let w = depth + lift;
                let mut set = Body::default();
                let mut lines = 0;
                for i in 0..n {
                    let th = TAU * i as f64 / n as f64;
                    let at = |s: f64| geom.frame_at(th, s / gl);
                    let (pieces, n_stop) = clip_runs((ha - run / gl) * gl, (hb + run / gl) * gl, &|s| under(&at(s), w), &|s, sg, r| standing(&at(s), at(s).y * sg, w, lift, r), run);
                    stopped += n_stop;
                    lines += !pieces.is_empty() as usize;
                    for (a, b) in pieces {
                        let mut g = groove(&at(a), depth, lift, b - a, name).map_err(kernel)?;
                        for face in &mut g.faces {
                            face.tag.instance = (count + i) as u32 + 1;
                        }
                        panda_kernel::text::append(&mut set, &g);
                    }
                }
                if lines == 0 {
                    return Err(Fail::D(err("no groove fits on the face: something stands up from it everywhere along it", span).fix("make `pitch` and `depth` smaller, or knurl a face with nothing standing on it")));
                }
                count += lines;
                sets.push(set);
            }
        }
        FaceGeom::Ball { .. } => {
            return Err(Fail::D(err("knurling goes on flat, cylinder and cone faces", span).fix("on a ball or ring use `dimples` or `bumps`")));
        }
        FaceGeom::Free { .. } => return Err(Fail::D(err("textures go on flat, cylinder, cone and ball faces", span))),
    }
    if count > MAX_COPIES {
        return Err(Fail::D(err(format!("that is {count} grooves, more than {MAX_COPIES}"), span).fix("make `pitch` larger")));
    }
    let mut it = sets.into_iter();
    let mut tool = it.next().expect("a set");
    let mut booleans = 1;
    for s in it {
        tool = boolean(&tool, &s, BoolOp::Union).map_err(|e| kernel(format!("the crossing grooves could not be joined: {}", e.message)))?;
        booleans += 1;
    }
    let kind = if angle == 0.0 && partial { "straight, part of the way round".to_string() } else if angle == 0.0 { "straight".to_string() } else { format!("diamond at {} deg", trim((angle.to_degrees() * 10.0).round() / 10.0)) };
    let short = if stopped > 0 { format!("; {stopped} groove end{} stopped short of features standing on the face", if stopped > 1 { "s" } else { "" }) } else { String::new() };
    Ok((tool, format!(": {count} grooves {kind}, {booleans} boolean{}{short}", if booleans > 1 { "s" } else { "" })))
}

/// The pieces of a line from `s0` to `s1` (lengths along it) a groove runs on: where `under(s)`
/// holds, run out past an end unless `blocked(s, ±1, reach)` says something stands within
/// `reach` of it,
/// in which case it stops a hair short. Pieces that meet are joined. Also how many ends were
/// stopped short.
fn clip_runs(s0: f64, s1: f64, under: &dyn Fn(f64) -> bool, blocked: &dyn Fn(f64, f64, f64) -> bool, run: f64) -> (Vec<(f64, f64)>, usize) {
    const MARGIN: f64 = 0.05;
    let n = (((s1 - s0) / 0.25).ceil() as usize).clamp(8, 4000);
    let at = |k: usize| s0 + (s1 - s0) * k as f64 / n as f64;
    let good: Vec<bool> = (0..=n).map(|k| under(at(k))).collect();
    // The boundary between a good sample and a bad one, to a micron.
    let edge = |mut g: f64, mut b: f64| {
        for _ in 0..40 {
            if (g - b).abs() < 1e-4 {
                break;
            }
            let m = 0.5 * (g + b);
            if under(m) { g = m } else { b = m }
        }
        g
    };
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut stopped = 0;
    let mut k = 0;
    while k <= n {
        if !good[k] {
            k += 1;
            continue;
        }
        let first = k;
        while k < n && good[k + 1] {
            k += 1;
        }
        let last = k;
        k += 1;
        let mut a = if first == 0 { s0 } else { edge(at(first), at(first - 1)) };
        let mut b = if last == n { s1 } else { edge(at(last), at(last + 1)) };
        // Past the last piece, a run-out goes on to the line's end (so crossing sets of
        // grooves end together on the same lines); between pieces, `run` past.
        let open_before = !good[..first].iter().any(|g| *g);
        let open_after = !good[last + 1..].iter().any(|g| *g);
        if first > 0 {
            let reach = if open_before { a - s0 } else { run };
            if blocked(a, -1.0, reach) {
                a += MARGIN;
                stopped += 1;
            } else {
                a = (a - reach).max(s0);
            }
        }
        if last < n {
            let reach = if open_after { s1 - b } else { run };
            if blocked(b, 1.0, reach) {
                b -= MARGIN;
                stopped += 1;
            } else {
                b = (b + reach).min(s1);
            }
        }
        if b - a < 2.0 * MARGIN {
            continue;
        }
        match out.last_mut() {
            Some(prev) if a <= prev.1 + 1e-6 => prev.1 = prev.1.max(b),
            _ => out.push((a, b)),
        }
    }
    (out, stopped)
}

/// Whether a point lies on one of the body's faces, with that face's outward normal along
/// `n`: where a texture's copy may go (not over a hole, a groove or past an edge). Each face's
/// outline is made once, the first time a point comes near it.
pub(crate) fn on_face_of(b: &Body) -> impl Fn(Vec3, Vec3) -> bool + '_ {
    use panda_kernel::uvpoly::{FacePoly, face_loops, point_on_face};
    let cache: std::cell::RefCell<std::collections::HashMap<usize, FacePoly>> = Default::default();
    move |p, n| {
        for (i, f) in b.faces.iter().enumerate() {
            let s = &b.surfaces[f.surface.ix()];
            let uv = s.project(p);
            if s.eval(uv.x, uv.y).distance(p) > 1e-4 {
                continue;
            }
            let nn = s.normal(uv.x, uv.y);
            if (if f.sense { nn } else { -nn }).dot(n) < 0.9 {
                continue;
            }
            let mut c = cache.borrow_mut();
            let fp = c.entry(i).or_insert_with(|| FacePoly::new(&face_loops(b, panda_kernel::FaceId(i as u32)), s));
            if point_on_face(s, fp, p, 1e-4) {
                return true;
            }
        }
        false
    }
}
