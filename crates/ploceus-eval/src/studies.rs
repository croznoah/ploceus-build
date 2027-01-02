//! Studies of a finished design past plain strength: how it rings, what heat does to it over
//! time and how strong it is while hot, how it bends when that is a lot, how parts hold together,
//! and where it has material to spare.
//!
//! ```text
//! let s = studies::vibration(&model, "bracket", "main", None, false)?;  // for a picture of it
//! check natural_frequency(bracket) >= 80 Hz                            // the same, as a check
//! ```
//!
//! The checks (`physics::studies`) and the app read the same functions, so they say the same; what
//! was solved is kept, so the second to ask waits for nothing. Each run has its budget: a run out
//! of time says so and gives no answer.

use crate::kept::{Kept, Key};
use crate::loads::{LoadCase, LoadKind};
use crate::physics::{HeatMap, heat};
use crate::sim::fea::{self, Setting, principal_dir};
use crate::sim::g;
use crate::sim::mat::SimMat;
use crate::sim::unsure;
use crate::{Model, PartModel};
use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::par::each;
pub use ploceus_sim::assembly::JointResult;
pub use ploceus_sim::fea::QuadMesh;
use ploceus_sim::assembly::{self, AssemblyOptions, AssemblyResult, Bolt, Joint};
use ploceus_sim::fasteners::Grade;
use ploceus_sim::fea::{FeaError, FeaResult, Load, Pull, Support, Warmth};
pub use ploceus_sim::lighten::Hole;
use ploceus_sim::material::Grain;
use ploceus_sim::lighten::{self, Allowed, LightenOptions, Lightened};
use ploceus_sim::modal::{self, Carried, CarriedOn, ModalResult};
use ploceus_sim::nonlinear::{self, LargeOptions, LargeResult, Law, Moved};
use ploceus_sim::shaking::{self, ShakeOptions, Sway};
use ploceus_sim::softening::{self, ThermalMaterial};
pub use ploceus_sim::thermal::{Course, Warming};
use ploceus_sim::thermal::{self, ThermalResult, ThermalSetup};
use std::sync::Arc;

type Res<T> = Result<T, String>;

/// A check on one of these as it was asked, for a picture of the same run.
#[derive(Clone, Debug)]
pub struct Studied {
    /// The check, as written.
    pub check: String,
    pub part: String,
    /// The load case it does worst in.
    pub case: String,
    pub ask: Ask,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// What shakes it, Hz.
    Rings(Option<f64>),
    Shakes(Shaking),
    /// Its welds, taking the loads this many times over (or once).
    Welds(Option<f64>),
    Hot(WarmedBy),
    Bends,
    Holds { glued: Glued, tight: Option<f64>, between: Option<String> },
    /// Over these cases; the holes that were tried, and what came of it.
    Spares { want: Want, cases: Vec<String>, holes: Vec<Hole>, lines: Vec<String>, tried: Res<Tried> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum WarmedBy {
    /// All of it at this, °C.
    Even(f64),
    /// By the heat solve of this case.
    Case(String),
}

/// The room parts are made and fitted in, °C.
pub const ROOM: f64 = 23.0;

/// How much of what shakes it a part swallows, of critical, by what it is made of (more makes it
/// swing less, so these are at the low end). Printed bars give 1 to 2 %, and screws and what a part
/// carries take some more; machined and welded metal 1 to 2 % (NASA SP-8050), wood 0.4 to 1.9 %,
/// rubber about 5 %, laminated plastic 4 to 10 %. `docs/rule-sources.md` has where they are from.
pub fn damping(m: &ploceus_sim::material::Material) -> f64 {
    use ploceus_sim::material::Class;
    match m.class {
        Class::Rubber => 0.05,
        Class::Plastic if m.e_xy < 200.0 => 0.05,
        Class::Plastic => 0.02,
        Class::Composite => 0.02,
        _ => 0.01,
    }
}

/// How fine a study's mesh is: each level has two and a half times the elements of the one before.
pub(crate) type Level = u32;

fn finer(tets: usize, level: Level) -> usize {
    (tets as f64 * [1.0, 2.5, 6.0, 15.0][level.min(3) as usize]) as usize
}

/// The finest there is.
const FINEST: Level = 3;
/// What a finer mesh changes by no more than this has settled.
const SETTLED: f64 = 0.03;

/// What `ask` finds on finer and finer meshes until the figures `of` it settle, and by how much of
/// themselves the last finer mesh changed them (`None`: no finer one could be solved). One that has
/// not settled may be off by far more ([`unsure`]).
pub(crate) fn settled<T>(ask: impl Fn(Level) -> Res<T>, of: impl Fn(&T) -> Vec<f64>) -> Res<(T, Option<f64>)> {
    let mut last = ask(0)?;
    let mut change = None;
    for level in 1..=FINEST {
        let now = match ask(level) {
            Ok(x) => x,
            Err(e) if e.contains(STOPPED) || e.contains(OPEN) => return Err(e),
            // (No room for a finer one: the last says how good it is.)
            Err(_) => break,
        };
        let moved = of(&last).iter().zip(of(&now)).map(|(a, b)| if *a == b { 0.0 } else { (a - b).abs() / b.abs().max(1e-300) }).fold(0.0, f64::max);
        (last, change) = (now, Some(moved));
        if moved <= SETTLED {
            return Ok((last, change));
        }
    }
    Ok((last, change.map(unsure)))
}

/// The parts, their loads and what they are made of, in the build or after it.
pub(crate) struct Shop<'a> {
    pub parts: &'a [PartModel],
    pub loads: &'a [LoadCase],
    pub hardware: &'a [crate::hardware::Line],
    pub welds: &'a [crate::welds::Weld],
    pub glues: &'a [crate::glues::Glue],
    pub joints: &'a [crate::motion::Joint],
    only_gaps: &'a [(String, String)],
    asks_together: bool,
    /// What rides on its one part, where that is known already (of parts welded to it as one).
    rides: Option<Riders>,
    pub mat: Box<dyn Fn(&PartModel) -> Res<SimMat> + 'a>,
}

/// A screw's way: from the face its head is on, into the part that holds it.
struct Axis {
    from: usize,
    into: usize,
    feat: String,
    size: String,
    d: f64,
    frame: Frame,
    /// How far under that face its head sits, and how long it is, where that is said.
    sunk: f64,
    reach: Option<f64>,
    /// From the face to what holds it, and how far it could go in there.
    free: f64,
    deep: f64,
    /// The insert it goes into: as wide as its hole; or a nut holds it.
    bore: f64,
    nut: bool,
    /// What it goes through on the way, with play: each part, and from where to where.
    through: Vec<(usize, f64, f64)>,
    /// The longest way it has nothing round it before its thread or nut, mm.
    air: f64,
    of: Grade,
}

/// How far from its axis a screw's thread is looked for, of its size: a hole wider than twice this gives it nothing to
/// hold in, as its `hardware` line says too.
const BITES: f64 = 0.45;

impl<'a> Shop<'a> {
    pub fn of(model: &'a Model) -> Shop<'a> {
        Shop { parts: &model.parts, loads: &model.loads, hardware: &model.hardware, welds: &model.welds, glues: &model.glues, joints: &model.joints, only_gaps: &model.only_gaps, asks_together: model.asks_together, rides: None, mat: Box::new(move |pm| fea::material(model, pm)) }
    }
    /// While the design is still being built.
    pub fn building(ev: &'a crate::Ev, model: &'a Model) -> Shop<'a> {
        Shop {
            parts: &ev.parts,
            loads: &model.loads,
            hardware: &model.hardware,
            welds: &model.welds,
            glues: &model.glues,
            joints: &model.joints,
            only_gaps: &model.only_gaps,
            asks_together: model.asks_together,
            rides: None,
            mat: Box::new(|pm| {
                let (side, how) = crate::printing::side_for(pm, &crate::printing::loads(), None);
                crate::sim::mat::of(pm, &crate::printer::current(), &side, how)
            }),
        }
    }
    pub fn part(&self, name: &str) -> Res<&'a PartModel> {
        self.parts.iter().find(|p| p.name == name).filter(|p| p.body.is_some()).ok_or_else(|| format!("`{name}` did not build"))
    }
    /// The cases that hold it (and load it, with `loaded`), or the one named.
    pub fn cases(&self, part: &str, named: Option<&str>, loaded: bool) -> Res<Vec<&'a LoadCase>> {
        if let Some(n) = named
            && !self.loads.iter().any(|c| c.name == n)
        {
            return Err(crate::loads::no_case(n, self.loads));
        }
        let of = |c: &&LoadCase| named.is_none_or(|n| c.name == n);
        let held: Vec<&LoadCase> = self.loads.iter().filter(of).filter(|c| c.supports.iter().any(|s| s.part == part)).collect();
        let unread = || crate::loads::unread(part, self.loads);
        if held.is_empty() {
            if let Some(t) = unread() {
                return Err(t);
            }
            return Err(format!("nothing holds `{part}`: add the faces it is held by, `fixed {part}.<feature>.<face>`"));
        }
        let amiss = match named {
            Some(_) => held.iter().find_map(|c| c.refused.clone()),
            None => crate::loads::amiss(part, self.loads),
        };
        if let Some(why) = amiss.filter(|w| !(loaded && w.starts_with(crate::loads::PUSHES))) {
            return Err(why);
        }
        let is = |c: &&LoadCase| c.loads.iter().any(|l| l.part == part) || c.gravity.as_ref().is_some_and(|g| g.parts.iter().any(|p| p.0 == part));
        let both: Vec<&LoadCase> = held.iter().copied().filter(is).collect();
        match (loaded, both.is_empty()) {
            (true, true) => Err(unread().unwrap_or_else(|| format!("nothing loads `{part}`: add what pushes on it, `load 20 N at {part}.<feature>.top toward -z`"))),
            (true, false) => match crate::loads::elsewhere(part, self.loads).filter(|_| named.is_none()).or_else(|| crate::loads::reached(&[part], self.loads, named)) {
                Some(why) => Err(why),
                None => Ok(both),
            },
            // (A shake or the heat may be all there is on it: then a case that loads it elsewhere still says it is not all.)
            _ => match crate::loads::elsewhere(part, self.loads).filter(|_| named.is_none()) {
                Some(why) => Err(why),
                None => Ok(held),
            },
        }
    }
    /// [`Shop::cases`] of a part and all that is welded to it: any of them may be the one held.
    pub fn cases_of_piece(&self, part: &str, named: Option<&str>) -> Res<Vec<&'a LoadCase>> {
        let piece = self.piece(part);
        if piece.len() < 2 {
            return self.cases(part, named, false);
        }
        // (What is wrong with one of them is wrong with the piece, whichever is asked of.)
        if named.is_none()
            && let Some(why) = piece.iter().find_map(|p| crate::loads::amiss(p, self.loads)).or_else(|| crate::loads::elsewhere_of(&piece, self.loads))
        {
            return Err(why);
        }
        let holds = |p: &&&str| self.loads.iter().any(|c| c.supports.iter().any(|s| s.part == **p));
        piece.iter().filter(holds).find_map(|p| named.map_or(Some(()), |n| self.cases(p, Some(n), false).ok().map(|_| ()))).map_or_else(|| self.cases(part, named, false), |_| {
            Ok(self.loads.iter().filter(|c| named.is_none_or(|n| c.name == n)).filter(|c| c.supports.iter().any(|s| piece.contains(&s.part.as_str()))).collect())
        })
    }
    /// A part, and the parts welded to it, straight or through others.
    pub fn piece<'n>(&'n self, part: &'n str) -> Vec<&'n str> {
        let mut out = vec![part];
        let mut i = 0;
        while i < out.len() {
            for w in self.welds {
                for (a, b) in [(&w.names.0, &w.names.1), (&w.names.1, &w.names.0)] {
                    if a == out[i] && !out.contains(&b.as_str()) {
                        out.push(b);
                    }
                }
            }
            i += 1;
        }
        out
    }
    /// The holds of these parts that are where another of them is welded on (`fixed rib.r.bottom`, to look at the rib by itself):
    /// as one piece, the weld holds it there and nothing else does.
    pub fn welded_over<'c>(&self, names: &[&str], case: &'c LoadCase) -> Vec<&'c str> {
        let others = |part: &str| names.iter().filter(|n| **n != part).filter_map(|n| self.part(n).ok()?.body.as_ref()).collect::<Vec<_>>();
        let covered = |s: &crate::loads::Support| {
            let others = others(&s.part);
            let f = &s.faces;
            let on: f64 = (0..f.triangles.len()).filter(|&i| { let t = f.triangles[i]; let p = (t[0] + t[1] + t[2]) * (1.0 / 3.0) + f.normals[i] * 0.1; others.iter().any(|b| crate::inside_body(b, p)) }).map(|i| f.areas[i]).sum();
            on > 0.98 * f.areas.iter().sum::<f64>()
        };
        case.supports.iter().filter(|s| names.contains(&s.part.as_str()) && !s.faces.triangles.is_empty() && covered(s)).map(|s| s.what.as_str()).collect()
    }
    /// Two parts are one where they touch: welded or glued.
    fn one(&self, a: &str, b: &str) -> bool {
        crate::welds::joined(self.welds, a, b) || crate::glues::joined(self.glues, a, b).is_some()
    }
    /// What is screwed or glued to a part (to those welded to it as one), straight or through others, and
    /// held by nothing else in this case: it goes where they go. Of what several held parts carry, each
    /// has its share. One that a weight on the part stands for already is not counted twice.
    fn riders(&self, of: &[&str], case: &LoadCase) -> Riders {
        let mut out = Riders::default();
        let held = |p: &PartModel| p.fixed || case.supports.iter().any(|s| s.part == p.name);
        let axes = self.axes(&|p| p.body.is_some());
        let bounds = |i: usize| self.parts[i].body.as_ref().and_then(|b| b.bounds());
        let glued: Vec<(usize, usize)> = self.glues.iter().map(|g| g.parts).collect();
        // (Fastened how: by screws, where, or else by all that touches.)
        let ways = |i: usize| -> Vec<(usize, Option<Vec3>)> {
            let pairs = axes.iter().flat_map(|x| std::iter::once((x.from, x.into, x.free)).chain(x.through.iter().map(|t| (t.0, x.into, t.2))).map(|(a, b, t)| (a, b, x.frame.origin - x.frame.z * t)));
            let screwed = pairs.filter(|x| x.0 == i || x.1 == i).map(|x| (if x.0 == i { x.1 } else { x.0 }, Some(x.2))).collect::<Vec<_>>().into_iter();
            screwed.chain(glued.iter().filter(|g| g.0 == i || g.1 == i).map(|g| (if g.0 == i { g.1 } else { g.0 }, None))).collect()
        };
        // And what turns or slides on it, with what that carries. (A wheel of 97 g on a pin at the tip of an arm was "nothing on it": 98 Hz for 37.)
        let index = |n: &str| self.parts.iter().position(|p| p.name == n);
        let jointed = |i: usize| -> Vec<(usize, Option<Vec3>)> {
            let name = &self.parts[i].name;
            let on = self.joints.iter().filter(|j| j.parent.as_ref().or(j.on.as_ref()) == Some(name)).filter_map(|j| Some((index(&j.part)?, Some(j.point))));
            on.chain(self.joints.iter().filter(|j| j.part == *name).flat_map(|j| &j.carries).filter_map(|n| Some((index(n)?, None)))).collect()
        };
        let fastened = ways;
        let ways = |i: usize| -> Vec<(usize, Option<Vec3>)> { fastened(i).into_iter().chain(jointed(i)).collect() };
        let own: Vec<usize> = (0..self.parts.len()).filter(|&i| of.contains(&self.parts[i].name.as_str())).collect();
        let whole = |i: usize| -> Vec<usize> { self.piece(&self.parts[i].name).iter().filter_map(|n| self.parts.iter().position(|p| p.name == **n)).collect() };
        // (Said of both, where it is fastened to a held part, it is one hold.)
        for &i in &own {
            let Some(size) = bounds(i).map(|b| (b.1 - b.0).length()) else { continue };
            for (n, at) in fastened(i).into_iter().filter(|w| !own.contains(&w.0) && whole(w.0).iter().any(|&k| held(&self.parts[k]))) {
                let place = match at { Some(p) => Some((p, p)), None => bounds(i).zip(bounds(n)).map(|(a, b)| (a.0.max(b.0), a.1.min(b.1))) };
                let Some((lo, hi)) = place else { continue };
                let near = case.supports.iter().filter(|s| own.iter().any(|&o| self.parts[o].name == s.part)).filter(|s| !s.faces.triangles.is_empty()).any(|s| {
                    let (l, h) = s.faces.triangles.iter().flatten().fold((s.faces.triangles[0][0], s.faces.triangles[0][0]), |(l, h), p| (l.min(*p), h.max(*p)));
                    (0..3).map(|k| (l[k] - hi[k]).max(lo[k] - h[k]).max(0.0).powi(2)).sum::<f64>().sqrt() < 0.1 * size
                });
                if !near && !out.held.contains(&self.parts[n].name) {
                    out.held.push(self.parts[n].name.clone());
                }
            }
        }
        let mut seen: Vec<usize> = own.clone();
        for &i in &own {
            for (first, _) in ways(i) {
                if seen.contains(&first) || self.parts[first].body.is_none() || whole(first).iter().any(|&k| held(&self.parts[k])) {
                    continue;
                }
                // All that hangs on that one, and how many held parts carry it.
                let (mut all, mut by, mut k) = (whole(first), Vec::<usize>::new(), 0);
                while k < all.len() {
                    for (n, _) in ways(all[k]) {
                        if own.contains(&n) || whole(n).iter().any(|&m| held(&self.parts[m])) {
                            let to = whole(n).into_iter().min().unwrap_or(n);
                            if !own.contains(&n) && !by.contains(&to) {
                                by.push(to);
                            }
                        } else {
                            whole(n).into_iter().for_each(|m| if !all.contains(&m) { all.push(m) });
                        }
                    }
                    k += 1;
                }
                seen.extend(all.iter().copied());
                let share = 1.0 / (1 + by.len()) as f64;
                // Where it is held.
                let at: Vec<Vec3> = own.iter().flat_map(|&i| ways(i)).filter(|w| all.contains(&w.0)).filter_map(|w| w.1).collect();
                let on = if at.is_empty() {
                    let (Some(a), Some(b)) = (bounds(i), bounds(first)) else { continue };
                    let (lo, hi) = (a.0.max(b.0) - v3(0.3, 0.3, 0.3), a.1.min(b.1) + v3(0.3, 0.3, 0.3));
                    CarriedOn::Within(p3(lo), p3(hi))
                } else {
                    CarriedOn::Points(at.iter().map(|p| p3(*p)).collect(), 3.0)
                };
                let mid = match &on {
                    CarriedOn::Within(lo, hi) => (vec(*lo) + vec(*hi)) * 0.5,
                    _ => at.iter().fold(Vec3::ZERO, |s, p| s + *p) / at.len() as f64,
                };
                let how = |m: usize| format!("of `{}`, {} it{}", self.parts[m].name, if m != first { "fastened to what is on" } else if jointed(i).iter().any(|w| w.0 == m) { "moving on" } else if at.is_empty() { "glued to" } else { "screwed to" }, if by.is_empty() { String::new() } else { format!(" (its share: {} held parts carry it)", by.len() + 1) });
                for &m in &all {
                    let p = &self.parts[m];
                    let stands = |l: &crate::loads::Load| rides(l) && own.iter().any(|&o| self.parts[o].name == l.part) && bounds(m).is_some_and(|(a, b)| (0..3).all(|k| l.point[k] >= a[k] - 1.0 && l.point[k] <= b[k] + 1.0));
                    if case.loads.iter().any(stands) {
                        continue;
                    }
                    let mut ride = |kg: f64, c: Vec3, wide: [Vec3; 3], said: String| out.known.push((Carried { on: on.clone(), kg: kg * share, high: p3(c - mid), wide: wide.map(p3) }, (said, kg * share, (c - mid).length())));
                    // (A bought thing with no material is not plastic all through.)
                    match crate::material::weight_of(p).filter(|_| p.weighs.is_some() || crate::material::of(p).is_some_and(|o| !o.assumed)) {
                        Some(w) => ride(w.grams / 1000.0, w.at, p.body.as_ref().map_or([Vec3::ZERO; 3], |b| crate::rigid::spread(&crate::rigid::mesh_of(b))), how(m)),
                        None => out.unknown.push(p.name.clone()),
                    }
                    for l in case.loads.iter().filter(|l| l.part == p.name && rides(l)) {
                        ride(l.magnitude / (ploceus_lang::units::G_MM / 1000.0), l.point + l.high, [Vec3::ZERO; 3], format!("on `{}`", l.what));
                    }
                }
            }
        }
        out
    }
    /// Where the design's screws go: from each hole's face, through it, into the next part along (of those
    /// that count).
    fn axes(&self, counts: &dyn Fn(&PartModel) -> bool) -> Vec<Axis> {
        let shop = self;
        let mut out: Vec<Axis> = Vec::new();
        // (A `hole(d: 9)` does not say what goes in it, but the line that puts a screw there does, and
        // how long that is.)
        type Hole = (String, String, f64, Vec<Frame>, Option<f64>);
        let lines: Vec<(usize, Hole)> = shop
            .hardware
            .iter()
            .filter(|l| l.kind == "screw")
            .filter_map(|l| {
                let of = |n: &str| l.dims.iter().find(|d| d.0 == n).map(|d| d.1);
                Some((l, of("diameter")?, of("length")?))
            })
            .flat_map(|(l, d, long)| {
                l.at.iter().filter_map(move |(part, feat)| {
                    let i = shop.parts.iter().position(|p| p.name == *part && !p.screws.iter().any(|s| s.0 == *feat))?;
                    let b = shop.parts[i].body.as_ref()?;
                    // (Clear of the screw: in a thread it holds this part and its head is on another.)
                    let clear = |fr: &Frame| ploceus_kernel::ray_hits(b, fr.origin + (fr.x * 0.95 + fr.y * 0.31) * (BITES * d) + fr.z * 0.01, -fr.z).into_iter().all(|h| h.0 <= 0.0 || h.0 > long);
                    let of = shop.parts[i].feats.iter().find(|f| f.name == *feat)?;
                    let own = |fr: &Frame| of.copies(None).any(|c| (c.frame.origin - fr.origin).cross(fr.z).length() < 0.1);
                    let frames: Vec<Frame> = l.placed.iter().filter(|p| p.0 == *part && own(&p.1) && clear(&p.1)).map(|p| p.1).collect();
                    (!frames.is_empty()).then(|| (i, (feat.clone(), format!("M{}x{}", g(d), g(long)), d, frames, Some(long))))
                })
            })
            .collect();
        for (i, p) in shop.parts.iter().enumerate().filter(|(_, p)| counts(p)) {
            // (How long the screws in a screw's own hole are, the line that puts them there says.)
            let long = |feat: &str| shop.hardware.iter().filter(|l| l.kind == "screw" && l.at.iter().any(|a| a.0 == p.name && crate::value::split_copy(&a.1).0 == feat)).filter_map(|l| l.dims.iter().find(|d| d.0 == "length").map(|d| d.1)).min_by(f64::total_cmp);
            let named = p.screws.iter().map(|(feat, size, d, frames)| (feat.clone(), size.clone(), *d, frames.clone(), long(feat)));
            for (feat, size, d, frames, reach) in named.chain(lines.iter().filter(|l| l.0 == i).map(|l| l.1.clone())).collect::<Vec<Hole>>().iter() {
                // (What it is made of: as its line says, a word of it or of its `specs`.)
                let of = shop.hardware.iter().filter(|l| l.kind == "screw" && l.at.iter().any(|a| a.0 == p.name && (a.1 == *feat || crate::value::split_copy(&a.1).0 == feat))).find_map(|l| crate::hardware::grade(std::iter::once(l.words.as_str()).chain(l.specs.iter().map(|s| s.1.as_str())), *d)).unwrap_or_else(Grade::usual);
                for fr in frames {
                    let way = -fr.z;
                    let sunk = p.body.as_ref().map_or(0.0, |b| seat(b, fr, *d));
                    let axis = Axis { from: i, into: i, feat: feat.clone(), size: size.clone(), d: *d, frame: *fr, sunk, reach: *reach, free: 0.0, deep: 0.0, bore: 0.0, nut: false, through: Vec::new(), air: 0.0, of: of.clone() };
                    // A nut on its axis, in another part's pocket or on its far face.
                    if let Some((free, j)) = shop.nut_on(fr.origin, way, *d).filter(|n| n.1 != i && counts(&shop.parts[n.1])) {
                        out.push(Axis { into: j, free, nut: true, ..axis });
                        continue;
                    }
                    let start = fr.origin + (fr.x * 0.95 + fr.y * 0.31) * (BITES * d) - way * 0.01;
                    let hit = shop.parts.iter().enumerate().filter(|(j, q)| *j != i && counts(q)).filter_map(|(j, q)| {
                        let b = q.body.as_ref()?;
                        let mut t: Vec<f64> = ploceus_kernel::ray_hits(b, start, way).into_iter().map(|h| h.0).filter(|t| *t > 1e-3).collect();
                        t.sort_by(f64::total_cmp);
                        let (a, z) = (*t.first()?, t.get(1).copied()?);
                        (a < 40.0).then_some((a, z - a, j))
                    }).min_by(|a, b| a.0.total_cmp(&b.0));
                    // An insert holds it before anything it would only pass or not touch.
                    let insert = shop.insert_on(fr.origin, way, *d).filter(|n| n.3 != i && counts(&shop.parts[n.3]) && reach.is_none_or(|l| l > n.0 - sunk));
                    let hit = match insert {
                        Some((free, long, _, j)) if hit.is_none_or(|h| h.2 == j || h.0 > free) => Some((free, long, j)),
                        _ => hit,
                    };
                    let Some((free, deep, j)) = hit else { continue };
                    let bore = insert.filter(|n| n.3 == j).map_or(0.0, |n| n.2);
                    out.push(Axis { into: j, free, deep, bore, ..axis });
                }
            }
        }
        // (A plate with such a hole, under the head of a screw that goes on through it, has no screw of its own there: one
        // through three plates was two, and each took half of what pulled them off.)
        let of_another = |x: &Axis| out.iter().any(|a| {
            let (way, off) = (-a.frame.z, x.frame.origin - a.frame.origin);
            let along = off.dot(way);
            x.from != a.from && (x.d - a.d).abs() < 0.01 && way.dot(-x.frame.z).abs() > 0.999 && (off - way * along).length() < 0.3 && along > 0.1 && along < a.free - 0.1
        });
        let other: Vec<bool> = out.iter().map(of_another).collect();
        let mut other = other.into_iter();
        out.retain(|_| !other.next().unwrap_or(false));
        for a in &mut out {
            let way = -a.frame.z;
            let sides = [a.frame.x, a.frame.y, -a.frame.x, -a.frame.y].map(|e| a.frame.origin + e * (0.9 * a.d) - way * 0.01);
            let on = |b: &ploceus_kernel::Body| sides.iter().find_map(|o| crate::hardware::spans(b, *o, way).into_iter().find(|s| s.0 < a.free - 0.1).map(|s| (s.0, s.1.min(a.free))));
            let (from, into) = (a.from, a.into);
            a.through = shop.parts.iter().enumerate().filter(|(k, p)| *k != from && *k != into && counts(p)).filter_map(|(k, p)| on(p.body.as_ref()?).map(|(s, e)| (k, s, e))).collect();
            a.through.sort_by(|x, y| x.1.total_cmp(&y.1));
            // (On any of its sides: in a slot there is nothing along the slot.)
            let mut solid: Vec<(f64, f64)> = shop.parts.iter().filter_map(|p| p.body.as_ref()).flat_map(|b| sides.iter().flat_map(|o| crate::hardware::spans(b, *o, way))).filter(|s| s.0 < a.free).collect();
            // (Nor round a bought standoff.)
            for l in shop.hardware.iter().filter(|l| l.kind == "standoff" || l.kind == "spacer") {
                let long = l.dims.iter().filter(|d| d.0 == "length" || d.0 == "height").map(|d| d.1).fold(0.0, f64::max);
                let along = l.placed.iter().map(|p| p.1.origin - a.frame.origin).map(|v| (v.dot(way), v)).filter(|(t, v)| (*v - way * *t).length() < 1.0);
                solid.extend(along.map(|(t, _)| (t - long, t + long)).filter(|s| s.0 < a.free));
            }
            solid.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut to = a.sunk;
            for s in solid.iter().map(|s| (s.0, s.1)).chain(std::iter::once((a.free, a.free))) {
                a.air = a.air.max(s.0 - to);
                to = to.max(s.1);
            }
        }
        out
    }
    /// The nut the design's hardware lines put on a screw's axis: how far along the screw its
    /// near face is, and the part it lies against.
    fn nut_on(&self, head: Vec3, way: Vec3, d: f64) -> Option<(f64, usize)> {
        let (_, h) = crate::catalog::nut_for(d)?;
        let own = self.hardware.iter().filter(|l| l.kind.contains("nut")).flat_map(|l| &l.placed);
        self.hardware
            .iter()
            .filter_map(|l| l.nuts.as_ref())
            .flat_map(|n| &n.1)
            .chain(own)
            .filter(|(_, f)| f.z.dot(way).abs() > 0.99)
            .filter_map(|(part, f)| {
                let off = f.origin - head;
                let t = off.dot(way);
                let near = if f.z.dot(way) > 0.0 { t } else { t - h };
                let j = self.parts.iter().position(|p| p.name == *part)?;
                ((off - way * t).length() < 0.5 && near > 0.5 && near < 150.0).then_some((near, j))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
    /// How wide what presses is where a screw's head sits and, `free` along it, its nut: the washer there, or
    /// the head or nut itself. (No more than an ordinary washer: a wide thin one bends, and presses no further out.)
    fn seats(&self, part: &str, feat: &str, head: Vec3, way: Vec3, d: f64, free: f64) -> [f64; 2] {
        let of = |l: &crate::hardware::Line, n: &[&str]| n.iter().find_map(|n| l.dims.iter().find(|x| x.0 == *n).map(|x| x.1));
        let own = self
            .hardware
            .iter()
            .filter(|l| l.kind == "screw" && l.at.iter().any(|a| a.0 == part && crate::value::split_copy(&a.1).0 == feat))
            .find_map(|l| of(l, &["flange d", "head d", "flats"]));
        let washer = |t: f64| {
            self.hardware
                .iter()
                .filter(|l| l.kind == "washer")
                .filter(|l| l.placed.iter().any(|(_, f)| { let off = f.origin - head; let along = off.dot(way); (off - way * along).length() < 0.5 && (along - t).abs() < 2.0 }))
                .filter_map(|l| of(l, &["outside"]))
                .reduce(f64::max)
        };
        [washer(0.0).or(own).unwrap_or(5.0 / 3.0 * d), washer(free).or(crate::catalog::nut_for(d).map(|n| n.0)).unwrap_or(5.0 / 3.0 * d)].map(|w| w.clamp(1.3 * d, 2.2 * d))
    }
    /// The threaded insert the design's hardware lines put on a screw's axis: how far along the
    /// screw it starts, how long it is, how wide its hole, and the part it is in.
    fn insert_on(&self, head: Vec3, way: Vec3, d: f64) -> Option<(f64, f64, f64, usize)> {
        self.hardware
            .iter()
            .filter(|l| l.kind == "insert")
            .flat_map(|l| {
                let of = |n: &[&str]| l.dims.iter().find(|x| n.contains(&x.0.as_str())).map(|x| x.1);
                let long = of(&["length"]).unwrap_or(1.5 * d);
                let wide = of(&["outside"]).into_iter().chain(of(&["hole d"])).chain(of(&["hole max"])).fold(1.3 * d, f64::max);
                l.placed.iter().filter(move |_| of(&["diameter"]).is_none_or(|x| (x - d).abs() < 0.01)).map(move |(part, f)| (part, f, long, wide))
            })
            .filter(|x| x.1.z.dot(way).abs() > 0.99)
            .filter_map(|(part, f, long, wide)| {
                let off = f.origin - head;
                let t = off.dot(way);
                // (Its mouth is where it sits: met first, or last by a screw from behind.)
                let near = if f.z.dot(way) < 0.0 { t } else { t - long };
                let j = self.parts.iter().position(|p| p.name == *part)?;
                ((off - way * t).length() < 0.5 && near > -0.1 && near < 150.0).then_some((near.max(0.0), long, wide, j))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
    pub(crate) fn case(&self, name: &str) -> Res<&'a LoadCase> {
        self.loads.iter().find(|c| c.name == name).ok_or_else(|| format!("no load case `{name}`"))
    }
    fn setting(&self, part: &str, case: &LoadCase, tets: usize) -> Res<(SimMat, Setting)> {
        self.alone(part, case, tets, false)
    }
    /// Of a part that only its own supports hold.
    fn alone(&self, part: &str, case: &LoadCase, tets: usize, plain: bool) -> Res<(SimMat, Setting)> {
        let (mat, s) = self.set(part, case, tets, plain, &[])?;
        fea::all_held(self.part(part)?, &s.problem.vertices, &s.problem.triangles, &s.face_of, &s.problem.supports)?;
        Ok((mat, s))
    }
    fn set(&self, part: &str, case: &LoadCase, tets: usize, plain: bool, meets: &[bool]) -> Res<(SimMat, Setting)> {
        if let Some(why) = &case.refused {
            return Err(why.clone());
        }
        let pm = self.part(part)?;
        let mat = (self.mat)(pm)?.in_room(case.room.as_ref());
        let s = fea::setting(pm, case, &mat, tets, plain, meets)?;
        Ok((mat, s))
    }
}

/// Parts welded to each other as the one part they are to whatever shakes them, joined along their beads and not where they
/// only lie on each other, under the name of the one asked about: held where any of them is, with the loads of them all.
struct Piece {
    part: PartModel,
    case: LoadCase,
    mat: SimMat,
    rides: Riders,
    }

impl Piece {
    /// `None`: nothing is welded to it.
    fn of(shop: &Shop, part: &str, case: &str) -> Res<Option<Piece>> {
        let names = shop.piece(part);
        if names.len() < 2 {
            return Ok(None);
        }
        // (Each face says whose it is, to be found again in the whole.)
        const OF: char = '\u{1}';
        let mut whole: Option<ploceus_kernel::Body> = None;
        let mut faces: Vec<Vec<ploceus_kernel::Tag>> = Vec::new();
        let mut bodies = names.iter().map(|n| Ok(shop.part(n)?.body.clone().expect("it has a body"))).collect::<Res<Vec<_>>>()?;
        let place = |k: usize| shop.parts.iter().position(|p| p.name == names[k]);
        for i in 0..names.len() {
            for j in 0..names.len() {
                if place(i) < place(j)
                    && let Some((cut, left)) = crate::welds::slit(shop.welds, (names[i], &bodies[i]), (names[j], &bodies[j])).map_err(|e| format!("`{}` and `{}` could not be told apart beside their welds, to shake them as one piece: {e}", names[i], names[j]))?
                {
                    bodies[[i, j][cut]] = left;
                }
            }
        }
        for (k, (n, mut b)) in names.iter().zip(bodies).enumerate() {
            for f in b.faces.iter_mut() {
                f.tag.feature = format!("{k}{OF}{}", f.tag.feature);
            }
            faces.push(b.faces.iter().map(|f| f.tag.clone()).collect());
            whole = Some(match whole {
                None => b,
                Some(a) => ploceus_kernel::boolean::union_apart(&a, &b).map_err(|e| format!("`{n}` could not be joined to what it is welded to, to shake them as one piece: {e}"))?,
            });
        }
        let whole = whole.expect("there are two at least");
        let now = |k: usize, f: usize| -> Vec<usize> {
            let was = &faces[k][f];
            whole.faces.iter().enumerate().filter(|(_, f)| f.tag == *was).map(|(i, _)| i).collect()
        };
        // (The solver takes the mesh's triangles on these faces, not the patch's own.)
        let patch = |k: usize, p: &crate::loads::FacePatch| {
            let mut all: Vec<usize> = p.face_of.clone();
            all.sort_unstable();
            all.dedup();
            let stretches = p.stretches.iter().map(|s| crate::loads::Stretch { faces: s.faces.iter().flat_map(|&f| now(k, f)).collect(), within: s.within.clone() }).collect();
            crate::loads::FacePatch { face_of: all.into_iter().flat_map(|f| now(k, f)).collect(), stretches, ..p.clone() }
        };
        let member = |n: &str| names.iter().position(|m| *m == n);
        let mut case = shop.case(case)?.clone();
        let rides = shop.riders(&names, &case);
        let over = shop.welded_over(&names, &case);
        case.supports = case.supports.iter().filter(|s| !over.contains(&s.what.as_str())).filter_map(|s| member(&s.part).map(|k| crate::loads::Support { part: part.into(), faces: patch(k, &s.faces), ..s.clone() })).collect();
        case.loads = case.loads.iter().filter_map(|l| member(&l.part).map(|k| crate::loads::Load { part: part.into(), faces: l.faces.as_ref().map(|f| patch(k, f)), ..l.clone() })).collect();
        if let Some(g) = &mut case.gravity {
            for p in &mut g.parts {
                if member(&p.0).is_some() {
                    p.0 = part.into();
                }
            }
        }
        // (Metals that weld to each other are as stiff and heavy as each other; the weakest is judged.)
        let mut mat = (shop.mat)(shop.part(part)?)?.in_room(case.room.as_ref());
        for n in &names[1..] {
            let m = (shop.mat)(shop.part(n)?)?.in_room(case.room.as_ref());
            if m.m.yield_xy < mat.m.yield_xy {
                mat = m;
            }
        }
        let part = PartModel { body: Some(whole), measured: Default::default(), ..shop.part(part)?.clone() };
        Ok(Some(Piece { part, case, mat, rides }))
    }
    fn shop(&self) -> Shop<'_> {
        Shop { parts: std::slice::from_ref(&self.part), loads: std::slice::from_ref(&self.case), hardware: &[], welds: &[], glues: &[], joints: &[], only_gaps: &[], asks_together: false, rides: Some(self.rides.clone()), mat: Box::new(|_| Ok(self.mat.clone())) }
    }
}

fn key(kind: u64, s: &Setting) -> Key {
    let mut k = Key::new(kind);
    k.word(s.key.0);
    k.word(s.key.1);
    k
}

/// What a solve says that the system would have ended.
const STOPPED: &str = "was stopped";
/// And one that came to no end by itself.
const OPEN: &str = "did not settle";

/// What went wrong.
fn said(what: &str, part: &str, e: FeaError) -> String {
    if let FeaError::OutOfTime { stage, .. } = &e
        && stage.contains(OPEN)
    {
        return format!("not proven: how the parts round `{part}` press on each other {OPEN}, as where one is pushed many thousand times as hard as another: ask it with the hard push in a load case of its own, or, where something stiff stands on something soft, ask `safety_factor` of each part alone with the push on the face where they meet");
    }
    if matches!(e, FeaError::OutOfTime { .. } | FeaError::Mesh(ploceus_sim::tetmesh::MeshError::Budget { .. })) {
        return format!("{what} of `{part}` {STOPPED}{}", crate::sim::short_of_processor());
    }
    // (Of parts solved together: one alone is looked at before.)
    if matches!(e, FeaError::NoSupports) {
        return format!("nothing holds `{part}` and what is on it: a face that `rests` on something only pushes back, and the loads press none of them on. Add what holds it: `fixed` where it is screwed, clamped or glued to something outside, or `rests` on what is under it");
    }
    // (Only a plainer part helps.)
    if let FeaError::Mesh(ploceus_sim::tetmesh::MeshError::TooManyElements { estimated, .. }) = &e {
        return format!("{what} of `{part}` could not be worked out: it is too thin or finely curved for its size (about {} small pieces to solve): ask it of a plain stand-in, a part of its own with the same walls and lengths and without the small rounds, holes and patterns", crate::digest::thousands(*estimated as f64));
    }
    format!("{what} of `{part}` could not be worked out: {e}")
}

/// How many times as far a steady shake at `at` Hz moves something that rings at `own` Hz as the
/// same push would move it standing still.
pub fn shaken(at: f64, own: f64, damping: f64) -> f64 {
    modal::amplification(at, own, damping)
}

/// How stiff a part's material is, MPa: under 200 it is a rubbery one.
pub fn stiffness(model: &Model, part: &str) -> Option<f64> {
    fea::material(model, model.parts.iter().find(|p| p.name == part)?).ok().map(|m| m.m.e_xy)
}

fn p3(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}
fn vec(p: [f64; 3]) -> Vec3 {
    v3(p[0], p[1], p[2])
}

// ---- Vibration -------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Vibration {
    pub result: Arc<ModalResult>,
    /// The weights that sit on it and move with it: where, and kg.
    pub carried: Vec<(String, f64, f64)>,
    /// Parts fastened to it whose weight is not known.
    pub unknown: Vec<String>,
    /// Held parts that hold it too, somewhere it is not held itself: it rings no slower than this.
    pub held: Vec<String>,
    /// What its material swallows ([`damping`]).
    pub damping: f64,
}

/// How a part rings, held as in `case`; weights given as loads (`load 2 kg on …`) go with it. `at`:
/// what shakes it, Hz, to know every way it rings up to well past that.
pub fn vibration(model: &Model, part: &str, case: &str, at: Option<f64>) -> Res<Vibration> {
    let shop = Shop::of(model);
    settled(|level| ring(&shop, part, case, at, level), |v| v.result.modes.first().map(|m| m.hz).into_iter().collect()).map(|v| v.0)
}

pub(crate) fn ring(shop: &Shop, part: &str, case: &str, at: Option<f64>, level: Level) -> Res<Vibration> {
    if let Some(p) = Piece::of(shop, part, case)? {
        return ring(&p.shop(), part, case, at, level);
    }
    let r = rung(shop, part, case, at.unwrap_or(0.0), level, For::Itself)?;
    Ok(Vibration { result: r.modes, carried: r.carried, unknown: r.unknown, held: r.held, damping: damping(&r.mat.m) })
}

/// How a part rings, kept for all that asks: on a plain mesh, that being a matter of all of it.
struct Rung {
    mat: SimMat,
    carried: Vec<(String, f64, f64)>,
    unknown: Vec<String>,
    held: Vec<String>,
    plain: Setting,
    rung: Arc<shaking::Rung>,
    modes: Arc<ModalResult>,
}

/// What asks how a part rings.
#[derive(Clone, Copy, PartialEq)]
enum For {
    /// A check of just that: its answer may be there from an earlier command.
    Itself,
    /// Shaking of what holds it.
    Shaking,
    /// Its own loads shaking it: they have to be in the setting.
    Loads,
}

/// `top`: the fastest it is shaken, Hz.
fn rung(shop: &Shop, part: &str, case: &str, top: f64, level: Level, what: For) -> Res<Rung> {
    type One = Res<(Arc<shaking::Rung>, Arc<ModalResult>)>;
    static KEPT: Kept<One> = Kept::large(8, |r| r.as_ref().map_or(0, |r| r.0.bytes()));
    let mut case = shop.case(case)?.clone();
    if what != For::Loads {
        // How it rings depends on what holds it and the weights on it, not on what pushes it.
        case.loads.retain(|l| l.part == part && rides(l));
        (case.gravity, case.refused) = (None, None);
    }
    let case = &case;
    let time = crate::sim::within();
    let (mat, s) = shop.alone(part, case, finer(14_000, level), true)?;
    let mut k = key(20, &s);
    let (on, carried, unknown, held) = riding(shop, case, part, &s, &mut k);
    if what == For::Itself {
        crate::kept::told(&k)?;
    }
    let made = |reach: f64| -> One {
        let r = shaking::Rung::new(&s.problem, &on, reach, time).map_err(|e| said("How it rings", part, e))?;
        let modes = Arc::new(r.modes());
        Ok((Arc::new(r), modes))
    };
    let whole = |r: &One| r.as_ref().is_ok_and(|r| !r.0.cut());
    let mut r = (*KEPT.get_or_failed(k, || made(0.0), whole)).clone()?;
    if !r.0.covers(top) {
        // (In few steps, so that questions of about the same speed share one.)
        let reach = shaking::REACH * top;
        let reach = (0..16).map(|i| 4f64.powi(i)).find(|x| *x >= reach).unwrap_or(reach);
        k.num(reach);
        let first = r.0.clone();
        let further = || -> One {
            let r = first.further(reach, time).map_err(|e| said("How it rings", part, e))?;
            let modes = Arc::new(r.modes());
            Ok((Arc::new(r), modes))
        };
        r = (*KEPT.get_or_failed(k, further, whole)).clone()?;
        if !r.0.covers(top) {
            let e = FeaError::OutOfTime { stage: format!("with {} ways it rings found, not yet as fast as what shakes it", r.1.modes.len()), budget: time, used: None };
            return Err(said("How it rings", part, e));
        }
    }
    Ok(Rung { mat, carried, unknown, held, plain: s, rung: r.0, modes: r.1 })
}

/// The weights that sit on a part and go with it: as the solver has them, and as said (where, kg,
/// and how far off it its middle is, mm).
fn riding(shop: &Shop, case: &LoadCase, part: &str, s: &Setting, k: &mut Key) -> (Vec<Carried>, Vec<(String, f64, f64)>, Vec<String>, Vec<String>) {
    let riders = shop.rides.clone().unwrap_or_else(|| shop.riders(&[part], case));
    let mut out = (Vec::new(), Vec::new(), riders.unknown, riders.held);
    for r in riders.known {
        k.num(r.0.kg);
        k.text(&format!("{:?} {:?} {:?}", r.0.on, r.0.high, r.0.wide));
        out.0.push(r.0);
        out.1.push(r.1);
    }
    for l in case.loads.iter().filter(|l| l.part == part && rides(l)) {
        let kg = l.magnitude / (ploceus_lang::units::G_MM / 1000.0);
        k.num(kg);
        k.point(l.point);
        k.point(l.high);
        out.0.push(Carried { high: p3(l.high), wide: [[0.0; 3]; 3], on: match &l.faces { Some(f) if l.spread => CarriedOn::Triangles(s.tris_of(f)), _ => CarriedOn::Point(p3(l.point), 3.0) }, kg });
        out.1.push((l.what.clone(), kg, l.high.length()));
    }
    out
}

/// `200 g at `strip.s.top``, for each weight a part carries.
pub(crate) fn on_it(carried: &[(String, f64, f64)]) -> String {
    let g = |x: f64| ploceus_lang::units::trim(format!("{x:.3e}").parse().unwrap_or(x));
    let each: Vec<String> = carried.iter().map(|(what, kg, high)| format!("{} g {}{}", g(1000.0 * kg), if what.contains('`') { what.clone() } else { format!("at `{what}`") }, if *high > 0.0 { format!(", its middle {} mm off it", g(*high)) } else { String::new() })).collect();
    let flat = carried.iter().any(|c| c.2 == 0.0);
    format!("{} on it{}", each.join(" and "), if flat { " (lying flat: one whose middle stands off swings slower, `… height 35 mm` after the face)" } else { "" })
}

/// What is fastened to a part and goes with it: each on which stretch of it, what to say of it, and those
/// whose weight is not known.
#[derive(Clone, Default)]
struct Riders {
    known: Vec<(Carried, (String, f64, f64))>,
    unknown: Vec<String>,
    /// Held parts it is fastened to at a place where it is not held itself: they hold it there, too.
    held: Vec<String>,
}

fn rides(l: &crate::loads::Load) -> bool {
    l.weight && l.kind == LoadKind::Force
}

// ---- Shaking ---------------------------------------------------------------------------------

/// What shakes a part.
#[derive(Clone, Debug, PartialEq)]
pub struct Shaking {
    pub by: ShakenBy,
    /// The way it goes (`None`: along x, y or z, whichever is worst).
    pub along: Option<Vec3>,
    /// How much of it the part swallows, of critical (`None`: what its material does).
    pub damping: Option<f64>,
    /// For how long, s (`None`: ten million times, or a [`Ride`]'s hour).
    pub lasts: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShakenBy {
    /// What holds it goes to and fro at the worst speed from one to another, Hz, this far each way, mm.
    Distance((f64, f64), f64),
    /// The same, speeding up by this, mm/s2.
    Acceleration((f64, f64), f64),
    /// The case's own loads push and pull on it (its weights only ride along).
    Loads((f64, f64)),
    /// All speeds at once.
    Ride(Ride),
}

/// Shaking at all speeds at once, as points (Hz, g2/Hz).
#[derive(Clone, Debug, PartialEq)]
pub struct Ride {
    pub name: String,
    pub points: Vec<(f64, f64)>,
}

/// The rides known by name.
const RIDES: &[(&str, &str, &[(f64, f64)])] = &[
    // ASTM D4169-16, truck, the high level of its three: 0.70 g.
    ("truck", "a rough truck ride", &[(1.0, 0.00072), (3.0, 0.03), (4.0, 0.03), (6.0, 0.0012), (12.0, 0.0012), (16.0, 0.006), (25.0, 0.006), (30.0, 0.0012), (40.0, 0.006), (80.0, 0.006), (100.0, 0.0006), (200.0, 0.00003)]),
    // ISTA 2C and 3H, 2011: 0.30 g.
    ("air_ride", "a truck on air springs", &[(1.0, 0.0009), (2.0, 0.009), (3.0, 0.0072), (5.0, 0.00036), (10.0, 0.00036), (15.0, 0.0018), (50.0, 0.00108), (100.0, 0.00018)]),
    // NASA GSFC-STD-7000B, table 2.4-3, qualification: 14.1 g.
    ("launch", "a rocket launch", &[(20.0, 0.026), (50.0, 0.16), (800.0, 0.16), (2000.0, 0.026)]),
];

impl Ride {
    pub fn known(name: &str) -> Option<Ride> {
        RIDES.iter().find(|r| r.0 == name).map(|r| Ride { name: r.1.into(), points: r.2.to_vec() })
    }
    pub fn names() -> String {
        RIDES.iter().map(|r| format!("`{}`", r.0)).collect::<Vec<_>>().join(", ")
    }
    /// How hard it shakes over all, g (root mean square).
    pub fn overall(&self) -> f64 {
        shaking::overall(&self.points)
    }
}

/// How strong random shaking is at its worst, of its root mean square: judged at three times it, as
/// NASA does (MSFC-STD-3676B, 4.6).
pub const PEAKS: f64 = 3.0;

#[derive(Clone)]
pub struct Shaken {
    /// Always empty: a load that cannot be put on stops the solve. (The app still reads it.)
    pub skipped: Vec<String>,
    /// The part at its worst moment ([`Self::peak`] of what is in here), on its own: against how it
    /// rests.
    pub swing: FeaResult,
    /// How it rests under what always loads it, when anything does.
    pub rest: Option<Arc<FeaResult>>,
    /// How much `swing` is to be made larger for the worst there is: 1, or [`PEAKS`] for a ride.
    pub peak: f64,
    /// The furthest any spot goes each way, mm, and where.
    pub far: (f64, Vec3),
    /// The most stress shaking adds each way, MPa, and where.
    pub stress: (f64, Vec3),
    /// Per mesh node: how much of what it takes is used, once or over and over, whichever is more
    /// (1: all of it).
    pub used: Vec<f32>,
    /// How many times its worst the weakest place takes once, and where.
    pub once: (f64, Vec3),
    /// The same of how much its material takes `times` over, when there is data for it.
    pub tires: Option<(f64, Vec3)>,
    pub times: f64,
    pub along: Option<Vec3>,
    /// The speed that did it, Hz (a ride: how often a second it goes to and fro).
    pub hz: f64,
    pub rings: Vec<f64>,
    /// How far it goes at each speed, mm: (Hz, mm).
    pub curve: Vec<(f64, f64)>,
    pub damping: f64,
    /// What moves, kg, and the weights in that.
    pub mass: f64,
    pub carried: Vec<(String, f64, f64)>,
    /// Parts fastened to it whose weight is not known.
    pub unknown: Vec<String>,
    pub material: String,
    /// Time ran out before all the ways it rings that were looked for were found.
    pub cut: bool,
    /// By how much of itself its stress may still be off, when finer meshes did not settle it.
    pub off: Option<Option<f64>>,
}

impl Shaken {
    /// The lower of what it takes once and over and over, and whether that is the second.
    pub fn safety(&self) -> (f64, Vec3, bool) {
        match self.tires {
            Some((s, at)) if s < self.once.0 => (s, at, true),
            _ => (self.once.0, self.once.1, false),
        }
    }
}

pub fn shaking(model: &Model, part: &str, case: &str, by: &Shaking) -> Res<Arc<Shaken>> {
    let shop = Shop::of(model);
    settled(|level| shake(&shop, part, case, by, level), |r| vec![r.safety().0]).map(|r| r.0)
}

pub(crate) fn shake(shop: &Shop, part: &str, case: &str, by: &Shaking, level: Level) -> Res<Arc<Shaken>> {
    static KEPT: Kept<Res<Arc<Shaken>>> = Kept::large(16, |s| s.as_ref().map_or(0, |s| s.swing.bytes() + s.rest.as_ref().map_or(0, |r| r.bytes())));
    if let Some(p) = Piece::of(shop, part, case)? {
        return shake(&p.shop(), part, case, by, level);
    }
    let case = shop.case(case)?;
    let time = crate::sim::within();
    // How it swings, on a plain mesh; and the stress of that, on one that has its rounds.
    // (That one finer where it is judged until it settles, as for its strength.)
    let (mat, mut s) = shop.setting(part, case, finer(14_000, level))?;
    s.problem.options.adaptive = true;
    // (How it swings and how it rests are of other loads, and added up node by node: one mesh for both.)
    s.problem.options.areas = Some(ploceus_sim::fea::outlines(&[&s.problem]));
    let swallows = by.damping.unwrap_or_else(|| damping(&mat.m));
    let mut k = key(26, &s);
    k.text("finer where judged");
    k.text(&format!("{:?} {:?} {swallows} {:?}", by.by, by.along, by.lasts));
    let (on, carried, unknown, _) = riding(shop, case, part, &s, &mut k);
    // What pushes and pulls, and what only lies on it.
    let pushes = matches!(by.by, ShakenBy::Loads(_));
    // (As the solve has them, one for one: a twist left out here, the load after it stood still and its own weight shook.)
    let each = || case.loads.iter().filter(|l| l.part == part);
    let split = |s: &Setting| -> (Vec<Load>, Vec<Load>) {
        let moves: Vec<bool> = each().map(|l| pushes && !rides(l)).collect();
        let (a, b): (Vec<_>, Vec<_>) = s.problem.loads.iter().cloned().enumerate().partition(|(i, _)| moves.get(*i) == Some(&true));
        (a.into_iter().map(|x| x.1).collect(), b.into_iter().map(|x| x.1).collect())
    };
    if pushes && !each().any(|l| !rides(l)) {
        return Err(format!("nothing in case {} pushes on `{part}` to shake it (a weight only rides along): add `load 5 N on {part}.<feature>.<face> toward +z`, or say how far what holds it moves, `by: 0.2 mm`", case.name));
    }
    let made = || -> Res<Arc<Shaken>> {
        let late = |e: FeaError| said("How it shakes", part, e);
        let sway = match &by.by {
            ShakenBy::Distance(hz, x) => shaking::By::Speeds { hz: *hz, sway: Sway::Distance(*x) },
            ShakenBy::Acceleration(hz, a) => shaking::By::Speeds { hz: *hz, sway: Sway::Acceleration(*a) },
            ShakenBy::Loads(hz) => shaking::By::Speeds { hz: *hz, sway: Sway::Loads(Vec::new()) },
            ShakenBy::Ride(r) => shaking::By::Random(r.points.clone()),
        };
        let how = rung(shop, part, &case.name, sway.top(), level, if pushes { For::Loads } else { For::Shaking })?;
        let sway = match sway {
            shaking::By::Speeds { hz, sway: Sway::Loads(_) } => shaking::By::Speeds { hz, sway: Sway::Loads(split(&how.plain).0) },
            s => s,
        };
        let mut opts = ShakeOptions { by: sway, damping: swallows, budget: Some(time), ..Default::default() };
        if let Some(a) = by.along {
            opts.along = vec![p3(a)];
        }
        let r = shaking::shake_rung(&how.rung, &opts).map_err(late)?;
        // Nothing that holds it only one way matters here: it is judged on the way out and back.
        let (push, rest) = split(&s);
        let mut loads: Vec<Load> = push.into_iter().map(|l| times(l, r.pushed)).collect();
        loads.push(Load::Pull(Pull { at: r.pull.clone(), carried: on.clone() }));
        let solve = |loads: Vec<Load>, options: ploceus_sim::fea::FeaOptions| ploceus_sim::fea::solve(&ploceus_sim::fea::FeaProblem { loads, options, ..s.problem.clone() }).map_err(late);
        let plain = || ploceus_sim::fea::FeaOptions { adaptive: false, ..s.problem.options.clone() };
        let mut swing = solve(loads.clone(), s.problem.options.clone())?;
        // How it rests, on the mesh it swings on: the two are added up node by node.
        let mut rests = None;
        if !rest.is_empty() {
            let mut r = solve(rest.clone(), ploceus_sim::fea::FeaOptions { sizes: Some(swing.sizes.clone()), ..plain() })?;
            // (Loads at a point make the mesh finer round them. Then both on the first mesh, which is the same.)
            if r.mesh.tets != swing.mesh.tets {
                (swing, r) = (solve(loads.clone(), plain())?, solve(rest.clone(), plain())?);
            }
            if r.mesh.tets != swing.mesh.tets {
                return Err(format!("not proven: how `{part}` rests and how it swings came out on two meshes, and cannot be added up"));
            }
            rests = Some(Arc::new(r));
        }
        let rest = rests;
        let peak = if matches!(by.by, ShakenBy::Ride(_)) { PEAKS } else { 1.0 };
        // (A spike at a sharp corner or a clamp's rim has no finite value: judged off it.)
        let top = |r: &FeaResult| r.max_von_mises_away_from_sharp_edges.unwrap_or(r.max_von_mises);
        let (most, still) = (top(&swing), rest.as_ref().map_or(0.0, |r| top(r).value));
        let n = swing.mesh.nodes.len();
        let seconds = by.lasts.unwrap_or(3600.0);
        let goes = if by.lasts.is_none() && peak == 1.0 { 1e7 } else { (r.hz * seconds).max(1.0) };
        // What it takes that often: random shaking counts as steady shaking that tires it as much,
        // by how often it is one, two and three times its mean square (MSFC-STD-3676B, table 3).
        let tiring = mat.m.fatigue.map(|c| {
            let m = (-1.0 / c.b).max(1.0);
            let even = if peak == 1.0 { 1.0 } else { [(0.39, 1.0), (0.47, 2.0), (0.14, 3.0f64)].iter().map(|(p, k)| p * k.dpowf(m)).sum::<f64>().dpowf(1.0 / m) };
            (even, mat.m.fatigue_strength(goes), c.peak)
        });
        let (mut once, mut tires) = ((f64::INFINITY, 0), (f64::INFINITY, 0));
        let mut used = Vec::with_capacity(n);
        for i in 0..n {
            let sways = swing.von_mises[i].min(most.value);
            let (lies, lying) = rest.as_ref().map_or((0.0, None), |r| (r.von_mises[i].min(still), Some(&r.stress[i])));
            // (The way of the larger one says which way it is pulled.)
            let takes = match lying {
                Some(t) if lies > peak * sways => mat.takes(t, lies),
                _ => mat.takes(&swing.stress[i], swing.von_mises[i]),
            };
            let of = takes / (peak * sways + lies).max(1e-9);
            let mut left_of = of;
            let counts = swing.von_mises[i] <= most.value * 1.000001;
            if counts && of < once.0 {
                once = (of, i);
            }
            if let Some((even, holds, by_peak)) = tiring {
                let of_it = takes / mat.m.yield_xy;
                // (What it swings by, with what always lies on it: of a printed plastic their sum counts.)
                let takes = if by_peak { holds * of_it - lies } else { holds * of_it * (1.0 - lies / (mat.m.tensile_xy * of_it)) };
                let s = takes.max(0.0) / (even * sways).max(1e-9);
                left_of = left_of.min(s);
                if counts && s < tires.0 {
                    tires = (s, i);
                }
            }
            used.push((1.0 / left_of.max(1e-3)) as f32);
        }
        let at = |i: usize| vec(swing.mesh.nodes[i]);
        Ok(Arc::new(Shaken {
            skipped: Vec::new(),
            far: (peak * r.far.0, vec(r.far.1)),
            stress: (peak * most.value, vec(most.at)),
            once: (once.0, at(once.1)),
            tires: tiring.map(|_| (tires.0, at(tires.1))),
            times: goes,
            along: r.along.map(vec),
            hz: r.hz,
            rings: r.rings,
            curve: r.curve,
            damping: swallows,
            mass: r.mass,
            carried: carried.clone(),
            unknown: unknown.clone(),
            material: mat.name.clone(),
            cut: how.modes.cut,
            off: (swing.peak_change.is_some() && !swing.converged).then(|| fea::may_be_off(false, (swing.peak_change, None)).0),
            used,
            peak,
            swing,
            rest,
        }))
    };
    crate::kept::told(&k)?;
    (*KEPT.get_or_failed(k, made, |r| r.as_ref().is_ok_and(|r| !r.cut))).clone()
}

/// A load, so many times over.
fn times(l: Load, by: f64) -> Load {
    let of = |f: [f64; 3]| f.map(|x| x * by);
    match l {
        Load::Force { name, triangles, force } => Load::Force { name, triangles, force: of(force) },
        Load::Pressure { name, triangles, pressure } => Load::Pressure { name, triangles, pressure: pressure * by },
        Load::Point { name, point, force, radius, over } => Load::Point { name, point, force: of(force), radius, over },
        Load::Torque { name, triangles, torque } => Load::Torque { name, triangles, torque: of(torque) },
        l => l,
    }
}

// ---- Heat over time --------------------------------------------------------------------------

/// How a case's parts warm from the room's temperature once its heat goes on, or cool once it goes
/// off (and what is held hot is taken away).
pub fn warming(map: &HeatMap, course: Course) -> Res<Arc<Warming>> {
    over_time(&map.setup, course)
}

pub(crate) fn over_time(setup: &ThermalSetup, course: Course) -> Res<Arc<Warming>> {
    static KEPT: Kept<Res<Arc<Warming>>> = Kept::new(12);
    // (The grid of the settled solve: it ends at the same temperatures.)
    let opts = heat::settled(setup)?.opts;
    let mut k = Key::new(21);
    k.word(heat::hash_setup(setup, &opts));
    k.word((course == Course::Cools) as u64);
    (*KEPT.get_or_failed(k, || thermal::over_time(setup, &opts, course).map(Arc::new).map_err(|e| format!("how it warms over time could not be worked out: {e}")), |r| r.is_ok())).clone()
}

// ---- Heat stress -----------------------------------------------------------------------------

/// How warm a part is.
#[derive(Clone)]
pub enum Warm {
    /// All of it at one temperature, °C.
    Even(f64),
    /// As a heat solve has it: the part's place in that solve.
    Solved(Arc<ThermalResult>, usize),
}

/// One part's temperatures from a heat solve, quick to look up.
struct Temps {
    cell: f64,
    /// (Of a grid with thinner layers, several in one.)
    at: std::collections::HashMap<[i32; 3], Vec<(Vec3, f64)>>,
    mean: f64,
}

impl Temps {
    fn of(r: &ThermalResult, part: usize) -> Temps {
        let cell = r.cell;
        let key = |p: Vec3| [p.x, p.y, p.z].map(|x| (x / cell).floor() as i32);
        let mut at: std::collections::HashMap<[i32; 3], Vec<(Vec3, f64)>> = Default::default();
        r.field.iter().filter(|f| f.1 as usize == part).for_each(|f| at.entry(key(f.0)).or_default().push((f.0, f.2)));
        Temps { cell, at, mean: r.parts.get(part).map_or(r.ambient_c, |p| p.mean_c) }
    }
    fn get(&self, p: [f64; 3]) -> f64 {
        let k = p.map(|x| (x / self.cell).floor() as i32);
        for reach in [1, 3] {
            let (mut sum, mut all) = (0.0, 0.0);
            for x in -reach..=reach {
                for y in -reach..=reach {
                    for z in -reach..=reach {
                        for (q, t) in self.at.get(&[k[0] + x, k[1] + y, k[2] + z]).into_iter().flatten() {
                            let w = (1.0 - (*q - vec(p)).length() / (self.cell * (reach as f64 + 0.5))).max(0.0);
                            sum += w * t;
                            all += w;
                        }
                    }
                }
            }
            if all > 0.0 {
                return sum / all;
            }
        }
        self.mean
    }
}

#[derive(Clone)]
pub struct HeatStress {
    pub result: FeaResult,
    /// Per mesh node: how warm, °C, and how much of its cold strength it still has.
    pub temps: Vec<f32>,
    pub keeps: Vec<f32>,
    /// Per mesh node: how many times its stress it still takes there.
    pub safety: Vec<f32>,
    /// The place that comes nearest to giving way: its safety, where, its stress, temperature and
    /// what it still takes, MPa.
    pub weakest: Weak,
    /// The hottest and the mean, °C.
    pub hottest: f64,
    pub mean: f64,
    pub material: String,
    /// By how much of themselves its stress and how far it moves may still be off (`None` of either: not
    /// known). None: where it is weakest is not where the mesh was made finer, and only finer ones tell.
    pub off: Option<(Option<f64>, Option<f64>)>,
    /// How fine its mesh was started.
    level: Level,
}

#[derive(Clone, Copy, Debug)]
pub struct Weak {
    pub safety: f64,
    pub at: Vec3,
    pub stress: f64,
    pub temp: f64,
    pub takes: f64,
}

pub fn heat_stress(model: &Model, part: &str, case: &str, warm: &Warm) -> Res<Arc<HeatStress>> {
    let shop = Shop::of(model);
    let first = warm_stress(&shop, part, case, warm, 0)?;
    if first.off.is_some() {
        return Ok(first);
    }
    settled(|level| warm_stress(&shop, part, case, warm, level), |r| vec![r.weakest.safety]).map(|r| r.0)
}

/// The same part more or less warm, on a mesh as fine as `like` came to be settled on: that is known by then, and need not be found
/// for each place of a curve.
pub fn heat_stress_like(model: &Model, part: &str, case: &str, warm: &Warm, like: &HeatStress) -> Res<Arc<HeatStress>> {
    // (The first mesh does where it was made finer at the weakest place. That can be elsewhere at another warmth.)
    if like.level == 0 { heat_stress(model, part, case, warm) } else { warm_stress(&Shop::of(model), part, case, warm, like.level) }
}

/// By how much of itself the stress of a warmed part may be off, however alike two meshes are: 74 parts held by whole
/// faces and bores read from 4% under CalculiX to 5% over.
const WARMED: f64 = 0.05;
/// And at the edge of a held stretch of a face. Where that ends at the part's own side its stress rises twice over, and hangs
/// on the mesh there: 18 straps held so read up to 13% under. What the wall carries there does have a value, but
/// meshes come up to it slowly: a warmed slab is 12% under with elements a fifth of its thickness, 9 with a tenth, 4 with a
/// fortieth. (Such an edge counts where another place reads a little higher, too.)
const AT_A_STRETCH: f64 = 0.2;

pub(crate) fn warm_stress(shop: &Shop, part: &str, case: &str, warm: &Warm, level: Level) -> Res<Arc<HeatStress>> {
    static KEPT: Kept<Res<Arc<HeatStress>>> = Kept::large(16, |r| r.as_ref().map_or(0, |r| r.result.bytes()));
    // (How soft it gets is by each place of it here, not by the room.)
    let case = LoadCase { room: None, ..shop.case(case)?.clone() };
    let (mat, mut s) = shop.setting(part, &case, finer(14_000, level))?;
    let tm: ThermalMaterial = crate::physics::thermal_of(shop.part(part)?)?.0;
    // Finer where it is judged until that settles, as for its strength: two meshes alike all over can agree
    // on a stress that climbs steeply to a clamp's rim, and both be an eighth low.
    s.problem.options.adaptive = true;
    let mut k = key(22, &s);
    k.text("finer where judged, a stretch read low, metals by their table");
    k.text(tm.name);
    let at: Arc<dyn Fn([f64; 3]) -> f64 + Send + Sync> = match warm {
        Warm::Even(t) => {
            k.num(*t);
            let t = *t;
            Arc::new(move |_| t)
        }
        Warm::Solved(r, i) => {
            k.word(*i as u64);
            k.word(r.field.len() as u64);
            r.field.iter().for_each(|f| k.num(f.2));
            let temps = Temps::of(r, *i);
            Arc::new(move |p| temps.get(p))
        }
    };
    // (A metal goes by its own table, as far as that goes.)
    let metal = mat.m.class.is_metal();
    let (of, plastic) = (Arc::new(mat.m.clone()), tm.clone());
    let stiff = { let (of, tm) = (of.clone(), plastic.clone()); move |t: f64| if metal { softening::metal_keeps(&of, t).map_or(1.0, |k| k.1) } else { softening::keeps(&tm, t) } };
    let strong = move |t: f64| if metal { softening::metal_keeps(&of, t).map_or(1.0, |k| k.0) } else { softening::keeps(&plastic, t) };
    let known = if metal { softening::metal_known_to(&mat.m) } else { f64::INFINITY };
    let made = || -> Res<Arc<HeatStress>> {
        s.problem.loads.push(Load::Warmth(Warmth { at: at.clone(), from: ROOM, growth: tm.cte, stiff: Arc::new(move |t| stiff(t)) }));
        let r = ploceus_sim::fea::solve(&s.problem).map_err(|e| said("What heat does", part, e))?;
        let n = r.mesh.nodes.len();
        let temps: Vec<f64> = r.mesh.nodes.iter().map(|p| at(*p)).collect();
        let hot = temps.iter().fold(f64::NEG_INFINITY, |a, b| a.max(*b));
        if hot > known + 0.5 {
            return Err(format!("not proven: `{part}` gets as warm as {hot:.0} °C, and what {} takes over {known:.0} is not known here: keep it cooler, or take a metal that is made for the heat", mat.name));
        }
        let keeps: Vec<f64> = temps.iter().map(|t| strong(*t)).collect();
        // (A spike at a sharp corner or a clamp's rim has no finite value: judged off it.)
        let peak = r.max_von_mises_away_from_sharp_edges.map_or(r.max_von_mises.value, |a| a.value);
        let takes: Vec<f64> = each(64, n, |i| mat.takes(&r.stress[i], r.von_mises[i]) * keeps[i]);
        let safety: Vec<f64> = (0..n).map(|i| takes[i] / r.von_mises[i].min(peak).max(1e-9)).collect();
        let i = (0..n).filter(|&i| r.von_mises[i] <= peak * 1.000001).min_by(|&a, &b| safety[a].total_cmp(&safety[b])).unwrap_or(0);
        let off = (r.von_mises[i] >= 0.9 * peak).then(|| fea::may_be_off(r.converged, (r.peak_change, r.movement_change)));
        let off = off.map(|(s, m)| (s.map(|s| s.max(WARMED).max(r.at_a_stretch.map_or(0.0, |x| x * (1.0 + AT_A_STRETCH) / peak - 1.0))), m));
        let weakest = Weak { safety: safety[i], at: vec(r.mesh.nodes[i]), stress: r.von_mises[i], temp: temps[i], takes: takes[i] };
        Ok(Arc::new(HeatStress {
            hottest: temps.iter().fold(f64::NEG_INFINITY, |a, b| a.max(*b)),
            mean: temps.iter().sum::<f64>() / n as f64,
            temps: temps.iter().map(|t| *t as f32).collect(),
            keeps: keeps.iter().map(|t| *t as f32).collect(),
            safety: safety.iter().map(|t| t.min(1e6) as f32).collect(),
            weakest,
            material: mat.name.clone(),
            off,
            result: r,
            level,
        }))
    };
    crate::kept::told(&k)?;
    (*KEPT.get_or_failed(k, made, |r| r.is_ok())).clone()
}

// ---- Large bending ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct Bent {
    /// Always empty: a load that cannot be put on stops the solve. (The app still reads it.)
    pub skipped: Vec<String>,
    pub result: Arc<LargeResult>,
    /// The faces pushed a set way (`load 1.2 mm on …`), and how far.
    pub pushed: Vec<(String, f64)>,
    /// The material is a rubbery one.
    pub soft: bool,
    /// What it takes over and over, and once (0.02: 2%).
    pub takes: (f64, f64),
    pub material: String,
    /// The most it is stretched and where, off sharp inside corners (round one and it is about
    /// this) and off where it is pushed.
    pub stretched: (f64, Vec3),
}

/// How a part bends when that is far: followed step by step as it turns, and as the loads do.
pub fn bending(model: &Model, part: &str, case: &str) -> Res<Bent> {
    let shop = Shop::of(model);
    settled(|level| bend(&shop, part, case, level), |b| vec![b.result.max_displacement.value, b.stretched.0]).map(|b| b.0)
}

pub(crate) fn bend(shop: &Shop, part: &str, case: &str, level: Level) -> Res<Bent> {
    static KEPT: Kept<Res<Arc<LargeResult>>> = Kept::large(16, |r| r.as_ref().map_or(0, |r| r.mesh.bytes() + 100 * r.stress.len()));
    let case = shop.case(case)?;
    // (What is pushed a set way: how far is known, and the force is what is looked for.)
    let mut own = case.clone();
    own.refused = None;
    own.loads.retain(|l| l.moved.is_none());
    let time = crate::sim::within();
    let (mat, s) = shop.setting(part, &own, finer(6_000, level))?;
    let soft = mat.m.e_xy < crate::sim::fea::SOFT;
    let law = if soft { Law::Rubber { e: mat.m.e_xy, nu: mat.m.poisson.min(0.48) } } else { Law::Stiff };
    let mut k = key(23, &s);
    k.text(&format!("{law:?}"));
    let mut moved = Vec::new();
    for l in case.loads.iter().filter(|l| l.part == part) {
        let Some(far) = l.moved else { continue };
        let triangles = match &l.faces {
            Some(f) => s.tris_of(f),
            None => {
                let p = &s.problem;
                let near = |t: &[u32; 3]| { let c = t.map(|v| p.vertices[v as usize]); (vec(ploceus_sim::tetmesh::closest_on_tri(p3(l.point), c[0], c[1], c[2])) - l.point).length() };
                (0..p.triangles.len()).min_by(|&a, &b| near(&p.triangles[a]).total_cmp(&near(&p.triangles[b]))).map(|t| t as u32).into_iter().collect()
            }
        };
        k.num(far);
        k.point(l.direction);
        triangles.iter().for_each(|t| k.word(*t as u64));
        moved.push(Moved { name: l.what.clone(), triangles, by: p3(l.direction * far), along_only: true });
    }
    let pushed = moved.iter().map(|m| (m.name.clone(), vec(m.by).length())).collect();
    if moved.is_empty() && s.problem.loads.is_empty() {
        return Err(format!("nothing bends `{part}` in case {}: add what pushes on it, a force or how far: `load 1.5 mm on {part}.<feature>.<face> toward +x`", case.name));
    }
    let pushed_on: std::collections::HashSet<u32> = moved.iter().flat_map(|m| m.triangles.iter().copied()).collect();
    crate::kept::told(&k)?;
    let run = |moved: Vec<Moved>| nonlinear::bend(&s.problem, &LargeOptions { law, moved, budget: Some(time), ..Default::default() });
    let r = KEPT.get_or_failed(
        k,
        || {
            let r = run(moved.clone()).and_then(|r| match apart(&s.problem, &r, &moved) {
                Some(each) => run(each),
                None => Ok(r),
            });
            r.map(Arc::new).map_err(|e| said("How it bends", part, e))
        },
        |r| r.as_ref().is_ok_and(|r| !r.cut),
    );
    let result = (*r).clone()?;
    if result.cut {
        return Err(format!("How it bends of `{part}` {STOPPED} with {}% of the load on{}", (100.0 * result.reached).round(), crate::sim::short_of_processor()));
    }
    // (Where it is pushed a set way, all along the face, its edges have no finite strain.)
    let mesh = &result.mesh;
    let mut on = vec![false; mesh.nodes.len()];
    mesh.boundary.iter().filter(|f| pushed_on.contains(&f.source_tri)).for_each(|f| f.v.iter().for_each(|&v| on[v as usize] = true));
    let p = ploceus_sim::fea::peak_off_edges(&s.problem, mesh, &result.strain, &|i| on[i]);
    // (Across its layers a print takes less: what it takes goes by the place that is nearest to that, and by the way it is
    // stretched there. By the way along them alone an arm that stood up from the bed passed at 1.6% where it cracks at 1.1.)
    let frame = mat.frame();
    let share = |i: usize| frame.elongation_along(most_pulled(&result.stress[i])) / mat.m.elongation_xy;
    let near: Vec<f64> = (0..result.strain.len()).map(|i| result.strain[i] / share(i).max(1e-3)).collect();
    let worst = ploceus_sim::fea::peak_off_edges(&s.problem, mesh, &near, &|i| on[i]);
    let least = if worst.value > 0.0 { (p.value / worst.value).min(1.0) } else { 1.0 };
    Ok(Bent { result, stretched: (p.value, vec(p.at)), pushed, soft, takes: (mat.m.strain_repeated * least, mat.m.strain_single * least), material: mat.name.clone(), skipped: Vec::new() })
}

/// The way a stress (xx, yy, zz, yz, zx, xy) pulls hardest.
fn most_pulled(s: &[f64; 6]) -> Vec3 {
    let l = ploceus_sim::fea::principal(s).into_iter().fold(f64::NEG_INFINITY, f64::max);
    let rows = [Vec3 { x: s[0] - l, y: s[5], z: s[4] }, Vec3 { x: s[5], y: s[1] - l, z: s[3] }, Vec3 { x: s[4], y: s[3], z: s[2] - l }];
    let all = [rows[0].cross(rows[1]), rows[1].cross(rows[2]), rows[2].cross(rows[0])];
    let big = all.into_iter().max_by(|a, b| a.length().total_cmp(&b.length())).unwrap_or(Vec3::ZERO);
    // (Pulled alike two ways, or not at all: neither is the one.)
    big.try_normalized().unwrap_or(Vec3::X)
}

/// A face pushed evenly goes its way in the middle of it. Where it is in pieces on arms of their
/// own and a limp one goes far ahead for the stiff ones, that says nothing of what they take:
/// then each piece is pushed all of the way (`None`: they go together well enough).
fn apart(p: &ploceus_sim::fea::FeaProblem, r: &LargeResult, moved: &[Moved]) -> Option<Vec<Moved>> {
    let mut split = false;
    let mut all = Vec::new();
    for m in moved {
        let mut up: std::collections::HashMap<u32, u32> = Default::default();
        fn root(up: &mut std::collections::HashMap<u32, u32>, mut v: u32) -> u32 {
            while let Some(&w) = up.get(&v).filter(|w| **w != v) {
                v = w;
            }
            v
        }
        for t in &m.triangles {
            let [a, b, c] = p.triangles[*t as usize].map(|v| root(&mut up, v));
            let least = a.min(b).min(c);
            [a, b, c].into_iter().for_each(|v| _ = up.insert(v, least));
        }
        let mut pieces: std::collections::BTreeMap<u32, Vec<u32>> = Default::default();
        for t in &m.triangles {
            pieces.entry(root(&mut up, p.triangles[*t as usize][0])).or_default().push(*t);
        }
        let far = vec(m.by).length() * r.reached;
        let way = vec(m.by).normalized();
        split |= pieces.len() > 1
            && pieces.values().any(|of| {
                let (mut went, mut area) = (0.0, 0.0);
                for f in r.mesh.boundary.iter().filter(|f| of.contains(&f.source_tri)) {
                    let c = [0, 1, 2].map(|i| vec(r.mesh.nodes[f.v[i] as usize]));
                    let a = (c[1] - c[0]).cross(c[2] - c[0]).length();
                    area += a;
                    went += a * f.v[3..].iter().map(|&v| vec(r.displacement[v as usize]).dot(way)).sum::<f64>() / 3.0;
                }
                area > 0.0 && (went / area - far).abs() > 0.3 * far
            });
        all.extend(pieces.into_values().map(|triangles| Moved { triangles, ..m.clone() }));
    }
    split.then_some(all)
}

// ---- Parts together --------------------------------------------------------------------------

#[derive(Clone)]
pub struct Together {
    /// The parts solved, by index in the design, in the order of `result.bodies`.
    pub parts: Vec<usize>,
    pub result: Arc<AssemblyResult>,
    /// Each one's strength over its stress, that stress, MPa, where, and against what.
    pub strength: Vec<(f64, f64, Vec3, String)>,
    /// Of each that holds less as they buckle: how much it would by its stress alone.
    pub leaning: Vec<Option<f64>>,
    /// Of each that a screw in it gives before: the same.
    pub screwed: Vec<Option<f64>>,
    /// The steel screw in each that gives under these loads, or its thread, if one does: how much of them it holds, and why. (Whatever else
    /// gives there first: four screws pulled with 15 kN each that break at 11 kept a gap shut, as the metal under their heads was weaker still.)
    pub broken: Vec<Option<(f64, String)>>,
    /// Why it is not known whether they buckle first, of each.
    pub open: Vec<Option<String>>,
    /// Screws: from, into, size, tightened to, N.
    pub screws: Vec<(usize, usize, String, f64)>,
    /// What each of those is made of: `steel of class 8.8`.
    pub grades: Vec<String>,
    /// Bought parts with no material, so not in the solve, that lie against each part solved.
    pub without: Vec<Vec<String>>,
    pub notes: Vec<String>,
    /// The friction taken between each two of them that touch and are not glued.
    pub rubs: Vec<((usize, usize), f64)>,
    /// What is left of each one's strength where the room is warm (1: all), and that in words.
    pub warmed: Vec<Option<(f64, String)>>,
}

impl Together {
    /// How much of its strength each place of the `k`th part uses, per mesh node (1: all of it).
    pub fn used(&self, model: &Model, k: usize) -> Res<Vec<f32>> {
        let mat = fea::material(model, &model.parts[self.parts[k]])?;
        let (r, left) = (&self.result.bodies[k], self.warmed[k].as_ref().map_or(1.0, |w| w.0));
        Ok(each(64, r.stress.len(), |i| (r.von_mises[i] / mat.takes(&r.stress[i], r.von_mises[i]) / left) as f32))
    }
}

/// How a part is past its limit that is not by its own strength: standing on a round nose with nothing beside it, it tips.
pub(crate) const TIPS: &str = "where it buckles or tips over with the rest";

/// Which parts are glued to each other: none, all that touch, or these.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Glued {
    #[default]
    None,
    All,
    These(Vec<String>),
}

impl Glued {
    fn is(&self, a: &str, b: &str) -> bool {
        match self {
            Glued::None => false,
            Glued::All => true,
            Glued::These(v) => v.iter().any(|x| x == a) && v.iter().any(|x| x == b),
        }
    }
}

/// How far down a hole its screw's head sits: on the floor of its counterbore, or part way down its
/// countersink. 0: on the face the hole starts at.
fn seat(body: &ploceus_kernel::Body, hole: &ploceus_geom::Frame, d: f64) -> f64 {
    const UP: f64 = 0.05;
    let way = -hole.z;
    let mut at: Vec<f64> = (0..8)
        .filter_map(|k| {
            let a = std::f64::consts::TAU * (k as f64 + 0.3) / 8.0;
            let from = hole.origin + (hole.x * a.dcos() + hole.y * a.dsin()) * (0.75 * d) - way * UP;
            ploceus_kernel::ray_hits(body, from, way).into_iter().map(|h| h.0).filter(|t| *t > 0.0).min_by(f64::total_cmp)
        })
        .collect();
    at.sort_by(f64::total_cmp);
    // (Where the hole breaks out at a side, most of what is round it still counts.)
    at.get(at.len() / 2).map_or(0.0, |t| (t - UP).max(0.0))
}

impl Together {
    /// How far off its figures may be: what the last finer meshes changed.
    pub(crate) fn off(&self) -> Option<f64> {
        self.result.change.map(|c| if self.result.settled { c } else { unsure(c) })
    }

    /// And how far a joint of it opens.
    pub(crate) fn opens_off(&self, joint: &assembly::JointResult) -> Option<f64> {
        joint.opened_otherwise.map(|c| if c <= 0.05 { c } else { unsure(c) })
    }

    /// And those of one of the parts by itself.
    pub(crate) fn off_of(&self, part: usize) -> Option<f64> {
        // (It may have settled where another part has not.)
        let stress = self.result.moved.get(part).map(|c| if self.result.settled || self.result.sure[part] { *c } else { unsure(*c) }).or_else(|| self.off());
        // (Where a screw gives first it is off by what the screw takes, unless the part might after all give before it.)
        let stress = match (self.screwed[part], self.result.pulled) {
            (Some(alone), Some(c)) => stress.map(|by| {
                let pull = if c <= 0.05 { c } else { unsure(c) };
                let screw = self.strength[part].0;
                pull.max(screw * (1.0 + by.min(2.0)) / alone - 1.0)
            }),
            _ => stress,
        };
        // (One that buckles first is off by what that is.)
        match (&self.result.buckles, self.leaning[part]) {
            (Some(Ok(b)), Some(alone)) => stress.zip(if b.at_least { Some(fea::LEAST_OFF) } else { b.change }).map(|(a, by)| fea::nearing_off(&b.leans[part], alone, b.factor, a, by)),
            // (Shown to stand so many times over and no more: clear of what this one holds or not.)
            (Some(Ok(b)), None) if b.at_least => stress.map(|a| a + fea::unclear(self.strength[part].0, b.factor)),
            _ => stress,
        }
    }
}

/// `part` with everything it touches or is screwed to, and what that touches, under one case.
pub fn together(model: &Model, part: &str, case: &str, glued: &Glued, tight: Option<f64>) -> Res<Together> {
    hold(&Shop::of(model), part, case, glued, tight, Asked::All)
}

/// What of parts solved together is asked. How they buckle takes many solves more, and changes
/// neither what goes through them nor how stressed they are.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Asked {
    /// What goes from part to part.
    Forces,
    /// And how stressed they are.
    Stress,
    /// And how they buckle.
    All,
    /// Only what comes loose: with friction so many times less, or under so many times the loads (its weight and how tight
    /// its screws are stay). What presses it on may be a load too, so that more of all of them slides no sooner; and what
    /// tips over does so whatever the friction is.
    Loose(Less),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Less {
    Friction(f64),
    Loads(f64),
}

/// For how tight its screws are: without those between what is welded together, and the others as ever.
pub(crate) const WITHOUT: f64 = f64::NEG_INFINITY;

pub(crate) fn hold(shop: &Shop, part: &str, case: &str, glued: &Glued, tight: Option<f64>, asked: Asked) -> Res<Together> {
    match hold_with(shop, part, case, glued, tight, asked, false) {
        // (Tubes and sheet metal take hundreds of thousands of elements as fine as their walls.)
        Err(No { big: true, why }) => hold_with(shop, part, case, glued, tight, asked, true).map_err(|n| if n.why.is_empty() { why } else { n.why }),
        r => r.map_err(|n| n.why),
    }
}

/// Why parts were not solved together, and that it was for being too many small pieces.
#[derive(Clone)]
struct No {
    why: String,
    big: bool,
}
impl From<String> for No {
    fn from(why: String) -> No {
        No { why, big: false }
    }
}

/// `coarse`: with elements several times as wide as a wall is thick, for a frame of tubes, which
/// would take hundreds of thousands otherwise.
/// What a screw between metal parts is taken to be tightened to when the design does not say:
/// 200 MPa in it, under half of what a stainless or a 5.8 screw takes, and no more than half of
/// what marks the metal under its head.
fn in_metal(yields: f64, d: f64, head: f64, of: &Grade) -> f64 {
    (200.0f64.min(0.45 * of.yields) * std::f64::consts::FRAC_PI_4 * (0.88 * d).powi(2)).min(0.5 * yields * head)
}

/// The friction in a thread of metal in metal, dry and as bought. (Tables have 0.13 to 0.18 for zinc plated steel, a little
/// less for what is smooth or oiled; what a joint is held by is best not thought too high.)
const IN_THREAD: f64 = 0.12;

fn hold_with(shop: &Shop, part: &str, case: &str, glued: &Glued, tight: Option<f64>, asked: Asked, coarse: bool) -> Result<Together, No> {
    let over = if let Asked::Loose(less) = asked { Some(less) } else { None };
    let rubs = if let Some(Less::Friction(by)) = over { 1.0 / by } else { 1.0 };
    let forces = asked == Asked::Forces || over.is_some();
    // (Four load cases of 800,000 elements, and what is asked of each besides: with less room each part's checks solved them all again.)
    static KEPT: Kept<Result<Arc<AssemblyResult>, No>> = Kept::large(48, |r: &Result<Arc<AssemblyResult>, No>| r.as_ref().map_or(0, |r| r.bodies.iter().map(|b| b.bytes()).sum())).with_room(1 << 30);
    const NEAR: f64 = 0.5;
    // (A welded frame of tubes is a dozen or two.)
    const MOST: usize = 32;
    shop.part(part)?;
    let case = shop.case(case)?;
    if let Some(why) = &case.refused {
        return Err(why.clone().into());
    }
    let mut notes = Vec::new();
    let named_here = |p: &PartModel| case.supports.iter().any(|s| s.part == p.name) || case.loads.iter().any(|l| l.part == p.name);
    // (A bought or reference part counts when it holds or is loaded, or is known to be of something.)
    let counts = |p: &PartModel| p.body.is_some() && (!p.given || p.fixed || p.material.is_some() || p.name == part || named_here(p));
    let boxes: Vec<Option<(Vec3, Vec3)>> = shop.parts.iter().map(|p| p.body.as_ref().filter(|_| counts(p)).and_then(|b| b.bounds())).collect();
    let touch = |i: usize, j: usize| match (&boxes[i], &boxes[j]) {
        (Some((a, b)), Some((c, d))) => (0..3).all(|k| a[k] <= d[k] + NEAR && c[k] <= b[k] + NEAR),
        _ => false,
    };
    let first = shop.parts.iter().position(|p| p.name == part).expect("found above");
    // Its screws: from each hole's face, through it, into the next part along.
    // (`tears`: what tears its thread out of a print with infill, wall and all, N.)
    struct Screw { from: usize, into: usize, size: String, bolt: Bolt, of: Grade, tears: f64, air: f64 }
    impl Screw {
        fn holds(&self, i: usize) -> bool {
            self.from == i || self.into == i || self.bolt.through.iter().any(|t| t.0 == i)
        }
    }
    let mut screws: Vec<Screw> = Vec::new();
    let bare = tight == Some(WITHOUT);
    let tight = tight.filter(|_| !bare);
    for x in shop.axes(&counts) {
        if bare && shop.welds.iter().any(|w| w.parts == (x.from, x.into) || w.parts == (x.into, x.from)) {
            continue;
        }
        let (i, j, d, size, feat, reach, free, deep, bore, of) = (x.from, x.into, &x.d, &x.size, &x.feat, &x.reach, x.free, x.deep, x.bore, &x.of);
        let (p, fr, way, sunk) = (&shop.parts[i], &x.frame, -x.frame.z, x.sunk);
        // (Drawn up with nothing between them, a screw has nothing to pull against.)
        let open = x.air > d / 3.0 && x.through.is_empty() && !touch(i, j);
        if open {
            let said = format!("the {size} screw `{}.{feat}` has {} mm of nothing between what it holds, so it cannot be tightened there: put a spacer in, as a part", p.name, g(x.air));
            if !notes.contains(&said) {
                notes.push(said);
            }
        }
        let tight = if open { Some(0.0) } else { tight };
        if x.nut {
            let (Ok(own), Ok(m)) = ((shop.mat)(p), (shop.mat)(&shop.parts[j])) else { continue };
            let head = std::f64::consts::FRAC_PI_4 * ((1.8 * d).powi(2) - (1.1 * d).powi(2));
            let preload = tight.unwrap_or(if own.m.class.is_metal() && m.m.class.is_metal() { in_metal(own.m.yield_xy.min(m.m.yield_xy), *d, head, of) } else { 0.2 * own.m.yield_xy.min(m.m.yield_xy).min(60.0) * head });
            let bolt = Bolt { name: format!("{}.{feat}", p.name), parts: (i, j), through: x.through.iter().map(|t| (t.0, 0.5 * (t.1 + t.2) - sunk)).collect(), head: p3(fr.origin + way * sunk), way: p3(way), d: *d, seats: shop.seats(&p.name, crate::value::split_copy(feat).0, fr.origin + way * sunk, way, *d, free - sunk), free: (free - sunk).max(0.5), thread: 0.0, bore: 0.0, nut: true, preload, e: of.e, rubs: IN_THREAD, by_hold: false };
            screws.push(Screw { from: i, into: j, size: size.clone(), bolt, of: of.clone(), tears: f64::INFINITY, air: x.air });
            continue;
        }
        let (Ok(own), Ok(m)) = ((shop.mat)(p), (shop.mat)(&shop.parts[j])) else { continue };
        // (A wood screw is as long as its line says, all of it in the wood it reaches; any screw's
        // length counts from under its head.)
        let long = wood_screw(size);
        if long.or(*reach).is_none() {
            let said = format!("no `hardware` line says how long the screws at `{}.{feat}` are: taken as long enough", p.name);
            if !notes.contains(&said) {
                notes.push(said);
            }
        }
        let thread = long.or(*reach).map_or(deep, |l| deep.min(l - (free - sunk))).min(if long.is_some() { f64::INFINITY } else { 3.0 * d });
        if thread <= 0.0 {
            continue;
        }
        let tears = shop.parts[j].body.as_ref().and_then(|b| crate::sim::details::torn_out(b, &m, fr.origin + way * (free - 0.01), way, 0.5 * d.max(bore), thread)).map_or(f64::INFINITY, |t| t.0);
        let preload = tight.unwrap_or_else(|| {
            // Snug: a fifth of what crushes the plastic under its head, and no more than a
            // third of what pulls it out.
            let head = std::f64::consts::FRAC_PI_4 * ((1.8 * d).powi(2) - (1.1 * d).powi(2));
            if own.m.class.is_metal() && m.m.class.is_metal() {
                // (And no more than a third of what strips the thread tapped in it.)
                let strips = std::f64::consts::PI * d * thread * 0.5 * 0.577 * m.m.yield_xy;
                return in_metal(own.m.yield_xy, *d, head, of).min(strips / 3.0);
            }
            // (A wood screw is drawn up tight, and lets go of most of it as the wood dries.)
            if long.is_some() && m.m.class == ploceus_sim::material::Class::Wood && own.m.class == ploceus_sim::material::Class::Wood {
                return holds_in_wood(*d, thread, own.m.density, m.m.density).0 / 6.0;
            }
            let pull = ploceus_sim::fasteners::self_tapping(&m.m, d.max(bore), 0.15 * d, thread).pullout.min(tears);
            (0.2 * own.m.yield_xy.min(60.0) * head).min(pull / 3.0)
        });
        let bolt = Bolt { name: format!("{}.{feat}", p.name), parts: (i, j), through: x.through.iter().map(|t| (t.0, 0.5 * (t.1 + t.2) - sunk)).collect(), head: p3(fr.origin + way * sunk), way: p3(way), d: *d, seats: shop.seats(&p.name, crate::value::split_copy(feat).0, fr.origin + way * sunk, way, *d, free - sunk), free: (free - sunk).max(0.0), thread, bore, nut: false, preload, e: of.e, rubs: rubs * if bore > 0.0 || m.m.class.is_metal() { IN_THREAD } else { m.m.friction.clamp(0.05, 0.6) }, by_hold: long.is_some() && m.m.class == ploceus_sim::material::Class::Wood && own.m.class == ploceus_sim::material::Class::Wood };
        screws.push(Screw { from: i, into: j, size: size.clone(), bolt, of: of.clone(), tears, air: x.air });
    }
    let mut members = vec![first];
    let mut k = 0;
    while k < members.len() {
        let i = members[k];
        for j in 0..shop.parts.len() {
            if !members.contains(&j) && (touch(i, j) || screws.iter().any(|s| s.holds(i) && s.holds(j))) {
                members.push(j);
            }
        }
        k += 1;
    }
    members.sort_unstable();
    if members.len() < 2 {
        return Err(No::from(format!("`{part}` touches no other part and is screwed to none, so there is nothing to hold together: `stress({part})` is its own strength")));
    }
    // (What only lies there, with nothing on it in this case and against one other alone, can pass nothing on: what pushes on it
    // from there would have to push itself back. The solve looked for how that nothing is spread, and never settled.)
    let weighs = |p: &PartModel| case.gravity.as_ref().is_some_and(|g| g.parts.iter().any(|x| x.0 == p.name));
    let measured = |p: &PartModel| shop.only_gaps.iter().any(|(a, b)| *a == p.name || *b == p.name);
    while let Some(k) = members.iter().position(|&i| {
        let p = &shop.parts[i];
        let mut by = members.iter().filter(|&&j| j != i && touch(i, j));
        let one = by.next().filter(|_| by.next().is_none());
        i != first && !p.fixed && !named_here(p) && !weighs(p) && !measured(p) && !screws.iter().any(|s| s.holds(i))
            && one.is_some_and(|&j| !glued.is(&p.name, &shop.parts[j].name) && !shop.one(&p.name, &shop.parts[j].name) && !shop.welds.iter().any(|w| w.joins(&p.name, &shop.parts[j].name)))
    }) {
        notes.push(format!("`{}` lies there with nothing on it in this case, so it is not in the solve", shop.parts[members.remove(k)].name));
    }
    if members.len() > MOST {
        return Err(No::from(format!("{} parts touch each other here, more than are solved at once ({MOST})", members.len())));
    }
    let tets = (24_000 / members.len()).clamp(700, 6_000);
    // (A 30 mm bolt has 1.5 mm all round in its hole: what is hung on it goes that far, and then it holds. With the
    // two as near as `NEAR` it fell off.)
    const LOOSE: f64 = 3.0;
    let mut reach = NEAR;
    for (n, &i) in members.iter().enumerate() {
        for &j in members[n + 1..].iter().filter(|&&j| touch(i, j)) {
            if let (Some(a), Some(b)) = (&shop.parts[i].body, &shop.parts[j].body) {
                let far = ploceus_kernel::near::play(a, b, LOOSE);
                reach = reach.max(if far > 0.9 * NEAR { 1.1 * far } else { 0.0 });
            }
        }
    }
    let mut problems = Vec::new();
    let mut mats = Vec::new();
    let mut key = Key::new(25);
    if reach > NEAR {
        key.num(reach);
    }
    for &i in &members {
        let p = &shop.parts[i];
        let mut meets = vec![false; p.body.as_ref().map_or(0, |b| b.faces.len())];
        // (What is glued or welded goes nowhere on the other's facets.)
        let loose = |j: usize| { let (x, y) = (&p.name, &shop.parts[j].name); !(glued.is(x, y) || shop.one(x, y)) };
        for &j in members.iter().filter(|&&j| j != i && touch(i, j) && loose(j)) {
            if let (Some(a), Some(b)) = (&p.body, &shop.parts[j].body) {
                meets.iter_mut().zip(ploceus_kernel::near::round_meets(a, b, reach)).for_each(|(m, x)| *m |= x);
            }
        }
        let (mat, mut s) = shop.set(&p.name, case, tets, coarse, &meets)?;
        if p.given && p.material.is_none() {
            notes.push(format!("`{}` is taken to be of {}", p.name, mat.name));
        }
        if p.fixed && s.problem.supports.is_empty() {
            s.problem.supports.push(Support::fixed("fixed", (0..s.problem.triangles.len() as u32).collect()));
        }
        if coarse {
            s.problem.options.walls = 4.0;
        }
        if let Some(Less::Loads(by)) = over {
            s.problem.loads = s.problem.loads.into_iter().map(|l| times(l, by)).collect();
        }
        key.word(s.key.0);
        key.word(s.key.1);
        key.word(p.fixed as u64);
        problems.push(s.problem);
        mats.push(mat);
    }
    if problems.iter().all(|p| p.supports.is_empty()) {
        return Err(No::from(format!("nothing holds any of {} in case {}: add the faces one is held by, `fixed <part>.<feature>.<face>`", members.iter().map(|&i| format!("`{}`", shop.parts[i].name)).collect::<Vec<_>>().join(", "), case.name)));
    }
    let place = |i: usize| members.iter().position(|&m| m == i).expect("a member");
    let mut joints = Vec::new();
    for (a, &i) in members.iter().enumerate() {
        for (b, &j) in members.iter().enumerate().skip(a + 1) {
            if touch(i, j) {
                let (x, y) = (&shop.parts[i].name, &shop.parts[j].name);
                let glue = glued.is(x, y) || shop.one(x, y);
                let friction = rubs * mats[a].m.friction.min(mats[b].m.friction).clamp(0.05, 0.6);
                // (What is welded is held along its beads. Where those are far apart, the rest of what touches only presses.)
                // (Glue between two that are welded is not counted: the bead is far stiffer and takes it all, and what the glue would
                // have to take was never judged.)
                let glues = glued.is(x, y) || crate::glues::joined(shop.glues, x, y).is_some() && !crate::welds::joined(shop.welds, x, y);
                let seam = if glues { None } else { crate::welds::seam(shop.welds, x, y).map(Arc::new) };
                joints.push(Joint { parts: (a, b), glued: glue, welded: glue && !glues, friction, seam: seam.clone() });
                if seam.is_some() {
                    joints.push(Joint { parts: (a, b), glued: false, welded: false, friction, seam });
                }
            }
        }
    }
    let rubs = joints.iter().filter(|j| !j.glued).map(|j| (j.parts, j.friction)).collect();
    if let Glued::These(v) = glued
        && let Some(p) = v.iter().find(|p| !joints.iter().any(|j| j.glued && [j.parts.0, j.parts.1].iter().any(|&k| shop.parts[members[k]].name == **p)))
    {
        return Err(No::from(format!("`glued:` names `{p}`, which touches none of the others it names here: glue parts that lie against each other")));
    }
    key.text(&format!("{joints:?}"));
    screws.retain(|s| members.contains(&s.from) && members.contains(&s.into));
    if let Some(w) = screws.iter().find_map(|s| s.of.unknown.as_ref()) {
        return Err(No::from(crate::hardware::unknown_stuff(w)));
    }
    if let Some(t) = tight.filter(|_| screws.is_empty()) {
        return Err(No::from(format!("`tight: {} N` has no screw to pull on: none has its head on one of {} and its thread or a nut in another, so nothing presses these parts together in the solve. Say what each screw goes into (`hardware M4x20 socket_head at lid.hole nut: lock`, or a tapped hole in the part behind; its N0201 or W0541 line says what is missing), or leave `tight:` out where none holds them", g(t), members.iter().map(|&i| format!("`{}`", shop.parts[i].name)).collect::<Vec<_>>().join(", "))));
    }
    // (A bearing on a bolt, bought and of nothing in particular: the solve has a gap there.)
    let ghosts: Vec<usize> = (0..shop.parts.len()).filter(|&k| shop.parts[k].given && !counts(&shop.parts[k]) && !shop.parts[k].fixed && shop.parts[k].body.is_some()).collect();
    let through: Vec<&str> = ghosts
        .iter()
        .filter(|&&k| {
            screws.iter().any(|s| {
                let (b, way) = (&s.bolt, vec(s.bolt.way));
                let side = way.any_perpendicular().normalized() * (0.5 * b.d + 0.3);
                shop.parts[k].body.as_ref().is_some_and(|q| ploceus_kernel::ray_hits(q, vec(b.head) + side, way).iter().any(|h| h.0 > 0.0 && h.0 < b.free))
            })
        })
        .map(|&k| shop.parts[k].name.as_str())
        .collect();
    if !through.is_empty() {
        let all = through.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
        notes.push(format!("{all} on the screws between them {} no `material`, so the solve has nothing there: `material steel` on it puts it in", if through.len() == 1 { "has" } else { "have" }));
    }
    let without: Vec<Vec<String>> = members
        .iter()
        .map(|&i| {
            let at = shop.parts[i].body.as_ref().and_then(|b| b.bounds());
            let near = |k: usize| match (&at, shop.parts[k].body.as_ref().and_then(|b| b.bounds())) {
                (Some((a, b)), Some((c, d))) => (0..3).all(|n| a[n] <= d[n] + NEAR && c[n] <= b[n] + NEAR),
                _ => false,
            };
            ghosts.iter().filter(|&&k| near(k)).map(|&k| shop.parts[k].name.clone()).collect()
        })
        .collect();
    let bolts: Vec<Bolt> = screws.iter().map(|s| Bolt { parts: (place(s.from), place(s.into)), through: s.bolt.through.iter().map(|t| (place(t.0), t.1)).collect(), ..s.bolt.clone() }).collect();
    // (A bought part is as strong as it is bought, unless it is the one asked about.)
    let aside: Vec<usize> = (0..members.len()).filter(|&k| { let p = &shop.parts[members[k]]; p.given && p.name != part }).collect();
    let gaps: Vec<(usize, usize)> = shop.only_gaps.iter().filter(|_| asked == Asked::All).filter_map(|(a, b)| {
        let at = |n: &String| members.iter().position(|&k| shop.parts[k].name == *n);
        Some((at(a)?, at(b)?))
    }).collect();
    key.text(&format!("{bolts:?} {coarse} {forces} {aside:?} {gaps:?}"));
    if let Some(less) = over {
        key.text(&format!("loose {less:?}"));
    }
    // (One with how they buckle in it answers what asks for less just the same.)
    let mut less = key.clone();
    less.text("stress");
    // (So where another check will want that as well, it is solved with it from the start: a welded bracket was solved twice over for each
    // load case, for how long its welds last and for how strong its parts are.)
    let asked = if asked == Asked::Stress && shop.asks_together && (bolts.is_empty() || tight.is_none()) { Asked::All } else { asked };
    let whole = if asked == Asked::Stress { KEPT.has(&key) } else { None };
    let key = if asked == Asked::Stress && whole.is_none() { less } else { key };
    crate::kept::told(&key)?;
    let r = whole.unwrap_or_else(|| KEPT.get_or_failed(
        key,
        || assembly::solve(&problems, &joints, &bolts, &AssemblyOptions { budget: crate::sim::within(), reach, forces, enough: (asked == Asked::All && gaps.is_empty()).then_some(fea::ENOUGH), aside, gaps, max_refinements: if over.is_some() { 0 } else { AssemblyOptions::default().max_refinements }, ..Default::default() }).map(|mut r| {
            // (Without what only the solve needed, half of it: two load cases of a million elements are to
            // fit side by side, or each check solves them all again.)
            r.bodies = r.bodies.into_iter().map(|b| b.lean()).collect();
            Arc::new(r)
        }).map_err(|e| No { big: matches!(e, FeaError::Mesh(ploceus_sim::tetmesh::MeshError::TooManyElements { .. })), // (Too many even so are too many for a fine run as well.)
            why: match e {
                // (Which of them it was, and how to leave it out.)
                FeaError::Of { body, error } => {
                    let p = &shop.parts[members[body]];
                    let (busy, needed) = (matches!(*error, FeaError::Mesh(_)), named_here(p));
                    let why = said("How the parts round", part, *error);
                    let out = if p.name == part || needed { String::new() } else if p.given { format!(". If it carries nothing here, leave it out of the solve: a part not made here with no `material`, no `fixed` and no load on it is not solved, as `part {} {} {{`", p.name, if p.bought { "bought" } else { "reference" }) } else { String::new() };
                    if busy { format!("{why}. The part that could not be cut into pieces is `{}`{out}", p.name) } else { why }
                }
                e => said("How the parts round", part, e),
            } }),
        |r| r.is_ok(),
    ));
    let result = (*r).clone()?;
    if !forces {
        let mut holds = [0.0; 3];
        let mut size = 0.0;
        for (&i, r) in members.iter().zip(&result.bodies) {
            let p = &shop.parts[i];
            let volume = p.body.as_ref().map_or(0.0, |b| ploceus_kernel::mass::mass_props(b).volume.abs());
            fea::sound(&p.name, case, r, volume, false)?;
            (0..3).for_each(|k| holds[k] += r.applied_total[k] + r.reactions.iter().map(|x| x.force[k]).sum::<f64>());
            size += r.applied_size;
        }
        // (What parts pass on to each other is no outside force: with those that hold, all cancels out.)
        let off = holds.iter().map(|x| x * x).sum::<f64>().sqrt();
        if result.loose.is_empty() && size > 0.0 && off > 0.02 * size {
            return Err(No { big: false, why: format!("not proven: the solve of `{part}` with the parts round it is not sound, as what holds them pushes back with {} N more or less than the {} N that push on them; this is a fault of the solver, not of the design", g(off), g(size)) });
        }
    }
    let mut screwed = vec![None; members.len()];
    let mut broken: Vec<Option<(f64, String)>> = vec![None; members.len()];
    let mut strength: Vec<(f64, f64, Vec3, String)> = result.bodies.iter().zip(&mats).enumerate().map(|(k, (r, m))| {
        // (Wood gives a little under a screw's head and along its thread: there it is judged by
        // what the screw holds, below.)
        let near: Vec<&Bolt> = if m.m.class == ploceus_sim::material::Class::Wood { bolts.iter().filter(|b| b.parts.0 == k || b.parts.1 == k).collect() } else { Vec::new() };
        strength(r, m, &|p| near.iter().any(|b| {
            let v = p - vec(b.head);
            let along = v.dot(vec(b.way));
            along > -b.d && along < b.free + b.thread + b.d && (v - vec(b.way) * along).length() < 2.5 * b.d
        }))
    }).collect();
    for ((b, s), pull) in bolts.iter().zip(&screws).zip(&result.bolts) {
        if wood_screw(&s.size).is_none() || mats[b.parts.1].m.class != ploceus_sim::material::Class::Wood {
            // A steel screw, and the thread it is in: what they have left over what it is drawn up
            // with, against what the load adds.
            let pitch = crate::catalog::thread(&format!("M{}", g(b.d))).map_or(0.15 * b.d, |t| t.pitch);
            let (tears, shears) = s.of.takes(b.d, pitch);
            let m = &mats[b.parts.1].m;
            let strips = if b.nut || b.thread <= 0.0 || wood_screw(&s.size).is_some() {
                f64::INFINITY
            } else if b.bore > 0.0 {
                ploceus_sim::fasteners::heat_set_insert(m, b.bore, b.thread, None).pullout
            } else if m.class.is_metal() {
                ploceus_sim::fasteners::internal_thread(m, b.d, pitch, b.thread).pullout
            } else {
                ploceus_sim::fasteners::self_tapping(m, b.d, pitch, b.thread).pullout
            }
            .min(s.tears);
            let more = (pull.tension - b.preload).max(0.0);
            // (Once what it clamps comes apart it takes all that pulls there, tightened or not: what it pulls with now less
            // what still presses there. Two plates on one M8 read 1.53, by how far it was from there to what the screw takes,
            // and it broke at 1.30.)
            let crosses = |q: &Bolt, (a, c): (usize, usize)| [(a, c), (c, a)].iter().any(|(a, c)| *a == q.parts.1 && (*c == q.parts.0 || q.through.iter().any(|t| t.0 == *c)));
            let over: Vec<_> = result.joints.iter().filter(|j| crosses(b, j.parts)).collect();
            let bears = if over.is_empty() || over.iter().any(|j| j.glued) { 0.0 } else {
                // (What presses nearer another screw between the same parts is that one's.)
                let off = |q: &Bolt, p: [f64; 3]| { let v = vec(p) - vec(q.head); (v - vec(q.way) * v.dot(vec(q.way))).length() };
                let others: Vec<&Bolt> = bolts.iter().filter(|q| over.iter().any(|j| crosses(q, j.parts))).collect();
                let presses: f64 = over.iter().flat_map(|j| &j.spots).filter(|s| s.press > 0.0).filter(|s| { let own = off(b, s.at); others.iter().all(|q| own <= off(q, s.at) + 1e-9) }).map(|s| vec(s.push).dot(vec(b.way)).abs()).sum();
                (pull.tension - presses).max(0.0)
            };
            let left = |takes: f64| if takes > b.preload { (more / (takes - b.preload)).max(bears / takes) } else { pull.tension / takes };
            // (Across a gap it bends, held at both ends; alone, its plate leans with it and holds it at neither but the one. A
            // plate 10 mm off its base on two M8 was 1.3 by what shears them, and folds them at 0.7. Less than a third of its
            // width counts for nothing: EN 1993-1-8, 3.6.1.)
            let gap = if s.air > b.d / 3.0 { s.air } else { 0.0 };
            let arm = if bolts.iter().filter(|q| q.parts == b.parts).count() > 1 { 0.5 * gap } else { gap };
            let bends = pull.shear * arm / s.of.folds(b.d, pitch);
            let screw = ((left(tears) + bends).powi(2) + (pull.shear / shears).powi(2)).sqrt();
            let (used, what) = if left(strips) > screw { (left(strips), format!("its thread pulls out at {} N", g(strips))) } else { (screw, format!("{} takes {} N and {} N{}", s.of.said, g(tears), g(shears), if bends > 0.0 { format!(", and bends across the {} mm that are open between what it holds", g(gap)) } else { String::new() })) };
            let holds = 1.0 / used.max(1e-9);
            let why = || format!("the {} screw `{}`: drawn up with {} N, pulled with {} N and pushed sideways with {} N, where {what}", s.size, b.name, g(b.preload), g(pull.tension), g(pull.shear));
            for k in [b.parts.0, b.parts.1].into_iter().chain(b.through.iter().map(|t| t.0)) {
                if holds < 1.0 && broken[k].as_ref().is_none_or(|x| holds < x.0) {
                    broken[k] = Some((holds, why()));
                }
                if holds < strength[k].0 {
                    screwed[k].get_or_insert(strength[k].0);
                    strength[k] = (1.0 / used, strength[k].1, vec(b.head), why());
                }
            }
            continue;
        }
        let (tears, shears) = holds_in_wood(b.d, b.thread, mats[b.parts.0].m.density, mats[b.parts.1].m.density);
        let used = ((pull.tension / tears).powi(2) + (pull.shear / shears).powi(2)).sqrt().max(1e-9);
        for k in [b.parts.0, b.parts.1].into_iter().chain(b.through.iter().map(|t| t.0)) {
            if 1.0 / used < strength[k].0 {
                screwed[k].get_or_insert(strength[k].0);
                strength[k] = (1.0 / used, strength[k].1, vec(b.head), format!("the {} screw `{}`: pulled with {} N and pushed sideways with {} N, where it holds about {} N and {} N in this wood", s.size, b.name, g(pull.tension), g(pull.shear), g(tears), g(shears)));
            }
        }
    }
    // No part holds more than what buckles all of it, where it is one of those that go.
    let mut open = vec![None; members.len()];
    let mut leaning = vec![None; members.len()];
    match &result.buckles {
        Some(Ok(b)) if b.factor.is_finite() => {
            // (What a slim rod carries goes with its end: the one that bends is the one to name.)
            let most = b.adds.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1).then(y.0.cmp(&x.0))).map_or(0, |x| x.0);
            for (k, s) in strength.iter_mut().enumerate().filter(|(k, _)| b.goes[*k] > assembly::STAYS) {
                let now = b.leans[k].nearing(s.0, b.factor);
                if now < 0.98 * s.0 {
                    let first = &shop.parts[members[most]].name;
                    s.3 = format!("the parts together buckle at {} times these loads, where `{first}` bends the most{}: {} times alone, {}", g(b.factor), if now > 0.98 * b.factor { ", before anything in it gives way" } else { ", and bend more the nearer they come to that" }, g(s.0), s.3);
                    leaning[k] = Some(s.0);
                    s.0 = now;
                }
            }
        }
        Some(Err(why)) => open.iter_mut().for_each(|o| *o = Some(why.clone())),
        _ => {}
    }
    let warmed = mats.iter().map(|m| m.warmed.clone()).collect();
    let grades = screws.iter().map(|s| s.of.said.clone()).collect();
    Ok(Together { grades, warmed, rubs, parts: members, result, strength, leaning, screwed, broken, open, screws: screws.into_iter().map(|s| (s.from, s.into, s.size, s.bolt.preload)).collect(), without, notes })
}

/// The length of a wood screw by its size (`4x30 wood`), as the hardware line gives it.
pub(crate) fn wood_screw(size: &str) -> Option<f64> {
    size.strip_suffix(" wood")?.split_once('x')?.1.parse().ok()
}

/// What a wood screw holds, N, pulled along itself and pushed sideways: the head through the one
/// board or the thread out of the other, whichever gives first (9.4 N/mm² of the head, twice as wide
/// as the screw, and 11 N/mm² of `d` times its length in the wood, for wood of 350 kg/m³: a little
/// under the 13 and 12 that ETA-11/0190, annex 2, gives one maker's screws, and no more for wood
/// over 590 kg/m³), and the screw bending as it crushes the wood (EN 1995-1-1, 8.2 and 8.3).
fn holds_in_wood(d: f64, deep: f64, head_in: f64, thread_in: f64) -> (f64, f64) {
    let more = |density: f64| (density.min(0.59) / 0.35).dpowf(0.8);
    let tears = (9.4 * (2.0 * d).powi(2) * more(head_in)).min(11.0 * d * deep * more(thread_in));
    let crush = 0.082 * 350.0 * d.dpowf(-0.3) * (head_in.min(thread_in) / 0.35);
    let bends = 0.15 * 600.0 * d.dpowf(2.6);
    (tears, (1.15 * (2.0 * bends * crush * d).sqrt()).min(crush * d * deep))
}

/// What is said of a metal part whose highest stress is only the skin under a pin.
pub(crate) const UNDER_A_PIN: &str = "; where a pin lies on it or a screw's head presses, what pulls on it counts and the pressure over 2.5 (pin, EN 1993-1-8) or 1.1 (head, VDI 2230): the skin there may give a little";

/// What is said of a part that is judged by what goes sideways through all of a spot it is held or joined at.
pub(crate) const AS_A_WHOLE: &str = "; that is what goes through all of the spot it is held or joined at there, as a mean";

/// How strong a solved part is where it is weakest, as the build's own strength checks have it.
/// `left_out`: places that are not judged by their stress.
fn strength(r: &FeaResult, m: &SimMat, left_out: &dyn Fn(Vec3) -> bool) -> (f64, f64, Vec3, String) {
    let peak = r.max_von_mises_away_from_sharp_edges.unwrap_or(r.max_von_mises);
    // Wood and sheets give way whichever way is nearest its limit, not where the stress is highest.
    if let Some(w) = &r.ways {
        let (safety, at, why) = fea::weakest_way(m, &w.map(|p| (p.value, vec(p.at))));
        if !left_out(at) {
            return (safety, peak.value, at, why);
        }
    }
    // (Beside a joint, which is judged by itself: the weakest place away from it.)
    if matches!(m.m.grain, Grain::Along | Grain::Sheet)
        && let Some((safety, i)) = (0..r.stress.len()).filter(|&i| r.von_mises[i] <= peak.value * 1.000001 && !left_out(vec(r.mesh.nodes[i]))).map(|i| (m.takes(&r.stress[i], r.von_mises[i]) / r.von_mises[i].max(1e-9), i)).min_by(|a, b| a.0.total_cmp(&b.0))
    {
        return (safety, peak.value, vec(r.mesh.nodes[i]), format!("against what {} holds along and across it", m.m.name));
    }
    let (most, at, dir) = fea::weakest(m, r).filter(|w| !left_out(w.1)).unwrap_or_else(|| (peak.value, vec(peak.at), principal_dir(&r.of.0)));
    let takes = m.yield_along(dir);
    let mut out = (takes / most.max(1e-9), peak.value, at, format!("against {} yield {} MPa{}", m.m.name, g(takes), if r.by_its_patch { AS_A_WHOLE } else if r.by_its_strips { UNDER_A_PIN } else { "" }));
    if let Some(l) = r.max_layer_tension
        && m.printed
        && l.value > 0.0
        && m.m.tensile_z / l.value < out.0
    {
        out = (m.m.tensile_z / l.value, peak.value, vec(l.at), format!("against its layers coming apart: pulled at {} MPa, they hold {}", g(l.value), g(m.m.tensile_z)));
    }
    out
}

// ---- Material to spare -----------------------------------------------------------------------

#[derive(Clone)]
pub struct Spare {
    pub result: Arc<Lightened>,
    /// The way holes go through.
    pub along: Vec3,
    pub holes: Vec<Hole>,
    /// The least safety asked for, and what the part has as it is.
    pub wanted: f64,
    pub has: f64,
    /// The most it may bend in each case, mm.
    pub bends: Vec<f64>,
    /// The lines that cut the holes, to go at the end of the part.
    pub lines: Vec<String>,
}

/// What [`spare`] is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    /// Stay this many times stronger than the loads.
    pub safety: f64,
    /// Bend no more than this many times as far as now (`None`: twice, or a 500th of the part's
    /// length if that is more, up to eight times).
    pub bend: Option<f64>,
    /// The way the holes go (`None`: the way the most can go).
    pub along: Option<Vec3>,
    pub least: f64,
}

impl Default for Want {
    fn default() -> Self {
        Want { safety: 2.0, bend: None, along: None, least: 5.0 }
    }
}

/// Where a part has material its loads do not need, over all its load cases together.
pub fn spare(model: &Model, part: &str, cases: &[String], want: &Want) -> Res<Spare> {
    let shop = Shop::of(model);
    let cases: Vec<&LoadCase> = cases.iter().map(|c| shop.case(c)).collect::<Res<_>>()?;
    lighter(&shop, part, &cases, want)
}

/// How strong it is by the build's own strength solve: its safety, and how far it bends.
fn as_is(pm: &PartModel, case: &LoadCase, mat: &SimMat) -> Res<(f64, f64)> {
    let body = pm.body.as_ref().ok_or("it did not build")?;
    let eff = fea::Effort { enough: Some(fea::ENOUGH), exactly: false, cycles: None, cache_only: false };
    let o = fea::run(pm, body, case, mat, &[], eff)?;
    let a = fea::answer(&o, mat);
    Ok((a.safety, a.max_defl))
}

pub(crate) fn lighter(shop: &Shop, part: &str, cases: &[&LoadCase], want: &Want) -> Res<Spare> {
    static KEPT: Kept<Res<Arc<Lightened>>> = Kept::new(12);
    let pm = shop.part(part)?;
    let time = crate::sim::within();
    let mut key = Key::new(25);
    let (mut problems, mut allowed, mut bends) = (Vec::new(), Vec::new(), Vec::new());
    let mut has = f64::INFINITY;
    let mut up = Vec3::Z;
    let length = pm.body.as_ref().and_then(|b| b.bounds()).map_or(0.0, |(lo, hi)| (hi.x - lo.x).max(hi.y - lo.y).max(hi.z - lo.z));
    for c in cases {
        let (mat, s) = shop.setting(part, c, 12_000)?;
        let (safety, far) = as_is(pm, c, &mat)?;
        has = has.min(safety);
        up = mat.up;
        key.word(s.key.0);
        key.word(s.key.1);
        let bend = want.bend.unwrap_or_else(|| (length / 500.0 / far.max(1e-12)).clamp(2.0, 8.0));
        bends.push(bend * far);
        // (It is judged on a coarser mesh, and round holes raise the stress beside them.)
        allowed.push(Allowed { stress: (0.8 * safety / want.safety).max(1.0), bend });
        problems.push(s.problem);
    }
    if has < want.safety {
        return Err(format!("`{part}` has a safety factor of {} as it is, under the {} asked for: it has nothing to spare", g(has), g(want.safety)));
    }
    let keep = 3.0;
    let opts = LightenOptions { budget: time, keep, tets: 12_000, ..Default::default() };
    allowed.iter().for_each(|a| { key.num(a.stress); key.num(a.bend) });
    // Cut each way that leaves enough free, and the one kept whose holes take the most.
    let ways: Vec<Vec3> = match want.along {
        Some(a) => vec![a.normalized()],
        None => {
            let ways = [Vec3::X, Vec3::Y, Vec3::Z];
            let free = lighten::free_along(&problems, keep, &ways.map(p3));
            let most = free.iter().copied().fold(0.0, f64::max);
            let mut order: Vec<usize> = (0..3).filter(|&k| free[k] >= 0.35 * most).collect();
            order.sort_by(|&a, &b| free[b].total_cmp(&free[a]));
            order.into_iter().map(|k| ways[k]).collect()
        }
    };
    let mut best: Option<(f64, Vec3, Arc<Lightened>, Vec<Hole>)> = None;
    let mut why = String::new();
    for along in ways {
        let mut key = key;
        key.point(along);
        let opts = LightenOptions { along: Some(p3(along)), ..opts.clone() };
        let r = KEPT.get_or_failed(key, || lighten::lighten(&problems, &allowed, &opts).map(Arc::new).map_err(|e| said("What it can spare", part, e)), |r| r.is_ok());
        let result = match &*r {
            Ok(r) => r.clone(),
            Err(e) => {
                why = e.clone();
                continue;
            }
        };
        let holes = lighten::holes(&result, p3(along), 2.4, want.least, 16);
        // (Holes straight up as it prints need no support, so they win when it is close.)
        let score = holes.iter().map(|h| h.r * h.r).sum::<f64>() * through(pm, along) * if along.dot(up).abs() > 0.99 { 1.15 } else { 1.0 } + 1e-3 * (1.0 - result.kept);
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, along, result, holes));
        }
    }
    // (A way that ran out of time may be the one with room for holes: that is not "none fit".)
    if !why.is_empty() && best.as_ref().is_none_or(|b| b.3.is_empty()) {
        return Err(why);
    }
    let (_, along, result, holes) = best.ok_or(why)?;
    let lines = lines_of(pm, along, &holes);
    Ok(Spare { result, along, holes, wanted: want.safety, has, bends, lines })
}

/// How thick a part is along a way, over what can be seen of it from there.
fn through(pm: &PartModel, along: Vec3) -> f64 {
    let Some(((lo, hi), m)) = pm.body.as_ref().and_then(|b| b.bounds()).zip(pm.mass_props()) else { return 0.0 };
    let (d, a) = (hi - lo, v3(along.x.abs(), along.y.abs(), along.z.abs()));
    let box_ = d.x * d.y * d.z;
    if box_ > 0.0 { m.volume / box_ * d.dot(a) } else { 0.0 }
}

/// The lines that cut `holes` through a part.
pub(crate) fn lines_of(pm: &PartModel, along: Vec3, holes: &[Hole]) -> Vec<String> {
    let Some((lo, hi)) = pm.body.as_ref().and_then(|b| b.bounds()) else { return Vec::new() };
    let mut sizes: Vec<f64> = holes.iter().map(|h| h.r).collect();
    sizes.sort_by(|a, b| b.total_cmp(a));
    sizes.dedup();
    // From just outside the part, to just past its other side.
    let corners = (0..8).map(|i| v3(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }).dot(along));
    let (a, b) = corners.fold((f64::INFINITY, f64::NEG_INFINITY), |m, x| (m.0.min(x), m.1.max(x)));
    let t = |x: f64| ploceus_lang::units::trim((x * 10.0).round() / 10.0);
    let name = |k: usize| {
        let mut n = format!("lighten{}", if k == 0 { String::new() } else { (k + 1).to_string() });
        while pm.features.iter().any(|f| f.name == n) {
            n.push('b');
        }
        n
    };
    let way = crate::part::lean_name(along);
    sizes
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let at: Vec<String> = holes
                .iter()
                .filter(|h| h.r == *r)
                .map(|h| {
                    let p = vec(h.at);
                    let p = p + along * (a - 1.0 - p.dot(along));
                    format!("{{x: {}, y: {}, z: {}}}", t(p.x), t(p.y), t(p.z))
                })
                .collect();
            let at = if at.len() == 1 { at[0].clone() } else { format!("[{}]", at.join(", ")) };
            format!("{} = cut cylinder(d: {}, h: {}) at {at} along {way}", name(k), t(2.0 * r), t(b - a + 2.0))
        })
        .collect()
}

/// A part with the holes cut, built and solved again: what it weighs of what it did, its safety
/// and how much further it bends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tried {
    pub weighs: f64,
    pub safety: f64,
    pub bends: f64,
}

/// Where `lines` go to be the last of a part written in `src`, and what is written there.
pub fn at_end_of(src: &str, part: &str, lines: &[String]) -> Option<(usize, String)> {
    use ploceus_lang::ast::Item;
    let (file, _) = ploceus_lang::parser::parse(src);
    let span = file.items.iter().find_map(|it| if let Item::Part(p) = it { (p.name.name == part).then_some(p.span) } else { None })?;
    let whole = src.get(span.start as usize..span.end as usize)?;
    let close = whole.rfind('}')?;
    let inside = whole[..close].trim_end();
    let text: String = lines.iter().map(|l| format!("\n  {l}")).collect();
    // (A part on one line gets lines of its own from here on.)
    let end = if whole[inside.len()..close].contains('\n') { "" } else { "\n" };
    Some((span.start as usize + inside.len(), text + end))
}

/// Tries a part's holes on the design as it is written: see [`Tried`]. (In a check the build does
/// this itself.)
pub fn try_holes(src: &str, dir: Option<&std::path::Path>, model: &Model, part: &str, cases: &[String], s: &mut Spare) -> Res<Tried> {
    use ploceus_lang::ast::Item;
    let shop = Shop::of(model);
    let cases: Vec<&LoadCase> = cases.iter().map(|c| shop.case(c)).collect::<Res<_>>()?;
    // (Without its checks: they are not what is asked.)
    let mut bare = src.to_string();
    let mut checks: Vec<_> = ploceus_lang::parser::parse(src).0.items.iter().filter_map(|it| if let Item::Check { span, .. } | Item::Require { span, .. } = it { Some(*span) } else { None }).collect();
    checks.sort_by_key(|c| std::cmp::Reverse(c.start));
    for c in checks {
        bare.replace_range(c.start as usize..c.end as usize, "");
    }
    if at_end_of(&bare, part, &[]).is_none() {
        return Err(format!("`{part}` is not written out in this file, so the holes were not tried"));
    }
    shrunk_until_strong(&shop, part, &cases, s, |lines| {
        let (at, text) = at_end_of(&bare, part, lines).expect("it was there");
        let mut next = bare.clone();
        next.insert_str(at, &text);
        let mut m = crate::evaluate_in(&next, dir);
        let i = m.parts.iter().position(|p| p.name == part && p.body.is_some()).filter(|_| m.errors() == 0).ok_or("the part does not build with the holes")?;
        Ok((m.parts.swap_remove(i), m.loads))
    })
}

/// [`shrunk_until_strong`] while the design is being built.
pub(crate) fn proven(ev: &crate::Ev, file: &ploceus_lang::ast::File, model: &Model, part: &str, cases: &[&LoadCase], s: &mut Spare) -> Res<Tried> {
    use ploceus_lang::ast::Item;
    let whole = file.items.iter().find_map(|it| if let Item::Part(p) = it { (p.name.name == part).then_some(p) } else { None }).ok_or_else(|| format!("`{part}` is not written out in this file, so the holes were not tried"))?;
    let i = ev.parts.iter().position(|p| p.name == part).ok_or("it did not build")?;
    shrunk_until_strong(&Shop::building(ev, model), part, cases, s, |lines| {
        let text = format!("part {part} material PLA {{\n{}\n}}\n", lines.join("\n"));
        let (made, bad) = ploceus_lang::parser::parse(&text);
        let Some(Item::Part(extra)) = made.items.first().filter(|_| bad.is_empty()) else { return Err("the holes could not be written".into()) };
        let mut lighter = whole.clone();
        lighter.features.extend(extra.features.iter().cloned());
        let mut ev = ev.copy();
        let pm = ev.again(&lighter, i);
        if pm.body.is_none() || ev.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error) {
            return Err("the part does not build with the holes".into());
        }
        ev.parts[i] = pm;
        let (loads, _) = crate::loads::read(&ev, file);
        Ok((ev.parts.swap_remove(i), loads))
    })
}

/// Cuts the holes (`made` builds the part with those lines, and reads its loads) and works out the
/// strength of what is left; where that is less than asked for, makes them smaller and tries again
/// (three times).
fn shrunk_until_strong(shop: &Shop, part: &str, cases: &[&LoadCase], s: &mut Spare, made: impl Fn(&[String]) -> Res<(PartModel, Vec<LoadCase>)>) -> Res<Tried> {
    let was = shop.part(part)?;
    let before = was.mass_props().ok_or("it did not build")?.volume;
    let most = s.bends.clone();
    let mut far = Vec::new();
    for c in cases {
        far.push(as_is(was, c, &(shop.mat)(was)?.in_room(c.room.as_ref()))?.1);
    }
    let mut last = String::new();
    for _ in 0..4 {
        if s.holes.is_empty() {
            break;
        }
        let (pm, mut again) = made(&s.lines)?;
        let (mut safety, mut bends, mut over) = (f64::INFINITY, 0.0f64, 0.0f64);
        for ((was, far), most) in cases.iter().zip(&far).zip(&most) {
            let c = again.iter_mut().find(|c| c.name == was.name).ok_or("its loads are not there with the holes")?;
            // (A push by a set distance: the force it was found to take.)
            for (l, w) in c.loads.iter_mut().zip(&was.loads) {
                l.magnitude = w.magnitude;
            }
            let m = (shop.mat)(&pm)?.in_room(c.room.as_ref());
            let (a, b) = as_is(&pm, c, &m)?;
            safety = safety.min(a);
            bends = bends.max(b / far.max(1e-12));
            over = over.max(b / most.max(1e-12));
        }
        let weighs = pm.mass_props().map_or(1.0, |m| m.volume / before);
        if safety >= s.wanted && over <= 1.0 {
            return Ok(Tried { weighs, safety, bends });
        }
        last = if safety < s.wanted { format!("with them its safety factor is {}, under {}", g(safety), g(s.wanted)) } else { format!("with them it bends {}× as far", g(bends)) };
        // Smaller, most of all what is by far too much.
        let by = (safety / s.wanted).min(1.0 / over.max(1e-12)).clamp(0.5, 0.9).dpowf(0.7);
        for h in &mut s.holes {
            h.r = (2.0 * h.r * by).floor() / 2.0;
        }
        s.holes.retain(|h| h.r >= 1.5);
        s.lines = lines_of(was, s.along, &s.holes);
    }
    Err(if last.is_empty() { "no round hole of a useful size fits where it is not needed".into() } else { last })
}
