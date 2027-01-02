//! Mechanisms from the `assembly` joints, on request: `cycle(crank)` drives one joint through
//! its range and traces the rest (coupled joints, ranges, dead points, collisions and where
//! parts rub, how far); `drive_torque(crank, case: lift)` the effort at the input to hold a
//! load case's forces and the parts' weight over the range; `holds_at(lid, 60, friction: 30
//! N*mm)` whether joint friction or a spring holds a part where it is put against gravity (a
//! run with momentum says where it ends up and how hard it hits its stop when it does not);
//! `drive_time(lid, motor: 0.2 N*m, speed: 30 rpm)` how long a motor takes over the range.

use ploceus_geom::math::Math;
use super::{Answer, Cx, Res, named, positional, r1};
use crate::motion::{Joint, JointKind};
use ploceus_geom::v3;
use ploceus_lang::ast::{Arg, ExprKind};
use ploceus_lang::units::{Dim, show, trim};
use ploceus_sim::dynamics::{self, Motor};
use ploceus_sim::kinematics::momentum::{Drive, How, Run, Track};
use ploceus_sim::kinematics::{JointSpec, Link, Load, Mechanism, SweepSettings};

/// The mechanism of the design's joints: one link per jointed part (with what it carries),
/// the other parts as the ground. Returns it with each motion joint's index and the joints
/// held where they are built: with `drive` given, every other joint that nothing couples is
/// held at its built position (a free joint has no motion or load path of its own, and
/// statics through a loose joint has no answer).
pub(super) fn mechanism(cx: &Cx, drive: Option<usize>) -> Res<(Mechanism, Vec<usize>, Vec<String>)> {
    mechanism_without(cx, drive, &[])
}

/// The same, with nothing to run into in the place of the parts of `out`.
fn mechanism_without(cx: &Cx, drive: Option<usize>, out: &[&str]) -> Res<(Mechanism, Vec<usize>, Vec<String>)> {
    let joints = &cx.model.joints;
    if joints.is_empty() {
        return Err("the design has no joints: write them in an `assembly` block (`crank hinge +y at {…}`)".into());
    }
    let mut mech = Mechanism::new();
    let mut moving: Vec<usize> = Vec::new();
    let mut link_of = Vec::new();
    for j in joints {
        let mut mesh = ploceus_sim::dynamics::TriMesh::default();
        let (mut g, mut vol) = (0.0, 0.0);
        let mut names = vec![j.part.clone()];
        names.extend(j.carries.iter().cloned());
        for n in &names {
            let Some(&i) = cx.ev.part_index.get(n) else { continue };
            let Some(m) = cx.mesh(i) else { continue };
            moving.push(i);
            if out.contains(&n.as_str()) {
                continue;
            }
            let off = mesh.positions.len() as u32;
            mesh.positions.extend_from_slice(&m.positions);
            mesh.triangles.extend(m.triangles.iter().map(|t| t.map(|x| x + off)));
            g += cx.mass_g(i).map(|x| x.0).unwrap_or(0.0);
            vol += cx.ev.parts[i].mass_props().map_or(0.0, |p| p.volume);
        }
        let mut link = if mesh.triangles.is_empty() { Link::new(&j.part) } else { Link::with_mesh(&j.part, mesh, if vol > 0.0 { g / vol * 1000.0 } else { 1.24 }) };
        // Parts of different materials: the weight acts at the true centre of mass, not the
        // centre of the shape.
        let ids: Vec<usize> = names.iter().filter_map(|n| cx.ev.part_index.get(n).copied()).collect();
        if let Some((kg, com, about)) = super::mass::group_inertia(cx, &ids) {
            link.mass = kg;
            link.center = com;
            link.inertia = dynamics::Mat3(about);
        }
        link_of.push(mech.add_link(link));
    }
    // The ground: every other part.
    let mut ground = ploceus_sim::dynamics::TriMesh::default();
    for i in 0..cx.ev.parts.len() {
        if moving.contains(&i) || out.contains(&cx.ev.parts[i].name.as_str()) {
            continue;
        }
        let Some(m) = cx.mesh(i) else { continue };
        let off = ground.positions.len() as u32;
        ground.positions.extend_from_slice(&m.positions);
        ground.triangles.extend(m.triangles.iter().map(|t| t.map(|x| x + off)));
    }
    if !ground.triangles.is_empty() {
        mech.ground_mesh = Some(ground);
        mech.ground_name = "the rest".into();
    }
    let mut index = Vec::new();
    for (k, j) in joints.iter().enumerate() {
        let parent = j.parent.as_ref().and_then(|p| joints.iter().position(|x| &x.part == p)).map(|p| link_of[p]);
        let spec = match j.kind {
            JointKind::Hinge => JointSpec::revolute(&j.part, parent, link_of[k], j.point, j.axis),
            JointKind::Slide => JointSpec::prismatic(&j.part, parent, link_of[k], j.point, j.axis),
            JointKind::Screw => JointSpec::screw(&j.part, parent, link_of[k], j.point, j.axis, j.lead),
            JointKind::Ball => JointSpec::ball(&j.part, parent, link_of[k], j.point),
        };
        index.push(mech.add_joint(spec));
    }
    for (k, j) in joints.iter().enumerate() {
        let Some((leader, ratio)) = &j.follows else { continue };
        let Some(l) = joints.iter().position(|x| &x.part == leader) else { continue };
        let deg = std::f64::consts::PI / 180.0;
        if let Some(t) = &j.cam {
            let table = t.iter().map(|(a, x)| (a.to_radians(), if j.turns() { x.to_radians() } else { *x })).collect();
            mech.add_joint(JointSpec::cam(&format!("{} on the cam {leader}", j.part), index[l], index[k], ploceus_sim::kinematics::CamProfile::Table(table)));
            continue;
        }
        let r = match (joints[l].turns(), j.turns()) {
            (true, false) => ratio / deg,
            (false, true) => ratio * deg,
            _ => *ratio,
        };
        let spec = JointSpec::coupled(&format!("{} follows {leader}", j.part), index[l], index[k], r, 0.0);
        use ploceus_sim::kinematics::Through;
        mech.add_joint(match j.coupling.as_ref().map(|c| c.0.as_str()) {
            Some("gear") => spec.with_through(Through::Teeth),
            Some("belt") => {
                // Round what: a round face of each about its own axis, as large to each other as they turn.
                let (own, its) = (round(cx, &group(cx, &joints[l].part), joints[l].point, joints[l].axis), round(cx, &group(cx, &j.part), j.point, j.axis));
                let outside = |of: &[(f64, bool)]| of.iter().filter(|c| c.1).map(|c| c.0).collect::<Vec<f64>>();
                let (own, its) = (outside(&own), outside(&its));
                let wide = its.iter().copied().filter(|q| own.iter().any(|p| (p - ratio.abs() * q).abs() < 0.03 * p)).fold(0.0, f64::max);
                spec.with_through(Through::Belt { r: wide })
            }
            _ => spec,
        });
    }
    // A part's second joint line closes a loop: its parts move together, none is held.
    for c in &cx.model.loop_joints {
        let Some(b) = joints.iter().position(|x| x.part == c.part) else { continue };
        let a = c.parent.as_ref().and_then(|p| joints.iter().position(|x| &x.part == p)).map(|p| link_of[p]);
        let name = format!("{} on {}", c.part, c.parent.as_deref().unwrap_or("the frame"));
        let spec = match c.kind {
            JointKind::Slide => JointSpec::prismatic(&name, a, link_of[b], c.point, c.axis),
            JointKind::Ball => JointSpec::ball(&name, a, link_of[b], c.point),
            _ => JointSpec::revolute(&name, a, link_of[b], c.point, c.axis),
        };
        mech.add_joint(spec);
    }
    let mut held = Vec::new();
    if let Some(d) = drive {
        let loops = crate::loops::group(joints, cx.model.loop_joints.clone());
        // (A joint in the middle of a loop drives it too.)
        let mut with = crate::drive::moved(joints, &loops, &joints[d].part);
        // (Nor is what drives it, asked about one that follows.)
        let input = crate::drive::input_of(joints, &loops, &joints[d].part);
        with.extend(crate::drive::moved(joints, &loops, &input));
        with.push(input);
        for l in loops.iter().filter(|l| l.cycle.contains(&joints[d].part)) {
            with.extend(l.cycle.iter().cloned());
            with.extend(l.cycle.iter().flat_map(|m| crate::drive::moved(joints, &loops, m)));
        }
        for (k, j) in joints.iter().enumerate() {
            if k == d || j.follows.is_some() || with.contains(&j.part) {
                continue;
            }
            mech.add_joint(JointSpec::coupled(&format!("{} held", j.part), index[d], index[k], 0.0, 0.0));
            held.push(format!("`{}`", j.part));
        }
    }
    Ok((mech, index, held))
}

/// A part of a joint and what it carries.
fn group(cx: &Cx, part: &str) -> Vec<usize> {
    let of = cx.model.joints.iter().find(|j| j.part == part);
    std::iter::once(part).chain(of.into_iter().flat_map(|j| j.carries.iter().map(String::as_str))).filter_map(|n| cx.ev.part_index.get(n).copied()).collect()
}

/// The round faces of these parts about a line: how far off it, and whether they look away from it (a pin).
fn round(cx: &Cx, of: &[usize], at: ploceus_geom::Vec3, way: ploceus_geom::Vec3) -> Vec<(f64, bool)> {
    let mut out = Vec::new();
    for b in of.iter().filter_map(|&i| cx.ev.parts[i].body.as_ref()) {
        for (k, f) in b.faces.iter().enumerate() {
            let ploceus_geom::Surface::Cylinder { frame, radius } = &b.surfaces[f.surface.ix()] else { continue };
            if frame.z.dot(way).abs() < 0.999 || (at - frame.origin).cross(frame.z).length() > 0.2 + 0.05 * radius {
                continue;
            }
            let n = b.face_normal(ploceus_kernel::FaceId(k as u32), 0.0, 0.0);
            out.push((*radius, n.dot(frame.x) > 0.0));
        }
    }
    out
}

/// The rubbing in a mechanism's joints, as it is dry: a pin in its hole, a slide, a thread. What was
/// taken for each, and the joints with nothing drawn that they turn on.
fn rubbing(cx: &Cx, mech: &mut Mechanism) -> (Vec<String>, Vec<String>) {
    use ploceus_sim::kinematics::JointKind as K;
    /// A ball or roller bearing, by its bore.
    const ROLLS: f64 = 0.005;
    /// A thread's flanks lean 30 degrees: they press that much harder.
    const FLANKS: f64 = 1.155;
    let joints = &cx.model.joints;
    let group = |part: &str| group(cx, part);
    let grips = |of: &[usize]| of.iter().filter_map(|&i| crate::material::of(&cx.ev.parts[i])).map(|o| o.row.friction).reduce(f64::max);
    let round = |of: &[usize], at: ploceus_geom::Vec3, way: ploceus_geom::Vec3| round(cx, of, at, way);
    let (mut said, mut none) = (Vec::new(), Vec::new());
    let n = mech.joints.len();
    let mut takes: Vec<Option<(f64, f64)>> = vec![None; n];
    let mut shift = Vec::new();
    for (k, js) in mech.joints.iter().enumerate() {
        match &js.kind {
            K::Coupled { ratio: 0.0, .. } => {}
            K::Coupled { driver, driven, .. } | K::Cam { cam: driver, follower: driven, .. } => {
                // (A nut goes along the screw that drives it; a rack goes across its gear's shaft.)
                let (Some(l), Some(f)) = (joints.get(*driver), joints.get(*driven)) else { continue };
                if !l.turns() || f.turns() || l.axis.dot(f.axis).abs() < 0.999 {
                    if matches!(js.kind, K::Cam { .. }) {
                        none.push(format!("how `{}` rubs on its cam", f.part));
                    } else if f.coupling.as_ref().is_some_and(|c| c.0 == "belt") {
                        none.push(format!("what the belt from `{}` to `{}` loses", l.part, f.part));
                        if matches!(js.through, Some(ploceus_sim::kinematics::Through::Belt { r: 0.0 })) {
                            none.push("how hard it pulls on what the two turn on (no round faces as large to each other as they turn)".to_string());
                        }
                    } else if l.turns() && f.turns() && f.coupling.as_ref().is_some_and(|c| c.0 == "gear") {
                        let geared = |part: &str| cx.ev.part_index.get(part).and_then(|&i| crate::mech::gears_of(cx.ev, i).into_iter().next()).map(|g| g.1);
                        let (Some(a), Some(b)) = (geared(&l.part), geared(&f.part)) else { none.push(format!("how the teeth of `{}` and `{}` rub", l.part, f.part)); continue };
                        let mu = grips(&group(&l.part)).into_iter().chain(grips(&group(&f.part))).reduce(f64::max).unwrap_or(0.3);
                        let worm = |g: &crate::mech::GearSpec| matches!(g.kind, crate::mech::GearKind::Worm);
                        if worm(&a) || worm(&b) {
                            // The worm's thread slides all along the wheel's teeth, as a nut's does on a screw.
                            let (w, wheel_leads) = if worm(&a) { (&a, false) } else { (&b, true) };
                            let t = w.starts.max(1) as f64 * w.m / w.d.max(1e-9);
                            let extra = steep(mu / w.alpha.dsin_cos().1, t) / t;
                            takes[k] = Some((extra, 0.0));
                            said.push(format!("the worm's thread at {}{}", trim(mu), if wheel_leads { " (a wheel that drives its worm may lock)" } else { "" }));
                        } else {
                            // Teeth slide a little as they come and go: Niemann's loss, with one and a half pairs in mesh.
                            let ring = matches!(a.kind, crate::mech::GearKind::Ring) || matches!(b.kind, crate::mech::GearKind::Ring);
                            let (p, q) = (1.0 / a.teeth.max(1) as f64, 1.0 / b.teeth.max(1) as f64);
                            takes[k] = Some((0.62 * std::f64::consts::PI * mu * if ring { (p - q).abs() } else { p + q }, 0.0));
                            said.push(format!("the teeth of `{}` and `{}` at {}", l.part, f.part, trim(mu)));
                        }
                    }
                    continue;
                }
                let own = group(&l.part);
                let Some(r) = round(&own, l.point, l.axis).into_iter().filter(|c| c.1).map(|c| c.0).reduce(f64::min) else { none.push(format!("the thread `{}` turns", l.part)); continue };
                let mu = grips(&own).into_iter().chain(grips(&group(&f.part))).reduce(f64::max).unwrap_or(0.3);
                // (Up a slope of `t` the rubbing presses the flanks harder still: the power-screw formula.)
                let t = match &js.kind {
                    K::Coupled { ratio, .. } => (ratio / r).abs(),
                    K::Cam { profile: ploceus_sim::kinematics::CamProfile::Table(at), .. } => at.windows(2).map(|w| ((w[1].1 - w[0].1) / (w[1].0 - w[0].0).max(1e-9) / r).abs()).fold(0.0, f64::max),
                    _ => 0.0,
                };
                takes[k] = Some((steep(mu * FLANKS, t), r));
                said.push(format!("the thread of `{}` d{} at {}", l.part, trim((20.0 * r).round() / 10.0), trim(mu)));
            }
            K::Revolute { axis } | K::Screw { axis, .. } => {
                let name = js.name.split(" on ").next().unwrap_or(&js.name).to_string();
                let own = group(&name);
                let rest: Vec<usize> = (0..cx.ev.parts.len()).filter(|i| !own.contains(i)).collect();
                let bearing = cx.model.hardware.iter().filter(|h| h.kind.contains("bearing")).flat_map(|h| h.placed.iter().map(move |p| (h, p))).filter(|(_, p)| p.1.z.dot(*axis).abs() > 0.99 && (js.point - p.1.origin).cross(*axis).length() < 1.0).filter_map(|(h, _)| h.dims.iter().find(|d| matches!(d.0.as_str(), "bore" | "inside diameter" | "inner diameter" | "id")).map(|d| d.1)).reduce(f64::min);
                if let Some(d) = bearing {
                    takes[k] = Some((ROLLS, 0.5 * d));
                    said.push(format!("`{name}` on a bearing"));
                    continue;
                }
                let (a, b) = (round(&own, js.point, *axis), round(&rest, js.point, *axis));
                // A pin of one in a hole of the other, the closest fit; or a hole that a screw or pin not drawn goes in.
                let fit = a.iter().flat_map(|x| b.iter().map(move |y| (x, y))).filter(|(x, y)| x.1 != y.1 && (x.0 - y.0).abs() <= 1.0).min_by(|p, q| (p.0.0 - p.1.0).abs().total_cmp(&(q.0.0 - q.1.0).abs())).map(|(x, y)| x.0.max(y.0));
                let r = fit.or_else(|| a.iter().chain(&b).filter(|c| !c.1).map(|c| c.0).reduce(f64::min));
                let Some(r) = r else { none.push(format!("what `{name}` turns on")); continue };
                let mu = grips(&own).into_iter().chain(grips(&rest.iter().copied().filter(|&i| !round(&[i], js.point, *axis).is_empty()).collect::<Vec<_>>())).reduce(f64::max).unwrap_or(0.3);
                takes[k] = Some((if matches!(js.kind, K::Screw { .. }) { FLANKS * mu } else { mu }, r));
                said.push(format!("`{name}` on a pin of {} mm at {}", trim((20.0 * r).round() / 10.0), trim(mu)));
            }
            K::Prismatic { axis } => {
                let name = js.name.split(" on ").next().unwrap_or(&js.name).to_string();
                let own = group(&name);
                let mu = grips(&own).unwrap_or(0.3);
                // How long it is guided, and where the middle of that is: pushed off that, it jams the more the shorter it is.
                let rest: Vec<usize> = (0..cx.ev.parts.len()).filter(|i| !own.contains(i)).collect();
                let long = guided(cx, &own, &rest, *axis);
                if let Some((l, mid)) = long {
                    shift.push((k, js.point + *axis * (mid - js.point.dot(*axis))));
                    takes[k] = Some((mu, l));
                    said.push(format!("`{name}` sliding at {} on {} mm of guide", trim(mu), trim((10.0 * l).round() / 10.0)));
                    continue;
                }
                takes[k] = Some((mu, 0.0));
                said.push(format!("`{name}` sliding at {}", trim(mu)));
            }
            _ => {}
        }
    }
    for (js, t) in mech.joints.iter_mut().zip(takes) {
        js.friction = t;
    }
    for (k, at) in shift {
        mech.joints[k].point = at;
    }
    (said, none)
}

/// What rubs on a thread of slope `t` as it is driven, of what pushes along it: `tan(slope + friction) - tan(slope)`.
fn steep(mu: f64, t: f64) -> f64 {
    mu * (1.0 + t * t) / (1.0 - mu * t).max(0.05)
}

/// How long a slide is guided along `axis`, mm, and where along it the middle of that is: where the boxes of what
/// slides and of what it touches lie beside each other.
fn guided(cx: &Cx, own: &[usize], rest: &[usize], axis: ploceus_geom::Vec3) -> Option<(f64, f64)> {
    let k = (0..3).find(|&k| axis.to_array()[k].abs() > 0.999)?;
    let boxed = |i: usize| cx.ev.parts[i].body.as_ref().and_then(|b| b.bounds()).map(|(a, b)| (a.to_array(), b.to_array()));
    let mut on: Option<(f64, f64)> = None;
    for (a, b) in own.iter().filter_map(|&i| boxed(i)) {
        for (c, d) in rest.iter().filter_map(|&i| boxed(i)) {
            if (0..3).all(|k| a[k] <= d[k] + 0.6 && c[k] <= b[k] + 0.6) {
                let (lo, hi) = (a[k].max(c[k]), b[k].min(d[k]));
                if hi > lo {
                    on = Some(on.map_or((lo, hi), |o| (o.0.min(lo), o.1.max(hi))));
                }
            }
        }
    }
    let s = axis.to_array()[k].signum();
    on.map(|(lo, hi)| (hi - lo, 0.5 * s * (lo + hi)))
}

fn round3(x: f64) -> f64 {
    format!("{x:.2e}").parse().unwrap_or(x)
}

/// What the held joints mean, for the digest.
fn held_text(held: &[String]) -> String {
    if held.is_empty() { String::new() } else { format!("; {} held where built (drive one joint at a time)", held.join(", ")) }
}

/// The joint a check names (`cycle(crank)`), and its range in the solver's units (rad, mm).
pub(super) fn driven<'a>(cx: &'a Cx, args: &[Arg], what: &str) -> Res<(usize, &'a Joint, (f64, f64))> {
    let first = positional(args).into_iter().next().ok_or_else(|| format!("`{what}` needs the part whose joint drives: `{what}(crank)`"))?;
    let name = match &first.kind {
        ExprKind::Name(n) => n.clone(),
        _ => return Err(format!("`{what}` takes a part with a joint")),
    };
    // (After it only where it is to be.)
    if let Some(b) = positional(args).into_iter().skip(1).find(|e| cx.part_arg(e).is_ok()) {
        let b = crate::expr::render(b);
        return Err(format!("`{what}` drives one part: write a line for each, `{what}({name}, …)` and `{what}({b}, …)`"));
    }
    let k = cx.model.joints.iter().position(|j| j.part == name).ok_or_else(|| {
        let names: Vec<String> = cx.model.joints.iter().map(|j| format!("`{}`", j.part)).collect();
        format!("`{name}` has no joint in an `assembly` block{}", if names.is_empty() { String::new() } else { format!(" (jointed parts: {})", names.join(", ")) })
    })?;
    let j = &cx.model.joints[k];
    if let Some((leader, _)) = &j.follows {
        return Err(format!("`{name}` follows `{leader}`: drive `{leader}` instead (`{what}({leader})`)"));
    }
    if j.kind == JointKind::Ball {
        return Err(format!("`{name}` turns on a ball joint, which tilts every way: drive a hinge, slide or screw (`{what}(…)` on the joint that moves it)"));
    }
    let s = if j.turns() { std::f64::consts::PI / 180.0 } else { 1.0 };
    // Round and round: until everything it moves is back where it was.
    let turns = if j.endless { moves(cx).repeats_after(&name).unwrap_or(1) } else { 1 };
    Ok((k, j, (j.range.0 * s, j.range.1 * s * f64::from(turns))))
}

fn moves<'a>(cx: &'a Cx) -> crate::drive::Moves<'a> {
    crate::drive::Moves { joints: &cx.model.joints, cycles: &cx.model.cycles }
}

/// Turns of an endless input from `a` to `b`, as [`driven`] gives them (else 1).
pub(super) fn turns_of(j: &Joint, a: f64, b: f64) -> f64 {
    if j.endless { ((b - a) / std::f64::consts::TAU).round().max(1.0) } else { 1.0 }
}

/// Steps for a sweep of so many turns.
pub(super) fn steps_for(steps: usize, turns: f64) -> usize {
    steps * (turns as usize).clamp(1, 4)
}

/// A load case's forces on the moving links, and the links' weight. With no `case:`, what the design says outside any
/// `loadcase`: its loads, and which way down is.
pub(super) fn loads_for(cx: &Cx, args: &[Arg], mech: &Mechanism) -> Res<(Vec<Load>, String)> {
    let weight = |g: ploceus_geom::Vec3| {
        let way = crate::loads::dir_text(g.normalized());
        (Load::Weight { g }, if way == "-z" { "the parts' weight".to_string() } else { format!("the parts' weight toward {way}") })
    };
    let (down, mut text) = weight(v3(0.0, 0.0, -ploceus_lang::units::G_MM));
    let mut loads = vec![down];
    // Which way down is: as the check says, else as its load case does.
    let said = match named(args, "gravity") {
        None => false,
        Some(e) if matches!(e.kind, ExprKind::Bool(false)) => {
            loads.clear();
            text = "no weight (`gravity: false`)".into();
            true
        }
        Some(e) => {
            let way = crate::sim::details::direction(cx.ev, e).map_err(|_| "`gravity:` is which way down is, like -y, or `false` for no weight".to_string())?;
            (loads[0], text) = weight(way * ploceus_lang::units::G_MM);
            true
        }
    };
    // On a moving part, or on what it carries.
    let link = |part: &str| {
        let owner = cx.model.joints.iter().find(|j| j.part == part || j.carries.iter().any(|c| c == part))?;
        mech.links.iter().position(|x| x.name == owner.part)
    };
    let asked = match named(args, "case") {
        Some(c) => match &c.kind {
            ExprKind::Name(n) | ExprKind::Str(n) => Some(n.clone()),
            _ => return Err("`case:` names a load case".into()),
        },
        None => None,
    };
    let case = match &asked {
        Some(name) => Some(cx.model.loads.iter().find(|x| x.name == *name).ok_or_else(|| format!("no load case `{name}` (write `loadcase {name} {{ load 10 N at arm.tip toward -z }}`)"))?),
        None => cx.model.loads.iter().find(|x| x.name == "main"),
    };
    if case.is_none() && !said {
        let mut ways = cx.model.loads.iter().filter_map(|c| c.gravity.as_ref()).map(|g| g.accel).filter(|a| a.length() > 0.0);
        if let Some(a) = ways.next() {
            if ways.any(|b| (a - b).length() > 1e-6 * a.length()) {
                return Err("its load cases do not agree on which way down is: name one with `case:`, or say it with `gravity: -y`".into());
            }
            (loads[0], text) = weight(a);
        }
    }
    let others: Vec<String> = if asked.is_some() { Vec::new() } else { cx.model.loads.iter().filter(|c| c.name != "main" && c.loads.iter().any(|l| link(&l.part).is_some())).map(|c| format!("`{}`", c.name)).collect() };
    if let Some(lc) = case {
        let name = &lc.name;
        if let Some(why) = &lc.refused {
            return Err(why.clone());
        }
        if let (Some(g), false) = (&lc.gravity, said)
            && g.accel.length() > 0.0
        {
            (loads[0], text) = weight(g.accel);
        }
        let mut used = Vec::new();
        for l in &lc.loads {
            let Some(link) = link(&l.part) else { continue };
            match l.kind {
                crate::loads::LoadKind::Torque => loads.push(Load::Torque { link, torque: l.direction * l.magnitude }),
                _ => {
                    let at = match &l.faces {
                        Some(f) if l.spread => f.centroid,
                        _ => l.point,
                    };
                    loads.push(Load::Force { link, point: at, force: l.resultant() });
                }
            }
            used.push(format!("`{}`", l.text));
        }
        if asked.is_some() && used.is_empty() && lc.gravity.is_none() {
            return Err(format!("load case `{name}` puts nothing on a moving part"));
        }
        if !used.is_empty() {
            text = format!("{} and {text}", used.join(", "));
        }
    }
    if !others.is_empty() {
        text += &format!(" (not what load case {} puts on it: `case:` names one)", others.join(", "));
    }
    Ok((loads, text))
}

/// `cycle(crank)`.
pub(crate) fn cycle(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let (k, j, (a, b)) = driven(cx, args, "cycle")?;
    // (What is soft gives way.)
    let soft = cx.file.map_or(Vec::new(), crate::accept::soft_parts);
    let (mech, index, held) = mechanism_without(cx, Some(k), &soft)?;
    let turns = turns_of(j, a, b);
    let set = SweepSettings { steps: steps_for(90, turns), mesh_every: 3, ..SweepSettings::default() };
    let sw = crate::kin::sweep(&mech, index[k], a, b, &set);
    // (Its range begins where the joints do not close: nothing was moved, and nothing looked at.)
    if sw.samples.is_empty() {
        let unit = if j.turns() { "°" } else { " mm" };
        let to = |end: f64| Some(crate::kin::sweep(&mech, index[k], 0.0, end, &SweepSettings { steps: 120, mesh_every: usize::MAX, ..SweepSettings::default() })).filter(|s| !s.samples.is_empty()).map(|s| s.reached.1);
        let gets = to(a).map_or(String::new(), |x| {
            let x = if j.turns() { x.to_degrees() } else { x };
            format!("; from where it is drawn it gets to about {}{unit}", r1(x))
        });
        return Ok(Answer::Verdict(false, format!("`{}` cannot get to {}{unit}, where its range begins: the parts it is joined to do not reach that far{gets}. Nothing past that was looked at{}", j.part, r1(if j.turns() { a.to_degrees() } else { a }), held_text(&held))));
    }
    // (The sweep looks at the parts now and then; the motion check, all the way.)
    let hits: Vec<String> = if sw.collisions.is_empty() {
        let unit = if j.turns() { "°" } else { " mm" };
        runs_into(cx, &j.part).take(3).map(|c| format!("`{}` runs into `{}` from {} to {}{unit} (W0570)", c.joint, c.other, r1(c.from), r1(c.to))).collect()
    } else {
        Vec::new()
    };
    let pass = sw.lock.is_none() && sw.collisions.is_empty() && hits.is_empty();
    let mut lines = sw.lines();
    if !hits.is_empty() {
        lines.retain(|l| !l.contains("closest approach") && !l.contains("nothing runs into"));
        lines.extend(hits);
    }
    // (How far what is soft has to give is for the reader to judge.)
    if !soft.is_empty() {
        let (all, at, _) = mechanism(cx, Some(k))?;
        let into = crate::kin::sweep(&all, at[k], a, b, &set);
        let hard = |c: &ploceus_sim::kinematics::Collision| sw.collisions.iter().find(|h| h.a == c.a && h.b == c.b).map_or(0.0, |h| h.depth);
        if let Some(c) = into.collisions.iter().filter(|c| c.depth > hard(c) + 0.05).max_by(|x, y| x.depth.total_cmp(&y.depth)) {
            let (v, unit) = if j.turns() { (c.drive_at_deepest.to_degrees(), "°") } else { (c.drive_at_deepest, " mm") };
            lines.push(format!("what is soft ({}) is taken to give way: it has to by up to {:.2} mm, at `{}` = {}{unit}", soft.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", "), c.depth, j.part, r1(v)));
        }
    }
    // (A shallow catch near where it is drawn is taken for a snap: that it goes past one is no clear way.)
    let begins = format!("motion: `{}` ", j.part);
    let snaps: Vec<String> = cx.model.notes.iter().filter(|n| n.text.starts_with(&begins)).filter_map(|n| Some(n.text.split_once(": snaps past ")?.1.split(" of it (").next()?.to_string())).collect();
    if !snaps.is_empty() {
        lines.retain(|l| !l.contains("closest approach") && !l.contains("nothing runs into"));
        lines.extend(snaps.iter().map(|x| format!("it snaps past {x} of it, so something has to bend that far (if nothing can, it is in the way)")));
    }
    if turns > 1.0 {
        lines.push(format!("everything is back where it started after {turns} turns of `{}`", j.part));
    } else if j.endless && moves(cx).repeats_after(&j.part).is_none() {
        // Gears whose ratio never comes out even are not a linkage that went astray.
        lines.retain(|l| !l.contains("does not come back to its start"));
        lines.push(format!("one turn of `{}`; what it gears is back where it started only after more than 12", j.part));
    }
    Ok(Answer::Verdict(pass, format!("{}{} [tier: kinematic sweep, {} steps (parts checked every 3rd)]", lines.join("; "), held_text(&held), sw.samples.len())))
}

/// What the motion check found `part` running into as it moves (W0570), but for what an `accept`
/// line says is meant.
pub(super) fn runs_into<'a>(cx: &'a Cx, part: &'a str) -> impl Iterator<Item = &'a crate::motion::Collision> {
    let meant = move |c: &crate::motion::Collision| {
        cx.file.is_some_and(|f| {
            f.items.iter().any(|i| match i {
                ploceus_lang::ast::Item::Accept { code, path, .. } => code.name == "W0570" && path.as_ref().is_none_or(|p| { let of = p.name.split('.').next().unwrap_or(""); of == c.joint || of == c.other }),
                _ => false,
            })
        })
    };
    cx.model.collisions.iter().filter(move |c| c.joint == part && !meant(c))
}

/// `drive_torque(crank, case: lift)`: the most effort the driving joint needs over its range.
pub(crate) fn drive_torque(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let (k, j, (a, b)) = driven(cx, args, "drive_torque")?;
    let (mut mech, index, held) = mechanism(cx, Some(k))?;
    let (rubs, unknown) = rubbing(cx, &mut mech);
    let (loads, text) = loads_for(cx, args, &mech)?;
    let sw = crate::kin::sweep(&mech, index[k], a, b, &SweepSettings { steps: steps_for(90, turns_of(j, a, b)), mesh_every: 1000, ..SweepSettings::default() });
    if sw.samples.is_empty() {
        return Err("the mechanism could not be assembled at its start".into());
    }
    let mut best = (0.0f64, 0.0f64, 0.0f64);
    let mut worst_reaction = (0.0f64, String::new());
    let mut loose = 0.0f64;
    for smp in &sw.samples {
        let st = mech.statics(smp, index[k], &loads);
        loose = loose.max(st.unbalanced);
        if st.drive_effort.abs() + st.friction_effort >= best.0.abs() + best.2 {
            best = (st.drive_effort, smp.drive, st.friction_effort);
        }
        for r in &st.reactions {
            if r.force.length() > worst_reaction.0 {
                worst_reaction = (r.force.length(), mech.joints[r.joint].name.clone());
            }
        }
    }
    // Loads the joints cannot carry: the answer would be a least-squares guess, not statics.
    let scale = best.0.abs().max(worst_reaction.0).max(1e-6);
    if loose > 1e-3 * scale.max(1.0) {
        return Err(format!("with `{}` driven the loads are not held: part of the mechanism is still free to move (unbalanced {}), so there is no input effort to give; couple the loose joint (`follows`) or check it on its own", j.part, trim((loose * 1000.0).round() / 1000.0)));
    }
    let hinge = j.turns();
    let (dim, at) = if hinge { (Dim::TORQUE, format!("{}°", trim(best.1.to_degrees().round()))) } else { (Dim::FORCE, format!("{} mm", trim((best.1 * 10.0).round() / 10.0))) };
    let lock = sw.lock.as_ref().map(|l| format!("; it only reaches {} of its range (a dead point)", trim(if hinge { l.at.to_degrees().round() } else { l.at }))).unwrap_or_default();
    Ok(Answer::Measure(
        best.0.abs() + best.2,
        dim,
        format!(
            " at `{}` = {at} against {text}: {} with nothing rubbing and {} for what rubs{}{}; the most a joint carries is {} at `{}`{lock}{} [tier: quasi-static through the mechanism (virtual work), {} positions]",
            j.part,
            show(round3(best.0.abs()), dim),
            show(round3(best.2), dim),
            if rubs.is_empty() { String::new() } else { format!(" (dry: {}; grease halves it)", rubs.join(", ")) },
            if unknown.is_empty() { String::new() } else { format!("; not in it, as the design does not show it: {}", unknown.join(" and ")) },
            show((worst_reaction.0 * 100.0).round() / 100.0, Dim::FORCE),
            worst_reaction.1,
            held_text(&held),
            sw.samples.len()
        ),
    ))
}

/// All that joint `k` moves, as it weighs on it over its range (rad or mm), swept in `steps` a turn.
/// How many turns either way one that turns without end, and never comes round, is followed.
const AWAY: u32 = 3;

struct Moved {
    track: Track,
    /// kg, and how many joints.
    mass: f64,
    parts: usize,
    /// How far from its axis what it turns with it reaches, mm.
    reach: f64,
    held: Vec<String>,
    /// What pushes on it: its weight, and the loads of its case.
    by: String,
}

fn moved(cx: &Cx, args: &[Arg], k: usize, steps: usize) -> Res<Moved> {
    let j = &cx.model.joints[k];
    if matches!(j.kind, JointKind::Screw | JointKind::Ball) {
        return Err(format!("`{}` moves on a {} joint: runs with momentum are simulated for hinges and slides only for now", j.part, if j.kind == JointKind::Screw { "screw" } else { "ball" }));
    }
    let (mech, index, held) = mechanism(cx, Some(k))?;
    let (loads, by) = loads_for(cx, args, &mech)?;
    let s = if j.turns() { std::f64::consts::PI / 180.0 } else { 1.0 };
    // (Never back where it all was: a few turns either way, and no end to them.)
    let again = if j.endless { moves(cx).repeats_after(&j.part) } else { Some(1) };
    let turns = again.unwrap_or(2 * AWAY + 1);
    let turn = (j.range.1 - j.range.0) * s;
    let from = j.range.0 * s - if again.is_none() { turn * f64::from(AWAY) } else { 0.0 };
    let range = (from, from + turn * f64::from(turns));
    let sw = crate::kin::sweep(&mech, index[k], range.0, range.1, &SweepSettings { steps: steps * turns as usize, mesh_every: 100_000, ..SweepSettings::default() });
    let mut track = Track::new(&mech, &sw, &loads).ok_or_else(|| {
        let goes = sw.samples.windows(2).any(|w| w[1].drive - w[0].drive > 1e-12);
        if goes { format!("nothing that moves with `{}` weighs anything", j.part) } else { format!("`{}` cannot be moved by itself: what it is geared to locks it (a wheel does not turn its worm). Ask it of the one that drives it", j.part) }
    })?;
    track.round = j.endless && again.is_some() && sw.lock.is_none();
    let going: Vec<usize> = (0..mech.links.len()).filter(|&i| mech.links[i].mass > 0.0 && sw.samples.iter().any(|p| p.twists[i].0.length() + p.twists[i].1.length() > 1e-9)).collect();
    let own = super::mass::moving_set(cx, j);
    let reach = own.iter().filter_map(|&i| cx.mesh(i)).flat_map(|m| m.positions.iter().map(|p| { let r = *p - j.point; (r - j.axis * r.dot(j.axis)).length() }).collect::<Vec<_>>()).fold(0.0, f64::max);
    Ok(Moved { track, mass: going.iter().map(|&i| mech.links[i].mass).sum(), parts: going.len(), reach, held, by })
}

/// `holds_at(lid, 60, friction: 30 N*mm, spring: 2 N*mm/deg, rest: 0)`.
pub(crate) fn holds_at(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let pos = positional(args);
    let first = pos.first().ok_or("`holds_at` needs a jointed part and where it is put: `holds_at(lid, 60)`")?;
    let name = match &first.kind {
        ExprKind::Name(n) => n.clone(),
        _ => return Err("`holds_at` takes a part with a joint".into()),
    };
    let k = cx.model.joints.iter().position(|j| j.part == name).ok_or_else(|| format!("`{name}` has no joint in an `assembly` block"))?;
    let j = &cx.model.joints[k];
    if matches!(j.kind, JointKind::Screw | JointKind::Ball) {
        return Err(format!("`{name}` moves on a {} joint: `holds_at` is simulated for hinges and slides only for now", if j.kind == JointKind::Screw { "screw" } else { "ball" }));
    }
    let hinge = j.kind == JointKind::Hinge;
    let at_e = pos.get(1).copied().or_else(|| named(args, "at")).ok_or("where is it put? `holds_at(lid, 60)` (degrees for a hinge, mm for a slide)")?;
    let v = if hinge { cx.num(at_e, Dim::ANGLE, "the position")?.to_degrees() } else { cx.num(at_e, Dim::LENGTH, "the position")? };
    let (fdim, fword) = if hinge { (Dim::TORQUE, "N*mm") } else { (Dim::FORCE, "N") };
    let friction = match named(args, "friction") {
        Some(e) => cx.num(e, fdim, "friction").map_err(|_| format!("`friction:` is the {} it takes to move the joint, in {fword}", if hinge { "torque" } else { "force" }))?,
        None => 0.0,
    };
    let spring = match named(args, "spring") {
        Some(e) => {
            let k = match cx.eval(e)? {
                crate::Value::Num(x, Some(d)) if d == (if hinge { Dim::TORQUE.per(Dim::ANGLE) } else { Dim::STIFFNESS }) => x,
                // (A plain number is in what its own docs ask for: per degree, and not per radian.)
                crate::Value::Num(x, None) => if hinge { x.to_degrees() } else { x },
                other => return Err(format!("`spring:` is a stiffness ({}), got {}", if hinge { "N*mm/deg" } else { "N/mm" }, other.describe())),
            };
            let rest = match named(args, "rest") {
                Some(r) => if hinge { cx.num(r, Dim::ANGLE, "rest")?.to_degrees() } else { cx.num(r, Dim::LENGTH, "rest")? },
                None => j.range.0,
            };
            Some((k, rest))
        }
        None => None,
    };
    let unit = if hinge { "°" } else { " mm" };
    if !j.endless && (v < j.range.0 - 1e-6 || v > j.range.1 + 1e-6) {
        return Err(format!("`{name}` does not get to {}{unit}: its range is {} to {}{unit}", trim(v), trim(j.range.0), trim(j.range.1)));
    }
    let all = moved(cx, args, k, 360)?;
    let s = if hinge { std::f64::consts::PI / 180.0 } else { 1.0 };
    let (lo, hi) = all.track.range();
    if v * s < lo - 1e-6 || v * s > hi + 1e-6 {
        return Err(format!("`{name}` does not get to {}{unit}: the linkage locks at {}{unit}", trim(v), r1(hi / s)));
    }
    let load = all.track.push(v * s);
    let spring_t = spring.map_or(0.0, |(k, rest)| -k * (v - rest) * s);
    let net = load + spring_t;
    let mut detail = format!(
        "at {}{unit} {} {} `{name}`{} ({}) with {}{}, against {} of friction",
        trim(v),
        if all.by == "the parts' weight" { "gravity" } else { &all.by },
        match (hinge, all.by.contains(" and ")) { (true, false) => "turns", (true, true) => "turn", (false, false) => "pushes", (false, true) => "push" },
        if all.parts > 1 { ", with all that moves with it" } else { "" },
        show(all.mass * 1e-3, Dim::MASS),
        show((load.abs() * 100.0).round() / 100.0, fdim),
        if spring.is_some() { format!(" and the spring with {} (net {})", show((spring_t.abs() * 100.0).round() / 100.0, fdim), show((net.abs() * 100.0).round() / 100.0, fdim)) } else { String::new() },
        show(friction, fdim)
    );
    // At the end of its range, pushed on past it: the stop has it.
    if let Some((lo, hi)) = j.stops.filter(|_| net.abs() > friction && !j.endless)
        && ((v - hi).abs() < 1e-6 && net > 0.0 || (v - lo).abs() < 1e-6 && net < 0.0)
    {
        detail += ": it rests against its stop there (the end of its range; something has to be that stop) [tier: reduced (statics at that position)]";
        return Ok(Answer::Verdict(true, detail));
    }
    // (Right over its pivot, what is left is rounding.)
    let whole = all.mass / 1000.0 * ploceus_lang::units::G_MM * if hinge { all.reach } else { 1.0 };
    if net.abs() <= 1e-6 * whole && net.abs() > friction {
        detail += ": in balance there, with no friction given to keep it: a nudge moves it [tier: reduced (statics at that position)]";
        return Ok(Answer::Verdict(true, detail));
    }
    if net.abs() <= friction {
        detail += ": it stays where it is put [tier: reduced (statics at that position)]";
        return Ok(Answer::Verdict(true, detail));
    }
    let r = all.track.run(v * s, &Drive { spring: spring.map(|(k, rest)| (k, rest * s)), friction, ..Drive::default() });
    let top = r.top * if hinge { all.reach } else { 1.0 } / 1000.0;
    // Nothing written stops it (a rack it drives ends somewhere, and where is not said).
    let open = j.turns() && j.stops.is_none() && j.range.1 - j.range.0 > 360.0 - 1e-6;
    // (One that goes round and round: within a turn.)
    let at = |q: f64| trim(if all.track.round { (q / s).round().rem_euclid(360.0) } else { (q / s).round() });
    detail += &format!(
        ": it does not hold; let go there it {}, reaching {} m/s [tier: run with momentum of all that moves with it, the joint's friction{}{}; contact with other parts not modelled in this run]{}",
        match r.how {
            How::Stop if open => format!("turns past {}°, and was followed no further", at(r.end)),
            How::Stop => format!("swings to its stop at {}{unit} and hits it", at(r.end)),
            How::Swings(a, b) => format!("swings between {}{unit} and {}{unit}", at(a), at(b)),
            _ => format!("moves and comes to rest at {}{unit}", at(r.end)),
        },
        trim((top * 100.0).round() / 100.0),
        if spring.is_some() { " and spring" } else { "" },
        if j.endless || open { "" } else { " and its range as stops" },
        held_text(&all.held)
    );
    detail += &format!(". To hold it, the joint needs {} {fword} of friction there (a tighter pin, a friction washer) or a spring", trim((net.abs() * 1.2 * 10.0).round() / 10.0));
    Ok(Answer::Verdict(false, detail))
}

/// `drive_time(lid, motor: 0.2 N*m, speed: 30 rpm, friction: …)`: from one end of the range to
/// the other under a motor, against gravity and friction.
pub(crate) fn drive_time(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let (k, j, _) = driven(cx, args, "drive_time")?;
    let hinge = j.turns();
    let (fdim, sdim) = if hinge { (Dim::TORQUE, Dim::ANGULAR_VELOCITY) } else { (Dim::FORCE, Dim::VELOCITY) };
    let stall = cx.num(named(args, "motor").ok_or("how strong is the motor? `motor: 0.2 N*m` (its stall torque; a force for a slide)")?, fdim, "motor")?;
    let speed = cx.num(named(args, "speed").ok_or("how fast does it run free? `speed: 30 rpm` (mm/s for a slide)")?, sdim, "speed")?;
    let friction = match named(args, "friction") {
        Some(e) => cx.num(e, fdim, "friction")?,
        None => 0.0,
    };
    let s = if hinge { std::f64::consts::PI / 180.0 } else { 1.0 };
    let unit = if hinge { "°" } else { " mm" };
    // Swept twice as finely it takes as long, but for what is said to be the error.
    let runs = [360, 720].map(|steps| {
        moved(cx, args, k, steps).map(|m| {
            let end = j.range.1 * s;
            let r = m.track.run(j.range.0 * s, &Drive { motor: Some(Motor { stall, free_speed: speed }), friction, to: Some(end), ..Drive::default() });
            (m, r)
        })
    });
    let [rough, fine] = runs;
    let (rough, (all, r)) = (rough?.1, fine?);
    let tier = format!("[tier: run with momentum of {}, with the motor's torque-speed line, {} and joint friction]{}", if all.parts > 1 { format!("all {} parts that move", all.parts) } else { "what it moves".into() }, if all.by == "the parts' weight" { "gravity" } else { &all.by }, held_text(&all.held));
    let top = r.top * if hinge { all.reach } else { 1.0 } / 1000.0;
    // (Where the linkage locks its range ends, and that is no way there.)
    let there = |r: &Run| r.how == How::There;
    let locks = !all.track.round && all.track.range().1 < j.range.1 * s - 1e-6;
    if there(&r) != there(&rough) {
        return Err("not proven: whether the motor gets it there hangs on how finely its motion is stepped through: give it a stronger motor".into());
    }
    if there(&r) {
        return Ok(Answer::Near(r.time, Dim::TIME, format!(" from {} to {}{unit} (top speed {} m/s at its tip) {tier}", trim(j.range.0), trim(j.range.1), trim((top * 100.0).round() / 100.0)), (r.time - rough.time).abs() + 1e-4 * r.time));
    }
    Ok(Answer::Measure(
        f64::INFINITY,
        Dim::TIME,
        if locks && r.how == How::Stop {
            format!(": it never gets there, the linkage locks at {}{unit} (`check cycle({})` tells more) {tier}", r1(r.end / s), j.part)
        } else {
            format!(": it never gets there, it stalls at {}{unit} (the motor's {} cannot beat gravity and friction there): a stronger motor, gearing, or a counterweight or spring {tier}", r1(r.end / s), show(stall, fdim))
        },
    ))
}
