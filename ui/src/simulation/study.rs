//! The studies past strength and heat, for their pages: which one a page asks for (as a check
//! in the design asks it, or as fits the design), its result as colours on the parts, and what it
//! found in words, figures and places.
use super::answers::{self, Group, Spot, bend, figures, lower, times};
use super::field::{Field, Frames, Kind, Layer, MOST, Metric, Node, Peak, Warm, shut_in};
use super::panel::Stat;
use super::*;
use std::sync::Arc;
use ploceus_eval::Model;
use ploceus_eval::welds::{Kind as WeldKind, Weld};
use ploceus_eval::studies::{self, Ask, Course, Glued, ShakenBy, Shaking, Want, WarmedBy, Warming};

/// One study as its page asks for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub part: &'static str,
    pub case: String,
    pub fine: bool,
    pub ask: Ask,
}

/// What one found. The page and the view say the same from it.
#[derive(Default, Debug)]
pub struct Told {
    pub title: String,
    /// Something to do about it.
    pub bad: bool,
    pub stats: Vec<Stat>,
    pub spots: Vec<Spot>,
    /// What the list of places is of, and what its readings are.
    pub list: (&'static str, &'static str),
    /// The same for a second one, and where in `spots` it starts.
    pub more: Option<(&'static str, &'static str, usize)>,
    pub facts: Vec<(String, String)>,
    /// What the colours mean, and what to know about the result.
    pub notes: Vec<String>,
    /// How many times larger than it is the bending is drawn at first.
    pub larger: f32,
    /// Holes to cut: seen along, how deep the part is there, each hole; and the lines that cut them.
    pub holes: Vec<Hole>,
    pub lines: Vec<String>,
    /// How far it goes at each speed.
    pub sweep: Option<Sweep>,
}

/// How far a part goes at each speed it may be shaken at.
#[derive(Clone, Debug)]
pub struct Sweep {
    /// Hz and mm.
    pub points: Vec<(f32, f32)>,
    /// The speeds it was tried at, and the worst of them.
    pub tried: (f32, f32),
    pub worst: f32,
}

/// The two ends of a hole to cut, and its radius.
#[derive(Clone, Copy, Debug)]
pub struct Hole {
    pub ends: [Vec3; 2],
    pub r: f32,
}

fn at(p: [f64; 3]) -> Vec3 {
    Vec3::from_array(p.map(|x| x as f32))
}
fn vec(p: ploceus_geom::Vec3) -> Vec3 {
    Vec3::new(p.x as f32, p.y as f32, p.z as f32)
}

/// "45 s", "12 min", "2 h 5 min".
pub fn time(s: f64) -> String {
    if !s.is_finite() {
        "never".into()
    } else if s < 99.5 {
        format!("{} s", figures(s.round()))
    } else if s < 5970. {
        format!("{} min", figures((s / 60.).round()))
    } else {
        let m = (s / 60.).round() as i64;
        if m % 60 == 0 { format!("{} h", m / 60) } else { format!("{} h {} min", m / 60, m % 60) }
    }
}

/// How many times larger to draw a bend of `far` on something `size` long, for it to be seen.
fn larger(far: f64, size: f32) -> f32 {
    let k = 0.05 * size as f64 / far.max(1e-9);
    if k <= 1.5 {
        return 1.;
    }
    // A round number: 2, 5, 10, 20 …
    let ten = 10f64.powi(k.log10().floor() as i32);
    let round = [5., 2., 1.].into_iter().find(|r| r * ten <= k).unwrap_or(1.) * ten;
    round.min(1000.) as f32
}

// ---------------------------------------------------------------- what a page asks for

impl Group {
    /// Its page runs one of these.
    pub fn studied(self) -> bool {
        matches!(self, Group::Vibration | Group::HeatStress | Group::Flexing | Group::Together | Group::Welds | Group::Spare)
    }
}

/// Every one a page can show with the design as it is, with no check that asks for it.
pub fn offers(b: &Build, g: Group) -> Vec<Asked> {
    let Some(m) = b.analysis.as_deref() else { return Vec::new() };
    let own = |name: &str| b.part(name).filter(|p| !p.reference);
    // Each part in the first case that holds it, and where asked loads it too.
    let held = |loaded: bool| {
        let mut out: Vec<(&'static str, &Case)> = Vec::new();
        for c in &m.loads {
            for s in &c.supports {
                let Some(p) = own(&s.part) else { continue };
                let is = c.loads.iter().any(|l| l.part == p.name) || c.gravity.as_ref().is_some_and(|g| g.parts.iter().any(|x| x.0 == p.name));
                if (is || !loaded) && !out.iter().any(|x| x.0 == p.name) {
                    out.push((p.name, c));
                }
            }
        }
        out
    };
    let ask = |(part, c): (&'static str, &Case), ask: Ask| Asked { part, case: c.name.clone(), fine: false, ask };
    match g {
        Group::Vibration => held(false).into_iter().map(|x| ask(x, Ask::Rings(None))).collect(),
        Group::HeatStress => {
            let warmed = |part: &str| m.heat.iter().find(|h| h.parts.iter().any(|&i| m.parts.get(i).is_some_and(|p| p.name == part)));
            held(false).into_iter().filter_map(|x| Some(ask(x, Ask::Hot(WarmedBy::Case(warmed(x.0)?.case.clone()))))).collect()
        }
        // (A stiff part that hardly bends has nothing to show here that its strength does not.)
        Group::Flexing => {
            let bends = |part: &'static str, c: &Case| {
                let size = own(part).map_or(1., |p| (p.hi - p.lo).length() as f64);
                let far = b.strength.iter().filter(|s| s.part == part && s.case == c.name).find_map(|s| s.answer.as_ref()).map_or(0., |a| a.deflection);
                c.loads.iter().any(|l| l.part == part && l.moved.is_some()) || far > 0.05 * size || studies::stiffness(m, part).is_some_and(|e| e < 200.)
            };
            held(true).into_iter().filter(|x| bends(x.0, x.1)).map(|x| ask(x, Ask::Bends)).collect()
        }
        Group::Together => {
            let near = |p: &crate::real::Part, q: &crate::real::Part| p.lo.cmple(q.hi + 0.5).all() && q.lo.cmple(p.hi + 0.5).all();
            let mut out: Vec<Asked> = Vec::new();
            for c in m.loads.iter().filter(|c| !c.supports.is_empty()) {
                for l in &c.loads {
                    let Some(p) = own(&l.part) else { continue };
                    if b.parts.iter().any(|q| q.name != p.name && !q.reference && near(p, q)) && !out.iter().any(|a| a.case == c.name) {
                        out.push(ask((p.name, c), Ask::Holds { glued: Glued::None, tight: None, between: None }));
                    }
                }
            }
            out
        }
        Group::Welds => {
            let mut out: Vec<Asked> = Vec::new();
            for c in m.loads.iter().filter(|c| !c.supports.is_empty() && (!c.loads.is_empty() || c.gravity.is_some())) {
                // By the part most of them are on, then those left.
                let mut left: Vec<(&str, &str)> = m.welds.iter().map(|w| (w.names.0.as_str(), w.names.1.as_str())).collect();
                while let Some(&first) = left.first() {
                    let on = |p: &str| left.iter().filter(|w| w.0 == p || w.1 == p).count();
                    let most = left.iter().flat_map(|w| [w.0, w.1]).fold(first.0, |a, b| if on(b) > on(a) { b } else { a });
                    if let Some(p) = b.part(most) {
                        out.push(ask((p.name, c), Ask::Welds(None)));
                    }
                    left.retain(|w| w.0 != most && w.1 != most);
                }
            }
            out
        }
        Group::Spare => {
            // (Not of one known to be near its limit. A chunky part has no quick answer: it is the
            // likeliest to have some, and the study works its strength out itself.)
            let strong = |part: &str| b.strength.iter().filter(|s| s.part == part).all(|s| s.answer.as_ref().is_none_or(|a| a.safety >= 4.));
            let all = |part: &str| m.loads.iter().filter(|c| c.supports.iter().any(|s| s.part == part) && c.loads.iter().any(|l| l.part == part)).map(|c| c.name.clone()).collect::<Vec<_>>();
            let spares = |part| Ask::Spares { want: Want::default(), cases: all(part), holes: Vec::new(), lines: Vec::new(), tried: Err(String::new()) };
            held(true).into_iter().filter(|x| strong(x.0) && !all(x.0).is_empty()).map(|x| ask(x, spares(x.0))).collect()
        }
        _ => Vec::new(),
    }
}

/// What a page shows: as the check picked on it asks (`of`), the one that fails, or the first;
/// without any, the `pick`th that fits its part (`None`: any).
pub fn asked(b: &Build, a: &answers::Answer, part: Option<&str>, of: Option<usize>, pick: usize, longer: bool) -> Option<Asked> {
    let m = b.analysis.as_deref()?;
    let by = |i: usize| {
        let s = m.studied.iter().find(|s| s.check == b.checks[i].text)?;
        Some(Asked { part: b.part(&s.part)?.name, case: s.case.clone(), fine: s.fine, ask: s.ask.clone() })
    };
    let bad = a.checks.iter().copied().filter(|&i| b.checks[i].pass == Some(false));
    let found = of.filter(|i| a.checks.contains(i)).into_iter().chain(bad).chain(a.checks.iter().copied()).find_map(by);
    found.or_else(|| {
        let mut all: Vec<Asked> = offers(b, a.group).into_iter().filter(|x| part.is_none_or(|p| p == x.part)).collect();
        let i = pick.min(all.len().checked_sub(1)?);
        let mut one = all.swap_remove(i);
        one.fine = longer;
        Some(one)
    })
}

// ---------------------------------------------------------------- its colours

/// The surface of a solved mesh, each face cut at its midside nodes.
fn skin(mesh: &ploceus_eval::studies::QuadMesh, from: usize) -> (Vec<Node>, Vec<[u32; 3]>) {
    let nodes = mesh.nodes.iter().map(|p| Node { pos: at(*p), displacement: Vec3::ZERO, values: [0.; 2] }).collect();
    let mut triangles = Vec::with_capacity(4 * mesh.boundary.len());
    for f in &mesh.boundary {
        let [a, b, c, ab, bc, ca] = f.v.map(|i| i + from as u32);
        triangles.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
    }
    (nodes, triangles)
}

impl Field {
    fn of(kind: Kind, mesh: &ploceus_eval::studies::QuadMesh, fine: bool) -> Field {
        let (nodes, triangles) = skin(mesh, 0);
        let stats = format!("{} elements · {} nodes", mesh.tets.len(), nodes.len());
        Field { nodes, triangles, kind, fine, stats, ..Default::default() }
    }
    fn moves(&mut self, by: impl Iterator<Item = [f64; 3]>) {
        self.nodes.iter_mut().zip(by).for_each(|(n, d)| {
            n.displacement = at(d);
            n.values[1] = n.displacement.length();
        });
        self.gauge();
    }
    /// How far it moves at most, and where, on what is seen.
    fn gauge(&mut self) {
        let far = |i: usize| self.nodes[i].values[1];
        let on = || self.triangles.iter().flatten().map(|&i| i as usize);
        let top = on().max_by(|&a, &b| far(a).total_cmp(&far(b))).unwrap_or(0);
        let low = on().map(far).fold(f32::INFINITY, f32::min);
        self.range[1] = (low, far(top));
        self.peaks[1] = top;
    }
    /// Add what its colours can show, on a scale from `low` to its highest (or `high`).
    fn layer_of(&mut self, metric: Metric, values: Vec<f32>, low: f32, high: Option<f32>) {
        let top = self.triangles.iter().flatten().map(|&i| values[i as usize]).fold(low, f32::max);
        let places = self.find_places(4, |i| values[i]);
        self.layers.push(Layer { metric, range: (low, high.unwrap_or(top).max(low + 1e-6)), places, values, on: None });
    }
}

/// How much of its strength each place uses, %, from what it still takes.
fn percent(v: impl Iterator<Item = f64>) -> Vec<f32> {
    v.map(|x| (100. * x).min(MOST as f64) as f32).collect()
}

pub fn field(b: &Build, src: &str, dir: Option<&std::path::Path>, a: &Asked) -> Result<Field, String> {
    let m = b.analysis.as_deref().ok_or("No build")?;
    let mut f = match &a.ask {
        Ask::Rings(by) => rings(m, a, *by),
        Ask::Shakes(by) => shakes(b, m, a, by),
        Ask::Hot(by) => hot(b, m, a, by),
        Ask::Bends => bends(b, m, a),
        Ask::Holds { glued, tight, between } => holds(b, m, a, glued, *tight, between.as_deref()),
        Ask::Welds(cycles) => welds(b, m, a, *cycles),
        Ask::Spares { want, cases, holes, lines, tried } => spares(b, m, src, dir, a, want, cases, (holes, lines, tried)),
    }?;
    if f.triangles.is_empty() {
        return Err("There is no surface to show".into());
    }
    if let Some(t) = &f.told {
        f.notes = t.notes.clone();
    }
    Ok(f)
}

/// "1.2 kg", "350 g".
fn weight(kg: f64) -> String {
    if kg < 1. { format!("{} g", figures(1000. * kg)) } else { format!("{} kg", figures(kg)) }
}

fn hertz(x: f64) -> String {
    format!("{} Hz", figures(x))
}

/// The place on `part` at a point, in words ("the arm").
fn whereabouts(b: &Build, part: &str, p: Vec3) -> String {
    b.part(part).and_then(|q| answers::feature_at(q, p)).map_or_else(|| "it".into(), |n| format!("the {}", lower(&n)))
}

/// Outward from the surface at a node.
pub(super) fn normal(f: &Field, node: usize) -> Vec3 {
    let n = f.triangles.iter().filter(|t| t.contains(&(node as u32))).map(|t| {
        let [a, b, c] = t.map(|i| f.nodes[i as usize].pos);
        (b - a).cross(c - a)
    });
    n.sum::<Vec3>().normalize_or_zero()
}

/// How a part moves when it rings, in words: "Left to right", "Twisting".
fn way(f: &Field, shape: &[[f64; 3]]) -> String {
    const SLABS: usize = 12;
    let (lo, hi) = f.bounds();
    let size = hi - lo;
    let long = (0..3).max_by(|&i, &j| size[i].total_cmp(&size[j])).unwrap_or(2);
    let axis = Vec3::AXES[long];
    let slab = |p: Vec3| (((p[long] - lo[long]) / size[long].max(1e-6) * SLABS as f32) as usize).min(SLABS - 1);
    // (Turning is about the middle of what is there, not of the box round the part.)
    let mut mid = [(Vec3::ZERO, 0f32); SLABS];
    for n in &f.nodes {
        let m = &mut mid[slab(n.pos)];
        *m = (m.0 + n.pos, m.1 + 1.);
    }
    // Slab by slab along it: how much goes each way, and how much of that is turning about it.
    let (mut power, mut twist, mut each, mut net) = (0., 0., Vec3::ZERO, [Vec3::ZERO; SLABS]);
    let mut turn = [(0f32, 0f32); SLABS];
    for (n, d) in f.nodes.iter().zip(shape) {
        let k = slab(n.pos);
        let (d, r) = (at(*d), n.pos - mid[k].0 / mid[k].1);
        let round = axis.cross(r);
        power += d.length_squared();
        each += d * d;
        net[k] += d;
        turn[k].0 += d.dot(round);
        turn[k].1 += round.length_squared();
    }
    for (a, b) in turn {
        twist += if b > 0. { a * a / b } else { 0. };
    }
    if twist > 0.5 * power {
        return "Twisting".into();
    }
    let i = (0..3).max_by(|&i, &j| each[i].total_cmp(&each[j])).unwrap_or(0);
    if each[i] < 0.6 * power {
        return "Every way at once".into();
    }
    let name = ["Left to right", "Front to back", "Up and down"][i];
    // Parts of it that go opposite ways: an S, or more bends than that.
    let most = net.iter().map(|v| v[i].abs()).fold(0., f32::max);
    let mut signs: Vec<bool> = net.iter().filter(|v| v[i].abs() > 0.08 * most).map(|v| v[i] > 0.).collect();
    signs.dedup();
    match signs.len() {
        0 | 1 => name.into(),
        2 => format!("{name}, in an S"),
        _ => format!("{name}, in waves"),
    }
}

fn rings(m: &Model, a: &Asked, by: Option<f64>) -> Result<Field, String> {
    let v = studies::vibration(m, a.part, &a.case, by, a.fine)?;
    let r = &v.result;
    let first = r.modes.first().ok_or("No way it rings was found")?;
    let mut f = Field::of(Kind::Rings, &r.mesh, a.fine);
    let (lo, hi) = f.bounds();
    // Drawn as far as can be seen well; how far it really swings is up to what shakes it.
    let far = 0.07 * (hi - lo).length();
    let on: Vec<Vec<Vec3>> = r.modes.iter().map(|m| m.shape.iter().map(|d| at(*d) * far).collect()).collect();
    let values: Vec<Vec<f32>> = on.iter().map(|m| m.iter().map(|d| 100. * d.length() / far).collect()).collect();
    f.layer_of(Metric::Swing, values[0].clone(), 0., Some(100.));
    f.frames = Frames { at: (0..on.len()).map(|i| i as f32).collect(), values, moves: on, now: -1. };
    f.turn_to(0);
    f.gauge();
    let shaken = |own: f64| by.map(|hz| studies::shaken(hz, own, v.damping));
    let spots = r
        .modes
        .iter()
        .take(6)
        .map(|w| {
            // (Its colour: how much of the part goes along, or how hard what shakes it hits it.)
            let share = match shaken(w.hz) {
                Some(x) => ((x - 1.) / 6.).clamp(0., 1.),
                None => w.share.iter().copied().fold(0., f64::max),
            } as f32;
            Spot { name: way(&f, &w.shape), value: hertz(w.hz), share, at: at(w.peak.1), normal: normal(&f, w.peak.0), node: Some(w.peak.0), hides: vec![] }
        })
        .collect();
    let near = by.map(|hz| (hz, r.modes.iter().map(|w| w.hz).min_by(|x, y| (x / hz - 1.).abs().total_cmp(&(y / hz - 1.).abs())).unwrap_or(first.hz)));
    let mut t = Told { spots, list: ("Ways it rings", "Speed"), larger: 1., ..Default::default() };
    t.stats.push(Stat { label: "Rings slowest at".into(), value: first.hz as f32, unit: "Hz".into(), sub: format!("{} rpm", figures(60. * first.hz)), bad: false });
    match near {
        Some((hz, own)) => {
            let times_as = studies::shaken(hz, own, v.damping);
            t.bad = times_as > 3.;
            t.title = if t.bad { format!("Shakes hard at {}", hertz(hz)) } else { format!("Stays calm at {}", hertz(hz)) };
            t.stats.push(Stat { label: "Shaken".into(), value: times_as as f32, unit: "×".into(), sub: format!("At {} ({} rpm)", hertz(hz), figures(60. * hz)), bad: t.bad });
        }
        None => {
            t.title = format!("Rings at {}", hertz(first.hz));
            // (A quarter to each side of it.)
            let rpm = |k: f64| figures((60. * first.hz * k / 10.).round() * 10.);
            t.facts.push(("Keep motors out of".into(), format!("{}–{} rpm", rpm(0.75), rpm(1.25))));
        }
    }
    let on: Vec<String> = v.carried.iter().map(|c| weight(c.1)).collect();
    t.facts.push(("Its own weight".into(), weight(r.mass - v.carried.iter().map(|c| c.1).sum::<f64>())));
    if !on.is_empty() {
        t.facts.push(("Carries".into(), on.join(" + ")));
    }
    f.told = Some(Arc::new(t));
    Ok(f)
}

fn shakes(b: &Build, m: &Model, a: &Asked, by: &Shaking) -> Result<Field, String> {
    let r = studies::shaking(m, a.part, &a.case, by, a.fine)?;
    let mut f = Field::of(Kind::Shakes, &r.swing.mesh, a.fine);
    f.moves(r.swing.displacement.iter().map(|d| d.map(|x| x * r.peak)));
    let (s, _, tired) = r.safety();
    let used = percent(r.used.iter().map(|u| *u as f64));
    f.layer_of(Metric::Used, used, 0., Some((100. / s as f32).clamp(1., 100.)));
    f.layer_of(Metric::Stress, r.swing.von_mises.iter().map(|x| (x * r.peak) as f32).collect(), 0., Some(r.stress.0 as f32));
    let (lo, hi) = f.bounds();
    let mut spots = peaks(b, a.part, &f, Metric::Used);
    spots.truncate(4);
    let ride = matches!(by.by, ShakenBy::Ride(_));
    let far = r.far.0;
    let much = figures(s);
    let mut t = Told {
        title: match s {
            s if s < 1. => if tired { "Shakes itself apart in time".into() } else { "Breaks as it shakes".to_string() },
            s if s < 2. => format!("Takes the shaking, but with only a {} margin", times(s)),
            s => format!("Takes the shaking, with a {} margin", times(s)),
        },
        bad: s < 2.,
        spots,
        list: ("Works hardest", "Strength used"),
        larger: larger(f.range[1].1 as f64, (hi - lo).length()),
        ..Default::default()
    };
    t.stats.push(Stat { label: "Moves".into(), value: far as f32, unit: "mm".into(), sub: if ride { "Each way at its worst".into() } else { format!("Each way, at {}", hertz(r.hz)) }, bad: false });
    t.stats.push(Stat { label: if tired { "Fatigue factor" } else { "Safety factor" }.into(), value: much.parse().unwrap_or(s as f32), unit: "×".into(), sub: format!("{} MPa each way", figures(r.stress.0)), bad: t.bad });
    let (what, how) = match &by.by {
        ShakenBy::Distance(_, x) => ("Shaken by", format!("{} mm each way", figures(*x))),
        ShakenBy::Acceleration(_, x) => ("Shaken with", format!("{} g", figures(x / 9806.65))),
        ShakenBy::Loads(_) => ("Shaken by", "Its own loads".into()),
        ShakenBy::Ride(ride) => ("Shaken by", runs::pretty(&ride.name)),
    };
    t.facts.push((what.into(), how));
    if let Some(w) = r.along {
        let k = (0..3).max_by(|&i, &j| [w.x, w.y, w.z][i].abs().total_cmp(&[w.x, w.y, w.z][j].abs())).unwrap_or(0);
        t.facts.push((if by.along.is_some() { "Along" } else { "Worst along" }.into(), ["Left to right", "Front to back", "Up and down"][k].into()));
    }
    if let Some(near) = r.rings.iter().copied().min_by(|x, y| (x / r.hz - 1.).abs().total_cmp(&(y / r.hz - 1.).abs())) {
        t.facts.push(("Rings at".into(), hertz(near)));
    }
    if !r.carried.is_empty() {
        t.facts.push(("Carries".into(), r.carried.iter().map(|c| weight(c.1)).collect::<Vec<_>>().join(" + ")));
    }
    t.notes.extend(r.skipped.iter().map(|s| format!("Left out: {s}.")));
    if let ShakenBy::Distance(hz, _) | ShakenBy::Acceleration(hz, _) | ShakenBy::Loads(hz) = &by.by {
        t.sweep = Some(Sweep { points: r.curve.iter().map(|p| (p.0 as f32, p.1 as f32)).collect(), tried: (hz.0 as f32, hz.1 as f32), worst: r.hz as f32 }).filter(|s| s.points.len() > 2);
    }
    f.told = Some(Arc::new(t));
    Ok(f)
}

/// The spots of the places a layer peaks, named by the feature each is on.
fn peaks(b: &Build, part: &str, f: &Field, m: Metric) -> Vec<Spot> {
    answers::stressed(b.part(part), f, m)
}

fn hot(b: &Build, m: &Model, a: &Asked, by: &WarmedBy) -> Result<Field, String> {
    let warm = match by {
        WarmedBy::Even(t) => studies::Warm::Even(*t),
        WarmedBy::Case(c) => {
            let map = m.heat.iter().find(|h| h.case == *c).ok_or("The heat it is warmed by was not solved")?;
            let k = map.parts.iter().position(|&i| m.parts.get(i).is_some_and(|p| p.name == a.part)).ok_or("It is not in the heat solve")?;
            studies::Warm::Solved(map.result.clone(), k)
        }
    };
    let h = studies::heat_stress(m, a.part, &a.case, &warm, a.fine)?;
    let r = &h.result;
    let mut f = Field::of(Kind::Hot, &r.mesh, a.fine);
    f.moves(r.displacement.iter().copied());
    // (A spike at a sharp corner has no finite value: the scale ends at the weakest place off it.)
    let used = percent(h.safety.iter().map(|s| 1. / (*s as f64).max(1e-6)));
    f.layer_of(Metric::Used, used, 0., Some((100. / h.weakest.safety as f32).clamp(1., 100.)));
    f.layer_of(Metric::Stress, r.von_mises.iter().map(|x| *x as f32).collect(), 0., None);
    let cool = h.temps.iter().copied().fold(f32::INFINITY, f32::min);
    f.layer_of(Metric::Temperature, h.temps.clone(), cool.min(h.hottest as f32 - 0.5), None);
    let peak = r.max_von_mises_away_from_sharp_edges.unwrap_or(r.max_von_mises);
    let far = r.max_displacement.value;
    let s = h.weakest.safety;
    let (lo, hi) = f.bounds();
    let kept = h.keeps.iter().copied().fold(1f32, f32::min) as f64;
    let mut spots = peaks(b, a.part, &f, Metric::Used);
    spots.truncate(4);
    let warmth = if matches!(by, WarmedBy::Even(_)) { format!("All of it at {} °C", figures(h.hottest)) } else { format!("Up to {} °C", figures(h.hottest)) };
    let t = Told {
        title: match s {
            s if s < 1. => format!("Gives way at {} °C", figures(h.hottest)),
            s if s < 2. => format!("Holds at {} °C, but with only a {} margin", figures(h.hottest), times(s)),
            s => format!("Still strong at {} °C, with a {} margin", figures(h.hottest), times(s)),
        },
        bad: s < 2.,
        stats: vec![
            Stat { label: "Safety factor, hot".into(), value: s as f32, unit: "×".into(), sub: format!("{} of its strength left", if kept > 0.995 { "All".into() } else { format!("{}%", figures(100. * kept)) }), bad: s < 1. },
            Stat { label: "Bends".into(), value: far as f32, unit: "mm".into(), sub: warmth, bad: false },
        ],
        spots,
        list: ("Weakest when hot", "Strength used"),
        facts: vec![("Highest stress".into(), format!("{} MPa", figures(peak.value))), ("Weakest place takes".into(), format!("{} MPa at {} °C", figures(h.weakest.takes), figures(h.weakest.temp)))],
        larger: larger(far, (hi - lo).length()),
        ..Default::default()
    };
    f.told = Some(Arc::new(t));
    Ok(f)
}

fn bends(b: &Build, m: &Model, a: &Asked) -> Result<Field, String> {
    let r = studies::bending(m, a.part, &a.case, a.fine)?;
    let l = &r.result;
    let mut f = Field::of(Kind::Bends, &l.mesh, a.fine);
    f.moves(l.displacement.iter().copied());
    let (strain, worst) = (100. * r.stretched.0, vec(r.stretched.1));
    let values: Vec<Vec<f32>> = l.steps.iter().map(|s| s.stretched.iter().map(|x| 100. * *x as f32).collect()).collect();
    let last = values.last().cloned().ok_or("It did not bend")?;
    f.layer_of(Metric::Stretch, last, 0., Some(strain as f32));
    f.frames = Frames {
        at: l.steps.iter().map(|s| s.load as f32).collect(),
        values,
        moves: l.steps.iter().map(|s| s.displacement.iter().map(|d| at(*d)).collect()).collect(),
        now: f32::NAN,
    };
    let end = f.lasts();
    f.seek(end);
    // The place it is stretched most is the engine's own: off sharp edges and what pushes it.
    let near = |p: Vec3| f.triangles.iter().flatten().map(|&i| i as usize).min_by(|&x, &y| f.nodes[x].pos.distance_squared(p).total_cmp(&f.nodes[y].pos.distance_squared(p))).unwrap_or(0);
    let node = near(worst);
    let mut spots = vec![Spot { name: runs::pretty(whereabouts(b, a.part, worst).trim_start_matches("the ")), value: format!("{}%", figures(strain)), share: 1., at: f.nodes[node].pos, normal: normal(&f, node), node: Some(node), hides: vec![] }];
    let apart = 0.2 * { let (lo, hi) = f.bounds(); (hi - lo).length() };
    spots.extend(peaks(b, a.part, &f, Metric::Stretch).into_iter().filter(|s| s.at.distance(worst) > apart && s.share < 0.98).take(3));
    let (often, once) = (100. * r.takes.0, 100. * r.takes.1);
    let force: f64 = l.steps.last().map_or(0., |s| s.force.iter().sum());
    let far = l.max_displacement.value;
    let gave = l.reached < 0.999;
    let made = r.material.split(" (").next().unwrap_or(&r.material);
    let mut t = Told { spots, list: ("Stretched most", "Stretch"), larger: 1., ..Default::default() };
    (t.title, t.bad) = if gave {
        (format!("Gives way at {}% of its load", figures((100. * l.reached).round())), true)
    } else if strain > once {
        (format!("Bends too far for {made}"), true)
    } else if strain > often {
        ("Bends that far once, not many times".into(), true)
    } else {
        (format!("Bends {} mm and springs back", bend(far)), false)
    };
    if r.pushed.is_empty() {
        t.stats.push(Stat { label: "Moves".into(), value: far as f32, unit: "mm".into(), sub: format!("Under {}", answers::pushes(b, &a.case, a.part)), bad: gave });
    } else {
        t.stats.push(Stat { label: "Force it takes".into(), value: force as f32, unit: "N".into(), sub: format!("To push it {} mm", figures(r.pushed.iter().map(|p| p.1).fold(0., f64::max))), bad: gave });
    }
    t.stats.push(Stat { label: "Stretched".into(), value: strain as f32, unit: "%".into(), sub: format!("Takes {}% again and again", figures(often)), bad: strain > once });
    t.facts.push(("Safe every time".into(), format!("{}% stretch", figures(often))));
    t.facts.push(("Safe once".into(), format!("{}% stretch", figures(once))));
    t.notes.extend(r.skipped.iter().map(|s| format!("Left out: {s}.")));
    f.told = Some(Arc::new(t));
    Ok(f)
}

fn holds(b: &Build, m: &Model, a: &Asked, glued: &Glued, tight: Option<f64>, between: Option<&str>) -> Result<Field, String> {
    let t = studies::together(m, a.part, &a.case, glued, tight, a.fine)?;
    let r = &t.result;
    let name = |k: usize| m.parts[t.parts[k]].name.as_str();
    let mut f = Field { kind: Kind::Holds, fine: a.fine, ..Default::default() };
    let (mut used, mut stress) = (Vec::new(), Vec::new());
    let mut parts: Vec<(Warm, Peak, f64)> = Vec::new();
    for (k, body) in r.bodies.iter().enumerate() {
        let (from, first) = (f.nodes.len(), f.triangles.len());
        let (nodes, triangles) = skin(&body.mesh, from);
        f.nodes.extend(nodes);
        f.triangles.extend(triangles);
        f.nodes[from..].iter_mut().zip(&body.displacement).for_each(|(n, d)| {
            n.displacement = at(*d);
            n.values[1] = n.displacement.length();
        });
        let own = percent(t.used(m, k)?.into_iter().map(f64::from));
        let (safety, _, place, _) = &t.strength[k];
        let node = (from..f.nodes.len()).min_by(|&x, &y| f.nodes[x].pos.distance_squared(vec(*place)).total_cmp(&f.nodes[y].pos.distance_squared(vec(*place)))).unwrap_or(from);
        let Some(p) = b.part(name(k)) else { return Err(format!("{} is not on the model", name(k))) };
        let mean = own.iter().sum::<f32>() / own.len().max(1) as f32;
        used.extend(own);
        stress.extend(body.von_mises.iter().map(|x| *x as f32));
        let on = f.nodes[node].pos;
        let peak = Peak { node, at: on, value: (100. / safety).min(MOST as f64) as f32, normal: normal(&f, node) };
        parts.push((Warm { name: p.name, mean, hides: shut_in(b, p.name, on + peak.normal * 0.05), at: first..f.triangles.len() }, peak, *safety));
    }
    f.gauge();
    parts.sort_by(|x, y| x.2.total_cmp(&y.2));
    let top = parts.iter().map(|p| p.1.value).fold(1., f32::max).min(100.);
    let hardest = t.strength.iter().map(|s| s.1).fold(0., f64::max) as f32;
    let places: Vec<Peak> = parts.iter().map(|p| p.1).collect();
    f.layers = vec![
        Layer { metric: Metric::Used, values: used, range: (0., top), places: places.clone(), on: None },
        Layer { metric: Metric::Stress, values: stress, range: (0., hardest.max(1e-6)), places, on: None },
    ];
    let loose: Vec<&str> = r.loose.iter().map(|&k| name(k)).collect();
    let said = |v: f64| if v >= 0.0005 { format!("{} mm", bend(v)) } else { "Closed".into() };
    let mut spots: Vec<Spot> = parts.iter().take(4).map(|(w, p, _)| Spot { name: runs::pretty(w.name), value: Metric::Used.say(p.value as f64), share: p.value / top, at: p.at, normal: p.normal, node: Some(p.node), hides: w.hides.clone() }).collect();
    let more = spots.len();
    // The joints, the one asked about first, then the one that opens the most.
    let mut joints: Vec<_> = r.joints.iter().filter(|j| j.area.0 > 0. || j.area.1 > 0.).collect();
    let about = |j: &studies::JointResult| between.is_some_and(|o| [name(j.parts.0), name(j.parts.1)].contains(&o) && [name(j.parts.0), name(j.parts.1)].contains(&a.part));
    joints.sort_by(|x, y| about(y).cmp(&about(x)).then(y.opened.total_cmp(&x.opened)));
    let widest = joints.iter().map(|j| j.opened).fold(0., f64::max);
    for j in joints.iter().take(4) {
        let place = if j.opened > 0. { j.opened_at } else { j.hardest.1 };
        // (Between two faces: the smaller part is seen through.)
        let (p, q) = (b.part(name(j.parts.0)), b.part(name(j.parts.1)));
        let lid = [p, q].into_iter().flatten().min_by(|x, y| x.volume.total_cmp(&y.volume)).map(|p| p.name);
        let value = if r.loose.contains(&j.parts.0) || r.loose.contains(&j.parts.1) { "Comes apart".into() } else if j.glued { format!("{} MPa", figures(j.glue)) } else { said(j.opened) };
        spots.push(Spot { name: format!("{} on {}", runs::pretty(name(j.parts.1)), lower(&runs::pretty(name(j.parts.0)))), value, share: (j.opened / 0.2).clamp(0., 1.) as f32, at: at(place), normal: Vec3::ZERO, node: None, hides: lid.into_iter().collect() });
    }
    let (lo, hi) = f.bounds();
    let weakest = parts[0].2;
    let gap = joints.iter().filter(|j| !j.glued).map(|j| j.opened).fold(0., f64::max);
    let any_glue = joints.iter().any(|j| j.glued);
    let bad = !loose.is_empty() || weakest < 2. || gap > 0.2;
    let mut told = Told {
        title: if !loose.is_empty() {
            format!("The {} comes loose", loose.join(" and the ").replace('_', " "))
        } else if weakest < 1. {
            format!("The {} breaks", parts[0].0.name.replace('_', " "))
        } else if gap > 0.2 {
            format!("Holds, but a joint opens {} mm", bend(gap))
        } else {
            format!("Holds together with a {} margin", times(weakest))
        },
        bad,
        stats: vec![Stat { label: "Lowest safety factor".into(), value: if loose.is_empty() { weakest as f32 } else { 0. }, unit: "×".into(), sub: format!("In the {}", parts[0].0.name.replace('_', " ")), bad: weakest < 1. || !loose.is_empty() }],
        spots,
        list: ("Parts", "Strength used"),
        more: Some(("Joints", if any_glue && joints.iter().all(|j| j.glued) { "Pull on the glue" } else { "Opens" }, more)),
        larger: larger(f.range[1].1 as f64, (hi - lo).length()),
        ..Default::default()
    };
    told.stats.push(match any_glue && gap == 0. {
        true => Stat { label: "Pull on the glue".into(), value: joints.iter().map(|j| j.glue).fold(0., f64::max) as f32, unit: "MPa".into(), sub: "Compare with your glue".into(), bad: false },
        false => Stat { label: "Joints open".into(), value: widest as f32, unit: "mm".into(), sub: "At most, at an edge".into(), bad: false },
    });
    // Screws of a size into the same part, together.
    let mut screws: Vec<(String, usize, f64)> = Vec::new();
    for (s, bolt) in t.screws.iter().zip(&r.bolts) {
        let name = format!("{} into {}", s.2, lower(&runs::pretty(&m.parts[s.1].name)));
        match screws.iter_mut().find(|x| x.0 == name) {
            Some(x) => (x.1, x.2) = (x.1 + 1, x.2.max(bolt.tension)),
            None => screws.push((name, 1, bolt.tension)),
        }
    }
    told.facts.extend(screws.into_iter().take(5).map(|(name, n, pull)| (if n > 1 { format!("{n} × {name}") } else { name }, format!("{} N pull", figures(pull)))));
    if !t.screws.is_empty() {
        let snug = figures(t.screws.iter().map(|s| s.3).fold(0., f64::max));
        told.facts.push(("Tightened to".into(), if tight.is_none() { format!("{snug} N, assumed") } else { format!("{snug} N") }));
    }
    told.notes.extend(t.notes.iter().map(|n| format!("{}.", runs::pretty(&n.replace('`', "")))));
    f.stats = format!("{} parts · {} elements", r.bodies.len(), r.bodies.iter().map(|b| b.mesh.tets.len()).sum::<usize>());
    f.parts = parts.into_iter().map(|p| p.0).collect();
    f.told = Some(Arc::new(told));
    Ok(f)
}

/// What is drawn of a bead between two of its ends: across it at each, three points.
fn bead(w: &Weld, i: usize) -> [[Vec3; 3]; 2] {
    let b = &w.beads[i].0;
    let (up, out) = (at(b.up), at(b.out));
    [0, 1].map(|e| {
        let p = at(b.ends[e]);
        // Where it goes on round a corner, the two meet half way.
        let next = w.beads.iter().enumerate().filter(|(j, o)| *j != i && o.0.ends.iter().any(|q| at(*q).distance(p) < 0.05)).map(|x| at(x.1.0.out)).next();
        let out = next.map(|o| (out + o) / (1. + out.dot(o)).max(0.5)).unwrap_or(out);
        match w.kind {
            WeldKind::Fillet(_) => {
                let leg = (b.throat * std::f64::consts::SQRT_2) as f32;
                [p + up * leg, p + out * leg, p]
            }
            // Right through: the seam, a little proud of the faces beside it.
            WeldKind::Butt { .. } => {
                let wide = (0.4 * w.thick.0 as f32).clamp(1., 5.);
                [p + up * wide, p + out * (0.3 * wide), p - up * wide]
            }
        }
    })
}

fn welds(b: &Build, m: &Model, a: &Asked, cycles: Option<f64>) -> Result<Field, String> {
    let r = ploceus_eval::welds::welded(m, a.part, &a.case, cycles, a.fine)?;
    let t = &r.together;
    let mut f = Field { kind: Kind::Welds, fine: a.fine, ..Default::default() };
    let mut stress: Vec<f32> = Vec::new();
    let mut hardest = 0f64;
    for (k, body) in t.result.bodies.iter().enumerate() {
        let (from, first) = (f.nodes.len(), f.triangles.len());
        let (nodes, triangles) = skin(&body.mesh, from);
        f.nodes.extend(nodes);
        f.triangles.extend(triangles);
        f.nodes[from..].iter_mut().zip(&body.displacement).for_each(|(n, d)| n.displacement = at(*d));
        stress.extend(body.von_mises.iter().map(|x| *x as f32));
        hardest = hardest.max(body.max_von_mises_away_from_sharp_edges.unwrap_or(body.max_von_mises).value);
        let name = &m.parts[t.parts[k]].name;
        let p = b.part(name).ok_or_else(|| format!("{name} is not on the model"))?;
        f.parts.push(Warm { name: p.name, mean: f32::NAN, hides: vec![], at: first..f.triangles.len() });
    }
    // The beads, moving with what they are on.
    let solid = f.nodes.len();
    let mut used = vec![f32::NAN; solid];
    let near = |f: &Field, p: Vec3| (0..solid).min_by(|&x, &y| f.nodes[x].pos.distance_squared(p).total_cmp(&f.nodes[y].pos.distance_squared(p))).unwrap_or(0);
    let of = |u: &ploceus_eval::welds::Use| if cycles.is_some() { u.tires.map_or((f64::INFINITY, at([0.; 3]), false), |x| (x.0, vec(x.1), x.2)) } else { let x = u.least(); (x.0, vec(x.1), x.2) };
    let mut places: Vec<(Peak, usize)> = Vec::new();
    for (n, u) in r.welds.iter().enumerate() {
        let w = &m.welds[u.weld];
        let from = f.nodes.len();
        for i in 0..w.beads.len() {
            let [x, y] = bead(w, i);
            let k = f.nodes.len() as u32;
            let moved = w.beads[i].0.ends.map(|e| f.nodes[near(&f, at(e))].displacement);
            for (e, ps) in [x, y].into_iter().enumerate() {
                f.nodes.extend(ps.map(|pos| Node { pos, displacement: moved[e], values: [0.; 2] }));
                used.extend([(100. * u.used[i][e]).min(MOST); 3]);
            }
            let (a, b) = (k, k + 3);
            let mut faces = vec![[a, a + 1, b + 1], [a, b + 1, b], [a, a + 2, a + 1], [b, b + 1, b + 2]];
            if matches!(w.kind, WeldKind::Butt { .. }) {
                faces.extend([[a + 1, a + 2, b + 2], [a + 1, b + 2, b + 1]]);
            }
            f.triangles.extend(faces);
        }
        let (safety, spot, beside) = of(u);
        let on = |f: &Field, range: std::ops::Range<usize>| range.min_by(|&x, &y| f.nodes[x].pos.distance_squared(spot).total_cmp(&f.nodes[y].pos.distance_squared(spot))).unwrap_or(0);
        let node = if beside { on(&f, 0..solid) } else { on(&f, from..f.nodes.len()) };
        let normal = w.beads.iter().map(|x| &x.0).min_by(|x, y| at(x.at(0.5)).distance_squared(spot).total_cmp(&at(y.at(0.5)).distance_squared(spot))).map_or(Vec3::Z, |b| (at(b.up) * if matches!(w.kind, WeldKind::Fillet(_)) { 1. } else { 0. } + at(b.out)).normalize_or_zero());
        places.push((Peak { node, at: f.nodes[node].pos, value: (100. / safety).min(MOST as f64) as f32, normal }, n));
    }
    f.nodes.iter_mut().for_each(|n| n.values[1] = n.displacement.length());
    f.gauge();
    stress.resize(f.nodes.len(), f32::NAN);
    places.sort_by(|x, y| y.0.value.total_cmp(&x.0.value));
    let top = places.first().map_or(1., |p| p.0.value).clamp(1., 100.);
    f.layers = vec![
        Layer { metric: Metric::Used, values: used, range: (0., top), places: places.iter().map(|p| p.0).collect(), on: None },
        Layer { metric: Metric::Stress, values: stress, range: (0., (hardest as f32).max(1e-6)), places: places.iter().map(|p| p.0).collect(), on: None },
    ];
    let title = |w: &Weld| format!("{} to {}", runs::pretty(&w.names.0), lower(&runs::pretty(&w.names.1)));
    let spots: Vec<Spot> = places
        .iter()
        .take(6)
        .map(|(p, n)| {
            let w = &m.welds[r.welds[*n].weld];
            let mut hides = shut_in(b, "", p.at + p.normal * 0.5);
            hides.dedup();
            Spot { name: title(w), value: Metric::Used.say(p.value as f64), share: p.value / top, at: p.at, normal: p.normal, node: Some(p.node), hides }
        })
        .collect();
    let u = &r.welds[places.first().ok_or("It has no weld")?.1];
    let w = &m.welds[u.weld];
    let (s, _, beside) = of(u);
    let (lo, hi) = f.bounds();
    let mut told = Told {
        title: match (cycles, s) {
            (Some(n), s) if s < 1. => format!("A weld cracks before {} times", many(n)),
            (Some(n), s) => format!("The welds last {} times, with a {} margin", many(n), times(s)),
            (_, s) if s < 1. => if beside { format!("Gives way beside the {} weld", lower(&title(w))) } else { format!("The {} weld breaks", lower(&title(w))) },
            (_, s) if s < 1.5 => format!("The welds hold, but with only a {} margin", times(s)),
            (_, s) => format!("The welds hold with a {} margin", times(s)),
        },
        bad: s < if cycles.is_some() { 1. } else { 1.5 },
        spots,
        list: ("Welds", "Strength used"),
        larger: larger(f.range[1].1 as f64, (hi - lo).length()),
        ..Default::default()
    };
    let weakest = if beside { "In the metal beside the weld" } else { "Across the weld itself" };
    told.stats.push(Stat { label: if cycles.is_some() { "Fatigue factor" } else { "Safety factor" }.into(), value: figures(s).parse().unwrap_or(s as f32), unit: "×".into(), sub: weakest.into(), bad: told.bad });
    told.stats.push(Stat { label: "Stress".into(), value: u.stress.0 as f32, unit: "MPa".into(), sub: format!("Of {} the code allows", figures(u.stress.1)), bad: u.stress.0 > u.stress.1 });
    for (_, n) in places.iter().take(5) {
        let w = &m.welds[r.welds[*n].weld];
        let how = match w.kind {
            WeldKind::Fillet(l) => format!("{} mm fillet · {} mm", figures(l), figures(w.length.round())),
            WeldKind::Butt { checked } => format!("Butt · {} mm{}", figures(w.thick.0), if checked { ", checked" } else { "" }),
        };
        told.facts.push((title(w), how));
    }
    for c in r.welds.iter().flat_map(|u| &m.welds[u.weld].rule.care) {
        let c = format!("{}.", runs::pretty(c));
        if !told.notes.contains(&c) {
            told.notes.push(c);
        }
    }
    told.notes.extend(t.notes.iter().map(|n| format!("{}.", runs::pretty(&n.replace('`', "")))));
    f.stats = format!("{} parts · {} elements", t.result.bodies.len(), t.result.bodies.iter().map(|b| b.mesh.tets.len()).sum::<usize>());
    f.told = Some(Arc::new(told));
    Ok(f)
}

/// "50,000", "2 million".
fn many(n: f64) -> String {
    if n >= 1e6 { format!("{} million", figures(n / 1e6)) } else { figures(n) }
}

/// The surface where a value over a mesh's nodes is `cut`, and the part's own surface where it is
/// over that: what is left when the rest goes. Adds the nodes it needs.
fn cut_at(mesh: &ploceus_eval::studies::QuadMesh, f: &mut Field, values: &mut Vec<f32>, cut: f32) -> Vec<[u32; 3]> {
    let mut made: HashMap<(u32, u32), u32> = HashMap::new();
    let mut out = Vec::new();
    let mut between = |a: u32, b: u32, nodes: &mut Vec<Node>, values: &mut Vec<f32>| {
        *made.entry((a.min(b), a.max(b))).or_insert_with(|| {
            let (x, y) = (values[a as usize], values[b as usize]);
            let k = ((cut - x) / (y - x)).clamp(0., 1.);
            let pos = nodes[a as usize].pos.lerp(nodes[b as usize].pos, k);
            nodes.push(Node { pos, displacement: Vec3::ZERO, values: [0.; 2] });
            values.push(cut);
            nodes.len() as u32 - 1
        })
    };
    // The outside, clipped.
    for t in f.triangles.clone() {
        let mut ring: Vec<u32> = Vec::with_capacity(4);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (x, y) = (values[a as usize] >= cut, values[b as usize] >= cut);
            if x {
                ring.push(a);
            }
            if x != y {
                ring.push(between(a, b, &mut f.nodes, values));
            }
        }
        (2..ring.len()).for_each(|k| out.push([ring[0], ring[k - 1], ring[k]]));
    }
    // And what shows where it is cut, facing out of what is left.
    for e in &mesh.tets {
        let c: [u32; 4] = [e[0], e[1], e[2], e[3]];
        let (over, under): (Vec<u32>, Vec<u32>) = c.iter().partition(|&&i| values[i as usize] >= cut);
        if over.is_empty() || under.is_empty() {
            continue;
        }
        let ring: Vec<u32> = match (over.as_slice(), under.as_slice()) {
            ([a], u) => u.iter().map(|&u| between(*a, u, &mut f.nodes, values)).collect(),
            (o, [u]) => o.iter().map(|&o| between(o, *u, &mut f.nodes, values)).collect(),
            (o, u) => [(0, 0), (0, 1), (1, 1), (1, 0)].iter().map(|&(i, j)| between(o[i], u[j], &mut f.nodes, values)).collect(),
        };
        let mid = |s: &[u32], f: &Field| s.iter().map(|&i| f.nodes[i as usize].pos).sum::<Vec3>() / s.len() as f32;
        let way = mid(&under, f) - mid(&over, f);
        for k in 2..ring.len() {
            let t = [ring[0], ring[k - 1], ring[k]];
            let [a, b, c] = t.map(|i| f.nodes[i as usize].pos);
            out.push(if (b - a).cross(c - a).dot(way) >= 0. { t } else { [t[0], t[2], t[1]] });
        }
    }
    out
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn spares(b: &Build, m: &Model, src: &str, dir: Option<&std::path::Path>, a: &Asked, want: &Want, cases: &[String], done: (&Vec<studies::Hole>, &Vec<String>, &Result<studies::Tried, String>)) -> Result<Field, String> {
    let mut s = studies::spare(m, a.part, cases, want, a.fine)?;
    // (A check has tried its holes already; without one they are tried here.)
    let tried = match done.2 {
        Err(why) if why.is_empty() => studies::try_holes(src, dir, m, a.part, cases, &mut s),
        t => {
            (s.holes, s.lines) = (done.0.clone(), done.1.clone());
            t.clone()
        }
    };
    let r = &s.result;
    let mut f = Field::of(Kind::Spares, &r.mesh, a.fine);
    let mut needed: Vec<f32> = r.at_nodes.iter().map(|x| 100. * *x as f32).collect();
    let left = cut_at(&r.mesh, &mut f, &mut needed, 50.);
    f.layer_of(Metric::Spare, needed.iter().map(|x| 100. - x).collect(), 0., Some(100.));
    f.layers[0].places.clear();
    f.layers.push(Layer { metric: Metric::Left, values: needed, range: (50., 100.), places: Vec::new(), on: Some(left) });
    let p = b.part(a.part).ok_or("It is not on the model")?;
    let along = vec(s.along).normalize_or(Vec3::Z);
    // Each hole on the faces it goes through.
    let holes: Vec<Hole> = if tried.is_ok() {
        let far = (p.hi - p.lo).length();
        let ends = |h: &studies::Hole| {
            let mid = at(h.at);
            let first = |way: Vec3| {
                let from = mid - way * far;
                p.tris.iter().filter_map(|t| intersection(*t, from, way, None)).map(|x| x.0).min_by(f32::total_cmp).map_or(mid, |d| from + way * d)
            };
            Hole { ends: [first(along), first(-along)], r: h.r as f32 }
        };
        s.holes.iter().map(ends).collect()
    } else {
        Vec::new()
    };
    let spots = holes
        .iter()
        .take(8)
        .map(|h| {
            // (On the side seen from the front and the top.)
            let k = if along.dot(Vec3::new(0.5, -0.7, 0.5)) > 0. { 1 } else { 0 };
            let normal = if k == 1 { along } else { -along };
            Spot { name: format!("{} mm hole", figures(2. * h.r as f64)), value: format!("{} mm deep", figures(h.ends[0].distance(h.ends[1]) as f64)), share: 1., at: h.ends[k], normal, node: None, hides: vec![] }
        })
        .collect();
    let can = 100. * (1. - r.kept);
    let grams = b.part(a.part).and_then(crate::real::Part::grams);
    let mut t = Told { spots, list: ("Holes to cut", "Depth"), holes, larger: 1., ..Default::default() };
    t.title = match &tried {
        Ok(t) => format!("{}% lighter, still {} stronger than its load", figures((100. * (1. - t.weighs)).round()), times(t.safety)),
        Err(_) if can >= 10. => format!("{}% of it carries next to nothing", figures(can.round())),
        Err(_) => "Nothing much to take away".into(),
    };
    t.stats.push(Stat { label: "Not needed".into(), value: can.round() as f32, unit: "%".into(), sub: "Of its material".into(), bad: false });
    match &tried {
        Ok(x) => {
            let saves = grams.map(|g| format!("Saves {} g", figures(g * (1. - x.weighs)))).unwrap_or_else(|| "With the holes".into());
            t.stats.push(Stat { label: "The holes take".into(), value: (100. * (1. - x.weighs)) as f32, unit: "%".into(), sub: saves, bad: false });
            t.facts.push(("Safety factor".into(), if x.safety >= 1000. { times(x.safety) } else { format!("{} → {}", times(s.has).replace("over ", ""), times(x.safety)) }));
            t.facts.push(("Bends".into(), format!("{} as far", times(x.bends))));
            t.lines = s.lines.clone();
        }
        Err(why) => {
            t.stats.push(Stat { label: "Safety factor now".into(), value: s.has as f32, unit: "×".into(), sub: format!("Keeps at least {}", times(s.wanted)), bad: false });
            t.notes.push(runs::pretty(&why.replace('`', "")));
        }
    }
    f.told = Some(Arc::new(t));
    Ok(f)
}

// ---------------------------------------------------------------- heat over time

/// How the parts of a heat solve warm up or cool down.
pub fn over_time(f: &Field, map: &ploceus_eval::physics::HeatMap, w: &Warming, course: Course, part: &str) -> Told {
    let cools = course == Course::Cools;
    let last = w.times.len() - 1;
    let of = |name: &str| w.steady.parts.iter().position(|p| p.name == name);
    // Nine tenths of the way to where it ends.
    let most = |k: usize| {
        let (a, z) = (w.max(k, 0), w.max(k, last));
        if (z - a).abs() < 0.5 { None } else { w.when(k, a + 0.9 * (z - a), cools) }
    };
    let (lo, hi) = f.scale(Metric::Temperature);
    let spots: Vec<Spot> = f
        .places()
        .iter()
        .zip(&f.parts)
        .filter(|(_, x)| part.is_empty() || x.name == part)
        .take(4)
        .filter_map(|(p, of_)| {
            let k = of(of_.name)?;
            let value = most(k).map_or("No change".into(), time);
            let top = w.max(k, if cools { 0 } else { last }) as f32;
            Some(Spot { name: runs::pretty(of_.name), value, share: (top - lo) / (hi - lo), at: p.at, normal: p.normal, node: None, hides: of_.hides.clone() })
        })
        .collect();
    // (About the part asked for, else the hottest.)
    let main = f.parts.iter().find(|p| p.name == part).or(f.parts.first());
    let first = main.and_then(|p| of(p.name)).unwrap_or(0);
    let (from, to) = (w.max(first, 0), w.max(first, last));
    let near = most(first);
    let name = main.map_or("part".into(), |p| p.name.replace('_', " "));
    let whole = near.map_or("–".into(), time);
    let t = Told {
        title: match (cools, near) {
            (_, None) => "Its temperature hardly changes".into(),
            (false, Some(_)) => format!("The {name} is nearly as hot as it gets after {whole}"),
            (true, Some(_)) => format!("The {name} is nearly cool after {whole}"),
        },
        stats: vec![
            Stat { label: if cools { "Starts at".into() } else { "Ends at".into() }, value: if cools { from } else { to } as f32, unit: "°C".into(), sub: if w.settled || cools { format!("The {name}") } else { "Still rising".into() }, bad: false },
            Stat { label: if cools { "Cools to".into() } else { "Starts at".into() }, value: if cools { to } else { from } as f32, unit: "°C".into(), sub: format!("The air is at {} °C", figures(map.ambient)), bad: false },
        ],
        spots,
        list: (if cools { "Time to cool down" } else { "Time to warm up" }, "90% of the way"),
        larger: 1.,
        ..Default::default()
    };
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page's study, run as the app runs it.
    fn shown(src: &str, g: Group, check: Option<usize>) -> (Build, Field) {
        let b = crate::real::build(src, std::path::Path::new("design.weave"));
        let reads: Vec<_> = b.checks.iter().map(|c| super::super::read(c, &b)).collect();
        let s = answers::summary(&b, &reads);
        let a = asked(&b, s.get(g).expect("the page is offered"), None, check, 0, true).expect("something to study");
        let f = field(&b, src, None, &a).unwrap_or_else(|e| panic!("{g:?}: {e}"));
        (b, f)
    }
    /// What every page needs: colours over a range, a headline, figures and marked places.
    fn whole(f: &Field, m: Metric) -> Arc<Told> {
        let t = f.told.clone().expect("words");
        assert!(!t.title.is_empty() && !t.stats.is_empty() && !t.spots.is_empty(), "{t:?}");
        assert!(t.stats.iter().all(|s| s.value.is_finite()), "{:?}", t.stats);
        let (lo, hi) = f.scale(m);
        assert!(hi > lo, "{m:?} runs {lo}..{hi}");
        assert!(f.metrics().contains(&m), "{:?}", f.metrics());
        // (Prose is for the agent: what is left to read is short.)
        assert!(t.facts.iter().all(|(k, v)| k.len() < 30 && v.len() < 30), "{:?}", t.facts);
        t
    }
    const POST: &str = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart post {\n  base = box(40, 20, h: 5)\n  arm = add box(5, 14, h: 50) on base.top at {x: -12}\n}\nfixed post.base.bottom\n";

    #[test]
    fn vibration_shows_each_way_it_rings() {
        let (_, mut f) = shown(&format!("{POST}load 30 g on post.arm.top\n"), Group::Vibration, None);
        let t = whole(&f, Metric::Swing);
        assert_eq!(t.spots[0].name, "Left to right", "its thin way first: {:?}", t.spots.iter().map(|s| &s.name).collect::<Vec<_>>());
        assert!(t.spots.iter().any(|s| s.name == "Front to back"));
        assert_eq!(t.facts[1], ("Its own weight".into(), t.facts[1].1.clone()));
        assert_eq!(t.facts[2], ("Carries".into(), "30 g".into()));
        let way = |f: &Field| f.move_of(t.spots[0].node.unwrap());
        let first = way(&f);
        f.turn_to(1);
        assert!(first.x.abs() > 4. * first.y.abs() && way(&f).y.abs() > 4. * way(&f).x.abs(), "{first} then {}", way(&f));
    }

    #[test]
    fn a_shaken_part_shows_what_it_uses_and_how_far_it_goes() {
        let check = |c: &str| shown(&format!("{POST}load 30 g on post.arm.top\ncheck {c}\n"), Group::Vibration, None).1;
        let f = check("shake_safety(post, at: 1500 rpm, by: 0.2 mm) >= 2");
        let t = whole(&f, Metric::Used);
        let s = t.sweep.as_ref().expect("a curve of its speeds");
        assert!(s.tried.0 < 25. && s.tried.1 > 25. && s.points.iter().any(|p| p.0 < s.tried.0) && s.points.iter().any(|p| p.0 > s.tried.1), "{:?}", s.tried);
        assert!(f.kind.swings() && f.metrics().contains(&Metric::Displacement) && f.metrics().contains(&Metric::Stress));
        assert!(t.stats[0].value > 0.03 && t.larger >= 1., "{:?}", t.stats);
        // A ride is of all speeds: no curve, and what it shows is three times its mean.
        let f = check("shake_distance(post, by: air_ride) <= 9 mm");
        let t = whole(&f, Metric::Used);
        assert!(t.sweep.is_none() && (f.range[1].1 / t.stats[0].value - 1.).abs() < 0.3, "{} and {:?}", f.range[1].1, t.stats);
    }

    #[test]
    fn a_part_that_flexes_moves_as_it_is_pushed() {
        let (_, mut f) = shown(&format!("{POST}load 5 mm on post.arm.top toward -x\ncheck flex(post) <= 9 mm\n"), Group::Flexing, None);
        let t = whole(&f, Metric::Stretch);
        assert!(t.stats[0].label == "Force it takes" && t.stats[0].value > 1., "{:?}", t.stats);
        let far = |f: &Field| f.move_of(f.peaks[1]).length();
        f.seek(0.);
        assert!(far(&f) < 1e-3);
        f.seek(f.lasts() / 2.);
        let half = far(&f);
        f.seek(f.lasts());
        assert!(half > 1.5 && half < 3.5 && far(&f) > 4.5, "{half} then {}", far(&f));
    }

    #[test]
    fn welds_show_each_bead_on_the_parts_it_joins() {
        let src = "design d \"d\"\npart base material S235 { plate = box(120, 80, h: 10) }\npart rib material S235 { r = box(60, 10, h: 80) at {x: 0, y: 0, z: 10} }\npart lug material S235 { l = box(20, 30, h: 20) at {x: 48, y: 0, z: 10} }\nweld rib to base fillet 5 mm\nweld lug to base fillet 4 mm\nfixed base.plate.bottom\nload 1500 N on rib.r.top toward +y\n";
        let (_, f) = shown(src, Group::Welds, None);
        let t = whole(&f, Metric::Used);
        assert_eq!((t.spots.len(), t.spots[0].name.as_str(), t.facts[0].1.as_str()), (2, "Rib to base", "5 mm fillet · 140 mm"));
        assert!((t.stats[0].value - 4.74).abs() < 0.1, "{:?}", t.stats);
        // The beads have colours, and stand out of the corner; the parts are plain.
        let own: Vec<usize> = (0..f.nodes.len()).filter(|&i| !f.layers[0].values[i].is_nan()).collect();
        assert!(own.len() > 100 && own.len() < f.nodes.len());
        assert!(own.iter().any(|&i| f.nodes[i].pos.distance(Vec3::new(0., 10., 10.)) < 6.) && own.iter().all(|&i| f.nodes[i].pos.z > 9.9 && f.nodes[i].pos.z < 15.1));
        // Asked how long it lasts, it says that.
        let (_, f) = shown(&format!("{src}check weld_fatigue(rib, cycles: 1000000) >= 1\n"), Group::Welds, Some(0));
        let t = whole(&f, Metric::Used);
        assert!(t.bad && t.stats[0].label == "Fatigue factor" && t.title == "A weld cracks before 1 million times", "{t:?}");
    }

    #[test]
    fn spare_material_is_offered_as_holes_to_cut() {
        let src = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart b { p = box(60, 14, h: 60) }\nfixed b.p.side(-x)\nload 40 N on b.p.side(+x) toward -z\n";
        let (_, f) = shown(src, Group::Spare, None);
        let t = whole(&f, Metric::Spare);
        assert!(!t.holes.is_empty() && t.holes.len() == t.lines.concat().matches("{x:").count(), "{t:?}");
        assert!(f.metrics().contains(&Metric::Left));
        // What the button writes builds.
        let (at, text) = studies::at_end_of(src, "b", &t.lines).unwrap();
        let mut cut = src.to_string();
        cut.insert_str(at, &text);
        let b = crate::real::build(&cut, std::path::Path::new("design.weave"));
        assert!(!b.parts.is_empty() && !b.diags.iter().any(|d| d.error), "{cut}");
    }

    #[test]
    fn heat_bends_what_is_held_and_parts_hold_together() {
        let hot = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart plate { p = box(80, 50, h: 5) }\npart chip reference material aluminium { c = box(20, 20, h: 5) at {x: 0, y: 0, z: 5} }\nfixed plate.p.side(-x), plate.p.side(+x)\nheat 1 W in chip\nambient 25 degC\n";
        let (b, f) = shown(hot, Group::HeatStress, None);
        let t = whole(&f, Metric::Used);
        assert!(t.stats[0].label == "Safety factor, hot", "{:?}", t.stats);
        // The same heat, over time.
        let map = &b.analysis.as_ref().unwrap().heat[0];
        let mut warm = Field::heat(&b, map).unwrap();
        let w = studies::warming(map, Course::Warms).unwrap();
        warm.follow(map, &w);
        let t = over_time(&warm, map, &w, Course::Warms, "");
        assert!(t.stats[0].value > t.stats[1].value + 10., "it warms: {:?}", t.stats);
        assert!(t.notes.is_empty(), "{:?}", t.notes);

        let two = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart base { b = box(40, 20, h: 6) }\npart arm { a = box(60, 20, h: 5) at {x: 10, y: 0, z: 6} }\nfixed base.b.bottom\nload 5 N on arm.a.side(+x) toward -z\ncheck joint_gap(arm, base, glued: true) <= 0.1 mm\n";
        let (_, f) = shown(two, Group::Together, Some(0));
        let t = whole(&f, Metric::Used);
        assert_eq!(f.parts.len(), 2);
        assert_eq!(t.list.0, "Parts");
    }
}
