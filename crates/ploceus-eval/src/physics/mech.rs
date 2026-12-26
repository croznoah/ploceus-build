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
use ploceus_sim::dynamics::{self, BodySpec, JointFriction, JointSpring, Motor, Settings, World};
use ploceus_sim::kinematics::{JointSpec, Link, Load, Mechanism, SweepSettings};

/// The mechanism of the design's joints: one link per jointed part (with what it carries),
/// the other parts as the ground. Returns it with each motion joint's index and the joints
/// held where they are built: with `drive` given, every other joint that nothing couples is
/// held at its built position (a free joint has no motion or load path of its own, and
/// statics through a loose joint has no answer).
pub(super) fn mechanism(cx: &Cx, drive: Option<usize>) -> Res<(Mechanism, Vec<usize>, Vec<String>)> {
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
        if let Some((kg, com, _)) = super::mass::group_inertia(cx, &ids) {
            link.mass = kg;
            link.center = com;
        }
        link_of.push(mech.add_link(link));
    }
    // The ground: every other part.
    let mut ground = ploceus_sim::dynamics::TriMesh::default();
    for i in 0..cx.ev.parts.len() {
        if moving.contains(&i) || cx.ev.parts[i].fixed {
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
        mech.add_joint(JointSpec::coupled(&format!("{} follows {leader}", j.part), index[l], index[k], r, 0.0));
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

/// A load case's forces on the moving links, and the links' weight.
pub(super) fn loads_for(cx: &Cx, args: &[Arg], mech: &Mechanism) -> Res<(Vec<Load>, String)> {
    let mut loads = vec![Load::Weight { g: v3(0.0, 0.0, -ploceus_lang::units::G_MM) }];
    let mut text = "the parts' weight".to_string();
    if named(args, "gravity").is_some_and(|e| matches!(e.kind, ExprKind::Bool(false))) {
        loads.clear();
        text = "no weight (`gravity: false`)".into();
    }
    if let Some(c) = named(args, "case") {
        let name = match &c.kind {
            ExprKind::Name(n) | ExprKind::Str(n) => n.clone(),
            _ => return Err("`case:` names a load case".into()),
        };
        let lc = cx.model.loads.iter().find(|x| x.name == name).ok_or_else(|| format!("no load case `{name}` (write `loadcase {name} {{ load 10 N at arm.tip toward -z }}`)"))?;
        if let Some(why) = &lc.refused {
            return Err(why.clone());
        }
        let mut used = Vec::new();
        for l in &lc.loads {
            // On a moving part, or on what it carries.
            let owner = cx.model.joints.iter().find(|j| j.part == l.part || j.carries.contains(&l.part)).map(|j| j.part.clone());
            let Some(o) = owner else { continue };
            let Some(link) = mech.links.iter().position(|x| x.name == o) else { continue };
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
        if used.is_empty() {
            return Err(format!("load case `{name}` puts nothing on a moving part"));
        }
        text = format!("{} and {text}", used.join(", "));
    }
    Ok((loads, text))
}

/// `cycle(crank)`.
pub(crate) fn cycle(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let (k, j, (a, b)) = driven(cx, args, "cycle")?;
    let (mech, index, held) = mechanism(cx, Some(k))?;
    let turns = turns_of(j, a, b);
    let sw = crate::kin::sweep(&mech, index[k], a, b, &SweepSettings { steps: steps_for(90, turns), mesh_every: 3, ..SweepSettings::default() });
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
    let (mech, index, held) = mechanism(cx, Some(k))?;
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
        if st.drive_effort.abs() >= best.0.abs() {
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
        best.0.abs(),
        dim,
        format!(
            " at `{}` = {at} against {text}, with nothing rubbing: friction in pins, slides and threads comes on top (a plain screw thread takes 4 to 8 times this); the most a joint carries is {} at `{}`{lock}{} [tier: quasi-static through the mechanism (virtual work), {} positions]",
            j.part,
            show((worst_reaction.0 * 100.0).round() / 100.0, Dim::FORCE),
            worst_reaction.1,
            held_text(&held),
            sw.samples.len()
        ),
    ))
}

/// The joint's value of a body placement (degrees or mm from where it started).
fn value_of(j: &Joint, f: &ploceus_geom::Frame) -> f64 {
    match j.kind {
        JointKind::Slide => (f.to_world(j.point) - j.point).dot(j.axis),
        // A screw's advance follows its turn: its value is the turn.
        JointKind::Hinge | JointKind::Screw | JointKind::Ball => {
            let u = j.axis.any_perpendicular().normalized();
            let w = f.dir_to_world(u);
            j.axis.dot(u.cross(w)).datan2(u.dot(w)).to_degrees()
        }
    }
}

/// A run with momentum of one jointed part from value `v0`, with its joint's springs, friction
/// and motor: (where it ends, top speed of its farthest point m/s, the report).
fn joint_run(cx: &Cx, j: &Joint, v0: f64, friction: f64, spring: Option<(f64, f64)>, motor: Option<Motor>, secs: f64, finer: usize) -> Res<(f64, f64, std::sync::Arc<dynamics::Report>, f64)> {
    if matches!(j.kind, JointKind::Screw | JointKind::Ball) {
        return Err(format!("`{}` moves on a {} joint: runs with momentum are simulated for hinges and slides only for now", j.part, if j.kind == JointKind::Screw { "screw" } else { "ball" }));
    }
    let set = super::mass::moving_set(cx, j);
    let (_, com, _) = super::mass::group_inertia(cx, &set).ok_or("no mass")?;
    let pose = j.pose(v0);
    let mut mesh = ploceus_sim::dynamics::TriMesh::default();
    let (mut g, mut vol) = (0.0, 0.0);
    for &i in &set {
        let m = cx.mesh(i).ok_or("a part did not build")?;
        let off = mesh.positions.len() as u32;
        mesh.positions.extend(m.positions.iter().map(|p| pose.to_world(*p)));
        mesh.triangles.extend(m.triangles.iter().map(|t| t.map(|x| x + off)));
        g += cx.mass_g(i)?.0;
        vol += cx.ev.parts[i].mass_props().map_or(0.0, |p| p.volume);
    }
    let reach = mesh.positions.iter().map(|p| { let r = *p - j.point; (r - j.axis * r.dot(j.axis)).length() }).fold(0.0, f64::max);
    let mut world = World::new();
    let b = world.add(BodySpec::new(&j.part, mesh).density(if vol > 0.0 { g / vol * 1000.0 } else { 1.24 }).centre(pose.to_world(com)));
    let hinge = j.kind == JointKind::Hinge;
    let s = if hinge { std::f64::consts::PI / 180.0 } else { 1.0 };
    let mut js = dynamics::JointSpec::new(&j.part, b, None, j.point, if hinge { dynamics::JointKind::Hinge { axis: j.axis } } else { dynamics::JointKind::Slide { axis: j.axis } });
    js.limits = Some(((j.range.0 - v0) * s, (j.range.1 - v0) * s));
    js.friction = JointFriction { coulomb: friction, viscous: 0.0 };
    js.spring = spring.map(|(k, rest)| JointSpring { k, rest: (rest - v0) * s, damping: 0.0 });
    js.motor = motor;
    world.joints.push(js);
    let r = super::dynamic::run(&world, &Settings { dt: Settings::default().dt / finer as f64, duration: secs, budget: crate::sim::within(), trace_every: 20 * finer, ..Settings::default() });
    let end = v0 + value_of(j, &r.bodies[0].placement);
    let top = if hinge { r.bodies[0].max_spin * reach / 1000.0 } else { r.bodies[0].max_speed / 1000.0 };
    Ok((end, top, r, reach))
}

/// `holds_at(lid, 60, friction: 30 N*mm, spring: 2 N*mm/deg, rest: 0)`.
pub(crate) fn holds_at(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let pos = positional(args);
    let first = pos.first().ok_or("`holds_at` needs a jointed part and where it is put: `holds_at(lid, 60)`")?;
    let name = match &first.kind {
        ExprKind::Name(n) => n.clone(),
        _ => return Err("`holds_at` takes a part with a joint".into()),
    };
    let j = cx.model.joints.iter().find(|j| j.part == name).ok_or_else(|| format!("`{name}` has no joint in an `assembly` block"))?;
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
                crate::Value::Num(x, None) => x,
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
    let set = super::mass::moving_set(cx, j);
    let (m, com, _) = super::mass::group_inertia(cx, &set).ok_or("no mass")?;
    let gv = v3(0.0, 0.0, -ploceus_lang::units::G_MM);
    let load = if hinge {
        super::mass::gravity_torque(j, m, com, v, gv)
    } else {
        j.axis.dot(gv * (m / 1000.0))
    };
    let s = if hinge { std::f64::consts::PI / 180.0 } else { 1.0 };
    let spring_t = spring.map_or(0.0, |(k, rest)| -k * (v - rest) * s);
    let net = load + spring_t;
    let mut detail = format!(
        "at {}{unit} gravity {} `{name}` ({}) with {}{}, against {} of friction",
        trim(v),
        if hinge { "turns" } else { "pushes" },
        show(m * 1e-3, Dim::MASS),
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
    let whole = if hinge { m / 1000.0 * ploceus_lang::units::G_MM * com.distance(j.point) } else { m / 1000.0 * ploceus_lang::units::G_MM };
    if net.abs() <= 1e-6 * whole && net.abs() > friction {
        detail += ": in balance there, with no friction given to keep it: a nudge moves it [tier: reduced (statics at that position)]";
        return Ok(Answer::Verdict(true, detail));
    }
    if net.abs() <= friction {
        detail += ": it stays where it is put [tier: reduced (statics at that position)]";
        return Ok(Answer::Verdict(true, detail));
    }
    let (end, top, _, _) = joint_run(cx, j, v, friction, spring, None, 2.0, 1)?;
    let at_stop = (end - j.range.0).abs() < 1.0 || (end - j.range.1).abs() < 1.0;
    detail += &format!(
        ": it does not hold; let go there it {} at {}{unit}{}, reaching {} m/s [tier: rigid-body run with the joint's friction{} and its range as stops; contact with other parts not modelled in this run]",
        if at_stop { "swings to its stop" } else { "moves and comes to rest" },
        trim(end.round()),
        if at_stop { " and hits it" } else { "" },
        trim((top * 100.0).round() / 100.0),
        if spring.is_some() { " and spring" } else { "" }
    );
    detail += &format!(". To hold it, the joint needs {} {fword} of friction there (a tighter pin, a friction washer) or a spring", trim((net.abs() * 1.2 * 10.0).round() / 10.0));
    Ok(Answer::Verdict(false, detail))
}

/// `drive_time(lid, motor: 0.2 N*m, speed: 30 rpm, friction: …)`: from one end of the range to
/// the other under a motor, against gravity and friction.
pub(crate) fn drive_time(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let (_, j, _) = driven(cx, args, "drive_time")?;
    let hinge = j.turns();
    let (fdim, sdim) = if hinge { (Dim::TORQUE, Dim::ANGULAR_VELOCITY) } else { (Dim::FORCE, Dim::VELOCITY) };
    let stall = cx.num(named(args, "motor").ok_or("how strong is the motor? `motor: 0.2 N*m` (its stall torque; a force for a slide)")?, fdim, "motor")?;
    let speed = cx.num(named(args, "speed").ok_or("how fast does it run free? `speed: 30 rpm` (mm/s for a slide)")?, sdim, "speed")?;
    let friction = match named(args, "friction") {
        Some(e) => cx.num(e, fdim, "friction")?,
        None => 0.0,
    };
    let span = j.range.1 - j.range.0;
    // The first time it reaches the far end, from the trace.
    let there = |r: &dynamics::Report| {
        // (The body started posed at range.0: its value is range.0 plus its move.)
        r.trace.iter().find(|(_, poses)| j.range.0 + value_of(j, &f_rel(&r.bodies[0], &poses[0])) >= j.range.1 - span * 0.02).map(|(t, _)| *t)
    };
    let to = |secs: f64, finer: usize| joint_run(cx, j, j.range.0, friction, None, Some(Motor { stall, free_speed: speed }), secs, finer);
    // For as long as it takes: until it is there, or stands still.
    let mut secs = (3.0 * span * if hinge { std::f64::consts::PI / 180.0 } else { 1.0 } / speed.abs().max(1e-9)).clamp(0.5, 1800.0);
    let (end, top, r, reached) = loop {
        let (end, top, r, _) = to(secs, 1)?;
        let b = &r.bodies[0];
        let still = if hinge { b.spin.length() < 1e-3 * speed.abs() } else { b.velocity.length() < 1e-3 * speed.abs() };
        let reached = there(&r);
        if reached.is_some() || still || matches!(r.stop, dynamics::Stop::Settled(_)) {
            break (end, top, r, reached);
        }
        if secs >= 1800.0 {
            return Err(format!("still on its way after {}: at {} of {}{}", super::heat::long(secs), r1(end), trim(j.range.1), if hinge { "°" } else { " mm" }));
        }
        secs = (4.0 * secs).min(1800.0);
    };
    // Stepped through twice as finely it takes as long, but for what is said to be the error.
    let again = there(&to(secs, 2)?.2);
    let off = match (reached, again) {
        (Some(a), Some(b)) => (a - b).abs() + 0.01,
        (None, None) => 0.0,
        _ => f64::INFINITY,
    };
    let unit = if hinge { "°" } else { " mm" };
    match reached {
        Some(t) => Ok(Answer::Near(t, Dim::TIME, format!(" from {} to {}{unit} (top speed {} m/s at its tip) [tier: rigid-body run with the motor's torque-speed line, gravity and joint friction]", trim(j.range.0), trim(j.range.1), trim((top * 100.0).round() / 100.0)), off)),
        None if off > 0.0 => Err("not proven: whether the motor gets it there hangs on how finely its motion is stepped through: give it a stronger motor".into()),
        None => Ok(Answer::Measure(
            f64::INFINITY,
            Dim::TIME,
            format!(
                ": it never gets there, it stalls at {}{unit} (the motor's {} cannot beat gravity and friction there): a stronger motor, gearing, or a counterweight or spring [tier: rigid-body run, {} s simulated]",
                r1(end),
                show(stall, fdim),
                trim((r.simulated * 100.0).round() / 100.0)
            ),
        )),
    }
}

/// A traced pose as a placement of the body's starting coordinates.
fn f_rel(b: &dynamics::BodyReport, p: &dynamics::Pose) -> ploceus_geom::Frame {
    // The trace gives the centre-of-mass pose: its rotation is the body's, and the body's
    // starting centre of mass maps to `p.pos`.
    let rot = p.frame();
    let c0 = b.placement.to_local(b.center);
    ploceus_geom::Frame { origin: p.pos - rot.dir_to_world(c0), x: rot.x, y: rot.y, z: rot.z }
}
