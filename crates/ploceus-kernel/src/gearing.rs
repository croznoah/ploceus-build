//! Gears beyond the spur: helical (a transverse involute outline carried along a screw motion),
//! straight bevel (Tredgold's back-cone teeth, ruled through the pitch cone's apex), racks
//! (straight flanks, exact), worms (Archimedean ZA thread: a straight-sided axial outline on a
//! screw motion) and internal ring gears (the tooth spaces are external teeth with the
//! addendum and dedendum swapped).
//!
//! Every flank is fitted by circular arcs through points of the exact involute (five arcs per
//! flank, each through three involute points), so the outline keeps within 3e-4 of the
//! module of the true curve and every face stays an exact arc, line, cone or ruled sweep for
//! the booleans.

use ploceus_geom::math::Math;
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::sweep::{Path, SweepNames};
use crate::{Body, KernelError};
use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
use std::f64::consts::{PI, TAU};

/// How close the screw-motion sweeps keep to the exact surface (mm).
const SWEEP_TOL: f64 = 1e-6;

/// Arcs fitted to each flank.
const FLANK_ARCS: usize = 5;

/// The involute function inv(a) = tan a − a.
pub fn inv(a: f64) -> f64 {
    a.dtan() - a
}

/// A tooth form in its own (virtual) plane: `z` teeth (a real number for a bevel's virtual
/// gear), transverse module `m`, transverse pressure angle `alpha`, the tip `add` and root
/// `ded` measured from the pitch circle (mm).
#[derive(Clone, Copy, Debug)]
pub struct ToothForm {
    pub z: f64,
    pub m: f64,
    pub alpha: f64,
    pub add: f64,
    pub ded: f64,
    /// How much thinner the teeth are than the standard form, at the pitch circle (mm along it):
    /// the play this gear gives a pair. Negative: fatter (a ring's spaces, wider by its play).
    pub thin: f64,
}

impl ToothForm {
    pub fn standard(z: f64, m: f64, alpha: f64) -> ToothForm {
        ToothForm { z, m, alpha, add: m, ded: 1.25 * m, thin: 0.0 }
    }
    pub fn rp(&self) -> f64 {
        self.m * self.z / 2.0
    }
    pub fn rb(&self) -> f64 {
        self.rp() * self.alpha.dcos()
    }
    /// Half the tooth's angular thickness at radius `r` (the involute flank), radians.
    pub fn half(&self, r: f64) -> f64 {
        let rb = self.rb();
        let a = |r: f64| (rb / r).min(1.0).dacos();
        PI / (2.0 * self.z) - self.thin / (2.0 * self.rp()) + inv(self.alpha) - inv(a(r.max(rb)))
    }
}

/// Where a point of the tooth form's plane goes in the outline's plane: polar (radius, angle)
/// to polar. Circles about the centre must stay circles about the centre, and radial lines
/// radial (true of the identity and of a bevel's back-cone projection).
pub trait PolarMap {
    fn radius(&self, rho: f64) -> f64;
    fn angle(&self, phi: f64) -> f64;
}

struct Identity;
impl PolarMap for Identity {
    fn radius(&self, rho: f64) -> f64 {
        rho
    }
    fn angle(&self, phi: f64) -> f64 {
        phi
    }
}

/// The arc through three points: centre, radius, start angle, signed sweep.
fn arc3(p: Vec2, q: Vec2, e: Vec2) -> Option<(Vec2, f64, f64, f64)> {
    let d = 2.0 * (p.x * (q.y - e.y) + q.x * (e.y - p.y) + e.x * (p.y - q.y));
    if d.abs() < 1e-14 {
        return None;
    }
    let (pp, qq, ee) = (p.dot(p), q.dot(q), e.dot(e));
    let c = v2((pp * (q.y - e.y) + qq * (e.y - p.y) + ee * (p.y - q.y)) / d, (pp * (e.x - q.x) + qq * (p.x - e.x) + ee * (q.x - p.x)) / d);
    let ang = |v: Vec2| (v.y - c.y).datan2(v.x - c.x);
    let (a0, am, a1) = (ang(p), ang(q), ang(e));
    let ccw = (a1 - a0).rem_euclid(TAU);
    let mid = (am - a0).rem_euclid(TAU);
    let sweep = if mid < ccw { ccw } else { ccw - TAU };
    Some((c, (p - c).length(), a0, sweep))
}

/// The curve through `pts` (odd count, 2k+1) as k arcs, each through three of them; a nearly
/// straight piece becomes a line.
fn arcs_through(pts: &[Vec2], role: &str, out: &mut Vec<Seg>) {
    for k in 0..(pts.len() - 1) / 2 {
        let (p, q, e) = (pts[2 * k], pts[2 * k + 1], pts[2 * k + 2]);
        match arc3(p, q, e) {
            Some((c, r, a0, sw)) if r < 1e4 * (e - p).length() => out.push(Seg::Arc { c, r, a0, sweep: sw, role: role.into() }),
            _ => out.push(Seg::Line { a: p, b: e, role: role.into() }),
        }
    }
}

/// The closed outline of `teeth` teeth of `form`, mapped by `map`: per tooth a radial line
/// below the base circle (when the root is under it), the involute flank, the tip arc, the
/// other flank, and the root arc to the next tooth. Roles `flank`, `tip`, `root`.
pub fn tooth_loop(teeth: usize, form: &ToothForm, map: &dyn PolarMap) -> Result<ProfileLoop, String> {
    let rp = form.rp();
    let rb = form.rb();
    let (ra, rf) = (rp + form.add, rp - form.ded);
    if rf <= 0.0 {
        return Err("the module is too big for so few teeth".into());
    }
    if form.half(ra) <= 0.0 {
        return Err("the teeth come to a point before the tip circle".into());
    }
    let r0 = rf.max(rb);
    let at = |rho: f64, phi: f64| {
        let (r, a) = (map.radius(rho), map.angle(phi));
        v2(r * a.dcos(), r * a.dsin())
    };
    let n = 2 * FLANK_ARCS + 1;
    // Points up the flank, spaced evenly in roll angle (denser where the involute bends most).
    let roll = |r: f64| ((r / rb).powi(2) - 1.0).max(0.0).sqrt();
    let (u0, u1) = (roll(r0), roll(ra));
    let radii: Vec<f64> = (0..n).map(|i| {
        let u = u0 + (u1 - u0) * i as f64 / (n - 1) as f64;
        if i == 0 { r0 } else if i == n - 1 { ra } else { rb * (1.0 + u * u).sqrt() }
    }).collect();
    let step = TAU / teeth as f64;
    let mut segs: Vec<Seg> = Vec::new();
    for i in 0..teeth {
        // Tooth i is centred on angle c in the form's plane (mapped angles scale with it).
        let c = map_inverse_angle(map, step * i as f64);
        let next = map_inverse_angle(map, step * (i + 1) as f64);
        if rf < rb {
            segs.push(Seg::Line { a: at(rf, c - form.half(rb)), b: at(rb, c - form.half(rb)), role: "flank".into() });
        }
        let up: Vec<Vec2> = radii.iter().map(|&r| at(r, c - form.half(r))).collect();
        arcs_through(&up, "flank", &mut segs);
        let (ta, tb) = (map.angle(c - form.half(ra)), map.angle(c + form.half(ra)));
        segs.push(Seg::Arc { c: Vec2::ZERO, r: map.radius(ra), a0: ta, sweep: tb - ta, role: "tip".into() });
        let down: Vec<Vec2> = radii.iter().rev().map(|&r| at(r, c + form.half(r))).collect();
        arcs_through(&down, "flank", &mut segs);
        if rf < rb {
            segs.push(Seg::Line { a: at(rb, c + form.half(rb)), b: at(rf, c + form.half(rb)), role: "flank".into() });
        }
        let (s0, s1) = (map.angle(c + form.half(r0.max(rb))), map.angle(next - form.half(r0.max(rb))));
        if s1 - s0 <= 1e-9 {
            return Err("the teeth overlap at the root".into());
        }
        segs.push(Seg::Arc { c: Vec2::ZERO, r: map.radius(rf), a0: s0, sweep: s1 - s0, role: "root".into() });
    }
    Ok(ProfileLoop { segs })
}

/// The form-plane angle that maps to `a` (maps here are linear in angle).
fn map_inverse_angle(map: &dyn PolarMap, a: f64) -> f64 {
    let s = map.angle(1.0) - map.angle(0.0);
    (a - map.angle(0.0)) / s
}

/// An external gear's outline: `teeth` teeth of `form` in the plane.
pub fn outline(teeth: usize, form: &ToothForm) -> Result<Profile, String> {
    Ok(Profile { outer: tooth_loop(teeth, form, &Identity)?, holes: vec![] })
}

/// An internal (ring) gear's outline: a round rim of outer radius `r_out` with `teeth` teeth
/// inside, module `m`, pressure `alpha`. Its tooth spaces are the teeth of an external gear
/// with the tip at `rp + 1.25 m` (the ring's root) and the root at `rp − m` (the ring's tips,
/// kept on or outside the base circle where the involute starts). Returns the outline and the
/// ring's tip (inner) radius. `thin`: how much thinner its teeth are (`ToothForm::thin`).
pub fn ring_outline(teeth: usize, m: f64, alpha: f64, r_out: f64, thin: f64) -> Result<(Profile, f64), String> {
    let z = teeth as f64;
    let rp = m * z / 2.0;
    let rb = rp * alpha.dcos();
    let r_tip = (rp - m).max(rb + 1e-3 * m);
    let form = ToothForm { z, m, alpha, add: 1.25 * m, ded: rp - r_tip, thin: -thin };
    if r_out <= rp + 1.25 * m + 0.4 {
        return Err(format!("the rim ({} mm across) leaves no material outside the teeth' roots ({} mm across)", fmt(2.0 * r_out), fmt(2.0 * (rp + 1.25 * m))));
    }
    let mut space = tooth_loop(teeth, &form, &Identity)?;
    // Inside the ring the "tip" of the space is the ring's root and its "root" the ring's tip.
    for s in &mut space.segs {
        let role = match s.role() {
            "tip" => "root",
            "root" => "tip",
            r => r,
        }
        .to_string();
        *s = with_role(s, role);
    }
    let outer = crate::profile::circle_loop(Vec2::ZERO, r_out, "rim");
    Ok((Profile { outer, holes: vec![space] }.normalized(), r_tip))
}

fn fmt(x: f64) -> String {
    let r = (x * 1000.0).round() / 1000.0;
    let s = format!("{r:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn with_role(s: &Seg, role: String) -> Seg {
    match s.clone() {
        Seg::Line { a, b, .. } => Seg::Line { a, b, role },
        Seg::Arc { c, r, a0, sweep, .. } => Seg::Arc { c, r, a0, sweep, role },
        Seg::Spline { curve, t0, t1, .. } => Seg::Spline { curve, t0, t1, role },
    }
}

/// The outline scaled by `k` about its origin (lines and arcs).
fn scaled(p: &Profile, k: f64) -> Profile {
    let sc = |l: &ProfileLoop| ProfileLoop {
        segs: l
            .segs
            .iter()
            .map(|s| match s.clone() {
                Seg::Line { a, b, role } => Seg::Line { a: a * k, b: b * k, role },
                Seg::Arc { c, r, a0, sweep, role } => Seg::Arc { c: c * k, r: r * k, a0, sweep, role },
                other => other.mapped(|q| q * k),
            })
            .collect(),
    };
    Profile { outer: sc(&p.outer), holes: p.holes.iter().map(sc).collect() }
}

/// A rack's outline in its plane: `teeth` teeth along x (centred), pointing +y, the pitch line
/// on y = 0, module `m`, pressure `alpha`, the back `back` below the roots. Straight flanks
/// (the involute of an infinite gear), exact. Roles `tip`, `flank`, `root`, `back`, `end`.
/// `thin`: how much thinner its teeth are (`ToothForm::thin`).
pub fn rack_outline(teeth: usize, m: f64, alpha: f64, back: f64, thin: f64) -> Result<Profile, String> {
    if teeth < 1 || !(m > 0.0) || !(back > 0.0) {
        return Err("a rack needs at least one tooth, a positive module and a back".into());
    }
    let p = PI * m;
    let (ha, hf) = (m, 1.25 * m);
    let t = alpha.dtan();
    let half = |y: f64| p / 4.0 - thin / 2.0 - y * t;
    if half(ha) <= 0.0 || p - 2.0 * half(-hf) <= 0.0 {
        return Err("the pressure angle leaves no tooth tip or no root".into());
    }
    let n = teeth as f64;
    let (x0, x1) = (-n * p / 2.0, n * p / 2.0);
    let yb = -hf - back;
    let mut pts: Vec<(Vec2, &str)> = vec![(v2(x0, yb), "back"), (v2(x1, yb), "end"), (v2(x1, -hf), "root")];
    for i in (0..teeth).rev() {
        let xc = x0 + p * (i as f64 + 0.5);
        pts.push((v2(xc + half(-hf), -hf), "flank"));
        pts.push((v2(xc + half(ha), ha), "tip"));
        pts.push((v2(xc - half(ha), ha), "flank"));
        pts.push((v2(xc - half(-hf), -hf), "root"));
    }
    pts.push((v2(x0, -hf), "end"));
    let k = pts.len();
    let segs = (0..k).map(|i| Seg::Line { a: pts[i].0, b: pts[(i + 1) % k].0, role: pts[i].1.into() }).filter(|s| s.length() > 1e-9).collect();
    Ok(Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized())
}

/// A helical gear: the transverse outline `profile` carried up `h` along the frame's z while it
/// turns `twist` radians (counter-clockwise seen from +z for a positive twist: a right-hand
/// helix). The flanks are involute helicoids within `SWEEP_TOL`.
pub fn helical(frame: &Frame, profile: &Profile, h: f64, twist: f64, feature: &str) -> Result<Body, KernelError> {
    crate::budget::guard("building a helical gear")?;
    if !(h > 0.0) {
        return Err(KernelError::new("a gear needs a positive face width (h)"));
    }
    if twist.abs() < 1e-12 {
        return crate::extrude::extrude(frame, profile, h, &crate::extrude::ExtrudeNames::new(feature));
    }
    let k = twist / h;
    let f = |t: f64| {
        let (s, c) = (k * t).dsin_cos();
        (
            frame.to_world(v3(0.0, 0.0, t)),
            frame.z,
            frame.dir_to_world(v3(c, s, 0.0)),
            frame.dir_to_world(v3(-s, c, 0.0) * k),
            frame.dir_to_world(v3(-s, c, 0.0)),
            frame.dir_to_world(v3(-c, -s, 0.0) * k),
        )
    };
    let reach = crate::sweep::reach(profile);
    let path = Path::hermite_fit(&f, 0.0, h, reach, SWEEP_TOL).map_err(KernelError::new)?;
    crate::sweep::sweep_unchecked(&profile.clone().normalized(), &path, &SweepNames::new(feature))
}

/// The back-cone projection of a straight bevel gear (Tredgold): the virtual spur gear of
/// z / cos δ teeth on the back cone, seen from the pitch cone's apex on the plane of the large
/// end's pitch circle.
struct BackCone {
    rp: f64,
    delta: f64,
}

impl PolarMap for BackCone {
    fn radius(&self, rho: f64) -> f64 {
        let (s, c) = self.delta.dsin_cos();
        let apex = self.rp * c / s;
        // On the back cone at `rho` from its apex: radius rho cos δ, height rho sin δ − rp tan δ.
        let z = rho * s - self.rp * s / c;
        rho * c * apex / (apex - z)
    }
    fn angle(&self, phi: f64) -> f64 {
        phi / self.delta.dcos()
    }
}

/// A straight bevel gear standing on the frame's xy plane with its large end there: `teeth`
/// teeth of module `m` (at the large end), pressure `alpha`, pitch cone half-angle `delta`,
/// face width `face` along the cone. Teeth and root are ruled through the apex of the pitch
/// cone, `rp / tan δ` above the large end on the axis.
/// `thin`: how much thinner its teeth are at the large end (`ToothForm::thin`).
#[allow(clippy::too_many_arguments)]
pub fn bevel(frame: &Frame, teeth: usize, m: f64, alpha: f64, delta: f64, face: f64, thin: f64, feature: &str) -> Result<Body, KernelError> {
    crate::budget::guard("building a bevel gear")?;
    let z = teeth as f64;
    let rp = m * z / 2.0;
    if !(delta > 1f64.to_radians() && delta < 89f64.to_radians()) {
        return Err(KernelError::new("a bevel gear's pitch cone angle must be between 1 and 89 degrees"));
    }
    let cone = rp / delta.dsin();
    if !(face > 0.0 && face <= cone / 2.0) {
        return Err(KernelError::new(format!("the face width must be positive and at most a third to a half of the cone distance ({} mm)", fmt(cone))).hint(format!("use a face of {} mm or less", fmt((cone / 3.0 * 10.0).floor() / 10.0))));
    }
    let zv = z / delta.dcos();
    let form = ToothForm { thin, ..ToothForm::standard(zv, m, alpha) };
    let lp = tooth_loop(teeth, &form, &BackCone { rp, delta }).map_err(KernelError::new)?;
    let big = Profile { outer: lp, holes: vec![] }.normalized();
    let apex = rp / delta.dtan();
    let h = face * delta.dcos();
    let k = 1.0 - h / apex;
    let small = scaled(&big, k);
    crate::sweep::loft(&[(big, *frame), (small, frame.offset(frame.z * h))], false, &SweepNames::new(feature))
}

/// A worm: an Archimedean (ZA) thread of axial module `m`, `starts` starts, pitch diameter
/// `d`, pressure `alpha` (flank angle to the radial line, in the axial plane), wound right-hand
/// for `hand` > 0, on a root core from z = 0 to `len` along the frame's z. Tip `d + 2m`, root
/// `d − 2.5m`.
pub fn worm(frame: &Frame, m: f64, starts: usize, d: f64, alpha: f64, len: f64, hand: f64, feature: &str) -> Result<Body, KernelError> {
    crate::budget::guard("building a worm")?;
    let p = PI * m;
    let lead = p * starts as f64;
    let rp = d / 2.0;
    let (ra, rf) = (rp + m, rp - 1.25 * m);
    if !(rf > 0.2 * rp) {
        return Err(KernelError::new("the worm is too thin for its module: its root would be under a fifth of its pitch diameter").hint(format!("make the worm at least {} mm across", fmt((2.5 * m / 0.8 * 2.0 * 10.0).ceil() / 10.0))));
    }
    if !(len > 2.0 * lead) {
        return Err(KernelError::new(format!("a worm of lead {} needs a length over {}", fmt(lead), fmt(2.0 * lead))));
    }
    let core = crate::extrude::extrude(frame, &Profile::circle(rf, "root"), len, &crate::extrude::ExtrudeNames::new(feature))?;
    let t = alpha.dtan();
    let half = |r: f64| p / 4.0 - (r - rp) * t;
    if half(ra) <= 0.0 {
        return Err(KernelError::new("the thread comes to a point before its tip"));
    }
    let sink = 0.05 * m;
    let r0 = rf - sink;
    let pts = [v2(r0, -half(r0)), v2(ra, -half(ra)), v2(ra, half(ra)), v2(r0, half(r0))];
    let roles = ["flank", "tip", "flank", "root"];
    let segs: Vec<Seg> = (0..4).map(|i| Seg::Line { a: pts[i], b: pts[(i + 1) % 4], role: roles[i].into() }).collect();
    let prof = Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized();
    // The ridge's middle runs half a tooth in from each end, so it stays inside the core's length.
    let (z0, z1) = (half(rf) + 0.5 * p, len - half(rf) - 0.5 * p);
    let turns = (z1 - z0) / lead;
    let c = lead / TAU * hand.signum();
    let mut body = core;
    for s in 0..starts {
        let phase = TAU * s as f64 / starts as f64;
        let f = |tt: f64| {
            let a = phase + tt * hand.signum();
            let (sn, co) = a.dsin_cos();
            let sg = hand.signum();
            (
                frame.to_world(v3(0.0, 0.0, z0 + c.abs() * tt)),
                frame.dir_to_world(v3(0.0, 0.0, c.abs())),
                frame.dir_to_world(v3(co, sn, 0.0)),
                frame.dir_to_world(v3(-sn * sg, co * sg, 0.0)),
                -frame.z * sg,
                Vec3::ZERO,
            )
        };
        let path = Path::hermite_fit(&f, 0.0, TAU * turns, ra, SWEEP_TOL).map_err(KernelError::new)?;
        let ridge = crate::sweep::sweep_unchecked(&prof, &path, &SweepNames { feature, start: "runout", end: "runout" })?;
        body = crate::boolean::boolean_strict(&body, &ridge, crate::boolean::BoolOp::Union)?;
    }
    Ok(body)
}

/// Contact ratio of an external (`internal` false) or internal pair of spur or helical gears
/// in the transverse plane: tip radii `ra`, base radii `rb`, centre distance `a`, transverse
/// pressure angle `alpha_t`, transverse module `mt`. For an internal pair gear 2 is the ring
/// (`ra2` its tip, inner, radius).
pub fn contact_ratio(ra1: f64, rb1: f64, ra2: f64, rb2: f64, a: f64, alpha_t: f64, mt: f64, internal: bool) -> f64 {
    let pb = PI * mt * alpha_t.dcos();
    // Working pressure angle at this centre distance.
    let (r1, r2) = (rb1 / alpha_t.dcos(), rb2 / alpha_t.dcos());
    let a0 = if internal { r2 - r1 } else { r1 + r2 };
    let aw = (a0 / a * alpha_t.dcos()).clamp(-1.0, 1.0).dacos();
    let g1 = (ra1 * ra1 - rb1 * rb1).max(0.0).sqrt();
    let g2 = (ra2 * ra2 - rb2 * rb2).max(0.0).sqrt();
    let len = if internal { g1 - g2 + a * aw.dsin() } else { g1 + g2 - a * aw.dsin() };
    len / pb
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;

    /// Polygon area of a dense sampling of the exact involute outline.
    fn exact_area(z: usize, form: &ToothForm) -> f64 {
        let rb = form.rb();
        let (ra, rf) = (form.rp() + form.add, form.rp() - form.ded);
        let r0 = rf.max(rb);
        let mut pts: Vec<Vec2> = Vec::new();
        let n = 400;
        for i in 0..z {
            let c = TAU * i as f64 / z as f64;
            let next = TAU * (i + 1) as f64 / z as f64;
            let at = |r: f64, a: f64| v2(r * a.dcos(), r * a.dsin());
            if rf < rb {
                pts.push(at(rf, c - form.half(rb)));
            }
            for k in 0..=n {
                let r = r0 + (ra - r0) * k as f64 / n as f64;
                pts.push(at(r, c - form.half(r)));
            }
            for k in 0..=n {
                let a = c - form.half(ra) + 2.0 * form.half(ra) * k as f64 / n as f64;
                pts.push(at(ra, a));
            }
            for k in (0..=n).rev() {
                let r = r0 + (ra - r0) * k as f64 / n as f64;
                pts.push(at(r, c + form.half(r)));
            }
            if rf < rb {
                pts.push(at(rf, c + form.half(rb)));
            }
            let (s0, s1) = (c + form.half(r0), next - form.half(r0));
            for k in 0..=n {
                pts.push(at(rf, s0 + (s1 - s0) * k as f64 / n as f64));
            }
        }
        let mut a = 0.0;
        for i in 0..pts.len() {
            let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
            a += p.x * q.y - q.x * p.y;
        }
        a / 2.0
    }

    #[test]
    fn involute_outline_matches_the_exact_curve() {
        for (z, m) in [(12usize, 2.0), (20, 1.0), (40, 1.5), (9, 3.0)] {
            let form = ToothForm::standard(z as f64, m, 20f64.to_radians());
            let p = outline(z, &form).unwrap();
            let got = p.outer.signed_area().abs();
            let want = exact_area(z, &form);
            assert!((got - want).abs() < 2e-5 * want, "z{z}: {got} vs {want}");
            // Every point of the flank arcs is within 3e-4 of the module of the involute.
            let mut worst: f64 = 0.0;
            for s in p.outer.segs.iter().filter(|s| s.role() == "flank") {
                for mid in s.sample(16) {
                    let r = mid.length();
                    if r < form.rb() * 1.0001 {
                        continue;
                    }
                    let ang = mid.y.datan2(mid.x).rem_euclid(TAU / z as f64);
                    let ang = if ang > PI / z as f64 { TAU / z as f64 - ang } else { ang };
                    let err = (ang - form.half(r)).abs() * r;
                    worst = worst.max(err / m);
                }
            }
            assert!(worst < 3e-4, "z{z} flank off by {worst} of the module");
        }
    }

    #[test]
    fn rack_and_ring_outlines() {
        let r = rack_outline(10, 2.0, 20f64.to_radians(), 3.0, 0.0).unwrap();
        // Area: the back strip plus ten trapezoid teeth plus the root strip.
        let p = PI * 2.0;
        let t = 20f64.to_radians().dtan();
        let tooth = (2.25 * 2.0) * (p / 2.0 + (1.25 * 2.0 - 2.0) * t);
        let want = 10.0 * p * 3.0 + 10.0 * tooth;
        assert!((r.outer.signed_area().abs() - want).abs() < 1e-9 * want, "{} {want}", r.outer.signed_area());
        let (ring, tip) = ring_outline(48, 1.0, 20f64.to_radians(), 30.0, 0.0).unwrap();
        assert!((tip - 23.0).abs() < 1e-9);
        // The ring's teeth fill what the external gear's spaces leave: ring area plus an
        // external gear of the swapped form equals the annulus.
        let form = ToothForm { z: 48.0, m: 1.0, alpha: 20f64.to_radians(), add: 1.25, ded: 1.0, thin: 0.0 };
        let ext = outline(48, &form).unwrap().outer.signed_area().abs();
        let ring_a = ring.outer.signed_area().abs() - ring.holes[0].signed_area().abs();
        assert!((ring_a + ext - PI * 900.0).abs() < 1e-6 * PI * 900.0, "{ring_a} {ext}");
    }

    #[test]
    fn contact_ratio_of_a_standard_pair() {
        // 20 and 40 teeth, m 2, 20 degrees: the textbook 1.64.
        let (m, a) = (2.0, 20f64.to_radians());
        let (r1, r2) = (20.0, 40.0);
        let e = contact_ratio(r1 + m, r1 * a.dcos(), r2 + m, r2 * a.dcos(), 60.0, a, m, false);
        assert!((e - 1.637).abs() < 0.01, "{e}");
    }
}

/// A helical (or, with `twist` 0, straight) gear of `profile` (counter-clockwise in `frame`'s
/// x, y) whose bottom outline is chamfered by `c` at 45 degrees: the band from the bottom to
/// `c` up is the outline there drafted out by 45 degrees (`extrude_drafted`: planes on the
/// straight sides, cones on the round ones, the corners meeting as a chamfer's would), and the
/// gear above it is built from there. The two join on their common outline without a boolean
/// (`glue`). The band's sides are `<feature>.chamfer`.
pub fn chamfered(frame: &Frame, profile: &Profile, h: f64, twist: f64, c: f64, feature: &str) -> Result<Body, KernelError> {
    crate::budget::guard("chamfering a gear's bottom outline")?;
    if !(c > 0.0 && c < h) {
        return Err(KernelError::new(format!("a gear chamfer of {c} mm does not fit a face width of {h} mm")));
    }
    let p = profile.clone().normalized();
    let role = |s: Seg| crate::outline_bevel::with_role(s, "chamfer".to_string());
    // The outline at height c, turned with the teeth; the band below it does not turn.
    let turn = twist * c / h;
    let (sn, cs) = turn.dsin_cos();
    let rot = |q: Vec2| v2(cs * q.x - sn * q.y, sn * q.x + cs * q.y);
    let turned = |l: &ProfileLoop| ProfileLoop { segs: l.segs.iter().map(|s| role(s.mapped(rot))).collect() };
    let at_c = Profile { outer: turned(&p.outer), holes: p.holes.iter().map(turned).collect() };
    let band = crate::draft::extrude_drafted(frame, &at_c, c, -1.0, c, &crate::extrude::ExtrudeNames { feature, top: "__joint", bottom: "bottom" })
        .map_err(|e| {
            let m = format!("a chamfer of {c} mm round the gear's bottom outline: {}", e.message);
            KernelError { hint: None, ..e.reworded(m).within(crate::FaultOp::Gear) }.hint("use a smaller chamfer, or leave `chamfer:` out and give the gear pair more play")
        })?;
    let up = Frame { origin: frame.to_world(v3(0.0, 0.0, c)), ..*frame };
    // The gear above, from c up, in a frame turned with the teeth.
    let above_frame = Frame { origin: up.origin, x: frame.dir_to_world(v3(cs, sn, 0.0)), y: frame.dir_to_world(v3(-sn, cs, 0.0)), z: frame.z };
    let rest = h - c;
    let above = if twist.abs() < 1e-12 {
        crate::extrude::extrude(&above_frame, &p, rest, &crate::extrude::ExtrudeNames { feature, top: "top", bottom: "__joint" })?
    } else {
        let mut b = helical(&above_frame, &p, rest, twist * rest / h, feature)?;
        for f in &mut b.faces {
            if f.tag.feature == feature && f.tag.role == "bottom" {
                f.tag.role = "__joint".into();
            }
        }
        b
    };
    let joint = |b: &Body| (0..b.faces.len()).map(|i| crate::topo::FaceId(i as u32)).find(|&f| b.faces[f.ix()].tag.feature == feature && b.faces[f.ix()].tag.role == "__joint");
    let (Some(fa), Some(fb)) = (joint(&band), joint(&above)) else { return Err(KernelError::new("a chamfered gear's band and body have no common face")) };
    // The gear's flanks keep their own edges (pcurves on a helical flank are costly to make
    // and to evaluate); the band's planes and cones take pcurves for them.
    crate::glue::glue(&above, fb, &band, fa)
}
