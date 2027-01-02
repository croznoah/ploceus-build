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
use crate::{Ev, Fail, Model, PartModel};
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::{BoolOp, Body, boolean, mass_props};
use ploceus_lang::ast::{ExprKind, File, Item, Statement};
use ploceus_lang::units::{Dim, trim};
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
    /// The part it is written `on` where that stands still: for what that carries.
    pub on: Option<String>,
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
        let own = if j.kind == JointKind::Ball { ball_turn(j, values) } else { None };
        acc = acc.compose(&own.unwrap_or_else(|| j.pose(v)));
    }
    acc
}

/// A ball on a closed loop turns every way at once, which its one value does not say: the turn
/// (about its point, against the part it is on) goes beside it in a pose as three more values,
/// degrees about x, y and z, under these names.
pub(crate) fn turn_names(part: &str) -> [String; 3] {
    ["x", "y", "z"].map(|a| format!("{part}{TURN}{a}"))
}
const TURN: &str = ".turn.";

/// Whether a value of a pose is one of [`turn_names`]', not a joint's own.
pub fn is_turn(name: &str) -> bool {
    name.contains(TURN)
}

fn ball_turn(j: &Joint, values: &std::collections::HashMap<&str, f64>) -> Option<Frame> {
    let [x, y, z] = turn_names(&j.part);
    let r = Vec3 { x: *values.get(x.as_str())?, y: *values.get(y.as_str())?, z: *values.get(z.as_str())? };
    let q = ploceus_sim::dynamics::math::Quat::from_rotvec(r * (std::f64::consts::PI / 180.0));
    Some(Frame { origin: j.point - q.rotate(j.point), x: q.rotate(Vec3::X), y: q.rotate(Vec3::Y), z: q.rotate(Vec3::Z) })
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
    /// How far it goes in one turn of what it follows, for one that follows in steps.
    pub fn steps(&self) -> Option<f64> {
        let t = self.cam.as_ref()?;
        crate::kin::goes_on(t)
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
    let mut still: Vec<usize> = Vec::new();
    let mut cycles: Vec<Vec<String>> = Vec::new();
    for (i, j) in out.iter().enumerate() {
        let Some(p) = &j.parent else { continue };
        if !tree[i] {
            continue;
        }
        if !joint_names.contains(p) {
            // On a part that stands still: the frame, as without `on`.
            if ev.parts.iter().any(|x| x.name == *p) {
                still.push(i);
            } else {
                let d = err("E0570", format!("no part `{p}` for `{}` to turn or slide on", j.part), j.span)
                    .path(j.part.clone())
                    .fix(format!("name a moving part after `on`, or drop `on {p}`: `{}` then turns on the frame", j.part));
                bad.push((i, d));
            }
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
        still.push(i);
    }
    still.into_iter().for_each(|i| out[i].on = out[i].parent.take());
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
    // Ways and points written out are those of the file they are in, which may have been placed.
    let here = ev.here;
    let way = |d: Vec3| here.map_or(d, |f| f.dir_to_world(d));
    let mut kind = None;
    let mut axis: Option<Vec3> = None;
    let mut point: Option<Vec3> = None;
    let mut range: Option<(f64, f64)> = None;
    // The unit its ends were given in, if any.
    let mut range_in: Option<(Dim, Span)> = None;
    let mut follows: Option<(String, f64)> = None;
    let mut explicit_ratio: Option<(f64, Span)> = None;
    let mut steps: Option<(Vec<(f64, f64)>, Span)> = None;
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
                        Value::Dir(d) => axis = Some(way(dir_vec(&d))),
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
                    Value::Dir(d) => axis = Some(way(dir_vec(&d))),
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
                        axis = Some(way(v.normalized()));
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
                        let p = v3(g("x"), g("y"), g("z"));
                        here.map_or(p, |f| f.to_world(p))
                    }
                    other => return Err(err("E0573", format!("`at` takes the point the axis goes through, like {{y: 30, z: 40}}, got {}", other.describe()), s)),
                });
            }
            "range" => {
                let (v, s) = val(ev, c)?;
                let nums: Vec<f64> = match &v {
                    // (An angle is kept in radians; a hinge's range is in degrees.)
                    Value::List(xs) => {
                        range_in = xs.iter().filter_map(|x| if let Value::Num(_, Some(d)) = x { Some(*d) } else { None }).find(|d| !d.is_none()).map(|d| (d, s));
                        xs.iter().filter_map(|x| if let Value::Num(n, d) = x { Some(if *d == Some(Dim::ANGLE) { (n.to_degrees() * 1e9).round() / 1e9 } else { *n }) } else { None }).collect()
                    }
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
                let Value::Num(k, d) = v else {
                    return Err(err("E0575", format!("`ratio` takes a plain number like -0.5 or 2, got {}", v.describe()), s));
                };
                if let Some(d) = d.filter(|d| !d.is_none()) {
                    return Err(err("E0575", format!("`ratio` takes a plain number like -0.5 or 2, got {}", Value::Num(k, Some(d)).describe()), s).fix("mm for each mm, or degrees for each degree, or mm for each degree (`ratio 2 / 360` for a screw of 2 mm lead): the number alone, without a unit"));
                }
                explicit_ratio = Some((k, s));
            }
            // `follows crank steps [[0, 0], [135, 0], [225, 90], [360, 90]]`: where it is at each
            // angle of the crank over one turn, straight in between.
            "steps" => {
                let (v, s) = val(ev, c)?;
                let eg = "e.g. `wheel hinge +z at {…} follows crank steps [[0, 0], [135, 0], [225, 90], [360, 90]]`: [the crank's angle, the wheel's], in order over one turn of the crank; the next turn goes on from where the last left it";
                let num = |x: &Value| match x {
                    Value::Num(n, Some(d)) if *d == Dim::ANGLE => Some((n.to_degrees() * 1e9).round() / 1e9),
                    Value::Num(n, _) => Some(*n),
                    _ => None,
                };
                let pairs: Option<Vec<(f64, f64)>> = match &v {
                    Value::List(xs) => xs.iter().map(|x| match x {
                        Value::List(p) if p.len() == 2 => num(&p[0]).zip(num(&p[1])),
                        _ => None,
                    }).collect(),
                    Value::LocalPoints(ps) => Some(ps.iter().map(|p| (p.x, p.y)).collect()),
                    _ => None,
                };
                let Some(mut t) = pairs.filter(|t| t.len() >= 2) else {
                    return Err(err("E0575", format!("`steps` takes pairs of numbers, got {}", v.describe()), s).fix(eg));
                };
                if let Some(w) = t.windows(2).find(|w| w[1].0 <= w[0].0) {
                    let (a, b) = (trim(w[0].0), trim(w[1].0));
                    let how = if w[0].0 == w[1].0 { format!("{a} is there twice, at [{a}, {}] and [{b}, {}]: a step takes a degree or more, `[{a}, …], [{}, …]`", trim(w[0].1), trim(w[1].1), trim(w[1].0 + 1.0)) } else { format!("{b} comes after {a}") };
                    return Err(err("E0575", format!("the first numbers of `steps` are angles that only go up: {how}"), s).fix(eg));
                }
                if t[0].0 < 0.0 || t[t.len() - 1].0 > 360.0 + 1e-9 {
                    return Err(err("E0575", "the first numbers of `steps` go up from 0 to 360 at most: they are angles over one turn of the part it follows", s).fix(format!("{eg}. After a part that slides there is no turn to go by: let a crank or a gear drive both, or use `follows <part> ratio …` where the motion is steady")));
                }
                // It stays as it is before the first and after the last.
                if t[0].0 > 0.0 {
                    t.insert(0, (0.0, t[0].1));
                }
                if t[t.len() - 1].0 < 360.0 - 1e-9 {
                    t.push((360.0, t[t.len() - 1].1));
                }
                steps = Some((t, s));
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
    if let Some((t, s)) = &steps {
        match &mut follows {
            Some((_, r)) if explicit_ratio.is_none() => *r = (t[t.len() - 1].1 - t[0].1) / 360.0,
            Some(_) => return Err(err("E0575", "`steps` and `ratio` both say how it follows", *s).fix("keep one: `ratio` for a steady motion, `steps` for one that stops and goes")),
            None => return Err(err("E0575", "`steps` needs `follows <part>` on the same line", *s).fix(format!("e.g. `{part} hinge +z at {{…}} follows crank steps [[0, 0], [135, 0], [225, 90], [360, 90]]`"))),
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
    if let Some((d, s)) = range_in {
        let (want, unit) = if kind == JointKind::Slide { (Dim::LENGTH, "mm") } else { (Dim::ANGLE, "degrees") };
        if !d.same_kind(want) {
            return Err(err("E0574", format!("the range of this joint is in {unit}, got {d}"), s).fix("e.g. `range [0, 110]` (degrees for a hinge or a screw, mm for a slide)"));
        }
    }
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
    Ok(Joint { part, kind, axis, point, range, label: st.label.clone(), carries: Vec::new(), follows, parent, on: None, lead, cam: steps.map(|s| s.0), coupling, endless, stops, roller, tilt: None, cone: None, span: st.span })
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

/// What two bodies whose meshes meet share: its volume, its centre and itself; an error where the
/// kernel could not tell.
fn shared(a: &Body, b: &Body) -> Result<Option<(f64, Vec3, Body)>, ()> {
    let common = match boolean(a, b, BoolOp::Intersect) {
        Ok(common) => common,
        Err(e) if e.is(ploceus_kernel::FaultKind::Empty) => return Ok(None),
        Err(_) => return Err(()),
    };
    let mp = mass_props(&common);
    Ok((mp.volume > 1e-2).then_some((mp.volume, mp.centroid, common)))
}

/// Whether two bodies share more than `least` mm³: measured where the kernel cannot tell.
fn shares_over(a: &Body, b: &Body, least: f64) -> bool {
    match shared(a, b) {
        Ok(s) => s.is_some_and(|s| s.0 > least),
        Err(()) => {
            let mesh = |x: &Body| crate::checks::Bvh::new(ploceus_kernel::tessellate(x, &ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.3 }));
            crate::mech::measured((a, &mesh(a), &Frame::WORLD), (b, &mesh(b), &Frame::WORLD)).is_some_and(|m| m.volume > least)
        }
    }
}

/// What two bodies whose meshes meet share, as `overlap`, with how deep the catch is across the
/// motion there (`catch_depth`); an error where the kernel could not tell.
#[allow(clippy::type_complexity)]
fn overlap_moving(a: &Body, b: &Body, j: &Joint) -> Result<Option<(f64, Vec3, f64, Body)>, ()> {
    let Some((vol, c, common)) = shared(a, b)? else { return Ok(None) };
    let d = match j.kind {
        JointKind::Slide => j.axis,
        JointKind::Hinge => j.axis.cross(c - j.point),
        JointKind::Screw => j.axis.cross(c - j.point) + j.axis * (j.lead / std::f64::consts::TAU),
        JointKind::Ball if j.cone.is_some() => j.axis.cross(c - j.point),
        JointKind::Ball => j.tilt.unwrap_or(j.axis).cross(c - j.point),
    };
    let depth = if d.length() < 1e-9 { f64::INFINITY } else { catch_depth(&common, d.normalized(), SNAP_DEPTH) };
    Ok(Some((vol, c, depth, common)))
}

/// A run of steps of a sweep where two parts overlap: first and last step, the worst shared
/// volume, its centre, the deepest catch along the run, and where they meet at the worst.
type Run = (usize, usize, f64, Vec3, f64, String);

/// A part's body, or a part with those it carries: its key, its mesh and (of several) the one
/// solid they join to, each made when first asked for. A sweep whose answer is known from an
/// earlier build needs no mesh, and the joined solid, slow to make and to ask, only one in which
/// two pairs of parts overlap at once.
struct Solid<'a> {
    own: &'a Body,
    /// The part and all it carries; empty for a part alone.
    group: Vec<&'a Solid<'a>>,
    key: std::sync::OnceLock<Key>,
    joined: std::sync::OnceLock<Joined>,
    bvh: std::sync::OnceLock<std::sync::Arc<crate::checks::Bvh>>,
    core: std::sync::OnceLock<crate::checks::Bvh>,
}

/// Parts joined into one; `None` when nothing joined.
type Joined = std::sync::Arc<Option<Body>>;

impl<'a> Solid<'a> {
    fn new(own: &'a Body) -> Solid<'a> {
        Solid { own, group: Vec::new(), key: Default::default(), joined: Default::default(), bvh: Default::default(), core: Default::default() }
    }
    /// A part with what it carries; `None` when that is nothing.
    fn with(own: &'a Solid<'a>, on_it: &[&'a Solid<'a>]) -> Option<Solid<'a>> {
        (!on_it.is_empty()).then(|| Solid { group: std::iter::once(own).chain(on_it.iter().copied()).collect(), ..Solid::new(own.own) })
    }
    fn key(&self) -> Key {
        *self.key.get_or_init(|| {
            if self.group.is_empty() {
                return body_key(self.own);
            }
            let mut h = Fp::new("parts as one");
            for s in &self.group {
                h.key(s.key());
            }
            h.end()
        })
    }
    /// Several parts as one joined solid: those that do not join are left out.
    fn joined(&self) -> &Body {
        if self.group.is_empty() {
            return self.own;
        }
        self.joined.get_or_init(|| join(&self.group)).as_ref().as_ref().unwrap_or(self.own)
    }
    /// The mesh of a part alone.
    fn bvh(&self) -> &crate::checks::Bvh {
        self.bvh.get_or_init(|| crate::checks::cached_bvh(self.own, self.key(), &ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.2 }))
    }
    /// That mesh drawn in by `SKIN`: what only touches it, or lies on it, does not meet it.
    fn core(&self) -> &crate::checks::Bvh {
        self.core.get_or_init(|| crate::checks::Bvh::new(drawn_in(&self.bvh().m, SKIN)))
    }
    fn faces(&self) -> usize {
        if self.group.is_empty() { self.own.faces.len() } else { self.group.iter().map(|s| s.own.faces.len()).sum() }
    }
    fn bounds(&self) -> Option<(Vec3, Vec3)> {
        if self.group.is_empty() {
            return self.own.bounds();
        }
        self.group.iter().filter_map(|s| s.own.bounds()).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }
}

/// How far a mesh is drawn in to see what goes into a part from what lies on it, mm: twice what
/// the meshes may be off.
const SKIN: f64 = 0.02;

/// A mesh with each of its faces moved `by` into the solid.
fn drawn_in(m: &ploceus_kernel::Mesh, by: f64) -> ploceus_kernel::Mesh {
    let mut on: Vec<Vec<Vec3>> = vec![Vec::new(); m.positions.len()];
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| m.positions[i as usize]);
        let n = (b - a).cross(c - a);
        if n.length() < 1e-12 {
            continue;
        }
        let n = n.normalized();
        for i in t {
            let on = &mut on[*i as usize];
            if !on.iter().any(|x| x.dot(n) > 1.0 - 1e-9) {
                on.push(n);
            }
        }
    }
    let moved = |(p, on): (&Vec3, &Vec<Vec3>)| {
        // (The point `by` behind every face that meets there, each put right in turn.)
        let mut d = Vec3::ZERO;
        for _ in 0..30 {
            for n in on {
                d += *n * (-by - d.dot(*n));
            }
        }
        *p + if d.length() > 4.0 * by { d * (4.0 * by / d.length()) } else { d }
    };
    ploceus_kernel::Mesh { positions: m.positions.iter().zip(&on).map(moved).collect(), triangles: m.triangles.clone(), tri_face: m.tri_face.clone() }
}

/// The runs of `true`: first and one past the last.
fn runs_of(met: &[bool]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < met.len() {
        let from = k;
        while k < met.len() && met[k] {
            k += 1;
        }
        if k > from {
            out.push((from, k));
        }
        k += 1;
    }
    out
}

/// Parts joined into one solid, each in turn with those before it. Kept by the parts' keys: most
/// edits leave these parts as they were.
fn join(parts: &[&Solid]) -> Joined {
    static JOINED: crate::kept::Kept<Option<Body>> = crate::kept::Kept::new(64);
    let mut k = crate::kept::Key::new(5);
    for s in parts {
        let (a, b) = s.key();
        k.word(a);
        k.word(b);
    }
    JOINED.get(
        k,
        || {
            let mut body: Option<Body> = None;
            for c in &parts[1..] {
                if let Ok(u) = boolean(body.as_ref().unwrap_or(parts[0].own), c.own, BoolOp::Union) {
                    body = Some(u);
                }
            }
            body
        },
        |_| true,
    )
}

/// Each part of one side with each of the other's.
fn pairs_of<'s>(a: Swept<'s>, b: Swept<'s>) -> Vec<(Swept<'s>, Swept<'s>)> {
    let parts = |s: Swept<'s>| -> Vec<Swept<'s>> {
        let solid: &'s Solid<'s> = s.solid;
        if solid.group.is_empty() { vec![s] } else { solid.group.iter().map(|&solid| Swept { solid, name: s.name }).collect() }
    };
    parts(a).iter().flat_map(|&x| parts(b).into_iter().map(move |y| (x, y))).collect()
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

/// At which of `vals` two placed meshes may share space.
fn meets(vals: &[f64], a: &crate::checks::Bvh, pose_a: &dyn Fn(f64) -> Frame, b: &crate::checks::Bvh, pose_b: &dyn Fn(f64) -> Frame) -> Vec<bool> {
    crate::swept::meets(a, b, vals.len(), |k| (pose_a(vals[k]), pose_b(vals[k])))
}

/// How much two parts with modelled threads share, by their meshes; `None` when that is little
/// (or either has no such thread) and only the exact solids can say. Jammed threads cross all
/// along their helixes: the exact solid they share takes seconds, at every step of a sweep.
/// (Of parts carried along, all that they share: the exact solid asked in the end has it all.)
fn threads_share(a: Swept, pose_a: &Frame, b: Swept, pose_b: &Frame) -> Option<f64> {
    fn parts<'s>(s: Swept<'s>) -> Vec<&'s Solid<'s>> {
        if s.solid.group.is_empty() { vec![s.solid] } else { s.solid.group.clone() }
    }
    let (pa, pb) = (parts(a), parts(b));
    let threaded = |all: &[&Solid]| all.iter().any(|s| s.own.faces.iter().any(|f| f.tag.role.starts_with("flank(")));
    if !threaded(&pa) || !threaded(&pb) {
        return None;
    }
    let bounds = |all: &[&Solid], pose: &Frame| all.iter().filter_map(|s| posed(s.own, pose).bounds()).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
    let ((alo, ahi), (blo, bhi)) = (bounds(&pa, pose_a)?, bounds(&pb, pose_b)?);
    let (lo, hi) = (alo.max(blo), ahi.min(bhi));
    if hi.x <= lo.x || hi.y <= lo.y || hi.z <= lo.z {
        return None;
    }
    let within = |all: &[&Solid], p: Vec3| all.iter().any(|s| s.bvh().may_hold(p) && s.bvh().holds(p));
    crate::mech::sampled_in_both(lo, hi, 40, |p| within(&pb, pose_b.to_local(p)) && within(&pa, pose_a.to_local(p))).map(|s| s.0).filter(|v| *v >= 1.0)
}

/// Every run of `vals` where the two parts overlap, each placed by its own pose at a value.
fn sweep(vals: &[f64], j: &Joint, a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync)) -> Vec<Run> {
    // Everything `runs` reads: the two solids and their names, where each step puts them, and
    // of the joint what `overlap_moving` measures a catch by.
    let key = || {
        let Joint { part: _, kind, axis, point, range: _, label: _, carries: _, follows: _, parent: _, on: _, lead, cam: _, coupling: _, endless: _, stops: _, roller: _, tilt, cone, span: _ } = j;
        let mut h = Fp::new("sweep");
        h.key(a.solid.key()).key(b.solid.key()).str(a.name).str(b.name);
        h.debug(kind).of(axis).of(point).num(*lead).of(tilt).int(cone.is_some() as usize);
        for &v in vals {
            h.num(v).of(&pose_a(v)).of(&pose_b(v));
        }
        h.end()
    };
    crate::cache::memo(key, || {
        let t = std::time::Instant::now();
        let found = runs(vals, j, a, pose_a, b, pose_b, true);
        if let Some(r) = found.iter().max_by(|x, y| x.2.total_cmp(&y.2)) {
            // (Told if the build is stopped before it gets to say so.)
            crate::progress::said(&format!("found so far: `{}` runs into `{}` when `{}` is at {}{} ({} mm³): {}", a.name, b.name, j.part, trim(r2(vals[r.0])), j.unit(), trim(r2(r.2)), r.5));
        }
        if std::env::var_os("PLOCEUS_MOTION_DEBUG").is_some() {
            eprintln!("  sweep {} / {}: {} steps, {} runs, {:?}", a.name, b.name, vals.len(), found.len(), t.elapsed());
        }
        found
    })
}

/// What two sides share at one step of a sweep.
enum Step {
    /// As `overlap_moving`.
    Exact((f64, Vec3, f64, Body)),
    /// The volume by `threads_share`.
    Sampled(f64),
    /// By points: the kernel could not tell.
    Measured(crate::mech::Measured),
}

/// The two sides of a sweep, part by part, with where the meshes of each pair meet.
struct Pairs<'s> {
    sides: (Swept<'s>, Swept<'s>),
    each: Vec<(Swept<'s>, Swept<'s>)>,
    /// Per pair and step.
    met: Vec<Vec<bool>>,
}

impl<'s> Pairs<'s> {
    fn new(vals: &[f64], a: Swept<'s>, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept<'s>, pose_b: &(dyn Fn(f64) -> Frame + Sync)) -> Pairs<'s> {
        Self::by(vals, a, pose_a, b, pose_b, Solid::bvh)
    }
    /// As `new`, by another mesh of each part.
    fn by(vals: &[f64], a: Swept<'s>, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept<'s>, pose_b: &(dyn Fn(f64) -> Frame + Sync), mesh: for<'x> fn(&'x Solid<'s>) -> &'x crate::checks::Bvh) -> Pairs<'s> {
        let each = pairs_of(a, b);
        let met = ploceus_kernel::par::map(&each, |(x, y)| meets(vals, mesh(x.solid), pose_a, mesh(y.solid), pose_b));
        Pairs { sides: (a, b), each, met }
    }
    /// The pairs that meet at step `k`.
    fn at(&self, k: usize) -> impl Iterator<Item = usize> + '_ {
        (0..self.each.len()).filter(move |&p| self.met[p][k])
    }
    /// What the sides share at step `k`, exactly; measured where the kernel cannot tell.
    fn exact(&self, k: usize, j: &Joint, pa: &Frame, pb: &Frame) -> Option<Step> {
        match self.first(k, pa, pb, |a, b| overlap_moving(a, b, j)) {
            Ok(hit) => hit.map(Step::Exact),
            // (A screw drawn plain is as wide as its thread, its hole as narrow as the drill.)
            Err(()) => self.measured(k, pa, pb).filter(|m| !(m.ring && j.kind == JointKind::Screw)).map(Step::Measured),
        }
    }
    /// What the pair that shares most at step `k` shares, by points.
    fn measured(&self, k: usize, pa: &Frame, pb: &Frame) -> Option<crate::mech::Measured> {
        let each = self.at(k).filter_map(|p| {
            let (x, y) = (self.each[p].0.solid, self.each[p].1.solid);
            crate::mech::measured((x.own, x.bvh(), pa), (y.own, y.bvh(), pb))
        });
        each.max_by(|x, y| x.volume.total_cmp(&y.volume))
    }
    /// What `share` says of the sides at step `k`, pair by pair, or as joined; an error where it
    /// finds nothing but could not tell of all of them.
    fn first<T>(&self, k: usize, pa: &Frame, pb: &Frame, share: impl Fn(&Body, &Body) -> Result<Option<T>, ()>) -> Result<Option<T>, ()> {
        let whole = || share(&posed(self.sides.0.solid.joined(), pa), &posed(self.sides.1.solid.joined(), pb));
        let (mut found, mut unsure) = (None, false);
        // (Two pairs that plainly share something: the joined solids are asked in the end.)
        if self.at(k).nth(1).is_some() && self.at(k).filter(|&p| self.shares(p, pa, pb)).nth(1).is_some() {
            return whole();
        }
        for p in self.at(k) {
            let (x, y) = self.each[p];
            match share(&posed(x.solid.own, pa), &posed(y.solid.own, pb)) {
                Ok(Some(_)) if found.is_some() => return whole(),
                Ok(Some(hit)) => found = Some(hit),
                Ok(None) => {}
                // (One that failed may do better as one solid.)
                Err(()) if self.each.len() > 1 => return whole(),
                Err(()) => unsure = true,
            }
        }
        if unsure && found.is_none() { Err(()) } else { Ok(found) }
    }
    /// Whether a pair plainly shares something, by a few points of their meshes.
    fn shares(&self, p: usize, pa: &Frame, pb: &Frame) -> bool {
        let (x, y) = self.each[p];
        let (Some((alo, ahi)), Some((blo, bhi))) = (posed(x.solid.own, pa).bounds(), posed(y.solid.own, pb).bounds()) else { return false };
        let (lo, hi) = (alo.max(blo), ahi.min(bhi));
        hi.x > lo.x && hi.y > lo.y && hi.z > lo.z && crate::mech::sampled_overlap_where(x.solid.bvh(), y.solid.bvh(), lo, hi, 8, |p| pa.to_local(p), |p| pb.to_local(p)).is_some()
    }
    /// As `threads_share`, at step `k`.
    fn threads(&self, k: usize, pa: &Frame, pb: &Frame) -> Option<f64> {
        self.at(k).next().and_then(|_| threads_share(self.sides.0, pa, self.sides.1, pb))
    }
    /// Where they meet at a step told by `exact`.
    fn contacts(&self, common: &Body, pa: &Frame, pb: &Frame) -> String {
        let (a, b) = self.sides;
        contacts(common, &posed(a.solid.joined(), pa), &posed(b.solid.joined(), pb), a.name, b.name)
    }
    /// As `contacts`, of a step that was measured.
    fn contact_in(&self, m: &crate::mech::Measured, pa: &Frame, pb: &Frame) -> String {
        let (a, b) = self.sides;
        let on = |s: Swept, pose: &Frame| holding(&feature_boxes(&posed(s.solid.joined(), pose)), m.lo, m.hi);
        contact_words((a.name, &on(a, pa)), (b.name, &on(b, pb)), m.lo, m.hi)
    }
}

/// Two parts that run into each other as several joints move: which, at which look, how much they
/// share there, and what of each.
pub(crate) struct Hit {
    pub a: String,
    pub b: String,
    pub look: usize,
    pub volume: f64,
    pub at: String,
}

/// The first look at which each two parts share space that do not where they are modelled (look 0),
/// earliest first,
/// `frames` putting each part at each look. The exact solids are asked at every `every`th look, and
/// in the middle of each stretch where the meshes go into each other. (What is modelled in another part, a press fit or a
/// screw in its hole, is said elsewhere; a soft part gives way.)
pub(crate) fn first_hits(ev: &Ev, soft: &[&str], frames: &[Vec<Frame>], every: usize) -> Vec<Hit> {
    let solids: Vec<Option<Solid>> = ev.parts.iter().map(|p| p.body.as_ref().filter(|_| !soft.contains(&p.name.as_str())).map(Solid::new)).collect();
    let n = ev.parts.len();
    let mut asked = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            let looks = frames[i].len();
            let moves = (1..looks).any(|k| {
                let (at, home) = (seen_from(&frames[i][k], &frames[j][k]), seen_from(&frames[i][0], &frames[j][0]));
                at.origin.distance(home.origin) > 1e-7 || at.x.distance(home.x) + at.y.distance(home.y) > 1e-9
            });
            if solids[i].is_some() && solids[j].is_some() && moves && !(ev.parts[i].given && ev.parts[j].given) {
                asked.push((i, j));
            }
        }
    }
    let hits = ploceus_kernel::par::map(&asked, |&(i, j)| {
        let side = |i: usize| Some(Swept { solid: solids[i].as_ref()?, name: &ev.parts[i].name });
        let (a, b) = (side(i)?, side(j)?);
        let vals: Vec<f64> = (0..frames[i].len()).map(|k| k as f64).collect();
        let (pose_a, pose_b) = (|v: f64| frames[i][v as usize], |v: f64| frames[j][v as usize]);
        let pairs = Pairs::new(&vals, a, &pose_a, b, &pose_b);
        let share = |k: usize| pairs.first(k, &frames[i][k], &frames[j][k], shared);
        let mut first = None;
        let mut ask: Vec<usize> = (0..vals.len()).step_by(every).filter(|&k| pairs.at(k).next().is_some()).collect();
        // (Where one goes into the other, not where they touch: that can be all the way.)
        let deep = Pairs::by(&vals, a, &pose_a, b, &pose_b, Solid::core);
        ask.extend(deep.met.iter().flat_map(|m| runs_of(m)).map(|(from, to)| (from + to - 1) / 2));
        ask.sort_unstable();
        ask.dedup();
        for k in ask {
            let (pa, pb) = (&frames[i][k], &frames[j][k]);
            let (volume, at) = match share(k) {
                Ok(None) => continue,
                Ok(Some((volume, _, common))) => (volume, if k > 0 { pairs.contacts(&common, pa, pb) } else { String::new() }),
                Err(()) => match pairs.measured(k, pa, pb) {
                    Some(m) => (m.volume, pairs.contact_in(&m, pa, pb)),
                    None => continue,
                },
            };
            if k > 0 {
                first = Some(Hit { a: a.name.into(), b: b.name.into(), look: k, volume, at });
            }
            break;
        }
        first
    });
    let mut hits: Vec<Hit> = hits.into_iter().flatten().collect();
    hits.sort_by_key(|h| h.look);
    hits
}

/// The steps of a [`sweep`] do not depend on each other, so they are worked out on all cores.
fn runs(vals: &[f64], j: &Joint, a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync), sample: bool) -> Vec<Run> {
    // Where their meshes meet: most pairs never do.
    let mut pairs = Pairs::new(vals, a, pose_a, b, pose_b);
    let exact = |pairs: &Pairs, k: usize| pairs.exact(k, j, &pose_a(vals[k]), &pose_b(vals[k]));
    // Pairs that meet the same way at every step need asking at one.
    let meeting: Vec<usize> = (0..pairs.each.len()).filter(|&p| pairs.met[p].contains(&true)).collect();
    if sample && !meeting.is_empty() && vals.len() > 1 {
        let same = ploceus_kernel::par::map(&meeting, |&p| pairs.met[p][0] && same_all_round(vals, j, pairs.each[p].0, pose_a, pairs.each[p].1, pose_b));
        if same.iter().all(|s| *s) {
            let one = runs(&vals[..1], j, a, pose_a, b, pose_b, true);
            return one.into_iter().map(|(_, _, w, c, thin, at)| (0, vals.len() - 1, w, c, thin, at)).collect();
        }
        for (&p, _) in meeting.iter().zip(&same).filter(|x| *x.1) {
            let ((x, y), pa, pb) = (pairs.each[p], pose_a(vals[0]), pose_b(vals[0]));
            if threads_share(x, &pa, y, &pb).is_none() && matches!(overlap_moving(&posed(x.solid.own, &pa), &posed(y.solid.own, &pb), j), Ok(None)) {
                pairs.met[p].fill(false);
            }
        }
    }
    let met: Vec<bool> = (0..vals.len()).map(|k| pairs.at(k).next().is_some()).collect();
    if !met.contains(&true) {
        return Vec::new();
    }
    // Two parts with many faces that meet all the way, or time and again (teeth turned through
    // teeth that stand still), and share something at each of a few steps spread over that:
    // measuring every step takes minutes and tells no more.
    let many = |x: Swept| x.solid.faces() > 100;
    if sample && vals.len() > 30 && many(a) && many(b) {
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
        let no_thread = few.first().is_some_and(|&k| pairs.threads(k, &pose_a(vals[k]), &pose_b(vals[k])).is_none());
        let hit_at = |&k: &usize| match exact(&pairs, k) {
            Some(Step::Exact(hit)) if hit.0 > 1.0 => Some((k, hit)),
            _ => None,
        };
        if no_thread
            && let Some(hits) = ploceus_kernel::par::map(&few, hit_at).into_iter().collect::<Option<Vec<_>>>()
            && let Some((worst, hit)) = hits.iter().reduce(|x, y| if y.1.0 > x.1.0 { y } else { x })
        {
            let thin = hits.iter().map(|h| h.1.2).fold(0.0, f64::max);
            let again = if times.len() > 1 { format!(", {} times over that", times.len()) } else { String::new() };
            let at = pairs.contacts(&hit.3, &pose_a(vals[*worst]), &pose_b(vals[*worst]));
            return vec![(times[0].0, times[times.len() - 1].1, hit.0, hit.1, thin, format!("{at}{again}"))];
        }
    }
    // Each step's share, exact, or sampled for threads that run into each other.
    let steps: Vec<usize> = (0..vals.len()).filter(|&k| met[k]).collect();
    let shared = ploceus_kernel::par::map(&steps, |&k| match sample.then(|| pairs.threads(k, &pose_a(vals[k]), &pose_b(vals[k]))).flatten() {
        Some(vol) => Some(Step::Sampled(vol)),
        None => exact(&pairs, k),
    });
    let mut found: Vec<Option<Step>> = vals.iter().map(|_| None).collect();
    for (k, s) in steps.into_iter().zip(shared) {
        found[k] = s;
    }
    let volume = |k: usize| match &found[k] {
        Some(Step::Sampled(v)) => *v,
        Some(Step::Exact(hit)) => hit.0,
        Some(Step::Measured(m)) => m.volume,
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
            match hit {
                Step::Exact(hit) => thin = thin.max(hit.2),
                // (No deeper than it is wide.)
                Step::Measured(m) => thin = thin.max((0..3).map(|k| m.hi[k] - m.lo[k]).fold(f64::INFINITY, f64::min)),
                Step::Sampled(_) => {}
            }
            if volume(k) > volume(worst) {
                worst = k;
            }
            k += 1;
        }
        // The worst step is told exactly. (Threads that only touch, all along, can look to the
        // samples as if they shared something: then every step is asked exactly.)
        let known;
        let hit = match &found[worst] {
            Some(Step::Sampled(_)) | None => {
                let Some(hit) = exact(&pairs, worst) else { return self::runs(vals, j, a, pose_a, b, pose_b, false) };
                if let Step::Exact(hit) = &hit {
                    thin = thin.max(hit.2);
                }
                known = hit;
                &known
            }
            Some(hit) => hit,
        };
        // Named only at the worst step of the run: it is the one reported.
        let (pa, pb) = (pose_a(vals[worst]), pose_b(vals[worst]));
        runs.push(match hit {
            Step::Exact(hit) => (from, k - 1, hit.0, hit.1, thin, pairs.contacts(&hit.3, &pa, &pb)),
            Step::Measured(m) => (from, k - 1, m.volume, (m.lo + m.hi) * 0.5, thin, pairs.contact_in(m, &pa, &pb)),
            Step::Sampled(_) => unreachable!("told exactly"),
        });
    }
    runs
}

/// Whether the mover placed at each pose overlaps the one that stays.
fn meets_at(mover: Swept, still: Swept, poses: &[Frame]) -> Vec<bool> {
    let key = |p: &Frame| Fp::new("meets").key(mover.solid.key()).key(still.solid.key()).of(p).end();
    crate::cache::memo_all(poses, key, |p| {
        let pairs = Pairs::new(&[0.0], mover, &|_| *p, still, &|_| Frame::WORLD);
        pairs.threads(0, p, &Frame::WORLD).is_some() || match pairs.first(0, p, &Frame::WORLD, shared) {
            Ok(hit) => hit.is_some(),
            Err(()) => pairs.measured(0, p, &Frame::WORLD).is_some(),
        }
    })
}

/// The first of those poses at which it does. (Most that are stopped are at the first, and how
/// they meet further in is not asked.)
fn first_met(mover: Swept, still: Swept, poses: &[Frame]) -> Option<usize> {
    let (one, rest) = poses.split_at(1);
    if meets_at(mover, still, one)[0] { Some(0) } else { meets_at(mover, still, rest).iter().position(|h| *h).map(|k| k + 1) }
}

/// How far what a joint moves goes under what the design stands on (z = 0, where another of its
/// parts stands): in words, for a warning and for its motion note. Nothing where it rests there
/// itself as modelled (a hinge laid out as it prints), or something modelled is lower.
fn below(ev: &Ev, j: &Joint, moved: &[String], vals: &[f64], pose: &(dyn Fn(f64) -> Frame + Sync)) -> Option<(String, String)> {
    const NEAR: f64 = 0.5;
    if ev.mounted || ev.lowest().abs() > 0.05 {
        return None;
    }
    let moves = |p: &str| p == j.part || j.carries.iter().any(|c| c == p) || moved.iter().any(|m| m == p);
    let low = |k: usize| ev.parts.bounds(k).map_or(f64::INFINITY, |b| b.0.z);
    let mut stands = false;
    for (k, p) in ev.parts.iter().enumerate() {
        if p.outside() && low(k) < -NEAR {
            return None;
        }
        stands |= !p.outside() && !moves(&p.name) && low(k) < 0.05;
    }
    if !stands {
        return None;
    }
    let mine: Vec<usize> = (0..ev.parts.len()).filter(|&k| (ev.parts[k].name == j.part || j.carries.contains(&ev.parts[k].name)) && !ev.parts[k].given).collect();
    if mine.is_empty() || mine.iter().any(|&k| low(k) < NEAR) {
        return None;
    }
    // (By its box first: most never come near.)
    let boxes: Vec<(Vec3, Vec3)> = mine.iter().filter_map(|&k| ev.parts.bounds(k)).collect();
    let corner = |b: &(Vec3, Vec3), c: usize| v3([b.0.x, b.1.x][c & 1], [b.0.y, b.1.y][c >> 1 & 1], [b.0.z, b.1.z][c >> 2]);
    let near: Vec<(f64, Frame)> = vals.iter().map(|&v| (v, pose(v))).filter(|(_, f)| boxes.iter().any(|b| (0..8).any(|c| f.to_world(corner(b, c)).z < -NEAR))).collect();
    if near.is_empty() {
        return None;
    }
    let points: Vec<Vec3> = mine.iter().filter_map(|&k| ev.parts[k].body.as_ref()).flat_map(|b| ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.2, max_angle: 0.4 }).positions).collect();
    let lows = ploceus_kernel::par::map(&near, |(v, f)| (*v, points.iter().map(|p| f.to_world(*p)).fold(v3(0.0, 0.0, f64::INFINITY), |a, b| if b.z < a.z { b } else { a })));
    let under: Vec<&(f64, Vec3)> = lows.iter().filter(|l| l.1.z < -NEAR).collect();
    let worst = under.iter().min_by(|a, b| a.1.z.total_cmp(&b.1.z))?;
    // (From where: the end of the run nearest the modelled pose.)
    let from = under.iter().map(|u| u.0).min_by(|a, b| a.abs().total_cmp(&b.abs()))?;
    let u = j.unit();
    let deep = format!("{} mm at {}{u}", trim(r2(-worst.1.z)), trim(r2(worst.0)));
    let words = format!("`{}` goes down through what the design stands on (z = 0) from about {}{u}, {deep}, at ({}, {})", j.part, trim(r2(from)), trim(r2(worst.1.x)), trim(r2(worst.1.y)));
    Some((words, format!("; but it goes below z = 0, where the design stands, from about {}{u} ({deep}): see W0570", trim(r2(from)))))
}

/// Frame `b` as it is in `a`'s own coordinates.
fn seen_from(a: &Frame, b: &Frame) -> Frame {
    Frame { origin: a.to_local(b.origin), x: a.dir_to_local(b.x), y: a.dir_to_local(b.y), z: a.dir_to_local(b.z) }
}

/// A screw drawn as a plain rod (`thread(M10, l: 60)`) that turns down its own tapped hole: the
/// rod is as wide as the thread, the hole as narrow as its drill, and that ring is all they
/// share at each of `poses`.
fn own_thread(ev: &Ev, j: &Joint, a: Swept, b: Swept, poses: &[Frame]) -> bool {
    let Some(own) = ev.part_index.get(&j.part).map(|&k| &ev.parts[k]).filter(|_| j.kind == JointKind::Screw) else { return false };
    let Some(other) = ev.part_index.get(b.name).map(|&k| &ev.parts[k]) else { return false };
    let axis = j.axis.normalized();
    let off = |p: Vec3| ((p - j.point) - axis * (p - j.point).dot(axis)).length();
    own.threads.iter().any(|t| !t.internal && !t.real && t.dir.dot(axis).abs() > 0.999 && off(t.origin) < 0.2 && (t.pitch - j.lead.abs()).abs() < 1e-6)
        && poses.iter().all(|f| ploceus_kernel::boolean(&posed(a.solid.own, f), b.solid.own, ploceus_kernel::BoolOp::Intersect).is_ok_and(|c| c.faces.is_empty() || crate::seals::only_threads(&c, [own, other])))
}

/// The threads of a sliding part and of another that run in each other along the way it slides
/// (both modelled, one on the outside and one in a hole).
fn threads_shared<'a>(ev: &'a Ev, j: &Joint, other: &str) -> Option<(&'a crate::checks::ThreadRec, &'a crate::checks::ThreadRec)> {
    let part = |n: &str| ev.part_index.get(n).map(|&k| &ev.parts[k]);
    let (own, other) = (part(&j.part)?, part(other)?);
    let axis = j.axis.normalized();
    own.threads.iter().filter(|t| t.real && t.dir.dot(axis).abs() > 0.999).find_map(|a| {
        let b = other.threads.iter().find(|b| {
            let off = b.origin - a.origin;
            b.real && b.internal != a.internal && (b.pitch - a.pitch).abs() < 1e-6 && b.dir.dot(axis).abs() > 0.999 && (off - axis * off.dot(axis)).length() < 0.2
        })?;
        Some((a, b))
    })
}

/// A nut that slides as a screw turns in it (`ram slide +z follows spindle ratio net / 360`): the
/// threads are drawn plain, and the nut moves along the screw by the thread's pitch for each of
/// its turns. `at`: the screw's angle and where both are.
fn nut_on_screw(ev: &Ev, j: &Joint, a: Swept, b: Swept, at: &[(f64, Frame, Frame)]) -> bool {
    let part = |n: &str| ev.part_index.get(n).map(|&k| &ev.parts[k]);
    let (Some(pa), Some(pb), Some(first), Some(last)) = (part(a.name), part(b.name), at.first(), at.last()) else { return false };
    if !j.turns() {
        return false;
    }
    let axis = j.axis.normalized();
    let off = |p: Vec3| ((p - j.point) - axis * (p - j.point).dot(axis)).length();
    let apart = |x: &(f64, Frame, Frame)| (x.1.origin - x.2.origin).dot(axis);
    let (gone, turns) = ((apart(last) - apart(first)).abs(), (last.0 - first.0).abs() / 360.0);
    let runs = |t: &crate::checks::ThreadRec| !t.internal && !t.real && t.dir.dot(axis).abs() > 0.999 && off(t.origin) < 0.2 && (gone - t.pitch * turns).abs() < 1e-3 * t.pitch * turns.max(1.0);
    pa.threads.iter().chain(&pb.threads).any(runs)
        && at.iter().all(|(_, f, g)| {
            ploceus_kernel::boolean(&posed(a.solid.own, f), &posed(b.solid.own, g), ploceus_kernel::BoolOp::Intersect).is_ok_and(|c| c.faces.is_empty() || crate::seals::only_threads(&c, [pa, pb]))
        })
}

/// Five of the steps `from..=to`, its ends among them.
fn some_of(from: usize, to: usize) -> impl Iterator<Item = usize> {
    let n = (to - from).min(4);
    (0..=n).map(move |k| from + if n == 0 { 0 } else { (to - from) * k / n })
}

/// Whether what a part runs into is only the shaft it is on: a bought motor is one still body,
/// but its shaft is what turns the part.
fn own_shaft(ev: &Ev, j: &Joint, other: &str, at: &str) -> bool {
    let Some(pm) = ev.part_index.get(other).map(|&k| &ev.parts[k]).filter(|p| p.given && j.turns()) else { return false };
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
        let round = match s.solid.own.surface_of(f) {
            Plane { frame } => along(frame.z),
            Cylinder { frame, .. } | Cone { frame, .. } | Torus { frame, .. } => along(frame.z) && on_axis(frame.origin),
            Sphere { frame, .. } => on_axis(frame.origin),
            _ => false,
        };
        !round && teeth.is_none_or(|t| !is_teeth(&s.solid.own.faces[f.ix()].tag, t))
    };
    let keep: Vec<bool> = m.tri_face.iter().map(|&f| turns_with_it(f)).collect();
    let mut k = keep.iter();
    m.triangles.retain(|_| *k.next().expect("a flag each"));
    let mut k = keep.iter();
    m.tri_face.retain(|_| *k.next().expect("a flag each"));
    crate::checks::Bvh::new(m)
}

/// Whether two parts that, seen from each other, only turn about one axis (or stay put) meet the
/// same way at every step: one of them is round about it wherever the other comes near (a shaft
/// in its bore, a wheel on its washer or on the pin of a carrier that goes round).
fn same_all_round(vals: &[f64], j: &Joint, a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync)) -> bool {
    if vals.len() < 4 {
        return false;
    }
    let (p, d) = (j.point, j.axis.normalized());
    let stays = |f: &Frame| [p, p + d * 100.0].iter().all(|&q| f.to_world(q).distance(q) < 1e-7);
    // The axis in each part's own coordinates.
    let axes = if j.kind == JointKind::Hinge && vals.iter().all(|&v| stays(&pose_a(v)) && stays(&pose_b(v))) {
        let x = d.any_perpendicular().normalized();
        let axis = Frame { origin: p, x, y: d.cross(x), z: d };
        (axis, axis)
    } else {
        let seen: Vec<Frame> = vals.iter().map(|&v| seen_from(&pose_a(v), &pose_b(v))).collect();
        match turning_about(&seen) {
            Turning::Still => return true,
            Turning::About(axis) => (axis, seen_from(&seen[0], &axis)),
            Turning::Otherwise => return false,
        }
    };
    let clear = |s: Swept, pose_s: &(dyn Fn(f64) -> Frame + Sync), axis: &Frame, o: Swept, pose_o: &(dyn Fn(f64) -> Frame + Sync)| {
        let moved = not_round(s, None, axis);
        !meets(vals, &moved, pose_s, o.solid.bvh(), pose_o).contains(&true)
    };
    clear(a, pose_a, &axes.0, b, pose_b) || clear(b, pose_b, &axes.1, a, pose_a)
}

/// How a thing moves that is at each of these frames in turn.
enum Turning {
    Still,
    /// It only turns, about the z of this frame.
    About(Frame),
    Otherwise,
}

fn turning_about(at: &[Frame]) -> Turning {
    // From the first place to each: where a point goes.
    let to = |f: &Frame, q: Vec3| f.to_world(at[0].to_local(q));
    let turn = |f: &Frame, q: Vec3| f.dir_to_world(at[0].dir_to_local(q));
    let near = at[0].origin;
    let fixed = |q: Vec3| at.iter().all(|f| to(f, q).distance(q) < 1e-7);
    if [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z].iter().all(|&o| fixed(near + o * 100.0)) {
        return Turning::Still;
    }
    // The clearest turn: twice its sine along its axis.
    let of = |f: &Frame| {
        let (x, y, z) = (turn(f, Vec3::X), turn(f, Vec3::Y), turn(f, Vec3::Z));
        (v3(y.z - z.y, z.x - x.z, x.y - y.x), x.x + y.y + z.z)
    };
    let Some((f, (s, trace))) = at.iter().map(|f| (f, of(f))).max_by(|a, b| a.1.0.length_sq().total_cmp(&b.1.0.length_sq())) else { return Turning::Otherwise };
    if s.length() < 0.05 {
        return Turning::Otherwise;
    }
    let d = s.normalized();
    // Where the axis passes: the point the turn leaves in place, near where the thing is.
    let t = to(f, near) - near;
    let t = t - d * t.dot(d);
    let one_less_cos = (3.0 - trace) / 2.0;
    let p = near + (t + d.cross(t) * (s.length() / 2.0 / one_less_cos)) * 0.5;
    if !fixed(p) || !fixed(p + d * 100.0) {
        return Turning::Otherwise;
    }
    let x = d.any_perpendicular().normalized();
    Turning::About(Frame { origin: p, x, y: d.cross(x), z: d })
}

/// The steps of `vals` at which a face that is not one of the gears' comes against the other part.
///
/// Each gear is its feature's name and its frame. A face that is round about the gear's axis (a
/// hub, a cone turned on the teeth) looks the same at every tooth too, so it counts with them.
fn beyond_teeth(vals: &[f64], a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), ta: (&str, &Frame), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync), tb: (&str, &Frame)) -> Vec<bool> {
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
        let mut at = vec![false; vals.len()];
        for (a, b) in pairs_of(a, b) {
            let (ra, rb) = (not_round(a, Some(ta.0), ta.1), not_round(b, Some(tb.0), tb.1));
            for met in [meets(vals, &ra, pose_a, b.solid.bvh(), pose_b), meets(vals, a.solid.bvh(), pose_a, &rb, pose_b)] {
                at.iter_mut().zip(met).for_each(|(x, m)| *x |= m);
            }
        }
        at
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
    let free = std::sync::atomic::AtomicBool::new(false);
    let at = |d: Vec3, t: f64| shared(&a.placed(&Frame { origin: d * t, ..Frame::WORLD }), b).map(|s| s.map(|x| x.2));
    // Where both are thick they surely meet, and what they share there is cut only for the way that
    // is told in the end.
    let (thick_a, thick_b) = ploceus_kernel::par::both(|| Thick::new(a), || Thick::new(b));
    let hits = ploceus_kernel::par::map(dirs, |&d| {
        let mut t = step;
        while t <= span && !free.load(std::sync::atomic::Ordering::Relaxed) {
            if thick_a.meets(&thick_b, d * t) {
                return Some((t, None));
            }
            match at(d, t) {
                Ok(Some(common)) => return Some((t, Some(common))),
                Ok(None) => {}
                Err(()) if crate::mech::measured((a, &thick_a.bvh, &Frame { origin: d * t, ..Frame::WORLD }), (b, &thick_b.bvh, &Frame::WORLD)).is_some() => return Some((t, None)),
                Err(()) => {}
            }
            t += step;
        }
        free.store(true, std::sync::atomic::Ordering::Relaxed);
        None
    });
    let mut ways: Vec<(Vec3, f64, Option<Body>)> = Vec::new();
    for (&d, hit) in dirs.iter().zip(hits) {
        let (t, common) = hit?;
        ways.push((d, t, common));
    }
    // The furthest first (the first of those equally far); the next where the kernel cannot tell
    // what they share.
    ways.sort_by(|x, y| y.1.total_cmp(&x.1));
    ways.into_iter().find_map(|(d, t, common)| Some((d, t, common.or_else(|| at(d, t).ok().flatten())?)))
}

/// One place where two parts meet, by the features of each that are there.
fn contact_words(a: (&str, &[String]), b: (&str, &[String]), lo: Vec3, hi: Vec3) -> String {
    let name = |(p, v): (&str, &[String])| if v.is_empty() { format!("`{p}`") } else { v.iter().take(2).map(|f| format!("`{p}.{f}`")).collect::<Vec<_>>().join(", ") };
    let sp = |a: f64, b: f64| {
        let (a, b) = (trim(r2(a)), trim(r2(b)));
        if a == b { a } else { format!("{a}..{b}") }
    };
    format!("{} against {} within [x {}, y {}, z {}]", name(a), name(b), sp(lo.x, hi.x), sp(lo.y, hi.y), sp(lo.z, hi.z))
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
            out.push(contact_words((an, &by_a), (bn, &by_b), lo, hi));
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
        out.push(contact_words((an, &mine), (bn, &theirs), lo, hi));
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
fn travel_per_unit(j: &Joint, body: &Solid) -> f64 {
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

/// Where between two of `vals` the mover meets something it does not at either, and just before
/// and after: looked for by the meshes, every half a millimetre of the way.
fn between(vals: &[f64], per_unit: f64, solid: &Solid, pose: &(dyn Fn(f64) -> Frame + Sync), others: &[(String, &Solid)]) -> Vec<f64> {
    let mut fine: Vec<f64> = Vec::new();
    for w in vals.windows(2) {
        let n = (((w[1] - w[0]) * per_unit * 2.0).ceil() as usize).clamp(1, 40);
        fine.extend((0..n).map(|k| w[0] + (w[1] - w[0]) * k as f64 / n as f64));
    }
    fine.extend(vals.last());
    if fine.len() < vals.len() + 2 {
        return Vec::new();
    }
    let still = |_: f64| Frame::WORLD;
    let found = ploceus_kernel::par::map(others, |(name, ob)| {
        let key = || {
            let mut h = Fp::new("between by cores");
            h.key(solid.key()).key(ob.key());
            for &v in &fine {
                h.num(v).of(&pose(v));
            }
            h.end()
        };
        crate::cache::memo(key, || {
            let pairs = Pairs::by(&fine, Swept { solid, name: "" }, pose, Swept { solid: ob, name }, &still, Solid::core);
            let mut out: Vec<f64> = Vec::new();
            for (from, to) in pairs.met.iter().flat_map(|m| runs_of(m)) {
                // Seen at one of the steps, and not only just: found there.
                if from == 0 || to == fine.len() || fine[from + 1..(to - 1).max(from + 1)].iter().any(|f| vals.binary_search_by(|v| v.total_cmp(f)).is_ok()) {
                    continue;
                }
                out.extend([fine[from - 1], fine[(from + to - 1) / 2], fine[to]]);
            }
            out.truncate(30);
            out
        })
    });
    found.into_iter().flatten().collect()
}

/// How deep a catch that passes may be and still be a snap (something bends that far), mm.
const SNAP_DEPTH: f64 = 2.0;
/// The same for a straight push past a catch all round (a cover's ridge): stiffer, so shallower.
const PUSH_SNAP_DEPTH: f64 = 1.0;
/// Past this, bending a printed snap past its catch cracks it or will not go on.
const SNAP_STRAIN_MAX: f64 = 0.08;
/// Travel near the modelled pose sampled finely (a catch engages there), mm, and the step.
const NEAR: f64 = 15.0;
/// How near a stop (mm of travel) a catch passed on the way to it may lie: a latch at the end.
const AT_STOP: f64 = 6.0;
const FINE: f64 = 0.375;

/// Wheels: parts turning on a level hinge axis that reach the floor (the design's lowest
/// level). If a part that does not turn reaches it too, the thing rests on that part and
/// slides; the wheels carry it only when they lift everything else clear.
fn wheels_note(ev: &Ev, joints: &[Joint]) -> Option<crate::Note> {
    let low = |i: usize| ev.parts.bounds(i).map(|x| x.0.z);
    let turning: Vec<&str> = joints.iter().filter(|j| j.kind == JointKind::Hinge && j.axis.z.abs() < 0.1).map(|j| j.part.as_str()).collect();
    // (Wheels said to be only `reference` parts: it stands on them all the same.)
    let floor = turning.iter().filter_map(|n| ev.part_index.get(*n).and_then(|&i| low(i))).fold(ev.lowest(), f64::min);
    if !floor.is_finite() {
        return None;
    }
    let wheels: Vec<&str> = turning.iter().copied().filter(|n| ev.part_index.get(*n).and_then(|&i| low(i)).is_some_and(|z| z <= floor + 0.1)).collect();
    if wheels.len() < 2 {
        return None;
    }
    let jointed: Vec<&str> = joints.iter().map(|j| j.part.as_str()).collect();
    let dragging: Vec<String> = ev.parts.iter().enumerate().filter(|(_, p)| !p.outside() && !jointed.contains(&p.name.as_str())).filter(|(i, _)| low(*i).is_some_and(|z| z <= floor + 0.3)).map(|(_, p)| format!("`{}`", p.name)).collect();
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
    let solids: Vec<Option<Solid>> = parts.iter().map(|p| p.body.as_ref().map(|b| Solid::new(b))).collect();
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
    // Every joint by itself first, all at once, for what it leaves in the caches.
    if joints.len() > 1 && crate::ahead::on() {
        let all: Vec<usize> = (0..joints.len()).collect();
        let given = (&*ev, &*model);
        crate::ahead::each(&all, |&ji| {
            let (mut ev, mut model) = (given.0.copy(), given.1.clone());
            ev.diags = given.0.diags.clone();
            along(&mut ev, &mut model, joints, loops, cycles, &spans, &parts, &solids, ji, &mut Vec::new());
        });
    }
    for ji in 0..joints.len() {
        checked += along(ev, model, joints, loops, cycles, &spans, &parts, &solids, ji, &mut snapped);
    }
    model.notes.extend(ends_together(ev, file, &trunk, &solids));
    (checked, snapped)
}

/// Each joint is swept with the others where they were modelled. What only meets when all are at
/// their ends at once (a chain curled up, two flaps folded in): said, as a design may never get
/// there.
fn ends_together(ev: &Ev, file: &ploceus_lang::ast::File, joints: &[Joint], solids: &[Option<Solid>]) -> Option<crate::Note> {
    let free: Vec<&Joint> = joints.iter().filter(|j| j.follows.is_none() && !j.endless && j.stops.is_some() && j.kind != JointKind::Ball && j.range.1 > j.range.0).collect();
    if free.len() < 2 || joints.len() > 60 || joints.iter().any(|j| j.cam.is_some()) {
        return None;
    }
    let soft: Vec<&str> = crate::accept::soft_parts(file);
    let n = ev.parts.len().min(solids.len());
    let poses = |values: &std::collections::HashMap<&str, f64>| -> Vec<Frame> { (0..n).map(|k| world_pose(joints, &ev.parts[k].name, values)).collect() };
    let meet = |at: &[Frame], i: usize, j: usize| -> bool {
        let (Some(a), Some(b)) = (&solids[i], &solids[j]) else { return false };
        let (Some(ba), Some(bb)) = (posed_box(a, &at[i]), posed_box(b, &at[j])) else { return false };
        (0..3).all(|k| ba.0[k] < bb.1[k] - 1e-3 && bb.0[k] < ba.1[k] - 1e-3) && crate::swept::meets(a.bvh(), b.bvh(), 1, |_| (at[i], at[j]))[0]
    };
    let mut said: Vec<String> = Vec::new();
    for far in [true, false] {
        let end = |j: &Joint| if far { j.range.1 } else { j.range.0 };
        let values = |only: Option<&str>| -> std::collections::HashMap<&str, f64> {
            joints.iter().filter_map(|j| {
                let root = j.follows.as_ref().map(|_| free.iter().find(|r| follow_chain(joints, j, &r.part).is_some()));
                match root {
                    None if free.iter().any(|f| f.part == j.part) && only.is_none_or(|o| o == j.part) => Some((j.part.as_str(), end(j))),
                    Some(Some(r)) if only.is_none_or(|o| o == r.part) => Some((j.part.as_str(), chained_value(joints, j, &r.part, end(r)))),
                    _ => None,
                }
            }).collect()
        };
        let at = poses(&values(None));
        let home = vec![Frame::WORLD; n];
        // (Not what one of them alone does: that is said of it.)
        let alone: Vec<Vec<Frame>> = free.iter().map(|j| poses(&values(Some(&j.part)))).collect();
        let mut pairs = Vec::new();
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (&ev.parts[i], &ev.parts[j]);
                let still = at[i] == at[j];
                if still || (a.given && b.given) || soft.iter().any(|s| *s == a.name || *s == b.name) || !meet(&at, i, j) || meet(&home, i, j) || alone.iter().any(|p| meet(p, i, j)) {
                    continue;
                }
                pairs.push((i, j));
            }
        }
        let hit: Vec<String> = pairs.iter().take(6).filter(|&&(i, j)| {
            let (Some(a), Some(b)) = (&solids[i], &solids[j]) else { return false };
            shares_over(&posed(a.own, &at[i]), &posed(b.own, &at[j]), 1.0)
        }).map(|&(i, j)| format!("`{}` meets `{}`", ev.parts[i].name, ev.parts[j].name)).collect();
        if !hit.is_empty() {
            let who = if free.len() <= 4 { free.iter().map(|j| format!("`{}` at {}{}", j.part, trim(r2(end(j))), if j.turns() { "°" } else { " mm" })).collect::<Vec<_>>().join(", ") } else { format!("all {} joints at their {} ends", free.len(), if far { "upper" } else { "lower" }) };
            said.push(format!("with {who}, {}", hit.join(", ")));
        }
    }
    (!said.is_empty()).then(|| crate::Note::new("N0313", format!("several joints at their ends at once: {}. Each moves freely on its own; if they can get there together, limit a range or make room", said.join("; "))))
}

/// The box round a part moved to `pose`, from its box where it was built.
fn posed_box(s: &Solid, pose: &Frame) -> Option<(Vec3, Vec3)> {
    let (lo, hi) = s.bounds()?;
    (0..8).map(|k| pose.to_world(v3(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z }))).map(|p| (p, p)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// What a follower is swept against: the driving part, a follower before it, or a part that
/// stands still.
#[derive(Clone, Copy)]
enum Against {
    Leader,
    Before(usize),
    Still(usize),
}

/// Runs of steps in which gears' teeth clash: from, to, and as [`Run`].
type ByTooth = Vec<(f64, f64, f64, Vec3, f64, String)>;

/// What a follower's sweep found; of gears looked at by the tooth, also those with no play.
enum Met {
    Teeth((ByTooth, Option<(String, String)>)),
    Runs(Vec<Run>),
}

/// [`check`] for one joint: moves it, and what follows it, through its range. How many joints
/// that checked.
#[allow(clippy::too_many_arguments)]
fn along(ev: &mut Ev, model: &mut Model, joints: &[Joint], loops: &[crate::loops::Loop], cycles: &[crate::drive::Cycle], spans: &[(String, Span)], parts: &[PartModel], solids: &[Option<Solid>], ji: usize, snapped: &mut Vec<(String, String)>) -> usize {
    let loop_of = |part: &str| loops.iter().position(|l| l.members.iter().any(|m| m == part));
    let j = &joints[ji];
    let _doing = ploceus_kernel::times::doing(|| format!("moving `{}` through its range", j.part));
    // A loop's own joints: only its driver, when that moves something else besides.
    let moved = crate::drive::moved(joints, loops, &j.part);
    let own = loop_of(&j.part);
    if let Some(l) = own
        && j.follows.is_none()
        && (loops[l].driver != j.part || moved.iter().all(|m| loop_of(m) == own))
    {
        return 0;
    }
    // Coupled followers are swept together with their leader joint below.
    if let Some((leader, _)) = &j.follows {
        if !joints.iter().any(|x| x.part == *leader) {
            let span = spans.iter().filter(|s| s.0 == j.part).map(|s| s.1).next().unwrap_or_default();
            ev.diags.push(err("E0576", format!("`{leader}` does not move, so `{}` has nothing to follow", j.part), span)
                .fix(format!("give `{leader}` a joint line: `{leader} hinge +z at {{…}} range [0, 90]`")));
        }
        return 0;
    }
    let Some(&pi) = ev.part_index.get(&j.part) else { return 0 };
    // What it carries (and any nested child joints at home pose 0) moves with it, as one piece.
    // Not what turns as this one does (a planet on its carrier): each is posed for itself.
    // (Nor itself, on a carriage it drives along: a lever that walks its own frame up a rack.)
    let rides = {
        let up = |n: &str| joints.iter().find(|x| x.part == n || x.carries.iter().any(|c| c == n)).and_then(|x| x.parent.clone());
        std::iter::successors(j.parent.clone(), |p| up(p)).take(joints.len()).any(|p| moved.contains(&p) || joints.iter().any(|x| moved.contains(&x.part) && x.carries.contains(&p)))
    };
    let turned_by_it = |x: &Joint| moved.contains(&x.part) || rides && x.part == j.part;
    let desc = descendants(joints, &j.part, &turned_by_it);
    let on_it: Vec<&Solid> = j.carries.iter().chain(&desc).filter_map(|c| solids[*ev.part_index.get(c)?].as_ref()).collect();
    let carried = solids[pi].as_ref().and_then(|s| Solid::with(s, &on_it));
    let Some(solid) = carried.as_ref().or(solids[pi].as_ref()) else { return 0 };
    // How a gear without known teeth follows is not known: nothing to look at till then.
    if let Some(f) = joints.iter().find(|f| moved.contains(&f.part) && crate::kin::unknown(ev, f)) {
        model.notes.push(crate::Note::new("N0300", format!("motion: {}: not checked, since how `{}` turns with it is not known yet (see its error)", j.describe(), f.part)));
        return 0;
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
            Some((f, ratio, Solid::with(own, &on_it), fi))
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
    let itself = |v: f64| if rides { world_pose(joints, &j.part, &moves.values(&j.part, v)) } else { j.pose(v) };
    let mut steps = if j.turns() { 36 } else { 24 };
    // What stops and goes meets things in a few degrees of the turn.
    if j.turns() && followers.iter().any(|(f, ..)| f.steps().is_some()) {
        steps *= 4;
    }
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
    let du = FINE / travel_per_unit(j, solid);
    let mut vals: Vec<f64> = (0..=steps).map(|k| r0 + coarse * k as f64).collect();
    let n_fine = (NEAR / FINE).ceil() as usize;
    // (Close to its ends as well, where it comes to rest: a lid printed open has its latch
    // there. All the way round has no ends.)
    let stops = !j.endless && j.follows.is_none() && !(j.turns() && r1 - r0 > 359.0);
    let n_stop = if stops { (AT_STOP / FINE).ceil() as usize } else { 0 };
    let windows = [(home, n_fine), (r0, n_stop), (r1, n_stop)];
    for (e, n) in windows {
        for v in (1..=n).flat_map(|k| [e + du * k as f64, e - du * k as f64]) {
            if v > r0 && v < r1 {
                vals.push(v);
            }
        }
    }
    vals.sort_by(f64::total_cmp);
    vals.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    // (A pin or a fin thinner than a step is passed between two of them.)
    if own.is_none() {
        let extra = between(&vals, travel_per_unit(j, solid), solid, &itself, &others);
        if !extra.is_empty() {
            vals.extend(extra);
            vals.sort_by(f64::total_cmp);
            vals.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        }
    }
    let within = |a: f64, b: f64| windows.iter().any(|&(e, n)| n > 0 && [a, b].iter().all(|v| (v - e).abs() <= du * n as f64 + 1e-9));
    // Runs of steps where it overlaps: from, to, worst volume, where, thickest.
    let mut hits: Vec<(String, f64, f64, f64, Vec3, f64, String)> = Vec::new();
    let mover = Swept { solid, name: &j.part };
    let alone = if own.is_none() { &others[..] } else { &[] };
    // (Every pair at once here and below: some take far longer than the rest.)
    let met = ploceus_kernel::par::map(alone, |(name, ob)| sweep(&vals, j, mover, &|v| itself(v), Swept { solid: ob, name }, &|_| Frame::WORLD));
    for ((name, ob), runs) in alone.iter().zip(met) {
        let still = Swept { solid: ob, name };
        // Pulled straight off its own thread: it is screwed on, and nothing bends.
        if !runs.is_empty() && j.kind == JointKind::Slide && let Some((a, b)) = threads_shared(ev, j, name) {
            let at = if j.point.length() < 1e-9 { "{x: 0, y: 0, z: 0}".to_string() } else { format!("{{x: {}, y: {}, z: {}}}", trim(r2(a.origin.x)), trim(r2(a.origin.y)), trim(r2(a.origin.z))) };
            model.notes.push(crate::Note::new("N0300", format!(
                "motion: {}: `{}` is screwed onto `{name}` (`{}.{}` in `{name}.{}`), so it does not slide off: write its joint as a screw, `{} screw {} at {at} lead {} range [0, {}]`",
                j.describe(), j.part, j.part, a.feature, b.feature, j.part, dir_name(j.axis), trim(a.pitch), trim((a.len.min(b.len) / a.pitch).ceil() * 360.0)
            )));
            snapped.push((j.part.clone(), name.clone()));
            continue;
        }
        for (ka, kb, w, c, thin, at) in runs {
            if own_shaft(ev, j, name, &at) || own_thread(ev, j, mover, still, &some_of(ka, kb).map(|k| itself(vals[k])).collect::<Vec<_>>()) {
                continue;
            }
            let (mut a, b) = (vals[ka], vals[kb]);
            // A catch passed near the modelled pose, free on both sides of it: a snap.
            let free_sides = ka > 0 && kb + 1 < vals.len();
            let straddles = free_sides && vals[ka - 1] < home && vals[kb + 1] > home;
            let in_window = free_sides && within(vals[ka - 1], vals[kb + 1]);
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
                if thin.is_infinite() {
                    "; free on both sides, but too big to be a snap: it goes right into it".to_string()
                } else if thin > SNAP_DEPTH {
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
                a = first_touch(vals[ka - 1], a, |at| meets_at(mover, still, &at.iter().map(|&m| itself(m)).collect::<Vec<_>>()));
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
    let mut no_play: Vec<(String, String)> = Vec::new();
    let by_the_tooth = |fj: &Joint, n: usize, leader: &str, a: Swept, pose_a: &(dyn Fn(f64) -> Frame + Sync), b: Swept, pose_b: &(dyn Fn(f64) -> Frame + Sync)| -> Option<(ByTooth, Option<(String, String)>)> {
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
        let even: Vec<f64> = (0..=steps).map(|k| r0 + coarse * k as f64).collect();
        let near: Vec<f64> = if as_built { Vec::new() } else { even.iter().zip(beyond_teeth(&even, a, pose_a, (&t.0, &t.2), b, pose_b, (&g.0, &g.2))).filter(|x| x.1).map(|x| *x.0).collect() };
        if !near.is_empty() {
            // A hub that comes against the other's teeth: in even steps, wherever it is near.
            // Where it rubs time and again, a few of them tell as much as all.
            if near.len() >= 5 {
                let few: Vec<f64> = (0..5).map(|k| near[k * (near.len() - 1) / 4]).collect();
                let runs = sweep(&few, fj, a, pose_a, b, pose_b);
                let n: usize = runs.iter().map(|r| r.1 - r.0 + 1).sum();
                let beside = |on: &str| !only_teeth(ev, &own_names(ev, joints, on));
                if n >= 2 && let Some((.., w, c, thin, on)) = runs.into_iter().filter(|r| beside(&r.5)).max_by(|x, y| x.2.total_cmp(&y.2)) {
                    return Some((vec![(r0, r1, w, c, thin, format!("{on}, at {n} of 5 places looked at"))], None));
                }
            }
            at.extend(near);
            at.sort_by(f64::total_cmp);
            at.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
            return Some((sweep(&at, fj, a, pose_a, b, pose_b).into_iter().map(|(ka, kb, w, c, thin, on)| (at[ka], at[kb], w, c, thin, on)).collect(), None));
        }
        // Teeth with no play touch: a hundredth of a millimetre over a tooth is that.
        let touch = 0.01 * g.1.m * g.1.h;
        let runs = sweep(&at, fj, a, pose_a, b, pose_b);
        if !told && !runs.is_empty() && runs.iter().all(|r| r.2 <= touch) {
            return Some((Vec::new(), Some((geared.clone(), fj.part.clone()))));
        }
        Some((runs.into_iter().max_by(|x, y| x.2.total_cmp(&y.2)).map(|(_, _, w, c, thin, on)| (r0, r1, w, c, thin, on)).into_iter().collect(), None))
    };
    // Against what stands still only a follower's own angle counts: round and round, one turn
    // of it in even steps (a worm's wheel takes many turns of the worm for that).
    let own_turns: Vec<Option<Vec<f64>>> = followers
        .iter()
        .map(|(fj, ..)| {
            let value = |v: f64| poses_value(&moves, &j.part, &fj.part, v);
            let rate = value(r0 + 1.0) - value(r0);
            let round = j.endless && j.turns() && fj.turns() && fj.cam.is_none() && fj.parent.is_none() && rate.abs() > 1e-6 && (value(r0 + 180.0 / rate.abs()) - value(r0) - 180.0 * rate.signum()).abs() < 1e-6;
            round.then(|| (0..=36).map(|k| r0 + 10.0 * f64::from(k) / rate.abs()).collect())
        })
        .collect();
    let swept_f = |n: usize| Swept { solid: follower_solid(n), name: &followers[n].0.part };
    // Each follower against the driving part, against every follower before it, and against
    // what stands still.
    let pairs: Vec<(usize, Against)> = followers
        .iter()
        .enumerate()
        .flat_map(|(n, (fj, ..))| {
            // Two parts of one loop, and a loop's part against what stands still: `loops::check`.
            let its = loop_of(&fj.part);
            let leader = (its.is_none() || its != own).then_some(Against::Leader);
            let before = (0..n).filter(|&o| its.is_none() || its != loop_of(&followers[o].0.part)).map(Against::Before).collect::<Vec<_>>();
            let still = if its.is_none() { 0..others.len() } else { 0..0 };
            leader.into_iter().chain(before).chain(still.map(Against::Still)).map(move |x| (n, x)).collect::<Vec<_>>()
        })
        .collect();
    let met = ploceus_kernel::par::map(&pairs, |&(n, against)| {
        let (fj, follower) = (followers[n].0, swept_f(n));
        let pose_f = |v: f64| poses(v)[n];
        let teeth = match against {
            Against::Leader => by_the_tooth(fj, n, &j.part, mover, &|v| itself(v), follower, &pose_f),
            Against::Before(o) => by_the_tooth(fj, n, &followers[o].0.part, swept_f(o), &|v| poses(v)[o], follower, &pose_f),
            Against::Still(_) => None,
        };
        teeth.map_or_else(
            || {
                Met::Runs(match against {
                    Against::Leader => sweep(&vals, j, mover, &|v| itself(v), follower, &pose_f),
                    Against::Before(o) => sweep(&vals, fj, swept_f(o), &|v| poses(v)[o], follower, &pose_f),
                    Against::Still(k) => sweep(own_turns[n].as_ref().unwrap_or(&vals), fj, follower, &pose_f, Swept { solid: others[k].1, name: &others[k].0 }, &|_| Frame::WORLD),
                })
            },
            Met::Teeth,
        )
    });
    for (&(n, against), met) in pairs.iter().zip(met) {
        let (fj, follower) = (followers[n].0, swept_f(n));
        let pose_f = |v: f64| poses(v)[n];
        let by = |how: &str, o: usize| format!("{} ({how} {})", fj.part, followers[o].0.part);
        let runs = match met {
            Met::Teeth((teeth, touching)) => {
                let name = if let Against::Before(o) = against { by("turned by", o) } else { fj.part.clone() };
                hits.extend(teeth.into_iter().map(|(from, to, w, c, thin, at)| (name.clone(), from, to, w, c, thin, at)));
                no_play.extend(touching);
                continue;
            }
            Met::Runs(runs) => runs,
        };
        for (ka, kb, w, c, thin, at) in runs {
            let k = match against {
                Against::Leader => {
                    if nut_on_screw(ev, j, mover, follower, &some_of(ka, kb).map(|k| (vals[k], itself(vals[k]), pose_f(vals[k]))).collect::<Vec<_>>()) {
                        continue;
                    }
                    hits.push((fj.part.clone(), vals[ka], vals[kb], w, c, thin, at));
                    continue;
                }
                Against::Before(o) => {
                    let turned = fj.follows.as_ref().is_some_and(|f| f.0 == followers[o].0.part);
                    hits.push((by(if turned { "turned by" } else { "moving against" }, o), vals[ka], vals[kb], w, c, thin, at));
                    continue;
                }
                Against::Still(k) => k,
            };
            let (name, ob) = &others[k];
            let (still, at_vals) = (Swept { solid: ob, name }, own_turns[n].as_ref().unwrap_or(&vals));
            if own_shaft(ev, fj, name, &at) || own_thread(ev, fj, follower, still, &some_of(ka, kb).map(|k| pose_f(at_vals[k])).collect::<Vec<_>>()) {
                continue;
            }
            let a = if ka > 0 { first_touch(at_vals[ka - 1], at_vals[ka], |at| meets_at(follower, still, &at.iter().map(|&v| pose_f(v)).collect::<Vec<_>>())) } else { at_vals[ka] };
            let b = if kb + 1 == at_vals.len() { r1 } else { at_vals[kb] };
            hits.push((format!("{} (following {})", name, fj.part), a, b, w, c, thin, at));
        }
    }
    // Overlapping as built by no more than teeth without play touch: that is what to say.
    for (x, y) in no_play {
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
    hits.retain(|h| {
        let of: Vec<&str> = h.6.split('`').skip(1).step_by(2).filter_map(|w| w.split('.').next()).collect();
        of.len() < 2 || !ev.one_thing.iter().any(|t| of[..2].iter().all(|p| t.iter().any(|x| x == p)))
    });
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
    let checked = 1 + followers.len();
    let u = j.unit();
    let follow_note = if followers.is_empty() {
        String::new()
    } else {
        let list = followers
            .iter()
            .filter(|(f, ..)| f.follows.is_some())
            .map(|(f, r, ..)| match &f.cam {
                Some(_) if f.steps().is_some() => format!("`{}` following in steps, {}{} a turn", f.part, trim(r2(f.steps().unwrap_or_default())), f.unit()),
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
    // What it stands on is no part: a lid that swings down through the table hits nothing else.
    let under = below(ev, j, &moved, &vals, &itself);
    if hits.is_empty() && let Some((msg, _)) = &under {
        let fix = format!("raise the joint, or limit `range`; where there is no table under it there (it stands at the edge of one, or hangs), say so: `accept W0570 {} \"…\"`, or `mounted on wall`", j.part);
        ev.diags.push(Diag::warning("W0570", msg.clone(), span).path(j.part.clone()).fix(fix));
    }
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
            let stop = |end: f64, sign: f64| -> Option<(String, f64)> {
                let at: Vec<f64> = past.iter().map(|&x| end + sign * x).collect();
                let own_poses: Vec<Frame> = at.iter().map(|&v| itself(v)).collect();
                let mover = Swept { solid, name: &j.part };
                // (The nearest of all it could meet, not the first on the list.)
                let nearest = |mover: Swept, poses: &[Frame], best: &mut Option<(String, usize)>| {
                    for (name, ob) in &others {
                        let look = best.as_ref().map_or(poses.len(), |b| b.1);
                        if look == 0 {
                            return;
                        }
                        if let Some(k) = first_met(mover, Swept { solid: ob, name }, &poses[..look]) {
                            *best = Some((format!("`{}` meets `{name}`", mover.name), k));
                        }
                    }
                };
                let mut best = None;
                nearest(mover, &own_poses, &mut best);
                if own.is_some() {
                    return best.map(|b| (b.0, past[b.1]));
                }
                for (n, (fj, ..)) in followers.iter().enumerate() {
                    let f = Swept { solid: follower_solid(n), name: &fj.part };
                    let f_poses: Vec<Frame> = at.iter().map(|&v| poses(v)[n]).collect();
                    nearest(f, &f_poses, &mut best);
                    for (o, (oj, ..)) in followers[..n].iter().enumerate() {
                        // (A gear's teeth touch the other's all the time: no stop.)
                        if fj.coupling.is_some() && fj.follows.as_ref().is_some_and(|f| f.0 == oj.part) {
                            continue;
                        }
                        // Where the second is, seen from the first.
                        let rel: Vec<Frame> = at.iter().map(|&v| { let p = poses(v); seen_from(&p[o], &p[n]) }).collect();
                        let look = best.as_ref().map_or(rel.len(), |b| b.1);
                        if look == 0 {
                            break;
                        }
                        if let Some(k) = first_met(f, Swept { solid: follower_solid(o), name: &oj.part }, &rel[..look]) {
                            best = Some((format!("`{}` meets `{}`", fj.part, oj.part), k));
                        }
                    }
                }
                best.map(|b| (b.0, past[b.1]))
            };
            let at_ends: Vec<(String, Option<(String, f64)>)> = if partial {
                ploceus_kernel::par::map(&[(r0, -1.0), (r1, 1.0)], |&(e, sg)| (format!("{}{u}", trim(r2(e))), stop(e, sg)))
            } else {
                Vec::new()
            };
            let open: Vec<&str> = at_ends.iter().filter(|e| e.1.is_none()).map(|e| e.0.as_str()).collect();
            // (What meets it a little way past an end stops it there, not at the end.)
            let (mut stops, mut later) = (Vec::new(), Vec::new());
            for (end, met) in &at_ends {
                let Some((who, by)) = met else { continue };
                match past.iter().position(|x| x == by) {
                    Some(k) if k > 0 => later.push(format!("past {end} it runs on {} to {}{u} until {who}", trim(past[k - 1]), trim(*by))),
                    _ => stops.push(format!("{end} ({who})")),
                }
            }
            let stops = if stops.is_empty() { String::new() } else { format!("; stopped at {}", stops.join(" and ")) } + &later.iter().map(|l| format!("; {l}")).collect::<String>();
            let ends = match open.len() {
                0 => stops,
                // (A lid, a drawer: off is where it goes.)
                _ if !j.turns() => format!("; nothing stops it at {}: it comes free there, as a lid or a drawer that comes off should; one that must stay on needs a stop (a face it meets, a detent bump, a snug pin){stops}", open.join(" or ")),
                _ => format!(
                    "; nothing stops it at {}: it {} on past {}, so it stays at an end only if something holds it there (a face it comes to rest against, a detent bump it clicks over, a snug pin; free play does not){stops}",
                    open.join(" or "),
                    "swings",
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
                let turns = ((r1 - r0) / 36.0).round() / 10.0;
                let seen = if turns > 1.0 { format!("{} turns", trim(turns)) } else { "one turn".to_string() };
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
                model.notes.push(crate::Note::new("N0300", format!("motion: {}{follow_note}: moves freely, hits nothing{}{ends}{short}{}", j.describe(), if ends.starts_with("; stopped") { " on the way" } else { "" }, under.as_ref().map_or(String::new(), |u| u.1.clone()))));
            }
        }
    } else {
        // One warning per joint, every run in it: the dedup keeps one W0570 per line, and a
        // second collision must not wait until the first is fixed.
        hits.sort_by(|x, y| x.1.total_cmp(&y.1));
        let mut parts_msg: Vec<String> = Vec::new();
        let mut fix_for: Option<String> = None;
        // What it runs into that a joint of its own moves: it may only have to go first.
        let first = hits.iter().find_map(|h| {
            let name = h.0.split(" (").next().unwrap_or(&h.0);
            let o = joints.iter().find(|o| o.part != j.part && !moved.contains(&o.part) && !o.endless && (o.part == name || o.carries.iter().any(|c| c == name)))?;
            let end = |j: &Joint| trim(r2(if j.range.0.abs() > j.range.1.abs() { j.range.0 } else { j.range.1 }));
            // A stack: everything that goes the same way and stands further that way goes first.
            let dir = j.axis * if j.range.0.abs() > j.range.1.abs() { -1.0 } else { 1.0 };
            let high = |p: &str| ev.part_index.get(p).and_then(|&k| ev.parts[k].body.as_ref()?.bounds()).map_or(f64::NEG_INFINITY, |(a, b)| ((a + b) * 0.5).dot(dir));
            let mut stack: Vec<&Joint> = joints.iter().filter(|o| o.part != j.part && !moved.contains(&o.part) && !o.endless && o.kind == j.kind && o.parent == j.parent && o.axis.dot(j.axis).abs() > 0.999 && high(&o.part) > high(&j.part) + 1e-6).collect();
            stack.sort_by(|a, b| high(&b.part).total_cmp(&high(&a.part)));
            if stack.len() > 1 && stack.len() < 12 && stack.iter().any(|s| s.part == o.part) {
                let steps: Vec<String> = stack.iter().chain([&j]).map(|s| format!("\"{}={}\"", s.part, end(s))).collect();
                return Some(format!("if these lift out one after another, the outermost first, say so: `check sequence({})` looks all along every step; `ploceus test` runs it, and once it passes this warning is gone. Otherwise ", steps.join(", ")));
            }
            (!j.endless).then(|| format!("if `{0}` is moved out of the way first, write the order it is done in, with as many steps as it takes (one may lift a part a little and a later one lower it): `check sequence(\"{0}={1}\", \"{2}={3}\")` looks all along every step; `ploceus test` runs it, and once it passes this warning is gone. Otherwise ", o.part, end(o), j.part, end(j)))
        });
        // Gear teeth that only touch all along: made with no play between them.
        let geared = |part: &str| ev.part_index.get(part).is_some_and(|&k| !crate::mech::gears_of(ev, k).is_empty() || ev.parts[k].features.iter().any(|f| f.summary.contains("gear ") && f.summary.contains(" teeth ")));
        let or_limit = if j.endless { "" } else { ", or limit `range`" };
        let teeth_touch = hits.iter().all(|h| only_teeth(ev, &h.6)) && hits.iter().all(|h| h.3 < 1.0 && h.0.split(['(', ')', ' ']).filter(|w| geared(w)).count() + usize::from(geared(&j.part)) >= 2);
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
            // (Or a loose thing inside it: a spoon in a drawer.)
            let lies_in = || {
                let k = *ev.part_index.get(name)?;
                let ((lo, hi), (a, b)) = (ev.parts.bounds(k)?, ev.parts.bounds(pi)?);
                let q = &ev.parts[k];
                (q.given && !q.fixed && lo.x > a.x && hi.x < b.x && lo.y > a.y && hi.y < b.y && lo.z > a.z && lo.z < b.z && !joints.iter().any(|x| x.part == name)).then_some(())
            };
            if (from_start || lies_in().is_some()) && fix_for.is_none() && through.is_none() && !name.contains('(') && !follower_names.iter().any(|f| f == name) {
                fix_for = Some(name.to_string());
            }
            parts_msg.push(msg);
        }
        let snap = " If it is a snap arm that bends out of the way there, check the arm (`load 1 mm on <its tip> toward …` in a load case, `check flex_strain(<part>) <= 0.02`; a `snap_hook` is checked by itself), then `accept W0570` with that as the reason";
        let fix = match fix_for.filter(|_| first.is_none()) {
            _ if teeth_touch => "the gears' teeth touch with no play between them: give one gear of each pair `backlash: 0.15` (its teeth that much thinner); a `meshes` check on the pair says how much play it has".to_string(),
            Some(name) => format!("if `{name}` is fixed to `{p}` (screwed to it, sitting or lying in it) and moves with it, say so in the assembly: `{name} with {p}`. Otherwise make room for the motion (clearance, a chamfer or rounded edge where it swings past, the hinge axis further out){or_limit}; if one of the two is meant to bend or squash there (a spring arm, a rubber tube), say so with `soft` after its part name.{snap}", p = j.part),
            None => format!("{}make room for the motion (clearance, a chamfer or rounded edge where it swings past, the hinge axis further out){or_limit}; if one of the two is meant to bend or squash there (a spring arm, a rubber tube), say so with `soft` after its part name.{snap}", first.as_deref().unwrap_or("")),
        };
        parts_msg.extend(under.map(|u| u.0));
        let n = parts_msg.len();
        let mut msg = parts_msg.join("; ");
        if n > 1 {
            msg = format!("{msg} ({n} collisions over its range, each listed)");
        }
        ev.diags.push(Diag::warning("W0570", msg, span).path(j.part.clone()).fix(fix));
        model.notes.push(crate::Note::new("N0300", format!("motion: {}: see W0570", j.describe())));
    }
    checked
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

/// The way `a` is pushed off `b` past a thin catch, and how deep that is (`push_snap`).
pub(crate) fn push_off(a: &Body, b: &Body) -> Option<(Vec3, f64)> {
    let (ba, bb) = (a.bounds()?, b.bounds()?);
    crate::cache::memo(|| Fp::new("push off").key(crate::reads::body_key(a)).key(crate::reads::body_key(b)).end(), || push_snap(a, b, ba, bb).map(|s| (s.d, s.depth)))
}

/// Which of the two gives at that catch (0: `a`), and how much that strains it; none when it is
/// too stiff to (as W0585 says).
pub(crate) fn gives(a: &Body, b: &Body, rigid: [bool; 2]) -> Option<(usize, f64)> {
    let (Some(ba), Some(bb)) = (a.bounds(), b.bounds()) else { return None };
    crate::cache::memo(
        || Fp::new("what gives at a snap").key(crate::reads::body_key(a)).key(crate::reads::body_key(b)).int(rigid[0] as usize + 2 * rigid[1] as usize).end(),
        || push_snap(a, b, ba, bb).and_then(|s| snap_strain(a, b, &s, rigid)).map(|x| (x.3, x.2)),
    )
    .filter(|x| x.1 <= SNAP_STRAIN_MAX)
}

/// Where a part is thick: its mesh, and the middles of balls of `BALL` mm that lie just inside its
/// surface.
struct Thick {
    bvh: crate::checks::Bvh,
    tree: crate::TriTree,
    balls: Vec<Vec3>,
}

impl Thick {
    /// (A ball wider than the deepest catch that bends past is too deep, whichever way it is crossed.)
    const BALL: f64 = 0.6 * PUSH_SNAP_DEPTH;

    fn new(b: &Body) -> Thick {
        let m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.4 });
        let tree = crate::TriTree::new(&m);
        let stride = (m.triangles.len() / 400).max(1);
        let middles: Vec<Vec3> = m.triangles.iter().step_by(stride).filter_map(|t| {
            let [a, b, c] = t.map(|i| m.positions[i as usize]);
            Some((a + b + c) / 3.0 - (b - a).cross(c - a).try_normalized()? * (Self::BALL + 0.02))
        }).collect();
        let mut out = Thick { bvh: crate::checks::Bvh::new(m), tree, balls: Vec::new() };
        out.balls = middles.into_iter().filter(|&p| out.holds(p)).collect();
        out
    }
    /// Whether the ball round `p` is all inside the part (but for what its mesh is off by).
    fn holds(&self, p: Vec3) -> bool {
        self.bvh.may_hold(p) && self.bvh.holds(p) && self.tree.nearest_tri(p, Self::BALL - 0.05).is_none()
    }
    /// Whether `self`, moved by `by`, and `other` share a whole ball.
    fn meets(&self, other: &Thick, by: Vec3) -> bool {
        self.balls.iter().any(|&p| other.holds(p + by)) || other.balls.iter().any(|&p| self.holds(p - by))
    }
}

fn push_snap(a: &Body, b: &Body, ba: (Vec3, Vec3), bb: (Vec3, Vec3)) -> Option<PushSnap> {
    let dirs = [v3(0.0, 0.0, 1.0), v3(0.0, 0.0, -1.0), v3(1.0, 0.0, 0.0), v3(-1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, -1.0, 0.0)];
    // Each way's steps: how many, and how long.
    let ways: Vec<(Vec3, usize, f64)> = dirs
        .into_iter()
        .filter_map(|d| {
            let k = if d.x != 0.0 { 0 } else if d.y != 0.0 { 1 } else { 2 };
            let len = if d[k] > 0.0 { bb.1[k] - ba.0[k] } else { ba.1[k] - bb.0[k] } + 0.1;
            let n = ((len / 0.5).ceil() as usize).clamp(1, 40);
            (len > 0.0).then_some((d, n, len / n as f64))
        })
        .collect();
    // One step that catches too deep rules its way out, wherever along it, and most ways of parts
    // that are locked fall at one of the first: they are taken in turn, those next to where the part
    // sits and then from all over the way, until the way is ruled out or has let a few catches pass.
    let order = |n: usize| -> Vec<usize> {
        let mut all: Vec<usize> = (1..=n).collect();
        all.sort_by_key(|&i| if i < 5 { i as u32 } else { 100 + (((i * 64 / (n + 1)) as u32) << 26).reverse_bits() });
        all
    };
    type Catch = (f64, Vec3, Vec3);
    let catch = |w: usize, i: usize| -> Option<Catch> {
        let (d, _, step) = ways[w];
        let moved = a.placed(&Frame { origin: d * (step * i as f64), ..Frame::WORLD });
        let common = boolean(&moved, b, BoolOp::Intersect).ok()?;
        (mass_props(&common).volume > 1e-2).then(|| catch_at(&common, d, PUSH_SNAP_DEPTH))
    };
    let each: Vec<usize> = (0..ways.len()).collect();
    // A way along which they run into each other where both are thick is out, with nothing cut.
    let (thick_a, thick_b) = ploceus_kernel::par::both(|| Thick::new(a), || Thick::new(b));
    let first = ploceus_kernel::par::map(&each, |&w| {
        let (d, n, step) = ways[w];
        if (1..=n).any(|i| thick_a.meets(&thick_b, d * (step * i as f64))) {
            return None;
        }
        let (mut found, mut left) = (Vec::new(), order(ways[w].1).into_iter());
        while found.len() < 4
            && let Some(i) = left.next()
        {
            if let Some(c) = catch(w, i) {
                if c.0 > PUSH_SNAP_DEPTH {
                    return None;
                }
                found.push(((w, i), c));
            }
        }
        Some((found, left.collect::<Vec<usize>>()))
    });
    // What is left of the others is most likely all needed.
    let shut: Vec<std::sync::atomic::AtomicBool> = first.iter().map(|f| f.is_none().into()).collect();
    let mut caught: std::collections::BTreeMap<(usize, usize), Catch> = Default::default();
    let mut rest: Vec<(usize, usize, usize)> = Vec::new();
    for (w, (found, left)) in first.into_iter().enumerate().filter_map(|(w, f)| Some((w, f?))) {
        caught.extend(found);
        rest.extend(left.into_iter().enumerate().map(|(k, i)| (k, w, i)));
    }
    rest.sort_unstable();
    let more = ploceus_kernel::par::map(&rest, |&(_, w, i)| {
        if shut[w].load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let c = catch(w, i)?;
        if c.0 > PUSH_SNAP_DEPTH {
            shut[w].store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Some(((w, i), c))
    });
    caught.extend(more.into_iter().flatten());
    let mut best: Option<PushSnap> = None;
    for (w, &(d, _, step)) in ways.iter().enumerate() {
        if shut[w].load(std::sync::atomic::Ordering::Relaxed) {
            continue;
        }
        let mut deepest: f64 = 0.0;
        let mut here: Option<(Vec3, Vec3, Vec3)> = None;
        for (&(_, i), &(t, at, across)) in caught.range((w, 0)..(w + 1, 0)) {
            if t > deepest {
                deepest = t;
                here = Some((at, d * (step * i as f64), across));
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

/// How hard bending past a catch strains the part that gives: from the catch on, the wall's
/// thickness `t` across the push (the middle one of those along it) and how far it runs on
/// along the push, thin, before it joins thicker material (its free length `l`); a cantilever
/// bent `depth` at its end strains about 1.5 t depth / l². Of the two parts, the one that gives more. (thickness, length,
/// strain, which part: 0 for `a`, 1 for `b`.) `rigid`: a bought thing (a circuit board, a
/// bearing) that does not give: the other part does, all of it.
fn snap_strain(a: &Body, b: &Body, s: &PushSnap, rigid: [bool; 2]) -> Option<(f64, f64, f64, usize)> {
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
        if rigid[which] && !rigid[1 - which] {
            continue;
        }
        let mut body = ploceus_kernel::Rays::new(body);
        let Some((back, fwd)) = run(&mut body, p, s.across) else { continue };
        let t = back + fwd;
        // Along the wall's middle, both ways along the push: where it thickens (held there)
        // or ends (its free tip).
        let mid = p + s.across * (0.5 * (fwd - back));
        let step = 0.25;
        let mut held: Option<f64> = None;
        let mut reach = [0.0f64; 2];
        // (The catch's own ridge makes the wall thicker only where it stands: what bends is the
        // wall beyond it.)
        let mut held_by: Vec<f64> = Vec::new();
        let mut both: Vec<f64> = vec![t];
        for (k, dir) in [s.d, -s.d].into_iter().enumerate() {
            let mut along: Vec<f64> = vec![t];
            for i in 1..=200 {
                let x = step * i as f64;
                match run(&mut body, mid + dir * x, s.across) {
                    Some((bk, fw)) if bk + fw > 2.0 * along.iter().copied().fold(t, f64::min) => {
                        if held.is_none_or(|h| x < h) {
                            held = Some(x);
                            held_by = along.clone();
                        }
                        break;
                    }
                    Some((bk, fw)) => {
                        reach[k] = x;
                        along.push(bk + fw);
                    }
                    None => break,
                }
            }
            both.extend(along);
        }
        let mut thick = if held_by.is_empty() { both } else { held_by };
        thick.sort_by(f64::total_cmp);
        let t = thick[thick.len() / 2];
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
    // (Half way round a ridge that goes all round, both axes cross it aslant: between them too.)
    let aslant: Vec<Vec3> = if let [a, b] = axes[..] { vec![(a + b).normalized(), (a - b).normalized()] } else { Vec::new() };
    let middle = m.positions.iter().fold(Vec3::ZERO, |s, &p| s + p) / m.positions.len().max(1) as f64;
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
        let Some(&(mut local, mut e)) = chords.iter().min_by(|x, y| x.0.total_cmp(&y.0)) else { continue };
        // One way across lost (a ray along an edge): the other alone would call a shallow catch
        // as deep as it is wide.
        if local.is_finite() && chords.iter().any(|c| c.0.is_infinite()) {
            if unsure.is_none_or(|u| local < u.0) {
                unsure = Some((local, p, e));
            }
            continue;
        }
        if local.is_finite() && local > depth {
            // Straight across it there: square to its face, as far as that is across the push.
            let n = n.normalized();
            let square = (n - d * n.dot(d)).try_normalized().filter(|_| n.dot(d).abs() < 0.95);
            // Or out from the middle of what goes all round.
            let out = ((p - middle) - d * (p - middle).dot(d)).try_normalized();
            for x in aslant.iter().copied().chain(square).chain(out) {
                let l = chord(p, x);
                if l < local {
                    (local, e) = (l, x);
                }
            }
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
        // (A sliver's normal is anyone's guess, and the step in would be a step out.)
        let long = (b - a).length().max((c - b).length()).max((a - c).length());
        if len < 1e-12 || len < 0.05 * long || len < 0.02 * long * long {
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

/// [`samples`] for a close fit, without those that a wavy edge (a hole across a pin) leaves nearer
/// the surface than half of that.
fn well_inside(b: &Body) -> Points {
    let (t, mut p) = samples(b, FIT_CHORD);
    let tree = crate::TriTree::new(&ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: FIT_CHORD, max_angle: 0.3 }));
    p.retain(|q| tree.nearest_tri(*q, 0.75 * 0.02).is_none());
    (t, p)
}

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

/// A part's mesh and points just inside its surface.
type Points = (crate::checks::Bvh, Vec<Vec3>);

/// Two parts that sit together, to be taken apart.
struct Near<'a> {
    i: usize,
    j: usize,
    a: &'a Body,
    b: &'a Body,
    ba: (Vec3, Vec3),
    bb: (Vec3, Vec3),
    /// The ways out tried.
    tries: Vec<Vec3>,
    /// The two bodies and those ways.
    key: crate::reads::Key,
    /// Whether one of them is not printed.
    bought: bool,
    /// Which of the two is a bought thing, and does not bend.
    rigid: [bool; 2],
}

/// How two parts come apart: each asked only when the one before says no.
struct Apart {
    /// In a straight line.
    free: bool,
    /// In two.
    two: Option<(Vec3, f64, Vec3)>,
    /// Past a catch, and how that strains the part that gives.
    push: Option<(PushSnap, Option<(f64, f64, f64, usize)>)>,
    /// How close they come, and where.
    close: (f64, Vec3),
}

impl Near<'_> {
    fn ask(&self, what: &str) -> crate::reads::Key {
        Fp::new(what).key(self.key).end()
    }
    /// What comes of the two, with the points `made` of parts (made here when not there).
    fn apart(&self, made: &std::collections::BTreeMap<usize, Points>) -> Apart {
        let &Near { i, j, a, b, ba, bb, ref tries, .. } = self;
        let mut out = Apart { free: false, two: None, push: None, close: (f64::INFINITY, Vec3::ZERO) };
        let own: [std::cell::OnceCell<Points>; 2] = Default::default();
        let points = |k: usize| if k == 0 { made.get(&i).unwrap_or_else(|| own[0].get_or_init(|| samples(a, 0.05))) } else { made.get(&j).unwrap_or_else(|| own[1].get_or_init(|| samples(b, 0.05))) };
        out.free = crate::cache::memo(
            || self.ask("free 3"),
            || {
                let ((ta, sa), (tb, sb)) = (points(0), points(1));
                if tries.iter().any(|&d| !blocked(ta, sa, tb, sb, d, ba, bb)) {
                    return true;
                }
                // A close fit (a bearing 0.01 mm loose on its shaft): meshes this coarse cut
                // further into it than the parts are apart. Asked again of meshes whose
                // chords stay nearer the surface than the points taken inside it.
                let ((ta, sa), (tb, sb)) = ploceus_kernel::par::both(|| well_inside(a), || well_inside(b));
                tries.iter().any(|&d| !blocked(&ta, &sa, &tb, &sb, d, ba, bb))
            },
        );
        if out.free {
            return out;
        }
        // Two straight moves: slid along, then out (or, going in, dropped, then slid).
        let reach = (ba.1 - ba.0).length() + (bb.1 - bb.0).length();
        out.two = crate::cache::memo(
            || self.ask("two moves"),
            || {
                let ((ta, sa), (tb, sb)) = (points(0), points(1));
                crate::removal::two_step(tb, sb, ta, sa, tries, reach)
            },
        );
        if out.two.is_some() {
            return out;
        }
        out.push = crate::cache::memo(|| Fp::new(if self.rigid[0] { "gives: b" } else if self.rigid[1] { "gives: a" } else { "gives: either" }).key(self.ask("push past a catch")).end(), || push_snap(a, b, ba, bb).map(|s| (s.clone(), snap_strain(a, b, &s, self.rigid))));
        if self.bought {
            return out;
        }
        out.close = crate::cache::memo(
            || self.ask("how close"),
            || {
                let params = ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.25 };
                let (ma, mb) = ploceus_kernel::par::both(|| ploceus_kernel::tessellate(a, &params), || ploceus_kernel::tessellate(b, &params));
                let ((d1, m1), (d2, m2)) = ploceus_kernel::par::both(|| crate::nearest(&ma, &mb, 2.0, &mut Vec::new()), || crate::nearest(&mb, &ma, 2.0, &mut Vec::new()));
                let (d, m) = if d1 <= d2 { (d1, m1) } else { (d2, m2) };
                (crate::exact_gap(a, &ma, b, &mb, m, d), m)
            },
        );
        out
    }
}

/// Parts that sit together but cannot be pulled apart in any straight line along x, y or z:
/// printed separately they cannot be put together (a pin fused inside a closed bore, a lid
/// trapped under a lip). Printed in place, every gap between them must print open.
pub(crate) fn locked(ev: &mut Ev, file: &File, snapped: &[(String, String)], slides: &[(String, Vec3)]) -> (Vec<crate::Note>, Vec<(String, String)>) {
    let mut notes: Vec<crate::Note> = Vec::new();
    let mut together: Vec<(String, String)> = Vec::new();
    let spans: Vec<Span> = file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p.name.span) } else { None }).collect();
    let soft: Vec<&str> = crate::accept::soft_parts(file);
    // `print: -y`: the side each part lies on, on the bed (`-z`, as modelled, by default).
    let sides: Vec<String> = file
        .items
        .iter()
        .filter_map(|i| if let Item::Part(p) = i { Some(p.modifiers.iter().find(|(k, _)| k.name == "print").and_then(|(_, v)| v.as_ref()).map_or("-z".to_string(), |v| v.name.clone())) } else { None })
        .enumerate()
        .map(|(i, s)| if crate::printing::pose::names_face(&s) { ev.parts.get(i).and_then(|pm| crate::printing::pose::on_face(pm, &s)).unwrap_or_else(|| "-z".into()) } else { s })
        .collect();
    // The STEP file each part is from: how the parts of one file fit each other was settled in
    // the CAD program that made it (bolts in holes of their own size, nuts on threads).
    let from: Vec<Option<&str>> = file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(crate::import::file_of(p)) } else { None }).collect();
    let mut left_out: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    let n = ev.parts.len().min(spans.len());
    let dirs = [v3(1.0, 0.0, 0.0), v3(-1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, -1.0, 0.0), v3(0.0, 0.0, 1.0), v3(0.0, 0.0, -1.0)];
    // The pairs to look at, then what comes of each, all of them at once.
    let mut pairs: Vec<Near> = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            if ev.parts[i].given && ev.parts[j].given {
                continue;
            }
            let (Some(a), Some(b)) = (&ev.parts[i].body, &ev.parts[j].body) else { continue };
            let (Some(ba), Some(bb)) = (ev.parts.bounds(i), ev.parts.bounds(j)) else { continue };
            // Only parts whose boxes meet (one inside, around or against the other).
            let gap = (0..3).map(|k| (ba.0[k] - bb.1[k]).max(bb.0[k] - ba.1[k])).fold(f64::MIN, f64::max);
            if gap > 0.5 {
                continue;
            }
            // (Of one `include`: a second copy of the file is where the design puts it.)
            if let Some(f) = from[i]
                && from[j] == Some(f)
                && ev.part_unit.get(i) == ev.part_unit.get(j)
            {
                *left_out.entry(f).or_default() += 1;
                continue;
            }
            // A lid screwed onto a jar comes off by unscrewing; one that snaps shut comes off by
            // its joint, bending past the catch.
            if crate::checks::screwed(ev, i, j) {
                continue;
            }
            if soft.iter().any(|s| *s == ev.parts[i].name || *s == ev.parts[j].name) {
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
            // Straight out along x, y or z, or along the axes of either part's features (a phone
            // leaning in a slot cut tilted comes out along the slot).
            let own = |k: usize| -> Vec<Vec3> {
                ev.parts[k].feats.iter().flat_map(|f| f.instances.iter().take(6)).flat_map(|i| {
                    let f = i.frame;
                    [f.x, -f.x, f.y, -f.y, f.z, -f.z]
                }).collect()
            };
            let mut tries: Vec<Vec3> = dirs.to_vec();
            // (And the way a joint slides either of them.)
            let slid = slides.iter().filter(|s| [i, j].iter().any(|&k| ev.parts[k].name == s.0)).flat_map(|s| [s.1, -s.1]);
            for d in own(i).into_iter().chain(own(j)).chain(slid) {
                if d.length() > 1e-9 && !tries.iter().any(|t| t.dot(d.normalized()) > 1.0 - 1e-6) {
                    tries.push(d.normalized());
                }
            }
            // And along two of their flat sides at once, where one leans (cards leaning in a slot
            // drawn leaning, from its corners).
            for d in along_leaning(a).into_iter().chain(along_leaning(b)) {
                if !tries.iter().any(|t| t.dot(d) > 1.0 - 1e-6) {
                    tries.push(d);
                }
            }
            // Every question about the two asks it of their bodies alone (and the ways tried).
            let mut h = Fp::new("two parts apart");
            h.key(ev.parts.body(i)).key(ev.parts.body(j)).int(tries.len());
            tries.iter().for_each(|d| {
                h.of(d);
            });
            pairs.push(Near { i, j, a, b, ba, bb, tries, key: h.end(), bought: ev.parts[i].given || ev.parts[j].given, rigid: [ev.parts[i].given, ev.parts[j].given] });
        }
    }
    for (f, k) in left_out {
        notes.push(crate::Note::new("N0309", format!("imported together: whether the parts of \"{f}\" come apart from each other ({k} pair{} side by side) is taken from the file, not checked; overlaps are checked, and their fit with every other part", if k == 1 { "" } else { "s" })));
    }
    // The meshes and points of the parts in a pair not looked at before.
    let mut wanted: Vec<(usize, &Body)> = pairs.iter().filter(|p| !crate::cache::remembered::<bool>(&p.ask("free"))).flat_map(|p| [(p.i, p.a), (p.j, p.b)]).collect();
    wanted.sort_unstable_by_key(|w| w.0);
    wanted.dedup_by_key(|w| w.0);
    let made: std::collections::BTreeMap<usize, Points> = wanted.iter().map(|w| w.0).zip(ploceus_kernel::par::map(&wanted, |w| samples(w.1, 0.05))).collect();
    let apart = ploceus_kernel::par::map(&pairs, |p| p.apart(&made));
    for (pair, apart) in pairs.iter().zip(apart) {
        {
            let &Near { i, j, a, b, ba, bb, ref tries, .. } = pair;
            let ask = |what: &str| pair.ask(what);
            let (na, nb) = (ev.parts[i].name.clone(), ev.parts[j].name.clone());
            let Apart { free, two, push, close } = apart;
            if free {
                continue;
            }
            // A screw drawn at its full diameter in the thread cut for it comes out by turning.
            let turns = |p: &crate::PartModel| p.given || p.threads.iter().any(|t| !t.internal && !t.real);
            if (turns(&ev.parts[i]) || turns(&ev.parts[j]))
                && ploceus_kernel::boolean(a, b, ploceus_kernel::BoolOp::Intersect).is_ok_and(|c| !c.faces.is_empty() && crate::seals::only_threads(&c, [&ev.parts[i], &ev.parts[j]]))
            {
                continue;
            }
            if let Some((d1, t, d2)) = two {
                notes.push(crate::Note::new("N0655", format!(
                    "comes apart: `{nb}` comes off `{na}` in two moves: {} {} mm, then {} (it goes on the other way round: {}, then {} {} mm)",
                    crate::checks::heading(d1), trim((t * 10.0).round() / 10.0), crate::checks::heading(d2), crate::checks::heading(-d2), crate::checks::heading(-d1), trim((t * 10.0).round() / 10.0)
                )));
                continue;
            }
            // Pushed off in a straight line past only a thin catch (a cover's ridge in a
            // groove): a snap fit, which comes apart by bending.
            if let Some((snap, strain)) = push {
                let (d, depth) = (snap.d, snap.depth);
                // Both on the bed with room all round (a chain's links): printed together, they
                // never have to go on.
                let side = sides.get(i).cloned().unwrap_or_else(|| "-z".into());
                let f = on_bed(&side);
                let foot = |b: &Body| b.placed(&f).bounds().map_or(0.0, |x| x.0.z);
                if !pair.bought && close.0 >= 0.3 - 1e-6 && close.0 < 2.0 && sides.get(j) == Some(&side) && (foot(a) - foot(b)).abs() < 0.1 {
                    let faults = crate::cache::memo(
                        || Fp::new("print in place").key(ask("")).str(&side).str(&na).str(&nb).end(),
                        || in_place_faults(&[(&na, &a.placed(&f)), (&nb, &b.placed(&f))], foot(a).min(foot(b))),
                    );
                    if faults.is_empty() {
                        together.push((na.clone(), nb.clone()));
                        notes.push(crate::Note::new("N0302", format!(
                            "print in place: `{nb}` and `{na}` interlock and print together, already assembled{}: they are {} mm apart at the closest, both stand on the bed, and nothing flat lies over a thin gap. Pulled hard {} it comes off past a catch {} mm deep",
                            if side == "-z" { String::new() } else { format!(" (printed on their {side} side)") }, trim(r2(close.0)), crate::checks::heading(-d), trim(r2(depth))
                        )));
                        continue;
                    }
                }
                // How hard that bend is, on the part that gives more.
                let bend = strain.map_or(String::new(), |(t, l, e, k)| {
                    format!(
                        "; the likelier part to give, `{}`, is about {} mm thick from there on and runs {} mm along the push before it joins thicker material: bending it {} mm strains it about {}% (printed PLA takes 1.2% each time and PETG 2%, across the layers under half of that; thinner or longer bends easier: strain goes with thickness over length squared)",
                        if k == 0 { &na } else { &nb }, trim(r1(t)), trim(r1(l)), trim(r2(depth)), if e < 0.01 { trim(r2(e * 100.0).max(0.01)) } else { trim((e * 100.0).round()) }
                    )
                });
                // (A `snap_hook` is the part that gives, and N0307 has worked its arm out.)
                let hooked = [i, j].iter().any(|&k| ev.parts[k].features.iter().any(|f| f.summary.contains("snap_hook")));
                let bend = if hooked { "; its hooks are worked out by N0307".to_string() } else { bend };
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
                            "make what bends thinner and longer (strain goes with thickness / length²: about {} mm thick over {} mm free gives under 4% for this catch), split it with a slot so a tongue flexes on its own, or make the catch shallower. If `{who}` is something that gives by itself (card, cloth, rubber), say so: `soft` after its name",
                            trim(r1((0.04 * l * l / (1.5 * depth)).min(t))), trim(r1(l))
                        )),
                    );
                }
                continue;
            }
            let (lo, hi) = ((0..3).map(|k| ba.0[k].max(bb.0[k])).collect::<Vec<_>>(), (0..3).map(|k| ba.1[k].min(bb.1[k])).collect::<Vec<_>>());
            // Locked parts can only be printed together, assembled: say what of that print
            // fails as modelled (z up, the lowest point of the pair on the bed).
            let bought = [i, j].into_iter().find(|&k| ev.parts[k].given).map(|k| ev.parts[k].name.clone());
            // (Water, soil: poured in, not put in.)
            if bought.as_deref().is_some_and(poured) {
                continue;
            }
            let side = sides.get(i).cloned().unwrap_or_else(|| "-z".into());
            let other_side = sides.get(j).cloned().unwrap_or_else(|| "-z".into());
            // (A machined finger in its bore is not printed with it either.)
            let apart_made = bought.is_some() || ![i, j].iter().all(|&k| crate::material::is_printed(&ev.parts[k]));
            let mut faults = if apart_made {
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
            if !apart_made {
                let m;
                (closest, m) = close;
                if closest < 0.3 - 1e-6 {
                    faults.insert(0, format!("they come within {} mm of each other near ({}, {}, {}), and under 0.3 mm the gap fuses", trim(r2(closest)), trim(r2(m.x)), trim(r2(m.y)), trim(r2(m.z))));
                }
            }
            if !apart_made && faults.is_empty() {
                together.push((na.clone(), nb.clone()));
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
                    let best = first_block(mover.0, mover.1, tries);
                    // A bought part is put in from above, so say what stops it lifting out too.
                    let up = if bought.is_some() && best.as_ref().is_some_and(|b| b.0.z < 0.99) { first_block(mover.0, mover.1, &[Vec3::Z]) } else { None };
                    format!("{}{}", up.map(say).unwrap_or_default(), best.map(say).unwrap_or_default())
                },
            );
            let tail = if let Some(r) = &bought {
                // A bought part is not printed: it has to go in or on, so this is a fit problem.
                format!("`{r}` cannot be put in place or taken out as modelled.{stop}")
            } else if apart_made {
                format!("They cannot be put together as modelled.{stop}")
            } else {
                format!("They can only be printed together, already assembled, and as modelled{printed} that print fails: {}.{stop}", faults.join("; "))
            };
            // Copies of a part held the same way: said once, for all of them.
            if let Some(d) = ev.diags.iter_mut().find(|d| d.code == "W0577" && d.span == spans[j]) {
                let head = "are locked together";
                if let Some(at) = d.message.find(head).map(|k| k + head.len()) {
                    if d.message[at..].starts_with(" (and ") {
                        d.message.insert_str(at + 6, &format!("`{nb}`, "));
                    } else {
                        d.message.insert_str(at, &format!(" (and `{nb}` the same way: one `accept` covers them)"));
                    }
                }
                continue;
            }
            ev.diags.push(
                Diag::warning(
                    "W0577",
                    format!(
                        "`{nb}` and `{na}` are locked together: neither comes off the other in a straight line along x, y or z or along the sides either has, the only moves tried (they interlock around x {}..{}, y {}..{}, z {}..{}). {tail}",
                        trim(r2(lo[0])), trim(r2(hi[0])), trim(r2(lo[1])), trim(r2(hi[1])), trim(r2(lo[2])), trim(r2(hi[2]))
                    ),
                    spans[j],
                )
                .fix(if apart_made {
                    "make a way in where it stops: open the cut it sits in toward the side it comes out of (a notch open to the edge instead of a closed window), or split the part that holds it, with a lid (a ring or a nut that is screwed on afterwards is a part of its own). If it goes in with a turn or a tilt (a bayonet, a cam lock), `accept W0577` with how. If it bends its way in (a zip tie, a strap, a cable), say so: `part … reference soft`. If the printed part snaps on, check the arm that bends (`load 1 mm on <arm's tip> toward …` in a load case, `check flex_strain(<part>) <= 0.02`; a `snap_hook` is checked by itself), then `accept W0577` with that as the reason".to_string()
                } else {
                    "make a way in where it stops: a separate pin pushed in from the end, an open-sided (C-shaped) knuckle that snaps on, or a lip it slides past; or, if they are printed together already assembled (print in place), keep every gap between them at least 0.3 mm, stand every part on the bed (z = 0) or on another's faces sloped 45 degrees or more, and never across a flat gap (a flat face over a 0.3 mm gap fuses as it prints). If they print better lying on another side, say so on both parts: `print: -y`. If they go together with a turn or a tilt (a bayonet, a cam lock), `accept W0577` with how. If one snaps onto the other, check the arm that bends (`load 1 mm on <arm's tip> toward …` in a load case, `check flex_strain(<part>) <= 0.02`; a `snap_hook` is checked by itself), then `accept W0577` with that as the reason".to_string()
                }),
            );
        }
    }
    (notes, together)
}

/// The ways that run along two flat sides of `b` at once where at least one of them leans, those
/// of the largest sides first, each both ways; a few of them.
fn along_leaning(b: &Body) -> Vec<Vec3> {
    let mut sides: Vec<(Vec3, f64)> = Vec::new();
    for (f, bx) in b.faces.iter().zip(b.all_face_bounds()) {
        let (ploceus_geom::Surface::Plane { frame }, Some((lo, hi))) = (&b.surfaces[f.surface.ix()], bx) else { continue };
        let size = (hi - lo).length();
        match sides.iter_mut().find(|s| s.0.dot(frame.z).abs() > 1.0 - 1e-6) {
            Some(s) => s.1 = s.1.max(size),
            None => sides.push((frame.z, size)),
        }
    }
    sides.sort_by(|a, b| b.1.total_cmp(&a.1));
    sides.truncate(6);
    let leans = |n: Vec3| n.x.abs().max(n.y.abs()).max(n.z.abs()) < 1.0 - 1e-6;
    let mut out: Vec<Vec3> = Vec::new();
    for (k, (n, _)) in sides.iter().enumerate() {
        for (m, _) in &sides[..k] {
            if (leans(*n) || leans(*m))
                && let Some(d) = n.cross(*m).try_normalized()
                && leans(d)
                && !out.iter().any(|o| o.dot(d).abs() > 1.0 - 1e-6)
                && out.len() < 8
            {
                out.extend([d, -d]);
            }
        }
    }
    out
}

/// A reference named for something that takes the shape of what it is in.
fn poured(name: &str) -> bool {
    name.split('_').any(|w| matches!(w.trim_end_matches(|c: char| c.is_ascii_digit()), "water" | "liquid" | "fluid" | "soil" | "sand" | "oil" | "tea" | "coffee" | "rice" | "gravel"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rotated(v: Vec3, axis: Vec3, by: f64) -> Vec3 {
        use ploceus_geom::math::Math;
        v * by.dcos() + axis.cross(v) * by.dsin() + axis * (axis.dot(v) * (1.0 - by.dcos()))
    }

    fn hinge(axis: Vec3, point: Vec3) -> Joint {
        let (part, kind) = ("a".to_string(), JointKind::Hinge);
        Joint { part, kind, axis, point, range: (0.0, 360.0), label: None, carries: Vec::new(), follows: None, parent: None, on: None, lead: 0.0, cam: None, coupling: None, endless: false, stops: None, roller: None, tilt: None, cone: None, span: Span::default() }
    }

    /// Where the kernel cannot tell what two parts share, that is no "nothing": it is measured. A
    /// snug pin in its hole shares nothing by that either, and a screw drawn plain only its ring.
    #[test]
    fn what_the_kernel_cannot_tell_is_measured() {
        let body = |src: &str| crate::evaluate(&format!("part a material steel {{ {src} }}\n")).parts[0].body.clone().unwrap();
        let plate = body("b = box(40, 30, h: 10)\n hole = cut cylinder(d: 8, h: 10) at {x: 0, y: 0, z: 0}");
        let (snug, wide, long) = (body("b = cylinder(d: 8, h: 10)"), body("b = cylinder(d: 9, h: 10)"), body("b = box(4, 4, h: 10)"));
        let ask = |x: &Body, by: Vec3| {
            let (x, plate) = (Solid::new(x), Solid::new(&plate));
            let at = Frame { origin: by, ..Frame::WORLD };
            let pairs = Pairs::new(&[0.0], Swept { solid: &x, name: "x" }, &|_| at, Swept { solid: &plate, name: "plate" }, &|_| Frame::WORLD);
            assert!(!pairs.met[0][0] || pairs.first(0, &at, &Frame::WORLD, |_, _| Err::<Option<()>, ()>(())).is_err());
            pairs.met[0][0].then(|| pairs.measured(0, &at, &Frame::WORLD)).flatten()
        };
        assert!(ask(&snug, Vec3::ZERO).is_none());
        let ring = ask(&wide, Vec3::ZERO).unwrap();
        assert!(ring.ring && (ring.volume - 133.5).abs() < 15.0, "{}", ring.volume);
        let hit = ask(&long, v3(12.0, 3.0, 2.0)).unwrap();
        assert!(!hit.ring && (hit.volume - 128.0).abs() < 3.0, "{}", hit.volume);
        assert!(hit.lo.distance(v3(10.0, 1.0, 2.0)) < 0.5 && hit.hi.distance(v3(14.0, 5.0, 10.0)) < 0.5, "{:?} {:?}", hit.lo, hit.hi);
    }

    /// Pushing a part off past its catch, the ways and steps taken in any order at once, finds what
    /// one step after another finds.
    #[test]
    fn a_push_is_as_step_by_step() {
        fn one_by_one(a: &Body, b: &Body, ba: (Vec3, Vec3), bb: (Vec3, Vec3)) -> Option<(Vec3, f64, Vec3, Vec3, Vec3)> {
            let mut best: Option<(Vec3, f64, Vec3, Vec3, Vec3)> = None;
            'way: for d in [Vec3::Z, -Vec3::Z, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y] {
                let k = if d.x != 0.0 { 0 } else if d.y != 0.0 { 1 } else { 2 };
                let len = if d[k] > 0.0 { bb.1[k] - ba.0[k] } else { ba.1[k] - bb.0[k] } + 0.1;
                if len <= 0.0 {
                    continue;
                }
                let n = ((len / 0.5).ceil() as usize).clamp(1, 40);
                let (mut deepest, mut here) = (0.0, None);
                for i in 1..=n {
                    let offset = d * (len / n as f64 * i as f64);
                    let Ok(common) = boolean(&a.placed(&Frame { origin: offset, ..Frame::WORLD }), b, BoolOp::Intersect) else { continue };
                    if mass_props(&common).volume <= 1e-2 {
                        continue;
                    }
                    let (t, at, across) = catch_at(&common, d, PUSH_SNAP_DEPTH);
                    if t > deepest {
                        (deepest, here) = (t, Some((d, t, at, offset, across)));
                    }
                    if deepest > PUSH_SNAP_DEPTH {
                        continue 'way;
                    }
                }
                if here.is_some() && best.is_none_or(|b| deepest < b.1) {
                    best = here;
                }
            }
            best
        }
        let (mut snaps, mut locked) = (0, 0);
        // A ridge all round a plug in a groove round its hole: from one that snaps past to one that is locked.
        for ridge in [0.3, 0.6, 0.9, 1.4, 2.5] {
            let m = crate::evaluate(&format!(
                "part cup material PLA {{\n  body = cylinder(d: 30, h: 12)\n  hole = cut hole(d: 20.2, depth: 10) on body.top\n  groove = cut cylinder(d: {}, h: 2) at {{x: 0, y: 0, z: 5}}\n}}\npart plug material PLA {{\n  stem = cylinder(d: 20, h: 13) at {{x: 0, y: 0, z: 2.1}}\n  ridge = add cylinder(d: {}, h: 1.6) at {{x: 0, y: 0, z: 5.2}}\n}}\n",
                20.4 + 2.0 * ridge, 20.0 + 2.0 * ridge
            ));
            let [cup, plug] = ["cup", "plug"].map(|n| m.parts.iter().find(|p| p.name == n).and_then(|p| p.body.clone()).expect("builds"));
            for (a, b) in [(&cup, &plug), (&plug, &cup)] {
                let (ba, bb) = [a, b].map(|x| x.bounds().map(|x| (x.0, x.1)).unwrap()).into();
                let got = push_snap(a, b, ba, bb).map(|s| (s.d, s.depth, s.at, s.offset, s.across));
                assert_eq!(got, one_by_one(a, b, ba, bb), "ridge {ridge}");
                if got.is_some() { snaps += 1 } else { locked += 1 }
            }
        }
        assert!(snaps >= 4 && locked >= 2, "{snaps} {locked}");
    }

    /// A sweep asked part by part, and only at one step where every step is alike, must find what
    /// each side joined to one solid and asked at every step gives.
    #[test]
    fn part_by_part_is_as_joined() {
        let m = crate::evaluate(
            "design t \"\"\npart arm material PLA {\n  b = box(40, 8, 6) at {x: 20, y: 0, z: 0}\n  e = add cylinder(d: 12, h: 6) at {x: 0, y: 0, z: 0}\n}\n\
             part knob material PLA {\n  k = cylinder(d: 10, h: 12) at {x: 34, y: 0, z: 4}\n}\n\
             part post material PLA {\n  p = cylinder(d: 8, h: 30) at {x: 0, y: 34, z: -10}\n}\n\
             part wall material PLA {\n  w = box(6, 30, 30) at {x: -38, y: 4, z: -6}\n}\n\
             part shaft material PLA {\n  s = cylinder(d: 12.4, h: 30) at {x: 0, y: 0, z: -20}\n}\n",
        );
        let body = |n: &str| m.parts.iter().find(|p| p.name == n).and_then(|p| p.body.as_ref()).unwrap_or_else(|| panic!("{n}: {:?}", m.diags));
        let solids: Vec<Solid> = ["arm", "knob", "post", "wall", "shaft"].iter().map(|n| Solid::new(body(n))).collect();
        let [arm, knob, post, wall, shaft] = &solids[..] else { unreachable!() };
        let j = hinge(Vec3::Z, Vec3::ZERO);
        let vals: Vec<f64> = (0..73).map(|k| 5.0 * k as f64).collect();
        let turned = |v: f64| {
            let by = v.to_radians();
            Frame { x: rotated(Vec3::X, Vec3::Z, by), y: rotated(Vec3::Y, Vec3::Z, by), ..Frame::WORLD }
        };
        let still = |_: f64| Frame::WORLD;
        let (moving, frame, all) = (Solid::with(arm, &[knob]).unwrap(), Solid::with(post, &[wall]).unwrap(), Solid::with(post, &[wall, shaft]).unwrap());
        let mut found = Vec::new();
        for (a, b) in [(&moving, &frame), (&moving, &all), (arm, shaft), (knob, &frame), (&moving, wall)] {
            let (sa, sb) = (Swept { solid: a, name: "a" }, Swept { solid: b, name: "b" });
            let got = runs(&vals, &j, sa, &turned, sb, &still, true);
            let each: Vec<Option<(f64, Vec3, f64, Body)>> = vals.iter().map(|&v| overlap_moving(&a.joined().placed(&turned(v)), b.joined(), &j).unwrap()).collect();
            let mut k = 0;
            for r in &got {
                while each[k].is_none() {
                    k += 1;
                }
                assert_eq!(k, r.0, "where it starts");
                let hits: Vec<_> = each[k..].iter().map_while(|h| h.as_ref()).collect();
                assert_eq!(k + hits.len() - 1, r.1, "where it ends");
                let most = hits.iter().map(|h| h.0).fold(0.0, f64::max);
                assert!((most - r.2).abs() < 1e-6 * most, "{most} and {}", r.2);
                let thin = hits.iter().map(|h| h.2).fold(0.0, f64::max);
                // (Too deep to be a snap, and it is not measured how much deeper.)
                assert!((thin - r.4).abs() < 1e-3 || thin.min(r.4) > SNAP_DEPTH, "{thin} and {}", r.4);
                k = r.1 + 1;
            }
            assert!(each[k..].iter().all(|h| h.is_none()), "nothing missed");
            found.push(got.len());
        }
        assert_eq!(found, [2, 1, 1, 2, 1], "one all the way round on the tight shaft, the others in passing");
    }
}
