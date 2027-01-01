//! Free-form shapes: sweeps along paths, lofts between outlines, closed spline outlines and
//! ISO metric threads. Each is built in its own frame (z = 0 on the face it stands on, +z out
//! of it) and then placed like a component.

use ploceus_geom::math::Math;
use crate::expr::{Args, R, as_len};
use crate::value::{Shape, ShapeKind, Value};
use crate::Fail;
use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::sweep::{COARSE_PITCH, Path, SweepNames, thread_minor};
use ploceus_kernel::{Body, ExtrudeNames, Profile};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::{Dim, trim};
use std::f64::consts::TAU;
use std::sync::Arc;

/// How close a modelled thread's faces keep to the exact screw surface (mm): far inside
/// any printer's or machine's reach, and much lighter to build than the kernel's 1e-7.
const THREAD_TOL: f64 = 1e-6;

/// Functions this module evaluates.
pub const NAMES: &[&str] = &["sweep", "loft", "spline", "path", "arc", "helix", "thread", "rect", "ellipse", "snap_hook"];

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
    /// `spine`: the path the outlines stand along (their origins' z then the distance along
    /// it), see `ploceus_kernel::loft_along`.
    /// `rail`: a guide curve the outline reaches all along (see `ploceus_kernel::loft_guided`).
    Loft { sections: Vec<(Profile, Vec3)>, smooth: bool, spine: Option<PathSpec>, rail: Option<PathSpec> },
    /// `mates`: the thread of another part it is turned to run in step with (part, feature).
    Thread { d: f64, pitch: f64, len: f64, real: bool, size: String, mates: Option<(usize, String)> },
    /// `spline([x, y], …)` with one or two points: a smooth run inside a `polygon`.
    Run { pts: Vec<ploceus_geom::Vec2> },
    /// `arc([x, y], r: 5, from: 90, to: 270)`: a stretch of a circle inside a `polygon`, as its two
    /// ends and between them the corners of the outline round it, each rounded by `r`; and as it is:
    /// its centre, radius, first angle and turn (radians).
    Bow { pts: Vec<(ploceus_geom::Vec2, f64)>, arc: (ploceus_geom::Vec2, f64, f64, f64) },
    /// `text("…")`: see `crate::text`.
    Text(Arc<crate::text::TextSpec>),
    /// `import("….step")`: see `crate::import`.
    Import(Arc<crate::import::ImportSpec>),
    /// `snap_hook(w: 10, overlap: 0.8)`: a springy arm out of the face it stands on with a
    /// hook at its end, pointing along its frame's +x (`toward`): see `snap_profile`.
    Snap(SnapSpec),
    /// `bend(…)`, `twist(…)`, `bulge(…)`, `pinch(…)`: see `crate::sculpt`.
    Sculpt(Arc<crate::sculpt::SculptSpec>),
    /// `knurl(…)`, `dimples(…)`, `bumps(…)`: see `crate::texture`.
    Texture(Arc<crate::texture::TextureSpec>),
    /// Gears, springs, hinges, flexures, pin joints, nut traps and cores: see `crate::mech`.
    Mech(Arc<crate::mech::MechSpec>),
}

/// A cantilever snap: arm `t` thick, bending over its free length `l` (face to hook), with a
/// hook reaching `overlap` past the arm's front; a lead-in ramp at `lead` degrees to the arm
/// and a holding face at `release` degrees to it (90 holds until the arm is pulled back).
#[derive(Clone, Debug)]
pub struct SnapSpec {
    pub w: f64,
    pub t: f64,
    pub l: f64,
    pub overlap: f64,
    pub lead: f64,
    pub release: f64,
}

/// The largest strain a printed arm takes over and over (PLA about 2 percent; PETG and ABS
/// take a little more).
pub const SNAP_STRAIN: f64 = 0.02;
/// The land at the hook's tip, between the holding face and the ramp, mm.
const SNAP_LAND: f64 = 0.4;

impl SnapSpec {
    /// Bending strain at the root when the hook is pushed back by `overlap`: 1.5 t y / L^2.
    pub fn strain(&self) -> f64 {
        1.5 * self.t * self.overlap / (self.l * self.l)
    }
    /// The shortest free length that keeps the strain within `SNAP_STRAIN`.
    pub fn min_len(t: f64, overlap: f64) -> f64 {
        (1.5 * t * overlap / SNAP_STRAIN).sqrt()
    }
    /// From the face to the hook's tip.
    pub fn reach(&self) -> f64 {
        self.l + SNAP_LAND + self.overlap / self.lead.to_radians().dtan()
    }
    /// The side profile: x across the arm (its front at 0, the hook toward +x), y out of the
    /// face (the face at 0).
    fn profile(&self) -> Profile {
        let SnapSpec { t, l, overlap: o, release, .. } = *self;
        let hold = if release >= 89.999 { 0.0 } else { o / release.to_radians().dtan() };
        let tip = self.reach();
        let pts: Vec<(f64, f64, &str)> = vec![
            (-t, 0.0, "root"),
            (0.0, 0.0, "front"),
            (0.0, l - hold, "catch"),
            (o, l, "land"),
            (o, l + SNAP_LAND, "ramp"),
            (0.0, tip, "tip"),
            (-t, tip, "back"),
        ];
        let n = pts.len();
        let segs = (0..n).map(|i| ploceus_kernel::Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % n].0, pts[(i + 1) % n].1), role: pts[i].2.to_string() }).collect();
        Profile { outer: ploceus_kernel::ProfileLoop { segs }, holes: vec![] }
    }
}

/// The points of a smooth run written inside a `polygon`: `spline([x, y], …)` (one or two
/// points give a run; three or more a closed spline outline, whose points are where its
/// cubic pieces join).
pub(crate) fn bow_points(v: &Value) -> Option<&[(ploceus_geom::Vec2, f64)]> {
    match v {
        Value::Shape(sh) if let ShapeKind::Freeform(f) = &sh.kind && let Spec::Bow { pts, .. } = &**f => Some(pts),
        _ => None,
    }
}

/// The arc itself: its centre, radius, first angle and turn.
pub(crate) fn bow_arc(v: &Value) -> Option<(ploceus_geom::Vec2, f64, f64, f64)> {
    match v {
        Value::Shape(sh) if let ShapeKind::Freeform(f) = &sh.kind && let Spec::Bow { arc, .. } = &**f => Some(*arc),
        _ => None,
    }
}

/// The points of a smooth run written inside an outline.
pub(crate) fn run_points(v: &Value) -> Option<Vec<ploceus_geom::Vec2>> {
    let Value::Shape(sh) = v else { return None };
    match &sh.kind {
        ShapeKind::Freeform(f) => match &**f {
            Spec::Run { pts } => Some(pts.clone()),
            _ => None,
        },
        ShapeKind::Prism(p) if p.holes.is_empty() && sh.h.is_none() && sh.desc.starts_with("spline outline") => match p.outer.segs.as_slice() {
            [ploceus_kernel::Seg::Spline { curve, .. }] => {
                // Not normalised yet: the pieces run in the order written, from the first point.
                Some(curve.spans().iter().map(|s| curve.eval(s.0)).map(|q| v2(q.x, q.y)).collect())
            }
            _ => None,
        },
        _ => None,
    }
}

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Fail {
    Fail::D(Diag::error(code, msg, span))
}

fn nums(v: &Value, s: Span) -> R<Vec<f64>> {
    // A sketch's points carry their names; outlines here number their sides.
    let (v, _) = crate::everyday::point_name(v);
    match &v {
        Value::List(xs) => xs.iter().map(|x| as_len(x, s)).collect(),
        Value::Record(fs) => fs.iter().map(|(_, x)| as_len(x, s)).collect(),
        Value::Point(p) => Ok(vec![p.x, p.y, p.z]),
        other => {
            let e = Diag::error("E0570", format!("expected a point like [x, y, z], got {}", other.describe()), s);
            // (`path(spline([...]))`: the curve is asked for by a word beside the points.)
            let curve = matches!(other, Value::Shape(sh) if sh.desc.starts_with("spline"));
            Err(Fail::D(if curve { e.fix("a path takes the points themselves: for a smooth one write `path([x, y, z], [x, y, z], ..., smooth: true)`") } else { e }))
        }
    }
}

/// The points given one by one or as one list.
fn point_list(a: &mut Args) -> Vec<(Value, Span)> {
    let items: Vec<(Value, Span)> = a.pos.drain(..).flatten().collect();
    match items.as_slice() {
        [(Value::List(xs), sp)] if xs.iter().all(|x| matches!(x, Value::List(_) | Value::Record(_))) => xs.iter().map(|x| (x.clone(), *sp)).collect(),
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

pub(crate) fn path_of(v: &Value, s: Span) -> R<PathSpec> {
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

pub(crate) fn path_desc(p: &PathSpec) -> String {
    match p {
        PathSpec::Poly { pts, .. } => format!("path of {} points", pts.len()),
        PathSpec::Smooth { pts } => format!("spline path through {} points", pts.len()),
        PathSpec::Arc { r, angle } => format!("arc r{} {}°", trim(*r), trim(angle.to_degrees())),
        PathSpec::Helix { r, pitch, turns } => format!("helix d{} pitch {} x{} turns", trim(2.0 * r), trim(*pitch), trim(*turns)),
    }
}

pub(crate) fn freeform(spec: Spec, h: Option<f64>, desc: String) -> Value {
    Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(spec)), h, desc, was: None }))
}

/// Evaluate a call to one of `NAMES`.
pub(crate) fn call(n: &str, a: &mut Args, s: Span) -> R<Value> {
    Ok(match n {
        "snap_hook" => {
            let w = a.req_len("w", Some(0))?;
            let overlap = a.req_len("overlap", None)?;
            let t = a.len("t", None)?.unwrap_or(1.6);
            let given_l = a.len("l", None)?;
            let angle = |a: &mut Args, name: &str, def: f64| -> R<f64> {
                match a.take(Some(name), None) {
                    None => Ok(def),
                    Some((Value::Num(x, None), _)) => Ok(x),
                    Some((Value::Num(x, Some(d)), _)) if d == ploceus_lang::units::Dim::ANGLE => Ok(x.to_degrees()),
                    Some((v, sp)) => Err(err("E0577", format!("`{name}` is an angle in degrees, got {}", v.describe()), sp)),
                }
            };
            let lead = angle(a, "lead", 30.0)?;
            let release = angle(a, "release", 90.0)?;
            a.finish(&["w", "overlap", "t", "l", "lead", "release"])?;
            if !(w > 0.0 && t > 0.0 && overlap > 0.0) {
                return Err(err("E0577", "a snap hook needs a positive width `w`, thickness `t` and `overlap`", s));
            }
            if !(lead >= 15.0 && lead <= 60.0) {
                return Err(Fail::D(Diag::error("E0577", format!("`lead` is the ramp's angle to the arm, 15 to 60 degrees (got {})", trim(lead)), s).fix("30 pushes on easily; 45 is stiffer")));
            }
            if !(release >= 30.0 && release <= 90.0) {
                return Err(Fail::D(Diag::error("E0577", format!("`release` is the holding face's angle to the arm, 30 to 90 degrees (got {})", trim(release)), s).fix("90 holds until the arm is pulled back by hand; 45 to 60 pulls off")));
            }
            let need = SnapSpec::min_len(t, overlap);
            let l = match given_l {
                Some(l) if l + 1e-9 < need => {
                    return Err(Fail::D(
                        Diag::error("E0577", format!("an arm {} thick bent {} over {} strains {}%, more than any printed part takes over and over (2%; PLA, or an arm across the layers, takes less: the build says)", trim(t), trim(overlap), trim(l), trim((1.5 * t * overlap / (l * l) * 1000.0).round() / 10.0)), s)
                            .fix(format!("make `l` at least {} (or leave it out: it is worked out), or make the arm thinner or the overlap smaller", trim((need * 10.0).ceil() / 10.0))),
                    ));
                }
                Some(l) => l,
                None => (need * 2.0).ceil() / 2.0,
            };
            let sn = SnapSpec { w, t, l, overlap, lead, release };
            let opens = if release >= 89.999 {
                "holds: opens only by pushing the hook back".to_string()
            } else {
                format!("pulls off by hand ({} degree holding face)", trim(release))
            };
            let desc = format!(
                "snap_hook w{} arm {}x{} overlap {} ({}% strain), reaches {} out, {opens}",
                trim(w), trim(t), trim(l), trim(overlap), trim((sn.strain() * 1000.0).round() / 10.0), trim((sn.reach() * 100.0).round() / 100.0)
            );
            let h = Some(sn.reach());
            Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Snap(sn))), h, desc, was: None }))
        }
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
            Value::Shape(Box::new(Shape { kind: ShapeKind::Prism(Profile::rounded_rect(w, d, r)), h, desc: format!("rect {}x{}{}", trim(w), trim(d), if r > 0.0 { format!(" r{}", trim(r)) } else { String::new() }), was: None }))
        }
        // An oval w x d; `flat: 3` cuts its lowest 3 mm off level (a grip that lies on the bed).
        "ellipse" => {
            let w = a.req_len("w", Some(0))?;
            let d = a.req_len("d", Some(1))?;
            let flat = a.len("flat", None)?.unwrap_or(0.0);
            let h = a.len("h", None)?;
            a.finish(&["w", "d", "flat", "h", "depth"])?;
            if !(w > 0.0 && d > 0.0) {
                return Err(err("E0324", "an ellipse needs a positive width and depth", s));
            }
            if !(0.0..0.9 * d).contains(&flat) {
                return Err(err("E0325", format!("`flat: {}` is how much is cut off the ellipse's lower side: from 0 to less than its depth ({})", trim(flat), trim(d)), s));
            }
            let prof = if flat == 0.0 {
                Profile { outer: ploceus_kernel::ProfileLoop { segs: vec![ploceus_kernel::profile::ellipse_seg(w, d, "side")] }, holes: vec![] }
            } else {
                let from = (2.0 * flat / d - 1.0).dasin();
                let turn = std::f64::consts::PI - 2.0 * from;
                // (Not drawn exactly: exact arcs that turn by unlike angles meet in a crease between
                // the sections of a loft.)
                let at = |t: f64| v2(w / 2.0 * t.dcos(), d / 2.0 * t.dsin());
                let pts: Vec<_> = (0..=16).map(|k| (at(from + turn * k as f64 / 16.0), 0.0, k > 0 && k < 16)).collect();
                ploceus_kernel::profile::polygon_smooth(&pts).map_err(|m| Fail::D(Diag::error("E0573", m, s)))?
            };
            let cut = if flat > 0.0 { format!(" flat {}", trim(flat)) } else { String::new() };
            Value::Shape(Box::new(Shape { kind: ShapeKind::Prism(prof), h, desc: format!("ellipse {}x{}{cut}", trim(w), trim(d)), was: None }))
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
            if p2.len() < 3 && h.is_none() && !p2.is_empty() {
                let n = p2.len();
                return Ok(freeform(Spec::Run { pts: p2 }, None, format!("spline run through {n} point{}", if n == 1 { "" } else { "s" })));
            }
            let lp = match ploceus_kernel::profile::spline_loop(&p2, "side") {
                // Closed up by itself it would cross; between two corners of a polygon it does not.
                Err(m) if h.is_none() && m.contains("crosses itself") => {
                    return Ok(freeform(Spec::Run { pts: p2 }, None, format!("spline run ({m})")));
                }
                lp => lp,
            };
            let lp = lp.map_err(|m| {
                let fix = if m.contains("crosses itself") { "move the points there apart, or space them more evenly (a short step beside a long one makes it loop)" } else { "a closed spline runs smoothly through every point and back to the first" };
                Fail::D(Diag::error("E0573", m, s).fix(fix))
            })?;
            let prof = Profile { outer: lp, holes: vec![] };
            Value::Shape(Box::new(Shape { kind: ShapeKind::Prism(prof), h, desc: format!("spline outline through {} points{}", p2.len(), h.map(|h| format!(" h{}", trim(h))).unwrap_or_default()), was: None }))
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
        "arc" if a.has("from") || a.has("to") || a.has("center") => {
            let (c, cs) = a.take(Some("center"), Some(0)).ok_or_else(|| Fail::D(Diag::error("E0320", "`arc` in an outline needs its centre", s).fix("e.g. `arc([20, 0], r: 5, from: 90, to: 270)`")))?;
            let c = nums(&c, cs)?;
            let [cx, cy] = c[..] else { return Err(err("E0574", "an arc's centre in an outline is [x, y]", cs)) };
            let r = a.req_len("r", Some(1))?;
            let mut end = |n: &str| match a.take(Some(n), None) {
                Some((v, sp)) => angle(&v, sp),
                None => Err(Fail::D(Diag::error("E0320", format!("`arc` in an outline needs `{n}:`"), s).fix("where it starts and ends, in degrees from +x and anticlockwise: `arc([20, 0], r: 5, from: 90, to: 270)`; `from: 270, to: 90` runs the other way round"))),
            };
            let (from, to) = (end("from")?, end("to")?);
            a.finish(&["center", "r", "from", "to"])?;
            let turn = to - from;
            if !(r > 0.0) || turn.abs() < 1e-6 || turn.abs() > TAU - 1e-6 {
                return Err(Fail::D(Diag::error("E0574", "an arc in an outline needs a positive radius and less than a whole turn between `from` and `to`", s).fix("a whole circle is `cylinder(d:, h:)`, or `circle(d:)` as an outline")));
            }
            // Short pieces, so that the corners between them hardly stand out of it.
            let n = (turn.abs() / 10f64.to_radians()).ceil();
            let at = |t: f64, r: f64| {
                // (Tidied of its last digits only: what is off here is off by the radius over the length of
                // a side in how much of that side the rounds take.)
                let near = |x: f64| (x * 1e13).round() / 1e13;
                ploceus_geom::v2(near(cx + r * t.dcos()), near(cy + r * t.dsin()))
            };
            let half = turn / n / 2.0;
            let mut pts = vec![(at(from, r), 0.0)];
            pts.extend((0..n as usize).map(|k| (at(from + turn * k as f64 / n + half, r / half.dcos()), r)));
            pts.push((at(to, r), 0.0));
            freeform(Spec::Bow { pts, arc: (ploceus_geom::v2(cx, cy), r, from, turn) }, None, format!("arc r{}", trim(r)))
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
                None => return Err(Fail::D(Diag::error("E0320", "`helix` needs `turns`", s).fix("e.g. helix(d: 20, pitch: 5, turns: 4); for a height, `turns: height / pitch`"))),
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
            let along = match a.take(Some("along"), None) {
                Some((pv, ps)) => Some(path_of(&pv, ps)?),
                None => None,
            };
            let rail = match a.take(Some("rail"), None) {
                Some((pv, ps)) => Some(path_of(&pv, ps)?),
                None => None,
            };
            let mut items: Vec<(Value, Span)> = a.pos.drain(..).flatten().collect();
            // `loft([a, b], h: 20)`: the outlines in one list.
            if let [(Value::List(l), at)] = items.as_slice()
                && l.iter().all(|v| matches!(v, Value::Shape(_)))
            {
                items = l.iter().map(|v| (v.clone(), *at)).collect();
            }
            a.finish(&["h", "depth", "at", "ruled", "along", "rail"])?;
            if items.len() < 2 {
                return Err(Fail::D(Diag::error("E0575", "a loft needs at least two outlines", s).fix("e.g. loft(rect(40, 40), circle(d: 30), h: 25)")));
            }
            let profiles: Vec<(Profile, String)> = items.iter().map(|(v, sp)| outline(v, *sp, "`loft`")).collect::<R<_>>()?;
            if along.is_some() || rail.is_some() {
                return crate::spine_loft::parse(profiles, along, rail, at, total, ruled, s);
            }
            let origins: Vec<Vec3> = match (at, total) {
                (Some((Value::List(xs), sp)), _) => {
                    let offsets = matches!(xs.first(), Some(Value::List(_)));
                    xs.iter()
                        .map(|x| match x {
                            Value::List(p) if offsets && p.len() == 3 => Ok(v3(as_len(&p[0], sp)?, as_len(&p[1], sp)?, as_len(&p[2], sp)?)),
                            Value::List(_) => Err(err("E0575", "give every loft outline an [x, y, z] origin, or give only heights", sp)),
                            _ if offsets => Err(err("E0575", "expected [x, y, z] for each loft outline", sp)),
                            _ => Ok(v3(0.0, 0.0, as_len(x, sp)?)),
                        })
                        .collect::<R<_>>()?
                }
                (Some((v, sp)), _) => return Err(err("E0575", format!("`at` takes heights or [x, y, z] origins, one per outline, got {}", v.describe()), sp)),
                (None, Some(h)) => (0..profiles.len()).map(|k| v3(0.0, 0.0, h * k as f64 / (profiles.len() - 1) as f64)).collect(),
                (None, None) => {
                    return Err(Fail::D(Diag::error("E0575", "how tall? a loft needs `h:` (outlines spread evenly) or `at: [0, 10, 30]` (a height per outline)", s)));
                }
            };
            if origins.len() != profiles.len() {
                return Err(err("E0575", format!("`at` gives {} positions for {} outlines", origins.len(), profiles.len()), s));
            }
            if origins.windows(2).any(|w| w[1].z <= w[0].z) {
                return Err(err("E0575", "loft heights must go up, one per outline in order", s));
            }
            let smooth = !ruled.unwrap_or(profiles.len() == 2);
            let d = format!(
                "loft {} ({}){}",
                profiles.iter().map(|p| p.1.clone()).collect::<Vec<_>>().join(" to "),
                if smooth { "smooth" } else { "ruled" },
                format!(" h{}", trim(origins[origins.len() - 1].z - origins[0].z))
            );
            let mut sections: Vec<_> = profiles.into_iter().map(|p| p.0).zip(origins).collect();
            alike(&mut sections);
            freeform(Spec::Loft { sections, smooth, spine: None, rail: None }, None, d)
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
            // `mates: base.thread`: the thread it screws into or onto.
            let mates = match a.take(Some("mates"), None) {
                Some((Value::Feature(crate::value::PartRef::Other(i), f), _)) => Some((i, f)),
                Some((v, sp)) => {
                    return Err(Fail::D(Diag::error("E0576", format!("`mates` names the thread on another part that this one screws into or onto, got {}", v.describe()), sp)
                        .fix("write the part and its thread, that part standing above this one: `thread(d: 12, pitch: 1.75, l: 40, real: true, mates: base.thread)`")));
                }
                None => None,
            };
            if mates.is_some() && !real {
                return Err(Fail::D(Diag::error("E0576", "`mates` turns a modelled thread to run in step with another; this one has no helix", s).fix("add `real: true`, or leave `mates` out")));
            }
            a.finish(&["d", "pitch", "l", "h", "depth", "real", "mates"])?;
            if !(pitch > 0.0 && d > 2.0 * pitch) {
                return Err(Fail::D(Diag::error("E0576", format!("a thread of pitch {} needs a diameter over {}", trim(pitch), trim(2.0 * pitch)), s).fix(format!("use a finer pitch (under {}) or a wider thread", trim(d / 2.0)))));
            }
            let size = if size.is_empty() { format!("d{} pitch {}", trim(d), trim(pitch)) } else { size };
            let desc = format!("thread {size}{}", if real { " (modelled helix)" } else { " (cosmetic: no helix)" });
            Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Thread { d, pitch, len: len.unwrap_or(0.0), real, size, mates })), h: len, desc, was: None }))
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

pub(crate) fn build_path(p: &PathSpec, reach: f64) -> Result<Path, String> {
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

/// Ovals lofted to something that is neither an oval nor a circle, drawn as smooth as the surface
/// between them is (an exact one is made of four arcs, whose joints a fitted surface shows).
pub(crate) fn alike<T>(sections: &mut [(Profile, T)]) {
    let exact = |p: &Profile| matches!(&p.outer.segs[..], [ploceus_kernel::Seg::Spline { curve, .. }] if curve.closed && !curve.weights.is_empty());
    let round = |p: &Profile| p.outer.segs.iter().all(|s| matches!(s, ploceus_kernel::Seg::Arc { .. })) && p.outer.segs.len() == 1;
    if sections.iter().all(|(p, _)| exact(p) || round(p)) {
        return;
    }
    for (p, _) in sections.iter_mut().filter(|(p, _)| exact(p)) {
        let ploceus_kernel::Seg::Spline { curve, t0, t1, role } = &p.outer.segs[0] else { continue };
        let pts: Vec<_> = (0..16)
            .map(|k| {
                let q = curve.eval(t0 + (t1 - t0) * k as f64 / 16.0);
                v2(q.x, q.y)
            })
            .collect();
        if let Ok(l) = ploceus_kernel::profile::spline_loop(&pts, role) {
            p.outer = l;
        }
    }
}

/// Build a free-form shape in its own frame. `cutting`: it will be cut (a cosmetic thread
/// then cuts the tap hole; a modelled one starts above the face so it breaks out).
/// A sweep made of straight and turned pieces, where it is one and its path allows it.
pub(crate) fn swept_in_pieces(spec: &Spec, feature: &str) -> Option<Body> {
    let Spec::Sweep { profile, path } = spec else { return None };
    let p = build_path(path, ploceus_kernel::sweep::reach(profile)).ok()?;
    ploceus_kernel::sweep_in_pieces(profile, &p, &SweepNames::new(feature))
}

pub(crate) fn build(spec: &Spec, h: Option<f64>, feature: &str, cutting: bool, span: Span) -> R<Body> {
    let kernel = |e: ploceus_kernel::KernelError| {
        let d = crate::part::with_fault(Diag::error("E0520", e.message.clone(), span), &e);
        Fail::D(match e.hint {
            Some(h) => d.fix(h),
            None => d,
        })
    };
    match spec {
        Spec::Text(t) => crate::text::build(t, h, feature, cutting, span),
        Spec::Import(t) => crate::import::build(t, feature, cutting),
        Spec::Sculpt(_) => Err(Fail::D(
            Diag::error("E0660", "a bend, twist, bulge or pinch changes the whole part: write it as its own line, with no `add`, `cut` or `on`", span)
                .fix("e.g. `curl = bend(90 deg, toward: +z, r: 5)`, after the features it should bend"),
        )),
        Spec::Texture(_) => Err(Fail::D(Diag::error("E0664", "a texture covers a face: put it `on` one", span).fix("e.g. `grip = cut knurl(pitch: 1.2, depth: 0.4) on knob.side`"))),
        Spec::Mech(m) => crate::mech::build(m, feature, cutting, span),
        Spec::Snap(sn) => {
            if cutting {
                return Err(Fail::D(Diag::error("E0577", "a snap hook is added, not cut", span).fix("`add snap_hook(…)`; cut the window or ledge it catches on with a box")));
            }
            // The profile drawn in x (hook) and y (out of the face), stood up across the
            // width: x stays x, the profile's y runs out of the face (+z), the width runs along y.
            let names = ExtrudeNames { feature, top: "side", bottom: "side" };
            let flat = ploceus_kernel::extrude(&Frame::WORLD, &sn.profile(), sn.w, &names).map_err(kernel)?;
            Ok(flat.placed(&Frame { origin: v3(0.0, sn.w / 2.0, 0.0), x: v3(1.0, 0.0, 0.0), y: v3(0.0, 0.0, 1.0), z: v3(0.0, -1.0, 0.0) }))
        }
        Spec::Path(_) => Err(Fail::D(Diag::error("E0572", "a path is not a solid by itself", span).fix("sweep an outline along it: sweep(circle(d: 4), path(…))"))),
        Spec::Run { pts } if pts.len() > 2 => Err(Fail::D(
            Diag::error("E0573", "closed up by itself, the spline through these points crosses itself", span)
                .fix("move the points apart, or space them more evenly (a short step beside a long one makes it loop); or write it as a run between two corners of a polygon"),
        )),
        Spec::Bow { .. } => Err(Fail::D(
            Diag::error("E0573", "an arc with a centre is a stretch of an outline, not a shape by itself", span)
                .fix("write it among the points of a polygon: `polygon([0, -5], arc([20, 0], r: 5, from: -90, to: 90), [0, 5], h: 4)`"),
        )),
        Spec::Run { .. } => Err(Fail::D(
            Diag::error("E0573", "a spline through one or two points is a smooth run inside a polygon, not a shape by itself", span)
                .fix("write it between two corners of a polygon: polygon([0, 0], [20, 0], spline([24, 15]), [20, 30], [0, 30]); a closed spline outline needs 3 or more points"),
        )),
        Spec::Sweep { profile, path } => {
            let reach = ploceus_kernel::sweep::reach(profile);
            let p = build_path(path, reach).map_err(|m| {
                let fix = if m.contains("turns back on itself") {
                    "work that point out again (a height or a sign that comes out wrong for these values), so that the path goes on past it; a real turn back needs a point between, with two bends of 90 degrees or less"
                } else if m.contains("the line is") {
                    "make the radius smaller, or that line longer: a bend of 90 degrees takes its radius off the line on both sides of it, a sharper one more; one corner's own radius is its fourth number, `[x, y, z, r]`"
                } else {
                    "e.g. path([0, 0, 0], [0, 0, 20], [30, 0, 20], r: 6): corners rounded at radius 6, larger than the outline's reach"
                };
                Fail::D(Diag::error("E0574", m, span).fix(fix))
            })?;
            ploceus_kernel::sweep(profile, &p, &SweepNames::new(feature)).map_err(kernel)
        }
        Spec::Loft { sections, smooth, spine: Some(path), rail } => crate::spine_loft::build(sections, *smooth, path, rail.as_ref(), feature).map_err(kernel),
        Spec::Loft { sections, smooth, .. } => {
            let secs: Vec<(Profile, Frame)> = sections.iter().map(|(p, origin)| (p.clone(), Frame::WORLD.offset(*origin))).collect();
            ploceus_kernel::loft(&secs, *smooth, &SweepNames::new(feature)).map_err(kernel)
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
                return ploceus_kernel::extrude(&Frame::WORLD.offset(v3(0.0, 0.0, -lift)), &Profile::circle(dia / 2.0, "side"), len + lift, &ExtrudeNames::new(feature)).map_err(kernel);
            }
            if len < 2.0 * pitch {
                return Err(err("E0576", format!("a modelled thread needs a length of at least two pitches ({})", trim(2.0 * pitch)), span));
            }
            // An internal thread runs out through the face; an external one stops half a
            // pitch short of each end.
            let ridge = if cutting { (-pitch / 2.0, len - pitch / 2.0) } else { (pitch / 2.0, len - pitch / 2.0) };
            ploceus_kernel::sweep::thread(&Frame::WORLD, *d, *pitch, (-lift - if cutting { *pitch } else { 0.0 }, len), ridge, THREAD_TOL, feature).map_err(kernel)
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
    Ok(Value::Shape(Box::new(Shape { kind: ShapeKind::Prism(Profile::circle(r, "side")), h, desc: format!("circle d{}", trim(2.0 * r)), was: None })))
}

/// The tangent of a `draft` angle, for shapes that can take one.
pub(crate) fn draft_taper(v: &Value, s: Span, kind: &ShapeKind) -> R<f64> {
    let a = match v {
        Value::Words(w) if w.len() == 1 && w[0] == "auto" => crate::roots::AUTO_DRAFT_DEG.to_radians(),
        Value::Num(x, None) => x.to_radians(),
        Value::Num(x, Some(d)) if *d == Dim::ANGLE => *x,
        other => return Err(Fail::D(Diag::error("E0577", format!("`draft` is an angle, got {}", other.describe()), s).fix("e.g. draft 3"))),
    };
    if !(a > 0.0 && a <= 30f64.to_radians()) {
        return Err(Fail::D(Diag::error("E0577", format!("`draft` must be more than 0 and at most 30 degrees (got {})", trim(a.to_degrees())), s).fix(if a < 0.0 {
            format!("`draft` always narrows a shape away from where it is placed. For one that widens going up (a dish whose sides lean out), draw it at its top, where it is widest, and let it narrow going down: `at {{x: 0, y: 0, z: <top>}} along -z draft {}`", trim(-a.to_degrees()))
        } else {
            "moulding drafts are usually 1 to 5 degrees".into()
        })));
    }
    // A boss is a round outline too; a rib, gusset or web drafts its two flat sides.
    let boss = matches!(kind, ShapeKind::Everyday(x) if matches!(x.as_ref(), crate::everyday::Spec::Boss { .. } | crate::everyday::Spec::Gusset(_)));
    if !matches!(kind, ShapeKind::Prism(_)) && !boss {
        return Err(Fail::D(Diag::warning("E0907", "only shapes with a flat outline (box, cylinder, slot, polygon, hex, rounded_box, spline), bosses and ribs take a draft so far", s).fix("leave out `draft`, or build the shape as a loft between two outlines")));
    }
    Ok(a.dtan())
}

/// How far a smooth loft swells past the widest of its outlines (a smooth curve through two equal
/// ones, with others beside them, goes out between them).
pub(crate) fn swells(spec: &Spec, body: &Body) -> Option<String> {
    let Spec::Loft { sections, smooth: true, spine: None, .. } = spec else { return None };
    let (lo, hi) = body.bounds()?;
    let most = sections.iter().fold((0.0f64, 0.0f64), |m, (p, o)| {
        let e = crate::part::profile_extent(p);
        (m.0.max(e.x + o.x.abs()), m.1.max(e.y + o.y.abs()))
    });
    let said: Vec<String> = [("x", hi.x.max(-lo.x), most.0), ("y", hi.y.max(-lo.y), most.1)]
        .into_iter()
        .filter(|(_, is, was)| *is > was + 0.3f64.max(0.015 * was))
        .map(|(a, is, was)| format!("{} mm in {a}", trim((10.0 * (is - was)).round() / 10.0)))
        .collect();
    (!said.is_empty()).then(|| format!(", swells past its outlines on each side: {} (`ruled: true` keeps to them)", said.join(", ")))
}
