//! Rigid bodies with momentum: falls, bounces, tumbling, rolling, and things that slide, tip
//! or roll off. The quasi-static engine in ploceus-eval (`rigid.rs`) answers "where does it end
//! up if let go slowly"; this one answers "what happens when it is dropped, knocked, spun or
//! driven", with speed, impacts and where surfaces rub.
//!
//! Model:
//! - Bodies are closed triangle meshes (mm) with a density (g/cm³), or fixed. A floor plane is
//!   optional. Contacts are found both ways between sample points of one mesh (corners and
//!   points along long edges) and the other mesh's surface (signed distance, BVH), so
//!   corner-on-face, edge-on-face and face-on-face all hold.
//! - Velocity-level sequential impulses with Coulomb friction (a friction disc, not a
//!   pyramid) and restitution, warm-started from the last step. Speculative contacts stop fast
//!   bodies tunnelling; penetration is removed by a position pass that adds no energy.
//! - Semi-implicit Euler with an implicit gyroscopic term, so free tumbling keeps its angular
//!   momentum and does not blow up.
//! - Joints (ball, hinge, slide) with limits, springs, motors (a linear torque-speed curve)
//!   and Coulomb + viscous friction; spring-damper elements between bodies; constant loads.
//! - Bodies that stay slow for a while sleep; when every moving body sleeps the run stops.
//!   A run goes on to its end however long that takes; one given a budget says what it skipped.
//!
//! Units at the API: mm, s, g/cm³, N, N·mm, rad (degrees only in report text). Internally
//! mass is kg, so force is kg·mm/s² = mN.

pub mod math;
pub mod mesh;

pub use math::{Mat3, Pose, Quat};
pub use mesh::{Aabb, Collider, TriMesh};

use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3, v3};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Standard gravity, mm/s².
pub const G: f64 = 9806.65;
/// N to internal force units (kg·mm/s²).
const N: f64 = 1000.0;

/// A body in a dynamic run.
#[derive(Clone, Debug)]
pub struct BodySpec {
    pub name: String,
    /// Where the body is at the start, in world coordinates (mm).
    pub mesh: TriMesh,
    /// g/cm³ (PLA ≈ 1.24). Ignored for fixed bodies.
    pub density: f64,
    pub fixed: bool,
    /// Starting velocity of the centre of mass (mm/s) and spin (rad/s).
    pub velocity: Vec3,
    pub spin: Vec3,
    /// Coulomb friction coefficient (combined with the other surface's as √(μa·μb)).
    pub friction: f64,
    /// Coefficient of restitution (the larger of the two surfaces' is used).
    pub restitution: f64,
    /// Longest gap between contact sample points along an edge (mm); 0 = a twelfth of its size.
    pub sample_spacing: f64,
    /// Its centre of mass, where that is not the middle of the shape (parts of different stuff,
    /// what is bolted on).
    pub centre: Option<Vec3>,
}

impl BodySpec {
    pub fn new(name: &str, mesh: TriMesh) -> BodySpec {
        BodySpec { name: name.into(), mesh, density: 1.24, fixed: false, velocity: Vec3::ZERO, spin: Vec3::ZERO, friction: 0.5, restitution: 0.3, sample_spacing: 0.0, centre: None }
    }
    pub fn fixed(mut self) -> Self {
        self.fixed = true;
        self
    }
    pub fn centre(mut self, c: Vec3) -> Self {
        self.centre = Some(c);
        self
    }
    pub fn density(mut self, d: f64) -> Self {
        self.density = d;
        self
    }
    pub fn friction(mut self, mu: f64) -> Self {
        self.friction = mu;
        self
    }
    pub fn restitution(mut self, e: f64) -> Self {
        self.restitution = e;
        self
    }
    pub fn velocity(mut self, v: Vec3) -> Self {
        self.velocity = v;
        self
    }
    pub fn spin(mut self, w: Vec3) -> Self {
        self.spin = w;
        self
    }
}

/// A motor on a joint: torque (N·mm, hinge) or force (N, slide) falling linearly from `stall`
/// at rest to 0 at `free_speed` (rad/s or mm/s; its sign is the direction it drives), and
/// braking along the same line when a load overdrives it past its free speed. A free speed of
/// 0 makes it a brake that holds up to `stall`.
#[derive(Clone, Copy, Debug)]
pub struct Motor {
    pub stall: f64,
    pub free_speed: f64,
}

/// A spring at a joint: `k` (N·mm/rad or N/mm) toward `rest` (rad or mm), with `damping`
/// (N·mm·s/rad or N·s/mm).
#[derive(Clone, Copy, Debug)]
pub struct JointSpring {
    pub k: f64,
    pub rest: f64,
    pub damping: f64,
}

/// Friction in a joint: a constant `coulomb` torque/force that must be overcome to move it,
/// plus `viscous` (per rad/s or per mm/s).
#[derive(Clone, Copy, Debug, Default)]
pub struct JointFriction {
    pub coulomb: f64,
    pub viscous: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JointKind {
    /// The bodies share a point and turn freely about it.
    Ball,
    /// Turns about `axis` through the point.
    Hinge { axis: Vec3 },
    /// Slides along `axis`, no turning.
    Slide { axis: Vec3 },
}

/// A joint between `body` and `base` (another body, or the world when `None`), through
/// `point` (world, at the start). Its value is `body`'s motion relative to `base`, 0 at start.
#[derive(Clone, Debug)]
pub struct JointSpec {
    pub name: String,
    pub body: usize,
    pub base: Option<usize>,
    pub point: Vec3,
    pub kind: JointKind,
    /// Stops (rad or mm from the start).
    pub limits: Option<(f64, f64)>,
    pub spring: Option<JointSpring>,
    pub motor: Option<Motor>,
    pub friction: JointFriction,
}

impl JointSpec {
    pub fn new(name: &str, body: usize, base: Option<usize>, point: Vec3, kind: JointKind) -> JointSpec {
        JointSpec { name: name.into(), body, base, point, kind, limits: None, spring: None, motor: None, friction: JointFriction::default() }
    }
}

/// A spring-damper between two points (world at the start) on `a` and on `b` (or the world).
#[derive(Clone, Debug)]
pub struct SpringSpec {
    pub name: String,
    pub a: usize,
    pub a_point: Vec3,
    pub b: Option<usize>,
    pub b_point: Vec3,
    /// N/mm.
    pub k: f64,
    /// N·s/mm.
    pub damping: f64,
    /// Free length (mm); `None` = the starting distance.
    pub rest: Option<f64>,
}

/// A constant force (N) at a point (world at the start) of a body, turning with it.
#[derive(Clone, Debug)]
pub struct LoadSpec {
    pub body: usize,
    pub point: Vec3,
    pub force: Vec3,
}

#[derive(Clone, Debug)]
pub struct World {
    pub bodies: Vec<BodySpec>,
    /// An infinite floor at this height (z, mm), facing +z.
    pub floor: Option<f64>,
    pub floor_friction: f64,
    pub floor_restitution: f64,
    /// mm/s².
    pub gravity: Vec3,
    pub joints: Vec<JointSpec>,
    pub springs: Vec<SpringSpec>,
    pub loads: Vec<LoadSpec>,
}

impl World {
    pub fn new() -> World {
        World { bodies: vec![], floor: None, floor_friction: 0.5, floor_restitution: 0.3, gravity: v3(0.0, 0.0, -G), joints: vec![], springs: vec![], loads: vec![] }
    }
    pub fn with_floor(mut self, z: f64) -> World {
        self.floor = Some(z);
        self
    }
    pub fn add(&mut self, b: BodySpec) -> usize {
        self.bodies.push(b);
        self.bodies.len() - 1
    }
}

impl Default for World {
    fn default() -> Self {
        World::new()
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    /// Time step (s).
    pub dt: f64,
    /// Simulated time to cover at most (s).
    pub duration: f64,
    /// Wall-clock budget.
    pub budget: Duration,
    /// Velocity iterations per step.
    pub iterations: usize,
    /// Let slow bodies sleep, and stop when every moving body sleeps.
    pub sleep: bool,
    /// Below this speed (mm/s) for `sleep_time` a body sleeps.
    pub sleep_speed: f64,
    pub sleep_time: f64,
    /// Approach speeds above this (mm/s) are recorded as impacts.
    pub impact_speed: f64,
    /// Contact regions for wear are cells this size (mm) on the rubbing body.
    pub wear_cell: f64,
    /// Contacts are tracked this close (mm) before touching.
    pub margin: f64,
    /// Record every body's pose every this many steps (0: no trace).
    pub trace_every: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            dt: 1.0 / 2000.0,
            duration: 3.0,
            budget: Duration::from_secs(86_400),
            iterations: 16,
            sleep: true,
            sleep_speed: 3.0,
            sleep_time: 0.3,
            impact_speed: 100.0,
            wear_cell: 2.0,
            margin: 0.3,
            trace_every: 0,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Report

#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// Every moving body came to rest at this time (s).
    Settled(f64),
    /// Ran the whole requested duration; something was still moving.
    Duration,
    /// Ran out of wall-clock budget after simulating `simulated` of `requested` seconds.
    Budget { simulated: f64, requested: f64 },
}

#[derive(Clone, Debug)]
pub struct BodyReport {
    pub name: String,
    pub fixed: bool,
    /// Where the body ends: takes its starting (world) coordinates to where they end up.
    pub placement: Frame,
    /// Centre of mass at the end (mm), and how far it moved (mm, straight line).
    pub center: Vec3,
    pub moved: f64,
    /// Length of the path the centre of mass took (mm).
    pub travelled: f64,
    /// Net rotation start to end (degrees).
    pub turned: f64,
    /// Total rotation accumulated over the run (degrees): rolling or tumbling shows here.
    pub spun: f64,
    /// Tilt of the body's starting "up" from vertical at the end (degrees).
    pub tilt: f64,
    /// Tilted over by more than 30° (never for a ball-like body).
    pub tipped: bool,
    pub max_speed: f64,
    pub max_speed_at: f64,
    /// rad/s.
    pub max_spin: f64,
    pub final_speed: f64,
    /// Velocity (mm/s) and spin (rad/s) at the end.
    pub velocity: Vec3,
    pub spin: Vec3,
    /// What it touched at the start and at the end ("floor" for the floor).
    pub started_on: Vec<String>,
    pub rests_on: Vec<String>,
    /// Supports it touched at the start and no longer touches: it slid, rolled or fell off.
    pub left: Vec<String>,
    /// Fell far below everything (off the edge of the world).
    pub fell_out: bool,
    /// Asleep (at rest) from this time on.
    pub rest_at: Option<f64>,
    pub mass: f64,
}

#[derive(Clone, Debug)]
pub struct Impact {
    pub time: f64,
    pub body: String,
    pub other: String,
    /// World point (mm).
    pub point: Vec3,
    /// Approach speed along the contact normal (mm/s).
    pub speed: f64,
    /// N·s.
    pub impulse: f64,
}

/// Where two surfaces rubbed, and how far they slid past each other there.
#[derive(Clone, Debug)]
pub struct Wear {
    pub body: String,
    pub other: String,
    /// Centre of the region on `body`, in its starting (world) coordinates (mm).
    pub at: Vec3,
    /// Accumulated sliding distance (mm).
    pub sliding: f64,
    /// Peak normal force in the region (N).
    pub peak_force: f64,
    /// Time in contact (s).
    pub contact_time: f64,
    /// The normal force times the sliding, summed over the run (N·mm): what Archard wear reads
    /// (`wear::volume(k, 1.0, force_slide)` is the volume worn).
    pub force_slide: f64,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub bodies: Vec<BodyReport>,
    /// Largest first.
    pub impacts: Vec<Impact>,
    /// Longest sliding first, then the most worn.
    pub wear: Vec<Wear>,
    pub simulated: f64,
    pub steps: usize,
    pub stop: Stop,
    pub warnings: Vec<String>,
    pub elapsed: Duration,
    /// (time, centre-of-mass pose of every body), when asked for with `trace_every`.
    pub trace: Vec<(f64, Vec<Pose>)>,
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn fmt_pt(p: Vec3) -> String {
    format!("({}, {}, {})", r1(p.x), r1(p.y), r1(p.z))
}

impl Report {
    pub fn body(&self, name: &str) -> Option<&BodyReport> {
        self.bodies.iter().find(|b| b.name == name)
    }

    /// The run as digest lines: one per moving body, the largest impacts and rubbing regions,
    /// then how the run ended.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for b in self.bodies.iter().filter(|b| !b.fixed) {
            let mut s = format!("`{}` ({} g): ", b.name, r1(b.mass * 1000.0));
            if b.fell_out {
                s += "falls off everything (out of the world)";
            } else if !b.left.is_empty() {
                s += &format!("leaves {} and ", b.left.join(", "));
            }
            if !b.fell_out {
                match b.rest_at {
                    Some(t) => s += &format!("comes to rest at {} s", (t * 100.0).round() / 100.0),
                    None => s += &format!("still moving at {} mm/s when the run ends", r1(b.final_speed)),
                }
                if !b.rests_on.is_empty() {
                    s += &format!(" on {}", b.rests_on.join(", "));
                }
            }
            s += &format!(
                "; centre {} (moved {} mm, path {} mm); turned {}°{}; top speed {} mm/s at {} s",
                fmt_pt(b.center),
                r1(b.moved),
                r1(b.travelled),
                r1(b.turned),
                if b.tipped { format!(", tipped over ({}° from upright)", r1(b.tilt)) } else { String::new() },
                r1(b.max_speed),
                (b.max_speed_at * 1000.0).round() / 1000.0
            );
            if b.spun > b.turned + 90.0 {
                s += &format!("; rolled or tumbled {}° in all", r1(b.spun));
            }
            out.push(s);
        }
        for i in self.impacts.iter().take(3) {
            out.push(format!(
                "impact: `{}` hits {} at {} mm/s, {} N·s at {} (t = {} s)",
                i.body,
                i.other,
                r1(i.speed),
                (i.impulse * 1e4).round() / 1e4,
                fmt_pt(i.point),
                (i.time * 1000.0).round() / 1000.0
            ));
        }
        for w in self.wear.iter().filter(|w| w.sliding > 0.05).take(3) {
            out.push(format!(
                "rubbing: `{}` slides {} mm against {} near {} (peak {} N, {} s in contact)",
                w.body,
                r1(w.sliding),
                w.other,
                fmt_pt(w.at),
                r1(w.peak_force),
                (w.contact_time * 100.0).round() / 100.0
            ));
        }
        match &self.stop {
            Stop::Settled(t) => out.push(format!("dynamics: everything at rest after {} s ({} steps)", (t * 100.0).round() / 100.0, self.steps)),
            Stop::Duration => out.push(format!("dynamics: ran {} s; still moving at the end", (self.simulated * 100.0).round() / 100.0)),
            Stop::Budget { simulated, requested } => out.push(format!(
                "dynamics: budget ran out after {} of {} s simulated; the rest was skipped (give a longer budget or a shorter run)",
                (simulated * 100.0).round() / 100.0,
                (requested * 100.0).round() / 100.0
            )),
        }
        out.extend(self.warnings.iter().map(|w| format!("dynamics: {w}")));
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Internal state

struct Body {
    name: String,
    collider: Collider,
    /// Original (start world) coordinates minus the centroid = shape coordinates.
    c0: Vec3,
    pose: Pose,
    v: Vec3,
    w: Vec3,
    inv_m: f64,
    m: f64,
    i_local: Mat3,
    inv_i_local: Mat3,
    friction: f64,
    restitution: f64,
    fixed: bool,
    asleep: bool,
    slow_for: f64,
    rest_at: Option<f64>,
    fell_out: bool,
    // Report accumulators.
    start_pos: Vec3,
    travelled: f64,
    spun: f64,
    max_speed: f64,
    max_speed_at: f64,
    max_spin: f64,
    world_box: Aabb,
}

impl Body {
    fn dynamic(&self) -> bool {
        !self.fixed && !self.asleep && !self.fell_out
    }
    fn inv_mass(&self) -> f64 {
        if self.dynamic() { self.inv_m } else { 0.0 }
    }
    fn inv_inertia(&self) -> Mat3 {
        if !self.dynamic() {
            return Mat3::ZERO;
        }
        let r = self.pose.rot.to_mat();
        r.mul(&self.inv_i_local).mul(&r.transpose())
    }
    fn vel_at(&self, r: Vec3) -> Vec3 {
        self.v + self.w.cross(r)
    }
}

const FLOOR: usize = usize::MAX;

/// A body's motion while one step is solved. Its pose does not change until the velocities are
/// settled, so its inertia in the world is worked out once. A body that does not move has no
/// speed, and zero for its inverse mass and inertia.
#[derive(Clone, Copy)]
struct Vel {
    v: Vec3,
    w: Vec3,
    inv_m: f64,
    inv_i: Mat3,
    moves: bool,
}

impl Vel {
    fn of(b: &Body) -> Vel {
        Vel { v: b.v, w: b.w, inv_m: b.inv_mass(), inv_i: b.inv_inertia(), moves: b.dynamic() }
    }
    #[inline]
    fn at(&self, r: Vec3) -> Vec3 {
        self.v + self.w.cross(r)
    }
    #[inline]
    fn push(&mut self, r: Vec3, p: Vec3) {
        if self.moves {
            self.v += p * self.inv_m;
            self.w += self.inv_i.mul_vec(r.cross(p));
        }
    }
    #[inline]
    fn push_back(&mut self, r: Vec3, p: Vec3) {
        if self.moves {
            self.v -= p * self.inv_m;
            self.w -= self.inv_i.mul_vec(r.cross(p));
        }
    }
    /// Whether a part of its speed is -0, which adding a zero would turn into 0.
    fn minus_zero(&self) -> bool {
        [self.v, self.w].iter().any(|a| a.to_array().iter().any(|x| x.to_bits() == 1 << 63))
    }
}

struct Contact {
    a: usize,
    /// FLOOR for the floor.
    b: usize,
    /// Anchors in each body's shape coordinates (b: floor → world point).
    la: Vec3,
    lb: Vec3,
    /// Normal (world), from b toward a.
    n: Vec3,
    /// Normal in b's shape coordinates, to follow b's turning in the position pass.
    nb: Vec3,
    sep: f64,
    /// Which sample point of `a` it is: with `a` and `b`, the same contact from step to step.
    sample: u32,
}

/// A unit impulse at a contact, about a body's centre: its moment, and the spin it gives.
#[derive(Clone, Copy)]
struct Turn {
    moment: Vec3,
    spin: Vec3,
}

impl Turn {
    const NONE: Turn = Turn { moment: Vec3::ZERO, spin: Vec3::ZERO };
}

/// What the velocity solver reads of a contact, and the impulses it finds.
struct Push {
    a: usize,
    b: usize,
    /// `b` can move (not the floor, not fixed or asleep).
    b_moves: bool,
    ra: Vec3,
    rb: Vec3,
    n: Vec3,
    t1: Vec3,
    t2: Vec3,
    mn: f64,
    mt1: f64,
    mt2: f64,
    mu: f64,
    target: f64,
    approach: f64,
    ln: f64,
    lt: [f64; 2],
    /// How an impulse along `n`, `t1` and `t2` turns each body.
    on_a: [Turn; 3],
    on_b: [Turn; 3],
}

impl Push {
    /// How fast `a` moves past `b` here.
    #[inline]
    fn rel(&self, vel: &[Vel]) -> Vec3 {
        let va = vel[self.a].at(self.ra);
        if self.b_moves { va - vel[self.b].at(self.rb) } else { va }
    }
    #[inline]
    fn apply(&self, vel: &mut [Vel], p: Vec3) {
        vel[self.a].push(self.ra, p);
        if self.b_moves {
            vel[self.b].push_back(self.rb, p);
        }
    }
    /// One turn of the solver: friction first, bounded by the last normal impulse, then the
    /// normal. Most turns on a body at rest change nothing: with `skip` they leave the speeds
    /// alone (which is what adding nothing to them gives), so the next contact need not wait for
    /// them. Returns whether an impulse changed.
    #[inline]
    fn solve(&mut self, vel: &mut [Vel], skip: bool) -> bool {
        // (Speeds along each direction, straight from the bodies' own.)
        let mut va = vel[self.a];
        let mut vb = if self.b_moves { Some(vel[self.b]) } else { None };
        let along = |va: &Vel, vb: &Option<Vel>, d: Vec3, k: usize| {
            let a = va.v.dot(d) + va.w.dot(self.on_a[k].moment);
            vb.as_ref().map_or(a, |vb| a - (vb.v.dot(d) + vb.w.dot(self.on_b[k].moment)))
        };
        let max = self.mu * self.ln;
        let d1 = -self.mt1 * along(&va, &vb, self.t1, 1);
        let d2 = -self.mt2 * along(&va, &vb, self.t2, 2);
        let (o1, o2) = (self.lt[0], self.lt[1]);
        let (mut n1, mut n2) = (o1 + d1, o2 + d2);
        let len = (n1 * n1 + n2 * n2).sqrt();
        if len > max {
            let k = if len > 0.0 { max / len } else { 0.0 };
            n1 *= k;
            n2 *= k;
        }
        let slides = !(skip && n1 == o1 && n2 == o2);
        if slides {
            let (d1, d2) = (n1 - o1, n2 - o2);
            let p = self.t1 * d1 + self.t2 * d2;
            va.v += p * va.inv_m;
            va.w += self.on_a[1].spin * d1 + self.on_a[2].spin * d2;
            if let Some(vb) = &mut vb {
                vb.v -= p * vb.inv_m;
                vb.w -= self.on_b[1].spin * d1 + self.on_b[2].spin * d2;
            }
        }
        // Normal: never pulls.
        let d = self.mn * (self.target - along(&va, &vb, self.n, 0));
        let old = self.ln;
        let ln = (old + d).max(0.0);
        let presses = !(skip && ln == old);
        if presses {
            let d = ln - old;
            va.v += self.n * (d * va.inv_m);
            va.w += self.on_a[0].spin * d;
            if let Some(vb) = &mut vb {
                vb.v -= self.n * (d * vb.inv_m);
                vb.w -= self.on_b[0].spin * d;
            }
        }
        if slides || presses {
            (vel[self.a].v, vel[self.a].w) = (va.v, va.w);
            if let Some(vb) = vb {
                (vel[self.b].v, vel[self.b].w) = (vb.v, vb.w);
            }
        }
        self.lt = [n1, n2];
        self.ln = ln;
        self.ln.to_bits() != old.to_bits() || n1.to_bits() != o1.to_bits() || n2.to_bits() != o2.to_bits()
    }
}

/// Last step's impulse at a contact, to start this step's from.
struct Warm {
    key: (usize, usize, u32),
    ln: f64,
    /// Friction, in the world.
    ft: Vec3,
    /// Its region's place in the wear table (`u32::MAX`: not looked up yet).
    region: u32,
}

/// Last step's contacts. A body at rest finds the same ones in the same order every step, so
/// the one after the last found is looked at first; only when it is another are they sorted
/// and searched.
#[derive(Default)]
struct WarmList {
    list: Vec<Warm>,
    /// Places in `list`, by key; made when first needed.
    sorted: Vec<u32>,
    next: usize,
}

impl WarmList {
    fn clear(&mut self) {
        self.list.clear();
        self.sorted.clear();
        self.next = 0;
    }
    fn find(&mut self, key: (usize, usize, u32)) -> Option<&Warm> {
        if self.list.get(self.next).is_none_or(|w| w.key != key) {
            let list = &self.list;
            if self.sorted.len() != list.len() {
                self.sorted = (0..list.len() as u32).collect();
                self.sorted.sort_unstable_by_key(|&i| list[i as usize].key);
            }
            let at = self.sorted.binary_search_by_key(&key, |&i| list[i as usize].key).ok()?;
            self.next = self.sorted[at] as usize;
        }
        self.next += 1;
        self.list.get(self.next - 1)
    }
}

/// A patch of a body (a cell of `wear_cell`) rubbing on another body.
type Region = (usize, usize, [i64; 3]);

/// The wear table: the regions in the order they first bore on anything, and what this step
/// adds to them.
#[derive(Default)]
struct WearTable {
    of: HashMap<Region, u32>,
    all: Vec<Wear>,
    /// By region, this step's furthest slide and its force; `now` lists those with any.
    step: Vec<(f64, f64)>,
    now: Vec<u32>,
}

struct Row {
    a: Option<usize>,
    b: usize,
    la: Vec3,
    aa: Vec3,
    lb: Vec3,
    ab: Vec3,
    m: f64,
    bias: f64,
    lo: f64,
    hi: f64,
    acc: f64,
    /// Softness (velocity per unit impulse) for dampers: 1 / (c·dt).
    soft: f64,
    key: (usize, u8),
}

struct JointState {
    spec: JointSpec,
    /// Anchor in each body's shape coordinates (base None: world point).
    pa: Vec3,
    pb: Vec3,
    /// Axis in base's shape coordinates (or world), and in body's.
    axa: Vec3,
    axb: Vec3,
    /// Reference perpendiculars for measuring the hinge angle.
    refa: Vec3,
    refb: Vec3,
    /// Relative rotation at start (for slides): q_base⁻¹ q_body.
    rel0: Quat,
    angle: f64,
    prev_raw: f64,
}

fn solve_mass(vel: &[Vel], a: Option<usize>, b: usize, la: Vec3, aa: Vec3, lb: Vec3, ab: Vec3) -> f64 {
    let mut k = 0.0;
    if let Some(a) = a {
        let ba = &vel[a];
        k += la.length_sq() * ba.inv_m + aa.dot(ba.inv_i.mul_vec(aa));
    }
    let bb = &vel[b];
    k += lb.length_sq() * bb.inv_m + ab.dot(bb.inv_i.mul_vec(ab));
    if k > 1e-300 { 1.0 / k } else { 0.0 }
}

fn apply_impulse(b: &mut Vel, lin: Vec3, ang: Vec3, lambda: f64) {
    if b.moves {
        b.v += lin * (lambda * b.inv_m);
        b.w += b.inv_i.mul_vec(ang * lambda);
    }
}

/// The rows of one joint that hold whichever way they are pushed (its pin, its axis, its motor),
/// solved together: one after another they fight over a part whose weight is far from the pin,
/// and what is left over after so many turns makes it fly.
struct Tied {
    /// The first of its rows, and how many.
    from: usize,
    n: usize,
    /// The factor L of L Lᵀ, what a unit push along each does to each.
    l: [[f64; TIED]; TIED],
}

/// A hinge or a slide: five rows, a motor and a damper.
const TIED: usize = 7;

impl Tied {
    fn of(rows: &[Row], vel: &[Vel]) -> Vec<Tied> {
        let free = |r: &Row| r.lo == f64::NEG_INFINITY && r.hi == f64::INFINITY;
        let mut out = Vec::new();
        let mut i = 0;
        while i < rows.len() {
            let n = rows[i..].iter().take(TIED).take_while(|r| r.key.0 == rows[i].key.0 && free(r)).count();
            if n < 2 {
                i += 1;
                continue;
            }
            let of = &rows[i..i + n];
            let mut l = [[0.0; TIED]; TIED];
            for p in 0..n {
                for q in 0..=p {
                    let (r, s) = (&of[p], &of[q]);
                    let mut k = if p == q { r.soft } else { 0.0 };
                    if let Some(a) = r.a {
                        k += r.la.dot(s.la) * vel[a].inv_m + r.aa.dot(vel[a].inv_i.mul_vec(s.aa));
                    }
                    k += r.lb.dot(s.lb) * vel[r.b].inv_m + r.ab.dot(vel[r.b].inv_i.mul_vec(s.ab));
                    l[p][q] = k;
                }
            }
            let whole = l;
            let good = (0..n).all(|p| {
                for q in 0..=p {
                    let s: f64 = (0..q).map(|k| l[p][k] * l[q][k]).sum();
                    if p == q {
                        let d = whole[p][p] - s;
                        // (Two that say the same, of a part too heavy to move: one by one, then.)
                        if d <= 1e-12 * whole[p][p] {
                            return false;
                        }
                        l[p][p] = d.sqrt();
                    } else {
                        l[p][q] = (whole[p][q] - s) / l[q][q];
                    }
                }
                true
            });
            if good {
                out.push(Tied { from: i, n, l });
            }
            i += n;
        }
        out
    }

    /// One turn of the solver for all of them at once.
    fn solve(&self, rows: &mut [Row], vel: &mut [Vel]) -> bool {
        let rows = &mut rows[self.from..self.from + self.n];
        let mut d = [0.0; TIED];
        for p in 0..self.n {
            let r = &rows[p];
            let mut jv = r.lb.dot(vel[r.b].v) + r.ab.dot(vel[r.b].w);
            if let Some(a) = r.a {
                jv += r.la.dot(vel[a].v) + r.aa.dot(vel[a].w);
            }
            let s: f64 = (0..p).map(|k| self.l[p][k] * d[k]).sum();
            d[p] = (-(jv + r.bias + r.soft * r.acc) - s) / self.l[p][p];
        }
        for p in (0..self.n).rev() {
            let s: f64 = (p + 1..self.n).map(|k| self.l[k][p] * d[k]).sum();
            d[p] = (d[p] - s) / self.l[p][p];
        }
        let mut changed = false;
        for (r, d) in rows.iter_mut().zip(d) {
            if d != 0.0 {
                r.acc += d;
                r.apply(vel, d);
                changed = true;
            }
        }
        changed
    }
}

impl Row {
    fn apply(&self, vel: &mut [Vel], d: f64) {
        if let Some(a) = self.a {
            apply_impulse(&mut vel[a], self.la, self.aa, d);
        }
        apply_impulse(&mut vel[self.b], self.lb, self.ab, d);
    }
    /// One turn of the solver; `skip` and the answer are as for `Push::solve`.
    fn solve(&mut self, vel: &mut [Vel], skip: bool) -> bool {
        if self.m == 0.0 {
            return false;
        }
        let mut jv = self.lb.dot(vel[self.b].v) + self.ab.dot(vel[self.b].w);
        if let Some(a) = self.a {
            jv += self.la.dot(vel[a].v) + self.aa.dot(vel[a].w);
        }
        let d = if self.soft > 0.0 { -(jv + self.bias + self.soft * self.acc) / (1.0 / self.m + self.soft) } else { -self.m * (jv + self.bias) };
        let old = self.acc;
        self.acc = (old + d).clamp(self.lo, self.hi);
        if !(skip && self.acc == old) {
            self.apply(vel, self.acc - old);
        }
        self.acc.to_bits() != old.to_bits()
    }
}

/// Runs a dynamic simulation.
pub fn simulate(world: &World, s: &Settings) -> Report {
    let started = Instant::now();
    let mut warnings = Vec::new();
    let mut bodies: Vec<Body> = Vec::new();
    for spec in &world.bodies {
        let mass = spec.mesh.mass();
        if mass.volume <= 0.0 {
            warnings.push(format!("`{}` is not a closed outward mesh (volume {} mm³); treated as fixed", spec.name, r1(mass.volume)));
        }
        let fixed = spec.fixed || mass.volume <= 0.0 || spec.density <= 0.0;
        let c0 = if mass.volume > 0.0 { spec.centre.unwrap_or(mass.centroid) } else { Vec3::ZERO };
        let rho = spec.density * 1e-6; // kg/mm³
        let m = mass.volume * rho;
        let i_local = mass.inertia.scale(rho);
        let shape = spec.mesh.map(|p| p - c0);
        let collider = Collider::new(shape, spec.sample_spacing);
        let pose = Pose { pos: c0, rot: Quat::IDENT };
        let world_box = collider.bounds.transformed(|p| pose.to_world(p));
        bodies.push(Body {
            name: spec.name.clone(),
            collider,
            c0,
            pose,
            v: if fixed { Vec3::ZERO } else { spec.velocity },
            w: if fixed { Vec3::ZERO } else { spec.spin },
            inv_m: if fixed || m <= 0.0 { 0.0 } else { 1.0 / m },
            m,
            i_local,
            inv_i_local: if fixed { Mat3::ZERO } else { i_local.inverse() },
            friction: spec.friction,
            restitution: spec.restitution,
            fixed,
            asleep: false,
            slow_for: 0.0,
            rest_at: None,
            fell_out: false,
            start_pos: c0,
            travelled: 0.0,
            spun: 0.0,
            max_speed: 0.0,
            max_speed_at: 0.0,
            max_spin: 0.0,
            world_box,
        });
    }
    // The bottom of the world: well below the floor and every fixed body.
    let mut bottom = world.floor.unwrap_or(f64::INFINITY);
    for b in &bodies {
        bottom = bottom.min(b.world_box.lo.z);
    }
    let kill_z = bottom - 1000.0;

    let mut joints: Vec<JointState> = world
        .joints
        .iter()
        .map(|j| {
            let to_shape = |i: Option<usize>, p: Vec3| match i {
                Some(i) => bodies[i].pose.to_local(p),
                None => p,
            };
            let axis = match j.kind {
                JointKind::Hinge { axis } | JointKind::Slide { axis } => axis.normalized(),
                JointKind::Ball => Vec3::Z,
            };
            let refv = axis.any_perpendicular().normalized();
            JointState {
                spec: j.clone(),
                pa: to_shape(j.base, j.point),
                pb: to_shape(Some(j.body), j.point),
                axa: axis,
                axb: axis,
                refa: refv,
                refb: refv,
                rel0: Quat::IDENT,
                angle: 0.0,
                prev_raw: 0.0,
            }
        })
        .collect();

    let springs: Vec<(usize, Vec3, Option<usize>, Vec3, f64)> = world
        .springs
        .iter()
        .map(|sp| {
            let la = bodies[sp.a].pose.to_local(sp.a_point);
            let lb = match sp.b {
                Some(b) => bodies[b].pose.to_local(sp.b_point),
                None => sp.b_point,
            };
            (sp.a, la, sp.b, lb, sp.rest.unwrap_or((sp.a_point - sp.b_point).length()))
        })
        .collect();
    let loads: Vec<(usize, Vec3, Vec3)> = world.loads.iter().map(|l| (l.body, bodies[l.body].pose.to_local(l.point), bodies[l.body].pose.dir_to_local(l.force))).collect();
    // Bodies a joint or spring ties to another wake together.
    let mut ties: Vec<(usize, Option<usize>)> = world.joints.iter().map(|j| (j.body, j.base)).collect();
    ties.extend(world.springs.iter().map(|sp| (sp.a, sp.b)));

    let dt = s.dt.max(1e-6);
    let mut warm = WarmList::default();
    // Last step's joint rows, in the order they are made (by key), and their impulses.
    let mut warm_rows: Vec<((usize, u8), f64)> = Vec::new();
    let mut impacts: Vec<Impact> = Vec::new();
    let mut wear = WearTable::default();
    let mut touching: Vec<Vec<usize>> = vec![Vec::new(); bodies.len()];
    let mut started_on: Option<Vec<Vec<usize>>> = None;
    let mut t = 0.0;
    let mut steps = 0usize;
    let mut trace: Vec<(f64, Vec<Pose>)> = Vec::new();
    if s.trace_every > 0 {
        trace.push((0.0, bodies.iter().map(|b| b.pose).collect()));
    }
    let mut stop = Stop::Duration;
    let n_steps = (s.duration / dt).ceil() as usize;
    let rest_speed = s.impact_speed.max(2.0 * G * dt);

    // Kept from step to step to be filled again.
    let mut force: Vec<(Vec3, Vec3)> = Vec::new();
    let mut contacts: Vec<Contact> = Vec::new();
    let mut pushes: Vec<Push> = Vec::new();
    let mut regions: Vec<u32> = Vec::new();
    let mut vel: Vec<Vel> = Vec::new();
    let mut found: Vec<u32> = Vec::new();

    for step in 0..n_steps {
        if step % 32 == 0 && started.elapsed() > s.budget {
            stop = Stop::Budget { simulated: t, requested: s.duration };
            break;
        }
        // 1. Forces → velocities.
        force.clear();
        force.resize(bodies.len(), (Vec3::ZERO, Vec3::ZERO));
        for (i, b) in bodies.iter().enumerate() {
            if b.dynamic() {
                force[i].0 += world.gravity * b.m;
            }
        }
        for &(bi, lp, ld) in &loads {
            let b = &bodies[bi];
            let p = b.pose.to_world(lp);
            let f = b.pose.dir_to_world(ld) * N;
            force[bi].0 += f;
            force[bi].1 += (p - b.pose.pos).cross(f);
        }
        for (&(a, la, b, lb, rest), sp) in springs.iter().zip(&world.springs) {
            let pa = bodies[a].pose.to_world(la);
            let (pb, vb) = match b {
                Some(b) => (bodies[b].pose.to_world(lb), bodies[b].vel_at(bodies[b].pose.to_world(lb) - bodies[b].pose.pos)),
                None => (lb, Vec3::ZERO),
            };
            let va = bodies[a].vel_at(pa - bodies[a].pose.pos);
            let d = pa - pb;
            let len = d.length();
            let Some(u) = d.try_normalized().filter(|_| len > 1e-9) else { continue };
            let f = -(sp.k * (len - rest) + sp.damping * (va - vb).dot(u)) * N;
            let fa = u * f;
            force[a].0 += fa;
            force[a].1 += (pa - bodies[a].pose.pos).cross(fa);
            if let Some(b) = b {
                force[b].0 -= fa;
                force[b].1 -= (pb - bodies[b].pose.pos).cross(fa);
            }
        }
        // Joint springs and viscous friction (explicit), angle bookkeeping.
        for js in joints.iter_mut() {
            let (q, _, dir, lever) = joint_value(&bodies, js);
            let spec = &js.spec;
            let mut torque = 0.0;
            if let Some(sp) = spec.spring {
                torque -= sp.k * (q - sp.rest);
            }
            if torque != 0.0 {
                let g = torque * N;
                match spec.kind {
                    JointKind::Hinge { .. } => {
                        force[spec.body].1 += dir * g;
                        if let Some(a) = spec.base {
                            force[a].1 -= dir * g;
                        }
                    }
                    JointKind::Slide { .. } => {
                        force[spec.body].0 += dir * g;
                        force[spec.body].1 += lever.cross(dir * g);
                        if let Some(a) = spec.base {
                            force[a].0 -= dir * g;
                            let p = bodies[spec.body].pose.pos + lever;
                            force[a].1 -= (p - bodies[a].pose.pos).cross(dir * g);
                        }
                    }
                    JointKind::Ball => {}
                }
            }
        }
        for (i, b) in bodies.iter_mut().enumerate() {
            if !b.dynamic() {
                continue;
            }
            b.v += force[i].0 * (b.inv_m * dt);
            // Implicit gyroscopic step in body coordinates (Catto 2015).
            let r = b.pose.rot.to_mat();
            let tau_b = r.transpose().mul_vec(force[i].1);
            let w0 = r.transpose().mul_vec(b.w) + b.inv_i_local.mul_vec(tau_b * dt);
            // One Newton step on f(ω) = I(ω − ω0) + dt ω×Iω from ω = ω0.
            let ii = b.i_local;
            let f = w0.cross(ii.mul_vec(w0)) * dt;
            let jac = ii.add(&Mat3::skew(w0).mul(&ii).add(&Mat3::skew(ii.mul_vec(w0)).scale(-1.0)).scale(dt));
            let w1 = w0 - jac.inverse().mul_vec(f);
            b.w = r.mul_vec(w1);
        }

        // 2. Contacts.
        for b in bodies.iter_mut() {
            b.world_box = b.collider.bounds.transformed(|p| b.pose.to_world(p));
        }
        contacts.clear();
        for i in 0..bodies.len() {
            if !bodies[i].dynamic() {
                continue;
            }
            let speed = bodies[i].v.length() + bodies[i].w.length() * bodies[i].collider.bounds.diagonal() * 0.5;
            let margin = s.margin + speed * dt * 1.5;
            if let Some(z) = world.floor {
                find_floor(&bodies, i, z, margin, &mut found, &mut contacts);
            }
            for j in 0..bodies.len() {
                if j == i || bodies[j].fell_out {
                    continue;
                }
                // Each pair once; a sleeping or fixed partner is handled from the moving side.
                if bodies[j].dynamic() && j < i {
                    continue;
                }
                if !bodies[i].world_box.grow(margin).overlaps(&bodies[j].world_box) {
                    continue;
                }
                if tied(&ties, i, j) {
                    continue;
                }
                let speed_j = bodies[j].v.length() + bodies[j].w.length() * bodies[j].collider.bounds.diagonal() * 0.5;
                let m = margin + speed_j * dt * 1.5;
                find_pair(&bodies, i, j, m, &mut found, &mut contacts);
                find_pair(&bodies, j, i, m, &mut found, &mut contacts);
            }
        }
        // Wake sleepers touched by fast-moving bodies.
        for c in &contacts {
            if c.b == FLOOR {
                continue;
            }
            for (sleeper, mover) in [(c.a, c.b), (c.b, c.a)] {
                if bodies[sleeper].asleep && bodies[mover].dynamic() && bodies[mover].v.length() > s.sleep_speed * 3.0 {
                    bodies[sleeper].asleep = false;
                    bodies[sleeper].slow_for = 0.0;
                }
            }
        }
        for list in touching.iter_mut() {
            list.clear();
        }
        // Prepare contacts.
        vel.clear();
        vel.extend(bodies.iter().map(Vel::of));
        pushes.clear();
        regions.clear();
        for c in &contacts {
            let (ba, va) = (&bodies[c.a], &vel[c.a]);
            let ra = ba.pose.dir_to_world(c.la);
            let (rb, vb, ib, ivb) = if c.b == FLOOR {
                (Vec3::ZERO, Vec3::ZERO, Mat3::ZERO, 0.0)
            } else {
                let bb = &vel[c.b];
                let rb = bodies[c.b].pose.dir_to_world(c.lb);
                (rb, bb.at(rb), bb.inv_i, bb.inv_m)
            };
            let rel = va.at(ra) - vb;
            let vn = rel.dot(c.n);
            let vt = rel - c.n * vn;
            let t1 = vt.try_normalized().filter(|_| vt.length() > 1e-6).unwrap_or_else(|| c.n.any_perpendicular().normalized());
            let t2 = c.n.cross(t1);
            let turn = |r: Vec3, inv_i: &Mat3, d: Vec3| {
                let moment = r.cross(d);
                Turn { moment, spin: inv_i.mul_vec(moment) }
            };
            let on_a = [c.n, t1, t2].map(|d| turn(ra, &va.inv_i, d));
            let on_b = if c.b == FLOOR { [Turn::NONE; 3] } else { [c.n, t1, t2].map(|d| turn(rb, &ib, d)) };
            let kk = |i: usize| {
                let (a, b): (&Turn, &Turn) = (&on_a[i], &on_b[i]);
                let k = va.inv_m + ivb + a.moment.dot(a.spin) + b.moment.dot(b.spin);
                if k > 1e-300 { 1.0 / k } else { 0.0 }
            };
            let (mu_b, e_b) = if c.b == FLOOR { (world.floor_friction, world.floor_restitution) } else { (bodies[c.b].friction, bodies[c.b].restitution) };
            let e = ba.restitution.max(e_b);
            let hits = vn * dt + c.sep < 0.0;
            let (ln, lt, region) = match warm.find((c.a, c.b, c.sample)) {
                Some(w) => (w.ln, [w.ft.dot(t1), w.ft.dot(t2)], w.region),
                None => (0.0, [0.0; 2], u32::MAX),
            };
            regions.push(region);
            pushes.push(Push {
                a: c.a,
                b: c.b,
                b_moves: c.b != FLOOR && vel[c.b].moves,
                ra,
                rb,
                n: c.n,
                t1,
                t2,
                on_a,
                on_b,
                mn: kk(0),
                mt1: kk(1),
                mt2: kk(2),
                mu: (ba.friction * mu_b).max(0.0).sqrt(),
                target: if vn < -rest_speed && hits { -e * vn } else if c.sep > 0.0 { -c.sep / dt } else { 0.0 },
                approach: vn,
                ln,
                lt,
            });
            if c.sep < s.margin * 0.5 {
                if c.b != FLOOR {
                    if !touching[c.a].contains(&c.b) {
                        touching[c.a].push(c.b);
                    }
                    if !touching[c.b].contains(&c.a) {
                        touching[c.b].push(c.a);
                    }
                } else if !touching[c.a].contains(&FLOOR) {
                    touching[c.a].push(FLOOR);
                }
            }
        }
        if started_on.is_none() {
            started_on = Some(touching.clone());
        }
        // Joint rows.
        let mut rows = joint_rows(&bodies, &vel, &mut joints, dt);
        let mut last = warm_rows.iter().peekable();
        for r in rows.iter_mut() {
            while last.next_if(|w| w.0 < r.key).is_some() {}
            if let Some(&(_, acc)) = last.next_if(|w| w.0 == r.key) {
                r.acc = acc.clamp(r.lo, r.hi);
            }
        }
        // Adding a zero changes nothing but a -0, and a sum is only -0 when both its terms are:
        // with none to start from, impulses of zero can be left out.
        let skip = !vel.iter().any(Vel::minus_zero);
        // Warm start.
        for c in &pushes {
            if !(skip && c.ln == 0.0 && c.lt == [0.0; 2]) {
                c.apply(&mut vel, c.n * c.ln + c.t1 * c.lt[0] + c.t2 * c.lt[1]);
            }
        }
        for r in &rows {
            r.apply(&mut vel, r.acc);
        }
        // 3. Velocity iterations. One that changes no impulse changes no speed either, and all
        // after it would do the same.
        let tied = Tied::of(&rows, &vel);
        for _ in 0..s.iterations {
            let mut changed = false;
            let (mut i, mut next) = (0, tied.iter().peekable());
            while i < rows.len() {
                if let Some(t) = next.next_if(|t| t.from == i) {
                    changed |= t.solve(&mut rows, &mut vel);
                    i += t.n;
                } else {
                    changed |= rows[i].solve(&mut vel, skip);
                    i += 1;
                }
            }
            for c in pushes.iter_mut() {
                changed |= c.solve(&mut vel, skip);
            }
            if skip && !changed {
                break;
            }
        }
        warm_rows.clear();
        warm_rows.extend(rows.iter().map(|r| (r.key, r.acc)));

        // Impacts and wear (`bodies` still holds the speeds before the contacts acted, to name
        // who hit whom).
        record_impacts(&bodies, &pushes, t, s, dt, &contacts, &mut impacts);
        warm.clear();
        for ((c, p), region) in contacts.iter().zip(&pushes).zip(&mut regions) {
            if p.ln > 0.0 {
                let rel = p.rel(&vel);
                let slide = (rel - p.n * rel.dot(p.n)).length() * dt;
                let fnorm = p.ln / dt / N;
                if *region == u32::MAX {
                    *region = wear.region(&bodies, c, s.wear_cell);
                }
                wear.add(*region, slide, fnorm);
            }
            warm.list.push(Warm { key: (c.a, c.b, c.sample), ln: p.ln, ft: p.t1 * p.lt[0] + p.t2 * p.lt[1], region: *region });
        }
        wear.end_step(dt);
        for (b, u) in bodies.iter_mut().zip(&vel) {
            (b.v, b.w) = (u.v, u.w);
        }

        // 4. Integrate positions.
        for b in bodies.iter_mut() {
            if !b.dynamic() {
                continue;
            }
            let old = b.pose.pos;
            b.pose.pos += b.v * dt;
            b.pose.rot = Quat::from_rotvec(b.w * dt).mul(&b.pose.rot).normalized();
            b.travelled += (b.pose.pos - old).length();
            b.spun += b.w.length() * dt;
            let sp = b.v.length();
            if sp > b.max_speed {
                b.max_speed = sp;
                b.max_speed_at = t + dt;
            }
            b.max_spin = b.max_spin.max(b.w.length());
        }
        // 5. Position pass: push out of penetration without adding velocity.
        for _ in 0..3 {
            let mut moved = false;
            for c in &contacts {
                let pa = bodies[c.a].pose.to_world(c.la);
                let (pb, n) = if c.b == FLOOR { (c.lb, c.n) } else { (bodies[c.b].pose.to_world(c.lb), bodies[c.b].pose.dir_to_world(c.nb)) };
                let sep = (pa - pb).dot(n);
                const SLOP: f64 = 0.005;
                if sep >= -SLOP {
                    continue;
                }
                let ra = pa - bodies[c.a].pose.pos;
                let rb = if c.b == FLOOR { Vec3::ZERO } else { pb - bodies[c.b].pose.pos };
                let (ia, ima) = (bodies[c.a].inv_inertia(), bodies[c.a].inv_mass());
                let (ib, imb) = if c.b == FLOOR { (Mat3::ZERO, 0.0) } else { (bodies[c.b].inv_inertia(), bodies[c.b].inv_mass()) };
                let (xa, xb) = (ra.cross(n), rb.cross(n));
                let k = ima + imb + xa.dot(ia.mul_vec(xa)) + xb.dot(ib.mul_vec(xb));
                if k <= 1e-300 {
                    continue;
                }
                let lam = -0.4 * (sep + SLOP) / k;
                nudge(&mut bodies, c.a, n * lam, ra);
                if c.b != FLOOR {
                    nudge(&mut bodies, c.b, n * -lam, rb);
                }
                moved = true;
            }
            // Nothing moved: the next pass would find the same.
            if !moved {
                break;
            }
        }
        t += dt;
        steps += 1;
        if s.trace_every > 0 && steps % s.trace_every == 0 {
            trace.push((t, bodies.iter().map(|b| b.pose).collect()));
        }

        // 6. Sleep, fall-out. Bodies sleep in islands (bodies touching or tied to each other):
        // an island sleeps only when every body in it has been slow for `sleep_time`, and a
        // moving or driven body wakes the sleepers it touches, so a part never sleeps on a
        // support that is still moving under it.
        let mut any_moving_body = false;
        let mut moving = vec![false; bodies.len()];
        for i in 0..bodies.len() {
            let driven = joints.iter().any(|j| j.spec.body == i && j.spec.motor.is_some());
            let b = &mut bodies[i];
            if b.fixed || b.fell_out {
                continue;
            }
            any_moving_body = true;
            if b.pose.pos.z < kill_z {
                b.fell_out = true;
                b.v = Vec3::ZERO;
                b.w = Vec3::ZERO;
                continue;
            }
            if b.asleep {
                continue;
            }
            let ang = b.w.length() * b.collider.bounds.diagonal() * 0.5;
            if s.sleep && !driven && b.v.length() < s.sleep_speed && ang < s.sleep_speed {
                b.slow_for += dt;
            } else {
                b.slow_for = 0.0;
                b.rest_at = None;
                moving[i] = true;
            }
        }
        let live = |b: &Body| !b.fixed && !b.fell_out;
        let mut parent: Vec<usize> = (0..bodies.len()).collect();
        fn root(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        let join = |p: &mut Vec<usize>, a: usize, b: usize| {
            let (ra, rb) = (root(p, a), root(p, b));
            if ra != rb {
                p[ra] = rb;
            }
        };
        for (i, list) in touching.iter().enumerate() {
            for &k in list {
                if k != FLOOR && live(&bodies[i]) && live(&bodies[k]) {
                    join(&mut parent, i, k);
                }
            }
        }
        for &(a, b) in &ties {
            if let Some(b) = b {
                if live(&bodies[a]) && live(&bodies[b]) {
                    join(&mut parent, a, b);
                }
            }
        }
        let n = bodies.len();
        let mut island_moving = vec![false; n];
        let mut island_ready = vec![true; n];
        for i in 0..n {
            if !live(&bodies[i]) {
                continue;
            }
            let r = root(&mut parent, i);
            island_moving[r] |= moving[i];
            if !bodies[i].asleep && bodies[i].slow_for < s.sleep_time {
                island_ready[r] = false;
            }
        }
        let mut all_rest = true;
        for i in 0..n {
            if !live(&bodies[i]) {
                continue;
            }
            let r = root(&mut parent, i);
            let b = &mut bodies[i];
            if island_moving[r] {
                if b.asleep {
                    b.asleep = false;
                    b.slow_for = 0.0;
                    b.rest_at = None;
                }
            } else if island_ready[r] && s.sleep && !b.asleep {
                b.asleep = true;
                b.rest_at = Some(t - b.slow_for);
                b.v = Vec3::ZERO;
                b.w = Vec3::ZERO;
            }
            if !b.asleep {
                all_rest = false;
            }
        }
        if s.sleep && any_moving_body && all_rest {
            stop = Stop::Settled(t);
            break;
        }
    }

    // Report.
    let name_of = |k: usize| if k == FLOOR { "the floor".to_string() } else { format!("`{}`", bodies[k].name) };
    let started_on = started_on.unwrap_or_else(|| vec![Vec::new(); bodies.len()]);
    let mut reports = Vec::new();
    for (i, b) in bodies.iter().enumerate() {
        let placement = b.pose.compose(&Pose { pos: -b.c0, rot: Quat::IDENT }).frame();
        let up = b.pose.rot.rotate(Vec3::Z);
        let tilt = up.dot(Vec3::Z).clamp(-1.0, 1.0).dacos().to_degrees();
        let left: Vec<String> = started_on[i].iter().filter(|k| !touching[i].contains(k)).map(|&k| name_of(k)).collect();
        reports.push(BodyReport {
            name: b.name.clone(),
            fixed: b.fixed,
            placement,
            center: b.pose.pos,
            moved: (b.pose.pos - b.start_pos).length(),
            travelled: b.travelled,
            turned: b.pose.rot.angle().to_degrees(),
            spun: b.spun.to_degrees(),
            tilt,
            // A ball has no "upright" to tip from.
            tipped: tilt > 30.0 && {
                let (d, _) = b.i_local.sym_eigen();
                let (lo, hi) = (d.x.min(d.y).min(d.z), d.x.max(d.y).max(d.z));
                hi > 0.0 && (hi - lo) / hi > 0.05
            },
            max_speed: b.max_speed,
            max_speed_at: b.max_speed_at,
            max_spin: b.max_spin,
            final_speed: b.v.length(),
            velocity: b.v,
            spin: b.w,
            started_on: started_on[i].iter().map(|&k| name_of(k)).collect(),
            rests_on: touching[i].iter().map(|&k| name_of(k)).collect(),
            left: if b.fixed { vec![] } else { left },
            fell_out: b.fell_out,
            rest_at: if b.asleep { b.rest_at } else { None },
            mass: b.m,
        });
    }
    if matches!(stop, Stop::Duration) && !reports.iter().any(|r| !r.fixed && r.rest_at.is_none() && !r.fell_out) {
        stop = Stop::Settled(t);
    }
    impacts.sort_by(|a, b| b.speed.total_cmp(&a.speed));
    let mut wear = wear.all;
    // Of regions that slid as far, the one that wears most.
    wear.sort_by(|a, b| b.sliding.total_cmp(&a.sliding).then(b.force_slide.total_cmp(&a.force_slide)));
    for j in &joints {
        if let Some(sp) = j.spec.spring {
            let (a, b) = (j.spec.base, j.spec.body);
            let inertia = bodies[b].m.max(a.map(|a| bodies[a].m).unwrap_or(0.0)) * bodies[b].collider.bounds.diagonal().powi(2) * 0.25;
            if inertia > 0.0 {
                let wn = (sp.k * N / inertia).sqrt();
                if wn * dt > 0.5 {
                    warnings.push(format!("joint `{}` spring is stiff for the time step (ω·dt = {}); shorten dt", j.spec.name, r1(wn * dt)));
                }
            }
        }
    }
    Report { bodies: reports, impacts, wear, simulated: t, steps, stop, warnings, elapsed: started.elapsed(), trace }
}

fn tied(ties: &[(usize, Option<usize>)], i: usize, j: usize) -> bool {
    ties.iter().any(|&(a, b)| (a == i && b == Some(j)) || (a == j && b == Some(i)))
}

impl WearTable {
    /// The region a contact is in: a cell on `a` in its starting coordinates (the floor rubs
    /// back at the same place).
    fn region(&mut self, bodies: &[Body], c: &Contact, cell: f64) -> u32 {
        let at = bodies[c.a].c0 + c.la;
        let key = (c.a, c.b, [(at.x / cell).floor() as i64, (at.y / cell).floor() as i64, (at.z / cell).floor() as i64]);
        *self.of.entry(key).or_insert_with(|| {
            let other = if c.b == FLOOR { "the floor".to_string() } else { format!("`{}`", bodies[c.b].name) };
            self.all.push(Wear { body: bodies[c.a].name.clone(), other, at, sliding: 0.0, peak_force: 0.0, contact_time: 0.0, force_slide: 0.0 });
            self.step.push((0.0, -1.0));
            self.all.len() as u32 - 1
        })
    }
    fn add(&mut self, region: u32, slide: f64, force: f64) {
        let e = &mut self.step[region as usize];
        // A force below zero: nothing yet this step.
        if e.1 < 0.0 {
            *e = (0.0, 0.0);
            self.now.push(region);
        }
        e.0 = e.0.max(slide);
        e.1 += force;
    }
    fn end_step(&mut self, dt: f64) {
        for i in self.now.drain(..) {
            let (slide, f) = std::mem::replace(&mut self.step[i as usize], (0.0, -1.0));
            let w = &mut self.all[i as usize];
            w.sliding += slide;
            w.force_slide += f * slide;
            w.peak_force = w.peak_force.max(f);
            w.contact_time += dt;
        }
    }
}

/// Move a body by a positional impulse `p` at offset `r` (position pass only).
fn nudge(bodies: &mut [Body], i: usize, p: Vec3, r: Vec3) {
    let b = &mut bodies[i];
    if !b.dynamic() {
        return;
    }
    let ii = b.inv_inertia();
    b.pose.pos += p * b.inv_m;
    let dth = ii.mul_vec(r.cross(p));
    b.pose.rot = Quat::from_rotvec(dth).mul(&b.pose.rot).normalized();
}

fn find_floor(bodies: &[Body], i: usize, z: f64, margin: f64, idx: &mut Vec<u32>, out: &mut Vec<Contact>) {
    let b = &bodies[i];
    if b.world_box.lo.z > z + margin {
        return;
    }
    // Samples whose world z is low: query the sample tree with the slab under z + margin.
    let slab = Aabb { lo: v3(b.world_box.lo.x - 1.0, b.world_box.lo.y - 1.0, f64::NEG_INFINITY), hi: v3(b.world_box.hi.x + 1.0, b.world_box.hi.y + 1.0, z + margin) };
    let local = slab_to_local(&b.pose, &slab, &b.collider.bounds);
    idx.clear();
    b.collider.samples_in(&local, idx);
    for &k in idx.iter() {
        let lp = b.collider.samples[k as usize];
        let p = b.pose.to_world(lp);
        let sep = p.z - z;
        if sep < margin {
            out.push(Contact {
                a: i,
                b: FLOOR,
                la: lp,
                lb: v3(p.x, p.y, z),
                n: Vec3::Z,
                nb: Vec3::Z,
                sep,
                sample: k,
            });
        }
    }
}

/// A world box seen from a body: the box (in shape coordinates) around it, clipped to the
/// body's own bounds so infinite slabs stay finite.
fn slab_to_local(pose: &Pose, q: &Aabb, own: &Aabb) -> Aabb {
    let world_own = own.transformed(|p| pose.to_world(p));
    let clipped = Aabb { lo: q.lo.max(world_own.lo), hi: q.hi.min(world_own.hi) };
    if clipped.lo.x > clipped.hi.x || clipped.lo.y > clipped.hi.y || clipped.lo.z > clipped.hi.z {
        return Aabb::EMPTY;
    }
    clipped.transformed(|p| pose.to_local(p))
}

/// Contacts from `i`'s sample points against `j`'s surface. The normal points from j to i.
fn find_pair(bodies: &[Body], i: usize, j: usize, margin: f64, idx: &mut Vec<u32>, out: &mut Vec<Contact>) {
    let (bi, bj) = (&bodies[i], &bodies[j]);
    let q = bj.world_box.grow(margin);
    let local = slab_to_local(&bi.pose, &q, &bi.collider.bounds.grow(1e-6));
    idx.clear();
    bi.collider.samples_in(&local, idx);
    for &k in idx.iter() {
        let lp = bi.collider.samples[k as usize];
        let p = bi.pose.to_world(lp);
        let pj = bj.pose.to_local(p);
        if bj.collider.bounds.grow(margin).dist_sq(pj) > 0.0 {
            continue;
        }
        let Some(sp) = bj.collider.nearest(pj, margin.max(1e-6)) else { continue };
        if sp.dist >= margin {
            continue;
        }
        let n = bj.pose.dir_to_world(sp.normal);
        // The sample's own surface must face the other surface (no ghost contacts from a point
        // on a face against the edge of something sliding over that face).
        let (ni, cos_max) = bi.collider.sample_normals[k as usize];
        if bi.pose.dir_to_world(ni).dot(-n) < cos_max {
            continue;
        }
        // Contact "a" must be the body whose sample this is; keep the order (i, j) and the
        // normal from j toward i. Fixed/sleeping i still works: it simply does not move.
        out.push(Contact {
            a: i,
            b: j,
            la: lp,
            lb: sp.point,
            n,
            nb: sp.normal,
            sep: sp.dist,
            sample: k,
        });
    }
}

fn record_impacts(bodies: &[Body], pushes: &[Push], t: f64, s: &Settings, dt: f64, contacts: &[Contact], impacts: &mut Vec<Impact>) {
    // Per pair: the fastest approach this step, impulse-weighted point. Contacts are found from
    // both sides of a pair; they are one impact, named from the faster-moving body.
    let mut per: Vec<((usize, usize), (f64, f64, Vec3))> = Vec::new();
    for (c, at) in pushes.iter().zip(contacts) {
        if -c.approach < s.impact_speed || c.ln <= 0.0 || c.approach * dt + at.sep > 0.0 {
            continue;
        }
        let p = bodies[c.a].pose.pos + c.ra;
        let key = if c.b == FLOOR || bodies[c.a].v.length() >= bodies[c.b].v.length() { (c.a, c.b) } else { (c.b, c.a) };
        let i = per.iter().position(|e| e.0 == key).unwrap_or_else(|| {
            per.push((key, (0.0, 0.0, Vec3::ZERO)));
            per.len() - 1
        });
        let e = &mut per[i].1;
        e.0 = e.0.max(-c.approach);
        e.1 += c.ln;
        e.2 += p * c.ln;
    }
    for ((a, b), (speed, imp, pw)) in per {
        let other = if b == FLOOR { "the floor".to_string() } else { format!("`{}`", bodies[b].name) };
        let point = pw / imp;
        // The same impact over consecutive steps merges.
        if let Some(last) = impacts.iter_mut().rev().find(|x| x.body == bodies[a].name && x.other == other && t - x.time < 0.01) {
            last.speed = last.speed.max(speed);
            last.impulse += imp / N;
            continue;
        }
        impacts.push(Impact { time: t, body: bodies[a].name.clone(), other, point, speed, impulse: imp / N });
    }
}

/// Current joint value, its rate, the world direction it acts along (hinge axis or slide
/// axis), and for slides the lever from the body's centre to its anchor.
fn joint_value(bodies: &[Body], js: &mut JointState) -> (f64, f64, Vec3, Vec3) {
    let spec = &js.spec;
    let (pose_a, va, wa) = match spec.base {
        Some(a) => (bodies[a].pose, bodies[a].v, bodies[a].w),
        None => (Pose::IDENT, Vec3::ZERO, Vec3::ZERO),
    };
    let bb = &bodies[spec.body];
    match spec.kind {
        JointKind::Hinge { .. } => {
            let axis = pose_a.dir_to_world(js.axa);
            let ra = pose_a.dir_to_world(js.refa);
            let rb = bb.pose.dir_to_world(js.refb);
            let raw = ra.cross(rb).dot(axis).datan2(ra.dot(rb));
            let mut d = raw - js.prev_raw;
            if d > std::f64::consts::PI {
                d -= std::f64::consts::TAU;
            } else if d < -std::f64::consts::PI {
                d += std::f64::consts::TAU;
            }
            js.prev_raw = raw;
            js.angle += d;
            (js.angle, (bb.w - wa).dot(axis), axis, Vec3::ZERO)
        }
        JointKind::Slide { .. } => {
            let axis = pose_a.dir_to_world(js.axa);
            let pa = pose_a.to_world(js.pa);
            let pb = bb.pose.to_world(js.pb);
            let rel = bb.vel_at(pb - bb.pose.pos) - (va + wa.cross(pb - pose_a.pos));
            ((pb - pa).dot(axis), rel.dot(axis), axis, pb - bb.pose.pos)
        }
        JointKind::Ball => (0.0, 0.0, Vec3::Z, Vec3::ZERO),
    }
}

/// The joint's own rate as a row: q̇ = la·v_base + aa·ω_base + lb·v_body + ab·ω_body.
fn motion_rows(bodies: &[Body], js: &JointState) -> (Vec3, Vec3, Vec3, Vec3) {
    let pose_a = js.spec.base.map(|a| bodies[a].pose).unwrap_or(Pose::IDENT);
    let axis = pose_a.dir_to_world(js.axa);
    let bb = &bodies[js.spec.body];
    match js.spec.kind {
        JointKind::Slide { .. } => {
            let pb = bb.pose.to_world(js.pb);
            (-axis, -(pb - pose_a.pos).cross(axis), axis, (pb - bb.pose.pos).cross(axis))
        }
        _ => (Vec3::ZERO, -axis, Vec3::ZERO, axis),
    }
}

fn joint_rows(bodies: &[Body], vel: &[Vel], joints: &mut [JointState], dt: f64) -> Vec<Row> {
    const BETA: f64 = 0.2;
    let mut rows = Vec::new();
    for (ji, js) in joints.iter_mut().enumerate() {
        let (q, _, axis, _) = joint_value(bodies, js);
        let js = &*js;
        let spec = &js.spec;
        let a = spec.base;
        let b = spec.body;
        let (pose_a, xa) = match a {
            Some(a) => (bodies[a].pose, bodies[a].pose.pos),
            None => (Pose::IDENT, Vec3::ZERO),
        };
        let pb_w = bodies[b].pose.to_world(js.pb);
        let pa_w = pose_a.to_world(js.pa);
        let rb = pb_w - bodies[b].pose.pos;
        let ra = pa_w - xa;
        let mut k = 0u8;
        let mut add = |rows: &mut Vec<Row>, la: Vec3, aa: Vec3, lb: Vec3, ab: Vec3, bias: f64, lo: f64, hi: f64| {
            let m = solve_mass(vel, a, b, la, aa, lb, ab);
            rows.push(Row { a, b, la, aa, lb, ab, m, bias, lo, hi, acc: 0.0, soft: 0.0, key: (ji, k) });
            k += 1;
        };
        let inf = f64::INFINITY;
        // Point rows (ball, hinge): body's anchor stays on base's anchor.
        if matches!(spec.kind, JointKind::Ball | JointKind::Hinge { .. }) {
            let err = pb_w - pa_w;
            for e in [Vec3::X, Vec3::Y, Vec3::Z] {
                add(&mut rows, -e, -ra.cross(e), e, rb.cross(e), BETA / dt * err.dot(e), -inf, inf);
            }
        }
        if let JointKind::Hinge { .. } = spec.kind {
            let ab_w = bodies[b].pose.dir_to_world(js.axb);
            let p1 = axis.any_perpendicular().normalized();
            let p2 = axis.cross(p1);
            // ω_rel must have no part across the axis; error: axis_b · p_i.
            for p in [p1, p2] {
                add(&mut rows, Vec3::ZERO, -p, Vec3::ZERO, p, BETA / dt * axis.cross(ab_w).dot(p), -inf, inf);
            }
        }
        if let JointKind::Slide { .. } = spec.kind {
            // No relative turning.
            let qa = pose_a.rot;
            let qb = bodies[b].pose.rot;
            let rel = qa.conj().mul(&qb).mul(&js.rel0.conj());
            let err = pose_a.dir_to_world(rel.to_rotvec());
            for e in [Vec3::X, Vec3::Y, Vec3::Z] {
                add(&mut rows, Vec3::ZERO, -e, Vec3::ZERO, e, BETA / dt * err.dot(e), -inf, inf);
            }
            // Body's anchor stays on the line through base's anchor along the axis.
            let d = pb_w - pa_w;
            let p1 = axis.any_perpendicular().normalized();
            let p2 = axis.cross(p1);
            let lever = pb_w - xa;
            for p in [p1, p2] {
                add(&mut rows, -p, -lever.cross(p), p, rb.cross(p), BETA / dt * d.dot(p), -inf, inf);
            }
        }
        if matches!(spec.kind, JointKind::Ball) {
            continue;
        }
        // Rows along the joint's own motion: q̇ = J v.
        let (la, aa, lb, ab) = motion_rows(bodies, js);
        if let Some(m) = spec.motor {
            if m.free_speed != 0.0 && m.stall != 0.0 {
                // The whole torque-speed line, τ = stall·(1 − q̇/free_speed): it drives below its
                // free speed and brakes above it (an overhauling load is held back, as a gear
                // motor lowering a weight does). That line is a damper of c = stall/free_speed
                // pulling toward free_speed, solved implicitly so it is stable at any mass.
                let c = (m.stall / m.free_speed).abs();
                add(&mut rows, la, aa, lb, ab, -m.free_speed, -inf, inf);
                if let Some(r) = rows.last_mut() {
                    r.soft = 1.0 / (c * N * dt);
                }
            } else {
                // No free speed: a brake holding up to `stall`.
                let imp = m.stall.abs() * N * dt;
                add(&mut rows, la, aa, lb, ab, 0.0, -imp, imp);
            }
        }
        // Viscous friction and spring damping: an implicit damper row.
        let c = spec.friction.viscous + spec.spring.map(|sp| sp.damping).unwrap_or(0.0);
        if c > 0.0 {
            add(&mut rows, la, aa, lb, ab, 0.0, -inf, inf);
            if let Some(r) = rows.last_mut() {
                r.soft = 1.0 / (c * N * dt);
            }
        }
        if spec.friction.coulomb > 0.0 {
            let imp = spec.friction.coulomb * N * dt;
            add(&mut rows, la, aa, lb, ab, 0.0, -imp, imp);
        }
        if let Some((lo, hi)) = spec.limits {
            if q <= lo {
                add(&mut rows, la, aa, lb, ab, (q - lo) / dt * BETA, 0.0, inf);
            } else if q >= hi {
                add(&mut rows, la, aa, lb, ab, (q - hi) / dt * BETA, -inf, 0.0);
            }
        }
    }
    rows
}
