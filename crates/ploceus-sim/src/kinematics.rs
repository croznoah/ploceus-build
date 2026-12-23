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

use ploceus_geom::math::Math;
use crate::dynamics::mesh::Aabb;
use crate::dynamics::{Collider, Pose, Quat, TriMesh};
use dense::{Mat, lstsq};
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
}

impl Link {
    pub fn new(name: &str) -> Link {
        Link { name: name.into(), mesh: None, mass: 0.0, center: Vec3::ZERO }
    }
    /// With a mesh of the given density (g/cm³): mass and centre come from it.
    pub fn with_mesh(name: &str, mesh: TriMesh, density: f64) -> Link {
        let m = mesh.mass();
        Link { name: name.into(), mass: m.volume.max(0.0) * density * 1e-6, center: m.centroid, mesh: Some(mesh) }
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
    /// (cam angle rad, lift mm), repeating every turn; linear between points.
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
    /// the joint's motion.
    pub friction: Option<(f64, f64)>,
}

impl JointSpec {
    fn link_joint(name: &str, a: Option<usize>, b: usize, point: Vec3, kind: JointKind) -> JointSpec {
        JointSpec { name: name.into(), a, b, point, kind, friction: None }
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
        JointSpec { name: name.into(), a: None, b: usize::MAX, point: Vec3::ZERO, kind, friction: None }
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
    /// ball's centre overlap is not a collision, and parts that slide on each other are not
    /// checked against each other.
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

    /// Residuals (all in mm: angles are multiplied by `scale`) and what each row is.
    fn residual(&self, poses: &[Pose], hints: &[f64], drive: Option<(usize, f64)>, out: &mut Vec<f64>, tags: &mut Vec<Tag>) {
        out.clear();
        tags.clear();
        let s = self.scale;
        for (j, js) in self.m.joints.iter().enumerate() {
            if js.is_coupling() {
                continue;
            }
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
        for (j, js) in self.m.joints.iter().enumerate() {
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
                    out.push(self.slide(poses, *follower) - lift);
                    tags.push(Tag::Couple(j));
                }
                _ => {}
            }
        }
        for &(i, p1, p2) in &self.idle {
            let d0 = (p2 - p1).normalized();
            let d = (poses[i].to_world(p2) - poses[i].to_world(p1)).normalized();
            let c = d0.cross(d);
            let arc = if c.length() > 1e-12 { Quat::from_rotvec(c.normalized() * c.length().datan2(d0.dot(d))) } else { Quat::IDENT };
            // The link's turn less the line's own shortest turn: a pure roll about the line.
            let roll = poses[i].rot.mul(&arc.conj()).to_rotvec();
            out.push(roll.dot(d) * s);
            tags.push(Tag::Gauge);
        }
        if let Some((d, v)) = drive {
            let q = self.value(poses, d, hints[d]).unwrap_or(0.0);
            out.push((q - v) * self.unit(d));
            tags.push(Tag::Drive);
        }
    }

    fn nvar(&self) -> usize {
        6 * self.m.links.len()
    }

    /// Poses moved by `dx` (per link: translation mm, rotation × scale).
    fn apply(&self, poses: &[Pose], dx: &[f64], k: f64) -> Vec<Pose> {
        poses
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let t = Vec3 { x: dx[6 * i], y: dx[6 * i + 1], z: dx[6 * i + 2] } * k;
                let r = Vec3 { x: dx[6 * i + 3], y: dx[6 * i + 4], z: dx[6 * i + 5] } * (k / self.scale);
                // Move the link's centre by t and turn the link about it by r.
                let q = Quat::from_rotvec(r);
                let c = p.to_world(self.centers[i]);
                Pose { pos: c + t + q.rotate(p.pos - c), rot: q.mul(&p.rot).normalized() }
            })
            .collect()
    }

    fn jacobian(&self, poses: &[Pose], hints: &[f64], drive: Option<(usize, f64)>) -> (Mat, Vec<Tag>) {
        let n = self.nvar();
        let (mut r0, mut tags) = (Vec::new(), Vec::new());
        self.residual(poses, hints, drive, &mut r0, &mut tags);
        let mut jm = Mat::zeros(r0.len(), n);
        let h = 1e-6 * self.scale;
        let (mut rp, mut rm, mut tt) = (Vec::new(), Vec::new(), Vec::new());
        let mut dx = vec![0.0; n];
        for k in 0..n {
            dx[k] = h;
            let pp = self.apply(poses, &dx, 1.0);
            dx[k] = -h;
            let pm = self.apply(poses, &dx, 1.0);
            dx[k] = 0.0;
            self.residual(&pp, hints, drive, &mut rp, &mut tt);
            self.residual(&pm, hints, drive, &mut rm, &mut tt);
            for i in 0..r0.len() {
                jm.set(i, k, (rp[i] - rm[i]) / (2.0 * h));
            }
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
        let mut last_j: Option<Mat> = None;
        for _ in 0..40 {
            if err < tol {
                // Polish with one more step on the last Jacobian (no new one): Newton is then
                // well below the tolerance instead of just under it.
                if let Some(jm) = &last_j {
                    let (dx, _) = lstsq(jm, &r, 1e-9);
                    let next = self.apply(&cur, &dx.iter().map(|x| -x).collect::<Vec<_>>(), 1.0);
                    self.residual(&next, hints, drive, &mut r, &mut tags);
                    if r.iter().fold(0.0f64, |a, x| a.max(x.abs())) < err {
                        cur = next;
                    }
                }
                return Some(cur);
            }
            let (jm, _) = self.jacobian(&cur, hints, drive);
            let (mut dx, _) = lstsq(&jm, &r, 1e-9);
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
                    let value = if ra > 0.0 { value.max(va).max(vb) } else { value.min(va).min(vb) };
                    (da + dd * f, value)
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
        let Some(mut poses) = s.solve(&start, &hints, Some((drive, from))) else {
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
        let tan0 = s.tangent(&poses, &hints, drive, cur);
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
                    let nt = s.tangent(&next, &hints, drive, cur + hh);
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
            out.extremes.extend(turning_points(&out.samples, j, out.full_turn && out.closes, out.ranges[j]));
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
        // fit (a pin in its hole), or None when they slide along each other everywhere.
        let zones = |a: Option<usize>, b: Option<usize>, poses: &[Pose]| -> Option<Vec<(Vec3, Option<Vec3>)>> {
            let mut z = Vec::new();
            for j in self.joints.iter().filter(|j| !j.is_coupling() && ((j.a == a && Some(j.b) == b) || (j.a == b && Some(j.b) == a))) {
                let pa = Solver::pose(poses, j.a);
                match j.kind {
                    JointKind::Revolute { axis } => z.push((pa.to_world(j.point), Some(pa.dir_to_world(axis)))),
                    JointKind::Ball => z.push((pa.to_world(j.point), None)),
                    _ => return None,
                }
            }
            Some(z)
        };
        let in_zone = |z: &[(Vec3, Option<Vec3>)], p: Vec3| {
            z.iter().any(|(c, ax)| {
                let d = p - *c;
                let r = match ax {
                    Some(a) => (d - *a * d.dot(*a)).length(),
                    None => d.length(),
                };
                r < set.joint_zone
            })
        };
        let _ = s;
        let mut coll: HashMap<(usize, usize), Collision> = HashMap::new();
        let mut near: HashMap<(usize, usize), Clearance> = HashMap::new();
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
        let look = |at: usize| -> Vec<Near> {
            let smp = &out.samples[at];
            let mut found = Vec::new();
            let pose = |l: Option<usize>| Solver::pose(&smp.poses, l);
            let boxes: Vec<Aabb> = parts.iter().map(|(l, c, _)| c.bounds.transformed(|p| pose(*l).to_world(p))).collect();
            for x in 0..parts.len() {
                for y in 0..parts.len() {
                    if x == y || !boxes[x].grow(reach).overlaps(&boxes[y]) {
                        continue;
                    }
                    let (lx, cx, _) = &parts[x];
                    let (ly, cy, _) = &parts[y];
                    let (px, py) = (pose(*lx), pose(*ly));
                    let q = boxes[y].grow(reach);
                    let local = q.transformed(|p| px.to_local(p));
                    let mut idx = Vec::new();
                    cx.samples_in(&local, &mut idx);
                    let zone = if set.joined_collisions { Some(Vec::new()) } else { zones(*lx, *ly, &smp.poses) };
                    let mut deepest: Option<(f64, Vec3)> = None;
                    let mut touches = Vec::new();
                    for k in idx {
                        let lp = cx.samples[k as usize];
                        let w = px.to_world(lp);
                        let ly_p = py.to_local(w);
                        let Some(sp) = cy.nearest(ly_p, reach).or_else(|| {
                            // Deeper inside than `reach`: measure how deep.
                            if cy.bounds.contains(ly_p) { cy.nearest(ly_p, f64::INFINITY).filter(|s| s.dist < 0.0) } else { None }
                        }) else {
                            continue;
                        };
                        if zone.as_ref().is_some_and(|z| !in_zone(z, w)) && deepest.map(|d| sp.dist < d.0).unwrap_or(true) {
                            deepest = Some((sp.dist, w));
                        }
                        if sp.dist.abs() <= set.touch {
                            touches.push(Touch { sample: k, local: lp, other: ly_p, normal: sp.normal });
                        }
                    }
                    if deepest.is_some() || !touches.is_empty() {
                        found.push(Near { x, y, deepest, touches });
                    }
                }
            }
            found
        };
        for (&si, found) in at.iter().zip(crate::pool::map(at.len(), |i| look(at[i]))) {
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
                if d < -set.touch {
                    let e = coll.entry(key).or_insert(Collision { a, b, first: smp.drive, last: smp.drive, depth: 0.0, point: w, drive_at_deepest: smp.drive });
                    e.last = smp.drive;
                    if -d > e.depth {
                        e.depth = -d;
                        e.point = w;
                        e.drive_at_deepest = smp.drive;
                    }
                } else if d > set.touch {
                    let e = near.entry(key).or_insert(Clearance { a, b, gap: f64::INFINITY, drive_at: smp.drive, point: w });
                    if d < e.gap {
                        e.gap = d;
                        e.drive_at = smp.drive;
                        e.point = w;
                    }
                }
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
        for (j, rows) in per_joint.iter().enumerate() {
            let js = &self.joints[j];
            if js.is_coupling() {
                let m: f64 = rows.iter().map(|&r| lam[r]).sum::<f64>();
                let unit = match &js.kind {
                    JointKind::Gear { driven, .. } | JointKind::Belt { driven, .. } | JointKind::Coupled { driven, .. } => s.unit(*driven),
                    _ => 1.0,
                };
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
            let f = Vec3 { x: g[0], y: g[1], z: g[2] };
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
                friction_effort += mu * arm * f.length() * rate.abs();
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
                    let at: Vec<String> = ex.iter().map(|e| format!("{} at `{}` = {}", self.v(j, e.value), self.name(d), self.v(d, e.drive_at))).collect();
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
            out.push(format!("closest approach: `{}` passes `{}` at {} mm when `{}` = {}, near {}", c.a, c.b, (c.gap * 100.0).round() / 100.0, self.name(d), self.v(d, c.drive_at), fmt_pt(c.point)));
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
