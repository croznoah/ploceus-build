//! Surface textures that follow a face: `knurl` (straight or diamond grooves), `dimples`
//! (spherical hollows) and `bumps` (spherical caps), spread over the whole face they are put
//! on (`grip = cut knurl(pitch: 1.2, depth: 0.4) on knob.side`).
//!
//! However many copies, the texture costs one boolean (two for a diamond knurl): the copies
//! are laid out so they never touch each other and are put in one tool body side by side.
//! Grooves on round faces are straight along the generator (exact planes) or helical: a
//! diamond's two crossing hands, each groove a flat-faced solid within `FACET` of its helix.

use ploceus_geom::math::Math;
use crate::Fail;
use crate::expr::{Args, R};
use crate::freeform::Spec;
use crate::value::{Shape, ShapeKind, Value};
use crate::wrap::FaceGeom;
use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
use ploceus_kernel::profile::{ProfileLoop, Seg};
use ploceus_kernel::{BoolOp, Body, ExtrudeNames, Profile, RevolveNames, boolean};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::{Dim, trim};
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
        let th = ((c - rho) / rho).dasin();
        segs.push(Seg::Arc { c: v2(0.0, rho), r: rho, a0: -FRAC_PI_2, sweep: th + FRAC_PI_2, role: role.into() });
        segs.push(Seg::Line { a: v2(rho * th.dcos(), c), b: v2(0.0, c), role: "top".into() });
    }
    segs.push(Seg::Line { a: v2(0.0, c), b: v2(0.0, 0.0), role: "axis".into() });
    let p = Profile { outer: ProfileLoop { segs }, holes: vec![] };
    ploceus_kernel::revolve(&Frame::WORLD, &p, TAU, &RevolveNames::new(name)).map_err(|e| e.message)
}

/// A straight 90 degree groove `depth` deep, `len` long, along the frame's y from its origin,
/// reaching `lift` out of the face: its section in the frame's x (across) and z (out).
fn groove(fr: &Frame, depth: f64, lift: f64, len: f64, name: &str) -> Result<Body, String> {
    let half = depth + lift;
    let pts = [(v2(0.0, -depth), 0.0), (v2(half, lift), 0.0), (v2(-half, lift), 0.0)];
    let prof = ploceus_kernel::polygon(&pts)?;
    // Extruded along the frame's y: the section's x is across (-x keeps it right-handed), its
    // y out of the face.
    let ex = Frame { origin: fr.origin, x: -fr.x, y: fr.z, z: fr.y };
    ploceus_kernel::extrude(&ex, &prof, len, &ExtrudeNames { feature: name, top: "end", bottom: "start" }).map_err(|e| e.message)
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
        ploceus_kernel::text::append(&mut out, &b);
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
                    let q = geom.nearest(f.origin + (f.x * a.dcos() + f.y * a.dsin()) * rim);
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
                        && !(0..8).all(|j| inside(poly, p + v2((j as f64 * PI / 4.0).dcos(), (j as f64 * PI / 4.0).dsin()) * edge))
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
                let rc = major + minor * l.dcos();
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
    // What a diamond on a round face adds to the digest line.
    let mut helix_note = String::new();
    // The angle the grooves run at (a diamond on a round face nudges it, see `Helical::fit`).
    let mut shown = angle;
    match geom {
        FaceGeom::Flat { frame, lo, hi, .. } => {
            let lift = 0.3;
            for &sg in signs {
                let a = sg * angle;
                // Along d, spaced along nrm; each clipped to the face's box (with run-out).
                let d = v2(a.dsin(), a.dcos());
                let nrm = v2(a.dcos(), -a.dsin());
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
                    ploceus_kernel::text::append(&mut set, &g);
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
            if angle != 0.0 {
                let FaceGeom::Round { axis, convex, .. } = geom else { unreachable!() };
                let mut h = Helical { axis: *axis, radius: *radius, slope: *slope, ha, hb, pitch, depth, angle, lift, lift2: lift, run, k: 1, place: (0.75, 0.5, 0.125), w: 0.0, n: 0, out: if *convex { 1.0 } else { -1.0 } };
                if h.fit().is_none() {
                    return Err(Fail::D(err(format!("a round face {} across has room for fewer than 3 grooves {} apart", trim(2.0 * rmin), trim(pitch)), span).fix("make `pitch` smaller")));
                }
                // The angle at the face's middle radius (on a cone the digest adds how it runs).
                shown = h.angle_at(0.5 * (h.r(ha) + h.r(hb)));
                // The tops stand out of the face, but not so far that neighbours of a hand
                // (side by side, not joined) overlap there: under half a groove spacing wide.
                // (Inside a bore the tops stand toward the axis, where the grooves crowd: their
                // spacing taken a millimetre in.)
                let perp = |r: f64| TAU * r * h.angle_at(r).dcos() / h.n as f64 * if h.out < 0.0 { ((r - 1.0) / r).max(0.5) } else { 1.0 };
                let cap = 0.5 * perp(h.r(ha)).min(perp(h.r(hb))) - depth - 0.03;
                // How far the face falls away under a groove's top, at its widest (`cap` out).
                let s = sag(geom, depth + cap.max(0.0) + 0.03);
                if cap < s + 0.06 {
                    let least = 2.0 * (depth + sag(geom, depth + 0.2) + 0.09);
                    return Err(Fail::D(err(format!("grooves {} deep {} apart leave no ridge between them", trim(depth), trim(pitch)), span).fix(format!("make `pitch` larger (at least {}) or `depth` smaller", trim((least * 10.0).ceil() / 10.0)))));
                }
                h.lift2 = (1.5 * lift).min(cap);
                h.lift = lift.min(h.lift2 - 0.3 * (h.lift2 - s));
                // A corner of a groove within a hundredth of the body's other faces (a D-shaft's
                // flat) would leave a sliver there.
                let clear = |p: Vec3| {
                    let i = crate::inside_body(body, p);
                    [Vec3::X, Vec3::Y, Vec3::Z].iter().all(|&d| crate::inside_body(body, p + d * 0.01) == i && crate::inside_body(body, p - d * 0.01) == i)
                };
                let (s, c, st, note) = h.sets(&|f, w| under(f, w), &|f, d, w, l, r| standing(f, d, w, l, r), &clear, geom, name, span)?;
                sets = s;
                count = c;
                stopped = st;
                helix_note = note;
            }
            for &sg in if angle != 0.0 { &[][..] } else { signs } {
                let a = sg * angle;
                let n = (TAU * rmin * a.dcos() / pitch).floor() as usize;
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
                        ploceus_kernel::text::append(&mut set, &g);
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
    let kind = if angle == 0.0 && partial { "straight, part of the way round".to_string() } else if angle == 0.0 { "straight".to_string() } else { format!("diamond at {} deg", trim((shown.to_degrees() * 10.0).round() / 10.0)) };
    let short = if stopped > 0 { format!("; {stopped} groove end{} stopped short of features standing on the face", if stopped > 1 { "s" } else { "" }) } else { String::new() };
    Ok((tool, format!(": {count} grooves {kind}, {booleans} boolean{}{helix_note}{short}", if booleans > 1 { "s" } else { "" })))
}

/// Helical grooves crossing round a cylinder or cone for a diamond knurl: each hand `n`
/// grooves spread evenly round, of constant lead (the helix angle is `angle` at the face's
/// middle radius; on a cone it changes along the face and the pitch with it, so the grooves
/// stay as many at each end, as a lathe knurls a taper).
///
/// Each groove is a flat-faced solid: its 90 degree V section square to the helix, at
/// stations close enough that the straight pieces between them stay within `FACET` of the
/// helix. Every face a plane, so the joins are exact and closed-form.
struct Helical {
    axis: Frame,
    radius: f64,
    slope: f64,
    ha: f64,
    hb: f64,
    pitch: f64,
    depth: f64,
    angle: f64,
    /// How far the tops stand out of the face: the first hand's, the second's (higher).
    lift: f64,
    lift2: f64,
    run: f64,
    /// Pieces per crossing step along a groove, and where ends and stations go (`placing`).
    k: usize,
    place: (f64, f64, f64),
    /// Turn per unit height (0 until `fit` works it out) and grooves each way.
    w: f64,
    n: usize,
    /// 1 on the outside of a cylinder or cone (a knob), -1 on the inside (a bore): the
    /// way out of the face, away from the material.
    out: f64,
}

/// How far a straight piece of a helical groove may stray from the helix (mm).
const FACET: f64 = 0.02;

impl Helical {
    fn r(&self, h: f64) -> f64 {
        (self.radius + self.slope * h).abs()
    }
    fn gl(&self) -> f64 {
        (1.0 + self.slope * self.slope).sqrt()
    }
    /// Turn per unit height.
    fn turn(&self) -> f64 {
        self.w
    }
    /// The height between crossings of the two hands along a groove.
    fn cross(&self) -> f64 {
        PI / (self.n as f64 * self.w)
    }
    /// Where the crossings fall: `place.0` of a `cross` step below the face's lower end (and
    /// so its upper end too, `fit` makes the face a whole number of steps tall).
    fn origin(&self) -> f64 {
        self.ha + (1.0 - self.place.0) * self.cross()
    }
    /// Where the face's ends and each hand's stations sit, as fractions of the height between
    /// crossings, as far as can be from each other and from the heights where corners of
    /// the diamond fall (where flanks of both hands meet on the face): level with each
    /// crossing and with each ridge crossing (half way between), and above and below them
    /// by half a groove's width over sin(angle). Coincidences there make edges pass through
    /// corners, too close to build exactly.
    fn placing(&self) -> (f64, f64, f64) {
        let cross = self.cross();
        let deeper = (0.02 * self.depth).max(0.02);
        let mut taken: Vec<f64> = vec![0.0, 0.5];
        for r in [self.r(self.ha), self.r(0.5 * (self.ha + self.hb)), self.r(self.hb)] {
            let sin = self.angle_at(r).dsin().max(1e-3);
            for d in [self.depth, self.depth + deeper] {
                let g = d / sin / cross;
                taken.extend([g, -g, 0.5 + g, 0.5 - g]);
            }
        }
        let k = self.k as f64;
        let gap = |x: f64, t: &[f64]| t.iter().map(|&y| ((x - y).rem_euclid(1.0)).min((y - x).rem_euclid(1.0))).fold(1.0f64, f64::min);
        // Each hand's stations at (j + s) / k of a step, j = 0..k: the s that keeps all of
        // them furthest from what is taken.
        let best = |t: &[f64], per: f64| -> f64 {
            (0..256).map(|i| (i as f64 + 0.5) / 256.0).map(|s| ((0..per as usize).map(|j| gap((j as f64 + s) / per, t)).fold(1.0f64, f64::min), s)).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.5, |x| x.1)
        };
        let s1 = best(&taken, k);
        taken.extend((0..self.k).map(|j| (j as f64 + s1) / k));
        let s2 = best(&taken, k);
        taken.extend((0..self.k).map(|j| (j as f64 + s2) / k));
        let e = best(&taken, 1.0);
        (e, s1, s2)
    }
    /// The turn (`angle` at the middle radius, nudged so the face is a whole number of
    /// crossing steps tall) and the grooves each way (as many as keep them `pitch` apart or
    /// more square to themselves at both ends). None when fewer than 3 fit.
    fn fit(&mut self) -> Option<()> {
        let rm = 0.5 * (self.r(self.ha) + self.r(self.hb));
        let w0 = self.angle.dtan() * self.gl() / rm;
        let perp = |w: f64, r: f64| TAU * r * (r * w / self.gl()).datan().dcos();
        let (r0, r1) = (self.r(self.ha), self.r(self.hb));
        let count = |w: f64| (perp(w, r0).min(perp(w, r1)) / self.pitch).floor() as usize;
        let n0 = count(w0);
        if n0 < 3 {
            return None;
        }
        let tall = self.hb - self.ha;
        // The grooves each way (n, as many as fit or a few fewer) and whole crossing steps up
        // the face (k) whose turn comes nearest the angle asked, never closer than `pitch`:
        // on a short face one step more or less moves the angle a long way, one groove less
        // only a little.
        let at = |w: f64| (rm * w / self.gl()).datan();
        let mut best: Option<(f64, usize, f64)> = None;
        for n in (n0.saturating_sub(3).max(3)..=n0).rev() {
            let k0 = (tall * n as f64 * w0 / PI).round() as usize;
            for k in k0.saturating_sub(1).max(1)..=k0 + 1 {
                let w = k as f64 * PI / (n as f64 * tall);
                if count(w) < n {
                    continue;
                }
                // Each groove fewer counts as two degrees off (the pitch asked for comes first).
                let off = (at(w) - self.angle).abs() + (n0 - n) as f64 * 2f64.to_radians();
                if best.is_none_or(|b| off < b.0 - 1e-12) {
                    best = Some((off, n, w));
                }
            }
        }
        let (_, n, w) = best.unwrap_or_else(|| {
            let n = n0;
            (0.0, n, PI / (n as f64 * tall))
        });
        self.w = w;
        self.n = n;
        // Pieces of a groove span `cross / k`, short enough to stay within FACET of
        // the helix (on the widest radius a groove reaches) and no longer than 4 mm.
        let rmax = self.r(self.ha - self.run).max(self.r(self.hb + self.run)).max(1e-3);
        let dth = 2.0 * (1.0 - FACET / rmax).clamp(-1.0, 1.0).dacos();
        let cross = self.cross();
        self.k = 1;
        while cross / self.k as f64 * w > dth || cross / self.k as f64 * self.gl() > 4.0 {
            self.k += 1;
        }
        self.place = self.placing();
        Some(())
    }
    /// The helix angle where the radius is r.
    fn angle_at(&self, r: f64) -> f64 {
        (r * self.turn() / self.gl()).datan()
    }
    /// The groove's section at height h on the groove turned `th` at h = 0 (hand `sg`): root
    /// and the two top corners.
    fn section(&self, th: f64, sg: f64, h: f64, depth: f64) -> [Vec3; 3] {
        let f = &self.axis;
        let a = th + sg * self.turn() * h;
        let radial = f.x * a.dcos() + f.y * a.dsin();
        let around = f.z.cross(radial);
        let r = self.r(h);
        let o = f.origin + f.z * h + radial * r;
        let up = f.z + radial * self.slope;
        let n = (radial - f.z * self.slope).normalized() * self.out;
        let t = (around * (r * sg * self.turn()) + up).normalized();
        let x = t.cross(n).normalized();
        let half = depth + self.lift;
        [o - n * depth, o + x * half + n * self.lift, o - x * half + n * self.lift]
    }
    /// The same section (the one square to the groove, `lift` out) slid along the groove onto
    /// the level plane at height h: every corner of a station at the one height, so none
    /// comes near the face's level ends, nor near the other hand's (at other heights).
    fn station(&self, th: f64, sg: f64, h: f64, depth: f64, lift: f64) -> [Vec3; 3] {
        let f = &self.axis;
        let a = th + sg * self.turn() * h;
        let radial = f.x * a.dcos() + f.y * a.dsin();
        let around = f.z.cross(radial);
        let r = self.r(h);
        let o = f.origin + f.z * h + radial * r;
        let up = f.z + radial * self.slope;
        let n = (radial - f.z * self.slope).normalized() * self.out;
        let t = (around * (r * sg * self.turn()) + up).normalized();
        let x = t.cross(n).normalized();
        let half = depth + lift;
        [o - n * depth, o + x * half + n * lift, o - x * half + n * lift].map(|p| p - t * ((p - o).dot(f.z) / t.dot(f.z)))
    }
    /// One groove from height a to b as a flat-faced solid.
    ///
    /// Its stations (where the straight pieces meet) are level and sit at the same heights
    /// on every groove of a hand, `k` to a crossing step, placed clear of each other, of the
    /// face's ends and of the diamond's corners (`placing`), so every crossing is built
    /// alike (a station whose corners come within a hundredth of the body's other faces,
    /// `clear`, moves a little). The second hand's ends past the face (where every groove of a hand ends alike)
    /// reach a little further, and its top stands a little higher, so no face of one hand
    /// lies in one of the other's.
    fn groove(&self, th: f64, sg: f64, a: f64, b: f64, depth: f64, clear: &dyn Fn(Vec3) -> bool, name: &str) -> Result<Body, String> {
        let second = sg < 0.0;
        let lift = if second { self.lift2 } else { self.lift };
        let o = self.origin();
        let step = self.cross() / self.k as f64;
        let shift = if second { self.place.2 } else { self.place.1 };
        let (a, b) = if second { (if a < self.ha - 1e-9 { a - 0.37 * step } else { a }, if b > self.hb + 1e-9 { b + 0.37 * step } else { b }) } else { (a, b) };
        let mut hs = vec![a];
        let first = (((a - o) / step - shift).ceil()) as i64;
        let mut j = first;
        loop {
            let h = o + (j as f64 + shift) * step;
            if h >= b - 0.3 * step {
                break;
            }
            if h > a + 0.3 * step {
                hs.push(h);
            }
            j += 1;
        }
        hs.push(b);
        let m = hs.len() - 1;
        let mut pts = Vec::with_capacity(3 * (m + 1));
        for (i, &h) in hs.iter().enumerate() {
            // A station whose corners come too near the body's other faces moves a little
            // along the groove (this groove only).
            let inner = i > 0 && i < m;
            let tries: &[f64] = if inner { &[0.0, 0.2, -0.2, 0.35, -0.35] } else { &[0.0] };
            let pick = tries.iter().map(|&t| self.station(th, sg, h + t * step, depth, lift)).find(|q| q.iter().all(|&p| clear(p)));
            pts.extend(pick.unwrap_or_else(|| self.station(th, sg, h, depth, lift)));
        }
        let mut faces: Vec<(Vec<usize>, &str)> = Vec::with_capacity(6 * m + 2);
        for j in 0..m {
            for (p, q, role) in [(0, 1, "flank"), (1, 2, "top"), (2, 0, "flank")] {
                let (p0, q0, p1, q1) = (3 * j + p, 3 * j + q, 3 * j + 3 + p, 3 * j + 3 + q);
                faces.push((vec![p0, q0, q1], role));
                faces.push((vec![p0, q1, p1], role));
            }
        }
        faces.push((vec![0, 2, 1], "start"));
        faces.push((vec![3 * m, 3 * m + 1, 3 * m + 2], "end"));
        // Counter-clockwise from outside: by the sign of the volume they enclose.
        let vol: f64 = faces.iter().map(|(f, _)| pts[f[0]].dot(pts[f[1]].cross(pts[f[2]]))).sum();
        if vol < 0.0 {
            for (f, _) in &mut faces {
                f.reverse();
            }
        }
        ploceus_kernel::polyhedron::polyhedron(&pts, &faces, name).map_err(|e| e.message)
    }

    /// Both hands' sets of grooves (each clipped to the face as straight grooves are), how
    /// many grooves, how many ends stopped short, and the digest's words.
    #[allow(clippy::type_complexity)]
    fn sets(&self, under: &dyn Fn(&Frame, f64) -> bool, standing: &dyn Fn(&Frame, Vec3, f64, f64, f64) -> bool, clear: &dyn Fn(Vec3) -> bool, geom: &FaceGeom, name: &str, span: Span) -> R<(Vec<Body>, usize, usize, String)> {
        let kernel = |m: String| Fail::D(Diag::error("E0664", m, span));
        let (r0, r1) = (self.r(self.ha), self.r(self.hb));
        let perp = |r: f64| TAU * r * self.angle_at(r).dcos();
        let n = self.n;
        // The second hand turned half a groove further at the face's lower end, then on to
        // put the crossings at `origin`.
        let phase = (self.origin() / self.cross()).rem_euclid(1.0);
        // The second hand's roots a hair deeper, so the two sets' root lines pass each other
        // instead of meeting at points.
        let deeper = (0.02 * self.depth).max(0.02);
        // Lengths along a groove at the middle radius per unit height (for clipping).
        let rm = 0.5 * (r0 + r1);
        let ds = (self.gl() * self.gl() + (rm * self.turn()).powi(2)).sqrt();
        let w = self.depth + self.lift2;
        let (mut sets, mut count, mut stopped) = (Vec::new(), 0, 0);
        for (k, sg) in [1.0, -1.0].into_iter().enumerate() {
            let depth = if k == 0 { self.depth } else { self.depth + deeper };
            let mut set = Body::default();
            let mut lines = 0;
            for i in 0..n {
                let th = TAU * (i as f64 + if k == 1 { phase } else { 0.0 }) / n as f64;
                // The surface frame on the groove's centre line, y along it.
                let at = |s: f64| {
                    let h = s / ds;
                    let [root, c1, c2] = self.section(th, sg, h, 0.0);
                    let _ = root;
                    let o = (c1 + c2) * 0.5;
                    let f = geom.nearest(o);
                    let x = (c1 - c2).normalized();
                    Frame { origin: f.origin, x, y: f.z.cross(x), z: f.z }
                };
                let (pieces, n_stop) = clip_runs((self.ha - self.run / ds) * ds, (self.hb + self.run / ds) * ds, &|s| under(&at(s), w), &|s, d, r| standing(&at(s), at(s).y * d, w, self.lift, r), self.run);
                stopped += n_stop;
                lines += !pieces.is_empty() as usize;
                for (a, b) in pieces {
                    let mut g = self.groove(th, sg, a / ds, b / ds, depth, clear, name).map_err(kernel)?;
                    for face in &mut g.faces {
                        face.tag.instance = (count + i) as u32 + 1;
                    }
                    ploceus_kernel::text::append(&mut set, &g);
                }
            }
            if lines == 0 {
                return Err(Fail::D(err("no groove fits on the face: something stands up from it everywhere along it", span).fix("make `pitch` and `depth` smaller, or knurl a face with nothing standing on it")));
            }
            count += lines;
            sets.push(set);
        }
        let deg = |a: f64| trim((a.to_degrees() * 10.0).round() / 10.0);
        let mm = |x: f64| trim((x * 100.0).round() / 100.0);
        let rm = 0.5 * (r0 + r1);
        let nudged = if (self.angle_at(rm) - self.angle).abs() > 0.05f64.to_radians() {
            format!(" (from {} deg, so the crossings fall clear of the face's ends)", deg(self.angle))
        } else {
            String::new()
        };
        let cone = if self.slope.abs() > 1e-9 {
            format!("{nudged}; on the cone the pitch runs {} to {} mm and the angle {} to {} deg from end to end (constant lead, {n} grooves each way)", mm(perp(r0) / n as f64), mm(perp(r1) / n as f64), deg(self.angle_at(r0)), deg(self.angle_at(r1)))
        } else {
            format!("{nudged}, {n} each way, {} mm apart", mm(perp(r0) / n as f64))
        };
        Ok((sets, count, stopped, format!("{cone}; the second set {} mm deeper so their roots cross cleanly", mm(deeper))))
    }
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
    use ploceus_kernel::uvpoly::{FacePoly, face_loops, point_on_face};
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
            let fp = c.entry(i).or_insert_with(|| FacePoly::new(&face_loops(b, ploceus_kernel::FaceId(i as u32)), s));
            if point_on_face(s, fp, p, 1e-4) {
                return true;
            }
        }
        false
    }
}
