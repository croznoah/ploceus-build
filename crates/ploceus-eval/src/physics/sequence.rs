//! `check sequence("top=10", "arm1=90, arm2=90", "top=90")`: joints moved one after the other, as
//! hands do it to fold a table or work a lock, and nothing runs into anything on the way.
//!
//! Each step moves the joints it names, together and evenly, from where the steps before left them;
//! the others stay. Every pair of parts one of them moves is looked at all along.

use super::{Answer, Cx, Res, pose_values, positional};
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_lang::ast::{Arg, Item};
use ploceus_lang::units::trim;

/// A joint goes this far (degrees or mm) between two looks, or less.
const APART: f64 = 1.5;
/// And no corner of what it moves goes further than this (mm), up to `MOST` looks a step.
const REACH: f64 = 1.0;
const MOST: usize = 720;
/// Between two looks the meshes are looked at this many times: a blade and a pin each thinner than
/// a look pass each other between two.
const BETWEEN: usize = 5;

/// Before the joints that go through all of their range in a passing sequence.
pub(crate) const WHOLE_RANGE: &str = "; that is the whole range of ";

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

pub(super) fn check(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let steps = positional(args);
    let eg = "`check sequence(\"top=10\", \"arm=90\", \"top=90\")`: each step says which joints move, and to where";
    if steps.is_empty() {
        return Err(format!("`sequence` takes the steps in order: {eg}"));
    }
    let of = |p: &str| cx.model.joints.iter().find(|j| j.part == p);
    // Where every joint is, look by look, and the step each look is of (0: where it is modelled).
    let mut now: Vec<(String, f64)> = Vec::new();
    let mut looks: Vec<(usize, Vec<(String, f64)>)> = vec![(0, crate::loops::read_pose(cx.model, "")?)];
    let corners: Vec<(&str, Vec<Vec3>)> = cx
        .ev
        .parts
        .iter()
        .filter_map(|p| {
            let (lo, hi) = p.body.as_ref()?.bounds()?;
            Some((p.name.as_str(), (0..8).map(|i| v3(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z })).collect()))
        })
        .collect();
    let mut said = Vec::new();
    let mut ends: Vec<(String, f64, f64)> = Vec::new();
    for (k, e) in steps.iter().enumerate() {
        let text = |x: f64| trim((x * 1e6).round() / 1e6);
        // (What the step itself names: the rest of a pose is what that moves along.)
        let named = written(e);
        let to: Vec<(String, f64)> = pose_values(cx, e).map_err(|m| format!("step {}: {m}", k + 1))?.into_iter().filter(|(p, _)| named.contains(p)).collect();
        if to.is_empty() {
            return Err(format!("step {} moves nothing: {eg}", k + 1));
        }
        let from: Vec<f64> = to.iter().map(|(p, _)| now.iter().find(|x| x.0 == *p).map_or(0.0, |x| x.1)).collect();
        let far = to.iter().zip(&from).map(|(t, f)| (t.1 - f).abs()).fold(0.0, f64::max);
        let mut at = |t: f64| {
            for ((p, x), f) in to.iter().zip(&from) {
                let v = f + (x - f) * t;
                match now.iter_mut().find(|y| y.0 == *p) {
                    Some(y) => y.1 = v,
                    None => now.push((p.clone(), v)),
                }
            }
            let pose = now.iter().map(|(p, x)| format!("{p}={}", text(*x))).collect::<Vec<_>>().join(",");
            crate::loops::read_pose(cx.model, &pose).map_err(|m| format!("step {}: {m}", k + 1))
        };
        // How far the corners of the parts go, by a few poses along the way.
        let few = (0..=8).map(|i| at(i as f64 / 8.0)).collect::<Res<Vec<_>>>()?;
        let gone = corners.iter().flat_map(|(name, pts)| {
            let f: Vec<Frame> = few.iter().map(|v| super::poses::pose_of(cx, name, v)).collect();
            pts.iter().map(|p| f.windows(2).map(|w| w[0].to_world(*p).distance(w[1].to_world(*p))).sum::<f64>()).collect::<Vec<_>>()
        });
        let gone = gone.fold(0.0, f64::max);
        let n = ((far / APART).max(gone / REACH).ceil() as usize).clamp(1, MOST);
        for i in 1..=n * BETWEEN {
            looks.push((k + 1, at(i as f64 / (n * BETWEEN) as f64)?));
        }
        for (p, x) in &to {
            match ends.iter_mut().find(|y| y.0 == *p) {
                Some(y) => (y.1, y.2) = (y.1.min(*x), y.2.max(*x)),
                None => ends.push((p.clone(), x.min(0.0), x.max(0.0))),
            }
        }
        said.push(to.iter().map(|(p, x)| format!("`{p}` to {}{}", trim(r1(*x)), of(p).map_or("", |j| j.unit()))).collect::<Vec<_>>().join(" and "));
    }
    let frames: Vec<Vec<Frame>> = cx.ev.parts.iter().map(|p| looks.iter().map(|(_, v)| super::poses::pose_of(cx, &p.name, v)).collect()).collect();
    let soft: Vec<&str> = cx.file.iter().flat_map(|f| &f.items).filter(|i| crate::accept::is_soft(i)).filter_map(|i| if let Item::Part(p) = i { Some(p.name.name.as_str()) } else { None }).collect();
    let tier = format!("[tier: every pair of parts, exactly, at {} poses along the way]", (looks.len() - 1) / BETWEEN + 1);
    let hits = crate::motion::first_hits(cx.ev, &soft, &frames, BETWEEN);
    let Some(hit) = hits.first() else {
        let whole: Vec<String> = ends.iter().filter(|(p, lo, hi)| of(p).is_some_and(|j| *lo <= j.range.0 + 0.01 && *hi >= j.range.1 - 0.01)).map(|e| format!("`{}`", e.0)).collect();
        let over = if whole.is_empty() { String::new() } else { format!("{WHOLE_RANGE}{}", whole.join(", ")) };
        return Ok(Answer::Verdict(true, format!("nothing runs into anything: {}{over} {tier}", said.join(", then "))));
    };
    let there = |h: &crate::motion::Hit| {
        let (step, at) = &looks[h.look];
        let named = written(steps[step.max(&1) - 1]);
        at.iter().filter(|(p, _)| named.contains(p)).map(|(p, x)| format!("`{p}` at {}{}", trim(r1(*x)), of(p).map_or("", |j| j.unit()))).collect::<Vec<_>>().join(" and ")
    };
    let step = &looks[hit.look].0;
    // (What else is in the way in the steps after it, so that they are all put right at once.)
    let mut also = Vec::new();
    for h in &hits {
        let k = looks[h.look].0;
        if k != *step && !also.iter().any(|a: &(usize, String)| a.0 == k) && also.len() < 4 {
            also.push((k, format!("step {k} (`{}` into `{}`, {})", h.a, h.b, there(h))));
        }
    }
    let also = if also.is_empty() { String::new() } else { format!("; other parts meet in {}", also.into_iter().map(|a| a.1).collect::<Vec<_>>().join(", ")) };
    let before = if *step > 1 { format!("; the {} before it {} free", if *step == 2 { "step".to_string() } else { format!("{} steps", step - 1) }, if *step == 2 { "is" } else { "are" }) } else { String::new() };
    Ok(Answer::Verdict(
        false,
        format!("in step {step} ({}) `{}` runs into `{}` with {} ({} mm³ there): {}{before}{also}. Move something else out of the way first (a step before it), or make room there {tier}", said[step.max(&1) - 1], hit.a, hit.b, there(hit), trim((hit.volume * 100.0).round() / 100.0), hit.at),
    ))
}

/// The joints a step names.
fn written(e: &ploceus_lang::ast::Expr) -> Vec<String> {
    use ploceus_lang::ast::ExprKind;
    match &e.kind {
        ExprKind::Str(s) => s.split(',').filter_map(|x| x.split_once('=')).map(|x| x.0.trim().replace(['[', ']'], "")).collect(),
        ExprKind::Record(f) => f.iter().map(|(k, _)| k.name.clone()).collect(),
        _ => Vec::new(),
    }
}
