//! Thermal expansion between parts of different materials: `thermal_fit(a, b, -20 degC..60
//! degC)` finds the round fits between the two parts from the geometry (a shaft's round face
//! on the axis of the other part's hole), and checks each over the range: binding, working
//! loose, a press fit letting go or splitting its hub. Parts with no round fit between them
//! that touch are checked as a span fixed at both ends (a bracket screwed to a rail), with the
//! play of the screw holes.

use ploceus_geom::math::Math;
use super::{Answer, Cx, Res, positional};
use ploceus_geom::{Surface, Vec3};
use ploceus_lang::ast::ExprKind;
use ploceus_lang::units::{Dim, ZERO_C, trim};
use ploceus_sim::expansion::{FitIntent, FitVerdict, RoundFit, span};

#[derive(Clone)]
/// A round face of a part: its axis (point, unit direction), radius, whether it is a shaft
/// (material inside) or a hole, its extent along the axis, and its name.
struct Round {
    o: Vec3,
    z: Vec3,
    r: f64,
    shaft: bool,
    t0: f64,
    t1: f64,
    name: String,
}

fn rounds(cx: &Cx, i: usize) -> Vec<Round> {
    let p = &cx.ev.parts[i];
    let (Some(b), Some(m)) = (p.body.as_ref(), cx.mesh(i)) else { return Vec::new() };
    let mut out = Vec::new();
    for (fi, f) in b.faces.iter().enumerate() {
        let Surface::Cylinder { frame, radius } = b.surface_of(ploceus_kernel::FaceId(fi as u32)) else { continue };
        let (o, z) = (frame.origin, frame.z.normalized());
        let (mut t0, mut t1) = (f64::INFINITY, f64::NEG_INFINITY);
        for (t, tf) in m.triangles.iter().zip(&m.tri_face) {
            if tf.ix() != fi {
                continue;
            }
            for k in t {
                let s = (m.positions[*k as usize] - o).dot(z);
                t0 = t0.min(s);
                t1 = t1.max(s);
            }
        }
        if !t0.is_finite() {
            continue;
        }
        out.push(Round { o, z, r: *radius, shaft: f.sense, t0, t1, name: format!("{}.{}.{}", p.name, f.tag.feature, f.tag.role) });
    }
    out
}

/// Round fits between parts `a` and `b`: (shaft round, hole round, shaft part, hole part,
/// engaged length, a point on the axis in the middle of it).
fn fits(cx: &Cx, a: usize, b: usize) -> Vec<(Round, Round, usize, usize, f64, Vec3)> {
    let (ra, rb) = (rounds(cx, a), rounds(cx, b));
    let mut out: Vec<(Round, Round, usize, usize, f64, Vec3)> = Vec::new();
    for x in &ra {
        for y in &rb {
            if x.shaft == y.shaft || x.z.dot(y.z).abs() < 0.9999 || (x.r - y.r).abs() > 1.0 {
                continue;
            }
            // Same axis line.
            let d = y.o - x.o;
            if (d - x.z * d.dot(x.z)).length() > 0.05 {
                continue;
            }
            // Overlap along the axis, in x's coordinates.
            let s = d.dot(x.z);
            let sign = x.z.dot(y.z).signum();
            let (y0, y1) = { let (p, q) = (s + sign * y.t0, s + sign * y.t1); (p.min(q), p.max(q)) };
            let (lo, hi) = (x.t0.max(y0), x.t1.min(y1));
            if hi - lo < 0.1 {
                continue;
            }
            let mid = x.o + x.z * ((lo + hi) / 2.0);
            let (sh, ho, sp, hp) = if x.shaft { (x, y, a, b) } else { (y, x, b, a) };
            // The same pair of sizes seen again on another face of the same round (split faces).
            if out.iter().any(|f| (f.0.r - sh.r).abs() < 1e-6 && (f.1.r - ho.r).abs() < 1e-6 && (f.5 - mid).cross(sh.z).length() < 1e-3) {
                continue;
            }
            out.push((sh.clone(), ho.clone(), sp, hp, hi - lo, mid));
        }
    }
    out
}


/// The hub's outside diameter round a bore: rays out from the axis, the nearest outer wall.
fn hub_d(cx: &Cx, i: usize, mid: Vec3, z: Vec3, bore_r: f64) -> Option<f64> {
    let b = cx.ev.parts[i].body.as_ref()?;
    let x = z.any_perpendicular().normalized();
    let y = z.cross(x);
    let mut least = f64::INFINITY;
    for k in 0..8 {
        let a = std::f64::consts::TAU * k as f64 / 8.0;
        let d = x * a.dcos() + y * a.dsin();
        let far = ploceus_kernel::ray_hits(b, mid, d).into_iter().map(|h| h.0).filter(|t| *t > bore_r + 0.05).fold(f64::INFINITY, f64::min);
        least = least.min(far);
    }
    least.is_finite().then_some(2.0 * least)
}

fn temp_range(cx: &Cx, e: &ploceus_lang::ast::Expr) -> Res<(f64, f64)> {
    let ExprKind::Range { lo, hi } = &e.kind else {
        return Err("give the temperature range as `-20 degC..60 degC`".into());
    };
    let a = cx.num(lo, Dim::TEMPERATURE, "the range")? - ZERO_C;
    let b = cx.num(hi, Dim::TEMPERATURE, "the range")? - ZERO_C;
    Ok((a.min(b), a.max(b)))
}

/// `thermal_fit(a, b, -20 degC..60 degC)`.
pub(crate) fn check(cx: &Cx, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    let pos = positional(args);
    if pos.len() < 3 {
        return Err("`thermal_fit` takes two parts and a temperature range: `thermal_fit(axle, wheel, -20 degC..60 degC)`".into());
    }
    let (a, b) = (cx.part_arg(pos[0])?, cx.part_arg(pos[1])?);
    let (t_low, t_high) = temp_range(cx, pos[2])?;
    let (ma, ga) = super::thermal_material(cx, a)?;
    let (mb, gb) = super::thermal_material(cx, b)?;
    for (m, i) in [(&ma, a), (&mb, b)] {
        if !m.cte.is_finite() {
            return Err(super::lacks(super::made_of(&cx.ev.parts[i])?.0, "expansion", "23.6e-6"));
        }
    }
    let mut assumed = Vec::new();
    for (g, i) in [(ga, a), (gb, b)] {
        if g {
            assumed.push(format!("`{}` is PLA (it does not say)", cx.ev.parts[i].name));
        }
    }
    let assumed = if assumed.is_empty() { String::new() } else { format!("; assumes {}", assumed.join(", ")) };
    // Past a plastic's glass transition the part itself goes soft: no fit holds its size there.
    let mut soft = Vec::new();
    for (m, i) in [(&ma, a), (&mb, b)] {
        if let Some((lim, what)) = ploceus_sim::softening::softening_limit(m, ploceus_sim::softening::Load::None) {
            if m.hdt_045_c.is_some() && t_high > lim {
                soft.push(format!(
                    "`{}` ({}) goes soft at {} °C, its {what}, below the {} °C top of the range: it creeps and deforms, so the fit is not kept; keep the range under {} °C or make `{}` of a material that takes the heat (`check keeps_shape({}, in: …)` names some)",
                    cx.ev.parts[i].name, m.name, trim(lim), trim(t_high), trim(lim), cx.ev.parts[i].name, cx.ev.parts[i].name
                ));
            }
        }
    }
    let soft = if soft.is_empty() { None } else { Some(soft.join("; ")) };
    let found = fits(cx, a, b);
    let tier = "tier: closed form (linear expansion; Lamé thick cylinder for press fits), sizes as modelled at 20 °C";
    if found.is_empty() {
        // No round fit: a span fixed at both ends where they touch.
        let (Some((al, ah)), Some((bl, bh))) = (cx.ev.parts[a].body.as_ref().and_then(|x| x.bounds()), cx.ev.parts[b].body.as_ref().and_then(|x| x.bounds())) else {
            return Err("a part did not build".into());
        };
        let gap = (0..3).map(|k| (al[k] - bh[k]).max(bl[k] - ah[k])).fold(f64::NEG_INFINITY, f64::max);
        if gap > 0.3 {
            return Err(format!("`{}` and `{}` have no round fit between them and do not touch ({} mm apart): nothing to expand against", cx.ev.parts[a].name, cx.ev.parts[b].name, trim((gap * 10.0).round() / 10.0)));
        }
        let length = (0..3).map(|k| ah[k].min(bh[k]) - al[k].max(bl[k])).fold(0.0, f64::max);
        // Play from the screw holes through either part (hole minus screw), else a little.
        let mut slack = None;
        for i in [a, b] {
            for (_, size, d, _) in &cx.ev.parts[i].screws {
                let screw: f64 = size.trim_start_matches(['M', 'm']).split(|c: char| !c.is_ascii_digit() && c != '.').next().and_then(|s| s.parse().ok()).unwrap_or(*d);
                slack = Some(slack.map_or(d - screw, |s: f64| s.max(d - screw)));
            }
        }
        let (slack, play) = match slack {
            Some(s) => (s.max(0.0), "the screw holes' play"),
            None => (0.1, "0.1 mm of play assumed (no screw holes)"),
        };
        let r = span(&format!("{} on {}", cx.ev.parts[a].name, cx.ev.parts[b].name), length, &ma, &mb, 20.0, t_low, t_high, slack);
        let line = match &soft { Some(w) => format!("{}; FAIL: {w}", r.line), None => r.line.clone() };
        return Ok(Answer::Verdict(r.ok && soft.is_none(), format!("no round fit between them; as a span fixed at both ends over {} mm with {play}: {line} [{tier}{assumed}]", trim(length.round()))));
    }
    let mut pass = true;
    let mut lines = Vec::new();
    for (sh, ho, sp, hp, len, mid) in &found {
        let (msh, mho) = if *sp == a { (&ma, &mb) } else { (&mb, &ma) };
        let (sd, hd) = (2.0 * sh.r, 2.0 * ho.r);
        let press = hd < sd - 1e-9;
        let intent = if press { FitIntent::Press { min: 0.0, max: None } } else { FitIntent::Clearance { min: 0.0, max: None } };
        let hub = hub_d(cx, *hp, *mid, ho.z, ho.r);
        let yield_ = crate::material::of(&cx.ev.parts[*hp]).filter(|o| !o.assumed).map(|o| o.row.yield_xy);
        let fit = RoundFit { name: format!("{} in {}", sh.name, ho.name), shaft: msh, shaft_d: sd, hole: mho, hole_d: hd, at_c: 20.0, intent, hub_d: hub, length: Some(*len), friction: 0.3, hub_yield_mpa: yield_ };
        let rep = fit.check(t_low, t_high);
        pass &= rep.verdict == FitVerdict::Pass;
        lines.push(rep.lines.iter().map(|l| l.trim().to_string()).collect::<Vec<_>>().join("; "));
        let _ = (sp, hp);
    }
    if let Some(w) = &soft {
        lines.push(format!("FAIL: {w}"));
    }
    Ok(Answer::Verdict(pass && soft.is_none(), format!("{} [{tier}{assumed}]", lines.join(" | "))))
}
