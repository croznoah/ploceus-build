//! What of a solve a part is judged by, found from its shape alone.
//!
//! At a sharp inside edge and at the rim of what holds a part, stress has no finite value: it grows
//! for as long as the mesh is made finer. What the wall there carries is finite, and is what breaks a
//! peg at its root. So each such line has a stretch round it, a set share of the wall it is in, whose
//! own stress does not count, and what the wall carries there counts instead ([`fea::across`]).
//!
//! A round or a hole's wall has a finite peak, and a sharp edge judged as above would come out better
//! than the same edge rounded, which is no better part. Neither breaks at its highest spot: what
//! breaks is a depth of material, the same for both, a few millimetres of a printed plastic, a tenth
//! of a millimetre of acrylic (the theory of critical distances; Taylor 2007, and Ahmed and Susmel 2018
//! for printed PLA). Told that depth ([`Depth`]), every place counts for what such a depth of it carries.
//! A metal that gives is not: it yields at its highest spot, and a round or a hole counts by that.
//!
//! The stretch and the lines through the wall hang on the shape and never on the mesh: only so does
//! the answer settle as the mesh is refined, and only so is it the same whatever mesh it began with.

use crate::fea::{self, FeaProblem, Load, Peak, QuadMesh, SharpEdges, SupportKind, seg_dist};
use ploceus_geom::math::Math;
use crate::tetmesh::{HashMap, P3, TriIndex, add, closest_on_tri, cross, dist, dot3, scale, sub, unit};
use std::sync::OnceLock;

/// How far a sharp edge or a rim disturbs the stress round it, of the wall it is in.
const REACH: f64 = 0.25;
/// How far off a small round its flat facets may lie, of its radius: with 30 degrees from each to the next.
const ROUND_SAG: f64 = 0.03;
/// The same where a hole's wall or an inside round runs into it, which has a peak of its own.
const REACH_AT_ROUND: f64 = 0.1;
/// How far past the line the wall is looked through, of the wall.
const PAST: f64 = 0.02;
/// How far a sharp edge at the foot of a low step disturbs the stress of an inside round it is on, of how high the step is: a
/// crack as deep adds a sixteenth at twice its depth ahead of it, to what is there without it.
const STEPS_OFF: f64 = 2.0;
/// The same where the face curves away there, and the wall gets thicker with every step.
const PAST_ROUND: f64 = 0.05;
/// The places along such lines looked at, the hottest first.
const PLACES: usize = 24;
/// How near the end of such a line it is looked at, of the wall.
const OFF_ENDS: f64 = 0.1;
/// How far a plate's side may lean out from the edge it is held by, as the cosine of the corner between them, before what
/// bends the plate has a spike of its own in that corner: from 92.9 degrees on at a Poisson's ratio of 0.5, 95.3 at 0.3
/// (thin plates, one edge held and one free: the lowest power of the distance from the corner that the moments go by;
/// Williams 1952 has 95 for 0.3).
const LEANS_OUT: f64 = 0.05;
/// A foot so many times as thick as a wall that stands on it hardly bends with it (how stiff it is goes by the cube).
const STIFF: f64 = 4.0;
/// Where else along a joint's edge the wall is looked through for each of them, of the wall.
const BESIDE: [f64; 4] = [-0.12, -0.06, 0.06, 0.12];
/// How far the edge of a glued joint disturbs the stress round it, of the wall: as far as the toe of a weld does, which
/// is where the nearest stress is taken that a welded joint is judged by (Niemi, Fricke and Maddox 2018;
/// Hobbacher 2016, the recommendations of the International Institute of Welding).
const REACH_AT_JOINT: f64 = 0.4;
/// How many elements the reach of a spike has across it on a face that goes on past a glued joint: what goes through
/// that wall is read right beside the edge. With three a block under a rod came out 7 to 12% low on two meshes
/// running; with six it is within 3% of meshes of CalculiX's three times as fine.
const ACROSS_AT_JOINT: f64 = 6.0;
/// How far off a joint's edge its wall is still looked through, of the wall, and at how many places from
/// `REACH_AT_JOINT` to there.
const SECTIONS_TO: f64 = 2.0;
const SECTIONS: usize = 9;
/// How far a part goes on past a root for that to be one, of the wall there.
const LEAST_ARM: f64 = 0.1;
/// How many flat cuts through the roots of a part are looked at, the hottest first.
const MOST_SECTIONS: usize = 200;
/// The most what is read at those places may count for at the edge, the squares of each one's share added
/// up: 3.5 for all nine, 9.4 for the six nearest or the eight furthest, 80 for the six furthest.
const AMISS: f64 = 10.0;
/// How far off their parabola those may lie, of the most of them. (Root of an arm: 1%, at most 6%; with a hole beside it 8 to 15%.)
const ROUGH: f64 = 0.07;
/// How fast the stress falls away from a sharp inside edge, as the distance to that power, by how far
/// the faces there turn: 0 for none and 180 degrees for a crack (Williams 1952).
const FALLS: [(f64, f64); 9] = [(0.0, 0.0), (30.0, 0.248), (45.0, 0.3264), (60.0, 0.3843), (90.0, 0.4555), (120.0, 0.4878), (135.0, 0.495), (150.0, 0.4985), (180.0, 0.5)];

/// A figure in order.
struct Total(f64);

impl PartialEq for Total {
    fn eq(&self, o: &Total) -> bool {
        self.0.total_cmp(&o.0).is_eq()
    }
}

impl Eq for Total {}

impl PartialOrd for Total {
    fn partial_cmp(&self, o: &Total) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Total {
    fn cmp(&self, o: &Total) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0)
    }
}

fn falls(a: P3, b: P3) -> f64 {
    let turn = dot3(a, b).clamp(-1.0, 1.0).dacos().to_degrees();
    let i = FALLS.iter().rposition(|f| f.0 <= turn).unwrap_or(0).min(FALLS.len() - 2);
    let ((x, y), (to, z)) = (FALLS[i], FALLS[i + 1]);
    y + (z - y) * (turn - x) / (to - x)
}
/// The most rounds of places looked at away from such lines, `PLACES` in each.
const ROUNDS: usize = 40;

/// Of how much depth what breaks a part is made up, in mm. None: a spot of the surface alone, and at a
/// sharp edge, which has no such figure, the whole wall.
pub(crate) type Depth = Option<f64>;

/// A figure of a stress, and how it counts.
#[derive(Clone, Copy)]
pub(crate) struct Of<'a> {
    pub f: &'a (dyn Fn(&[f64; 6]) -> f64 + Sync),
    pub depth: Depth,
    /// The way it pulls, where that is always the same.
    pub over: Option<P3>,
    /// By its mean over the depth, whatever it is at the face: a shear between plies is nought there,
    /// and what plies hold is measured as such a mean.
    pub even: bool,
}

impl<'a> Of<'a> {
    pub fn new(f: &'a (dyn Fn(&[f64; 6]) -> f64 + Sync), depth: Depth) -> Of<'a> {
        Of { f, depth, over: None, even: false }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// A sharp inside edge.
    Corner,
    /// The rim of a support, by its number.
    Rim(usize),
    /// Where another part is joined on or pressed against this one.
    Joint,
}

/// A line the stress has no finite value at.
struct Line {
    /// How wide what presses is from this edge of it on.
    across: f64,
    /// How large the round is that begins at it, where that is what it is the edge of: nought for a sharp one.
    round: f64,
    a: P3,
    b: P3,
    /// The same where how far off it a place is counts: on the round edge itself, not on the chords that stand for it. (A bore of 6.6 in thirteen flats
    /// was 0.1 off them, and of 0.11 that is left out there next to nothing was: a strap read 889 MPa under a screw's head, and more on each finer mesh.)
    ends: [P3; 2],
    kind: Kind,
    /// Where the walls it is in begin, off the line, and which way they go through.
    /// (Of a rim: along the face that is held. Straight in from the free one, a facet of a tube that leans
    /// a little led out through the end it is held by, and a wall of 2.4 mm was 0.04.)
    walls: Vec<(P3, P3)>,
    /// Of a sharp inside edge: out of the two faces there.
    faces: Option<(P3, P3)>,
    /// Of a rim: the way the load goes over it into what holds the part. A rigid clamp also keeps the
    /// wall from getting narrower as it is pulled, which no real one does, and that would lessen what
    /// the wall is judged by: it counts without that too.
    over: Option<P3>,
    /// How far the facets there may lie off the round face they stand for.
    sag: f64,
    /// Where the face goes on past the line, or curves away from it: over the line, along the face. What is
    /// straight in from there may be the whole length of a bar held by its rounded end.
    past: Option<P3>,
    /// Whether what carries on past it is glued on: a wall that ends there, read from further off. (Not where
    /// parts only touch: what they press on each other with is most right beside that edge.)
    glued: bool,
    /// Whether what ends there only presses on it.
    presses: bool,
    /// Where it does on a flat face with a round one beside it, the way in from the flat one as well: out from a hole
    /// is to the side of the plate, 8 mm off or 69, and through the plate is a wall. (Not in from a round face:
    /// behind a pin's hole is a ring, thick on one side and thin on another.)
    under: Option<(P3, P3)>,
    /// How thick the thinner of them is, once asked.
    wall: OnceLock<f64>,
    /// How far off it the wall is still about as thick, once asked.
    even: OnceLock<f64>,
    /// The same for as far as a glued joint's edge disturbs it.
    even_at_joint: OnceLock<f64>,
    /// Of a rim: how near it nothing counts at all, once asked.
    core: OnceLock<f64>,
    /// Of a sharp inside edge: how high the lower of its two faces stands there, once asked.
    low: OnceLock<f64>,
    /// The exact faces it is between, where they are known: the next stretch of the same edge has the same.
    between: Option<(u32, u32)>,
    /// The part's triangles as near as its spike reaches, once asked.
    near: OnceLock<Vec<fea::Ball>>,
    /// Of a joint's edge: those others that what presses is far narrower from, as near as its own spike reaches, once asked.
    narrower: OnceLock<Vec<u32>>,
    /// It is at the tip of a sharp corner of it, and no narrow strip: see [`JointRim::tip`].
    tip: bool,
}

/// An edge a part has besides its own: where a joint with another ends. The way out of the joined
/// face and of the free one beside it.
#[derive(Clone, Copy, Debug)]
pub struct JointRim {
    pub a: P3,
    pub b: P3,
    /// Whether the two are glued there, or only touch.
    pub glued: bool,
    pub joined: P3,
    pub free: P3,
    /// Whether the joined face is flat there and the free one round: the rim of a hole, or of a round end.
    pub ring: bool,
    pub sag: f64,
    /// Of no sharp edge, but where a round begins that falls away from what presses: its radius.
    pub round: Option<f64>,
    /// The same on the round edge itself, which the chords that stand for it cut short.
    pub really: Option<[P3; 2]>,
    /// How wide what presses is from there on, where it is pressed and not glued.
    pub across: f64,
    /// The same right there: next to nothing at the tip of a sharp corner, where [`JointRim::across`] goes by how wide it gets further along.
    pub here: f64,
    /// Whether that gets wider further on along it, as it does from the tip of a sharp corner.
    pub tip: bool,
}

/// Which way out of the part is at `p` on its triangle `t` (whose own is `n`), and how far off its round
/// face that lies: a hole's facets are long and twist a little, and what goes along one came out of the
/// wall into the hole after a tenth of the way.
pub(crate) fn outward(problem: &FeaProblem, t: u32, n: P3, p: P3) -> (P3, f64) {
    let Some(s) = problem.options.surface.as_ref() else { return (n, 0.0) };
    let face = s.0.face_of(t);
    let of = |p: P3| s.0.project(face, p).filter(|q| dist(*q, p) < 0.5);
    let (Some(on), Some(q)) = (of(p), of(add(p, scale(n, 0.3)))) else { return (n, 0.0) };
    let way = sub(add(p, scale(n, 0.3)), q);
    // (Near the end of a face what is nearest is its edge, and no way out.)
    if dot3(way, way) > 1e-4 && dot3(unit(way), n) > 0.95 { (unit(way), dist(on, p)) } else { (n, 0.0) }
}

/// How far a part's surface goes on from a place on it, the way `into` along it and round its edges, before it is no more of what `on` says
/// (of a place, and how far along the way that is). None that is not at once is nought, and farther than `enough` is as good as no end.
pub(crate) fn goes_on_for(own: &TriIndex, on: &dyn Fn(P3, f64) -> bool, from: P3, into: P3, enough: f64) -> f64 {
    let near = |p: P3| {
        let t = own.nearest_by(p, |_| 0.0).0;
        let [a, b, c] = own.t[t as usize].map(|i| own.v[i as usize]);
        (closest_on_tri(p, a, b, c), own.normals[t as usize])
    };
    let most = (own.v.iter().fold(0.0f64, |m, p| m.max(dist(*p, from))) * 4.0).min(enough);
    // (Just in from the edge it starts at, whose two faces are as near.)
    let (mut at, mut n) = near(add(from, scale(into, 1e-3)));
    let (mut way, mut far, mut was) = (into, 0.0, n);
    let mut step: f64 = 0.02;
    while far <= most {
        // (Not off to the side either: past an edge that runs aslant what is nearest lies on along it.)
        let beside = unit(cross(n, way));
        let go = |way: P3, s: f64| {
            let (q, m) = near(add(at, scale(way, s)));
            let gone = dist(q, at);
            (gone > 0.5 * s && dot3(sub(q, at), beside).abs() < 0.1 * gone).then_some((q, m, s, way))
        };
        // Along the face, or where it ends down or up the next one. (Right on an edge the next face may be the nearer one already, whose way
        // in is the way back: it went to and fro over a tube's wall of 2 mm, and that had no end.)
        let on_it = |&(q, _, s, _): &(P3, P3, f64, P3)| on(q, far + s);
        let Some((q, m, s, went)) = [way, scale(n, -1.0), n, scale(was, -1.0), was].into_iter().filter(|w| dot3(*w, way) > -0.5).find_map(|w| go(w, step)).filter(on_it) else {
            if step <= 0.02 {
                return far;
            }
            step = (0.5 * step).max(0.02);
            continue;
        };
        // (As it went, along the face it has come to. By where it came from the last hundredth of a millimetre, slipping along the rim it
        // could not go past, turned it round the rim for good.)
        let turned = add(n, m);
        let (bends, flat) = (1.0 + dot3(n, m), sub(went, scale(m, dot3(went, m))));
        way = if dot3(went, n).abs() < 0.5 && bends > 0.02 {
            // (As it runs on a sheet folded there. By what of it lies in the next face alone, past an edge that runs aslant it went on along that.)
            let on = sub(went, scale(turned, dot3(went, m) / bends));
            unit(sub(on, scale(m, dot3(on, m))))
        } else if dot3(flat, flat) > 0.25 {
            unit(flat)
        } else {
            // (Round an edge it goes on down the next face, or up one that stands there.)
            scale(n, if dot3(went, m) > 0.0 { -1.0 } else { 1.0 })
        };
        (at, was, n, far) = (q, n, m, far + s);
        step = (0.15 * far).max(0.02);
    }
    f64::INFINITY
}

/// One figure of a solve, and what it is of.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Found {
    /// What counts.
    pub peak: Peak,
    /// The stress it is a figure of. (At the rim of what holds a part the stress of that spot is as
    /// little a figure as its peak is, and pulls any way.)
    pub of: [f64; 6],
    /// It is what the wall carries at such a line, not the stress of one spot.
    pub at: Option<Kind>,
    /// How thick the wall is there.
    pub wall: Option<f64>,
    /// The most that counts at the edge of what holds the part where only a stretch of a face is held, and that goes on
    /// past it.
    pub goes_on: Option<f64>,
    /// The highest anywhere, spikes and all, and the line whose spike it is.
    pub raw: Peak,
    pub spike: Option<Kind>,
}

/// A flat cut through an arm, and what goes through it.
struct Section {
    /// A place on it, and the two ways it lies.
    at: P3,
    lie: [P3; 2],
    /// Its stress there, and how much more it has for each mm either way.
    has: [f64; 3],
    /// Where its edges and the elements it cuts meet, and those of what else lies in that plane.
    corners: Vec<P3>,
    others: Vec<P3>,
    /// Whether it is all of what a band round it would hold: not a tube, an angle or a channel.
    full: bool,
}

/// A wall that goes round, on a foot of its own part that is much thicker ([`Judge::at_feet`]).
struct Foot {
    from: P3,
    away: P3,
    section: Section,
    /// Places all over it: no part of it is as far as half a wall from all of them.
    spots: Vec<P3>,
    ends: (f64, f64),
    /// Up to so many times what the section carries such a foot can make of it.
    clamp: f64,
    wall: f64,
    /// How far up from it the wall bends for it.
    far: f64,
}

impl Foot {
    /// The share of a pull over the section that the load itself makes more than statics say: none up to a tenth more than the foot
    /// can make of it, all from a quarter more on. (A foot that gives nothing makes just that of it, and the sharp edge a little
    /// more close by: 1.71 for 1.55 a sixth of a wall off, by a fine mesh.)
    fn by_load(&self, pull: f64, c: f64) -> f64 {
        ((pull.abs() / c.abs().max(1e-300) / self.clamp - 1.1) / 0.15).clamp(0.0, 1.0)
    }

    /// Whether a place that is [`Foot::eased`] is so near the foot that what counts of it is what the section carries and nothing else.
    fn right_at(&self, p: P3) -> bool {
        dot3(sub(p, self.from), self.away) < 0.5 * self.wall
    }

    /// The stress at a place of the wall beside the foot without what the wall bends for it. None: it is not there, or has none.
    fn eased(&self, p: P3, s: &[f64; 6]) -> Option<[f64; 6]> {
        let up = dot3(sub(p, self.from), self.away);
        if up > self.far || up < -0.5 * self.wall {
            return None;
        }
        let flat = sub(p, scale(self.away, up));
        let near = if up < 0.5 * self.wall { 0.5 } else { 1.0 } * self.wall;
        if self.spots.iter().all(|&c| dist(c, flat) > near) {
            return None;
        }
        let (pull, c) = (pull_over(s, self.away), self.section.at(p));
        // (Right beside the edge, up the wall or out over the foot, what more there is comes of the edge: the ways through the wall
        // and through the foot there tell what the load makes of it, and of a twist.)
        if self.right_at(p) {
            return c.is_finite().then(|| with_pull(&[0.0; 6], self.away, c));
        }
        if !(pull * c > 0.0 && pull.abs() > c.abs()) {
            return None;
        }
        Some(with_pull(s, self.away, c + self.by_load(pull, c) * (pull - c)))
    }

    /// What goes over the edge at a place of it, the wall going `into` there: what the section carries, and the shear along the edge.
    fn over(&self, p: P3, into: P3, s: &[f64; 6]) -> [f64; 6] {
        let (n, c, pull) = (self.away, self.section.at(p), pull_over(s, self.away));
        let along = unit(cross(n, into));
        let shear = dot3(on(s, n), along);
        let at = |i: usize, j: usize| shear * (along[i] * n[j] + n[i] * along[j]);
        let twist = [at(0, 0), at(1, 1), at(2, 2), at(1, 2), at(0, 2), at(0, 1)];
        // (Nor less than anywhere in the section, of the same kind.)
        let least = if pull < 0.0 { self.ends.0.min(c) } else { self.ends.1.max(c) };
        with_pull(&twist, n, if least.abs() > c.abs() && least * pull > 0.0 { least } else { c })
    }
}

/// The feet of a part ([`Judge::at_feet`]).
#[derive(Default)]
pub(crate) struct Feet(Vec<Foot>);

impl Feet {
    /// What counts of a stress `s` at `p` that comes to `x` by `f`: beside such a foot, without what the wall bends for it.
    pub fn eased(&self, p: P3, s: &[f64; 6], f: &dyn Fn(&[f64; 6]) -> f64, x: f64) -> f64 {
        self.0.iter().filter_map(|k| k.eased(p, s)).map(|s| f(&s)).fold(x, f64::min)
    }

    /// Whether what counts at `p`, where the stress is `s`, may hang on how fine the mesh is there and still be `least`: not where
    /// it is what statics say of the section.
    pub fn may_be(&self, p: P3, s: &[f64; 6], f: &dyn Fn(&[f64; 6]) -> f64, least: f64) -> bool {
        self.0.iter().all(|k| k.eased(p, s).is_none_or(|s| !k.right_at(p) && f(&s) >= least))
    }
}

/// Where the faces of a mesh cross a plane.
fn outline_at(mesh: &QuadMesh, from: P3, away: P3) -> Vec<(P3, P3)> {
    mesh.boundary
        .iter()
        .filter_map(|b| {
            let q = [0, 1, 2].map(|k| mesh.nodes[b.v[k] as usize]);
            let h = q.map(|p| dot3(sub(p, from), away));
            let cuts: Vec<P3> = [(0, 1), (1, 2), (2, 0)].into_iter().filter(|&(i, j)| (h[i] > 0.0) != (h[j] > 0.0)).map(|(i, j)| add(q[i], scale(sub(q[j], q[i]), h[i] / (h[i] - h[j])))).collect();
            if let [a, b] = cuts[..] { Some((a, b)) } else { None }
        })
        .collect()
}

/// How far a wall goes on from a plane just as it is there, up to `far`: no groove, hole, taper, boss or rib yet. What it has more than
/// statics say of its foot is no longer the foot's from there on. (A groove of 0.54 mm round a tube of 25 by 2, 5 mm up, has 1.4 times
/// the stress of the foot and a peak of its own, and the part passed with that of the foot.)
fn as_it_starts(mesh: &QuadMesh, (from, away): (P3, P3), outline: &[(P3, P3)], spots: &[P3], wall: f64, round: f64, far: f64) -> f64 {
    let up = |p: P3| dot3(sub(p, from), away);
    let over = |p: P3| sub(p, scale(away, up(p)));
    let higher: Vec<P3> = mesh.boundary.iter().flat_map(|b| [0, 1, 2].map(|k| mesh.nodes[b.v[k] as usize])).filter(|&q| up(q) > 0.1 * wall && up(q) < far).collect();
    // (A chord is that much off the round face it stands for, and what is as far off as a wall is another's.)
    let off = |p: P3| outline.iter().map(|&(a, b)| (seg_dist(p, a, b) - 0.15 * dist(a, b).powi(2) / round).max(0.0)).fold(f64::INFINITY, f64::min);
    let other = |p: P3| spots.iter().all(|&c| dist(c, p) > 1.5 * wall);
    crate::pool::runs(higher.len(), 64, |i| {
        let p = over(higher[i]);
        if other(p) || off(p) <= 0.04 * wall { far } else { up(higher[i]) }
    })
    .into_iter()
    .fold(far, f64::min)
}

/// How much what a band round these places would hold is.
fn hull_area(mut at: Vec<[f64; 2]>) -> f64 {
    at.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let turn = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let half = |at: &mut dyn Iterator<Item = [f64; 2]>| {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for p in at {
            while out.len() > 1 && turn(out[out.len() - 2], out[out.len() - 1], p) <= 0.0 {
                out.pop();
            }
            out.push(p);
        }
        out
    };
    let mut round = half(&mut at.iter().copied());
    round.pop();
    round.extend(half(&mut at.iter().rev().copied()));
    0.5 * round.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>().abs()
}

impl Section {
    /// The one across `n` at `q`, of what hangs together there round `start`, with the moment it has at the root `under` it.
    fn cut(mesh: &QuadMesh, own: &[[[f64; 6]; 4]], q: P3, n: P3, start: P3, under: f64) -> Option<Section> {
        const LOT: usize = 4096;
        let off = |v: u32| dot3(sub(mesh.nodes[v as usize], q), n);
        let cut: Vec<usize> = crate::pool::runs(mesh.tets.len().div_ceil(LOT), 1, |k| {
            (k * LOT..((k + 1) * LOT).min(mesh.tets.len())).filter(|&e| { let t = &mesh.tets[e]; let far = off(t[0]) > 0.0; t[1..].iter().any(|&v| (off(v) > 0.0) != far) }).collect::<Vec<_>>()
        }).concat();
        // The piece of the cut in each, its corners in order.
        let piece = |t: [u32; 4]| -> Vec<P3> {
            let (far, on): (Vec<u32>, Vec<u32>) = t.iter().partition(|&&v| off(v) > 0.0);
            let cross = |a: u32, b: u32| { let (x, y) = (off(a), off(b)); let (a, b) = (mesh.nodes[a as usize], mesh.nodes[b as usize]); add(a, scale(sub(b, a), x / (x - y))) };
            match (far.len(), on.len()) {
                (1, _) => on.iter().map(|&b| cross(far[0], b)).collect(),
                (3, _) => far.iter().map(|&a| cross(a, on[0])).collect(),
                (2, 2) => vec![cross(far[0], on[0]), cross(far[0], on[1]), cross(far[1], on[1]), cross(far[1], on[0])],
                _ => Vec::new(),
            }
        };
        // (Each as the eight its middles make of it: they lie on the round face its corners span.)
        const EIGHTH: [[usize; 4]; 8] = [[0, 4, 6, 7], [1, 4, 5, 8], [2, 5, 6, 9], [3, 7, 8, 9], [4, 9, 6, 7], [4, 9, 7, 8], [4, 9, 8, 5], [4, 9, 5, 6]];
        let pieces: Vec<Vec<Vec<P3>>> = crate::pool::runs(cut.len(), 64, |k| EIGHTH.iter().map(|o| piece(o.map(|i| mesh.tets[cut[k]][i]))).filter(|p| !p.is_empty()).collect());
        // Those that hang together with the one nearest `start`.
        let mid = |p: &[Vec<P3>]| { let all = p.iter().flatten(); scale(all.clone().fold([0.0; 3], |t, &x| add(t, x)), 1.0 / all.count() as f64) };
        let first = (0..cut.len()).filter(|&k| !pieces[k].is_empty()).min_by(|&a, &b| dist(mid(&pieces[a]), start).total_cmp(&dist(mid(&pieces[b]), start)).then(a.cmp(&b)))?;
        let mut of: HashMap<u32, Vec<u32>> = HashMap::default();
        for (k, &e) in cut.iter().enumerate() {
            mesh.tets[e][..4].iter().for_each(|&v| of.entry(v).or_default().push(k as u32));
        }
        let mut mine = vec![false; cut.len()];
        let mut next = vec![first];
        mine[first] = true;
        while let Some(k) = next.pop() {
            for v in &mesh.tets[cut[k]][..4] {
                for &o in &of[v] {
                    if !std::mem::replace(&mut mine[o as usize], true) {
                        next.push(o as usize);
                    }
                }
            }
        }
        let least = if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let x = unit(cross(n, least));
        let y = cross(n, x);
        let flat = |p: P3| { let d = sub(p, q); [dot3(d, x), dot3(d, y)] };
        // Its area and that times the places and their squares, each element for as stiff as it is; and what goes through it.
        let (mut sums, mut goes, mut stiffest, mut size) = ([0.0f64; 6], [0.0f64; 3], 0.0f64, 0.0f64);
        for k in (0..cut.len()).filter(|&k| mine[k]) {
            let e = cut[k];
            let t = &mesh.tets[e];
            let stiff = mesh.scale_of(e);
            for (p, i) in pieces[k].iter().flat_map(|p| (1..p.len() - 1).map(move |i| (p, i))) {
                let [a, b, c] = [flat(p[0]), flat(p[i]), flat(p[i + 1])];
                let area = 0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
                size += area;
                let area = area * stiff;
                let sum = [a[0] + b[0] + c[0], a[1] + b[1] + c[1]];
                let two = |i: usize, j: usize| area / 12.0 * (a[i] * a[j] + b[i] * b[j] + c[i] * c[j] + sum[i] * sum[j]);
                for (s, add) in sums.iter_mut().zip([area, area * sum[0] / 3.0, area * sum[1] / 3.0, two(0, 0), two(0, 1), two(1, 1)]) {
                    *s += add;
                }
                stiffest = stiffest.max(stiff);
            }
            let nodes: [P3; 10] = std::array::from_fn(|a| mesh.nodes[t[a] as usize]);
            for (l, s) in fea::GAUSS4.iter().zip(&own[e]) {
                let (g, det) = fea::iso_gradients(&nodes, *l);
                for a in (0..10).filter(|&a| off(t[a]) > 0.0) {
                    let g = g[a];
                    let f = scale([s[0] * g[0] + s[5] * g[1] + s[4] * g[2], s[5] * g[0] + s[1] * g[1] + s[3] * g[2], s[4] * g[0] + s[3] * g[1] + s[2] * g[2]], det / 24.0);
                    let (at, high, along) = (flat(nodes[a]), off(t[a]) + under, dot3(f, n));
                    goes[0] += along;
                    goes[1] += along * at[0] - high * dot3(f, x);
                    goes[2] += along * at[1] - high * dot3(f, y);
                }
            }
        }
        // The flat spread of stress that carries that.
        let [a, ax, ay, xx, xy, yy] = sums;
        if a <= 0.0 {
            return None;
        }
        let (cx, cy) = (ax / a, ay / a);
        let (ixx, ixy, iyy) = (xx - ax * cx, xy - ax * cy, yy - ay * cy);
        let det = ixx * iyy - ixy * ixy;
        if det <= 1e-9 * (ixx + iyy).powi(2) {
            return None;
        }
        let (mx, my) = (goes[1] - goes[0] * cx, goes[2] - goes[0] * cy);
        let has = [goes[0] / a, (mx * iyy - my * ixy) / det, (my * ixx - mx * ixy) / det].map(|v| v * stiffest);
        let of = |which: bool| pieces.iter().zip(&mine).filter(|p| *p.1 == which).flat_map(|p| p.0).flatten().copied().collect();
        let corners: Vec<P3> = of(true);
        let full = size > 0.95 * hull_area(corners.iter().map(|&p| flat(p)).collect());
        Some(Section { at: add(q, add(scale(x, cx), scale(y, cy))), lie: [x, y], has, corners, others: of(false), full })
    }

    /// The stress across it at a place.
    fn at(&self, p: P3) -> f64 {
        let d = sub(p, self.at);
        self.has[0] + self.has[1] * dot3(d, self.lie[0]) + self.has[2] * dot3(d, self.lie[1])
    }

    /// Whether a place in its plane is on it, and not on another piece there.
    fn holds(&self, p: P3) -> bool {
        let near = |of: &[P3]| of.iter().map(|&c| dist(c, p)).fold(f64::INFINITY, f64::min);
        near(&self.corners) <= near(&self.others)
    }
}

/// What of a part does not count as it is, where another is pressed on it or screwed into it.
#[derive(Default)]
pub(crate) struct Gives {
    /// Spots where a pin or a screw's head presses on it, each with how near it only what pulls counts.
    pub spots: Vec<(P3, f64)>,
    /// The threads cut in it: where each begins and ends along its middle, and how far out its teeth go. The model has the metal between
    /// them as solid, and the thread's push on it where that begins: what the teeth hold is judged by itself.
    pub teeth: Vec<(P3, P3, f64)>,
}

/// How far out what is right behind a thread's teeth goes, of how far they do: half a pitch. The first turn takes a third of the screw's pull and shears
/// it off from there, 143 MPa of an M8's 15 kN, until it gives a little and the next turns take their share (VDI 2230 has them all at it at once). So only
/// what pulls counts there, as it does where the wall round the thread is thin.
const BEHIND: f64 = 1.16;

impl Gives {
    pub fn is_empty(&self) -> bool {
        self.spots.is_empty() && self.teeth.is_empty()
    }

    /// The part of a stress at a place that counts.
    pub fn counted(&self) -> impl Fn(P3, &[f64; 6]) -> [f64; 6] + Sync + '_ {
        let under = under(&self.spots);
        move |p, s| {
            let teeth = self.teeth.iter().filter(|t| dot3(sub(p, t.0), sub(t.1, t.0)) >= 0.0 && dot3(sub(p, t.1), sub(t.0, t.1)) >= 0.0).map(|t| seg_dist(p, t.0, t.1) / t.2).fold(f64::INFINITY, f64::min);
            if teeth < 1.0 {
                [0.0; 6]
            } else if teeth < BEHIND {
                fea::pull_alone(s)
            } else if under(p) {
                fea::pull_and_its_shear(s)
            } else {
                *s
            }
        }
    }
}

/// Whether a place is as near one of these spots as that says.
pub(crate) fn under(spots: &[(P3, f64)]) -> impl Fn(P3) -> bool + Sync + '_ {
    let near = crate::near::Near::new(spots.to_vec());
    move |p| near.covers(p)
}

pub(crate) struct Judge<'a> {
    problem: &'a FeaProblem,
    /// Its surface, for how thick a wall is.
    surface: fea::Boxed<'a>,
    lines: Vec<Line>,
    hollow: Vec<fea::Hollow>,
    /// The lines near each cell of a grid over the part.
    grid: HashMap<(i64, i64, i64), Vec<u32>>,
    rounds: HashMap<(i64, i64, i64), Vec<u32>>,
    cell: f64,
}

fn cells(cell: f64, a: P3, b: P3, by: f64) -> impl Iterator<Item = (i64, i64, i64)> {
    let lo: [i64; 3] = std::array::from_fn(|k| ((a[k].min(b[k]) - by) / cell).floor() as i64);
    let hi: [i64; 3] = std::array::from_fn(|k| ((a[k].max(b[k]) + by) / cell).floor() as i64);
    (lo[0]..=hi[0]).flat_map(move |i| (lo[1]..=hi[1]).flat_map(move |j| (lo[2]..=hi[2]).map(move |k| (i, j, k))))
}

impl<'a> Judge<'a> {
    /// The same of the same part, with other edges of what is joined to it.
    pub(crate) fn with(&self, joints: &[JointRim]) -> Judge<'a> {
        Judge::new(self.problem, joints)
    }

    pub fn new(problem: &'a FeaProblem, joints: &[JointRim]) -> Judge<'a> {
        let sharp = SharpEdges::find(&problem.vertices, &problem.triangles, problem.options.surface.as_ref().map(|s| s.0.as_ref()));
        let mut lines: Vec<Line> = Vec::new();
        for ((&(a, b), &(n1, n2)), &between) in sharp.segs.iter().zip(&sharp.normals).zip(&sharp.between) {
            // Through the wall under each of the two faces, from beside the edge.
            lines.push(Line { a, b, ends: [a, b], kind: Kind::Corner, walls: vec![(along(n2, n1), level(scale(n1, -1.0), n2)), (along(n1, n2), level(scale(n2, -1.0), n1))], faces: Some((n1, n2)), over: None, sag: 0.0, past: None, wall: OnceLock::new(), even: OnceLock::new(), even_at_joint: OnceLock::new(), core: OnceLock::new(), low: OnceLock::new(), near: OnceLock::new(), narrower: OnceLock::new(), tip: false, between, glued: false, presses: false, across: f64::INFINITY, round: 0.0, under: None });
        }
        let nrm = |t: &[u32; 3]| {
            let p = t.map(|i| problem.vertices[i as usize]);
            unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))
        };
        // Each edge of the surface by its ends' places (faces need not share their corners).
        let key = |p: P3| p.map(|x| (x * 1e6).round() as i64);
        let mut met: HashMap<([i64; 3], [i64; 3]), Vec<u32>> = HashMap::default();
        for (i, t) in problem.triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (key(problem.vertices[t[k] as usize]), key(problem.vertices[t[(k + 1) % 3] as usize]));
                met.entry((a.min(b), a.max(b))).or_default().push(i as u32);
            }
        }
        let own = (!problem.supports.is_empty()).then(|| TriIndex::new(&problem.vertices, &problem.triangles));
        for (s, sup) in problem.supports.iter().enumerate() {
            let held: std::collections::HashSet<u32> = sup.triangles.iter().copied().collect();
            // All that holds as it does, which holds as one.
            let all: Vec<[u32; 3]> = problem.supports.iter().filter(|q| q.kind == sup.kind).flat_map(|q| &q.triangles).map(|&t| problem.triangles[t as usize]).collect();
            let holds = (!all.is_empty()).then(|| TriIndex::new(&problem.vertices, &all));
            let from = lines.len();
            let mut inward: Vec<P3> = Vec::new();
            for &t in &sup.triangles {
                let tri = problem.triangles[t as usize];
                for k in 0..3 {
                    let (a, b) = (problem.vertices[tri[k] as usize], problem.vertices[tri[(k + 1) % 3] as usize]);
                    let (ka, kb) = (key(a), key(b));
                    let Some(&o) = met[&(ka.min(kb), ka.max(kb))].iter().find(|&&o| o != t && !held.contains(&o)) else { continue };
                    // (Two that hold beside each other hold as one.)
                    if problem.supports.iter().any(|q| q.kind == SupportKind::Fixed && q.triangles.contains(&o)) && sup.kind == SupportKind::Fixed {
                        continue;
                    }
                    let mid = scale(add(a, b), 0.5);
                    let ((n, s1), (free, s2)) = (outward(problem, t, nrm(&tri), mid), outward(problem, o, nrm(&problem.triangles[o as usize]), mid));
                    // (What gives sideways has a spike only where the face goes on past it.)
                    if sup.kind != SupportKind::Fixed && dot3(n, free) < 0.5 {
                        continue;
                    }
                    let between = problem.options.surface.as_ref().map(|q| (q.0.face_of(t), q.0.face_of(o))).map(|(x, y)| (x.min(y), x.max(y)));
                    lines.push(Line { a, b, ends: [a, b], kind: Kind::Rim(s), walls: vec![if dot3(n, free) > 0.7 { (scale(n, -1.0), scale(free, -1.0)) } else { (along(scale(n, -1.0), free), along(scale(free, -1.0), n)) }], faces: None, over: Some(if dot3(n, free) > 0.7 { unit(cross(sub(b, a), n)) } else { n }), sag: s1.max(s2), past: (dot3(n, free) > 0.7).then(|| unit(cross(sub(b, a), n))), wall: OnceLock::new(), even: OnceLock::new(), even_at_joint: OnceLock::new(), core: OnceLock::new(), low: OnceLock::new(), near: OnceLock::new(), narrower: OnceLock::new(), tip: false, between, glued: false, presses: false, across: f64::INFINITY, round: 0.0, under: None });
                    inward.push(unit(cross(n, sub(b, a))));
                }
            }
            // (As far as what presses does, and for the same reason: a block of 60 held by its lowest 3 mm on two sides had all within 15 mm of
            // them left out, and passed at 2.9 with a push that shears those 3 mm off at 0.7.)
            let (Some(own), Some(holds)) = (&own, &holds) else { continue };
            let wide = crate::pool::runs(inward.len(), 16, |i| {
                let l = &lines[from + i];
                goes_on_for(own, &|p, _| holds.distance(p) < 1e-3, scale(add(l.a, l.b), 0.5), inward[i], f64::INFINITY)
            });
            lines[from..].iter_mut().zip(wide).for_each(|(l, w)| l.across = w);
        }
        for j in joints {
            // (Where a round begins, however large it is: it presses less hard there than a sharp edge in the same place would.)
            // What is pressed at the end of a face goes straight in from it, into the same wall whether the edge there is square or has a chamfer:
            // the chamfer carries nothing. (Only a face that is the same on both sides of the line goes on past what presses on it. A chamfer of 0.5
            // was taken for one, and the rim of a seat had a spike of 0.05 mm with 25 mm of metal behind it: 76 to 150 MPa on finer and finer
            // meshes, where the square edge has 17. And down a steep one, as along its slope, a plate of 20 mm was a wall of 0.9.)
            let meet = dot3(j.joined, j.free);
            let goes_on = meet > 1.0 - 1e-9;
            let down = if meet > if j.glued { 0.5 } else { 1e-6 } { scale(j.joined, -1.0) } else { along(scale(j.joined, -1.0), j.free) };
            let mut walls = vec![(down, along(scale(j.free, -1.0), j.joined))];
            // (A face that goes on past the joint: beside it, not under it.)
            if goes_on {
                let out = unit(cross(sub(j.b, j.a), j.joined));
                walls = vec![(out, scale(j.free, -1.0))];
            }
            lines.push(Line { a: j.a, b: j.b, ends: j.really.unwrap_or([j.a, j.b]), kind: Kind::Joint, walls, faces: None, over: None, sag: j.sag.max((ROUND_SAG * j.round.unwrap_or(0.0)).min(0.05)), past: goes_on.then(|| unit(cross(sub(j.b, j.a), j.joined))), wall: OnceLock::new(), even: OnceLock::new(), even_at_joint: OnceLock::new(), core: OnceLock::new(), low: OnceLock::new(), near: OnceLock::new(), narrower: OnceLock::new(), tip: j.tip, between: None, glued: j.glued && !goes_on, presses: !j.glued, across: j.across, round: j.round.unwrap_or(0.0), under: (!j.glued && j.ring && !goes_on).then(|| (along(scale(j.free, -1.0), j.joined), down)) });
        }
        let mut judge = Judge { problem, surface: fea::Boxed::new(problem), lines, hollow: sharp.hollow, grid: HashMap::default(), rounds: HashMap::default(), cell: 1.0 };
        let reach = crate::pool::runs(judge.lines.len(), 16, |i| judge.stretch(i, REACH));
        // (Cells about as large as the middling reach: a grid no line fills many cells of.)
        let mut some: Vec<f64> = reach.iter().copied().filter(|r| *r > 0.0).collect();
        some.sort_by(f64::total_cmp);
        let (lo, hi) = fea::bbox(&problem.vertices);
        judge.cell = (2.0 * some.get(some.len() / 2).copied().unwrap_or(1.0)).max(dist(lo, hi) / 200.0).max(1e-6);
        for (i, l) in judge.lines.iter().enumerate() {
            for c in cells(judge.cell, l.a, l.b, reach[i]) {
                judge.grid.entry(c).or_default().push(i as u32);
            }
        }
        for (i, h) in judge.hollow.iter().enumerate() {
            let [a, b] = h.ends();
            for c in cells(judge.cell, a, b, h.far()) {
                judge.rounds.entry(c).or_default().push(i as u32);
            }
        }
        judge
    }

    /// Whether `p` is in the spike of a line as near: a spike goes through material, and what stands beside a thick corner with
    /// air between is none of it. (A pin of 4 mm, 1 mm from a wall of 30 on a base as thick, had 100 MPa at its foot and was
    /// said to have 60: all of it was within a quarter of 30 of that corner.)
    fn sees(&self, i: usize, p: P3) -> bool {
        let l = &self.lines[i];
        let to = on_seg(p, l.a, l.b);
        let far = dist(p, to);
        if far < 1e-6 {
            return true;
        }
        let near = l.near.get_or_init(|| {
            let by = self.stretch(i, REACH);
            let (lo, hi): (P3, P3) = (std::array::from_fn(|k| l.a[k].min(l.b[k]) - by), std::array::from_fn(|k| l.a[k].max(l.b[k]) + by));
            let v = |i: u32| self.problem.vertices[i as usize];
            (0..self.problem.triangles.len() as u32).filter(|&t| {
                let q = self.problem.triangles[t as usize].map(v);
                (0..3).all(|k| q.iter().any(|p| p[k] >= lo[k]) && q.iter().any(|p| p[k] <= hi[k]))
            }).map(|t| fea::Ball::of(self.problem, t)).collect()
        });
        let d = scale(sub(to, p), 1.0 / far);
        let through = fea::crossings(self.problem, near, p, d, far);
        // (The longest stretch of the way that is out in the air.)
        let air = match through.as_slice() {
            [] => Some((0.0, far)),
            all => {
                let first = (!all[0].1).then_some((0.0, all[0].0));
                let rest = all.iter().enumerate().filter(|(_, c)| c.1).map(|(k, c)| (c.0, all.get(k + 1).map_or(far, |n| n.0)));
                first.into_iter().chain(rest).max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
            }
        };
        let Some((from, until)) = air else { return true };
        let mid = add(p, scale(d, 0.5 * (from + until)));
        // (A spot on a round face is as far off the facets that stand for it, and what runs along a face is in no air.)
        let off = |p: P3| fea::off_surface(self.problem, near, p);
        // (Across a hole the straight way between two places of its wall is in the air, and the edge of what presses there may stand off it.)
        let hollow = if l.kind == Kind::Joint { self.round(p).filter(|&r| r >= far).map_or(0.0, |r| far * far / (6.0 * r)) } else { 0.0 };
        let stands = if l.kind == Kind::Joint { off(p).max(off(to)) } else { off(p) };
        off(mid) <= stands + hollow + 2.0 * l.sag + 0.02 * far || through.is_empty() && self.surface.inside(mid, unit([0.3713, 0.5571, 0.7427]))
    }

    /// How thick the thinner of the walls at a line is.
    fn wall(&self, i: usize) -> f64 {
        let l = &self.lines[i];
        *l.wall.get_or_init(|| {
            let mid = scale(add(l.a, l.b), 0.5);
            // (And straight in from a sharp edge: along the faces of a narrow notch it is far to the other side.)
            let straight = l.faces.map(|(a, b)| scale(unit(add(a, b)), -1.0)).map(|d| (d, d));
            let thin = l.walls.iter().copied().chain(straight).chain(l.under).filter_map(|(off, into)| self.surface.through(add(mid, scale(off, 1e-3 + 2.0 * l.sag)), into, 0.01)).map(|(a, b)| b - a).fold(f64::INFINITY, f64::min);
            if !thin.is_finite() {
                return 0.0;
            }
            // (From as deep as the spike would reach: right under a face that curves away it is no way at all.)
            let Some(w) = l.past else { return thin };
            let under = add(mid, scale(l.walls[0].1, REACH * thin));
            let to = |w: P3| self.surface.through(under, w, 0.01).map(|t| t.1);
            to(w).zip(to(scale(w, -1.0))).map_or(thin, |(a, b)| thin.min(a + b))
        })
    }

    /// How far from a line its spike reaches, where that is `share` of the wall. No further than the wall
    /// there goes on as thick: at the foot of a bracket whose back is held, a quarter of the back's height
    /// took in the root of the arm beside it, which is where it breaks.
    fn reach(&self, i: usize, share: f64) -> f64 {
        self.as_far(i, share, REACH, &self.lines[i].even)
    }

    /// How far from a line the stress of a spot does not count: as far as its spike reaches, and beside a joint
    /// as far as its edge disturbs the wall, which is read from there on ([`Judge::carried_on`]).
    fn stretch(&self, i: usize, share: f64) -> f64 {
        let l = &self.lines[i];
        if l.glued { self.as_far(i, share * REACH_AT_JOINT / REACH, REACH_AT_JOINT, &l.even_at_joint) } else { self.reach(i, share) }
    }

    /// `share` of the wall at a line, or less where the wall does not go on as thick: no further than where
    /// `whole` of it there is less than the way to there.
    fn as_far(&self, i: usize, share: f64, whole: f64, even: &OnceLock<f64>) -> f64 {
        let l = &self.lines[i];
        // (What presses on a strip of a face disturbs the stress about as far in as it is wide, however thick the part is: a ledge of 4 mm
        // pressed on its outer 1.5 had all within 9 mm left out, its root with 925 MPa too, for the 200 mm of body behind it.)
        let most = share * self.wall(i).min(l.across);
        most.min(*even.get_or_init(|| {
            let mid = scale(add(l.a, l.b), 0.5);
            let far = whole * self.wall(i);
            // (Out of the part by `far` along the face, a little further in for one that leans: the wall is at its end. A plate
            // held by its back took in all within a quarter of its width of each edge, and with it the root of an
            // arm on its front.)
            // (From its face on: the edge of a hole stands off the pin in it by the play there is. With 0.35 mm of that the pin was out of itself from there, and
            // 0.1 mm was left out beside that edge for 4: 231 MPa where the same pin half as large has 101.)
            let off_it = l.presses && l.past.is_some();
            let down = l.walls.first().filter(|_| off_it).map_or(0.0, |w| {
                let at = add(mid, scale(w.0, 1e-3));
                let into = self.surface.next(at, w.1, false);
                if into < self.surface.next(at, w.1, true) && into < 0.1 * self.wall(i) { into } else { 0.0 }
            });
            let gone = |far: f64, (off, into): (P3, P3)| {
                [0.5, 0.3, 0.7].iter().all(|&t| !self.surface.inside(add(add(add(l.a, scale(sub(l.b, l.a), t)), scale(off, far)), scale(into, down + 0.5 * far + 2.0 * l.sag)), into))
            };
            let thinner = |s: f64, (off, into): (P3, P3)| self.surface.through(add(add(mid, scale(off, s)), scale(into, 2.0 * l.sag)), into, 0.01).is_some_and(|(a, b)| whole * (b - a) < s);
            // (Under what presses on the middle of a face as well: that may end there, at a hole it lies round.)
            let under = l.walls.first().filter(|_| l.presses && l.past.is_some()).map(|w| (scale(w.0, -1.0), w.1));
            let ends = |s: f64| l.walls.iter().copied().chain(under).any(|w| thinner(s, w) || gone(s / whole, w));
            const STEPS: usize = 12;
            // (Nearer than the first of them too: that stepped over a ledge of 4 mm on a body of 200.)
            if l.presses && let Some(s) = (1..=STEPS).map(|k| far / STEPS as f64 * 0.7f64.powi(k as i32)).filter(|&s| s > 0.1).filter(|&s| ends(s)).reduce(f64::min) {
                return s;
            }
            let Some(k) = (1..=STEPS).find(|&k| ends(far * k as f64 / STEPS as f64)) else { return f64::INFINITY };
            let (mut lo, mut hi) = (far * (k - 1) as f64 / STEPS as f64, far * k as f64 / STEPS as f64);
            for _ in 0..8 {
                let s = 0.5 * (lo + hi);
                if ends(s) { hi = s } else { lo = s }
            }
            hi
        }))
    }

    fn at<'b>(&self, grid: &'b HashMap<(i64, i64, i64), Vec<u32>>, p: P3) -> &'b [u32] {
        let c = p.map(|x| (x / self.cell).floor() as i64);
        grid.get(&(c[0], c[1], c[2])).map_or(&[], |v| v.as_slice())
    }

    /// How large the inside round or hole is that `p` is on.
    fn round(&self, p: P3) -> Option<f64> {
        self.at(&self.rounds, p).iter().map(|&h| self.hollow[h as usize]).filter(|h| h.holds(p)).map(|h| h.radius).min_by(f64::total_cmp)
    }

    /// How far a spike at `p` reaches, of the wall it is in.
    fn share(&self, p: P3) -> f64 {
        if self.round(p).is_some() { REACH_AT_ROUND } else { REACH }
    }

    /// How far from a line the stress at `p` does not count. On an inside round beside where what holds the part ends, no more
    /// than half its radius: the round has a peak of its own as wide as that. (A shaft of 20 mm held up to 1 mm from a
    /// shoulder with a round of 1 had 215 MPa there on every mesh, and passed with 140.)
    fn hides(&self, i: usize, p: P3) -> f64 {
        self.hides_on(i, p, self.round(p))
    }

    /// The same, by the round it is on.
    fn hides_on(&self, i: usize, p: P3, round: Option<f64>) -> f64 {
        let far = self.beside_narrower(i, p, self.stretch(i, if round.is_some() { REACH_AT_ROUND } else { REACH }));
        // (The round that what presses ends at is that edge itself. Round a bore it is hollow too, and the crease between two of its flats was
        // taken for a round of 0.2: a seat with its rim rounded by 0.5 had 66 MPa there for 17.)
        let l = &self.lines[i];
        let round = round.filter(|_| l.round == 0.0 || seg_dist(p, l.ends[0], l.ends[1]) > 1.5 * l.round);
        // (And at a corner no more either: where a round meets its flank with a kink of 15 degrees, the peak of the round is as wide
        // as without, and a notch with 165 MPa in it passed with 42. Nor more than the step there is high makes: with a nick of 0.00003 mm at the root of a round of 0.5 all of
        // that round was left out, and a bar with 420 MPa there passed with 275.)
        round.map_or(far, |r| far.min(match self.lines[i].kind { Kind::Rim(_) | Kind::Joint => 0.5 * r, Kind::Corner => (0.3 * r * self.sharp(i)).min(STEPS_OFF * self.low(i, far)) }))
    }

    /// The same, or less where `p` is nearer the edge of a far narrower strip of the same joint: what goes through that is none of this one's. (A tongue of
    /// 3 by 20 mm glued on beside a foot of 60 lay within as much of that foot's edges as was left out beside them, and what it carries at 400 MPa
    /// passed at 1.26 in steel that takes 235.)
    fn beside_narrower(&self, i: usize, p: P3, far: f64) -> f64 {
        let l = &self.lines[i];
        if l.kind != Kind::Joint {
            return far;
        }
        let own = self.far(i as u32, p);
        if own >= far {
            return far;
        }
        let narrower = l.narrower.get_or_init(|| {
            let (reach, wide) = (self.stretch(i, REACH), self.wall(i).min(l.across));
            // (Not at the end of such a strip itself: that is as wide as the strip is long, and it is its own stress that is left out there.)
            let (mid, along) = (scale(add(l.a, l.b), 0.5), unit(sub(l.b, l.a)));
            let line: Vec<(f64, f64, usize)> = self.lines.iter().enumerate().filter(|(_, o)| o.kind == Kind::Joint && [o.a, o.b].iter().all(|q| { let d = sub(*q, mid); let t = dot3(d, along); dist(d, scale(along, t)) < 1e-3 * t.abs().max(1.0) }))
                .map(|(k, o)| { let t = [o.a, o.b].map(|q| dot3(sub(q, mid), along)); (t[0].min(t[1]), t[0].max(t[1]), k) }).collect();
            let (from, to) = crate::assembly::runs_on(&line, 0.5 * dist(l.a, l.b));
            (0..self.lines.len() as u32).filter(|&k| {
                let o = &self.lines[k as usize];
                o.kind == Kind::Joint && !o.tip && o.across < (0.5 * wide).min(0.5 * (to - from)) && seg_dist(l.a, o.a, o.b).min(seg_dist(l.b, o.a, o.b)) < 2.0 * reach && self.stretch(k as usize, REACH) < 0.5 * reach
            }).collect()
        });
        // (Right beside the wide one's own edge it is still that one's stress. A lug of 1.5 mm that nothing pressed, beside a pad of 50, had the pad's own
        // edge read, and what held 1.31 without it failed at 0.82.)
        narrower.iter().filter(|&&k| self.far(k, p) < own && own > 0.5 * self.lines[k as usize].across).map(|&k| self.stretch(k as usize, REACH)).fold(far, f64::min)
    }

    /// How sharp an inside edge is: how fast the stress falls away from it, of how fast it does at a square one. (A round with a kink
    /// of 15 degrees at either end was left out for 0.3 of its radius from each, and of an arc of 34 degrees nothing was left:
    /// a notch with 160 MPa in it passed with 46.)
    fn sharp(&self, i: usize) -> f64 {
        const SQUARE: f64 = 0.4555;
        self.lines[i].faces.map_or(1.0, |(a, b)| (falls(a, b) / SQUARE).min(1.0))
    }

    /// How high the lower of the two faces at a sharp inside edge stands: how far along it the part goes on beside it. `far`: all of
    /// the way that is of use.
    fn low(&self, i: usize, far: f64) -> f64 {
        let l = &self.lines[i];
        *l.low.get_or_init(|| {
            let mid = scale(add(l.a, l.b), 0.5);
            // (A face that curves in has more of the part behind it, not less.)
            let ends = |(off, into): (P3, P3), s: f64| !self.surface.inside(add(add(mid, scale(off, s)), scale(into, 0.1 * s + 2.0 * l.sag)), into);
            let mut s = far / STEPS_OFF;
            let mut least = f64::INFINITY;
            while s > 1e-6 {
                if l.walls.iter().any(|&w| ends(w, s)) {
                    least = s;
                }
                s *= 0.7;
            }
            least
        })
    }

    /// How far `p` is from line `i`.
    fn far(&self, i: u32, p: P3) -> f64 {
        let [a, b] = self.lines[i as usize].ends;
        seg_dist(p, a, b)
    }

    /// The line whose spike reaches `p` most, and how far off it is of how far it reaches.
    pub fn spike(&self, p: P3) -> Option<(usize, f64)> {
        self.spike_of(p, true)
    }

    /// The same, of all lines or of all but the rims of what holds the part.
    fn spike_of(&self, p: P3, rims: bool) -> Option<(usize, f64)> {
        let lines = self.at(&self.grid, p);
        if lines.is_empty() {
            return None;
        }
        let round = self.round(p);
        let mut of: Vec<(usize, f64)> = lines
            .iter()
            .filter(|&&i| rims || !matches!(self.lines[i as usize].kind, Kind::Rim(_)))
            .filter_map(|&i| {
                let r = self.hides_on(i as usize, p, round);
                let d = self.far(i, p);
                (r > 0.0 && d < r).then_some((i as usize, d / r))
            })
            .collect();
        // (Nearest first, and no further than the first that sees it: a round edge is hundreds of lines, and to look
        // through the part for each took minutes.)
        of.sort_by(|a, b| a.1.total_cmp(&b.1));
        of.into_iter().find(|o| self.sees(o.0, p))
    }

    /// How near a line nothing counts: as far as its spike reaches, and beside what holds a part no further than a
    /// quarter of how thick the part is along that edge too. (At the end of a wide plate held by one side the wall is the
    /// plate's whole width, and a quarter of that is far more than any spike of a plate 9 mm thick is sure to have.)
    fn core(&self, i: usize) -> f64 {
        let l = &self.lines[i];
        let reach = self.stretch(i, REACH);
        if !matches!(l.kind, Kind::Rim(_)) {
            return reach;
        }
        *l.core.get_or_init(|| {
            let (off, into) = l.walls[0];
            let under = add(scale(add(l.a, l.b), 0.5), scale(add(off, into), REACH * reach.min(self.wall(i))));
            let along = unit(sub(l.b, l.a));
            let to = |w: P3| self.surface.through(under, w, 0.01).map(|t| t.1);
            to(along).zip(to(scale(along, -1.0))).map_or(reach, |(a, b)| reach.min(REACH * (a + b)))
        })
    }

    /// Whether `p` is as near a line as nothing counts.
    fn at_core(&self, p: P3) -> bool {
        let round = self.round(p);
        let mut of: Vec<(u32, f64)> = self
            .at(&self.grid, p)
            .iter()
            .map(|&i| (i, self.far(i, p)))
            .filter(|&(i, d)| d < 0.9 * (if matches!(self.lines[i as usize].kind, Kind::Rim(_)) { self.core(i as usize) } else { self.hides_on(i as usize, p, round) }))
            .collect();
        of.sort_by(|a, b| a.1.total_cmp(&b.1));
        of.iter().any(|o| self.sees(o.0 as usize, p))
    }

    /// The line whose spike each node is in, by how much stress each has too (`v`). The spike of what holds a part rises all the way to its
    /// edge. A node further off than its core that has a stress of its own, with less of it on every way through the
    /// part from there to the edge, is none of it: the root of an arm, a hole. (An arm 29 mm from the end of a plate held by
    /// its foot had 17.6 MPa, and the part was said to have 10.7.)
    fn spikes(&self, mesh: &QuadMesh, v: &[f64]) -> Vec<Option<(usize, f64)>> {
        /// How much less there has to be on the way.
        const LESS: f64 = 0.9;
        let n = mesh.nodes.len();
        let mut spikes: Vec<Option<(usize, f64)>> = crate::pool::runs(n, 256, |i| self.spike(mesh.nodes[i]));
        // (Of rims only, and which of those are in a core.)
        let zone: Vec<Option<bool>> = crate::pool::runs(n, 256, |i| {
            let (l, d) = spikes[i]?;
            let line = &self.lines[l];
            matches!(line.kind, Kind::Rim(_)).then(|| d == 0.0 || self.far(l as u32, mesh.nodes[i]) <= self.core(l))
        });
        if !zone.contains(&Some(false)) {
            return spikes;
        }
        let mut next: Vec<Vec<u32>> = vec![Vec::new(); n];
        for t in &mesh.tets {
            for (m, (a, b)) in fea::TET10_EDGES.iter().enumerate() {
                let (a, b, m) = (t[*a], t[*b], t[m + 4]);
                for (x, y) in [(a, m), (m, b)] {
                    if zone[x as usize].is_some() && zone[y as usize].is_some() {
                        next[x as usize].push(y);
                        next[y as usize].push(x);
                    }
                }
            }
        }
        // The least stress on the best way to each from a core: the highest first.
        let mut way = vec![f64::NEG_INFINITY; n];
        let mut heap: std::collections::BinaryHeap<(Total, std::cmp::Reverse<u32>)> = (0..n).filter(|&i| zone[i] == Some(true)).map(|i| (Total(v[i]), std::cmp::Reverse(i as u32))).collect();
        heap.iter().for_each(|h| way[h.1.0 as usize] = h.0.0);
        while let Some((Total(w), std::cmp::Reverse(i))) = heap.pop() {
            if w < way[i as usize] {
                continue;
            }
            for &j in &next[i as usize] {
                let to = w.min(v[j as usize]);
                if to > way[j as usize] {
                    way[j as usize] = to;
                    heap.push((Total(to), std::cmp::Reverse(j)));
                }
            }
        }
        for i in 0..n {
            if zone[i] == Some(false) && way[i] < LESS * v[i] {
                // (Another line's it may be still.)
                spikes[i] = self.spike_of(mesh.nodes[i], false);
            }
        }
        spikes
    }

    /// How small elements near `p` need be for what is read there, and no smaller: a third of how far
    /// the spike beside it reaches, or a sixth of the depth that counts there, which is a mean and does not
    /// hang on less. None where nothing near it has a spike. (As far from a joint's edge as the nearest
    /// spots that count there are, and half as far again.)
    pub fn fine_enough(&self, p: P3) -> Option<f64> {
        let i = self.at(&self.grid, p).iter().copied().min_by(|&a, &b| {
            let d = |i: u32| self.far(i, p);
            d(a).total_cmp(&d(b))
        })? as usize;
        let reach = self.reach(i, self.share(p)).min(self.hides(i, p));
        let o = &self.problem.options;
        let depth = o.carries.map_or(0.0, |d| o.carries_across.into_iter().chain(o.lasts).fold(d, f64::min).min(self.wall(i)));
        let l = &self.lines[i];
        // (Beside a low step on a round it is the round that counts, which is as wide as it is without the step.)
        if l.kind == Kind::Corner && self.round(p).is_some() && self.hides(i, p) < self.stretch(i, REACH_AT_ROUND) {
            return None;
        }
        (reach > 0.0 && self.far(i as u32, p) < 1.5 * self.hides(i, p)).then_some((reach / if l.kind == Kind::Joint && l.past.is_some() && !l.presses { ACROSS_AT_JOINT } else { 3.0 }).max(depth / 6.0))
    }

    /// The line [`Judge::fine_enough`] goes by at `p`, for whoever looks: what it is, where, how thick its wall and how far its spike.
    pub fn by_line(&self, p: P3) -> String {
        let near = self.at(&self.grid, p).iter().copied().min_by(|&a, &b| {
            let d = |i: u32| self.far(i, p);
            d(a).total_cmp(&d(b))
        });
        near.map_or("no line".into(), |i| {
            let (l, i) = (&self.lines[i as usize], i as usize);
            format!("{:?} {:.2?} to {:.2?}, {:.3} off, wall {:.3}, reach {:.3}, share {:.3}, hides {:.3}", l.kind, l.a, l.b, seg_dist(p, l.a, l.b), self.wall(i), self.reach(i, self.share(p)), self.share(p), self.hides(i, p))
        })
    }

    /// Whether what goes through the wall at `p` runs along another such line, all of it in that
    /// one's spike. (The next stretch of the same round edge is no other: a rod of 8 mm is one of eight flats, 45 degrees from
    /// each to the next, and lost every way through it. Nor is one with air between it and the wall, `up` that from `p`.)
    fn along_another(&self, own: usize, p: P3, d: P3, up: P3) -> bool {
        let me = &self.lines[own];
        let higher = add(p, scale(up, REACH_AT_JOINT * self.wall(own)));
        self.at(&self.grid, p).iter().any(|&i| {
            let l = &self.lines[i as usize];
            let same = me.between.is_some() && me.between == l.between && me.kind == l.kind;
            i as usize != own && !same && dot3(unit(sub(l.b, l.a)), d).abs() > 0.72 && seg_dist(p, l.a, l.b) < self.reach(i as usize, REACH) && (up == [0.0; 3] || !self.stands_off(i as usize, higher))
        })
    }

    /// Where along its edge a place is clear of what it runs along there ([`Judge::along_another`]), if those are all ends
    /// of the held face like its own, square to it or leaning in, and it is in the core of none: beside the side of a
    /// plate held by its foot. What is even through the wall has a spike of that side there, as wide as a quarter of the
    /// plate (the side keeps it from getting narrower); what bends the wall has none further off than a quarter of how
    /// thick it is. So the bending counts as it is read at the place, with what is even through the wall from where
    /// this says. (A plate of 80 by 4 mm pushed near its corner has 95 MPa 4 mm from its side, and read 78.5 from
    /// 10 mm off it; a strap pulled along read a third too much from 0.4 mm off its side.)
    fn clear_of_ends(&self, own: usize, p: P3, d: P3, up: P3) -> Option<P3> {
        if !self.ends_held(own) {
            return None;
        }
        let me = &self.lines[own];
        let along = unit(sub(me.b, me.a));
        let higher = add(p, scale(up, REACH_AT_JOINT * self.wall(own)));
        let mut by = 0.0f64;
        for &i in self.at(&self.grid, p) {
            let (i, l) = (i as usize, &self.lines[i as usize]);
            let same = me.between.is_some() && me.between == l.between && me.kind == l.kind;
            let (off, reach) = (seg_dist(p, l.a, l.b), self.reach(i, REACH));
            if i == own || same || dot3(unit(sub(l.b, l.a)), d).abs() <= 0.72 || off >= reach || up != [0.0; 3] && self.stands_off(i, higher) {
                continue;
            }
            if !self.ends_held(i) || off < self.core(i) || l.walls.iter().any(|w| dot3(w.0, w.1) < -LEANS_OUT) {
                return None;
            }
            // (Away from it, until its spike is behind.)
            let way = dot3(sub(p, on_seg(p, l.a, l.b)), along);
            if way == 0.0 || by * way < 0.0 {
                return None;
            }
            let mut t = reach - off;
            for _ in 0..8 {
                let now = seg_dist(add(p, scale(along, way.signum() * t)), l.a, l.b);
                if now >= reach {
                    break;
                }
                t += (reach - now).max(1e-9 * reach);
            }
            if t > by.abs() {
                by = way.signum() * t;
            }
        }
        let to = add(p, scale(along, by));
        // (On this line still, or on the next stretch of the same edge.)
        let on = |j: usize| (j == own || me.between.is_some() && me.between == self.lines[j].between && me.kind == self.lines[j].kind) && seg_dist(to, self.lines[j].a, self.lines[j].b) <= 1e-6 * by.abs();
        let at = self.at(&self.grid, to).iter().map(|&j| j as usize).find(|&j| on(j)).filter(|_| by != 0.0)?;
        (!self.along_another(at, to, d, up)).then_some(to)
    }

    /// Whether there is air between a line and `p`, that its spike would reach.
    fn stands_off(&self, i: usize, p: P3) -> bool {
        seg_dist(p, self.lines[i].a, self.lines[i].b) < self.stretch(i, REACH) && !self.sees(i, p)
    }

    /// `p` of a line, or a little further along where the line ends beside it at a free face: the stress climbs
    /// up to there, and how near it was read was up to where the mesh had a node.
    fn off_ends(&self, l: usize, p: P3) -> P3 {
        let (line, wall) = (&self.lines[l], self.wall(l));
        let (along, least) = (unit(sub(line.b, line.a)), OFF_ENDS * wall);
        if !wall.is_finite() {
            return p;
        }
        // (Of any of the walls there: one that ends beside another that goes on ends the line as well. Looked for
        // halfway through it, clear of the line itself.)
        let mut to = 0.0f64;
        for w in &line.walls {
            // (And close by it: halfway through the flange of a beam is its web, and by that the flange's end went on for as
            // deep as the beam is. Its tips were never read: 100 MPa was 83.)
            let room = |way: f64| [0.5, 0.1].into_iter().map(|deep| self.surface.through(add(add(p, scale(w.0, PAST * wall)), scale(w.1, deep * wall)), scale(along, way), 1e-6).map_or(0.0, |t| t.1)).fold(f64::INFINITY, f64::min);
            let (on, back) = (room(1.0), room(-1.0));
            let by = if on + back < 4.0 * least { 0.0 } else if on < least { on - least } else if back < least { least - back } else { 0.0 };
            if by.abs() > to.abs() { to = by }
        }
        // (Along this line only so far as it goes: a round edge is many.)
        if to == 0.0 { p } else { add(p, scale(along, to)) }
    }

    /// The joint's edge nearest `p`, no further off than `far`, and where on it.
    fn joint_at(&self, p: P3, far: f64) -> Option<(usize, P3)> {
        self.at(&self.grid, p)
            .iter()
            .map(|&i| (i as usize, &self.lines[i as usize]))
            .filter(|(_, l)| l.kind == Kind::Joint)
            .map(|(i, l)| (i, on_seg(p, l.a, l.b)))
            .min_by(|a, b| dist(p, a.1).total_cmp(&dist(p, b.1)).then(a.0.cmp(&b.0)))
            .filter(|q| dist(p, q.1) < far)
    }

    /// Where a way through the wall begins that sets out from `q`, off a joint's edge: on the face there. None
    /// where the wall is no longer the one at the edge (it is thicker or thinner there, or its face has gone
    /// another way), or where either end of the way is within what another such line disturbs. And how thick it is there.
    fn section(&self, q: P3, into: P3, wall: f64) -> Option<(P3, f64)> {
        let back = sub(q, scale(into, 0.05 * wall));
        let (a, b) = self.surface.through(back, into, 0.2 * wall)?;
        // (No face found to go in by: it begins where it stands, which is nowhere on the part.)
        if a == 0.0 || !(0.8 * wall..1.25 * wall).contains(&(b - a)) {
            return None;
        }
        let clear = |p: P3| !self.at_core(p);
        let (from, to) = (add(back, scale(into, a)), add(back, scale(into, b)));
        (clear(from) && clear(to)).then_some((from, b - a))
    }

    /// What the wall carries at a joint's edge, by what it carries further off, for each of `through` that is
    /// such a wall (in `whole`, in place of what was read beside the edge).
    ///
    /// Beside the edge the stress is the spike's own. A way through the wall there lies in the elements that
    /// touch the edge, and ends in them at the wall's other face too, where the next such edge is: what they
    /// have is theirs and no figure of the part, and its bending part weighs both ends most. Read there, a
    /// tube glued by its end came out 1.14 to 1.25 times its even stress on three meshes, and 4% apart for
    /// facets that lean four degrees. Further off the stress is smooth and what the wall carries changes
    /// slowly: read at `SECTIONS` places from `REACH_AT_JOINT` to `SECTIONS_TO` walls off the edge, and each of
    /// its parts carried on to the edge by the parabola nearest all of them, the same tube is 1.23 to 1.24
    /// on each of those meshes, and 1.20 to 1.25 with elements of 1/2000 of the wall at the edge, by how
    /// far the block reaches. (As a welded joint is judged by what its wall carries, read off the toe and
    /// carried on to it from 0.4, 0.9 and 1.4 thicknesses: Hobbacher 2016. A straight line from 0.4 and
    /// 1.0 falls 5% short where a thick tube's wall bends at its end.)
    fn carried_on(&self, mesh: &QuadMesh, own: &fea::Within, through: &[(usize, P3, (P3, P3))], whole: &mut [Option<[f64; 6]>]) {
        let of: Vec<usize> = (0..through.len()).filter(|&k| self.lines[through[k].0].glued).collect();
        let ways: Vec<(P3, (P3, P3), f64)> = of.iter().map(|&k| (through[k].1, through[k].2, self.wall(through[k].0))).collect();
        for (k, s) in of.into_iter().zip(self.from_further_off(mesh, own, &ways, REACH_AT_JOINT)) {
            if s.is_some() {
                whole[k] = s;
            }
        }
    }

    /// What the walls carry at a sharp inside edge, by what they carry further off, for each of `through` that is at one:
    /// the root of an arm carries its whole moment there, and a way through beside the edge, whose stresses are averaged
    /// with those of what the arm stands on, had 60 to 80% of it. (Both count. What does not go on as thick has none.)
    /// The same where a part comes out from under what presses on it: a pin that stuck out of a snug hole was read a quarter
    /// of its width off the hole's mouth, and passed with 89 MPa where the mouth has 100.
    fn at_corners(&self, mesh: &QuadMesh, own: &fea::Within, through: &[(usize, P3, (P3, P3))]) -> Vec<(usize, P3, [f64; 6])> {
        let of: Vec<(usize, P3, (P3, P3), f64)> = through
            .iter()
            .filter(|t| { let l = &self.lines[t.0]; l.kind == Kind::Corner || l.presses && l.past.is_some() })
            .filter_map(|&(l, p, (from, into))| self.surface.through(add(from, scale(into, 0.01 * self.wall(l))), into, 0.01).map(|(a, b)| (l, p, (from, into), b - a)))
            .collect();
        let ways: Vec<(P3, (P3, P3), f64)> = of.iter().map(|o| (o.1, o.2, o.3)).collect();
        of.iter().zip(self.from_further_off(mesh, own, &ways, REACH_AT_JOINT)).filter_map(|(o, s)| Some((o.0, o.1, s?))).collect()
    }

    /// What the whole section at the root of an arm carries, by the force and the moment that go through it, for the roots
    /// (sharp inside edges and the edges of joints) that `near`, the nodes beside such lines, lie by: at the place of each
    /// that has most.
    ///
    /// Both are added up from the nodal forces of the elements the section cuts, those on its far side ("grid point force
    /// balance"; Dong 2001 has welds judged so). They are in balance with what pushes on the arm on any mesh, wherever that is.
    /// By what the wall carries further off ([`Judge::from_further_off`]) a push between there and the root is missed: a pin of
    /// 10 mm with a lug 8 thick lying against the block it stands in bends to 516 MPa at its root, was told as 283, and passed.
    /// (Every root there is, not only those the wall is looked through at: that lug's own edge, a hair off the root, hid it.)
    fn at_sections(&self, mesh: &QuadMesh, stress: &[[f64; 6]], own: &[[[f64; 6]; 4]], near: &[usize]) -> Vec<(usize, P3, [f64; 6])> {
        // (Of one layer of elements the stress has what presses it through taken out: no balance is left in it.)
        if !mesh.through.is_empty() || own.len() != mesh.tets.len() {
            return Vec::new();
        }
        // The hottest first, by what the nodes beside each have.
        let mut hot: HashMap<usize, f64> = HashMap::default();
        for &i in near {
            let (p, x) = (mesh.nodes[i], fea::von_mises(&stress[i]));
            for &k in self.at(&self.grid, p) {
                let l = &self.lines[k as usize];
                if (l.kind == Kind::Corner || l.kind == Kind::Joint && l.past.is_some()) && seg_dist(p, l.a, l.b) < REACH * self.wall(k as usize) {
                    let most = hot.entry(k as usize).or_insert(0.0);
                    *most = most.max(x);
                }
            }
        }
        let mut roots: Vec<(usize, f64)> = hot.into_iter().collect();
        roots.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut done: Vec<(P3, P3, Section)> = Vec::new();
        let mut out = Vec::new();
        for (l, away, into) in roots.iter().flat_map(|&(l, _)| self.lines[l].walls.iter().map(move |w| (l, unit(w.0), w.1))) {
            let (line, wall) = (&self.lines[l], self.wall(l));
            if !wall.is_finite() || wall <= 0.0 {
                continue;
            }
            let p = scale(add(line.a, line.b), 0.5);
            let from = add(p, scale(away, PAST * wall));
            let start = add(from, scale(into, 0.1 * wall));
            // (An arm goes on from its root. A pin pushed down into its hole does not go on past its own side: what lay there,
            // between its facets and the round they stand for, was cut off as one and read as 1520 MPa in place of 450.)
            if self.surface.through(start, away, 0.01).is_none_or(|t| t.1 < LEAST_ARM * wall) {
                continue;
            }
            // (All round a pin it is one and the same.)
            if done.iter().any(|(q, n, s)| dot3(*n, away) > 0.99999 && dot3(sub(from, *q), away).abs() < 1e-3 * wall && s.holds(start)) {
                continue;
            }
            if done.len() == MOST_SECTIONS {
                break;
            }
            let Some(section) = Section::cut(mesh, own, from, away, start, PAST * wall) else { continue };
            // (On the face as it is, which the flats of a round pin lie within: by the middle of one of six it had 13% less.)
            let flat = |q: P3| dot3(sub(q, p), away).abs() < 0.03 * wall;
            let edge: Vec<(usize, P3, P3)> = roots.iter().map(|r| (r.0, &self.lines[r.0])).filter(|(_, o)| flat(o.a) && flat(o.b)).map(|(k, o)| (k, o.a, o.b)).collect();
            let most = section
                .corners
                .iter()
                .filter_map(|&c| edge.iter().find(|o| seg_dist(c, o.1, o.2) < 0.1 * wall).map(|o| (o.0, c)))
                .chain(std::iter::once((l, p)))
                .map(|(k, q)| (k, q, section.at(q)))
                .max_by(|a, b| a.2.abs().total_cmp(&b.2.abs()).then(b.0.cmp(&a.0)));
            if let Some((k, q, x)) = most.filter(|m| m.2.is_finite()) {
                let n = away;
                out.push((k, q, [n[0] * n[0], n[1] * n[1], n[2] * n[2], n[1] * n[2], n[0] * n[2], n[0] * n[1]].map(|c| c * x)));
            }
            done.push((from, away, section));
        }
        out
    }

    /// What the whole section carries where each of these ways goes in at an edge a held face ends with the part at: the pull
    /// over that face by the force and the moment that go through it ([`Judge::at_sections`]). None elsewhere, nor where that
    /// face is not flat or not all of the section: a flat cut beside a screw hole goes through the whole plate, and has
    /// little to say of what the hole's edge carries.
    ///
    /// And up to how many times that a clamp alone can make of it, by keeping the wall from getting narrower: 1.21 for a
    /// plate under an even moment at a Poisson's ratio of 0.3 (thin plates worked out with conforming elements), 1.55 for
    /// a tube (its wall bends for it: 1 + v sqrt(3 / (1 - v²)), shells of revolution). What is more comes from the load.
    ///
    /// And the least and the most of it anywhere in that section: its corners are in the spikes of two edges, and are not read.
    /// (A square bar bent two ways at once has 150 MPa in one corner of its root by hand, and read 132 from 9 mm up.)
    fn at_holds(&self, mesh: &QuadMesh, own: &[[[f64; 6]; 4]], through: &[(usize, P3, (P3, P3))]) -> Vec<Option<(f64, f64, (f64, f64))>> {
        if !mesh.through.is_empty() || own.len() != mesh.tets.len() {
            return vec![None; through.len()];
        }
        let mut done: Vec<(P3, P3, Section, bool, (f64, f64))> = Vec::new();
        let most = |s: &Section, away: P3| { let v = self.problem.material.gets_narrower(away); if s.full { 1.0 + 0.7 * v } else { 1.0 + v * (3.0 / (1.0 - v * v)).sqrt() } };
        let mut at = |&(l, p, (_, into)): &(usize, P3, (P3, P3))| -> Option<(f64, f64, (f64, f64))> {
            let away = scale(self.lines[l].over.filter(|_| self.ends_held(l))?, -1.0);
            let wall = Some(self.wall(l)).filter(|w| w.is_finite() && *w > 0.0)?;
            let from = add(p, scale(away, PAST * wall));
            let start = add(from, scale(into, 0.1 * wall));
            let same = |(q, n, s, _, _): &(P3, P3, Section, bool, (f64, f64))| dot3(*n, away) > 0.99999 && dot3(sub(from, *q), away).abs() < 0.5 * PAST * wall && s.holds(start);
            if let Some(k) = done.iter().position(same) {
                return done[k].3.then(|| (done[k].2.at(p), most(&done[k].2, away), done[k].4));
            }
            if done.len() == MOST_SECTIONS {
                return None;
            }
            let section = Section::cut(mesh, own, from, away, start, PAST * wall)?;
            let ends = section.corners.iter().map(|&c| section.at(c)).filter(|x| x.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |e, x| (e.0.min(x), e.1.max(x)));
            let x = (section.at(p), most(&section, away), ends);
            let Kind::Rim(by) = self.lines[l].kind else { return None };
            let flat: Vec<[P3; 3]> = self.problem.supports[by].triangles.iter().map(|&t| self.problem.triangles[t as usize].map(|i| self.problem.vertices[i as usize])).filter(|t| t.iter().all(|&c| dot3(sub(c, p), away).abs() < 0.01 * wall)).collect();
            let held = |c: P3| flat.iter().any(|t| dist(crate::tetmesh::closest_on_tri(c, t[0], t[1], t[2]), c) < 0.1 * wall);
            let all = crate::pool::runs(section.corners.len(), 256, |i| held(section.corners[i])).into_iter().all(|x| x);
            done.push((from, away, section, all, ends));
            all.then_some(x)
        };
        through.iter().map(|t| at(t).filter(|x| x.0.is_finite())).collect()
    }

    /// The same where a thin wall that goes all the way round, or an open one, stands with all of its section on a foot of its own
    /// part, [`STIFF`] times as thick and more: such a foot keeps it from getting narrower as a clamp does, and its wall bends for that
    /// beside the edge. That is stress, but none that carries anything: it is over once the metal has given a little, and codes for
    /// pressure vessels let it be twice the yield (ASME VIII-2, 5.2: bending at a junction with a head or a flange is secondary).
    /// (A tube of 25 by 2 on a foot of 16 mm read 235 MPa where M c / I is 164.)
    fn at_feet(&self, mesh: &QuadMesh, own: &[[[f64; 6]; 4]], through: &[(usize, P3, (P3, P3))]) -> (Vec<Foot>, Vec<Option<usize>>) {
        let mut feet: Vec<Foot> = Vec::new();
        if !mesh.through.is_empty() || own.len() != mesh.tets.len() {
            return (feet, vec![None; through.len()]);
        }
        let mut none: Vec<(P3, P3)> = Vec::new();
        let mut at = |&(l, p, (_, into)): &(usize, P3, (P3, P3))| -> Option<usize> {
            let line = &self.lines[l];
            let (a, b) = line.faces.filter(|_| line.kind == Kind::Corner)?;
            // Out of the foot: of the two faces the one the way through goes along.
            let away = [a, b].into_iter().find(|n| dot3(*n, into).abs() < 0.05)?;
            let wall = Some(self.wall(l)).filter(|w| w.is_finite() && *w > 0.0)?;
            // (How thick it is under a place just over it.)
            let thick = |q: P3| self.surface.through(add(q, scale(away, -(PAST + 0.05) * wall)), scale(away, -1.0), 0.01).is_some_and(|t| t.1 >= STIFF * wall);
            let from = add(p, scale(away, PAST * wall));
            let start = add(from, scale(into, 0.1 * wall));
            if !thick(start) {
                return None;
            }
            let same = |q: P3, n: P3| dot3(n, away) > 0.99999 && dot3(sub(from, q), away).abs() < 0.5 * PAST * wall;
            if let Some(k) = feet.iter().position(|f| same(f.from, f.away) && f.section.holds(start)) {
                return Some(k);
            }
            if feet.len() + none.len() >= MOST_SECTIONS || none.iter().any(|&(q, n)| same(q, n) && dist(q, from) < wall) {
                return None;
            }
            // (All of it on the foot, and that as thick under all of it.)
            // (Its corners are tens of thousands on a fine mesh: one for each quarter wall will do. With one for each half some places in it
            // were further than that from all of them: 222 MPa counted beside the foot of a tube of 165.)
            let outline = std::cell::OnceCell::new();
            let spread = |s: &Section| -> Vec<P3> {
                let mut had = std::collections::HashSet::new();
                // (And along its edges, where those of a coarse mesh lie further apart.)
                // (Those lie on the round face, these on its chords.)
                let mine = |p: P3| s.corners.iter().any(|&c| dist(c, p) < 0.25 * wall);
                let long = outline.get_or_init(|| outline_at(mesh, from, away)).iter().filter(|(a, b)| dist(*a, *b) > 0.5 * wall && mine(*a) && mine(*b));
                let between = long.flat_map(|&(a, b)| { let n = (dist(a, b) / (0.25 * wall)).ceil() as usize; (1..n).map(move |k| add(a, scale(sub(b, a), k as f64 / n as f64))) });
                s.corners.iter().copied().chain(between).filter(|c| had.insert(c.map(|x| (x / (0.25 * wall)).floor() as i64))).collect()
            };
            let section = Section::cut(mesh, own, from, away, start, PAST * wall).filter(|s| !s.full).map(|s| { let spots = spread(&s); (s, spots) }).filter(|(_, spots)| crate::pool::runs(spots.len(), 16, |i| thick(spots[i])).into_iter().all(|x| x));
            let Some((section, spots)) = section else {
                none.push((from, away));
                return None;
            };
            let ends = section.corners.iter().map(|&c| section.at(c)).filter(|x| x.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |e, x| (e.0.min(x), e.1.max(x)));
            let v = self.problem.material.gets_narrower(away);
            let round = section.corners.iter().map(|&c| dist(c, section.at)).fold(0.0, f64::max);
            // (It dies away as exp(-1.29 x / sqrt(r t)): a twenty-fifth is left there.)
            let far = as_it_starts(mesh, (from, away), outline.get_or_init(|| outline_at(mesh, from, away)), &spots, wall, round, 2.5 * (round * wall).sqrt());
            feet.push(Foot { from, away, section, spots, ends, clamp: 1.0 + v * (3.0 / (1.0 - v * v)).sqrt(), wall, far });
            Some(feet.len() - 1)
        };
        let of = through.iter().map(|t| at(t)).collect();
        (feet, of)
    }

    /// The stress at the start of each way through a wall as thick as told, from beside an edge at a place, carried on from
    /// `first` walls off it and further. (By the force and the moment the wall has there, which change evenly along an arm that
    /// gets thinner on the way; its stress does not, and carried on by itself was 18% too much at the root of a short one.)
    fn from_further_off(&self, mesh: &QuadMesh, own: &fea::Within, ways: &[(P3, (P3, P3), f64)], first: f64) -> Vec<Option<[f64; 6]>> {
        let (mut lines, mut off): (Vec<(P3, P3)>, Vec<f64>) = Default::default();
        let mut of: Vec<Vec<(f64, usize, f64)>> = Vec::new();
        for &(p, (from, into), wall) in ways {
            let mut mine = Vec::new();
            if wall > 0.0 && wall.is_finite() && dist(from, p) >= 1e-9 * wall {
                let away = unit(sub(from, p));
                // (No further than the wall goes on unbroken: what is past a hole says nothing of what is before it. A lever
                // with one close to its horn read 25 to 34 MPa by what lay behind it, by how it was meshed.)
                // (No deeper than halfway: the other face of an arm that tapers comes in from there.)
                let room = [0.1, 0.3, 0.5].iter().map(|t| self.surface.next(add(from, scale(into, t * wall)), away, true)).fold(f64::INFINITY, f64::min) + dist(from, p);
                // (All of them on an arm shorter than that too, clear of its end: with three on one of 0.8 walls it was 12% low.)
                let last = SECTIONS_TO.min(room / wall - 0.1);
                // (How thick it is at the edge itself: what a joint calls its wall may be the thinner of two.)
                let start = self.surface.through(sub(from, scale(into, 0.05 * wall)), into, 0.2 * wall).map(|(a, b)| b - a).filter(|t| (0.8 * wall..1.25 * wall).contains(t));
                for j in 0..SECTIONS {
                    let s = first + (last - first) * j as f64 / (SECTIONS - 1) as f64;
                    if last < first + 0.2 {
                        break;
                    }
                    if let Some((at, thick)) = self.section(add(p, scale(away, s * wall)), into, wall) {
                        mine.push((s, lines.len(), start.map_or(1.0, |t| thick / t)));
                        lines.push((at, into));
                        off.push(0.1 * wall);
                    }
                }
            }
            of.push(mine);
        }
        let all = vec![f64::INFINITY; lines.len()];
        let got = fea::read(mesh, own, self.problem, &lines, &off, &all);
        of.iter()
            .map(|mine| {
                let read: Vec<(f64, [f64; 6])> = mine.iter().filter_map(|&(s, i, thick)| got[i].as_ref().map(|a| { let (mean, bend) = a.carries(); (s, std::array::from_fn(|c| thick * mean[c] + thick * thick * bend[c])) })).collect();
                at_edge(&read).filter(|_| smooth(&read))
            })
            .collect()
    }

    /// Whether a line is where a held face ends with the part.
    fn ends_held(&self, l: usize) -> bool {
        matches!(self.lines[l].kind, Kind::Rim(_)) && self.lines[l].past.is_none()
    }

    /// The most of each of `of` that counts, over a mesh's recovered stresses.
    /// (`own`: what each element has of itself, before it is averaged with those round it.)
    pub fn most(&self, mesh: &QuadMesh, stress: &[[f64; 6]], own: &[[[f64; 6]; 4]], of: &[Of], gives: &Gives) -> (Vec<Found>, Feet) {
        let (under, counted) = (under(&gives.spots), gives.counted());
        let evened = fea::evened(mesh, stress);
        let n = mesh.nodes.len();
        let spikes = self.spikes(mesh, &crate::pool::runs(n, 512, |i| fea::von_mises(&stress[i])));
        let near: Vec<usize> = (0..n).filter(|&i| spikes[i].is_some_and(|s| s.1 < 0.6)).collect();
        // (Where to look goes by the stress there is, and only what is found there by what of it counts. The other way
        // round a pin pulled at 104 MPa at the mouth of its hole read 89: the place was not looked at.)
        let cut: Vec<[f64; 6]> = if gives.is_empty() { Vec::new() } else { crate::pool::runs(n, 256, |i| counted(mesh.nodes[i], &stress[i])) };
        let stress = if gives.is_empty() { stress } else { &cut };
        // Where the surface comes out of such a stretch: the stress falls off steeply there, and by the first node
        // past it a coarse mesh had a tenth less than a fine one. (Which node is within, which past it, and how
        // much of the way from one to the other. Not from one at the edge itself: what it has is no stress, and
        // a line drawn from it gives tension across a free face.)
        let edge: Vec<(u32, u32, f64)> = if of.iter().all(|f| f.depth.is_some()) {
            Vec::new()
        } else {
            const SIDES: [(usize, usize); 9] = [(0, 3), (3, 1), (1, 4), (4, 2), (2, 5), (5, 0), (3, 4), (4, 5), (5, 3)];
            let mut on: Vec<(u32, u32)> = mesh.boundary.iter().flat_map(|b| SIDES.iter().map(move |&(i, j)| (b.v[i], b.v[j]))).filter(|&(i, j)| spikes[i as usize].is_some() != spikes[j as usize].is_some()).map(|(i, j)| if spikes[i as usize].is_some() { (i, j) } else { (j, i) }).collect();
            on.retain(|&(i, _)| spikes[i as usize].is_some_and(|s| s.1 > 1.0 / 3.0));
            on.sort_unstable();
            on.dedup();
            crate::pool::runs(on.len(), 64, |k| {
                let (i, j) = on[k];
                let (a, b) = (mesh.nodes[i as usize], mesh.nodes[j as usize]);
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..12 {
                    let t = 0.5 * (lo + hi);
                    if self.spike(add(a, scale(sub(b, a), t))).is_some() { lo = t } else { hi = t }
                }
                (i, j, hi)
            })
        };
        // (Not of a part that is warmed, which is loaded by just that: what the clamp itself does to a held end.)
        let cold = !self.problem.loads.iter().any(|l| matches!(l, fea::Load::Warmth(_)));
        // The places to look through the walls at, for all of them together.
        let mut places: Vec<(usize, P3)> = Vec::new();
        let vals: Vec<Vec<f64>> = of.iter().map(|f| crate::pool::runs(n, 512, |i| (f.f)(&stress[i]))).collect();
        for v in &vals {
            let mut hot = near.clone();
            hot.sort_unstable_by(|&a, &b| v[b].total_cmp(&v[a]).then(a.cmp(&b)));
            let mut mine: Vec<(usize, P3)> = Vec::new();
            // (And as many beside the ends of a held face, for what bends the wall there: none of the others is lost for them.)
            let mut more: Vec<(usize, P3)> = Vec::new();
            for i in hot {
                let (l, _) = spikes[i].expect("near one");
                let line = &self.lines[l];
                let p = self.off_ends(l, on_seg(mesh.nodes[i], line.a, line.b));
                let apart = (0.5 * self.wall(l)).min((0.25 * dist(line.a, line.b)).max(0.05 * self.wall(l)));
                if mine.iter().any(|q| dist(p, q.1) < apart) {
                    continue;
                }
                if line.walls.iter().all(|w| self.along_another(l, p, w.1, w.0)) {
                    if cold && more.len() < PLACES && !more.iter().any(|q| dist(p, q.1) < apart) && line.walls.iter().any(|w| self.clear_of_ends(l, p, w.1, w.0).is_some()) {
                        more.push((l, p));
                    }
                    continue;
                }
                mine.push((l, p));
                if mine.len() == PLACES {
                    break;
                }
            }
            mine.extend(more);
            places.extend(mine.into_iter().filter(|m| !places.iter().any(|q| q.0 == m.0 && dist(q.1, m.1) < 1e-9)).collect::<Vec<_>>());
        }
        let ways = |l: usize, p: P3| -> Vec<(P3, P3)> {
                let wall = self.wall(l);
                // (Over the section too where the face curves away: a bar held by its rounded end breaks
                // across there, and straight in is along it.)
                let over = self.lines[l].past.filter(|w| !self.along_another(l, p, *w, [0.0; 3])).and_then(|w| {
                    let under = add(p, scale(self.lines[l].walls[0].1, PAST_ROUND * wall));
                    let back = self.surface.through(under, scale(w, -1.0), 0.01)?.1;
                    Some((add(under, scale(w, -back)), w))
                });
                self.lines[l].walls.iter().filter(|w| !self.along_another(l, p, w.1, w.0) || cold && self.clear_of_ends(l, p, w.1, w.0).is_some()).map(|w| (add(p, scale(w.0, PAST * wall)), w.1)).chain(over).collect()
        };
        let mut through: Vec<(usize, P3, (P3, P3))> = places.iter().flat_map(|&(l, p)| ways(l, p).into_iter().map(move |w| (l, p, w))).collect();
        // Beside where another part is joined on, one way through reads a tenth or two more or less than the next,
        // by which elements it happens to go through: there each counts with those a little way along the edge.
        let (first, mut beside) = (through.len(), vec![Vec::new(); through.len()]);
        for k in 0..first {
            let (l, p, w) = through[k];
            if self.lines[l].kind != Kind::Joint {
                continue;
            }
            let along = unit(sub(self.lines[l].b, self.lines[l].a));
            for off in BESIDE {
                let Some((l, p, w)) = self.joint_at(add(p, scale(along, off * self.wall(l))), 0.05 * self.wall(l)).and_then(|(l, p)| ways(l, p).into_iter().find(|o| dot3(o.1, w.1) > 0.8).map(|w| (l, p, w))) else { continue };
                beside[k].push(through.len());
                through.push((l, p, w));
            }
        }
        let sections = self.at_sections(mesh, stress, own, &near);
        let layers = cold && self.problem.material.axis().is_some();
        // (And by what each element there has of itself: averaged with those round it, the edge's own spike goes
        // into all it touches, and is lost from it, by how large they are.)
        let whole: Vec<Option<[f64; 6]>> = {
            let joint = |k: &usize| self.lines[through[*k].0].kind == Kind::Joint;
            let (at, rest): (Vec<usize>, Vec<usize>) = (0..through.len()).partition(joint);
            let mut out = vec![None; through.len()];
            let own = |e: usize, l: [f64; 4]| fea::stress_at_bary(&own[e], l);
            for (which, by) in [(at, &own as &fea::Within), (rest, &evened)] {
                let only: Vec<(P3, P3)> = which.iter().map(|&k| through[k].2).collect();
                let off: Vec<f64> = which.iter().map(|&k| 0.1 * self.wall(through[k].0)).collect();
                which.iter().zip(fea::across(mesh, by, self.problem, &only, &off)).for_each(|(&k, s)| out[k] = s);
            }
            // (The shear through a wall that turns round between its faces carries nothing over: it comes of the clamp,
            // and at either face there is none.)
            if cold {
                let at: Vec<usize> = (0..through.len()).filter(|&k| self.ends_held(through[k].0)).collect();
                let only: Vec<(P3, P3)> = at.iter().map(|&k| through[k].2).collect();
                let off: Vec<f64> = at.iter().map(|&k| 0.1 * self.wall(through[k].0)).collect();
                // (Beside the end of the held face, what is even through the wall is read clear of that end's spike.)
                let clear: Vec<Option<(P3, P3)>> = at
                    .iter()
                    .map(|&k| {
                        let (l, p, (from, into)) = through[k];
                        let up = self.lines[l].walls.iter().find(|w| w.1 == into)?.0;
                        self.clear_of_ends(l, p, into, up).map(|to| (add(from, sub(to, p)), into))
                    })
                    .collect();
                let (there, their): (Vec<(P3, P3)>, Vec<f64>) = clear.iter().zip(&off).filter_map(|(c, o)| c.map(|c| (c, *o))).unzip();
                let mut even = fea::read(mesh, &evened, self.problem, &there, &their, &vec![f64::INFINITY; there.len()]).into_iter();
                for ((&k, a), clear) in at.iter().zip(fea::read(mesh, &evened, self.problem, &only, &off, &vec![f64::INFINITY; at.len()])).zip(&clear) {
                    let even = clear.map(|_| even.next().flatten().map(|a| a.carries().0));
                    out[k] = a.and_then(|a| {
                        let ((mean, bend), way) = (a.carries(), through[k].2.1);
                        let mean = match even { Some(e) => e?, None => mean };
                        let shear = shear_over(&bend, way);
                        let bend: [f64; 6] = std::array::from_fn(|c| bend[c] - shear[c]);
                        // (Nor does what bends it there shear along the held face: a thin plate has no twisting moment where it
                        // is held, and a thick one only as near its side as it is thick, where the side keeps it from curving
                        // the other way. With it a bar of 20 MPa read 21 beside its side, a finger of 12 read 12.8.)
                        let twist = self.lines[through[k].0].over.filter(|_| even.is_some()).map_or([0.0; 6], |n| shear_over(&bend, n));
                        let s: [f64; 6] = std::array::from_fn(|c| mean[c] + bend[c] - twist[c]);
                        // (Nor does anything pull on the free face there.)
                        Some(with_pull(&s, way, 0.0))
                    });
                }
            }
            self.carried_on(mesh, &own, &through, &mut out);
            out
        };
        let carried_there = if cold { self.at_holds(mesh, own, &through) } else { vec![None; through.len()] };
        let (feet, on_foot) = if cold && !layers && of.iter().any(|f| f.depth.is_none()) { self.at_feet(mesh, own, &through) } else { (Vec::new(), vec![None; through.len()]) };
        // (And how much of it there the load makes, more than statics say of the section: by what the wall carries evenly through, as
        // codes tell the two apart. What only bends it comes of the foot, unless that is more than any foot does.)
        let on_foot: Vec<Option<(usize, f64)>> = {
            let at: Vec<usize> = (0..through.len()).filter(|&k| on_foot[k].is_some()).collect();
            let only: Vec<(P3, P3)> = at.iter().map(|&k| through[k].2).collect();
            let off: Vec<f64> = at.iter().map(|&k| 0.1 * self.wall(through[k].0)).collect();
            let mut out = vec![None; through.len()];
            for (&k, a) in at.iter().zip(fea::read(mesh, &evened, self.problem, &only, &off, &vec![f64::INFINITY; at.len()])) {
                let (foot, (_, p, (_, into))) = (&feet[on_foot[k].expect("one of them")], through[k]);
                let c = foot.section.at(add(p, scale(into, 0.5 * foot.wall))).abs().max(0.5 * foot.ends.0.abs().max(foot.ends.1.abs()));
                let load = a.map_or(1.0, |a| {
                    let (mean, bend) = a.carries();
                    let (even, all) = (pull_over(&mean, foot.away).abs(), pull_over(&std::array::from_fn(|i| mean[i] + bend[i]), foot.away).abs());
                    ((even / c.max(1e-300) - 1.1) / 0.15).max((all / c.max(1e-300) / foot.clamp - 1.6) / 0.2).clamp(0.0, 1.0)
                });
                out[k] = on_foot[k].map(|f| (f, load));
            }
            out
        };
        // Under a strip, also what it carries at its other face: a pin bends most at the mouth of its hole, and what is
        // pressed on its one side there is pulled as hard on the other.
        let other: Vec<Option<[f64; 6]>> = {
            let at: Vec<usize> = if gives.spots.is_empty() { Vec::new() } else { (0..through.len()).filter(|&k| self.lines[through[k].0].presses && under(through[k].1)).collect() };
            let only: Vec<(P3, P3)> = at.iter().map(|&k| through[k].2).collect();
            let off: Vec<f64> = at.iter().map(|&k| 0.1 * self.wall(through[k].0)).collect();
            let by = |e: usize, l: [f64; 4]| fea::stress_at_bary(&own[e], l);
            let mut out = vec![None; through.len()];
            for (&k, a) in at.iter().zip(fea::read(mesh, &by, self.problem, &only, &off, &vec![f64::INFINITY; at.len()])) {
                out[k] = a.map(|a| { let (mean, bend) = a.carries(); fea::pull_and_its_shear(&std::array::from_fn(|c| mean[c] - bend[c])) });
            }
            out
        };
        let mut corners = self.at_corners(mesh, &evened, &through[..first]);
        corners.extend(sections);
        // With a depth, sharp inside edges are read in the plane a crack there would open in: across the pull
        // of what lies straight in from the edge. (What holds a part has no such edge in truth: there it is the wall.)
        let sharp: Vec<(usize, P3)> = places.iter().copied().filter(|p| self.lines[p.0].faces.is_some()).collect();
        let sides = |l: usize| self.lines[l].faces.map(|(a, b)| vec![a, b]).expect("of a sharp edge");
        let mut kinds: Vec<(f64, Option<P3>, bool)> = of.iter().filter_map(|f| f.depth.map(|d| (d, f.over, f.even))).collect();
        kinds.dedup_by(|a, b| a == b);
        let pulls: Vec<Option<P3>> = if kinds.is_empty() {
            Vec::new()
        } else {
            let into: Vec<(P3, P3)> = sharp.iter().map(|&(l, p)| { let n = sides(l); (p, scale(unit(add(n[0], n[1])), -1.0)) }).collect();
            let off: Vec<f64> = sharp.iter().map(|s| 0.1 * self.wall(s.0)).collect();
            fea::across(mesh, &evened, self.problem, &into, &off).into_iter().map(|s| s.map(|s| fea::pulled(&s))).collect()
        };
        let edges: Vec<Vec<Option<[f64; 6]>>> = kinds
            .iter()
            .map(|&(d, over, even)| {
                let ways: Vec<(usize, Way)> = sharp
                    .iter()
                    .zip(&pulls)
                    .enumerate()
                    .flat_map(|(k, (&(l, p), pull))| fan(p, &sides(l), true, over.or(*pull)).into_iter().filter(move |w| !self.along_another(l, p, w.to, [0.0; 3])).map(move |w| (k, w)).collect::<Vec<_>>())
                    .collect();
                let only: Vec<(P3, P3)> = ways.iter().map(|w| (w.1.from, w.1.to)).collect();
                let off: Vec<f64> = ways.iter().map(|w| 0.1 * self.wall(sharp[w.0].0)).collect();
                // (No less deep than its spike reaches: what is nearer hangs on the mesh, and how fast it
                // falls away says what it comes to.)
                let reach = |k: usize| self.reach(sharp[k].0, REACH);
                let to: Vec<f64> = ways.iter().map(|w| d.max(reach(w.0))).collect();
                let got = fea::read(mesh, &evened, self.problem, &only, &off, &to);
                (0..sharp.len())
                    .map(|k| {
                        let n = sides(sharp[k].0);
                        let up = (reach(k) / d).max(1.0).dpowf(falls(n[0], n[1]));
                        carried(over.or(pulls[k])?, even, ways.iter().zip(&got).filter(|(w, _)| w.0 == k).filter_map(|(w, g)| Some((&w.1, g.as_ref()?)))).map(|(s, _)| s.map(|x| up * x))
                    })
                    .collect()
            })
            .collect();
        let faces = std::sync::OnceLock::new();
        let feet = Feet(feet);
        let found = of
            .iter()
            .zip(&vals)
            .map(|(Of { f, depth, over, even }, v)| {
                // (Beside such a foot, without what the wall bends for it.)
                let ease = |p: P3, s: &[f64; 6], x: f64| if depth.is_none() { feet.eased(p, s, f, x) } else { x };
                let eased: Vec<f64>;
                let whole_v = v;
                let v = if feet.0.is_empty() || depth.is_some() { v } else { eased = crate::pool::runs(n, 512, |i| if spikes[i].is_none() { ease(mesh.nodes[i], &stress[i], v[i]) } else { v[i] }); &eased };
                let top = |keep: &dyn Fn(usize) -> bool| (0..n).filter(|&i| keep(i) && v[i].is_finite()).max_by(|&a, &b| v[a].total_cmp(&v[b]).then(b.cmp(&a)));
                let raw = top(&|_| true).unwrap_or(0);
                let peak = |i: usize| Peak { value: v[i], at: mesh.nodes[i] };
                let highest = (0..n).filter(|&i| whole_v[i].is_finite()).max_by(|&a, &b| whole_v[a].total_cmp(&whole_v[b]).then(b.cmp(&a))).unwrap_or(raw);
                let mut out = Found { peak: peak(raw), of: stress[raw], at: None, wall: None, goes_on: None, raw: Peak { value: whole_v[highest], at: mesh.nodes[highest] }, spike: spikes[highest].map(|s| self.lines[s.0].kind) };
                // (With a depth, the smooth places after the sharp ones: most need no look then.)
                let mut best = if depth.is_none() { top(&|i| spikes[i].is_none()).map(|i| (peak(i), None, None, stress[i])) } else { None };
                if depth.is_none() {
                    for &(i, j, t) in &edge {
                        let (a, b) = (&stress[i as usize], &stress[j as usize]);
                        let s: [f64; 6] = std::array::from_fn(|c| (1.0 - t) * a[c] + t * b[c]);
                        let (a, b) = (mesh.nodes[i as usize], mesh.nodes[j as usize]);
                        let p = add(a, scale(sub(b, a), t));
                        let x = ease(p, &s, f(&s));
                        if x.is_finite() && best.is_none_or(|b| x > b.0.value) {
                            best = Some((Peak { value: x, at: p }, None, None, s));
                        }
                    }
                }
                let mut stretch: Option<f64> = None;
                let mut count = |x: f64, l: usize, p: P3, s: [f64; 6]| {
                    if x.is_finite() && matches!(self.lines[l].kind, Kind::Rim(_)) && self.lines[l].past.is_some() {
                        stretch = Some(stretch.map_or(x, |b| b.max(x)));
                    }
                    if x.is_finite() && best.is_none_or(|b| x > b.0.value) {
                        best = Some((Peak { value: x, at: p }, Some(self.lines[l].kind), Some(self.wall(l).min(depth.unwrap_or(f64::INFINITY))), s));
                    }
                };
                for (((((t, s), o), beside), there), foot) in through.iter().zip(&whole).zip(&other).zip(&beside).zip(&carried_there).zip(&on_foot) {
                    let foot = foot.filter(|_| depth.is_none()).map(|(k, load)| (&feet.0[k], load));
                    let there = *there;
                    let line = &self.lines[t.0];
                    let Some(s) = s.as_ref().filter(|_| depth.is_none() || line.faces.is_none()) else { continue };
                    // (What a wall carries right under a strip is the strip's own pressure too.)
                    let cut = |s: &[f64; 6]| if line.presses { counted(t.1, s) } else { *s };
                    let s = &cut(s);
                    let near: Vec<f64> = beside.iter().filter_map(|&k| whole[k].as_ref()).map(|s| f(&cut(s))).collect();
                    let x = (f(s) + near.iter().sum::<f64>()) / (1 + near.len()) as f64;
                    // (Where the held face ends with the part, all that lies in it comes from its not getting narrower. In
                    // layers that is a pull across them, where they hold least: a printed strap pulled along them had a
                    // quarter less than it holds. One that is warmed is loaded by just that.)
                    // (And that pull is no more than statics have the whole section carry there, or than it comes to with
                    // what lies in the edge. Kept from getting narrower, a wall bends and its middle is pulled harder: a leaf
                    // spring of 469 MPa read 551, a pipe of 59 read 78, which no clamp that gives a little does to them.
                    // But where it is pulled harder than a clamp makes it, the load does that: a plate pushed near its corner
                    // has nearly three times there of what its whole section says, and all of that counts.)
                    let over = |n: P3| {
                        let pull = pull_over(s, n);
                        let most = there.filter(|_| pull.is_finite()).map_or(f64::INFINITY, |(c, clamp, _): (f64, f64, (f64, f64))| {
                            let beside = pull_over(s, unit(cross(n, t.2.1)));
                            let least = c.abs().max((pull * pull - pull * beside + beside * beside).sqrt());
                            // (From there on by steps too small to see, to all of it at a tenth more.)
                            let load = ((pull.abs() / c.abs().max(1e-300) / clamp - 1.0) / 0.1).clamp(0.0, 1.0);
                            least + load * (pull.abs() - least).max(0.0)
                        });
                        // (Nor less than they do: an arm that flares from where it is held, or a round one, carries more
                        // beside the way looked through than along it. A cone of 25.5 MPa by M c / I had 22.9.)
                        // (Nor than they do anywhere in the section, of the same kind: pulled or pressed.)
                        let least = there.map_or(0.0, |c: (f64, f64, (f64, f64))| if pull < 0.0 { c.2.0.min(c.0) } else { c.2.1.max(c.0) });
                        let pull = pull.clamp(-most, most);
                        with_pull(&only_over(s, n), n, if least.abs() > pull.abs() && least * pull > 0.0 { least } else { pull })
                    };
                    match line.over {
                        Some(n) if layers && self.ends_held(t.0) => {
                            let s = over(n);
                            count(f(&s), t.0, t.1, s);
                        }
                        // (What is more than such a foot can make of it comes from the load, and all of it counts.)
                        None if foot.is_some_and(|k| k.0.section.at(t.1).is_finite()) => {
                            let (k, load) = foot.expect("just looked");
                            let without = k.over(t.1, t.2.1, s);
                            let y = f(&without);
                            count(y + load * (x - y).max(0.0), t.0, t.1, without);
                        }
                        n => count(n.map_or(x, |n| x.max(f(&over(n)))), t.0, t.1, *s),
                    }
                    if let Some(o) = o {
                        let near: Vec<f64> = beside.iter().filter_map(|&k| other[k].as_ref()).map(|s| f(s)).collect();
                        count((f(o) + near.iter().sum::<f64>()) / (1 + near.len()) as f64, t.0, t.1, *o);
                    }
                }
                if !even {
                    for &(l, p, s) in &corners {
                        let s = if self.lines[l].presses { counted(p, &s) } else { s };
                        let foot = if depth.is_none() { through.iter().zip(&on_foot).find(|(t, k)| k.is_some() && t.0 == l && dist(t.1, p) < 1e-9).map(|(t, k)| (t.2.1, k.expect("just looked"))) } else { None };
                        if let Some((into, (k, load))) = foot.filter(|k| feet.0[k.1.0].section.at(p).is_finite()) {
                            let without = feet.0[k].over(p, into, &s);
                            let y = f(&without);
                            count(y + load * (f(&s) - y).max(0.0), l, p, without);
                            continue;
                        }
                        count(f(&s), l, p, s);
                    }
                }
                if let Some(d) = depth {
                    let of = &edges[kinds.iter().position(|k| *k == (*d, *over, *even)).expect("one of them")];
                    for (&(l, p), s) in sharp.iter().zip(of) {
                        if let Some(s) = s {
                            count(f(s), l, p, *s);
                        }
                    }
                }
                if let Some(d) = depth {
                    let at_least = best.map_or(f64::NEG_INFINITY, |b| b.0.value);
                    if let Some((p, wall, s)) = self.smooth(mesh, stress, *f, v, &spikes, *d, at_least, faces.get_or_init(|| Faces::of(self.problem, mesh)), (*over, *even)) {
                        best = Some((p, None, wall, s));
                    }
                }
                if let Some(b) = best {
                    (out.peak, out.at, out.wall, out.of) = b;
                    out.goes_on = stretch;
                }
                out
            })
            .collect();
        (found, feet)
    }

    /// The most a depth `d` carries anywhere away from the lines, where that is over `least`: at each
    /// place no more than its own peak.
    #[allow(clippy::too_many_arguments)]
    fn smooth(&self, mesh: &QuadMesh, stress: &[[f64; 6]], f: &(dyn Fn(&[f64; 6]) -> f64 + Sync), v: &[f64], spikes: &[Option<(usize, f64)>], d: f64, least: f64, faces: &Faces, (over, even): (Option<P3>, bool)) -> Option<(Peak, Option<f64>, [f64; 6])> {
        let mut hot: Vec<usize> = (0..v.len()).filter(|&i| spikes[i].is_none() && v[i].is_finite() && v[i] > least).collect();
        hot.sort_unstable_by(|&a, &b| v[b].total_cmp(&v[a]).then(a.cmp(&b)));
        let mut best: Option<(Peak, Option<f64>, [f64; 6])> = None;
        let most = |b: &Option<(Peak, Option<f64>, [f64; 6])>| b.map_or(least, |b| b.0.value);
        // Where it was looked, and how far round that it holds.
        let mut seen: Vec<(P3, f64)> = Vec::new();
        let mut next = 0;
        for round in 0.. {
            let mut now: Vec<usize> = Vec::new();
            while next < hot.len() && now.len() < PLACES {
                let i = hot[next];
                if v[i] <= most(&best) {
                    break;
                }
                next += 1;
                let p = mesh.nodes[i];
                if seen.iter().any(|s| dist(p, s.0) < s.1) || now.iter().any(|&q| dist(p, mesh.nodes[q]) < 0.05 * d.min(1.0)) {
                    continue;
                }
                now.push(i);
            }
            let Some(&first) = now.first() else { break };
            if round == ROUNDS {
                // (More such places than are looked at: the rest count for all they show.)
                best = Some((Peak { value: v[first], at: mesh.nodes[first] }, None, stress[first]));
                break;
            }
            let ways: Vec<(usize, Way)> = now.iter().enumerate().flat_map(|(k, &i)| faces.into(mesh, i, over.unwrap_or_else(|| fea::pulled(&stress[i]))).into_iter().map(move |w| (k, w))).collect();
            let only: Vec<(P3, P3)> = ways.iter().map(|w| (w.1.from, w.1.to)).collect();
            let got = fea::read(mesh, &fea::evened(mesh, stress), self.problem, &only, &vec![0.1 * d.min(1.0); only.len()], &ways.iter().map(|w| if faces.within(now[w.0]) { 0.5 * d } else { d }).collect::<Vec<_>>());
            for (k, &i) in now.iter().enumerate() {
                let p = mesh.nodes[i];
                let (x, wall, of) = match carried(over.unwrap_or_else(|| fea::pulled(&stress[i])), even || faces.within(i), ways.iter().zip(&got).filter(|(w, _)| w.0 == k).filter_map(|(w, g)| Some((&w.1, g.as_ref()?)))) {
                    Some((s, deep)) if f(&s) < v[i] => (f(&s), Some(deep), s),
                    _ => (v[i], None, stress[i]),
                };
                seen.push((p, 0.1 * wall.unwrap_or(0.0)));
                if x > most(&best) {
                    best = Some((Peak { value: x, at: p }, wall, of));
                }
            }
        }
        best
    }

    /// Which nodes count on their own, by how much stress each has.
    pub fn counts(&self, mesh: &QuadMesh, v: &[f64]) -> Vec<bool> {
        self.spikes(mesh, v).iter().map(Option::is_none).collect()
    }

    /// Which nodes are at the rim of what holds the part, where the stress has no finite value, and
    /// which are in a spike of any kind, the rims' too.
    pub fn at_spikes(&self, mesh: &QuadMesh, v: &[f64]) -> (Vec<bool>, Vec<bool>) {
        self.spikes(mesh, v).into_iter().map(|s| s.map_or((false, false), |s| (matches!(self.lines[s.0].kind, Kind::Rim(_)), true))).unzip()
    }

    /// The point load whose patch, or what it does just round it, holds `p`.
    pub fn under_load(&self, p: P3) -> Option<(String, f64)> {
        self.problem.loads.iter().find_map(|l| match l {
            Load::Point { name, point, radius: Some(r), .. } if dist(p, *point) < 1.5 * r => Some((name.clone(), *r)),
            _ => None,
        })
    }
}

/// The faces of a mesh's surface each node is on.
struct Faces {
    first: Vec<u32>,
    on: Vec<u32>,
    normals: Vec<P3>,
}

impl Faces {
    fn of(problem: &FeaProblem, mesh: &QuadMesh) -> Faces {
        let normals = mesh
            .boundary
            .iter()
            .map(|f| {
                let p = [0, 1, 2].map(|k| mesh.nodes[f.v[k] as usize]);
                let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                // (Out of the part, as the triangle it came from says.)
                let t = problem.triangles[f.source_tri as usize].map(|i| problem.vertices[i as usize]);
                let out = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                unit(if dot3(n, out) < 0.0 { scale(n, -1.0) } else { n })
            })
            .collect();
        let mut first = vec![0u32; mesh.nodes.len() + 1];
        for f in &mesh.boundary {
            f.v.iter().for_each(|&v| first[v as usize + 1] += 1);
        }
        for i in 1..first.len() {
            first[i] += first[i - 1];
        }
        let (mut at, mut on) = (first.clone(), vec![0u32; first[first.len() - 1] as usize]);
        for (k, f) in mesh.boundary.iter().enumerate() {
            for &v in &f.v {
                on[at[v as usize] as usize] = k as u32;
                at[v as usize] += 1;
            }
        }
        Faces { first, on, normals }
    }

    fn within(&self, i: usize) -> bool {
        self.first[i] == self.first[i + 1]
    }

    /// The ways into the part from a node on its surface ([`fan`]), or from one within it.
    fn into(&self, mesh: &QuadMesh, i: usize, across: P3) -> Vec<Way> {
        let mut sides: Vec<P3> = Vec::new();
        for &k in &self.on[self.first[i] as usize..self.first[i + 1] as usize] {
            let n = self.normals[k as usize];
            match sides.iter_mut().find(|s| dot3(unit(**s), n) > 0.9) {
                Some(s) => *s = add(*s, n),
                None => sides.push(n),
            }
        }
        sides.iter_mut().for_each(|s| *s = unit(*s));
        if sides.is_empty() {
            // (Within the part: a crack there grows every way at once.)
            let one = unit(cross(across, if across[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
            let two = cross(across, one);
            return (0..16).map(|k| (22.5 * k as f64).to_radians()).map(|a| Way { from: mesh.nodes[i], to: add(scale(one, a.dcos()), scale(two, a.dsin())), wall: false }).collect();
        }
        fan(mesh.nodes[i], &sides, false, Some(across))
    }
}

/// A way into a part from a place.
struct Way {
    from: P3,
    to: P3,
    /// Straight in from a face there: through the wall. (Else one of those that part the crack among them.)
    wall: bool,
}

/// The ways into a part from a place on its surface where faces with the normals `sides` meet, all in the
/// plane the pull `across` goes over there: what breaks is a crack in that plane, and only what lies in
/// it takes over what the spot cannot.
fn fan(p: P3, sides: &[P3], notch: bool, across: Option<P3>) -> Vec<Way> {
    let Some(across) = across else { return Vec::new() };
    let all = sides.iter().fold([0.0; 3], |a, &s| add(a, s));
    let mid = sub(scale(across, dot3(all, across)), all);
    if dot3(mid, mid) < 0.05 {
        return Vec::new();
    }
    let mid = unit(mid);
    let beside = cross(across, mid);
    // (Between two faces with the air between them, `notch`, anywhere under either is within.)
    let within = |d: P3| {
        let mut under = sides.iter().map(|&s| dot3(s, d) < -0.005);
        if notch { under.any(|u| u) } else { under.all(|u| u) }
    };
    let flat = |d: P3| { let d = sub(d, scale(across, dot3(d, across))); (dot3(d, d) > 0.05).then(|| unit(d)) };
    // (Where two meet with the part between them, just off the face beside and along it: slanted, what falls
    // away from a sharp round there would pass for bending.)
    let clear = |d: &P3| notch || sides.iter().all(|&s| dot3(s, *d) < 0.02);
    let from = if notch || sides.len() == 1 { p } else { add(p, scale(mid, 0.01)) };
    // (And not out through that face: a pull that is a little aslant tilts the way in, which then came out
    // half a millimetre down the side of a bore, and what the wall carries was read of that much alone.)
    let inside = |d: P3| {
        sides.iter().fold(d, |d, &s| {
            let (out, s) = (dot3(s, d), sub(s, scale(across, dot3(s, across))));
            if notch || out <= 0.0 || dot3(s, s) < 0.05 { d } else { unit(sub(d, scale(s, out / dot3(s, s)))) }
        })
    };
    let mut walls: Vec<P3> = sides.iter().filter_map(|&s| flat(scale(s, -1.0))).filter(clear).map(inside).collect();
    if notch || walls.is_empty() {
        walls.push(mid);
    }
    let walls = walls.into_iter().map(|to| Way { from, to, wall: true });
    // (Each in the middle of its own wedge, and those up to the faces beside.)
    let round = (-8..8)
        .map(|k| {
            let a = (11.25 * (k as f64 + 0.5)).to_radians();
            add(scale(mid, a.dcos()), scale(beside, a.dsin()))
        })
        .filter(|&d| within(d))
        .map(|to| Way { from: p, to, wall: false });
    walls.chain(round).collect()
}

/// How far round a place its wall's pull and bending are fitted, of how thick it is there, if the depth
/// that counts is less.
const FIT: f64 = 3.0;

/// What a place carries that was read along `ways` into it, and how deep that is: what the wall there
/// does, and what is over that, as its mean over the crack that would open, across the pull `over`: as
/// far from the place as the ways were read. (The mean over that area, not along the ways: one that soon
/// leaves a thin part sees its hot spot only.) What the wall does is an even pull and a bending, those
/// nearest to all that is read of its section round there: by any one line through it, what falls away
/// from the spot would pass for bending, or a thin wall's bending not be seen at all. `even`: the mean alone.
fn carried<'a>(over: P3, even: bool, ways: impl Iterator<Item = (&'a Way, &'a fea::Along)>) -> Option<([f64; 6], f64)> {
    let (walls, round): (Vec<_>, Vec<_>) = ways.partition(|w| w.0.wall);
    let depth = round.iter().map(|w| w.1.depth).fold(0.0, f64::max);
    let one = unit(cross(over, if over[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let two = cross(over, one);
    // Each piece of the crack: how large, where from the place, and its stress; then those past it.
    let mut pieces: Vec<(f64, [f64; 2], &[f64; 6])> = Vec::new();
    let mut past = Vec::new();
    let thin = walls.iter().map(|w| w.1.wall).fold(f64::INFINITY, f64::min);
    for (way, read) in &round {
        let to = [dot3(way.to, one), dot3(way.to, two)];
        let put = |of: &'a [[f64; 6]], long: f64, from: f64, out: &mut Vec<_>| {
            let step = long / of.len() as f64;
            for (i, s) in of.iter().enumerate() {
                let far = (i as f64 + 0.5) * step;
                if far > from {
                    out.push((far * step, to.map(|t| far * t), s));
                }
            }
        };
        put(&read.deep, read.depth, 0.0, &mut pieces);
        if !even && thin.is_finite() && read.wall > read.depth {
            put(read.whole(), read.wall, read.depth, &mut past);
        }
    }
    past.retain(|q| q.1[0].dhypot(q.1[1]) < FIT * thin);
    let area: f64 = pieces.iter().map(|q| q.0).sum();
    if !(area > 0.0) {
        return None;
    }
    let mean: [f64; 6] = std::array::from_fn(|c| pieces.iter().map(|q| q.0 * q.2[c]).sum::<f64>() / area);
    // (Within the part there is no side it bends to.)
    if even {
        return Some((mean, depth));
    }
    // The plane nearest to all of it: its slope by the two ways across.
    let all = || pieces.iter().chain(&past);
    let sum = |f: &dyn Fn(&(f64, [f64; 2], &[f64; 6])) -> f64| all().map(|q| q.0 * f(q)).sum::<f64>();
    let whole = sum(&|_| 1.0);
    let mid = [0, 1].map(|k| sum(&|q| q.1[k]) / whole);
    let m = |i: usize, j: usize| sum(&|q| (q.1[i] - mid[i]) * (q.1[j] - mid[j]));
    let (a, b, c) = (m(0, 0), m(0, 1), m(1, 1));
    let det = a * c - b * b;
    if !(det > 1e-9 * (a + c) * (a + c)) {
        return Some((mean, depth));
    }
    // What it is more at the place itself than on the whole over the crack.
    let there = [0, 1].map(|k| pieces.iter().map(|q| q.0 * q.1[k]).sum::<f64>() / area);
    let at = |x: usize| {
        let (u, v) = (sum(&|q| (q.1[0] - mid[0]) * q.2[x]), sum(&|q| (q.1[1] - mid[1]) * q.2[x]));
        -((c * u - b * v) * there[0] + (a * v - b * u) * there[1]) / det
    };
    Some((std::array::from_fn(|x| mean[x] + at(x)), depth.min(thin)))
}

/// Of a stress, what goes over the plane with normal `n`: that pull or push, and the shear.
fn only_over(s: &[f64; 6], n: P3) -> [f64; 6] {
    let (p, shear) = (pull_over(s, n), shear_over(s, n));
    let at = |i: usize, j: usize| p * n[i] * n[j];
    let pull = [at(0, 0), at(1, 1), at(2, 2), at(1, 2), at(0, 2), at(0, 1)];
    std::array::from_fn(|c| pull[c] + shear[c])
}

/// How hard a stress pulls over the plane with normal `n`.
fn pull_over(s: &[f64; 6], n: P3) -> f64 {
    dot3(on(s, n), n)
}

/// The same stress, but for how hard it pulls over that plane.
fn with_pull(s: &[f64; 6], n: P3, pull: f64) -> [f64; 6] {
    let more = pull - pull_over(s, n);
    let way = [n[0] * n[0], n[1] * n[1], n[2] * n[2], n[1] * n[2], n[0] * n[2], n[0] * n[1]];
    std::array::from_fn(|c| s[c] + more * way[c])
}

/// The shear alone of what goes over it.
fn shear_over(s: &[f64; 6], n: P3) -> [f64; 6] {
    let (t, p) = (on(s, n), pull_over(s, n));
    let q: P3 = std::array::from_fn(|k| t[k] - p * n[k]);
    let at = |i: usize, j: usize| q[i] * n[j] + n[i] * q[j];
    [at(0, 0), at(1, 1), at(2, 2), at(1, 2), at(0, 2), at(0, 1)]
}

/// What a stress does to the plane with normal `n`.
fn on(s: &[f64; 6], n: P3) -> P3 {
    [s[0] * n[0] + s[5] * n[1] + s[4] * n[2], s[5] * n[0] + s[1] * n[1] + s[3] * n[2], s[4] * n[0] + s[3] * n[1] + s[2] * n[2]]
}

/// What stresses read at distances from an edge come to at the edge: each part of them by the parabola that
/// is nearest all of them (least squares), or by the straight line where they are too few for one or it
/// hangs too much on each. None of fewer than three, or of such as say nothing of the edge.
fn at_edge(read: &[(f64, [f64; 6])]) -> Option<[f64; 6]> {
    // What each counts for at the edge: the first row of the inverse of the sums of powers, times its own
    // powers. (All far off, or close together, each counts for many times itself, one more and the next
    // less: a little amiss in any is much at the edge.)
    let counts = |terms: usize| -> Option<Vec<f64>> {
        let mut m = [[0.0f64; 4]; 3];
        for &(s, _) in read {
            let p = [1.0, s, s * s];
            (0..terms).for_each(|i| (0..terms).for_each(|j| m[i][j] += p[i] * p[j]));
        }
        m[0][3] = 1.0;
        for c in 0..terms {
            let top = (c..terms).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))?;
            m.swap(c, top);
            if m[c][c].abs() < 1e-12 {
                return None;
            }
            for r in 0..terms {
                if r != c {
                    let by = m[r][c] / m[c][c];
                    (c..4).for_each(|j| m[r][j] -= by * m[c][j]);
                }
            }
        }
        let x: [f64; 3] = std::array::from_fn(|i| if i < terms { m[i][3] / m[i][i] } else { 0.0 });
        let w: Vec<f64> = read.iter().map(|&(s, _)| x[0] + x[1] * s + x[2] * s * s).collect();
        (w.iter().map(|w| w * w).sum::<f64>() <= AMISS).then_some(w)
    };
    let w = Some(3).filter(|_| read.len() >= 6).and_then(counts).or_else(|| Some(2).filter(|_| read.len() >= 3).and_then(counts))?;
    let mut out = [0.0; 6];
    for (w, (_, t)) in w.iter().zip(read) {
        (0..6).for_each(|c| out[c] += w * t[c]);
    }
    Some(out)
}

/// The way `into` a wall, along the face with normal `on` that it stands on where it leans a little: straight in from the
/// side of an arm that tapers led down into what it stands on, and its wall was that one's.
fn level(into: P3, on: P3) -> P3 {
    let down = dot3(into, on);
    if (-0.27..-1e-6).contains(&down) { unit(sub(into, scale(on, down))) } else { into }
}

/// Whether stresses read at distances from an edge lie on one curve, their parabola: on no more than `ROUGH` of the most of them
/// off it. (Beside a hole they rise and fall on the way, and say nothing of the edge.)
fn smooth(read: &[(f64, [f64; 6])]) -> bool {
    // (Off the part of it that three powers of the distance make up, each made square to those before it.)
    let mut off: Vec<[f64; 6]> = read.iter().map(|r| r.1).collect();
    let mut powers: Vec<Vec<f64>> = Vec::new();
    for k in 0..3.min(read.len()) {
        let mut p: Vec<f64> = read.iter().map(|r| r.0.powi(k as i32)).collect();
        for q in &powers {
            let by = p.iter().zip(q).map(|(a, b)| a * b).sum::<f64>();
            p.iter_mut().zip(q).for_each(|(a, b)| *a -= by * b);
        }
        let long = p.iter().map(|x| x * x).sum::<f64>().sqrt();
        if long < 1e-9 {
            break;
        }
        p.iter_mut().for_each(|x| *x /= long);
        for c in 0..6 {
            let by = p.iter().zip(&off).map(|(a, t)| a * t[c]).sum::<f64>();
            p.iter().zip(&mut off).for_each(|(a, t)| t[c] -= by * a);
        }
        powers.push(p);
    }
    let most = read.iter().map(|r| fea::von_mises(&r.1)).fold(0.0, f64::max);
    let rough = (off.iter().map(|t| fea::von_mises(t).powi(2)).sum::<f64>() / read.len().max(1) as f64).sqrt();
    rough <= ROUGH * most
}

/// The way on a face with normal `n` that goes most toward `d`: away from an edge, whatever the angle
/// the faces there meet at.
fn along(d: P3, n: P3) -> P3 {
    let t = sub(d, scale(n, dot3(d, n)));
    if dot3(t, t) > 1e-6 { unit(t) } else { d }
}

fn on_seg(p: P3, a: P3, b: P3) -> P3 {
    let d = sub(b, a);
    let l = dot3(d, d);
    let t = if l > 0.0 { (dot3(sub(p, a), d) / l).clamp(0.0, 1.0) } else { 0.0 };
    add(a, scale(d, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The way across a spot ends at the edge over from where it starts, also where that runs aslant: it does not go on along it. (A spot with a tip of
    /// 35 degrees was 26 mm wide for 5 beside it, and a block turned 31 degrees under what holds it as wide as it is long.)
    #[test]
    fn the_way_across_ends_at_an_edge_that_runs_aslant() {
        for lean in [20.0f64, 35.0, 50.0, 70.0, 80.0] {
            // A prism on three corners: one edge along x, the other from its start on, that much off it. It is its top that is held.
            let (s, c) = lean.to_radians().dsin_cos();
            let top = [[0.0, 0.0], [40.0, 0.0], [40.0 * c, 40.0 * s]];
            let v: Vec<P3> = [0.0, -30.0].iter().flat_map(|z| top.map(|p| [p[0], p[1], *z])).collect();
            let t = vec![[0, 1, 2], [3, 5, 4], [0, 3, 4], [0, 4, 1], [1, 4, 5], [1, 5, 2], [2, 5, 3], [2, 3, 0]];
            let (own, held) = (TriIndex::new(&v, &t), TriIndex::new(&v, &[[0, 1, 2]]));
            for x in [3.0, 7.0, 12.0].into_iter().filter(|x| *x < 38.0 * c) {
                let (wide, is) = (goes_on_for(&own, &|p, _| held.distance(p) < 1e-3, [x, 0.0, 0.0], [0.0, 1.0, 0.0], f64::INFINITY), x * s / c);
                assert!((wide - is).abs() < 0.1 * is + 0.05, "{lean} degrees, {x} along: {wide} for {is}");
            }
        }
    }

    /// The end of a tube is as wide as its wall from every edge of it, also where the way across ends right on a corner. (There the face
    /// beside was the nearer one, whose way in is the way back: to and fro without end, and the wall had no width.)
    #[test]
    fn a_tubes_end_is_as_wide_as_its_wall() {
        for (turned, long) in [(0.0, 30.0), (0.5, 30.0), (0.0, 900.0), (0.5, 900.0)] {
            // The outer corners lie across from the middles of the inner edges, or from their ends.
            let (n, r) = (12u32, [11.0, 13.0]);
            let at = |k: u32, out: usize, x: f64| { let a = std::f64::consts::TAU * (k as f64 + if out == 1 { turned } else { 0.0 }) / n as f64; [x, r[out] * a.dcos(), r[out] * a.dsin()] };
            let mut v = Vec::new();
            for x in [0.0, long] {
                for out in 0..2 {
                    v.extend((0..n).map(|k| at(k, out, x)));
                }
            }
            let (id, mut t) = (|k: u32, out: u32, far: u32| (2 * far + out) * n + k % n, Vec::new());
            let mut end = Vec::new();
            for k in 0..n {
                let mut four = |a: u32, b: u32, c: u32, d: u32| t.extend([[a, b, c], [a, c, d]]);
                four(id(k, 1, 0), id(k + 1, 1, 0), id(k + 1, 1, 1), id(k, 1, 1));
                four(id(k + 1, 0, 0), id(k, 0, 0), id(k, 0, 1), id(k + 1, 0, 1));
                four(id(k, 0, 1), id(k, 1, 1), id(k + 1, 1, 1), id(k + 1, 0, 1));
                let ring = [[id(k, 1, 0), id(k, 0, 0), id(k + 1, 0, 0)], [id(k, 1, 0), id(k + 1, 0, 0), id(k + 1, 1, 0)]];
                t.extend(ring);
                end.extend(ring);
            }
            let (own, held) = (TriIndex::new(&v, &t), TriIndex::new(&v, &end));
            for k in 0..n {
                for (out, sign) in [(0u32, 1.0), (1, -1.0)] {
                    let (a, b) = (v[id(k, out, 0) as usize], v[id(k + 1, out, 0) as usize]);
                    let mid = scale(add(a, b), 0.5);
                    let wide = goes_on_for(&own, &|p, _| held.distance(p) < 1e-3, mid, scale(unit([0.0, mid[1], mid[2]]), sign), f64::INFINITY);
                    assert!((1.4..2.6).contains(&wide), "edge {k} of {}, {long} long: {wide}", ["the bore", "the outside"][out as usize]);
                }
            }
        }
    }

    /// At the rim of a bore, a pull a little aslant: the way down beside the bore stays in the part.
    /// (It came out into the bore two thirds of a millimetre down, and a depth of plastic read 16% too
    /// high, or not, by where round the rim the mesh had a node.)
    #[test]
    fn the_way_in_beside_a_bore_stays_in_the_part() {
        let (top, bore) = ([0.0, 0.0, 1.0], unit([-0.06, -1.0, 0.0]));
        let mut aslant = 0;
        for tilt in [-0.3, -0.1, 0.0, 0.1, 0.3] {
            let pull = unit([1.0, 0.0, tilt]);
            let walls: Vec<Way> = fan([0.0; 3], &[top, bore], false, Some(pull)).into_iter().filter(|w| w.wall).collect();
            assert!(!walls.is_empty());
            for w in walls {
                assert!(dot3(w.to, top) < 1e-12 && dot3(w.to, bore) < 1e-12, "{tilt}: {:?} leaves the part", w.to);
                assert!(dot3(w.to, pull).abs() < 1e-12, "{tilt}: {:?} is not in the plane that breaks", w.to);
                aslant += (dot3(w.to, bore).abs() < 1e-12 && tilt != 0.0) as usize;
            }
        }
        assert!(aslant > 0, "none was turned back");
    }

    /// Beside a hole in a plate pressed flat, the wall is the plate, on every side of the hole alike. (It was
    /// the way out to the plate's side, 8 to 69 mm: up to 7 mm of the hole's edge did not count, more on one side
    /// than another, and a bracket came to 1.96 one way up and 2.20 the other, and is 1.82.)
    #[test]
    fn beside_a_hole_in_a_pressed_plate_the_wall_is_the_plate() {
        let (n, r, thick) = (24u32, 4.5, 10.0);
        let way = |k: u32| { let a = std::f64::consts::TAU * k as f64 / n as f64; [a.dcos(), a.dsin()] };
        // (The hole nearer one side than the other. Out along each way to where the plate ends.)
        let out = |w: [f64; 2]| ((if w[0] > 0.0 { 60.0 } else { 20.0 }) / w[0].abs().max(1e-9)).min(25.0 / w[1].abs().max(1e-9));
        let mut vertices = Vec::new();
        for z in [0.0, thick] {
            vertices.extend((0..n).map(|k| { let w = way(k); [r * w[0], r * w[1], z] }));
            vertices.extend((0..n).map(|k| { let w = way(k); [out(w) * w[0], out(w) * w[1], z] }));
        }
        let mut triangles = Vec::new();
        for k in 0..n {
            let (l, m) = (k, (k + 1) % n);
            let mut side = |a: u32, b: u32, c: u32, d: u32| triangles.extend([[a, b, c], [a, c, d]]);
            side(l, m, n + m, n + l);
            side(2 * n + l, 3 * n + l, 3 * n + m, 2 * n + m);
            side(l, 2 * n + l, 2 * n + m, m);
            side(n + l, n + m, 3 * n + m, 3 * n + l);
        }
        let plate = FeaProblem { vertices, triangles, material: fea::Elastic::isotropic(70_000.0, 0.3, 2700.0), supports: vec![], loads: vec![], options: Default::default() };
        let rim = |ring: bool| -> Vec<JointRim> {
            (0..n).map(|k| {
                let (a, b) = (plate.vertices[k as usize], plate.vertices[((k + 1) % n) as usize]);
                JointRim { a, b, glued: false, joined: [0.0, 0.0, -1.0], free: unit([-a[0] - b[0], -a[1] - b[1], 0.0]), ring, sag: 0.0, round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really: None }
            }).collect()
        };
        let walls = |ring: bool| -> Vec<f64> { let j = Judge::new(&plate, &rim(ring)); (0..j.lines.len()).filter(|&i| j.lines[i].kind == Kind::Joint).map(|i| j.wall(i)).collect() };
        let got = walls(true);
        assert!(got.len() == n as usize && got.iter().all(|w| (w - thick).abs() < 0.01), "{got:?}");
        // (And without it, what it was: all the way out, a different one on each side.)
        assert!(walls(false).iter().any(|w| *w > 5.0 * thick));
    }

    /// Where the face that is pressed ends, its spike reaches as far whether the edge is square or has a chamfer. (By the chamfer it
    /// ended after a tenth of it: the rim of a seat was told by the stress of its own edge.)
    #[test]
    fn a_chamfer_beside_what_presses_leaves_the_wall_as_thick() {
        // A block 40 wide, 20 high and 30 long, pressed on all of its top, up to a chamfer along one side of it.
        let reach = |chamfer: Option<(f64, f64)>, ring: bool| -> (f64, f64) {
            let (x, z) = chamfer.unwrap_or((0.0, 0.0));
            let mut outline = vec![[0.0, 0.0], [40.0, 0.0], [40.0, 20.0 - z], [40.0 - x, 20.0], [0.0, 20.0]];
            if chamfer.is_none() { outline.remove(2); }
            let n = outline.len() as u32;
            let vertices: Vec<P3> = [0.0, 30.0].iter().flat_map(|&y| outline.iter().map(move |p| [p[0], y, p[1]])).collect();
            let mut triangles: Vec<[u32; 3]> = (1..n - 1).flat_map(|k| [[0, k, k + 1], [n, n + k + 1, n + k]]).collect();
            triangles.extend((0..n).flat_map(|k| { let m = (k + 1) % n; [[k, n + k, n + m], [k, n + m, m]] }));
            let block = FeaProblem { vertices, triangles, material: fea::Elastic::isotropic(70_000.0, 0.3, 2700.0), supports: vec![], loads: vec![], options: Default::default() };
            let free = if chamfer.is_some() { unit([z, 0.0, x]) } else { [1.0, 0.0, 0.0] };
            let rim = JointRim { a: [40.0 - x, 0.0, 20.0], b: [40.0 - x, 30.0, 20.0], glued: false, joined: [0.0, 0.0, 1.0], free, ring, sag: 0.0, round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really: None };
            let judge = Judge::new(&block, &[rim]);
            let i = judge.lines.iter().position(|l| l.kind == Kind::Joint).expect("the rim");
            assert!(judge.lines[i].past.is_none());
            (judge.wall(i), judge.reach(i, REACH))
        };
        for ring in [false, true] {
            let (wall, square) = reach(None, ring);
            assert!((wall - if ring { 20.0 } else { 40.0 }).abs() < 0.01 && square > 4.0, "{wall} {square}");
            // (At 45 degrees, and leaning less and more.)
            for chamfer in [(0.5, 0.5), (0.8, 0.4), (2.0, 2.0), (0.4, 0.8), (0.3, 1.0)] {
                let (w, r) = reach(Some(chamfer), ring);
                assert!((w - wall).abs() <= 2.01 && (0.9..1.1).contains(&(r / square)), "{chamfer:?}: {w} of {wall}, {r} of {square}");
            }
        }
    }

    /// Beside the edge of a hole round a pin with play, as much is left out as beside one that lies on the pin: the edge stands off it by that play.
    #[test]
    fn what_presses_may_stand_off_by_its_play() {
        let (mut vertices, mut triangles): (Vec<P3>, Vec<[u32; 3]>) = (Vec::new(), Vec::new());
        vertices.extend([0.0, 20.0].iter().flat_map(|&z| [[0.0, 0.0], [60.0, 0.0], [60.0, 30.0], [0.0, 30.0]].map(|p| [p[0], p[1], z])));
        triangles.extend([[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7]]);
        triangles.extend((0..4u32).flat_map(|k| { let m = (k + 1) % 4; [[k, m, 4 + m], [k, 4 + m, 4 + k]] }));
        let block = FeaProblem { vertices, triangles, material: fea::Elastic::isotropic(210_000.0, 0.3, 7850.0), supports: vec![], loads: vec![], options: Default::default() };
        let left_out = |off: f64| {
            let z = 20.0 + off;
            let rim = JointRim { a: [30.0, 0.0, z], b: [30.0, 30.0, z], glued: false, joined: [0.0, 0.0, 1.0], free: [0.0, 0.0, 1.0], ring: false, sag: 0.0, round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really: None };
            let judge = Judge::new(&block, &[rim]);
            let i = judge.lines.iter().position(|l| l.kind == Kind::Joint).expect("the rim");
            judge.stretch(i, REACH)
        };
        let on = left_out(0.0);
        assert!(on > 2.0);
        for off in [0.1, 0.35, 0.8] {
            assert!((left_out(off) / on - 1.0).abs() < 0.05, "{off} off: {} for {on}", left_out(off));
        }
    }

    /// What is read off an edge comes to what the parabola through it has at the edge, each part of the
    /// stress by itself; of too few for a parabola, to what the straight line has; of two, to nothing.
    #[test]
    fn what_is_read_off_an_edge_is_carried_on_to_it() {
        let bent = |s: f64| -> [f64; 6] { std::array::from_fn(|c| (c as f64 + 1.0) * (2.0 - 0.7 * s + 0.2 * s * s)) };
        let nine: Vec<(f64, [f64; 6])> = (0..9).map(|j| 0.4 + 0.2 * j as f64).map(|s| (s, bent(s))).collect();
        let got = at_edge(&nine).expect("nine");
        (0..6).for_each(|c| assert!((got[c] - 2.0 * (c as f64 + 1.0)).abs() < 1e-9, "{got:?}"));
        let four: Vec<(f64, [f64; 6])> = nine[..4].iter().map(|r| (r.0, [3.0 - r.0; 6])).collect();
        assert!((at_edge(&four).expect("four")[0] - 3.0).abs() < 1e-9);
        assert!(at_edge(&nine[..2]).is_none());
        // (The three furthest say nothing of the edge.)
        assert!(at_edge(&nine[6..]).is_none());
        // Those lie on one curve; what is read past a hole does not.
        assert!(smooth(&nine));
        let past = [15.8, 23.8, 18.9, 13.6, 11.3, 9.5, 8.6, 8.2, 8.1];
        assert!(!smooth(&std::array::from_fn::<_, 9, _>(|j| (0.4 + 0.2 * j as f64, [past[j], 0.0, 0.0, 0.0, 0.0, 0.0]))));
    }
}
