//! Joints between parts, written in an `assembly` block, and the check that each moving part
//! clears the rest of the design over its whole range of motion.
//!
//! ```text
//! assembly {
//!   lid hinge +x at {y: 32, z: 40} range [0, 110]   "the lid opens"
//!   lid hinge box.pin range [0, 110]                  // axis of a feature (a pin, a hole)
//!   drawer slide +y range [0, 120]
//!   knob hinge +z                                     // turns round and round
//!   axle hinge +y at {z: 20} continuous               // the same, said
//! }
//! ```
//! Parts are built where they are assembled (the joint's 0); the range is in degrees for a
//! hinge and millimetres for a slide, measured from there.

use ploceus_geom::math::Math;
use crate::reads::{Fp, Key, body_key};
use crate::value::{PartRef, Value};
use crate::{Ev, Fail, Model};
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::{BoolOp, Body, boolean, mass_props};
use ploceus_lang::ast::{ExprKind, File, Item, Statement};
use ploceus_lang::units::trim;
use ploceus_lang::{Diag, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum JointKind {
    Hinge,
    Slide,
    /// Turns about its axis and advances `lead` mm per turn (`nut screw +z at {…} lead 1.5`).
    Screw,
    /// Turns any way about a point (`head ball at {…} range [0, 30]`): the range is how far it
    /// tilts from its rest axis, every way round.
    Ball,
}

/// A part's motion: about (hinge) or along (slide) `axis`, through `point`, over `range`
/// (degrees or millimetres from where the part is built).
#[derive(Clone, Debug)]
pub struct Joint {
    pub part: String,
    pub kind: JointKind,
    pub axis: Vec3,
    pub point: Vec3,
    pub range: (f64, f64),
    pub label: Option<String>,
    /// Parts carried along (`fan with lid`): fixed to this one, they move as it moves.
    pub carries: Vec<String>,
    /// Coupled joint (`wheel ... follows pinion ratio -0.5` or `follows pinion * -0.5`):
    /// moves at `leader_value * ratio` whenever `leader` moves.
    pub follows: Option<(String, f64)>,
    /// Parent joint (`cradle hinge +x at {…} range [-45, 45] on yoke`): moves in `yoke`'s frame.
    pub parent: Option<String>,
    /// A screw's advance per turn, mm (right-handed for > 0).
    pub lead: f64,
    /// A cam follower (`follower cam camshaft`): its travel, mm, at each angle of the cam
    /// (degrees, over one turn, from the cam's outline), relative to where it is built.
    pub cam: Option<Vec<(f64, f64)>>,
    /// As written, before the geometry works it out: `gear pinion`, `belt drive`, `cam shaft`;
    /// with the leader's gear when it is named (`gear layshaft.small`).
    pub coupling: Option<(String, String, Option<String>)>,
    /// Turns round and round: a hinge written `continuous`, with no `range`, or over one full turn.
    pub endless: bool,
    /// The range as written: where its stops are. None when the line gives none.
    pub stops: Option<(f64, f64)>,
    /// A cam follower's roller radius (`roller: 4`); none for a flat follower.
    pub roller: Option<f64>,
    /// For a ball, checked as tilts about axes across its rest axis: the axis of this tilt.
    pub tilt: Option<Vec3>,
    /// For a ball, also checked circling its rest axis while tilted this far (degrees, about
    /// `tilt`): what lies between the directions the tilts are checked in.
    pub cone: Option<f64>,
    /// The assembly line it was read from.
    pub span: Span,
}

/// A run of a joint's range where its part runs into another (reported as W0570): the joint
/// (named by its part), what it hits, and from..to in the joint's units.
#[derive(Clone, Debug)]
pub struct Collision {
    pub joint: String,
    pub other: String,
    pub from: f64,
    pub to: f64,
}

/// World transform of `part`'s joint chain at the given joint values (defaulting unset joints to 0).
pub fn world_pose(joints: &[Joint], part: &str, values: &std::collections::HashMap<&str, f64>) -> Frame {
    let mut chain: Vec<&Joint> = Vec::new();
    let mut cur = Some(part);
    for _ in 0..joints.len() {
        let Some(name) = cur else { break };
        // (A part something else carries moves as what carries it does.)
        let Some(j) = joints.iter().find(|x| x.part == name).or_else(|| joints.iter().find(|x| x.carries.iter().any(|c| c == name))) else { break };
        chain.push(j);
        cur = j.parent.as_deref();
    }
    let mut acc = Frame::WORLD;
    for j in chain.into_iter().rev() {
        let v = values.get(j.part.as_str()).copied().unwrap_or(0.0);
        acc = acc.compose(&j.pose(v));
    }
    acc
}

/// The joints `f` follows, nearest first, up to and including `root`'s part (a gear train:
/// `c gear b`, `b gear a` gives `[b, a]` for root `a`); none if it does not lead to `root`.
pub fn follow_chain<'a>(joints: &'a [Joint], f: &Joint, root: &str) -> Option<Vec<&'a Joint>> {
    let mut out: Vec<&Joint> = Vec::new();
    let mut at = f;
    for _ in 0..32 {
        let (leader, _) = at.follows.as_ref()?;
        let l = joints.iter().find(|x| x.part == *leader)?;
        out.push(l);
        if l.part == root {
            return Some(out);
        }
        at = l;
    }
    None
}

/// The value of follower `f` when `root` (at the end of its chain) is at `v`.
pub fn chained_value(joints: &[Joint], f: &Joint, root: &str, v: f64) -> f64 {
    let Some(chain) = follow_chain(joints, f, root) else { return f.follower_value(v) };
    // From the root down: each joint's value from its leader's.
    let mut x = v;
    for l in chain.iter().rev().skip(1) {
        x = l.follower_value(x);
    }
    f.follower_value(x)
}

/// Descendant joints (and their carried parts) mounted `on` `part`, recursively, but for
/// those `skip` picks out and what rides on them.
fn descendants(joints: &[Joint], part: &str, skip: &dyn Fn(&Joint) -> bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut stack = vec![part.to_string()];
    let mut seen = std::collections::HashSet::new();
    seen.insert(part.to_string());
    while let Some(cur) = stack.pop() {
        for j in joints.iter().filter(|x| x.parent.as_deref() == Some(cur.as_str()) && !skip(x)) {
            if seen.insert(j.part.clone()) {
                out.push(j.part.clone());
                stack.push(j.part.clone());
                for c in &j.carries {
                    if seen.insert(c.clone()) {
                        out.push(c.clone());
                    }
                }
            }
        }
    }
    out
}

impl Joint {
    /// Where the part is at joint value `v`: the frame taking its built coordinates to world.
    pub fn pose(&self, v: f64) -> Frame {
        let turn = |k: Vec3, v: f64| {
            let (s, c) = v.to_radians().dsin_cos();
            let rot = |e: Vec3| e * c + k.cross(e) * s + k * (k.dot(e) * (1.0 - c));
            let p = self.point;
            Frame { origin: p - rot(p), x: rot(Vec3::X), y: rot(Vec3::Y), z: rot(Vec3::Z) }
        };
        match self.kind {
            JointKind::Slide => Frame { origin: self.axis * v, ..Frame::WORLD },
            JointKind::Hinge => turn(self.axis, v),
            JointKind::Screw => {
                let f = turn(self.axis, v);
                Frame { origin: f.origin + self.axis * (self.lead * v / 360.0), ..f }
            }
            JointKind::Ball => {
                let k = self.tilt.unwrap_or_else(|| self.axis.any_perpendicular().normalized());
                match self.cone {
                    // Tilted that far, then turned `v` round its rest axis.
                    Some(c) => turn(self.axis, v).compose(&turn(k, c)),
                    None => turn(k, v),
                }
            }
        }
    }
    /// Whether the joint turns (its values are degrees).
    pub fn turns(&self) -> bool {
        self.kind != JointKind::Slide
    }
    /// This joint's value when the joint it follows is at `v` (a coupling's ratio, or a cam's
    /// lift); `v` itself for a joint that follows nothing.
    pub fn follower_value(&self, v: f64) -> f64 {
        match (&self.cam, &self.follows) {
            (Some(t), _) => crate::kin::cam_at(t, v),
            (None, Some((_, r))) => v * r,
            (None, None) => v,
        }
    }
    pub fn unit(&self) -> &'static str {
        if self.turns() { "°" } else { " mm" }
    }
    pub fn describe(&self) -> String {
        let ax = dir_name(self.axis);
        let on = self.parent.as_deref().map(|p| format!(" on `{p}`")).unwrap_or_default();
        match self.kind {
            JointKind::Hinge => format!(
                "`{}` hinge about {ax} through ({}, {}, {}), {}..{}°{on}",
                self.part,
                trim(r2(self.point.x)),
                trim(r2(self.point.y)),
                trim(r2(self.point.z)),
                trim(self.range.0),
                trim(self.range.1)
            ),
            JointKind::Slide => format!("`{}` slide along {ax}, {}..{} mm{on}", self.part, trim(self.range.0), trim(self.range.1)),
            JointKind::Screw => format!(
                "`{}` screw about {ax} through ({}, {}, {}), {}..{}° at {} mm a turn ({} mm along){on}",
                self.part,
                trim(r2(self.point.x)),
                trim(r2(self.point.y)),
                trim(r2(self.point.z)),
                trim(self.range.0),
                trim(self.range.1),
                trim(r2(self.lead)),
                trim(r2(self.lead * (self.range.1 - self.range.0) / 360.0))
            ),
            JointKind::Ball => {
                let at = |p: Vec3| format!("({}, {}, {})", trim(r2(p.x)), trim(r2(p.y)), trim(r2(p.z)));
                if let (Some(c), Some(t)) = (self.cone, self.tilt) {
                    // Angles are counted round the rest axis from where it leans at the start.
                    let lean = t.cross(self.axis);
                    return format!(
                        "`{}` ball at {}, tilted {}° from {ax} and swung all the way round it (its angle counted from leaning toward {}){on}",
                        self.part,
                        at(self.point),
                        trim(r2(c)),
                        dir_name(lean)
                    );
                }
                let tilt = match self.tilt {
                    Some(t) => format!(" (tilting about {})", dir_name(t)),
                    None => String::new(),
                };
                format!(
                    "`{}` ball at ({}, {}, {}), tilting up to {}° from {ax} every way{tilt}{on}",
                    self.part,
                    trim(r2(self.point.x)),
                    trim(r2(self.point.y)),
                    trim(r2(self.point.z)),
                    trim(self.range.1.abs().max(self.range.0.abs()))
                )
            }
        }
    }
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// A ratio to show: two decimals, or three figures of a small one (0.00486).
fn ratio(x: f64) -> f64 {
    if x == 0.0 || x.abs() >= 0.1 {
        return r2(x);
    }
    let k = 10f64.powi(2 - x.abs().dlog10().floor() as i32);
    (x * k).round() / k
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn dir_name(d: Vec3) -> String {
    for (n, a) in [("x", Vec3::X), ("y", Vec3::Y), ("z", Vec3::Z)] {
        if d.dot(a) > 1.0 - 1e-9 {
            return format!("+{n}");
        }
        if d.dot(a) < -1.0 + 1e-9 {
            return format!("-{n}");
        }
    }
    format!("({}, {}, {})", trim(r2(d.x)), trim(r2(d.y)), trim(r2(d.z)))
}

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Diag {
    Diag::error(code, msg, span)
}

/// Read the assembly blocks into joints.
pub(crate) fn joints(ev: &mut Ev, file: &ploceus_lang::ast::File) -> Vec<Joint> {
    let mut out: Vec<Joint> = Vec::new();
    let mut carried: Vec<(String, String, Span)> = Vec::new();
    for item in &file.items {
        let Item::Assembly { lines, .. } = item else { continue };
        for st in lines {
            // `mate`, `align` and `pcb on box.posts.top` place parts (see `mate`).
            if crate::mate::is_mate(st) {
                continue;
            }
            // `fan with lid`: the fan is fixed to the lid and moves with it.
            if let Some(c) = st.clauses.iter().find(|c| c.kw.name == "with") {
                let carrier = match c.value.as_ref().map(|e| &e.kind) {
                    Some(ExprKind::Name(n)) => n.clone(),
                    _ => {
                        ev.diags.push(err("E0575", "`with` names the part it is fixed to and moves with: `fan with lid`", c.kw.span).fix("write one part's name after `with`; a part fixed to several that move together goes `with` any one of them"));
                        continue;
                    }
                };
                if st.clauses.len() > 1 {
                    ev.diags.push(err("E0575", format!("`{} with {carrier}` moves only as `{carrier}` does: give `{carrier}` the joint", st.subject.name), st.span));
                    continue;
                }
                for n in [&st.subject.name, &carrier] {
                    if !ev.part_index.contains_key(n) && !file_missing(ev) {
                        ev.diags.push(err("E0570", format!("no part `{n}` to move"), st.span).fix("name a part written in this design, or one it includes"));
                    }
                }
                carried.push((st.subject.name.clone(), carrier, st.span));
                continue;
            }
            match joint(ev, st) {
                Ok(j) => out.push(j),
                Err(d) => ev.diags.push(d),
            }
        }
    }
    // What a carried part is carried by may itself be carried (`knob with crank`, `crank with
    // shaft`): both go with the one that has the joint, and so does a joint mounted on either.
    let root = |name: &str, out: &[Joint]| -> Option<String> {
        let mut at = name;
        for _ in 0..=carried.len() {
            if out.iter().any(|j| j.part == at) {
                return Some(at.to_string());
            }
            at = &carried.iter().find(|c| c.0 == at)?.1;
        }
        None
    };
    for i in 0..out.len() {
        if let Some(r) = out[i].parent.as_deref().and_then(|p| root(p, &out)) {
            out[i].parent = Some(r);
        }
        if let Some(r) = out[i].follows.as_ref().and_then(|f| root(&f.0, &out))
            && let Some(f) = &mut out[i].follows
        {
            f.0 = r;
        }
    }
    let carried: Vec<_> = carried.iter().map(|(part, carrier, span)| (part.clone(), root(carrier, &out).unwrap_or_else(|| carrier.clone()), *span)).collect();
    for (part, carrier, span) in carried {
        if !ev.part_index.contains_key(&part) || !ev.part_index.contains_key(&carrier) {
            continue;
        }
        let mut found = false;
        for j in out.iter_mut().filter(|j| j.part == carrier) {
            j.carries.push(part.clone());
            found = true;
        }
        if !found {
            // A part without a joint already stands still with the frame: the line is not needed.
            let line = format!("{part} with {carrier}");
            ev.diags.push(err("E0576", format!("`{carrier}` does not move, so `{part}` has nothing to move with"), span).fix(format!(
                "delete this line: `{line}` (a part without a joint stands still with the frame, so `{part}` stays where it is); only if `{carrier}` is meant to move, give it a joint line: `{carrier} slide +z range [0, 40]`"
            )));
        }
    }
    // Validate nested joint parents (`on <parent>`) and reject cycles. Only each part's first
    // line is its place in the tree: a second line closes a loop (`loops`), and `on` a part
    // that does not move pins it to the frame there.
    let mut first: std::collections::HashSet<String> = std::collections::HashSet::new();
    let tree: Vec<bool> = out.iter().map(|j| first.insert(j.part.clone())).collect();
    let joint_names: std::collections::HashSet<String> = out.iter().map(|j| j.part.clone()).collect();
    let tree_parent = |out: &[Joint], n: &str| out.iter().zip(&tree).find(|(x, t)| **t && x.part == n).and_then(|(x, _)| x.parent.clone());
    let mut bad: Vec<(usize, Diag)> = Vec::new();
    let mut cycles: Vec<Vec<String>> = Vec::new();
    for (i, j) in out.iter().enumerate() {
        let Some(p) = &j.parent else { continue };
        if !tree[i] {
            continue;
        }
        if !joint_names.contains(p) {
            let d = err("E0576", format!("`{p}` does not move, so `{}` cannot be mounted `on {p}`", j.part), j.span)
                .path(j.part.clone())
                .fix(format!("drop `on {p}` from this line: a part that does not move is the frame, so `{}` turns on the frame there", j.part));
            bad.push((i, d));
            continue;
        }
        // Follow the tree lines up from `j`: back to `j` is a cycle.
        let mut path = vec![j.part.clone()];
        let mut cur = Some(p.clone());
        for _ in 0..=out.len() {
            match cur {
                Some(n) if n == j.part => {
                    path.push(n);
                    let mut set: Vec<String> = path[..path.len() - 1].to_vec();
                    set.sort();
                    if !cycles.contains(&set) {
                        cycles.push(set);
                        bad.push(cycle_diag(&out, &tree, &path));
                    }
                    break;
                }
                Some(n) => {
                    if path.contains(&n) {
                        break;
                    }
                    cur = tree_parent(&out, &n);
                    path.push(n);
                }
                None => break,
            }
        }
    }
    for (i, d) in bad {
        ev.diags.push(d);
        out[i].parent = None;
    }
    crate::kin::resolve(ev, file, &mut out);
    out
}

/// A cycle of tree lines (`a` on `b`, `b` on `c`, `c` on `a`): reported at the last of its lines
/// in the file, with the chain and the line that breaks it.
fn cycle_diag(out: &[Joint], tree: &[bool], path: &[String]) -> (usize, Diag) {
    let members = &path[..path.len() - 1];
    let line_of = |n: &str| out.iter().enumerate().zip(tree).find(|((_, x), t)| **t && x.part == n).map(|(x, _)| x);
    let (at, last) = members.iter().filter_map(|n| line_of(n)).max_by_key(|(_, j)| j.span.start).unwrap_or_else(|| line_of(&members[0]).unwrap());
    // The chain from the reported part, each `on` the next.
    let k = members.iter().position(|n| *n == last.part).unwrap_or(0);
    let mut chain: Vec<String> = members[k..].iter().chain(&members[..k]).map(|n| format!("`{n}`")).collect();
    chain.push(format!("`{}`", last.part));
    let parent = last.parent.clone().unwrap_or_default();
    let part = &last.part;
    if members.len() == 1 {
        let d = err("E0575", format!("`{part}` is mounted `on` itself, so it has no place to start from"), last.span)
            .path(part.clone())
            .fix(format!("drop `on {part}` from this line (`{part}` then turns on the frame), or mount it `on` the part it rides on"));
        return (at, d);
    }
    let d = err(
        "E0575",
        format!("nested joints form a cycle: {} (each mounted `on` the next), so none of them has a place to start from", chain.join(" -> ")),
        last.span,
    )
    .path(part.clone());
    // The loop pattern without repeating this line: the frame line first, this one after it.
    let d = d.fix(format!(
        "drop `on {parent}` from this line (`{part}` then turns on the frame); if `{part}` is joined both to the frame and to `{parent}` (a closed loop), write its frame line (no `on`) first and keep this line after it: a part's second line closes the loop"
    ));
    (at, d)
}

/// A file this design includes could not be read: a part it names may be in there, and the
/// missing file is the one thing to fix.
fn file_missing(ev: &Ev) -> bool {
    ev.diags.iter().any(|d| d.code == "E0563")
}

fn joint(ev: &mut Ev, st: &Statement) -> Result<Joint, Diag> {
    let part = st.subject.name.clone();
    let Some(&pi) = ev.part_index.get(&part) else {
        let names: Vec<&str> = ev.part_index.keys().map(|s| s.as_str()).collect();
        let mut d = err("E0570", format!("no part `{part}` to move"), st.subject.span);
        if let Some(s) = ploceus_lang::diag::suggest(&part, names.iter().copied()) {
            d = d.fix(format!("did you mean `{s}`?"));
        } else if file_missing(ev) {
            d = d.fix("this part may be in the file that could not be read: fix that first");
        } else {
            d = d.fix("name a part written in this design, or one it includes");
        }
        return Err(d);
    };
    let _ = pi;
    let mut kind = None;
    let mut axis: Option<Vec3> = None;
    let mut point: Option<Vec3> = None;
    let mut range: Option<(f64, f64)> = None;
    let mut follows: Option<(String, f64)> = None;
    let mut explicit_ratio: Option<(f64, Span)> = None;
    let mut parent: Option<String> = None;
    let mut lead: Option<f64> = None;
    let mut thread_pitch: Option<f64> = None;
    let mut roller: Option<f64> = None;
    let mut coupling: Option<(String, String, Option<String>)> = None;
    let mut continuous: Option<Span> = None;
    let val = |ev: &Ev, c: &ploceus_lang::ast::Clause| -> Result<(Value, Span), Diag> {
        let e = c.value.as_ref().ok_or_else(|| err("E0571", format!("`{}` needs a value", c.kw.name), c.kw.span))?;
        ev.eval(e, None, false).map(|v| (v, e.span)).map_err(|f| match f {
            Fail::D(d) => d,
            _ => err("E0571", "this value depends on a feature that failed", e.span),
        })
    };
    for c in &st.clauses {
        match c.kw.name.as_str() {
            "ball" => {
                kind = Some(JointKind::Ball);
                if c.value.is_some() {
                    let (v, s) = val(ev, c)?;
                    match v {
                        Value::Dir(d) => axis = Some(dir_vec(&d)),
                        other => return Err(err("E0572", format!("`ball` takes the way it rests (+z), got {}", other.describe()), s).fix(format!("`{part} ball +z at {{x: 0, y: 0, z: 20}} range [0, 30]`"))),
                    }
                }
            }
            "continuous" => continuous = Some(c.kw.span),
            "lead" => {
                let (v, s) = val(ev, c)?;
                let Value::Num(l, _) = v else {
                    return Err(err("E0713", format!("`lead` is how far it advances per turn, in mm, got {}", v.describe()), s));
                };
                lead = Some(l);
            }
            "roller" => {
                let (v, s) = val(ev, c)?;
                let Value::Num(r, _) = v else {
                    return Err(err("E0713", format!("`roller` is the follower's roller radius, in mm, got {}", v.describe()), s));
                };
                roller = Some(r);
            }
            k @ ("gear" | "belt" | "cam") => {
                let e = c.value.as_ref().ok_or_else(|| err("E0713", format!("`{k}` names the part it follows: `{part} {k} pinion`"), c.kw.span))?;
                // `gear layshaft.small`: which of the leader's gears.
                let (n, of) = match &e.kind {
                    ExprKind::Name(n) => (n, None),
                    ExprKind::Field { base, field } if k == "gear" && matches!(base.kind, ExprKind::Name(_)) => {
                        let ExprKind::Name(n) = &base.kind else { unreachable!() };
                        (n, Some(field.name.clone()))
                    }
                    _ => return Err(err("E0713", format!("`{k}` names the part it follows: `{part} {k} pinion`"), e.span)),
                };
                coupling = Some((k.to_string(), n.clone(), of));
            }
            k @ ("hinge" | "slide" | "screw") => {
                kind = Some(match k {
                    "hinge" => JointKind::Hinge,
                    "slide" => JointKind::Slide,
                    _ => JointKind::Screw,
                });
                let (v, s) = val(ev, c)?;
                match v {
                    Value::Dir(d) => axis = Some(dir_vec(&d)),
                    Value::List(xs) => {
                        let nums: Vec<f64> = xs.iter().filter_map(|x| if let Value::Num(n, _) = x { Some(*n) } else { None }).collect();
                        if nums.len() != 3 || xs.len() != 3 {
                            return Err(err("E0572", format!("a direction vector needs 3 numbers [x, y, z], got {}", Value::List(xs).describe()), s)
                                .fix(format!("e.g. `{part} {k} [0, -0.2, 1] range [0, 50]`")));
                        }
                        let v = v3(nums[0], nums[1], nums[2]);
                        if v.length() < 1e-9 {
                            return Err(err("E0572", "direction vector cannot be zero", s));
                        }
                        axis = Some(v.normalized());
                    }
                    // The axis of a feature: a pin, a hole, a boss.
                    Value::Feature(pr, f) | Value::Faces(pr, f, _) => {
                        let owner = match pr {
                            PartRef::Other(i) => i,
                            PartRef::Current => return Err(err("E0572", "name the part the feature is on: `box.pin`", s)),
                        };
                        let (base, copy) = crate::value::split_copy(&f);
                        let fi = ev.parts[owner].feats.iter().find(|x| x.name == base).ok_or_else(|| err("E0572", format!("`{f}` did not build"), s))?;
                        let fr = fi.first(copy).frame;
                        axis = Some(fr.z);
                        point = point.or(Some(fr.origin));
                        // A screw along a thread advances by its pitch.
                        if let Some(t) = ev.parts[owner].threads.iter().find(|t| t.feature == base) {
                            thread_pitch = Some(t.pitch);
                        }
                    }
                    other => {
                        return Err(err("E0572", format!("`{k}` takes a direction (+x, -y, z), a vector [x, y, z], or a feature whose axis it turns about, got {}", other.describe()), s)
                            .fix(format!("e.g. `{part} {k} +x at {{y: 30, z: 40}} range [0, 110]` or `{part} {k} [0, -0.2, 1] range [0, 50]`")));
                    }
                }
            }
            "at" => {
                let (v, s) = val(ev, c)?;
                point = Some(match v {
                    Value::Point(p) => p,
                    Value::Record(fields) => {
                        let g = |n: &str| fields.iter().find(|(k, _)| k == n).and_then(|(_, v)| if let Value::Num(x, _) = v { Some(*x) } else { None }).unwrap_or(0.0);
                        v3(g("x"), g("y"), g("z"))
                    }
                    other => return Err(err("E0573", format!("`at` takes the point the axis goes through, like {{y: 30, z: 40}}, got {}", other.describe()), s)),
                });
            }
            "range" => {
                let (v, s) = val(ev, c)?;
                let nums: Vec<f64> = match &v {
                    Value::List(xs) => xs.iter().filter_map(|x| if let Value::Num(n, _) = x { Some(*n) } else { None }).collect(),
                    Value::Size(xs) => xs.clone(),
                    _ => vec![],
                };
                if nums.len() != 2 || nums[0] >= nums[1] {
                    return Err(err("E0574", format!("`range` takes [from, to] with from < to, got {}", v.describe()), s).fix("e.g. `range [0, 110]` (degrees for a hinge, mm for a slide)"));
                }
                range = Some((nums[0], nums[1]));
            }
            "follows" => {
                let e = c.value.as_ref().ok_or_else(|| err("E0575", "`follows` names the driving joint part, e.g. `follows pinion ratio -0.5` or `follows pinion * -0.5`", c.kw.span).fix("write the driving part's name and the ratio after `follows`"))?;
                match &e.kind {
                    ExprKind::Name(n) => {
                        follows = Some((n.clone(), 1.0));
                    }
                    ExprKind::Binary { op: ploceus_lang::ast::BinOp::Mul, lhs, rhs } => {
                        if let ExprKind::Name(n) = &lhs.kind {
                            let rv = ev.eval(rhs, None, false).map_err(|f| match f {
                                Fail::D(d) => d,
                                _ => err("E0575", "ratio must be a number", rhs.span),
                            })?;
                            let Value::Num(k, None) = rv else {
                                return Err(err("E0575", format!("`follows` ratio must be a plain number, got {}", rv.describe()), rhs.span));
                            };
                            follows = Some((n.clone(), k));
                        } else if let ExprKind::Name(n) = &rhs.kind {
                            let lv = ev.eval(lhs, None, false).map_err(|f| match f {
                                Fail::D(d) => d,
                                _ => err("E0575", "ratio must be a number", lhs.span),
                            })?;
                            let Value::Num(k, None) = lv else {
                                return Err(err("E0575", format!("`follows` ratio must be a plain number, got {}", lv.describe()), lhs.span));
                            };
                            follows = Some((n.clone(), k));
                        } else {
                            return Err(err("E0575", "`follows` takes a part name times a ratio: `follows pinion * -0.5`", e.span));
                        }
                    }
                    _ => {
                        return Err(err("E0575", "`follows` takes a part name (and optional `ratio`), e.g. `follows pinion ratio -0.5` or `follows pinion * -0.5`", e.span));
                    }
                }
            }
            "on" => {
                let e = c.value.as_ref().ok_or_else(|| err("E0575", "`on` names the parent joint part, e.g. `cradle hinge +x at {…} range [-45, 45] on yoke`", c.kw.span))?;
                match &e.kind {
                    ExprKind::Name(n) => parent = Some(n.clone()),
                    _ => return Err(err("E0575", "`on` names the parent joint part, like `on yoke`", e.span)),
                }
            }
            "ratio" => {
                let (v, s) = val(ev, c)?;
                let Value::Num(k, None) = v else {
                    return Err(err("E0575", format!("`ratio` takes a plain number like -0.5 or 2, got {}", v.describe()), s));
                };
                explicit_ratio = Some((k, s));
            }
            other => {
                return Err(err("E0575", format!("`{other}` does not belong in an assembly line"), c.kw.span)
                    .fix(format!("an assembly line is `{part} hinge +x at {{…}} range [0, 110]` or `{part} slide +y range [0, 50]` (`continuous` instead of a range for what turns round and round; driven by another part: `gear pinion`, `belt drive`, `cam shaft` or `follows leader ratio -0.5`)")));
            }
        }
    }
    if let Some((k, s)) = explicit_ratio {
        match &mut follows {
            Some((_, r)) => *r = k,
            None if coupling.is_some() => {}
            None => return Err(err("E0575", "`ratio` needs `follows <part>` on the same line", s).fix(format!("e.g. `{part} hinge +z at {{…}} follows pinion ratio {k}`"))),
        }
    }
    // A gear or belt turns on a hinge, a cam's follower slides, unless the line says otherwise.
    let kind = match (kind, &coupling) {
        (Some(k), _) => k,
        (None, Some((c, ..))) if c == "cam" => JointKind::Slide,
        (None, Some(_)) => JointKind::Hinge,
        (None, None) => {
            return Err(err("E0576", format!("how does `{part}` move?"), st.span).fix(format!("`{part} hinge +x at {{y: 30, z: 40}} range [0, 110]` or `{part} slide +y range [0, 50]`")));
        }
    };
    if let Some((c, leader, _)) = &coupling {
        if follows.is_some() {
            return Err(err("E0713", format!("`{part}` follows one joint: `{c} {leader}` or `follows`, not both"), st.span));
        }
        // The ratio is worked out from the geometry once every joint is read (`kin::resolve`).
        follows = Some((leader.clone(), explicit_ratio.map_or(f64::NAN, |r| r.0)));
    }
    let lead = match (kind == JointKind::Screw, lead.or(thread_pitch)) {
        (true, Some(l)) => l,
        (true, None) => {
            return Err(err("E0713", format!("how far does `{part}` advance per turn? A screw needs its lead"), st.span).fix(format!("add `lead 1.5` (mm per turn; the pitch of a single-start thread), or turn it about a thread feature: `{part} screw bolt.thread`")));
        }
        (false, _) => 0.0,
    };
    let axis = axis.unwrap_or(Vec3::Z).normalized();
    if let Some(s) = continuous {
        if range.is_some() {
            return Err(err("E0574", format!("`{part}` is `continuous` and has a `range`: it turns round and round, or it stops at both ends"), s).fix("keep one: `continuous` for a wheel, a shaft or a crank; `range [0, 110]` for what stops"));
        }
        if kind != JointKind::Hinge {
            return Err(err("E0574", format!("only a hinge is `continuous`: `{part}` would run off without end"), s).fix(format!("give `{part}` the range it has: `range [0, 40]` (mm for a slide, degrees for a screw)")));
        }
    }
    let stops = range;
    // (Round and round: said, or a hinge with no stops written, or written as one full turn.)
    let endless = kind == JointKind::Hinge && follows.is_none() && range.is_none_or(|r| (r.1 - r.0 - 360.0).abs() < 1e-9);
    let stops = if endless { None } else { stops };
    let range = match (range, &kind, &follows) {
        (Some(r), _, _) => r,
        (None, _, Some(_)) => (0.0, 0.0), // derived from leader in motion::check
        (None, JointKind::Hinge | JointKind::Screw, None) => (0.0, 360.0),
        (None, JointKind::Ball, None) => (0.0, 30.0),
        // Moved by a linkage it goes as far as that takes it; else `unranged` asks.
        (None, JointKind::Slide, None) => (0.0, 0.0),
    };
    // Statement spans of subject lines; keep the point on the axis nearest the origin
    // tidy for a slide (it has none).
    let point = if kind == JointKind::Slide { Vec3::ZERO } else { point.unwrap_or(Vec3::ZERO) };
    let _ = ExprKind::Name(String::new());
    Ok(Joint { part, kind, axis, point, range, label: st.label.clone(), carries: Vec::new(), follows, parent, lead, cam: None, coupling, endless, stops, roller, tilt: None, cone: None, span: st.span })
}

fn dir_vec(d: &str) -> Vec3 {
    let s = if d.starts_with('-') { -1.0 } else { 1.0 };
    match d.trim_start_matches(['+', '-']) {
        "x" => Vec3::X * s,
        "y" => Vec3::Y * s,
        _ => Vec3::Z * s,
    }
}

/// The solid two bodies share: its volume, centroid and the solid itself.
fn overlap(a: &Body, b: &Body) -> Option<(f64, Vec3, Body)> {
    let (alo, ahi) = a.bounds()?;
    let (blo, bhi) = b.bounds()?;
    let gap = 1e-6;
    if alo.x >= bhi.x - gap || blo.x >= ahi.x - gap || alo.y >= bhi.y - gap || blo.y >= ahi.y - gap || alo.z >= bhi.z - gap || blo.z >= ahi.z - gap {
        return None;
    }
    let common = boolean(a, b, BoolOp::Intersect).ok()?;
    let mp = mass_props(&common);
    (mp.volume > 1e-2).then_some((mp.volume, mp.centroid, common))
}

/// As `overlap`, when the caller has already confirmed AABB/mesh overlap (`meet`).
fn overlap_checked(a: &Body, b: &Body) -> Option<(f64, Vec3, Body)> {
    let common = boolean(a, b, BoolOp::Intersect).ok()?;
    let mp = mass_props(&common);
    (mp.volume > 1e-2).then_some((mp.volume, mp.centroid, common))
}

/// The same, with how deep the catch is across the motion there (`catch_depth`).
fn overlap_moving(a: &Body, b: &Body, j: &Joint) -> Option<(f64, Vec3, f64, Body)> {
    let (vol, c, common) = overlap_checked(a, b)?;
    let d = match j.kind {
        JointKind::Slide => j.axis,
        JointKind::Hinge => j.axis.cross(c - j.point),
        JointKind::Screw => j.axis.cross(c - j.point) + j.axis * (j.lead / std::f64::consts::TAU),
        JointKind::Ball if j.cone.is_some() => j.axis.cross(c - j.point),
        JointKind::Ball => j.tilt.unwrap_or(j.axis).cross(c - j.point),
    };
    let depth = if d.length() < 1e-9 { f64::INFINITY } else { catch_depth(&common, d.normalized(), SNAP_DEPTH) };
    Some((vol, c, depth, common))
}

/// A run of steps of a sweep where two parts overlap: first and last step, the worst shared
/// volume, its centre, the deepest catch along the run, and where they meet at the worst.
type Run = (usize, usize, f64, Vec3, f64, String);

/// A body with its key and its mesh, each made when first asked for: a sweep whose answer is
/// known from an earlier build needs no mesh.
struct Solid<'a> {
    body: std::borrow::Cow<'a, Body>,
    key: std::sync::OnceLock<Key>,
    bvh: std::sync::OnceLock<std::sync::Arc<crate::checks::Bvh>>,
}

impl<'a> Solid<'a> {
    fn new(body: std::borrow::Cow<'a, Body>) -> Solid<'a> {
        Solid { body, key: Default::default(), bvh: Default::default() }
    }
    fn key(&self) -> Key {
        *self.key.get_or_init(|| body_key(&self.body))
    }
    fn bvh(&self) -> &crate::checks::Bvh {
        self.bvh.get_or_init(|| {
            crate::checks::cached_bvh(
                &self.body,
                self.key(),
                &ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.2 },
            )
        })
    }
}

/// A part joined with what it carries into one solid (those that do not join are left out);
/// `None` when nothing joined. Kept by the parts' keys: most edits leave these parts as they were.
fn with_carried<'a>(own: &Solid, on_it: &[&Solid]) -> Option<Solid<'a>> {
    static JOINED: crate::kept::Kept<Option<(Body, Key)>> = crate::kept::Kept::new(64);
    if on_it.is_empty() {
        return None;
    }
    let mut k = crate::kept::Key::new(5);
    for s in std::iter::once(&own).chain(on_it) {
        let (a, b) = s.key();
        k.word(a);
        k.word(b);
    }
    let joined = JOINED.get(
        k,
        || {
            let mut body: Option<Body> = None;
            for c in on_it {
                if let Ok(u) = boolean(body.as_ref().unwrap_or(&own.body), &c.body, BoolOp::Union) {
                    body = Some(u);
                }
            }
            body.map(|b| {
                let key = body_key(&b);
                (b, key)
            })
        },
        |_| true,
    );
    let (body, key) = joined.as_ref().as_ref()?;
    let s = Solid::new(std::borrow::Cow::Owned(body.clone()));
    let _ = s.key.set(*key);
    Some(s)
}

/// One of the two parts of a sweep, and its name.
#[derive(Clone, Copy)]
struct Swept<'a> {
    solid: &'a Solid<'a>,
    name: &'a str,
}

/// A body where `pose` puts it (itself when that is where it was built).
fn posed<'a>(b: &'a Body, pose: &Frame) -> std::borrow::Cow<'a, Body> {
    if *pose == Frame::WORLD { std::borrow::Cow::Borrowed(b) } else { std::borrow::Cow::Owned(b.placed(pose)) }
}

/// Whether two placed parts overlap at all: their meshes first, then exactly.
fn meet(a: Swept, pose_a: &Frame, b: Swept, pose_b: &Frame) -> bool {
    crate::checks::meshes_may_overlap_posed(a.solid.bvh(), pose_a, b.solid.bvh(), pose_b)
}

/// How much two parts with modelled threads share, by their meshes; `None` when that is little
/// (or either has no such thread) and only the exact solids can say. Jammed threads cross all
/// along their helixes: the exact solid they share takes seconds, at every step of a sweep.
fn threads_share(a: Swept, pose_a: &Frame, b: Swept, pose_b: &Frame) -> Option<f64> {
    let threaded = |s: Swept| s.solid.body.faces.iter().any(|f| f.tag.role.starts_with("flank("));
    if !threaded(a) || !threaded(b) {
        return None;
    }
    let ((alo, ahi), (blo, bhi)) = (posed(&a.solid.body, pose_a).bounds()?, posed(&b.solid.body, pose_b).bounds()?);
    let (lo, hi) = (alo.max(blo), ahi.min(bhi));
    if hi.x <= lo.x || hi.y <= lo.y || hi.z <= lo.z {
        return None;
    }
    crate::mech::sampled_overlap_where(a.solid.bvh(), b.solid.bvh(), lo, hi, 40, |p| pose_a.to_local(p), |p| pose_b.to_local(p)).map(|s| s.0).filter(|v| *v >= 1.0)
}

/// Every run of `vals` where the two parts overlap, each placed by its own pose at a value.
fn sweep(vals: &[f64], j: &Joint, a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync)) -> Vec<Run> {
    // Everything `runs` reads: the two solids and their names, where each step puts them, and
    // of the joint what `overlap_moving` measures a catch by.
    let key = || {
        let Joint { part: _, kind, axis, point, range: _, label: _, carries: _, follows: _, parent: _, lead, cam: _, coupling: _, endless: _, stops: _, roller: _, tilt, cone, span: _ } = j;
        let mut h = Fp::new("sweep");
        h.key(a.solid.key()).key(b.solid.key()).str(a.name).str(b.name);
        h.debug(kind).of(axis).of(point).num(*lead).of(tilt).int(cone.is_some() as usize);
        for &v in vals {
            h.num(v).of(&pose_a(v)).of(&pose_b(v));
        }
        h.end()
    };
    crate::cache::memo(key, || runs(vals, j, a, pose_a, b, pose_b, true))
}

/// What two parts share at one step of a sweep.
enum Step {
    /// As `overlap_moving`.
    Exact((f64, Vec3, f64, Body)),
    /// The volume by `threads_share`.
    Sampled(f64),
}

/// The steps of a [`sweep`] do not depend on each other, so they are worked out on all cores.
fn runs(vals: &[f64], j: &Joint, a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync), sample: bool) -> Vec<Run> {
    let exact = |v: f64| overlap_moving(&posed(&a.solid.body, &pose_a(v)), &posed(&b.solid.body, &pose_b(v)), j);
    if sample && meet(a, &pose_a(vals[0]), b, &pose_b(vals[0])) && same_all_round(vals, j, a, pose_a, b, pose_b) {
        let one = runs(&vals[..1], j, a, pose_a, b, pose_b, true);
        return one.into_iter().map(|(_, _, w, c, thin, at)| (0, vals.len() - 1, w, c, thin, at)).collect();
    }
    // Two parts with many faces that meet all the way, or time and again (teeth turned through
    // teeth that stand still), and share something at each of a few steps spread over that:
    // measuring every step takes minutes and tells no more.
    let many = |x: Swept| x.solid.body.faces.len() > 100;
    if sample && vals.len() > 30 && many(a) && many(b) {
        let met = ploceus_kernel::par::map(vals, |&v| meet(a, &pose_a(v), b, &pose_b(v)));
        let mut times: Vec<(usize, usize)> = Vec::new();
        for k in (0..vals.len()).filter(|&k| met[k]) {
            match times.last_mut() {
                Some(t) if t.1 + 1 == k => t.1 = k,
                _ => times.push((k, k)),
            }
        }
        let spread = |n: usize| (0..=10).map(move |k| k * (n - 1) / 10);
        let mut few: Vec<usize> = match times.len() {
            1 if met.iter().all(|&m| m) => spread(vals.len()).collect(),
            n if n >= 4 => spread(n).map(|t| (times[t].0 + times[t].1) / 2).collect(),
            _ => Vec::new(),
        };
        few.dedup();
        let no_thread = few.first().is_some_and(|&k| threads_share(a, &pose_a(vals[k]), b, &pose_b(vals[k])).is_none());
        if no_thread
            && let Some(hits) = ploceus_kernel::par::map(&few, |&k| Some((k, exact(vals[k]).filter(|h| h.0 > 1.0)?))).into_iter().collect::<Option<Vec<_>>>()
            && let Some((worst, hit)) = hits.iter().reduce(|x, y| if y.1.0 > x.1.0 { y } else { x })
        {
            let thin = hits.iter().map(|h| h.1.2).fold(0.0, f64::max);
            let again = if times.len() > 1 { format!(", {} times over that", times.len()) } else { String::new() };
            let at = contacts(&hit.3, &posed(&a.solid.body, &pose_a(vals[*worst])), &posed(&b.solid.body, &pose_b(vals[*worst])), a.name, b.name);
            return vec![(times[0].0, times[times.len() - 1].1, hit.0, hit.1, thin, format!("{at}{again}"))];
        }
    }
    // Each step's share, exact, or sampled for threads that run into each other.
    let found: Vec<Option<Step>> = ploceus_kernel::par::map(vals, |&v| {
        let (pa, pb) = (pose_a(v), pose_b(v));
        if !meet(a, &pa, b, &pb) {
            return None;
        }
        match sample.then(|| threads_share(a, &pa, b, &pb)).flatten() {
            Some(vol) => Some(Step::Sampled(vol)),
            None => exact(v).map(Step::Exact),
        }
    });
    let volume = |k: usize| match &found[k] {
        Some(Step::Sampled(v)) => *v,
        Some(Step::Exact(hit)) => hit.0,
        None => 0.0,
    };
    let mut runs: Vec<Run> = Vec::new();
    let mut k = 0;
    while k < vals.len() {
        if found[k].is_none() {
            k += 1;
            continue;
        }
        let from = k;
        let (mut worst, mut thin) = (k, 0.0f64);
        while let Some(Some(hit)) = found.get(k) {
            if let Step::Exact(hit) = hit {
                thin = thin.max(hit.2);
            }
            if volume(k) > volume(worst) {
                worst = k;
            }
            k += 1;
        }
        // The worst step is told exactly. (Threads that only touch, all along, can look to the
        // samples as if they shared something: then every step is asked exactly.)
        let known;
        let (vol, c, common) = match &found[worst] {
            Some(Step::Exact(hit)) => (&hit.0, &hit.1, &hit.3),
            _ => {
                let Some(hit) = exact(vals[worst]) else { return self::runs(vals, j, a, pose_a, b, pose_b, false) };
                known = hit;
                thin = thin.max(known.2);
                (&known.0, &known.1, &known.3)
            }
        };
        // Named only at the worst step of the run: it is the one reported.
        let at = contacts(common, &posed(&a.solid.body, &pose_a(vals[worst])), &posed(&b.solid.body, &pose_b(vals[worst])), a.name, b.name);
        runs.push((from, k - 1, *vol, *c, thin, at));
    }
    runs
}

/// Whether the mover placed at each pose overlaps the one that stays.
fn meets_at(mover: Swept, still: Swept, poses: &[Frame]) -> Vec<bool> {
    let key = |p: &Frame| Fp::new("meets").key(mover.solid.key()).key(still.solid.key()).of(p).end();
    crate::cache::memo_all(poses, key, |p| meet(mover, p, still, &Frame::WORLD) && (threads_share(mover, p, still, &Frame::WORLD).is_some() || overlap(&mover.solid.body.placed(p), &still.solid.body).is_some()))
}

/// Frame `b` as it is in `a`'s own coordinates.
fn seen_from(a: &Frame, b: &Frame) -> Frame {
    Frame { origin: a.to_local(b.origin), x: a.dir_to_local(b.x), y: a.dir_to_local(b.y), z: a.dir_to_local(b.z) }
}

/// Whether what a part runs into is only the shaft it is on: a bought motor is one still body,
/// but its shaft is what turns the part.
fn own_shaft(ev: &Ev, j: &Joint, other: &str, at: &str) -> bool {
    let Some(pm) = ev.part_index.get(other).map(|&k| &ev.parts[k]).filter(|p| p.reference && j.turns()) else { return false };
    let is_shaft = |f: &str| f.contains("shaft") || f.contains("spline");
    let axis = j.axis.normalized();
    let on_axis = |p: Vec3| {
        let q = p - j.point;
        (q - axis * q.dot(axis)).length() < 0.2
    };
    let turned = pm.feats.iter().filter(|f| is_shaft(&f.name)).any(|f| f.instances.iter().any(|i| i.frame.z.dot(axis).abs() > 0.999 && on_axis(i.frame.origin)));
    let prefix = format!("{other}.");
    let mut named = at.split("; not a snap").next().unwrap_or("").split('`').skip(1).step_by(2).filter_map(|n| n.strip_prefix(&prefix)).peekable();
    turned && named.peek().is_some() && named.all(|f| is_shaft(f) || f.contains("flat"))
}

/// A tooth face of the gear `gear`. (The rest of a component that starts with a gear carries
/// its feature's name too, with its own line's before the face's: `hub.side`.)
fn is_teeth(t: &ploceus_kernel::Tag, gear: &str) -> bool {
    *t.feature == *gear && !t.role.contains('.')
}

/// The faces of a part that are not round about `axis` (its z): what a turn about it moves.
/// `teeth`: a feature whose faces are left out too.
fn not_round(s: Swept, teeth: Option<&str>, axis: &Frame) -> crate::checks::Bvh {
    use ploceus_geom::Surface::*;
    let on_axis = |p: Vec3| (p - axis.origin).cross(axis.z).length() < 1e-6;
    let along = |d: Vec3| d.dot(axis.z).abs() > 1.0 - 1e-9;
    let mut m = s.solid.bvh().m.clone();
    let turns_with_it = |f: ploceus_kernel::topo::FaceId| {
        let round = match s.solid.body.surface_of(f) {
            Plane { frame } => along(frame.z),
            Cylinder { frame, .. } | Cone { frame, .. } | Torus { frame, .. } => along(frame.z) && on_axis(frame.origin),
            Sphere { frame, .. } => on_axis(frame.origin),
            _ => false,
        };
        !round && teeth.is_none_or(|t| !is_teeth(&s.solid.body.faces[f.ix()].tag, t))
    };
    let keep: Vec<bool> = m.tri_face.iter().map(|&f| turns_with_it(f)).collect();
    let mut k = keep.iter();
    m.triangles.retain(|_| *k.next().expect("a flag each"));
    let mut k = keep.iter();
    m.tri_face.retain(|_| *k.next().expect("a flag each"));
    crate::checks::Bvh::new(m)
}

/// Whether two parts that only turn about one axis meet the same way at every step: one of them
/// is round about it wherever the other comes near (a shaft in its bore, a wheel on its washer).
fn same_all_round(vals: &[f64], j: &Joint, a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync)) -> bool {
    if vals.len() < 4 || !matches!(j.kind, JointKind::Hinge) {
        return false;
    }
    let (p, d) = (j.point, j.axis.normalized());
    let stays = |f: &Frame| [p, p + d * 100.0].iter().all(|&q| f.to_world(q).distance(q) < 1e-7);
    if !vals.iter().all(|&v| stays(&pose_a(v)) && stays(&pose_b(v))) {
        return false;
    }
    let x = d.any_perpendicular().normalized();
    let axis = Frame { origin: p, x, y: d.cross(x), z: d };
    let near = crate::checks::meshes_may_overlap_posed;
    let clear = |s: Swept, pose_s: &(dyn Fn(f64) -> Frame + Sync), o: Swept, pose_o: &(dyn Fn(f64) -> Frame + Sync)| {
        let moved = not_round(s, None, &axis);
        !ploceus_kernel::par::map(vals, |&v| near(&moved, &pose_s(v), o.solid.bvh(), &pose_o(v))).contains(&true)
    };
    clear(a, pose_a, b, pose_b) || clear(b, pose_b, a, pose_a)
}

/// Whether, anywhere in `vals`, a face that is not one of the gears' comes against the other part.
///
/// Each gear is its feature's name and its frame. A face that is round about the gear's axis (a
/// hub, a cone turned on the teeth) looks the same at every tooth too, so it counts with them.
fn beyond_teeth(vals: &[f64], a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), ta: (&str, &Frame), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync), tb: (&str, &Frame)) -> bool {
    let key = || {
        let mut h = Fp::new("beyond teeth");
        h.key(a.solid.key()).key(b.solid.key());
        h.str(ta.0).of(ta.1).str(tb.0).of(tb.1);
        for &v in vals {
            h.of(&pose_a(v)).of(&pose_b(v));
        }
        h.end()
    };
    crate::cache::memo(key, || {
        let (ra, rb) = (not_round(a, Some(ta.0), ta.1), not_round(b, Some(tb.0), tb.1));
        let near = crate::checks::meshes_may_overlap_posed;
        ploceus_kernel::par::map(vals, |&v| {
            let (pa, pb) = (pose_a(v), pose_b(v));
            near(&ra, &pa, b.solid.bvh(), &pb) || near(a.solid.bvh(), &pa, &rb, &pb)
        })
        .contains(&true)
    })
}

/// A slide written without a `range` goes as far as the linkage it is in takes it. One that
/// nothing moves needs its own.
pub(crate) fn unranged(ev: &mut Ev, joints: &mut [Joint], loops: &[crate::loops::Loop], cycles: &[crate::drive::Cycle]) {
    for j in joints.iter_mut().filter(|j| j.kind == JointKind::Slide && j.stops.is_none() && j.follows.is_none() && j.cam.is_none()) {
        let moved = loops.iter().any(|l| l.driver != j.part && l.members.contains(&j.part));
        if moved {
            if let Some(vs) = cycles.iter().find_map(|c| c.values.iter().find(|v| v.0 == j.part)) {
                j.range = vs.1.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
            }
        } else {
            ev.diags.push(err("E0574", format!("how far does `{}` slide? add `range [from, to]` in mm", j.part), j.span).fix("e.g. `range [0, 40]`; only a slide that a linkage or a `gear`, `cam` or `follows` moves needs none"));
        }
    }
}

/// What `part`'s joint is at with `input` at `v`.
fn poses_value(moves: &crate::drive::Moves, input: &str, part: &str, v: f64) -> f64 {
    moves.values(input, v).get(part).copied().unwrap_or(0.0)
}

/// Where two things first touch between `lo` (free) and `hi` (touching). Two rounds of eighths,
/// each worked out on all cores: as fine as halving six times.
fn first_touch(mut lo: f64, mut hi: f64, meets: impl Fn(&[f64]) -> Vec<bool>) -> f64 {
    for _ in 0..2 {
        let at: Vec<f64> = (1..8).map(|i| lo + (hi - lo) * i as f64 / 8.0).collect();
        let first = meets(&at).iter().position(|h| *h).unwrap_or(at.len());
        (lo, hi) = (if first > 0 { at[first - 1] } else { lo }, at.get(first).copied().unwrap_or(hi));
    }
    hi
}

/// Is there a W0710 on these two already: gears that do not mesh as they are placed?
fn told_as_teeth(ev: &Ev, a: &str, b: &str) -> bool {
    ev.diags.iter().any(|d| d.code == "W0710" && (d.path.as_deref() == Some(a) && d.message.contains(&format!("`{b}")) || d.path.as_deref() == Some(b) && d.message.contains(&format!("`{a}"))))
}

/// Where parts meet, with the features of a part that another carries under its own name: what
/// moves as one is one body named for the part with the joint.
fn own_names(ev: &Ev, joints: &[Joint], at: &str) -> String {
    let has = |part: &str, f: &str| ev.part_index.get(part).is_some_and(|&k| ev.parts[k].features.iter().any(|x| x.name == f));
    at.split('`')
        .enumerate()
        .map(|(k, w)| {
            let Some((part, face)) = w.split_once('.').filter(|_| k % 2 == 1) else { return w.to_string() };
            let f = face.split(['.', '[']).next().unwrap_or(face);
            let owner = joints.iter().find(|j| j.part == part && !has(part, f)).and_then(|j| j.carries.iter().find(|c| has(c, f)));
            owner.map_or(w.to_string(), |o| format!("{o}.{face}"))
        })
        .collect::<Vec<_>>()
        .join("`")
}

/// Is there a W0710 on these two already that names what runs into the teeth (`beside_teeth`)?
fn told_beside(ev: &Ev, a: &str, b: &str) -> bool {
    let (x, y) = (format!("`{a}` and `{b}`"), format!("`{b}` and `{a}`"));
    ev.diags.iter().any(|d| d.code == "W0710" && d.message.contains("beside their teeth") && (d.message.contains(&x) || d.message.contains(&y)))
}

/// Where two gears that mesh, as built, run into each other with something else than teeth (a
/// hub into the other's teeth): what against what.
pub(crate) fn beside_teeth(ev: &Ev, a: (usize, &str), b: (usize, &str)) -> Option<String> {
    let (pa, pb) = (&ev.parts[a.0], &ev.parts[b.0]);
    let (ba, bb) = (pa.body.as_ref()?, pb.body.as_ref()?);
    let (_, _, common) = overlap(ba, bb)?;
    let at = contacts(&common, ba, bb, &pa.name, &pb.name);
    let (ta, tb) = (format!("`{}.{}`", pa.name, a.1), format!("`{}.{}`", pb.name, b.1));
    let beside: Vec<&str> = at.split("; ").filter(|p| p.contains(" against ") && !(p.contains(&ta) && p.contains(&tb))).collect();
    let mut told: Vec<&str> = beside.iter().map(|p| p.split(" within ").next().unwrap_or(p)).collect();
    told.dedup();
    told.truncate(3);
    (!told.is_empty()).then(|| told.join(", "))
}

/// Where two gears meet, wherever that is, it is their teeth (`` `pinion.g` against `wheel.g` ``;
/// a face flush with the teeth is named with them).
fn only_teeth(ev: &Ev, at: &str) -> bool {
    let is_gear = |n: &str| {
        let Some((part, feat)) = n.split_once('.') else { return false };
        ev.part_index.get(part).is_some_and(|&k| crate::mech::gears_of(ev, k).iter().any(|g| g.0 == feat.split('[').next().unwrap_or(feat)))
    };
    let mut places = at.split("; not a snap").next().unwrap_or("").split("; ").filter(|p| p.contains(" against ")).peekable();
    places.peek().is_some() && places.all(|p| p.split(" against ").all(|side| side.split('`').skip(1).step_by(2).any(is_gear)))
}

/// Moved straight along each way out, how far `a` gets before it meets `b`: the way it gets
/// furthest along, the distance, and what they share there. None if one way is free.
fn first_block(a: &Body, b: &Body, dirs: &[Vec3]) -> Option<(Vec3, f64, Body)> {
    let (ba, bb) = (a.bounds()?, b.bounds()?);
    let span = (bb.1 - bb.0).length() + (ba.1 - ba.0).length();
    let step = (span / 60.0).max(0.25);
    let mut best: Option<(Vec3, f64, Body)> = None;
    for &d in dirs {
        let mut t = step;
        let mut hit: Option<(f64, Body)> = None;
        while t <= span {
            if let Some((_, _, common)) = overlap(&a.placed(&Frame { origin: d * t, ..Frame::WORLD }), b) {
                hit = Some((t, common));
                break;
            }
            t += step;
        }
        let (t, common) = hit?;
        if best.as_ref().is_none_or(|x| t > x.1) {
            best = Some((d, t, common));
        }
    }
    best
}

/// Where two parts meet, one place at a time (each separate piece of what they share), by
/// the features whose faces bound it: "`lid.bumps` against `box.groove` within [x …, y …, z …]".
pub(crate) fn contacts(common: &Body, a: &Body, b: &Body, an: &str, bn: &str) -> String {
    let feats = |x: &Body| -> std::collections::BTreeSet<String> { x.faces.iter().map(|f| f.tag.feature.to_string()).collect() };
    let (fa, fb) = (feats(a), feats(b));
    let m = ploceus_kernel::tessellate(common, &ploceus_kernel::MeshParams { chord_tol: 0.1, max_angle: 0.6 });
    let (boxes_a, boxes_b) = (feature_boxes(a), feature_boxes(b));
    let mut out: Vec<String> = Vec::new();
    for sh in &common.shells {
        let set: std::collections::HashSet<u32> = sh.faces.iter().map(|f| f.0).collect();
        let pts: Vec<Vec3> = m.triangles.iter().zip(&m.tri_face).filter(|(_, f)| set.contains(&f.0)).flat_map(|(t, _)| t.iter().map(|&i| m.positions[i as usize])).collect();
        if pts.is_empty() {
            continue;
        }
        let (lo, hi) = pts.iter().fold((pts[0], pts[0]), |(l, h), p| (l.min(*p), h.max(*p)));
        // Each part's features that hold the contact: by where they are, part by part (a
        // face merged across coplanar features carries one tag; names may repeat across parts).
        let (by_a, by_b) = (holding(&boxes_a, lo, hi), holding(&boxes_b, lo, hi));
        if !by_a.is_empty() || !by_b.is_empty() {
            let name = |p: &str, v: &[String]| if v.is_empty() { format!("`{p}`") } else { v.iter().take(2).map(|f| format!("`{p}.{f}`")).collect::<Vec<_>>().join(", ") };
            let sp = |a: f64, b: f64| {
                let (a, b) = (trim(r2(a)), trim(r2(b)));
                if a == b { a } else { format!("{a}..{b}") }
            };
            out.push(format!("{} against {} within [x {}, y {}, z {}]", name(an, &by_a), name(bn, &by_b), sp(lo.x, hi.x), sp(lo.y, hi.y), sp(lo.z, hi.z)));
            continue;
        }
        let mut mine: Vec<String> = Vec::new();
        let mut theirs: Vec<String> = Vec::new();
        for f in &sh.faces {
            let n = common.faces[f.ix()].tag.feature.to_string();
            if fa.contains(&n) && !mine.contains(&n) && (!fb.contains(&n) || mine.is_empty()) {
                mine.push(n.clone());
            }
            if fb.contains(&n) && !fa.contains(&n) && !theirs.contains(&n) {
                theirs.push(n);
            }
        }
        let name = |p: &str, v: &[String]| if v.is_empty() { format!("`{p}`") } else { v.iter().take(2).map(|f| format!("`{p}.{f}`")).collect::<Vec<_>>().join(", ") };
        let sp = |a: f64, b: f64| {
            let (a, b) = (trim(r2(a)), trim(r2(b)));
            if a == b { a } else { format!("{a}..{b}") }
        };
        out.push(format!("{} against {} within [x {}, y {}, z {}]", name(an, &mine), name(bn, &theirs), sp(lo.x, hi.x), sp(lo.y, hi.y), sp(lo.z, hi.z)));
    }
    let n = out.len();
    out.truncate(3);
    let more = if n > 3 { format!(" and {} more", n - 3) } else { String::new() };
    format!("{}{more}", out.join("; "))
}

/// Where each feature of a body is: the box of the faces it made that were not merged with
/// another feature's (a coplanar face carries one tag for both), or of every face naming it
/// when all were merged.
fn feature_boxes(x: &Body) -> Vec<(String, (Vec3, Vec3))> {
    // Each face's box from its edges (and where a curved face bulges past them).
    let mut face_box: Vec<Option<(Vec3, Vec3)>> = vec![None; x.faces.len()];
    for (i, f) in x.faces.iter().enumerate() {
        let b = &mut face_box[i];
        let mut add = |(lo, hi): (Vec3, Vec3)| *b = Some(b.map_or((lo, hi), |(l, h)| (l.min(lo), h.max(hi))));
        for l in &f.loops {
            for c in &x.loops[l.ix()].coedges {
                let e = &x.edges[x.coedges[c.ix()].edge.ix()];
                add(e.curve.bounds(e.t0, e.t1));
            }
        }
        if let Some(bb) = x.bulge_bounds(ploceus_kernel::FaceId(i as u32)) {
            add(bb);
        }
    }
    let grow = |acc: &mut Option<(Vec3, Vec3)>, b: (Vec3, Vec3)| *acc = Some(acc.map_or(b, |(l, h)| (l.min(b.0), h.max(b.1))));
    let mut own: Vec<(String, Option<(Vec3, Vec3)>, Option<(Vec3, Vec3)>)> = Vec::new();
    for (f, b) in x.faces.iter().zip(&face_box) {
        let Some(b) = *b else { continue };
        for (k, tag) in std::iter::once(&f.tag).chain(&f.merged).enumerate() {
            // (A component's own lines: `hub` of the component `g` is `g.hub`.)
            let inner = tag.role.split_once('.').map(|(line, _)| format!("{}.{line}", tag.feature));
            let name: &str = inner.as_deref().unwrap_or(&tag.feature);
            let i = match own.iter().position(|e| e.0 == name) {
                Some(i) => i,
                None => {
                    own.push((name.to_string(), None, None));
                    own.len() - 1
                }
            };
            if k == 0 && f.merged.iter().all(|t| t.feature == f.tag.feature) {
                grow(&mut own[i].1, b);
            }
            grow(&mut own[i].2, b);
        }
    }
    own.into_iter().filter_map(|(n, alone, all)| alone.or(all).map(|b| (n, b))).collect()
}

/// The features whose boxes reach the contact box, the most of each there first.
fn holding(boxes: &[(String, (Vec3, Vec3))], lo: Vec3, hi: Vec3) -> Vec<String> {
    let tol = 0.05;
    let mut hit: Vec<(f64, &String)> = boxes
        .iter()
        // Material there: overlapping across the contact's thickness, not only touching it.
        .filter(|(_, (l, h))| (0..3).all(|k| if hi[k] - lo[k] > 2.0 * tol { h[k].min(hi[k]) - l[k].max(lo[k]) > tol / 5.0 } else { l[k] <= hi[k] + tol && h[k] >= lo[k] - tol }))
        // The most of itself there first: a bar over the contact before a chamfer all round.
        .map(|(n, (l, h))| ((0..3).map(|k| ((h[k].min(hi[k]) - l[k].max(lo[k])).max(0.0) + 1e-3) / (h[k] - l[k] + 1e-3)).product::<f64>(), n))
        .collect();
    hit.sort_by(|x, y| y.0.total_cmp(&x.0));
    hit.into_iter().map(|(_, n)| n.clone()).collect()
}

/// How far the part's furthest point travels per unit of the joint (mm per degree or per mm).
fn travel_per_unit(j: &Joint, body: &Body) -> f64 {
    match j.kind {
        JointKind::Slide => 1.0,
        JointKind::Hinge | JointKind::Screw | JointKind::Ball => {
            let Some((lo, hi)) = body.bounds() else { return 1.0 };
            let k = if j.kind == JointKind::Ball && j.cone.is_none() { j.tilt.unwrap_or(j.axis) } else { j.axis };
            let r = (0..8)
                .map(|c| v3(if c & 1 == 0 { lo.x } else { hi.x }, if c & 2 == 0 { lo.y } else { hi.y }, if c & 4 == 0 { lo.z } else { hi.z }))
                .map(|q| {
                    let d = q - j.point;
                    (d - k * d.dot(k)).length()
                })
                .fold(0.0, f64::max);
            (r * std::f64::consts::PI / 180.0 + j.lead.abs() / 360.0).max(1e-6)
        }
    }
}

/// How deep a catch that passes may be and still be a snap (something bends that far), mm.
const SNAP_DEPTH: f64 = 2.0;
/// The same for a straight push past a catch all round (a cover's ridge): stiffer, so shallower.
const PUSH_SNAP_DEPTH: f64 = 1.0;
/// Past this, bending a printed snap past its catch cracks it or will not go on.
const SNAP_STRAIN_MAX: f64 = 0.08;
/// Travel near the modelled pose sampled finely (a catch engages there), mm, and the step.
const NEAR: f64 = 15.0;
const FINE: f64 = 0.375;

/// Wheels: parts turning on a level hinge axis that reach the floor (the design's lowest
/// level). If a part that does not turn reaches it too, the thing rests on that part and
/// slides; the wheels carry it only when they lift everything else clear.
fn wheels_note(ev: &Ev, joints: &[Joint]) -> Option<crate::Note> {
    let low = |i: usize| ev.parts.bounds(i).map(|x| x.0.z);
    let floor = ev.lowest_made();
    if !floor.is_finite() {
        return None;
    }
    let turning: Vec<&str> = joints.iter().filter(|j| j.kind == JointKind::Hinge && j.axis.z.abs() < 0.1).map(|j| j.part.as_str()).collect();
    let wheels: Vec<&str> = turning.iter().copied().filter(|n| ev.part_index.get(*n).and_then(|&i| low(i)).is_some_and(|z| z <= floor + 0.1)).collect();
    if wheels.len() < 2 {
        return None;
    }
    let jointed: Vec<&str> = joints.iter().map(|j| j.part.as_str()).collect();
    let dragging: Vec<String> = ev.parts.iter().enumerate().filter(|(_, p)| !p.reference && !jointed.contains(&p.name.as_str())).filter(|(i, _)| low(*i).is_some_and(|z| z <= floor + 0.3)).map(|(_, p)| format!("`{}`", p.name)).collect();
    if dragging.is_empty() {
        return Some(crate::Note::new("N0306", format!("wheels: {} turn on level axes and carry it on the floor (z = {}); nothing else reaches it", wheels.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(", "), trim(r2(floor)))));
    }
    Some(crate::Note::new("N0306", format!(
        "wheels: {} turn on level axes and reach the floor (z = {}), but {} reaches it too: it rests on that and slides. To roll, the wheels must reach lower than everything else (axles higher than the wheel radius above the underside)",
        wheels.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(", "), trim(r2(floor)), dragging.join(", ")
    )))
}

/// Move each jointed part through its range and report what it runs into. Returns the number
/// of joints checked and the pairs of parts that snap past each other near the modelled pose
/// (a hook over a ridge): they come apart by that motion, bending as they pass.
/// A closed loop's own parts are left to `loops::check` among themselves and against what
/// stands still; here they are met by whatever else the same input moves.
pub(crate) fn check(ev: &mut Ev, file: &ploceus_lang::ast::File, model: &mut Model, joints: &[Joint], loops: &[crate::loops::Loop], cycles: &[crate::drive::Cycle]) -> (usize, Vec<(String, String)>) {
    let spans: Vec<(String, Span)> = file
        .items
        .iter()
        .filter_map(|i| if let Item::Assembly { lines, .. } = i { Some(lines) } else { None })
        .flatten()
        .map(|s| (s.subject.name.clone(), s.span))
        .collect();
    let mut checked = 0;
    let mut snapped: Vec<(String, String)> = Vec::new();
    let parts = ev.parts.clone();
    let solids: Vec<Option<Solid>> = parts.iter().map(|p| p.body.as_ref().map(|b| Solid::new(std::borrow::Cow::Borrowed(b)))).collect();
    model.notes.extend(wheels_note(ev, joints));
    // The mechanism as a whole, traced from each driving joint (couplings, cams, screws).
    // (A loop is there as the joint that moves it; `loops` tells the rest of it.)
    let loop_of = |part: &str| loops.iter().position(|l| l.members.iter().any(|m| m == part));
    let trunk: Vec<Joint> = joints.iter().filter(|j| loop_of(&j.part).is_none_or(|l| loops[l].driver == j.part && j.follows.is_some())).cloned().collect();
    let (mech_notes, mech_diags) = crate::kin::mechanism(ev, &trunk, &spans);
    model.notes.extend(mech_notes);
    ev.diags.extend(mech_diags);
    // A ball is checked as tilts about four axes across its rest axis.
    let expanded: Vec<Joint> = joints.iter().flat_map(crate::kin::ball_tilts).collect();
    let joints = &expanded[..];
    for (ji, j) in joints.iter().enumerate() {
        let _doing = ploceus_kernel::times::doing(|| format!("moving `{}` through its range", j.part));
        // A loop's own joints: only its driver, when that moves something else besides.
        let moved = crate::drive::moved(joints, loops, &j.part);
        let own = loop_of(&j.part);
        if let Some(l) = own
            && j.follows.is_none()
            && (loops[l].driver != j.part || moved.iter().all(|m| loop_of(m) == own))
        {
            continue;
        }
        // Coupled followers are swept together with their leader joint below.
        if let Some((leader, _)) = &j.follows {
            if !joints.iter().any(|x| x.part == *leader) {
                let span = spans.iter().filter(|s| s.0 == j.part).map(|s| s.1).next().unwrap_or_default();
                ev.diags.push(err("E0576", format!("`{leader}` does not move, so `{}` has nothing to follow", j.part), span)
                    .fix(format!("give `{leader}` a joint line: `{leader} hinge +z at {{…}} range [0, 90]`")));
            }
            continue;
        }
        let Some(&pi) = ev.part_index.get(&j.part) else { continue };
        // What it carries (and any nested child joints at home pose 0) moves with it, as one piece.
        // Not what turns as this one does (a planet on its carrier): each is posed for itself.
        let turned_by_it = |x: &Joint| moved.contains(&x.part);
        let desc = descendants(joints, &j.part, &turned_by_it);
        let on_it: Vec<&Solid> = j.carries.iter().chain(&desc).filter_map(|c| solids[*ev.part_index.get(c)?].as_ref()).collect();
        let carried = solids[pi].as_ref().and_then(|s| with_carried(s, &on_it));
        let Some(solid) = carried.as_ref().or(solids[pi].as_ref()) else { continue };
        let body = &solid.body;
        // How a gear without known teeth follows is not known: nothing to look at till then.
        if let Some(f) = joints.iter().find(|f| moved.contains(&f.part) && crate::kin::unknown(ev, f)) {
            model.notes.push(crate::Note::new("N0300", format!("motion: {}: not checked, since how `{}` turns with it is not known yet (see its error)", j.describe(), f.part)));
            continue;
        }
        // What it moves (meshing gears, a linkage they turn), each posed for itself.
        let followers: Vec<(&Joint, f64, Option<Solid>, usize)> = joints
            .iter()
            .filter_map(|f| {
                if !moved.contains(&f.part) {
                    return None;
                }
                let ratio = f.follows.as_ref().map_or(1.0, |x| x.1);
                let &fi = ev.part_index.get(&f.part)?;
                let own = solids.get(fi)?.as_ref()?;
                let desc = descendants(joints, &f.part, &turned_by_it);
                let on_it: Vec<&Solid> = f.carries.iter().chain(&desc).filter_map(|c| solids[*ev.part_index.get(c)?].as_ref()).collect();
                Some((f, ratio, with_carried(own, &on_it), fi))
            })
            .collect();
        let follower_solid = |k: usize| followers[k].2.as_ref().or(solids[followers[k].3].as_ref()).expect("a follower has a body");
        let follower_names: Vec<String> = followers
            .iter()
            .flat_map(|(f, ..)| std::iter::once(f.part.clone()).chain(f.carries.iter().cloned()).chain(descendants(joints, &f.part, &turned_by_it)))
            .collect();
        let span = spans.iter().filter(|s| s.0 == j.part).map(|s| s.1).next().unwrap_or_else(|| spans.get(ji).map(|s| s.1).unwrap_or_default());
        // Stationary parts checked against the leader (followers are checked at their coupled pose).
        let others: Vec<(String, &Solid)> = parts
            .iter()
            .enumerate()
            .filter(|(k, p)| *k != pi && !j.carries.contains(&p.name) && !desc.contains(&p.name) && !follower_names.contains(&p.name))
            .filter_map(|(k, p)| Some((p.name.clone(), solids[k].as_ref()?)))
            .collect();
        let (r0, mut r1) = j.range;
        let moves = crate::drive::Moves { joints, cycles };
        let mut steps = if j.turns() { 36 } else { 24 };
        // Round and round: as many turns as the slowest thing it turns needs for one, within
        // reason (a gear half as fast meets things in the second turn).
        if j.endless {
            let one = moves.values(&j.part, r1);
            let slowest = followers.iter().filter(|(f, ..)| f.turns() && f.cam.is_none()).filter_map(|(f, ..)| one.get(f.part.as_str())).map(|v| v.abs()).filter(|v| *v > 1.0 && *v < 359.0).fold(360.0, f64::min);
            let turns = (360.0 / slowest - 0.05).ceil().clamp(1.0, 3.0);
            r1 *= turns;
            steps *= turns as usize;
        }
        let coarse = (r1 - r0) / steps as f64;
        // The whole range in steps, and finely near the modelled pose (0, or the end of the
        // range nearest it), where a hook that rides over a ridge passes within a step.
        let home = 0.0f64.clamp(r0, r1);
        let du = FINE / travel_per_unit(j, body);
        let mut vals: Vec<f64> = (0..=steps).map(|k| r0 + coarse * k as f64).collect();
        let n_fine = (NEAR / FINE).ceil() as usize;
        for k in 1..=n_fine {
            for v in [home + du * k as f64, home - du * k as f64] {
                if v > r0 && v < r1 {
                    vals.push(v);
                }
            }
        }
        vals.sort_by(f64::total_cmp);
        vals.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let near_end = |v: f64| (v - home).abs() <= du * n_fine as f64 + 1e-9;
        // Runs of steps where it overlaps: from, to, worst volume, where, thickest.
        let mut hits: Vec<(String, f64, f64, f64, Vec3, f64, String)> = Vec::new();
        for (name, ob) in others.iter().filter(|_| own.is_none()) {
            let (mover, still) = (Swept { solid, name: &j.part }, Swept { solid: ob, name });
            let runs = sweep(&vals, j, mover, &|v| j.pose(v), still, &|_| Frame::WORLD);
            for (ka, kb, w, c, thin, at) in runs {
                if own_shaft(ev, j, name, &at) {
                    continue;
                }
                let (mut a, b) = (vals[ka], vals[kb]);
                // A catch passed near the modelled pose, free on both sides of it: a snap.
                let free_sides = ka > 0 && kb + 1 < vals.len();
                let straddles = free_sides && vals[ka - 1] < home && vals[kb + 1] > home;
                let in_window = free_sides && near_end(vals[ka - 1]) && near_end(vals[kb + 1]);
                if in_window && !straddles && thin <= SNAP_DEPTH {
                    model.notes.push(crate::Note::new("N0300", format!(
                        "motion: {}: snaps past `{name}`: from {}{u} to {}{u} it passes through {} mm of it ({at}), free on both sides: something must bend that far each time it opens and closes (see Snap fits in ploceus-assembly: a 30 to 45 degree lead-in where they meet, an arm long enough to bend that far)",
                        j.describe(), trim(r2(a)), trim(r2(b)), trim(r2(thin)), u = j.unit()
                    )));
                    snapped.push((j.part.clone(), name.clone()));
                    continue;
                }
                // Why this is a collision and not a snap (a snap is a catch passed on the way:
                // free before and after it, near the modelled pose, shallow enough to bend past).
                let why_not_snap = if free_sides && !straddles {
                    if thin > SNAP_DEPTH {
                        format!("; free on both sides, but too big to be a snap: {} mm the way it moves, where a catch is {} mm at most", trim(r2(thin)), trim(SNAP_DEPTH))
                    } else {
                        format!("; free on both sides, but contact extends past the {} mm snap window from the modelled pose", trim(NEAR))
                    }
                } else if straddles {
                    "; not a snap: the contact covers the modelled pose itself (they overlap as modelled), not a catch passed on the way".to_string()
                } else if ka == 0 && kb + 1 >= vals.len() {
                    "; not a snap: they are in contact over the whole range, never free on either side of a catch".to_string()
                } else if ka == 0 {
                    format!("; not a snap: they are in contact from the start of its range ({}{u}), so there is no free side before a catch", trim(r2(vals[0])), u = j.unit())
                } else {
                    format!("; not a snap: they are still in contact at the end of its range ({}{u}), so it never comes free past a catch", trim(r2(vals[vals.len() - 1])), u = j.unit())
                };
                // Find where it first touches, between the last free step and the first hit.
                if ka > 0 {
                    a = first_touch(vals[ka - 1], a, |at| meets_at(mover, still, &at.iter().map(|&m| j.pose(m)).collect::<Vec<_>>()));
                }
                hits.push((name.clone(), a, b, w, c, thin, format!("{at}{why_not_snap}")));
            }
        }
        // Check each coupled follower where it is when the driving joint is at `v`: turned as it
        // follows, and carried by what it rides on (a planet round with its carrier).
        // (Asked for again and again at the same values, by every pair.)
        let posed_at: std::sync::Mutex<std::collections::HashMap<u64, std::sync::Arc<Vec<Frame>>>> = Default::default();
        let poses = |v: f64| -> std::sync::Arc<Vec<Frame>> {
            if let Some(p) = posed_at.lock().unwrap_or_else(|e| e.into_inner()).get(&v.to_bits()) {
                return p.clone();
            }
            let at = moves.values(&j.part, v);
            let p = std::sync::Arc::new(followers.iter().map(|(f, ..)| world_pose(joints, &f.part, &at)).collect::<Vec<_>>());
            posed_at.lock().unwrap_or_else(|e| e.into_inner()).insert(v.to_bits(), p.clone());
            p
        };
        // The gears on a part and on what it carries, but for names that more than one of them uses.
        let teeth_of = |part: &str| -> Vec<String> {
            let own = std::iter::once(part.to_string());
            let on_it = joints.iter().find(|x| x.part == part).map(|x| x.carries.iter().cloned().chain(descendants(joints, part, &turned_by_it)).collect::<Vec<_>>()).unwrap_or_default();
            let all: Vec<usize> = own.chain(on_it).filter_map(|c| ev.part_index.get(&c).copied()).collect();
            let once = |f: &str| all.iter().filter(|&&c| ev.parts[c].features.iter().any(|x| x.name == f)).count() == 1;
            all.iter().flat_map(|&k| crate::mech::gears_of(ev, k)).map(|g| g.0).filter(|f| once(f)).collect()
        };
        // Two gears that mesh look the same again a tooth further on: one tooth's worth is
        // checked exactly, and over all the rest only whether anything but teeth comes near.
        // Teeth that run into each other do so all the way. `None`: not two such gears.
        let no_play: std::cell::RefCell<Vec<(String, String)>> = Default::default();
        let by_the_tooth = |fj: &Joint, n: usize, leader: &str, a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync)| -> Option<Vec<(f64, f64, f64, Vec3, f64, String)>> {
            let named = fj.coupling.as_ref().filter(|c| c.0 == "gear").and_then(|c| c.2.as_deref()).filter(|_| fj.follows.as_ref().is_some_and(|f| f.0 == leader));
            if named.is_none() || !fj.turns() || !j.turns() || fj.parent.is_some() || joints.iter().any(|x| x.part == leader && x.parent.is_some()) {
                return None;
            }
            // The gear of each that meshes with the other's; any others they have are not teeth here.
            let geared = &fj.coupling.as_ref()?.1;
            let (Some(t), Some(g)) = crate::kin::pair_of(ev, *ev.part_index.get(geared)?, named, followers[n].3) else { return None };
            if !teeth_of(leader).contains(&t.0) || !teeth_of(&fj.part).contains(&g.0) || g.1.kind == crate::mech::GearKind::Worm {
                return None;
            }
            let value = |v: f64| poses_value(&moves, &j.part, &fj.part, v);
            let rate = (value(r0 + 1.0) - value(r0)).abs();
            let tooth = 360.0 / f64::from(g.1.teeth as u32) / rate.max(1e-9);
            if tooth >= r1 - r0 {
                return None;
            }
            // Told already, as teeth that clash or as parts that overlap as built: how much,
            // once. (What else they run into further on is told when they are clear there.)
            let told = told_as_teeth(ev, &fj.part, geared);
            let as_built = told || ev.diags.iter().any(|d| d.code == "W0520" && d.message.contains(&format!("`{}`", fj.part)) && d.message.contains(&format!("`{geared}`")));
            let mut at: Vec<f64> = (0..=if told { 0 } else { 12 }).map(|k| r0 + tooth * f64::from(k) / 12.0).collect();
            if !as_built && beyond_teeth(&vals, a, pose_a, (&t.0, &t.2), b, pose_b, (&g.0, &g.2)) {
                // A hub that comes against the other's teeth: in even steps, all the way.
                at.extend((0..=steps).map(|k| r0 + coarse * k as f64));
                at.sort_by(f64::total_cmp);
                at.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
                return Some(sweep(&at, fj, a, pose_a, b, pose_b).into_iter().map(|(ka, kb, w, c, thin, on)| (at[ka], at[kb], w, c, thin, on)).collect());
            }
            // Teeth with no play touch: a hundredth of a millimetre over a tooth is that.
            let touch = 0.01 * g.1.m * g.1.h;
            let mut runs = sweep(&at, fj, a, pose_a, b, pose_b);
            if !told && !runs.is_empty() && runs.iter().all(|r| r.2 <= touch) {
                no_play.borrow_mut().push((geared.clone(), fj.part.clone()));
                runs.clear();
            }
            Some(runs.into_iter().max_by(|x, y| x.2.total_cmp(&y.2)).map(|(_, _, w, c, thin, on)| (r0, r1, w, c, thin, on)).into_iter().collect())
        };
        for (n, (fj, ..)) in followers.iter().enumerate() {
            let pose_f = |v: f64| poses(v)[n];
            // Two parts of one loop, and a loop's part against what stands still: `loops::check`.
            let its = loop_of(&fj.part);
            let follower = Swept { solid: follower_solid(n), name: &fj.part };
            // Against the driving part, and against every follower before it.
            let runs_leader = if its.is_some() && its == own {
                Vec::new()
            } else if let Some(teeth) = by_the_tooth(fj, n, &j.part, Swept { solid, name: &j.part }, &|v| j.pose(v), follower, &pose_f) {
                hits.extend(teeth.into_iter().map(|(from, to, w, c, thin, at)| (fj.part.clone(), from, to, w, c, thin, at)));
                Vec::new()
            } else { sweep(&vals, j, Swept { solid, name: &j.part }, &|v| j.pose(v), follower, &pose_f) };
            for (ka, kb, w, c, thin, at) in runs_leader {
                hits.push((fj.part.clone(), vals[ka], vals[kb], w, c, thin, at));
            }
            for (o, (oj, ..)) in followers[..n].iter().enumerate() {
                if its.is_some() && its == loop_of(&oj.part) {
                    continue;
                }
                let other = Swept { solid: follower_solid(o), name: &oj.part };
                if let Some(teeth) = by_the_tooth(fj, n, &oj.part, other, &|v| poses(v)[o], follower, &pose_f) {
                    hits.extend(teeth.into_iter().map(|(from, to, w, c, thin, at)| (format!("{} (turned by {})", fj.part, oj.part), from, to, w, c, thin, at)));
                    continue;
                }
                for (ka, kb, w, c, thin, at) in sweep(&vals, fj, other, &|v| poses(v)[o], follower, &pose_f) {
                    let turned = fj.follows.as_ref().is_some_and(|f| f.0 == oj.part);
                    hits.push((format!("{} ({} {})", fj.part, if turned { "turned by" } else { "moving against" }, oj.part), vals[ka], vals[kb], w, c, thin, at));
                }
            }
            // Against what stands still only its own angle counts: round and round, one turn of
            // it in even steps (a worm's wheel takes many turns of the worm for that).
            let value = |v: f64| poses_value(&moves, &j.part, &fj.part, v);
            let rate = value(r0 + 1.0) - value(r0);
            let round = j.endless && j.turns() && fj.turns() && fj.cam.is_none() && fj.parent.is_none() && rate.abs() > 1e-6 && (value(r0 + 180.0 / rate.abs()) - value(r0) - 180.0 * rate.signum()).abs() < 1e-6;
            let own_turn: Vec<f64> = if round { (0..=36).map(|k| r0 + 10.0 * f64::from(k) / rate.abs()).collect() } else { Vec::new() };
            let at_vals = if round { &own_turn } else { &vals };
            for (name, ob) in others.iter().filter(|_| its.is_none()) {
                let still = Swept { solid: ob, name };
                let runs_f = sweep(at_vals, fj, follower, &pose_f, still, &|_| Frame::WORLD);
                for (ka, kb, w, c, thin, at) in runs_f {
                    if own_shaft(ev, fj, name, &at) {
                        continue;
                    }
                    let a = if ka > 0 { first_touch(at_vals[ka - 1], at_vals[ka], |at| meets_at(follower, still, &at.iter().map(|&v| pose_f(v)).collect::<Vec<_>>())) } else { at_vals[ka] };
                    let b = if kb + 1 == at_vals.len() { r1 } else { at_vals[kb] };
                    hits.push((format!("{} (following {})", name, fj.part), a, b, w, c, thin, at));
                }
            }
        }
        // Overlapping as built by no more than teeth without play touch: that is what to say.
        for (x, y) in no_play.into_inner() {
            for d in ev.diags.iter_mut().filter(|d| d.code == "W0520" && d.message.contains(&format!("`{x}`")) && d.message.contains(&format!("`{y}`"))) {
                d.fix = Some("their teeth mesh with no play, so they touch all the time and bind when printed: add `backlash: 0.15` to one of the two gears".into());
            }
        }
        // Tooth on tooth is told once, with the turn that cures it (W0710), not again as an
        // overlap and as a collision.
        // A joined solid is one body under its mover's name: each feature told as its own part's.
        for h in &mut hits {
            h.6 = own_names(ev, joints, &h.6);
        }
        let mut teeth: Vec<(String, String)> = Vec::new();
        hits.retain(|(name, _, _, _, _, _, at)| {
            let still = name.split([' ', '(']).next().unwrap_or(name);
            // (`sun (following planet)`: the planet rolls round a sun that stands still.)
            let rolls = name.split_once("(following ").map(|x| x.1.trim_end_matches(')')).filter(|f| joints.iter().any(|x| x.part == *f && x.coupling.as_ref().is_some_and(|c| c.0 == "gear" && c.1 == still)));
            let other = rolls.unwrap_or(still);
            let pair = if name.contains("(turned by ") { name.split("(turned by ").nth(1).map_or("", |x| x.trim_end_matches(')')) } else { j.part.as_str() };
            // (A gear fixed to what turns: `wheel with shaft`.)
            let pair = joints.iter().find(|x| x.part == other).and_then(|x| x.coupling.as_ref().filter(|_| x.follows.as_ref().is_some_and(|f| f.0 == pair))).map_or(pair, |c| c.1.as_str());
            let pair = if rolls.is_some() { still } else { pair };
            if (name.contains("(following ") && rolls.is_none()) || name.contains("(moving against ") || !told_as_teeth(ev, other, pair) || !(only_teeth(ev, at) || told_beside(ev, other, pair)) {
                return true;
            }
            teeth.push((other.to_string(), pair.to_string()));
            model.collisions.push(Collision { joint: j.part.clone(), other: other.to_string(), from: r0, to: r1 });
            false
        });
        for (other, pair) in &teeth {
            ev.diags.retain(|d| !(d.code == "W0520" && d.message.contains(&format!("`{other}`")) && d.message.contains(&format!("`{pair}`"))));
        }
        checked += 1 + followers.len();
        let u = j.unit();
        let follow_note = if followers.is_empty() {
            String::new()
        } else {
            let list = followers
                .iter()
                .filter(|(f, ..)| f.follows.is_some())
                .map(|(f, r, ..)| match &f.cam {
                    Some(t) => {
                        let (lo, hi) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x.1), h.max(x.1)));
                        format!("`{}` pushed by it as a cam, {}..{} mm", f.part, trim(r2(lo)), trim(r2(hi)))
                    }
                    None => {
                        let of = f.follows.as_ref().filter(|x| x.0 != j.part).map_or(String::new(), |x| format!(" `{}`", x.0));
                        format!("`{}` following{of} at {}x", f.part, ratio(*r))
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let through: Vec<String> = followers.iter().filter(|(f, ..)| f.follows.is_none()).map(|(f, ..)| format!("`{}`", f.part)).collect();
            let through = if through.is_empty() { String::new() } else { format!("{}{} through {} linkage", if list.is_empty() { "" } else { ", and " }, through.join(", "), if through.len() > 1 { "their" } else { "its" }) };
            format!(" (with {list}{through})")
        };
        if hits.is_empty() && !teeth.is_empty() {
            model.notes.push(crate::Note::new("N0300", format!("motion: {}{follow_note}: only its gears run into each other, see W0710", j.describe())));
        } else if hits.is_empty() {
            if !snapped.iter().any(|(p, _)| *p == j.part) {
                // A part that moves over a range, not round and round: is it stopped at the
                // ends, or does it carry on past them (nothing holds a folding crank folded)?
                let partial = j.kind != JointKind::Ball && (j.kind == JointKind::Slide || r1 - r0 < 359.0);
                let past: &[f64] = if j.turns() { &[2.0, 8.0, 20.0] } else { &[0.5, 2.0, 5.0] };
                // What stops it past an end: itself, or what it moves (a rack's door against its
                // frame, a gripper's two fingers against each other).
                let stop = |end: f64, sign: f64| -> Option<String> {
                    let at: Vec<f64> = past.iter().map(|&x| end + sign * x).collect();
                    let own_poses: Vec<Frame> = at.iter().map(|&v| j.pose(v)).collect();
                    let mover = Swept { solid, name: &j.part };
                    if let Some((name, _)) = others.iter().find(|(name, ob)| meets_at(mover, Swept { solid: ob, name }, &own_poses).contains(&true)) {
                        return Some(format!("`{}` meets `{name}`", j.part));
                    }
                    if own.is_some() {
                        return None;
                    }
                    for (n, (fj, ..)) in followers.iter().enumerate() {
                        let f = Swept { solid: follower_solid(n), name: &fj.part };
                        let f_poses: Vec<Frame> = at.iter().map(|&v| poses(v)[n]).collect();
                        if let Some((name, _)) = others.iter().find(|(name, ob)| meets_at(f, Swept { solid: ob, name }, &f_poses).contains(&true)) {
                            return Some(format!("`{}` meets `{name}`", fj.part));
                        }
                        for (o, (oj, ..)) in followers[..n].iter().enumerate() {
                            // (A gear's teeth touch the other's all the time: no stop.)
                            if fj.coupling.is_some() && fj.follows.as_ref().is_some_and(|f| f.0 == oj.part) {
                                continue;
                            }
                            // Where the second is, seen from the first.
                            let rel: Vec<Frame> = at.iter().map(|&v| { let p = poses(v); seen_from(&p[o], &p[n]) }).collect();
                            if meets_at(f, Swept { solid: follower_solid(o), name: &oj.part }, &rel).contains(&true) {
                                return Some(format!("`{}` meets `{}`", fj.part, oj.part));
                            }
                        }
                    }
                    None
                };
                let at_ends: Vec<(String, Option<String>)> = if partial {
                    [(r0, -1.0), (r1, 1.0)].into_iter().map(|(e, sg)| (format!("{}{u}", trim(r2(e))), stop(e, sg))).collect()
                } else {
                    Vec::new()
                };
                let open: Vec<&str> = at_ends.iter().filter(|e| e.1.is_none()).map(|e| e.0.as_str()).collect();
                let stops: Vec<String> = at_ends.iter().filter_map(|e| Some(format!("{} ({})", e.0, e.1.as_ref()?))).collect();
                let stops = if stops.is_empty() { String::new() } else { format!("; stopped at {}", stops.join(" and ")) };
                let ends = match open.len() {
                    0 => stops,
                    _ => format!(
                        "; nothing stops it at {}: it {} on past {}, so it stays at an end only if something holds it there (a face it comes to rest against, a detent bump it clicks over, a snug pin; free play does not){stops}",
                        open.join(" or "),
                        if j.turns() { "swings" } else { "slides" },
                        if open.len() == 1 { "it" } else { "either" }
                    ),
                };
                // (A slide with no range yet, E0574, has not moved.)
                if r1 > r0 {
                    // One turn of a crank is a few degrees of what it drives through a reduction:
                    // say how much was looked at, and how to look at all of it.
                    let travel = |f: &Joint| (poses_value(&moves, &j.part, &f.part, r1) - poses_value(&moves, &j.part, &f.part, r0)).abs();
                    let steady = |f: &Joint| (travel(f) - 2.0 * (poses_value(&moves, &j.part, &f.part, (r0 + r1) / 2.0) - poses_value(&moves, &j.part, &f.part, r0)).abs()).abs() < 1e-6;
                    let slowest = followers
                        .iter()
                        .filter(|(f, ..)| j.endless && f.turns() && f.follows.is_some() && f.cam.is_none() && f.stops.is_none() && steady(f))
                        .map(|(f, ..)| (&f.part, travel(f)))
                        .filter(|(_, d)| *d > 1.0)
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    let turns = ((r1 - r0) / 360.0).round();
                    let seen = if turns > 1.0 { format!("{turns} turns") } else { "one turn".to_string() };
                    let short = match slowest {
                        Some((f, d)) if d < 340.0 => format!(
                            "; checked over {seen} of `{}`, in which `{f}` turns only {}°: with `range [0, {}]` on `{}` it is checked over the whole turn of `{f}`",
                            j.part,
                            trim(r2(d)),
                            (360.0 * (r1 - r0) / d).round(),
                            j.part
                        ),
                        _ if turns > 1.0 => format!("; checked over {seen} of `{}`", j.part),
                        _ => String::new(),
                    };
                    model.notes.push(crate::Note::new("N0300", format!("motion: {}{follow_note}: moves freely, hits nothing{ends}{short}", j.describe())));
                }
            }
        } else {
            // One warning per joint, every run in it: the dedup keeps one W0570 per line, and a
            // second collision must not wait until the first is fixed.
            hits.sort_by(|x, y| x.1.total_cmp(&y.1));
            let mut parts_msg: Vec<String> = Vec::new();
            let mut fix_for: Option<String> = None;
            // Gear teeth that only touch all along: made with no play between them.
            let geared = |part: &str| ev.part_index.get(part).is_some_and(|&k| !crate::mech::gears_of(ev, k).is_empty() || ev.parts[k].features.iter().any(|f| f.summary.contains("gear ") && f.summary.contains(" teeth ")));
            let or_limit = if j.endless { "" } else { ", or limit `range`" };
            let teeth_touch = hits.iter().all(|h| h.3 < 1.0 && h.0.split(['(', ')', ' ']).filter(|w| geared(w)).count() + usize::from(geared(&j.part)) >= 2);
            for (i, (name, a, b, w, _, _, at)) in hits.into_iter().enumerate() {
                model.collisions.push(Collision { joint: j.part.clone(), other: name.clone(), from: a, to: b });
                let at0 = a <= j.range.0 + 1e-9;
                let to_end = b >= r1 - 1e-9;
                let from_start = a <= home + (r1 - r0) * 1e-3 + 0.02;
                let until = if to_end { format!("to the end of its range ({}{u})", trim(r1)) } else { format!("to {}{u}, free again after", trim(r2(b))) };
                // After the first, each run is said briefly: where, and against what.
                let at = if i == 0 { at } else { at.split("; not a snap").next().unwrap_or("").split("; free on both sides").next().unwrap_or("").to_string() };
                // `frame (following door)`: the door, which this joint moves, runs into the frame.
                let through = name.split_once(" (following ").map(|(a, b)| (a.to_string(), b.trim_end_matches(')').to_string()));
                let (name, who) = match &through {
                    Some((still, moved)) => (still.as_str(), format!("{}`{moved}`, which `{}` moves, runs into", if i == 0 { "" } else { "also " }, j.part)),
                    None => (name.as_str(), if i == 0 { format!("`{}` runs into", j.part) } else { "also runs into".to_string() }),
                };
                let msg = format!(
                    "{who} `{name}` {} ({} mm³ at most): {at}",
                    if at0 && to_end && j.endless {
                        "all the way round".to_string()
                    } else if at0 && to_end {
                        format!("over its whole {}..{}{u}", trim(j.range.0), trim(r1))
                    } else if at0 {
                        format!("from {}{u} {until}", trim(j.range.0))
                    } else if from_start && a > home {
                        format!("as soon as it moves (they touch where modelled), {until}")
                    } else {
                        format!("from {}{u} (free up to there) {until}", trim(r2(a)))
                    },
                    trim(r2(w))
                );
                // Touching from the start: often something fixed to it (a fan screwed to a lid)
                // that should move with it.
                if from_start && fix_for.is_none() && through.is_none() && !name.contains('(') && !follower_names.iter().any(|f| f == name) {
                    fix_for = Some(name.to_string());
                }
                parts_msg.push(msg);
            }
            let fix = match fix_for {
                _ if teeth_touch => "the gears' teeth touch with no play between them: give one gear of each pair `backlash: 0.15` (its teeth that much thinner); a `meshes` check on the pair says how much play it has".to_string(),
                Some(name) => format!("if `{name}` is fixed to `{p}` (screwed to it, sitting in it) and moves with it, say so in the assembly: `{name} with {p}`. Otherwise make room for the motion (clearance, a chamfer or rounded edge where it swings past, the hinge axis further out){or_limit}", p = j.part),
                None => format!("make room for the motion (clearance, a chamfer or rounded edge where it swings past, the hinge axis further out){or_limit}"),
            };
            let n = parts_msg.len();
            let mut msg = parts_msg.join("; ");
            if n > 1 {
                msg = format!("{msg} ({n} collisions over its range, each listed)");
            }
            ev.diags.push(Diag::warning("W0570", msg, span).path(j.part.clone()).fix(fix));
            model.notes.push(crate::Note::new("N0300", format!("motion: {}: see W0570", j.describe())));
        }
    }
    (checked, snapped)
}

/// A body's coarse mesh for rays, and sample points just inside it: a few per triangle,
/// nudged in from the surface so rays from them do not graze the faces they lie on.
/// A straight pull along x, y or z that takes `a` off `b` past nothing thicker than a snap's
/// catch: the direction and how deep the catch is (`catch_depth`).
/// A snap: the push off, the catch's depth, a point inside the catch (where `b` is, and `a`
/// once moved by the offset given) and the axis across the push it reaches along.
#[derive(Clone)]
struct PushSnap {
    d: Vec3,
    depth: f64,
    at: Vec3,
    offset: Vec3,
    across: Vec3,
}

fn push_snap(a: &Body, b: &Body, ba: (Vec3, Vec3), bb: (Vec3, Vec3)) -> Option<PushSnap> {
    let dirs = [v3(0.0, 0.0, 1.0), v3(0.0, 0.0, -1.0), v3(1.0, 0.0, 0.0), v3(-1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, -1.0, 0.0)];
    let mut best: Option<PushSnap> = None;
    'dir: for d in dirs {
        let k = if d.x != 0.0 { 0 } else if d.y != 0.0 { 1 } else { 2 };
        let len = if d[k] > 0.0 { bb.1[k] - ba.0[k] } else { ba.1[k] - bb.0[k] } + 0.1;
        if len <= 0.0 {
            continue;
        }
        let n = ((len / 0.5).ceil() as usize).clamp(1, 40);
        let step = len / n as f64;
        let mut deepest: f64 = 0.0;
        let mut here: Option<(Vec3, Vec3, Vec3)> = None;
        for i in 1..=n {
            let moved = a.placed(&Frame { origin: d * (step * i as f64), ..Frame::WORLD });
            if let Some(common) = (|| {
                let c = boolean(&moved, b, BoolOp::Intersect).ok()?;
                (mass_props(&c).volume > 1e-2).then_some(c)
            })() {
                let (t, at, across) = catch_at(&common, d, PUSH_SNAP_DEPTH);
                if t > deepest {
                    deepest = t;
                    here = Some((at, d * (step * i as f64), across));
                }
                if deepest > PUSH_SNAP_DEPTH {
                    continue 'dir;
                }
            }
        }
        if let Some((at, offset, across)) = here
            && deepest > 0.0
            && best.as_ref().is_none_or(|bs| deepest < bs.depth)
        {
            best = Some(PushSnap { d, depth: deepest, at, offset, across });
        }
    }
    best
}

/// How hard bending past a catch strains the part that gives: at the catch, the wall's
/// thickness `t` across the push and how far it runs on along the push, thin, before it
/// joins thicker material (its free length `l`); a cantilever bent `depth` at its end strains
/// about 1.5 t depth / l². Of the two parts, the one that gives more. (thickness, length,
/// strain, which part: 0 for `a`, 1 for `b`.)
fn snap_strain(a: &Body, b: &Body, s: &PushSnap) -> Option<(f64, f64, f64, usize)> {
    // The solid run through `q` along `e` in `body`: (back, forward) distances to its faces.
    let run = |body: &mut ploceus_kernel::Rays, q: Vec3, e: Vec3| -> Option<(f64, f64)> {
        let mut hits = |dir: Vec3| body.hits(q, dir).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-6).collect::<Vec<f64>>();
        let (f, k) = (hits(e), hits(-e));
        if f.len() % 2 == 0 || k.len() % 2 == 0 {
            return None;
        }
        Some((k.iter().copied().fold(f64::INFINITY, f64::min), f.iter().copied().fold(f64::INFINITY, f64::min)))
    };
    let mut best: Option<(f64, f64, f64, usize)> = None;
    for (which, body, p) in [(0, a, s.at - s.offset), (1, b, s.at)] {
        let mut body = ploceus_kernel::Rays::new(body);
        let Some((back, fwd)) = run(&mut body, p, s.across) else { continue };
        let t = back + fwd;
        // Along the wall's middle, both ways along the push: where it thickens (held there)
        // or ends (its free tip).
        let mid = p + s.across * (0.5 * (fwd - back));
        let step = 0.25;
        let mut held: Option<f64> = None;
        let mut reach = [0.0f64; 2];
        for (k, dir) in [s.d, -s.d].into_iter().enumerate() {
            for i in 1..=200 {
                let x = step * i as f64;
                match run(&mut body, mid + dir * x, s.across) {
                    Some((bk, fw)) if bk + fw > 2.0 * t => {
                        held = Some(held.map_or(x, |h: f64| h.min(x)));
                        break;
                    }
                    Some(_) => reach[k] = x,
                    None => break,
                }
            }
        }
        let l = held.unwrap_or(reach[0] + reach[1]).max(0.5);
        let strain = 1.5 * t * s.depth / (l * l);
        if best.is_none_or(|bs| strain < bs.2) {
            best = Some((t, l, strain, which));
        }
    }
    best
}

/// How far a catch reaches sideways to a push along `d`: the shared solid's thickness across
/// the push, measured from points just inside its faces along the two axes square to `d`
/// (the shorter of the two at each point, the most of those over the points): a ridge all
/// round a lid is as deep as the ridge, a hook as deep as it reaches past the wall.
/// Stops once past `limit` (then too deep to bend past: no snap), so a big overlap costs little.
fn catch_depth(common: &Body, d: Vec3, limit: f64) -> f64 {
    catch_at(common, d, limit).0
}

/// `catch_depth`, with where it is deepest: a point inside the catch and the axis across the
/// push it reaches along.
fn catch_at(common: &Body, d: Vec3, limit: f64) -> (f64, Vec3, Vec3) {
    let m = ploceus_kernel::tessellate(common, &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.4 });
    let axes: Vec<Vec3> = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().filter(|e| e.dot(d).abs() < 0.5).collect();
    // Through a point inside the shared solid: from it to the faces on either side. A point
    // that came out outside (near the rim of a thin piece) is skipped: its rays would measure
    // across to another piece.
    let mut rays = ploceus_kernel::Rays::new(common);
    let mut chord = |p: Vec3, e: Vec3| -> f64 {
        let mut hits = |dir: Vec3| rays.hits(p, dir).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-6).collect::<Vec<f64>>();
        let (fwd, back) = (hits(e), hits(-e));
        if fwd.len() % 2 == 0 || back.len() % 2 == 0 {
            return f64::INFINITY;
        }
        fwd.iter().copied().fold(f64::INFINITY, f64::min) + back.iter().copied().fold(f64::INFINITY, f64::min)
    };
    let mut depth: f64 = 0.0;
    let (mut at, mut across) = (Vec3::ZERO, axes.first().copied().unwrap_or(Vec3::X));
    let mut unsure: Option<(f64, Vec3, Vec3)> = None;
    let stride = (m.triangles.len() / 120).max(1);
    for t in m.triangles.iter().step_by(stride) {
        let [a, b, c] = t.map(|i| m.positions[i as usize]);
        let n = (b - a).cross(c - a);
        if n.length() < 1e-12 {
            continue;
        }
        let p = (a + b + c) / 3.0 - n.normalized() * 0.01;
        let chords: Vec<(f64, Vec3)> = axes.iter().map(|&e| (chord(p, e), e)).collect();
        let Some(&(local, e)) = chords.iter().min_by(|x, y| x.0.total_cmp(&y.0)) else { continue };
        // One way across lost (a ray along an edge): the other alone would call a shallow catch
        // as deep as it is wide.
        if local.is_finite() && chords.iter().any(|c| c.0.is_infinite()) {
            if unsure.is_none_or(|u| local < u.0) {
                unsure = Some((local, p, e));
            }
            continue;
        }
        if local.is_finite() && local > depth {
            (depth, at, across) = (local, p, e);
            if depth > limit {
                return (depth, at, across);
            }
        }
    }
    if depth == 0.0
        && let Some(u) = unsure
    {
        return u;
    }
    (depth, at, across)
}

/// Turns a part so its `side` (`-y`, …) faces down onto the bed.
fn on_bed(side: &str) -> ploceus_geom::Frame {
    let (x, y, z) = match side {
        "+z" => (Vec3::X, -Vec3::Y, -Vec3::Z),
        "-y" => (Vec3::X, Vec3::Z, -Vec3::Y),
        "+y" => (Vec3::X, -Vec3::Z, Vec3::Y),
        "-x" => (Vec3::Z, Vec3::Y, -Vec3::X),
        "+x" => (-Vec3::Z, Vec3::Y, Vec3::X),
        _ => (Vec3::X, Vec3::Y, Vec3::Z),
    };
    ploceus_geom::Frame { origin: Vec3::ZERO, x, y, z }
}

/// What fails when parts are printed together, assembled, as modelled with z up and the
/// lowest point on the bed: underside that lies flat (within 40 degrees of level, so a 45-degree slope prints) over another
/// of the parts across less than 1 mm fuses to it; underside with nothing under it at all
/// (neither part, down to the bed) prints on air.
fn in_place_faults(parts: &[(&String, &Body)], bed: f64) -> Vec<String> {
    let mut out = Vec::new();
    for (k, (name, body)) in parts.iter().enumerate() {
        let m = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol: 0.1, max_angle: 0.4 });
        let (mut fused, mut gap, mut air) = (0.0, f64::INFINITY, 0.0);
        let mut fused_on = Vec::new();
        // Small round faces (a pin and the bore round it, up to 6 mm radius) print as short
        // arcs that bridge: only flat and gently curved underside counts.
        let small_round = |f: ploceus_kernel::FaceId| match body.surface_of(f) {
            ploceus_geom::Surface::Cylinder { radius, .. } | ploceus_geom::Surface::Sphere { radius, .. } => *radius <= 6.0,
            _ => false,
        };
        for (ti, t) in m.triangles.iter().enumerate() {
            let round = small_round(m.tri_face[ti]);
            let [p, q, r] = t.map(|i| m.positions[i as usize]);
            let n = (q - p).cross(r - p);
            let area = n.length() / 2.0;
            if area < 1e-9 || n.z / (2.0 * area) > -(40.0f64).to_radians().dcos() {
                continue;
            }
            let g = (p + q + r) / 3.0;
            if g.z < bed + 0.2 {
                continue;
            }
            // A facet's centre lies up to the mesh's sag inside a curved face: its own surface
            // just below is that, not more of the part.
            let o = g - v3(0.0, 0.0, 0.01);
            let first = parts.iter().enumerate().filter_map(|(w, (_, b))| ploceus_kernel::ray_hits(b, o, v3(0.0, 0.0, -1.0)).into_iter().map(|(t, _)| t).filter(|t| *t > if w == k { 0.15 } else { 1e-6 }).fold(None, |a: Option<f64>, t| Some(a.map_or(t, |a| a.min(t)))).map(|t| (t, w))).min_by(|a, b| a.0.total_cmp(&b.0));
            match first {
                Some((t, w)) if w != k && t < 1.0 && !round => {
                    fused += area;
                    gap = gap.min(t);
                    if !fused_on.contains(&w) {
                        fused_on.push(w);
                    }
                }
                // Nothing under it, or the other part too far down to hold it up.
                None if g.z - bed > 1.0 => air += area,
                Some((t, w)) if w != k && t >= 1.0 => air += area,
                _ => {}
            }
        }
        if fused >= 2.0 {
            let on: Vec<String> = fused_on.iter().map(|&w| format!("`{}`", parts[w].0)).collect();
            out.push(format!("{} mm² of `{name}`'s underside lies flat over {} across {} mm and fuses to it", trim(fused.round()), on.join(" and "), trim(r2(gap + 0.01))));
        }
        // A part standing on the bed prints its own overhangs as any part does (the slicer's
        // job); one held off it by the other part prints on air where nothing is under it.
        let lift = body.bounds().map_or(0.0, |b| b.0.z) - bed;
        if air >= 2.0 && lift > 0.1 {
            out.push(format!("`{name}` starts {} mm above the bed, with {} mm² of its underside over air (nothing within 1 mm under it): it prints on air", trim(r2(lift)), trim(air.round())));
        }
    }
    out
}

fn samples(b: &Body, chord_tol: f64) -> (crate::checks::Bvh, Vec<Vec3>) {
    let m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol, max_angle: 0.3 });
    let mut out = Vec::new();
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| m.positions[i as usize]);
        let n = (b - a).cross(c - a);
        let len = n.length();
        if len < 1e-12 {
            continue;
        }
        let inward = -n / len * 0.02;
        let g = (a + b + c) / 3.0;
        for p in [g, (g + a) / 2.0, (g + b) / 2.0, (g + c) / 2.0] {
            out.push(p + inward);
        }
    }
    (crate::checks::Bvh::new(m), out)
}

/// The chord error of the meshes a close fit is asked of: half of how far inside a part its
/// samples are taken, so parts that do not overlap never seem to block each other.
const FIT_CHORD: f64 = 0.01;

/// Does `a` moving along `d` run into `b`? Points of `a` cast forward onto `b`'s mesh, points
/// of `b` cast backward onto `a`'s (vertex-ray blocking test on samples of both surfaces).
fn blocked(a: &crate::checks::Bvh, sa: &[Vec3], b: &crate::checks::Bvh, sb: &[Vec3], d: Vec3, ba: (Vec3, Vec3), bb: (Vec3, Vec3)) -> bool {
    let tol = 0.05;
    // Only points whose sweep can reach the other's box.
    let ahead = |p: Vec3, dir: Vec3, (lo, hi): (Vec3, Vec3)| -> bool {
        (0..3).all(|k| {
            let (pk, dk, l, h) = (p[k], dir[k], lo[k] - 1e-6, hi[k] + 1e-6);
            if dk.abs() < 0.5 { pk >= l && pk <= h } else if dk > 0.0 { pk <= h } else { pk >= l }
        })
    };
    sa.iter().any(|&p| ahead(p, d, bb) && b.first_hit(p, d, tol).is_some()) || sb.iter().any(|&p| ahead(p, -d, ba) && a.first_hit(p, -d, tol).is_some())
}

/// Parts that sit together but cannot be pulled apart in any straight line along x, y or z:
/// printed separately they cannot be put together (a pin fused inside a closed bore, a lid
/// trapped under a lip). Printed in place, every gap between them must print open.
pub(crate) fn locked(ev: &mut Ev, file: &File, snapped: &[(String, String)]) -> Vec<crate::Note> {
    let mut notes: Vec<crate::Note> = Vec::new();
    let spans: Vec<Span> = file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p.name.span) } else { None }).collect();
    // `print: -y`: the side each part lies on, on the bed (`-z`, as modelled, by default).
    let sides: Vec<String> = file
        .items
        .iter()
        .filter_map(|i| if let Item::Part(p) = i { Some(p.modifiers.iter().find(|(k, _)| k.name == "print").and_then(|(_, v)| v.as_ref()).map_or("-z".to_string(), |v| v.name.clone())) } else { None })
        .collect();
    let n = ev.parts.len().min(spans.len());
    // Each part's mesh and points, made when a pair not looked at before needs them.
    let made: Vec<std::cell::OnceCell<(crate::checks::Bvh, Vec<Vec3>)>> = (0..n).map(|_| Default::default()).collect();
    let dirs = [v3(1.0, 0.0, 0.0), v3(-1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, -1.0, 0.0), v3(0.0, 0.0, 1.0), v3(0.0, 0.0, -1.0)];
    for i in 0..n {
        for j in i + 1..n {
            if ev.parts[i].reference && ev.parts[j].reference {
                continue;
            }
            let (Some(a), Some(b)) = (&ev.parts[i].body, &ev.parts[j].body) else { continue };
            let (Some(ba), Some(bb)) = (ev.parts.bounds(i), ev.parts.bounds(j)) else { continue };
            // Only parts whose boxes meet (one inside, around or against the other).
            let gap = (0..3).map(|k| (ba.0[k] - bb.1[k]).max(bb.0[k] - ba.1[k])).fold(f64::MIN, f64::max);
            if gap > 0.5 {
                continue;
            }
            // A lid screwed onto a jar comes off by unscrewing; one that snaps shut comes off by
            // its joint, bending past the catch.
            if crate::checks::screwed(ev, i, j) {
                continue;
            }
            if snapped.iter().any(|(p, q)| (*p == ev.parts[i].name && *q == ev.parts[j].name) || (*q == ev.parts[i].name && *p == ev.parts[j].name)) {
                continue;
            }
            let (na, nb) = (ev.parts[i].name.clone(), ev.parts[j].name.clone());
            // Overlapping parts are reported already (W0520).
            if told_as_teeth(ev, &na, &nb) || ev.diags.iter().any(|g| g.code == "W0520" && g.message.contains(&format!("`{na}`")) && g.message.contains(&format!("`{nb}`"))) {
                continue;
            }
            let meshed = || (made[i].get_or_init(|| samples(a, 0.05)), made[j].get_or_init(|| samples(b, 0.05)));
            // Straight out along x, y or z, or along the axes of either part's features (a phone
            // leaning in a slot cut tilted comes out along the slot).
            let own = |k: usize| -> Vec<Vec3> {
                ev.parts[k].feats.iter().filter_map(|f| f.instances.first()).flat_map(|i| {
                    let f = i.frame;
                    [f.x, -f.x, f.y, -f.y, f.z, -f.z]
                }).collect()
            };
            let mut tries: Vec<Vec3> = dirs.to_vec();
            for d in own(i).into_iter().chain(own(j)) {
                if d.length() > 1e-9 && !tries.iter().any(|t| t.dot(d.normalized()) > 1.0 - 1e-6) {
                    tries.push(d.normalized());
                }
            }
            // Every question about the two asks it of their bodies alone (and the ways tried).
            let ask = |what: &str| {
                let mut h = Fp::new(what);
                h.key(ev.parts.body(i)).key(ev.parts.body(j)).int(tries.len());
                tries.iter().for_each(|d| {
                    h.of(d);
                });
                h.end()
            };
            let free = crate::cache::memo(
                || ask("free"),
                || {
                    let ((ta, sa), (tb, sb)) = meshed();
                    if tries.iter().any(|&d| !blocked(ta, sa, tb, sb, d, ba, bb)) {
                        return true;
                    }
                    // A close fit (a bearing 0.01 mm loose on its shaft): meshes this coarse cut
                    // further into it than the parts are apart. Asked again of meshes whose
                    // chords stay nearer the surface than the points taken inside it.
                    let ((ta, sa), (tb, sb)) = (samples(a, FIT_CHORD), samples(b, FIT_CHORD));
                    tries.iter().any(|&d| !blocked(&ta, &sa, &tb, &sb, d, ba, bb))
                },
            );
            if free {
                continue;
            }
            // Two straight moves: slid along, then out (or, going in, dropped, then slid).
            let reach = (ba.1 - ba.0).length() + (bb.1 - bb.0).length();
            let two = crate::cache::memo(
                || ask("two moves"),
                || {
                    let ((ta, sa), (tb, sb)) = meshed();
                    crate::removal::two_step(tb, sb, ta, sa, &tries, reach)
                },
            );
            if let Some((d1, t, d2)) = two {
                notes.push(crate::Note::new("N0655", format!(
                    "comes apart: `{nb}` comes off `{na}` in two moves: {} {} mm, then {} (it goes on the other way round: {}, then {} {} mm)",
                    crate::checks::heading(d1), trim((t * 10.0).round() / 10.0), crate::checks::heading(d2), crate::checks::heading(-d2), crate::checks::heading(-d1), trim((t * 10.0).round() / 10.0)
                )));
                continue;
            }
            // Pushed off in a straight line past only a thin catch (a cover's ridge in a
            // groove): a snap fit, which comes apart by bending.
            if let Some((snap, strain)) = crate::cache::memo(|| ask("push past a catch"), || push_snap(a, b, ba, bb).map(|s| (s.clone(), snap_strain(a, b, &s)))) {
                let (d, depth) = (snap.d, snap.depth);
                // How hard that bend is, on the part that gives more.
                let bend = strain.map_or(String::new(), |(t, l, e, k)| {
                    format!(
                        "; the likelier part to give, `{}`, is {} mm thick there and runs {} mm along the push before it joins thicker material: bending it {} mm strains it about {}% (printed PLA and PETG take 2 to 5% each time; thinner or longer bends easier: strain goes with thickness over length squared)",
                        if k == 0 { &na } else { &nb }, trim(r1(t)), trim(r1(l)), trim(r2(depth)), trim((e * 100.0).round())
                    )
                });
                notes.push(crate::Note::new("N0301", format!(
                    "snaps: `{nb}` comes off `{na}` {} past a catch {} mm deep: something must bend that far each time it goes on and comes off (see Snap fits in ploceus-assembly: a 30 to 45 degree lead-in where they meet, an arm long enough to bend that far){bend}",
                    crate::checks::heading(-d), trim(r2(depth))
                )));
                if let Some((t, l, e, k)) = strain
                    && e > SNAP_STRAIN_MAX
                {
                    let (who, span) = if k == 0 { (&na, spans[i]) } else { (&nb, spans[j]) };
                    ev.diags.push(
                        Diag::warning(
                            "W0585",
                            format!(
                                "`{nb}` snaps onto `{na}` past a {} mm catch, but `{who}` is too stiff to bend that far: it is {} mm thick there with {} mm free to bend, so it strains about {}% (printed plastic cracks or will not go on past about 5%)",
                                trim(r2(depth)), trim(r1(t)), trim(r1(l)), trim((e * 100.0).round())
                            ),
                            span,
                        )
                        .fix(format!(
                            "make what bends thinner and longer (strain goes with thickness / length²: about {} mm thick over {} mm free gives under 4% for this catch), split it with a slot so a tongue flexes on its own, or make the catch shallower",
                            trim(r1((0.04 * l * l / (1.5 * depth)).min(t))), trim(r1(l))
                        )),
                    );
                }
                continue;
            }
            let (lo, hi) = ((0..3).map(|k| ba.0[k].max(bb.0[k])).collect::<Vec<_>>(), (0..3).map(|k| ba.1[k].min(bb.1[k])).collect::<Vec<_>>());
            // Locked parts can only be printed together, assembled: say what of that print
            // fails as modelled (z up, the lowest point of the pair on the bed).
            let bought = [i, j].into_iter().find(|&k| ev.parts[k].reference).map(|k| ev.parts[k].name.clone());
            let side = sides.get(i).cloned().unwrap_or_else(|| "-z".into());
            let other_side = sides.get(j).cloned().unwrap_or_else(|| "-z".into());
            let mut faults = if bought.is_some() {
                Vec::new()
            } else if side != other_side {
                vec![format!("printed together they lie the same way, but `{na}` says `print: {side}` and `{nb}` `print: {other_side}`")]
            } else {
                // Turned so the side named lies down, then the pair's lowest point is the bed.
                let f = on_bed(&side);
                crate::cache::memo(
                    || Fp::new("print in place").key(ask("")).str(&side).str(&na).str(&nb).end(),
                    || {
                        let (pa, pb) = (a.placed(&f), b.placed(&f));
                        let bed = pa.bounds().map_or(0.0, |x| x.0.z).min(pb.bounds().map_or(0.0, |x| x.0.z));
                        in_place_faults(&[(&na, &pa), (&nb, &pb)], bed)
                    },
                )
            };
            let printed = if side == "-z" { String::new() } else { format!(" (printed on its {side} side)") };
            // Printed together, every gap must print open.
            let mut closest = f64::INFINITY;
            if bought.is_none() {
                let m;
                (closest, m) = crate::cache::memo(
                    || ask("how close"),
                    || {
                        let params = ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.25 };
                        let (ma, mb) = (ploceus_kernel::tessellate(a, &params), ploceus_kernel::tessellate(b, &params));
                        let mut touch = Vec::new();
                        let (d1, m1) = crate::nearest(&ma, &mb, 2.0, &mut touch);
                        let (d2, m2) = crate::nearest(&mb, &ma, 2.0, &mut touch);
                        let (d, m) = if d1 <= d2 { (d1, m1) } else { (d2, m2) };
                        (crate::exact_gap(a, &ma, b, &mb, m, d), m)
                    },
                );
                if closest < 0.3 - 1e-6 {
                    faults.insert(0, format!("they come within {} mm of each other near ({}, {}, {}), and under 0.3 mm the gap fuses", trim(r2(closest)), trim(r2(m.x)), trim(r2(m.y)), trim(r2(m.z))));
                }
            }
            if bought.is_none() && faults.is_empty() {
                notes.push(crate::Note::new("N0302", format!(
                    "print in place: `{nb}` and `{na}` interlock (around x {}..{}, y {}..{}, z {}..{}) and print together, already assembled{printed}: they are {} mm apart at the closest, each stands on the bed or on the other, and nothing flat lies over a thin gap. Printed as separate parts they could not be put together",
                    trim(r2(lo[0])), trim(r2(hi[0])), trim(r2(lo[1])), trim(r2(hi[1])), trim(r2(lo[2])), trim(r2(hi[2])),
                    if closest.is_finite() { trim(r2(closest)) } else { "over 2".into() }
                )));
                continue;
            }
            // What stops it: the way out it gets furthest along, and the features it meets there.
            let mover = if bought.as_deref() == Some(na.as_str()) { (a, b, &na, &nb) } else { (b, a, &nb, &na) };
            let say = |(d, t, common): (Vec3, f64, Body)| {
                format!(" Moved {} it stops after {} mm: {}.", crate::checks::heading(d), trim(r2(t)), contacts(&common, &mover.0.placed(&Frame { origin: d * t, ..Frame::WORLD }), mover.1, mover.2, mover.3))
            };
            let stop = crate::cache::memo(
                || Fp::new("what stops it").key(ask("")).str(mover.2).str(mover.3).int(bought.is_some() as usize).int((mover.2 == &na) as usize).end(),
                || {
                    let best = first_block(mover.0, mover.1, &tries);
                    // A bought part is put in from above, so say what stops it lifting out too.
                    let up = if bought.is_some() && best.as_ref().is_some_and(|b| b.0.z < 0.99) { first_block(mover.0, mover.1, &[Vec3::Z]) } else { None };
                    format!("{}{}", up.map(say).unwrap_or_default(), best.map(say).unwrap_or_default())
                },
            );
            let tail = if let Some(r) = &bought {
                // A bought part is not printed: it has to go in or on, so this is a fit problem.
                format!("`{r}` cannot be put in place or taken out as modelled.{stop}")
            } else {
                format!("They can only be printed together, already assembled, and as modelled{printed} that print fails: {}.{stop}", faults.join("; "))
            };
            ev.diags.push(
                Diag::warning(
                    "W0577",
                    format!(
                        "`{nb}` and `{na}` are locked together: neither comes off the other in a straight line along x, y or z (they interlock around x {}..{}, y {}..{}, z {}..{}). {tail}",
                        trim(r2(lo[0])), trim(r2(hi[0])), trim(r2(lo[1])), trim(r2(hi[1])), trim(r2(lo[2])), trim(r2(hi[2]))
                    ),
                    spans[j],
                )
                .fix(if bought.is_some() {
                    "make a way in where it stops: open the cut it sits in toward the side it comes out of (a notch open to the edge instead of a closed window), or split the part that holds it, with a lid".to_string()
                } else {
                    "make a way in where it stops: a separate pin pushed in from the end, an open-sided (C-shaped) knuckle that snaps on, or a lip it slides past; or, if they are printed together already assembled (print in place), keep every gap between them at least 0.3 mm, stand every part on the bed (z = 0) or on another's faces sloped 45 degrees or more, and never across a flat gap (a flat face over a 0.3 mm gap fuses as it prints). If they print better lying on another side, say so on both parts: `print: -y`".to_string()
                }),
            );
        }
    }
    notes
}
