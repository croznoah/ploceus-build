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
use ploceus_geom::Vec3;
use ploceus_kernel::{Body, Mesh, MeshParams};
use ploceus_lang::ast::{Arg, Expr};
use ploceus_lang::units::trim;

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
        // Rows across the triangle from the corner opposite its longest edge, along the longer
        // of the two edges there, each row as many points as its own length needs: about one
        // point per STEP² of area, so a long sliver (a curved face's facets) costs its area,
        // not its length squared.
        let (la, lb, lc) = (b.distance(c), c.distance(a), a.distance(b));
        let (o, p, q) = if la >= lb && la >= lc {
            (a, b, c)
        } else if lb >= lc {
            (b, c, a)
        } else {
            (c, a, b)
        };
        let (e1, e2) = if o.distance(p) >= o.distance(q) { (p - o, q - o) } else { (q - o, p - o) };
        let rows = ((e1.length() / STEP).ceil() as usize).clamp(1, 400);
        for j in 0..rows {
            let v = (j as f64 + 0.5) / rows as f64;
            let width = 1.0 - v;
            let k = ((width * e2.length() / STEP).ceil() as usize).clamp(1, 400);
            // This row's share of the area (the strip's width falls off linearly with v).
            let wt = area * 2.0 * width / rows as f64 / k as f64;
            for i in 0..k {
                let u = (i as f64 + 0.5) / k as f64 * width;
                out.push(Sample { p: o + e1 * v + e2 * u, n, w: wt, face: f.ix() });
            }
        }
    }
    out
}

/// A part's mesh, or only the faces from one of its features.
fn mesh_of<'a>(pm: &'a PartModel, feat: Option<&str>) -> Result<(Mesh, &'a Body), String> {
    let body = pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?;
    let params = MeshParams { chord_tol: 0.02, max_angle: 0.25 };
    let Some(f) = feat else {
        return Ok((ploceus_kernel::tessellate(body, &params), body));
    };
    let keep: Vec<bool> = body.faces.iter().map(|face| face.tag.feature == f || face.merged.iter().any(|t| t.feature == f)).collect();
    let out = ploceus_kernel::tessellate_faces(body, &params, &keep);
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
    /// How much of this side's faces that touch at all is touching (1 when whole faces touch,
    /// as a rim does: then the area is the faces' own, not a count of samples near an edge).
    coverage: f64,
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
    let Some((mb_lo, mb_hi)) = crate::mesh_box(mb) else {
        return Side::default();
    };
    let tree = TriTree::new(mb);
    let rays = crate::checks::Bvh::new(mb.clone());
    let inside = |p: Vec3| {
        let odd = |d: Vec3| rays.count_hits(p, d, 1e-6) % 2 == 1;
        odd(Vec3 { x: 0.31, y: 0.57, z: 0.76 }.normalized()) && odd(Vec3 { x: -0.62, y: 0.23, z: -0.75 }.normalized())
    };
    let mut s = Side::default();
    let cos45 = std::f64::consts::FRAC_1_SQRT_2;
    let mut per_face: std::collections::HashMap<usize, (f64, f64)> = std::collections::HashMap::new();
    for x in sa {
        per_face.entry(x.face).or_default().0 += x.w;
    }
    // Quick strided pre-probe of samples near `mb` to tighten `ub_nearest` and `ub_gap`
    // immediately before the ordered pass, so distant samples outside `mb`'s box are skipped.
    let mut ub_nearest = reach;
    let mut ub_gap = reach;
    let mut best_below = f64::INFINITY;
    let mut hint = usize::MAX;
    for x in sa.iter().step_by(16) {
        let bd2 = crate::box_d2(x.p, &mb_lo, &mb_hi);
        if bd2 > 4.0 {
            continue;
        }
        let lim = CONTACT.max(ub_nearest).max(ub_gap).min(reach);
        if bd2 > lim * lim {
            continue;
        }
        let Some((d, q, k)) = tree.nearest_tri_hint(x.p, lim, hint) else { continue };
        hint = k;
        if d < ub_nearest {
            ub_nearest = d;
        }
        if d > CONTACT && d < ub_gap {
            let t = &mb.triangles[k];
            let [ta, tb, tc] = t.map(|i| mb.positions[i as usize]);
            let behind = (x.p - q).dot((tb - ta).cross(tc - ta)) < 0.0;
            if !(behind && inside(x.p)) && (q - x.p).dot(x.n) >= cos45 * d {
                ub_gap = d;
            }
        }
    }
    for x in sa {
        if x.n.z < -0.7
            && x.p.x >= mb_lo.x - 1e-6
            && x.p.x <= mb_hi.x + 1e-6
            && x.p.y >= mb_lo.y - 1e-6
            && x.p.y <= mb_hi.y + 1e-6
            && x.p.z >= mb_lo.z - 1e-6
            && let Some((t, _)) = rays.first_hit_before(x.p, Vec3 { x: 0.0, y: 0.0, z: -1.0 }, 1e-6, best_below)
            && s.below.is_none_or(|(b, _)| t < b)
        {
            best_below = t;
            s.below = Some((t, x.p));
        }
        let bd2 = crate::box_d2(x.p, &mb_lo, &mb_hi);
        let lim = CONTACT.max(ub_nearest + 1e-12).max(ub_gap + 1e-12).min(reach);
        let hit = if bd2 > 0.0 {
            if bd2 > lim * lim {
                continue;
            }
            tree.nearest_tri_hint(x.p, lim, hint)
        } else {
            match tree.nearest_tri_hint(x.p, lim, hint) {
                Some(h) => Some(h),
                None => {
                    if inside(x.p) {
                        tree.nearest_tri_hint(x.p, reach, hint)
                    } else {
                        None
                    }
                }
            }
        };
        let Some((d, q, k)) = hit else { continue };
        hint = k;
        if s.nearest.as_ref().is_none_or(|n| d < n.0) {
            s.nearest = Some((d, x.p, q));
            if d < ub_nearest {
                ub_nearest = d;
            }
        }
        let fb = mb.tri_face[k].ix();
        if d <= CONTACT {
            s.contact += x.w;
            per_face.entry(x.face).or_default().1 += x.w;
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
            if d < ub_gap {
                ub_gap = d;
            }
        }
    }
    // Each touching face's share touching, weighted by how much of it touches (a cavity wall
    // whose top edge grazes the lid hardly counts).
    let weighted: f64 = per_face.values().filter(|f| f.0 > 0.0).map(|f| f.1 * f.1 / f.0).sum();
    s.coverage = if s.contact > 0.0 { weighted / s.contact } else { 0.0 };
    s
}

/// Both ways round: a's samples against b, and b's against a.
#[derive(Clone)]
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
    let sides = ploceus_kernel::par::map(&[0u8, 1], |&which| {
        if which == 0 {
            let sa = samples(ma);
            side(&sa, ba, mb, bb, reach)
        } else {
            let sb = samples(mb);
            side(&sb, bb, ma, ba, reach)
        }
    });
    let mut it = sides.into_iter();
    let (ab, ba_) = (it.next().unwrap(), it.next().unwrap());
    // Touching area is the same seen from either side. Counted on the side whose touching
    // faces touch most nearly whole (a rim against a lid's underside: the rim), whose samples
    // near the edge of the touching patch are fewest, so its count is nearest the area.
    let first = if ab.contact > 0.0 && ba_.contact > 0.0 { ab.coverage >= ba_.coverage } else { ab.contact >= ba_.contact };
    let (contact, lo) = if first { (ab.contact, ab.lo) } else { (ba_.contact, ba_.lo) };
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

fn seat_cached(pa: &PartModel, fa: Option<&str>, pb: &PartModel, fb: Option<&str>) -> Result<Seat, String> {
    let ba = pa.body.as_ref().ok_or_else(|| format!("`{}` did not build", pa.name))?;
    let bb = pb.body.as_ref().ok_or_else(|| format!("`{}` did not build", pb.name))?;
    let key = || {
        let mut h = crate::reads::Fp::new("seat");
        h.key(crate::reads::body_key(ba)).key(crate::reads::body_key(bb));
        h.str(fa.unwrap_or("")).int(fa.is_some() as usize);
        h.str(fb.unwrap_or("")).int(fb.is_some() as usize);
        h.end()
    };
    let s = crate::cache::memo(key, || {
        let (ma, _) = mesh_of(pa, fa).unwrap();
        let (mb, _) = mesh_of(pb, fb).unwrap();
        seat(&ma, ba, &mb, bb)
    });
    Ok(s)
}

/// `check seated(lid, box)`: they touch, and do not overlap.
pub(crate) fn check_seated(ev: &Ev, args: &[Arg]) -> Result<(bool, String), String> {
    let ((pa, fa), (pb, fb)) = targets(ev, "seated", args)?;
    let s = seat_cached(pa, fa.as_deref(), pb, fb.as_deref())?;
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
    clearance_with(ev, args, &|_| None)
}

/// `clearance` with the parts moved first (`posed` gives a part where it is, or none to leave it).
pub(crate) fn clearance_with(ev: &Ev, args: &[Arg], posed: &dyn Fn(&PartModel) -> Option<PartModel>) -> Result<(f64, String), String> {
    let ((pa, fa), (pb, fb)) = targets(ev, "clearance", args)?;
    let (qa, qb) = (posed(pa), posed(pb));
    let (pa, pb) = (qa.as_ref().unwrap_or(pa), qb.as_ref().unwrap_or(pb));
    let s = seat_cached(pa, fa.as_deref(), pb, fb.as_deref())?;
    if let Some((d, at)) = s.inside {
        return Ok((0.0, format!(": they overlap, {} running {} mm into {} near {}", named(pa, &fa, ""), r2(d), named(pb, &fb, ""), pt(at))));
    }
    let touch = if s.contact >= 0.5 { format!("; left out where they touch: {}", touching_text(&s, pa, pb)) } else { String::new() };
    let Some((g, p, q, x, y)) = s.gap else {
        return Err(format!("no faces of {} and {} face each other across a gap{touch}", named(pa, &fa, ""), named(pb, &fb, "")));
    };
    // The facets cut inside curves: settle it on the exact faces there.
    let (ma, ba) = mesh_of(pa, fa.as_deref())?;
    let (mb, bb) = mesh_of(pb, fb.as_deref())?;
    let exact = crate::exact_gap(ba, &ma, bb, &mb, (p + q) * 0.5, g);
    let g = if exact.is_finite() && (exact - g).abs() < 0.05 { exact } else { g };
    Ok((g, format!(", between `{}.{x}` and `{}.{y}` near {}{touch}", pa.name, pb.name, pt((p + q) * 0.5))))
}
