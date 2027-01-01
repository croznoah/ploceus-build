//! Sculpting by intent: `bend`, `twist`, `bulge` and `pinch` applied to the whole part as it
//! is so far, written as their own feature line (`curl = bend(90 deg, toward: +z, r: 6)`).
//! The kernel carries every face over exactly where it can (moved, or onto a known surface:
//! a bent layer is a cylinder) and fits the rest within 2e-7 mm (`ploceus_kernel::deform`).

use crate::expr::{Args, R, as_len};
use crate::freeform::Spec;
use crate::value::{Shape, ShapeKind, Value};
use crate::{Fail, FeatInfo, Inst, PartModel};
use ploceus_geom::{Frame, Vec3};
use ploceus_kernel::Body;
use ploceus_kernel::deform::{Bend, Bulge, DeformReport, FIT_TOL, Twist, Warp, deform};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::{Dim, trim};
use std::sync::Arc;

/// Functions this module evaluates.
pub const NAMES: &[&str] = &["bend", "twist", "bulge", "pinch"];

#[derive(Clone, Debug)]
pub enum SculptSpec {
    /// Curl the part through `angle` (rad) toward `toward`, round an inside radius `r`,
    /// starting `at` a coordinate along `along` (centred on the part when not given).
    Bend { angle: f64, along: Option<Vec3>, toward: Option<Vec3>, r: Option<f64>, at: Option<f64> },
    /// Turn the part about its middle line along `along` by `angle` between `from` and `to`.
    Twist { angle: f64, along: Option<Vec3>, from: Option<f64>, to: Option<f64> },
    /// Swell (`amount` > 0) or narrow (< 0) the part about its middle line along `along`,
    /// most half way between `from` and `to`.
    Swell { amount: f64, along: Option<Vec3>, from: Option<f64>, to: Option<f64> },
}

fn err(msg: impl Into<String>, span: Span) -> Diag {
    Diag::error("E0660", msg, span)
}

fn example(n: &str) -> &'static str {
    match n {
        "bend" => "e.g. `curl = bend(90 deg, toward: +z, r: 5)` (or with `along: +x`, `at: 30`)",
        "twist" => "e.g. `turn = twist(90 deg, along: +z)` (or between `from: 10, to: 50`)",
        "bulge" => "e.g. `belly = bulge(3, along: +z)`: 3 mm fatter half way up",
        _ => "e.g. `waist = pinch(3, along: +z)`: 3 mm thinner half way up",
    }
}

fn dir(v: &Value) -> Option<Vec3> {
    let Value::Dir(d) = v else { return None };
    let sign = if d.starts_with('-') { -1.0 } else { 1.0 };
    Some(match d.trim_start_matches(['+', '-']) {
        "x" => Vec3::X * sign,
        "y" => Vec3::Y * sign,
        _ => Vec3::Z * sign,
    })
}

fn angle_arg(a: &mut Args, n: &str, s: Span) -> R<f64> {
    match a.take(Some("angle"), Some(0)) {
        Some((Value::Num(x, None), _)) => Ok(x.to_radians()),
        Some((Value::Num(x, Some(d)), _)) if d == Dim::ANGLE => Ok(x),
        Some((v, vs)) => Err(Fail::D(err(format!("`{n}` takes an angle first, got {}", v.describe()), vs).fix(match &v {
            // `twist(turn deg)`: a unit goes after a number, not a name.
            Value::Words(w) if w.last().is_some_and(|u| u == "deg" || u == "rad") => format!("a plain number is read in degrees: `{n}({}, …)`; a unit goes only after a number, `{n}(30 deg, …)`", w[..w.len() - 1].join(" ")),
            _ => example(n).to_string(),
        }))),
        None => Err(Fail::D(err(format!("`{n}` needs an angle"), s).fix(example(n)))),
    }
}

fn dir_arg(a: &mut Args, key: &str, n: &str) -> R<Option<Vec3>> {
    match a.take(Some(key), None) {
        None => Ok(None),
        Some((v, vs)) => match dir(&v) {
            Some(d) => Ok(Some(d)),
            None => Err(Fail::D(err(format!("`{key}` is a direction like +x or -z, got {}", v.describe()), vs).fix(example(n)))),
        },
    }
}

/// A coordinate along the sculpt's axis: a length, or a point given by one coordinate.
fn pos_arg(a: &mut Args, key: &str, n: &str) -> R<Option<f64>> {
    match a.take(Some(key), None) {
        None => Ok(None),
        Some((Value::Record(fs), vs)) => {
            if fs.len() != 1 {
                return Err(Fail::D(err(format!("`{key}` is one coordinate along the part, like 30 or {{x: 30}}"), vs).fix(example(n))));
            }
            as_len(&fs[0].1, vs).map(Some)
        }
        Some((v, vs)) => as_len(&v, vs).map(Some),
    }
}

/// Evaluate a call to one of `NAMES`: what to do, applied when its feature line is built.
pub(crate) fn call(n: &str, a: &mut Args, s: Span) -> R<Value> {
    let spec = match n {
        "bend" => {
            let angle = angle_arg(a, n, s)?;
            let along = dir_arg(a, "along", n)?;
            let toward = dir_arg(a, "toward", n)?;
            let r = a.len("r", None)?;
            let at = pos_arg(a, "at", n)?;
            a.finish(&["angle", "along", "toward", "r", "at"])?;
            if !(angle.abs() < 2.0 * std::f64::consts::PI) {
                return Err(Fail::D(err(format!("a bend turns less than 360 degrees (got {})", trim(angle.to_degrees())), s).fix(example(n))));
            }
            if r.is_some_and(|r| r <= 0.0) {
                return Err(Fail::D(err("the inside radius `r` must be positive: a bend with no radius tears the part", s).fix("e.g. r: 3 (about the part's thickness or more)")));
            }
            SculptSpec::Bend { angle, along, toward, r, at }
        }
        "twist" => {
            let angle = angle_arg(a, n, s)?;
            let along = dir_arg(a, "along", n)?;
            let from = pos_arg(a, "from", n)?;
            let to = pos_arg(a, "to", n)?;
            a.finish(&["angle", "along", "from", "to"])?;
            SculptSpec::Twist { angle, along, from, to }
        }
        _ => {
            let amount = a.req_len("amount", Some(0))?;
            let along = dir_arg(a, "along", n)?;
            let from = pos_arg(a, "from", n)?;
            let to = pos_arg(a, "to", n)?;
            a.finish(&["amount", "along", "from", "to"])?;
            if !(amount > 0.0) {
                return Err(Fail::D(err(format!("`{n}` takes how far the sides move, a positive length (got {})", trim(amount)), s).fix(example(n))));
            }
            SculptSpec::Swell { amount: if n == "pinch" { -amount } else { amount }, along, from, to }
        }
    };
    let desc = describe(n, &spec);
    Ok(Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Sculpt(Arc::new(spec)))), h: None, desc, was: None })))
}

fn dname(d: Vec3) -> String {
    let (k, c) = if d.x.abs() > 0.5 { ("x", d.x) } else if d.y.abs() > 0.5 { ("y", d.y) } else { ("z", d.z) };
    format!("{}{k}", if c < 0.0 { "-" } else { "+" })
}

fn describe(n: &str, s: &SculptSpec) -> String {
    match s {
        SculptSpec::Bend { angle, .. } => format!("bend {} deg", trim((angle.to_degrees() * 100.0).round() / 100.0)),
        SculptSpec::Twist { angle, .. } => format!("twist {} deg", trim((angle.to_degrees() * 100.0).round() / 100.0)),
        SculptSpec::Swell { amount, .. } => format!("{n} {}", trim(amount.abs())),
    }
}

/// Is this shape a sculpt (a whole-part operation, not a shape to place)?
pub(crate) fn spec(sh: &Shape) -> Option<&SculptSpec> {
    match &sh.kind {
        ShapeKind::Freeform(f) => match f.as_ref() {
            Spec::Sculpt(s) => Some(s),
            _ => None,
        },
        _ => None,
    }
}

/// Points spread over the body, for its extent along and across an axis.
fn samples(b: &Body) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = b.vertices.iter().map(|v| v.point).collect();
    for e in &b.edges {
        for k in 1..16 {
            out.push(e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 16.0));
        }
    }
    out
}

/// Points over the body's edges and faces, closely spaced: for the extent of the material in
/// a slab across it.
fn dense_samples(b: &Body) -> Vec<Vec3> {
    use ploceus_kernel::uvpoly::{contain_cache, face_loops, loops_contain_cached};
    let mut out: Vec<Vec3> = b.vertices.iter().map(|v| v.point).collect();
    for e in &b.edges {
        for k in 1..64 {
            out.push(e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 64.0));
        }
    }
    for fi in 0..b.faces.len() {
        let f = ploceus_kernel::FaceId(fi as u32);
        let s = b.surface_of(f);
        let loops = face_loops(b, f);
        let uvs: Vec<ploceus_geom::Vec2> = loops.iter().flat_map(ploceus_kernel::uvpoly::sample_loop).collect();
        let (mut lo, mut hi) = (ploceus_geom::v2(f64::INFINITY, f64::INFINITY), ploceus_geom::v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
        for uv in &uvs {
            lo = ploceus_geom::v2(lo.x.min(uv.x), lo.y.min(uv.y));
            hi = ploceus_geom::v2(hi.x.max(uv.x), hi.y.max(uv.y));
        }
        if !(hi.x >= lo.x && hi.y >= lo.y) {
            continue;
        }
        let cache = contain_cache(&loops);
        for i in 0..=24 {
            for j in 0..=24 {
                let uv = ploceus_geom::v2(lo.x + (hi.x - lo.x) * i as f64 / 24.0, lo.y + (hi.y - lo.y) * j as f64 / 24.0);
                if loops_contain_cached(&loops, &cache, uv) == Some(true) {
                    out.push(s.eval(uv.x, uv.y));
                }
            }
        }
    }
    out
}

/// The longest way across the body's box.
fn longest(lo: Vec3, hi: Vec3) -> Vec3 {
    let d = hi - lo;
    if d.x >= d.y && d.x >= d.z { Vec3::X } else if d.y >= d.z { Vec3::Y } else { Vec3::Z }
}

/// Apply the sculpt to the part's body. Returns the digest summary.
pub(crate) fn apply(pm: &mut PartModel, name: &str, spec: &SculptSpec, span: Span) -> R<String> {
    let n = match spec {
        SculptSpec::Bend { .. } => "bend",
        SculptSpec::Twist { .. } => "twist",
        SculptSpec::Swell { amount, .. } if *amount > 0.0 => "bulge",
        SculptSpec::Swell { .. } => "pinch",
    };
    let Some(body) = pm.body.as_ref() else {
        return Err(Fail::D(err(format!("there is no body to {n} yet"), span).fix(format!("`{n}` changes the part as it is so far: write it after the features it should change"))));
    };
    let (lo, hi) = body.bounds().ok_or_else(|| Fail::D(err(format!("there is no body to {n} yet"), span)))?;
    // A param may run down to nothing: the part stays as it is.
    if let SculptSpec::Twist { angle, .. } | SculptSpec::Bend { angle, .. } = *spec
        && angle.abs() < 1e-9
    {
        let centroid = ploceus_kernel::mass_props(body).centroid;
        pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces: Vec::new(), centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z), extent: None }], drawn: None });
        return Ok(format!("{n} 0 deg: the part stays as it is"));
    }
    let pts = samples(body);
    let extent = |d: Vec3| pts.iter().map(|p| p.dot(d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    let mid = (lo + hi) * 0.5;
    // A coordinate along `d` (written as a world coordinate) as a distance along d.
    let along_of = |c: f64, d: Vec3| c * (d.x + d.y + d.z);
    let warp: Box<dyn Warp>;
    let what: String;
    match *spec {
        SculptSpec::Bend { angle, along, toward, r, at } => {
            let along = along.unwrap_or_else(|| longest(lo, hi));
            let toward = match toward {
                Some(t) => t,
                None if along.z.abs() < 0.5 => Vec3::Z,
                None => return Err(Fail::D(err("which way does it bend? the part runs along z, so give `toward`", span).fix("add `toward: +x` (or -x, +y, -y): the side the bend curls to"))),
            };
            if along.dot(toward).abs() > 1e-9 {
                return Err(Fail::D(err(format!("`toward` ({}) runs along the part (`along` {}): a bend curls to one side of it", dname(toward), dname(along)), span).fix("pick a direction across the part, e.g. `toward: +z` for a part along x")));
            }
            // A negative angle bends the other way.
            let (angle, toward) = if angle < 0.0 { (-angle, -toward) } else { (angle, toward) };
            // The thickness is that of the material the bend curls (not of the whole part:
            // an end bent up before stands well clear of a second bend's layers).
            let (s0, s1) = extent(along);
            let dense = dense_samples(body);
            let mut nn = extent(toward);
            let mut geometry = (0.0, 0.0, 0.0, 0.0);
            for _ in 0..3 {
                let t = nn.1 - nn.0;
                let r_in = r.unwrap_or(t.max(1.0));
                // The middle layer keeps its length; the inside is the side the bend curls to.
                let radius = r_in + t / 2.0;
                let len = radius * angle;
                let start_s = match at {
                    Some(c) => along_of(c, along),
                    None => (s0 + s1) / 2.0 - len / 2.0,
                };
                geometry = (r_in, radius, len, start_s);
                let zone = dense.iter().filter(|p| {
                    let s = p.dot(along);
                    s >= start_s - 1e-9 && s <= start_s + len + 1e-9
                });
                let z = zone.map(|p| p.dot(toward)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
                if !(z.1 > z.0) || (z.0 - nn.0).abs() + (z.1 - nn.1).abs() < 1e-9 {
                    break;
                }
                nn = z;
            }
            let (n0, n1) = nn;
            let (r_in, radius, len, start_s) = geometry;
            if start_s + 1e-9 >= s1 || start_s + len <= s0 + 1e-9 {
                return Err(Fail::D(err(format!("the bend starts at {} along {}, past the part (it runs {} to {})", trim(start_s), dname(along), trim(s0), trim(s1)), span).fix(format!("give `at:` between {} and {}", trim(s0.min(s1)), trim(s1.max(s0))))));
            }
            let cross = mid - along * mid.dot(along) - toward * mid.dot(toward);
            let start = cross + along * start_s + toward * ((n0 + n1) / 2.0);
            warp = Box::new(Bend { along, toward, start, radius, angle });
            let rest = (s1 - start_s - len).max(0.0);
            what = format!(
                "bend {} deg toward {} round inside r {} ({} long, from {} along {}{})",
                trim((angle.to_degrees() * 100.0).round() / 100.0),
                dname(toward),
                trim((r_in * 100.0).round() / 100.0),
                trim((len * 100.0).round() / 100.0),
                trim((along_of(start_s, along) * 100.0).round() / 100.0),
                dname(along),
                if rest > 0.0 { format!("; {} straight after it", trim((rest * 100.0).round() / 100.0)) } else { String::new() }
            );
        }
        SculptSpec::Twist { angle, along, from, to } => {
            let along = along.unwrap_or_else(|| longest(lo, hi));
            let (s0, s1) = extent(along);
            let (a, b) = range(from, to, along, s0, s1, along_of, span, "twist")?;
            let centre = mid - along * mid.dot(along);
            warp = Box::new(Twist { centre, along, s0: a, s1: b, angle });
            let (wa, wb) = (along_of(a, along), along_of(b, along));
            what = format!("twist {} deg about the part's middle along {} (from {} to {})", trim((angle.to_degrees() * 100.0).round() / 100.0), dname(along), trim(wa.min(wb)), trim(wa.max(wb)));
        }
        SculptSpec::Swell { amount, along, from, to } => {
            let along = along.unwrap_or_else(|| longest(lo, hi));
            let (s0, s1) = extent(along);
            let (a, b) = range(from, to, along, s0, s1, along_of, span, n)?;
            let centre = mid - along * mid.dot(along);
            // How far the part reaches from its middle line, in the swelling.
            let reach = pts
                .iter()
                .filter(|p| {
                    let s = p.dot(along);
                    s >= a - 1e-9 && s <= b + 1e-9
                })
                .map(|p| {
                    let d = *p - centre;
                    (d - along * d.dot(along)).length()
                })
                .fold(0.0, f64::max);
            if reach < 1e-6 {
                return Err(Fail::D(err(format!("the part has no width about its middle line along {} there", dname(along)), span)));
            }
            if amount < 0.0 && -amount >= 0.8 * reach {
                return Err(Fail::D(
                    Diag::error("E0661", format!("pinching {} would squeeze the part to almost nothing: it reaches {} from its middle line along {}", trim(-amount), trim((reach * 100.0).round() / 100.0), dname(along)), span)
                        .fix(format!("pinch at most {} (80% of that)", trim((0.8 * reach * 10.0).floor() / 10.0))),
                ));
            }
            warp = Box::new(Bulge { centre, along, s0: a, s1: b, amount, reach });
            what = format!(
                "{n} {}: sides {} by up to {} half way from {} to {} along {}",
                trim(amount.abs()),
                if amount > 0.0 { "out" } else { "in" },
                trim(amount.abs()),
                trim(along_of(a, along).min(along_of(b, along))),
                trim(along_of(a, along).max(along_of(b, along))),
                dname(along)
            );
        }
    }
    let (new_body, rep) = deform(body, warp.as_ref(), FIT_TOL).map_err(|e| {
        let code = if e.is(ploceus_kernel::FaultKind::Folds) { "E0661" } else { "E0662" };
        let d = crate::part::with_fault(Diag::error(code, format!("`{name}` could not {n} the part: {}", e.message), span), &e);
        Fail::D(match e.hint {
            Some(h) => d.fix(h),
            None => d,
        })
    })?;
    let mp = ploceus_kernel::mass_props(&new_body);
    pm.last_volume = Some(mp.volume);
    pm.last_extent = new_body.bounds();
    pm.body = Some(new_body);
    carry_feats(pm, warp.as_ref());
    pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces: Vec::new(), centroid: mp.centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z), extent: None }], drawn: None });
    Ok(format!("{what}; {}", exactness(&rep)))
}

/// `from` and `to` along the axis (world coordinates), in order, inside the part.
#[allow(clippy::too_many_arguments)]
fn range(from: Option<f64>, to: Option<f64>, along: Vec3, s0: f64, s1: f64, along_of: impl Fn(f64, Vec3) -> f64, span: Span, n: &str) -> R<(f64, f64)> {
    let a = from.map_or(s0, |c| along_of(c, along));
    let b = to.map_or(s1, |c| along_of(c, along));
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    if b - a < 1e-6 || b <= s0 + 1e-9 || a >= s1 - 1e-9 {
        return Err(Fail::D(err(format!("`{n}` from {} to {} along {} misses the part (it runs {} to {})", trim(a), trim(b), dname(along), trim(s0), trim(s1)), span).fix(format!("give `from:` and `to:` between {} and {}", trim(s0), trim(s1)))));
    }
    Ok((a.max(s0), b.min(s1)))
}

/// What the kernel did, for the digest: how many faces are exact, how many fitted and how close.
pub(crate) fn exactness(rep: &DeformReport) -> String {
    if rep.fitted_faces == 0 {
        format!("all {} faces exact", rep.exact_faces)
    } else {
        format!("{} faces exact, {} fitted within {:.0e} mm", rep.exact_faces, rep.fitted_faces, rep.max_error.max(1e-9))
    }
}

/// Earlier features' frames, points and faces moved with the part, so placements on them
/// (`at posts`, `on lid.top`) still land where the features now are.
fn carry_feats(pm: &mut PartModel, w: &dyn Warp) {
    let map = |p: Vec3| w.map(w.zone(p), p);
    let dmap = |p: Vec3, d: Vec3| {
        let h = 1e-4;
        let z = w.zone(p);
        let q = (w.map(z, p + d * h) - w.map(z, p - d * h)) * (0.5 / h);
        q.try_normalized().unwrap_or(d)
    };
    let frame = |f: &Frame| {
        let z = dmap(f.origin, f.z);
        let x0 = dmap(f.origin, f.x);
        let x = (x0 - z * x0.dot(z)).try_normalized().unwrap_or(f.x);
        Frame { origin: map(f.origin), x, y: z.cross(x), z }
    };
    let body = pm.body.as_ref();
    for fi in &mut pm.feats {
        for i in &mut fi.instances {
            i.frame = frame(&i.frame);
            i.centroid = map(i.centroid);
            i.entry = (map(i.entry.0), dmap(i.entry.0, i.entry.1));
            for (role, fp) in &mut i.faces {
                let Some(place) = fp else { continue };
                place.frame = frame(&place.frame);
                // A flat face the sculpt bent into pieces on different planes (a strap's
                // bottom, flat, curved and flat again): its place is now its largest flat
                // piece, not where its old middle went.
                let Some(b) = body else { continue };
                let tag = ploceus_kernel::Tag { feature: fi.name.clone(), role: role.clone(), instance: i.number };
                let flat: Vec<ploceus_kernel::FacePlace> = (0..b.faces.len())
                    .filter(|&k| b.faces[k].tag == tag || b.faces[k].merged.contains(&tag))
                    .filter_map(|k| ploceus_kernel::face_place(b, ploceus_kernel::FaceId(k as u32)))
                    .collect();
                let n = place.frame.z;
                let same = |q: &ploceus_kernel::FacePlace| q.frame.z.dot(n) > 1.0 - 1e-9 && n.dot(q.frame.origin - place.frame.origin).abs() < 1e-6;
                if flat.iter().all(same) {
                    continue;
                }
                *fp = flat.into_iter().max_by(|a, b| a.area.total_cmp(&b.area));
            }
        }
    }
}
