//! Several parts at once: what each carries where they are pressed, glued and screwed together, and
//! whether the joints stay shut.
//!
//! ```text
//! let r: AssemblyResult = solve(&bodies, &joints, &bolts, &AssemblyOptions::default())?;
//! r.bodies[0]            // that part's own result, as a solve of it alone gives
//! r.joints[0].opened     // how far apart two faces come that lay on each other
//! r.bolts[0].tension     // what the screw pulls with
//! ```
//!
//! Each part has its own mesh; they need not match. A joint is sampled at three points of every
//! face on one side, each held against the face of the other part across from it by a stiff spring:
//! both ways when glued; only while it is pressed, and sideways only as far as friction goes, when
//! not. Which points press is found by solving again until all are on their side. A screw is a
//! rod between where its head sits and where its thread holds, tightened first; then the loads go
//! on.
//!
//! The parts' own stiffness is a [`System`] like any other, which preconditions the whole; the
//! joints are added on the side, one product at a time.

use crate::near::Near;
use crate::fea::{self, CurvedFacets, FeaError, FeaProblem, FeaResult, Model, Read, shape_values};
use crate::judge::{JointRim, Judge, outward};
use crate::multigrid::{Each, Elements, Kin, Link, System, upper_index, worth};
use crate::sparse::{CgOptions, CgReport};
use crate::tetmesh::{P3, SizeGrid, TriIndex, closest_on_tri, cross, norm, unit};
use ploceus_geom::math::Math;
use std::time::{Duration, Instant};

/// Two parts whose faces meet.
#[derive(Clone, Debug)]
pub struct Joint {
    pub parts: (usize, usize),
    pub glued: bool,
    /// Whether that is by a weld, and not by glue: what counts beside one has its own rule.
    pub welded: bool,
    /// What it slides at, of what presses it.
    pub friction: f64,
    /// Welded in the corner, and too wide to be one piece all through: `glued`, only along these beads are they
    /// held; not, only the rest of where they touch presses.
    pub seam: Option<std::sync::Arc<Seam>>,
}

/// The beads that hold two parts which lie on each other.
#[derive(Clone, Debug)]
pub struct Seam {
    pub beads: Vec<Held>,
}

/// A stretch of bead, and how far in from it the two are one piece.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    pub ends: [P3; 2],
    /// Along the faces, away from what they share.
    pub out: P3,
    /// Out of the first part's face there.
    pub up: P3,
    pub reach: f64,
    /// The faces go on touching past that.
    pub open: bool,
}

impl Seam {
    /// How much farther than a bead holds a place is off it: less than 0 where it is held.
    fn past(&self, p: P3) -> f64 {
        self.beads.iter().map(|b| closest_on_tri(p, b.ends[0], b.ends[1], b.ends[1])).zip(&self.beads).map(|(q, b)| norm(sub(p, q)) - b.reach).fold(f64::INFINITY, f64::min)
    }
    /// Where what is held ends and the faces go on touching: an edge of the joint, for the first part or the second.
    fn rims(&self, first: bool) -> impl Iterator<Item = JointRim> + '_ {
        self.beads.iter().filter(|b| b.open).map(move |b| {
            let n = if first { b.up } else { b.up.map(|x| -x) };
            let [s, e] = b.ends.map(|p| -> P3 { std::array::from_fn(|k| p[k] - b.reach * b.out[k]) });
            // (Out of what is held is in from the bead.)
            let (a, b) = if dot(cross(sub(e, s), n), b.out) < 0.0 { (s, e) } else { (e, s) };
            JointRim { a, b, glued: true, joined: n, free: n, ring: false, sag: 0.0, round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really: None }
        })
    }
}

/// A screw through one part into another.
#[derive(Clone, Debug)]
pub struct Bolt {
    pub name: String,
    /// Whose face its head sits on, and what its thread holds in.
    pub parts: (usize, usize),
    /// What it goes through between those two, with play: each part, and how far along the screw its middle is.
    pub through: Vec<(usize, f64)>,
    /// Where the head sits, and the way the screw goes in from there.
    pub head: P3,
    pub way: P3,
    /// Its size, mm.
    pub d: f64,
    /// How far it goes before its thread holds, and how far its thread goes in.
    pub free: f64,
    pub thread: f64,
    /// How wide what presses is, across: its head, its nut, or the washer under either.
    pub seats: [f64; 2],
    /// How wide the hole its thread holds in is, where that is wider than the screw: an insert's.
    pub bore: f64,
    /// It goes through both, and a nut `free` along it pulls on the second part's face there.
    pub nut: bool,
    /// What it is tightened to, N.
    pub preload: f64,
    /// Its material's modulus, MPa.
    pub e: f64,
    /// The friction in its thread.
    pub rubs: f64,
    /// Judged by what it holds, not by the stress round it: a coarse run needs no fine mesh there
    /// (a frame with dozens of wood screws).
    pub by_hold: bool,
}

impl Bolt {
    /// The parts it holds together, two by two.
    fn pairs(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        std::iter::once(self.parts).chain(self.through.iter().map(|t| (t.0, self.parts.1)))
    }
}

#[derive(Clone, Debug)]
pub struct AssemblyOptions {
    pub budget: Duration,
    /// Faces this near each other, mm, may come to touch.
    pub reach: f64,
    /// The most tetrahedra of all parts together.
    pub max_tets: usize,
    pub max_refinements: usize,
    /// All that is asked is what goes through the joints and the bolts, not how stressed the parts are:
    /// the meshes are made finer all over, until that no longer moves.
    pub forces: bool,
    /// Also how many times these loads buckle it all, exactly where that is under so many.
    pub enough: Option<f64>,
    /// The parts whose stress no one asks for: they need not settle (a bought pipe bent over the edge of its
    /// clamp has no finite stress there, and the clamp's own had long settled).
    pub aside: Vec<usize>,
    /// The joints of which it is asked how far they open, where nothing else is asked: once finer meshes
    /// no longer move that, it is done, whatever some stress in a part still does.
    pub gaps: Vec<(usize, usize)>,
}

impl Default for AssemblyOptions {
    fn default() -> Self {
        AssemblyOptions { budget: Duration::from_secs(86_400), reach: 0.5, max_tets: fea::MOST_TETS, max_refinements: 8, forces: false, enough: None, aside: Vec::new(), gaps: Vec::new() }
    }
}

/// A spot of a joint: where it is, how far apart the faces are there (under 0: pressed in), and what
/// they press with, MPa (under 0: glue that pulls).
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub at: P3,
    /// Out of the joint's second part. (Not of the one that is the second here: that is the coarser of the two, on each mesh anew.)
    n: P3,
    pub gap: f64,
    pub press: f64,
    /// How much of the face it stands for, mm2, and with what the second part pushes the first
    /// there, N.
    pub area: f64,
    pub push: P3,
    /// Whether it pressed, and what it gripped with of how firm it is: once the screws were tight, and
    /// in the end. A finer mesh begins with it.
    tight: (bool, f64),
    end: (bool, f64),
    /// And at the end of which steps of the loads it pressed, a bit each, where they went on in steps.
    steps: u32,
}

#[derive(Clone, Debug)]
pub struct JointResult {
    pub parts: (usize, usize),
    pub glued: bool,
    /// How much of the faces lies against each other, mm2, unloaded and loaded.
    pub area: (f64, f64),
    /// The furthest apart two faces come that lay on each other, mm, and where.
    pub opened: f64,
    pub opened_at: P3,
    /// How much a finer mesh changed that by, of itself, or what goes through the joints and screws.
    pub opened_otherwise: Option<f64>,
    /// What the parts press on each other with, and pull sideways, N.
    pub press: f64,
    pub shear: f64,
    /// Where it presses hardest, and with what, MPa.
    pub hardest: (f64, P3),
    /// Of glue: the most a patch of it is pulled apart and sheared with, MPa, and where.
    pub glue: f64,
    pub glue_at: P3,
    /// How much of what presses is about to slide or does.
    pub slides: f64,
    pub spots: Vec<Spot>,
}

#[derive(Clone, Debug)]
pub struct BoltResult {
    pub name: String,
    pub tension: f64,
    pub shear: f64,
}

/// The first way the parts buckle, held by each other as the loads press them together.
#[derive(Clone, Debug)]
pub struct Buckled {
    /// So many times these loads (infinite where nothing presses), and what a finer mesh changed that by.
    pub factor: f64,
    pub change: Option<f64>,
    /// It is only the least it can be.
    pub at_least: bool,
    /// As [`crate::buckling::ROUGH`]ly as this it says what the loads do to every part: looked for on no
    /// finer mesh, and `change` is that much.
    pub will_do: bool,
    /// How far each part goes then, of what goes furthest.
    pub goes: Vec<f64>,
    /// The most stress that adds in each part at half of that load, MPa.
    pub adds: Vec<f64>,
    /// And what it does to each.
    pub leans: Vec<crate::buckling::Leans>,
    /// The stress each part was judged by where this was looked for, MPa.
    pub under: Vec<f64>,
}

impl Buckled {
    /// Whether the parts that buckle are stressed about as they were then. (At the edge of a seat a coarse mesh had 1295 MPa for
    /// 150: that edge wrinkled by itself at 15 times the loads, and a block as wide as it is high was said to buckle.)
    fn still(&self, reads: &[Read]) -> bool {
        self.under.iter().zip(reads).zip(&self.goes).all(|((was, r), goes)| *goes <= STAYS || *was <= 1.5 * r.figures.vm.peak.value)
    }
}

#[derive(Clone, Debug)]
pub struct AssemblyResult {
    pub bodies: Vec<FeaResult>,
    pub joints: Vec<JointResult>,
    pub bolts: Vec<BoltResult>,
    /// Where that was asked and nothing comes loose; or why there is no figure.
    pub buckles: Option<Result<Buckled, String>>,
    /// Parts that nothing ends up holding: they come off, or were loose from the start.
    pub loose: Vec<usize>,
    /// How much of the push between parts was still changing sides when it stopped (0..1).
    pub unsettled: f64,
    pub rounds: usize,
    pub iterations: usize,
    /// How often the meshes were made finer, how far the figures moved the last time (of themselves),
    /// and whether they have settled.
    pub refinements: usize,
    pub change: Option<f64>,
    /// And those of each part by itself, with what the bolts take.
    pub moved: Vec<f64>,
    /// What the bolts take and the joints pass on alone.
    pub pulled: Option<f64>,
    pub settled: bool,
    /// Which parts have settled by themselves.
    pub sure: Vec<bool>,
    /// In how many steps the loads went on, if they did: something came to press from across a gap.
    stepped: Option<usize>,
    /// What rests on something outside, place by place, and whether it still lay on it in the end.
    rested: Vec<(P3, bool)>,
    pub time: Duration,
}

/// The most rounds it looks for which points press.
const ROUNDS: usize = 300;
/// How what did not in as many says so.
const NOT_SETTLED: &str = "it did not settle";
/// How often parts that did not settle on their first mesh are tried again on one with six times the elements.
const DENSER: usize = 2;

/// What holds every part a little, so that a loose one shows by how far it goes: this many times its own
/// stiffness and size. (A long steel rod is a million times less stiff sideways than a cube of it: at
/// 1e-7 that held it up better than its own foot did.)
const FAINT: f64 = 1e-11;
/// And what holds a part that touches nothing yet while it is found out which way it goes: on
/// [`FAINT`] alone it goes so far that nothing of the way is left in the digits. (The coarsest level of
/// [`crate::multigrid`] has seven of them: at 1e-6 its steps got nowhere.)
const CAUGHT: f64 = 1e-3;
/// How much of that where it hangs on a screw that goes through it, and lies on nothing: with all of it, half of what pulls
/// on such a plate was held by this.
const HANGS: f64 = 1e-4;
/// How much fainter that is for one that falls until it touches something: a hundred newtons moved a pin a
/// hundredth of a millimetre, a tenth of its play, and there it hung.
const FALLS: f64 = 1e-3;
/// The least that is left of how firm a point is held sideways once it slides: no more than what keeps the numbers
/// good. (At 1e-5 an arm on one screw was held by half as much again as friction gives, 3 mm round from where it was,
/// and its screw was said to hold it: what is held so grows with how far it slides.)
const SLIDES: f64 = 1e-9;
/// What is left of how firm a point is held the way it slides, of friction over how far it has slid: for the rest
/// it is rubbed as hard as friction gives however far it goes on. (With nothing left, what slides as a whole is
/// held by next to nothing in the solve, which then takes a thousand steps and gets nowhere; with all of it, it
/// goes farther each round only by as much as it is pushed with more than friction gives.)
const LEFT: f64 = 1e-3;
/// How much more than friction gives may still hold a joint, of what it gives.
const SHEDS: f64 = 0.015;
/// The least play a screw's shank is taken to have in its hole, mm: a reamed one has that. (With none the two meet as soon as
/// either moves, whichever way that is, and which way never settled.)
const FITS: f64 = 0.01;
/// Gone farther so many rounds on end, and by more than half of its size, it slides away.
const AWAY: usize = 8;
/// Caught so many times in a row and still nearing nothing, it comes off.
const MISSED: usize = 2;
/// Faces this near lie on each other: what two round faces made of flat facets are off by.
const ON: f64 = 0.05;
/// And this near where the surfaces themselves are known: a pin with a twentieth of a millimetre of play
/// bends that far before its hole takes anything.
const TOUCH: f64 = 1e-5;
/// Glue or a weld fills what is no wider than this, mm.
const GLUED: f64 = 0.3;
/// How far round a point of a joint what is carried there is taken over, of how wide the joint is.
const PATCH: f64 = 0.15;
/// Of glue no more than this, mm: what its data sheet says it takes is the mean over a lap of 12.5 mm (EN 1465, ASTM D1002),
/// this far to either side of its middle. More glue than that behind the edge of a joint helps little: laps of a brittle epoxy
/// 25 mm wide held 5.3, 6.8, 5.8 and 5.7 kN with 12.5, 25, 37.5 and 50 mm of it (Viana and others, 2019).
const SHEET: f64 = 6.25;
/// How far round a point the shear of glue is taken over, of how wide the joint is, up to that: all of a data sheet's lap,
/// 12.5 mm by 25. (A square twisted or bent over that much of it has given all through by then.)
const SHEARED: f64 = 0.354;

/// How much more one part's face pushes back the further another goes into it, of its own stiffness (MPa a
/// mm, a MPa), times how large the elements are there: as much as a twentieth of one more of the material
/// would. (Not by the millimetre: a joint of small parts was softer than they are, and pressed over three
/// times the width it does.)
const FIRM: f64 = 20.0;

#[inline]
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A point where one part's face lies across from another's.
struct Point {
    joint: usize,
    /// The nodes of both faces, with how each counts in how far the first is from the second.
    c: [(u32, f64); 12],
    /// Out of the second part.
    n: P3,
    gap: f64,
    area: f64,
    at: P3,
    k: f64,
    on: bool,
    /// Sideways, of `k`: less where it slides.
    grip: f64,
    /// Which way it slides along the face, where it does (none: it holds): there friction pulls it back with
    /// `most`, however much farther it goes that way, and `grip` holds it only across that. (Held by `grip`
    /// all round, as friction over how far it had slid, what slides as a whole went farther each round only by
    /// as much as it was pushed with more than friction gives: an arm at twice that needed a dozen rounds to
    /// come to the shank of its screw, and a bracket at a twentieth more some hundreds.)
    slides: P3,
    /// The most friction holds it by, N, as hard as it pressed when that was last looked at (0: not known,
    /// and `grip` is all there is to it).
    most: f64,
    /// How far along the second part the first had come when friction took hold of it here: it slides from
    /// there. (From where nothing was loaded, a pin that sank through its play into its hole was rubbed the
    /// one way on one side of where it lies and the other way on the other, as hard as friction goes, and what
    /// that pulled apart between them grew with every finer mesh.)
    met: P3,
    /// Whether friction holds it: it lay on from the start, or pressed when the step of the loads before
    /// this one was on. What comes to press in a step went its way before it touched, and is held from the
    /// next step on.
    held: bool,
    /// The steps of the loads it pressed at the end of, a bit each: [`Spot::steps`] of this mesh, and of the
    /// one before.
    steps: u32,
    stepped: Option<u32>,
    /// The facets of both parts it is on.
    of: [u32; 2],
    /// [`Spot::tight`] of this mesh (until it is tight, of the one before), and [`Spot::end`] of the one before.
    tight: (bool, f64),
    ends: Option<(bool, f64)>,
}

impl Point {
    /// Where on the second part it lies across from.
    fn across(&self) -> P3 {
        std::array::from_fn(|k| self.at[k] - self.gap * self.n[k])
    }

    /// How far the first has moved from the second.
    #[inline]
    fn apart(&self, u: &[f64]) -> P3 {
        let mut s = [0.0; 3];
        for &(v, c) in &self.c {
            (0..3).for_each(|k| s[k] += c * u[3 * v as usize + k]);
        }
        s
    }
    /// Its spring, both ways and sideways: where it slides, none along the way it does. (Sideways alone where it
    /// does not press and what friction gave there is kept: see [`by_the_last`].)
    #[inline]
    fn spring(&self) -> [f64; 9] {
        let (n, e) = (self.n, self.slides);
        let presses = if self.on { 1.0 } else { 0.0 };
        std::array::from_fn(|t| {
            let nn = n[t / 3] * n[t % 3];
            self.area * self.k * (presses * nn + self.grip * (if t % 4 == 0 { 1.0 } else { 0.0 } - nn - (1.0 - LEFT) * e[t / 3] * e[t % 3]))
        })
    }
    /// Whether it is in the solve: it presses, or what friction gave where it did is kept (`kept`: only where it
    /// is renewed with care).
    #[inline]
    fn rubs(&self, kept: bool) -> bool {
        self.on || kept && self.most > 0.0
    }
    /// How far it has slid along the face from where friction took hold of it, where the first is `s` from the second.
    #[inline]
    fn slid(&self, s: P3) -> P3 {
        let into = dot(s, self.n);
        std::array::from_fn(|k| s[k] - into * self.n[k] - self.met[k])
    }
}

/// How many points one thread takes at a time.
const FEW: usize = 4096;

/// After how many rounds it goes no farther than is of use each round, whatever slides.
const WANDERS: usize = 8;
/// And after how many it never does, however little is on the wrong side: from then on every round is known to end
/// lower, and by how much, which says whether what friction gives may be renewed at once. (That alone did not keep a pin
/// a degree askew in its hole from going from 4% on the wrong side to 10, 23 and 4 again for three hundred rounds:
/// something slid there, so it was looked for every round as it was, and each was downhill.)
const WANDERS_ON: usize = 24;
/// For how many rounds on end what friction gives is kept at the most: each solve leaves a little on the wrong
/// side, and where that is more than renewing would change it would never be renewed.
const KEPT: usize = 8;
/// How much of the way what friction gives is renewed for the rest of a step in which it had to be kept: half, as in
/// Krasnosel'skii's iteration (Uspekhi Mat. Nauk 10 (1955)), which closes in where all of the way each time goes
/// to and fro about where it would come to rest.
const EASES: f64 = 0.5;

/// How much of the way what friction gives is renewed where half of the way does not close in either: `left` is
/// what is left to renew at each point, `before` what was left the last time, `went` how much of the way it was
/// renewed then. Nothing to go by, none.
///
/// What friction gives goes by how hard each point presses, and how hard each presses by what friction gives.
/// Renewing the one from the other closes in only where the second answers the first by less than it was
/// changed, all of the way or half. A part hung on a pin askew answers by more: what rubs along the pin tips it,
/// tipped by a little it lies on other points, and each of them rubs as hard as the next however lightly it
/// presses, down to the few at the edge that slide. So from where renewing it after it was kept leaves no less
/// on the wrong side than the time before, to the end of the step (looked for from [`WANDERS_ON`] rounds on:
/// before that it may be renewed every round whatever that does, and what it leaves says nothing of half of the
/// way):
/// - What friction gives stays between renewals whether a point presses or not. That is Tresca's friction as
///   Hüeber, Stadler and Wohlmuth's algorithm 2 has it between its renewals, with one energy and one answer.
///   (Given only where it presses, each point that let go for a round came back with none: half of them did
///   after every renewal, and that was the six rounds.)
/// - It is renewed only once the points that press are nearer right than it is, or after [`KEPT`] rounds: no
///   longer in between because the energy allows it.
/// - How much of the way, by how what was left to renew changed over the last renewal: as much as would have
///   left the least, had it been that much then. That is Aitken's rule (Irons and Tuck, Int. J. Numer. Methods
///   Eng. 1 (1969); Küttler and Wall, Comput. Mech. 43 (2008), who use it where a fluid answers a wall by more
///   than the wall moved). All of the way where the last one changed nothing else; a seventh where each newton
///   it rubs with takes away six of what it rubs by.
/// - It is what friction gives where the point is that is renewed, not the most it could give: a spring well
///   within what it may hold by is not changed by half of what it may.
/// - Each solve is as fine as they come: what one renewal changed is told from the next only as far as the
///   solves between are right.
fn by_the_last(before: &[f64], went: f64, left: &[f64]) -> Option<f64> {
    let (mut along, mut changed) = (0.0, 0.0);
    for (b, l) in before.iter().zip(left) {
        along += b * (l - b);
        changed += (l - b) * (l - b);
    }
    (changed > 0.0 && -went * along / changed > 0.0).then(|| (-went * along / changed).min(1.0))
}
/// In how many like steps the loads go on where faces come to press that had a gap between them: what
/// touches in one step is held by friction from the next. (How far each spot came before it touched is no
/// sliding, and cannot be told from where it ends up: the least way that closes the gaps, and how the one
/// sinks on into the other, were each off by more than the hundred-thousandth of a millimetre friction lets
/// go at. On one mesh of a pinned fork two steps read 9% more at its most stressed spot than eight, four 1.2%.
/// But with elements small beside the strip a loose pin lies on, all that the second of five steps rubbed lay
/// on what the first had pressed, a ridge a fifth of a millimetre wide on a pin of 12: its skin read 123 MPa
/// as it lay and 138 turned a quarter in five steps, 122 and 131 in nine, 125 and 127 in seventeen. So many
/// from the mesh on after one shows a part is judged there, and else five: under bolts none is.)
const STEPS: usize = 5;
const STEPS_ON_A_STRIP: usize = 17;

/// How much of the loads is on at the end of a step. (The first only closes the play: how far a pin goes to
/// reach its hole is no rubbing, and next to no load.)
fn on_by(step: usize, steps: usize) -> f64 {
    if step == 0 { 1.0 / 64.0 } else { step as f64 / (steps - 1) as f64 }
}
/// So little of what presses on a joint may have come to press from across a gap, and the loads still go on
/// at once: as much as may be on the wrong side when a solve is taken as settled.
const FRESH: f64 = 1e-3;

/// How hard a place has to be pressed, of the hardest of its joint, to be taken to press already as the loads begin to go on.
const HARDEST: f64 = 0.5;

/// How much of the way from `was` to `to` leaves the least energy, all of it at the most, whether it is
/// downhill still at the end of that (nothing in the way to all of it, then), and how much lower the energy is
/// there: `to` is where the
/// parts would come to rest if the points that pressed at `was` went on to, and no others, if what slid there
/// were rubbed as hard whatever way it went on, and if no shank came to its hole. All the way
/// each time, a pin with a tenth of a millimetre of play went round the same four sets of points
/// without end; downhill all the time it cannot. `holds`: times the stiffness, with all of that in it as it
/// was solved; `stopping`: the shanks and holes that count; `friction`: how firm a point is held sideways
/// until it slides, of how firm it is pressed.
///
/// The energy is that of friction with what it gives held as it was at `was` (Tresca's, for which there is
/// one: Coulomb's own has none), so each round is a step of Newton's method on something that curves one
/// way only, and the least of it along the step is found by halving. What friction gives goes by how hard
/// it presses from one round to the next, or stays for some rounds where renewing it would undo more than a
/// round does (Hüeber, Stadler and Wohlmuth, SIAM J. Sci. Comput. 30 (2008), algorithm 2: the bound renewed
/// every step, or after as many as it takes). (`kept`: whether it stays where a point no longer presses, as
/// it does where it is renewed with care.)
#[allow(clippy::too_many_arguments)]
fn lowest_along(was: &[f64], to: &[f64], b: &[f64], points: &[Point], rods: &[Rod], by: f64, kept: bool, touching: &dyn Fn(&Point) -> bool, stopping: &dyn Fn(&Stop) -> bool, friction: &dyn Fn(&Point) -> f64, holds: &dyn Fn(&[f64], &mut [f64])) -> (f64, bool, f64) {
    let d: Vec<f64> = to.iter().zip(was).map(|(t, w)| t - w).collect();
    let mut y = vec![0.0; d.len()];
    let sum = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    holds(&d, &mut y);
    let mut bends = sum(&d, &y);
    holds(was, &mut y);
    let mut slope = sum(&d, &y) - sum(&d, b);
    // The points that may touch: how stiff, how far apart, and how much farther all the way.
    let mut each: Vec<(f64, f64, f64)> = Vec::new();
    // Those friction holds: how stiff sideways and by how much at the most, how far it had slid, and how much
    // farther all the way.
    let mut rubbed: Vec<(f64, f64, P3, P3)> = Vec::new();
    let apart = crate::pool::runs(points.len(), FEW, |i| (points[i].apart(was), points[i].apart(&d)));
    for (p, (at, on)) in points.iter().zip(apart).filter(|p| touching(p.0)) {
        let (k, gap, more) = (by * p.k * p.area, p.gap + dot(at, p.n), dot(on, p.n));
        if p.on {
            bends -= k * more * more;
            slope -= k * gap * more;
        }
        each.push((k, gap, more));
        // (As it was solved out, and as it is in. Where what friction gives is not known it stays as solved.)
        if p.rubs(kept) && p.most > 0.0 {
            let (slid, farther): (P3, P3) = (p.slid(at), std::array::from_fn(|a| on[a] - more * p.n[a]));
            let (along, e) = (dot(farther, p.slides), dot(slid, p.slides));
            bends -= k * p.grip * (dot(farther, farther) - (1.0 - LEFT) * along * along);
            slope -= k * p.grip * (dot(slid, farther) - (1.0 - LEFT) * e * along) + by * (1.0 - LEFT) * p.most * along;
            rubbed.push((k * friction(p), by * p.most, slid, farther));
        }
    }
    // The shanks and their holes: how stiff, how far the hole had slipped, and how much farther all the
    // way; and the way they met, if they had. The threads that turn: how stiff, at what they give, how far
    // turned, and how much farther.
    let mut stops: Vec<(f64, f64, P3, P3, Option<P3>)> = Vec::new();
    let mut twists: Vec<(f64, f64, f64, f64)> = Vec::new();
    for r in rods {
        for s in r.stops.iter().filter(|s| stopping(s)) {
            let (at, on) = (s.slipped(was), s.slipped(&d));
            if let Some((e, _)) = &s.met {
                let (gap, more) = (dot(at, *e) - s.play, dot(on, *e));
                bends -= s.k * more * more;
                slope -= s.k * gap * more;
            }
            stops.push((s.k, s.play, at, on, s.met.as_ref().map(|m| m.0)));
        }
        if let Some(w) = r.twist.as_ref().filter(|w| w.holds.is_finite()) {
            let (at, on) = (dot(shift(&w.nodes, was), w.to), dot(shift(&w.nodes, &d), w.to));
            bends -= w.stiff * w.left() * on * on;
            slope -= (w.stiff * w.left() * at + (1.0 - LEFT) * w.holds * w.slips) * on;
            twists.push((w.stiff, w.holds, at, on));
        }
    }
    let up = |x: f64| {
        let pressed: f64 = each.iter().map(|&(k, gap, more)| k * (gap + x * more).min(0.0) * more).sum();
        // (Found on all threads, and added up one after the other, so that what comes out is the same on any number of them.)
        let rubs: f64 = crate::pool::runs(rubbed.len(), FEW, |i| {
            let (k, most, slid, farther) = rubbed[i];
            let s: P3 = std::array::from_fn(|a| slid[a] + x * farther[a]);
            let far = norm(s);
            if far > 0.0 { (k * far).min(most) * dot(s, farther) / far } else { 0.0 }
        }).iter().sum();
        let met: f64 = stops.iter().map(|&(k, play, at, on, e)| {
            let s: P3 = std::array::from_fn(|a| at[a] + x * on[a]);
            match e {
                Some(e) => k * (dot(s, e) - play).max(0.0) * dot(on, e),
                None => { let far = norm(s); if far > play { k * (far - play) * dot(s, on) / far } else { 0.0 } }
            }
        }).sum();
        let turned: f64 = twists.iter().map(|&(k, most, at, on)| (k * (at + x * on)).clamp(-most, most) * on).sum();
        slope + x * bends + pressed + rubs + met + turned
    };
    // How much lower the energy is `x` of the way: what `up` is the slope of.
    let fell = |x: f64| {
        let sq = |a: f64| a * a;
        let rub = |k: f64, most: f64, far: f64| if k * far <= most { 0.5 * k * far * far } else { most * far - 0.5 * most * most / k };
        let pressed: f64 = each.iter().map(|&(k, gap, more)| 0.5 * k * (sq((gap + x * more).min(0.0)) - sq(gap.min(0.0)))).sum();
        let rubs: f64 = rubbed.iter().map(|&(k, most, slid, farther)| rub(k, most, norm(std::array::from_fn(|a| slid[a] + x * farther[a]))) - rub(k, most, norm(slid))).sum();
        let met: f64 = stops.iter().map(|&(k, play, at, on, e)| {
            let deep = |s: P3| match e { Some(e) => (dot(s, e) - play).max(0.0), None => (norm(s) - play).max(0.0) };
            0.5 * k * (sq(deep(std::array::from_fn(|a| at[a] + x * on[a]))) - sq(deep(at)))
        }).sum();
        let turned: f64 = twists.iter().map(|&(k, most, at, on)| rub(k, most, (at + x * on).abs()) - rub(k, most, at.abs())).sum();
        -(x * slope + 0.5 * x * x * bends + pressed + rubs + met + turned)
    };
    // (Not downhill from the start: the springs were not set by where it was. Then all the way, as ever.)
    if up(0.0) >= 0.0 {
        return (1.0, false, fell(1.0));
    }
    if up(1.0) <= 0.0 {
        return (1.0, true, fell(1.0));
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let x = 0.5 * (lo + hi);
        if up(x) > 0.0 { hi = x } else { lo = x }
    }
    (hi, false, fell(hi))
}

/// A screw's hold on both parts: how far its thread moves from its head.
struct Rod {
    nodes: Vec<(u32, f64)>,
    way: P3,
    along: f64,
    across: f64,
    /// Where its shank bends as a beam does, held at both ends: the same at two places along it, each
    /// `side` stiff sideways. (Both ends are pushed at the same place there, so nothing is turned by it,
    /// and two places have a beam's own stiffness against being bent as well.)
    sides: Vec<Vec<(u32, f64)>>,
    side: f64,
    /// What its shank holds by when one end is turned about it beside the other: how much further one side of it
    /// goes than the side across, and which way that is. Without it a head went round with a part that turned about
    /// its screws, and gripped that by a twentieth less than it does.
    twist: Option<Twist>,
    /// The holes it goes through with play: where one slips that far it meets the shank.
    stops: Vec<Stop>,
    /// What its thread pushes the hole apart with, of what it pulls with: each node, and which way.
    leans: Vec<(u32, P3)>,
    /// How far it was stretched when it was tightened, and what it pulled with.
    from: f64,
    pull: f64,
}

/// A shank turned about itself, `stiff` (N/mm) until its thread turns in its hole: that takes `most` of what it pulls
/// with, by the friction there. `gives`: the share of its stiffness it has left past that, as what it holds by over
/// how far it was turned.
struct Twist {
    nodes: Vec<(u32, f64)>,
    to: P3,
    stiff: f64,
    most: f64,
    gives: f64,
    /// Which way its thread turns in its hole (1 or -1; 0: it holds), and what that took when it was last looked at,
    /// N (not known before it was): turned farther that way it holds by no more, as a point of a joint that slides.
    slips: f64,
    holds: f64,
}

impl Twist {
    fn push(&self, u: &[f64]) -> f64 {
        self.stiff * self.gives * dot(shift(&self.nodes, u), self.to)
    }
    /// The share of its stiffness that is solved with.
    fn left(&self) -> f64 {
        if self.slips == 0.0 { 1.0 } else { LEFT * self.gives }
    }
    /// How much of what it pushes with was right, and wrong, where its screw pulls with `pull`.
    fn turns(&mut self, u: &[f64], pull: f64) -> (f64, f64) {
        let turned = self.stiff * dot(shift(&self.nodes, u), self.to);
        let had = if self.slips == 0.0 { turned } else { self.left() * turned + (1.0 - LEFT) * self.holds * self.slips };
        let (all, most) = (turned.abs(), self.most * pull.max(0.0));
        let has = turned.clamp(-most, most);
        self.gives = (most / all.max(1e-300)).clamp(SLIDES, 1.0);
        (self.slips, self.holds) = (if all > most { turned.signum() } else { 0.0 }, most);
        (has.abs().min(had.abs()), (has - had).abs())
    }
}

/// What it takes to turn a screw back in its thread, by what it pulls with (N mm a N): its coarse thread's slope
/// helps, the friction on its 60 degree flanks holds (Shigley, eq. 8-2 with the flank's angle).
fn turns_back(d: f64, friction: f64) -> f64 {
    const SEC: f64 = 1.154_700_538_379_251_5;
    let (mid, pitch, pi) = (0.9 * d, 0.16 * d, std::f64::consts::PI);
    (0.5 * mid * (pi * friction * mid * SEC - pitch) / (pi * mid + friction * pitch * SEC)).max(0.0)
}

impl Rod {
    fn apart(&self, u: &[f64]) -> P3 {
        shift(&self.nodes, u)
    }
    /// What holds it, `loaded` or while it is tightened: how far that is stretched and how stiff it is.
    fn links(&self, loaded: bool) -> impl Iterator<Item = Link> {
        let spring = |along: f64, across: f64| {
            std::array::from_fn(|t| {
                let nn = self.way[t / 3] * self.way[t % 3];
                along * nn + across * (if t % 4 == 0 { 1.0 } else { 0.0 } - nn)
            })
        };
        let own = Link { nodes: self.nodes.clone(), spring: spring(if loaded { self.along } else { 0.0 }, self.across) };
        let met = self.stops.iter().filter_map(|s| s.met.as_ref().map(|(e, n)| Link { nodes: n.clone(), spring: std::array::from_fn(|t| s.k * e[t / 3] * e[t % 3]) }));
        let met = met.chain(self.stops.iter().flat_map(|s| &s.swings).map(|(n, b, k)| Link { nodes: n.clone(), spring: std::array::from_fn(|t| k * b[t / 3] * b[t % 3]) }));
        let twist = self.twist.iter().map(|w| Link { nodes: w.nodes.clone(), spring: std::array::from_fn(|t| w.stiff * w.left() * w.to[t / 3] * w.to[t % 3]) });
        std::iter::once(own).chain(twist).chain(self.sides.iter().map(move |n| Link { nodes: n.clone(), spring: spring(0.0, self.side) })).chain(met)
    }
    fn tension(&self, u: &[f64]) -> f64 {
        self.pull + self.along * (dot(self.apart(u), self.way) - self.from)
    }
    /// How it is pushed sideways, and by which nodes.
    fn sideways(&self, u: &[f64]) -> Vec<(&[(u32, f64)], P3)> {
        let of = |nodes: &[(u32, f64)], k: f64| {
            let s = shift(nodes, u);
            let along = dot(s, self.way);
            std::array::from_fn(|a| k * (s[a] - along * self.way[a]))
        };
        std::iter::once((&self.nodes[..], of(&self.nodes, self.across))).chain(self.sides.iter().map(|n| (&n[..], of(n, self.side)))).collect()
    }
    /// How hard it is pushed sideways in all: by its head, and by a hole that has come to it.
    fn sheared(&self, u: &[f64]) -> f64 {
        let head = self.sideways(u).into_iter().fold([0.0; 3], |t: P3, f| std::array::from_fn(|k| t[k] + f.1[k]));
        // (Cut across after each of them in turn, from the head on: two plates pulled the same way add up, and one
        // pulled out from between two others is held by a cut on either side.)
        let met = || self.stops.iter().filter_map(|s| s.met.as_ref().map(|m| (s, m.0, s.push(u))));
        let head: P3 = met().fold(head, |t, (s, e, f)| std::array::from_fn(|k| t[k] + s.by_head * f * e[k]));
        let met = met().filter(|m| !m.0.ends).map(|m| (m.1, m.2));
        met.fold((head, norm(head)), |(t, most), (e, f)| { let t: P3 = std::array::from_fn(|k| t[k] - f * e[k]); (t, most.max(norm(t))) }).1
    }
    /// Every node that may have a share in it.
    fn all(&self) -> Vec<u32> {
        let stops = self.stops.iter().flat_map(|s| s.wall.iter().map(|w| w.0).chain(s.shank.iter().map(|w| w.0)));
        let mut all: Vec<u32> = self.nodes.iter().map(|n| n.0).chain(stops).collect();
        all.sort_unstable();
        all.dedup();
        all
    }
    /// What it does to the nodes it holds.
    fn pushes(&self, u: &[f64]) -> Vec<(&[(u32, f64)], P3)> {
        let mut out: Vec<_> = self.sideways(u).into_iter().map(|(n, f)| (n, f.map(|x| -x))).collect();
        let t = self.tension(u);
        (0..3).for_each(|a| out[0].1[a] -= t * self.way[a]);
        out.extend(self.twist.iter().map(|w| { let f = w.push(u); (&w.nodes[..], w.to.map(|x| -f * x)) }));
        out.extend(self.stops.iter().filter_map(|s| s.met.as_ref().map(|(e, n)| { let f = s.push(u); (&n[..], e.map(|x| -f * x)) })));
        out.extend(self.stops.iter().flat_map(|s| &s.swings).map(|(n, b, k)| { let f = k * dot(shift(n, u), *b); (&n[..], b.map(|x| -f * x)) }));
        out
    }
}

/// A hole a screw's shank goes through with play all round: what slips by more than friction holds stops
/// there, and is not loose.
struct Stop {
    /// Its wall: each node, how much of it that stands for, and which way it faces.
    wall: Vec<(u32, f64, P3)>,
    /// The shank there, by what holds its end.
    shank: Vec<(u32, f64)>,
    /// How much of what pushes on the shank there its head's end takes.
    by_head: f64,
    play: f64,
    k: f64,
    way: P3,
    /// Of the part its nut pulls on: nothing of the screw that is past it counts.
    ends: bool,
    /// Of what the screw only goes through, where nothing else of the screw holds it: see [`Stop::hangs`].
    between: bool,
    /// What holds it there beside that: by which nodes, the way, and how firmly, N/mm.
    swings: Vec<(Vec<(u32, f64)>, P3, f64)>,
    /// Once they meet: which way the part went, and what pushes on what.
    met: Option<(P3, Vec<(u32, f64)>)>,
}

impl Stop {
    /// The side of the wall that comes to the shank as the part goes along `e`, against the shank.
    fn against(&self, e: P3) -> Option<Vec<(u32, f64)>> {
        // (What hangs on it is pushed on straight through the middle of its hole: an uneven mesh turned it about the shank.)
        let (b, mut lean) = (cross(self.way, e), 0.0);
        if self.between {
            let (one, two) = self.wall.iter().map(|w| (w.1 * dot(w.2, e).max(0.0), dot(w.2, b))).fold((0.0, 0.0), |t, (a, y)| (t.0 + a * y, t.1 + a * y * y));
            lean = if two > 0.0 { -one / two } else { 0.0 };
        }
        let facing: Vec<(u32, f64)> = self.wall.iter().map(|w| (w.0, w.1 * dot(w.2, e).max(0.0) * (1.0 + lean * dot(w.2, b)))).filter(|w| w.1 > 0.0).collect();
        let all: f64 = facing.iter().map(|w| w.1).sum();
        (all > 0.1 * self.wall.iter().map(|w| w.1).sum::<f64>()).then(|| facing.iter().map(|w| (w.0, w.1 / all)).chain(self.shank.iter().map(|w| (w.0, -w.1))).collect())
    }
    /// How far it went sideways of the shank: where they meet, if they do.
    fn slipped(&self, u: &[f64]) -> P3 {
        self.met.as_ref().map_or_else(|| self.went(u), |(_, nodes)| self.sideways(shift(nodes, u)))
    }
    /// How far the middle of the hole went sideways of the shank's: a round one in a round one meets it that
    /// way. (The side they meet at goes along it too as the part turns, and comes no nearer by that: which
    /// way they meet, read there, turned them past each other and back for ever.)
    fn went(&self, u: &[f64]) -> P3 {
        let all: f64 = self.wall.iter().map(|w| w.1).sum();
        let mid = self.wall.iter().fold([0.0; 3], |t: P3, w| std::array::from_fn(|k| t[k] + w.1 / all * u[3 * w.0 as usize + k]));
        self.sideways(sub(mid, shift(&self.shank, u)))
    }
    fn sideways(&self, s: P3) -> P3 {
        let along = dot(s, self.way);
        std::array::from_fn(|k| s[k] - along * self.way[k])
    }
    /// What pushes them apart, N.
    fn push(&self, u: &[f64]) -> f64 {
        self.met.as_ref().map_or(0.0, |(e, _)| self.k * (dot(self.slipped(u), *e) - self.play))
    }
    /// A round hole that hangs on a round shank swings back under it, by what it hangs with over how far it has play, and
    /// what rubs there keeps it from turning about it. (A plate was held one way alone, and slid off past its screw.) Aimed
    /// straight at where the two meet in the end, the first holds nothing. `least`: as it begins to touch it hangs with nothing yet.
    fn hangs(&mut self, u: &[f64], least: f64) {
        let Some((e, _)) = self.met.as_ref().filter(|_| self.between) else {
            self.swings.clear();
            return;
        };
        let (e, b) = (*e, cross(self.way, *e));
        let by = self.push(u).max(least) / norm(self.went(u)).max(self.play).max(0.05);
        if self.swings.first().is_some_and(|(_, was, k)| dot(*was, b) > 1.0 - 1e-9 && (by - k).abs() <= 0.1 * k) {
            return;
        }
        let all: f64 = self.wall.iter().map(|w| w.1).sum();
        let round: f64 = self.wall.iter().map(|w| w.1 * dot(w.2, b).abs()).sum();
        let middle = self.wall.iter().map(|w| (w.0, w.1 / all)).chain(self.shank.iter().map(|w| (w.0, -w.1))).collect();
        let sides = self.wall.iter().map(|w| (w.0, w.1 * dot(w.2, b) / round)).collect();
        self.swings = vec![(middle, b, by), (sides, e, 0.1 * by)];
    }
    /// Whether they meet, by how it went: and how much of what it pushes with was right, and wrong.
    /// Unless `settled`, one that has met stays as it is.
    fn meets(&mut self, u: &[f64], settled: bool) -> (f64, f64) {
        let s = self.went(u);
        let far = norm(s);
        let e = s.map(|x| x / far.max(1e-300));
        match &self.met {
            Some((was, _)) if self.push(u) > 0.0 => {
                let push = self.push(u);
                // (It may turn as it goes on: that much of the push was wrong.)
                let off = norm(sub(e, *was));
                if off > 0.05 && settled {
                    self.met = self.against(e).map(|n| (e, n));
                }
                (push, if off > 0.05 { push * off } else { 0.0 })
            }
            Some(_) => {
                let wrong = self.push(u).abs();
                if settled {
                    self.met = None;
                }
                (0.0, wrong)
            }
            None if far > 0.5 * self.play => {
                // (By the same side that then says whether they still do.)
                self.met = self.against(e).map(|n| (e, n));
                let push = self.push(u);
                if push <= 0.0 {
                    self.met = None;
                }
                (0.0, push.max(0.0))
            }
            None => (0.0, 0.0),
        }
    }
}

/// How far what `nodes` have a share in goes.
fn shift(nodes: &[(u32, f64)], u: &[f64]) -> P3 {
    let mut s = [0.0; 3];
    for &(v, c) in nodes {
        (0..3).for_each(|k| s[k] += c * u[3 * v as usize + k]);
    }
    s
}

/// The shares of `nodes` with which they take a push at `p`, which need not be among them, as one piece
/// does: the same in all, and more to one side as it turns them. None where they lie in one plane.
fn carried(nodes: &[(u32, f64)], at: impl Fn(u32) -> P3, p: P3) -> Option<Vec<(u32, f64)>> {
    let mid = nodes.iter().fold([0.0; 3], |t: P3, &(v, w)| { let x = at(v); std::array::from_fn(|k| t[k] + w * x[k]) });
    let mut m = [0.0; 9];
    for &(v, w) in nodes {
        let x = sub(at(v), mid);
        (0..9).for_each(|t| m[t] += w * x[t / 3] * x[t % 3]);
    }
    let [a, b, c] = [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]];
    let size = (m[0] + m[4] + m[8]) / 3.0;
    let det = dot(a, cross(b, c));
    if det < 1e-6 * size * size * size {
        return None;
    }
    // (It is the same across its diagonal.)
    let by = { let d = sub(p, mid); let inv = [cross(b, c), cross(c, a), cross(a, b)]; std::array::from_fn(|k| dot(inv[k], d) / det) };
    Some(nodes.iter().map(|&(v, w)| (v, w * (1.0 + dot(by, sub(at(v), mid))))).collect())
}

#[inline]
fn times(m: &[f64; 9], x: P3) -> P3 {
    std::array::from_fn(|r| m[3 * r] * x[0] + m[3 * r + 1] * x[1] + m[3 * r + 2] * x[2])
}

/// Where the points of `p` lie on a triangle, by its corners.
fn within(p: P3, t: [P3; 3]) -> P3 {
    let (a, b, c) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(p, t[0]));
    let (aa, ab, bb, ca, cb) = (dot(a, a), dot(a, b), dot(b, b), dot(c, a), dot(c, b));
    let d = aa * bb - ab * ab;
    let (v, w) = ((bb * ca - ab * cb) / d, (aa * cb - ab * ca) / d);
    [1.0 - v - w, v, w]
}

/// The middles of the sixteen like parts of a triangle.
const PARTS16: [P3; 16] = {
    let mut out = [[0.0; 3]; 16];
    let (mut n, mut i) = (0, 0);
    while i < 4 {
        let mut j = 0;
        while i + j < 4 {
            let mut down = 0;
            while down < 2 {
                if i + j + down < 4 {
                    let by = (1 + down) as f64 / 3.0;
                    let (a, b) = ((i as f64 + by) / 4.0, (j as f64 + by) / 4.0);
                    out[n] = [a, b, 1.0 - a - b];
                    n += 1;
                }
                down += 1;
            }
            j += 1;
        }
        i += 1;
    }
    out
};

fn face_shapes([a, b, c]: P3) -> [f64; 6] {
    // (A tetrahedron's on its side: the fourth corner counts nothing.)
    let n = shape_values([a, b, c, 0.0]);
    [n[0], n[1], n[2], n[4], n[5], n[6]]
}

/// Where `b` lies over the triangle `t`, seen along its normal: the corners of that in order, each by its
/// shares of the corners of `t`.
fn overlap(t: &[P3; 3], normal: P3, b: &[P3; 3]) -> Vec<P3> {
    // Where the corners of `b` are, by the same shares (which go on past the edges of `t`).
    let flat = b.map(|p| {
        let off = dot(sub(p, t[0]), normal);
        within(std::array::from_fn(|k| p[k] - off * normal[k]), *t)
    });
    let side = |p: P3, q: P3, x: P3| (q[1] - p[1]) * (x[2] - p[2]) - (q[2] - p[2]) * (x[1] - p[1]);
    let round = side(flat[0], flat[1], flat[2]).signum();
    let mut piece = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for i in 0..3 {
        let (p, q) = (flat[i], flat[(i + 1) % 3]);
        let mut kept = Vec::with_capacity(piece.len() + 1);
        for (j, &x) in piece.iter().enumerate() {
            let y = piece[(j + 1) % piece.len()];
            let (dx, dy) = (round * side(p, q, x), round * side(p, q, y));
            if dx >= 0.0 {
                kept.push(x);
            }
            if (dx >= 0.0) != (dy >= 0.0) {
                let s = dx / (dx - dy);
                kept.push(std::array::from_fn(|k| x[k] + s * (y[k] - x[k])));
            }
        }
        piece = kept;
    }
    piece
}

/// Where faces of `a` lie across from faces of `b`.
#[allow(clippy::too_many_arguments)]
fn across(joint: usize, a: &Model, b: &Model, from: (u32, u32), k: f64, reach: f64, seam: Option<(&Seam, bool)>, deadline: Instant) -> Result<Vec<Point>, ()> {
    let corners = |m: &Model, f: &fea::Face6| -> [P3; 3] { std::array::from_fn(|i| m.mesh.nodes[f.v[i] as usize]) };
    let boxed = |t: &[P3; 3]| -> (P3, P3) { (std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)), std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max))) };
    let (alo, ahi) = fea::bbox(&a.mesh.nodes);
    let others: Vec<([P3; 3], P3, P3, P3, usize)> = b
        .mesh
        .boundary
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let t = corners(b, f);
            let (lo, hi) = boxed(&t);
            (0..3).all(|k| hi[k] >= alo[k] - reach && lo[k] <= ahi[k] + reach).then(|| (t, fea::face_area_normal(f, &b.mesh.nodes).1, lo, hi, i))
        })
        .collect();
    if others.is_empty() {
        return Ok(Vec::new());
    }
    // A grid of them.
    let size = others.iter().map(|o| (0..3).map(|k| o.3[k] - o.2[k]).fold(0.0, f64::max)).sum::<f64>() / others.len() as f64;
    let cell = (size + reach).max(1e-6);
    let key = |p: P3| p.map(|x| (x / cell).floor() as i64);
    let mut grid: std::collections::HashMap<[i64; 3], Vec<u32>> = Default::default();
    for (i, o) in others.iter().enumerate() {
        let (lo, hi) = (key(o.2.map(|x| x - reach)), key(o.3.map(|x| x + reach)));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    grid.entry([x, y, z]).or_default().push(i as u32);
                }
            }
        }
    }
    let inside = TriIndex::new(&b.mesh.nodes, &b.mesh.boundary.iter().map(|f| [f.v[0], f.v[1], f.v[2]]).collect::<Vec<_>>());
    let found = crate::pool::runs(a.mesh.boundary.len(), 32, |fi| {
        let f = &a.mesh.boundary[fi];
        let (area, normal, _) = fea::face_area_normal(f, &a.mesh.nodes);
        let t = corners(a, f);
        let mut out = Vec::new();
        if Instant::now() > deadline {
            return out;
        }
        let across_from = |p: P3| {
            let mut near: Option<(f64, usize, P3)> = None;
            for &i in grid.get(&key(p)).into_iter().flatten() {
                let o = &others[i as usize];
                if dot(o.1, normal) > -0.7 {
                    continue;
                }
                let q = closest_on_tri(p, o.0[0], o.0[1], o.0[2]);
                let d = norm(sub(p, q));
                if near.is_none_or(|n| d < n.0) {
                    near = Some((d, i as usize, q));
                }
            }
            near
        };
        // Each two faces are taken where they lie over each other, and there exactly. (By spots of the one
        // alone, whatever each lay across from, an even pressure came through a fifth uneven, other than so
        // on every mesh.)
        let place = |l: P3| -> P3 { std::array::from_fn(|k| (0..3).map(|i| l[i] * t[i][k]).sum()) };
        let (blo, bhi) = boxed(&t);
        let mut over = std::collections::BTreeSet::new();
        let (lo, hi) = (key(blo), key(bhi));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    over.extend(grid.get(&[x, y, z]).into_iter().flatten().copied());
                }
            }
        }
        for i in over {
            let o = &others[i as usize];
            let lean = dot(o.1, normal);
            if lean > -0.7 || (0..3).any(|k| o.2[k] > bhi[k] + reach || o.3[k] < blo[k] - reach) {
                continue;
            }
            let piece = overlap(&t, normal, &o.0);
            // (Where a bead's hold ends in one of them, it is cut up until it does not.)
            let mut pieces: Vec<([P3; 3], usize)> = (2..piece.len()).map(|j| ([piece[0], piece[j - 1], piece[j]], 0)).collect();
            while let Some((tri, cuts)) = pieces.pop() {
                if let Some((s, held)) = seam {
                    let mid = place(std::array::from_fn(|k| tri.iter().map(|c| c[k] / 3.0).sum()));
                    let far = tri.iter().map(|c| norm(sub(place(*c), mid))).fold(0.0, f64::max);
                    let past = s.past(mid);
                    if past.abs() < far && cuts < 2 {
                        let half = |i: usize, j: usize| -> P3 { std::array::from_fn(|k| 0.5 * (tri[i][k] + tri[j][k])) };
                        let (x, y, z) = (half(0, 1), half(1, 2), half(2, 0));
                        pieces.extend([[tri[0], x, z], [x, tri[1], y], [z, y, tri[2]], [x, y, z]].map(|t| (t, cuts + 1)));
                        continue;
                    }
                    if (past <= 0.0) != held {
                        continue;
                    }
                }
                let [u, v] = [1, 2].map(|k| sub(tri[k], tri[0]));
                // (Of the whole face: by two of its three shares, which are flat over it.)
                let part = (u[0] * v[1] - u[1] * v[0]).abs();
                if part < 1e-9 {
                    continue;
                }
                for w in [[4.0, 1.0, 1.0], [1.0, 4.0, 1.0], [1.0, 1.0, 4.0]] {
                    let l: P3 = std::array::from_fn(|k| (0..3).map(|i| w[i] / 6.0 * tri[i][k]).sum());
                    let p = place(l);
                    // Straight across, on the other's plane.
                    let far = dot(sub(o.0[0], p), o.1) / lean;
                    if far.abs() > reach {
                        continue;
                    }
                    let q: P3 = std::array::from_fn(|k| p[k] + far * normal[k]);
                    // (Not through another face that is nearer.)
                    if across_from(p).is_some_and(|n| n.1 != i as usize && n.0 < 0.5 * far.abs() - 1e-6) {
                        continue;
                    }
                    let gap = dot(sub(p, q), o.1);
                    // (Nor right through the other part, from its far side: a ring no thicker than `reach`,
                    // whose hole is a hair narrower than the shaft in it.)
                    let behind = |t: u32| if dot(inside.normals[t as usize], o.1) < -0.7 { 0.0 } else { 1e3 };
                    if gap < -1e-3 && inside.nearest_by(p, behind).2 < 0.5 * far.abs() {
                        continue;
                    }
                    let (own, other) = (face_shapes(l), face_shapes(within(q, o.0)));
                    let g = &b.mesh.boundary[o.4];
                    let c = std::array::from_fn(|k| if k < 6 { (from.0 + f.v[k], own[k]) } else { (from.1 + g.v[k - 6], -other[k - 6]) });
                    out.push(Point { joint, c, n: o.1, gap: if gap.abs() <= 1e-9 { 0.0 } else { gap }, area: area * part / 3.0, at: p, k, on: false, grip: 0.0, slides: [0.0; 3], most: 0.0, met: [0.0; 3], held: false, steps: 0, stepped: None, of: [f.source_tri, g.source_tri], tight: (false, 0.0), ends: None });
                }
            }
        }
        out
    });
    if Instant::now() > deadline { Err(()) } else { Ok(found.into_iter().flatten().collect()) }
}

/// Which way the faces look at `points` and how far they are apart, by the parts' own surfaces: a hole meshed with few
/// elements is a polygon, whose flats would press on a pin that lies loose in it.
fn true_gaps(points: &mut [Point], a: &FeaProblem, b: &FeaProblem) {
    let (own, other) = (TriIndex::new(&a.vertices, &a.triangles), TriIndex::new(&b.vertices, &b.triangles));
    // (The facet it is on says which surface. The nearest one may be of the next face: beside a chamfer the
    // bore's own surface is off its flat facets, and by the chamfer's, run on past its edge, it lay inside
    // the pin: three hundredths of a millimetre, and thousands of MPa.)
    let facet = |i: &TriIndex, p: P3, on: u32, way: P3| -> Option<u32> {
        let looks = |t: u32| dot(i.normals[t as usize], way) > 0.5;
        if looks(on) { return Some(on) }
        Some(i.nearest_by(p, |t| if looks(t) { 0.0 } else { 1e3 }).0).filter(|&t| looks(t))
    };
    // The surface's point nearest `p`, of the faces that look `way`, and its facet's normal.
    // (And whether it is the surface's own, not a facet's that stands for a round one.)
    let foot = |i: &TriIndex, of: &FeaProblem, p: P3, on: u32, way: P3| -> Option<(P3, P3, bool)> {
        let t = facet(i, p, on, way)?;
        let n = i.normals[t as usize];
        let surface = of.options.surface.as_ref();
        // How near its face is, by its facets: all of them (on a large one that named may be the one beside).
        let of_face = |f: u32| f == t || surface.map_or(dot(i.normals[f as usize], n) > 1.0 - 1e-9, |s| s.0.face_of(f) == s.0.face_of(t));
        let onto = |p: P3| {
            let on = |t: u32| { let [x, y, z] = i.t[t as usize].map(|v| i.v[v as usize]); closest_on_tri(p, x, y, z) };
            let (named, far) = (on(t), |q: P3| norm(sub(p, q)));
            if far(named) < 1e-9 { return named }
            let other = on(i.nearest_by(p, |f| if of_face(f) { 0.0 } else { 1e3 }).0);
            if far(other) < far(named) { other } else { named }
        };
        // (No farther from them than a coarse one lies off the surface.)
        let exact = surface.and_then(|s| s.0.project(s.0.face_of(t), p)).filter(|e| norm(sub(*e, onto(*e))) < 1.5);
        let flat = if exact.is_none() { onto(p) } else { p };
        Some((exact.unwrap_or(flat), n, exact.is_some() || of.options.surface.is_none()))
    };
    // Where the line through `p` along `n` meets the surface itself. (Square to it would run off a
    // chamfer round a bore, past its edge, and into the pin.)
    let along = |i: &TriIndex, of: &FeaProblem, p: P3, on: u32, n: P3| -> Option<P3> {
        let t = facet(i, p, on, n.map(|x| -x))?;
        let s = of.options.surface.as_ref()?;
        let mut at = p;
        for _ in 0..6 {
            let off = sub(s.0.project(s.0.face_of(t), at)?, at);
            let far = norm(off);
            if far < 1e-5 {
                return Some(at);
            }
            let c = dot(off, n) / far;
            if c.abs() < 0.4 {
                return None;
            }
            at = std::array::from_fn(|k| at[k] + n[k] * far / c);
            if norm(sub(at, p)) > 1.5 {
                return None;
            }
        }
        Some(at)
    };
    // Which way the other surface itself faces there. (Its facets are off by some degrees, each its own
    // way: on those a pin pressed on its hole in ripples, other ones on every mesh.)
    let ways = crate::pool::runs(points.len(), 64, |i| {
        let p = &points[i];
        let way = || {
            const OUT: f64 = 0.02;
            let (q, _, sure) = foot(&other, b, p.at, p.of[1], p.n)?;
            let t = facet(&other, p.at, p.of[1], p.n).filter(|_| sure)?;
            let s = b.options.surface.as_ref()?;
            let from: P3 = std::array::from_fn(|k| q[k] + OUT * p.n[k]);
            let d = sub(from, s.0.project(s.0.face_of(t), from)?);
            let far = norm(d);
            (far > 0.05 * OUT && dot(d, p.n) > 0.7 * far).then(|| d.map(|x| x / far))
        };
        vec![way()]
    });
    for (p, way) in points.iter_mut().zip(ways.into_iter().flatten()) {
        p.n = way.unwrap_or(p.n);
    }
    let gaps = crate::pool::runs(points.len(), 64, |i| {
        let p = &points[i];
        let gap = (p.gap != 0.0).then(|| {
            let (at, sure) = match along(&own, a, p.at, p.of[0], p.n) {
                Some(at) => (at, true),
                None => { let f = foot(&own, a, p.at, p.of[0], p.n.map(|x| -x))?; (f.0, f.2) }
            };
            let (q, n, known) = foot(&other, b, at, p.of[1], p.n)?;
            let d = sub(at, q);
            let g = norm(d).copysign(dot(d, n));
            Some(if g.abs() <= if sure && known { TOUCH } else { ON } { 0.0 } else { g })
        });
        vec![gap.flatten()]
    });
    for (p, gap) in points.iter_mut().zip(gaps.into_iter().flatten()) {
        p.gap = gap.unwrap_or(if p.gap.abs() <= ON { 0.0 } else { p.gap });
    }
}

/// What a thread `d` wide and `long` deep takes `t` down it, of what it takes at its top, in what is as stiff
/// as `stiff` when held from the side. The first turns take the most, the more so the stiffer that is: it
/// falls off as the screw and the part beside it stretch alike. (Worked out with the thread's teeth as rings,
/// M4 to M8 in steel to plastic, 1 to 3 times as deep as wide: each turn within 5% of the whole. The first is
/// as the second, its outer tooth having nothing behind it. At the screw's tip it runs out: ending sharply it
/// has a stress there that never settles.)
fn turn(t: f64, d: f64, long: f64, stiff: f64) -> f64 {
    if !(0.0..long).contains(&t) {
        return 0.0;
    }
    let lag = 2.2 * (stiff / 270_000.0).max(1e-3).dpowf(0.26) / d;
    let end = (d / 3.0).min(long);
    let down = t.max(end);
    // (cosh of how far it is from the tip, of what that is at the top.)
    let falls = ((-lag * down).dexp() + (-lag * (2.0 * long - down)).dexp()) / (1.0 + (-2.0 * lag * long).dexp());
    falls * ((long - t) / end).min(1.0)
}

/// How a thread pushes its hole apart, of what the screw pulls with. Its flanks lean 30 degrees (ISO 68-1), and
/// what they press with is square to them: as much of it goes outward. (Left out, the stress just outside an M10's
/// first turns came out a quarter under a slice with the thread's teeth in it; with it, within a tenth nearly all over.)
fn leans(thread: &[(u32, f64)], at: impl Fn(u32) -> P3, b: &Bolt) -> Vec<(u32, P3)> {
    const LEAN: f64 = 0.577_350_269_189_625_8;
    let out = |v: u32| -> P3 {
        let r = sub(at(v), b.head);
        let t = dot(r, b.way);
        std::array::from_fn(|k| r[k] - t * b.way[k])
    };
    // (Where its hole is not modelled there is no wall to push on.)
    if thread.iter().any(|n| norm(out(n.0)) < 0.3 * b.d) {
        return Vec::new();
    }
    let ways: Vec<P3> = thread.iter().map(|n| { let o = out(n.0); let r = norm(o); o.map(|x| LEAN * x / r) }).collect();
    // (All round it, it comes to nothing as a whole, but for how the mesh lies.)
    let all: f64 = thread.iter().map(|n| n.1).sum();
    let mean: P3 = std::array::from_fn(|k| thread.iter().zip(&ways).map(|(n, w)| n.1 * w[k]).sum::<f64>() / all);
    thread.iter().zip(ways).map(|(n, w)| (n.0, std::array::from_fn(|k| n.1 * (w[k] - mean[k])))).collect()
}

/// The nodes round a screw's head or thread, each with its share. `within`: where a hole that is not
/// modelled has the screw all the same: all the material there takes its share, however many nodes
/// that is (a pull on the few nearest ones is a point's, whose stress grows with the mesh).
/// `much`: how much each place takes beside the others, where that is not all the same.
fn round(m: &Model, near: impl Fn(P3, P3) -> bool, within: impl Fn(P3) -> bool, much: Option<&dyn Fn(P3) -> f64>, at: P3) -> Vec<(u32, f64)> {
    let mut out: std::collections::BTreeMap<u32, f64> = Default::default();
    for f in &m.mesh.boundary {
        let (a, n, c) = fea::face_area_normal(f, &m.mesh.nodes);
        if !near(c, n) {
            continue;
        }
        let Some(much) = much else {
            f.v[3..].iter().for_each(|&v| *out.entry(v).or_default() += a);
            continue;
        };
        let q: [P3; 3] = std::array::from_fn(|k| m.mesh.nodes[f.v[k] as usize]);
        for l in PARTS16 {
            let w = a * much(std::array::from_fn(|k| l[0] * q[0][k] + l[1] * q[1][k] + l[2] * q[2][k]));
            if w > 0.0 {
                f.v.iter().zip(face_shapes(l)).for_each(|(&v, s)| *out.entry(v).or_default() += s * w);
            }
        }
    }
    if out.is_empty() {
        for (e, t) in m.mesh.tets.iter().enumerate() {
            let c = m.mesh.corner_points(e);
            let mid: P3 = std::array::from_fn(|k| 0.25 * (c[0][k] + c[1][k] + c[2][k] + c[3][k]));
            if within(mid) {
                let v = crate::tetmesh::tet_volume(c[0], c[1], c[2], c[3]).abs() * much.map_or(1.0, |f| f(mid));
                // (A quadratic element's even load is all on its mid-side nodes, near enough.)
                t[4..].iter().for_each(|&n| *out.entry(n).or_default() += v);
            }
        }
    }
    if out.is_empty() {
        let i = (0..m.mesh.nodes.len()).min_by(|&a, &b| norm(sub(m.mesh.nodes[a], at)).total_cmp(&norm(sub(m.mesh.nodes[b], at)))).unwrap_or(0);
        out.insert(i as u32, 1.0);
    }
    let all: f64 = out.values().sum();
    out.into_iter().map(|(v, a)| (v, a / all)).collect()
}

/// How far a round face's facets may lie off it, mm.
const SAG: f64 = 0.2;

/// From how many degrees on a face falls away from what presses beside it.
const LEAD: f64 = 3.0;

/// How far a point is from the line through these two.
fn off_line(p: P3, a: P3, b: P3) -> f64 {
    norm(cross(sub(p, a), unit(sub(b, a))))
}

/// How a part's face curves from a line of it on, out of which there is `n`, by how far it has turned at the other end of its triangle `t`
/// beside that line: one over how round it is (less than nought where it rises), how far it has turned, and which way it goes.
fn falls_round(of: &FeaProblem, t: usize, (a, b): (P3, P3), n: P3, square: &dyn Fn(usize, P3, P3) -> Option<P3>) -> (f64, f64, P3) {
    let corners = of.triangles[t].map(|i| of.vertices[i as usize]);
    let far = corners.into_iter().max_by(|x, y| off_line(*x, a, b).total_cmp(&off_line(*y, a, b))).unwrap_or(a);
    let along = unit(sub(b, a));
    let to = sub(far, a);
    let across: P3 = std::array::from_fn(|k| to[k] - dot(to, along) * along[k]);
    let own = unit(cross(sub(corners[1], corners[0]), sub(corners[2], corners[0])));
    // (By how far it turns away from the line alone: along that a round face turns as well.)
    let there = square(t, own, far).unwrap_or(own);
    let there = unit(std::array::from_fn(|k| there[k] - dot(there, along) * along[k]));
    // (Turned by as much at either end of a chord, a round face falls by the sine of half of that over all of it.)
    let (chord, half) = (norm(across).max(1e-12), (0.5 * (1.0 - dot(n, there)).max(0.0)).sqrt());
    let falls = if dot(across, n) < 0.0 { 1.0 } else { -1.0 };
    (falls * 2.0 * half / chord, falls * 2.0 * half, unit(std::array::from_fn(|k| across[k] - dot(across, n) * n[k])))
}

/// Which way what presses at an edge goes on from it, which runs `along`, and whether that may as well be the other way.
fn way_in(r: &JointRim, along: P3) -> (P3, bool) {
    let goes_on = dot(r.joined, r.free) > 1.0 - 1e-9;
    (if goes_on { unit(cross(along, r.joined)) } else { unit(std::array::from_fn(|k| dot(r.free, r.joined) * r.joined[k] - r.free[k])) }, goes_on)
}

/// How wide it really presses from an edge on, by where it did in a solve: twice as far as the middle of what presses there is off it, as
/// an off-centre footing on soil is counted (Meyerhof). None where it presses over about all of its width, or goes round a bend.
/// `spots`: where the parts touch there, and how hard each place presses, N (under 0: glue that pulls). (A ram 60 wide with its push 1 mm from its end had all within
/// 15 mm of that left out, and passed at 1.9 with more on that end than it can carry at all.)
fn pressed_across(r: &JointRim, spots: &[(P3, f64)]) -> Option<f64> {
    /// As few places as say where the middle is.
    const FEW: usize = 24;
    let (mid, along): (P3, P3) = (std::array::from_fn(|k| 0.5 * (r.a[k] + r.b[k])), unit(sub(r.b, r.a)));
    let (into, either) = way_in(r, along);
    let near: Vec<(f64, f64, f64, f64)> = spots.iter().map(|(p, f)| { let d = sub(*p, mid); (dot(d, along).abs(), dot(d, into), dot(d, r.joined).abs(), *f) }).collect();
    let mut beside = 0.5 * norm(sub(r.b, r.a));
    let most = near.iter().map(|n| n.0).fold(beside, f64::max);
    while near.iter().filter(|n| n.0 <= beside).count() < FEW && beside < most {
        beside *= 1.5;
    }
    [1.0, -1.0].into_iter().take(if either { 2 } else { 1 }).filter_map(|side| {
        let (mut all, mut by, mut bent) = (0.0, 0.0, 0.0);
        let on = |far: f64| near.iter().filter(move |n| n.0 <= beside && side * n.1 > -0.05 && side * n.1 < far * r.here);
        // (Glue pulls at the one end and presses at the other: what it does at this one.)
        let does = if on(0.25).map(|n| n.3).sum::<f64>() < 0.0 { -1.0 } else { 1.0 };
        for (_, t, off, f) in on(1.05).map(|n| (n.0, n.1, n.2, does * n.3)).filter(|n| n.3 > 0.0) {
            if off > 0.2 * t.abs() + 0.3 {
                bent += f;
            } else {
                (all, by) = (all + f, by + f * (side * t).max(0.0));
            }
        }
        (all > 0.0 && bent < 0.1 * all).then(|| 2.0 * by / all)
    }).reduce(f64::max).filter(|w| *w < 0.8 * r.here)
}

/// How many times as far as a strip is wide what ends it disturbs the stress along it, at the most.
const SLENDER: f64 = 3.0;

/// How wide what presses is from each edge of it on, to the next edge that runs as it does: of one joint, on one part. Edges no
/// further apart than `same` are the same one, of the one part and of the other. `off`: how far what presses is off a place. (Halfway across it is
/// as near as at the edge: a pin's end half a mm past where its bore's chamfer begins was the other side of a strip so wide, and the pin had
/// 969 MPa for 128.) `goes`: how far it goes on from a place the one way, endless past so much: for where no such edge is, as a three-cornered foot has none.
fn measure_across(rims: &mut [JointRim], same: f64, off: &(dyn Fn(P3) -> f64 + Sync), goes: &(dyn Fn(P3, P3, f64) -> f64 + Sync)) {
    let of = |r: &JointRim| -> (P3, P3) { (std::array::from_fn(|k| 0.5 * (r.a[k] + r.b[k])), unit(sub(r.b, r.a))) };
    let all: Vec<(P3, P3)> = rims.iter().map(of).collect();
    let wide = crate::pool::runs(rims.len(), 16, |i| {
        let (r, (mid, along)) = (&rims[i], all[i]);
        // (Into what is pressed. In the middle of a face which side that is on is not said: whichever is less.)
        let (into, goes_on) = way_in(r, along);
        let mut over: Vec<(f64, P3)> = all.iter().zip(rims.iter()).filter_map(|(o, other)| {
            let to: P3 = { let t = dot(sub(mid, o.0), o.1).clamp(-0.5 * norm(sub(other.b, other.a)), 0.5 * norm(sub(other.b, other.a))); std::array::from_fn(|k| o.0[k] + t * o.1[k] - mid[k]) };
            let (far, in_it) = (norm(to), dot(to, into));
            (far > same.max(0.05) && (if goes_on { in_it.abs() } else { in_it }) > 0.9 * far && dot(along, o.1).abs() > 0.7).then_some((far, to))
        }).collect();
        over.sort_by(|a, b| a.0.total_cmp(&b.0));
        let here = off(mid);
        let on = |t: f64, to: P3| off(std::array::from_fn(|k| mid[k] + t * to[k]));
        over.into_iter().find(|o| on(0.5, o.1) <= here.min(on(1.0, o.1)) + (0.1 * o.0).min(0.05)).map_or_else(|| {
            // (In the middle of a face by whichever side is pressed.)
            let back = if goes_on { goes(mid, into.map(|x| -x), f64::INFINITY) } else { 0.0 };
            goes(mid, into, f64::INFINITY).max(back)
        }, |o| {
            // (No farther than it takes to tell: round a shelf's bores it went on for metres, and that took 100 s before the first solve.)
            let side = |t: f64, enough: f64| { let p: P3 = std::array::from_fn(|k| mid[k] + t * o.1[k]); goes(p, along, enough) + goes(p, along.map(|x| -x), enough) };
            let (from, to) = runs_on(&on_line(rims, &all, i), 0.5 * norm(sub(r.b, r.a)));
            // (At the end of a strip it is as wide as that is long, and no longer than to where it opens out: a tongue of 3 by 20 on a foot of 60 had all of it left out,
            // for the 60 it ends in.)
            let begins = side(1.0 / 16.0, 1.5 * (to - from));
            // (Not along a curve, whose edges go on from one to the next: right in from one of those it is as narrow and opens out as well. The end of a tube
            // glued on, 2.4 all round, was 0.9 wide from its outside, and read 279 MPa beside that edge for 207.)
            let round = || [from, to].iter().any(|&t| {
                let end: P3 = std::array::from_fn(|k| mid[k] + t * along[k]);
                rims.iter().zip(&all).any(|(o, way)| { let by = dot(way.1, along).abs(); by > 30.5f64.to_radians().dcos() && by < 0.9999 && norm(sub(o.a, end)).min(norm(sub(o.b, end))) < 2e-3 })
            });
            if begins > 0.05 && begins < 1.5 * (to - from) && to - from < 2.0 * begins && !round() {
                return (2..16).map(|k| k as f64 / 16.0).find(|t| side(*t, 2.0 * begins) > 2.0 * begins).map_or(o.0, |t| t * o.0);
            }
            // (Where the edge runs on past a strip that goes in from it, no more than some times as wide as that is: behind the corner of an angle
            // lies the other leg, as long as that is, and 3 wide.)
            let least = side(0.25, 0.5 * (to - from)).min(side(0.5, 0.5 * (to - from)));
            if least > 0.05 && to - from > 2.0 * least { o.0.min(SLENDER * least) } else { o.0 }
        })
    });
    let widest = along_edges(rims, &wide, &wide);
    for (r, (here, across)) in rims.iter_mut().zip(wide.into_iter().zip(widest)) {
        (r.here, r.across, r.tip) = (here, across, across > 1.02 * here);
    }
}

/// The edges of a joint on one line with its edge `i` (`all`: the middle of each and which way it runs): from where to where along it each goes, from
/// the middle of that one, and which it is.
fn on_line(rims: &[JointRim], all: &[(P3, P3)], i: usize) -> Vec<(f64, f64, usize)> {
    let (mid, along) = all[i];
    let on = |o: &(P3, P3)| { let d = norm(sub(o.0, mid)); dot(along, o.1).abs() > 0.9999 && off_line(o.0, mid, [0, 1, 2].map(|k| mid[k] + along[k])) < 1e-3 * d.max(1.0) };
    all.iter().enumerate().filter(|(_, o)| on(o)).map(|(k, _)| { let t = [rims[k].a, rims[k].b].map(|p| dot(sub(p, mid), along)); (t[0].min(t[1]), t[0].max(t[1]), k) }).collect()
}

/// From where to where such a line goes on without a gap, from the edge in its middle that is twice `half` long.
pub(crate) fn runs_on(line: &[(f64, f64, usize)], half: f64) -> (f64, f64) {
    let (mut from, mut to) = (-half, half);
    while let Some(l) = line.iter().filter(|l| l.0 < from - 1e-3 && l.1 > from - 2e-3).map(|l| l.0).reduce(f64::min) {
        from = l;
    }
    while let Some(l) = line.iter().filter(|l| l.1 > to + 1e-3 && l.0 < to + 2e-3).map(|l| l.1).reduce(f64::max) {
        to = l;
    }
    (from, to)
}

/// For each edge of a joint, how `wide` it gets to be further along that edge, within as far as it is wide there, where that edge runs out into the tip of a
/// sharp corner. (Right at it that is nothing, and a three-cornered foot was read where the stress has no end.) Whether it does is by how wide what `lies` there is,
/// however much of that presses: beside a tip that is now more and now less.
/// Nowhere else: what is as narrow all along is so however wide what it ends in. (An angle's leg 3 wide and 80 long had the 80 of its corner, all along
/// the back of it, and the block under it passed at 1.28 for 0.72; a tongue of 3 beside a foot of 60 had that.)
fn along_edges(rims: &[JointRim], wide: &[f64], lies: &[f64]) -> Vec<f64> {
    /// From what angle on, in degrees, two edges that meet are no sharp tip.
    const SHARP: f64 = 80.0;
    let all: Vec<(P3, P3)> = rims.iter().map(|r| (std::array::from_fn(|k| 0.5 * (r.a[k] + r.b[k])), unit(sub(r.b, r.a)))).collect();
    crate::pool::runs(rims.len(), 16, |i| {
        if !wide[i].is_finite() || !lies[i].is_finite() {
            return wide[i];
        }
        let mut line = on_line(rims, &all, i);
        let half = 0.5 * norm(sub(rims[i].b, rims[i].a));
        [1.0, -1.0].into_iter().map(|way: f64| {
            if way < 0.0 {
                line.iter_mut().for_each(|l| (l.0, l.1) = (-l.1, -l.0));
            }
            line.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            // (Where it ends that way, and how long the last edge there is: what lies on the other part's own edge goes on a little past the corner.)
            let tip = runs_on(&line, half).0;
            let last = line.iter().filter(|l| l.0 < tip + 1e-3).map(|l| l.1 - l.0).fold(2.0 * half, f64::min);
            let at: P3 = std::array::from_fn(|k| all[i].0[k] + way * tip * all[i].1[k]);
            let on = all[i].1.map(|x| way * x);
            let sharp = rims.iter().zip(&all).any(|(r, o)| {
                let (from, to) = if norm(sub(r.a, at)) < norm(sub(r.b, at)) { (r.a, r.b) } else { (r.b, r.a) };
                dot(o.1, on).abs() < 0.9999 && norm(sub(from, at)) < last + 2e-3 && dot(unit(sub(to, from)), on) > SHARP.to_radians().dcos()
            });
            if !sharp {
                return wide[i];
            }
            // (No further than that widens about evenly from the tip: an angle's leg cut off aslant is a leg still.)
            let some: Vec<(f64, usize)> = line.iter().filter(|l| lies[l.2].is_finite() && wide[l.2].is_finite()).map(|l| (0.5 * (l.0 + l.1), l.2)).collect();
            some.iter().filter(|(t, k)| *t > 0.0 && *t <= wide[*k] && wide[*k] > wide[i]).filter(|(t, k)| {
                let evenly = |m: f64| 0.5 * lies[*k] * (m - tip) / (t - tip);
                some.iter().filter(|(m, _)| m < t && m - tip > 0.3 * (t - tip)).all(|(m, q)| lies[*q] >= evenly(*m))
            }).map(|(_, k)| wide[*k]).fold(wide[i], f64::max)
        }).fold(wide[i], f64::max)
    })
}

/// The edges of `a`'s faces that lie on `b`: where the joint between them ends, for `b` (whose face
/// goes on past it) and for `a` itself.
/// (`on`: as near as that they are joined. Glued where one curves away from the other, that goes on
/// until they are too far apart for it. `play`: the same on a round face, where a pin lies in its hole on one
/// side however much play it has: twice as large with twice the play, the peak under the hole's edge counted.)
fn rims(a: &FeaProblem, b: &FeaProblem, on: f64, play: f64, glued: bool) -> (Vec<JointRim>, Vec<JointRim>) {
    let (mut on_a, mut on_b) = (Vec::new(), Vec::new());
    let index = TriIndex::new(&b.vertices, &b.triangles);
    let (lo, hi) = fea::bbox(&b.vertices);
    let nrm = |v: &[P3], t: &[u32; 3]| {
        let p = t.map(|i| v[i as usize]);
        unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))
    };
    let key = |p: P3| p.map(|x| (x * 1e6).round() as i64);
    let mut met: std::collections::BTreeMap<([i64; 3], [i64; 3]), Vec<usize>> = Default::default();
    for (i, t) in a.triangles.iter().enumerate() {
        for k in 0..3 {
            let (p, q) = (key(a.vertices[t[k] as usize]), key(a.vertices[t[(k + 1) % 3] as usize]));
            met.entry((p.min(q), p.max(q))).or_default().push(i);
        }
    }
    let onto = |of: &FeaProblem, t: u32, p: P3, by: f64| of.options.surface.as_ref().and_then(|s| s.0.project(s.0.face_of(t), p)).filter(|q| norm(sub(*q, p)) < by);
    for ((p, q), two) in &met {
        let [t, o] = two[..] else { continue };
        let truly = |p: P3| (0..4).fold(p, |p, _| [t, o].iter().fold(p, |p, &f| onto(a, f as u32, p, SAG).unwrap_or(p)));
        let (n1, n2) = (nrm(&a.vertices, &a.triangles[t]), nrm(&a.vertices, &a.triangles[o]));
        // (So flat an edge may be between two facets of a round face. Where it is between two faces, a lead is one from `LEAD` on: a cone of
        // 20 degrees at the end of a seat had what is endless at its edge for its stress, 28 to 185 MPa on finer and finer meshes.)
        let flat = dot(n1, n2) > 25f64.to_radians().dcos();
        if flat && (glued || !a.options.surface.as_ref().is_some_and(|s| s.0.face_of(t as u32) != s.0.face_of(o as u32))) {
            continue;
        }
        let (p, q) = (p.map(|x| x as f64 * 1e-6), q.map(|x| x as f64 * 1e-6));
        // (A long edge may lie on the other for only some of its way.)
        let n = ((norm(sub(q, p)) / (0.02 * norm(sub(hi, lo))).max(1e-6)).ceil() as usize).clamp(1, 50);
        let at = |i: usize| -> P3 { std::array::from_fn(|k| p[k] + (q[k] - p[k]) * i as f64 / n as f64) };
        for i in 0..n {
            let (s, e) = (at(i), at(i + 1));
            let mid: P3 = std::array::from_fn(|k| 0.5 * (s[k] + e[k]));
            // (A round face's facets lie inside it, by more than what is touching is apart.)
            if (0..3).any(|k| mid[k] < lo[k] - play - SAG || mid[k] > hi[k] + play + SAG) || index.distance(mid) > play + 2.0 * SAG {
                continue;
            }
            // (Of the faces that meet at an edge there, the one that faces it.)
            let faces = |t: u32| { let n = index.normals[t as usize]; dot(n, n1) < -0.9 || dot(n, n2) < -0.9 };
            if index.distance(mid) > on {
                // (Where both its faces are: one of them alone may be the flat end of a round seat, whose
                // facets' edge is as far from the seat there as before.)
                let own = truly(mid);
                let near = index.nearest_by(own, |t| if faces(t) { 0.0 } else { 1e3 }).0;
                // (Round: which way is out of it changes from one place to the next, on its own face: from
                // across the gap, what is near enough to it hung on how wide the gap is.)
                let n = index.normals[near as usize];
                let Some(foot) = onto(b, near, own, SAG.max(1.1 * play)) else { continue };
                let side = unit(cross(n, if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
                let out = |by: P3| outward(b, near, n, std::array::from_fn(|k| foot[k] + 0.5 * by[k])).0;
                let round = [side, cross(n, side)].iter().any(|&w| dot(out(w), out(w.map(|x| -x))) < 1.0 - 1e-6);
                let most = if round { play } else { on };
                if norm(sub(foot, own)) > most {
                    continue;
                }
                // (Nor past the end of a flat one, which goes on for ever where it is asked what is nearest on it: the edge of a block up to
                // 0.9 mm past the corner of a foot counted as pressed, with nothing across from it. A foot of 3 by 3 with 350 MPa under it passed
                // at 3.3 when it was 5 high, and failed at 0.68 when it was 4. A pin's end half a mm past where its hole's chamfer begins is one: it is as
                // near that edge as the pin is round.)
                let off = sub(own, crate::tetmesh::closest_on_tri(own, index.v[index.t[near as usize][0] as usize], index.v[index.t[near as usize][1] as usize], index.v[index.t[near as usize][2] as usize]));
                let up = dot(off, n);
                if !round && norm(std::array::from_fn(|k| off[k] - up * n[k])) > on + 0.25 * up.abs() {
                    continue;
                }
            }
            let face = index.normals[index.nearest_by(mid, |t| if faces(t) { 0.0 } else { 10.0 * ON }).0 as usize];
            let Some((mine, free)) = [((n1, t), (n2, o)), ((n2, o), (n1, t))].into_iter().filter(|m| dot(m.0.0, face) < -0.9).reduce(|x, y| if dot(y.0.0, face) < dot(x.0.0, face) - 1e-9 && flat { y } else { x }) else { continue };
            let past = free.1;
            let real = [truly(s), truly(e)];
            let really = (norm(sub(real[0], s)).max(norm(sub(real[1], e))) > 1e-3).then_some(real);
            // (A face that runs smoothly into a small round that falls away: what presses ends there as at a sharp edge, and the
            // stress is the same but for as far in as the round is large. It was read as it is: a seat with its rim rounded by 0.5
            // had 27, 31, 38 MPa on finer and finer meshes, where a square rim has 17 and a chamfered one 17.5.)
            // (By the faces themselves: from one facet to the next a round of 0.5 turned by more than 25 degrees, and had an edge halfway along it.)
            // (On what it presses it runs so that the way on past it, along that face, is out from under what presses. By how the mesh had it, the one
            // half of a ring had 4.2 left out beside it and the other 0.26.)
            let beside = |out: P3| {
                let (a, b, really) = if dot(cross(sub(e, s), face), out) < 0.0 { (e, s, really.map(|r| [r[1], r[0]])) } else { (s, e, really) };
                JointRim { a, b, glued, joined: face, free: face, ring: false, sag: 0.0, round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really }
            };
            let square = |t: usize, n: P3, p: P3| a.options.surface.as_ref().and_then(|s| s.0.square(s.0.face_of(t as u32), p)).map(|m| if dot(m, n) < 0.0 { m.map(|x| -x) } else { m });
            let ways = if glued { None } else { square(mine.1, mine.0, mid).zip(square(past, free.0, mid)) };
            if let Some((n, _)) = ways.filter(|w| dot(w.0, w.1) > LEAD.to_radians().dcos()) {
                let (curves, turns, out) = falls_round(a, past, (s, e), n, &square);
                // (Not where the face goes on as round, as one does that is made of two halves.)
                if turns < LEAD.to_radians() || curves < 3.0 * falls_round(a, mine.1, (s, e), n, &square).0.abs() {
                    continue;
                }
                let rim = |joined: P3, free: P3| JointRim { a: s, b: e, glued, joined, free, ring: false, sag: outward(a, mine.1 as u32, mine.0, mid).1, round: Some(1.0 / curves), across: f64::INFINITY, here: f64::INFINITY, tip: false, really };
                on_a.push(rim(n, unit(std::array::from_fn(|k| n[k] + out[k]))));
                on_b.push(JointRim { sag: rim(n, n).sag, round: Some(1.0 / curves), ..beside(out) });
                continue;
            }
            let ((mine, s1), (free, s2)) = (outward(a, mine.1 as u32, mine.0, mid), outward(a, free.1 as u32, free.0, mid));
            if flat {
                // (It falls away from there, and from what presses too.)
                let far = a.triangles[past].map(|i| a.vertices[i as usize]).into_iter().max_by(|x, y| off_line(*x, s, e).total_cmp(&off_line(*y, s, e))).unwrap_or(mid);
                let in_it: P3 = std::array::from_fn(|k| mid[k] + 0.5 * (far[k] - mid[k]));
                let falls = 0.5 * off_line(in_it, s, e) * LEAD.to_radians().dsin();
                if dot(mine, free) > LEAD.to_radians().dcos() || dot(sub(in_it, mid), mine) > -falls || index.distance(in_it) < index.distance(mid) + falls {
                    continue;
                }
            }
            on_a.push(JointRim { a: s, b: e, glued, joined: mine, free, ring: s1 < 1e-6 && s2 >= 1e-6, sag: s1.max(s2), round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really });
            on_b.push(beside(free));
        }
    }
    (on_a, on_b)
}

/// Solves several parts together, on finer and finer meshes until what each is judged by, and what
/// the bolts take, no longer moves. `bodies`: each part's shape, material, own supports and own loads
/// (either may be empty). `glued` joints and tightened `bolts` hold them to each other.
pub fn solve(bodies: &[FeaProblem], joints: &[Joint], bolts: &[Bolt], opts: &AssemblyOptions) -> Result<AssemblyResult, FeaError> {
    let heads = heads_of(bodies, bolts);
    if heads.is_empty() {
        return solve_all(bodies, joints, bolts, &[], opts);
    }
    let (mut all, mut meet, mut opts) = (bodies.to_vec(), joints.to_vec(), opts.clone());
    for (h, shape) in &heads {
        // (It rubs on what it presses on as that does on what it is screwed to.)
        let rubs = joints.iter().filter(|j| !j.glued && (j.parts.0 == h.on || j.parts.1 == h.on)).map(|j| j.friction).reduce(f64::min).unwrap_or(0.3);
        opts.aside.push(h.part);
        all.push(shape.clone());
        meet.push(Joint { parts: (h.on, h.part), glued: false, welded: false, friction: rubs, seam: None });
    }
    let heads: Vec<Head> = heads.into_iter().map(|h| h.0).collect();
    let n = bodies.len();
    let mut r = solve_all(&all, &meet, bolts, &heads, &opts).map_err(|e| match e {
        FeaError::Of { body, error } if body >= n => FeaError::Of { body: heads[body - n].on, error },
        e => e,
    })?;
    // What was asked about.
    r.bodies.truncate(n);
    r.joints.truncate(joints.len());
    r.moved.truncate(n);
    r.sure.truncate(n);
    r.loose.retain(|&i| i < n);
    if let Some(Ok(b)) = &mut r.buckles {
        b.goes.truncate(n);
        b.adds.truncate(n);
        b.leans.truncate(n);
    }
    Ok(r)
}

/// A screw's head, or the nut on it, as a part of its own that presses on part `on`.
struct Head {
    bolt: usize,
    /// 0: its head; 1: its nut.
    end: usize,
    part: usize,
    on: usize,
}

/// The heads and nuts of the tightened screws that sit on a flat face round their hole, as round pieces of
/// steel as wide as what presses and as high as the screw is wide (ISO 4762). A head is stiff: as a part
/// lifts beside it, it holds it down by its edge there. (Its pull spread evenly over that ring let the ring
/// bend under it: a lifted bracket read 92 and 146 MPa at the edge of its holes where CalculiX, with the
/// screws solid, had 58 and 80.)
/// (Nor does it have to be tightened: two plates pulled up together on a loose screw tipped about the middle of its ring, and
/// "came loose" at any load.)
fn heads_of(bodies: &[FeaProblem], bolts: &[Bolt]) -> Vec<(Head, FeaProblem)> {
    let mut out = Vec::new();
    for (k, b) in bolts.iter().enumerate().filter(|b| !b.1.by_hold) {
        // (With its thread in the second part itself, or a nut there.)
        for (end, on, t, up) in [(0, b.parts.0, 0.0, -1.0), (1, b.parts.1, b.free, 1.0)].into_iter().take(if b.nut { 2 } else { 1 }) {
            let seat: P3 = std::array::from_fn(|c| b.head[c] + t * b.way[c]);
            let out_of: P3 = b.way.map(|x| up * x);
            if !sits_flat(&bodies[on], seat, out_of, 0.5 * b.d, 0.5 * b.seats[end]) {
                continue;
            }
            let head = Head { bolt: k, end, part: bodies.len() + out.len(), on };
            let options = fea::FeaOptions { initial_tets: 1500, ..Default::default() };
            let (vertices, triangles) = round_piece(seat, out_of, 0.5 * b.seats[end], b.d);
            out.push((head, FeaProblem { vertices, triangles, material: fea::Elastic::isotropic(b.e, 0.3, 7850.0), supports: Vec::new(), loads: Vec::new(), options }));
        }
    }
    out
}

/// Two ways across `n`, and across each other.
fn beside(n: P3) -> (P3, P3) {
    let k = (0..3).min_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs())).unwrap_or(0);
    let e = unit(cross(n, std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 })));
    (e, cross(n, e))
}

/// Whether `body` has a flat face at `seat`, looking along `out`, with a hole in it `inner` wide each way or
/// more and most of the ring from there to `outer` round it.
fn sits_flat(body: &FeaProblem, seat: P3, out: P3, inner: f64, outer: f64) -> bool {
    let (e, f) = beside(out);
    let flat: Vec<[P3; 3]> = body
        .triangles
        .iter()
        .map(|t| t.map(|v| body.vertices[v as usize]))
        .filter(|q| q.iter().all(|p| dot(sub(*p, seat), out).abs() < 0.05) && dot(cross(sub(q[1], q[0]), sub(q[2], q[0])), out) > 0.0)
        .collect();
    let on = |r: f64| (0..24).filter(|&k| {
        let (s, c) = (std::f64::consts::TAU * (k as f64 + 0.5) / 24.0).dsin_cos();
        let p: P3 = std::array::from_fn(|i| seat[i] + r * (c * e[i] + s * f[i]));
        flat.iter().any(|t| within(p, *t).iter().all(|x| *x >= -1e-9))
    }).count();
    on(0.8 * inner) == 0 && on(0.5 * (1.15 * inner + outer)) >= 18 && on(0.95 * outer) >= 12
}

/// A round piece `r` wide each way and `high`, that stands on `seat` and looks along `up`.
fn round_piece(seat: P3, up: P3, r: f64, high: f64) -> (Vec<P3>, Vec<[u32; 3]>) {
    const ROUND: u32 = 48;
    let (e, f) = beside(up);
    let mut points = Vec::new();
    for t in [0.0, high] {
        points.push(std::array::from_fn(|i| seat[i] + t * up[i]));
        for k in 0..ROUND {
            let (s, c) = (std::f64::consts::TAU * k as f64 / ROUND as f64).dsin_cos();
            points.push(std::array::from_fn(|i| seat[i] + t * up[i] + r * (c * e[i] + s * f[i])));
        }
    }
    let top = ROUND + 1;
    let faces = (0..ROUND).flat_map(|k| {
        let (a, b) = (1 + k, 1 + (k + 1) % ROUND);
        [[0, b, a], [top, top + a, top + b], [a, b, top + b], [a, top + b, top + a]]
    });
    (points, faces.collect())
}

fn solve_all(bodies: &[FeaProblem], joints: &[Joint], bolts: &[Bolt], heads: &[Head], opts: &AssemblyOptions) -> Result<AssemblyResult, FeaError> {
    let start = Instant::now();
    let patched: Vec<Option<FeaProblem>> = bodies.iter().map(|b| fea::patched(b, crate::tetmesh::enclosed_volume(&b.vertices, &b.triangles).abs())).collect();
    let bodies = if patched.iter().any(|p| p.is_some()) { &patched.into_iter().zip(bodies).map(|(p, b)| p.unwrap_or_else(|| b.clone())).collect::<Vec<_>>()[..] } else { bodies };
    let mut ends: Vec<Vec<JointRim>> = vec![Vec::new(); bodies.len()];
    // And of which joint each of them is.
    let mut of: Vec<Vec<usize>> = vec![Vec::new(); bodies.len()];
    for (q, j) in joints.iter().enumerate() {
        let before = [j.parts.0, j.parts.1].map(|k| ends[k].len());
        for (a, b) in [j.parts, (j.parts.1, j.parts.0)] {
            let (on_a, on_b) = {
                let on = if j.glued { opts.reach.min(GLUED) } else { ON };
                rims(&bodies[a], &bodies[b], on, if j.glued { on } else { opts.reach }, j.glued)
            };
            let Some(s) = &j.seam else {
                ends[a].extend(on_a);
                ends[b].extend(on_b);
                continue;
            };
            let mine = |r: &JointRim| (s.past(std::array::from_fn(|k| 0.5 * (r.a[k] + r.b[k]))) <= 0.0) == j.glued;
            if j.glued {
                ends[a].extend(s.rims((a, b) == j.parts));
            }
            ends[a].extend(on_a.into_iter().filter(mine));
            ends[b].extend(on_b.into_iter().filter(mine));
        }
        (0..bodies.len()).for_each(|k| of[k].resize(ends[k].len(), q));
        // (Glued too: a bar on the outermost 3 mm of a block 60 deep had all within 24 mm left out, and 300 MPa under it passed. Of a weld
        // the seam says where it ends.)
        if j.seam.is_none() || !j.glued {
            for ((k, o), n) in [j.parts, (j.parts.1, j.parts.0)].into_iter().zip(before) {
                let [own, on] = [k, o].map(|k| TriIndex::new(&bodies[k].vertices, &bodies[k].triangles));
                // (Halfway across a strip of a round face the straight way is off both of them.)
                let off = |p: P3| on.distance(p) - own.distance(p);
                // (As far as what presses there may come to touch: it ends where the other part does, not where there is play between the two.
                // A pin that leans in its hole was off it from 0.6 mm in, and was read 0.15 mm beside its edge, where nothing settles.)
                let play = if j.glued { opts.reach.min(GLUED) } else { opts.reach } + SAG;
                let meets = |p: P3, _: f64| {
                    let [t, o] = [&own, &on].map(|i| i.nearest_by(p, |_| 0.0).0 as usize);
                    let n = own.normals[t];
                    let to = sub(crate::tetmesh::closest_on_tri(p, on.v[on.t[o][0] as usize], on.v[on.t[o][1] as usize], on.v[on.t[o][2] as usize]), p);
                    let up = dot(to, n);
                    up.abs() <= play && norm(std::array::from_fn(|k| to[k] - up * n[k])) <= 0.02 + 0.25 * up.abs()
                };
                measure_across(&mut ends[k][n..], ON.max(0.05), &off, &|from, into, enough| crate::judge::goes_on_for(&own, &meets, from, into, enough));
            }
        }
    }
    let all: Vec<Judge> = bodies.iter().zip(&ends).map(|(b, e)| Judge::new(b, e)).collect();
    let edges = Edges { judges: &all, ends: &ends, of: &of, joints };
    // Those where it turned out to press over less than all of its width.
    let mut narrow: Vec<Option<Judge>> = bodies.iter().map(|_| None).collect();
    let curved: Vec<CurvedFacets> = bodies.iter().map(|b| CurvedFacets::of(b)).collect();
    let mut floors = vec![1.0; bodies.len()];
    let mut sizes: Option<Vec<SizeGrid>> = None;
    // The same with more elements to start with, and how often that was done.
    let mut denser: (Option<Vec<FeaProblem>>, usize) = (None, 0);
    let mut before: Option<(AssemblyResult, Vec<Read>)> = None;
    let mut made = 0;
    let mut steps = STEPS;
    // Whether the mesh before had the loads on in too few steps, which the same one again puts right.
    let mut over = false;
    // What the sizes asked for now were made from, and how much each figure had moved there.
    let mut from: Option<(Vec<SizeGrid>, Option<Vec<Vec<f64>>>)> = None;
    let compare = |r: &AssemblyResult, reads: &[Read], judges: &[&Judge]| {
        let applied = r.bodies.iter().fold([0.0; 3], |t, b| std::array::from_fn(|k| t[k] + b.applied_total[k]));
        (0..bodies.len()).for_each(|i| crate::calculix::judge_theirs(&bodies[i], judges[i], applied, (reads[i].figures.vm.peak, r.bodies[i].max_displacement.value)));
    };
    for step in 0..=opts.max_refinements {
        // (Large ones one at a time: each takes gigabytes, and has all the threads. The next has more
        // elements than the one before.)
        // (How it buckles settles long before the stress at a corner does.)
        let known = before.as_ref().and_then(|b| b.0.buckles.clone()).filter(|b| b.as_ref().is_ok_and(|b| b.at_least || b.will_do || b.factor.is_infinite() || b.change.is_some_and(|c| c <= SETTLED)))
            .filter(|b| before.as_ref().is_none_or(|(_, reads)| b.as_ref().is_ok_and(|b| b.still(reads))));
        let enough = opts.enough.filter(|_| known.is_none());
        let grids = sizes.take();
        let held = before.as_ref().map(|b| &b.0).filter(|b| b.loose.is_empty());
        let one = |from: Option<&AssemblyResult>| {
            let solve = || once(denser.0.as_deref().unwrap_or(bodies), joints, bolts, heads, opts, &edges, grids.clone(), from, enough, steps, start);
            if made > fea::ALONE_TETS / 2 { crate::pool::alone(solve) } else { solve() }
        };
        let mut done = one(held);
        // (What held on the mesh before and comes off on this one may only have begun badly: of 209,000 places a pin could touch its hole
        // at, 59 were near enough to where it had pressed before, and it flew. So the same mesh again with nothing taken from the one before.)
        if held.is_some() && done.as_ref().is_ok_and(|d| !d.0.loose.is_empty()) {
            if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                eprintln!("  assembly: a part that was held comes off: this mesh again from the start");
            }
            if let Ok(anew) = one(None) && anew.0.loose.is_empty() {
                done = Ok(anew);
            }
        }
        let (mut now, mut reads, used) = match done {
            Ok((now, reads, used, by)) => {
                narrow = by;
                (now, reads, used)
            }
            // (Past what there is room for: the mesh before answers, and says how far it still moved.)
            // (But first finer only where each part is judged.)
            Err(FeaError::Mesh(crate::tetmesh::MeshError::TooManyElements { .. })) if before.is_some() => {
                let (Some((was, moved)), Some((b, reads))) = (from.take(), &before) else { break };
                let judges: Vec<&Judge> = all.iter().zip(&narrow).map(|(a, n)| n.as_ref().unwrap_or(a)).collect();
                let next: Vec<Option<SizeGrid>> = (0..bodies.len())
                    .map(|i| fea::finer_by(&bodies[i], judges[i], &curved[i], &was[i], &b.bodies[i].mesh, &reads[i], moved.as_ref().map(|m| &m[i][..]), &mut floors[i], 0.5, 0.0))
                    .collect();
                if next.iter().all(|n| n.is_none()) {
                    break;
                }
                sizes = Some(next.into_iter().zip(was).map(|(n, w)| n.unwrap_or(w)).collect());
                continue;
            }
            // (A light load presses on so few spots of a coarse mesh that they take turns: a pin of 6 with 5 N on it lay on six or seven,
            // for three hundred rounds.)
            Err(FeaError::OutOfTime { stage, .. }) if before.is_none() && bolts.is_empty() && denser.1 < DENSER && stage.contains(NOT_SETTLED) => {
                let by = 6usize.pow(denser.1 as u32 + 1);
                denser = (Some(bodies.iter().map(|b| FeaProblem { options: fea::FeaOptions { initial_tets: b.options.initial_tets * by, ..b.options.clone() }, ..b.clone() }).collect()), denser.1 + 1);
                continue;
            }
            Err(e) => return Err(e),
        };
        let judges: Vec<&Judge> = all.iter().zip(&narrow).map(|(a, n)| n.as_ref().unwrap_or(a)).collect();
        // (The meshes before, over again: nothing was made finer, and nothing is shown by it.)
        if !opts.forces && !over && before.as_ref().is_some_and(|(b, _)| b.bodies.iter().zip(&now.bodies).all(|(b, n)| b.mesh.tets == n.mesh.tets)) {
            break;
        }
        now.refinements = step;
        if let (None, Some(Ok(b))) = (&known, &mut now.buckles) {
            b.under = reads.iter().map(|r| r.figures.vm.peak.value).collect();
        }
        if known.is_some() {
            now.buckles = known;
        } else if let (Some(Ok(n)), Some(Some(Ok(w)))) = (&mut now.buckles, before.as_ref().map(|b| &b.0.buckles)) {
            if !n.will_do {
                n.change = Some((w.factor / n.factor - 1.0).abs());
            }
        }
        made = now.bodies.iter().map(|b| b.stats.tets).sum();
        if opts.forces {
            now.change = before.as_ref().map(|(b, _)| now.passes_on_otherwise(b));
            now.settled = now.change.is_some_and(|c| c <= SETTLED) || !now.loose.is_empty() && step > 0;
            if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                eprintln!("  assembly step {step}, forces: {made} tets, changed {:?}, {:?}", now.change, start.elapsed());
            }
            if now.settled {
                return Ok(AssemblyResult { time: start.elapsed(), ..now });
            }
            sizes = Some(used.into_iter().map(|mut u| { u.vals.iter_mut().for_each(|h| *h /= FINER); u }).collect());
            before = Some((now, reads));
            continue;
        }
        let under = pressed(bodies, &now, &mut reads);
        over = steps < STEPS_ON_A_STRIP && under.iter().any(|u| !u.is_empty());
        let mut moved: Option<Vec<Vec<f64>>> = None;
        if let Some((b, was)) = &before {
            // (A part hardly stressed beside the others says nothing by its own few percent.)
            let most = reads.iter().map(|r| r.figures.vm.peak.value).fold(0.0, f64::max);
            let m: Vec<Vec<f64>> = reads.iter().zip(was).zip(bodies).map(|((n, w), b)| n.figures.moved(&w.figures, 0.01 * most, b.options.takes.as_ref())).collect();
            let hardest = now.bolts.iter().map(|b| b.tension.max(b.shear)).fold(0.0, f64::max);
            let pulls = now.bolts.iter().zip(&b.bolts).flat_map(|(n, w)| [n.tension - w.tension, n.shear - w.shear]).map(|d| d.abs() / hardest.max(1e-300));
            let pulls = pulls.chain(now.pushes_otherwise(b)).fold(0.0, f64::max);
            now.pulled = Some(pulls);
            for (n, w) in now.joints.iter_mut().zip(&b.joints) {
                let by = (n.opened - w.opened).abs();
                n.opened_otherwise = Some(if by == 0.0 { 0.0 } else { by / n.opened }.max(pulls));
            }
            now.moved = m.iter().map(|m| m.iter().copied().fold(pulls, f64::max)).collect();
            let asked = |i: &usize| !opts.aside.contains(i);
            now.change = Some((0..bodies.len()).filter(asked).map(|i| now.moved[i]).fold(pulls, f64::max));
            // (Nor is a part sure while one that presses on it where it is judged is too coarse there.)
            let coarse: Vec<bool> = (0..bodies.len()).map(|i| fea::coarse(judges[i], &curved[i], &used[i], &reads[i])).collect();
            now.sure = (0..bodies.len()).map(|i| now.moved[i] <= SETTLED && !coarse[i] && !under[i].iter().any(|&o| coarse[o]) && !(over && !under[i].is_empty())).collect();
            now.settled = now.change.is_some_and(|c| c <= SETTLED) && (0..bodies.len()).filter(asked).all(|i| now.sure[i]);
            moved = Some(m);
        }
        if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
            eprintln!("  assembly step {step}: {} tets, judged by {:?}, changed {:?}, {:?}", now.bodies.iter().map(|b| b.stats.tets).sum::<usize>(), reads.iter().map(|r| (r.figures.vm.peak.value, r.figures.vm.peak.at, r.figures.vm.at)).collect::<Vec<_>>(), now.change, start.elapsed());
            eprintln!("    joints open {:?}, pulls {:?}", now.joints.iter().map(|j| (j.parts, j.opened, j.opened_at, j.opened_otherwise)).collect::<Vec<_>>(), now.pulled);
            for i in 0..bodies.len() {
                let p = reads[i].figures.vm.peak.at;
                eprintln!("    part {i}: {} tets, elements {:.3} there, facets {:?}, moved {:?}", now.bodies[i].stats.tets, used[i].at(p), curved[i].facet_size_near(p, 1.5 * used[i].at(p)), now.moved.get(i));
                if i < 2 && fea::coarse(judges[i], &curved[i], &used[i], &reads[i]) {
                    eprintln!("      too coarse: {}", fea::too_coarse(judges[i], &curved[i], &used[i], &reads[i]).join("; "));
                }
            }
        }
        if over {
            steps = STEPS_ON_A_STRIP;
        }
        // (What comes off has no stress to settle.)
        now.settled |= !now.loose.is_empty() && step > 0;
        let still = |g: &(usize, usize)| now.joints.iter().any(|j| (j.parts == *g || j.parts == (g.1, g.0)) && j.opened_otherwise.is_some_and(|c| c <= SETTLED));
        if !now.settled && !over && !opts.gaps.is_empty() && opts.gaps.iter().all(still) {
            compare(&now, &reads, &judges);
            return Ok(AssemblyResult { time: start.elapsed(), ..now });
        }
        if now.settled {
            compare(&now, &reads, &judges);
            return Ok(AssemblyResult { time: start.elapsed(), ..now });
        }
        let next: Vec<Option<SizeGrid>> = (0..bodies.len())
            .map(|i| {
                let still = moved.as_ref().is_some_and(|m| m[i].iter().all(|x| *x <= 0.5 * SETTLED)) && !fea::coarse(judges[i], &curved[i], &used[i], &reads[i]);
                if still { None } else { fea::finer(&bodies[i], judges[i], &curved[i], &used[i], &now.bodies[i].mesh, &reads[i], moved.as_ref().map(|m| &m[i][..]), &mut floors[i]) }
            })
            .collect();
        let done = next.iter().all(|n| n.is_none());
        from = Some((used.clone(), moved));
        sizes = Some(next.into_iter().zip(used).map(|(n, u)| n.unwrap_or(u)).collect());
        before = Some((now, reads));
        if done && !over {
            break;
        }
    }
    let (r, reads) = before.expect("at least one solve");
    compare(&r, &reads, &all.iter().zip(&narrow).map(|(a, n)| n.as_ref().unwrap_or(a)).collect::<Vec<_>>());
    Ok(AssemblyResult { time: start.elapsed(), ..r })
}

/// How much smaller the elements of all parts get at a time, where only the forces count.
const FINER: f64 = 1.4;
/// Each part's own figures have settled when a finer mesh moves none by more than this.
const SETTLED: f64 = 0.05;

impl AssemblyResult {
    /// How much each joint is pushed otherwise than in `was`, of what the hardest pushed one is, or all that
    /// pushes from outside (a joint that passes on a thousandth of it says nothing by its own share): parts that
    /// catch on each other's facets press as hard as they like, and what that adds cancels out.
    fn pushes_otherwise(&self, was: &AssemblyResult) -> Vec<f64> {
        let all = |r: &AssemblyResult| -> Vec<f64> { r.joints.iter().map(|j| j.spots.iter().map(|s| norm(s.push)).sum()).collect() };
        let (n, w) = (all(self), all(was));
        let outside: f64 = self.bodies.iter().map(|b| b.applied_size).sum();
        let most = n.iter().copied().chain(self.bolts.iter().map(|b| b.tension.max(b.shear))).fold(outside.max(1e-300), f64::max);
        n.iter().zip(w).map(|(n, w)| (n - w).abs() / most).collect()
    }

    /// How much of what goes through a joint or a bolt goes through it otherwise than in `was`, at the
    /// most: as a whole, as it turns, and as it is spread over the joint.
    fn passes_on_otherwise(&self, was: &AssemblyResult) -> f64 {
        // The pushes, and those times how far off the joint's middle they are and times the square of
        // that (each of its size), which are the same on any mesh where the spread is.
        let spread = |j: &JointResult, (lo, hi): (P3, P3)| -> (Vec<f64>, f64) {
            let size = (0.5 * norm(sub(hi, lo))).max(1e-9);
            let mut sums = vec![0.0; 30];
            for s in &j.spots {
                let r: P3 = std::array::from_fn(|k| (s.at[k] - 0.5 * (lo[k] + hi[k])) / size);
                let by = [1.0, r[0], r[1], r[2], r[0] * r[0], r[1] * r[1], r[2] * r[2], r[0] * r[1], r[1] * r[2], r[2] * r[0]];
                (0..30).for_each(|i| sums[i] += by[i / 3] * s.push[i % 3]);
            }
            (sums, j.spots.iter().map(|s| norm(s.push)).sum())
        };
        let boxed = |j: &JointResult| j.spots.iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), s| (std::array::from_fn(|k| lo[k].min(s.at[k])), std::array::from_fn(|k| hi[k].max(s.at[k]))));
        let all: Vec<_> = self.joints.iter().zip(&was.joints).filter(|(j, w)| !j.spots.is_empty() && !w.spots.is_empty()).map(|(j, w)| { let b = boxed(j); (spread(j, b), spread(w, b)) }).collect();
        // (One that passes on hardly anything beside the others says nothing by its own few percent.)
        let most = all.iter().map(|j| j.0.1).fold(1e-300, f64::max);
        let joints = all.iter().map(|((n, own), (w, _))| n.chunks(3).zip(w.chunks(3)).map(|(n, w)| norm([n[0] - w[0], n[1] - w[1], n[2] - w[2]])).fold(0.0, f64::max) / own.max(0.02 * most));
        let hardest = self.bolts.iter().map(|b| b.tension.max(b.shear)).fold(1e-300, f64::max);
        let bolts = self.bolts.iter().zip(&was.bolts).flat_map(|(n, w)| [n.tension - w.tension, n.shear - w.shear]).map(|d| d.abs() / hardest);
        joints.chain(bolts).fold(0.0, f64::max)
    }
}

/// The spots of a joint, to find the one nearest a place.
struct Nearest {
    spots: Vec<P3>,
    /// Which way each faces (none given: no matter).
    faces: Vec<P3>,
    /// In cells twice as wide each time.
    grids: [std::cell::OnceCell<std::collections::HashMap<[i64; 3], Vec<u32>>>; 6],
    cell: f64,
}

impl Nearest {
    /// `area`: of the face they lie on.
    fn of(spots: Vec<P3>, faces: Vec<P3>, area: f64) -> Nearest {
        let cell = (2.0 * (area / spots.len().max(1) as f64).sqrt()).max(1e-6);
        Nearest { spots, faces, cell, grids: Default::default() }
    }

    /// The nearest within a cell or two, and further off only where there is none so near. (Cells are as wide as the spots lie
    /// apart on the whole. Away from a hole with a fine mesh round it they lie much further apart: a tenth of the points there
    /// found none, were taken to press and to grip in full, and a strap under a screw took fifteen rounds for two to come off
    /// its plate again.)
    /// (And of those that face as `n` does: where a lid's rim meets its lip, six points on the lip took after the rim beside them, were
    /// taken to press, and drew it 0.3 mm across to the wall: 23 rounds to come back from that, and eight without.)
    fn at(&self, p: P3, n: P3) -> Option<usize> {
        self.grids.iter().enumerate().find_map(|(k, grid)| {
            let cell = self.cell * (1 << k) as f64;
            let key = |p: P3| p.map(|x| (x / cell).floor() as i64);
            let grid = grid.get_or_init(|| {
                let mut grid: std::collections::HashMap<[i64; 3], Vec<u32>> = Default::default();
                for (i, s) in self.spots.iter().enumerate() {
                    grid.entry(key(*s)).or_default().push(i as u32);
                }
                grid
            });
            let c = key(p);
            let mut best: Option<(f64, u32)> = None;
            for d in 0..27 {
                for &i in grid.get(&[c[0] + d % 3 - 1, c[1] + d / 3 % 3 - 1, c[2] + d / 9 - 1]).into_iter().flatten() {
                    if self.faces.get(i as usize).is_some_and(|f| dot(*f, n) < 0.7) {
                        continue;
                    }
                    let far = norm(sub(self.spots[i as usize], p));
                    if best.is_none_or(|b| (far, i) < b) {
                        best = Some((far, i));
                    }
                }
            }
            best.map(|b| b.1 as usize)
        })
    }
}

/// What a joint carries at its spots (where, how much of it, how hard it presses and what goes sideways), by small cells of
/// where they are: to sum over a patch, one that is all inside counts as it is. (Each spot was held against all others: of
/// 170,000 of them that took a third of the solve.)
struct Cells<'a> {
    held: &'a [(P3, f64, f64, P3)],
    reach: f64,
    wide: f64,
    of: std::collections::BTreeMap<[i64; 3], Cell>,
}

/// Its spots, the box they are in, and what they come to.
struct Cell {
    spots: Vec<u32>,
    lo: P3,
    hi: P3,
    sum: (f64, f64, P3),
}

impl Cells<'_> {
    fn of(held: &[(P3, f64, f64, P3)], reach: f64) -> Cells<'_> {
        let wide = (reach / 6.0).max(1e-6);
        let mut of: std::collections::BTreeMap<[i64; 3], Cell> = Default::default();
        for (i, h) in held.iter().enumerate() {
            let c = of.entry(h.0.map(|x| (x / wide).floor() as i64)).or_insert(Cell { spots: Vec::new(), lo: h.0, hi: h.0, sum: (0.0, 0.0, [0.0; 3]) });
            c.spots.push(i as u32);
            (0..3).for_each(|k| (c.lo[k], c.hi[k]) = (c.lo[k].min(h.0[k]), c.hi[k].max(h.0[k])));
            add(&mut c.sum, &(h.1, h.1 * h.2, h.3.map(|x| h.1 * x)));
        }
        Cells { held, reach, wide, of }
    }
    /// How hard they press and how hard they are sheared within `reach` of each, along each axis.
    fn over_patches(&self) -> Vec<(f64, f64)> {
        let cells: Vec<(&[i64; 3], &Cell)> = self.of.iter().collect();
        let each = crate::pool::runs(cells.len(), 1, |c| {
            let (at, cell) = cells[c];
            // What any of them can reach into. (Two cells more all round: which one a spot is in is rounded one way, how far off it is
            // another.)
            let far = (self.reach / self.wide).ceil() as i64 + 2;
            let mut round: Vec<&Cell> = Vec::new();
            for x in at[0] - far..=at[0] + far {
                for y in at[1] - far..=at[1] + far {
                    round.extend(self.of.range([x, y, at[2] - far]..=[x, y, at[2] + far]).map(|c| c.1));
                }
            }
            cell.spots.iter().map(|&i| self.over_patch(i as usize, &round)).collect::<Vec<_>>()
        });
        let mut out = vec![(0.0, 0.0); self.held.len()];
        for (c, each) in cells.iter().zip(each) {
            c.1.spots.iter().zip(each).for_each(|(&i, x)| out[i as usize] = x);
        }
        out
    }
    fn over_patch(&self, i: usize, round: &[&Cell]) -> (f64, f64) {
        let (p, held) = (self.held[i].0, self.held);
        let on = |q: &P3| (0..3).all(|k| (q[k] - p[k]).abs() <= self.reach);
        let mut t = (0.0, 0.0, [0.0; 3]);
        for c in round {
            if on(&c.lo) && on(&c.hi) {
                add(&mut t, &c.sum);
            } else if (0..3).all(|k| c.lo[k] - p[k] <= self.reach && p[k] - c.hi[k] <= self.reach) {
                for h in c.spots.iter().map(|n| &held[*n as usize]).filter(|h| on(&h.0)) {
                    add(&mut t, &(h.1, h.1 * h.2, h.3.map(|x| h.1 * x)));
                }
            }
        }
        (t.1 / t.0, norm(t.2) / t.0)
    }
}

fn add(t: &mut (f64, f64, P3), x: &(f64, f64, P3)) {
    t.0 += x.0;
    t.1 += x.1;
    (0..3).for_each(|k| t.2[k] += x.2[k]);
}

/// How hard glue is pulled and sheared where that is most, and where, as its data sheet counts it. `area`: of the joint.
fn glue(held: &[(P3, f64, f64, P3)], area: f64) -> (f64, P3) {
    let wide = area.sqrt();
    let (pulled, sheared) = ((PATCH * wide).min(SHEET), (SHEARED * wide).min(SHEET));
    let [pulled, sheared] = [pulled, sheared].map(|reach| Cells::of(held, reach).over_patches());
    pulled.iter().zip(&sheared).map(|(p, s)| ((-p.0).max(0.0).powi(2) + s.1.powi(2)).sqrt()).zip(held).fold((0.0, [0.0; 3]), |t, (x, h)| if x > t.0 { (x, h.0) } else { t })
}

/// How hard a strip of a metal that gives may be pressed, of its yield: the skin under the middle of a strip between
/// round faces, held from spreading along it, is itself at yield then, (1 - 2 nu) of the pressure with nu 0.3, and what
/// has given below it is still shut in (EN 1993-1-8, 3.13.2: 2.5 fy for a pin that has to come out again). All 72
/// bolted plates of Studer and Taras (ETH Zurich, 2024) first moved for good at 1.3 times that and more.
const PRESSED: f64 = 2.5;
/// And how much the whole face may carry, the push over the face seen along it (d t of a pin in its hole): EN 1993-1-8,
/// table 3.10, 0.6 fy d t for such a pin.
const BORNE: f64 = 0.6;
/// How far from the middle of a strip its own pressure is what counts, of half its width: there the von Mises stress
/// under it has fallen to the 2.5th part of the pressure at its middle. And at most, of the radius: what is
/// beside the hole, 1.4 of it from there, carries the part and counts in full.
const UNDER: (f64, f64) = (2.23, 0.9);

/// How far to either side a strip's pressure is taken over, of half its width.
const STEEP: f64 = 0.25;

/// In how many slices along a round face it is looked at how hard each is pressed.
const SLICES: usize = 8;

/// For each part, where another presses on it along a strip of a round face, as a pin does in its hole. (Not on a flat
/// face: at the edge of what stands on one the pressure has no finite value.) `ways`: under 0 where the points of a joint
/// are on its second part, across from the first.
fn strips(points: &[Point], joints: &[Joint], got: &[JointResult], ways: &[f64], u: &[f64], bodies: &[FeaProblem]) -> Vec<fea::Strips> {
    let mut out: Vec<fea::Strips> = (0..bodies.len()).map(|_| Default::default()).collect();
    let face = |part: usize, tri: u32| bodies[part].options.surface.as_ref().map_or(0, |s| s.0.face_of(tri));
    let mut found: Vec<([usize; 2], Vec<&Point>, f64)> = Vec::new();
    for (j, (joint, _)) in joints.iter().zip(got).enumerate().filter(|j| !j.1.0.glued && j.1.1.press > 0.0) {
        // Face by face: a plate on a pin that also lies on the pin's collar is pressed on a round face and on a flat one.
        // (All in one that was no round face, and the pin counted as if nothing were known of it.)
        let mut faces: std::collections::BTreeMap<(u32, u32), Vec<&Point>> = Default::default();
        let parts = if ways[j] < 0.0 { [joint.parts.1, joint.parts.0] } else { [joint.parts.0, joint.parts.1] };
        for p in points.iter().filter(|p| p.joint == j) {
            faces.entry((face(parts[0], p.of[0]), face(parts[1], p.of[1]))).or_default().push(p);
        }
        found.extend(round_faces(faces.into_values()).into_iter().map(|(of, r)| (parts, of, r)));
    }
    for (parts, of, radius) in found {
        let press = |p: &Point| if p.on { (-p.k * (p.gap + dot(p.apart(u), p.n))).max(0.0) } else { 0.0 };
        // By cells a few spots wide, as [`pressed`] has them: one by one they say nothing.
        let cell = (2.0 * (of.iter().map(|p| p.area).sum::<f64>() / of.len() as f64).sqrt()).max(1e-6);
        let mut cells: std::collections::BTreeMap<[i64; 3], (f64, f64, P3)> = Default::default();
        for p in &of {
            let c = cells.entry(p.at.map(|x| (x / cell).floor() as i64)).or_insert((0.0, 0.0, [0.0; 3]));
            c.0 += if press(p) > 0.0 { p.area } else { 0.0 };
            c.1 += p.area;
            (0..3).for_each(|k| c.2[k] += p.area * p.at[k]);
        }
        let full = cells.values().filter(|c| c.1 >= 0.25 * cell * cell);
        let (on, free): (Vec<_>, Vec<_>) = full.map(|c| (c.0 > 0.5 * c.1, c.2.map(|x| x / c.1))).partition(|c| c.0);
        // Narrower than the mesh can show, as under a light load: a pin of 6 with 20 N on it was solved finer and finer for a spike in
        // its skin, and "not proven" in the end. (A cell of it here and there presses all through, and says nothing of how wide it is.)
        if let Some((counts, half, at)) = narrow(&of, &press, u, radius, parts.map(|i| &bodies[i].material)).filter(|n| n.1 < 1.5 * cell) {
            for i in parts {
                if out[i].counts.is_none_or(|c| counts > c.value) {
                    (out[i].counts, out[i].hard) = (Some(fea::Peak { value: counts, at }), Vec::new());
                }
            }
            let reach = (UNDER.0 * half).max(2.0 * cell).min(UNDER.1 * radius);
            // (All along it: of so narrow a one a spot presses here and there, and between them its spike is there as well.)
            let on: Vec<&&Point> = of.iter().filter(|p| press(p) > 0.0).collect();
            let way = unit(on.iter().fold([0.0; 3], |t, p| std::array::from_fn(|k| t[k] + press(p) * p.n[k] * p.area)));
            let beside = |p: &Point| on.iter().any(|q| norm(sub(q.at, p.at)) <= 0.5 * radius);
            for p in of.iter().filter(|p| press(p) > 0.0 || radius * dot(p.n, way).clamp(-1.0, 1.0).dacos() <= cell && beside(p)) {
                out[parts[0]].gives.spots.push((p.at, reach));
                out[parts[1]].gives.spots.push((p.across(), reach));
            }
            continue;
        }
        if on.is_empty() {
            continue;
        }
        if free.is_empty() {
            continue;
        }
        let bare = Near::new(free.iter().map(|f| (f.1, 0.0)).collect());
        let off = |p: P3| bare.nearest(p);
        let round: Vec<f64> = crate::pool::runs(on.len(), 16, |k| off(on[k].1));
        let middle = Near::new(on.iter().zip(&round).map(|(c, r)| (c.1, *r)).collect());
        // What it is pushed with, and the face that could take it, seen along that.
        let push = of.iter().fold([0.0; 3], |t, p| std::array::from_fn(|k| t[k] + press(p) * p.n[k] * p.area));
        let way = unit(push);
        let seen = of.iter().map(|p| dot(p.n, way).max(0.0) * p.area).sum::<f64>();
        let held: Vec<(P3, f64, f64)> = of.iter().filter(|p| press(p) > 0.0).map(|p| (p.at, p.area, press(p))).collect();
        let patches = by_patches(&held, axis_of(&of), (STEEP * round.iter().fold(0.0, |t, r| r.max(t))).max(0.5 * cell));
        let hardest = patches.iter().zip(&held).fold((0.0, [0.0; 3]), |t, (&x, h)| if x > t.0 { (x, h.0) } else { t });
        let whole = if seen > 0.0 { norm(push) / seen / BORNE } else { f64::INFINITY };
        let skin = (hardest.0 / PRESSED).max(whole);
        // A pin held at one end leans, and lies on the edge of its hole. That edge gives, and more of the hole takes its share.
        let (borne, by) = balanced(&of, &press, &patches, push, radius);
        let counts = skin.min(borne);
        let hard: Vec<P3> = if skin > whole && skin <= borne { patches.iter().zip(&held).filter(|(x, _)| **x >= fea::HOT * hardest.0).map(|(_, h)| h.0).collect() } else { Vec::new() };
        for i in parts {
            if out[i].counts.is_none_or(|c| counts > c.value) {
                out[i].counts = Some(fea::Peak { value: counts, at: hardest.1 });
                out[i].hard = hard.clone();
            }
        }
        let pressed: Vec<&&Point> = of.iter().filter(|p| press(p) > 0.0).collect();
        let reaches: Vec<f64> = crate::pool::runs(pressed.len(), 64, |k| {
            let p = pressed[k];
            let half = middle.furthest(p.at, 2.0);
            // (A spot beside the middle reaches less far by as much as it lies beside it.)
            let reach = (UNDER.0 * half).min(UNDER.1 * radius) - (half - off(p.at).min(half));
            // (What has given beside such an edge is about as wide as what then carries it is long; nothing has where it lay evenly.)
            if borne < skin { reach.max(by.min(UNDER.1 * radius) * (1.0 - borne / skin)) } else { reach }
        });
        for (p, reach) in pressed.into_iter().zip(reaches) {
            if reach > 0.0 {
                out[parts[0]].gives.spots.push((p.at, reach));
                out[parts[1]].gives.spots.push((p.across(), reach));
            }
        }
    }
    out
}

/// How hard the metal under a screw's head may be pressed, of its yield, as its mean over a quarter of the way round. (VDI 2230:2015, table A9, as
/// Bossard's design guide of 2025 gives it: from as much as the metal breaks at, for EN AW-7075, to half as much again, S235 490 MPa and S355 760. Every
/// metal there takes this, and steel for building where it may not even be dented, at 0.7 of those.)
const SEATED: f64 = 1.1;

/// How deep that goes, of how wide the ring is that the head presses on. What is further in is judged as it is.
const SEAT_DEEP: f64 = 0.5;

/// What goes through the flat spots each part is pressed or glued to others at, as a whole. (A weld's beads are judged by what they carry.)
/// Over all of the face the two lie on each other with: of a pipe in its seat what presses is a place here and there, each of them as good as flat, and
/// one of less than a mm2 had 2617 MPa.
fn sheared_at_joints(points: &[Point], joints: &[Joint], u: &[f64], parts: usize) -> Vec<Vec<crate::patches::Sheared>> {
    let mut out: Vec<Vec<crate::patches::Sheared>> = vec![Vec::new(); parts];
    for (j, joint) in joints.iter().enumerate().filter(|(_, j)| !j.welded && j.seam.is_none()) {
        let all: Vec<&Point> = points.iter().filter(|p| p.joint == j).collect();
        let nodes: Vec<Vec<u32>> = all.iter().map(|p| p.c.iter().filter(|c| c.1 > 0.0).map(|c| c.0).collect()).collect();
        let of = crate::patches::together(all.len(), |i| &nodes[i]);
        // (As it is pulled: with what the first pulls the second.)
        let spots: Vec<crate::patches::Spot> = all.iter().zip(of).map(|(p, of)| {
            let s = p.apart(u);
            let along = dot(s, p.n);
            let push = std::array::from_fn(|k| if p.on { p.k * p.area * (p.grip * (s[k] - along * p.n[k] - p.met[k]) + (along + p.gap) * p.n[k]) } else { 0.0 });
            crate::patches::Spot { of, at: p.at, n: p.n, area: if p.on || p.gap <= ON { p.area } else { 0.0 }, push }
        }).collect();
        let through = crate::patches::sheared(&spots, &[]);
        for i in [joint.parts.0, joint.parts.1] {
            out[i].extend(&through);
        }
    }
    out
}

/// Where the heads and nuts of tightened screws press on metal, in the same way as [`strips`]: the edge of its hole and the edge of the head have a
/// peak of their own there, which gives a little as the screw is tightened for the first time. (An M8 of class 8.8 tightened to 15 kN, as is usual,
/// on a strap of S235 had 442 MPa there for a pressure of 217, and was said to hold half of it.)
#[allow(clippy::too_many_arguments)]
fn seated(points: &[Point], joints: &[Joint], heads: &[Head], bolts: &[Bolt], ways: &[f64], u: &[f64], bodies: &[FeaProblem], out: &mut [fea::Strips]) {
    /// Of a plastic it would creep.
    const METAL: f64 = 3e4;
    const ROUND: usize = 32;
    let metal = |part: usize| bodies[part].material.stiffness()[2][2] > METAL;
    for b in bolts.iter().filter(|b| !b.nut && b.bore == 0.0 && b.thread > 0.0 && metal(b.parts.1)) {
        let at = |t: f64| -> P3 { std::array::from_fn(|k| b.head[k] + t * b.way[k]) };
        // (From its mouth on, which a facet may have a hair off.)
        out[b.parts.1].gives.teeth.push((at(b.free - 0.01 * b.d), at(b.free + b.thread), 0.5 * b.d));
    }
    for h in heads.iter().filter(|h| metal(h.on)) {
        let Some(j) = joints.iter().position(|j| j.parts == (h.on, h.part)) else { continue };
        let b = &bolts[h.bolt];
        let (e, f) = beside(b.way);
        let first = ways[j] >= 0.0;
        // (Of each place on what it presses: where, how far from the screw's axis, which way round, and how hard.)
        let spots: Vec<(P3, f64, usize, f64, f64)> = points.iter().filter(|p| p.joint == j).map(|p| {
            let at = if first { p.at } else { p.across() };
            let d = sub(at, b.head);
            let (x, y) = (dot(d, e), dot(d, f));
            let turn = (y.datan2(x) / std::f64::consts::TAU + 1.0) * ROUND as f64;
            let press = if p.on { (-p.k * (p.gap + dot(p.apart(u), p.n))).max(0.0) } else { 0.0 };
            (at, (x * x + y * y).sqrt(), turn as usize % ROUND, p.area, press * p.area)
        }).collect();
        let (near, far) = spots.iter().fold((f64::INFINITY, 0.0f64), |(a, b), s| (a.min(s.1), b.max(s.1)));
        let mut by = [(0.0, 0.0); ROUND];
        spots.iter().for_each(|s| { by[s.2].0 += s.3; by[s.2].1 += s.4 });
        let quarter = |k: usize| { let (a, f) = (0..ROUND / 4).fold((0.0, 0.0), |t, i| { let b = by[(k + i) % ROUND]; (t.0 + b.0, t.1 + b.1) }); if a > 0.0 { f / a } else { 0.0 } };
        let (most, k) = (0..ROUND).map(|k| (quarter(k), k)).fold((0.0, 0), |t, x| if x.0 > t.0 { x } else { t });
        if most <= 0.0 {
            continue;
        }
        let turn = (k + ROUND / 8) as f64 / ROUND as f64 * std::f64::consts::TAU;
        let along = spots.iter().map(|s| dot(sub(s.0, b.head), b.way)).sum::<f64>() / spots.len() as f64;
        let at: P3 = std::array::from_fn(|i| b.head[i] + along * b.way[i] + 0.5 * (near + far) * (turn.dcos() * e[i] + turn.dsin() * f[i]));
        let o = &mut out[h.on];
        if o.counts.is_none_or(|c| most / SEATED > c.value) {
            (o.counts, o.hard) = (Some(fea::Peak { value: most / SEATED, at }), Vec::new());
        }
        o.gives.spots.extend(spots.iter().map(|s| (s.0, SEAT_DEEP * (far - near))));
    }
}

/// The same of a strip narrower than the mesh shows, as Hertz has it for a round face in a round one: how hard it is pressed as
/// [`Strips::counts`], half of how wide it is, and where. How much rounder the pin is than its hole is read off
/// how the two part beside the strip.
fn narrow(of: &[&Point], press: &dyn Fn(&Point) -> f64, u: &[f64], radius: f64, made: [&fea::Elastic; 2]) -> Option<(f64, f64, P3)> {
    let push = of.iter().fold([0.0; 3], |t, p| std::array::from_fn(|k| t[k] + press(p) * p.n[k] * p.area));
    let (force, way) = (norm(push), unit(push));
    let (borne, long) = balanced(of, press, &vec![0.0; of.len()], push, radius);
    if !borne.is_finite() {
        return None;
    }
    // Apart by play (1 - cos) round from where it presses.
    let (mut n, mut x, mut y, mut xx, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in of.iter().filter(|p| dot(p.n, way) > 0.0) {
        let (a, b) = (1.0 - dot(p.n, way), p.gap + dot(p.apart(u), p.n));
        n += p.area;
        x += p.area * a;
        y += p.area * b;
        xx += p.area * a * a;
        xy += p.area * a * b;
    }
    let play = (n * xy - x * y) / (n * xx - x * x);
    let gives = made.iter().map(|m| (1.0 - m.gets_narrower(way).powi(2)) / m.stiff_along(way)).sum::<f64>();
    // (`radius` is the pin's where the spots are on it, whose way is into what they are on, and else the hole's.)
    let (mut all, mut at, mut n, mut out) = (0.0, [0.0; 3], [0.0; 3], 0.0);
    for p in of {
        all += p.area;
        out += p.area * dot(p.at, p.n);
        (0..3).for_each(|k| (at[k], n[k]) = (at[k] + p.area * p.at[k], n[k] + p.area * p.n[k]));
    }
    let other = if out * all < dot(at, n) { radius + play } else { radius - play };
    let (each, rounder) = (force / long, play / (radius * other));
    if !(rounder > 0.0 && gives > 0.0) {
        return None;
    }
    let pi = std::f64::consts::PI;
    let (hard, half) = ((each * rounder / (pi * gives)).sqrt(), (4.0 * each * gives / (pi * rounder)).sqrt());
    let at = of.iter().map(|p| (press(p), p.at)).fold((0.0, [0.0; 3]), |t, p| if p.0 > t.0 { p } else { t }).1;
    Some(((hard / PRESSED).max(borne), half, at))
}

/// How hard each spot that presses (where, how much of the face it is, how hard) is pressed as a patch round it carries it, as
/// in [`JointResult::hardest`]. But across the strip, which goes along `axis`, no farther than `beside`, where the pressure is still
/// within a fiftieth of that in the middle: a strip 100 long and 3 wide was read over all of its width, a fifth too low.
///
/// (By cells along the strip, as [`Cells`]: one that is all inside counts as it is. 190,000 spots against each other took
/// most of what it takes to solve a seat with a rounded rim.)
fn by_patches(held: &[(P3, f64, f64)], axis: P3, beside: f64) -> Vec<f64> {
    struct Cell {
        spots: Vec<u32>,
        lo: P3,
        hi: P3,
        sum: (f64, f64),
    }
    let reach = PATCH * held.iter().map(|h| h.1).sum::<f64>().sqrt();
    let side = unit(cross(axis, if axis[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let up = cross(axis, side);
    let wide = [beside / 3.0, beside / 3.0, reach / 6.0].map(|w| w.max(1e-6));
    let turned = |p: P3| [dot(p, side), dot(p, up), dot(p, axis)];
    let cell = |p: P3| -> [i64; 3] { std::array::from_fn(|k| (p[k] / wide[k]).floor() as i64) };
    let mut cells: std::collections::BTreeMap<[i64; 3], Cell> = Default::default();
    for (i, h) in held.iter().enumerate() {
        let c = cells.entry(cell(turned(h.0))).or_insert(Cell { spots: Vec::new(), lo: h.0, hi: h.0, sum: (0.0, 0.0) });
        c.spots.push(i as u32);
        (0..3).for_each(|k| (c.lo[k], c.hi[k]) = (c.lo[k].min(h.0[k]), c.hi[k].max(h.0[k])));
        c.sum = (c.sum.0 + h.1, c.sum.1 + h.1 * h.2);
    }
    // How far apart along the axis two can be that are within reach along x, y and z.
    let along = reach * axis.iter().map(|x| x.abs()).sum::<f64>();
    crate::pool::runs(held.len(), 64, |i| {
        let p = held[i].0;
        let near = |h: &&(P3, f64, f64)| {
            let d = sub(h.0, p);
            let along = dot(d, axis);
            d.iter().all(|x| x.abs() <= reach) && dot(d, d) - along * along <= beside * beside
        };
        let on = |q: &P3| (0..3).all(|k| (q[k] - p[k]).abs() <= reach);
        let (c, by) = (turned(p), [beside, beside, along]);
        // (A cell more all round: which one a spot is in is rounded one way, how far off it is another.)
        let [lo, hi] = [-1.0, 1.0].map(|s| { let c = cell(std::array::from_fn(|k| c[k] + s * by[k])); c.map(|x| x + s as i64) });
        let mut t = (0.0, 0.0);
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                // (The corner of it that is furthest from here across the strip.)
                let far = [(x, 0), (y, 1)].map(|(x, k)| (x as f64 * wide[k] - c[k]).abs().max(((x + 1) as f64 * wide[k] - c[k]).abs()));
                let across = far[0] * far[0] + far[1] * far[1] <= beside * beside * (1.0 - 1e-9);
                for c in cells.range([x, y, lo[2]]..=[x, y, hi[2]]).map(|c| c.1) {
                    if across && on(&c.lo) && on(&c.hi) {
                        t = (t.0 + c.sum.0, t.1 + c.sum.1);
                    } else {
                        t = c.spots.iter().map(|&n| &held[n as usize]).filter(near).fold(t, |t, h| (t.0 + h.1, t.1 + h.1 * h.2));
                    }
                }
            }
        }
        t.1 / t.0
    })
}

/// The axis of a round face: what no spot of it faces along.
fn axis_of(of: &[&Point]) -> P3 {
    let mut n = [0.0; 6];
    for p in of {
        for (k, (i, j)) in [(0, 0), (1, 1), (2, 2), (1, 2), (0, 2), (0, 1)].into_iter().enumerate() {
            n[k] += p.area * p.n[i] * p.n[j];
        }
    }
    let (w, v) = fea::sym_eigen(3, &[n[0], n[5], n[4], n[5], n[1], n[3], n[4], n[3], n[2]]);
    let least = (0..3).min_by(|&a, &b| w[a].total_cmp(&w[b])).expect("three");
    std::array::from_fn(|k| v[least][k])
}

/// How hard a round face is pressed (as [`Strips::counts`]) if the push lay evenly on as much of its length as is in balance with
/// it, twice as long as the push is from the nearer end, seen along the push; and how long that is. What is in balance and nowhere
/// over what the metal bears holds, however it lay before it gave, and the pin is bent no more by it, as the push stays where
/// it is. `patches`: how hard each spot that presses is pressed. No limit where it is pressed two ways, as by a pin that rocks:
/// that takes more than balance along the push.
fn balanced(of: &[&Point], press: &dyn Fn(&Point) -> f64, patches: &[f64], push: P3, radius: f64) -> (f64, f64) {
    let none = (f64::INFINITY, 0.0);
    let axis = axis_of(of);
    let (force, way) = (norm(push), unit(push));
    if !(force > 0.0) || dot(way, axis).abs() > 0.1 {
        return none;
    }
    let side = unit(cross(axis, way));
    let (from, to) = of.iter().map(|p| dot(p.at, axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |a, z| (a.0.min(z), a.1.max(z)));
    let (mut all, mut at, mut aside) = (0.0, 0.0, 0.0);
    for p in of {
        let f = press(p) * p.area;
        let (along, z) = (f * dot(p.n, way), dot(p.at, axis) - from);
        all += along.abs();
        at += along * z / force;
        aside += f * dot(p.n, side) * z;
    }
    let long = (2.0 * at.min(to - from - at)).min(to - from);
    if long <= 0.0 || all > 1.05 * force || aside.abs() > 0.1 * force * (to - from) {
        return none;
    }
    // How hard its skin is pressed goes as the root of what each mm of it carries (Hertz, for a round face on a round one): by what
    // that comes to in the slice in the middle of them all, by what they carry. (At the edge itself it is more, and that is what gives.)
    let mut slices = [(0.0, 0.0f64); SLICES];
    let thick = (to - from) / SLICES as f64;
    for (p, &hard) in of.iter().filter(|p| press(p) > 0.0).zip(patches) {
        let s = &mut slices[(((dot(p.at, axis) - from) / thick) as usize).min(SLICES - 1)];
        s.0 += press(p) * p.area * dot(p.n, way) / thick;
        s.1 = s.1.max(hard);
    }
    let mut each: Vec<(f64, f64)> = slices.iter().filter(|s| s.0 > 0.0).map(|s| (s.1 / s.0.sqrt(), s.0)).collect();
    each.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut left = 0.5 * each.iter().map(|e| e.1).sum::<f64>();
    let middle = each.iter().find(|e| {
        left -= e.1;
        left <= 0.0
    });
    let skin = middle.map_or(0.0, |e| e.0) * (force / long).sqrt();
    ((force / (2.0 * radius * long) / BORNE).max(skin / PRESSED), long)
}

/// Those of these faces that are round, each with its radius: all of them as one where they are one, as the two halves of a
/// hole.
fn round_faces<'a>(faces: impl Iterator<Item = Vec<&'a Point>>) -> Vec<(Vec<&'a Point>, f64)> {
    let round = |of: &[&Point]| radius(&of.iter().map(|p| (p.at, p.n)).collect::<Vec<_>>());
    let of: Vec<(Vec<&Point>, f64)> = faces.filter_map(|of| round(&of).map(|r| (of, r))).collect();
    let all: Vec<&Point> = of.iter().flat_map(|f| f.0.iter().copied()).collect();
    match round(&all) {
        Some(r) => vec![(all, r)],
        None => of,
    }
}

/// The radius of the round face these spots are on, by where each is and which way it faces. None: it is not round.
fn radius(of: &[(P3, P3)]) -> Option<f64> {
    let &(at, n) = of.first()?;
    let ways: std::collections::BTreeSet<[i64; 3]> = of.iter().map(|p| p.1.map(|x| (50.0 * x).round() as i64)).collect();
    // (A block in a corner has a few ways it faces, and no more.)
    if ways.len() < 8 {
        return None;
    }
    // On a round face a spot that faces so much another way lies the radius times as far off.
    let turned = |p: &(P3, P3)| { let d = sub(p.1, n); (dot(sub(p.0, at), d), dot(d, d)) };
    let (x, w) = of.iter().map(turned).fold((0.0, 0.0), |t, d| (t.0 + d.0, t.1 + d.1));
    let r = x / w.max(1e-300);
    let out: f64 = of.iter().map(turned).map(|d| (d.0 - r * d.1).abs()).sum();
    (r.is_finite() && out <= 0.05 * r.abs() * w).then_some(r.abs())
}

/// How many elements the half of what presses is wide, at the least, where a part is judged by its skin
/// there. (What rubbing makes of that skin falls off within an eighth of that half to either side of where
/// a pin lies, and to half of it a twelfth of that half under the skin. With eight, a pin of 12 that is
/// pressed on 1.5 each way read 125 MPa as it lay and 127 turned a quarter; with two or three, 103.)
const ACROSS: f64 = 8.0;

/// The same where what it is judged by is how hard it is pressed there, which is even over the elements that the
/// stress of the skin is not.
const PRESSED_ACROSS: f64 = 4.0;

/// How far round a place that a part is judged at what presses has to be as fine, of half of how wide it presses.
const BESIDE: f64 = 1.0;

/// Those places, each with how small the elements there have to be, and what presses (`on`) so near one of them that it
/// makes what is read there. (A pin that leans lies on the edge of its hole, and the lug pulls hardest to either side of
/// that. Only there were its elements asked for: with those of the pin still 0.4 where it lay, the lug read 700 MPa on two
/// meshes and was called settled, where it has over 830.)
fn with_beside(mut places: Vec<(P3, f64)>, on: &[P3]) -> Vec<(P3, f64)> {
    let near = |c: P3| places.iter().filter(|p| norm(sub(c, p.0)) <= BESIDE * ACROSS * p.1).map(|p| p.1).reduce(f64::min);
    let more: Vec<(P3, f64)> = on.iter().filter_map(|&c| near(c).map(|fine| (c, fine))).collect();
    places.extend(more);
    places
}

/// Where a part is judged at a face that another came to press on as the loads went on: those places, for
/// the [`Read`]s of both, each with how small the elements there have to be; and for each part, the parts
/// that press on it so. (A pin with play lies in its hole along a strip a few elements wide and is rubbed
/// there as the strip widens, the one way on one side of where it lies and the other way on the other. That
/// makes the stress of its skin, and it is read right only when the elements of both are small beside the
/// strip: with the pin's alone ever finer round its peak, the same pin came to 143 MPa as it lay and to 103
/// turned a quarter, both called settled. Not where the faces lay on each other from the start: a block
/// under a screwed plate read 17.4 MPa with 19 thousand elements and with 204 thousand.)
fn pressed(bodies: &[FeaProblem], now: &AssemblyResult, reads: &mut [Read]) -> Vec<Vec<usize>> {
    let mut under = vec![Vec::new(); bodies.len()];
    let hot: Vec<Vec<(P3, f64)>> = reads.iter_mut().map(|r| std::mem::take(&mut r.nearly).into_iter().map(|p| (p, ACROSS)).chain(std::mem::take(&mut r.hard).into_iter().map(|p| (p, PRESSED_ACROSS))).collect()).collect();
    for joint in now.joints.iter().filter(|j| !j.glued && !(hot[j.parts.0].is_empty() && hot[j.parts.1].is_empty())) {
        // (Most of what presses in the end did not yet at the end of the first step, which only closes the play.)
        let on = |late: bool| joint.spots.iter().filter(|s| s.press > 0.0 && (!late || s.steps > 1 && s.steps & 1 == 0)).map(|s| s.area).sum::<f64>();
        if on(true) <= 0.5 * on(false) {
            continue;
        }
        // The spots by cells a few of them wide, and how much of each presses. (One by one they say nothing:
        // where two meshes lie on each other there are slivers that do not press in the middle of what does.)
        let cell = (2.0 * (joint.spots.iter().map(|s| s.area).sum::<f64>() / joint.spots.len().max(1) as f64).sqrt()).max(1e-6);
        let cell_of = |p: P3| p.map(|x| (x / cell).floor() as i64);
        let mut cells: std::collections::BTreeMap<[i64; 3], (f64, f64, P3)> = Default::default();
        for s in &joint.spots {
            let c = cells.entry(cell_of(s.at)).or_insert((0.0, 0.0, [0.0; 3]));
            c.0 += if s.press > 0.0 { s.area } else { 0.0 };
            c.1 += s.area;
            (0..3).for_each(|k| c.2[k] += s.area * s.at[k]);
        }
        let full = cells.values().filter(|c| c.1 >= 0.25 * cell * cell);
        let (on, free): (Vec<_>, Vec<_>) = full.map(|c| (c.0 > 0.5 * c.1, c.2.map(|x| x / c.1))).partition(|c| c.0);
        // (Where all of it presses, nothing is narrow.)
        if on.is_empty() || free.is_empty() {
            continue;
        }
        // How far round each cell all of it presses.
        let round: Vec<f64> = crate::pool::runs(on.len(), 16, |k| free.iter().map(|f| norm(sub(f.1, on[k].1))).fold(f64::INFINITY, f64::min));
        for (i, o) in [joint.parts, (joint.parts.1, joint.parts.0)] {
            let places: Vec<(P3, f64)> = hot[i]
                .iter()
                .filter(|&&(p, _)| {
                    // (On the face itself, not under it.)
                    let c = cell_of(p);
                    let by = (0..27).filter_map(|d| cells.get(&[c[0] + d % 3 - 1, c[1] + d / 3 % 3 - 1, c[2] + d / 9 - 1])).fold((0.0, 0.0), |t, c| (t.0 + c.0, t.1 + c.1));
                    by.0 > 0.5 * by.1
                })
                // (Half of how wide it presses at a place: the largest such round that the place lies in, or no
                // further from than it is wide. The edge of what presses is ragged, and in a notch of it only a
                // tiny one fits: 0.07 on a strip of 2.2 each way, which asked for more elements than there is
                // room for.)
                .map(|&(p, across)| (p, (0..on.len()).filter(|&c| norm(sub(on[c].1, p)) <= 2.0 * round[c]).map(|c| round[c]).fold(0.0, f64::max) / across))
                .filter(|p| p.1 > 0.0)
                .collect();
            if places.is_empty() {
                continue;
            }
            if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                let wide = places.iter().map(|p| p.1);
                eprintln!("    part {i} is judged where part {o} presses on it: {} places, elements of {:.3} to {:.3}", places.len(), wide.clone().fold(f64::INFINITY, f64::min), wide.fold(0.0, f64::max));
            }
            let places = with_beside(places, &on.iter().map(|c| c.1).collect::<Vec<_>>());
            reads[i].presses(&bodies[i], &places);
            reads[o].presses(&bodies[o], &places);
            under[i].push(o);
        }
    }
    under
}

/// What still changes sides of a joint that is all but left by what it joins, over all that pushes: as good
/// as none.
const FAINTLY: f64 = 0.003;

/// A part that holds its loads as many times over is as good as not loaded.
const MANY: f64 = 100.0;

/// A part that goes no more than this of what goes furthest is not one of those that buckle.
pub const STAYS: f64 = 0.05;

/// How the parts buckle as they are joined at the end of a solve: what presses on each other stays so.
#[allow(clippy::too_many_arguments)]
fn buckles(models: &[&Model], bodies: &[FeaProblem], heads: &[Head], judges: &[&Judge], from: &[u32], proj: &[[f64; 9]], nodes: &[P3], system: &System, by_factor: &dyn Fn() -> Option<System>, spine: Option<&crate::spine::Spine>, u: &[f64], enough: f64, deadline: Instant, budget: Duration) -> Result<Buckled, FeaError> {
    use crate::buckling::{BucklingOptions, Pressed, by_node, furthest, geometric_stiffness, lowest, no_more_than};
    let of = |i: usize| 3 * from[i] as usize..3 * from[i + 1] as usize;
    let stresses = |i: usize, u: &[f64]| fea::element_stresses(&models[i].mesh, &models[i].d, &by_node(&u[of(i)]), models[i].threads);
    let pressed: Vec<_> = (0..models.len()).map(|i| { let es = stresses(i, u); geometric_stiffness(models[i], &no_more_than(fea::hardest(judges[i], &bodies[i], &models[i].mesh, &es), es)) }).collect();
    let presses = |x: &[f64], y: &mut [f64]| {
        for (i, k) in pressed.iter().enumerate() {
            crate::sparse::par_mul(k, &x[of(i)], &mut y[of(i)], models[i].threads);
        }
        y.iter_mut().for_each(|v| *v = -*v);
    };
    let rough = std::cell::Cell::new(0.0f64);
    // (What touches what stays as it is from here on: one factor does for all of the search, where steps
    // took ten seconds over each of its fifty solves.)
    let factor: std::cell::OnceCell<Option<System>> = Default::default();
    let solve = |b: &[f64], x: &mut [f64]| {
        let opts = CgOptions { tol: 1e-7, max_iter: 3000, deadline: Some(deadline), threads: 0 };
        let r = if let Some(f) = factor.get_or_init(by_factor) {
            f.solve(b, x, &opts, false)
        } else {
            let aid = |each: Each, r: &[f64], z: &mut [f64]| { spine.iter().for_each(|s| s.go(each, nodes, r, z)) };
            system.solve_with(b, x, &opts, false, spine.is_some().then_some(&aid))
        };
        rough.set(rough.get().max(r.rel_residual));
        r
    };
    let stands = |s: f64, b: &[f64]| {
        let aid = |each: Each, r: &[f64], z: &mut [f64]| { spine.iter().for_each(|s| s.go(each, nodes, r, z)) };
        let more = |each: Each, x: &[f64], y: &mut [f64]| pressed.iter().enumerate().for_each(|(i, k)| crate::buckling::pressed(k, s, each, &x[of(i)], &mut y[of(i)]));
        system.stands(b, &more, spine.is_some().then_some(&aid), &CgOptions { tol: crate::buckling::SHOWN, max_iter: 1500, deadline: Some(deadline), threads: 0 })
    };
    // (Where a factor does it, its steps cost next to nothing.)
    let quick = |u: &[f64], b: &[&[f64]]| {
        if factor.get_or_init(by_factor).is_some() {
            return None;
        }
        let aid = |each: Each, r: &[f64], z: &mut [f64]| { spine.iter().for_each(|s| s.go(each, nodes, r, z)) };
        let more = |each: Each, x: &[f64], y: &mut [f64]| pressed.iter().enumerate().for_each(|(i, k)| crate::buckling::pressed(k, -1.0, each, &x[of(i)], &mut y[of(i)]));
        system.gives(u, b, &more, spine.is_some().then_some(&aid), &CgOptions { tol: crate::buckling::OFF, max_iter: crate::buckling::GIVES, deadline: Some(deadline), threads: 0 })
    };
    let under = |s: f64, b: &[f64], x: &mut [f64]| {
        let aid = |each: Each, r: &[f64], z: &mut [f64]| { spine.iter().for_each(|s| s.go(each, nodes, r, z)) };
        let more = |each: Each, x: &[f64], y: &mut [f64]| pressed.iter().enumerate().for_each(|(i, k)| crate::buckling::pressed(k, s, each, &x[of(i)], &mut y[of(i)]));
        system.under(b, &more, spine.is_some().then_some(&aid), &CgOptions { tol: crate::buckling::LEANS, max_iter: 2000, deadline: Some(deadline), threads: 0 }, Some(x)) == Some(true)
    };
    // (Clear of where the strongest of them breaks; none is asked which of a hundred times it is.)
    let alone: Vec<Option<f64>> = (0..models.len()).map(|i| fea::used(judges[i], &bodies[i], &models[i].mesh, &stresses(i, u)).map(|x| 1.0 / x.max(1e-300))).collect();
    let strongest = alone.iter().flatten().map(|x| x.min(MANY)).fold(1.0, f64::max);
    let found = lowest(&Pressed { presses: &presses, solve: &solve, holds: &|x, y| system.mul(x, y), free: proj, stands: &stands, quick: Some(crate::buckling::Quick { gives: &quick, under: &under }) }, u, &BucklingOptions { enough: Some(enough), clear: Some(enough * strongest), tolerance: 3e-3, ..Default::default() }, deadline).map_err(|e| e.with(budget))?;
    if !found.converged || rough.get() > 1e-4 {
        return Err(FeaError::Unbalanced { residual: rough.get() });
    }
    let each = |x: Option<&Vec<f64>>, f: &dyn Fn(usize, &[f64]) -> f64| -> Vec<f64> { (0..models.len()).map(|i| x.map_or(0.0, |x| f(i, x))).collect() };
    let far = each(found.mode.as_ref(), &|i, x| furthest(&x[of(i)]));
    let most = far.iter().copied().fold(1e-300, f64::max);
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        eprintln!("  assembly: buckles at {:?}{} after {} steps", found.factors, if found.at_least { " or more" } else { "" }, found.steps);
    }
    let hardest = |i: usize, x: &[f64]| fea::hardest(judges[i], &bodies[i], &models[i].mesh, &stresses(i, x));
    let adds = each(found.leans.as_ref(), &hardest);
    let leans: Vec<crate::buckling::Leans> = (0..models.len())
        .map(|i| {
            let Some(added) = &found.leans else { return Default::default() };
            let all: Vec<f64> = u.iter().zip(added).map(|(u, a)| u + a).collect();
            let alone = hardest(i, u).max(1e-300);
            let bends = furthest(&all[of(i)]) / furthest(&u[of(i)]).max(1e-300) - 1.0;
            crate::buckling::Leans { bends: bends.max(0.0), strains: (hardest(i, &all) / alone - 1.0).max(0.0), most: adds[i] / alone }
        })
        .collect();
    let factor = found.factors.first().copied().unwrap_or(f64::INFINITY);
    let goes: Vec<f64> = far.iter().map(|x| x / most).collect();
    // (No one asks how strong a screw's head is, and it bends no more than what it sits on.)
    let will_do = found.leans.is_some() && (0..models.len()).filter(|i| !heads.iter().any(|h| h.part == *i)).all(|i| goes[i] <= STAYS || alone[i].is_some_and(|a| crate::buckling::will_do(factor, &leans[i], a)));
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        eprintln!("  assembly: will do: {will_do}, holds alone {alone:?}, goes {goes:?}, {leans:?}");
    }
    Ok(Buckled {
        factor,
        change: will_do.then_some(crate::buckling::ROUGH),
        will_do,
        at_least: found.at_least,
        goes,
        adds,
        leans,
        under: Vec::new(),
    })
}

/// What each part is judged by, the edges of what is joined to it, and of which joint each of those is.
struct Edges<'b, 'a> {
    judges: &'b [Judge<'a>],
    ends: &'b [Vec<JointRim>],
    of: &'b [Vec<usize>],
    joints: &'b [Joint],
}

impl<'a> Edges<'_, 'a> {
    /// What part `i` is judged by where some of what presses on it does so over less than all of its width: see [`pressed_across`].
    /// (Only where nothing but the loads says where that is: one of the two stands on the other, all one way, and nothing else holds it
    /// or what it carries: a ram in two halves, one on the other, passed at 1.88 for 0.41. What is gripped from two sides presses further in as its edges give: a tongue in a slot, 267 MPa where it bends, had 1121.)
    fn narrowed(&self, i: usize, bodies: &[FeaProblem], bolts: &[Bolt], joints: &[JointResult]) -> Option<Judge<'a>> {
        let ends = &self.ends[i];
        let stands = |j: usize| {
            let all = joints[j].spots.iter().fold(([0.0; 3], 0.0), |(t, by): (P3, f64), s| (std::array::from_fn(|k| t[k] + s.push[k]), by + norm(s.push)));
            // (All that hangs together with `p` but for this joint.)
            let free = |p: usize| {
                let mut with = vec![p];
                let mut k = 0;
                while k < with.len() {
                    let q = with[k];
                    let next = joints.iter().enumerate().filter(|(o, _)| *o != j).map(|(_, r)| r.parts).chain(bolts.iter().flat_map(Bolt::pairs));
                    next.filter_map(|(a, b)| if a == q { Some(b) } else if b == q { Some(a) } else { None }).for_each(|o| if !with.contains(&o) { with.push(o) });
                    k += 1;
                }
                let other = if p == joints[j].parts.0 { joints[j].parts.1 } else { joints[j].parts.0 };
                !with.contains(&other) && with.iter().all(|q| bodies[*q].supports.is_empty())
            };
            (joints[j].glued || norm(all.0) > 0.9 * all.1) && (free(joints[j].parts.0) || free(joints[j].parts.1))
        };
        let spots: Vec<Vec<(P3, f64)>> = joints.iter().enumerate().map(|(j, r)| if self.joints[j].welded || !self.of[i].contains(&j) || !stands(j) { Vec::new() } else { r.spots.iter().filter(|s| r.glued || s.press > 0.0).map(|s| (s.at, s.press * s.area)).collect() }).collect();
        let less = crate::pool::runs(ends.len(), 4, |k| pressed_across(&ends[k], &spots[self.of[i][k]]));
        if less.iter().all(|w| w.is_none()) {
            return None;
        }
        // (And from there along each edge, as [`measure_across`] has it: by how wide it is further on, the tip of a sharp corner was pressed over
        // next to none of that, always. A foot with three corners had 929 MPa beside them for 350 all over.)
        let mut now = ends.clone();
        for j in 0..joints.len() {
            let of: Vec<usize> = (0..ends.len()).filter(|k| self.of[i][*k] == j).collect();
            if of.iter().any(|&k| less[k].is_some()) {
                let (rims, wide): (Vec<JointRim>, Vec<f64>) = of.iter().map(|&k| (ends[k], less[k].unwrap_or(ends[k].here))).unzip();
                along_edges(&rims, &wide, &rims.iter().map(|r| r.here).collect::<Vec<_>>()).into_iter().zip(&of).for_each(|(w, &k)| now[k].across = w.min(ends[k].across));
            }
        }
        Some(self.judges[i].with(&now))
    }
}

/// One solve, on meshes of the given sizes. `before`: what came of it on coarser ones.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn once<'a>(bodies: &[FeaProblem], joints: &[Joint], bolts: &[Bolt], heads: &[Head], opts: &AssemblyOptions, edges: &Edges<'_, 'a>, sizes: Option<Vec<SizeGrid>>, before: Option<&AssemblyResult>, enough: Option<f64>, steps: usize, start: Instant) -> Result<(AssemblyResult, Vec<Read>, Vec<SizeGrid>, Vec<Option<Judge<'a>>>), FeaError> {
    let deadline = start + opts.budget;
    let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
    let out_of_time = |stage: &str| FeaError::OutOfTime { stage: stage.to_string(), budget: opts.budget, used: None };
    if bodies.iter().all(|b| b.supports.is_empty()) {
        return Err(FeaError::NoSupports);
    }
    let grips = fea::grips_of(bodies);
    // (Nothing outside does more than push, and nothing presses them on that.)
    if bodies.iter().flat_map(|b| &b.supports).all(|s| s.kind == fea::SupportKind::Pushes) && grips.iter().flatten().all(|g| *g == 0.0) {
        return Err(FeaError::NoSupports);
    }
    // Each part's mesh, finer round its screws.
    let made = crate::pool::map(bodies.len(), |i| {
        let p = &bodies[i];
        let (lo, hi) = fea::bbox(&p.vertices);
        let volume = crate::tetmesh::enclosed_volume(&p.vertices, &p.triangles).abs();
        let h = p.options.size.unwrap_or_else(|| fea::auto_size(volume, p.options.initial_tets));
        let longest = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
        let given = sizes.as_ref().map(|s| s[i].clone());
        let mut size = given.unwrap_or_else(|| {
            let mut first = SizeGrid::uniform(lo, hi, h, ((longest / (h * 0.5)).ceil() as usize).clamp(4, 96));
            fea::finer_at_patches(p, &mut first);
            first
        });
        for b in bolts {
            let fine = (if p.options.walls >= 4.0 && b.by_hold { 2.5 } else { 0.6 } * b.d).min(h);
            if b.parts.0 == i {
                size.refine_ball(b.head, 1.2 * b.d, fine);
            }
            if b.parts.1 == i {
                size.refine_ball(std::array::from_fn(|k| b.head[k] + b.way[k] * (b.free + 0.5 * b.thread)), if b.nut { 1.2 * b.d } else { 0.5 * b.thread + 0.5 * b.d }, fine);
            }
            for t in b.through.iter().filter(|t| t.0 == i) {
                size.refine_ball(std::array::from_fn(|k| b.head[k] + b.way[k] * t.1), 1.2 * b.d, fine);
            }
        }
        if let Some(h) = heads.iter().find(|h| h.part == i) {
            size = SizeGrid::uniform(lo, hi, 0.25 * bolts[h.bolt].d, 8);
        }
        size.limit_gradation(0.6);
        let mut q = p.clone();
        match fea::build_model_of(&q, &size, Some(deadline), opts.max_tets, Some(&grips[i])) {
            // (No sheet after all: as the solid it is.)
            Err(FeaError::Mesh(_)) if q.options.layer.is_some() => {
                q.options.layer = None;
                fea::build_model_of(&q, &size, Some(deadline), opts.max_tets, Some(&grips[i]))
            }
            m => m,
        }
        .map(|m| (m.0, size, q))
    });
    // (That it is too many pieces is told as it is: the caller tries again with larger ones.)
    let named = |(body, m): (usize, Result<_, FeaError>)| m.map_err(|e| if matches!(e, FeaError::Mesh(crate::tetmesh::MeshError::TooManyElements { .. })) { e } else { FeaError::Of { body, error: Box::new(e) } });
    let made = made.into_iter().enumerate().map(named).collect::<Result<Vec<_>, _>>()?;
    let models: Vec<&Model> = made.iter().map(|m| &m.0).collect();
    if dbg {
        eprintln!("  assembly: {:?} tets at {:?}", models.iter().map(|m| m.mesh.tets.len()).collect::<Vec<_>>(), start.elapsed());
    }
    let mut from = vec![0u32];
    let mut first_tet = vec![0usize];
    for m in &models {
        from.push(from[from.len() - 1] + m.mesh.nodes.len() as u32);
        first_tet.push(first_tet[first_tet.len() - 1] + m.mesh.tets.len());
    }
    let n = from[models.len()] as usize;
    let dim = 3 * n;
    if first_tet[models.len()] > opts.max_tets {
        let estimated = first_tet[models.len()];
        return Err(FeaError::Mesh(crate::tetmesh::MeshError::TooManyElements { estimated, cap: opts.max_tets, suggested_size: 0.0 }));
    }
    let stiff: Vec<f64> = bodies.iter().map(|b| b.material.stiffness()[2][2]).collect();

    let tightened = bolts.iter().any(|b| b.preload > 0.0);

    // Where they meet.
    let mut points: Vec<Point> = Vec::new();
    // Of each joint: 1, or -1 where its second part is the one held against its first.
    let mut ways: Vec<f64> = Vec::new();
    for (j, joint) in joints.iter().enumerate() {
        let (a, b) = joint.parts;
        // (The finer of the two is held against the other.)
        let mean = |m: &Model| m.mesh.boundary.iter().map(|f| fea::face_area_normal(f, &m.mesh.nodes).0).sum::<f64>() / m.mesh.boundary.len() as f64;
        let (a, b) = if mean(models[a]) <= mean(models[b]) { (a, b) } else { (b, a) };
        let way = if a == joint.parts.0 { 1.0 } else { -1.0 };
        ways.push(way);
        let k = FIRM * stiff[a].min(stiff[b]);
        let mut found = across(j, models[a], models[b], (from[a], from[b]), k, if joint.glued { opts.reach.min(GLUED) } else { opts.reach }, joint.seam.as_deref().map(|s| (s, joint.glued)), deadline).map_err(|_| out_of_time("finding where the parts meet"))?;
        if !joint.glued {
            true_gaps(&mut found, &bodies[a], &bodies[b]);
        }
        // (On a finer mesh: what pressed on the one before, most of it does again. Beside a weld, which holds them
        // anyway, nothing does to begin with: begun with all of it pressed, a cover pulled up peeled off ring by ring.)
        let was = before.filter(|_| !joint.glued).map(|b| &b.joints[j].spots).map(|s| (Nearest::of(s.iter().map(|s| s.at).collect(), s.iter().map(|s| s.n).collect(), s.iter().map(|s| s.area).sum()), s));
        // (By how large the elements were asked to be, which changes little from one to the next: by each
        // one's own size the firmer spots took a third more of an even pressure.)
        for p in &mut found {
            p.k /= made[a].1.at(p.at).max(made[b].1.at(p.at));
            let was = was.as_ref().and_then(|(near, spots)| near.at(p.at, p.n.map(|x| way * x)).map(|i| &spots[i]));
            (p.on, p.grip) = if joint.glued { (true, 1.0) } else { was.map_or((p.gap <= TOUCH && joint.seam.is_none(), joint.friction), |s| if tightened { s.tight } else { s.end }) };
            p.ends = was.map(|s| s.end);
            p.tight = was.map_or((false, 0.0), |s| s.tight);
            p.held = joint.glued || p.gap <= TOUCH;
            // (In as many steps as now: what pressed at the end of the one of those that has as much on, or more.)
            p.stepped = was.zip(before.and_then(|b| b.stepped)).map(|(s, had)| if had == steps { s.steps } else { (0..steps).filter(|&k| s.steps >> (k * (had - 1)).div_ceil(steps - 1) & 1 == 1).map(|k| 1 << k).sum() });
            if joint.glued {
                p.gap = 0.0;
            }
        }
        points.extend(found);
    }
    let mut rods: Vec<Rod> = bolts
        .iter()
        .enumerate()
        .map(|(k, b)| {
            let (i, j) = b.parts;
            let off = |p: P3| {
                let r = sub(p, b.head);
                let t = dot(r, b.way);
                (t, norm(std::array::from_fn(|k| r[k] - t * b.way[k])))
            };
            let turns = |p: P3| turn(off(p).0 - b.free, b.d, b.thread, stiff[j]);
            // (A head that is a piece of its own is pulled where its shank runs into it, all through.)
            let own = |end: usize| heads.iter().find(|h| h.bolt == k && h.end == end).map(|h| (h.part, round(models[h.part], |_, _| false, |c| off(c).1 < 0.45 * b.d, None, b.head)));
            let head = round(models[i], |c, n| { let (t, r) = off(c); t.abs() < 0.3 * b.d && r < 1.1 * b.d && dot(n, b.way) < -0.7 }, |c| { let (t, r) = off(c); (0.0..0.5 * b.d).contains(&t) && r < 0.9 * b.d }, Some(&|p: P3| if off(p).1 < 0.5 * b.seats[0] { 1.0 } else { 0.0 }), b.head);
            let hold: P3 = std::array::from_fn(|k| b.head[k] + b.way[k] * (b.free + 0.5 * b.thread));
            let thread = if b.nut { round(models[j], |c, n| { let (t, r) = off(c); (t - b.free).abs() < 0.3 * b.d && r < 1.1 * b.d && dot(n, b.way) > 0.7 }, |c| { let (t, r) = off(c); (b.free - 0.5 * b.d..b.free).contains(&t) && r < 0.9 * b.d }, Some(&|p: P3| if off(p).1 < 0.5 * b.seats[1] { 1.0 } else { 0.0 }), hold) } else { round(models[j], |c, n| { let (t, r) = off(c); t > b.free - b.thread && t < b.free + 2.0 * b.thread && r < (0.8 * b.d).max(0.5 * b.bore + 0.3) && dot(n, b.way).abs() < 0.5 }, |c| { let (t, r) = off(c); (b.free..b.free + b.thread).contains(&t) && r < 0.7 * b.d }, Some(&turns), hold) };
            let (i, head) = own(0).unwrap_or((i, head));
            let (j, thread) = own(1).unwrap_or((j, thread));
            // (Its first turns take the most: a thread twice as deep gives no more for it.)
            let long = (b.free + (0.4 * b.thread).min(0.8 * b.d)).max(b.d);
            let wide = 0.85 * b.d;
            let along = b.e * std::f64::consts::FRAC_PI_4 * wide.powi(2) / long;
            let both = |head: &[(u32, f64)], thread: &[(u32, f64)]| -> Vec<(u32, f64)> { thread.iter().map(|&(v, w)| (from[j] + v, w)).chain(head.iter().map(|&(v, w)| (from[i] + v, -w))).collect() };
            // Pushed sideways between its two ends, which hold it by how they turn as well.
            let beam = heads.iter().any(|h| h.bolt == k && h.end == 0).then(|| {
                let slack = 1.0 + 2.2 * (wide / long).powi(2);
                let side = 0.5 * 12.0 * b.e * std::f64::consts::PI / 64.0 * wide.powi(4) / (long.powi(3) * slack);
                let from_mid = long * (slack / 12.0).sqrt();
                let at = |t: f64| {
                    let p: P3 = std::array::from_fn(|k| b.head[k] + b.way[k] * t);
                    Some(both(&carried(&head, |v| models[i].mesh.nodes[v as usize], p)?, &carried(&thread, |v| models[j].mesh.nodes[v as usize], p)?))
                };
                Some((vec![at(0.5 * long - from_mid)?, at(0.5 * long + from_mid)?], side))
            }).flatten();
            // Turned about itself: a round shank's torsion, G J / L.
            let twist = if beam.is_none() { None } else {
                let e = unit(cross(b.way, if b.way[0].abs() < 0.7 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
                let to = cross(b.way, e);
                let ends = |by: f64| {
                    let p: P3 = std::array::from_fn(|k| b.head[k] + b.way[k] * 0.5 * long + by * wide * e[k]);
                    Some(both(&carried(&head, |v| models[i].mesh.nodes[v as usize], p)?, &carried(&thread, |v| models[j].mesh.nodes[v as usize], p)?))
                };
                ends(0.5).zip(ends(-0.5)).map(|(a, c)| {
                    let mut n: std::collections::BTreeMap<u32, f64> = Default::default();
                    a.into_iter().chain(c.into_iter().map(|(v, w)| (v, -w))).for_each(|(v, w)| *n.entry(v).or_default() += w);
                    let g = b.e / 2.6;
                    Twist { nodes: n.into_iter().collect(), to, stiff: g * std::f64::consts::PI / 32.0 * wide.powi(4) / long / wide.powi(2), most: turns_back(b.d, b.rubs) / wide, gives: 1.0, slips: 0.0, holds: f64::INFINITY }
                })
            };
            let nodes = both(&head, &thread);
            // (Else sideways as much as the plastic round it gives way.)
            let across = if beam.is_some() { 0.0 } else { 0.5 * stiff[i].min(stiff[j]) * b.d };
            let (sides, side) = beam.unwrap_or_default();
            // (The part under its head, what it goes through on the way, and the one a nut pulls on, which has such a
            // hole as well. Where its two ends are held to each other straight, only what is between them has play.)
            let (head_on, nut_on) = (Some(b.parts.0).filter(|_| !sides.is_empty()), Some(b.parts.1).filter(|_| !sides.is_empty() && b.nut));
            let stops = head_on.into_iter().chain(b.through.iter().map(|t| t.0)).map(|q| (q, false)).chain(nut_on.map(|q| (q, true))).filter_map(|(q, ends)| {
                let mut wall: std::collections::BTreeMap<u32, (f64, P3)> = Default::default();
                let (mut all, mut wide, mut deep) = (0.0, 0.0, 0.0);
                for f in &models[q].mesh.boundary {
                    let (a, n, c) = fea::face_area_normal(f, &models[q].mesh.nodes);
                    let (t, r) = off(c);
                    let out: P3 = std::array::from_fn(|k| (c[k] - b.head[k] - t * b.way[k]) / r.max(1e-9));
                    if (0.0..b.free).contains(&t) && (0.4 * b.d..0.9 * b.d).contains(&r) && dot(n, out) < -0.7 {
                        (all, wide, deep) = (all + a, wide + a * r, deep + a * t);
                        for &v in &f.v[3..] {
                            let w = wall.entry(from[q] + v).or_insert((0.0, [0.0; 3]));
                            w.0 += a;
                            (0..3).for_each(|k| w.1[k] += a * n[k]);
                        }
                    }
                }
                if all <= 0.0 {
                    return None;
                }
                let at: P3 = std::array::from_fn(|k| b.head[k] + deep / all * b.way[k]);
                // (A nut lies flat: how it turns is not read from how it goes sideways. The shank runs straight from it to the head.)
                let to = (deep / all / b.free.max(1e-9)).clamp(0.0, 1.0);
                let (shank, by_head) = match carried(&thread, |v| models[j].mesh.nodes[v as usize], at) {
                    Some(n) => (n.into_iter().map(|(v, w)| (from[j] + v, w)).collect(), 0.0),
                    None => (thread.iter().map(|&(v, w)| (from[j] + v, to * w)).chain(head.iter().map(|&(v, w)| (from[i] + v, (1.0 - to) * w))).collect(), 1.0 - to),
                };
                let wall = wall.into_iter().map(|(v, (a, n))| (v, a, n.map(|x| x / a))).collect();
                Some(Stop { wall, shank, by_head, play: (wide / all - 0.5 * b.d).max(FITS), k: 0.5 * stiff[q].min(b.e) * b.d, way: b.way, ends, between: b.through.iter().any(|t| t.0 == q) || b.preload <= 0.0, swings: Vec::new(), met: None })
            }).collect();
            let leans = if b.nut || b.bore > b.d { Vec::new() } else { leans(&thread, |v| models[j].mesh.nodes[v as usize], b).into_iter().map(|(v, f)| (from[j] + v, f)).collect() };
            Rod { nodes, way: b.way, along, across, sides, side, twist, stops, leans, from: 0.0, pull: b.preload }
        })
        .collect();

    let nodes: Vec<P3> = models.iter().flat_map(|m| m.mesh.nodes.iter().copied()).collect();
    let proj: Vec<[f64; 9]> = models.iter().flat_map(|m| m.proj.iter().copied()).collect();
    let tets: Vec<[u32; 10]> = models.iter().enumerate().flat_map(|(i, m)| m.mesh.tets.iter().map(move |t| (i, t))).map(|(i, t)| t.map(|v| v + from[i])).collect();
    let load: Vec<f64> = models.iter().flat_map(|m| m.f.iter().copied()).collect();
    let tensors: Vec<_> = models.iter().map(|m| fea::tensor_of(&m.d)).collect();
    let part_of = |e: usize| first_tet.partition_point(|&f| f <= e) - 1;
    // Each node's element, for what is held to it.
    let mut home = vec![u32::MAX; n];
    tets.iter().enumerate().for_each(|(e, t)| t.iter().for_each(|&v| home[v as usize] = e as u32));
    // Something very soft holds all of it, so that a loose part shows by how far it goes.
    let soft: Vec<f64> = (0..models.len())
        .flat_map(|i| {
            let (lo, hi) = fea::bbox(&models[i].mesh.nodes);
            let k = FAINT * stiff[i] * norm(sub(hi, lo));
            let m = models[i].mesh.nodes.len();
            std::iter::repeat_n(k / m as f64, m)
        })
        .collect();
    let blocks = |e: usize| {
        let i = part_of(e);
        fea::stiffness(&models[i].mesh, e - first_tet[i], &tensors[i])
    };
    // What rests on something outside: those nodes and their springs, and which way is in.
    let rests: Vec<(u32, [f64; 9], P3)> = made
        .iter()
        .enumerate()
        .flat_map(|(i, (m, _, p))| {
            let way: std::collections::HashMap<u32, P3> = fea::Rests::of(m, p).0.into_iter().map(|r| (r.0, r.1)).collect();
            let base = from[i];
            m.springs.iter().map(move |s| (base + s.0, s.1, way.get(&s.0).copied().unwrap_or([0.0; 3]))).collect::<Vec<_>>()
        })
        .collect();
    let mut resting = vec![true; rests.len()];
    let spot_of = |v: u32| { let i = from.partition_point(|f| *f <= v) - 1; models[i].mesh.nodes[(v - from[i]) as usize] };
    // What nothing outside holds: guides and walls only push on it, and it may slide along them.
    let unheld: Vec<bool> = (0..models.len()).map(|i| made[i].2.supports.iter().zip(&grips[i]).all(|(s, g)| s.kind == fea::SupportKind::Pushes && *g == 0.0)).collect();

    // Parts moved about as a whole by more than half of their size, or never held.
    let mut far: Vec<f64> = models.iter().map(|m| { let (lo, hi) = fea::bbox(&m.mesh.nodes); norm(sub(hi, lo)) }).collect();
    // (A screw's head goes along with what it holds, which may be far for its own size.)
    heads.iter().for_each(|h| far[h.part] = far[h.part].max(far[h.on]));
    let gone = |u: &[f64]| -> Vec<usize> {
        (0..models.len())
            .filter(|&i| {
                let r = 3 * from[i] as usize..3 * from[i + 1] as usize;
                let k = r.len() as f64 / 3.0;
                let mean: P3 = std::array::from_fn(|k3| u[r.clone()].iter().skip(k3).step_by(3).sum::<f64>() / k);
                norm(mean) > 0.5 * far[i]
            })
            .collect()
    };

    // Mostly sheets and tubes of one layer of elements, which multigrid takes hundreds of steps for
    // (and thick parts, a few dozen).
    let layered: usize = made.iter().filter(|m| m.2.options.layer.is_some()).map(|m| m.0.mesh.tets.len()).sum();
    let thin = 2 * layered > tets.len();
    // (Every spot that may press at all, so one order does for every round.)
    // (Many spots lie between the same few nodes, and for the order each such set says all there is to say once: with 950,000 spots on the two
    // rounds of a hub's bore it took a minute and a half to find, each time.)
    let kin_of = |points: &[Point], rods: &[Rod]| {
        let mut had: std::collections::HashSet<Vec<u32>> = Default::default();
        let once = points.iter().map(|p| { let mut of: Vec<u32> = p.c.iter().map(|c| c.0).collect(); of.sort_unstable(); of.dedup(); of });
        Kin::of(once.filter(|of| had.insert(of.clone())).chain(rods.iter().map(|r| r.all())).collect())
    };
    let system_of = |worth: f64, kin: &Kin| System::new(
        &Elements {
            nodes: n,
            tets: &tets,
            blocks: &|e| {
                let mut el = blocks(e);
                for (k, &v) in tets[e].iter().enumerate().filter(|v| home[*v.1 as usize] == e as u32) {
                    let to = &mut el.quadratic[upper_index(10, k, k)];
                    (0..3).for_each(|t| to[4 * t] += soft[v as usize]);
                }
                el
            },
            free: &proj,
            at: &nodes,
            worth,
            kin: Some(kin),
            last: &[],
            changes: true,
        },
        0,
    );
    // (A factor that is worth it only for how it buckles is made once for that, at the end: every round changes what touches. Of a
    // bracket welded from four parts one took 45 s, for each of thirty rounds that take 2 to 5 s without.)
    let mut system = system_of(if thin { worth::LAYER } else { worth::AGAIN }, &kin_of(&points, &rods));
    // By multigrid, helped along by how the parts move as a whole.
    let mut spine = (!system.direct()).then(|| crate::spine::Spine::new(&models.iter().map(|m| (&m.mesh.nodes[..], &m.mesh.tets[..])).collect::<Vec<_>>(), &proj, &nodes, &system));
    // What was linked, resting and caught in the round before.
    let mut linked: (Vec<Link>, Vec<bool>, Vec<bool>) = Default::default();
    let mut holds: Vec<(u32, [f64; 9])> = Vec::new();
    // What is held, straight or through others. (What a screw only goes through hangs on its shank once the two meet: `met`,
    // and that holds it the one way alone.)
    let kept = |points: &[Point], met: &[(usize, usize)]| -> Vec<bool> {
        let mut kept: Vec<bool> = unheld.iter().map(|u| !u).collect();
        // (A plate on the head of one screw that goes on through others, and against none of them yet, tips about it as it likes.
        // So does one whose screws are not tightened, until it has come to them.)
        let tips = |k: usize, b: &Bolt| {
            let q = b.parts.0;
            (!b.through.is_empty() || b.preload <= 0.0) && !points.iter().any(|p| p.on && { let j = joints[p.joint].parts; j.0 == q || j.1 == q }) && !bolts.iter().enumerate().any(|(o, b)| o != k && b.preload > 0.0 && b.pairs().any(|t| t.0 == q || t.1 == q)) && !met.iter().any(|m| m.0 == q)
        };
        let ties: std::collections::HashSet<(usize, usize)> = points.iter().filter(|p| p.on).map(|p| joints[p.joint].parts).chain(bolts.iter().enumerate().filter(|(k, b)| !tips(*k, b)).map(|(_, b)| b.parts)).chain(met.iter().copied()).chain(heads.iter().map(|h| (h.on, h.part))).collect();
        while let Some(i) = ties.iter().find_map(|&(a, b)| if kept[a] == kept[b] { None } else if kept[a] { Some(b) } else { Some(a) }) {
            kept[i] = true;
        }
        kept
    };
    let pushed = |i: usize| load[3 * from[i] as usize..3 * from[i + 1] as usize].iter().any(|f| f.abs() > 1e-9);
    let mut missed = vec![0; models.len()];
    let mut lows: Vec<f64> = Vec::new();
    let mut u = vec![0.0; dim];
    let (mut rounds, mut iterations) = (0, 0);
    // How far the part that moved farthest went last round, over its own size.
    let mut went = 0.0;
    // Whether some joint is still held by more than friction gives.
    let mut over = false;
    // How far each part went the round before, and for how many rounds on end it went farther.
    let (mut before_it, mut farther) = (vec![0.0; models.len()], vec![0usize; models.len()]);
    let mut past = std::collections::VecDeque::new();
    let screwed: Vec<bool> = (0..models.len()).map(|i| bolts.iter().flat_map(Bolt::pairs).any(|b| b.0 == i || b.1 == i) || heads.iter().any(|h| h.part == i)).collect();
    // The part a stop's hole is in.
    let holed = |s: &Stop| s.wall.first().map(|w| from.partition_point(|&f| f <= w.0) - 1);
    let hung = |rods: &[Rod]| -> Vec<(usize, usize)> { rods.iter().zip(bolts).filter(|(_, b)| !b.through.is_empty() || b.preload <= 0.0).flat_map(|(r, b)| r.stops.iter().filter(|s| s.met.is_some()).filter_map(holed).map(|i| (i, b.parts.1))).collect() };
    // (What is glued to something does not slide on it.)
    let glued_on: Vec<bool> = (0..models.len()).map(|i| joints.iter().any(|j| j.glued && (j.parts.0 == i || j.parts.1 == i))).collect();
    // Parts that came off: nothing presses on them any more, and the rest settles without them.
    let mut off = vec![false; models.len()];
    let mut unsettled = 0.0;
    let pushes: f64 = load.chunks(3).map(|f| norm([f[0], f[1], f[2]])).sum();
    let mut cg = CgReport { iterations: 0, rel_residual: 1.0, converged: false, timed_out: false };
    // (Of a welded frame, what only lies on it settles as soon without a soft start.)
    // (Nor where all that presses is welded together beside that.)
    let mostly_glued = joints.iter().all(|j| j.glued || j.seam.is_some()) && rods.is_empty() || rods.is_empty() && 5 * points.iter().filter(|p| !joints[p.joint].glued).count() <= points.len();
    // Whether the loads went on in steps, and whether that was found out only with all of them on.
    let (mut stepped, mut again) = (false, false);
    // Whether the springs are set by where the parts are: not where they were taken from the mesh before, or
    // from where a step began.
    let mut fits = before.is_none();
    // First the screws alone, then everything.
    for loaded in if tightened { vec![false, true] } else { vec![true] } {
        // (On a finer mesh: what lay on something outside on the one before, most of it does again. A base that had come up on
        // one side was held down there to begin with, and with it what stands on it.)
        if let Some(b) = before.filter(|b| loaded && !b.rested.is_empty()) {
            let at: Vec<P3> = b.rested.iter().map(|r| r.0).collect();
            let wide: P3 = std::array::from_fn(|k| at.iter().map(|p| p[k]).fold(f64::MIN, f64::max) - at.iter().map(|p| p[k]).fold(f64::MAX, f64::min));
            let near = Nearest::of(at, Vec::new(), (wide[0] * wide[1]).max(wide[1] * wide[2]).max(wide[2] * wide[0]));
            for (r, on) in rests.iter().zip(&mut resting) {
                *on = near.at(spot_of(r.0), [0.0; 3]).is_none_or(|i| b.rested[i].1);
            }
        }
        if loaded && tightened {
            for (r, b) in rods.iter_mut().zip(bolts) {
                r.from = dot(r.apart(&u), r.way);
                r.pull = b.preload;
            }
            // (Where the loads pull a joint open its edge goes back by a ring of elements a round: it goes on
            // from where that ended on the mesh before.)
            // (But only where it ended otherwise there than it was tight: what was so all along is known better from this mesh. A place
            // beside an edge that lay nearest to one that was off there was off again as the loads came on, and so at each step of them: of
            // an arm on a screw seven tenths of the push, five times over.)
            for p in &mut points {
                let (was, now) = (p.tight, (p.on, p.grip));
                p.tight = now;
                let Some(ends) = p.ends else { continue };
                if let Some(bits) = p.stepped {
                    if (bits & 1 == 1) != was.0 {
                        (p.on, fits) = (bits & 1 == 1, false);
                    }
                } else {
                    (p.on, p.grip) = if ends.0 == was.0 && now.0 != ends.0 { now } else { ends };
                    (p.slides, p.most, fits) = ([0.0; 3], 0.0, false);
                }
            }
        }
        // Where each point slid from as this began, and whether friction held it.
        let began: Vec<(bool, P3)> = points.iter().map(|p| (p.held, p.met)).collect();
        // Which step of the loads is on (none: all of them at once), and how much of them that is.
        // (In steps from the start where the mesh before needed them.)
        let mut step: Option<usize> = (loaded && before.is_some_and(|b| b.stepped.is_some())).then_some(0);
        let mut part = step.map_or(1.0, |s| on_by(s, steps));
        // Whether what came to press in this step grips from where it touched.
        let mut gripped = false;
        loop {
            // (What friction gave where nothing presses any more was kept for the step before alone, where that
            // was renewed with care: see [`by_the_last`].)
            points.iter_mut().filter(|p| !p.on).for_each(|p| p.most = 0.0);
            // (On a finer mesh: what pressed at this step on the one before, most of it does again.)
            // (Or what came and went there from the step before to this one.)
            if let Some(s) = step.filter(|s| !gripped && (*s > 0 || !tightened)) {
                for p in points.iter_mut().filter(|p| !joints[p.joint].glued && !off[joints[p.joint].parts.0] && !off[joints[p.joint].parts.1]) {
                    if let Some(bits) = p.stepped
                        && (s == 0 || bits >> s & 1 != bits >> (s - 1) & 1)
                    {
                        (p.on, fits) = (bits >> s & 1 == 1, false);
                    }
                }
            }
            // (Soft first: which points press then settles in a few rounds.)
            let mut firm: &[f64] = if loaded && tightened || mostly_glued || before.is_some() || step.is_some_and(|s| s > 0) || again { &[1.0] } else { &[0.05, 1.0] };
            // (With nothing that could come apart there is nothing to find out first.)
            // How many rounds on end went only part of the way.
            let mut short = 0;
            let mut last = if rods.is_empty() && rests.is_empty() && joints.iter().all(|j| j.glued) { 0.0 } else { 1.0 };
            // (Once nearly nothing changes sides any more, all the rest is solved to the end.)
            let mut close = false;
            // How often each joint was left with nothing touching.
            let mut bare = vec![0; joints.len()];
            // Whether what presses was only guessed last round, by what is nearest, and how often it was.
            let (mut neared, mut guessed) = (false, 0);
            // Whether one that falls has found its place, and grips there.
            let mut found = false;
            let mut waited = 0;
            // For how many rounds on end what friction gives was kept.
            let mut kept_for = 0usize;
            // Whether it had to be kept in this step.
            let mut eased = false;
            // Whether half of the way did not close in either, in this step, and it is renewed with care: see
            // [`by_the_last`]. What was on the wrong side when it was last renewed after being kept; how much of
            // the way it is renewed; and what was left to renew at each point the last time, and how much of the
            // way that went.
            let (mut careful, mut wrong_then, mut ease) = (false, f64::INFINITY, EASES);
            let mut told: (Vec<f64>, f64) = (Vec::new(), 0.0);
            // (A joint that is peeled open lets go by a strip a round: a lid on two screws at one end was all but
            // there after sixty.)
            for round in 0..ROUNDS {
                rounds += 1;
                let began = Instant::now();
                let by = firm[0];
                let on: Vec<&Point> = points.iter().filter(|p| p.rubs(careful)).collect();
                let springs: Vec<[f64; 9]> = crate::pool::runs(on.len(), FEW, |i| on[i].spring().map(|x| by * x));
                let links: Vec<Link> = crate::pool::runs(on.len(), FEW, |i| Link { nodes: on[i].c.to_vec(), spring: springs[i] })
                    .into_iter()
                    .chain(rods.iter().flat_map(|r| r.links(loaded)))
                    .collect();
                let caught: Vec<bool> = kept(&points, &hung(&rods)).iter().map(|k| !k).collect();
                let apart = kept(&points, &[]);
                let catches = (0..models.len()).filter(|&i| !apart[i]).flat_map(|i| from[i]..from[i + 1]).map(|v| {
                    // (What falls until it touches has to get across the play it has.)
                    // (What hangs on a shank is held well enough, but for the way across that.)
                    let hangs = if caught[from.partition_point(|&f| f <= v) - 1] { 1.0 } else { HANGS };
                    let k = if guessed > 1 { FALLS } else { 1.0 } * hangs * CAUGHT / FAINT * soft[v as usize];
                    (v, [k, 0.0, 0.0, 0.0, k, 0.0, 0.0, 0.0, k])
                });
                let held: Vec<(u32, [f64; 9])> = rests.iter().zip(&resting).filter(|r| *r.1).map(|(r, _)| (r.0, r.1)).chain(catches).collect();
                if rounds == 1 || links != linked.0 || resting != linked.1 || caught != linked.2 || held != holds {
                    system.relink(&links, &held);
                    holds.clone_from(&held);
                    if let Some(s) = &mut spine {
                        let held: Vec<([(u32, f64); 1], [f64; 9])> = held.iter().map(|h| ([(h.0, 1.0)], h.1)).collect();
                        s.joined(&nodes, held.iter().map(|h| (&h.0[..], h.1)).chain(links.iter().map(|l| (&l.nodes[..], l.spring))));
                    }
                    linked = (links, resting.clone(), caught.clone());
                }
                let relinked = began.elapsed();
                let mut b: Vec<f64> = if loaded { load.iter().map(|f| part * f).collect() } else { vec![0.0; dim] };
                for (p, s) in on.iter().zip(&springs) {
                    if p.gap != 0.0 || p.met != [0.0; 3] || p.slides != [0.0; 3] {
                        // (Where it slides, friction pulls it back with all it gives.)
                        let held = times(s, std::array::from_fn(|k| p.met[k] - p.gap * p.n[k]));
                        let f: P3 = std::array::from_fn(|k| held[k] - by * (1.0 - LEFT) * p.most * p.slides[k]);
                        for &(v, c) in &p.c {
                            (0..3).for_each(|k| b[3 * v as usize + k] += c * f[k]);
                        }
                    }
                }
                for r in &rods {
                    let pull = r.pull - if loaded { r.along * r.from } else { 0.0 };
                    for &(v, c) in &r.nodes {
                        (0..3).for_each(|k| b[3 * v as usize + k] -= c * pull * r.way[k]);
                    }
                    // (By what it pulled with the round before: that settles as the rest does.)
                    let pulls = if loaded { r.tension(&u) } else { r.pull }.max(0.0);
                    for (v, f) in &r.leans {
                        (0..3).for_each(|k| b[3 * *v as usize + k] += pulls * f[k]);
                    }
                    for w in r.twist.iter().filter(|w| w.slips != 0.0) {
                        for &(v, c) in &w.nodes {
                            (0..3).for_each(|k| b[3 * v as usize + k] -= c * (1.0 - LEFT) * w.holds * w.slips * w.to[k]);
                        }
                    }
                    for (s, (e, nodes)) in r.stops.iter().filter_map(|s| s.met.as_ref().map(|m| (s, m))) {
                        for &(v, c) in nodes {
                            (0..3).for_each(|k| b[3 * v as usize + k] += c * s.k * s.play * e[k]);
                        }
                    }
                }
                crate::modal::sparse_project(&proj, &mut b);
                let settling = firm.len() > 1 || last > 0.02;
                // (What the loads change is little beside how hard the screws pull, or what it takes to
                // close the play between a pin and its hole: it goes by the loads. How the screws alone settle is only where that starts from. And where most of it
                // still changes sides, ten times rougher changes sides as well.)
                let size = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
                let rough = if loaded { (0.2 * part * size(&load) / size(&b).max(1e-300)).clamp(1e-9, 1e-3) } else { 1e-3 };
                close |= last <= 0.008 || !loaded || careful;
                // (And as fine as that asks for: what closes a gap of 0.2 mm is ten million times what lies on a block that
                // fell across it, a sixteenth of the load was less than a millionth of that, and step by step was left out.)
                // (To ten times as rough, twice the load could be missing: rounds of a step or none looked settled,
                // turned hundreds of points by what was not yet so, and the next exact one turned them back.)
                let tol = if !loaded { if settling { 1e-2 } else { 1e-4 } } else if close { (0.01 * rough).clamp(1e-9, 1e-5) } else { rough };
                let aid = |each: Each, r: &[f64], z: &mut [f64]| { spine.iter().for_each(|s| s.go(each, &nodes, r, z)) };
                // (Where something slides it is held by nothing the way it does, and goes as far as the rest
                // lets it: never farther than is downhill.)
                let some_slide = points.iter().any(|p| p.rubs(careful) && p.slides != [0.0; 3]) || rods.iter().any(|r| r.twist.as_ref().is_some_and(|w| w.slips != 0.0));
                let was = (fits && !neared && (some_slide || loaded && (guessed > 1 || round >= WANDERS) && last > if round >= WANDERS_ON { 0.001 } else { 0.05 })).then(|| u.clone());
                let ready = began.elapsed();
                cg = system.solve_with(&b, &mut u, &CgOptions { tol, max_iter: 3000, deadline: Some(deadline), threads: 0 }, false, spine.is_some().then_some(&aid));
                let solved = began.elapsed();
                iterations += cg.iterations;
                if cg.timed_out || Instant::now() > deadline {
                    return Err(out_of_time("solving for how the parts press on each other"));
                }
                // What each point was solved to press with, N: friction gives by that, and by nothing a point
                // that was not in the solve seems to press with where the solve left it. (Those were taken to
                // hold nothing up, so what they seem to carry is carried twice: a block that slid had half as
                // much again on it as pushed it down, was held by that, and went back to where it began.)
                let carried: Vec<f64> = points.iter().map(|p| if p.on { (-p.k * p.area * (p.gap + dot(p.apart(&u), p.n))).max(0.0) } else { 0.0 }).collect();
                // How much of the way it went this round, and whether it was downhill still where it got to.
                // And how much lower that left the energy this round went by: not known where that was not looked for.
                let (mut strode, mut downhill, mut fell) = (1.0, false, f64::INFINITY);
                if let Some(was) = was.filter(|_| cg.converged) {
                    let touching = |p: &Point| { let j = &joints[p.joint]; !j.glued && !off[j.parts.0] && !off[j.parts.1] };
                    (strode, downhill, fell) = lowest_along(&was, &u, &b, &points, &rods, by, careful, &touching, &|s| !holed(s).is_some_and(|i| off[i]), &|p| { let f = joints[p.joint].friction; if p.held { f } else { f.min(1e-5) } }, &|x, y| system.mul(x, y));
                    if strode < 1.0 {
                        if dbg {
                            eprintln!("  assembly: goes {strode:.3e} of the way");
                        }
                        u.iter_mut().zip(&was).for_each(|(u, w)| *u = w + strode * (*u - w));
                    }
                }
                // (What went part of the way is between two answers and in balance with nothing: ended there, what
                // held an arm pushed back with 0.6 N less than the 25 on it. Where it goes on like that, what is
                // out of balance says so in the end.)
                short = if strode < 0.999 { short + 1 } else { 0 };
                let whole = short == 0 || short > 6;
                // What is on the wrong side now, of all that presses.
                let (mut right, mut wrong) = (0.0, 0.0);
                // (One that is caught has gone some way: whatever it nears it comes to lie on, however far off.)
                // (Not for ever: from where two such guesses led it falls on until it touches.)
                let falls = guessed > 1;
                let nears = |p: &Point| { let j = &joints[p.joint]; !j.glued && !falls && (caught[j.parts.0] || caught[j.parts.1]) && !off[j.parts.0] && !off[j.parts.1] };
                let most = points.iter().filter(|p| nears(p)).map(|p| -dot(p.apart(&u), p.n)).fold(0.0, f64::max);
                let mut nearing = false;
                if loaded {
                    let mut touches = vec![false; joints.len()];
                    points.iter().for_each(|p| touches[p.joint] |= p.on);
                    (0..joints.len()).for_each(|j| bare[j] += !touches[j] as usize);
                }
                let mut sheds = vec![(0.0, 0.0); joints.len()];
                // How each point is held from here on: with what friction gives renewed by how hard it was solved to
                // press, with that kept as it was, and with it renewed though the points are not yet right for it.
                let mut next: Vec<(usize, [(f64, P3, f64); 3])> = Vec::new();
                // What friction was solved to hold by and does not: as renewed, as kept, and between those two.
                let (mut within, mut renews) = (0.0, 0.0);
                // The same of what friction does not hold yet, as renewed; and how much higher the energy of the next round
                // is where it now is with what friction gives renewed than with that kept.
                let (mut loose, mut raised) = (0.0, 0.0);
                // What presses on the wrong side, of the points alone; and what friction was solved to hold by and would
                // not, renewed all of the way, of them all.
                let (mut turned, mut strays) = (0.0, 0.0);
                // (One that lets go again and again finds its place without friction first: what held it sideways
                // where nothing pressed any more was no hold.)
                let rubbed = !(guessed > 1 && !found);
                // With care (see [`by_the_last`]): what friction gives at each point where it now is, which is no more
                // than its spring does there, and what is left to renew of that; and how much of the way it is
                // renewed.
                let gave: Vec<(f64, f64)> = if careful && rubbed {
                    points.iter().zip(&carried).map(|(p, carried)| {
                        let j = &joints[p.joint];
                        if j.glued || off[j.parts.0] || off[j.parts.1] || nears(p) || !p.held && j.friction <= 0.0 {
                            return (0.0, 0.0);
                        }
                        let s = p.apart(&u);
                        let along: P3 = std::array::from_fn(|k| s[k] - dot(s, p.n) * p.n[k]);
                        let holds = p.k * p.area * if p.held { j.friction } else { j.friction.min(1e-5) } * norm(sub(along, p.met));
                        (p.most.min(holds), (j.friction * carried).min(holds) - p.most.min(holds))
                    }).collect()
                } else { Vec::new() };
                let left: Vec<f64> = gave.iter().map(|g| g.1).collect();
                let eases = by_the_last(&told.0, told.1, &left).unwrap_or(ease);
                for (i, (p, carried)) in points.iter_mut().zip(&carried).enumerate() {
                    let j = &joints[p.joint];
                    if j.glued || off[j.parts.0] || off[j.parts.1] {
                        continue;
                    }
                    let s = p.apart(&u);
                    if nears(p) {
                        p.on = most > 1e-9 && -dot(s, p.n) > 0.01 * most;
                        // (Nothing grips before it presses: the sides of a hole would hold a pin just short of its top.)
                        (p.grip, p.slides, p.most) = (1e-5, [0.0; 3], 0.0);
                        nearing |= p.on;
                        continue;
                    }
                    let gap = p.gap + dot(s, p.n);
                    let press = -p.k * p.area * gap;
                    if (press > 0.0) == p.on { right += press.max(0.0) } else { wrong += press.abs(); turned += press.abs() }
                    let pressed = p.on;
                    p.on = press > 0.0;
                    let along: P3 = std::array::from_fn(|k| s[k] - dot(s, p.n) * p.n[k]);
                    // (What only now comes to press went its way before it touched: friction holds it from the next
                    // step on. Till then next to nothing does, to where it was as this step began. Held to where it
                    // had come to round by round, a link slid along its pin as far as its fork let it, and a cylinder
                    // that lay on a flat stayed a quarter of a metre along that.)
                    if !p.held && j.friction <= 0.0 {
                        (p.grip, p.slides, p.most) = (1e-5, [0.0; 3], 0.0);
                        continue;
                    }
                    // (Next to nothing is still no more than friction gives: a joint that had slid a fifth of a
                    // millimetre was held by a fifth more than it could be, by thousands of points that barely
                    // touched, and a block with nothing to hold it stayed where that little held it.)
                    let sticks = if p.held { j.friction } else { j.friction.min(1e-5) };
                    // (It slides with no more than friction holds it by.)
                    let slid = sub(along, p.met);
                    let side = norm(slid);
                    let (ka, on) = (p.k * p.area, p.on);
                    // (What slides is rubbed with all friction gives, the way it slid, and held across that by
                    // that over how far it slid: the tangent of the cone, with how hard it presses taken as it
                    // was solved, not as it will be. With that in it as well the stiffness would no longer be
                    // the same across its diagonal: Laursen and Simo, Comput. Methods Appl. Mech. Engrg. 108 (1993).)
                    // (`live`: whether it is in the next solve.)
                    let with = |gives: f64, live: bool| -> (f64, P3, f64) {
                        let grip = if side > 1e-12 { (gives / (ka * side)).clamp(0.0, sticks) } else { sticks };
                        let grip = if rubbed { grip.max(SLIDES) } else { 1e-5 };
                        let sliding = live && rubbed && side > 1e-12 && grip < sticks;
                        (grip, if sliding { slid.map(|x| x / side) } else { [0.0; 3] }, if live && rubbed { gives } else { 0.0 })
                    };
                    // (Part of the way only, it presses with that part of what is new, as all else goes.)
                    let full = with((1.0 - strode) * p.most + strode * j.friction * carried, on);
                    // (Where it had to be kept in this step, part of that again: see `EASES`.)
                    let part = EASES * strode;
                    let (keeps, known) = (on && pressed && rubbed && sticks > 0.0, p.most > 0.0);
                    // (Kept: what friction gives stays, and how it is held by that goes by where it now is. Where that is
                    // not known it is held as it was. One that was not in the solve is held by nothing either way, and
                    // with no friction there is nothing to keep.)
                    let (renewed, kept, anyway) = if gave.is_empty() {
                        let renewed = if eased && known { with((1.0 - part) * p.most + part * j.friction * carried, on) } else { full };
                        (renewed, if !keeps { renewed } else if known { with(p.most, on) } else { (p.grip, p.slides, 0.0) }, renewed)
                    } else {
                        // (With care. Where its spring is within what it may hold by, before and after, that goes as
                        // ever; and where nothing presses, what it gave is gone once that is less than the least any
                        // spring holds by. Kept, it stays whether the point presses or not, and one that comes to press
                        // has none. Renewed after [`KEPT`] rounds with the points not yet right for it, what is left
                        // to renew tells little: as much of the way as the last time, then.)
                        let going = |part: f64| {
                            let to = gave[i].0 + part * gave[i].1;
                            let to = if to < ka * sticks * side { to } else { (1.0 - part) * p.most + part * j.friction * carried };
                            with(to, on || to > SLIDES * ka * side)
                        };
                        (going(eases * strode), if known { with(p.most, true) } else if keeps { (p.grip, p.slides, 0.0) } else { with(0.0, on) }, going(ease * strode))
                    };
                    let rubs = careful && known;
                    if on || rubs {
                        // What it was solved to be rubbed with where it now is, and what it is.
                        let way = dot(slid, p.slides);
                        let had: P3 = if pressed || rubs { std::array::from_fn(|k| ka * p.grip * (slid[k] - (1.0 - LEFT) * way * p.slides[k]) + (1.0 - LEFT) * p.most * p.slides[k]) } else { [0.0; 3] };
                        let has = if on { slid.map(|x| ka * full.0 * x) } else { [0.0; 3] };
                        let stays = if keeps && !known { had } else if on || kept.2 > 0.0 { slid.map(|x| ka * kept.0 * x) } else { [0.0; 3] };
                        within += 0.3 * norm(sub(had, stays));
                        renews += 0.3 * norm(sub(has, stays));
                        strays += 0.3 * norm(sub(had, has));
                        if !p.held {
                            loose += 0.3 * norm(sub(had, has));
                        }
                        if keeps {
                            // (As `lowest_along` counts it.)
                            let energy = |(grip, e, most): (f64, P3, f64)| if most > 0.0 {
                                let k = ka * sticks;
                                if k * side <= most { 0.5 * k * side * side } else { most * side - 0.5 * most * most / k }
                            } else {
                                let along = dot(slid, e);
                                0.5 * ka * grip * (side * side - (1.0 - LEFT) * along * along)
                            };
                            raised += by * (energy(renewed) - energy(kept));
                        }
                        if p.held {
                            wrong += 0.3 * norm(sub(had, has));
                            if on {
                                sheds[p.joint].0 += (norm(had) - norm(has)).max(0.0);
                                sheds[p.joint].1 += j.friction * press;
                            }
                        }
                    }
                    next.push((i, [renewed, kept, anyway]));
                }
                // What friction gives is renewed by how hard each point was solved to press: at once where that leaves the
                // energy no higher than this round found it, so that it falls round by round and nothing can come round
                // again; else kept, each round lowering the one energy, until the points that press are nearer right for
                // it than it is itself, and renewed then (the fixed point of Hüeber, Stadler and Wohlmuth's algorithm 2,
                // with as many steps between as it takes: it is known to close in for little friction, not for any).
                // From the first time it is kept to the end of the step it is renewed half of the way only, and what
                // is on the wrong side is counted against all of the way, so nothing is settled short of that.
                // (Renewed every round whatever that did: a pin a degree askew in its hole was held along it only by the
                // little that holds what is not yet rubbed, each round lowered the energy by 0.002 to 0.014 N mm, the
                // points that came to press and let go then raised and lowered it by 0.1 to 0.4, and it went round the
                // same six sets of points for three hundred rounds. Kept, the points were right in four; renewed all
                // of the way after that, it went on between 0.2% and 9% on the wrong side, and half of the way it was
                // under 0.1% after 45 rounds.)
                // (And where half of the way does not close in either, with care: see [`by_the_last`].)
                let near = renews >= turned + within;
                let renew = near || kept_for >= KEPT || !careful && raised <= fell;
                if careful {
                    if renew {
                        (told, ease) = if near { ((left, eases * strode), eases) } else { ((Vec::new(), 0.0), ease) };
                    }
                } else if eased && round >= WANDERS_ON && kept_for > 0 && (near || kept_for >= KEPT) {
                    careful = turned + strays >= wrong_then;
                    wrong_then = turned + strays;
                    if dbg && careful {
                        eprintln!("  assembly: no less on the wrong side than when what friction gives was last renewed: with care from here");
                    }
                }
                for (i, to) in next {
                    (points[i].grip, points[i].slides, points[i].most) = to[if !renew { 1 } else if near { 0 } else { 2 }];
                }
                // (Once it was kept, or renewed part of the way, what friction does not hold yet is as far off as that
                // is from what it would be renewed to all of the way: it is let off only where that is done each round.)
                eased |= !renew;
                if eased {
                    wrong += loose;
                }
                kept_for = if renew { 0 } else { kept_for + 1 };
                fits = true;
                if loaded && cg.converged {
                    for r in &mut rods {
                        let pull = r.tension(&u);
                        if let Some((r, w)) = r.twist.as_mut().map(|t| t.turns(&u, pull)) {
                            right += r;
                            wrong += w;
                        }
                    }
                    // (Let go and aimed anew each round, while friction still went by the round before, a stop that is only
                    // just touched and what slides about it went round without end: it waits till the rest has settled.)
                    let settled = wrong < 0.01 * right || waited >= 12;
                    waited = if settled { 0 } else { waited + 1 };
                    for s in rods.iter_mut().flat_map(|r| &mut r.stops) {
                        // (What is gone meets no shank: it is held by next to nothing, and where that
                        // leaves it is nowhere.)
                        if holed(s).is_some_and(|i| off[i]) {
                            s.met = None;
                            s.swings.clear();
                            continue;
                        }
                        let (r, w) = s.meets(&u, settled);
                        s.hangs(&u, 0.2 * part * pushes);
                        right += r;
                        wrong += w;
                    }
                }
                for (r, on) in rests.iter().zip(&mut resting) {
                    let v = 3 * r.0 as usize;
                    let into = dot([u[v], u[v + 1], u[v + 2]], r.2);
                    let push = into.abs() * dot(times(&r.1, r.2), r.2);
                    if (into > 0.0) == *on { right += push * (into > 0.0) as u8 as f64 } else { wrong += push }
                    *on = into > 0.0;
                }
                // (A part that only lies there, with nothing on it, never quite settles: thousandths of a
                // newton that change nothing beside the loads.)
                neared = nearing;
                guessed += (nearing && loaded) as usize;
                last = if nearing { 1.0 } else if wrong > 0.0 { wrong / (right + wrong).max(if loaded { 0.1 * part * pushes } else { 0.0 }) } else { 0.0 };
                // (Of each joint its own: a block that was pushed by twice what friction holds passed for held beside one that
                // was pressed on two hundred times harder.)
                // (But not of one that has come open and hardly touches any more: a board pulled off its legs, held by its
                // screws alone, had two points left that took turns.)
                let shed = |most: f64| sheds.iter().zip(&bare).any(|((by, has), bare)| (*bare == 0 || *has > 1e-4 * part * pushes) && *by > most * has + 1e-5 * pushes);
                over = loaded && shed(if firm.len() > 1 { 0.2 } else { SHEDS });
                // (Two screws let a board that is pulled straight up tip about the line through them: the last points
                // let go of 2 N in 1000, it swung into all of the other half, peeled off that until the last let go
                // there, and so on without end. Come round to that again, there is nothing more to find.)
                let balanced = loaded && close && whole && cg.converged && bare.iter().any(|b| *b > 1) && !over && wrong <= FAINTLY * part * pushes;
                unsettled = if balanced { 0.0 } else { last };
                found |= last <= 0.05;
                if dbg {
                    eprintln!("  assembly: round {round}{}, firm {by}: {:.3}% of the push on the wrong side, {} iterations, {} of {} points on, {:?}", if !loaded { " (tightening)".to_string() } else if let Some(s) = step { format!(" (step {} of {steps})", s + 1) } else { String::new() }, 100.0 * last, cg.iterations, points.iter().filter(|p| p.on).count(), points.len(), start.elapsed());
                    eprintln!("    it took {relinked:?} to link, {:?} to push, {:?} to solve, {:?} to look", ready - relinked, solved - ready, began.elapsed() - solved);
                }
                // One that comes off goes many times farther each round, as ever fewer points touch it:
                // which of them are the last changes nothing.
                let each: Vec<f64> = (0..models.len())
                    .map(|i| u[3 * from[i] as usize..3 * from[i + 1] as usize].chunks(3).map(|x| norm([x[0], x[1], x[2]])).fold(0.0, f64::max) / far[i])
                    .collect();
                let goes = each.iter().copied().fold(0.0, f64::max);
                // (And one that slides goes half as far again each round, as friction holds what goes farther no harder:
                // an arm on one screw, pushed round by twice what that holds, went from a two-thousandth of its size to
                // all of it in twenty rounds, and then lifted off what it lay on and began anew, two hundred times over.)
                for i in 0..models.len() {
                    // (So far off that the solve never got to where it goes, it goes farther still.)
                    farther[i] = if loaded && (cg.converged || each[i] > 4.0) && each[i] > before_it[i] { farther[i] + 1 } else { 0 };
                }
                // (With nothing near to run into it need not go that far: what holds goes to where it ends by ever smaller
                // steps, and nowhere near four times as far in a dozen rounds.)
                if farther.iter().all(|f| *f == 0) { past.clear() }
                past.push_back(each.clone());
                if past.len() > 13 { past.pop_front(); }
                // (Nor of what lies against a part on screws: that goes until its shanks meet their holes, and takes it along. A
                // block under a strap that holds it with a quarter to spare was thrown off a six-hundredth of its size on.)
                let by_screwed = |i: usize| joints.iter().any(|j| j.parts.0 == i && screwed[j.parts.1] || j.parts.1 == i && screwed[j.parts.0]);
                let runs = |i: usize| farther[i] >= 12 && past.len() == 13 && each[i] > 4.0 * past[0][i] && !points.iter().any(|p| !p.on && p.gap > TOUCH && { let j = &joints[p.joint]; !j.glued && (j.parts.0 == i || j.parts.1 == i) }) && !screwed[i] && !by_screwed(i) && !glued_on[i];
                // (Rubbed no harder however far it goes, one with nothing in its way is past half its size in a
                // round or two, not in eight: it is gone if all the way there was downhill still, with every
                // shank and all that it could come to press on counted, or if it is four times its size off.)
                // (Not in the round it first went so far: what it met on the way pushes back only in the next. A link with 0.1 mm of play round its
                // pin was thrown off 39 times its size as it came to lie on it, and the pin "came apart" at 1.11 times a load it takes twice.)
                let flies = |i: usize| (farther[i] >= 3 && each[i] > 4.0 || downhill && !caught[i] && each[i] > 0.5 && each[i] > before_it[i]) && !glued_on[i];
                let slides: Vec<usize> = (0..models.len()).filter(|&i| !off[i] && unheld[i] && (farther[i] >= AWAY && each[i] > if over && screwed[i] { 0.2 } else { 0.5 } || flies(i) || over && runs(i))).collect();
                if dbg && loaded {
                    eprintln!("  assembly: goes as far as {goes:.3e} of its size");
                }
                before_it = each;
                if !slides.is_empty() || loaded && cg.converged && went > 1.0 && goes > 2.0 * went {
                    let more: Vec<usize> = if slides.is_empty() { gone(&u).into_iter().filter(|&i| !off[i]).collect() } else { slides };
                    if !more.is_empty() {
                        more.iter().for_each(|&i| off[i] = true);
                        if off.iter().all(|o| *o) {
                            break;
                        }
                        for p in points.iter_mut().filter(|p| !joints[p.joint].glued && [joints[p.joint].parts.0, joints[p.joint].parts.1].iter().any(|&i| off[i])) {
                            (p.on, p.most) = (false, 0.0);
                        }
                        told.0.clear();
                        went = 0.0;
                        continue;
                    }
                }
                went = goes;
                if loaded && cg.converged {
                    let now = kept(&points, &hung(&rods));
                    (0..models.len()).for_each(|i| missed[i] = if caught[i] && !now[i] && pushed(i) { missed[i] + 1 } else { 0 });
                    if (0..models.len()).any(|i| missed[i] >= MISSED && !off[i]) {
                        // (And with it what hangs on nothing else.)
                        (0..models.len()).for_each(|i| off[i] |= !now[i]);
                        if off.iter().all(|o| *o) {
                            break;
                        }
                        for p in points.iter_mut().filter(|p| !joints[p.joint].glued && [joints[p.joint].parts.0, joints[p.joint].parts.1].iter().any(|&i| off[i])) {
                            (p.on, p.most) = (false, 0.0);
                        }
                        told.0.clear();
                        went = 0.0;
                        continue;
                    }
                }
                // (That little changes from one round to the next is not yet that little is left to change:
                // eight thousandths a round was a tenth of the stress beside a corner that slides. Where it
                // gets no better, a few points changing sides to and fro, that is as good as it gets.)
                if balanced {
                    break;
                }
                if round == 0 { lows.clear() }
                lows.push(last);
                let stuck = lows.len() > 8 && { let (old, new) = lows.split_at(lows.len() - 6); let low = |x: &[f64]| x.iter().fold(f64::MAX, |a, b| a.min(*b)); low(new) > 0.7 * low(old) };
                if last < if firm.len() > 1 { 0.05 } else if loaded { if stuck { 0.008 } else { 0.001 } } else { 0.012 } {
                    if firm.len() > 1 {
                        firm = &firm[1..];
                        // (What friction gave on springs that soft is nothing to go by on firm ones. Nor is whether
                        // half of the way closed in on them, or how much of it did.)
                        points.iter_mut().filter(|p| !joints[p.joint].glued).for_each(|p| (p.slides, p.most) = ([0.0; 3], 0.0));
                        (careful, wrong_then, ease) = (false, f64::INFINITY, EASES);
                        told.0.clear();
                        fits = false;
                    } else if !settling && close && whole && !over {
                        // (What slides with nothing to run into comes to rest only where the little that holds
                        // every part does: farther than half its size, as a whole or about itself, it is gone,
                        // and the rest settles without it.)
                        let flown = gone(&u);
                        let more: Vec<usize> = (0..models.len()).filter(|&i| loaded && !off[i] && !caught[i] && unheld[i] && (flown.contains(&i) || before_it[i] > 0.5 && !glued_on[i])).collect();
                        if more.is_empty() {
                            break;
                        }
                        more.iter().for_each(|&i| off[i] = true);
                        if off.iter().all(|o| *o) {
                            break;
                        }
                        for p in points.iter_mut().filter(|p| !joints[p.joint].glued && [joints[p.joint].parts.0, joints[p.joint].parts.1].iter().any(|&i| off[i])) {
                            (p.on, p.most) = (false, 0.0);
                        }
                        told.0.clear();
                        went = 0.0;
                    }
                }
            }
            // That was one step. (What has not settled is nothing to go on from. What came off stays off, and
            // the rest goes on without it.)
            if off.iter().all(|o| *o) || unsettled > 0.01 || over || !cg.converged {
                break;
            }
            // How hard each joint presses that friction may hold, and how much of that came to press only in
            // this step: of the joint where that is most. (Of each its own: one that carries little beside the
            // others may be all that keeps a part where it is.)
            let mut pressing = vec![(0.0, 0.0); joints.len()];
            for p in points.iter().filter(|p| p.on && !joints[p.joint].glued && joints[p.joint].friction > 0.0) {
                let press = (-p.k * p.area * (p.gap + dot(p.apart(&u), p.n))).max(0.0);
                pressing[p.joint].0 += press;
                pressing[p.joint].1 += if p.held { 0.0 } else { press };
            }
            let fresh = pressing.iter().map(|(all, new)| new / all.max(1e-300)).fold(0.0, f64::max);
            if dbg && loaded {
                eprintln!("  assembly: {part} of the loads on: {:.2}% of what presses on a joint came to press only now, {:?}", 100.0 * fresh, start.elapsed());
            }
            if loaded && step.is_none() {
                if fresh <= FRESH {
                    break;
                }
                // (All at once only where next to nothing came to press from across a gap: a plate on a
                // plate, a cone in its seat, a pin that fits its hole.) Else the same again in steps, from
                // where it began.
                // (From where the screws left it, and what was pressed hardest of what came to press since: under so little of the
                // loads most of that does not touch yet. What is missing comes to press all in one round, what is too much lets go by
                // a strip a round: a folding step of nine plywood parts took fifty for the first of them, and takes nineteen.)
                let deep: Vec<f64> = points.iter().map(|p| if p.on { -(p.gap + dot(p.apart(&u), p.n)) * p.k } else { 0.0 }).collect();
                let mut hardest = vec![0.0f64; joints.len()];
                points.iter().zip(&deep).for_each(|(p, d)| hardest[p.joint] = hardest[p.joint].max(*d));
                for ((p, b), d) in points.iter_mut().zip(&began).zip(&deep).filter(|((p, _), _)| { let j = &joints[p.joint]; !j.glued && !off[j.parts.0] && !off[j.parts.1] }) {
                    p.on = b.0 || p.on && *d > HARDEST * hardest[p.joint];
                }
                for (p, b) in points.iter_mut().zip(&began) {
                    (p.held, p.slides, p.most) = (b.0, [0.0; 3], 0.0);
                    if p.held && !joints[p.joint].glued {
                        (p.met, p.grip) = (b.1, joints[p.joint].friction);
                    }
                }
                // (Nor had a shank come to its hole, or a thread turned.)
                for r in &mut rods {
                    r.stops.iter_mut().for_each(|s| { s.met = None; s.swings.clear() });
                    r.twist.iter_mut().for_each(|w| (w.gives, w.slips, w.holds) = (1.0, 0.0, f64::INFINITY));
                }
                (step, part, again, fits) = (Some(0), on_by(0, steps), true, false);
                continue;
            }
            // What came to press in this step touched somewhere in it, and rubs from there on: the step again with
            // that. When it touched is told by how hard it presses beside the hardest spot of its joint: what is
            // pressed on grows with the root of the load, so a spot at the edge of it now had none before, and
            // one that presses `x` of the most touched with 1 - x² of the load on. (Gripping only from the next
            // step on, a loose pin's skin under its link read 80 MPa in four steps and 113 in sixteen; so, 125 in four.)
            if let Some(s) = step.filter(|&s| s > 0 && !gripped) {
                let mut most = vec![0.0f64; joints.len()];
                let deep = |p: &Point| -(p.gap + dot(p.apart(&u), p.n)) * p.k;
                points.iter().filter(|p| p.on).for_each(|p| most[p.joint] = most[p.joint].max(deep(p)));
                let (from, to) = (on_by(s - 1, steps), on_by(s, steps));
                for p in points.iter_mut().filter(|p| p.on && !p.held && !joints[p.joint].glued) {
                    let x = (deep(p) / most[p.joint].max(1e-300)).clamp(0.0, 1.0);
                    let when = (((1.0 - x * x) * to - from) / (to - from)).clamp(0.0, 1.0);
                    let a = p.apart(&u);
                    let into = dot(a, p.n);
                    p.met = std::array::from_fn(|k| p.met[k] + when * (a[k] - into * p.n[k] - p.met[k]));
                    (p.held, p.grip, p.slides, p.most) = (true, joints[p.joint].friction, [0.0; 3], 0.0);
                    (gripped, fits) = (true, false);
                }
                if gripped {
                    continue;
                }
            }
            if let Some(s) = step {
                points.iter_mut().for_each(|p| p.steps |= (p.on as u32) << s);
            }
            if step.is_some_and(|s| s + 1 == steps) {
                break;
            }
            // What pressed at the end of this step is held in the next, from where it is now; what let go is not.
            // (So too what the screws alone pressed together.)
            for p in &mut points {
                let j = &joints[p.joint];
                if j.glued {
                    continue;
                }
                let s = p.apart(&u);
                let into = dot(s, p.n);
                let along: P3 = std::array::from_fn(|k| s[k] - into * p.n[k]);
                if !p.on {
                    (p.held, p.met) = (false, along);
                    continue;
                }
                if !p.held {
                    (p.held, p.met, p.grip, p.slides, p.most) = (true, along, j.friction, [0.0; 3], 0.0);
                } else if loaded {
                    // (What slid in this step slid as far as leaves it held with all friction gives: it goes
                    // on from there.)
                    let (by, deep) = (sub(along, p.met), -(p.gap + into));
                    let side = norm(by);
                    if side > deep.max(0.0) && side > 1e-12 {
                        p.met = std::array::from_fn(|k| along[k] - by[k] * deep.max(0.0) / side);
                    }
                    (p.grip, p.slides, p.most) = (j.friction, [0.0; 3], 0.0);
                }
            }
            let Some(s) = step.filter(|_| loaded) else { break };
            (step, part, gripped) = (Some(s + 1), on_by(s + 1, steps), false);
        }
        stepped |= step.is_some();
    }
    // (One that nothing holds has no place to settle in: that it goes, more than half its own size,
    // is the answer.)
    // (Pushed on, and in touch with nothing that is held in the end, straight or through others:
    // how far that goes says little when the push is light.)
    let kept = kept(&points, &hung(&rods));
    let mut loose: Vec<usize> = { let g = gone(&u); (0..models.len()).filter(|&i| off[i] || g.contains(&i) || !kept[i] && pushed(i)).collect() };
    // (What still changes sides is no answer, neither that it holds nor that it comes off.)
    // (Nor is what is held by more than friction gives.)
    if unsettled > 0.01 || (!cg.converged || over) && loose.is_empty() {
        return Err(out_of_time(&format!("solving for how the parts press on each other ({NOT_SETTLED})")));
    }

    let joints_given = joints;
    let joints: Vec<JointResult> = joints
        .iter()
        .enumerate()
        .map(|(j, joint)| {
            let mut r = JointResult { parts: joint.parts, glued: joint.glued, area: (0.0, 0.0), opened: 0.0, opened_at: [0.0; 3], opened_otherwise: None, press: 0.0, shear: 0.0, hardest: (0.0, [0.0; 3]), glue: 0.0, glue_at: [0.0; 3], slides: 0.0, spots: Vec::new() };
            let (mut push, mut sideways, mut sliding) = ([0.0; 3], [0.0; 3], 0.0);
            let mut held: Vec<(P3, f64, f64, P3)> = Vec::new();
            for p in points.iter().filter(|p| p.joint == j) {
                let s = p.apart(&u);
                let along = dot(s, p.n);
                let gap = p.gap + along;
                let press = if p.on { -p.k * gap } else { 0.0 };
                let side: P3 = std::array::from_fn(|k| if p.on { -p.k * p.grip * (s[k] - along * p.n[k] - p.met[k]) } else { 0.0 });
                if p.gap <= ON {
                    r.area.0 += p.area;
                    let open = if joint.glued { 0.0 } else { gap };
                    if open > r.opened {
                        (r.opened, r.opened_at) = (open, p.at);
                    }
                }
                if p.on {
                    r.area.1 += p.area;
                    r.press += press.max(0.0) * p.area;
                    if !joint.glued && p.held && p.grip < 0.99 * joint.friction {
                        sliding += press * p.area;
                    }
                    held.push((p.at, p.area, press, side));
                }
                (0..3).for_each(|k| {
                    push[k] += press * p.n[k] * p.area;
                    sideways[k] += side[k] * p.area;
                });
                r.spots.push(Spot { at: p.at, n: p.n.map(|x| ways[j] * x), gap, press, area: p.area, push: std::array::from_fn(|k| ways[j] * (press * p.n[k] + side[k]) * p.area) , tight: p.tight, end: (p.on, p.grip), steps: p.steps });
            }
            r.shear = norm(sideways);
            // (How hard, as a patch of the joint carries it: at one point it hangs on how the two meshes meet.)
            let reach = PATCH * r.area.1.sqrt();
            for (i, (press, _)) in Cells::of(&held, reach).over_patches().into_iter().enumerate() {
                if press > r.hardest.0 {
                    r.hardest = (press, held[i].0);
                }
            }
            if joint.glued {
                (r.glue, r.glue_at) = glue(&held, r.area.1);
            }
            r.slides = if r.press > 0.0 { sliding / r.press } else { 0.0 };
            r
        })
        .collect();
    // What came of it.
    let mut strips = strips(&points, joints_given, &joints, &ways, &u, bodies);
    seated(&points, joints_given, heads, bolts, &ways, &u, bodies, &mut strips);
    let narrow: Vec<Option<Judge>> = (0..models.len()).map(|i| edges.narrowed(i, bodies, bolts, &joints)).collect();
    let judges: Vec<&Judge> = edges.judges.iter().zip(&narrow).map(|(a, n)| n.as_ref().unwrap_or(a)).collect();
    let sideways = sheared_at_joints(&points, joints_given, &u, models.len());
    let (mut results, reads): (Vec<FeaResult>, Vec<Read>) = crate::pool::map(models.len(), |i| {
        let (m, size, p) = &made[i];
        fea::result_under(m, p, judges[i], size, &u[3 * from[i] as usize..3 * from[i + 1] as usize], &cg, &strips[i], &sideways[i])
    })
    .into_iter()
    .unzip();
    // (Where a part or a screw presses on what is held, what holds it takes that too.)
    let mut takes = |nodes: &[(u32, f64)], force: P3| {
        for &(v, c) in nodes.iter().filter(|n| n.1 != 0.0) {
            let i = from.partition_point(|f| *f <= v) - 1;
            fea::held_by(models[i], (v - from[i]) as usize, force.map(|f| -c * f), &mut results[i].reactions);
        }
    };
    for p in points.iter().filter(|p| p.on) {
        let s = p.apart(&u);
        let (along, k) = (dot(s, p.n), p.k * p.area);
        takes(&p.c, std::array::from_fn(|a| -k * ((p.gap + along) * p.n[a] + p.grip * (s[a] - along * p.n[a] - p.met[a]))));
    }
    for r in &rods {
        r.pushes(&u).into_iter().for_each(|(nodes, f)| takes(nodes, f));
        r.leans.iter().for_each(|(v, f)| takes(&[(*v, 1.0)], f.map(|x| x * r.tension(&u).max(0.0))));
    }
    // (Held back by more than friction gives: it slides away, however far the last round took it.)
    for (r, joint) in joints.iter().zip(joints_given).filter(|j| !heads.iter().any(|h| h.part == j.1.parts.1)) {
        let r: &JointResult = r;
        if !joint.glued && joint.seam.is_none() && r.press > 0.0 && r.shear > 1.1 * joint.friction * r.press {
            for i in [joint.parts.0, joint.parts.1] {
                if unheld[i] && !loose.contains(&i) {
                    loose.push(i);
                }
            }
        }
    }
    loose.sort_unstable();
    let bolts_given = bolts;
    let bolts: Vec<BoltResult> = bolts
        .iter()
        .zip(&rods)
        .map(|(b, r)| {
            BoltResult { name: b.name.clone(), tension: r.tension(&u).max(0.0), shear: r.sheared(&u) }
        })
        .collect();

    // (How it buckles goes by how firm each point is held where it came to rest, all round: with next to nothing left the
    // way it slides, as it was solved, a joint would seem free to slide on.)
    // (Nor with what friction gave where nothing presses any more, as it may have been kept to the end.)
    if enough.is_some() && loose.is_empty() && (points.iter().any(|p| p.on && p.slides != [0.0; 3] || !p.on && p.most > 0.0) || rods.iter().any(|r| r.twist.as_ref().is_some_and(|w| w.slips != 0.0))) {
        points.iter_mut().for_each(|p| p.slides = [0.0; 3]);
        for w in rods.iter_mut().filter_map(|r| r.twist.as_mut()).filter(|w| w.slips != 0.0) {
            (w.stiff, w.slips) = (w.stiff * w.gives, 0.0);
        }
        let links: Vec<Link> = points.iter().filter(|p| p.on).map(|p| Link { nodes: p.c.to_vec(), spring: p.spring() }).chain(rods.iter().flat_map(|r| r.links(true))).collect();
        system.relink(&links, &holds);
        if let Some(s) = &mut spine {
            let held: Vec<([(u32, f64); 1], [f64; 9])> = holds.iter().map(|h| ([(h.0, 1.0)], h.1)).collect();
            s.joined(&nodes, held.iter().map(|h| (&h.0[..], h.1)).chain(links.iter().map(|l| (&l.nodes[..], l.spring))));
        }
        linked.0 = links;
    }
    let buckles = enough.filter(|_| loose.is_empty()).map(|enough| buckles(&models, bodies, heads, &judges, &from, &proj, &nodes, &system, &|| {
        if system.direct() {
            return None;
        }
        let mut s = system_of(worth::SEARCH, &kin_of(&points, &rods));
        s.direct().then(|| { s.relink(&linked.0, &holds); s })
    }, spine.as_ref(), &u, enough, deadline, opts.budget)).map(|b| match b {
        Err(e @ FeaError::OutOfTime { .. }) => Err(e),
        b => Ok(b.map_err(|e| e.to_string())),
    }).transpose()?;
    if bolts.is_empty() && loose.is_empty() && joints.iter().all(|j| j.glued) {
        let pairs: Vec<(usize, usize)> = joints.iter().map(|j| j.parts).collect();
        crate::calculix::write_joined(crate::calculix::begin("glued").as_ref(), &models, &pairs, opts.reach.min(GLUED), &u, buckles.as_ref().and_then(|b| b.as_ref().ok()).map(|b| (b.factor, b.at_least)));
    }
    if loose.is_empty() && (!bolts.is_empty() || joints.iter().any(|j| !j.glued))
        && let Some(to) = crate::calculix::begin("pressed")
    {
        let mut meets: std::collections::BTreeMap<usize, crate::calculix::Meets> = Default::default();
        for p in &points {
            let m = meets.entry(p.joint).or_insert_with(|| crate::calculix::Meets { faces: Default::default(), firm: p.k, friction: (!joints[p.joint].glued).then_some(joints_given[p.joint].friction) });
            (0..2).for_each(|s| _ = m.faces[s].insert(crate::calculix::sorted(std::array::from_fn(|i| p.c[6 * s + i].0))));
        }
        let each = |f: &dyn Fn(&Rod, &Bolt) -> Vec<(Vec<(u32, f64)>, P3)>| -> Vec<(u32, P3)> { rods.iter().zip(bolts_given).flat_map(|(r, b)| f(r, b)).flat_map(|(n, f)| n.into_iter().map(move |(v, c)| (v, f.map(|x| c * x)))).collect() };
        let (pull, over) = (bolts_given.iter().map(|b| b.preload).sum::<f64>(), points.iter().map(|p| p.area).sum::<f64>());
        let shut: Vec<(u32, P3)> = points.iter().flat_map(|p| p.c.map(|(v, c)| (v, p.n.map(|n| -2.0 * pull * p.area / over * c * n)))).collect();
        let apart = |r: &Rod, pull: f64| r.leans.iter().map(|&(v, f)| (vec![(v, 1.0)], f.map(|x| x * pull.max(0.0)))).collect::<Vec<_>>();
        let tight = each(&|r, b| std::iter::once((r.nodes.clone(), r.way.map(|w| -b.preload * w))).chain(apart(r, b.preload)).collect());
        let now = each(&|r, _| r.pushes(&u).into_iter().map(|(n, f)| (n.to_vec(), f)).chain(apart(r, r.tension(&u))).collect());
        crate::calculix::write_pressed(Some(&to), &models, &meets.into_values().collect::<Vec<_>>(), &shut, &tight, &now, &u);
    }
    let rested = rests.iter().zip(&resting).map(|(r, on)| (spot_of(r.0), *on)).collect();
    let result = AssemblyResult { bodies: results, joints, bolts, buckles, loose, unsettled, rounds, iterations, refinements: 0, change: None, moved: Vec::new(), pulled: None, settled: false, sure: Vec::new(), stepped: stepped.then_some(steps), rested, time: start.elapsed() };
    Ok((result, reads, made.into_iter().map(|m| m.1).collect(), narrow))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The seat's own surface is at z = 0 (its flat facets lie under it), and its lead-in runs down from
    /// x = 10 at 45 degrees.
    struct Seat;
    impl fea::SurfaceSnap for Seat {
        fn face_of(&self, tri: u32) -> u32 {
            tri
        }
        fn project(&self, face: u32, p: P3) -> Option<P3> {
            let past = 0.5 * (p[0] + p[2] - 10.0);
            Some(if face == 0 { [p[0], p[1], 0.0] } else { [p[0] - past, p[1], p[2] - past] })
        }
    }

    /// What presses ends where a small round begins, and nowhere along that: not at its facets, 30 degrees from each to the next, nor
    /// where it is made of two faces.
    #[test]
    fn a_rounded_edge_of_what_presses_is_an_edge_where_its_round_begins() {
        /// A block's lower edge at x = 40 rounded by 2, in six facets, of two faces.
        struct Rounded;
        impl fea::SurfaceSnap for Rounded {
            fn face_of(&self, tri: u32) -> u32 {
                // (Two triangles to a side, from the third on those of the round.)
                match tri { 2..=7 => 1, 8..=13 => 2, _ => 10 + tri / 2 }
            }
            fn project(&self, _: u32, _: P3) -> Option<P3> {
                None
            }
            fn square(&self, face: u32, p: P3) -> Option<P3> {
                match face { 1 | 2 => Some(unit([p[0] - 38.0, 0.0, p[2] - 2.0])), 10 => Some([0.0, 0.0, 1.0]), _ => None }
            }
        }
        let mut outline = vec![[0.0, 0.0]];
        outline.extend((0..=6).map(|i| { let (s, c) = (std::f64::consts::FRAC_PI_2 * i as f64 / 6.0).dsin_cos(); [38.0 + 2.0 * s, 2.0 - 2.0 * c] }));
        outline.extend([[40.0, 20.0], [0.0, 20.0]]);
        let n = outline.len() as u32;
        let vertices: Vec<P3> = [0.0, 30.0].iter().flat_map(|&y| outline.iter().map(move |p| [p[0], y, p[1]])).collect();
        let mut triangles: Vec<[u32; 3]> = (0..n).flat_map(|k| { let m = (k + 1) % n; [[k, n + k, n + m], [k, n + m, m]] }).collect();
        triangles.extend((1..n - 1).flat_map(|k| [[0, k, k + 1], [n, n + k + 1, n + k]]));
        let mut block = faces(vertices, triangles);
        block.options.surface = Some(fea::SurfaceRef(std::sync::Arc::new(Rounded)));
        let (points, sides) = round_piece([20.0, 15.0, -10.0], [0.0, 0.0, 1.0], 60.0, 10.0);
        let mut floor = faces(points, sides);
        floor.options.surface = None;
        let (on_it, on_floor) = rims(&block, &floor, ON, 0.1, false);
        let round: Vec<&JointRim> = on_it.iter().filter(|r| r.round.is_some()).collect();
        assert!(!round.is_empty() && round.iter().all(|r| (r.a[0] - 38.0).abs() < 1e-5 && (r.b[0] - 38.0).abs() < 1e-5 && (r.round.unwrap() - 2.0).abs() < 1e-6), "{round:?}");
        let long: f64 = round.iter().map(|r| norm(sub(r.a, r.b))).sum();
        assert!((long - 30.0).abs() < 1e-5, "{long}");
        assert!(round.iter().all(|r| dot(r.joined, [0.0, 0.0, -1.0]) > 0.999_999 && r.free[0] > 0.7));
        // (The other three sides are sharp.)
        assert!(on_it.iter().filter(|r| r.round.is_none()).all(|r| r.a[0] < 38.001 && (r.a[0] < 1e-5 || r.a[1] < 1e-5 || r.a[1] > 29.999)), "{on_it:?}");
        assert_eq!(on_it.len(), on_floor.len());
    }

    /// A greater width further along an edge counts where that runs out into a sharp tip, and nowhere beside a strip as narrow all along.
    #[test]
    fn only_a_sharp_tip_is_as_wide_as_further_on() {
        let on = |from: f64| (0..20).map(move |i| {
            let at = |t: usize| [from + t as f64, 0.0, 0.0];
            JointRim { a: at(i), b: at(i + 1), glued: false, joined: [0.0, 0.0, 1.0], free: [0.0, -1.0, 0.0], ring: false, sag: 0.0, round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really: None }
        });
        // A corner of 45 degrees: as wide as it is far from it, each end of it as the other has it.
        let plain: Vec<JointRim> = on(0.0).collect();
        let slant = |from: f64, to: f64| JointRim { a: [from, 0.0, 0.0], b: [to, 3.0, 0.0], ..plain[0] };
        let rims: Vec<JointRim> = plain.iter().copied().chain([slant(0.0, 3.0), slant(20.0, 17.0)]).collect();
        let with = |w: &[f64]| -> Vec<f64> { w.iter().copied().chain([1.0, 1.0]).collect() };
        let tip: Vec<f64> = (0..20).map(|i| i as f64 + 0.5).collect();
        let of = |rims: &[JointRim], w: &[f64]| -> Vec<f64> { along_edges(rims, &with(w)[..rims.len()], &with(w)[..rims.len()])[..20].to_vec() };
        assert!(of(&rims, &tip).iter().all(|w| *w == 19.5), "{:?}", of(&rims, &tip));
        let other: Vec<f64> = tip.iter().rev().copied().collect();
        assert!(of(&rims, &other).iter().all(|w| *w == 19.5));
        // (With nothing to say that it is a tip it is none.)
        assert_eq!(of(&plain, &tip), tip);
        // An angle's leg: 3 wide, but for its corner, where it is as wide as the other is long. Cut off aslant as well.
        let leg: Vec<f64> = (0..20).map(|i| if i < 2 { 80.0 } else { 3.0 }).collect();
        assert_eq!(of(&plain, &leg), leg);
        assert_eq!(of(&rims, &leg), leg);
        // And a foot of 3 on the same line as one of 40, apart from it.
        let two: Vec<JointRim> = on(0.0).chain(on(24.0)).collect();
        let wide: Vec<f64> = (0..40).map(|i| if i < 20 { 40.0 } else { 3.0 }).collect();
        assert_eq!(along_edges(&two, &wide, &wide), wide);
    }

    /// How wide what presses is goes from each edge of it straight across to the other side, not to the edge round the corner.
    #[test]
    fn what_presses_is_as_wide_from_each_edge_as_it_goes_on() {
        // A strip 2 wide and 10 long on a face, its outer long edge that face's own.
        let up = [0.0, 0.0, 1.0];
        let edge = |a: P3, b: P3, free: P3| (0..10).map(move |i| {
            let at = |t: f64| -> P3 { std::array::from_fn(|k| a[k] + t * (b[k] - a[k])) };
            JointRim { a: at(i as f64 / 10.0), b: at((i + 1) as f64 / 10.0), glued: false, joined: up, free, ring: false, sag: 0.0, round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really: None }
        });
        let mut rims: Vec<JointRim> = edge([2.0, 0.0, 0.0], [2.0, 10.0, 0.0], [1.0, 0.0, 0.0])
            .chain(edge([0.0, 10.0, 0.0], [0.0, 0.0, 0.0], up))
            .chain(edge([0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, -1.0, 0.0]))
            .chain(edge([2.0, 10.0, 0.0], [0.0, 10.0, 0.0], [0.0, 1.0, 0.0]))
            .collect();
        measure_across(&mut rims, 0.5, &|_| 0.0, &|_, _, _| f64::INFINITY);
        for (i, r) in rims.iter().enumerate() {
            let wide = if i < 20 { 2.0 } else { 10.0 };
            assert!((r.across - wide).abs() < 1e-9, "{i}: {r:?}");
        }
        // Where the two do not touch between two edges, they are not of one strip.
        measure_across(&mut rims, 0.5, &|p| if (p[0] - 1.0).abs() < 0.9 { 0.2 } else { 0.0 }, &|_, _, _| f64::INFINITY);
        assert!(rims[..20].iter().all(|r| r.across.is_infinite()), "{rims:?}");
        // A ring 2.4 wide with facets of 1.3 round it is that wide from each of them.
        let ring = |radius: f64, n: usize, out: f64| (0..n).map(move |i| {
            let at = |k: usize| { let (s, c) = (2.0 * std::f64::consts::PI * (k % n) as f64 / n as f64).dsin_cos(); [radius * c, radius * s, 0.0] };
            let (p, q) = (at(i), at(i + 1));
            let free = unit([out * (p[0] + q[0]), out * (p[1] + q[1]), 0.0]);
            JointRim { a: p, b: q, glued: true, joined: up, free, ring: false, sag: 0.0, round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really: None }
        });
        let mut tube: Vec<JointRim> = ring(8.0, 38, 1.0).chain(ring(5.6, 34, -1.0)).collect();
        let inside = |p: P3| { let r = (p[0] * p[0] + p[1] * p[1]).sqrt(); r < 8.0 && r > 5.5 };
        measure_across(&mut tube, 0.5, &|_| 0.0, &|p, way, enough| {
            let mut t = 0.0;
            while t < enough.min(50.0) && inside(std::array::from_fn(|k| p[k] + t * way[k])) { t += 0.01; }
            t
        });
        assert!(tube.iter().all(|r| (r.across - 2.4).abs() < 0.1), "{:?}", tube.iter().map(|r| r.across).collect::<Vec<_>>());
        // Half a round seat goes straight down from its edges: nothing lies across from them.
        let at = |k: usize| { let (s, c) = (std::f64::consts::PI * k as f64 / 24.0).dsin_cos(); [10.0 * c, 0.0, -10.0 * s] };
        let mut seat: Vec<JointRim> = [(at(0), [-1.0, 0.0, 0.0]), (at(24), [1.0, 0.0, 0.0])].map(|(p, n)| JointRim { a: p, b: [p[0], 5.0, p[2]], glued: false, joined: n, free: up, ring: false, sag: 0.0, round: None, across: f64::INFINITY, here: f64::INFINITY, tip: false, really: None }).to_vec();
        measure_across(&mut seat, 0.5, &|_| 0.0, &|_, _, _| f64::INFINITY);
        assert!(seat.iter().all(|r| r.across.is_infinite()), "{seat:?}");
    }

    /// A finer mesh finds what was nearest on the one before also where its spots lay far apart.
    #[test]
    fn the_nearest_spot_is_found_where_they_lie_far_apart() {
        let spot = |x: f64, area: f64| Spot { at: [x, 0.0, 0.0], n: [0.0, 0.0, 1.0], gap: 0.0, press: 0.0, area, push: [0.0; 3], tight: (false, 0.0), end: (false, 0.0), steps: 0 };
        // A thousand close to a hole, and ten away from it.
        let spots: Vec<Spot> = (0..1000).map(|i| spot(0.01 * i as f64, 1e-4)).chain((0..10).map(|i| spot(11.0 + i as f64, 1.0))).collect();
        let near = Nearest::of(spots.iter().map(|s| s.at).collect(), spots.iter().map(|s| s.n).collect(), spots.iter().map(|s| s.area).sum());
        for x in [0.123, 9.99, 11.4, 13.45, 17.6, 20.2] {
            let least = spots.iter().map(|s| (s.at[0] - x).abs()).fold(f64::INFINITY, f64::min);
            assert_eq!(near.at([x, 0.0, 0.0], [0.0, 0.0, 1.0]).map(|i| (spots[i].at[0] - x).abs()), Some(least), "{x}");
        }
        assert!(near.at([1000.0, 0.0, 0.0], [0.0, 0.0, 1.0]).is_none());
        // (Nor round a corner, however near.)
        assert!(near.at([0.123, 0.0, 0.0], [1.0, 0.0, 0.0]).is_none());
    }

    /// What a patch of a joint carries is the same by cells as spot by spot.
    #[test]
    fn a_patch_by_cells_is_the_same_as_spot_by_spot() {
        let at = |i: usize, k: f64| ((i as f64 * k).dsin() * 43758.5453).fract();
        let held: Vec<(P3, f64, f64, P3)> = (0..3000).map(|i| ([40.0 * at(i, 1.3), 25.0 * at(i, 2.7), 2.0 * at(i, 0.7)], 1.0 + at(i, 3.1).abs(), 30.0 * at(i, 5.9), [at(i, 7.7), at(i, 0.3), at(i, 9.1)])).collect();
        for reach in [0.4, 3.0, 12.0, 200.0] {
            let by = Cells::of(&held, reach).over_patches();
            for i in (0..held.len()).step_by(37) {
                let mut t = (0.0, 0.0, [0.0; 3]);
                for h in held.iter().filter(|h| (0..3).all(|k| (h.0[k] - held[i].0[k]).abs() <= reach)) {
                    add(&mut t, &(h.1, h.1 * h.2, h.3.map(|x| h.1 * x)));
                }
                let (a, b) = (by[i], (t.1 / t.0, norm(t.2) / t.0));
                assert!((a.0 - b.0).abs() < 1e-10 && (a.1 - b.1).abs() < 1e-10, "{reach} {i}: {a:?} {b:?}");
            }
        }
    }

    /// Laps `long` by `wide`, sheared most at both ends, as thick straps do to stiff glue: it falls to a third within `within`. All
    /// of them are pushed as hard along each mm of width.
    #[test]
    fn more_glue_than_a_data_sheets_lap_behind_an_edge_does_not_count_for_more() {
        let lap = |long: f64, wide: f64, within: f64| {
            let shear = |x: f64| (-x / within).dexp() + ((x - long) / within).dexp();
            let (n, m) = ((long / 0.5) as usize, (wide / 1.25) as usize);
            let mut held: Vec<(P3, f64, f64, P3)> = (0..n).flat_map(|i| (0..m).map(move |j| (i, j))).map(|(i, j)| {
                let x = 0.5 * (i as f64 + 0.5);
                ([x, 1.25 * (j as f64 + 0.5), 0.0], 0.625, 0.0, [shear(x), 0.0, 0.0])
            }).collect();
            let all = 200.0 * wide / held.iter().map(|h| h.1 * h.3[0]).sum::<f64>();
            held.iter_mut().for_each(|h| h.3[0] *= all);
            glue(&held, long * wide).0
        };
        // Its data sheet's own lap reads what its data sheet does, the mean: 200 N a mm over 12.5 of it. (Within the row of spots
        // half of which is over the edge.)
        let sheet = lap(12.5, 25.0, 4.0);
        assert!((0.95..1.2).contains(&(sheet / 16.0)), "{sheet}");
        // Four and eight times as much glue helps some, as both ends are farther from each other, and then no more, however wide.
        let (four, eight, large) = (lap(50.0, 25.0, 4.0), lap(100.0, 25.0, 4.0), lap(100.0, 100.0, 4.0));
        assert!(four > 0.45 * sheet && (eight / four - 1.0).abs() < 0.02 && (large / four - 1.0).abs() < 0.02, "{sheet} {four} {eight} {large}");
        // Sheared evenly it is what it is.
        let even = lap(100.0, 100.0, 1e6);
        assert!((even / 2.0 - 1.0).abs() < 1e-6, "{even}");
    }

    /// A pin in a hole 10 long and 20 across, by how hard it is pressed so far along: evenly, less and less (half of its length
    /// is then the third part from the end, so two thirds carry it), only near the mouth, and one way at one end and the other
    /// at the other, which no spreading along it can carry.
    #[test]
    fn what_presses_beside_a_judged_place_gets_elements_as_small() {
        // A pin lies on the edge of its hole at the first two; the lug is judged to the side of it, and the last is far off.
        let on = [[0.1, -3.0, 0.1], [0.5, -3.0, 0.1], [0.0, -3.0, 3.5]];
        let got = with_beside(vec![([1.07, -2.91, 0.45], 0.13)], &on);
        assert_eq!(got, [([1.07, -2.91, 0.45], 0.13), (on[0], 0.13), (on[1], 0.13)]);
    }

    /// However long a pin is, its hole is pressed in the middle of the strip as Hertz has it. (Over a patch as wide as the strip
    /// is long it read 21% low from 35 mm on.)
    #[test]
    fn a_long_strip_is_read_in_its_middle() {
        for long in [10, 100, 400] {
            let held: Vec<(P3, f64, f64)> = (-15..15).flat_map(|k| (0..4 * long).map(move |j| (0.1 * (k as f64 + 0.5), 0.25 * j as f64))).map(|(x, z)| ([x, 0.0, z], 0.025, 100.0 * (1.0 - (x / 1.5).powi(2)).sqrt())).collect();
            let most = by_patches(&held, [0.0, 0.0, 1.0], STEEP * 1.5).into_iter().fold(0.0, f64::max);
            assert!((98.0..=100.0).contains(&most), "{most} with {long}");
        }
    }

    /// What a patch carries is the same by cells as by each of its spots, whichever way the strip goes.
    #[test]
    fn a_patch_by_cells_is_what_its_spots_come_to() {
        let mut seed = 5u64;
        let mut any = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as f64 / (1u64 << 31) as f64 };
        for (axis, beside) in [([0.0, 0.0, 1.0], 0.3), ([0.0, 1.0, 0.0], 2.0), (unit([1.0, 2.0, -0.5]), 0.7), (unit([-1.0, 0.02, 0.0]), 9.0)] {
            let side = unit(cross(axis, [0.3, 0.1, 1.0]));
            let up = cross(axis, side);
            let held: Vec<(P3, f64, f64)> = (0..3000).map(|_| {
                let ((s, c), z) = ((1.5 * any()).dsin_cos(), 40.0 * any());
                (std::array::from_fn(|k| 12.5 * (c * side[k] + s * up[k]) + z * axis[k]), 0.01 + 0.05 * any(), 100.0 * any())
            }).collect();
            let reach = PATCH * held.iter().map(|h| h.1).sum::<f64>().sqrt();
            for (i, x) in by_patches(&held, axis, beside).into_iter().enumerate() {
                let (area, all) = held.iter().filter(|h| { let d = sub(h.0, held[i].0); d.iter().all(|x| x.abs() <= reach) && dot(d, d) - dot(d, axis).powi(2) <= beside * beside }).fold((0.0, 0.0), |t, h| (t.0 + h.1, t.1 + h.1 * h.2));
                assert!((x * area / all - 1.0).abs() < 1e-9, "{x} for {} along {axis:?}", all / area);
            }
        }
    }

    #[test]
    fn a_leaning_pin_is_judged_by_as_much_of_its_hole_as_can_carry_it() {
        let (r, long) = (10.0, 10.0);
        let turn = 2.0 * std::f64::consts::PI;
        let point = |a: f64, z: f64| {
            let n = [a.dcos(), a.dsin(), 0.0];
            Point { joint: 0, c: [(0, 0.0); 12], n, gap: 0.0, area: turn * r / 360.0 * 0.05, at: [r * n[0], r * n[1], z], k: 1.0, on: true, grip: 0.0, slides: [0.0; 3], most: 0.0, met: [0.0; 3], held: false, steps: 0, stepped: None, of: [0, 0], tight: (false, 0.0), ends: None }
        };
        let all: Vec<Point> = (0..360).flat_map(|k| (0..200).map(move |j| (k, j))).map(|(k, j)| point(turn * (k as f64 + 0.5) / 360.0, 0.05 * (j as f64 + 0.5))).collect();
        let of: Vec<&Point> = all.iter().collect();
        // (As Hertz has it: the strip and the pressure at its middle both go as the root of what a mm carries.)
        let go = |load: &dyn Fn(f64) -> f64| {
            let press = |p: &Point| {
                let q = load(p.at[2]);
                let half = 0.3 * q.abs().sqrt();
                let x = (p.n[1] / half).abs();
                if q != 0.0 && x < 1.0 && p.n[0] * q > 0.0 { 100.0 * q.abs().sqrt() * (1.0 - x * x).sqrt() } else { 0.0 }
            };
            let push = of.iter().fold([0.0; 3], |t, p| std::array::from_fn(|k| t[k] + press(p) * p.n[k] * p.area));
            let patches: Vec<f64> = of.iter().filter(|p| press(p) > 0.0).map(|p| press(p)).collect();
            balanced(&of, &press, &patches, push, r)
        };
        let near = |a: f64, b: f64| (a - b).abs() < 0.04 * b;
        let (even, over) = go(&|_| 1.0);
        assert!(near(even, 100.0 / PRESSED) && near(over, long), "{even} over {over}");
        // All of 1 on two thirds of it is 0.75 a mm there.
        let (less, over) = go(&|z| 1.0 - z / long);
        // (Each slice counts by the hardest of it, which where the push falls off comes to some hundredths more.)
        assert!((1.0..1.08).contains(&(less / (100.0 * 0.75f64.sqrt() / PRESSED))) && near(over, 2.0 / 3.0 * long), "{less} over {over}");
        let (mouth, over) = go(&|z| if z < 2.0 { 1.0 } else { 0.0 });
        // (No less than it is as it lies, and that counts then.)
        assert!(mouth > 0.98 * 100.0 / PRESSED && near(over, 2.0), "{mouth} over {over}");
        assert_eq!(go(&|z| if z < 3.0 { 1.0 } else if z > 8.0 { -0.4 } else { 0.0 }).0, f64::INFINITY);
    }

    /// A pin of 6 in a hole of 8, 5 long, with 20 N on it, all of that on one row of spots: what Hertz has for it, seen from the
    /// pin or from the hole. (From one of them it was read 23% low, and the strip on the other part marked twice the gap off.)
    #[test]
    fn a_strip_narrower_than_the_mesh_is_judged_by_hertz_from_either_side() {
        let steel = fea::Elastic::isotropic(210_000.0, 0.3, 7850.0);
        let by_hand = {
            let gives: f64 = 2.0 * 0.91 / 210_000.0;
            let round: f64 = 1.0 / 3.0 - 1.0 / 4.0;
            ((4.0 * round / (std::f64::consts::PI * gives)).sqrt() / PRESSED, (16.0 * gives / (std::f64::consts::PI * round)).sqrt())
        };
        // (Its way is out of the other part: inward on the pin, outward on the hole.)
        for (r, into) in [(3.0, -1.0), (4.0, 1.0)] {
            let point = |k: usize, j: usize| {
                let e = [(k as f64).to_radians().dcos(), (k as f64).to_radians().dsin(), 0.0];
                let z = 0.1 * (j as f64 + 0.5);
                Point { joint: 0, c: [(0, 0.0); 12], n: e.map(|x| into * x), gap: 1.0 - e[0], area: 1f64.to_radians() * r * 0.1, at: [r * e[0], r * e[1], z], k: 1.0, on: k == 0, grip: 0.0, slides: [0.0; 3], most: 0.0, met: [0.0; 3], held: false, steps: 0, stepped: None, of: [0, 0], tight: (false, 0.0), ends: None }
            };
            let all: Vec<Point> = (0..360).flat_map(|k| (0..50).map(move |j| (k, j))).map(|(k, j)| point(k, j)).collect();
            let of: Vec<&Point> = all.iter().collect();
            let press = |p: &Point| if p.on { 4.0 / (1f64.to_radians() * r) } else { 0.0 };
            let (counts, half, _) = narrow(&of, &press, &[0.0; 3], r, [&steel, &steel]).unwrap();
            assert!((counts / by_hand.0 - 1.0).abs() < 0.03 && (half / by_hand.1 - 1.0).abs() < 0.03, "{counts} {half}, by hand {by_hand:?}");
            // Across from the pin's skin lies the hole's, and the other way round.
            let other = 7.0 - r;
            let beside = all.iter().find(|p| p.at[0].abs() < 1e-9).unwrap().across();
            assert!((beside[1].abs() - other).abs() < 1e-9, "{beside:?}");
        }
    }

    fn faces(vertices: Vec<P3>, triangles: Vec<[u32; 3]>) -> FeaProblem {
        let options = fea::FeaOptions { surface: Some(fea::SurfaceRef(std::sync::Arc::new(Seat))), ..Default::default() };
        FeaProblem { vertices, triangles, material: fea::Elastic::isotropic(70_000.0, 0.3, 2700.0), supports: vec![], loads: vec![], options }
    }

    /// A pin's face is round, and by how much; a flat face is not, nor a block in a corner, nor one with its edges rounded.
    #[test]
    fn a_round_face_is_told_by_which_way_it_faces() {
        let pin = |r: f64, part: f64| -> Vec<(P3, P3)> { (0..60).map(|i| { let (s, c) = (part * i as f64 / 60.0).dsin_cos(); ([4.0 + r * c, r * s - 1.0, (i % 7) as f64], [c, s, 0.0]) }).collect() };
        for (r, part) in [(5.0, 6.28), (5.0, 1.2), (0.6, 3.0)] {
            assert!((radius(&pin(r, part)).unwrap() / r - 1.0).abs() < 1e-9, "{r} {part}");
        }
        let flat: Vec<(P3, P3)> = (0..60).map(|i| ([i as f64, (i % 7) as f64, 0.0], [0.0, 0.0, 1.0])).collect();
        assert_eq!(radius(&flat), None);
        let corner: Vec<_> = flat.iter().copied().chain(flat.iter().map(|p| ([0.0, p.0[1], p.0[0]], [1.0, 0.0, 0.0]))).collect();
        assert_eq!(radius(&corner), None);
        let rounded: Vec<_> = corner.into_iter().chain(pin(1.0, 1.57)).collect();
        assert_eq!(radius(&rounded), None);
    }

    /// A plate on a pin that also lies on the pin's flange: its hole is found round beside the flat face, and is one where it
    /// is made of two halves. (All in one that was no round face, and a plate was judged by all of the stress of its skin.)
    #[test]
    fn a_hole_is_found_round_beside_the_flange_its_plate_lies_on() {
        let point = |at: P3, n: P3| Point { joint: 0, c: [(0, 0.0); 12], n, gap: 0.0, area: 1.0, at, k: 1.0, on: false, grip: 0.0, slides: [0.0; 3], most: 0.0, met: [0.0; 3], held: false, steps: 0, stepped: None, of: [0, 0], tight: (false, 0.0), ends: None };
        let half = |r: f64, from: f64| -> Vec<Point> { (0..60).map(|i| { let (s, c) = (from + 3.14 * i as f64 / 60.0).dsin_cos(); point([r * c, r * s, (i % 7) as f64], [c, s, 0.0]) }).collect() };
        let flange: Vec<Point> = (0..60).map(|i| point([i as f64, (i % 7) as f64, 0.0], [0.0, 0.0, 1.0])).collect();
        let (one, two, wide) = (half(5.0, 0.0), half(5.0, 3.14), half(8.0, 0.0));
        let found = |of: &[&Vec<Point>]| round_faces(of.iter().map(|f| f.iter().collect())).into_iter().map(|(p, r)| (p.len(), (r * 1e6).round() / 1e6)).collect::<Vec<_>>();
        assert_eq!(found(&[&flange, &one, &two]), [(120, 5.0)]);
        assert_eq!(found(&[&one, &flange, &wide]), [(60, 5.0), (60, 8.0)]);
        assert_eq!(found(&[&flange]), []);
    }

    /// Each turn of an M6 takes what a slice with the thread's teeth has it take, in steel and in plastic. (All
    /// but evenly less towards the tip, steel's first two took 31% for 45%, and beside a tapped hole it read
    /// 28 MPa for 39.)
    #[test]
    fn the_first_turns_of_a_thread_take_the_most() {
        let steel = [20.1, 25.0, 16.3, 10.9, 7.5, 5.3, 3.8, 2.9, 2.4, 2.1, 2.0, 1.8];
        let plastic = [11.5, 15.4, 10.9, 8.6, 7.3, 6.5, 6.0, 5.7, 5.7, 5.9, 6.6, 9.8];
        for (stiff, of) in [(283_000.0, steel), (4_300.0, plastic)] {
            let each: Vec<f64> = (0..12).map(|k| (0..50).map(|i| turn(k as f64 + (i as f64 + 0.5) / 50.0, 6.0, 12.0, stiff)).sum()).collect();
            let all: f64 = each.iter().sum();
            let got: Vec<f64> = each.iter().map(|x| 100.0 * x / all).collect();
            // (All but the last: it runs out there, where the slice's still takes a tenth in plastic.)
            assert!(got.iter().zip(of).take(11).all(|(g, o)| (g - o).abs() < 5.0), "{got:.1?}");
            assert!((got[0] + got[1] - of[0] - of[1]).abs() < 4.0, "{got:.1?}");
        }
    }

    /// Beside a chamfer the chamfer's facet may be nearer than the coarse one of the face that is pressed.
    /// Held against the chamfer's surface, run on past its edge, the parts were inside each other there.
    #[test]
    fn a_gap_is_to_the_face_that_is_pressed_not_to_the_chamfer_beside_it() {
        let lies = faces(vec![[-30.0, -30.0, 0.0], [0.0, 30.0, 0.0], [30.0, -30.0, 0.0]], vec![[0, 1, 2]]);
        let seat = faces(
            vec![[10.0, -30.0, -0.1], [10.0, 30.0, -0.1], [-30.0, 0.0, -0.1], [10.0, -30.0, 0.0], [14.0, 0.0, -4.0], [10.0, 30.0, 0.0]],
            vec![[0, 1, 2], [3, 4, 5]],
        );
        let at = |x: f64, of: [u32; 2], gap: f64| Point { joint: 0, c: [(0, 0.0); 12], n: [0.0, 0.0, 1.0], gap, area: 1.0, at: [x, 0.0, 0.0], k: 1.0, on: false, grip: 0.0, slides: [0.0; 3], most: 0.0, met: [0.0; 3], held: false, steps: 0, stepped: None, of, tight: (false, 0.0), ends: None };
        let mut points = [at(5.0, [0, 0], 0.1), at(9.95, [0, 0], 0.1), at(11.0, [0, 1], 0.7)];
        true_gaps(&mut points, &lies, &seat);
        assert_eq!(points[0].gap, 0.0);
        assert_eq!(points[1].gap, 0.0);
        // Over the chamfer it is open, by how far that is.
        assert!((points[2].gap - 0.5f64.sqrt()).abs() < 1e-9, "{}", points[2].gap);
    }

    /// A push at a place along a screw goes into what holds its end as that push and what it turns there.
    #[test]
    fn what_holds_a_shank_takes_a_push_beside_it_as_one_piece() {
        let at: Vec<P3> = (0..60).map(|i| { let (s, c) = (i as f64 * 0.7).dsin_cos(); [3.0 * c, 3.0 * s, 0.1 * i as f64] }).collect();
        let nodes: Vec<(u32, f64)> = (0..60).map(|i| (i, 1.0 / 60.0)).collect();
        let p = [0.0, 0.0, 14.0];
        let c = carried(&nodes, |v| at[v as usize], p).unwrap();
        let sum = c.iter().fold([0.0; 4], |t: [f64; 4], &(v, w)| { let x = at[v as usize]; [t[0] + w, t[1] + w * x[0], t[2] + w * x[1], t[3] + w * x[2]] });
        assert!((sum[0] - 1.0).abs() < 1e-9 && sum[1].abs() < 1e-9 && sum[2].abs() < 1e-9 && (sum[3] - 14.0).abs() < 1e-9, "{sum:?}");
        // (Nothing in one plane can say how it turns.)
        assert!(carried(&nodes, |v| [at[v as usize][0], at[v as usize][1], 0.0], p).is_none());
    }

    /// A thread pushes its hole apart all round by the lean of its flanks, and pushes nothing anywhere as a whole.
    #[test]
    fn a_thread_pushes_its_hole_apart_and_nothing_away() {
        // (Unevenly spread, as the nodes of a mesh are.)
        let at: Vec<P3> = (0..90).map(|i| { let (s, c) = (i as f64 * 0.7 + 0.1 * (i % 3) as f64).dsin_cos(); [1.0 + 2.5 * c, 2.5 * s, 4.0 + 0.1 * i as f64] }).collect();
        let nodes: Vec<(u32, f64)> = (0..90).map(|i| (i, 1.0 / 90.0)).collect();
        let b = Bolt { name: "m6".into(), parts: (0, 1), through: Vec::new(), head: [1.0, 0.0, 0.0], way: [0.0, 0.0, 1.0], d: 6.0, free: 4.0, thread: 9.0, seats: [10.0; 2], bore: 0.0, nut: false, preload: 1.0, e: 2e5, rubs: 0.3, by_hold: false };
        let l = leans(&nodes, |v| at[v as usize], &b);
        let sum = l.iter().fold([0.0; 3], |t: P3, x| std::array::from_fn(|k| t[k] + x.1[k]));
        let out: f64 = l.iter().map(|(v, f)| { let p = at[*v as usize]; ((p[0] - 1.0) * f[0] + p[1] * f[1]) / 2.5 }).sum();
        assert!(norm(sum) < 1e-12 && (out - 0.577).abs() < 0.01, "{sum:?} {out}");
        // (With no hole there is no wall to push on.)
        assert!(leans(&nodes, |v| [1.0, 0.0, at[v as usize][2]], &b).is_empty());
    }

    #[test]
    fn a_head_is_a_round_piece_on_a_flat_seat_with_a_hole() {
        let up = unit([0.3, -0.5, 0.8]);
        let (v, t) = round_piece([1.0, 2.0, 3.0], up, 5.0, 6.0);
        let size = crate::tetmesh::enclosed_volume(&v, &t);
        assert!((size / (std::f64::consts::PI * 25.0 * 6.0) - 1.0).abs() < 0.004, "{size}");
        // A ring from 3.3 to 8 wide, seen from above and from below; and one with no hole.
        let ring = |inner: f64| {
            let (mut v, mut t) = (Vec::new(), Vec::new());
            for k in 0..48u32 {
                let (s, c) = (std::f64::consts::TAU * k as f64 / 48.0).dsin_cos();
                v.extend([[inner * c, inner * s, 2.0], [8.0 * c, 8.0 * s, 2.0]]);
                let n = 2 * ((k + 1) % 48);
                t.extend([[2 * k, 2 * k + 1, n + 1], [2 * k, n + 1, n]]);
            }
            FeaProblem { vertices: v, triangles: t, material: fea::Elastic::isotropic(1.0, 0.3, 1.0), supports: Vec::new(), loads: Vec::new(), options: Default::default() }
        };
        let (at, up) = ([0.0, 0.0, 2.0], [0.0, 0.0, 1.0]);
        assert!(sits_flat(&ring(3.3), at, up, 3.0, 5.0));
        assert!(!sits_flat(&ring(3.3), at, [0.0, 0.0, -1.0], 3.0, 5.0));
        assert!(!sits_flat(&ring(0.1), at, up, 3.0, 5.0));
        assert!(!sits_flat(&ring(3.3), [6.0, 0.0, 2.0], up, 3.0, 5.0));
    }
}
