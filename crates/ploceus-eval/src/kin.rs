//! Joints beyond hinge and slide, worked out from the geometry and traced as a mechanism.
//!
//! ```text
//! assembly {
//!   pinion hinge +z at {x: 0, y: 0, z: 0} range [0, 360]
//!   wheel  gear pinion                 // axis from its gear, ratio from the teeth (−z1/z2)
//!   pulley belt drive                  // same way round, ratio from the pulleys' radii
//!   lifter cam camshaft roller: 3      // slides; its lift read off the cam's outline
//!   nut    screw +z at {…} lead 1.5 range [0, 720]   // or `screw bolt.thread`: its pitch
//!   head   ball at {…} range [0, 30]   // tilts up to 30° every way
//! }
//! ```
//! Couplings become `follows` with the ratio worked out (gears: the teeth of each part's
//! `gear` feature; belts: each pulley's largest round face); a cam follower's travel at every
//! cam angle comes from the cam's outline where the follower meets it (ploceus-sim's
//! `CamProfile`: flat or roller follower). Meshing gears are checked for their centre
//! distance (W0710). The joints are then built into a ploceus-sim `Mechanism` and each driving
//! joint is swept through its range: each joint's range, dead points, and a driver that cannot
//! go on (W0711) are reported as `mechanism:` notes.

use ploceus_geom::math::Math;
use crate::Ev;
use crate::mech::{GearKind, GearSpec};
use crate::motion::{Joint, JointKind};
use ploceus_geom::{Surface, Vec2, Vec3, v2};
use ploceus_kernel::FaceId;
use ploceus_lang::ast::{File, Item};
use ploceus_lang::units::trim;
use ploceus_lang::{Diag, Span};
use ploceus_sim::kinematics::{CamProfile, Follower, JointSpec, Link, Mechanism, SweepSettings};

fn r2(x: f64) -> f64 {
    let v = (x * 100.0).round() / 100.0;
    if v == 0.0 { 0.0 } else { v }
}

/// A table written out over the whole turn (`steps`), its end said too: how far it is on after
/// one turn, where the next goes on from. (A cam's own ends short of the turn, and comes back.)
pub(crate) fn goes_on(t: &[(f64, f64)]) -> Option<f64> {
    let (a, b) = (t.first()?, t.last()?);
    (b.0 - a.0 >= 360.0 - 1e-9).then_some(b.1 - a.1)
}

/// A cam follower's travel at cam angle `deg` from its table (one turn, repeating).
pub(crate) fn cam_at(t: &[(f64, f64)], deg: f64) -> f64 {
    if t.is_empty() {
        return 0.0;
    }
    let a = deg.rem_euclid(360.0);
    let n = t.len();
    if let Some(net) = goes_on(t) {
        let k = t.windows(2).position(|w| a <= w[1].0).unwrap_or(n - 2);
        let ((a0, l0), (a1, l1)) = (t[k], t[k + 1]);
        return (deg / 360.0).floor() * net + l0 + (l1 - l0) * (a - a0) / (a1 - a0);
    }
    for k in 0..n {
        let (a0, l0) = t[k];
        let (a1, l1) = if k + 1 < n { t[k + 1] } else { (t[0].0 + 360.0, t[0].1) };
        if a >= a0 && a <= a1 {
            let f = if a1 > a0 { (a - a0) / (a1 - a0) } else { 0.0 };
            return l0 + (l1 - l0) * f;
        }
    }
    t[0].1
}

/// A ball joint as tilts about four axes across its rest axis (0, 45, 90 and 135 degrees
/// round), each over ± its range, and circling its rest axis tilted all the way and half way
/// (so what stands between those eight directions is met too); any other joint as it is.
pub(crate) fn ball_tilts(j: &Joint) -> Vec<Joint> {
    if j.kind != JointKind::Ball || j.tilt.is_some() {
        return vec![j.clone()];
    }
    let a = j.axis.normalized();
    let u = a.any_perpendicular().normalized();
    let v = a.cross(u);
    let max = j.range.0.abs().max(j.range.1.abs());
    let mut out: Vec<Joint> = (0..4)
        .map(|k| {
            let th = std::f64::consts::FRAC_PI_4 * k as f64;
            let mut c = j.clone();
            c.tilt = Some(u * th.dcos() + v * th.dsin());
            c.range = (-max, max);
            c
        })
        .collect();
    if max > 1e-9 {
        for cone in [max, max / 2.0] {
            let mut c = j.clone();
            c.tilt = Some(u);
            c.cone = Some(cone);
            c.range = (0.0, 360.0);
            out.push(c);
        }
    }
    out
}

/// One gear of a pair: its feature, what it is, where it was placed.
type GearAt = (String, GearSpec, ploceus_geom::Frame);

/// Which gears of two parts run together: those named, else a pair that meshes, else one of
/// the same module whose axes are nearest the right distance, else the first of each.
pub(crate) fn pair_of(ev: &Ev, leader: usize, named: Option<&str>, driven: usize) -> (Option<GearAt>, Option<GearAt>) {
    let mut a = crate::mech::gears_of(ev, leader);
    let b = crate::mech::gears_of(ev, driven);
    if let Some(n) = named {
        a.retain(|g| g.0 == n);
    }
    if a.len() * b.len() > 1 {
        let mut best: Option<(f64, usize, usize)> = None;
        for (i, x) in a.iter().enumerate() {
            for (k, y) in b.iter().enumerate() {
                let off = y.2.origin - x.2.origin;
                let apart = (off - x.2.z * off.dot(x.2.z)).length();
                let want = match (&x.1.kind, &y.1.kind) {
                    (GearKind::Rack, _) | (_, GearKind::Rack) => apart,
                    (GearKind::Ring, _) | (_, GearKind::Ring) => (x.1.rp() - y.1.rp()).abs(),
                    _ => x.1.rp() + y.1.rp(),
                };
                // How far from meshing they are placed: bevels meet at their cones' apexes.
                let apex = |g: &GearAt| g.2.origin + g.2.z * (g.1.rp() / g.1.cone.dtan());
                let miss = if matches!((&x.1.kind, &y.1.kind), (GearKind::Bevel, GearKind::Bevel)) { apex(x).distance(apex(y)) } else { (apart - want).abs() };
                let score = if crate::mech::check_meshes(ev, (leader, &x.0), (driven, &y.0)).is_ok_and(|r| r.0) { 0.0 } else { 1.0 + miss + if (x.1.m - y.1.m).abs() > 1e-9 { 1e6 } else { 0.0 } };
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, i, k));
                }
            }
        }
        let (_, i, k) = best.unwrap_or_default();
        return (Some(a.swap_remove(i)), b.into_iter().nth(k));
    }
    (a.into_iter().next(), b.into_iter().next())
}

/// How far the driven joint goes for one unit of its leader (degrees and mm), from the two
/// gears: the teeth of both move alike where they touch, whichever way each joint counts.
fn mesh_ratio(lead: &GearAt, lj: &Joint, mine: &GearAt, j: &Joint) -> Result<f64, String> {
    let ((_, g1, f1), (_, g2, f2)) = (lead, mine);
    let (k1, k2) = (lj.axis.normalized(), j.axis.normalized());
    let across = |k: Vec3, d: Vec3| d - k * d.dot(k);
    let deg = std::f64::consts::PI / 180.0;
    // A rack: it moves as the pinion's pitch circle does at its pitch line (−y of the rack, from
    // the pinion).
    let along = |rack: &GearAt, slide: Vec3, pinion: &GearAt, k: Vec3| -> Result<f64, String> {
        let v = k.cross(-rack.2.y).dot(slide) * pinion.1.rp() * deg;
        if v.abs() < 0.5 * pinion.1.rp() * deg { Err("the rack does not slide along its teeth (its own x)".into()) } else { Ok(v) }
    };
    match (&g1.kind, &g2.kind) {
        (GearKind::Rack, GearKind::Rack) => return Err("two racks do not run on each other".into()),
        (_, GearKind::Rack) => {
            return if lj.turns() && !j.turns() { along(mine, k2, lead, k1) } else { Err("a pinion turns (a hinge) and its rack slides".into()) };
        }
        (GearKind::Rack, _) => {
            return if j.turns() && !lj.turns() { along(lead, k1, mine, k2).map(|v| 1.0 / v) } else { Err("a pinion turns (a hinge) and its rack slides".into()) };
        }
        _ => {}
    }
    if !lj.turns() || !j.turns() {
        return Err("gears turn on hinges; only a `rack` slides".into());
    }
    let c = f2.origin - f1.origin;
    // A worm's thread moves along its axis as it turns, by its lead a turn; the wheel's teeth go
    // with it.
    let worm = |w: &GearSpec, kw: Vec3, wheel: &GearSpec, kg: Vec3, to: Vec3| -> Option<f64> {
        let u = across(kw, to).try_normalized()?;
        let hand = if w.back < 0.0 { 1.0 } else { -1.0 };
        let v = hand * w.starts as f64 * w.m / 2.0;
        let at = kg.cross(-u).dot(kw) * wheel.rp();
        (at.abs() > 1e-6).then(|| (v / at).signum() * w.starts as f64 / wheel.teeth as f64)
    };
    match (&g1.kind, &g2.kind) {
        (GearKind::Worm, GearKind::Worm) => return Err("two worms do not run on each other".into()),
        (GearKind::Worm, _) => return worm(g1, k1, g2, k2, c).ok_or_else(|| "a worm's wheel turns about an axis square to the worm's".to_string()),
        (_, GearKind::Worm) => return worm(g2, k2, g1, k1, -c).map(|r| 1.0 / r).ok_or_else(|| "a worm's wheel turns about an axis square to the worm's".to_string()),
        _ => {}
    }
    let (Some(u1), Some(u2)) = (across(k1, c).try_normalized(), across(k2, -c).try_normalized()) else {
        return Err("the two gears turn about one axis".into());
    };
    // From each centre to where they touch: toward the other, but for a pinion in a ring, where
    // both look the way the ring does.
    let (p1, p2) = match (&g1.kind, &g2.kind) {
        (GearKind::Ring, _) => (u1, -u2),
        (_, GearKind::Ring) => (-u1, u2),
        _ => (u1, u2),
    };
    let (t1, t2) = (k1.cross(p1), k2.cross(p2));
    let same = t1.dot(t2);
    if same.abs() < 0.1 {
        return Err("their teeth do not move the same way where they meet".into());
    }
    Ok(same.signum() * g1.teeth as f64 / g2.teeth as f64)
}

/// Whose joint turns a gear: its own, or that of what it is fixed to (`wheel with shaft`).
pub(crate) fn turned_by<'a>(joints: &'a [Joint], gear: &str) -> Option<&'a Joint> {
    joints.iter().find(|j| j.part == gear).or_else(|| joints.iter().find(|j| j.carries.iter().any(|c| c == gear)))
}

/// Two gears of which one rides on a turning part (a planet on its carrier): how the driven one
/// turns, as the joint it goes with and its ratio, and the leader as a hinge to mesh with.
///
/// Seen from the carrier both only turn, by their teeth. A gear off the carrier, on the same
/// axis, turns there by its own turn less the carrier's: backwards by the carrier's when it
/// stands still. Everything must come from one input, or the ratio is not one number.
struct Rides {
    follows: (String, f64),
    leader: Joint,
}

/// `None`: neither rides on a part the other does not (their joints say it all).
fn rides(joints: &[Joint], k: usize, leader: &str, lead: &GearAt, mine: &GearAt) -> Option<Result<Rides, String>> {
    let j = &joints[k];
    let find = |n: &str| joints.iter().find(|x| x.part == n);
    let lj = turned_by(joints, leader);
    let above = lj.and_then(|l| l.parent.clone());
    if above == j.parent {
        return None;
    }
    Some((|| {
        // The carrier: the one the other gear is not on, but beside.
        let mine_on = j.parent.as_deref().and_then(find);
        let theirs_on = above.as_deref().and_then(find);
        let c = match (mine_on, theirs_on) {
            (Some(c), _) if c.parent == above => c,
            (_, Some(c)) if c.parent == j.parent => c,
            _ => return Err("they ride on parts that turn about different centres".to_string()),
        };
        let driven_rides = j.parent.as_deref() == Some(c.part.as_str());
        if lj.is_some_and(|l| l.part == c.part) {
            return Err(format!("`{leader}` is fixed to `{}`, which `{}` rides on: teeth that mesh there hold it still", c.part, j.part));
        }
        if c.part == j.part {
            return Err(format!("`{leader}` rides on it: turn `{leader}`, and give `{}` the ratio it goes round at", j.part));
        }
        if !c.turns() {
            return Err(format!("`{}` does not turn", c.part));
        }
        let a = c.axis.normalized();
        // The gear off the carrier turns about the carrier's own axis, or it does not stay in mesh.
        let (off, name, at, axis) = if driven_rides { (lj, leader, lj.map_or(lead.2.origin, |l| l.point), lj.map_or(lead.2.z, |l| l.axis)) } else { (Some(j), j.part.as_str(), j.point, j.axis) };
        let q = at - c.point;
        let miss = (q - a * q.dot(a)).length();
        if miss > 0.05 * lead.1.m || axis.normalized().dot(a).abs() < 1.0 - 1e-6 {
            return Err(format!("`{name}` is not on the axis `{}` turns about, so `{}` rolls away from it", c.part, if driven_rides { j.part.as_str() } else { leader }));
        }
        let way = off.map_or(1.0, |o| o.axis.normalized().dot(a).signum());
        // Both as hinges of the carrier's frame.
        let about = |point: Vec3| Joint { part: name.to_string(), kind: JointKind::Hinge, lead: 0.0, axis: a, point, ..c.clone() };
        let (lead_in, mine_in) = if driven_rides { (about(at), j.clone()) } else { (lj.cloned().ok_or("it does not move")?, about(at)) };
        let teeth = mesh_ratio(lead, &lead_in, mine, &mine_in)?;
        // How far each goes for one unit of the carrier.
        let per = |part: &str| -> Result<f64, String> {
            let (root_c, kc) = root_of(joints, &c.part, &j.part)?;
            let (root, kp) = root_of(joints, part, &j.part)?;
            if root != root_c {
                return Err(format!("`{root}` and `{root_c}` each move by themselves, so how far `{}` goes for one of them is not one number: let one follow the other (or say `follows` with the ratio)", j.part));
            }
            Ok(kp / kc)
        };
        let ratio = match (driven_rides, lj) {
            (true, None) => -teeth,
            (true, Some(l)) => teeth * (way * per(&l.part)? - 1.0),
            (false, Some(l)) => way * (1.0 + teeth * per(&l.part)?),
            (false, None) => return Err("it does not move".into()),
        };
        Ok(Rides { follows: (c.part.clone(), ratio), leader: lead_in })
    })())
}

/// The joint that moves `part` by gears, belts and ratios, and how far `part` goes for one unit of
/// it. Not through `not`, whose own ratio is being worked out.
fn root_of(joints: &[Joint], part: &str, not: &str) -> Result<(String, f64), String> {
    let (mut at, mut k) = (part.to_string(), 1.0);
    for _ in 0..=joints.len() {
        let j = joints.iter().find(|j| j.part == at).ok_or_else(|| format!("`{at}` does not move"))?;
        if j.part == not {
            return Err(format!("`{part}` is itself moved by `{not}`"));
        }
        let Some((l, r)) = &j.follows else { return Ok((at, k)) };
        if j.cam.is_some() || !r.is_finite() || *r == 0.0 {
            return Err(format!("how far `{}` goes is not a fixed part of `{l}`'s turn", j.part));
        }
        k *= r;
        at = l.clone();
    }
    Err(format!("`{part}` follows itself"))
}

/// The radius of a part's largest round face about the axis through `p` along `d` (a
/// pulley's rim), or of its furthest point from that axis.
fn radius_about(ev: &Ev, part: usize, p: Vec3, d: Vec3) -> Option<f64> {
    let b = ev.parts[part].body.as_ref()?;
    let mut best: Option<f64> = None;
    for i in 0..b.faces.len() {
        if let Surface::Cylinder { frame, radius } = b.surface_of(FaceId(i as u32)) {
            let q = frame.origin - p;
            if frame.z.dot(d).abs() > 1.0 - 1e-6 && (q - d * q.dot(d)).length() < 1e-3 && best.is_none_or(|r| *radius > r) {
                best = Some(*radius);
            }
        }
    }
    best.or_else(|| {
        let m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.3 });
        m.positions.iter().map(|x| {
            let q = *x - p;
            (q - d * q.dot(d)).length()
        }).fold(None, |a: Option<f64>, r| Some(a.map_or(r, |a| a.max(r))))
    })
}

/// Whether a line of `part` has an error of its own.
fn not_built(ev: &Ev, part: &str) -> bool {
    ev.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error && d.path.as_deref().is_some_and(|p| p.strip_prefix(part).is_some_and(|r| r.starts_with('.'))))
}

/// Whether how far `j` is turned by the gear it meshes with could not be worked out.
pub(crate) fn unknown(ev: &Ev, j: &Joint) -> bool {
    let Some((_, leader, _)) = j.coupling.as_ref().filter(|c| c.0 == "gear") else { return false };
    not_built(ev, &j.part) || not_built(ev, leader) || ev.diags.iter().any(|d| d.code == "E0713" && d.path.as_deref() == Some(j.part.as_str()))
}

/// Two gears at the right distance whose teeth overlap as built: the smallest turn of the
/// driven one (degrees, about its axis) after which they do not, if one in a tooth's pitch does.
/// `leader_turn`: the leader as it will be once its own advice is taken (turned that far about
/// its axis), so the advice down a gear train holds when every line of it is taken.
fn clashing_phase(ev: &Ev, driven: usize, leader: Option<usize>, j: &Joint, teeth: u32, leader_turn: Option<(&Joint, f64)>) -> Option<Option<f64>> {
    let (Some(a), Some(b)) = (ev.parts[driven].body.as_ref(), leader.and_then(|l| ev.parts[l].body.as_ref())) else { return None };
    let mp = ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.2 };
    let tb = crate::checks::cached_bvh(b, crate::reads::body_key(b), &mp);
    let ta = crate::checks::cached_bvh(a, crate::reads::body_key(a), &mp);
    let hinge = Joint { kind: JointKind::Hinge, lead: 0.0, ..j.clone() };
    let lpose = leader_turn.map_or(ploceus_geom::Frame::WORLD, |(lj, t)| Joint { kind: JointKind::Hinge, lead: 0.0, ..lj.clone() }.pose(t));
    let clash = |deg: f64| crate::checks::meshes_may_overlap_posed(&ta, &hinge.pose(deg), &tb, &lpose);
    if !clash(0.0) {
        return None;
    }
    let pitch = 360.0 / teeth as f64;
    Some((1..16).map(|i| pitch * i as f64 / 16.0).map(|d| if d > pitch / 2.0 { d - pitch } else { d }).filter(|d| !clash(*d)).min_by(|x, y| x.abs().total_cmp(&y.abs())))
}

/// The way a part is made to turn: the axis of its first feature (a gear's or a pulley's).
fn own_axis(ev: &Ev, part: usize) -> Option<(Vec3, Vec3)> {
    let f = ev.parts[part].feats.first()?.instances.first()?.frame;
    Some((f.origin, f.z))
}

/// Convex hull of points in a plane (counter-clockwise).
fn hull(mut pts: Vec<Vec2>) -> Vec<Vec2> {
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup_by(|a, b| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9);
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut lower: Vec<Vec2> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<Vec2> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// What a cam's follower meets: the cam's outline in its plane (about its axis, at angle 0),
/// over the band of the axis the follower spans; and the follower's line's direction there.
struct CamSetup {
    profile: CamProfile,
    /// How far the follower's nearest point is from the cam at 0 (mm, + for a gap).
    gap: f64,
}

fn cam_setup(ev: &Ev, cam: &Joint, follower: &Joint, roller: Option<f64>) -> Result<CamSetup, String> {
    let ci = *ev.part_index.get(&cam.part).ok_or("no cam part")?;
    let fi = *ev.part_index.get(&follower.part).ok_or("no follower part")?;
    let (Some(cb), Some(fb)) = (ev.parts[ci].body.as_ref(), ev.parts[fi].body.as_ref()) else { return Err("the cam or its follower did not build".into()) };
    let k = cam.axis.normalized();
    let o = cam.point;
    let d = follower.axis - k * follower.axis.dot(k);
    let d = d.try_normalized().filter(|_| d.length() > 1e-6).ok_or_else(|| format!("`{}` slides along the cam's own axis: a cam pushes its follower across its axis", follower.part))?;
    let mp = ploceus_kernel::MeshParams { chord_tol: 0.002, max_angle: 0.05 };
    let (cm, fm) = (ploceus_kernel::tessellate(cb, &mp), ploceus_kernel::tessellate(fb, &mp));
    // The band along the cam's axis where the follower is.
    let (lo, hi) = fm.positions.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| ((*p - o).dot(k).min(l), (*p - o).dot(k).max(h)));
    let u = d;
    let v = k.cross(u);
    // (Its triangles cut to the band. What only touches the follower's side, a flange or the next cam, is no part of it.)
    let hair = (1e-3 * (hi - lo)).min(1e-3);
    let band = [lo + hair, hi - hair];
    let mut pts: Vec<Vec2> = Vec::new();
    for t in &cm.triangles {
        let c = t.map(|i| cm.positions[i as usize] - o);
        for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
            let (x, y) = (a.dot(k), b.dot(k));
            if x >= band[0] && x <= band[1] {
                pts.push(v2(a.dot(u), a.dot(v)));
            }
            for z in band.into_iter().filter(|z| (x - z) * (y - z) < 0.0) {
                let p = a + (b - a) * ((z - x) / (y - x));
                pts.push(v2(p.dot(u), p.dot(v)));
            }
        }
    }
    // Side by side, they do not meet at all: how far it would go is told by the whole cam.
    let pts = if pts.len() < 3 { cm.positions.iter().map(|p| { let q = *p - o; v2(q.dot(u), q.dot(v)) }).collect() } else { pts };
    let outline = hull(pts);
    if outline.len() < 3 {
        return Err(format!("`{}` has no outline round its axis to push with", cam.part));
    }
    let follower_kind = roller.map_or(Follower::Flat, Follower::Roller);
    let profile = CamProfile::Outline { points: outline, follower: follower_kind, direction: 0.0 };
    // The follower's nearest point to the cam along its line.
    let near = fm.positions.iter().map(|p| (*p - o).dot(u)).fold(f64::INFINITY, f64::min);
    let reach = profile.lift(0.0) - roller.unwrap_or(0.0);
    Ok(CamSetup { profile, gap: near - reach })
}

/// Work out what the geometry says about each coupled joint: a gear's axis and ratio from its
/// teeth, a belt's from the pulleys, a cam follower's travel from the cam's outline.
pub(crate) fn resolve(ev: &mut Ev, file: &File, joints: &mut [Joint]) {
    // Which joints had their axis written (`hinge +z at …`), so it is not taken from the part.
    let written: Vec<String> = file
        .items
        .iter()
        .filter_map(|i| if let Item::Assembly { lines, .. } = i { Some(lines) } else { None })
        .flatten()
        .filter(|s| s.clauses.iter().any(|c| matches!(c.kw.name.as_str(), "hinge" | "slide" | "screw") && c.value.is_some()))
        .map(|s| s.subject.name.clone())
        .collect();
    let span_of = |name: &str| -> Span {
        file.items
            .iter()
            .filter_map(|i| if let Item::Assembly { lines, .. } = i { Some(lines) } else { None })
            .flatten()
            .find(|s| s.subject.name == name)
            .map_or(Span::default(), |s| s.span)
    };
    // The turn advised for each gear built tooth on tooth (its teeth into its leader's gaps).
    let mut advised: Vec<(String, f64)> = Vec::new();
    // A leader before what it drives: a gear's axis and way round come from its own line.
    // And what either rides on before both (a planet's carrier).
    let after: Vec<Vec<usize>> = joints
        .iter()
        .map(|j| {
            let at = |n: &String| joints.iter().position(|x| x.part == *n);
            let leader = j.coupling.as_ref().and(j.follows.as_ref()).and_then(|f| at(&f.0));
            let on = |j: &Joint| j.parent.as_ref().and_then(at);
            let mut deps: Vec<usize> = leader.into_iter().collect();
            if j.coupling.is_some() {
                deps.extend(on(j));
                deps.extend(leader.and_then(|l| on(&joints[l])));
            }
            deps
        })
        .collect();
    let mut depth = vec![0usize; joints.len()];
    for _ in 0..joints.len() {
        depth = after.iter().map(|d| d.iter().map(|&d| (1 + depth[d]).min(joints.len())).max().unwrap_or(0)).collect();
    }
    let mut order: Vec<usize> = (0..joints.len()).collect();
    order.sort_by_key(|&k| depth[k]);
    for k in order {
        let Some((word, leader, named)) = joints[k].coupling.clone() else { continue };
        let part = joints[k].part.clone();
        let span = span_of(&part);
        let Some(&fi) = ev.part_index.get(&part) else { continue };
        // (A gear fixed to a shaft, `wheel with shaft`: the shaft has the joint, the wheel the teeth.)
        let mover = joints[k].follows.as_ref().map_or(leader.clone(), |f| f.0.clone());
        let mut lead_joint = joints.iter().find(|j| j.part == mover).cloned();
        let mut goes_with = mover.clone();
        let li = ev.part_index.get(&leader).copied();
        let explicit = joints[k].follows.as_ref().map(|f| f.1).filter(|r| r.is_finite());
        let fail = |ev: &mut Ev, msg: String, fix: String| ev.diags.push(Diag::error("E0713", msg, span).path(part.clone()).fix(fix));
        match word.as_str() {
            "gear" => {
                let (theirs, mine) = match li {
                    Some(li) => pair_of(ev, li, named.as_deref(), fi),
                    None => (None, crate::mech::gears_of(ev, fi).into_iter().next()),
                };
                if let (Some(c), Some(t)) = (&mut joints[k].coupling, &theirs) {
                    c.2 = Some(t.0.clone());
                }
                if let Some(n) = named.as_deref().filter(|_| theirs.is_none() && explicit.is_none()) {
                    let have: Vec<String> = li.map(|i| crate::mech::gears_of(ev, i)).unwrap_or_default().iter().map(|g| format!("`{leader}.{}`", g.0)).collect();
                    fail(ev, format!("`{leader}.{n}` is not a gear{}", if have.is_empty() { String::new() } else { format!(" (its gears: {})", have.join(", ")) }), format!("name one of `{leader}`'s gears, or only the part: `{part} gear {leader}`"));
                    joints[k].follows = Some((mover.clone(), 1.0));
                    continue;
                }
                if !written.contains(&part)
                    && let Some((_, g, fr)) = &mine
                {
                    // A rack slides along its teeth; a gear turns about its axis.
                    if g.kind == GearKind::Rack {
                        joints[k].kind = JointKind::Slide;
                        joints[k].axis = fr.x;
                        joints[k].point = Vec3::ZERO;
                    } else {
                        joints[k].axis = fr.z;
                        joints[k].point = fr.origin;
                    }
                }
                // (A gear that did not build has its own error, which is the one to fix.)
                let not_made = |ev: &mut Ev, who: &str| if !not_built(ev, who) { fail(ev, format!("`{who}` is not made with a gear shape, so its teeth are not known"), format!("make it with `gear(teeth: …, module: …)` (or `ring_gear`, `bevel_gear`, `rack`, `worm`), or give the ratio: `{part} gear {leader} ratio -0.5`")) };
                // One of the two on a turning part the other is not on.
                let ridden = match (explicit, &mine, &theirs) {
                    (None, Some(m), Some(t)) => rides(joints, k, &leader, t, m),
                    _ => None,
                };
                let ratio = match (explicit, &mine, &theirs, &lead_joint) {
                    (Some(r), ..) => r,
                    (None, Some(m), Some(t), _) if let Some(r) = ridden => match r {
                        Ok(r) => {
                            lead_joint = Some(r.leader);
                            goes_with = r.follows.0;
                            r.follows.1
                        }
                        Err(why) => {
                            fail(ev, format!("`{part}` cannot be turned by `{leader}`: {why}"), format!("put both on the carrier's axis or on the carrier so they mesh (`check meshes({leader}.{}, {part}.{})` says how), or give the turn yourself: `{part} … follows <carrier> ratio 2.5`", t.0, m.0));
                            1.0
                        }
                    },
                    (None, None, ..) => {
                        not_made(ev, &part);
                        1.0
                    }
                    (None, _, None, _) => {
                        not_made(ev, &leader);
                        1.0
                    }
                    // (A leader that does not move is told of where the joints are checked.)
                    (None, _, _, None) => 1.0,
                    (None, Some(m), Some(t), Some(lj)) => match mesh_ratio(t, lj, m, &joints[k]) {
                        Ok(r) => r,
                        Err(why) => {
                            fail(ev, format!("`{part}` cannot be turned by `{leader}`: {why}"), format!("place the two so they mesh (`check meshes({leader}.{}, {part}.{})` says how), or give the ratio: `{part} gear {leader} ratio -0.5`", t.0, m.0));
                            1.0
                        }
                    },
                };
                joints[k].follows = Some((goes_with, ratio));
                let spur = |g: &Option<GearAt>| g.as_ref().filter(|g| g.1.kind == GearKind::Spur).map(|g| (g.1.teeth as u32, g.1.m, g.2));
                // Other kinds, by what `check meshes` knows of them.
                if let (Some(m), Some(t), Some(li)) = (&mine, &theirs, li)
                    && (spur(&mine).is_none() || spur(&theirs).is_none())
                    && let Ok((false, why)) = crate::mech::check_meshes(ev, (li, &t.0), (fi, &m.0))
                {
                    ev.diags.push(Diag::warning("W0710", format!("`{part}` and `{leader}` do not mesh: {why}"), span).path(part.clone()).fix(format!("change what it says, then `check meshes({leader}.{}, {part}.{})`", t.0, m.0)));
                }
                let named = theirs.as_ref().zip(mine.as_ref()).map(|(t, m)| (t.0.clone(), m.0.clone()));
                let (mine, theirs) = (spur(&mine), spur(&theirs));
                // Do they mesh? Parallel axes, as far apart as their pitch radii add up to.
                if let (Some((z2, m2, _)), Some((z1, m1, _)), Some(lj)) = (mine, theirs, &lead_joint) {
                    let (a, b) = (lj.axis.normalized(), joints[k].axis.normalized());
                    let q = joints[k].point - lj.point;
                    let dist = (q - a * q.dot(a)).length();
                    let want = (m1 * z1 as f64 + m2 * z2 as f64) / 2.0;
                    if (m1 - m2).abs() > 1e-9 {
                        ev.diags.push(Diag::warning("W0710", format!("`{part}` (module {}) and `{leader}` (module {}) do not mesh: gears that mesh have one module", trim(m2), trim(m1)), span).path(part.clone()).fix(format!("make both module {}", trim(m1))));
                    } else if a.dot(b).abs() < 1.0 - 1e-6 {
                        ev.diags.push(Diag::warning("W0710", format!("`{part}` and `{leader}` turn about axes that are not parallel, so spur gears do not mesh"), span).path(part.clone()).fix("turn both about parallel axes"));
                    } else if (dist - want).abs() > 0.05 * m1 {
                        let toward = if q.length() > 1e-9 { (q - a * q.dot(a)).normalized() } else { a.any_perpendicular().normalized() };
                        let at = lj.point + toward * want + a * q.dot(a);
                        ev.diags.push(
                            Diag::warning(
                                "W0710",
                                format!(
                                    "`{part}` ({z2} teeth) and `{leader}` ({z1} teeth) do not mesh: their axes are {} mm apart, but module {} gears mesh at {} mm (half of {} x ({z1} + {z2})); {}",
                                    trim(r2(dist)), trim(m1), trim(r2(want)), trim(m1),
                                    if dist > want { "too far apart, the teeth do not reach" } else { "too close, the teeth run into each other" }
                                ),
                                span,
                            )
                            .path(part.clone())
                            .fix(format!("put `{part}`'s axis at ({}, {}, {}): {} mm from `{leader}`'s", trim(r2(at.x)), trim(r2(at.y)), trim(r2(at.z)), trim(r2(want)))),
                        );
                    } else if let Some(free) = clashing_phase(ev, fi, li, &joints[k], z2, advised.iter().find(|a| a.0 == leader).map(|a| (lj, a.1)))
                        // Teeth with no play between them touch however they are turned: then
                        // where a tooth is toward the other says which way, if any.
                        && let Some(turn) = free.or_else(|| named.as_ref().and_then(|(t, m)| crate::mech::phase_off(ev, (li?, t), (fi, m))).filter(|_| !advised.iter().any(|a| a.0 == leader)))
                    {
                        advised.push((part.clone(), turn));
                        // At the right distance, but tooth on tooth: turned part of a tooth, they mesh.
                        ev.diags.push(
                            Diag::warning("W0710", format!("`{part}` and `{leader}` are the right distance apart, but as built their teeth run into each other: `{part}` is turned so a tooth meets a tooth"), span)
                                .path(part.clone())
                                .fix(format!("turn `{part}` by {} degrees about its axis (add `spin {}` to its gear line, after its `at`), so its teeth sit in `{leader}`'s gaps", trim(r2(turn)), trim(r2(turn)))),
                        );
                    }
                }
            }
            "belt" => {
                if !written.contains(&part)
                    && let Some((p, d)) = own_axis(ev, fi)
                {
                    joints[k].axis = d;
                    joints[k].point = p;
                }
                let ratio = match (explicit, li, &lead_joint) {
                    (Some(r), _, _) => r,
                    (None, Some(li), Some(lj)) => {
                        let r1 = radius_about(ev, li, lj.point, lj.axis);
                        let r2 = radius_about(ev, fi, joints[k].point, joints[k].axis);
                        match (r1, r2) {
                            (Some(a), Some(b)) if b > 1e-9 => a / b,
                            _ => 1.0,
                        }
                    }
                    _ => 1.0,
                };
                joints[k].follows = Some((mover.clone(), ratio));
            }
            "cam" => {
                if joints[k].kind != JointKind::Slide {
                    fail(ev, format!("a cam pushes its follower along a line: `{part}` must slide"), format!("`{part} slide +z cam {leader}` (or leave the way out: it slides away from the cam's axis)"));
                    joints[k].follows = Some((mover.clone(), 0.0));
                    continue;
                }
                let Some(lj) = lead_joint.clone() else {
                    joints[k].follows = Some((mover.clone(), 0.0));
                    continue;
                };
                if lj.kind != JointKind::Hinge {
                    fail(ev, format!("`{leader}` must turn to be a cam (a hinge)"), format!("`{leader} hinge +z at {{…}}`"));
                    joints[k].follows = Some((mover.clone(), 0.0));
                    continue;
                }
                // The follower slides away from the cam's axis unless the line says which way.
                if !written.contains(&part)
                    && let (Some(c), Some(fc)) = (li.and_then(|i| ev.parts[i].mass_props()), ev.parts[fi].mass_props())
                {
                    let a = lj.axis.normalized();
                    let q = fc.centroid - lj.point;
                    let _ = c;
                    if let Some(d) = (q - a * q.dot(a)).try_normalized() {
                        joints[k].axis = d;
                    }
                }
                // (A cam riding on its shaft pushes with its own outline, not the shaft's.)
                let disc = Joint { part: leader.clone(), ..lj.clone() };
                match cam_setup(ev, &disc, &joints[k], joints[k].roller) {
                    Ok(cs) => {
                        let l0 = cs.profile.lift(0.0);
                        let table: Vec<(f64, f64)> = (0..180).map(|i| {
                            let deg = 2.0 * i as f64;
                            (deg, cs.profile.lift(deg.to_radians()) - l0)
                        }).collect();
                        joints[k].cam = Some(table);
                        joints[k].follows = Some((mover.clone(), 0.0));
                        if cs.gap.abs() > 0.05 {
                            let what = if cs.gap > 0.0 { format!("{} mm clear of it", trim(r2(cs.gap))) } else { format!("{} mm into it", trim(r2(-cs.gap))) };
                            ev.diags.push(
                                Diag::warning("W0710", format!("`{part}` rests on the cam `{leader}`, but as built it is {what} at the cam's 0°: its travel is counted from touching"), span)
                                    .path(part.clone())
                                    .fix(format!("move `{part}` {} mm {} so it touches the cam", trim(r2(cs.gap.abs())), if cs.gap > 0.0 { "toward the cam" } else { "away from the cam" })),
                            );
                        }
                    }
                    Err(why) => {
                        fail(ev, why, format!("a cam turns on a hinge and its follower slides across the cam's axis: `{leader} hinge +z at {{…}}`, `{part} slide +x cam {leader}`"));
                        joints[k].follows = Some((mover.clone(), 0.0));
                    }
                }
            }
            _ => {}
        }
    }
}

/// The joints as a ploceus-sim mechanism, swept from each driving joint: each driven joint's
/// range and dead points, and a driver that cannot go through its range (W0711).
pub(crate) fn mechanism(ev: &Ev, joints: &[Joint], spans: &[(String, Span)]) -> (Vec<crate::Note>, Vec<Diag>) {
    let mut notes = Vec::new();
    let mut diags = Vec::new();
    let interesting = joints.iter().any(|j| j.follows.is_some() || j.kind == JointKind::Screw);
    if !interesting {
        return (notes, diags);
    }
    let mut m = Mechanism::new();
    m.ground_name = "the frame".into();
    let links: Vec<usize> = joints.iter().map(|j| m.add_link(Link::new(&j.part))).collect();
    let link_of = |name: &str| joints.iter().position(|j| j.part == name).map(|i| links[i]);
    let mut spec_of: Vec<Option<usize>> = vec![None; joints.len()];
    for (i, j) in joints.iter().enumerate() {
        let a = j.parent.as_deref().and_then(link_of);
        let centre = ev.part_index.get(&j.part).and_then(|&k| ev.parts[k].mass_props()).map_or(j.point, |mp| mp.centroid);
        let spec = match j.kind {
            JointKind::Hinge => JointSpec::revolute(&j.part, a, links[i], j.point, j.axis),
            JointKind::Slide => JointSpec::prismatic(&j.part, a, links[i], centre, j.axis),
            JointKind::Screw => JointSpec::screw(&j.part, a, links[i], j.point, j.axis, j.lead),
            JointKind::Ball => JointSpec::ball(&j.part, a, links[i], j.point),
        };
        spec_of[i] = Some(m.add_joint(spec));
    }
    for (i, j) in joints.iter().enumerate() {
        let Some((leader, ratio)) = &j.follows else { continue };
        let Some(li) = joints.iter().position(|x| x.part == *leader) else { continue };
        let (Some(d), Some(f)) = (spec_of[li], spec_of[i]) else { continue };
        let (lt, ft) = (joints[li].turns(), j.turns());
        let name = format!("{} to {}", leader, j.part);
        let spec = match (&j.cam, j.coupling.as_ref().map(|c| c.0.as_str())) {
            (Some(t), _) => JointSpec::cam(&name, d, f, CamProfile::Table(t.iter().map(|(a, l)| (a.to_radians(), if j.turns() { l.to_radians() } else { *l })).collect())),
            (None, Some("gear")) if lt && ft => JointSpec::gear(&name, d, f, *ratio),
            (None, Some("belt")) if lt && ft => JointSpec::belt(&name, d, f, *ratio),
            _ => {
                // Values in degrees and mm here, radians and mm in the mechanism.
                let k = match (lt, ft) {
                    (true, false) => ratio * 180.0 / std::f64::consts::PI,
                    (false, true) => ratio * std::f64::consts::PI / 180.0,
                    _ => *ratio,
                };
                JointSpec::coupled(&name, d, f, k, 0.0)
            }
        };
        m.add_joint(spec);
    }
    for (i, j) in joints.iter().enumerate() {
        if j.follows.is_some() || j.kind == JointKind::Ball {
            continue;
        }
        // Everything it drives, down gear trains and belts (`c gear b`, `b gear a`).
        let driven: Vec<&Joint> = joints.iter().filter(|x| crate::motion::follow_chain(joints, x, &j.part).is_some()).collect();
        if driven.is_empty() && j.kind != JointKind::Screw {
            continue;
        }
        let Some(d) = spec_of[i] else { continue };
        let conv = |v: f64| if j.turns() { v.to_radians() } else { v };
        let set = SweepSettings { steps: 90, ..SweepSettings::default() };
        let sw = sweep(&m, d, conv(j.range.0), conv(j.range.1), &set);
        let lines = sw.lines();
        let span = spans.iter().find(|s| s.0 == j.part).map_or(Span::default(), |s| s.1);
        let mut parts: Vec<String> = Vec::new();
        let round = if j.endless { ", round and round" } else { "" };
        parts.push(format!("driven by `{}` from {}{u} to {}{u}{round}", j.part, trim(r2(j.range.0)), trim(r2(j.range.1)), u = j.unit()));
        if j.kind == JointKind::Screw {
            parts.push(format!("`{}` advances {} mm along {} over that ({} mm a turn)", j.part, trim(r2(j.lead * (j.range.1 - j.range.0) / 360.0)), axis_word(j.axis), trim(r2(j.lead))));
        }
        for l in lines.iter().skip(1) {
            // Round and round, a geared part has no range: its ratio below says how it turns.
            let geared = j.endless && driven.iter().any(|f| f.cam.is_none() && f.turns() && f.follows.is_some() && l.starts_with(&format!("`{}` ", f.part)));
            // One it does not drive stays where it is set: what the solver let it slip is no range.
            let idle = joints.iter().any(|f| f.part != j.part && l.starts_with(&format!("`{}` ", f.part)) && !driven.iter().any(|d| d.part == f.part));
            if l.starts_with('`') && l.contains(" ranges ") && !geared && !idle {
                parts.push(l.clone());
            }
        }
        for f in &driven {
            if let Some(net) = f.steps() {
                parts.push(format!("`{}` follows `{}` in steps: {}{} on for each turn", f.part, f.follows.as_ref().map_or(j.part.as_str(), |x| &x.0), trim(r2(net)), f.unit()));
            } else if let Some(t) = &f.cam {
                let (mut lo, mut hi, mut alo, mut ahi) = (f64::INFINITY, f64::NEG_INFINITY, 0.0, 0.0);
                for &(a, l) in t {
                    if l < lo {
                        lo = l;
                        alo = a;
                    }
                    if l > hi {
                        hi = l;
                        ahi = a;
                    }
                }
                parts.push(format!("cam `{}` lifts `{}` from {} mm (at {}°) to {} mm (at {}°) per turn", j.part, f.part, trim(r2(lo)), trim(r2(alo)), trim(r2(hi)), trim(r2(ahi))));
            } else if let Some((_, r)) = &f.follows {
                let how = match f.coupling.as_ref().map(|c| c.0.as_str()) {
                    // (Its ratio is to the carrier's turn, not to the gear's it meshes with.)
                    Some("gear") if f.coupling.as_ref().is_some_and(|c| turned_by(joints, &c.1).is_none_or(|t| Some(&t.part) != f.follows.as_ref().map(|x| &x.0))) => "goes with it",
                    Some("gear") => "meshes with it",
                    Some("belt") => "is belted to it",
                    _ => "follows it",
                };
                let (lead, whose) = match &f.follows {
                    Some((l, _)) if *l != j.part => (format!(" `{l}`"), format!("`{l}`'s")),
                    _ => (" it".to_string(), "its".to_string()),
                };
                let how = how.replace(" it", &lead);
                parts.push(format!("`{}` {how} at {} times {whose} motion ({})", f.part, trim((r * 1000.0).round() / 1000.0), if *r < 0.0 { "the other way round" } else { "the same way round" }));
            }
        }
        if let Some(l) = &sw.lock {
            let at = if j.turns() { format!("{}°", trim(r2(l.at.to_degrees()))) } else { format!("{} mm", trim(r2(l.at))) };
            diags.push(
                Diag::warning("W0711", format!("`{}` cannot go through its range: the mechanism locks at {at} ({})", j.part, lines.iter().find(|x| x.contains("can only go")).cloned().unwrap_or_default()), span)
                    .path(j.part.clone())
                    .fix(format!("limit `{}`'s `range` to what it reaches, or change the lengths that line up there", j.part)),
            );
        }
        if sw.mobility > 1 {
            parts.push(format!("{} motions stay free besides `{}` (joints driven by nothing)", sw.mobility - 1, j.part));
        }
        notes.push(crate::Note::new("N0311", format!("mechanism: {}", parts.join("; "))));
    }
    (notes, diags)
}

fn axis_word(d: Vec3) -> String {
    for (s, e) in [("+x", Vec3::X), ("-x", -Vec3::X), ("+y", Vec3::Y), ("-y", -Vec3::Y), ("+z", Vec3::Z), ("-z", -Vec3::Z)] {
        if d.dot(e) > 1.0 - 1e-6 {
            return s.to_string();
        }
    }
    format!("({}, {}, {})", trim(r2(d.x)), trim(r2(d.y)), trim(r2(d.z)))
}

/// `mech.sweep(…)`, remembered: most edits leave a mechanism and the parts on it as they were.
pub(crate) fn sweep(mech: &Mechanism, drive: usize, from: f64, to: f64, set: &SweepSettings) -> std::sync::Arc<ploceus_sim::kinematics::Sweep> {
    sweep_on(mech, drive, from, to, set, None)
}

/// [`sweep`] on one `solved` before without its meshes (the same joints, range and steps): only
/// what runs into what is worked out.
pub(crate) fn sweep_on(mech: &Mechanism, drive: usize, from: f64, to: f64, set: &SweepSettings, solved: Option<&ploceus_sim::kinematics::Sweep>) -> std::sync::Arc<ploceus_sim::kinematics::Sweep> {
    static SWEPT: crate::kept::Kept<ploceus_sim::kinematics::Sweep> = crate::kept::Kept::new(192);
    let mut k = crate::kept::Key::new(3);
    let mesh = |k: &mut crate::kept::Key, m: &Option<ploceus_sim::dynamics::TriMesh>| match m {
        Some(m) => k.mesh(&m.positions, &m.triangles),
        None => k.word(u64::MAX),
    };
    k.word(mech.links.len() as u64);
    for l in &mech.links {
        k.text(&l.name);
        k.num(l.mass);
        k.point(l.center);
        mesh(&mut k, &l.mesh);
    }
    mesh(&mut k, &mech.ground_mesh);
    k.text(&mech.ground_name);
    // (Printed numbers read back as they were.)
    k.text(&format!("{:?} {set:?}", mech.joints));
    k.word(drive as u64);
    k.num(from);
    k.num(to);
    SWEPT.get(k, || solved.map_or_else(|| mech.sweep(drive, from, to, set), |s| mech.checked(s, set)), |_| true)
}
