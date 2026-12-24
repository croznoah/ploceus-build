//! What a part's sheets have to say so that it can be made from them alone.
//!
//! Every face is gone through once: a flat one square to the views is a place along them; a hole, a
//! boss or a step has its diameter and where its middle is; a rounded edge its radius, a cut one its
//! size; teeth, letters and the like are said in words. A place that follows from another is not
//! said twice (the sides of a slot from the round ends of it, a blind hole's floor from its depth).
//! What is left has no such shape, and is given as sections (`free`).

use super::*;
use ploceus_eval::mech::{GearKind, MechSpec};

/// How near two places are the same one, mm.
const SAME: f64 = 0.005;

/// Somewhere to be found on a view: along one of the part's own directions.
pub(crate) struct Place {
    /// Which of the turn's directions, and how far along it.
    pub dir: usize,
    pub at: f64,
    /// Looked at along this one, where only that view shows what it is.
    pub seen: Option<usize>,
    /// The middle of something round.
    pub middle: bool,
}

/// Something said of faces, wherever they are seen from the side.
pub(crate) struct Saying {
    pub says: String,
    /// How many there are.
    pub count: usize,
    faces: Vec<usize>,
    /// All the way round, however many pieces: how many different ones there are.
    round: bool,
}

pub(crate) struct Cover {
    pub places: Vec<Place>,
    pub says: Vec<Saying>,
    pub notes: Vec<String>,
    /// The faces said in words.
    pub named: Vec<bool>,
    /// Faces with no shape to name, those that touch together.
    pub free: Vec<Vec<usize>>,
}

/// Where in a view a saying can point: on the paper of the view (mm of the part), which way is out,
/// whether something is in front, and how well it is seen for what it is there.
pub(crate) type Aim = (Vec2, Vec2, bool, f64);

fn axes(turn: Turn) -> [Vec3; 3] {
    [turn.x, turn.y, turn.z]
}

/// Which direction `d` runs along, if any.
fn along(turn: Turn, d: Vec3) -> Option<usize> {
    axes(turn).iter().position(|a| a.dot(d).abs() > 1.0 - 1e-9)
}

/// `summary` as a note has it: capitals, but for what is in quotes, and no more than its shape.
fn words(summary: &str) -> String {
    let s = summary.split("; ").next().unwrap_or(summary).split(", one ").next().unwrap_or(summary).split(", also ").next().unwrap_or(summary);
    let s = s.split(" (cosmetic").next().unwrap_or(s);
    let s = s.split(", 1 boolean").next().unwrap_or(s).split(", 2 booleans").next().unwrap_or(s).split(" at …").next().unwrap_or(s);
    s.replace('`', "").split('"').enumerate().map(|(i, t)| if i % 2 == 1 { format!("\"{t}\"") } else { t.replace('_', " ").replace(".side", " side").replace(".top", " top").replace(".bottom", " bottom").to_uppercase() }).collect()
}

fn gear_note(name: &str, g: &ploceus_eval::mech::GearSpec) -> String {
    let deg = |r: f64| plain(r.to_degrees());
    let mut s = vec![match g.kind {
        GearKind::Spur => "SPUR GEAR",
        GearKind::Helical => "HELICAL GEAR",
        GearKind::Bevel => "BEVEL GEAR",
        GearKind::Rack => "RACK",
        GearKind::Worm => "WORM",
        GearKind::Ring => "RING GEAR",
    }.to_string()];
    s.push(if g.kind == GearKind::Worm { format!("{} START{}", g.starts, if g.starts == 1 { "" } else { "S" }) } else { format!("{} TEETH", g.teeth) });
    s.push(format!("MODULE {}{}", plain(g.m), if ploceus_eval::precision::inches() { " mm" } else { "" }));
    s.push(format!("PRESSURE ANGLE {}°", deg(g.alpha)));
    if g.helix.abs() > 1e-9 {
        s.push(format!("HELIX {}° {} HAND", deg(g.helix.abs()), if g.helix > 0.0 { "RIGHT" } else { "LEFT" }));
    }
    match g.kind {
        GearKind::Rack => s.push(format!("{} BELOW ROOTS", num(g.back))),
        GearKind::Worm => s.push(format!("PITCH Ø{}, TIP Ø{}, ROOT Ø{}, {} HAND", num(g.d), num(2.0 * g.ra()), num(2.0 * g.rf()), if g.back < 0.0 { "LEFT" } else { "RIGHT" })),
        _ => s.push(format!("PITCH Ø{}, TIP Ø{}, ROOT Ø{}", num(2.0 * g.rp()), num(2.0 * g.ra()), num(2.0 * g.rf()))),
    }
    if g.kind == GearKind::Bevel {
        s.push(format!("PITCH CONE {}°, FACE {}", deg(g.cone), num(g.h)));
    }
    if g.backlash > 0.0 {
        s.push(format!("TEETH {} THINNER AT THE PITCH CIRCLE", num(g.backlash)));
    }
    if g.chamfer > 0.0 {
        s.push(format!("BOTTOM CHAMFERED {}", num(g.chamfer)));
    }
    format!("{}: {}", name.replace('_', " ").to_uppercase(), s.join(", "))
}

/// The gear a feature is.
fn gear_of(part: &PartModel, ft: &ploceus_eval::FeatureReport) -> Option<ploceus_eval::mech::GearSpec> {
    ploceus_eval::mech::spur_from_summary(&ft.summary).or_else(|| match &*part.mechs.iter().find(|m| m.feature == ft.name && !m.cutting)?.spec {
        MechSpec::Gear(g) => Some(g.clone()),
        _ => None,
    })
}

/// Whether a face of a gear is of its teeth.
fn toothed(role: &str) -> bool {
    ["flank", "tip", "root", "chamfer", "runout"].iter().any(|r| role.starts_with(r))
}

/// The faces of a part that are its gears' teeth.
pub(crate) fn teeth(part: &PartModel) -> Vec<bool> {
    let Some(body) = &part.body else { return Vec::new() };
    let gears: Vec<&str> = part.features.iter().filter(|f| gear_of(part, f).is_some()).map(|f| f.name.as_str()).collect();
    body.faces.iter().map(|f| gears.contains(&&*f.tag.feature) && toothed(&f.tag.role)).collect()
}

struct Finder<'a> {
    prep: &'a Prep<'a>,
    turn: Turn,
    /// Each face's neighbours: which, across which edge, whether they run into each other smoothly.
    next: Vec<Vec<(usize, usize, bool)>>,
    /// The edges round each face.
    round: Vec<Vec<usize>>,
    said: Vec<bool>,
    /// Round things along no view: how wide, which way, and points their axes go through.
    slants: Vec<(f64, [f64; 3], Vec<String>)>,
    /// Rings of the same: how many of what, all round which direction, where, and how far along it.
    rings: Vec<(String, usize, String, Vec<f64>)>,
    out: Cover,
}

/// "3", "3 AND 4", "3, 4 AND 5".
fn listed(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} AND {last}", most.join(", ")),
    }
}

impl Finder<'_> {
    fn say(&mut self, says: String, f: usize) {
        self.said[f] = true;
        match self.out.says.iter_mut().find(|s| s.says == says) {
            Some(s) => s.faces.push(f),
            None => self.out.says.push(Saying { says, count: 1, faces: vec![f], round: false }),
        }
    }
    /// A size across something round, with its pieces counted as one.
    fn across(&mut self, d: f64, f: usize) {
        let says = format!("Ø{}", num(d));
        self.say(says.clone(), f);
        self.out.says.iter_mut().filter(|s| s.says == says).for_each(|s| s.round = true);
    }
    fn place(&mut self, dir: usize, at: f64, seen: Option<usize>, middle: bool) {
        match self.out.places.iter_mut().find(|p| p.dir == dir && (p.at - at).abs() < SAME && p.seen == seen) {
            Some(p) => p.middle |= middle,
            None => self.out.places.push(Place { dir, at, seen, middle }),
        }
    }
    /// The middle of something round about `axis`, across it.
    fn middle(&mut self, o: Vec3, axis: usize) {
        for d in (0..3).filter(|d| *d != axis) {
            self.place(d, o.dot(axes(self.turn)[d]), Some(axis), true);
        }
    }
    fn plane(&self, f: usize) -> Option<(Vec3, Vec3)> {
        match self.prep.surface(f) {
            Surface::Plane { frame } => Some((frame.origin, frame.z)),
            _ => None,
        }
    }
    fn ends(&self, e: usize) -> [Vec3; 2] {
        let ed = &self.prep.body.edges[e];
        [ed.curve.eval(ed.t0), ed.curve.eval(ed.t1)]
    }
    fn edges(&self, f: usize) -> Vec<usize> {
        self.round[f].clone()
    }
    /// The faces it runs into smoothly, but for more of its own surface.
    fn smooth(&self, f: usize) -> Vec<(usize, usize)> {
        let own = self.prep.surface(f);
        self.next[f].iter().filter(|n| n.2 && !self.prep.surface(n.0).same_domain(&own, 1e-6)).map(|n| (n.0, n.1)).collect()
    }
    /// Which ways it faces where it runs into them.
    fn leaves(&self, f: usize) -> Vec<Vec3> {
        let at = |e: usize| {
            let ed = &self.prep.body.edges[e];
            ed.curve.eval((ed.t0 + ed.t1) / 2.0)
        };
        self.smooth(f).iter().map(|(_, e)| self.prep.normal_at(f, at(*e))).collect()
    }
    /// Whether the faces it runs into fix where it is: two of them, not parallel.
    fn between(&self, f: usize) -> bool {
        let n = self.leaves(f);
        n.iter().enumerate().any(|(i, a)| n[..i].iter().any(|b| a.cross(*b).length() > 1e-3))
    }
    /// How far a face goes along a direction.
    fn reach(&self, f: usize, d: Vec3) -> (f64, f64) {
        let all = self.edges(f).into_iter().flat_map(|e| self.prep.sample_edge(e, self.prep.diag / 16.0)).map(|p| p.dot(d));
        all.fold((f64::INFINITY, f64::NEG_INFINITY), |m, x| (m.0.min(x), m.1.max(x)))
    }

    /// Rounded edges, slots, and whatever else is part of a cylinder.
    fn cylinder(&mut self, f: usize, frame: ploceus_geom::Frame, radius: f64) {
        let says = format!("R{}", num(radius));
        if self.between(f) {
            return self.say(says, f);
        }
        let Some(axis) = along(self.turn, frame.z) else {
            let t = axes(self.turn);
            let lo = [0, 1, 2].map(|i| self.low(i));
            let o = frame.origin;
            self.said[f] = true;
            // (Either way along it is the same axis.)
            let mut way = [0, 1, 2].map(|i| (frame.z.dot(t[i]) * 1e4).round() / 1e4);
            if way.iter().find(|w| w.abs() > 1e-9).is_some_and(|w| *w < 0.0) {
                way = way.map(|w| -w);
            }
            let way = way.map(|w| w + 0.0);
            let at = format!("({})", [0, 1, 2].map(|i| num(o.dot(t[i]) - lo[i])).join(", "));
            match self.slants.iter_mut().find(|s| (s.0 - 2.0 * radius).abs() < 1e-3 && s.1 == way) {
                Some(s) if s.2.contains(&at) => {}
                Some(s) => s.2.push(at),
                None => self.slants.push((2.0 * radius, way, vec![at])),
            }
            return;
        };
        self.middle(frame.origin, axis);
        // (One cut into pieces is said as the whole it was.)
        let own = self.prep.surface(f);
        let pieces = (0..self.next.len()).filter(|&g| self.prep.surface(g).same_domain(&own, 1e-6)).count();
        if pieces > 1 && self.smooth(f).is_empty() {
            self.across(2.0 * radius, f);
        } else {
            self.say(says, f);
        }
        // The flats that run into it are where its size and its middle put them.
        for (g, _) in self.smooth(f) {
            if self.plane(g).is_some_and(|p| along(self.turn, p.1).is_some()) {
                self.said[g] = true;
            }
        }
    }

    fn low(&self, i: usize) -> f64 {
        let d = axes(self.turn)[i];
        let p = &self.prep;
        [p.lo.x * d.x + p.lo.y * d.y + p.lo.z * d.z, p.hi.x * d.x + p.hi.y * d.y + p.hi.z * d.z].into_iter().fold(f64::INFINITY, f64::min)
    }

    /// A flat face not square to the views: a cut edge, or one with its ends placed.
    fn slanted(&mut self, f: usize, n: Vec3, cut: Option<&str>) {
        if let Some(c) = cut {
            return self.say(format!("{c} x 45°"), f);
        }
        let t = axes(self.turn);
        let flat: Vec<usize> = (0..3).filter(|&i| n.dot(t[i]).abs() < 1e-6).collect();
        if let [seen] = flat[..] {
            let [a, b] = [0, 1, 2].into_iter().filter(|i| *i != seen).collect::<Vec<_>>()[..] else { return };
            let (p, q) = (self.reach(f, t[a]), self.reach(f, t[b]));
            let (la, lb) = (p.1 - p.0, q.1 - q.0);
            let square = |d: usize| self.next[f].iter().any(|x| self.plane(x.0).is_some_and(|p| along(self.turn, p.1) == Some(d)));
            if la.max(lb) <= 3.0 && square(a) && square(b) {
                let says = if (la - lb).abs() < 0.01 { format!("{} x 45°", num(la)) } else { format!("CHAMFER {} x {}", num(la), num(lb)) };
                return self.say(says, f);
            }
            for (d, r) in [(a, p), (b, q)] {
                self.place(d, r.0, Some(seen), false);
                self.place(d, r.1, Some(seen), false);
            }
        } else {
            for p in self.edges(f).into_iter().flat_map(|e| self.ends(e)).collect::<Vec<_>>() {
                (0..3).for_each(|d| self.place(d, p.dot(t[d]), None, false));
            }
        }
        self.said[f] = true;
    }

    /// What is repeated all round something, at angles no view is square to: one of it has its sizes.
    fn repeats(&mut self, part: &PartModel) {
        let t = axes(self.turn);
        for ft in &part.features {
            let mut each: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
            for (f, face) in self.prep.body.faces.iter().enumerate().filter(|(_, x)| x.tag.feature == ft.name) {
                each.entry(face.tag.instance).or_default().push(f);
            }
            let slanted = |s: &Finder, f: usize| match s.prep.surface(f) {
                Surface::Plane { frame } | Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } => along(s.turn, frame.z).is_none(),
                _ => true,
            };
            let all: Vec<&Vec<usize>> = each.values().collect();
            let m = all.len();
            if m < 3 || !all.iter().any(|x| x.iter().any(|f| !self.said[*f] && slanted(self, *f))) {
                continue;
            }
            let ends = |s: &Finder, x: &[usize]| -> Vec<Vec3> {
                // (Where the edges of something round begin says nothing: its axis does.)
                let rolled = |f: &usize| matches!(s.prep.surface(*f), Surface::Cylinder { .. } | Surface::Cone { .. });
                let corner = |e: &usize| !s.prep.edge_faces[*e].iter().any(rolled);
                let mut p: Vec<Vec3> = x.iter().flat_map(|f| s.edges(*f)).filter(corner).flat_map(|e| s.ends(e)).collect();
                for f in x {
                    match s.prep.surface(*f) {
                        Surface::Cylinder { frame, radius } => p.extend([frame.origin, frame.origin + frame.z * (1.0 + radius)]),
                        Surface::Cone { frame, half_angle, .. } => p.extend([frame.origin, frame.origin + frame.z * (1.0 + half_angle)]),
                        Surface::Plane { frame } if !s.edges(*f).iter().any(corner) => p.push(frame.origin),
                        _ => {}
                    }
                }
                p.sort_by(|a, b| (a.x, a.y, a.z).partial_cmp(&(b.x, b.y, b.z)).unwrap_or(std::cmp::Ordering::Equal));
                p.dedup_by(|a, b| a.distance(*b) < 1e-6);
                p
            };
            let pts: Vec<Vec<Vec3>> = all.iter().map(|x| ends(self, x)).collect();
            if pts.iter().any(|p| p.len() != pts[0].len() || p.is_empty()) {
                continue;
            }
            let mean = |p: &[Vec3]| p.iter().fold(v3(0.0, 0.0, 0.0), |a, b| a + *b) / p.len() as f64;
            let mids: Vec<Vec3> = pts.iter().map(|p| mean(p)).collect();
            let c = mean(&mids);
            let step = std::f64::consts::TAU / m as f64;
            let about = (0..3).find(|&d| {
                let turned = |p: Vec3, a: f64| {
                    let v = p - c;
                    let h = t[d] * v.dot(t[d]);
                    c + h + (v - h) * a.dcos() + t[d].cross(v - h) * a.dsin()
                };
                // (Off the middle it goes round, or it stays where it is however far it is turned.)
                let arm = mids[0] - c;
                (arm - t[d] * arm.dot(t[d])).length() > 1e-3 && (1..m).all(|k| {
                    let to = turned(mids[0], k as f64 * step);
                    let Some(j) = (0..m).find(|&j| mids[j].distance(to) < 0.02) else { return false };
                    pts[0].iter().all(|p| { let q = turned(*p, k as f64 * step); pts[j].iter().any(|x| x.distance(q) < 0.02) })
                })
            });
            let Some(d) = about else { continue };
            // The one squarest to the views, or with a callout, says it for all.
            let square = |x: &Vec<usize>| x.iter().filter(|f| self.said[**f] || !slanted(self, **f)).count();
            let one = (0..m).max_by_key(|&i| (square(all[i]), std::cmp::Reverse(i))).unwrap_or(0);
            let others: Vec<usize> = all.iter().enumerate().filter(|(i, _)| *i != one).flat_map(|(_, x)| x.iter().copied()).collect();
            others.iter().for_each(|&f| self.said[f] = true);
            self.middle(c, d);
            let at: Vec<String> = (0..3).filter(|i| *i != d).map(|i| format!("{} {}", ["X", "Y", "Z"][i], num(c.dot(t[i]) - self.low(i)))).collect();
            // (Holes by how wide they are; other things by their name.)
            let mut wide: Vec<f64> = all[one].iter().filter_map(|f| if let Surface::Cylinder { radius, .. } = self.prep.surface(*f) { Some(2.0 * radius) } else { None }).collect();
            wide.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
            let what = if let [w] = wide[..] { format!("Ø{}", num(w)) } else { ft.name.replace('_', " ").to_uppercase() };
            let round = format!("{}, AT {}", at.join(", "), ["X", "Y", "Z"][d]);
            let along = c.dot(t[d]) - self.low(d);
            match self.rings.iter_mut().find(|r| r.0 == what && r.1 == m && r.2 == round) {
                Some(r) => r.3.push(along),
                None => self.rings.push((what, m, round, vec![along])),
            }
        }
    }

    /// What was found of a kind, a note for each kind.
    fn note_kinds(&mut self) {
        let mut notes = Vec::new();
        for (what, m, round, along) in std::mem::take(&mut self.rings) {
            let along: Vec<String> = along.into_iter().map(num).collect();
            let each = if along.len() > 1 { "ONE OF EACH" } else { "ONE" };
            notes.push(format!("{m}x {what} EQUALLY SPACED ALL ROUND {round} {}; {each} HAS ITS SIZES", listed(&along)));
        }
        // (All on the same axes, together.)
        let mut slants: Vec<(Vec<String>, [f64; 3], Vec<String>)> = Vec::new();
        for (d, way, at) in std::mem::take(&mut self.slants) {
            let d = format!("Ø{}", num(d));
            match slants.iter_mut().find(|s| s.1 == way && s.2 == at) {
                Some(s) => s.0.push(d),
                None => slants.push((vec![d], way, at)),
            }
        }
        for (d, way, at) in slants {
            let (count, axis) = if at.len() > 1 { (format!("{}x ", at.len()), "AXES") } else { (String::new(), "AXIS") };
            notes.push(format!("{count}{} ALONG ({}), {axis} THROUGH {}", listed(&d), way.map(|w| format!("{w}")).join(", "), listed(&at)));
        }
        if !notes.is_empty() {
            self.out.notes.push(sections::XYZ.into());
            self.out.notes.extend(notes);
        }
    }

    /// Faces of these that touch, together.
    fn touching(&self, faces: &[usize]) -> Vec<Vec<usize>> {
        let mut left: std::collections::BTreeSet<usize> = faces.iter().copied().collect();
        let mut out = Vec::new();
        while let Some(f) = left.pop_first() {
            let (mut set, mut todo) = (vec![f], vec![f]);
            while let Some(f) = todo.pop() {
                for n in &self.next[f] {
                    if left.remove(&n.0) {
                        set.push(n.0);
                        todo.push(n.0);
                    }
                }
            }
            out.push(set);
        }
        out
    }
}

impl Cover {
    /// `called`: those of `rounds` that have a callout of their own; `turned`: whose steps are given
    /// along the front view.
    pub fn of(prep: &Prep, part: &PartModel, rounds: &[Round], turn: Turn, called: &dyn Fn(&Round) -> bool, turned: &dyn Fn(&Round) -> bool, whole: &dyn Fn(&Round) -> bool) -> Cover {
        let n = prep.body.faces.len();
        let mut next = vec![Vec::new(); n];
        for (e, fs) in prep.edge_faces.iter().enumerate() {
            if let [a, b] = fs[..]
                && a != b
            {
                next[a].push((b, e, prep.smooth[e]));
                next[b].push((a, e, prep.smooth[e]));
            }
        }
        let mut round = vec![Vec::new(); n];
        for (e, fs) in prep.edge_faces.iter().enumerate() {
            for (_, f) in fs.iter().enumerate().filter(|(i, f)| !fs[..*i].contains(f)) {
                round[*f].push(e);
            }
        }
        let mut s = Finder { prep, turn, next, round, said: vec![false; n], slants: Vec::new(), rings: Vec::new(), out: Cover { places: Vec::new(), says: Vec::new(), notes: Vec::new(), named: Vec::new(), free: Vec::new() } };
        let t = axes(turn);

        // Said in words. (Lettering that differs in nothing but what it says, together.)
        let mut letters: Vec<([String; 2], Vec<String>)> = Vec::new();
        let mut figtree = false;
        let mut before = 0.0;
        for ft in &part.features {
            let grown = ft.volume.map(|v| v - std::mem::replace(&mut before, v));
            let tag = |f: usize| &prep.body.faces[f].tag;
            let mine = |f: &usize| tag(*f).feature == ft.name;
            let title = ft.name.replace('_', " ").to_uppercase();
            let made = part.mechs.iter().find(|m| m.feature == ft.name && !m.cutting);
            if let Some(g) = &gear_of(part, ft) {
                let teeth: Vec<usize> = (0..n).filter(mine).filter(|f| toothed(&tag(*f).role)).collect();
                if !teeth.is_empty() {
                    teeth.iter().for_each(|&f| s.said[f] = true);
                    s.out.notes.push(gear_note(&ft.name, g));
                    // Where its middle is, unless it is all of the part.
                    let on = teeth.iter().find_map(|&f| if let (Surface::Cylinder { frame, .. }, true) = (prep.surface(f), tag(f).role.starts_with("root")) { Some(frame) } else { None });
                    let size = prep.hi - prep.lo;
                    let d = 2.0 * g.ra().max(g.rim / 2.0);
                    if let Some(frame) = on.or(made.map(|m| m.frame)).filter(|_| g.kind != GearKind::Rack)
                        && let Some(axis) = along(turn, frame.z)
                        && (0..3).filter(|i| *i != axis).any(|i| (t[i].dot(size).abs() - d).abs() > 0.03 * d)
                    {
                        s.middle(frame.origin, axis);
                    }
                }
                continue;
            }
            let is = |w: &[&str]| w.iter().any(|w| ft.summary.starts_with(w));
            // (A thread shown as a plain cylinder has its sizes as any other has, and its name.)
            let plain = is(&["thread"]) && ft.summary.contains("cosmetic");
            let boxed = is(&["text \""]) || ft.summary.contains("wrapped ");
            if boxed || is(&["knurl", "dimples", "bumps", "thread", "compression spring", "torsion spring"]) {
                let all: Vec<usize> = (0..n).filter(mine).collect();
                if !plain {
                    all.iter().for_each(|&f| s.said[f] = true);
                }
                if !all.is_empty() {
                    let says = words(&ft.summary);
                    // (Which way it reads is in the views.)
                    let says = says.split(" (READS").next().unwrap_or(&says);
                    let quotes: Vec<&str> = says.split('"').collect();
                    if let (true, [head, text, tail]) = (is(&["text"]), &quotes[..]) {
                        figtree |= !ft.summary.contains(" font ");
                        let how = if grown.is_some_and(|g| g < 0.0) { ", CUT IN " } else { ", RAISED " };
                        let key = [head.to_string(), tail.replacen(" H", how, 1)];
                        let text = format!("\"{text}\"");
                        match letters.iter_mut().find(|l| l.0 == key) {
                            Some(l) => l.1.push(text),
                            None => letters.push((key, vec![text])),
                        }
                    } else {
                        s.out.notes.push(format!("{title}: {says}"));
                    }
                    // Where letters are: the box round them.
                    if let (true, Some((lo, hi))) = (boxed, ft.extent) {
                        // (Looked at from in front; how deep they are is in the words.)
                        let mut faced = v3(0.0, 0.0, 0.0);
                        for (tri, f) in prep.mesh.triangles.iter().zip(&prep.mesh.tri_face) {
                            if all.contains(&f.ix()) && !tag(f.ix()).role.starts_with("side") {
                                let [a, b, c] = tri.map(|i| prep.mesh.positions[i as usize]);
                                faced = faced + (b - a).cross(c - a);
                            }
                        }
                        let thin = (0..3).max_by(|a, b| t[*a].dot(faced).abs().total_cmp(&t[*b].dot(faced).abs())).unwrap_or(0);
                        for d in (0..3).filter(|d| *d != thin) {
                            let of = |p: Vec3| p.dot(t[d]);
                            s.place(d, of(lo).min(of(hi)), Some(thin), false);
                            s.place(d, of(lo).max(of(hi)), Some(thin), false);
                        }
                    }
                }
            } else if ft.summary.contains(" core cell ") {
                s.out.notes.push(format!("{title}: {}", words(ft.summary.split(" (").next().unwrap_or(&ft.summary))));
            }
        }

        for ([head, tail], all) in letters {
            s.out.notes.push(format!("{head}{}{tail}", listed(&all)));
        }
        if figtree {
            s.out.notes.push("LETTERS ARE IN THE FIGTREE FONT".into());
        }

        s.out.named = s.said.clone();
        s.repeats(part);
        // Holes, bosses and turned steps.
        for rd in rounds.iter().filter(|rd| !rd.faces.iter().all(|f| s.out.named[*f])).collect::<Vec<_>>() {
            let (call, steps) = (called(rd), turned(rd));
            if !call && !steps {
                continue;
            }
            let Some(axis) = along(turn, rd.dir) else { continue };
            let touches = |s: &Finder, f: usize| s.next[f].iter().any(|x| rd.faces.contains(&x.0));
            // Diameters its callout has.
            let mut dias: Vec<f64> = if steps { rd.steps().iter().map(|x| x.0).collect() } else { rd.dia.into_iter().chain(rd.cbore.map(|c| c.0)).collect() };
            for (c, faces) in rd.cyls.iter().zip(&rd.cyl_faces) {
                let d = 2.0 * c.0;
                if !dias.iter().any(|x| (x - d).abs() < 1e-3) {
                    if c.3 < 0.55 {
                        continue;
                    }
                    dias.push(d);
                    faces.iter().for_each(|&f| s.across(d, f));
                }
                faces.iter().for_each(|&f| s.said[f] = true);
            }
            rd.csk_faces.iter().for_each(|&f| s.said[f] = true);
            // The floors its depths say, and the ends of a turned part's steps.
            let mut at: Vec<f64> = Vec::new();
            if steps {
                at.extend(&rd.breaks);
            } else if rd.concave {
                at.extend(if rd.open.0 { None } else { Some(rd.h0) });
                at.extend(if rd.open.1 { None } else { Some(rd.h1) });
                if rd.cbore.is_some() {
                    at.extend([rd.cbore_h.0, rd.cbore_h.1].iter().filter(|h| (**h - rd.h0).abs() > 1e-3 && (**h - rd.h1).abs() > 1e-3));
                }
            }
            for f in 0..n {
                if let Some((o, z)) = s.plane(f)
                    && z.dot(rd.dir).abs() > 1.0 - 1e-9
                    && at.iter().any(|h| (o.dot(rd.dir) - h).abs() < 1e-3)
                    && touches(&s, f)
                {
                    s.said[f] = true;
                }
            }
            if !whole(rd) {
                s.middle(rd.o, axis);
            }
        }

        // The rest, one by one: cylinders first, as flats follow from them.
        let cut = |f: usize, what: &str| -> Option<String> {
            let ft = part.features.iter().find(|x| x.name == prep.body.faces[f].tag.feature)?;
            let size = ft.summary.strip_prefix(what)?.trim_start().split([' ', ',']).next()?;
            size.parse::<f64>().ok().map(num)
        };
        for f in 0..n {
            if let (false, Surface::Cylinder { frame, radius }) = (s.said[f], prep.surface(f)) {
                s.cylinder(f, frame, radius);
            }
        }
        let mut free = Vec::new();
        for f in 0..n {
            if s.said[f] {
                continue;
            }
            match prep.surface(f) {
                Surface::Plane { frame } => match along(turn, frame.z) {
                    Some(d) => {
                        s.place(d, frame.origin.dot(t[d]), None, false);
                        s.said[f] = true;
                    }
                    None => s.slanted(f, frame.z, cut(f, "chamfer").as_deref()),
                },
                Surface::Cylinder { .. } => {}
                Surface::Cone { frame, half_angle, .. } => {
                    let rp = ploceus_kernel::round_place(prep.body, &[FaceId(f as u32)]);
                    let (Some(rp), Some(axis)) = (rp, along(turn, frame.z)) else {
                        match cut(f, "chamfer") {
                            Some(c) => s.say(format!("{c} x 45°"), f),
                            None => free.push(f),
                        }
                        continue;
                    };
                    let (ra, rb) = (rp.radius_at(rp.h0), rp.radius_at(rp.h1));
                    let (dr, dh) = ((ra - rb).abs(), (rp.h1 - rp.h0).abs());
                    if let Some(c) = cut(f, "chamfer") {
                        s.say(format!("{c} x 45°"), f);
                    } else if dr.max(dh) <= 3.0 && s.next[f].iter().any(|x| s.plane(x.0).is_some()) && (half_angle.abs().to_degrees() - 45.0).abs() < 0.01 {
                        s.say(format!("{} x 45°", num(dr)), f);
                    } else {
                        s.say(format!("CONE Ø{} TO Ø{}", num(2.0 * ra.max(rb)), num(2.0 * ra.min(rb))), f);
                        s.middle(frame.origin, axis);
                        for h in [rp.h0, rp.h1] {
                            s.place(axis, (rp.axis.origin + rp.axis.z * h).dot(t[axis]), None, false);
                        }
                    }
                }
                Surface::Torus { frame, major, minor } => {
                    if s.between(f) || cut(f, "fillet").is_some() {
                        s.say(format!("R{}", num(minor)), f);
                    } else if let Some(axis) = along(turn, frame.z) {
                        s.say(format!("R{} ON Ø{}", num(minor), num(2.0 * major)), f);
                        s.middle(frame.origin, axis);
                        s.place(axis, frame.origin.dot(t[axis]), None, true);
                    } else {
                        free.push(f);
                    }
                }
                Surface::Sphere { frame, radius } => {
                    if s.between(f) || cut(f, "fillet").is_some() {
                        s.say(format!("R{}", num(radius)), f);
                    } else {
                        s.say(format!("SØ{}", num(2.0 * radius)), f);
                        (0..3).for_each(|d| s.place(d, frame.origin.dot(t[d]), None, true));
                    }
                }
                Surface::Spline(_) => match cut(f, "fillet") {
                    Some(r) => s.say(format!("R{r}"), f),
                    None => free.push(f),
                },
            }
        }
        s.out.free = s.touching(&free);
        s.note_kinds();
        for i in 0..s.out.says.len() {
            let x = &s.out.says[i];
            s.out.says[i].count = if x.round {
                let mut own: Vec<Surface> = Vec::new();
                for f in &x.faces {
                    let q = prep.surface(*f);
                    if !own.iter().any(|o| o.same_domain(&q, 1e-6)) {
                        own.push(q);
                    }
                }
                own.len()
            } else {
                s.touching(&x.faces).len()
            };
        }
        s.out
    }

    /// Where each saying can point in a view: at its faces where they are seen from the side.
    pub fn aims(&self, prep: &Prep, view: View) -> Vec<Vec<Aim>> {
        let basis @ (r, u, t) = view.basis();
        let mut of: HashMap<usize, usize> = HashMap::new();
        for (i, s) in self.says.iter().enumerate() {
            of.extend(s.faces.iter().map(|f| (*f, i)));
        }
        if of.is_empty() {
            return self.says.iter().map(|_| Vec::new()).collect();
        }
        let mut at: std::collections::BTreeMap<usize, Vec<(Vec2, Vec2, Vec3)>> = Default::default();
        for (tri, f) in prep.mesh.triangles.iter().zip(&prep.mesh.tri_face) {
            if !of.contains_key(&f.ix()) {
                continue;
            }
            // A corner on the outline will do; a face all on it is best pointed at in its middle.
            let p = tri.map(|i| prep.mesh.positions[i as usize]);
            let (free, flat) = (matches!(prep.body.surface_of(*f), Surface::Spline(_)), (p[1] - p[0]).cross(p[2] - p[0]).normalized());
            for q in [(p[0] + p[1] + p[2]) / 3.0, (p[0] + p[1]) / 2.0, (p[1] + p[2]) / 2.0, (p[2] + p[0]) / 2.0, p[0], p[1], p[2]] {
                // (Finding a point again on a surface drawn through points is slow: its triangle will do.)
                let n = if free { flat } else { prep.normal_at(f.ix(), q) };
                if n.dot(t).abs() < if free { 0.06 } else { 0.02 } {
                    at.entry(f.ix()).or_default().push((v2(q.dot(r), q.dot(u)), v2(n.dot(r), n.dot(u)), q));
                }
            }
        }
        let occ = Occ::new(&prep.mesh, basis);
        let mut out: Vec<Vec<Aim>> = self.says.iter().map(|_| Vec::new()).collect();
        for (f, all) in at {
            let mean = all.iter().fold(v2(0.0, 0.0), |m, a| m + a.1);
            let hidden = |q: Vec3| occ.hidden_robust(v3(q.dot(r), q.dot(u), q.dot(t)), 0.02 + 2e-4 * prep.diag, 1e-3 * prep.diag);
            // The middle of its bend, in front if any of it is.
            let mut by: Vec<&(Vec2, Vec2, Vec3)> = all.iter().collect();
            by.sort_by(|a, b| b.1.dot(mean).total_cmp(&a.1.dot(mean)));
            let best = by.iter().take(24).find(|a| !hidden(a.2)).copied();
            let (a, behind) = best.map_or((by[0], true), |a| (a, false));
            // (An arc is one only where it is looked at along its axis.)
            let as_is = match prep.surface(f) {
                Surface::Cylinder { frame, .. } if frame.z.dot(t).abs() < 0.99 => 0.1,
                _ => 1.0,
            };
            out[of[&f]].push((a.0, a.1, behind, as_is));
        }
        out
    }
}
