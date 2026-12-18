//! Free-form shapes: sweeps along paths, lofts between outlines, closed spline outlines and
//! ISO metric threads. Each is built in its own frame (z = 0 on the face it stands on, +z out
//! of it) and then placed like a component.

use crate::expr::{Args, R, as_len};
use crate::value::{Shape, ShapeKind, Value};
use crate::Fail;
use panda_geom::{Frame, Vec3, v2, v3};
use panda_kernel::sweep::{COARSE_PITCH, Path, SweepNames, thread_minor};
use panda_kernel::{Body, ExtrudeNames, Profile};
use panda_lang::Diag;
use panda_lang::diag::Span;
use panda_lang::units::{Dim, trim};
use std::f64::consts::TAU;
use std::sync::Arc;

/// How close a modelled thread's faces keep to the exact screw surface (mm): far inside
/// any printer's or machine's reach, and much lighter to build than the kernel's 1e-7.
const THREAD_TOL: f64 = 1e-6;

/// Functions this module evaluates.
pub const NAMES: &[&str] = &["sweep", "loft", "spline", "path", "arc", "helix", "thread", "rect"];

#[derive(Clone, Debug)]
pub enum PathSpec {
    /// Straight lines with rounded corners (radius per point).
    Poly { pts: Vec<Vec3>, radii: Vec<f64> },
    /// The smooth curve through the points.
    Smooth { pts: Vec<Vec3> },
    /// From the feature's origin straight out of the face, bending toward +x.
    Arc { r: f64, angle: f64 },
    /// Round the feature's axis, starting on +x.
    Helix { r: f64, pitch: f64, turns: f64 },
}

#[derive(Clone, Debug)]
pub enum Spec {
    Path(PathSpec),
    Sweep { profile: Profile, path: PathSpec },
    Loft { sections: Vec<(Profile, f64)>, smooth: bool },
    Thread { d: f64, pitch: f64, len: f64, real: bool, size: String },
}

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Fail {
    Fail::D(Diag::error(code, msg, span))
}

fn nums(v: &Value, s: Span) -> R<Vec<f64>> {
    match v {
        Value::List(xs) => xs.iter().map(|x| as_len(x, s)).collect(),
        Value::Record(fs) => fs.iter().map(|(_, x)| as_len(x, s)).collect(),
        Value::Point(p) => Ok(vec![p.x, p.y, p.z]),
        other => Err(err("E0570", format!("expected a point like [x, y, z], got {}", other.describe()), s)),
    }
}

/// The points given one by one or as one list.
fn point_list(a: &mut Args) -> Vec<(Value, Span)> {
    let items: Vec<(Value, Span)> = a.pos.drain(..).flatten().collect();
    match items.as_slice() {
        [(Value::List(xs), sp)] if xs.iter().all(|x| matches!(x, Value::List(_))) => xs.iter().map(|x| (x.clone(), *sp)).collect(),
        _ => items,
    }
}

fn angle(v: &Value, s: Span) -> R<f64> {
    match v {
        Value::Num(x, None) => Ok(x.to_radians()),
        Value::Num(x, Some(d)) if *d == Dim::ANGLE => Ok(*x),
        other => Err(err("E0323", format!("expected an angle, got {}", other.describe()), s)),
    }
}

fn outline(v: &Value, s: Span, what: &str) -> R<(Profile, String)> {
    match v {
        Value::Shape(sh) => match &sh.kind {
            ShapeKind::Prism(p) => Ok((p.clone(), sh.desc.split(" h").next().unwrap_or("").to_string())),
            _ => Err(err("E0571", format!("{what} takes an outline (circle(d: …), rect(w, d), polygon(…), spline(…), or a flat shape like slot or hex), got {}", sh.desc), s)),
        },
        other => Err(Fail::D(
            Diag::error("E0571", format!("{what} takes an outline, got {}", other.describe()), s).fix("e.g. circle(d: 6), rect(10, 4), polygon([0, 0], [8, 0], [0, 5]) or spline([0, 0], [10, 2], [6, 9])"),
        )),
    }
}

fn path_of(v: &Value, s: Span) -> R<PathSpec> {
    match v {
        Value::Shape(sh) => match &sh.kind {
            ShapeKind::Freeform(f) => match &**f {
                Spec::Path(p) => Ok(p.clone()),
                _ => Err(err("E0572", format!("`sweep` runs along a path, got {}", sh.desc), s)),
            },
            _ => Err(err("E0572", format!("`sweep` runs along a path, got {}", sh.desc), s)),
        },
        other => Err(Fail::D(
            Diag::error("E0572", format!("`sweep` runs along a path, got {}", other.describe()), s)
                .fix("give a path: path([0, 0, 0], [0, 0, 30], [20, 0, 30], r: 8), spline([…], […], […]) with 3D points, arc(r: 20, angle: 90) or helix(d: 20, pitch: 5, turns: 4)"),
        )),
    }
}

fn path_desc(p: &PathSpec) -> String {
    match p {
        PathSpec::Poly { pts, .. } => format!("path of {} points", pts.len()),
        PathSpec::Smooth { pts } => format!("spline path through {} points", pts.len()),
        PathSpec::Arc { r, angle } => format!("arc r{} {}°", trim(*r), trim(angle.to_degrees())),
        PathSpec::Helix { r, pitch, turns } => format!("helix d{} pitch {} x{} turns", trim(2.0 * r), trim(*pitch), trim(*turns)),
    }
}

fn freeform(spec: Spec, h: Option<f64>, desc: String) -> Value {
    Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(spec)), h, desc }))
}

/// Evaluate a call to one of `NAMES`.
pub(crate) fn call(n: &str, a: &mut Args, s: Span) -> R<Value> {
    Ok(match n {
        "rect" => {
            let w = a.req_len("w", Some(0))?;
            let d = a.req_len("d", Some(1))?;
            let r = a.len("r", None)?.unwrap_or(0.0);
            let h = a.len("h", None)?;
            a.finish(&["w", "d", "r", "h", "depth"])?;
            if !(w > 0.0 && d > 0.0) {
                return Err(err("E0324", "a rectangle needs a positive width and depth", s));
            }
            if 2.0 * r > w.min(d) + 1e-9 {
                return Err(err("E0325", format!("corner radius {} is more than half the smaller side ({})", trim(r), trim(w.min(d))), s));
            }
            Value::Shape(Box::new(Shape { kind: ShapeKind::Prism(Profile::rounded_rect(w, d, r)), h, desc: format!("rect {}x{}{}", trim(w), trim(d), if r > 0.0 { format!(" r{}", trim(r)) } else { String::new() }) }))
        }
        "spline" => {
            let h = a.len("h", None)?;
            let items = point_list(a);
            a.finish(&["h", "depth"])?;
            let pts: Vec<Vec<f64>> = items.iter().map(|(v, sp)| nums(v, *sp)).collect::<R<_>>()?;
            if pts.iter().all(|p| p.len() == 3) {
                if h.is_some() {
                    return Err(err("E0573", "a spline through 3D points is a path for `sweep`; it has no height", s));
                }
                let pts: Vec<Vec3> = pts.iter().map(|p| v3(p[0], p[1], p[2])).collect();
                if pts.len() < 2 {
                    return Err(err("E0573", "a spline path needs at least 2 points", s));
                }
                return Ok(freeform(Spec::Path(PathSpec::Smooth { pts: pts.clone() }), None, format!("spline path through {} points", pts.len())));
            }
            if let Some((k, p)) = pts.iter().enumerate().find(|(_, p)| p.len() != 2) {
                return Err(Fail::D(
                    Diag::error("E0573", format!("point {} of the spline has {} numbers", k + 1, p.len()), s).fix("write [x, y] for a closed outline, or [x, y, z] (all of them) for a path"),
                ));
            }
            let p2: Vec<_> = pts.iter().map(|p| v2(p[0], p[1])).collect();
            let lp = panda_kernel::profile::spline_loop(&p2, "side").map_err(|m| Fail::D(Diag::error("E0573", m, s).fix("a closed spline runs smoothly through every point and back to the first")))?;
            let prof = Profile { outer: lp, holes: vec![] };
            Value::Shape(Box::new(Shape { kind: ShapeKind::Prism(prof), h, desc: format!("spline outline through {} points{}", p2.len(), h.map(|h| format!(" h{}", trim(h))).unwrap_or_default()) }))
        }
        "path" => {
            let r_all = a.len("r", None)?.unwrap_or(0.0);
            let smooth = matches!(a.take(Some("smooth"), None), Some((Value::Bool(true), _)));
            let items = point_list(a);
            a.finish(&["r", "smooth"])?;
            let mut pts = Vec::new();
            let mut radii = Vec::new();
            for (k, (v, sp)) in items.iter().enumerate() {
                let p = nums(v, *sp)?;
                match p.as_slice() {
                    [x, y, z] => {
                        pts.push(v3(*x, *y, *z));
                        radii.push(r_all);
                    }
                    [x, y, z, r] => {
                        pts.push(v3(*x, *y, *z));
                        radii.push(*r);
                    }
                    _ => return Err(err("E0574", format!("point {} of the path has {} numbers; write [x, y, z] or [x, y, z, r] (r rounds that corner)", k + 1, p.len()), *sp)),
                }
            }
            if pts.len() < 2 {
                return Err(err("E0574", "a path needs at least 2 points", s));
            }
            let spec = if smooth { PathSpec::Smooth { pts } } else { PathSpec::Poly { pts, radii } };
            let d = path_desc(&spec);
            freeform(Spec::Path(spec), None, d)
        }
        "arc" => {
            let r = a.req_len("r", Some(0))?;
            let ang = match a.take(Some("angle"), Some(1)) {
                Some((v, sp)) => angle(&v, sp)?,
                None => return Err(Fail::D(Diag::error("E0320", "`arc` needs `angle`", s).fix("e.g. arc(r: 20, angle: 90)"))),
            };
            a.finish(&["r", "angle"])?;
            if !(r > 0.0) || !(ang > 0.0 && ang < TAU) {
                return Err(err("E0574", "an arc path needs a positive radius and an angle between 0 and 360", s));
            }
            let spec = PathSpec::Arc { r, angle: ang };
            let d = path_desc(&spec);
            freeform(Spec::Path(spec), None, d)
        }
        "helix" => {
            let d = a.req_len("d", Some(0))?;
            let pitch = a.req_len("pitch", Some(1))?;
            let turns = match a.take(Some("turns"), Some(2)) {
                Some((Value::Num(t, dim), _)) if dim.is_none_or(|d| d == Dim::NONE) => t,
                Some((v, sp)) => return Err(err("E0328", format!("`turns` is a number, got {}", v.describe()), sp)),
                None => return Err(Fail::D(Diag::error("E0320", "`helix` needs `turns`", s).fix("e.g. helix(d: 20, pitch: 5, turns: 4)"))),
            };
            a.finish(&["d", "pitch", "turns"])?;
            if !(d > 0.0 && pitch > 0.0 && turns > 0.0) {
                return Err(err("E0574", "a helix needs a positive diameter, pitch and number of turns", s));
            }
            let spec = PathSpec::Helix { r: d / 2.0, pitch, turns };
            let dd = path_desc(&spec);
            freeform(Spec::Path(spec), None, dd)
        }
        "sweep" => {
            let (ov, os) = a.take(Some("outline"), Some(0)).ok_or_else(|| Fail::D(Diag::error("E0320", "`sweep` needs an outline and a path", s).fix("e.g. sweep(circle(d: 6), path([0, 0, 0], [0, 0, 40], [30, 0, 40], r: 10))")))?;
            let (pv, ps) = a.take(Some("along"), Some(1)).ok_or_else(|| Fail::D(Diag::error("E0320", "`sweep` needs a path to run along", s).fix("e.g. sweep(circle(d: 6), path([0, 0, 0], [0, 0, 40], [30, 0, 40], r: 10))")))?;
            a.finish(&["outline", "along"])?;
            let (profile, od) = outline(&ov, os, "`sweep`")?;
            let path = path_of(&pv, ps)?;
            let d = format!("sweep {od} along {}", path_desc(&path));
            freeform(Spec::Sweep { profile, path }, None, d)
        }
        "loft" => {
            let total = a.len("h", None)?;
            let at = a.take(Some("at"), None);
            let ruled = match a.take(Some("ruled"), None) {
                Some((Value::Bool(b), _)) => Some(b),
                Some((v, sp)) => return Err(err("E0575", format!("`ruled` is true or false, got {}", v.describe()), sp)),
                None => None,
            };
            let items: Vec<(Value, Span)> = a.pos.drain(..).flatten().collect();
            a.finish(&["h", "depth", "at", "ruled"])?;
            if items.len() < 2 {
                return Err(Fail::D(Diag::error("E0575", "a loft needs at least two outlines", s).fix("e.g. loft(rect(40, 40), circle(d: 30), h: 25)")));
            }
            let profiles: Vec<(Profile, String)> = items.iter().map(|(v, sp)| outline(v, *sp, "`loft`")).collect::<R<_>>()?;
            let heights: Vec<f64> = match (at, total) {
                (Some((Value::List(xs), sp)), _) => xs.iter().map(|x| as_len(x, sp)).collect::<R<_>>()?,
                (Some((v, sp)), _) => return Err(err("E0575", format!("`at` is a list of heights, one per outline, got {}", v.describe()), sp)),
                (None, Some(h)) => (0..profiles.len()).map(|k| h * k as f64 / (profiles.len() - 1) as f64).collect(),
                (None, None) => {
                    return Err(Fail::D(Diag::error("E0575", "how tall? a loft needs `h:` (outlines spread evenly) or `at: [0, 10, 30]` (a height per outline)", s)));
                }
            };
            if heights.len() != profiles.len() {
                return Err(err("E0575", format!("`at` gives {} heights for {} outlines", heights.len(), profiles.len()), s));
            }
            if heights.windows(2).any(|w| w[1] <= w[0]) {
                return Err(err("E0575", "loft heights must go up, one per outline in order", s));
            }
            let smooth = !ruled.unwrap_or(profiles.len() == 2);
            let d = format!("loft {} ({}){}", profiles.iter().map(|p| p.1.clone()).collect::<Vec<_>>().join(" to "), if smooth { "smooth" } else { "ruled" }, format!(" h{}", trim(heights[heights.len() - 1] - heights[0])));
            let sections = profiles.into_iter().map(|p| p.0).zip(heights).collect();
            freeform(Spec::Loft { sections, smooth }, None, d)
        }
        "thread" => {
            let (size, d0, p0) = match a.take(None, Some(0)) {
                Some((Value::Words(w), ws)) => {
                    let word = w.first().cloned().unwrap_or_default();
                    // M8 or M8x1 (fine pitch).
                    let (name, fine) = match word.split_once(['x', 'X']) {
                        Some((n, p)) => (n.to_string(), p.parse::<f64>().ok()),
                        None => (word.clone(), None),
                    };
                    let Some(&(_, d, p)) = COARSE_PITCH.iter().find(|(n, ..)| *n == name) else {
                        return Err(Fail::D(Diag::error("E0576", format!("unknown thread `{word}`"), ws).fix(format!("ISO metric sizes: {}; or give d: and pitch:", COARSE_PITCH.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")))));
                    };
                    (word, Some(d), Some(fine.unwrap_or(p)))
                }
                Some((v, vs)) => (String::new(), Some(as_len(&v, vs)?), None),
                None => (String::new(), None, None),
            };
            let d = a.len("d", None)?.or(d0).ok_or_else(|| Fail::D(Diag::error("E0320", "`thread` needs a size", s).fix("e.g. thread(M8, l: 12), or thread(d: 8, pitch: 1.25, l: 12)")))?;
            let pitch = a.len("pitch", None)?.or(p0).ok_or_else(|| Fail::D(Diag::error("E0320", "`thread` needs `pitch:` with `d:`", s).fix("e.g. thread(d: 8, pitch: 1.25, l: 12)")))?;
            let len = a.len("l", Some(1))?.or(a.len("h", None)?);
            let real = match a.take(Some("real"), None) {
                Some((Value::Bool(b), _)) => b,
                Some((v, sp)) => return Err(err("E0576", format!("`real` is true or false, got {}", v.describe()), sp)),
                None => false,
            };
            a.finish(&["d", "pitch", "l", "h", "depth", "real"])?;
            if !(pitch > 0.0 && d > 2.0 * pitch) {
                return Err(err("E0576", format!("a thread of pitch {} needs a diameter over {}", trim(pitch), trim(2.0 * pitch)), s));
            }
            let size = if size.is_empty() { format!("d{} pitch {}", trim(d), trim(pitch)) } else { size };
            let desc = format!("thread {size}{}", if real { " (modelled helix)" } else { " (cosmetic: no helix)" });
            Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Thread { d, pitch, len: len.unwrap_or(0.0), real, size })), h: len, desc }))
        }
        _ => unreachable!(),
    })
}

/// The x of the outline at the start of a path: the face's x when the path leaves the face
/// straight out; otherwise the outline's y points up, out of the face.
fn x_hint(t: Vec3) -> Vec3 {
    if t.z.abs() > 0.9 {
        Vec3::X
    } else {
        let up = Vec3::Z - t * t.z;
        up.normalized().cross(t)
    }
}

fn build_path(p: &PathSpec, reach: f64) -> Result<Path, String> {
    match p {
        PathSpec::Poly { pts, radii } => {
            let t = (pts[1] - pts[0]).normalized();
            Path::polyline(pts, radii, x_hint(t))
        }
        PathSpec::Smooth { pts } => {
            let t = (pts[1] - pts[0]).normalized();
            Path::spline(pts, x_hint(t), reach)
        }
        PathSpec::Arc { r, angle } => Path::arc(v3(*r, 0.0, 0.0), Vec3::Y, Vec3::ZERO, *angle, Vec3::X),
        PathSpec::Helix { r, pitch, turns } => Path::helix(&Frame::WORLD, *r, *pitch, *turns, reach),
    }
}

/// Build a free-form shape in its own frame. `cutting`: it will be cut (a cosmetic thread
/// then cuts the tap hole; a modelled one starts above the face so it breaks out).
pub(crate) fn build(spec: &Spec, h: Option<f64>, feature: &str, cutting: bool, span: Span) -> R<Body> {
    let kernel = |e: panda_kernel::KernelError| {
        let d = Diag::error("E0520", e.message, span);
        Fail::D(match e.hint {
            Some(h) => d.fix(h),
            None => d,
        })
    };
    match spec {
        Spec::Path(_) => Err(Fail::D(Diag::error("E0572", "a path is not a solid by itself", span).fix("sweep an outline along it: sweep(circle(d: 4), path(…))"))),
        Spec::Sweep { profile, path } => {
            let reach = panda_kernel::sweep::reach(profile);
            let p = build_path(path, reach).map_err(|m| {
                Fail::D(Diag::error("E0574", m, span).fix("e.g. path([0, 0, 0], [0, 0, 20], [30, 0, 20], r: 6): corners rounded at radius 6, larger than the outline's reach"))
            })?;
            panda_kernel::sweep(profile, &p, &SweepNames::new(feature)).map_err(kernel)
        }
        Spec::Loft { sections, smooth } => {
            let secs: Vec<(Profile, Frame)> = sections.iter().map(|(p, z)| (p.clone(), Frame::WORLD.offset(v3(0.0, 0.0, *z)))).collect();
            panda_kernel::loft(&secs, *smooth, &SweepNames::new(feature)).map_err(kernel)
        }
        Spec::Thread { d, pitch, len, real, .. } => {
            let len = h.unwrap_or(*len);
            if !(len > 0.0) {
                return Err(Fail::D(Diag::error("E0576", "how long? a thread needs `l:` (or `depth:` for a cut)", span).fix("e.g. thread(M8, l: 12)")));
            }
            // Cutters reach a little above the face, so nothing is left standing on it.
            let lift = if cutting { 0.5 } else { 0.0 };
            if !*real {
                let dia = if cutting { thread_minor(*d, *pitch) } else { *d };
                return panda_kernel::extrude(&Frame::WORLD.offset(v3(0.0, 0.0, -lift)), &Profile::circle(dia / 2.0, "side"), len + lift, &ExtrudeNames::new(feature)).map_err(kernel);
            }
            if len < 2.0 * pitch {
                return Err(err("E0576", format!("a modelled thread needs a length of at least two pitches ({})", trim(2.0 * pitch)), span));
            }
            // An internal thread runs out through the face; an external one stops half a
            // pitch short of each end.
            let ridge = if cutting { (-pitch / 2.0, len - pitch / 2.0) } else { (pitch / 2.0, len - pitch / 2.0) };
            panda_kernel::sweep::thread(&Frame::WORLD, *d, *pitch, (-lift - if cutting { *pitch } else { 0.0 }, len), ridge, THREAD_TOL, feature).map_err(kernel)
        }
    }
}

/// `circle(d: 6)` with no count: a round outline.
pub(crate) fn circle(a: &mut Args, s: Span) -> R<Value> {
    let r = match (a.len("d", None)?, a.len("r", None)?) {
        (Some(d), None) => d / 2.0,
        (None, Some(r)) => r,
        _ => return Err(Fail::D(Diag::error("E0320", "`circle` needs `d` (or `r`), not both", s).fix("e.g. circle(d: 6) for an outline, circle(6, d: 40) for 6 points on a circle"))),
    };
    let h = a.len("h", None)?;
    a.finish(&["d", "r", "h", "depth"])?;
    if !(r > 0.0) {
        return Err(err("E0324", "a circle needs a positive size", s));
    }
    Ok(Value::Shape(Box::new(Shape { kind: ShapeKind::Prism(Profile::circle(r, "side")), h, desc: format!("circle d{}", trim(2.0 * r)) })))
}

/// The tangent of a `draft` angle, for shapes that can take one.
pub(crate) fn draft_taper(v: &Value, s: Span, kind: &ShapeKind, flipped: bool) -> R<f64> {
    let a = match v {
        Value::Num(x, None) => x.to_radians(),
        Value::Num(x, Some(d)) if *d == Dim::ANGLE => *x,
        other => return Err(Fail::D(Diag::error("E0577", format!("`draft` is an angle, got {}", other.describe()), s).fix("e.g. draft 3"))),
    };
    if !(a > 0.0 && a <= 30f64.to_radians()) {
        return Err(Fail::D(Diag::error("E0577", format!("`draft` must be more than 0 and at most 30 degrees (got {})", trim(a.to_degrees())), s).fix("moulding drafts are usually 1 to 5 degrees")));
    }
    if !matches!(kind, ShapeKind::Prism(_)) {
        return Err(Fail::D(Diag::warning("E0907", "only straight-sided shapes (box, cylinder, slot, polygon, hex, rounded_box) take a draft so far", s).fix("leave out `draft`, or build the shape as a loft between two outlines")));
    }
    if flipped {
        return Err(Fail::D(Diag::warning("E0907", "a draft on a shape placed `along` a level direction is not built yet", s).fix("place it on a face instead, or leave out `draft`")));
    }
    Ok(a.tan())
}
