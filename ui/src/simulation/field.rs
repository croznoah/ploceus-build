//! What a simulation found, as colours on the surface: of a stress solve, each boundary face of its
//! quadratic tetrahedra cut at its midside nodes; of a heat solve, the parts' own faces cut fine
//! enough to show its cells. Drawn and probed from the same triangles.
use super::*;
use crate::viewer::FieldSurface;
use std::sync::{Arc, mpsc};

/// What a saved run keeps at each place.
pub const METRICS: [(&str, &str); 2] = [("Von Mises stress", "MPa"), ("Deflection", "mm")];

/// What the colours stand for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Metric {
    #[default]
    Stress,
    Displacement,
    /// How much of what the material takes, load after load, is used.
    Wear,
    Temperature,
    /// How far each place swings as it rings, of the place that swings most.
    Swing,
    /// How much of the material's strength (as warm as it is there) is used.
    Used,
    /// How far the material is stretched.
    Stretch,
    /// How little of what is there the loads need.
    Spare,
}
impl Metric {
    pub fn name(self) -> &'static str {
        match self {
            Metric::Stress => "Stress",
            Metric::Displacement => "Deflection",
            Metric::Wear => "Fatigue limit used",
            Metric::Temperature => "Temperature",
            Metric::Swing => "Movement",
            Metric::Used => "Strength used",
            Metric::Stretch => "Stretch",
            Metric::Spare => "Not needed",
        }
    }
    pub fn unit(self) -> &'static str {
        match self {
            Metric::Stress => "MPa",
            Metric::Displacement => "mm",
            Metric::Wear | Metric::Swing | Metric::Used | Metric::Stretch | Metric::Spare => "%",
            Metric::Temperature => "°C",
        }
    }
    /// "41.2 °C", "87%".
    pub fn say(self, v: f64) -> String {
        match self {
            Metric::Wear if v >= MOST as f64 => "Breaks at once".into(),
            Metric::Used if v >= MOST as f64 => "Over 1,000%".into(),
            _ if self.unit() == "%" && v.abs() < 0.01 => "0%".into(),
            _ if self.unit() == "%" => format!("{}%", answers::figures(v)),
            Metric::Displacement => format!("{} mm", answers::bend(v)),
            _ => format!("{} {}", answers::figures(v), self.unit()),
        }
    }
    /// Which of a node's own values it is, where no [`Layer`] has it.
    fn slot(self) -> usize {
        (self == Metric::Displacement) as usize
    }
}
/// The most of its limit a spot is said to use, %: past it the first load breaks it.
pub const MOST: f32 = 1000.;

/// How long a check asks a part to last, and under which load.
#[derive(Clone, Debug, PartialEq)]
pub struct Lasting {
    pub part: &'static str,
    pub case: String,
    pub cycles: f64,
    pub reversed: bool,
    /// What the check says it uses of its limit, %.
    pub says: f64,
    /// Where that is.
    pub at: Option<Vec3>,
}
pub fn palette(x: f32) -> Color32 {
    let f = x.clamp(0., 1.) * (STOPS.len() - 1) as f32;
    let i = (f as usize).min(STOPS.len() - 2);
    lerp_color(hex(STOPS[i]), hex(STOPS[i + 1]), f - i as f32)
}
/// Evenly spaced, low to high.
pub const STOPS: [u32; 7] = [0x4b46cf, 0x2f7bf2, 0x19c1dd, 0x2ccf96, 0xf4de4c, 0xf58733, 0xe4243f];

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Node {
    pub pos: Vec3,
    pub displacement: Vec3,
    pub values: [f32; 2],
}

/// How a solve went.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Solver {
    pub tets: usize,
    pub seconds: f64,
    /// The refinement settled: the error it aims for was reached.
    pub converged: bool,
}

/// What was solved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Strength in one load case. Kept on disk; the others are quick to ask for again.
    #[default]
    Stress,
    Heat,
    /// Heat, from when it goes on or off.
    Warming,
    Rings,
    /// As it is shaken: out one way and back past where it rests.
    Shakes,
    Hot,
    Bends,
    Holds,
    /// The beads between parts, on the parts as they bend.
    Welds,
    Spares,
}
impl Kind {
    /// It goes from one state to another, which the view plays.
    pub fn runs(self) -> bool {
        matches!(self, Kind::Warming | Kind::Bends)
    }
    /// Its controls stay out: without them there is little to see.
    pub fn plays(self) -> bool {
        self.runs() || self.swings()
    }
    /// It goes both ways from where it rests, over and over.
    pub fn swings(self) -> bool {
        matches!(self, Kind::Rings | Kind::Shakes)
    }
}

/// One thing a study shows, for every node, with its own scale.
pub(super) struct Layer {
    pub metric: Metric,
    pub values: Vec<f32>,
    pub range: (f32, f32),
    pub places: Vec<Peak>,
    /// Drawn on these in place of the part's own surface.
    pub on: Option<Vec<[u32; 3]>>,
}

/// The states a study goes through (or, of one that rings, its ways to): the first layer's values
/// and where every node has moved to, at each.
#[derive(Default)]
pub(super) struct Frames {
    /// When each is: seconds, or how much of the load is on.
    pub at: Vec<f32>,
    pub values: Vec<Vec<f32>>,
    pub moves: Vec<Vec<Vec3>>,
    /// The one shown, as `at`.
    pub now: f32,
}

/// A place where what the colours show peaks, away from the higher ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    pub node: usize,
    pub at: Vec3,
    pub value: f32,
    /// Outward from the surface there.
    pub normal: Vec3,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Field {
    pub(super) nodes: Vec<Node>,
    pub(super) triangles: Vec<[u32; 3]>,
    #[serde(skip)]
    pub(super) surfaces: Vec<(Metric, FieldSurface)>,
    pub range: [(f32, f32); 2],
    pub(super) peaks: [usize; 2],
    pub forces: Vec<(String, [f64; 3])>,
    pub notes: Vec<String>,
    pub stats: String,
    /// None in a run saved before this was kept.
    #[serde(default)]
    pub(super) solver: Option<Solver>,
    #[serde(skip)]
    pub(super) places: std::sync::OnceLock<Vec<Peak>>,
    /// How strong the material is the way each node is most stressed, of the most it is.
    #[serde(default)]
    pub(super) holds: Vec<f32>,
    /// The stress each node counts with where the load comes and goes, MPa.
    pub(super) tires: Vec<f32>,
    /// The nodes right at sharp edges, as the build tells them: a solve has no finite stress there. Empty: not told.
    #[serde(default)]
    pub(super) spikes: Vec<bool>,
    #[serde(skip)]
    pub(super) wear: Option<Wear>,
    #[serde(skip)]
    pub(super) judged: Option<Judged>,
    #[serde(skip)]
    pub(super) held: Option<(usize, Vec<usize>)>,
    /// The parts a heat solve is of, the hottest first, as its places are (empty: a stress solve
    /// of one part).
    #[serde(skip)]
    pub parts: Vec<Warm>,
    /// Those left out of the colours, to be seen through.
    #[serde(skip)]
    pub(super) veil: Vec<&'static str>,
    #[serde(skip)]
    pub kind: Kind,
    #[serde(skip)]
    pub(super) layers: Vec<Layer>,
    #[serde(skip)]
    pub(super) frames: Frames,
    /// What is taken away of it in the view.
    #[serde(skip)]
    pub(super) going: Option<super::spare::Going>,
    /// What a study found, in words.
    #[serde(skip)]
    pub told: Option<Arc<super::study::Told>>,
}

/// A piece of a sharp inside edge: its ends, and the two faces that meet there with the way each
/// one looks.
pub(super) struct Inside {
    pub ends: [Vec3; 2],
    pub faces: [u32; 2],
    pub normals: [Vec3; 2],
}

/// Where two faces of a part meet at an inside angle, by more than 25 degrees.
pub(super) fn inside_edges(part: &crate::real::Part) -> Vec<Inside> {
    let bits = |p: Vec3| p.to_array().map(|x| (x + 0.).to_bits());
    let mut by: HashMap<_, Vec<(usize, usize)>> = HashMap::new();
    for (i, t) in part.tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (bits(t[k]), bits(t[(k + 1) % 3]));
            by.entry((a.min(b), a.max(b))).or_default().push((i, k));
        }
    }
    let inside = |v: &Vec<(usize, usize)>| {
        let &[(i, k), (j, l)] = &v[..] else { return None };
        if part.tri_face[i] == part.tri_face[j] {
            return None;
        }
        let (t, u) = (part.tris[i], part.tris[j]);
        let (a, b) = (t[k], t[(k + 1) % 3]);
        // (By the faces' own slopes there: a round is smooth however few facets it has.)
        let m = if u[l] == a { l } else { (l + 1) % 3 };
        let turn = part.normals[i][k].dot(part.normals[j][m]);
        let [flat, other] = [t, u].map(|t| (t[1] - t[0]).cross(t[2] - t[0]));
        (turn < 25f32.to_radians().cos() && flat.dot(u[(l + 2) % 3] - a) > 0.).then(|| Inside { ends: [a, b], faces: [part.tri_face[i], part.tri_face[j]], normals: [flat, other].map(Vec3::normalize_or_zero) })
    };
    by.values().filter_map(inside).collect()
}

/// A part in a heat solve.
#[derive(Clone, Debug)]
pub struct Warm {
    /// As the build names it.
    pub name: &'static str,
    pub mean: f32,
    /// The parts of the design its hottest place is shut in by.
    pub hides: Vec<&'static str>,
    /// Its triangles.
    pub(super) at: std::ops::Range<usize>,
}

/// What the build judges a part's strength by in one load: its highest stress off sharp inside
/// edges, where a solve climbs as its mesh gets finer.
pub(super) struct Judged {
    stress: f32,
    at: Vec3,
    places: Vec<Peak>,
}

/// How much of its limit each node uses for one [`Lasting`], %.
pub(super) struct Wear {
    of: Lasting,
    used: Vec<f32>,
    places: Vec<Peak>,
}

impl Field {
    /// How the solve went: as kept with it, or what an older run's words say.
    pub fn solver(&self) -> Solver {
        self.solver.unwrap_or_else(|| {
            let seconds = self.notes.iter().find(|n| n.contains(" iterations · ")).and_then(|n| n.rsplit(" · ").next()?.strip_suffix(" s")?.parse().ok());
            Solver {
                tets: self.stats.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or_default(),
                seconds: seconds.unwrap_or_default(),
                converged: !self.notes.iter().any(|n| n.starts_with("Refinement incomplete")),
            }
        })
    }

    /// The places most stressed, the worst first: each the highest around it, and well away
    /// from the ones before it.
    pub fn places(&self) -> &[Peak] {
        self.places.get_or_init(|| self.find_places(4, |i| self.nodes[i].values[0]))
    }

    /// The places the colours of `m` peak.
    pub fn places_of(&self, m: Metric) -> &[Peak] {
        if let Some(l) = self.layer(m) {
            return &l.places;
        }
        match (m, &self.wear) {
            (Metric::Wear, Some(w)) => &w.places,
            (Metric::Wear, None) => &[],
            (Metric::Stress, _) if let Some(j) = &self.judged => &j.places,
            _ => self.places(),
        }
    }

    fn layer(&self, m: Metric) -> Option<&Layer> {
        self.layers.iter().find(|l| l.metric == m)
    }

    /// What its colours can show.
    pub fn metrics(&self) -> Vec<Metric> {
        let mut all: Vec<Metric> = self.layers.iter().map(|l| l.metric).collect();
        match self.kind {
            Kind::Stress => all.push(Metric::Stress),
            Kind::Heat => all.push(Metric::Temperature),
            _ => {}
        }
        if matches!(self.kind, Kind::Stress | Kind::Hot | Kind::Bends | Kind::Holds | Kind::Welds | Kind::Shakes) {
            all.push(Metric::Displacement);
        }
        all
    }

    /// Show the state at `at` (seconds, a share of the load), between the ones worked out.
    pub fn seek(&mut self, at: f32) {
        let f = &mut self.frames;
        if f.at.is_empty() || f.now == at {
            return;
        }
        f.now = at;
        let b = f.at.partition_point(|&x| x < at).min(f.at.len() - 1);
        let a = b.saturating_sub(1);
        let d = f.at[b] - f.at[a];
        let k = if d > 0. { ((at - f.at[a]) / d).clamp(0., 1.) } else { 1. };
        self.mix(a, b, k);
    }

    /// Show the `i`th state itself.
    pub fn turn_to(&mut self, i: usize) {
        if let Some(&at) = self.frames.at.get(i)
            && self.frames.now != at
        {
            self.frames.now = at;
            self.mix(i, i, 1.);
        }
    }

    fn mix(&mut self, a: usize, b: usize, k: f32) {
        let f = &self.frames;
        if let (Some(l), Some(x), Some(y)) = (self.layers.first_mut(), f.values.get(a), f.values.get(b)) {
            l.values.iter_mut().zip(x.iter().zip(y)).for_each(|(v, (x, y))| *v = x + k * (y - x));
        }
        if let (Some(x), Some(y)) = (f.moves.get(a), f.moves.get(b)) {
            for (n, (x, y)) in self.nodes.iter_mut().zip(x.iter().zip(y)) {
                n.displacement = *x + k * (*y - *x);
                n.values[1] = n.displacement.length();
            }
        }
        self.surfaces.clear();
    }

    /// The last moment worked out (0: it does not go through any).
    pub fn lasts(&self) -> f32 {
        self.frames.at.last().copied().unwrap_or_default()
    }

    /// How far the place nearest to `p` has moved.
    pub fn move_near(&self, p: Vec3) -> Vec3 {
        self.nodes.iter().min_by(|a, b| a.pos.distance_squared(p).total_cmp(&b.pos.distance_squared(p))).map(|n| n.displacement).unwrap_or_default()
    }

    /// How far a node has moved.
    /// How far the surface has moved nearest to each of `points`, those of the `what`th mark.
    /// (Found once: a mark stays where it is.)
    pub fn moves_at(&mut self, what: usize, points: &[Vec3]) -> Vec<Vec3> {
        if self.held.as_ref().is_none_or(|h| h.0 != what) {
            let mut on: Vec<usize> = self.triangles.iter().flatten().map(|&i| i as usize).collect();
            on.sort_unstable();
            on.dedup();
            let near = |p: &Vec3| on.iter().copied().min_by(|&a, &b| self.nodes[a].pos.distance_squared(*p).total_cmp(&self.nodes[b].pos.distance_squared(*p)));
            self.held = Some((what, points.iter().filter_map(near).collect()));
        }
        self.held.iter().flat_map(|h| &h.1).map(|&i| self.move_of(i)).collect()
    }
    pub fn move_of(&self, node: usize) -> Vec3 {
        self.nodes.get(node).map(|n| n.displacement).unwrap_or_default()
    }

    fn value(&self, i: usize, m: Metric) -> f32 {
        if let Some(l) = self.layer(m) {
            return l.values[i];
        }
        match (m, &self.wear) {
            (Metric::Wear, w) => w.as_ref().map_or(0., |w| w.used[i]),
            _ => self.nodes[i].values[m.slot()],
        }
    }

    /// See through these parts of a heat solve.
    pub fn veil(&mut self, parts: &[&'static str]) {
        if self.veil != parts {
            self.veil = parts.to_vec();
            self.surfaces.clear();
        }
    }

    pub fn veiled(&self, part: &str) -> Option<&Warm> {
        self.parts.iter().find(|p| p.name == part && self.veil.contains(&p.name))
    }

    /// The triangles that are not seen through.
    fn seen(&self, m: Metric) -> impl Iterator<Item = &[u32; 3]> {
        let on = self.layer(m).and_then(|l| l.on.as_ref()).unwrap_or(&self.triangles);
        let out: Vec<_> = self.parts.iter().filter(|p| self.veil.contains(&p.name)).map(|p| p.at.clone()).collect();
        on.iter().enumerate().filter(move |(i, _)| !out.iter().any(|r| r.contains(i))).map(|x| x.1)
    }

    /// The triangles drawn, moved as they are drawn.
    pub(super) fn drawn(&self, m: Metric, scale: f32) -> impl Iterator<Item = [Vec3; 3]> {
        self.seen(m).map(move |t| t.map(|i| self.nodes[i as usize].pos + self.nodes[i as usize].displacement * scale))
    }

    /// The scale's ends: what is there, but for wear always none to all of the limit.
    pub fn scale(&self, m: Metric) -> (f32, f32) {
        match self.layer(m) {
            _ if m == Metric::Wear => (0., 100.),
            Some(l) => l.range,
            None if let (Metric::Stress, Some(j)) = (m, &self.judged) => (self.range[0].0, j.stress),
            None => self.range[m.slot()],
        }
    }

    /// Tell its stress as the build judges the part: the colours end at what the safety factor is
    /// of, and so does its worst place. The others are read off sharp inside edges too. Whether
    /// that is news.
    pub fn judge(&mut self, part: &crate::real::Part, a: &ploceus_eval::sim::StrengthAnswer) -> bool {
        let (stress, at) = (a.stress as f32, Vec3::new(a.stress_at.x as f32, a.stress_at.y as f32, a.stress_at.z as f32));
        if self.judged.as_ref().is_some_and(|j| (j.stress, j.at) == (stress, at)) || !(stress > 0. && at.is_finite()) {
            return false;
        }
        let near = self.near_sharp(part);
        let mut places = self.find_places(4, |i| if near[i] { 0. } else { self.nodes[i].values[0].min(stress) });
        self.worst_at(&mut places, at, stress);
        self.surfaces.retain(|s| s.0 != Metric::Stress);
        self.judged = Some(Judged { stress, at, places });
        true
    }

    /// The nodes right at sharp edges as the build has them, or where it does not say, those within an element of a sharp
    /// inside edge of the part.
    pub(super) fn near_sharp(&self, part: &crate::real::Part) -> Vec<bool> {
        if self.spikes.len() == self.nodes.len() {
            return self.spikes.clone();
        }
        let edges: Vec<[Vec3; 2]> = inside_edges(part).iter().map(|e| e.ends).collect();
        let mut reach = vec![0f32; self.nodes.len()];
        for t in &self.triangles {
            for k in 0..3 {
                let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
                // (Each side of an element is two of these.)
                let far = 2. * self.nodes[a].pos.distance(self.nodes[b].pos);
                (reach[a], reach[b]) = (reach[a].max(far), reach[b].max(far));
            }
        }
        let (lo, hi) = self.bounds();
        let cell = (0.05 * (hi - lo).length()).max(1e-3);
        let key = |p: Vec3| (p / cell).floor().as_ivec3();
        let mut by: HashMap<glam::IVec3, Vec<usize>> = HashMap::new();
        for (i, [a, b]) in edges.iter().enumerate() {
            let steps = (a.distance(*b) / (0.5 * cell)).ceil().max(1.) as usize;
            for s in 0..=steps {
                let cells = by.entry(key(a.lerp(*b, s as f32 / steps as f32))).or_default();
                if cells.last() != Some(&i) {
                    cells.push(i);
                }
            }
        }
        let off = |p: Vec3, [a, b]: [Vec3; 2]| p.distance(a.lerp(b, ((p - a).dot(b - a) / (b - a).length_squared().max(1e-12)).clamp(0., 1.)));
        self.nodes
            .iter()
            .zip(&reach)
            .map(|(n, r)| {
                let r = r.min(cell);
                let at = key(n.pos);
                r > 0. && (-1..=1).any(|x| (-1..=1).any(|y| (-1..=1).any(|z| by.get(&(at + glam::IVec3::new(x, y, z))).is_some_and(|c| c.iter().any(|&i| off(n.pos, edges[i]) < r)))))
            })
            .collect()
    }

    /// Whether [`Self::wear`] has been worked out.
    pub fn worn(&self) -> bool {
        self.wear.is_some()
    }

    /// Work out how much of its limit each place uses when the load comes and goes. The worst of
    /// them is what the check says, where it says it: a solve reads too much at a sharp inside edge, and a
    /// crack takes some depth of it to start in.
    /// Whether that is news.
    pub fn wear(&mut self, model: &ploceus_eval::Model, part: &crate::real::Part, of: &Lasting) -> bool {
        if self.wear.as_ref().is_some_and(|w| w.of == *of) || self.holds.len() != self.nodes.len() || self.tires.len() != self.nodes.len() {
            return false;
        }
        let Some(e) = ploceus_eval::sim::fea::endurance(model, of.part, &of.case, of.cycles, of.reversed) else { return false };
        let says = (of.says as f32).min(MOST);
        let used: Vec<f32> = self.tires.iter().zip(&self.holds).map(|(s, h)| ((100. * e.used(*s as f64, *h as f64)) as f32).min(says)).collect();
        let near = self.near_sharp(part);
        let mut places = self.find_places(4, |i| if near[i] { 0. } else { used[i] });
        if let Some(at) = of.at {
            self.worst_at(&mut places, at, says);
        }
        self.surfaces.retain(|s| s.0 != Metric::Wear);
        self.wear = Some(Wear { of: of.clone(), used, places });
        true
    }

    /// How strong its worst place is the way it is stressed, of its strength along the layers.
    pub fn holds_at_worst(&self) -> Option<f64> {
        self.holds.get(self.wear.as_ref()?.places.first()?.node).map(|h| *h as f64)
    }

    /// The most any place on it uses, as solved.
    #[cfg(test)]
    pub fn most_used(&self) -> f32 {
        let used = &self.wear.as_ref().unwrap().used;
        self.triangles.iter().flatten().map(|&i| used[i as usize]).fold(0., f32::max)
    }

    /// Put the place the build judges it by before the others found, less those that are it.
    pub(super) fn worst_at(&self, places: &mut Vec<Peak>, at: Vec3, value: f32) {
        let on = self.triangles.iter().flatten().map(|&i| i as usize);
        if let Some(node) = on.min_by(|&x, &y| self.nodes[x].pos.distance_squared(at).total_cmp(&self.nodes[y].pos.distance_squared(at))) {
            let (lo, hi) = self.bounds();
            places.retain(|p| p.at.distance(at) >= 0.2 * (hi - lo).length());
            places.insert(0, Peak { node, at: self.nodes[node].pos, value, normal: super::study::normal(self, node) });
            places.truncate(4);
        }
    }

    pub(super) fn find_places(&self, most: usize, value: impl Fn(usize) -> f32) -> Vec<Peak> {
        let (lo, hi) = self.bounds();
        let size = (hi - lo).length();
        // The nodes no neighbour of which is more stressed.
        let mut top = vec![true; self.nodes.len()];
        let mut on = vec![false; self.nodes.len()];
        for t in &self.triangles {
            for k in 0..3 {
                let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
                on[a] = true;
                match value(a).total_cmp(&value(b)) {
                    std::cmp::Ordering::Less => top[a] = false,
                    std::cmp::Ordering::Greater => top[b] = false,
                    _ => {}
                }
            }
        }
        let highest = (0..self.nodes.len()).filter(|&i| on[i]).map(&value).fold(0., f32::max);
        let mut tops: Vec<usize> = (0..self.nodes.len()).filter(|&i| on[i] && top[i] && value(i) >= 0.08 * highest).collect();
        tops.sort_by(|a, b| value(*b).total_cmp(&value(*a)));
        let mut out: Vec<Peak> = Vec::new();
        for i in tops {
            let at = self.nodes[i].pos;
            if out.iter().any(|p| p.at.distance(at) < 0.2 * size) {
                continue;
            }
            // Not a ripple on the slope of a higher peak: the highest within a good reach.
            let reach = 0.07 * size;
            if self.nodes.iter().enumerate().any(|(j, n)| on[j] && value(j) > value(i) * 1.001 && n.pos.distance(at) < reach) {
                continue;
            }
            let normal = self.triangles.iter().filter(|t| t.contains(&(i as u32))).map(|t| {
                let [a, b, c] = t.map(|i| self.nodes[i as usize].pos);
                (b - a).cross(c - a)
            });
            out.push(Peak { node: i, at, value: value(i), normal: normal.sum::<Vec3>().normalize_or_zero() });
            if out.len() == most {
                break;
            }
        }
        out
    }

    pub(super) fn valid(&self) -> bool {
        !self.triangles.is_empty()
            && self.peaks.iter().all(|i| *i < self.nodes.len())
            && self.triangles.iter().flatten().all(|i| (*i as usize) < self.nodes.len())
    }
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.nodes.iter().fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(lo, hi), n| (lo.min(n.pos), hi.max(n.pos)))
    }
    /// The room it needs in the view: with where it goes, when it goes far.
    pub fn extent(&self) -> (Vec3, Vec3) {
        let still = self.bounds();
        if self.kind != Kind::Bends {
            return still;
        }
        self.nodes.iter().fold(still, |(lo, hi), n| (lo.min(n.pos + n.displacement), hi.max(n.pos + n.displacement)))
    }
    pub(super) fn solve(model: &ploceus_eval::Model, part: &str, case: &str) -> Result<Self, String> {
        let r = ploceus_eval::sim::fea::field(model, part, case)?;
        let holds = ploceus_eval::sim::fea::holds(model, part, &r).unwrap_or_default();
        let tires = ploceus_eval::sim::fea::tires(&r);
        let point = |v: [f64; 3]| Vec3::from_array(v.map(|x| x as f32));
        let nodes: Vec<_> = r
            .mesh
            .nodes
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let displacement = point(r.displacement[i]);
                Node { pos: point(*p), displacement, values: [r.von_mises[i] as f32, displacement.length()] }
            })
            .collect();
        let mut range = [(f32::INFINITY, f32::NEG_INFINITY); 2];
        let mut peaks = [0; 2];
        let mut triangles = Vec::with_capacity(r.mesh.boundary.len() * 4);
        for face in r.mesh.boundary {
            let [a, b, c, ab, bc, ca] = face.v;
            triangles.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
            for i in face.v {
                for (k, v) in nodes[i as usize].values.iter().enumerate() {
                    range[k].0 = range[k].0.min(*v);
                    if *v > range[k].1 {
                        range[k].1 = *v;
                        peaks[k] = i as usize;
                    }
                }
            }
        }
        if triangles.is_empty() {
            return Err("No boundary triangles".into());
        }
        let mut notes = r.notes;
        notes.push(format!(
            "{} refinements · {} iterations · residual {:.2e} · {:.2} s",
            r.stats.refinements,
            r.stats.cg_iterations,
            r.stats.cg_residual,
            r.stats.total_time.as_secs_f64()
        ));
        if let Some(change) = r.peak_change {
            notes.push(format!("Peak stress changed by {:.1}% on the last refinement.", change * 100.));
        }
        if !r.converged {
            notes.insert(0, "Refinement incomplete. Treat the surface peaks as estimates.".into());
        }
        if r.singular_peak {
            notes.insert(0, "Stress at the sharp edge rises with mesh refinement. Use a stress check to assess strength.".into());
        }
        let spikes = r.at_spikes;
        let solver = Some(Solver { tets: r.stats.tets, seconds: r.stats.total_time.as_secs_f64(), converged: r.converged });
        let stats = format!("{} elements · {} nodes · {:.1}% estimated error", r.stats.tets, nodes.len(), r.error_estimate * 100.);
        let mut forces = vec![("Applied".into(), r.applied_total)];
        forces.extend(r.reactions.into_iter().map(|a| (a.support, a.force)));
        Ok(Self { forces, nodes, triangles, range, peaks, notes, stats, solver, holds, tires, spikes, ..Default::default() })
    }

    /// The heat of the parts a solve took, on their own faces.
    pub(super) fn heat(b: &Build, map: &ploceus_eval::physics::HeatMap) -> Result<Self, String> {
        let r = &map.result;
        let model = b.analysis.as_ref().ok_or("No build")?;
        let parts: Vec<_> = map.parts.iter().map(|&i| model.parts.get(i).and_then(|p| b.part(&p.name))).collect();
        let warm = Warmth::new(r);
        let cell = r.cell as f32;
        let area: f32 = parts.iter().flatten().flat_map(|p| &p.tris).map(|[a, b, c]| (*b - *a).cross(*c - *a).length() / 2.).sum();
        // As fine as the cells, or as fine as so many triangles make them.
        let fine = (1.5 * cell).max((area / 60_000.).sqrt() * 1.5);
        let (mut nodes, mut triangles, mut places) = (Vec::new(), Vec::new(), Vec::new());
        for (k, p) in parts.iter().enumerate() {
            let Some(p) = p else { continue };
            let (from, first) = (nodes.len(), triangles.len());
            let mut left: Vec<[Vec3; 3]> = p.tris.clone();
            while let Some(t) = left.pop() {
                let long = |i: usize| t[i].distance_squared(t[(i + 1) % 3]);
                let i = (0..3).max_by(|&a, &b| long(a).total_cmp(&long(b))).unwrap_or(0);
                if long(i) > fine * fine {
                    let (a, b, c) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
                    let m = (a + b) / 2.;
                    left.extend([[a, m, c], [m, b, c]]);
                    continue;
                }
                let n = nodes.len() as u32;
                triangles.push([n, n + 1, n + 2]);
                nodes.extend(t.map(|pos| Node { pos, displacement: Vec3::ZERO, values: [warm.at(k as u16, pos).unwrap_or(r.parts[k].mean_c as f32), 0.] }));
            }
            // Its hottest place, as the build tells it, and the surface nearest to that.
            let hot = &r.parts[k];
            let at = Vec3::new(hot.at.x as f32, hot.at.y as f32, hot.at.z as f32);
            if let Some(node) = (from..nodes.len()).min_by(|&a, &b| nodes[a].pos.distance_squared(at).total_cmp(&nodes[b].pos.distance_squared(at))) {
                let t = triangles[node / 3].map(|i| nodes[i as usize].pos);
                let warm = Warm { name: p.name, mean: hot.mean_c as f32, hides: shut_in(b, p.name, nodes[node].pos), at: first..triangles.len() };
                places.push((warm, Peak { node, at: nodes[node].pos, value: hot.max_c as f32, normal: (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero() }));
            }
        }
        if triangles.is_empty() {
            return Err("No part to show the heat of".into());
        }
        places.sort_by(|a, b| b.1.value.total_cmp(&a.1.value));
        let (parts, places): (Vec<Warm>, Vec<Peak>) = places.into_iter().unzip();
        let lo = nodes.iter().map(|n| n.values[0]).fold(f32::INFINITY, f32::min);
        let hi = places.iter().map(|p| p.value).fold(lo, f32::max);
        let peak = places.first().map_or(0, |p| p.node);
        Ok(Self {
            forces: Vec::new(),
            // (Parts all as warm as each other are the colour of cool ones.)
            range: [(lo, hi.max(lo + 0.5)), (0., 0.)],
            peaks: [peak, 0],
            stats: format!("{} cells of {:.2} mm", r.cells, r.cell),
            solver: Some(Solver { tets: r.cells, seconds: r.elapsed.as_secs_f64(), converged: r.converged }),
            notes: r.notes.clone(),
            parts,
            places: std::sync::OnceLock::from(places),
            nodes,
            triangles,
            kind: Kind::Heat,
            ..Default::default()
        })
    }

    /// The same from when its heat goes on or off: the faces' temperatures at every moment.
    pub(super) fn follow(&mut self, map: &ploceus_eval::physics::HeatMap, w: &ploceus_eval::studies::Warming) {
        let r = &w.steady;
        let mut warm = Warmth::new(r);
        let cells: Vec<Option<usize>> = r.field.iter().map(|c| warm.cell_of(Vec3::new(c.0.x as f32, c.0.y as f32, c.0.z as f32))).collect();
        // Which part each node is of, as the solve numbers them.
        let model_part = |name: &str| r.parts.iter().position(|p| p.name == name);
        let mut of = vec![0u16; self.nodes.len()];
        for p in &self.parts {
            let k = model_part(p.name).unwrap_or_default() as u16;
            self.triangles[p.at.clone()].iter().flatten().for_each(|&i| of[i as usize] = k);
        }
        let near: Vec<Vec<(usize, f32)>> = self.nodes.iter().zip(&of).map(|(n, &k)| warm.near(k, n.pos)).collect();
        let frames: Vec<Vec<f32>> = w
            .frames
            .iter()
            .map(|f| {
                for (c, t) in cells.iter().zip(f) {
                    if let Some(c) = c {
                        warm.cells[*c].1 = *t;
                    }
                }
                near.iter().map(|n| if n.is_empty() { map.ambient as f32 } else { n.iter().map(|&(c, w)| w * warm.cells[c].1).sum() }).collect()
            })
            .collect();
        let (lo, hi) = frames.iter().flatten().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &t| (lo.min(t), hi.max(t)));
        let places = self.places().to_vec();
        self.kind = Kind::Warming;
        self.layers = vec![Layer { metric: Metric::Temperature, values: frames[0].clone(), range: (lo, hi.max(lo + 0.5)), places, on: None }];
        self.frames = Frames { at: w.times.iter().map(|t| *t as f32).collect(), values: frames, moves: Vec::new(), now: 0. };
    }
    pub fn surface(&mut self, device: &egui_wgpu::wgpu::Device, m: Metric) -> FieldSurface {
        if let Some(s) = self.surfaces.iter().find(|s| s.0 == m) {
            return s.1.clone();
        }
        let (lo, hi) = self.scale(m);
        let colors = self.seen(m).flatten().map(|i| {
            let n = &self.nodes[*i as usize];
            let v = self.value(*i as usize, m);
            // (What has no value of its own is the colour of a plain part.)
            (n.pos, n.displacement, if v.is_nan() { hex(0xb7c4d6) } else { palette((v - lo) / (hi - lo).max(f32::EPSILON)) })
        });
        let made = FieldSurface::new(device, colors);
        self.surfaces.push((m, made.clone()));
        made
    }
    /// How much of what is drawn (its area) is at each stretch of the scale.
    pub fn spread(&self, m: Metric, n: usize) -> Vec<f32> {
        let (lo, hi) = self.scale(m);
        let mut out = vec![0f32; n];
        for t in self.seen(m) {
            let v = t.iter().map(|i| self.value(*i as usize, m)).sum::<f32>() / 3.;
            if v.is_nan() || hi <= lo {
                continue;
            }
            let [a, b, c] = t.map(|i| self.nodes[i as usize].pos);
            let at = ((v - lo) / (hi - lo) * n as f32).clamp(0., n as f32 - 1.);
            out[at as usize] += (b - a).cross(c - a).length();
        }
        out
    }
    /// The highest stress (0) or displacement (1).
    pub fn peak(&self, k: usize, scale: f32) -> Vec3 {
        let n = &self.nodes[self.peaks[k]];
        n.pos + scale * n.displacement
    }
    pub fn sample(&self, m: Metric, scale: f32, o: Vec3, d: Vec3, clip: Option<(Vec3, f32)>) -> Option<(Vec3, f32)> {
        let mut nearest = f32::INFINITY;
        let mut value = None;
        for tri in self.seen(m) {
            let ns = tri.map(|i| &self.nodes[i as usize]);
            let points = ns.map(|n| n.pos + n.displacement * scale);
            if let Some((dist, u, v)) = intersection(points, o, d, clip)
                && dist < nearest
            {
                nearest = dist;
                let pos = ns[0].pos * (1. - u - v) + ns[1].pos * u + ns[2].pos * v;
                let [a, b, c] = tri.map(|i| self.value(i as usize, m));
                value = Some((pos, a * (1. - u - v) + b * u + c * v)).filter(|x| !x.1.is_nan());
            }
        }
        value
    }
}

/// The parts of the design that shut a place on `part` in: those met on the way out, when most
/// ways out meet one. (What is bought and goes inside is not a lid: it stays.)
pub(super) fn shut_in(b: &Build, part: &str, at: Vec3) -> Vec<&'static str> {
    let ways = (0..26).map(|i| if i < 13 { i } else { i + 1 }).map(|i| Vec3::new((i % 3) as f32 - 1., (i / 3 % 3) as f32 - 1., (i / 9) as f32 - 1.).normalize());
    let round: Vec<_> = b.parts.iter().filter(|p| p.made_here() && p.name != part).collect();
    let (mut met, mut blocked) = (vec![false; round.len()], 0);
    for d in ways {
        let mut any = false;
        for (p, met) in round.iter().zip(&mut met) {
            if p.tris.iter().any(|t| intersection(*t, at, d, None).is_some()) {
                (*met, any) = (true, true);
            }
        }
        blocked += any as u32;
    }
    if blocked < 18 {
        return Vec::new();
    }
    round.iter().zip(met).filter(|x| x.1).map(|x| x.0.name).collect()
}

/// The cells of a heat solve, to read between them.
struct Warmth {
    lo: Vec3,
    cell: f32,
    n: [i32; 3],
    /// The part each is of, and how warm.
    cells: Vec<(u16, f32)>,
}
impl Warmth {
    fn new(r: &ploceus_eval::physics::ThermalResult) -> Warmth {
        let cell = r.cell as f32;
        let at = |p: &ploceus_geom::Vec3| Vec3::new(p.x as f32, p.y as f32, p.z as f32);
        let (lo, hi) = r.field.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), c| (lo.min(at(&c.0)), hi.max(at(&c.0))));
        let n = if r.field.is_empty() { [0; 3] } else { ((hi - lo) / cell).to_array().map(|x| x.round() as i32 + 1) };
        let mut w = Warmth { lo, cell, n, cells: vec![(u16::MAX, 0.); n.iter().map(|&n| n as usize).product()] };
        for (p, part, t) in &r.field {
            let i = ((at(p) - lo) / cell).round().to_array().map(|x| x as i32);
            if let Some(k) = w.index(i) {
                w.cells[k] = (*part, *t as f32);
            }
        }
        w
    }
    fn index(&self, i: [i32; 3]) -> Option<usize> {
        (0..3).all(|a| i[a] >= 0 && i[a] < self.n[a]).then(|| ((i[2] * self.n[1] + i[1]) * self.n[0] + i[0]) as usize)
    }
    fn cell_of(&self, p: Vec3) -> Option<usize> {
        self.index(((p - self.lo) / self.cell).round().to_array().map(|x| x as i32))
    }
    /// How warm `part` is at `p`: the mean of its cells round there, the near ones counting most.
    fn at(&self, part: u16, p: Vec3) -> Option<f32> {
        let near = self.near(part, p);
        (!near.is_empty()).then(|| near.iter().map(|&(c, w)| w * self.cells[c].1).sum())
    }
    /// The cells of `part` round `p`, and how much each counts (1 in all).
    fn near(&self, part: u16, p: Vec3) -> Vec<(usize, f32)> {
        let g = (p - self.lo) / self.cell;
        let mid = g.round().to_array().map(|x| x as i32);
        for reach in [1, 2] {
            let mut out = Vec::new();
            for z in -reach..=reach {
                for y in -reach..=reach {
                    for x in -reach..=reach {
                        let i = [mid[0] + x, mid[1] + y, mid[2] + z];
                        let Some(k) = self.index(i).filter(|&k| self.cells[k].0 == part) else { continue };
                        let d = (g - Vec3::new(i[0] as f32, i[1] as f32, i[2] as f32)).abs() / (reach as f32 + 0.5);
                        let w = (1. - d.x).max(0.) * (1. - d.y).max(0.) * (1. - d.z).max(0.);
                        if w > 0. {
                            out.push((k, w));
                        }
                    }
                }
            }
            let all: f32 = out.iter().map(|x| x.1).sum();
            if all > 1e-6 {
                out.iter_mut().for_each(|x| x.1 /= all);
                return out;
            }
        }
        Vec::new()
    }
}

#[derive(Default)]
pub struct Study {
    pub result: Option<Field>,
    pub current: Option<runs::Run>,
    pub error: Option<String>,
    pub bounds: Option<(Vec3, Vec3)>,
    /// What it was started for.
    pub of: Option<Source>,
    pending: Option<mpsc::Receiver<Result<runs::Snapshot, String>>>,
}
impl Study {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    fn worker(&mut self, ctx: egui::Context, job: impl FnOnce() -> Result<runs::Snapshot, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.error = None;
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|_| Err("The analysis worker stopped.".into()));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn start(&mut self, model: Arc<ploceus_eval::Model>, part: String, case: String, archive: &runs::Archive, ctx: egui::Context) {
        let dir = archive.dir.clone();
        let revision = archive.revision.clone();
        self.worker(ctx, move || runs::Snapshot::solve(&model, part, case, &dir, revision));
    }
    /// The heat solve of a build, coloured onto its parts. (Not kept in the archive: the build has
    /// it already.)
    /// With `course`, from when the heat goes on or off; with `place`, as warm as it is there.
    pub fn heat(&mut self, b: Arc<Build>, map: ploceus_eval::physics::HeatMap, course: Option<(ploceus_eval::studies::Course, &'static str)>, place: Option<&'static str>, ctx: egui::Context) {
        self.worker(ctx, move || {
            let map = place.map_or(Ok(map.clone()), |p| heat::moved(&map, p))?;
            let mut field = Field::heat(&b, &map)?;
            if let Some((c, part)) = course {
                let w = ploceus_eval::studies::warming(&map, c)?;
                field.follow(&map, &w);
                field.told = Some(Arc::new(study::over_time(&field, &map, &w, c, part)));
            }
            Ok(runs::Snapshot { run: runs::Run::of_heat(&b.revision, &map.case, &field), field, warning: None })
        });
    }
    /// One of the studies past strength and heat, for its page. (Not kept: the engine has it.)
    pub fn study(&mut self, b: Arc<Build>, src: String, dir: Option<std::path::PathBuf>, asked: study::Asked, ctx: egui::Context) {
        self.worker(ctx, move || {
            let field = study::field(&b, &src, dir.as_deref(), &asked)?;
            let mut run = runs::Run::of_heat(&b.revision, &asked.case, &field);
            run.part = asked.part.into();
            Ok(runs::Snapshot { run, field, warning: None })
        });
    }
    pub fn restore(&mut self, run: runs::Run, archive: &runs::Archive, ctx: egui::Context) {
        let dir = archive.dir.clone();
        self.worker(ctx, move || runs::Snapshot::restore(run, &dir));
    }
    pub fn poll(&mut self, archive: &mut runs::Archive) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(Ok(snapshot)) => {
                if snapshot.warning.is_none() && snapshot.field.kind == Kind::Stress && !archive.entries.iter().any(|r| r.id == snapshot.run.id) {
                    archive.entries.insert(0, snapshot.run.clone());
                }
                self.bounds = Some(snapshot.field.extent());
                self.current = Some(snapshot.run);
                self.result = Some(snapshot.field);
                self.error = snapshot.warning;
            }
            Ok(Err(e)) => self.error = Some(e),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.error = Some("The analysis worker stopped.".into()),
        }
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_follows_motion_and_respects_cut() {
        let nodes =
            [Vec3::ZERO, Vec3::X, Vec3::Y].into_iter().enumerate().map(|(i, pos)| Node { pos, displacement: Vec3::Z, values: [i as f32, 1.] }).collect();
        let f = Field {
            nodes,
            triangles: vec![[0, 1, 2]],
            range: [(0., 2.), (1., 1.)],
            peaks: [2, 0],
            ..Default::default()
        };
        let origin = Vec3::new(0.25, 0.25, 3.);
        assert_eq!(f.sample(Metric::Stress, 2., origin, -Vec3::Z, None), Some((Vec3::new(0.25, 0.25, 0.), 0.75)));
        assert_eq!(f.sample(Metric::Stress, 2., origin, -Vec3::Z, Some((Vec3::Z, 1.))), None);
        assert_eq!(f.peak(0, 2.), Vec3::Y + 2. * Vec3::Z);
    }

    #[test]
    fn what_is_hidden_is_not_counted_in_the_scale() {
        // Two triangles, the second four times the size, one at each end of the scale.
        let at = [(Vec3::ZERO, 0.), (Vec3::X, 0.), (Vec3::Y, 0.), (Vec3::ZERO, 8.), (2. * Vec3::X, 8.), (2. * Vec3::Y, 8.)];
        let nodes = at.into_iter().map(|(pos, v)| Node { pos, displacement: Vec3::ZERO, values: [v, 0.] }).collect();
        let warm = |name, at| Warm { name, mean: 0., hides: vec![], at };
        let mut f = Field { nodes, triangles: vec![[0, 1, 2], [3, 4, 5]], range: [(0., 8.), (0., 0.)], parts: vec![warm("a", 0..1), warm("b", 1..2)], ..Default::default() };
        assert_eq!(f.spread(Metric::Stress, 4), [1., 0., 0., 4.]);
        f.veil(&["b"]);
        assert_eq!(f.spread(Metric::Stress, 4), [1., 0., 0., 0.]);
    }

    #[test]
    fn stress_is_told_as_the_safety_factor_is() {
        // Two arms on one plate, each with a sharp corner where a solve has no end.
        let src = "design d \"d\"
printer { infill: 100 }
part rail material PETG {
  plate = box(120, 6, h: 50) at {x: 0, y: 0, z: 0}
  long  = add box(14, 8, h: 45) on plate.side(+y) at {x: -40, z: 30}
  short = add box(14, 10, h: 30) on plate.side(+y) at {x: 40, z: 30}
}
fixed rail.plate.side(-y)
loadcase light {
  load 40 N on rail.long.top toward -z
  load 40 N on rail.short.top toward -z
}
loadcase heavy {
  load 60 N on rail.long.top toward -z
  load 60 N on rail.short.top toward -z
}
check safety_factor(rail, case: light) >= 2
check safety_factor(rail, case: heavy) >= 2
";
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        let part = b.part("rail").unwrap();
        assert!(!inside_edges(part).is_empty());
        let mut limits = Vec::new();
        for case in ["light", "heavy"] {
            let a = answers::strength_of(&b, "rail", case).unwrap();
            let mut f = Field::solve(b.analysis.as_deref().unwrap(), "rail", case).unwrap();
            let raw = f.places()[0].value;
            assert!(f.judge(part, a) && !f.judge(part, a));
            let places = f.places_of(Metric::Stress);
            assert_eq!((places[0].value, f.scale(Metric::Stress).1), (a.stress as f32, a.stress as f32));
            assert!(raw > 1.2 * places[0].value, "{raw} {places:?}");
            assert!(places.len() > 1 && places[1..].iter().all(|p| p.value <= places[0].value), "{places:?}");
            // (The short arm bends as a beam does: force times its length, over its section.)
            let force = if case == "light" { 40. } else { 60. };
            let by_hand = force * 30. / (14. * 10f32.powi(2) / 6.);
            assert!((places[1].value - by_hand).abs() < 0.15 * by_hand, "{by_hand} {places:?}");
            limits.push(a.stress * a.safety);
            // Each is told with its own load.
            for p in &places[..2] {
                assert_eq!(answers::pushed(&b, case, part, p.at), Some(format!("{force} N")), "{p:?}");
            }
        }
        // What it may take is the material's: the same whatever the load.
        assert!((limits[0] - limits[1]).abs() < 0.01 * limits[0], "{limits:?}");
    }

    #[test]
    fn solved_hook_has_two_surface_fields() {
        let model = ploceus_eval::evaluate(include_str!("../../../examples/cantilever_hook.weave"));
        let f = Field::solve(&model, "hook", "main").unwrap();
        assert!(f.range[0].1 > 10. && f.range[1].1 > 1.);
        assert!(f.range[1].0 < 1e-5);
        assert!(f.forces.len() >= 2);
        assert_eq!((palette(0.), palette(1.)), (hex(STOPS[0]), hex(STOPS[6])));
        // The worst place is the peak, the others are apart from it and lower.
        let places = f.places();
        assert_eq!((places[0].at, places[0].value), (f.peak(0, 0.), f.range[0].1));
        assert!((places[0].normal.length() - 1.).abs() < 1e-3);
        assert!(places.windows(2).all(|w| w[0].value >= w[1].value && w[0].at.distance(w[1].at) > 1.), "{places:?}");
        // What an older run did not keep is read from its words.
        let kept = f.solver();
        let old = Field { solver: None, ..f };
        assert!(kept.tets > 100 && old.solver().tets == kept.tets && old.solver().converged == kept.converged);
        assert!((old.solver().seconds - kept.seconds).abs() < 0.01, "{:?} {kept:?}", old.solver());
    }
}
