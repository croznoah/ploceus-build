//! Mechanism kinematics and forces through mechanisms.
//!
//! A mechanism is links (rigid parts, optionally with meshes and masses) joined by joints:
//! revolute, prismatic, cylindrical, screw (lead), ball, and couplings between joint values:
//! gear pairs (ratio), belts (ratio), coupled joints (ratio and offset), rack and pinion (a
//! coupling between a turn and a slide) and cam-followers (a lift profile). Drive one joint
//! and the rest is traced: every link's pose at every step, each joint's range, the positions
//! where another joint stops and turns back (toggle positions: dead points when driven from
//! that joint), where the driver itself cannot go on (two links line up), collisions and the
//! closest approach between parts over the cycle, and where parts rub and how far.
//!
//! Solving: every link's pose is unknown (6 numbers); joints are equations on poses. Newton
//! steps use the minimum-norm least-squares solution of the linearised equations, so the
//! redundant equations of a planar linkage built in 3D are harmless, and loose motions stay
//! where they are. Each step starts from the tangent prediction, so the linkage stays on the
//! branch it was assembled in.
//!
//! Forces (quasi-static): loads (forces, torques, joint efforts, weight) are balanced by the
//! joint equations' multipliers, Jᵀλ + Q = 0, which gives the input effort and every joint's
//! reaction force and moment. The input effort equals the virtual-work answer (the load's
//! power over the input's speed: Jacobian transpose). Joint friction (μ on a pin radius)
//! adds its loss.
//!
//! Units: mm, rad (degrees in report text), N, N·mm, kg.

pub mod dense;
pub mod momentum;

use ploceus_geom::math::Math;
use crate::dynamics::mesh::Aabb;
use crate::dynamics::{Collider, Mat3, Pose, Quat, TriMesh};
use dense::{Factor, Mat, lstsq};
use ploceus_geom::{Vec2, Vec3, v2};
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

/// A rigid part of a mechanism. Links are given where they are assembled (their pose is the
/// identity at the start).
#[derive(Clone, Debug)]
pub struct Link {
    pub name: String,
    pub mesh: Option<TriMesh>,
    /// kg (for weight loads).
    pub mass: f64,
    /// Centre of mass at assembly (mm).
    pub center: Vec3,
    /// About that centre, at assembly (kg·mm²): for runs with momentum.
    pub inertia: Mat3,
}

impl Link {
    pub fn new(name: &str) -> Link {
        Link { name: name.into(), mesh: None, mass: 0.0, center: Vec3::ZERO, inertia: Mat3([[0.0; 3]; 3]) }
    }
    /// With a mesh of the given density (g/cm³): mass and centre come from it.
    pub fn with_mesh(name: &str, mesh: TriMesh, density: f64) -> Link {
        let m = mesh.mass();
        Link { name: name.into(), mass: m.volume.max(0.0) * density * 1e-6, center: m.centroid, inertia: m.inertia.scale(density * 1e-6), mesh: Some(mesh) }
    }
}

/// How a cam's follower touches it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Follower {
    /// A point on the follower's line.
    Knife,
    /// A flat face across the follower's line.
    Flat,
    /// A roller of this radius (mm) centred on the follower's line.
    Roller(f64),
}

#[derive(Clone, Debug)]
pub enum CamProfile {
    /// (cam angle rad, lift mm or the follower's angle rad), repeating every turn; linear between
    /// points. One written out over the whole turn goes on from its end in the next.
    Table(Vec<(f64, f64)>),
    /// The cam's outline in its own plane (mm, about its axis, at cam angle 0), the follower
    /// kind, and the direction of the follower's line in that plane (rad).
    Outline { points: Vec<Vec2>, follower: Follower, direction: f64 },
}

impl CamProfile {
    /// Follower position along its line (mm) at cam angle `theta`.
    pub fn lift(&self, theta: f64) -> f64 {
        match self {
            CamProfile::Table(t) => {
                if t.is_empty() {
                    return 0.0;
                }
                let th = theta.rem_euclid(TAU);
                let n = t.len();
                // Written out over the whole turn: the next turn goes on from where this ends.
                if t[n - 1].0 - t[0].0 >= TAU - 1e-9 {
                    let k = t.windows(2).position(|w| th <= w[1].0).unwrap_or(n - 2);
                    let ((a0, l0), (a1, l1)) = (t[k], t[k + 1]);
                    return (theta / TAU).floor() * (t[n - 1].1 - t[0].1) + l0 + (l1 - l0) * (th - a0) / (a1 - a0);
                }
                for k in 0..n {
                    let (a0, l0) = t[k];
                    let (mut a1, l1) = t[(k + 1) % n];
                    if k + 1 == n {
                        a1 += TAU;
                    }
                    let (mut x, a0n) = (th, a0.rem_euclid(TAU));
                    if x < a0n {
                        x += TAU;
                    }
                    if x >= a0n && x <= a0n + (a1 - a0) {
                        let f = if a1 > a0 { (x - a0n) / (a1 - a0) } else { 0.0 };
                        return l0 + (l1 - l0) * f;
                    }
                }
                t[0].1
            }
            CamProfile::Outline { points, follower, direction } => {
                let (s, c) = (direction - theta).dsin_cos();
                let d = v2(c, s);
                let dp = v2(-s, c);
                let n = points.len();
                let area: f64 = (0..n).map(|i| points[i].cross(points[(i + 1) % n])).sum();
                let ccw = area >= 0.0;
                let mut best = f64::NEG_INFINITY;
                match *follower {
                    Follower::Flat => {
                        for p in points {
                            best = best.max(p.dot(d));
                        }
                    }
                    Follower::Knife | Follower::Roller(_) => {
                        let r = if let Follower::Roller(r) = *follower { r } else { 0.0 };
                        for i in 0..n {
                            let (p, q) = (points[i], points[(i + 1) % n]);
                            // Vertex: the roller centre where it touches the corner.
                            let (x, y) = (p.dot(d), p.dot(dp));
                            if y.abs() <= r {
                                best = best.max(x + (r * r - y * y).sqrt());
                            }
                            // Edge offset outward by r, crossed by the line.
                            let e = q - p;
                            let Some(len) = (e.length() > 1e-15).then(|| e.length()) else { continue };
                            let nrm = if ccw { v2(e.y, -e.x) / len } else { v2(-e.y, e.x) / len };
                            let (p2, q2) = (p + nrm * r, q + nrm * r);
                            let (y0, y1) = (p2.dot(dp), q2.dot(dp));
                            if (y0 <= 0.0 && y1 >= 0.0) || (y0 >= 0.0 && y1 <= 0.0) {
                                let f = if (y1 - y0).abs() > 1e-15 { -y0 / (y1 - y0) } else { 0.0 };
                                let pt = p2 + (q2 - p2) * f;
                                best = best.max(pt.dot(d));
                            }
                        }
                    }
                }
                best
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum JointKind {
    /// Turns about `axis` through the point. Value: angle (rad).
    Revolute { axis: Vec3 },
    /// Slides along `axis`. Value: distance (mm).
    Prismatic { axis: Vec3 },
    /// Turns about and slides along `axis`. Value: angle (rad).
    Cylindrical { axis: Vec3 },
    /// Turns about `axis` and advances `lead` mm per turn (right-handed for lead > 0). Value: angle.
    Screw { axis: Vec3, lead: f64 },
    /// Shares a point, turns any way. No single value.
    Ball,
    /// Gear pair: joint `driven` = `ratio` × joint `driver` (external spur gears: −z1/z2).
    Gear { driver: usize, driven: usize, ratio: f64 },
    /// Belt or chain: like a gear pair, same direction (ratio = r1/r2).
    Belt { driver: usize, driven: usize, ratio: f64 },
    /// Any linear coupling: `driven` = `ratio` × `driver` + `offset` (rack and pinion: a slide
    /// coupled to a turn with ratio = pitch radius, mm/rad).
    Coupled { driver: usize, driven: usize, ratio: f64, offset: f64 },
    /// Cam on revolute joint `cam` pushing the follower on slide joint `follower`:
    /// follower value = lift(cam angle) − lift(0).
    Cam { cam: usize, follower: usize, profile: CamProfile },
}

/// What a coupling goes through, for what that pushes its two joints with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Through {
    /// Teeth: across the line between the two, and apart.
    Teeth,
    /// A belt: together. How far off its own joint it runs on what is driven, mm.
    Belt { r: f64 },
}

/// Teeth press on each other this far off square to the line between them, as they nearly all do: 20 degrees, its tangent.
const LEAN: f64 = 0.364;
/// The two runs of a belt pull this much as hard as what it drives needs: the slack one has to be kept tight.
const BOTH_RUNS: f64 = 1.5;

/// A joint between link `a` (or the ground, `None`) and link `b`, through `point` (mm, at
/// assembly). Couplings (gear, belt, coupled, cam) join joints, not links: `a`, `b` unused.
#[derive(Clone, Debug)]
pub struct JointSpec {
    pub name: String,
    pub a: Option<usize>,
    pub b: usize,
    pub point: Vec3,
    pub kind: JointKind,
    /// Friction: coefficient and pin (or bearing) radius in mm. Adds μ·r·|reaction| against
    /// the joint's motion. Of a slide the length it is guided on (0: not known), of gears how much of what
    /// goes through them is lost, and 0.
    pub friction: Option<(f64, f64)>,
    /// Of a coupling.
    pub through: Option<Through>,
}

impl JointSpec {
    fn link_joint(name: &str, a: Option<usize>, b: usize, point: Vec3, kind: JointKind) -> JointSpec {
        JointSpec { name: name.into(), a, b, point, kind, friction: None, through: None }
    }
    pub fn revolute(name: &str, a: Option<usize>, b: usize, point: Vec3, axis: Vec3) -> JointSpec {
        Self::link_joint(name, a, b, point, JointKind::Revolute { axis: axis.normalized() })
    }
    pub fn prismatic(name: &str, a: Option<usize>, b: usize, point: Vec3, axis: Vec3) -> JointSpec {
        Self::link_joint(name, a, b, point, JointKind::Prismatic { axis: axis.normalized() })
    }
    pub fn cylindrical(name: &str, a: Option<usize>, b: usize, point: Vec3, axis: Vec3) -> JointSpec {
        Self::link_joint(name, a, b, point, JointKind::Cylindrical { axis: axis.normalized() })
    }
    pub fn screw(name: &str, a: Option<usize>, b: usize, point: Vec3, axis: Vec3, lead: f64) -> JointSpec {
        Self::link_joint(name, a, b, point, JointKind::Screw { axis: axis.normalized(), lead })
    }
    pub fn ball(name: &str, a: Option<usize>, b: usize, point: Vec3) -> JointSpec {
        Self::link_joint(name, a, b, point, JointKind::Ball)
    }
    fn coupling(name: &str, kind: JointKind) -> JointSpec {
        JointSpec { name: name.into(), a: None, b: usize::MAX, point: Vec3::ZERO, kind, friction: None, through: None }
    }
    pub fn gear(name: &str, driver: usize, driven: usize, ratio: f64) -> JointSpec {
        Self::coupling(name, JointKind::Gear { driver, driven, ratio })
    }
    pub fn belt(name: &str, driver: usize, driven: usize, ratio: f64) -> JointSpec {
        Self::coupling(name, JointKind::Belt { driver, driven, ratio })
    }
    pub fn coupled(name: &str, driver: usize, driven: usize, ratio: f64, offset: f64) -> JointSpec {
        Self::coupling(name, JointKind::Coupled { driver, driven, ratio, offset })
    }
    pub fn cam(name: &str, cam: usize, follower: usize, profile: CamProfile) -> JointSpec {
        Self::coupling(name, JointKind::Cam { cam, follower, profile })
    }
    pub fn with_friction(mut self, mu: f64, radius: f64) -> JointSpec {
        self.friction = Some((mu, radius));
        self
    }
    /// A coupling by teeth or a belt, whose two joints take what those push them with.
    pub fn with_through(mut self, through: Through) -> JointSpec {
        self.through = Some(through);
        self
    }
    pub fn is_coupling(&self) -> bool {
        matches!(self.kind, JointKind::Gear { .. } | JointKind::Belt { .. } | JointKind::Coupled { .. } | JointKind::Cam { .. })
    }
    fn axis(&self) -> Option<Vec3> {
        match self.kind {
            JointKind::Revolute { axis } | JointKind::Prismatic { axis } | JointKind::Cylindrical { axis } | JointKind::Screw { axis, .. } => Some(axis),
            _ => None,
        }
    }
    /// Whether the joint has a single value, and if it is an angle.
    pub fn value_kind(&self) -> Option<bool> {
        match self.kind {
            JointKind::Revolute { .. } | JointKind::Cylindrical { .. } | JointKind::Screw { .. } => Some(true),
            JointKind::Prismatic { .. } => Some(false),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Mechanism {
    pub links: Vec<Link>,
    pub joints: Vec<JointSpec>,
    /// The fixed frame's own mesh (for collisions and rubbing), if any.
    pub ground_mesh: Option<TriMesh>,
    pub ground_name: String,
}

/// Mechanism state at one driver value.
#[derive(Clone, Debug)]
pub struct Sample {
    pub drive: f64,
    pub poses: Vec<Pose>,
    /// Each joint's value (None for ball joints and couplings).
    pub values: Vec<Option<f64>>,
    /// Each joint's rate per unit of driver motion.
    pub rates: Vec<Option<f64>>,
    /// Each link's motion per unit of driver motion: (velocity of its pose origin, i.e. of the
    /// world point that was at the origin at assembly, and spin).
    pub twists: Vec<(Vec3, Vec3)>,
}

#[derive(Clone, Debug)]
pub struct Extreme {
    pub joint: usize,
    pub value: f64,
    pub drive_at: f64,
    pub max: bool,
}

/// The driver cannot go on.
#[derive(Clone, Debug)]
pub struct Lock {
    pub at: f64,
    /// Links that line up there, and the joint between them.
    pub aligned: Option<(String, String, String)>,
}

#[derive(Clone, Debug)]
pub struct Collision {
    pub a: String,
    pub b: String,
    pub first: f64,
    pub last: f64,
    pub depth: f64,
    pub point: Vec3,
    pub drive_at_deepest: f64,
}

#[derive(Clone, Debug)]
pub struct Clearance {
    pub a: String,
    pub b: String,
    pub gap: f64,
    pub drive_at: f64,
    pub point: Vec3,
}

#[derive(Clone, Debug)]
pub struct Rub {
    pub a: String,
    pub b: String,
    /// Region centre on `a` at assembly (mm).
    pub at: Vec3,
    /// Sliding distance over the sweep (mm).
    pub sliding: f64,
}

#[derive(Clone, Debug)]
pub struct SweepSettings {
    pub steps: usize,
    /// Parts closer than this (mm) count as touching (rubbing); deeper overlap is a collision.
    pub touch: f64,
    /// Report the closest approach between parts that come within this (mm).
    pub near: f64,
    /// Check collisions between parts joined to each other everywhere. Off by default: a pin
    /// overlaps its hole by its modelled fit, so within `joint_zone` (mm) of a hinge's axis or a
    /// ball's centre overlap is not a collision, parts that slide on each other may overlap as
    /// deep as they do as built, and a screw is not checked against its nut.
    pub joined_collisions: bool,
    pub joint_zone: f64,
    /// Rubbing regions are cells this size (mm).
    pub cell: f64,
    /// Check collisions and rubbing on every n-th sample.
    pub mesh_every: usize,
}

impl Default for SweepSettings {
    fn default() -> Self {
        SweepSettings { steps: 360, touch: 0.05, near: 2.0, joined_collisions: false, joint_zone: 6.0, cell: 2.0, mesh_every: 1 }
    }
}

#[derive(Clone, Debug)]
pub struct Sweep {
    pub drive: usize,
    pub requested: (f64, f64),
    pub reached: (f64, f64),
    pub samples: Vec<Sample>,
    /// Free motions of the undriven mechanism (1 for a linkage moved by one input).
    pub mobility: usize,
    /// Equations that repeat others (a planar linkage built in 3D has some; harmless).
    pub redundant: usize,
    pub lock: Option<Lock>,
    /// A full turn of the driver was asked for and made; `closes`: it came back to where it started.
    pub full_turn: bool,
    pub closes: bool,
    pub ranges: Vec<Option<(f64, f64)>>,
    pub extremes: Vec<Extreme>,
    pub collisions: Vec<Collision>,
    pub clearances: Vec<Clearance>,
    pub rubbing: Vec<Rub>,
    pub warnings: Vec<String>,
    names: Vec<String>,
    angular: Vec<Option<bool>>,
    notes: Vec<String>,
}

/// One load on the mechanism for force analysis.
#[derive(Clone, Debug)]
pub enum Load {
    /// Force (N) at a point (mm, at assembly) of a link.
    Force { link: usize, point: Vec3, force: Vec3 },
    /// Torque (N·mm) on a link.
    Torque { link: usize, torque: Vec3 },
    /// Effort along a joint's value (N·mm for turns, N for slides), e.g. a return spring.
    Effort { joint: usize, effort: f64 },
    /// Weight of every link with mass, in gravity `g` (mm/s²).
    Weight { g: Vec3 },
}

#[derive(Clone, Debug)]
pub struct Reaction {
    pub joint: usize,
    /// Force on link `b` from link `a` through the joint (N). Couplings: zero.
    pub force: Vec3,
    /// Moment the joint carries about its point (N·mm), e.g. a pin's bending, or for a coupling
    /// the effort it passes on (N·mm or N).
    pub moment: f64,
}

#[derive(Clone, Debug)]
pub struct Statics {
    /// Effort the driver must apply (along its value) to hold the loads (N·mm or N).
    pub drive_effort: f64,
    /// Extra effort joint friction adds when moving (to move forward: drive + friction).
    pub friction_effort: f64,
    pub reactions: Vec<Reaction>,
    /// Load the joints cannot carry (non-zero when the loads can move a free motion).
    pub unbalanced: f64,
}

// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tag {
    Force(usize),
    Moment(usize),
    Couple(usize),
    Drive,
    /// Holds a link's idle spin (about the line through its ball joints) at its start: not a
    /// joint, so it carries no load.
    Gauge,
}

/// Some rows of a [`Solver`]'s residual.
#[derive(Clone, Copy)]
enum Equation {
    /// A joint's own.
    Joint(usize),
    /// A gear's, a belt's, a cam's.
    Couple(usize),
    /// The idle spin held (its place in `Solver::idle`).
    Gauge(usize),
    /// The driver, and its value.
    Drive(usize, f64),
}

struct Solver<'a> {
    m: &'a Mechanism,
    /// Length that makes turns comparable with moves (mm per rad).
    scale: f64,
    /// Perpendiculars to each joint's axis (at assembly), for alignment and angle.
    perp: Vec<(Vec3, Vec3)>,
    /// Each link's own centre (link coordinates): the mean of its joint points. A link's
    /// variables are the motion of this point and its turn about it, so the minimum-norm step
    /// measures motion where the link is; a link free to spin about the line through its joints
    /// (a coupler between two ball joints) then does not drift round as the mechanism moves.
    centers: Vec<Vec3>,
    /// Links joined only by ball joints whose centres lie on one line (a coupler between two
    /// ball joints): (link, two points on the line in link coordinates). Such a link can spin
    /// about that line without moving anything else; a gauge equation holds that spin at 0
    /// (relative to the line's shortest turn from where it started), so it neither counts as a
    /// loose motion nor drifts round over a cycle.
    idle: Vec<(usize, Vec3, Vec3)>,
}

fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}

impl<'a> Solver<'a> {
    fn new(m: &'a Mechanism) -> Solver<'a> {
        let mut lo = Aabb::EMPTY;
        for j in &m.joints {
            if !j.is_coupling() {
                lo.add(j.point);
            }
        }
        for l in &m.links {
            lo.add(l.center);
        }
        let scale = if lo.lo.x.is_finite() { lo.diagonal().max(1.0) } else { 1.0 };
        let perp = m
            .joints
            .iter()
            .map(|j| {
                let ax = j.axis().unwrap_or(Vec3::Z);
                let u = ax.any_perpendicular().normalized();
                (u, ax.cross(u))
            })
            .collect();
        let centers = (0..m.links.len())
            .map(|i| {
                let pts: Vec<Vec3> = m.joints.iter().filter(|j| !j.is_coupling() && (j.a == Some(i) || j.b == i)).map(|j| j.point).collect();
                if pts.is_empty() { m.links[i].center } else { pts.iter().fold(Vec3::ZERO, |a, &p| a + p) / pts.len() as f64 }
            })
            .collect();
        let mut idle = Vec::new();
        for i in 0..m.links.len() {
            let js: Vec<&JointSpec> = m.joints.iter().filter(|j| !j.is_coupling() && (j.a == Some(i) || j.b == i)).collect();
            if js.len() < 2 || !js.iter().all(|j| matches!(j.kind, JointKind::Ball)) {
                continue;
            }
            let p1 = js[0].point;
            let Some(p2) = js.iter().map(|j| j.point).find(|p| (*p - p1).length() > 1e-6 * scale) else { continue };
            let d = (p2 - p1).normalized();
            if js.iter().all(|j| {
                let v = j.point - p1;
                (v - d * v.dot(d)).length() < 1e-6 * scale
            }) {
                idle.push((i, p1, p2));
            }
        }
        Solver { m, scale, perp, centers, idle }
    }

    /// Link `i`'s centre in the world.
    fn center(&self, poses: &[Pose], i: usize) -> Vec3 {
        poses[i].to_world(self.centers[i])
    }

    fn pose(poses: &[Pose], l: Option<usize>) -> Pose {
        l.map(|i| poses[i]).unwrap_or(Pose::IDENT)
    }

    /// Joint value, unwrapped near `hint` for angles.
    fn value(&self, poses: &[Pose], j: usize, hint: f64) -> Option<f64> {
        let js = &self.m.joints[j];
        let (pa, pb) = (Self::pose(poses, js.a), Self::pose(poses, Some(js.b).filter(|&b| b != usize::MAX)));
        match js.kind {
            JointKind::Revolute { axis } | JointKind::Cylindrical { axis } | JointKind::Screw { axis, .. } => {
                let ax = pa.dir_to_world(axis);
                let (u, _) = self.perp[j];
                let (ua, ub) = (pa.dir_to_world(u), pb.dir_to_world(u));
                let raw = ua.cross(ub).dot(ax).datan2(ua.dot(ub));
                Some(hint + wrap(raw - hint))
            }
            JointKind::Prismatic { axis } => Some((pb.to_world(js.point) - pa.to_world(js.point)).dot(pa.dir_to_world(axis))),
            _ => None,
        }
    }

    fn slide(&self, poses: &[Pose], j: usize) -> f64 {
        let js = &self.m.joints[j];
        let (pa, pb) = (Self::pose(poses, js.a), Self::pose(poses, Some(js.b)));
        (pb.to_world(js.point) - pa.to_world(js.point)).dot(pa.dir_to_world(js.axis().unwrap_or(Vec3::Z)))
    }

    fn unit(&self, j: usize) -> f64 {
        if self.m.joints[j].value_kind() == Some(true) { self.scale } else { 1.0 }
    }

    /// The equations, in the order their residuals come in.
    fn equations(&self, drive: Option<(usize, f64)>) -> impl Iterator<Item = Equation> {
        let joints = || 0..self.m.joints.len();
        joints()
            .filter(|&j| !self.m.joints[j].is_coupling())
            .map(Equation::Joint)
            .chain(joints().filter(|&j| self.m.joints[j].is_coupling()).map(Equation::Couple))
            .chain((0..self.idle.len()).map(Equation::Gauge))
            .chain(drive.map(|(d, v)| Equation::Drive(d, v)))
    }

    /// The links an equation is about.
    fn links_of(&self, e: Equation) -> Vec<usize> {
        let of = |j: usize| {
            let js = &self.m.joints[j];
            js.a.into_iter().chain(Some(js.b).filter(|&b| b != usize::MAX))
        };
        let mut out: Vec<usize> = match e {
            Equation::Joint(j) | Equation::Drive(j, _) => of(j).collect(),
            Equation::Couple(j) => match &self.m.joints[j].kind {
                JointKind::Gear { driver, driven, .. } | JointKind::Belt { driver, driven, .. } | JointKind::Coupled { driver, driven, .. } => of(*driver).chain(of(*driven)).collect(),
                JointKind::Cam { cam, follower, .. } => of(*cam).chain(of(*follower)).collect(),
                _ => Vec::new(),
            },
            Equation::Gauge(k) => vec![self.idle[k].0],
        };
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Residuals (all in mm: angles are multiplied by `scale`) and what each row is.
    fn residual(&self, poses: &[Pose], hints: &[f64], drive: Option<(usize, f64)>, out: &mut Vec<f64>, tags: &mut Vec<Tag>) {
        out.clear();
        tags.clear();
        self.equations(drive).for_each(|e| self.rows(e, poses, hints, out, tags));
    }

    /// One equation's rows.
    fn rows(&self, e: Equation, poses: &[Pose], hints: &[f64], out: &mut Vec<f64>, tags: &mut Vec<Tag>) {
        let s = self.scale;
        match e {
            Equation::Joint(j) => {
                let js = &self.m.joints[j];
                let (pa, pb) = (Self::pose(poses, js.a), Self::pose(poses, Some(js.b)));
                let (wa, wb) = (pa.to_world(js.point), pb.to_world(js.point));
                let (u, v) = self.perp[j];
                match js.kind {
                    JointKind::Revolute { .. } | JointKind::Ball => {
                        let d = wa - wb;
                        out.extend([d.x, d.y, d.z]);
                        tags.extend([Tag::Force(j); 3]);
                        if let JointKind::Revolute { axis } = js.kind {
                            let ax = pa.dir_to_world(axis);
                            out.push(ax.dot(pb.dir_to_world(u)) * s);
                            out.push(ax.dot(pb.dir_to_world(v)) * s);
                            tags.extend([Tag::Moment(j); 2]);
                        }
                    }
                    JointKind::Prismatic { .. } => {
                        let rel = pa.rot.conj().mul(&pb.rot).to_rotvec();
                        out.extend([rel.x * s, rel.y * s, rel.z * s]);
                        tags.extend([Tag::Moment(j); 3]);
                        let d = wb - wa;
                        out.push(d.dot(pa.dir_to_world(u)));
                        out.push(d.dot(pa.dir_to_world(v)));
                        tags.extend([Tag::Force(j); 2]);
                    }
                    JointKind::Cylindrical { axis } | JointKind::Screw { axis, .. } => {
                        let ax = pa.dir_to_world(axis);
                        out.push(ax.dot(pb.dir_to_world(u)) * s);
                        out.push(ax.dot(pb.dir_to_world(v)) * s);
                        tags.extend([Tag::Moment(j); 2]);
                        let d = wb - wa;
                        out.push(d.dot(pa.dir_to_world(u)));
                        out.push(d.dot(pa.dir_to_world(v)));
                        tags.extend([Tag::Force(j); 2]);
                        if let JointKind::Screw { lead, .. } = js.kind {
                            let ang = self.value(poses, j, hints[j]).unwrap_or(0.0);
                            out.push(d.dot(ax) - lead * ang / TAU);
                            tags.push(Tag::Force(j));
                        }
                    }
                    _ => {}
                }
            }
            Equation::Couple(j) => {
                let js = &self.m.joints[j];
                let val = |k: usize| self.value(poses, k, hints[k]).unwrap_or(0.0);
                match &js.kind {
                    JointKind::Gear { driver, driven, ratio } | JointKind::Belt { driver, driven, ratio } => {
                        out.push((val(*driven) - ratio * val(*driver)) * self.unit(*driven));
                        tags.push(Tag::Couple(j));
                    }
                    JointKind::Coupled { driver, driven, ratio, offset } => {
                        out.push((val(*driven) - ratio * val(*driver) - offset) * self.unit(*driven));
                        tags.push(Tag::Couple(j));
                    }
                    JointKind::Cam { cam, follower, profile } => {
                        let lift = profile.lift(val(*cam)) - profile.lift(0.0);
                        // (A wheel moved on in steps turns: its table is in radians.)
                        out.push(match self.m.joints[*follower].kind {
                            JointKind::Revolute { .. } => (val(*follower) - lift) * self.unit(*follower),
                            _ => self.slide(poses, *follower) - lift,
                        });
                        tags.push(Tag::Couple(j));
                    }
                    _ => {}
                }
            }
            Equation::Gauge(k) => {
                let (i, p1, p2) = self.idle[k];
                let d0 = (p2 - p1).normalized();
                let d = (poses[i].to_world(p2) - poses[i].to_world(p1)).normalized();
                let c = d0.cross(d);
                let arc = if c.length() > 1e-12 { Quat::from_rotvec(c.normalized() * c.length().datan2(d0.dot(d))) } else { Quat::IDENT };
                // The link's turn less the line's own shortest turn: a pure roll about the line.
                let roll = poses[i].rot.mul(&arc.conj()).to_rotvec();
                out.push(roll.dot(d) * s);
                tags.push(Tag::Gauge);
            }
            Equation::Drive(d, v) => {
                let q = self.value(poses, d, hints[d]).unwrap_or(0.0);
                out.push((q - v) * self.unit(d));
                tags.push(Tag::Drive);
            }
        }
    }

    fn nvar(&self) -> usize {
        6 * self.m.links.len()
    }

    /// Poses moved by `dx` (per link: translation mm, rotation × scale).
    fn apply(&self, poses: &[Pose], dx: &[f64], k: f64) -> Vec<Pose> {
        poses.iter().enumerate().map(|(i, p)| self.moved(i, p, &dx[6 * i..6 * i + 6], k)).collect()
    }

    /// Link `i` at `p`, moved by its own six of `dx`.
    fn moved(&self, i: usize, p: &Pose, dx: &[f64], k: f64) -> Pose {
        let t = Vec3 { x: dx[0], y: dx[1], z: dx[2] } * k;
        let r = Vec3 { x: dx[3], y: dx[4], z: dx[5] } * (k / self.scale);
        // Move the link's centre by t and turn the link about it by r.
        let q = Quat::from_rotvec(r);
        let c = p.to_world(self.centers[i]);
        Pose { pos: c + t + q.rotate(p.pos - c), rot: q.mul(&p.rot).normalized() }
    }

    fn jacobian(&self, poses: &[Pose], hints: &[f64], drive: Option<(usize, f64)>) -> (Mat, Vec<Tag>) {
        let n = self.nvar();
        let (mut r0, mut tags) = (Vec::new(), Vec::new());
        self.residual(poses, hints, drive, &mut r0, &mut tags);
        let mut jm = Mat::zeros(r0.len(), n);
        let h = 1e-6 * self.scale;
        let (mut rp, mut rm, mut tt) = (Vec::new(), Vec::new(), Vec::new());
        // Moving a link changes only the equations about it: which, each with its rows.
        let mut about: Vec<Vec<(Equation, std::ops::Range<usize>)>> = vec![Vec::new(); poses.len()];
        let mut row = 0;
        for e in self.equations(drive) {
            rp.clear();
            self.rows(e, poses, hints, &mut rp, &mut tt);
            self.links_of(e).into_iter().for_each(|l| about[l].push((e, row..row + rp.len())));
            row += rp.len();
        }
        let still = self.apply(poses, &vec![0.0; n], 1.0);
        let mut at = still.clone();
        for (l, about) in about.iter().enumerate() {
            for d in 0..6 {
                let mut dx = [0.0; 6];
                for (h, to) in [(h, &mut rp), (-h, &mut rm)] {
                    dx[d] = h;
                    at[l] = self.moved(l, &poses[l], &dx, 1.0);
                    to.clear();
                    about.iter().for_each(|(e, _)| self.rows(*e, &at, hints, to, &mut tt));
                }
                tt.clear();
                for (i, (p, m)) in about.iter().flat_map(|a| a.1.clone()).zip(rp.iter().zip(&rm)) {
                    jm.set(i, 6 * l + d, (p - m) / (2.0 * h));
                }
            }
            at[l] = still[l];
        }
        (jm, tags)
    }

    /// Newton from `poses` to satisfy the joints with the driver at `drive`.
    fn solve(&self, poses: &[Pose], hints: &[f64], drive: Option<(usize, f64)>) -> Option<Vec<Pose>> {
        let tol = 1e-9 * self.scale;
        let mut cur = poses.to_vec();
        let (mut r, mut tags) = (Vec::new(), Vec::new());
        self.residual(&cur, hints, drive, &mut r, &mut tags);
        let mut err = r.iter().fold(0.0f64, |a, x| a.max(x.abs()));
        let mut last_j: Option<Factor> = None;
        for _ in 0..40 {
            if err < tol {
                // Polish with one more step on the last Jacobian (no new one): Newton is then
                // well below the tolerance instead of just under it.
                if let Some(jm) = &last_j {
                    let dx = jm.solve(&r);
                    let next = self.apply(&cur, &dx.iter().map(|x| -x).collect::<Vec<_>>(), 1.0);
                    self.residual(&next, hints, drive, &mut r, &mut tags);
                    if r.iter().fold(0.0f64, |a, x| a.max(x.abs())) < err {
                        cur = next;
                    }
                }
                return Some(cur);
            }
            let (jm, _) = self.jacobian(&cur, hints, drive);
            let jm = Factor::new(&jm, 1e-9);
            let mut dx = jm.solve(&r);
            for x in dx.iter_mut() {
                *x = -*x;
            }
            let norm = dx.iter().map(|x| x * x).sum::<f64>().sqrt();
            let cap = 0.3 * self.scale;
            let mut k = if norm > cap { cap / norm } else { 1.0 };
            let mut improved = false;
            for _ in 0..12 {
                let next = self.apply(&cur, &dx, k);
                self.residual(&next, hints, drive, &mut r, &mut tags);
                let e = r.iter().fold(0.0f64, |a, x| a.max(x.abs()));
                if e < err {
                    cur = next;
                    err = e;
                    improved = true;
                    break;
                }
                k *= 0.5;
            }
            if !improved {
                break;
            }
            last_j = Some(jm);
        }
        (err < tol * 10.0).then_some(cur)
    }

    fn values(&self, poses: &[Pose], hints: &[f64]) -> Vec<Option<f64>> {
        (0..self.m.joints.len()).map(|j| self.value(poses, j, hints[j])).collect()
    }

    /// Motion per unit of driver motion: dx (variable space), or None where the driver cannot move it.
    fn tangent(&self, poses: &[Pose], hints: &[f64], drive: usize, at: f64) -> Option<Vec<f64>> {
        let (jm, _) = self.jacobian(poses, hints, Some((drive, at)));
        let mut rhs = vec![0.0; jm.rows];
        *rhs.last_mut()? = self.unit(drive);
        let (x, _) = lstsq(&jm, &rhs, 1e-9);
        // Check it really moves the driver at unit rate.
        let got = jm.mul_vec(&x);
        let ok = got.iter().zip(&rhs).all(|(g, w)| (g - w).abs() < 1e-5 * self.unit(drive).max(1.0));
        ok.then_some(x)
    }

    /// [`Self::tangent`], going on as it was: `was`, what the last ones come to there. Where all of a loop's bars are in
    /// line (a parallelogram laid flat) there are two ways on, and which is no matter of that place: the nearest to how
    /// it moved is taken. `most`: how many equations told something apart so far.
    fn onward(&self, poses: &[Pose], hints: &[f64], drive: usize, at: f64, was: Option<&[f64]>, most: &mut usize) -> Option<Vec<f64>> {
        let (jm, _) = self.jacobian(poses, hints, Some((drive, at)));
        // (Such a place is only met to within the root of how well the joints close.)
        let f = Factor::new(&jm, 3e-4);
        *most = f.rank.max(*most);
        if let Some(was) = was.filter(|_| f.rank < *most) {
            let mut left = jm.mul_vec(was);
            left.iter_mut().for_each(|x| *x = -*x);
            *left.last_mut()? += self.unit(drive);
            let x: Vec<f64> = f.solve(&left).iter().zip(was).map(|(d, w)| w + d).collect();
            let got = jm.mul_vec(&x);
            let n = got.len();
            if got.iter().enumerate().all(|(i, g)| (g - if i + 1 == n { self.unit(drive) } else { 0.0 }).abs() < 2e-4 * self.unit(drive).max(1.0)) {
                return Some(x);
            }
        }
        self.tangent(poses, hints, drive, at)
    }

    fn sample(&self, poses: Vec<Pose>, hints: &[f64], at: f64, tangent: Option<&[f64]>) -> Sample {
        let values = self.values(&poses, hints);
        let n = self.m.joints.len();
        let (mut rates, mut twists) = (vec![None; n], vec![(Vec3::ZERO, Vec3::ZERO); self.m.links.len()]);
        if let Some(t) = tangent {
            let h = 1e-5;
            let pp = self.apply(&poses, t, h);
            let pm = self.apply(&poses, t, -h);
            for j in 0..n {
                if let (Some(a), Some(b)) = (self.value(&pp, j, hints[j]), self.value(&pm, j, hints[j])) {
                    rates[j] = Some((a - b) / (2.0 * h));
                }
            }
            for (i, tw) in twists.iter_mut().enumerate() {
                // Variables move the link's centre; report the motion of its pose origin.
                let w = Vec3 { x: t[6 * i + 3], y: t[6 * i + 4], z: t[6 * i + 5] } / self.scale;
                let v = Vec3 { x: t[6 * i], y: t[6 * i + 1], z: t[6 * i + 2] } + w.cross(poses[i].pos - self.center(&poses, i));
                *tw = (v, w);
            }
        }
        Sample { drive: at, poses, values, rates, twists }
    }
}

/// Where joint `j` stops and turns back over the samples (its rate changes sign). A closed
/// full turn is treated as periodic, so a turning point at the start is found too.
fn turning_points(samples: &[Sample], j: usize, periodic: bool, range: Option<(f64, f64)>) -> Vec<Extreme> {
    let span = range.map(|r| r.1 - r.0).unwrap_or(0.0);
    if span <= 1e-9 || samples.len() < 2 {
        return Vec::new();
    }
    let n = samples.len();
    let period = samples[n - 1].drive - samples[0].drive;
    // (drive, value, rate); periodic: run past the end into the start again.
    let mut seq: Vec<(f64, f64, f64)> = Vec::new();
    for s in samples {
        let (Some(v), Some(r)) = (s.values[j], s.rates[j]) else { return Vec::new() };
        seq.push((s.drive, v, r));
    }
    if periodic {
        for s in samples.iter().skip(1).take(n / 2) {
            seq.push((s.drive + period, s.values[j].unwrap_or(0.0), s.rates[j].unwrap_or(0.0)));
        }
    }
    let tiny = 1e-9 * span.max(1.0);
    let mut out = Vec::new();
    let mut last: Option<usize> = None; // last sample with a clear rate
    for k in 0..seq.len() {
        if seq[k].2.abs() <= tiny {
            continue;
        }
        if let Some(p) = last {
            let (da, va, ra) = seq[p];
            let (db, vb, rb) = seq[k];
            if ra.signum() != rb.signum() {
                let (at, value) = if k > p + 1 {
                    // It stood still at the samples between: the middle one.
                    let m = (p + k) / 2;
                    (seq[m].0, seq[m].1)
                } else {
                    let f = ra / (ra - rb);
                    let dd = db - da;
                    let value = va + dd * f * (ra + (rb - ra) * f * 0.5);
                    let far = if ra > 0.0 { va.max(vb) } else { va.min(vb) };
                    // A joint that follows in steps turns at a corner: no curve to read a value
                    // past both samples from.
                    if (value - far).abs() > 0.05 * span && (value - far).signum() == ra.signum() {
                        (if far == va { da } else { db }, far)
                    } else {
                        (da + dd * f, if ra > 0.0 { value.max(far) } else { value.min(far) })
                    }
                };
                // (`period` is negative when it is driven backwards.)
                let past = |x: f64| (x - samples[0].drive) * period.signum() >= period.abs();
                let at = if periodic && past(at) { at - period } else { at };
                if !out.iter().any(|e: &Extreme| (e.drive_at - at).abs() < 1e-9 * period.abs().max(1.0)) && (!periodic || !past(seq[p].0)) {
                    out.push(Extreme { joint: j, value, drive_at: at, max: ra > 0.0 });
                }
            }
        }
        last = Some(k);
    }
    out
}

fn fmt_val(v: f64, angular: Option<bool>) -> String {
    match angular {
        Some(true) => format!("{}°", (v.to_degrees() * 10.0).round() / 10.0),
        _ => format!("{} mm", (v * 100.0).round() / 100.0),
    }
}

fn fmt_pt(p: Vec3) -> String {
    let r = |x: f64| (x * 10.0).round() / 10.0;
    format!("({}, {}, {})", r(p.x), r(p.y), r(p.z))
}

impl Mechanism {
    pub fn new() -> Mechanism {
        Mechanism { ground_name: "ground".into(), ..Default::default() }
    }
    pub fn add_link(&mut self, l: Link) -> usize {
        self.links.push(l);
        self.links.len() - 1
    }
    pub fn add_joint(&mut self, j: JointSpec) -> usize {
        self.joints.push(j);
        self.joints.len() - 1
    }
    fn link_name(&self, l: Option<usize>) -> String {
        match l {
            Some(i) => self.links[i].name.clone(),
            None => self.ground_name.clone(),
        }
    }

    /// Free motions of the mechanism as assembled (6 per link minus independent joint
    /// equations), and how many equations are redundant.
    pub fn mobility(&self) -> (usize, usize) {
        let s = Solver::new(self);
        let poses = vec![Pose::IDENT; self.links.len()];
        let hints = vec![0.0; self.joints.len()];
        let (jm, _) = s.jacobian(&poses, &hints, None);
        let r = dense::rank(&jm, 1e-7);
        (s.nvar() - r, jm.rows - r)
    }

    /// Drive joint `drive` from `from` to `to` (rad or mm, relative to assembly) and trace the rest.
    pub fn sweep(&self, drive: usize, from: f64, to: f64, set: &SweepSettings) -> Sweep {
        let s = Solver::new(self);
        let names: Vec<String> = self.joints.iter().map(|j| j.name.clone()).collect();
        let angular: Vec<Option<bool>> = self.joints.iter().map(|j| j.value_kind()).collect();
        let (mobility, redundant) = self.mobility();
        let mut warnings = Vec::new();
        let mut out = Sweep {
            drive,
            requested: (from, to),
            reached: (from, from),
            samples: vec![],
            mobility,
            redundant,
            lock: None,
            full_turn: false,
            closes: false,
            ranges: vec![None; self.joints.len()],
            extremes: vec![],
            collisions: vec![],
            clearances: vec![],
            rubbing: vec![],
            warnings: vec![],
            names,
            angular,
            notes: s
                .idle
                .iter()
                .map(|&(i, _, _)| {
                    let js: Vec<String> = self.joints.iter().filter(|j| !j.is_coupling() && (j.a == Some(i) || j.b == i)).map(|j| format!("`{}`", j.name)).collect();
                    format!("note: `{}` can spin about the line through its ball joints {} without moving anything else; that spin is not counted and is held still here", self.links[i].name, js.join(" and "))
                })
                .collect(),
        };
        if self.joints[drive].value_kind().is_none() {
            out.warnings.push(format!("`{}` has no single value to drive (a ball joint or a coupling)", self.joints[drive].name));
            return out;
        }
        let mut hints = vec![0.0; self.joints.len()];
        let start = vec![Pose::IDENT; self.links.len()];
        // (Walked there from where it is built: in one go it may end up folded the other way, or nowhere.)
        let far = if out.angular[drive] == Some(true) { (from.abs() / 0.09).ceil() } else { (from.abs() / 2.0).ceil().min(100.0) } as usize;
        let mut there = start.clone();
        let walked = (1..far).all(|k| {
            let (last, next) = ((k - 1) as f64 / far as f64 * from, k as f64 / far as f64 * from);
            let ahead = s.tangent(&there, &hints, drive, last).map_or_else(|| there.clone(), |t| s.apply(&there, &t, next - last));
            let Some(new) = s.solve(&ahead, &hints, Some((drive, next))) else { return false };
            for (j, h) in hints.iter_mut().enumerate() {
                *h = s.value(&new, j, *h).unwrap_or(0.0);
            }
            there = new;
            true
        });
        if !walked {
            (there, hints) = (start, vec![0.0; self.joints.len()]);
        }
        let Some(mut poses) = s.solve(&there, &hints, Some((drive, from))) else {
            out.warnings.push(format!("cannot put `{}` at {}: the joints do not close there", self.joints[drive].name, fmt_val(from, out.angular[drive])));
            return out;
        };
        for (j, h) in hints.iter_mut().enumerate() {
            *h = s.value(&poses, j, *h).unwrap_or(0.0);
        }
        if mobility == 0 {
            warnings.push("the mechanism is locked: its joints leave no free motion".to_string());
        } else if mobility > 1 {
            warnings.push(format!(
                "{} free motions: driving `{}` leaves {} loose (add a joint, a coupling or a second driver)",
                mobility,
                self.joints[drive].name,
                mobility - 1
            ));
        }
        let steps = set.steps.max(1);
        let step0 = (to - from) / steps as f64;
        let mut cur = from;
        let mut most = 0;
        // The way it moved before this, and how long ago.
        let mut before: Option<(Vec<f64>, f64)> = None;
        let tan0 = s.onward(&poses, &hints, drive, cur, None, &mut most);
        out.samples.push(s.sample(poses.clone(), &hints, cur, tan0.as_deref()));
        let mut tan = tan0;
        let mut h = step0;
        let min_h = step0.abs() * 1e-7;
        while (to - cur) * step0.signum() > min_h {
            let hh = if (to - cur).abs() < h.abs() { to - cur } else { h };
            let pred = match &tan {
                Some(t) => s.apply(&poses, t, hh),
                None => poses.clone(),
            };
            let ok = s.solve(&pred, &hints, Some((drive, cur + hh))).filter(|next| {
                // Stay on the branch: no joint jumps far more than the prediction says.
                let old = s.values(&poses, &hints);
                let new = s.values(next, &hints);
                old.iter().zip(&new).enumerate().all(|(j, (a, b))| match (a, b) {
                    (Some(a), Some(b)) => {
                        let rate = out.samples.last().and_then(|x| x.rates[j]).unwrap_or(0.0).abs();
                        (b - a).abs() <= (rate * hh.abs() * 4.0).max(0.2 * hh.abs().max(1e-3) * 10.0)
                    }
                    _ => true,
                })
            });
            match ok {
                Some(next) => {
                    let was: Option<Vec<f64>> = tan.as_ref().map(|t| match &before {
                        Some((b, h)) if (hh / h - 1.0).abs() < 1.5 => t.iter().zip(b).map(|(t, b)| t + (t - b) * hh / h).collect(),
                        _ => t.clone(),
                    });
                    let nt = s.onward(&next, &hints, drive, cur + hh, was.as_deref(), &mut most);
                    if nt.is_none() && (to - (cur + hh)).abs() > min_h {
                        // A singular point: the driver may be at its end. Back off and bisect.
                        if hh.abs() > min_h * 4.0 {
                            h = hh * 0.5;
                            continue;
                        }
                    }
                    cur += hh;
                    poses = next;
                    for (j, hv) in hints.iter_mut().enumerate() {
                        *hv = s.value(&poses, j, *hv).unwrap_or(0.0);
                    }
                    before = tan.take().map(|t| (t, hh));
                    tan = nt;
                    // Record whole steps only (plus the end).
                    let k = ((cur - from) / step0).round();
                    if ((cur - from) - k * step0).abs() < min_h * 10.0 || (to - cur).abs() < min_h {
                        out.samples.push(s.sample(poses.clone(), &hints, cur, tan.as_deref()));
                    }
                    h = step0.signum() * (h.abs() * 2.0).min(step0.abs());
                    // Land back on the grid.
                    let next_grid = from + (((cur - from) / step0).floor() + 1.0) * step0;
                    if (next_grid - cur).abs() > min_h && (next_grid - cur).abs() < h.abs() {
                        h = next_grid - cur;
                    }
                }
                None => {
                    if h.abs() <= min_h * 4.0 {
                        break;
                    }
                    h *= 0.5;
                }
            }
        }
        out.reached = (from, cur);
        if (to - cur).abs() > min_h * 10.0 {
            // Record the last pose reached.
            if out.samples.last().map(|x| (x.drive - cur).abs() > min_h).unwrap_or(true) {
                out.samples.push(s.sample(poses.clone(), &hints, cur, tan.as_deref()));
            }
            out.lock = Some(Lock { at: cur, aligned: self.aligned_links(&poses) });
        }
        let turn = out.angular[drive] == Some(true);
        if turn && (to - from).abs() >= TAU - 1e-9 && out.lock.is_none() {
            out.full_turn = true;
            let (a, b) = (&out.samples[0].poses, &out.samples.last().unwrap().poses);
            out.closes = a.iter().zip(b).all(|(p, q)| (p.pos - q.pos).length() < 1e-6 * s.scale && p.rot.conj().mul(&q.rot).angle() < 1e-6);
            if !out.closes {
                warnings.push(format!("after a full turn of `{}` the linkage does not come back to its start (it changed branch or something turns at a different rate)", self.joints[drive].name));
            }
        }
        // Ranges and extremes.
        for j in 0..self.joints.len() {
            let vals: Vec<f64> = out.samples.iter().filter_map(|x| x.values[j]).collect();
            if vals.len() == out.samples.len() && !vals.is_empty() {
                out.ranges[j] = Some((vals.iter().cloned().fold(f64::INFINITY, f64::min), vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max)));
            }
            if j == drive {
                continue;
            }
            let turns = turning_points(&out.samples, j, out.full_turn && out.closes, out.ranges[j]);
            // (It turns back between two samples: its range goes to there.)
            if let Some(r) = &mut out.ranges[j] {
                for e in &turns {
                    *r = (r.0.min(e.value), r.1.max(e.value));
                }
            }
            out.extremes.extend(turns);
        }
        self.mesh_checks(&s, set, &mut out);
        out.warnings.extend(warnings);
        out
    }

    /// A sweep solved before without meshes, for the same joints and steps: what runs into what
    /// along it, with the meshes this mechanism has.
    pub fn checked(&self, solved: &Sweep, set: &SweepSettings) -> Sweep {
        let mut out = solved.clone();
        let warnings = std::mem::take(&mut out.warnings);
        self.mesh_checks(&Solver::new(self), set, &mut out);
        out.warnings.extend(warnings);
        out
    }

    /// Two links lining up at a joint between them (the dead point a linkage locks at).
    fn aligned_links(&self, poses: &[Pose]) -> Option<(String, String, String)> {
        let world = |j: &JointSpec, l: Option<usize>| Solver::pose(poses, l).to_world(j.point);
        let mut best: Option<(f64, String, String, String)> = None;
        for (ji, j) in self.joints.iter().enumerate() {
            if !matches!(j.kind, JointKind::Revolute { .. }) {
                continue;
            }
            let p = world(j, Some(j.b));
            // Another joint point on each side.
            let other = |l: Option<usize>| -> Option<Vec3> {
                let l = l?;
                self.joints.iter().enumerate().filter(|(k, o)| *k != ji && !o.is_coupling() && (o.a == Some(l) || o.b == l)).map(|(_, o)| world(o, Some(l))).find(|q| (*q - p).length() > 1e-6)
            };
            if let (Some(qa), Some(qb)) = (other(j.a), other(Some(j.b))) {
                let (da, db) = ((qa - p).normalized(), (qb - p).normalized());
                let ang = da.dot(db).clamp(-1.0, 1.0).dacos();
                let off = ang.min(PI - ang);
                if off < 3f64.to_radians() && best.as_ref().map(|b| off < b.0).unwrap_or(true) {
                    best = Some((off, self.link_name(j.a), self.link_name(Some(j.b)), j.name.clone()));
                }
            }
        }
        best.map(|(_, a, b, j)| (a, b, j))
    }

    /// Two parts between the positions they were looked at (`at`, of the sweep's samples; `seen`: how deep the deepest
    /// point is there, below zero inside, None out of reach): halved for as long as they may have met in there, by how far
    /// either moves as seen from the other; then where they first and last meet, or come nearest, closed in on.
    /// What was found: the joint's value, how deep, and where.
    #[allow(clippy::too_many_arguments)]
    fn between(
        &self, s: &Solver, set: &SweepSettings, out: &Sweep, at: &[usize], pair: (usize, usize), parts: &[(Option<usize>, Collider, String)],
        look: &dyn Fn(&[&[Pose]], (usize, usize)) -> Vec<Option<(f64, Vec3)>>, meets: &dyn Fn(&[Pose]) -> bool, seen: &[Option<(f64, Vec3)>],
    ) -> Vec<(f64, f64, Vec3)> {
        #[derive(Clone)]
        struct Place {
            drive: f64,
            poses: Vec<Pose>,
            /// Its sample, where it is one.
            sample: Option<usize>,
            /// No more than how far apart they are, and how deep if that near.
            apart: f64,
            deep: Option<(f64, Vec3)>,
        }
        let (a, b) = (&parts[pair.0], &parts[pair.1]);
        if a.0 == b.0 || !meets(&out.samples[0].poses) || at.len() < 2 {
            return Vec::new();
        }
        let reach = set.near.max(set.touch);
        let place = |drive: f64, poses: Vec<Pose>, sample: Option<usize>, deep: Option<(f64, Vec3)>| {
            let bx = |p: &(Option<usize>, Collider, String)| p.1.bounds.transformed(|q| Solver::pose(&poses, p.0).to_world(q));
            let (x, y) = (bx(a), bx(b));
            let gap = |lo: f64, hi: f64| (lo - hi).max(0.0);
            let boxes = ploceus_geom::v3(gap(x.lo.x, y.hi.x) + gap(y.lo.x, x.hi.x), gap(x.lo.y, y.hi.y) + gap(y.lo.y, x.hi.y), gap(x.lo.z, y.hi.z) + gap(y.lo.z, x.hi.z)).length();
            let apart = deep.map_or(reach.max(boxes), |d| d.0);
            Place { drive, poses, sample, apart, deep }
        };
        // The most any point of one goes, seen from the other, from one place to the next. (The way is a little longer than
        // straight across, the more so where it turns back.)
        let gone = |p: &Place, q: &Place| {
            // (By way of the samples between them: it may have turned back there.)
            let by: Vec<&[Pose]> = match (p.sample, q.sample) {
                (Some(i), Some(j)) if j > i + 1 => out.samples[i..=j].iter().map(|s| &s.poses[..]).collect(),
                _ => vec![&p.poses[..], &q.poses[..]],
            };
            let way = |x: &(Option<usize>, Collider, String), y: &(Option<usize>, Collider, String)| {
                let bx = &x.1.bounds;
                let from = |at: &[Pose], c: Vec3| Solver::pose(at, y.0).to_local(Solver::pose(at, x.0).to_world(c));
                let most = (0..8).map(|k| ploceus_geom::v3(if k & 1 == 0 { bx.lo.x } else { bx.hi.x }, if k & 2 == 0 { bx.lo.y } else { bx.hi.y }, if k & 4 == 0 { bx.lo.z } else { bx.hi.z }))
                    .map(|c| by.windows(2).map(|w| (from(w[0], c) - from(w[1], c)).length()).sum::<f64>())
                    .fold(0.0, f64::max);
                1.2 * most + 0.002 * (bx.hi - bx.lo).length() * ((q.drive - p.drive) / (out.requested.1 - out.requested.0) * at.len() as f64).powi(2).min(1.0)
            };
            // (From either: what turns far from its middle, seen from the other, goes further than it need.)
            way(a, b).min(way(b, a))
        };
        // The place halfway: one of the samples if there is one, else solved for from the nearer end.
        let halfway = |p: &Place, q: &Place| -> Option<(f64, Vec<Pose>, Option<usize>)> {
            if let (Some(i), Some(j)) = (p.sample, q.sample)
                && j > i + 1
            {
                let k = (i + j) / 2;
                return Some((out.samples[k].drive, out.samples[k].poses.clone(), Some(k)));
            }
            let drive = 0.5 * (p.drive + q.drive);
            let mid: Vec<Pose> = p.poses.iter().zip(&q.poses).map(|(p, q)| p.halfway(q)).collect();
            let near = out.samples.iter().min_by(|x, y| (x.drive - drive).abs().total_cmp(&(y.drive - drive).abs()))?;
            let hints: Vec<f64> = near.values.iter().map(|v| v.unwrap_or(0.0)).collect();
            Some((drive, s.solve(&mid, &hints, Some((out.drive, drive)))?, None))
        };
        let mut found = Vec::new();
        let mut all: Vec<Place> = at.iter().zip(seen).map(|(&i, d)| place(out.samples[i].drive, out.samples[i].poses.clone(), Some(i), *d)).collect();
        let into = |p: &Place| p.apart < -set.touch;
        let flush = |p: &Place| p.apart.abs() <= set.touch;
        let mut open: Vec<bool> = vec![true; all.len() - 1];
        for _ in 0..24 {
            let hit = all.iter().any(into);
            let mut asked: Vec<usize> = Vec::new();
            for i in 0..open.len() {
                let (p, q) = (&all[i], &all[i + 1]);
                let far = if open[i] { gone(p, q) } else { 0.0 };
                open[i] = open[i] && if into(p) != into(q) {
                    far > 0.02
                } else if hit {
                    // (That they meet is known: where from and to is all that is left.)
                    false
                } else {
                    0.5 * (p.apart + q.apart - far) < -set.touch && far > if flush(p) && flush(q) { 0.5 } else { 0.05 }
                };
                if open[i] {
                    asked.push(i);
                }
            }
            if asked.is_empty() {
                break;
            }
            let mids: Vec<Option<(f64, Vec<Pose>, Option<usize>)>> = asked.iter().map(|&i| halfway(&all[i], &all[i + 1])).collect();
            let told = look(&mids.iter().flatten().map(|m| &m.1[..]).collect::<Vec<_>>(), pair);
            let mut told = told.into_iter();
            let (mut next, mut still) = (Vec::with_capacity(all.len() + asked.len()), Vec::with_capacity(all.len() + asked.len()));
            let mut mids = asked.into_iter().zip(mids).peekable();
            let last = all.len() - 1;
            for (i, p) in std::mem::take(&mut all).into_iter().enumerate() {
                next.push(p);
                if i == last {
                    break;
                }
                match mids.next_if(|m| m.0 == i) {
                    Some((_, Some((drive, poses, sample)))) => {
                        let d = told.next().flatten();
                        if let Some((d, w)) = d {
                            found.push((drive, d, w));
                        }
                        next.push(place(drive, poses, sample, d));
                        still.extend([true, true]);
                    }
                    Some(_) => still.push(false),
                    None => still.push(open[i]),
                }
            }
            (all, open) = (next, still);
        }
        // How near they come, or how deep they go: between the places beside each of the nearest few.
        let low = |k: usize| all[k].deep.is_some() && (k == 0 || all[k - 1].apart >= all[k].apart) && (k + 1 == all.len() || all[k + 1].apart > all[k].apart);
        let mut lows: Vec<usize> = (0..all.len()).filter(|&k| low(k)).collect();
        lows.sort_by(|&x, &y| all[x].apart.total_cmp(&all[y].apart).then(x.cmp(&y)));
        let way = (out.requested.1 - out.requested.0).signum();
        for k in lows.into_iter().take(4) {
            let mut three: Vec<Place> = all[k.saturating_sub(1)..(k + 2).min(all.len())].to_vec();
            for _ in 0..12 {
                let ways: Vec<_> = three.windows(2).filter(|w| gone(&w[0], &w[1]) > 0.05).filter_map(|w| halfway(&w[0], &w[1])).collect();
                if ways.is_empty() {
                    break;
                }
                let told = look(&ways.iter().map(|m| &m.1[..]).collect::<Vec<_>>(), pair);
                for ((drive, poses, sample), d) in ways.into_iter().zip(told) {
                    if let Some((d, w)) = d {
                        found.push((drive, d, w));
                    }
                    three.push(place(drive, poses, sample, d));
                }
                three.sort_by(|p, q| (p.drive * way).total_cmp(&(q.drive * way)));
                let k = (0..three.len()).min_by(|&x, &y| three[x].apart.total_cmp(&three[y].apart)).unwrap_or(0);
                three = three[k.saturating_sub(1)..(k + 2).min(three.len())].to_vec();
            }
        }
        found
    }

    fn mesh_checks(&self, s: &Solver, set: &SweepSettings, out: &mut Sweep) {
        // Participants: ground (None) and links with meshes.
        let mut solids: Vec<(Option<usize>, &TriMesh, &String)> = Vec::new();
        if let Some(m) = &self.ground_mesh {
            solids.push((None, m, &self.ground_name));
        }
        for (i, l) in self.links.iter().enumerate() {
            if let Some(m) = &l.mesh {
                solids.push((Some(i), m, &l.name));
            }
        }
        if solids.len() < 2 || out.samples.is_empty() {
            return;
        }
        let parts: Vec<(Option<usize>, Collider, String)> = crate::pool::map(solids.len(), |i| (solids[i].0, Collider::new(solids[i].1.clone(), 0.0), solids[i].2.clone()));
        // Joints between two parts: (point, axis) zones where their overlap is the joint's own
        // fit (a pin in its hole), or None when that is all along them (a thread).
        let zones = |a: Option<usize>, b: Option<usize>, poses: &[Pose]| -> Option<Vec<(Vec3, Option<Vec3>)>> {
            let mut z = Vec::new();
            for j in self.joints.iter().filter(|j| !j.is_coupling() && ((j.a == a && Some(j.b) == b) || (j.a == b && Some(j.b) == a))) {
                let pa = Solver::pose(poses, j.a);
                match j.kind {
                    JointKind::Revolute { axis } => z.push((pa.to_world(j.point), Some(pa.dir_to_world(axis)))),
                    JointKind::Ball => z.push((pa.to_world(j.point), None)),
                    // (Its fit in its guide: how deep they are in each other as built, below.)
                    JointKind::Prismatic { .. } => {}
                    _ => return None,
                }
            }
            Some(z)
        };
        // How far off a joint's axis, or its middle.
        let off = |d: Vec3, ax: &Option<Vec3>| match ax {
            Some(a) => (d - *a * d.dot(*a)).length(),
            None => d.length(),
        };
        let in_zone = |z: &[(Vec3, Option<Vec3>)], p: Vec3| z.iter().any(|(c, ax)| off(p - *c, ax) < set.joint_zone);
        // What of the line from `p` to `q` is outside all of them, or what is `within` any.
        let clipped = |z: &[(Vec3, Option<Vec3>)], p: Vec3, q: Vec3, within: bool| -> Vec<(Vec3, Vec3)> {
            let mut left = vec![(0.0f64, 1.0f64)];
            for (c, ax) in z {
                let flat = |v: Vec3| ax.map_or(v, |a| v - a * v.dot(a));
                let (d, w) = (flat(q - p), flat(p - *c));
                let (aa, b, k) = (d.length_sq(), d.dot(w), w.length_sq() - set.joint_zone * set.joint_zone);
                let (from, to) = if aa < 1e-18 {
                    if k < 0.0 { (0.0, 1.0) } else { continue }
                } else {
                    let r = b * b - aa * k;
                    if r <= 0.0 {
                        continue;
                    }
                    ((-b - r.sqrt()) / aa, (-b + r.sqrt()) / aa)
                };
                left = left.into_iter().flat_map(|(x, y)| [(x, y.min(from)), (x.max(to), y)]).filter(|(x, y)| y > x).collect();
            }
            if within {
                let ends: Vec<f64> = std::iter::once(0.0).chain(left.iter().flat_map(|l| [l.0, l.1])).chain([1.0]).collect();
                left = ends.chunks(2).map(|w| (w[0], w[1])).filter(|(x, y)| y > x).collect();
            }
            left.into_iter().map(|(x, y)| (p.lerp(q, x), p.lerp(q, y))).collect()
        };
        // Where an edge of `x` is nearest to `y`, or deepest in it, if more so than `least`. (Its places on `x` and `y`:
        // where they are; `but`: edges and triangles that do not count together.)
        type Zones = [(Vec3, Option<Vec3>)];
        let lines = |(x, px): (&Collider, Pose), (y, py): (&Collider, Pose), z: &Zones, within: bool, reach: f64, mut least: Option<(f64, Vec3)>, but: &dyn Fn(u32, u32) -> bool| -> Option<(f64, Vec3)> {
            let (mut near_by, mut ways) = (Vec::new(), Vec::new());
            let there = y.bounds.transformed(|p| px.to_local(py.to_world(p)));
            x.edges_in(&there.grow(least.map_or(reach, |d| d.0.clamp(0.0, reach))), &mut ways);
            for &e in &ways {
                let (from, to) = x.edges[e as usize];
                for (a, b) in clipped(z, px.to_world(from), px.to_world(to), within) {
                    let most = least.map_or(reach, |d| d.0.min(reach));
                    let (a, b) = (py.to_local(a), py.to_local(b));
                    // (Nothing on it goes deeper than its middle and half its length.)
                    let deeper = |most: f64| y.nearest(a.lerp(b, 0.5), f64::INFINITY).is_some_and(|sp| sp.dist - 0.5 * (b - a).length() < most);
                    if (most >= 0.0 || deeper(most))
                        && let Some((d, p)) = y.along(a, b, most, &|t| but(e, t), &mut near_by)
                        && d < most - 1e-7
                    {
                        least = Some((d, py.to_world(p)));
                    }
                }
            }
            least
        };
        let mut coll: HashMap<(usize, usize), Collision> = HashMap::new();
        let mut near: HashMap<(usize, usize), Clearance> = HashMap::new();
        // Where two parts that are apart elsewhere touch.
        let mut met: HashMap<(usize, usize), (f64, Vec3)> = HashMap::new();
        // Rubbing: per directed pair and cell, the sliding total; per sample point, where it
        // was last seen in the other part's coordinates.
        let mut rub: HashMap<(usize, usize, [i64; 3]), (f64, Vec3)> = HashMap::new();
        let mut last: HashMap<(usize, usize, u32), (usize, Vec3)> = HashMap::new();
        let every = set.mesh_every.max(1);
        let reach = set.near.max(set.touch);
        // One position's near pairs, each with the deepest point outside its joints and the points
        // that touch: worked out on their own, then followed from one position to the next.
        struct Touch {
            sample: u32,
            local: Vec3,
            other: Vec3,
            normal: Vec3,
        }
        struct Near {
            x: usize,
            y: usize,
            deepest: Option<(f64, Vec3)>,
            touches: Vec<Touch>,
        }
        let at: Vec<usize> = (0..out.samples.len()).filter(|si| si % every == 0 || si + 1 == out.samples.len()).collect();
        // Positions follow each other closely, and a point is no nearer to a surface than it was
        // less the way it has gone since; and no point of a ball is nearer than its center less
        // its radius. So one distance tells for many points and many positions that they neither
        // touch nor are the nearest, without looking at each.
        #[derive(Clone, Copy)]
        struct Seen {
            at: Vec3,
            /// Below zero inside; not a number before the first look.
            dist: f64,
            triangle: u32,
        }
        const NEVER: Seen = Seen { at: Vec3::ZERO, dist: f64::NAN, triangle: 0 };
        /// For rounding in all of the above (mm).
        const SLACK: f64 = 1e-7;
        /// The deepest point so far: its distance, then its place in the order points are taken
        /// (the first of equals counts: leaves from the last, points from the first), and where.
        #[derive(Clone, Copy)]
        struct Deepest {
            dist: f64,
            leaf: std::cmp::Reverse<u32>,
            point: u32,
            world: Vec3,
        }
        struct Pair {
            points: Vec<Seen>,
            balls: Vec<Seen>,
            /// The leaf and point that went deepest at the position before.
            lead: Option<(u32, u32)>,
        }
        let trees: Vec<_> = crate::pool::map(parts.len(), |i| parts[i].1.sample_balls());
        // (`only`: these two alone. `edges`: whether to look between their points, too.)
        let look = |run: &[&[Pose]], only: Option<(usize, usize)>, edges: bool| -> Vec<Vec<Near>> {
            let mut kept: Vec<Option<Pair>> = (0..parts.len() * parts.len()).map(|_| None).collect();
            let mut stack: Vec<u32> = Vec::new();
            let mut one = |poses: &[Pose]| {
                let mut found = Vec::new();
                let pose = |l: Option<usize>| Solver::pose(poses, l);
                let boxes: Vec<Aabb> = parts.iter().map(|(l, c, _)| c.bounds.transformed(|p| pose(*l).to_world(p))).collect();
                for x in 0..parts.len() {
                    for y in 0..parts.len() {
                        if x == y || only.is_some_and(|(a, b)| (x.min(y), x.max(y)) != (a, b)) || !boxes[x].grow(reach).overlaps(&boxes[y]) || trees[x].0.is_empty() {
                            continue;
                        }
                        let (lx, cx, _) = &parts[x];
                        let (ly, cy, _) = &parts[y];
                        let (balls, order) = &trees[x];
                        let (px, py) = (pose(*lx), pose(*ly));
                        let zone = if set.joined_collisions { Some(Vec::new()) } else { zones(*lx, *ly, poses) };
                        let Pair { points, balls: seen_balls, lead } =
                            kept[x * parts.len() + y].get_or_insert_with(|| Pair { points: vec![NEVER; order.len()], balls: vec![NEVER; balls.len()], lead: None });
                        // Whether something at least `least` and at most `most` from the surface
                        // (inside or not) counts for nothing here.
                        let idle = |least: f64, most: f64, inside: bool, deepest: &Option<Deepest>| {
                            least > set.touch
                                && (zone.is_none()
                                    || match (deepest, inside) {
                                        (d, false) => least > d.map_or(reach, |d| d.dist.min(reach)),
                                        (Some(d), true) => -most > d.dist,
                                        (None, true) => false,
                                    })
                        };
                        let find = |p: Vec3, from: u32| cy.nearest(p, cy.distance_to(p, from) + SLACK);
                        let mut deepest: Option<Deepest> = None;
                        let mut touches = Vec::new();
                        let mut visit = |leaf: u32, i: u32, from: u32, deepest: &mut Option<Deepest>, touches: Option<&mut Vec<Touch>>| {
                            let k = order[i as usize];
                            let lp = cx.samples[k as usize];
                            let w = px.to_world(lp);
                            let ly_p = py.to_local(w);
                            let was = &mut points[i as usize];
                            let free = || zone.as_ref().is_some_and(|z| !in_zone(z, w));
                            let mut from = from;
                            if !was.dist.is_nan() {
                                from = was.triangle;
                                let gone = (ly_p - was.at).length() + SLACK;
                                let (least, most) = (was.dist.abs() - gone, was.dist.abs() + gone);
                                if idle(least, most, was.dist < 0.0, deepest) || (least > set.touch && !free()) {
                                    return;
                                }
                            }
                            let Some(sp) = find(ly_p, from) else { return };
                            *was = Seen { at: ly_p, dist: sp.dist, triangle: sp.triangle };
                            if sp.dist > reach || (sp.dist < -reach && !cy.bounds.contains(ly_p)) {
                                return;
                            }
                            let first = deepest.is_none_or(|d| sp.dist < d.dist || (sp.dist == d.dist && (std::cmp::Reverse(leaf), i) < (d.leaf, d.point)));
                            if first && free() {
                                *deepest = Some(Deepest { dist: sp.dist, leaf: std::cmp::Reverse(leaf), point: i, world: w });
                            }
                            if let Some(touches) = touches
                                && sp.dist.abs() <= set.touch
                            {
                                touches.push(Touch { sample: k, local: lp, other: ly_p, normal: sp.normal });
                            }
                        };
                        // The one that went deepest before most likely goes about as deep now: first,
                        // for the rest to be measured against.
                        if let Some((leaf, i)) = *lead {
                            visit(leaf, i, 0, &mut deepest, None);
                        }
                        stack.clear();
                        stack.push(0);
                        // Nearest triangle to the last ball looked at.
                        let mut from = 0;
                        while let Some(n) = stack.pop() {
                            let ball = &balls[n as usize];
                            let p = py.to_local(px.to_world(ball.center));
                            let was = &mut seen_balls[n as usize];
                            let clear = |s: &Seen, gone: f64, deepest: &Option<Deepest>| {
                                let by = gone + ball.radius + SLACK;
                                idle(s.dist.abs() - by, s.dist.abs() + by, s.dist < 0.0, deepest)
                            };
                            let (mut skip, mut again) = (false, true);
                            if !was.dist.is_nan() {
                                from = was.triangle;
                                let gone = (p - was.at).length();
                                skip = clear(was, gone, &deepest);
                                // Worth another look only if it may have got away far enough since.
                                again = !skip && clear(&Seen { dist: was.dist + gone.copysign(was.dist), ..*was }, 0.0, &deepest);
                            }
                            if again && let Some(sp) = find(p, from) {
                                *was = Seen { at: p, dist: sp.dist, triangle: sp.triangle };
                                from = sp.triangle;
                                skip = clear(was, 0.0, &deepest);
                            }
                            if skip {
                                continue;
                            }
                            if ball.leaf {
                                for i in ball.a..ball.a + ball.b {
                                    visit(ball.a, i, from, &mut deepest, Some(&mut touches));
                                }
                            } else {
                                stack.push(ball.a);
                                stack.push(ball.b);
                            }
                        }
                        *lead = deepest.map(|d| (d.leaf.0, d.point));
                        let mut deepest = deepest.map(|d| (d.dist, d.world));
                        // Between its points an edge may still go through the other, or nearer past it.
                        if let Some(z) = zone.as_ref().filter(|_| edges) {
                            deepest = lines((cx, px), (cy, py), z, false, reach, deepest, &|_, _| false);
                        }
                        if deepest.is_some() || !touches.is_empty() {
                            found.push(Near { x, y, deepest, touches });
                        }
                    }
                }
                found
            };
            run.iter().map(|&at| one(at)).collect()
        };
        let runs: Vec<Vec<&[Pose]>> = at.chunks(at.len().div_ceil(8).max(4)).map(|r| r.iter().map(|&i| &out.samples[i].poses[..]).collect()).collect();
        let seen: Vec<Vec<Near>> = crate::pool::map(runs.len(), |i| look(&runs[i], None, true)).into_iter().flatten().collect();
        // Between those positions: two parts that move further than there is between them may have met and parted.
        let pairs: Vec<(usize, usize)> = (0..parts.len()).flat_map(|x| (x + 1..parts.len()).map(move |y| (x, y))).collect();
        type Deep = Option<(f64, Vec3)>;
        let least = |n: &[Near], pair: (usize, usize)| -> Deep { n.iter().filter(|n| (n.x.min(n.y), n.x.max(n.y)) == pair).filter_map(|n| n.deepest).min_by(|a, b| a.0.total_cmp(&b.0)) };
        let between = crate::pool::map(pairs.len(), |k| {
            let pair = pairs[k];
            let told: Vec<Deep> = seen.iter().map(|n| least(n, pair)).collect();
            // A shaft in its bore is as near all the way, and would be looked at very often: its edges at each of the
            // sweep's samples, and between those only against what is not always beside them.
            let (lo, hi) = told.iter().map(|d| d.map_or(f64::INFINITY, |d| d.0)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), d| (l.min(d), h.max(d)));
            let steady = hi - lo <= 0.1;
            let counts = |poses: &[Pose]| set.joined_collisions || zones(parts[pair.0].0, parts[pair.1].0, poses).is_some();
            let mut found = self.between(s, set, out, &at, pair, &parts, &|poses, only| look(poses, Some(only), !steady).iter().map(|n| least(n, only)).collect(), &counts, &told);
            if steady && counts(&out.samples[at[0]].poses) {
                let zone = |poses: &[Pose]| if set.joined_collisions { Vec::new() } else { zones(parts[pair.0].0, parts[pair.1].0, poses).unwrap_or_default() };
                let two = [(pair.0, pair.1), (pair.1, pair.0)];
                // Which edges of the one, and which triangles of the other, are beside each other at every sample.
                let always: Vec<(Vec<bool>, Vec<bool>)> = two
                    .iter()
                    .map(|&(x, y)| {
                        let (cx, cy) = (&parts[x].1, &parts[y].1);
                        let (mut e_on, mut t_on) = (vec![0usize; cx.edges.len()], vec![0usize; cy.mesh.triangles.len()]);
                        let (mut ways, mut near_by) = (Vec::new(), Vec::new());
                        for (n, &i) in at.iter().enumerate() {
                            let poses = &out.samples[i].poses[..];
                            let (px, py, z) = (Solver::pose(poses, parts[x].0), Solver::pose(poses, parts[y].0), zone(poses));
                            let by = hi.max(0.0) + 0.5;
                            cx.edges_in(&cy.bounds.transformed(|p| px.to_local(py.to_world(p))).grow(by), &mut ways);
                            for &e in &ways {
                                if e_on[e as usize] != n {
                                    continue;
                                }
                                let (from, to) = cx.edges[e as usize];
                                for (a, b) in clipped(&z, px.to_world(from), px.to_world(to), false) {
                                    cy.beside(py.to_local(a), py.to_local(b), by, &mut near_by);
                                    if !near_by.is_empty() {
                                        e_on[e as usize] = n + 1;
                                    }
                                    for &t in &near_by {
                                        let on = &mut t_on[t as usize];
                                        *on += usize::from(*on == n);
                                    }
                                }
                            }
                        }
                        let all = |on: Vec<usize>| on.into_iter().map(|k| k == at.len()).collect::<Vec<bool>>();
                        (all(e_on), all(t_on))
                    })
                    .collect();
                let bare = |poses: &[&[Pose]]| -> Vec<Deep> {
                    poses
                        .iter()
                        .map(|poses| {
                            let z = zone(poses);
                            let at = |i: usize| (&parts[i].1, Solver::pose(poses, parts[i].0));
                            two.iter().zip(&always).fold(None, |d, (&(x, y), (e_on, t_on))| lines(at(x), at(y), &z, false, reach, d, &|e, t| e_on[e as usize] && t_on[t as usize]))
                        })
                        .collect()
                };
                let told = bare(&at.iter().map(|&i| &out.samples[i].poses[..]).collect::<Vec<_>>());
                found.extend(self.between(s, set, out, &at, pair, &parts, &|poses, _| bare(poses), &counts, &told));
            }
            if steady && every > 1 {
                let rest: Vec<&Sample> = out.samples.iter().enumerate().filter(|(si, _)| at.binary_search(si).is_err()).map(|(_, smp)| smp).collect();
                let more = look(&rest.iter().map(|smp| &smp.poses[..]).collect::<Vec<_>>(), Some(pair), true);
                found.extend(rest.iter().zip(&more).filter_map(|(smp, n)| least(n, pair).map(|(d, w)| (smp.drive, d, w))));
            }
            found
        });
        // Two parts that slide along each other run into each other where they go deeper than they are as built.
        let slides: Vec<(usize, usize)> = pairs
            .iter()
            .filter(|(x, y)| {
                let (a, b) = (parts[*x].0, parts[*y].0);
                self.joints.iter().any(|j| matches!(j.kind, JointKind::Prismatic { .. }) && ((j.a == a && Some(j.b) == b) || (j.a == b && Some(j.b) == a)))
            })
            .copied()
            .collect();
        let built = vec![Pose::IDENT; self.links.len()];
        let fits: HashMap<(usize, usize), f64> = crate::pool::map(slides.len(), |i| {
            let deep = look(&[&built[..]], Some(slides[i]), true).iter().flatten().filter_map(|n| n.deepest).map(|d| d.0).fold(0.0, f64::min);
            (slides[i], if set.joined_collisions { 0.0 } else { deep })
        })
        .into_iter()
        .collect();
        for pair in &slides {
            if let Some(d) = fits.get(pair).filter(|d| **d < -set.touch) {
                out.notes.push(format!("`{}` and `{}` are {:.2} mm into each other where they slide, as drawn: only what goes deeper than that counts as a collision of these two", parts[pair.0].2, parts[pair.1].2, -d));
            }
        }
        // Beside a hinge's own axis (`joint_zone`) the two may be as near as a pin in its hole. But where they are clear of
        // each other as built, they have to stay so: a stop there may be in the way as well as one further out. (Two
        // round ones of one size are flat between their corners, and go that far into each other as they turn.)
        const ROUND: f64 = 0.15;
        let hinged = crate::pool::map(pairs.len(), |k| {
            let pair = pairs[k];
            let (lx, ly) = (parts[pair.0].0, parts[pair.1].0);
            let mut found: Vec<(f64, f64, Vec3)> = Vec::new();
            if set.joined_collisions || zones(lx, ly, &built).is_none_or(|z| z.is_empty()) {
                return found;
            }
            let deep = |poses: &[Pose]| -> Deep {
                let z = zones(lx, ly, poses)?;
                let at = |i: usize| (&parts[i].1, Solver::pose(poses, parts[i].0));
                [(pair.0, pair.1), (pair.1, pair.0)].into_iter().fold(None, |d, (x, y)| lines(at(x), at(y), &z, true, 0.0, d, &|_, _| false))
            };
            if deep(&built).is_some_and(|d| d.0 < -set.touch) {
                return found;
            }
            for smp in &out.samples {
                found.extend(deep(&smp.poses).filter(|d| d.0 < -ROUND).map(|(d, w)| (smp.drive, d, w)));
            }
            found
        });
        for (&si, found) in at.iter().zip(seen) {
            let smp = &out.samples[si];
            for Near { x, y, deepest, touches } in found {
                let mut step_rub: HashMap<[i64; 3], (f64, Vec3)> = HashMap::new();
                for Touch { sample: k, local: lp, other: ly_p, normal: n } in touches {
                    if let Some((prev_si, prev)) = last.get(&(x, y, k)) {
                        if *prev_si + every >= si {
                            let d = ly_p - *prev;
                            let slide = (d - n * d.dot(n)).length();
                            let cell = [(lp.x / set.cell).floor() as i64, (lp.y / set.cell).floor() as i64, (lp.z / set.cell).floor() as i64];
                            // Points in one cell slide together: count the cell once.
                            let e = step_rub.entry(cell).or_insert((0.0, lp));
                            e.0 = e.0.max(slide);
                        }
                    }
                    last.insert((x, y, k), (si, ly_p));
                }
                for (cell, (sl, at)) in step_rub {
                    rub.entry((x, y, cell)).or_insert((0.0, at)).0 += sl;
                }
                let Some((d, w)) = deepest else { continue };
                let key = (x.min(y), x.max(y));
                let (a, b) = (parts[key.0].2.clone(), parts[key.1].2.clone());
                if d < fits.get(&key).unwrap_or(&0.0) - set.touch {
                    let e = coll.entry(key).or_insert(Collision { a, b, first: smp.drive, last: smp.drive, depth: 0.0, point: w, drive_at_deepest: smp.drive });
                    e.last = smp.drive;
                    if -d > e.depth {
                        e.depth = -d;
                        e.point = w;
                        e.drive_at_deepest = smp.drive;
                    }
                } else if fits.contains_key(&key) {
                    // (How near a slider is to its guide is its fit.)
                } else if d > set.touch {
                    let e = near.entry(key).or_insert(Clearance { a, b, gap: f64::INFINITY, drive_at: smp.drive, point: w });
                    if d < e.gap {
                        e.gap = d;
                        e.drive_at = smp.drive;
                        e.point = w;
                    }
                } else {
                    met.entry(key).or_insert((smp.drive, w));
                }
            }
        }
        for (&key, more) in pairs.iter().zip(between).chain(pairs.iter().zip(hinged)) {
            let (a, b) = (&parts[key.0].2, &parts[key.1].2);
            for (drive, d, w) in more {
                if d < fits.get(&key).unwrap_or(&0.0) - set.touch {
                    let e = coll.entry(key).or_insert(Collision { a: a.clone(), b: b.clone(), first: drive, last: drive, depth: 0.0, point: w, drive_at_deepest: drive });
                    // (In the order the sweep goes.)
                    let way = (out.requested.1 - out.requested.0).signum();
                    if (drive - e.first) * way < 0.0 {
                        e.first = drive;
                    }
                    if (drive - e.last) * way > 0.0 {
                        e.last = drive;
                    }
                    if -d > e.depth {
                        (e.depth, e.point, e.drive_at_deepest) = (-d, w, drive);
                    }
                } else if fits.contains_key(&key) {
                } else if d > set.touch {
                    let e = near.entry(key).or_insert(Clearance { a: a.clone(), b: b.clone(), gap: f64::INFINITY, drive_at: drive, point: w });
                    if d < e.gap {
                        (e.gap, e.drive_at, e.point) = (d, drive, w);
                    }
                } else {
                    met.entry(key).or_insert((drive, w));
                }
            }
        }
        for (key, (drive, w)) in met {
            if let Some(e) = near.get_mut(&key) {
                (e.gap, e.drive_at, e.point) = (0.0, drive, w);
            }
        }
        fn ordered<K: Ord + Copy, V>(m: HashMap<K, V>) -> Vec<(K, V)> {
            let mut v: Vec<(K, V)> = m.into_iter().collect();
            v.sort_unstable_by_key(|e| e.0);
            v
        }
        let mut c: Vec<Collision> = ordered(coll).into_iter().map(|e| e.1).collect();
        c.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        out.collisions = c;
        let mut n: Vec<Clearance> = ordered(near).into_iter().filter(|(k, _)| !out.collisions.iter().any(|c| c.a == parts[k.0].2 && c.b == parts[k.1].2)).map(|(_, v)| v).collect();
        n.sort_by(|a, b| a.gap.total_cmp(&b.gap));
        out.clearances = n;
        let mut r: Vec<Rub> = ordered(rub).into_iter().map(|((x, y, _), (sl, at))| Rub { a: parts[x].2.clone(), b: parts[y].2.clone(), at, sliding: sl }).filter(|r| r.sliding > 1e-6).collect();
        r.sort_by(|a, b| b.sliding.total_cmp(&a.sliding));
        out.rubbing = r;
    }

    /// Quasi-static forces at one sample: the driver's holding effort and each joint's reaction.
    pub fn statics(&self, sample: &Sample, drive: usize, loads: &[Load]) -> Statics {
        let s = Solver::new(self);
        let hints: Vec<f64> = sample.values.iter().map(|v| v.unwrap_or(0.0)).collect();
        let poses = &sample.poses;
        let (jm, tags) = s.jacobian(poses, &hints, Some((drive, sample.values[drive].unwrap_or(0.0))));
        let n = s.nvar();
        // Generalised loads Q in variable space (force on translation, moment/scale on rotation).
        let mut q = vec![0.0; n];
        let add_force = |q: &mut Vec<f64>, l: usize, at: Vec3, f: Vec3| {
            let r = at - s.center(poses, l);
            let m = r.cross(f);
            for (k, v) in [f.x, f.y, f.z, m.x / s.scale, m.y / s.scale, m.z / s.scale].into_iter().enumerate() {
                q[6 * l + k] += v;
            }
        };
        for ld in loads {
            match ld {
                Load::Force { link, point, force } => add_force(&mut q, *link, poses[*link].to_world(*point), *force),
                Load::Torque { link, torque } => {
                    for (k, v) in [torque.x, torque.y, torque.z].into_iter().enumerate() {
                        q[6 * link + 3 + k] += v / s.scale;
                    }
                }
                Load::Weight { g } => {
                    for (i, l) in self.links.iter().enumerate() {
                        if l.mass > 0.0 {
                            add_force(&mut q, i, poses[i].to_world(l.center), *g * (l.mass / 1000.0));
                        }
                    }
                }
                Load::Effort { joint, effort } => {
                    // Generalised force = effort · ∂q/∂x.
                    let h = 1e-6 * s.scale;
                    let mut dx = vec![0.0; n];
                    for k in 0..n {
                        dx[k] = h;
                        let a = s.value(&s.apply(poses, &dx, 1.0), *joint, hints[*joint]).unwrap_or(0.0);
                        dx[k] = -h;
                        let b = s.value(&s.apply(poses, &dx, 1.0), *joint, hints[*joint]).unwrap_or(0.0);
                        dx[k] = 0.0;
                        q[k] += effort * (a - b) / (2.0 * h);
                    }
                }
            }
        }
        // Gauge rows are bookkeeping, not joints: they carry nothing (a torque about a ball-ball
        // coupler's own line is left unbalanced, as it is in the real part).
        let mut jm = jm;
        for (row, t) in tags.iter().enumerate() {
            if *t == Tag::Gauge {
                for k in 0..jm.cols {
                    jm.set(row, k, 0.0);
                }
            }
        }
        // Jᵀ λ = −Q.
        let jt = jm.t();
        let neg: Vec<f64> = q.iter().map(|x| -x).collect();
        let (lam, _) = lstsq(&jt, &neg, 1e-9);
        let back = jt.mul_vec(&lam);
        let unbalanced = back.iter().zip(&q).map(|(a, b)| (a + b) * (a + b)).sum::<f64>().sqrt();
        let unit = s.unit(drive);
        let mut drive_effort = 0.0;
        let mut per_joint: Vec<Vec<usize>> = vec![Vec::new(); self.joints.len()];
        for (row, t) in tags.iter().enumerate() {
            match t {
                Tag::Drive => drive_effort = lam[row] * unit,
                Tag::Force(j) | Tag::Moment(j) | Tag::Couple(j) => per_joint[*j].push(row),
                Tag::Gauge => {}
            }
        }
        let mut reactions = Vec::new();
        let mut friction_effort = 0.0;
        // What a nut is pushed with pushes its screw back, along the screw: what that turns on takes it.
        let mut thrust = vec![Vec3::ZERO; self.joints.len()];
        for (j, rows) in per_joint.iter().enumerate() {
            if let JointKind::Coupled { driver, driven, .. } | JointKind::Cam { cam: driver, follower: driven, .. } = &self.joints[j].kind
                && self.joints[j].friction.is_some_and(|f| f.1 > 0.0)
                && self.joints[*driver].value_kind() == Some(true)
                && self.joints[*driven].value_kind() == Some(false)
                && let Some(ax) = self.joints[*driver].axis()
            {
                let m: f64 = rows.iter().map(|&r| lam[r]).sum();
                thrust[*driver] = thrust[*driver] + Solver::pose(poses, self.joints[*driver].a).dir_to_world(ax) * (m * s.unit(*driven));
            }
        }
        // And what teeth and belts push the two they join with, across what those turn on. (Of a wheel with 3 N m on it, at 40 mm, 80 N on
        // its pin and the pinion's: with none of it they rubbed on nothing and never wore.)
        let mut across = vec![Vec3::ZERO; self.joints.len()];
        for (j, rows) in per_joint.iter().enumerate() {
            let (Some(through), JointKind::Gear { driver, driven, ratio } | JointKind::Belt { driver, driven, ratio } | JointKind::Coupled { driver, driven, ratio, .. }) = (self.joints[j].through, &self.joints[j].kind) else { continue };
            let m: f64 = rows.iter().map(|&r| lam[r]).sum::<f64>() * s.unit(*driven);
            let (one, two) = (&self.joints[*driver], &self.joints[*driven]);
            let (Some(a), Some(b)) = (one.axis(), two.axis()) else { continue };
            let (a, b) = (Solver::pose(poses, one.a).dir_to_world(a), Solver::pose(poses, two.a).dir_to_world(b));
            let (p, q) = (poses[one.b].to_world(one.point), poses[two.b].to_world(two.point));
            let on_driven = match (one.value_kind(), two.value_kind()) {
                (Some(true), Some(true)) if a.dot(b).abs() > 0.999 => {
                    let apart = (q - p) - b * (q - p).dot(b);
                    let Some(away) = apart.try_normalized() else { continue };
                    match through {
                        Through::Teeth => {
                            // (The two axes may be written either way round.)
                            let k = ratio * a.dot(b).signum();
                            // Of a ring and what runs in it the larger has the other on its own side of the teeth.
                            let (r, touch, push) = if k < 0.0 { (apart.length() / (1.0 - k), away * -1.0, 1.0) } else if k < 1.0 { (apart.length() / (1.0 - k), away * -1.0, -1.0) } else if k > 1.0 { (apart.length() / (k - 1.0), away, 1.0) } else { continue };
                            let f = m / r;
                            b.cross(touch) * f - touch * (push * LEAN * f.abs())
                        }
                        Through::Belt { r } if r > 0.0 => away * (-BOTH_RUNS * (m / r).abs()),
                        Through::Belt { .. } => continue,
                    }
                }
                // (A rack: along its way, and off its pinion.)
                (Some(true), Some(false)) if a.dot(b).abs() < 0.1 => match through {
                    Through::Teeth => b * m + a.cross(b) * (LEAN * m.abs()),
                    Through::Belt { .. } => b * (BOTH_RUNS * m),
                },
                _ => continue,
            };
            // (What holds them pushes back. Along its own way nothing holds a slide.)
            let held = if two.value_kind() == Some(false) { on_driven - b * on_driven.dot(b) } else { on_driven };
            across[*driven] = across[*driven] - if matches!(through, Through::Belt { .. }) && two.value_kind() == Some(false) { Vec3::ZERO } else { held };
            across[*driver] = across[*driver] + on_driven;
        }
        for (j, rows) in per_joint.iter().enumerate() {
            let js = &self.joints[j];
            if js.is_coupling() {
                let m: f64 = rows.iter().map(|&r| lam[r]).sum::<f64>();
                let unit = match &js.kind {
                    JointKind::Gear { driven, .. } | JointKind::Belt { driven, .. } | JointKind::Coupled { driven, .. } => s.unit(*driven),
                    _ => 1.0,
                };
                // (A nut on a thread: what it is pushed with rubs all round the screw as that turns.)
                if let (Some((mu, r)), JointKind::Coupled { driver, .. } | JointKind::Cam { cam: driver, .. }) = (js.friction, &js.kind)
                    && let Some(rate) = sample.rates[*driver]
                {
                    friction_effort += mu * r * (m * unit).abs() * rate.abs();
                }
                if let (Some((lost, 0.0)), JointKind::Gear { driven, .. } | JointKind::Coupled { driven, .. }) = (js.friction, &js.kind)
                    && let Some(rate) = sample.rates[*driven]
                {
                    friction_effort += lost * (m * unit).abs() * rate.abs();
                }
                reactions.push(Reaction { joint: j, force: Vec3::ZERO, moment: (m * unit).abs() });
                continue;
            }
            // Generalised force this joint puts on link b.
            let b = js.b;
            let mut g = [0.0; 6];
            for &r in rows {
                for (k, gk) in g.iter_mut().enumerate() {
                    *gk += jm.at(r, 6 * b + k) * lam[r];
                }
            }
            let f = Vec3 { x: g[0], y: g[1], z: g[2] } + thrust[j] + across[j];
            let m_ref = Vec3 { x: g[3], y: g[4], z: g[5] } * s.scale;
            let p = poses[b].to_world(js.point);
            let m_p = m_ref - (p - s.center(poses, b)).cross(f);
            // The joint's own free direction carries no moment (a pin's turn).
            let m_p = match js.axis() {
                Some(ax) if matches!(js.kind, JointKind::Revolute { .. } | JointKind::Cylindrical { .. } | JointKind::Screw { .. }) => {
                    let ax = Solver::pose(poses, js.a).dir_to_world(ax);
                    m_p - ax * m_p.dot(ax)
                }
                _ => m_p,
            };
            if let (Some((mu, r)), Some(rate)) = (js.friction, sample.rates[j]) {
                // A pin: friction torque μ·r·|F| times its turn per unit input. A slide: μ·|F|
                // times its travel per unit input.
                let arm = if js.value_kind() == Some(true) { r } else { 1.0 };
                // (Pushed off the middle of its guide a slide bears on both ends of that, on opposite sides.)
                let bears = if js.value_kind() == Some(true) || r <= 0.0 { f.length() } else { f.length().max(2.0 * m_p.length() / r) };
                friction_effort += mu * arm * bears * rate.abs();
            }
            reactions.push(Reaction { joint: j, force: f, moment: m_p.length() });
        }
        Statics { drive_effort, friction_effort, reactions, unbalanced }
    }

    /// Input effort by virtual work: minus the loads' power per unit driver speed.
    pub fn effort_by_virtual_work(&self, sample: &Sample, loads: &[Load]) -> f64 {
        let mut power = 0.0;
        let vel = |l: usize, at: Vec3| {
            let (v, w) = sample.twists[l];
            v + w.cross(at - sample.poses[l].pos)
        };
        for ld in loads {
            match ld {
                Load::Force { link, point, force } => power += force.dot(vel(*link, sample.poses[*link].to_world(*point))),
                Load::Torque { link, torque } => power += torque.dot(sample.twists[*link].1),
                Load::Weight { g } => {
                    for (i, l) in self.links.iter().enumerate() {
                        power += (*g * (l.mass / 1000.0)).dot(vel(i, sample.poses[i].to_world(l.center)));
                    }
                }
                Load::Effort { joint, effort } => power += effort * sample.rates[*joint].unwrap_or(0.0),
            }
        }
        -power
    }

    /// The driver's effort over a sweep as digest lines: the peak holding effort and where,
    /// and with joint friction the peak effort to keep it moving.
    pub fn effort_lines(&self, sweep: &Sweep, loads: &[Load]) -> Vec<String> {
        let curve = self.effort_curve(sweep, loads);
        let Some(&(at, peak, _)) = curve.iter().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())) else { return vec![] };
        let d = sweep.drive;
        let unit = if sweep.angular[d] == Some(true) { "N·mm" } else { "N" };
        let r2 = |x: f64| (x * 100.0).round() / 100.0;
        let mut out = vec![format!(
            "`{}` needs up to {} {unit} to hold the load (at `{}` = {}); mean {} {unit}",
            sweep.name(d),
            r2(peak.abs()),
            sweep.name(d),
            sweep.v(d, at),
            r2(curve.iter().map(|c| c.1.abs()).sum::<f64>() / curve.len() as f64)
        )];
        if let Some(&(fat, fe, ff)) = curve.iter().filter(|c| c.2 > 0.0).max_by(|a, b| (a.1.abs() + a.2).total_cmp(&(b.1.abs() + b.2))) {
            out.push(format!("with joint friction it needs up to {} {unit} to keep moving (at {}, of which friction {})", r2(fe.abs() + ff), sweep.v(d, fat), r2(ff)));
        }
        out
    }

    /// The driver's effort over a sweep: (driver value, effort, friction effort) per sample.
    pub fn effort_curve(&self, sweep: &Sweep, loads: &[Load]) -> Vec<(f64, f64, f64)> {
        sweep.samples.iter().map(|smp| {
            let st = self.statics(smp, sweep.drive, loads);
            (smp.drive, st.drive_effort, st.friction_effort)
        }).collect()
    }
}

impl Sweep {
    fn name(&self, j: usize) -> &str {
        &self.names[j]
    }
    fn v(&self, j: usize, x: f64) -> String {
        fmt_val(x, self.angular[j])
    }

    /// The sweep as digest lines.
    pub fn lines(&self) -> Vec<String> {
        let d = self.drive;
        let mut out = Vec::new();
        let motions = match self.mobility {
            0 => "locked (no free motion)".to_string(),
            1 => "1 free motion".to_string(),
            m => format!("{m} free motions"),
        };
        out.push(format!("mechanism: {} joints, {motions}; driven by `{}`", self.names.len(), self.name(d)));
        if self.full_turn {
            out.push(format!("`{}` turns all the way round{}", self.name(d), if self.closes { "" } else { " but the linkage does not return to its start" }));
        } else if let Some(l) = &self.lock {
            let why = match &l.aligned {
                Some((a, b, j)) => format!(": `{a}` and `{b}` line up at `{j}` (a dead point)"),
                None => ": the joints cannot close beyond it".to_string(),
            };
            out.push(format!(
                "`{}` can only go from {} to {} of the {} to {} asked{}",
                self.name(d),
                self.v(d, self.reached.0),
                self.v(d, self.reached.1),
                self.v(d, self.requested.0),
                self.v(d, self.requested.1),
                why
            ));
        } else {
            out.push(format!("`{}` moves {} to {}", self.name(d), self.v(d, self.reached.0), self.v(d, self.reached.1)));
        }
        for (j, r) in self.ranges.iter().enumerate() {
            if j == d {
                continue;
            }
            if let Some((lo, hi)) = r {
                let ex: Vec<&Extreme> = self.extremes.iter().filter(|e| e.joint == j).collect();
                let mut s = format!("`{}` ranges {} to {}", self.name(j), self.v(j, *lo), self.v(j, *hi));
                if !ex.is_empty() {
                    let more = ex.len().saturating_sub(4);
                    let mut at: Vec<String> = ex.iter().take(4).map(|e| format!("{} at `{}` = {}", self.v(j, e.value), self.name(d), self.v(d, e.drive_at))).collect();
                    if more > 0 {
                        at.push(format!("and {more} more"));
                    }
                    s += &format!("; turns back at {} (toggle positions: driven from `{}` these are dead points)", at.join(", "), self.name(j));
                }
                out.push(s);
            }
        }
        for c in self.collisions.iter().take(4) {
            out.push(format!(
                "collision: `{}` hits `{}` from `{}` = {} to {}, up to {} mm deep near {} (at {})",
                c.a,
                c.b,
                self.name(d),
                self.v(d, c.first),
                self.v(d, c.last),
                (c.depth * 100.0).round() / 100.0,
                fmt_pt(c.point),
                self.v(d, c.drive_at_deepest)
            ));
        }
        for c in self.clearances.iter().take(3) {
            let how = if c.gap > 0.0 { format!("at {} mm", (c.gap * 100.0).round() / 100.0) } else { "touching it or within 0.05 mm of it".into() };
            out.push(format!("closest approach: `{}` passes `{}` {how} when `{}` = {}, near {}", c.a, c.b, self.name(d), self.v(d, c.drive_at), fmt_pt(c.point)));
        }
        for r in self.rubbing.iter().take(3) {
            out.push(format!("rubbing: `{}` slides {} mm against `{}` over the sweep, near {}", r.a, (r.sliding * 10.0).round() / 10.0, r.b, fmt_pt(r.at)));
        }
        if self.redundant > 0 {
            out.push(format!("note: {} joint equations repeat others (a planar linkage in 3D); forces across the plane are shared evenly", self.redundant));
        }
        out.extend(self.notes.iter().cloned());
        out.extend(self.warnings.iter().map(|w| format!("warning: {w}")));
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Planar four-bar in closed form: classification, ranges, toggle and dead points.

/// Planar four-bar: ground pivots O2 = (0, 0) and O4 = (ground, 0); crank O2–A, coupler A–B,
/// rocker O4–B. Angles from +x, counter-clockwise, in radians.
#[derive(Clone, Copy, Debug)]
pub struct FourBar {
    pub ground: f64,
    pub crank: f64,
    pub coupler: f64,
    pub rocker: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grashof {
    /// Shortest link is the crank: it turns fully, the rocker swings.
    CrankRocker,
    /// Shortest link is the ground: both cranks turn fully (drag link).
    DoubleCrank,
    /// Shortest link is the rocker: the output turns fully, the input swings.
    RockerCrank,
    /// Shortest link is the coupler: both side links swing (the coupler turns fully).
    DoubleRocker,
    /// s + l = p + q: it can fold flat and change branch.
    ChangePoint,
    /// s + l > p + q: no link turns fully.
    TripleRocker,
}

impl FourBar {
    pub fn classify(&self) -> Grashof {
        let mut v = [self.ground, self.crank, self.coupler, self.rocker];
        v.sort_by(|a, b| a.total_cmp(b));
        let (s, l, p, q) = (v[0], v[3], v[1], v[2]);
        let lhs = s + l;
        let rhs = p + q;
        let tol = 1e-9 * l;
        if (lhs - rhs).abs() <= tol {
            return Grashof::ChangePoint;
        }
        if lhs > rhs {
            return Grashof::TripleRocker;
        }
        if s == self.crank {
            Grashof::CrankRocker
        } else if s == self.ground {
            Grashof::DoubleCrank
        } else if s == self.rocker {
            Grashof::RockerCrank
        } else {
            Grashof::DoubleRocker
        }
    }

    /// Distance from A to O4 at crank angle `t`.
    fn f(&self, t: f64) -> f64 {
        (self.crank * self.crank + self.ground * self.ground - 2.0 * self.crank * self.ground * t.dcos()).max(0.0).sqrt()
    }

    /// Rocker angle at crank angle `t` (`open`: B on the left of A→O4), or None if it cannot close.
    pub fn rocker_angle(&self, t: f64, open: bool) -> Option<f64> {
        let a = v2(self.crank * t.dcos(), self.crank * t.dsin());
        let o4 = v2(self.ground, 0.0);
        let f = self.f(t);
        let (b, c) = (self.coupler, self.rocker);
        if f > b + c + 1e-12 || f < (b - c).abs() - 1e-12 || f < 1e-15 {
            return None;
        }
        // From A: along A→O4 by x, across by ±y.
        let x = (b * b - c * c + f * f) / (2.0 * f);
        let y = (b * b - x * x).max(0.0).sqrt();
        let e = (o4 - a) / f;
        let n = v2(-e.y, e.x);
        let bp = a + e * x + n * if open { y } else { -y };
        let d = bp - o4;
        Some(d.y.datan2(d.x))
    }

    /// Transmission angle (between coupler and rocker) at crank angle `t`, radians in [0, π].
    pub fn transmission_angle(&self, t: f64) -> Option<f64> {
        let f = self.f(t);
        let (b, c) = (self.coupler, self.rocker);
        let cm = (b * b + c * c - f * f) / (2.0 * b * c);
        (cm.abs() <= 1.0 + 1e-12).then(|| cm.clamp(-1.0, 1.0).dacos())
    }

    /// Crank angles (in [0, π]; mirror for the lower half) beyond which the crank cannot turn:
    /// coupler and rocker in line. None if the crank turns fully.
    pub fn crank_limits(&self) -> Vec<f64> {
        let (a, d, b, c) = (self.crank, self.ground, self.coupler, self.rocker);
        let mut out = Vec::new();
        for f in [b + c, (b - c).abs()] {
            let cs = (a * a + d * d - f * f) / (2.0 * a * d);
            if cs.abs() < 1.0 {
                out.push(cs.dacos());
            }
        }
        out
    }

    /// Crank angles where crank and coupler line up (the rocker's extremes: toggle positions),
    /// for the `open` branch.
    pub fn toggle_cranks(&self, open: bool) -> Vec<(f64, f64)> {
        let (a, d, b, c) = (self.crank, self.ground, self.coupler, self.rocker);
        let mut out = Vec::new();
        for (len, extended) in [(b + a, true), (b - a, false)] {
            if len <= 0.0 {
                continue;
            }
            // Triangle O2-O4-B with |O2B| = len.
            let cs = (d * d + len * len - c * c) / (2.0 * d * len);
            if cs.abs() > 1.0 {
                continue;
            }
            for sgn in [1.0, -1.0] {
                let phi = sgn * cs.dacos(); // direction of B from O2
                let t = if extended { phi } else { phi + PI };
                let t = t.rem_euclid(TAU);
                if let Some(r) = self.rocker_angle(t, open) {
                    // Keep the ones on this branch: B really on the line through O2 and A.
                    let bpt = v2(d + c * r.dcos(), c * r.dsin());
                    let dir = v2(phi.dcos(), phi.dsin());
                    if (bpt - dir * len).length() < 1e-6 * (a + b + c + d) {
                        out.push((t, r));
                    }
                }
            }
        }
        out
    }

    /// The facts as text.
    pub fn lines(&self) -> Vec<String> {
        let g = self.classify();
        let mut out = vec![format!(
            "four-bar ground {} / crank {} / coupler {} / rocker {}: {}",
            self.ground,
            self.crank,
            self.coupler,
            self.rocker,
            match g {
                Grashof::CrankRocker => "Grashof crank-rocker (the crank turns fully, the rocker swings)",
                Grashof::DoubleCrank => "Grashof double-crank (both side links turn fully)",
                Grashof::RockerCrank => "Grashof rocker-crank (the output turns fully, the input only swings)",
                Grashof::DoubleRocker => "Grashof double-rocker (only the coupler turns fully)",
                Grashof::ChangePoint => "change point (it can fold flat and flip branch: add a stop)",
                Grashof::TripleRocker => "non-Grashof triple-rocker (no link turns fully)",
            }
        )];
        let lim = self.crank_limits();
        if !lim.is_empty() && matches!(g, Grashof::TripleRocker | Grashof::RockerCrank | Grashof::DoubleRocker) {
            let l: Vec<String> = lim.iter().map(|x| format!("±{}°", (x.to_degrees() * 10.0).round() / 10.0)).collect();
            out.push(format!("crank stops at {} (coupler and rocker in line: dead points)", l.join(", ")));
        }
        let mut mu_min = f64::INFINITY;
        for k in 0..720 {
            if let Some(m) = self.transmission_angle(k as f64 * TAU / 720.0) {
                mu_min = mu_min.min(m.min(PI - m));
            }
        }
        if mu_min.is_finite() {
            out.push(format!("worst transmission angle {}° (below 40° it binds and needs much more input torque)", (mu_min.to_degrees() * 10.0).round() / 10.0));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::v3;

    /// A slim post beside a long bar: what is between the bar's points counts as well.
    #[test]
    fn a_slim_post_is_not_missed_between_a_bars_points() {
        let look = |x: f64, y: f64| {
            let mut m = Mechanism::new();
            let bar = m.add_link(Link::with_mesh("bar", TriMesh::cuboid(v3(120.0, 8.0, 4.0), v3(60.0, 0.0, 0.0)), 1.0));
            m.ground_mesh = Some(TriMesh::cylinder(1.5, 60.0, v3(x, y, -30.0), 32));
            m.add_joint(JointSpec::revolute("turn", None, bar, Vec3::ZERO, Vec3::Z));
            let sw = m.sweep(0, 0.0, 0.01, &SweepSettings { steps: 8, ..SweepSettings::default() });
            (sw.collisions.first().map_or(0.0, |c| c.depth), sw.clearances.first().map_or(0.0, |c| c.gap))
        };
        for k in 0..12 {
            // (The bar's side is 4 mm out, and rises by 0.01 of the way along.)
            let x = 40.0 + 0.9 * f64::from(k);
            let (deep, _) = look(x, 4.5 + 0.01 * x);
            assert!((deep - 1.0).abs() < 0.03, "at {x}: {deep} mm deep");
            let (deep, gap) = look(x, 6.0 + 0.01 * x);
            assert!(deep == 0.0 && (gap - 0.5).abs() < 0.03, "at {x}: {gap} mm apart, {deep} deep");
        }
    }

    /// The deepest and the nearest two parts come over a sweep, against a look at every point of
    /// each at positions four times as close.
    #[test]
    fn mesh_checks_miss_nothing() {
        let (mut hits, mut gaps) = (0, 0);
        for round in 0..24 {
            let k = round as f64;
            let mut m = Mechanism::new();
            let arm = m.add_link(Link::with_mesh("arm", TriMesh::cuboid(v3(40.0, 5.0, 4.0), v3(20.0, 0.0, 0.0)), 1.0));
            let tip = m.add_link(Link::with_mesh("tip", TriMesh::icosphere(5.0 + 0.2 * k, v3(46.0, 0.0, 0.7 * k - 6.0), 2), 1.0));
            m.ground_mesh = Some(TriMesh::cuboid(v3(9.0, 11.0, 7.0), v3(41.0 + 0.7 * k, 30.0, 0.3 * k - 4.0)));
            m.add_joint(JointSpec::revolute("turn", None, arm, Vec3::ZERO, v3(0.05 * k, 0.0, 1.0)));
            m.add_joint(JointSpec::revolute("wrist", Some(arm), tip, v3(40.0, 0.0, 0.0), Vec3::Z));
            m.add_joint(JointSpec::gear("gear", 0, 1, -1.5));
            let set = SweepSettings { steps: 60, joined_collisions: true, near: 6.0, ..SweepSettings::default() };
            let sw = m.sweep(0, 0.0, 2.0, &set);
            let fine = m.sweep(0, 0.0, 2.0, &SweepSettings { steps: 240, mesh_every: usize::MAX, ..set.clone() });
            let parts = [(None, m.ground_mesh.as_ref().unwrap()), (Some(arm), m.links[arm].mesh.as_ref().unwrap()), (Some(tip), m.links[tip].mesh.as_ref().unwrap())];
            let solids: Vec<(Option<usize>, Collider)> = parts.into_iter().map(|(l, t)| (l, Collider::new(t.clone(), 0.4))).collect();
            let names = ["ground", "arm", "tip"];
            for x in 0..3 {
                for y in x + 1..3 {
                    // Least distance from either's points to the other's surface: those along the edges it bends at, and all.
                    let mut least = Vec::new();
                    for s in &fine.samples {
                        let pose = |l: Option<usize>| Solver::pose(&s.poses, l);
                        let from = |a: &(Option<usize>, Collider), b: &(Option<usize>, Collider)| {
                            let far = |p: Vec3| b.1.nearest(pose(b.0).to_local(pose(a.0).to_world(p)), 8.0).map_or(f64::INFINITY, |s| s.dist);
                            let bends = a.1.edges.iter().map(|e| far(e.0).min(far(e.1))).fold(f64::INFINITY, f64::min);
                            (bends, a.1.samples.iter().map(|&p| far(p)).fold(bends, f64::min))
                        };
                        let (p, q) = (from(&solids[x], &solids[y]), from(&solids[y], &solids[x]));
                        least.push((p.0.min(q.0), p.1.min(q.1)));
                    }
                    let (least, all) = least.into_iter().fold((f64::INFINITY, f64::INFINITY), |a, b| (a.0.min(b.0), a.1.min(b.1)));
                    let hit = sw.collisions.iter().find(|c| (c.a.as_str(), c.b.as_str()) == (names[x], names[y])).map(|c| c.depth);
                    let gap = sw.clearances.iter().find(|c| (c.a.as_str(), c.b.as_str()) == (names[x], names[y])).map(|c| c.gap);
                    match hit {
                        Some(depth) => {
                            assert!(depth > -least - 0.05 && depth < -all + 0.05, "round {round}: {} into {}: {depth}, {least} and {all}", names[x], names[y]);
                            hits += 1;
                        }
                        None => assert!(least >= -set.touch - 0.01, "round {round}: missed {} into {}, {least}", names[x], names[y]),
                    }
                    if let Some(gap) = gap {
                        assert!((gap - least).abs() < 0.05 || least <= set.touch, "round {round}: {gap} and {least}");
                        gaps += 1;
                    } else {
                        assert!(hit.is_some() || least > set.near.max(set.touch) || least <= set.touch, "round {round}: no gap told, {least}");
                    }
                }
            }
        }
        assert!(hits > 10 && gaps > 3, "{hits} {gaps}");
    }
}
