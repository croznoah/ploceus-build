//! Closed kinematic loops in the assembly language: a part joined to two others.
//!
//! ```text
//! assembly {
//!   crank   hinge +z at {x: 0, y: 0} range [0, 360]
//!   coupler hinge +z at {x: 0, y: 15} on crank
//!   rocker  hinge +z at {x: 40, y: 0}
//!   coupler hinge +z at {x: 40, y: 35} on rocker     // a second line: closes the loop
//! }
//! ```
//! The first line of a part is its joint in the tree (`on` its parent, or the frame); a second
//! line for the same part joins it to another part as well (`on` a jointed part, or the frame
//! when `on` names a part that does not move or is left out). The parts on the loop then move
//! together: one joint drives. When a part of the loop is itself moved from outside (`crank
//! gear motor`), that part does, over what its gear, belt or cam gives it; else the loop's
//! `continuous` line, else the one with a written `range`, else its first line,
//! and ploceus-sim's kinematics (which solves loops) traces the rest over the range: each joint's
//! range from where it is built, the dead points (a joint turning back), where the driver
//! locks, the worst transmission angle at each closing pin, a planar four-bar's Grashof type,
//! and the parts that run into each other or into the rest over the cycle (checked on the
//! meshes at every other step).

use ploceus_geom::math::Math;
use crate::Ev;
use crate::motion::{Joint, JointKind};
use ploceus_geom::Vec3;
use ploceus_lang::ast::{File, Item, Statement};
use ploceus_lang::units::trim;
use ploceus_lang::{Diag, Span};
use ploceus_sim::kinematics::{CamProfile, FourBar, Grashof, JointSpec, Link, Mechanism, Sweep, SweepSettings};
use std::collections::{HashMap, HashSet};

fn r1(x: f64) -> f64 {
    let v = (x * 10.0).round() / 10.0;
    if v == 0.0 { 0.0 } else { v }
}
fn r2(x: f64) -> f64 {
    let v = (x * 100.0).round() / 100.0;
    if v == 0.0 { 0.0 } else { v }
}
fn pt(p: Vec3) -> String {
    format!("({}, {}, {})", trim(r1(p.x)), trim(r1(p.y)), trim(r1(p.z)))
}

/// The joints read from the assembly lines, split into the tree (each part's first line) and
/// the closing joints (a part's second and later lines).
pub(crate) fn split(joints: Vec<Joint>) -> (Vec<Joint>, Vec<Joint>) {
    let mut tree: Vec<Joint> = Vec::new();
    let mut closing = Vec::new();
    for j in joints {
        if tree.iter().any(|t| t.part == j.part) {
            closing.push(j);
        } else {
            tree.push(j);
        }
    }
    (tree, closing)
}

/// The joint lines of the assembly blocks (not mates or `with` lines), in file order.
fn joint_lines(file: &File) -> Vec<&Statement> {
    file.items
        .iter()
        .filter_map(|i| if let Item::Assembly { lines, .. } = i { Some(lines) } else { None })
        .flatten()
        .filter(|s| !crate::mate::is_mate(s) && !s.clauses.iter().any(|c| c.kw.name == "with"))
        .collect()
}

/// A loop: its parts (with the tree joints that move them), its closing joints, the part that
/// drives it, and the parts that only ride on it (children and followers).
#[derive(Clone, Debug)]
pub(crate) struct Loop {
    pub members: Vec<String>,
    /// The members that move with the loop: on its cycle, or following one that is.
    pub cycle: Vec<String>,
    pub closing: Vec<Joint>,
    pub driver: String,
    /// What the driver does (degrees or mm), worked out by `drive::trace`.
    pub range: (f64, f64),
    /// It solved over that range, without what runs into what (`drive::trace`).
    pub solved: Option<std::sync::Arc<Sweep>>,
}

/// The steps a loop is solved in over its range.
pub(crate) const STEPS: usize = 120;

fn chain(tree: &[Joint], part: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = Some(part.to_string());
    while let Some(c) = cur {
        if out.contains(&c) || !tree.iter().any(|j| j.part == c) {
            break;
        }
        cur = tree.iter().find(|j| j.part == c).and_then(|j| j.parent.clone());
        out.push(c);
    }
    out
}

/// Validate the closing joints and group them into loops. Bad closing lines are reported and
/// dropped.
pub(crate) fn find(ev: &mut Ev, file: &File, tree: &[Joint], closing: Vec<Joint>) -> Vec<Loop> {
    let lines = joint_lines(file);
    // The span of the k-th line of a part.
    let span_of = |part: &str, k: usize| lines.iter().filter(|s| s.subject.name == part).nth(k).map_or(Span::default(), |s| s.span);
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut good: Vec<Joint> = Vec::new();
    for mut c in closing {
        let k = seen.entry(c.part.clone()).or_insert(0);
        *k += 1;
        let span = span_of(&c.part, *k);
        let bad = |msg: String, fix: String| Diag::error("E0720", msg, span).path(c.part.clone()).fix(fix);
        if c.follows.is_some() || c.coupling.is_some() {
            ev.diags.push(bad(
                format!("`{}` already has a joint line: a second line closes a loop with a hinge, slide or ball to another part, not a gear, belt, cam or `follows`", c.part),
                format!("put the coupling on `{}`'s first line, or close the loop with `{} hinge +z at {{…}} on <part>`", c.part, c.part),
            ));
            continue;
        }
        if c.kind == JointKind::Screw {
            ev.diags.push(bad(format!("a loop closes with a hinge, slide or ball: `{}`'s second line is a screw", c.part), format!("`{} hinge +z at {{…}} on <part>`", c.part)));
            continue;
        }
        // Where its pin is: a hinge or ball closing a loop needs its `at`.
        let st = lines.iter().filter(|s| s.subject.name == c.part).nth(*k);
        let has_at = st.is_some_and(|s| s.clauses.iter().any(|cl| cl.kw.name == "at") || s.clauses.iter().any(|cl| matches!(cl.kw.name.as_str(), "hinge" | "ball") && cl.value.as_ref().is_some_and(|v| matches!(v.kind, ploceus_lang::ast::ExprKind::Field { .. }))));
        if c.kind != JointKind::Slide && !has_at {
            ev.diags.push(bad(
                format!("where is the pin that joins `{}` to {}? A closing hinge needs its point", c.part, c.parent.as_deref().map_or("the frame".to_string(), |p| format!("`{p}`"))),
                format!("`{} hinge +z at {{x: …, y: …}}{}` (the point the two parts turn about)", c.part, c.parent.as_deref().map(|p| format!(" on {p}")).unwrap_or_default()),
            ));
            continue;
        }
        // `on` a part that does not move: joined to the frame.
        if let Some(p) = &c.parent
            && !tree.iter().any(|j| &j.part == p)
        {
            if !ev.part_index.contains_key(p) {
                ev.diags.push(bad(format!("no part `{p}` to join `{}` to", c.part), format!("`on` names a part (a jointed one, or one that stays still), or leave it out to join `{}` to the frame", c.part)));
                continue;
            }
            c.parent = None;
        }
        if c.parent.as_deref() == Some(c.part.as_str()) {
            ev.diags.push(bad(format!("`{}` cannot be joined to itself", c.part), format!("`{} hinge +z at {{…}} on <another part>`", c.part)));
            continue;
        }
        let own = tree.iter().find(|j| j.part == c.part).and_then(|j| j.parent.clone());
        if own == c.parent && tree.iter().find(|j| j.part == c.part).is_some_and(|j| j.kind == c.kind && j.axis.dot(c.axis).abs() > 1.0 - 1e-9 && ((j.point - c.point).cross(j.axis)).length() < 1e-6) {
            ev.diags.push(bad(
                format!("`{}`'s second line repeats its first (the same joint to {}): it closes no loop", c.part, own.as_deref().map_or("the frame".to_string(), |p| format!("`{p}`"))),
                "delete the second line, or join it to another part with `on <part>`".to_string(),
            ));
            continue;
        }
        good.push(c);
    }
    let mut loops = group(tree, good);
    for l in &mut loops {
        let order: Vec<&str> = lines.iter().map(|s| s.subject.name.as_str()).collect();
        let on_loop = |n: &str| l.members.iter().any(|m| m == n) && tree.iter().any(|j| j.part == n && j.follows.is_none() && j.kind != JointKind::Ball);
        let with = |w: &str| lines.iter().find(|s| on_loop(&s.subject.name) && s.clauses.iter().any(|c| c.kw.name == w)).map(|s| s.subject.name.clone());
        // Moved from outside (worked out by `group`), else the first loop line in the file
        // that is `continuous`, else with a written range, else the first.
        if l.driver.is_empty() {
            l.driver = with("continuous").or_else(|| with("range")).or_else(|| order.iter().find(|n| on_loop(n)).map(|n| n.to_string())).unwrap_or_default();
        }
        l.members.sort_by_key(|m| order.iter().position(|n| n == m).unwrap_or(usize::MAX));
    }
    loops.retain(|l| !l.driver.is_empty());
    loops
}

/// The closing joints grouped into loops (those whose chains share parts), each with its
/// members: the parts on the cycle and what rides on them. The driver is left empty.
pub(crate) fn group(tree: &[Joint], closing: Vec<Joint>) -> Vec<Loop> {
    let mut loops: Vec<Loop> = Vec::new();
    for c in closing {
        let mut set: Vec<String> = chain(tree, &c.part);
        if let Some(p) = &c.parent {
            for x in chain(tree, p) {
                if !set.contains(&x) {
                    set.push(x);
                }
            }
        }
        let hit: Vec<usize> = (0..loops.len()).filter(|&i| loops[i].members.iter().any(|m| set.contains(m))).collect();
        let mut merged = Loop { members: set, cycle: Vec::new(), closing: vec![c], driver: String::new(), range: (0.0, 0.0), solved: None };
        for &i in hit.iter().rev() {
            let l = loops.remove(i);
            for m in l.members {
                if !merged.members.contains(&m) {
                    merged.members.push(m);
                }
            }
            merged.closing.extend(l.closing);
        }
        loops.push(merged);
    }
    // What moves a loop from outside: a member that follows a part not on the loop.
    let leader = |n: &str| tree.iter().find(|j| j.part == n).and_then(|j| j.follows.as_ref()).map(|f| f.0.clone());
    let leaders = |n: &str| -> Vec<String> {
        let mut up: Vec<String> = Vec::new();
        let mut at = leader(n);
        while let Some(x) = at.filter(|x| !up.contains(x)) {
            at = leader(&x);
            up.push(x);
        }
        up
    };
    for l in &mut loops {
        l.cycle = l.members.clone();
        let from: Vec<String> = l.members.iter().filter(|m| { let up = leaders(m); !up.is_empty() && !up.iter().any(|x| l.members.contains(x)) }).cloned().collect();
        match &from[..] {
            [] => {}
            [one] => l.driver = one.clone(),
            // Two or more members geared together outside the loop (a geared five-bar): the
            // parts between them belong to it, and what moves those drives it.
            [first, ..] => {
                l.driver = leaders(first).pop().unwrap_or_else(|| first.clone());
                for x in from.iter().flat_map(|m| leaders(m)) {
                    if !l.members.contains(&x) {
                        l.members.push(x.clone());
                        l.cycle.push(x);
                    }
                }
            }
        }
    }
    // What rides on the loop: joints `on` a member and joints following one (transitively), but
    // for those of another loop.
    for i in 0..loops.len() {
        let taken: HashSet<String> = loops.iter().enumerate().filter(|(k, _)| *k != i).flat_map(|(_, l)| l.members.iter().cloned()).collect();
        let l = &mut loops[i];
        loop {
            let more: Vec<String> = tree
                .iter()
                .filter(|j| !l.members.contains(&j.part) && !taken.contains(&j.part))
                .filter(|j| j.parent.as_ref().is_some_and(|p| l.members.contains(p)) || j.follows.as_ref().is_some_and(|f| l.members.contains(&f.0)))
                .map(|j| j.part.clone())
                .collect();
            if more.is_empty() {
                break;
            }
            l.members.extend(more);
        }
    }
    loops
}

/// A part's mesh (with what it carries), in its built place.
fn mesh_of(parts: &[crate::PartModel], names: &[String]) -> ploceus_sim::dynamics::TriMesh {
    let mp = ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.3 };
    let mut mesh = ploceus_sim::dynamics::TriMesh::default();
    for n in names {
        let Some(b) = parts.iter().find(|p| &p.name == n).and_then(|p| p.body.as_ref()) else { continue };
        let m = ploceus_kernel::tessellate(b, &mp);
        let off = mesh.positions.len() as u32;
        mesh.positions.extend_from_slice(&m.positions);
        mesh.triangles.extend(m.triangles.iter().map(|t| t.map(|x| x + off)));
    }
    mesh
}

/// One loop built as a ploceus-sim mechanism: the mechanism, each member's tree-joint index, the
/// closing joints' indices, and the driver's joint.
pub(crate) struct Built {
    pub mech: Mechanism,
    pub joint_of: HashMap<String, usize>,
    pub closing: Vec<usize>,
    pub drive: usize,
    pub held: Vec<String>,
}

/// The loop as a mechanism. `meshes`: give links their meshes and the rest of the design as
/// the frame (for collisions), but for the parts named: they move too, by the same input, or are soft.
pub(crate) fn build(parts: &[crate::PartModel], tree: &[Joint], l: &Loop, meshes: Option<&HashSet<String>>) -> Option<Built> {
    let mut mech = Mechanism::new();
    mech.ground_name = "the frame".into();
    let mut link_of: HashMap<String, usize> = HashMap::new();
    let mut moving: HashSet<String> = HashSet::new();
    for m in &l.members {
        let j = tree.iter().find(|j| &j.part == m)?;
        let mut names = vec![j.part.clone()];
        names.extend(j.carries.iter().cloned());
        moving.extend(names.iter().cloned());
        let link = if let Some(out) = meshes {
            names.retain(|n| !out.contains(n));
            let mesh = mesh_of(parts, &names);
            if mesh.triangles.is_empty() { Link::new(m) } else { Link::with_mesh(m, mesh, 1.24) }
        } else {
            Link::new(m)
        };
        link_of.insert(m.clone(), mech.add_link(link));
    }
    if let Some(elsewhere) = meshes {
        let rest: Vec<String> = parts.iter().filter(|p| !moving.contains(&p.name) && !elsewhere.contains(&p.name) && p.body.is_some()).map(|p| p.name.clone()).collect();
        let g = mesh_of(parts, &rest);
        if !g.triangles.is_empty() {
            mech.ground_mesh = Some(g);
            mech.ground_name = "the rest".into();
        }
    }
    let centre = |j: &Joint| parts.iter().find(|p| p.name == j.part).and_then(|p| p.mass_props()).map_or(j.point, |mp| mp.centroid);
    let spec = |name: &str, j: &Joint, a: Option<usize>, b: usize| match j.kind {
        JointKind::Hinge => JointSpec::revolute(name, a, b, j.point, j.axis),
        JointKind::Slide => JointSpec::prismatic(name, a, b, centre(j), j.axis),
        JointKind::Screw => JointSpec::screw(name, a, b, j.point, j.axis, j.lead),
        JointKind::Ball => JointSpec::ball(name, a, b, j.point),
    };
    let mut joint_of = HashMap::new();
    for m in &l.members {
        let j = tree.iter().find(|j| &j.part == m)?;
        let a = j.parent.as_ref().and_then(|p| link_of.get(p).copied());
        // Named by the part, and the part it turns on (its angle is counted from that part).
        let name = match &j.parent {
            Some(p) => format!("{m} on {p}"),
            None => m.clone(),
        };
        joint_of.insert(m.clone(), mech.add_joint(spec(&name, j, a, link_of[m])));
    }
    let mut closing = Vec::new();
    for c in &l.closing {
        let a = c.parent.as_ref().and_then(|p| link_of.get(p).copied());
        let name = format!("{} on {}", c.part, c.parent.as_deref().unwrap_or("the frame"));
        closing.push(mech.add_joint(spec(&name, c, a, link_of[&c.part])));
    }
    let drive = *joint_of.get(&l.driver)?;
    // Followers turn with what they follow; parts riding on the loop with their own joint are
    // held where they are built (drive them on their own when the loop is still).
    let mut held = Vec::new();
    for m in &l.members {
        let j = tree.iter().find(|j| &j.part == m)?;
        if let Some((leader, ratio)) = &j.follows {
            let Some(&li) = joint_of.get(leader) else { continue };
            if let Some(t) = &j.cam {
                let table = t.iter().map(|(a, l)| (a.to_radians(), if j.turns() { l.to_radians() } else { *l })).collect();
                mech.add_joint(JointSpec::cam(&format!("{m} on the cam {leader}"), li, joint_of[m], CamProfile::Table(table)));
                continue;
            }
            let lt = tree.iter().find(|x| &x.part == leader).is_some_and(|x| x.turns());
            let deg = std::f64::consts::PI / 180.0;
            let r = match (lt, j.turns()) {
                (true, false) => ratio / deg,
                (false, true) => ratio * deg,
                _ => *ratio,
            };
            mech.add_joint(JointSpec::coupled(&format!("{m} follows {leader}"), li, joint_of[m], r, 0.0));
        } else if *m != l.driver && !on_cycle(tree, l, m) {
            mech.add_joint(JointSpec::coupled(&format!("{m} held"), drive, joint_of[m], 0.0, 0.0));
            held.push(format!("`{m}`"));
        }
    }
    Some(Built { mech, joint_of, closing, drive, held })
}

impl Built {
    /// How far the ball joint `k` is turned in a solved position, against the part it is on: a
    /// turn vector in degrees, the one nearest `was` of those that say the same.
    pub fn ball_turn(&self, k: usize, s: &ploceus_sim::kinematics::Sample, was: Vec3) -> Vec3 {
        let j = &self.mech.joints[k];
        // (What is not among the links is the ground, which does not turn.)
        let Some(child) = s.poses.get(j.b).map(|p| p.rot) else { return Vec3::ZERO };
        let r = j.a.and_then(|a| s.poses.get(a)).map_or(child, |a| a.rot.conj().mul(&child)).to_rotvec() * (180.0 / std::f64::consts::PI);
        let far = r.length();
        if far < 1e-9 {
            return r;
        }
        let u = r / far;
        r + u * (360.0 * ((was.dot(u) - far) / 360.0).round())
    }
}

/// Whether a member lies on a loop's cycle (rather than riding on it).
fn on_cycle(tree: &[Joint], l: &Loop, m: &str) -> bool {
    l.closing.iter().any(|c| chain(tree, &c.part).iter().any(|x| x == m) || c.parent.as_ref().is_some_and(|p| chain(tree, p).iter().any(|x| x == m)))
}

/// A planar four-bar: four hinges about parallel axes, three moving links. Its lengths (ground,
/// crank, coupler, rocker) in the plane, with the names of crank, coupler and rocker.
fn four_bar(tree: &[Joint], l: &Loop) -> Option<(FourBar, [String; 3])> {
    if l.closing.len() != 1 {
        return None;
    }
    let c = &l.closing[0];
    let cyc: Vec<&Joint> = l.members.iter().filter(|m| on_cycle(tree, l, m)).filter_map(|m| tree.iter().find(|j| &j.part == m)).collect();
    if cyc.len() != 3 || c.kind != JointKind::Hinge || cyc.iter().any(|j| j.kind != JointKind::Hinge) {
        return None;
    }
    let ax = c.axis.normalized();
    if cyc.iter().any(|j| j.axis.normalized().dot(ax).abs() < 1.0 - 1e-6) {
        return None;
    }
    let crank = cyc.iter().find(|j| j.part == l.driver && j.parent.is_none())?;
    // The coupler: on the crank; the rocker: the other grounded one.
    let coupler = cyc.iter().find(|j| j.parent.as_deref() == Some(crank.part.as_str()))?;
    let rocker = cyc.iter().find(|j| j.parent.is_none() && j.part != crank.part)?;
    // The closing line joins the coupler to the rocker (either way round).
    let joins = (c.part == coupler.part && c.parent.as_deref() == Some(rocker.part.as_str())) || (c.part == rocker.part && c.parent.as_deref() == Some(coupler.part.as_str()));
    if !joins {
        return None;
    }
    let flat = |p: Vec3| p - ax * p.dot(ax);
    let (o2, a, b, o4) = (flat(crank.point), flat(coupler.point), flat(c.point), flat(rocker.point));
    let fb = FourBar { ground: (o4 - o2).length(), crank: (a - o2).length(), coupler: (b - a).length(), rocker: (b - o4).length() };
    Some((fb, [crank.part.clone(), coupler.part.clone(), rocker.part.clone()]))
}

/// The worst transmission angle at each closing hinge over the sweep: the angle between the
/// lines from the closing pin to the next joint on each of its two parts (90° is best), with
/// the driver value it happens at.
fn transmission(b: &Built, sw: &Sweep) -> Vec<(String, f64, f64)> {
    let m = &b.mech;
    let mut out = Vec::new();
    for &ci in &b.closing {
        let c = &m.joints[ci];
        if !matches!(c.kind, ploceus_sim::kinematics::JointKind::Revolute { .. }) {
            continue;
        }
        // Another joint point on a link (or the frame).
        let ploceus_sim::kinematics::JointKind::Revolute { axis } = c.kind else { continue };
        let other = |l: Option<usize>| -> Option<(Option<usize>, Vec3)> {
            let on = || m.joints.iter().enumerate().filter(|(k, o)| *k != ci && !o.is_coupling() && (o.a == l || Some(o.b) == l)).map(|(_, o)| o);
            let slides = |o: &ploceus_sim::kinematics::JointSpec| match o.kind {
                ploceus_sim::kinematics::JointKind::Prismatic { axis } => Some(axis),
                _ => None,
            };
            if let Some(o) = on().find(|o| slides(o).is_none() && (o.point - c.point).length() > 1e-6) {
                return Some((l, o.point));
            }
            // A slide is a link without end, square to the way it goes.
            on().find_map(slides).map(|s| axis.cross(s)).filter(|v| v.length() > 1e-6).map(|v| (l, c.point + v.normalized() * 10.0))
        };
        let (Some((la, pa)), Some((lb, pb))) = (other(c.a), other(Some(c.b))) else { continue };
        let mut worst = (f64::INFINITY, 0.0);
        for s in &sw.samples {
            let w = |l: Option<usize>, p: Vec3| l.map_or(p, |i| s.poses[i].to_world(p));
            let pin = w(Some(c.b), c.point);
            let (u, v) = (w(la, pa) - pin, w(lb, pb) - pin);
            if u.length() < 1e-9 || v.length() < 1e-9 {
                continue;
            }
            let ang = (u.normalized().dot(v.normalized())).clamp(-1.0, 1.0).dacos().to_degrees();
            let mu = ang.min(180.0 - ang);
            if mu < worst.0 {
                worst = (mu, s.drive);
            }
        }
        if worst.0.is_finite() {
            out.push((c.name.clone(), worst.0, worst.1));
        }
    }
    out
}

/// Trace every loop from its driver: a `mechanism:` note per loop, and warnings for a driver that
/// locks (W0711), parts that collide over the cycle (W0720), a joint driven past its written range
/// (W0721), and a loop that cannot move or is not held by its driver (W0722). Returns the number
/// of joints checked.
pub(crate) fn check(ev: &mut Ev, file: &File, model: &mut crate::Model, tree: &[Joint], loops: &[Loop]) -> usize {
    let lines = joint_lines(file);
    let span_first = |part: &str| lines.iter().find(|s| s.subject.name == part).map_or(Span::default(), |s| s.span);
    let ranged = |part: &str| lines.iter().find(|s| s.subject.name == part).is_some_and(|s| s.clauses.iter().any(|c| c.kw.name == "range"));
    let mut checked = 0;
    for l in loops {
        let _doing = ploceus_kernel::times::doing(|| format!("moving `{}` and its loop", l.driver));
        // What else the same input moves is not in the way where it is built: the motion check
        // looks at the two moving.
        let input = crate::drive::input_of(tree, loops, &l.driver);
        let mut also = crate::drive::moved(tree, loops, &input);
        also.push(input.clone());
        also.retain(|m| !l.members.contains(m));
        let mut elsewhere = crate::drive::with_riders(tree, &also);
        // (Nor is what is soft.)
        elsewhere.extend(crate::accept::soft_parts(file).into_iter().map(String::from));
        let Some(built) = build(&ev.parts, tree, l, Some(&elsewhere)) else { continue };
        let dj = tree.iter().find(|j| j.part == l.driver).cloned();
        let Some(dj) = dj else { continue };
        // Told by the input that moves the loop, where gears or belts link the two.
        let (who, per) = if input == l.driver { (input.clone(), 1.0) } else { crate::drive::ratio_to(tree, &l.driver, &input).map_or((l.driver.clone(), 1.0), |r| (input.clone(), r)) };
        let limits = ranged(&who);
        let (from, to) = l.range;
        let span = span_first(&l.driver);
        let conv = |v: f64| if dj.turns() { v.to_radians() } else { v };
        let back = |v: f64| if dj.turns() { v.to_degrees() } else { v };
        let u = dj.unit();
        let set = SweepSettings { steps: STEPS, mesh_every: 2, ..SweepSettings::default() };
        let sw = crate::kin::sweep_on(&built.mech, built.drive, conv(from), conv(to), &set, l.solved.as_deref());
        checked += l.members.len() + l.closing.len();
        let cyc: Vec<String> = l.members.iter().filter(|m| on_cycle(tree, l, m)).map(|m| format!("`{m}`")).collect();
        let closes: Vec<String> = l.closing.iter().map(|c| format!("`{}` to {}", c.part, c.parent.as_deref().map_or("the frame".to_string(), |p| format!("`{p}`")))).collect();
        let mut parts: Vec<String> = vec![format!("closed loop {} (closed by the second line joining {})", cyc.join(", "), closes.join(" and "))];
        if sw.samples.is_empty() {
            let why = sw.warnings.first().cloned().unwrap_or_else(|| "the joints do not close".into());
            ev.diags.push(
                Diag::warning("W0722", format!("the loop {} cannot be put together as built: {why}", cyc.join(", ")), span)
                    .path(l.driver.clone())
                    .fix("give each closing line the point where the two parts are pinned together as built (both parts reach it), with axes parallel to the other hinges of the loop"),
            );
            model.notes.push(crate::Note::new("N0311", format!("mechanism: {}; not traced: {why}", parts.join("; "))));
            continue;
        }
        let by = if input == l.driver { String::new() } else { format!(", which `{input}` moves,") };
        parts.push(format!("driven by `{}`{by} from {}{u} to {}{u}", l.driver, trim(r2(from)), trim(r2(to))));
        let u = tree.iter().find(|j| j.part == who).map_or(u, |j| j.unit());
        // Two driver values as the input's, the lower first.
        let told = |a: f64, b: f64| ((a / per).min(b / per), (a / per).max(b / per));
        let sl = sw.lines();
        for s in sl.iter().skip(1) {
            if s.starts_with("collision:") || s.starts_with("warning:") || s.starts_with("rubbing:") {
                continue;
            }
            parts.push(s.clone());
        }
        let jname = |k: usize| built.mech.joints[k].name.clone();
        if !built.held.is_empty() {
            parts.push(format!("{} held where built while the loop moves", built.held.join(", ")));
        }
        // A planar four-bar in closed form.
        if let Some((fb, [crank, coupler, rocker])) = four_bar(tree, l) {
            let g = fb.classify();
            let kind = match g {
                Grashof::CrankRocker => format!("a Grashof crank-rocker: `{crank}` can turn all the way round, `{rocker}` swings"),
                Grashof::DoubleCrank => format!("a Grashof double-crank (drag link): `{crank}` and `{rocker}` both turn all the way round"),
                Grashof::RockerCrank => format!("a Grashof rocker-crank: `{rocker}` turns all the way round, `{crank}` only swings"),
                Grashof::DoubleRocker => format!("a Grashof double-rocker: only `{coupler}` turns all the way round"),
                Grashof::ChangePoint => "a change-point linkage (shortest + longest = the other two): it folds flat and can flip branch there; add a stop".to_string(),
                Grashof::TripleRocker => format!("not Grashof (shortest + longest > the other two): no link turns all the way round, `{crank}` swings between dead points"),
            };
            parts.push(format!(
                "four-bar: frame {} mm, `{crank}` {} mm, `{coupler}` {} mm, `{rocker}` {} mm: {kind}",
                trim(r2(fb.ground)),
                trim(r2(fb.crank)),
                trim(r2(fb.coupler)),
                trim(r2(fb.rocker))
            ));
        }
        for (name, mu, at) in transmission(&built, &sw) {
            let low = if mu < 40.0 { " (under 40°: it binds there and needs far more input effort; lengthen the coupler or move the pivots)" } else { "" };
            parts.push(format!("worst transmission angle at `{name}` {}° (at `{}` = {}{u}){low}", trim(r1(mu)), l.driver, trim(r1(back(at))), u = dj.unit()));
        }
        // The driver locks.
        if let Some(lk) = sw.lock.as_ref().filter(|_| sw.mobility != 0) {
            let at = back(lk.at);
            let why = match &lk.aligned {
                Some((a, b, j)) => format!("`{a}` and `{b}` line up at `{j}` (a dead point)"),
                None => "the joints cannot close beyond it".into(),
            };
            // Stuck where it starts: how far it goes the other way.
            let (lo, hi) = if (lk.at - conv(from)).abs() < 1e-6 * (1.0 + lk.at.abs()) {
                let span = conv(to) - conv(from);
                let rev = crate::kin::sweep(&built.mech, built.drive, conv(from), conv(from) - span, &SweepSettings { steps: 120, mesh_every: 1000, ..SweepSettings::default() });
                if to > from { (back(rev.reached.1).ceil(), from) } else { (from, back(rev.reached.1).floor()) }
            } else if to > from {
                (from, at.floor())
            } else {
                (at.ceil(), from)
            };
            let (lo, hi) = told(lo, hi);
            let mut fix = format!("limit `{}` to what it reaches: `range [{}, {}]`", who, trim(r1(lo)), trim(r1(hi)));
            if let Some((fb, [crank, _, _])) = four_bar(tree, l)
                && crank == l.driver
                && (to - from).abs() >= 359.0
            {
                // Grashof with the crank shortest: crank + longest other <= the other two.
                let o = [fb.ground, fb.coupler, fb.rocker];
                let longest = o.iter().cloned().fold(0.0, f64::max);
                let sum: f64 = o.iter().sum::<f64>() - longest;
                let most = (sum - longest).min(o.iter().cloned().fold(f64::INFINITY, f64::min));
                if most > 0.5 {
                    fix += &format!(", or for a full turn make `{crank}` at most {} mm long (its pin that much closer to its pivot), so it is the shortest link and shortest + longest <= the other two", trim((most * 0.95 * 10.0).floor() / 10.0));
                }
            }
            ev.diags.push(Diag::warning("W0711", format!("`{}` cannot go through its range: the loop locks at {}{u} ({why})", who, trim(r1(at / per))), span).path(l.driver.clone()).fix(fix));
        }
        // Too free or too stiff.
        if sw.mobility == 0 {
            ev.diags.push(
                Diag::warning("W0722", format!("the loop {} cannot move: its joints leave no free motion (axes that are not parallel, or a joint too many)", cyc.join(", ")), span)
                    .path(l.driver.clone())
                    .fix("make the loop's hinges turn about parallel axes, or turn one closing hinge into a `ball`"),
            );
        } else if sw.mobility > 1 {
            ev.diags.push(
                Diag::warning("W0722", format!("driving `{}` leaves {} motion(s) of the loop {} free: something in it flops, or it is moved from more than one place", l.driver, sw.mobility - 1, cyc.join(", ")), span)
                    .path(l.driver.clone())
                    .fix("join the loose part to one more part (another closing line), or drive it too with `follows`; one moved from several places at once (a platform on six legs) takes its joint line on the part they move together, and each input then goes where that puts it"),
            );
        }
        // A member with a written range that the loop drives past it.
        for (m, &k) in &built.joint_of {
            if *m == l.driver || !ranged(m) {
                continue;
            }
            let (Some(j), Some((lo, hi))) = (tree.iter().find(|j| &j.part == m), sw.ranges.get(k).copied().flatten()) else { continue };
            let s = if j.turns() { 180.0 / std::f64::consts::PI } else { 1.0 };
            let (lo, hi) = (lo * s, hi * s);
            let tol = if j.turns() { 0.5 } else { 0.05 };
            if lo < j.range.0 - tol || hi > j.range.1 + tol {
                ev.diags.push(
                    Diag::warning("W0721", format!("the loop drives `{m}` from {}{} to {}{}, past its range [{}, {}]: it hits its stop and the loop jams there", trim(r1(lo)), j.unit(), trim(r1(hi)), j.unit(), trim(j.range.0), trim(j.range.1)), span_first(m))
                        .path(m.clone())
                        .fix(format!("widen `{m}`'s range to `range [{}, {}]`, or limit `{}`'s range so `{m}` stays inside it", trim(r1(lo.floor())), trim(r1(hi.ceil())), who)),
                );
            }
        }
        // Collisions over the cycle (the parts' meshes, every other step): one warning per
        // moving part, at its own joint line (a part that stands still is named by where the
        // hit is).
        let standing = |p: Vec3| -> String {
            // (What rides on a moving part moves with it.)
            let rides = |q: &str| l.members.iter().any(|m| m == q || tree.iter().any(|j| &j.part == m && j.carries.iter().any(|c| c == q)));
            let depth = |q: &crate::PartModel| {
                let (lo, hi) = q.body.as_ref()?.bounds()?;
                if p.x < lo.x - 0.5 || p.y < lo.y - 0.5 || p.z < lo.z - 0.5 || p.x > hi.x + 0.5 || p.y > hi.y + 0.5 || p.z > hi.z + 0.5 {
                    return None;
                }
                let mesh = mesh_of(&ev.parts, std::slice::from_ref(&q.name));
                ploceus_sim::dynamics::Collider::new(mesh, 0.0).nearest(p, f64::INFINITY).map(|s| s.dist)
            };
            let hit = ev.parts.iter().filter(|q| !rides(&q.name) && !elsewhere.contains(&q.name)).filter_map(|q| Some((depth(q)?, q))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|h| h.1);
            hit.map_or("a part that stands still".to_string(), |q| format!("`{}` (it stands still)", q.name))
        };
        // Meshes are checked every `mesh_every` positions: a hit can start that far before it is seen.
        let step = (to - from).abs() / set.steps.max(1) as f64 * set.mesh_every.max(1) as f64;
        let mut warned: Vec<String> = Vec::new();
        for c in &sw.collisions {
            // The moving part is the subject; the other is a moving part or one that stands still.
            let (mover, other) = if c.a == built.mech.ground_name { (c.b.clone(), standing(c.point)) } else if c.b == built.mech.ground_name { (c.a.clone(), standing(c.point)) } else { (c.a.clone(), format!("`{}`", c.b)) };
            let (a, b) = told(back(c.first), back(c.last));
            // (Past a cam there is no telling where the input is then: anywhere in its range.)
            let (ca, cb) = if who == input { (a, b) } else { tree.iter().find(|j| j.part == input).map_or((a, b), |j| j.range) };
            model.collisions.push(crate::motion::Collision { joint: input.clone(), other: format!("{} (moving {mover})", other.replace('`', "").replace(" (it stands still)", "")), from: ca, to: cb });
            if warned.contains(&mover) || warned.len() >= 4 {
                continue;
            }
            warned.push(mover.clone());
            let (first, last) = (a, b);
            let step = step / per.abs();
            let (from, to) = told(from, to);
            // A range that stops short of the hit: before it if there is room, else after it.
            let range = if first - step > from + 1e-9 {
                format!("range [{}, {}]", trim(r1(from)), trim(r1(((first - step) * 10.0).floor() / 10.0)))
            } else {
                format!("range [{}, {}]", trim(r1(((last + step) * 10.0).ceil() / 10.0)), trim(r1(to)))
            };
            let or_limit = if limits { format!(", or limit `{who}` to `{range}`") } else { String::new() };
            ev.diags.push(
                Diag::warning(
                    "W0720",
                    format!(
                        "over the cycle `{mover}` runs into {other} from `{}` = {}{u} to {}{u}, up to {} mm deep near {} (deepest at {}{u})",
                        who,
                        trim(r1(first)),
                        trim(r1(last)),
                        trim(r2(c.depth)),
                        pt(c.point),
                        trim(r1(back(c.drive_at_deepest) / per))
                    ),
                    if mover == l.driver { span } else { span_first(&mover) },
                )
                .path(mover.clone())
                .fix(format!("move `{mover}` out of the other's path near {} (another layer along the hinge axis, or a shorter link){or_limit}. If it is meant to bend there (a detent, a snap tongue), make what bends a part of its own marked `soft`, or check its bend (`check flex_strain(<part>) <= 0.02`) and `accept W0720` with that as the reason", pt(c.point))),
            );
        }
        if sw.collisions.is_empty() {
            parts.push("no parts run into each other over the cycle".into());
        }
        let _ = jname;
        // Several rods that spin on their two balls: said once.
        const SPINS: &str = " can spin about the line through its ball joints ";
        let spin: Vec<String> = parts.iter().filter_map(|p| Some(p.strip_prefix("note: ")?.split_once(SPINS)?.0.to_string())).collect();
        if spin.len() > 1 {
            let at = parts.iter().position(|p| p.contains(SPINS)).unwrap_or(0);
            parts.retain(|p| !p.contains(SPINS));
            parts.insert(at, format!("{} can each spin about the line through their two ball joints without moving anything else (not counted, and held still here)", spin.join(", ")));
        }
        // How near two parts on one joint come is told away from that joint.
        let m = &built.mech;
        let of = |k: Option<usize>| k.and_then(|k| m.links.get(k)).map_or(m.ground_name.as_str(), |l| l.name.as_str());
        for p in parts.iter_mut().filter(|p| p.starts_with("closest approach: ")) {
            let joined = m.joints.iter().any(|j| {
                let (a, b) = (of(j.a), of(Some(j.b)));
                [(a, b), (b, a)].iter().any(|(a, b)| p.starts_with(&format!("closest approach: `{a}` passes `{b}` ")))
            });
            if joined {
                *p += &format!(" (looked at more than {} mm from the joint they share)", trim(set.joint_zone));
            }
        }
        model.notes.push(crate::Note::new("N0311", format!("mechanism: {} [tier: kinematic loop solve, {} positions; parts checked on their meshes every 2nd]", parts.join("; "), sw.samples.len())));
    }
    checked
}

/// The parts on a built model's loops (each closing line's part and the part it joins, with
/// their joint chains): the checks that read one joint at a time leave them to the loop.
pub(crate) fn looped(model: &crate::Model) -> HashSet<String> {
    let mut out = HashSet::new();
    for c in &model.loop_joints {
        out.extend(chain(&model.joints, &c.part));
        if let Some(p) = &c.parent {
            out.extend(chain(&model.joints, p));
        }
    }
    out
}

fn val(j: &Joint, v: f64) -> String {
    format!("{}{}", trim(r2(v)), j.unit())
}

/// Every joint value of the closed loop `driver` is on (or moves from outside), with `driver` at
/// `value` (degrees for a hinge, mm for a slide, from where it is built): the loop solved there
/// by the same solver and branch-following as its sweep, starting from where it is built. The map
/// holds each loop member's tree joint (the parts riding on the loop stay where built: 0).
pub fn solve_at(model: &crate::Model, driver: &str, value: f64) -> Result<HashMap<String, f64>, String> {
    let tree = &model.joints;
    let j = tree.iter().find(|j| j.part == driver).ok_or_else(|| format!("`{driver}` has no joint in an `assembly` block"))?;
    let loops = group(tree, model.loop_joints.clone());
    let Some(l) = loops.iter().find(|l| l.driver == driver || on_cycle(tree, l, driver)) else {
        return Ok(HashMap::from([(driver.to_string(), value)]));
    };
    if j.kind == JointKind::Ball {
        return Err(format!("`{driver}` cannot set the loop: pose a hinge or slide on it"));
    }
    let l = Loop { driver: driver.to_string(), ..l.clone() };
    // Many turns: what is left over after the whole ones, and what each whole one adds.
    let turns = if j.turns() && value.abs() > 360.0 { (value / 360.0).trunc() } else { 0.0 };
    let mut out = solve_to(model, &l, j, value - 360.0 * turns, value)?;
    if turns != 0.0 {
        for (m, x) in solve_to(model, &l, j, 360.0 * turns.signum(), value)? {
            if crate::motion::is_turn(&m) || tree.iter().any(|j| j.part == m && j.kind == JointKind::Ball) {
                continue;
            }
            *out.entry(m).or_insert(0.0) += x * turns.abs();
        }
    }
    out.insert(driver.to_string(), value);
    Ok(out)
}

/// The loop's joints with its driver `j` at `value`, on the way to `asked`.
fn solve_to(model: &crate::Model, l: &Loop, j: &Joint, value: f64, asked: f64) -> Result<HashMap<String, f64>, String> {
    let (tree, driver) = (&model.joints, &l.driver);
    let b = build(&model.parts, tree, l, None).ok_or_else(|| format!("the loop through `{driver}` could not be set up"))?;
    let conv = |j: &Joint, v: f64| if j.turns() { v.to_radians() } else { v };
    let target = conv(j, value);
    let steps = ((value.abs() / if j.turns() { 2.0 } else { 0.5 }).ceil() as usize).clamp(4, 180);
    let sw = crate::kin::sweep(&b.mech, b.drive, 0.0, target, &SweepSettings { steps, mesh_every: usize::MAX, ..SweepSettings::default() });
    let Some(last) = sw.samples.last() else {
        return Err(format!("the loop through `{driver}` cannot be put together as built: {}", sw.warnings.first().cloned().unwrap_or_else(|| "the joints do not close".into())));
    };
    if let Some(lk) = &sw.lock {
        let at = if j.turns() { lk.at.to_degrees() } else { lk.at };
        return Err(format!("the loop locks at `{driver}` = {} on the way from where it is built, so it cannot reach {}", val(j, at), val(j, asked)));
    }
    let mut out = HashMap::new();
    for (m, &k) in &b.joint_of {
        let Some(mj) = tree.iter().find(|x| &x.part == m) else { continue };
        if mj.kind == JointKind::Ball {
            if on_cycle(tree, l, m) {
                let t = b.ball_turn(k, last, Vec3::ZERO);
                out.insert(m.clone(), t.length());
                out.extend(crate::motion::turn_names(m).into_iter().zip([t.x, t.y, t.z]));
            }
            continue;
        }
        let x = last.values.get(k).copied().flatten().unwrap_or(0.0);
        out.insert(m.clone(), if mj.turns() { x.to_degrees() } else { x });
    }
    Ok(out)
}

/// The joint values for a pose as written (`lid=60, crank=30`): those given, and those of every
/// joint that moves with them: down gears, belts and cams, through each closed loop (solved from
/// the one joint of it known, [`solve_at`]), and back up from a driven gear to what drives it.
/// A second value given for the same motion must agree with what the first gives it.
pub fn pose(model: &crate::Model, given: &[(String, f64)]) -> Result<HashMap<String, f64>, String> {
    let tree = &model.joints;
    let mut out: HashMap<String, f64> = given.iter().cloned().collect();
    let agrees = |d: &str, v: f64, k: &str, s: f64, x: f64, how: &str| -> Result<(), String> {
        let Some(j) = tree.iter().find(|j| j.part == k) else { return Ok(()) };
        let tol = if j.turns() { 0.5 } else { 0.05 };
        if (s - x).abs() > tol {
            return Err(format!("`{k}` and `{d}` {how}: with `{d}={}` {} puts `{k}` at {}, not {}. Give one of them; it sets the rest", trim(r2(v)), if how.contains("loop") { "the loop" } else { "that" }, val(j, s), val(j, x)));
        }
        Ok(())
    };
    let loops = group(tree, model.loop_joints.clone());
    let mut solved = vec![false; loops.len()];
    loop {
        let mut more = false;
        // Followers, from what they follow.
        for j in tree {
            if let Some((leader, _)) = &j.follows
                && let Some(&v) = out.get(leader)
            {
                let x = j.follower_value(v);
                match out.get(&j.part) {
                    Some(&g) => agrees(leader, v, &j.part, x, g, "move together")?,
                    None => {
                        out.insert(j.part.clone(), x);
                        more = true;
                    }
                }
            }
        }
        if more {
            continue;
        }
        // One loop, from what moves it if that is known, else from the first of its joints that is.
        for (i, l) in loops.iter().enumerate() {
            if solved[i] {
                continue;
            }
            let known: Vec<(String, f64)> = given.iter().filter(|(k, _)| on_cycle(tree, l, k)).cloned().chain(tree.iter().filter(|j| j.kind != JointKind::Ball && (l.driver == j.part || on_cycle(tree, l, &j.part))).filter_map(|j| Some((j.part.clone(), *out.get(&j.part)?)))).collect();
            let Some((d, v)) = known.iter().find(|k| k.0 == l.driver).or(known.first()) else { continue };
            solved[i] = true;
            more = true;
            let at = solve_at(model, d, *v)?;
            for (k, x) in known.iter().filter(|k| k.0 != *d) {
                if let Some(s) = at.get(k) {
                    agrees(d, *v, k, *s, *x, "are on the same closed loop")?;
                }
            }
            for (k, x) in at {
                out.entry(k).or_insert(x);
            }
            break;
        }
        if more {
            continue;
        }
        // Back up a gear train: a gear that is turned turns the one that drives it.
        for j in tree {
            if let Some((leader, ratio)) = &j.follows
                && j.cam.is_none()
                && ratio.abs() > 1e-9
                && !out.contains_key(leader)
                && let Some(&v) = out.get(&j.part)
            {
                out.insert(leader.clone(), v / ratio);
                more = true;
                break;
            }
        }
        if !more {
            return Ok(out);
        }
    }
}

/// A pose as written (`"lid=60, crank=max"`: degrees for a hinge, mm for a slide, `min` / `max`
/// for an end of the range), checked against each joint's range, with the joints it moves
/// besides those named ([`pose`]): the values named first, then the rest in joint order.
pub fn read_pose(model: &crate::Model, s: &str) -> Result<Vec<(String, f64)>, String> {
    let mut out = Vec::new();
    for item in s.split(',').map(str::trim).filter(|x| !x.is_empty()) {
        let (k, v) = item.split_once('=').ok_or_else(|| format!("`{item}`: write a joint value as `part=value` (degrees for a hinge, mm for a slide)"))?;
        let (k, v) = (k.trim(), v.trim().trim_end_matches("deg").trim_end_matches("mm").trim());
        // (`flap[1]` is `flap1`, as everywhere else.)
        let plain = k.replace(['[', ']'], "");
        let k = if k.ends_with(']') { plain.as_str() } else { k };
        let j = model.joints.iter().find(|j| j.part == k).ok_or_else(|| {
            let names: Vec<String> = model.joints.iter().map(|j| format!("`{}`", j.part)).collect();
            if model.params.iter().any(|p| p.name == k) {
                return format!("`{k}` is a param, not a joint: `--set {k}={v}` draws the design with it at that value");
            }
            format!("`{k}` has no joint in an `assembly` block{}", if names.is_empty() { String::new() } else { format!(" (the jointed parts are {})", names.join(", ")) })
        })?;
        // `min` and `max`: the ends of its range (where a mechanism has to reach).
        let x: f64 = match v {
            "min" => j.range.0,
            "max" => j.range.1,
            _ => v.parse().map_err(|_| format!("`{item}`: the value is a number, or `min` / `max` for an end of its range"))?,
        };
        // (What another part turns goes as far as that does: its own stops, if it has any.)
        let full_turn = j.endless || j.turns() && j.range.1 - j.range.0 >= 360.0 - 1e-9 || j.follows.is_some() && j.stops.is_none();
        // (An end of the range as it was printed, to three places, is that end.)
        let x = if full_turn { x } else { let end = x.clamp(j.range.0, j.range.1); if (x - end).abs() < 1e-3 { end } else { x } };
        if !full_turn && (x < j.range.0 - 1e-9 || x > j.range.1 + 1e-9) {
            return Err(format!("`{k}={x}` is outside its range {}..{}{}", trim(j.range.0), trim(j.range.1), j.unit()));
        }
        out.push((k.to_string(), x));
    }
    // A closed loop moves as one: the joints of the loop the pose names, solved; then followers.
    let all = pose(model, &out)?;
    for j in &model.joints {
        if let Some(&v) = all.get(&j.part)
            && !out.iter().any(|(k, _)| *k == j.part)
        {
            out.push((j.part.clone(), v));
        }
    }
    // How a ball on a loop is turned, for the parts to be put there: not to be told.
    let mut turns: Vec<(String, f64)> = all.into_iter().filter(|(k, _)| crate::motion::is_turn(k)).collect();
    turns.sort_by(|a, b| a.0.cmp(&b.0));
    out.extend(turns);
    Ok(out)
}

/// A read pose in words: `lid=60, crank=30`.
pub fn told_pose(values: &[(String, f64)]) -> String {
    values.iter().filter(|(k, _)| !crate::motion::is_turn(k)).map(|(k, v)| format!("{k}={}", trim(r2(*v)))).collect::<Vec<_>>().join(", ")
}
