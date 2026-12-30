//! `gear_safety(pinion.g, torque: 0.5 N*m)`: does a gear's tooth hold at its foot? One tooth carries
//! the whole load at its tip and bends like a short beam (Lewis 1892). Where Lewis reads a table of
//! form factors, the weakest section is found here on the tooth as it is drawn, so any pressure
//! angle, play and tooth count is its own. The corner at the foot raises the stress as Dolan and
//! Broghamer measured it (1942), as AGMA 908 and Shigley's textbook use it. Helical teeth are taken
//! as those of the straight gear they are like (z / cos³β), a bevel's at the middle of its face.

use super::{Answer, Cx, Res, named, positional, pt, r1};
use crate::mech::{GearKind, GearSpec};
use ploceus_geom::math::Math;
use ploceus_geom::Vec3;
use ploceus_kernel::gearing::ToothForm;
use ploceus_lang::ast::Arg;
use ploceus_lang::units::{Dim, show, trim};

/// The round left at a tooth's foot by a cutter or a nozzle, in modules. (They are drawn sharp. A
/// standard cutter leaves up to 0.38, and few teeth of it are then a fifth stronger than told.)
const FOOT: f64 = 0.2;

/// A tooth pushed at its tip.
pub(crate) struct Foot {
    /// The stress of its bending where that is most, for each newton along the pitch circle, 1/mm².
    pub bend: f64,
    /// How much the corner at its foot raises that.
    pub corner: f64,
    /// How thick it is there, mm.
    pub thick: f64,
}

/// The foot of a tooth of `form`, `face` wide, `round` modules round at its corners. `None` for one
/// that has no such place.
pub(crate) fn foot(form: &ToothForm, face: f64, round: f64) -> Option<Foot> {
    const STEPS: usize = 400;
    let (rp, rb) = (form.rp(), form.rb());
    let (ra, rf) = (rp + form.add, rp - form.ded);
    if !(rf > 0.0 && ra > rb && face > 0.0) {
        return None;
    }
    // The push at the tip, square to the flank: where it crosses the tooth's middle, and how it leans.
    let lean = (rb / ra).dacos() - form.half(ra);
    let top = rb / lean.dcos();
    let push = lean.dcos() / form.alpha.dcos();
    let rho = round * form.m;
    let at = |r: f64| {
        let half = form.half(r);
        let left = (rho - (r - rf)).max(0.0);
        (2.0 * r * half.dsin() + 2.0 * (rho - (rho * rho - left * left).max(0.0).sqrt()), top - r * half.dcos())
    };
    let (bend, thick, arm) = (0..=STEPS)
        .map(|i| at(rf + (rp - rf) * i as f64 / STEPS as f64))
        .filter(|(s, l)| *s > 0.0 && *l > 0.0)
        .map(|(s, l)| (6.0 * push * l / (face * s * s), s, l))
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    let a = form.alpha;
    let corner = (0.34 - 0.458 * a) + (thick / rho).dpowf(0.316 - 0.458 * a) * (thick / arm).dpowf(0.290 + 0.458 * a);
    Some(Foot { bend, corner: corner.max(1.0), thick })
}

/// The straight gear a gear's teeth are like, how wide its teeth are, and the radius they are pushed at.
fn like(g: &GearSpec) -> Res<(ToothForm, f64, f64)> {
    let z = g.teeth as f64;
    let form = |z: f64, m: f64| ToothForm { z, m, alpha: g.alpha, add: m, ded: 1.25 * m, thin: g.backlash * m / g.m };
    match g.kind {
        GearKind::Spur | GearKind::Helical => {
            let c = g.helix.dcos();
            Ok((form(z / (c * c * c), g.m), g.h, g.rp()))
        }
        GearKind::Bevel => {
            let rp = g.rp() - 0.5 * g.h * g.cone.dsin();
            Ok((form(z / g.cone.dcos(), g.m * rp / g.rp()), g.h, rp))
        }
        // (A ring's teeth are thicker at the foot than those of any gear in it.)
        GearKind::Ring => Ok((form(1000.0, g.m), g.h, g.rp())),
        GearKind::Rack => Err("a rack is pushed, not turned, and its teeth are thicker at the foot than its gear's: ask about the gear that runs on it, of the weaker of the two materials".into()),
        GearKind::Worm => Err("a worm's thread is not a row of teeth: ask about the wheel it drives, whose teeth give first".into()),
    }
}

pub(crate) fn check(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    const HOW: &str = "`gear_safety(pinion.g, torque: 0.5 N*m)`";
    let first = positional(args).into_iter().next().map(crate::expr::render).ok_or_else(|| format!("`gear_safety` needs the gear: {HOW}"))?;
    let (part, feat) = first.split_once('.').map_or((first.as_str(), None), |(p, f)| (p, Some(f)));
    let i = *cx.ev.part_index.get(part).ok_or_else(|| format!("there is no part `{part}`"))?;
    let gears = crate::mech::gears_of(cx.ev, i);
    let all = || gears.iter().map(|g| format!("`{part}.{}`", g.0)).collect::<Vec<_>>().join(", ");
    let (name, g, frame) = match (feat, gears.as_slice()) {
        (_, []) => return Err(format!("`{part}` has no gear")),
        (None, [one]) => one,
        (None, _) => return Err(format!("`{part}` has several gears, ask about one: {}", all())),
        (Some(f), _) => gears.iter().find(|g| g.0 == f).ok_or_else(|| format!("`{part}` has no gear `{f}`; it has {}", all()))?,
    };
    let torque = cx.num(named(args, "torque").ok_or_else(|| format!("say what turns it: {HOW}"))?, Dim::TORQUE, "torque")?.abs();
    if !(torque > 0.0) {
        return Err(format!("say what turns it: {HOW}"));
    }
    let cycles = named(args, "cycles").map(|e| cx.num(e, Dim::NONE, "cycles")).transpose()?;
    let pm = &cx.ev.parts[i];
    // The warmest room of the design.
    let room = cx.model.loads.iter().filter_map(|c| c.room.as_ref()).max_by(|a, b| a.0.total_cmp(&b.0));
    let m = crate::sim::fea::material(cx.model, pm)?.in_room(room);
    let (form, face, r) = like(g)?;
    let foot = foot(&form, face, FOOT).ok_or("the tooth has no foot to bend at")?;
    let push = torque / r;
    // A print's tooth is solid only as deep as its walls.
    let left = m.inside.filter(|_| m.core.is_some()).map_or(1.0, |n| 1.0 - (1.0 - n.infill) * (1.0 - 2.0 * n.sides / foot.thick).max(0.0).powi(3));
    let stress = push * foot.bend * foot.corner / left;
    // Its teeth point every way round: the weakest of those ways.
    let along = |k: usize| {
        let a = std::f64::consts::PI * k as f64 / 24.0;
        frame.x * a.dcos() + frame.y * a.dsin()
    };
    let way: Vec3 = (0..24).map(along).min_by(|a, b| m.yield_along(*a).total_cmp(&m.yield_along(*b))).unwrap_or(frame.x);
    let (takes, once) = (m.yield_along(way), m.yield_along(way) / stress);
    let (v, what) = match cycles.filter(|n| *n > 1.0) {
        None => (once, format!("{} takes {} MPa{} before it bends for good; turning on, every tooth is loaded once a turn: `cycles: 1000000`", m.name, r1(takes), m.way_note(way))),
        Some(n) => {
            let f = m.m.fatigue.ok_or_else(|| format!("Ploceus has no figure for how {} takes a load over and over", m.name))?;
            let keeps = m.frame().strength_along(way) / m.m.tensile_xy;
            let (swing, breaks) = (m.m.fatigue_strength(n) * keeps, m.m.tensile_xy * keeps);
            // From nothing to the most and back: half of it swings about the other half.
            let most = if f.peak { swing } else { 2.0 * swing / (1.0 + swing / breaks) };
            let v = (most / stress).min(once);
            (v, format!("{} takes {} MPa{} coming and going that often; one that is pushed both ways, as an idler between two others is, takes about 0.7 of it", m.name, r1(most.min(takes)), m.way_note(way)))
        }
    };
    let fix = if v >= 2.0 { "" } else { "; to raise it: wider teeth, a stronger material, or a larger module with as many teeth" };
    Ok(Answer::Measure(
        v,
        Dim::NONE,
        format!(
            " at the foot of a tooth of `{part}.{name}` at {}: {} along the pitch circle, all on the tip of one tooth over its whole {} mm, puts {} MPa there, {}× what plain bending gives for the corner; {what}{}. Not in it: knocks from a rough drive (count 1.25 to 2 times the torque), teeth out of line, and the flanks' own wear and heat{fix} [tier: Lewis' formula on the tooth as drawn]",
            pt(frame.origin),
            show((push * 10.0).round() / 10.0, Dim::FORCE),
            trim((face * 10.0).round() / 10.0),
            r1(stress),
            trim((foot.corner * 100.0).round() / 100.0),
            m.warm_note(),
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lewis' form factors for 20° full-depth teeth, as Shigley's Mechanical Engineering Design
    /// (table 14-2) lists them: with many teeth
    /// the same, with few up to a sixth weaker, as a cutter leaves those a wider foot than is drawn.
    #[test]
    fn a_tooth_bends_as_lewis_table_says() {
        for (z, y) in [(20.0, 0.322), (26.0, 0.346), (38.0, 0.384), (60.0, 0.422), (100.0, 0.447), (300.0, 0.472)] {
            let f = foot(&ToothForm::standard(z, 2.0, 20f64.to_radians()), 10.0, 0.3).unwrap();
            let got = 1.0 / (f.bend * 10.0 * 2.0);
            assert!((if z < 30.0 { 0.84..1.0 } else { 0.97..1.01 }).contains(&(got / y)), "{z} teeth: {got} for {y}");
            assert!((1.3..2.2).contains(&f.corner), "{z} teeth: {}", f.corner);
        }
    }
}
