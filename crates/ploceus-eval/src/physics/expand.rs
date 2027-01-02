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
use ploceus_sim::softening::ThermalMaterial;

#[derive(Clone)]
/// A round face of a part: its axis (point, unit direction), radius, whether it is a shaft
/// (material inside) or a hole, its extent along the axis, and its name.
pub(super) struct Round {
    o: Vec3,
    z: Vec3,
    pub(super) r: f64,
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
pub(super) fn fits(cx: &Cx, a: usize, b: usize) -> Vec<(Round, Round, usize, usize, f64, Vec3)> {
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


/// How far out the walls of part `i` lie from an axis, at a few places along a fit `len` long: the
/// nearest outer wall beyond `r` (a hub's outside), or the furthest inner one short of it (a hole
/// through a shaft; 0 for a solid one). As diameters.
fn wall_d(cx: &Cx, i: usize, (mid, z, len): (Vec3, Vec3, f64), r: f64, outside: bool) -> Option<f64> {
    let b = cx.ev.parts[i].body.as_ref()?;
    let x = z.any_perpendicular().normalized();
    let y = z.cross(x);
    let mut at = if outside { f64::INFINITY } else { 0.0 };
    for n in 0..5 {
        let from = mid + z * (len * (0.225 * n as f64 - 0.45));
        for k in 0..8 {
            let a = std::f64::consts::TAU * k as f64 / 8.0;
            let hits = ploceus_kernel::ray_hits(b, from, x * a.dcos() + y * a.dsin()).into_iter().map(|h| h.0);
            at = if outside { hits.filter(|t| *t > r + 0.05).fold(at, f64::min) } else { hits.filter(|t| *t > 1e-6 && *t < r - 0.05).fold(at, f64::max) };
        }
    }
    at.is_finite().then_some(2.0 * at)
}

/// The ways the flat faces of two parts look, each once and along one of either sign, x, y and z
/// first, with two more across each (along another of them where one lies so).
fn ways(cx: &Cx, a: usize, b: usize) -> Vec<[Vec3; 3]> {
    let mut all = vec![Vec3::X, Vec3::Y, Vec3::Z];
    for i in [a, b] {
        let Some(b) = cx.ev.parts[i].body.as_ref() else { continue };
        for fi in 0..b.faces.len() {
            let Surface::Plane { frame, .. } = b.surface_of(ploceus_kernel::FaceId(fi as u32)) else { continue };
            let n = frame.z.normalized();
            if all.len() < 24 && all.iter().all(|o| o.dot(n).abs() < 0.99999) {
                all.push(n);
            }
        }
    }
    all.iter().map(|&d| { let p = all.iter().copied().find(|o| o.dot(d).abs() < 1e-6).unwrap_or_else(|| d.any_perpendicular().normalized()); [d, p, d.cross(p)] }).collect()
}

/// How far a part reaches each of three ways square to each other.
fn reach(cx: &Cx, i: usize, w: &[Vec3; 3]) -> Option<([f64; 3], [f64; 3])> {
    let m = cx.mesh(i)?;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for q in &m.positions {
        for k in 0..3 {
            let t = q.dot(w[k]);
            (lo[k], hi[k]) = (lo[k].min(t), hi[k].max(t));
        }
    }
    lo[0].is_finite().then_some((lo, hi))
}

/// One of the parts between two walls of the other (a bar in its slot): how much further it grows
/// than the room it has, the way that is tightest. None where neither stands so.
fn slot(cx: &Cx, a: (usize, &ThermalMaterial), b: (usize, &ThermalMaterial), t_low: f64, t_high: f64) -> Option<(bool, String)> {
    let mut worst: Option<(f64, bool, String)> = None;
    for ((i, mi), (o, mo)) in [(a, b), (b, a)] {
        let (inner, outer) = (cx.ev.parts[i].body.as_ref()?, cx.ev.parts[o].body.as_ref()?);
        for w in ways(cx, a.0, b.0) {
            let ((lo, hi), (ol, oh)) = (reach(cx, i, &w)?, reach(cx, o, &w)?);
            let (k, p, q, dir) = (0, 1, 2, w[0]);
            let least = |n: usize| lo[n].max(ol[n]);
            let most = |n: usize| hi[n].min(oh[n]);
            if most(p) - least(p) < 0.1 || most(q) - least(q) < 0.1 {
                continue;
            }
            // Lines through both: the length of the one, and how far to the other's walls.
            let mut tight: Option<(f64, f64)> = None;
            for (x, y) in (0..25).map(|n| ((n % 5) as f64, (n / 5) as f64)) {
                let mut from = [0.0; 3];
                from[k] = lo[k].min(ol[k]) - 1.0;
                from[p] = least(p) + (most(p) - least(p)) * (0.1 + 0.2 * x);
                from[q] = least(q) + (most(q) - least(q)) * (0.1 + 0.2 * y);
                let from = w[0] * from[0] + w[1] * from[1] + w[2] * from[2];
                let ends = |b: &ploceus_kernel::Body| { let mut t: Vec<f64> = ploceus_kernel::ray_hits(b, from, dir).into_iter().map(|h| h.0).collect(); t.sort_by(f64::total_cmp); t };
                let (own, walls) = (ends(inner), ends(outer));
                let (Some(&s), Some(&e)) = (own.first(), own.last()) else { continue };
                let (Some(l), Some(r)) = (walls.iter().rev().find(|t| **t <= s + 0.02), walls.iter().find(|t| **t >= e - 0.02)) else { continue };
                // (A wall of it part way along: they hold each other some other way.)
                if e - s < 0.5 || walls.iter().any(|t| *t > s + 0.02 && *t < e - 0.02) {
                    continue;
                }
                let room = (s - l + r - e).max(0.0);
                if room < 0.05 * (e - s) + 1.0 && tight.is_none_or(|t| room - t.1 < 0.0) {
                    tight = Some((e - s, room));
                }
            }
            let Some((long, room)) = tight else { continue };
            let grows = |t: f64| long * (mi.cte - mo.cte) * (t - 20.0);
            let (more, at) = if grows(t_low) > grows(t_high) { (grows(t_low), t_low) } else { (grows(t_high), t_high) };
            let pass = more <= room + 1e-6;
            let (n, w) = (&cx.ev.parts[i].name, &cx.ev.parts[o].name);
            let way = match [Vec3::X, Vec3::Y, Vec3::Z].iter().position(|o| o.dot(dir).abs() > 0.99999) {
                Some(n) => ["x", "y", "z"][n].to_string(),
                None => format!("({}, {}, {})", trim((dir.x * 100.0).round() / 100.0), trim((dir.y * 100.0).round() / 100.0), trim((dir.z * 100.0).round() / 100.0)),
            };
            let um = |v: f64| trim((v * 1000.0).round() / 1000.0);
            let line = if more <= 0.0 {
                format!("`{n}` ({} mm along {way}, {}) between the walls of `{w}` ({}) with {} mm of room: it never grows more than the room does: PASS", um(long), mi.name, mo.name, um(room))
            } else if pass {
                format!("`{n}` ({} mm along {way}, {}) between the walls of `{w}` ({}): at {} °C it has grown {} mm more than the room, inside its {} mm of play: PASS", um(long), mi.name, mo.name, trim(at), um(more), um(room))
            } else {
                format!("`{n}` ({} mm along {way}, {}) between the walls of `{w}` ({}): at {} °C it has grown {} mm more than the room, and has {} mm of play: it BINDS and pushes the walls apart; leave at least {} mm in all, or use materials that grow alike", um(long), mi.name, mo.name, trim(at), um(more), um(room), trim((more * 100.0).ceil() / 100.0))
            };
            if worst.as_ref().is_none_or(|x| more - room > x.0) {
                worst = Some((more - room, pass, line));
            }
        }
    }
    worst.map(|w| (w.1, w.2))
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
        if let Some((pass, line)) = slot(cx, (a, &ma), (b, &mb), t_low, t_high).filter(|_| [a, b].iter().all(|&i| cx.ev.parts[i].screws.is_empty())) {
            let line = match &soft { Some(w) => format!("{line}; FAIL: {w}"), None => line };
            return Ok(Answer::Verdict(pass && soft.is_none(), format!("{line} [{tier}{assumed}]")));
        }
        // Play from the screw holes through either part (hole minus screw), else a little.
        let mut slack = None;
        for i in [a, b] {
            for (_, size, d, _) in &cx.ev.parts[i].screws {
                let screw: f64 = size.trim_start_matches(['M', 'm']).split(|c: char| !c.is_ascii_digit() && c != '.').next().and_then(|s| s.parse().ok()).unwrap_or(*d);
                slack = Some(slack.map_or(d - screw, |s: f64| s.max(d - screw)));
            }
        }
        // (With no screws and no walls nothing tells how much they can give each other: 0.1 mm is a
        // guess, too little for what moves further and no proof for what moves less.)
        let guessed = slack.is_none();
        let (slack, play) = match slack {
            Some(s) => (s.max(0.0), "the screw holes' play"),
            None => (0.1, "0.1 mm of play assumed (no screw holes)"),
        };
        let r = span(&format!("{} on {}", cx.ev.parts[a].name, cx.ev.parts[b].name), length, &ma, &mb, 20.0, t_low, t_high, slack);
        if guessed && r.ok && soft.is_none() && r.mismatch.abs() > 0.001 {
            return Err(format!("not proven: `{}` and `{}` touch, and move {} mm against each other over {} mm by {} °C; how much play they have is not known: draw the screws' clearance holes, or the walls it stands between with their room", cx.ev.parts[a].name, cx.ev.parts[b].name, trim((r.mismatch.abs() * 1000.0).round() / 1000.0), trim(length.round()), trim(r.at_c)));
        }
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
        let along = (*mid, ho.z, *len);
        let known = |i: usize| crate::material::of(&cx.ev.parts[i]).filter(|o| !o.assumed).map(|o| o.row);
        // Round a bore that lies along the layers the pull goes across them somewhere.
        let split = known(*hp).and_then(|_| {
            let pm = &cx.ev.parts[*hp];
            let (side, how) = crate::printing::side_for(pm, &crate::printing::loads(), None);
            let m = crate::sim::mat::of(pm, &crate::printer::current(), &side, how).ok()?;
            let x = ho.z.any_perpendicular().normalized();
            let y = ho.z.cross(x);
            let round = |k: usize| { let a = std::f64::consts::PI * k as f64 / 12.0; m.yield_along(x * a.dcos() + y * a.dsin()) };
            m.parts_across().then(|| (0..12).map(round).fold(f64::INFINITY, f64::min))
        });
        let fit = RoundFit {
            name: format!("{} in {}", sh.name, ho.name),
            shaft: msh,
            shaft_d: sd,
            hole: mho,
            hole_d: hd,
            at_c: 20.0,
            intent,
            hub_d: wall_d(cx, *hp, along, ho.r, true),
            length: Some(*len),
            // (Plastic on anything; metals pressed together slip sooner.)
            friction: if msh.hdt_045_c.is_none() && mho.hdt_045_c.is_none() { 0.12 } else { 0.3 },
            hub_yield_mpa: known(*hp).map(|r| r.yield_xy),
            hub_split_mpa: split,
            shaft_bore: wall_d(cx, *sp, along, sh.r, false).unwrap_or(0.0),
            shaft_yield_mpa: known(*sp).map(|r| r.yield_xy),
        };
        let rep = fit.check(t_low, t_high);
        pass &= rep.verdict == FitVerdict::Pass;
        lines.push(rep.lines.iter().map(|l| l.trim().to_string()).collect::<Vec<_>>().join("; "));
    }
    // Two that fit side by side grow apart by more than either has room: each can give half of its play.
    let loose: Vec<&(Round, Round, usize, usize, f64, Vec3)> = found.iter().filter(|f| f.1.r >= f.0.r).collect();
    let apart = loose.iter().enumerate().flat_map(|(i, x)| loose[i + 1..].iter().map(move |y| (x, y))).filter(|(x, y)| (x.2, x.3) == (y.2, y.3) && x.1.z.dot(y.1.z).abs() > 0.9999).filter_map(|(x, y)| {
        let d = y.1.o - x.1.o;
        let d = (d - x.1.z * d.dot(x.1.z)).length();
        // (Along each other on the one axis they only slide.)
        if d < 0.5 { return None; }
        let (msh, mho) = if x.2 == a { (&ma, &mb) } else { (&mb, &ma) };
        [t_low, t_high].iter().map(|t| {
            let (gs, gh) = (msh.cte * (t - 20.0), mho.cte * (t - 20.0));
            let play: f64 = [x, y].iter().map(|f| (f.1.r * (1.0 + gh) - f.0.r * (1.0 + gs)).max(0.0)).sum();
            ((gs - gh).abs() * d, play, d, *t)
        }).max_by(|p, q| (p.0 - p.1).total_cmp(&(q.0 - q.1)))
    }).max_by(|p, q| (p.0 - p.1).total_cmp(&(q.0 - q.1)));
    if let Some((grows, play, d, t)) = apart {
        let r = |x: f64| trim((x * 1000.0).round() / 1000.0);
        let ok = grows <= play;
        pass &= ok;
        lines.push(format!("the two furthest apart, {} mm, move {} mm against each other by {} °C and have {} mm of play for it: {}", trim((d * 10.0).round() / 10.0), r(grows), trim(t), r(play), if ok { "PASS" } else { "BINDS" }));
    }
    if let Some(w) = &soft {
        lines.push(format!("FAIL: {w}"));
    }
    Ok(Answer::Verdict(pass && soft.is_none(), format!("{} [{tier}{assumed}]", lines.join(" | "))))
}
