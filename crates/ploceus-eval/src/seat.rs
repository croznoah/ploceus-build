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
use crate::{Ev, PartModel};
use ploceus_geom::Vec3;
use ploceus_kernel::{Body, Mesh, MeshParams};
use ploceus_lang::ast::{Arg, Expr};
use ploceus_lang::units::trim;

/// Closer than this (mm) is touching: printed fits have 0.1 mm of play or more.
pub(crate) const CONTACT: f64 = 0.02;
/// How far a facet may be from its curved face, mm.
const SAG: f64 = 0.02;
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
    let params = MeshParams { chord_tol: SAG, max_angle: 0.25 };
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
    /// Which way the touching faces look, summed over their area.
    faces: Vec3,
    /// Which way the face looks where that gap is.
    gap_n: Vec3,
    /// How much of it looks each way along x, y and z: down the axis, up it.
    ways: [[f64; 2]; 3],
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

/// `solid`: the whole part `mb` is some faces of (none where it is all of them): what is inside.
fn side(sa: &[Sample], ba: &Body, mb: &Mesh, bb: &Body, solid: Option<&Mesh>, reach: f64) -> Side {
    let Some((mb_lo, mb_hi)) = crate::mesh_box(mb) else {
        return Side::default();
    };
    let tree = crate::tree_of(mb);
    let whole = solid.map(crate::tree_of);
    // (Some faces of a part close nothing in: what is inside it is asked of the whole.)
    let rays = crate::checks::Bvh::new(solid.unwrap_or(mb).clone());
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
    // Two curved faces that fit (a cone in its seat) are cut into facets each its own way: a
    // little further than touching, how far they are is asked of the faces themselves.
    let settled = |x: &Sample, d: f64, k: usize| {
        if d <= CONTACT || d >= CONTACT + 2.0 * SAG {
            return d;
        }
        let (sa, sb) = (ba.surface_of(ploceus_kernel::FaceId(x.face as u32)), bb.surface_of(mb.tri_face[k]));
        let flat = |s: &ploceus_geom::Surface| matches!(s, ploceus_geom::Surface::Plane { .. });
        if flat(sa) && flat(sb) {
            return d;
        }
        let onto = |s: &ploceus_geom::Surface, p: Vec3| {
            let uv = s.project(p);
            s.eval(uv.x, uv.y)
        };
        let p = onto(sa, x.p);
        let real = p.distance(onto(sb, p));
        if p.distance(x.p) < 2.0 * SAG && real < CONTACT { real } else { d }
    };
    // Where the two touch, on a grid of 1 mm, with the way this side looks there.
    let cell = |p: Vec3| ((p.x).floor() as i64, (p.y).floor() as i64, (p.z).floor() as i64);
    let mut touching: std::collections::HashMap<(i64, i64, i64), Vec3> = std::collections::HashMap::new();
    let mut hint = usize::MAX;
    for x in sa {
        let lim = CONTACT + 2.0 * SAG;
        if crate::box_d2(x.p, &mb_lo, &mb_hi) <= lim * lim
            && let Some((d, _, k)) = tree.nearest_tri_hint(x.p, lim, hint)
        {
            hint = k;
            if settled(x, d, k) <= CONTACT {
                touching.insert(cell(x.p), x.n);
            }
        }
    }
    // A chamfer or a round that leaves the place where they touch: the gap there starts at
    // nothing and opens the way the seat faces, and is no play between the two.
    let leaves = |x: &Sample, q: Vec3, d: f64, k: usize, there: Vec3| {
        let far = 2.0 * d + 2.0 * d.sqrt() + 1.0;
        if touching.is_empty() || far > 6.0 {
            return false;
        }
        let plane = |s: &ploceus_geom::Surface| matches!(s, ploceus_geom::Surface::Plane { .. });
        let planes = plane(ba.surface_of(ploceus_kernel::FaceId(x.face as u32))) && plane(bb.surface_of(mb.tri_face[k]));
        let (c, m) = (cell(x.p), far.ceil() as i64);
        (-m..=m).any(|i| {
            (-m..=m).any(|j| {
                (-m..=m).any(|l| {
                    touching.get(&(c.0 + i, c.1 + j, c.2 + l)).is_some_and(|n| {
                        // (A flat step beside the seat, level with it, is a gap that was meant.)
                        let flat = |v: Vec3| planes && v.dot(*n).abs() > 0.999;
                        (q - x.p).dot(*n).abs() > 0.65 * d && !(flat(x.n) && flat(there))
                    })
                })
            })
        })
    };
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
        let d = settled(x, d, k);
        if d < ub_nearest {
            ub_nearest = d;
        }
        if d > CONTACT && d < ub_gap {
            let t = &mb.triangles[k];
            let [ta, tb, tc] = t.map(|i| mb.positions[i as usize]);
            let behind = (x.p - q).dot((tb - ta).cross(tc - ta)) < 0.0;
            if !(behind && inside(x.p)) && (q - x.p).dot(x.n) >= cos45 * d && !leaves(x, q, d, k, (tb - ta).cross(tc - ta).normalized()) {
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
        let Some((mut d, q, k)) = hit else { continue };
        hint = k;
        d = settled(x, d, k);
        if s.nearest.as_ref().is_none_or(|n| d < n.0) {
            s.nearest = Some((d, x.p, q));
            if d < ub_nearest {
                ub_nearest = d;
            }
        }
        let fb = mb.tri_face[k].ix();
        if d <= CONTACT {
            s.contact += x.w;
            s.faces = s.faces + x.n * x.w;
            for (way, n) in s.ways.iter_mut().zip([x.n.x, x.n.y, x.n.z]) {
                if n.abs() > 0.9 {
                    way[usize::from(n > 0.0)] += x.w;
                }
            }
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
            // (In another feature of that part, nearer than the one asked about, is not in this one.)
            let own = whole.as_ref().is_none_or(|w| w.nearest_tri_hint(x.p, d, usize::MAX).is_none_or(|(near, ..)| near > d - 1e-3));
            if own && s.inside.is_none_or(|(t, _)| d > t) {
                s.inside = Some((d, x.p));
            }
            continue;
        }
        // A gap the face looks across: the other part lies along its outward normal.
        if (q - x.p).dot(x.n) >= cos45 * d && s.gap.as_ref().is_none_or(|g| d < g.0) && !leaves(x, q, d, k, (tb - ta).cross(tc - ta).normalized()) {
            s.gap = Some((d, x.p, q, feature_of(ba, x.face), feature_of(bb, fb)));
            s.gap_n = x.n;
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
    /// Along which of x, y and z they touch on both sides: no play that way.
    tight: [bool; 3],
    /// The smallest gap is between walls that stand across the seat (a skirt in its hole), not
    /// where a rounded edge leaves it.
    across: bool,
    lo: Option<(Vec3, Vec3)>,
    pairs: Vec<(String, String)>,
    gap: Option<(f64, Vec3, Vec3, String, String)>,
    nearest: Option<(f64, Vec3, Vec3)>,
    inside: Option<(f64, Vec3)>,
    below: Option<(f64, Vec3)>,
}

fn seat(ma: &Mesh, ba: &Body, mb: &Mesh, bb: &Body, whole: [Option<&Mesh>; 2]) -> Seat {
    let reach = match (crate::mesh_box(ma), crate::mesh_box(mb)) {
        (Some(x), Some(y)) => (x.1.max(y.1) - x.0.min(y.0)).length() + 1.0,
        _ => 1.0,
    };
    let sides = ploceus_kernel::par::map(&[0u8, 1], |&which| {
        if which == 0 {
            let sa = samples(ma);
            side(&sa, ba, mb, bb, whole[1], reach)
        } else {
            let sb = samples(mb);
            side(&sb, bb, ma, ba, whole[0], reach)
        }
    });
    let mut it = sides.into_iter();
    let (ab, ba_) = (it.next().unwrap(), it.next().unwrap());
    // Touching area is the same seen from either side. Counted on the side whose touching
    // faces touch most nearly whole (a rim against a lid's underside: the rim), whose samples
    // near the edge of the touching patch are fewest, so its count is nearest the area.
    let first = if ab.contact > 0.0 && ba_.contact > 0.0 { ab.coverage >= ba_.coverage } else { ab.contact >= ba_.contact };
    let tight = (if first { &ab } else { &ba_ }).ways.map(|w| w[0].min(w[1]) > 1.0);
    let (contact, lo) = if first { (ab.contact, ab.lo) } else { (ba_.contact, ba_.lo) };
    let mut pairs = ab.pairs.clone();
    for (x, y) in &ba_.pairs {
        let p = (y.clone(), x.clone());
        if !pairs.contains(&p) {
            pairs.push(p);
        }
    }
    let across = |s: &Side| s.faces.length() > 0.5 * s.contact && s.gap_n.dot(s.faces).abs() < 0.3 * s.faces.length() && s.gap.as_ref().is_some_and(|(d, p, q, ..)| (*q - *p).dot(s.gap_n) > 0.95 * d);
    let across = match (&ab.gap, &ba_.gap) {
        (Some(g), Some(h)) if h.0 < g.0 => across(&ba_),
        (None, _) => across(&ba_),
        _ => across(&ab),
    };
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
    Seat { contact, tight, across, lo, pairs, gap, nearest, inside, below: ab.below }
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
    if pos.len() + usize::from(on.is_some()) > 2 {
        return Err(format!("`{what}` is between two parts or features, `{what}(lid, box)`; it got {}: write one check per pair", pos.len() + usize::from(on.is_some())));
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

/// Where the play beside what touches says nothing: a drawer as wide as its slot, with 2 mm over it, passed for one with 2 mm of play.
fn no_play(s: &Seat) -> String {
    let ways: Vec<&str> = ["x", "y", "z"].into_iter().zip(s.tight).filter(|w| w.1).map(|w| w.0).collect();
    if ways.is_empty() { String::new() } else { format!("; they touch on both sides along {}: no play at all that way", ways.join(" and ")) }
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
        let whole = [(pa, fa), (pb, fb)].map(|(p, f)| f.map(|_| mesh_of(p, None).unwrap().0));
        seat(&ma, ba, &mb, bb, [whole[0].as_ref(), whole[1].as_ref()])
    });
    Ok(s)
}

/// `check seated(lid, box)`: they touch, and do not overlap.
pub(crate) fn check_seated(ev: &Ev, args: &[Arg]) -> Result<(bool, String), String> {
    let ((pa, fa), (pb, fb)) = targets(ev, "seated", args)?;
    let s = seat_cached(pa, fa.as_deref(), pb, fb.as_deref())?;
    let (na, nb) = (named(pa, &fa, ""), named(pb, &fb, ""));
    if let Some((d, at)) = s.inside {
        // (What is squeezed in there sits, by that much.)
        if pa.soft || pb.soft {
            let soft = if pb.soft { &nb } else { &na };
            return Ok((true, format!("{na} is pressed {} mm into {nb} near {}, and {soft} is `soft`: it gives way there and holds on", r2(d), pt(at))));
        }
        return Ok((false, format!("{na} runs {} mm into {nb} near {}: seated parts touch without overlapping; move it out by that much or make room (a rubbery part meant to be squeezed there is written `part … soft`)", r2(d), pt(at))));
    }
    // A little area: a point or a line of contact is not a seat (it rocks).
    if s.contact >= 0.5 {
        let rest = match &s.gap {
            Some((g, p, q, x, y)) => format!("; elsewhere the closest gap is {} mm (`{}.{x}` to `{}.{y}` near {}){}: `clearance({}, {})` checks it", r2(on_exact_faces(pa, fa.as_deref(), pb, fb.as_deref(), *g, (*p + *q) * 0.5)?), pa.name, pb.name, pt((*p + *q) * 0.5), if *g < 0.1 && s.across { ", so tight that it rubs or binds there (right for one pressed in to stay)" } else { "" }, pa.name, pb.name),
            None => String::new(),
        };
        return Ok((true, format!("{na} sits on {nb} over {}{rest}", touching_text(&s, pa, pb))));
    }
    // A cone in the mouth of a glass, a ball in a ring: an edge all round, and no area.
    let on_edges = if s.nearest.is_some_and(|x| x.0 < 0.5) { edge_contact(pa, fa.as_deref(), pb, fb.as_deref()) } else { Vec::new() };
    if let Some(&p) = on_edges.first() {
        let q = *on_edges.iter().max_by(|x, y| x.distance(p).total_cmp(&y.distance(p))).expect("one at least");
        let long = q.distance(p);
        let wide = on_edges.iter().map(|x| (*x - p).cross(q - p).length() / long.max(1e-9)).fold(0.0, f64::max);
        if long > 1.0 && wide > 0.25 * long {
            return Ok((true, format!("{na} sits on {nb} along an edge, all round a place {} mm across near {}: a line, not an area", r2(long), pt((p + q) * 0.5))));
        }
        return Ok((false, format!("{na} touches {nb} along no more than a line, near {}: no area to sit on, so it rocks; give one of them a flat or a matching slope there", pt(p))));
    }
    // Over it: how far it is to come down (the usual slip: a lid modelled above its rim).
    if let Some((t, at)) = s.below.map(|b| drop_of_edges(pa, fa.as_deref(), pb, fb.as_deref(), b)) {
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

/// How far `a` is above `b` by the points sampled on its faces (`by`), or by the edges of either, where
/// one of them is met first: a cone comes down on the rim under it, between any two points of its face.
fn drop_of_edges(pa: &PartModel, fa: Option<&str>, pb: &PartModel, fb: Option<&str>, by: (f64, Vec3)) -> (f64, Vec3) {
    let mut best = by;
    let (Ok((ma, ba)), Ok((mb, bb))) = (mesh_of(pa, fa), mesh_of(pb, fb)) else { return best };
    for (body, f, onto, way) in [(ba, fa, mb, -1.0), (bb, fb, ma, 1.0)] {
        let rays = crate::checks::Bvh::new(onto);
        for (_, face) in body.faces.iter().enumerate().filter(|(k, _)| f.is_none_or(|f| feature_of(body, *k) == f)) {
            for c in face.loops.iter().flat_map(|l| &body.loops[l.ix()].coedges) {
                let e = &body.edges[body.coedges[c.ix()].edge.ix()];
                for i in 0..=32 {
                    let x = e.curve.eval(e.t0 + (e.t1 - e.t0) * i as f64 / 32.0);
                    if let Some((t, _)) = rays.first_hit_before(x, Vec3 { x: 0.0, y: 0.0, z: way }, 1e-6, best.0) {
                        best = (t, x);
                    }
                }
            }
        }
    }
    best
}

/// Where the edges of either part lie on a face of the other.
fn edge_contact(pa: &PartModel, fa: Option<&str>, pb: &PartModel, fb: Option<&str>) -> Vec<Vec3> {
    use ploceus_kernel::{FaceId, uvpoly};
    let mut out = Vec::new();
    for ((p, f), (q, g)) in [((pa, fa), (pb, fb)), ((pb, fb), (pa, fa))] {
        let (Ok((_, bp)), Ok((mq, bq))) = (mesh_of(p, f), mesh_of(q, g)) else { continue };
        // (The faces asked about, each with the box of its facets, which cut inside its curves.)
        let mut boxes: std::collections::BTreeMap<usize, (Vec3, Vec3)> = Default::default();
        for (t, f) in mq.triangles.iter().zip(&mq.tri_face) {
            for x in t.map(|i| mq.positions[i as usize]) {
                let b = boxes.entry(f.ix()).or_insert((x, x));
                *b = (b.0.min(x), b.1.max(x));
            }
        }
        let over = ploceus_geom::v3(0.5, 0.5, 0.5);
        let faces: Vec<_> = boxes
            .into_iter()
            .map(|(k, (lo, hi))| {
                let id = FaceId(k as u32);
                (bq.surface_of(id), uvpoly::FacePoly::new(&uvpoly::face_loops(bq, id), bq.surface_of(id)), lo - over, hi + over)
            })
            .collect();
        let mut seen = std::collections::HashSet::new();
        for (k, face) in bp.faces.iter().enumerate() {
            if f.is_some_and(|f| feature_of(bp, k) != f) {
                continue;
            }
            for c in face.loops.iter().flat_map(|l| &bp.loops[l.ix()].coedges) {
                let id = bp.coedges[c.ix()].edge;
                if !seen.insert(id.ix()) {
                    continue;
                }
                let e = &bp.edges[id.ix()];
                for i in 0..=24 {
                    let x = e.curve.eval(e.t0 + (e.t1 - e.t0) * i as f64 / 24.0);
                    let on = |(s, poly, lo, hi): &(&ploceus_geom::Surface, uvpoly::FacePoly, Vec3, Vec3)| {
                        (0..3).all(|a| lo[a] <= x[a] && x[a] <= hi[a]) && {
                            let uv = s.project(x);
                            let y = s.eval(uv.x, uv.y);
                            y.distance(x) < 0.005 && uvpoly::point_on_face(s, poly, y, 1e-3)
                        }
                    };
                    if faces.iter().any(on) {
                        out.push(x);
                    }
                }
            }
        }
    }
    out
}

/// The gap `g` measured on the meshes near `at`, settled on the exact faces there: facets cut
/// inside curves.
fn on_exact_faces(pa: &PartModel, fa: Option<&str>, pb: &PartModel, fb: Option<&str>, g: f64, at: Vec3) -> Result<f64, String> {
    let (ma, ba) = mesh_of(pa, fa)?;
    let (mb, bb) = mesh_of(pb, fb)?;
    let exact = crate::exact_gap(ba, &ma, bb, &mb, at, g);
    Ok(if exact.is_finite() && (exact - g).abs() < 0.05 { exact } else { g })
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
    let touch = if s.contact >= 0.5 { format!("; where they touch does not count, nor the chamfers and rounds beside it: {}{}", touching_text(&s, pa, pb), no_play(&s)) } else { String::new() };
    let Some((g, p, q, x, y)) = s.gap else {
        return Err(format!("no faces of {} and {} face each other across a gap{touch}", named(pa, &fa, ""), named(pb, &fb, "")));
    };
    let g = on_exact_faces(pa, fa.as_deref(), pb, fb.as_deref(), g, (p + q) * 0.5)?;
    Ok((g, format!(", between `{}.{x}` and `{}.{y}` near {}{touch}", pa.name, pb.name, pt((p + q) * 0.5))))
}
