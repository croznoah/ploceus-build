//! Parts meant to touch: `check seated(lid, box)` and `check clearance(lid, box) >= 0.2`.
//!
//! A lid resting on a rim touches it, so `gap(lid, box)` is 0 and a `gap >= 0.2` check for its
//! sliding skirt fails though the fit is right. Here the faces that touch are told apart from
//! the faces that face each other across a gap:
//!
//! - `seated(a, b)` passes when they touch (within 0.02 mm, over some area) and do not overlap,
//!   and says where and over how much.
//! - `clearance(a, b)` is the smallest gap between faces that look at each other across it
//!   (the gap runs along the face's own normal, within 45 degrees), leaving out where they
//!   touch, and faces that only meet the other part at an edge (a lid flush with the box's
//!   outside). Either may name a feature (`clearance(lid.skirt, box.cavity)`).

use crate::checks::pt;
use crate::{Ev, PartModel, TriTree};
use panda_geom::Vec3;
use panda_kernel::{Body, Mesh, MeshParams};
use panda_lang::ast::{Arg, Expr};
use panda_lang::units::trim;

/// Closer than this (mm) is touching: printed fits have 0.1 mm of play or more.
pub(crate) const CONTACT: f64 = 0.02;
/// Sample spacing on the faces, mm.
const STEP: f64 = 0.8;

/// A surface sample: where, its outward normal, the area it stands for, and its face.
struct Sample {
    p: Vec3,
    n: Vec3,
    w: f64,
    face: usize,
}

fn samples(m: &Mesh) -> Vec<Sample> {
    let mut out = Vec::new();
    for (t, f) in m.triangles.iter().zip(&m.tri_face) {
        let [a, b, c] = t.map(|i| m.positions[i as usize]);
        let cr = (b - a).cross(c - a);
        let area = cr.length() / 2.0;
        if area < 1e-10 {
            continue;
        }
        let n = cr * (1.0 / cr.length());
        let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
        let k = ((longest / STEP).ceil() as usize).clamp(1, 60);
        let w = area / (k * k) as f64;
        for u in 0..k {
            for v in 0..k - u {
                // Points of a triangular grid, each standing for a k² share of the triangle
                // (the k(k+1)/2 points carry the area twice over on the upward ones).
                let (fu, fv) = ((u as f64 + 1.0 / 3.0) / k as f64, (v as f64 + 1.0 / 3.0) / k as f64);
                let wt = w * if u + v + 1 < k { 2.0 } else { 1.0 };
                out.push(Sample { p: a + (b - a) * fu + (c - a) * fv, n, w: wt, face: f.ix() });
            }
        }
    }
    out
}

/// A part's mesh, or only the faces from one of its features.
fn mesh_of<'a>(pm: &'a PartModel, feat: Option<&str>) -> Result<(Mesh, &'a Body), String> {
    let body = pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?;
    let m = panda_kernel::tessellate(body, &MeshParams { chord_tol: 0.02, max_angle: 0.25 });
    let Some(f) = feat else { return Ok((m, body)) };
    let keep = |fid: panda_kernel::FaceId| body.faces.get(fid.ix()).is_some_and(|face| face.tag.feature == f || face.merged.iter().any(|t| t.feature == f));
    let mut remap = vec![u32::MAX; m.positions.len()];
    let mut out = Mesh { positions: Vec::new(), triangles: Vec::new(), tri_face: Vec::new() };
    for (t, fid) in m.triangles.iter().zip(&m.tri_face) {
        if !keep(*fid) {
            continue;
        }
        let nt = t.map(|i| {
            if remap[i as usize] == u32::MAX {
                remap[i as usize] = out.positions.len() as u32;
                out.positions.push(m.positions[i as usize]);
            }
            remap[i as usize]
        });
        out.triangles.push(nt);
        out.tri_face.push(*fid);
    }
    if out.triangles.is_empty() {
        return Err(format!("`{}` has no faces left from `{f}`", pm.name));
    }
    Ok((out, body))
}

/// What one side found against the other.
#[derive(Default)]
struct Side {
    /// Area touching (mm²), its box, and the faces (this side's, the other's) that touch.
    contact: f64,
    lo: Option<(Vec3, Vec3)>,
    pairs: Vec<(String, String)>,
    /// The smallest facing gap: its size, the two points, the two faces.
    gap: Option<(f64, Vec3, Vec3, String, String)>,
    /// The nearest approach at all (touching or not): size and the points.
    nearest: Option<(f64, Vec3, Vec3)>,
    /// The deepest point of this side inside the other: depth and where.
    inside: Option<(f64, Vec3)>,
    /// How far this side's downward faces are above the other (straight down), and where.
    below: Option<(f64, Vec3)>,
}

fn feature_of(b: &Body, face: usize) -> String {
    b.faces.get(face).map_or(String::new(), |f| f.tag.feature.clone())
}

fn side(sa: &[Sample], ba: &Body, mb: &Mesh, bb: &Body, reach: f64) -> Side {
    let tree = TriTree::new(mb);
    let rays = crate::checks::Bvh::new(mb.clone());
    let inside = |p: Vec3| {
        let odd = |d: Vec3| rays.count_hits(p, d, 1e-6) % 2 == 1;
        odd(Vec3 { x: 0.31, y: 0.57, z: 0.76 }.normalized()) && odd(Vec3 { x: -0.62, y: 0.23, z: -0.75 }.normalized())
    };
    let mut s = Side::default();
    let cos45 = std::f64::consts::FRAC_1_SQRT_2;
    for x in sa {
        if x.n.z < -0.7
            && let Some((t, _)) = rays.first_hit(x.p, Vec3 { x: 0.0, y: 0.0, z: -1.0 }, 1e-6)
            && s.below.is_none_or(|(b, _)| t < b)
        {
            s.below = Some((t, x.p));
        }
        let Some((d, q, k)) = tree.nearest_tri(x.p, reach) else { continue };
        if s.nearest.as_ref().is_none_or(|n| d < n.0) {
            s.nearest = Some((d, x.p, q));
        }
        let fb = mb.tri_face[k].ix();
        if d <= CONTACT {
            s.contact += x.w;
            s.lo = Some(match s.lo {
                None => (x.p, x.p),
                Some((l, h)) => (l.min(x.p), h.max(x.p)),
            });
            let pair = (feature_of(ba, x.face), feature_of(bb, fb));
            if !s.pairs.contains(&pair) {
                s.pairs.push(pair);
            }
            continue;
        }
        // Points inside the other part (an overlap) are not a gap: behind the nearest face
        // (confirmed by rays, since at an edge the nearest face's side is not enough).
        let t = &mb.triangles[k];
        let [ta, tb, tc] = t.map(|i| mb.positions[i as usize]);
        let behind = (x.p - q).dot((tb - ta).cross(tc - ta)) < 0.0;
        if behind && inside(x.p) {
            if s.inside.is_none_or(|(t, _)| d > t) {
                s.inside = Some((d, x.p));
            }
            continue;
        }
        // A gap the face looks across: the other part lies along its outward normal.
        if (q - x.p).dot(x.n) >= cos45 * d && s.gap.as_ref().is_none_or(|g| d < g.0) {
            s.gap = Some((d, x.p, q, feature_of(ba, x.face), feature_of(bb, fb)));
        }
    }
    s
}

/// Both ways round: a's samples against b, and b's against a.
struct Seat {
    contact: f64,
    lo: Option<(Vec3, Vec3)>,
    pairs: Vec<(String, String)>,
    gap: Option<(f64, Vec3, Vec3, String, String)>,
    nearest: Option<(f64, Vec3, Vec3)>,
    inside: Option<(f64, Vec3)>,
    below: Option<(f64, Vec3)>,
}

fn seat(ma: &Mesh, ba: &Body, mb: &Mesh, bb: &Body) -> Seat {
    let reach = match (crate::mesh_box(ma), crate::mesh_box(mb)) {
        (Some(x), Some(y)) => (x.1.max(y.1) - x.0.min(y.0)).length() + 1.0,
        _ => 1.0,
    };
    let (sa, sb) = (samples(ma), samples(mb));
    let ab = side(&sa, ba, mb, bb, reach);
    let ba_ = side(&sb, bb, ma, ba, reach);
    // Touching area is the same seen from either side; the side that saw more of it saw it
    // whole (the other's samples may lie where it is narrower).
    let (contact, lo) = if ab.contact >= ba_.contact { (ab.contact, ab.lo) } else { (ba_.contact, ba_.lo) };
    let mut pairs = ab.pairs.clone();
    for (x, y) in &ba_.pairs {
        let p = (y.clone(), x.clone());
        if !pairs.contains(&p) {
            pairs.push(p);
        }
    }
    let gap = match (ab.gap, ba_.gap) {
        (Some(g), Some(h)) => Some(if g.0 <= h.0 { g } else { (h.0, h.2, h.1, h.4, h.3) }),
        (Some(g), None) => Some(g),
        (None, Some(h)) => Some((h.0, h.2, h.1, h.4, h.3)),
        (None, None) => None,
    };
    let nearest = match (ab.nearest, ba_.nearest) {
        (Some(g), Some(h)) => Some(if g.0 <= h.0 { g } else { (h.0, h.2, h.1) }),
        (g, h) => g.or(h.map(|h| (h.0, h.2, h.1))),
    };
    let inside = match (ab.inside, ba_.inside) {
        (Some(g), Some(h)) => Some(if g.0 >= h.0 { g } else { h }),
        (g, h) => g.or(h),
    };
    Seat { contact, lo, pairs, gap, nearest, inside, below: ab.below }
}

fn r2(x: f64) -> String {
    trim((x * 100.0).round() / 100.0)
}

fn named<'a>(pm: &PartModel, f: &Option<String>, e: &'a str) -> String {
    match f {
        Some(f) => format!("`{}.{f}`", pm.name),
        None => format!("`{}`{e}", pm.name),
    }
}

/// The two targets of `seated(a, b)` / `seated(a, on: b)` / `clearance(a, b)`.
fn targets<'e>(ev: &'e Ev, what: &str, args: &[Arg]) -> Result<((&'e PartModel, Option<String>), (&'e PartModel, Option<String>)), String> {
    let pos: Vec<&Expr> = args.iter().filter(|a| a.name.is_none()).map(|a| &a.value).collect();
    let on = args.iter().find(|a| a.name.as_ref().is_some_and(|n| matches!(n.name.as_str(), "on" | "in" | "to")));
    if let Some(a) = args.iter().find(|a| a.name.as_ref().is_some_and(|n| !matches!(n.name.as_str(), "on" | "in" | "to"))) {
        return Err(format!("`{what}` takes two parts or features (`{what}(lid, box)`), not `{}:`", a.name.as_ref().unwrap().name));
    }
    let second = match (pos.get(1), on) {
        (Some(e), None) => *e,
        (None, Some(a)) => &a.value,
        _ => return Err(format!("`{what}` takes two parts or features: `{what}(lid, box)` or `{what}(lid.skirt, box.cavity)`")),
    };
    let first = pos.first().ok_or_else(|| format!("`{what}` takes two parts or features: `{what}(lid, box)`"))?;
    let a = ev.measure_target(first)?;
    let b = ev.measure_target(second)?;
    if a.0.name == b.0.name {
        return Err(format!("`{what}` is between two different parts"));
    }
    Ok((a, b))
}

fn touching_text(s: &Seat, ra: &PartModel, rb: &PartModel) -> String {
    let (lo, hi) = s.lo.unwrap_or_default();
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    let span = |a: f64, b: f64| if b - a < 0.2 { r((a + b) / 2.0) } else { format!("{}..{}", r(a), r(b)) };
    let pairs: Vec<String> = s.pairs.iter().take(3).map(|(x, y)| format!("`{}.{x}` on `{}.{y}`", ra.name, rb.name)).collect();
    let more = if s.pairs.len() > 3 { format!(" and {} more", s.pairs.len() - 3) } else { String::new() };
    format!("{} mm² within x {}, y {}, z {} ({}{more})", trim(s.contact.round().max(1.0)), span(lo.x, hi.x), span(lo.y, hi.y), span(lo.z, hi.z), pairs.join(", "))
}

/// `check seated(lid, box)`: they touch, and do not overlap.
pub(crate) fn check_seated(ev: &Ev, args: &[Arg]) -> Result<(bool, String), String> {
    let ((pa, fa), (pb, fb)) = targets(ev, "seated", args)?;
    let (ma, ba) = mesh_of(pa, fa.as_deref())?;
    let (mb, bb) = mesh_of(pb, fb.as_deref())?;
    let s = seat(&ma, ba, &mb, bb);
    let (na, nb) = (named(pa, &fa, ""), named(pb, &fb, ""));
    if let Some((d, at)) = s.inside {
        return Ok((false, format!("{na} runs {} mm into {nb} near {}: seated parts touch without overlapping; move it out by that much or make room", r2(d), pt(at))));
    }
    // A little area: a point or a line of contact is not a seat (it rocks).
    if s.contact >= 0.5 {
        let rest = match &s.gap {
            Some((g, p, q, x, y)) => format!("; elsewhere the closest gap is {} mm (`{}.{x}` to `{}.{y}` near {}): `clearance({}, {})` checks it", r2(*g), pa.name, pb.name, pt((*p + *q) * 0.5), pa.name, pb.name),
            None => String::new(),
        };
        return Ok((true, format!("{na} sits on {nb} over {}{rest}", touching_text(&s, pa, pb))));
    }
    // Over it: how far it is to come down (the usual slip: a lid modelled above its rim).
    if let Some((t, at)) = s.below {
        let near = s.nearest.map_or(String::new(), |(d, p, q)| if d < t - 0.01 { format!("; elsewhere it comes within {} mm of it, near {}", r2(d), pt((p + q) * 0.5)) } else { String::new() });
        return Ok((false, format!("{na} does not touch {nb}: it is {} mm above it, near {}; move {na} down {} mm to seat it{near}", r2(t), pt(at), r2(t))));
    }
    match s.nearest {
        Some((d, p, q)) => {
            let dir = q - p;
            let way = crate::checks::heading(dir);
            Ok((false, format!("{na} does not touch {nb}: {} mm apart at the closest, near {}; moving {na} {way} by {} mm seats it there", r2(d), pt((p + q) * 0.5), r2(d))))
        }
        None => Ok((false, format!("{na} is nowhere near {nb}"))),
    }
}

/// `clearance(lid, box)`: the smallest gap between faces that look at each other, leaving out
/// where they touch.
pub(crate) fn clearance(ev: &Ev, args: &[Arg]) -> Result<(f64, String), String> {
    let ((pa, fa), (pb, fb)) = targets(ev, "clearance", args)?;
    let (ma, ba) = mesh_of(pa, fa.as_deref())?;
    let (mb, bb) = mesh_of(pb, fb.as_deref())?;
    let s = seat(&ma, ba, &mb, bb);
    if let Some((d, at)) = s.inside {
        return Ok((0.0, format!(": they overlap, {} running {} mm into {} near {}", named(pa, &fa, ""), r2(d), named(pb, &fb, ""), pt(at))));
    }
    let touch = if s.contact >= 0.5 { format!("; left out where they touch: {}", touching_text(&s, pa, pb)) } else { String::new() };
    let Some((g, p, q, x, y)) = s.gap else {
        return Err(format!("no faces of {} and {} face each other across a gap{touch}", named(pa, &fa, ""), named(pb, &fb, "")));
    };
    // The facets cut inside curves: settle it on the exact faces there.
    let exact = crate::exact_gap(ba, &ma, bb, &mb, (p + q) * 0.5, g);
    let g = if exact.is_finite() && (exact - g).abs() < 0.05 { exact } else { g };
    Ok((g, format!(", between `{}.{x}` and `{}.{y}` near {}{touch}", pa.name, pb.name, pt((p + q) * 0.5))))
}
