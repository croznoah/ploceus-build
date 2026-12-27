//! What a part's page has only for material it does not need: how much that is against what a check
//! allows, a slider that takes it away in the view (never in the design), how the part does without
//! it, holes that would take some of it, and what all that assumes.
use super::answers::{Answer, figures, times};
use super::opening::Plan;
use super::panel::*;
use super::strength;
use super::study::{self, Asked, Told};
use super::tested::{self, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use crate::cells::Cell;
use field::Field;
use std::collections::HashMap;
use std::sync::Arc;

pub(super) const TAKE: &str = "Take away what is not needed";
/// Holes that take less than this of a part are not worth the cut.
const WORTH: f64 = 0.05;

/// A part without some of its material: how much is gone (of 1), and how many times as stressed
/// and as bent it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub gone: f64,
    pub stress: f64,
    pub bend: f64,
}

/// Round holes that were cut, and the part solved again with them.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    /// Across, mm, the largest first.
    pub sizes: Vec<f64>,
    /// The way they go: "from front to back".
    pub way: &'static str,
    pub weighs: f64,
    pub safety: f64,
    /// How much of what is left is still not needed, where a check wants less than there is.
    pub leaves: Option<f64>,
}

impl Cut {
    pub fn worth(&self) -> bool {
        self.weighs <= 1. - WORTH
    }
}

/// What a part can do without.
#[derive(Clone, Debug)]
pub struct Spared {
    /// Of 1; and how much of it the slider can take before the part comes apart.
    pub can: f64,
    pub goes: f64,
    pub has: f64,
    pub wanted: f64,
    pub grams: Option<f64>,
    /// How far it bends as it is, mm.
    pub far: Option<f64>,
    /// From all of it there to all that can go gone.
    pub states: Vec<State>,
    pub cut: Option<Cut>,
    pub way: &'static str,
    pub cases: usize,
}

impl Spared {
    /// How much is best taken: as much as goes before the part is a tenth weaker or bends a
    /// quarter further. (Up to there it was next to idle; from there on each gram costs.)
    fn best(&self) -> f64 {
        let fine = |x: State| x.stress <= 1. / 0.9 && x.bend <= 1.25;
        let k = (0..=200).take_while(|k| fine(self.at(*k as f64 / 200. * self.goes))).last().unwrap_or(0);
        k as f64 / 200. * self.goes
    }
    fn at(&self, gone: f64) -> State {
        let i = self.states.partition_point(|s| s.gone < gone).clamp(1, self.states.len().max(2) - 1);
        let (Some(p), Some(q)) = (self.states.get(i - 1), self.states.get(i)) else { return State { gone, stress: 1., bend: 1. } };
        let k = ((gone - p.gone) / (q.gone - p.gone).max(1e-9)).clamp(0., 1.);
        State { gone, stress: p.stress + k * (q.stress - p.stress), bend: p.bend + k * (q.bend - p.bend) }
    }
}

/// The solve's steps up to the one it kept. (It goes too far, and back, before it stops.)
pub(super) fn states(r: &ploceus_sim::lighten::Lightened) -> Vec<State> {
    let mut out: Vec<State> = r.steps.iter().filter(|s| s.kept >= r.kept - 1e-9).map(|s| State { gone: 1. - s.kept, stress: s.stress, bend: s.bend }).collect();
    out.sort_by(|a, b| a.gone.total_cmp(&b.gone));
    // (Of two at one size the later has settled.)
    let mut kept: Vec<State> = vec![];
    for s in out {
        match kept.last_mut() {
            Some(l) if s.gone - l.gone < 0.005 && l.gone > 0. => *l = s,
            _ => kept.push(s),
        }
    }
    kept
}

pub(super) fn way(along: Vec3) -> &'static str {
    let a = along.abs();
    if a.max_element() < 0.99 {
        ""
    } else if a.x > 0.9 {
        "from side to side"
    } else if a.y > 0.9 {
        "from front to back"
    } else {
        "from top to bottom"
    }
}

// ---------------------------------------------------------------- taking it away

/// The part as its material goes, from the middle of what is not needed out to its edge.
pub(super) struct Going {
    plan: Plan,
    /// How far each corner is inside of what goes, mm (less than nothing: it stays).
    deep: Vec<f32>,
    tets: Vec<[u32; 4]>,
    skin: Vec<[u32; 3]>,
    /// The part's own surface: the corners of each piece of it, and what is half way between them.
    faces: Vec<[u32; 6]>,
    sides: Vec<Vec<u32>>,
    /// Where it is held and pushed.
    must: Vec<bool>,
    /// How deep it is taken to for so much of the part gone (0..1).
    steps: Vec<(f32, f32)>,
    now: f32,
}

/// The sides of a tetrahedron.
const EDGES: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

impl Going {
    pub fn of(r: &ploceus_sim::lighten::Lightened, f: &Field, along: Vec3) -> Option<Going> {
        let (mesh, needed, fixed, can, thick) = (&r.mesh, &r.at_nodes, &r.fixed, 1. - r.kept, r.size as f32);
        let tets: Vec<[u32; 4]> = mesh.tets.iter().map(|e| [e[0], e[1], e[2], e[3]]).collect();
        let at: Vec<Vec3> = f.nodes.iter().map(|n| n.pos).collect();
        let mut size = vec![0f64; at.len()];
        for t in &tets {
            let [a, b, c, d] = t.map(|i| at[i as usize]);
            let v = (b - a).cross(c - a).dot(d - a).abs() as f64 / 24.;
            t.iter().for_each(|&i| size[i as usize] += v);
        }
        let needed: Vec<f32> = needed.iter().map(|x| *x as f32).collect();
        let plan = Plan::of(&at, &tets, fixed, &needed, &size, can, thick, along)?;
        let deep: Vec<f32> = at.iter().map(|p| plan.deep(*p)).collect();
        let all: f64 = size.iter().sum();
        let mut by: Vec<usize> = (0..size.len()).filter(|&i| size[i] > 0.).collect();
        by.sort_by(|&a, &b| deep[b].total_cmp(&deep[a]));
        // No further than it holds together with some width to it. (Of a thin part the solve has no
        // clear shape: most of it is half there.)
        let mut must = vec![false; at.len()];
        tets.iter().zip(fixed).filter(|x| *x.1).for_each(|(e, _)| e.iter().for_each(|&i| must[i as usize] = needed[i as usize] > 0.999));
        let sides = sides(&tets, deep.len());
        let least = holds_at(&sides, &deep, &must, &by) + (0.5 * thick).max(0.75);
        let (mut sum, mut steps) = (0., vec![(0., deep[by[0]])]);
        for &i in &by {
            sum += size[i] / all;
            if sum > can || deep[i] < least {
                break;
            }
            steps.push((sum as f32, deep[i]));
        }
        // (Little of what could go: there is no shape in it, as in a rod.)
        if (steps.last()?.0 as f64) < (0.25 * can).max(0.03) {
            return None;
        }
        let faces = mesh.boundary.iter().map(|b| b.v).collect();
        Some(Going { plan, deep, tets, skin: f.triangles.clone(), faces, sides, must, steps, now: 0. })
    }

    /// How deep it is taken to with so much of it gone.
    fn to(&self, gone: f32) -> f32 {
        let i = self.steps.partition_point(|s| s.0 < gone).clamp(1, self.steps.len() - 1);
        let (p, q) = (self.steps[i - 1], self.steps[i]);
        p.1 + (q.1 - p.1) * ((gone - p.0) / (q.0 - p.0).max(1e-9)).clamp(0., 1.)
    }

    /// The cut that takes so much of it, for a design whose text is `src`: the lines of it, or
    /// where it goes in words. (None: there is next to nothing to cut.)
    pub fn cut(&self, gone: f32, src: &str) -> Option<Result<Vec<String>, String>> {
        let outlines = self.plan.outlines(self.to(gone));
        if outlines.is_empty() {
            return None;
        }
        Some(self.plan.lines(&outlines, src).ok_or_else(|| self.plan.places(&outlines)))
    }
}

/// The nodes beside each one.
fn sides(tets: &[[u32; 4]], nodes: usize) -> Vec<Vec<u32>> {
    let mut out: Vec<Vec<u32>> = vec![vec![]; nodes];
    for e in tets {
        for (i, j) in EDGES {
            out[e[i] as usize].push(e[j]);
            out[e[j] as usize].push(e[i]);
        }
    }
    out
}

/// How deep it is where what has to stay is first all in one piece, taken from the shallowest on.
fn holds_at(sides: &[Vec<u32>], deep: &[f32], must: &[bool], by: &[usize]) -> f32 {
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    let mut up: Vec<u32> = (0..deep.len() as u32).collect();
    let mut there = vec![false; deep.len()];
    let all = by.iter().filter(|&&i| must[i]).count();
    // (How many of those are in each piece.)
    let mut has: Vec<usize> = must.iter().map(|m| *m as usize).collect();
    for &i in by.iter().rev() {
        there[i] = true;
        for &j in sides[i].iter().filter(|&&j| there[j as usize]) {
            let (a, b) = (root(&mut up, i as u32), root(&mut up, j));
            if a != b {
                up[b as usize] = a;
                has[a as usize] += has[b as usize];
            }
        }
        if has[root(&mut up, i as u32) as usize] == all {
            return deep[i];
        }
    }
    f32::INFINITY
}

impl Field {
    /// The most that can be taken of it (0..1).
    pub(super) fn takes(&self) -> f64 {
        self.going.as_ref().and_then(|g| g.steps.last()).map_or(0., |s| s.0 as f64)
    }
    /// Show the part with this much of it gone (0..1). The places it is cut at show their colours too.
    pub(super) fn take(&mut self, gone: f32) {
        let Some(mut g) = self.going.take() else { return };
        if (g.now - gone).abs() > 1e-5 {
            g.now = gone;
            let base = g.deep.len();
            self.nodes.truncate(base);
            self.layers.iter_mut().for_each(|l| l.values.truncate(base));
            self.triangles = g.skin.clone();
            if gone > 0. {
                self.cut_to(&g, g.to(gone));
            }
            self.surfaces.clear();
        }
        self.going = Some(g);
    }

    /// Leave what is no deeper than `to`: the part's own surface there, and where it is cut.
    fn cut_to(&mut self, g: &Going, to: f32) {
        // (Bits that hang on nothing go too.)
        let mut on = g.must.clone();
        let mut next: Vec<u32> = (0..on.len() as u32).filter(|&i| on[i as usize]).collect();
        while let Some(i) = next.pop() {
            for &j in &g.sides[i as usize] {
                if g.deep[j as usize] <= to && !std::mem::replace(&mut on[j as usize], true) {
                    next.push(j);
                }
            }
        }
        let mut deep = g.deep.clone();
        g.tets.iter().flatten().filter(|&&i| !on[i as usize]).for_each(|&i| deep[i as usize] = deep[i as usize].max(to + 1e-3));
        let stays = |i: u32| deep[i as usize] <= to;
        let mut made: HashMap<(u32, u32), u32> = HashMap::new();
        let mut out = Vec::with_capacity(g.skin.len());
        let mut between = |f: &mut Field, a: u32, b: u32| {
            let (a, b) = (a.min(b), a.max(b));
            *made.entry((a, b)).or_insert_with(|| {
                let (x, y) = (deep[a as usize], deep[b as usize]);
                let (p, q) = (f.nodes[a as usize].pos, f.nodes[b as usize].pos);
                let mut k = ((to - x) / (y - x)).clamp(0., 1.);
                // (On the outline itself, not where a straight line between the two would have it.)
                if x == g.deep[a as usize] && y == g.deep[b as usize] {
                    let (mut lo, mut hi) = (0f32, 1f32);
                    for _ in 0..12 {
                        k = 0.5 * (lo + hi);
                        if (g.plan.deep(p.lerp(q, k)) <= to) == (x <= to) { lo = k } else { hi = k }
                    }
                }
                let pos = p.lerp(q, k);
                f.nodes.push(field::Node { pos, displacement: Vec3::ZERO, values: [0.; 2] });
                f.layers.iter_mut().for_each(|l| {
                    let v = l.values[a as usize] + k * (l.values[b as usize] - l.values[a as usize]);
                    l.values.push(v);
                });
                f.nodes.len() as u32 - 1
            })
        };
        // The outside, clipped.
        for &[a, b, c, ab, bc, ca] in &g.faces {
            match [a, b, c].iter().filter(|&&i| stays(i)).count() {
                0 => {}
                3 => out.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]),
                _ => {
                    let mut ring: Vec<u32> = Vec::with_capacity(5);
                    let mut first = 0;
                    for (a, b, half) in [(a, b, ab), (b, c, bc), (c, a, ca)] {
                        if stays(a) {
                            ring.push(a);
                        }
                        if stays(a) != stays(b) {
                            first = ring.len();
                            ring.push(between(self, a, b));
                        } else if stays(a) {
                            ring.push(half);
                        }
                    }
                    // (From a place on the cut: the others may be in one line.)
                    ring.rotate_left(first);
                    (2..ring.len()).for_each(|k| out.push([ring[0], ring[k - 1], ring[k]]));
                }
            }
        }
        // And what shows where it is cut, facing out of what is left.
        for c in &g.tets {
            let (over, under): (Vec<u32>, Vec<u32>) = c.iter().partition(|&&i| stays(i));
            if over.is_empty() || under.is_empty() {
                continue;
            }
            let ring: Vec<u32> = match (over.as_slice(), under.as_slice()) {
                ([a], u) => u.iter().map(|&u| between(self, *a, u)).collect(),
                (o, [u]) => o.iter().map(|&o| between(self, o, *u)).collect(),
                (o, u) => [(0, 0), (0, 1), (1, 1), (1, 0)].iter().map(|&(i, j)| between(self, o[i], u[j])).collect(),
            };
            let mid = |s: &[u32], f: &Field| s.iter().map(|&i| f.nodes[i as usize].pos).sum::<Vec3>() / s.len() as f32;
            let way = mid(&under, self) - mid(&over, self);
            for k in 2..ring.len() {
                let t = [ring[0], ring[k - 1], ring[k]];
                let [a, b, c] = t.map(|i| self.nodes[i as usize].pos);
                out.push(if (b - a).cross(c - a).dot(way) >= 0. { t } else { [t[0], t[2], t[1]] });
            }
        }
        self.triangles = out;
    }
}

// ---------------------------------------------------------------- the page

/// What the page listed last: it stays up until another card's is there.
#[derive(Clone, Default)]
pub(super) struct Sparing {
    part: &'static str,
    of: Option<Asked>,
    lists: Vec<Shown>,
    told: Option<Arc<Told>>,
}

/// The card the page is about: the one picked, or the one its colours are of.
fn picked(sim: &Sim, b: &Build, cards: &[Row]) -> Option<usize> {
    let all = || cards.iter().filter_map(|r| if let Pick::Check(i) = r.pick { Some(i) } else { None });
    let shown = |i: &usize| matches!(&sim.source, Some(Source::Study(a)) if study::of_check(b, *i).as_ref() == Some(a));
    sim.subject.filter(|i| all().any(|j| j == *i)).or_else(|| all().find(shown)).or_else(|| all().next())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &Answer, mut told: Option<&Arc<Told>>) {
    let b = frame.build;
    let cards: Vec<Row> = p.blocks.iter().filter(|x| x.title == tested::SPARES).flat_map(|x| x.rows.clone()).collect();
    let mut on = picked(sim, b, &cards);
    let asked = if told.is_some() { sim.wants_card.take() } else { None };
    if !cards.is_empty()
        && let Some(i) = parts::load_cards(ui, t, &cards, on.map(Pick::Check)).and_then(|p| if let Pick::Check(i) = p { Some(i) } else { None }).or(asked)
        && on != Some(i)
        && let Some(asks) = study::of_check(b, i)
    {
        sim.pick_check(i, asks, widgets::now(ui));
        on = Some(i);
        // (What is there stays until the other is.)
        told = None;
        ui.ctx().request_repaint();
    }
    let of = match &sim.source {
        Some(Source::Study(x)) if x.part == p.part => Some(x.clone()),
        _ => None,
    };
    if of.is_some() && refused(ui, t, sim) {
        return;
    }
    if let (Some(f), Some(of), Some(s)) = (told, of, told.and_then(|f| f.spare.as_ref())) {
        let lists = lists(p.how, on.and_then(|i| cards.iter().find(|r| r.pick == Pick::Check(i))), s);
        let same = sim.sparing.part == p.part;
        vibration::put(&mut sim.sparing.lists, lists, None, same);
        // (Made lighter since, there is another cut to choose, from nothing on.)
        let was = sim.sparing.told.as_ref().and_then(|f| f.spare.as_ref()).and_then(|s| s.grams);
        if same && was.zip(s.grams).is_some_and(|(a, b)| (a - b).abs() > 1e-3 * a) {
            sim.gone = 0.;
        }
        (sim.sparing.part, sim.sparing.of, sim.sparing.told) = (p.part, Some(of), Some(f.clone()));
    }
    let now = sim.sparing.clone();
    let Some(s) = now.told.as_ref().and_then(|f| f.spare.as_ref()).filter(|_| now.part == p.part) else {
        let r = parts::boxed(ui, t, parts::PLACE);
        widgets::spinner(ui, r.left_center() + vec2(19., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, "Working out what it needs…", sans(13., 500), t.text2);
        ui.add_space(8.);
        return;
    };
    if s.goes > 0. {
        take(ui, t, sim, s);
    }
    let look = sim.look;
    vibration::shown(ui, t, sim, p.part, &now.lists);
    // (A hole is seen on the part as it is.)
    if sim.look != look {
        sim.gone = 0.;
    }
    for (n, x) in p.blocks.iter().filter(|x| x.title != tested::SPARES).enumerate() {
        parts::block(ui, t, sim, frame, a, x, n == 0 && cards.is_empty());
    }
    if let Some(of) = &now.of {
        rest(ui, t, sim, b, of, s);
    }
}

/// How the part does with that much of it gone: what each is as it is, and then. (Of a part really
/// cut that far it comes near the start to within a tenth. Later it is weaker than that by up to a
/// third, as what is half gone in the solve holds next to nothing: so "about", to two figures.)
fn without(s: &Spared, gone: f64) -> Vec<(&'static str, String)> {
    let x = s.at(gone);
    let about = |v: f64| {
        let k = 10f64.powi(1 - v.max(1e-9).log10().floor() as i32);
        (v * k).round() / k
    };
    let to = |was: String, is: String| if gone < 0.005 || was == is { was } else { format!("{was} → {is}") };
    let mut out = vec![];
    if let Some(g) = s.grams {
        out.push(("Weight", to(format!("{} g", figures(g)), format!("{} g", figures(g * (1. - gone))))));
    }
    out.push(("Safety factor", if x.stress > 1.03 { to(times(s.has), format!("about {}", times(about(s.has / x.stress)))) } else { times(s.has) }));
    if let Some(mm) = s.far {
        out.push(("Deflection", to(format!("{} mm", figures(mm)), format!("about {} mm", figures(about(mm * x.bend))))));
    }
    out
}

/// The slider, and under it how the part does without what it has taken.
fn take(ui: &mut Ui, t: &Theme, sim: &mut Sim, s: &Spared) {
    const PAD: f32 = 12.;
    const SLIDE: f32 = 48.;
    const ROW: f32 = 34.;
    let gone = sim.gone as f64 * s.goes;
    let short = sim.gone >= 1. && s.goes < 0.9 * s.can;
    let best = s.best();
    strength::headed(ui, t, TAKE, (percent(best) > 0.).then(|| format!("Recommended: {}%", percent(best))));
    let rows = without(s, gone);
    let r = parts::boxed(ui, t, SLIDE + ROW * rows.len() as f32 + 4.);
    let slide = Rect::from_min_max(r.min + vec2(PAD, 0.), pos2(r.right() - PAD - 46., r.top() + SLIDE));
    crate::slider::show(ui, slide, ui.scope_id().with("take"), &mut sim.gone, &crate::slider::Look { best: (percent(best) > 0.).then_some(((best / s.goes) as f32, parts::hue(t, How::Passes), parts::hue(t, How::Close))), ..Default::default() });
    let p = ui.painter();
    // (In the colour of where the knob is; with nothing taken there is nothing to say of it.)
    let shade = match percent(gone) {
        0. => t.text,
        x if x <= percent(best) => parts::said(t, How::Passes),
        _ => parts::said(t, How::Close),
    };
    p.text(pos2(r.right() - PAD, slide.center().y), Align2::RIGHT_CENTER, format!("{}%", percent(gone)), sans(13., 600), shade);
    widgets::hline(p, r.left() + 1., r.right() - 1., r.top() + SLIDE, t.line);
    for (i, (name, value)) in rows.iter().enumerate() {
        let y = r.top() + SLIDE + 2. + ROW * (i as f32 + 0.5);
        p.text(pos2(r.left() + PAD, y), Align2::LEFT_CENTER, *name, sans(13., 500), t.text);
        p.text(pos2(r.right() - PAD, y), Align2::RIGHT_CENTER, value, sans(13., 600), t.text);
    }
    // (It says why where it stops well before all that is not needed.)
    grow(ui, ("take", "short"), short, false, |ui| {
        ui.add_space(6.);
        ui.add(egui::Label::new(egui::RichText::new("Any more and it comes apart.").font(sans(12., 400)).color(t.text2)));
    });
    ui.add_space(8.);
}

fn percent(gone: f64) -> f64 {
    (100. * gone).round()
}

/// How much of the part the slider has taken away (of 1), where it shows as any.
pub(super) fn taken(sim: &Sim, part: &str) -> Option<f64> {
    let f = sim.study.result.as_ref().filter(|_| matches!(&sim.source, Some(Source::Study(a)) if a.part == part))?;
    Some(sim.gone as f64 * f.told.as_ref()?.spare.as_ref()?.goes).filter(|g| percent(*g) > 0.)
}

/// What asks the agent for that very cut: its outline as lines of the design, what it comes to
/// and what it has to keep.
pub(super) fn asks(sim: &Sim, frame: &Frame<'_>, part: &str) -> Option<String> {
    let gone = taken(sim, part)?;
    let f = sim.study.result.as_ref()?;
    let title = frame.build.design.as_ref().map(|d| d.0.replace('_', " ")).unwrap_or_else(|| frame.project.title.clone());
    Some(prompt(f.told.as_ref()?.spare.as_ref()?, gone, f.going.as_ref()?.cut(gone as f32, frame.text), part, &title))
}

/// (The outline is where the material can go, not how it should look: that is the agent's to draw.)
fn prompt(s: &Spared, gone: f64, cut: Option<Result<Vec<String>, String>>, part: &str, title: &str) -> String {
    let weighs = s.grams.map(|g| format!(", from {} g to about {} g", figures(g), figures(g * (1. - gone)))).unwrap_or_default();
    let through = if s.way.is_empty() { "straight through".into() } else { format!("straight through {}", s.way) };
    let how = match cut {
        Some(at) => {
            let (is, at) = match at {
                Ok(l) => (if l.len() == 1 { "This is the outline I set, as a line of the part" } else { "These are the outlines I set, as lines of the part" }, l.join("\n")),
                Err(at) => ("This is the outline I set, as points of the part", at),
            };
            format!("{is}:\n\n{at}\n\nUse it as a guide, not point by point. Draw a cleaner version from simple shapes that suit the part: straight edges in line with its sides, rounded corners, circles or slots. Keep it close to that outline and about as large, cut {through}.")
        }
        // (So little that no opening is worth a line.)
        None => format!("Cut it {through}, where its loads need it least, in simple shapes that suit the part."),
    };
    format!(
        "Take about {}% of the material away from `{part}` in {title}{weighs}, as I set it in Checks. {how}\n\nThe safety factor has to stay at least {}. Leave the places where it is held and loaded, and everything else, as they are. Then check it, and tell me the new weight and safety factor.",
        percent(gone),
        times(s.wanted)
    )
}

/// What goes under the slider for the card that is picked.
fn lists(part: How, card: Option<&Row>, s: &Spared) -> Vec<List> {
    let failed = card.is_some_and(|r| r.how == How::Fails);
    let row = match &s.cut {
        Some(c) if failed || part != How::Fails && c.worth() => {
            let many = c.sizes.len();
            let name = if many == 1 { "Cut a round hole".into() } else { format!("Cut {many} round holes") };
            let row = Row::plain(&name, format!("{}% lighter", figures((100. * (1. - c.weighs)).round().max(1.))), How::Plain).under(cut(s, c, card.filter(|_| failed)));
            Row { pick: Pick::Spot(0), ..row }
        }
        // (Too thin for a shape of its own, or for one that takes out much of it.)
        None if failed && s.goes < 0.5 * s.can => {
            Row::plain("Make it thinner or hollow", String::new(), How::Plain).under(format!("No hole fits across it. Its safety factor is {}, and {} is enough.", times(s.has), times(s.wanted)))
        }
        None if failed => {
            let left = times(s.has / s.at(s.goes).stress.max(1e-9));
            Row::plain("Reshape it", String::new(), How::Plain).under(format!("No round hole fits where it is not needed. Take the slider to its end for the shape to aim for: it is still about {left} as strong as its load."))
        }
        _ => return vec![],
    };
    vec![List { title: if failed { vibration::FIX } else { tested::SUGGESTION }, most: None, first: 1, rows: vec![row] }]
}

/// The holes in words, and what cutting them came to.
fn cut(s: &Spared, c: &Cut, card: Option<&Row>) -> String {
    let sizes: Vec<String> = c.sizes.iter().map(|d| figures(*d)).collect();
    let all = match sizes.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    };
    let through = if c.way.is_empty() { "straight through".into() } else { format!("straight through {}", c.way) };
    let (was, is) = (times(s.has), times(c.safety));
    let safety = if c.safety > 0.97 * s.has { format!("The safety factor stays at {was}.") } else { format!("The safety factor goes from {was} to {is}.") };
    let mut out = format!("{all} mm across, {through}. {safety}");
    if let (Some(left), Some(most)) = (c.leaves, card.and_then(|r| r.bar).and_then(|b| b.need)) {
        let left = 100. * left;
        out += &if left <= most {
            format!(" Then {}% is not needed, which passes.", figures(left))
        } else {
            format!(" {}% is still not needed then: a wider opening, as the slider cuts it, takes out more.", figures(left.round()))
        };
    }
    out
}

/// What it assumes, and how it was solved.
fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, of: &Asked, s: &Spared) {
    let Some(m) = b.analysis.as_ref() else { return };
    let Some(index) = m.loads.iter().position(|c| c.name == of.case) else { return };
    let found = b.strength.iter().find(|x| x.part == of.part && x.case == of.case);
    ui.add_space(9.);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        let mut also = strength::Also::default();
        also.cell = Some(Cell::new(figures(s.wanted)).unit("×").icon(icons::STRENGTH).sub("Safety to keep"));
        if s.cases > 1 {
            also.counts.push(format!("All {} loads, one at a time", s.cases));
        }
        also.counts.push("3 mm kept where it is held or pushed".into());
        also.not.push("Sharp corners of a new cut".into());
        strength::assumptions(ui, t, sim, b, index, of.part, found, also);
        ui.add_space(14.);
    });
    let mut how = vec![("Method", "Topology optimization")];
    if !s.way.is_empty() {
        how.push(("Cut straight through", s.way.trim_start_matches("from ")));
    }
    strength::solver(ui, t, sim, b, of.part, &how);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_eval::studies;

    const HEAD: &str = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\n";

    /// A bracket that thick, with this cut in it and asked of it.
    fn shelf(thick: f64, cut: &str, asks: &str) -> String {
        format!("{HEAD}part side material PETG print: -x {{\n  web = polygon([0, 0], [80, 50], [80, 60], [0, 60], h: {thick}) at {{x: 0, y: 0, z: 0}} along +y\n  {cut}\n}}\nfixed side.web.side(-x)\nload 60 N on side.web.side(+x) toward -z\n{asks}\n")
    }
    fn build(src: &str) -> Build {
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        b
    }
    fn solved(src: &str) -> (Build, Field, Spared) {
        let b = build(src);
        let a = study::of_check(&b, 0).expect(&b.checks[0].detail);
        let f = study::field(&b, src, None, &a).unwrap();
        let s = f.told.as_ref().unwrap().spare.clone().unwrap();
        (b, f, s)
    }
    fn reads(src: &str, i: usize) -> f64 {
        let b = build(src);
        b.checks.iter().map(|c| read(c, &b)).collect::<Vec<_>>()[i].value.as_deref().and_then(answers::quantity).expect(&b.checks[i].detail).0
    }
    /// What the triangles of a view close in.
    fn volume(f: &Field) -> f64 {
        f.triangles.iter().map(|t| t.map(|i| f.nodes[i as usize].pos.as_dvec3())).map(|[a, b, c]| a.dot(b.cross(c)) / 6.).sum::<f64>().abs()
    }

    #[test]
    fn the_slider_takes_as_much_as_it_says_and_gives_it_back() {
        let arm = format!("{HEAD}part arm material PETG print: -x {{\n  plate = box(8, 40, h: 60)\n  arm = add box(90, 24, h: 24) at {{x: 49, y: 0, z: 18}}\n}}\nfixed arm.plate.side(-x)\nload 40 N on arm.arm.top toward -z\ncheck spare_material(arm, safety: 3) <= 0.1\n");
        for src in [shelf(14., "", "check spare_material(side, safety: 3) <= 0.2"), arm] {
            let (_, mut f, s) = solved(&src);
            let (whole, nodes, skin) = (volume(&f), f.nodes.len(), f.triangles.clone());
            let mut last = whole;
            for k in [0.1, 0.35, 0.7, 1.] {
                f.take((k * s.goes) as f32);
                let left = volume(&f);
                assert!((1. - left / whole - k * s.goes).abs() < 0.025, "{k}: {} of {}", 1. - left / whole, k * s.goes);
                assert!(left < last);
                last = left;
                // (Every node has its colour.)
                assert!(f.layers.iter().all(|l| l.values.len() == f.nodes.len()));
            }
            f.take(0.);
            assert!(f.nodes.len() == nodes && f.triangles == skin && f.layers[0].values.len() == nodes);
        }
    }

    #[test]
    fn the_design_gets_the_cut_that_the_slider_shows() {
        let asks = "check spare_material(side, safety: 3) <= 0.2\ncheck safety_factor(side) >= 3";
        // (Cut each of the ways there are.)
        let lying = |size: &str, asks: &str| format!("{HEAD}part side material PETG print: -z {{\n  web = {size}\n}}\nfixed side.web.side(-x)\nload 30 N on side.web.side(+x) toward -y\n{asks}\n");
        let across = format!("{HEAD}part side material PETG print: -z {{\n  web = polygon([0, 0], [80, 50], [80, 60], [0, 60], h: 14) at {{x: 5, y: 3, z: 0}} along +x\n}}\nfixed side.web.side(-y)\nload 60 N on side.web.side(+y) toward -z\n{asks}\n");
        for src in [shelf(14., "", asks), across, lying("polygon([0, 0], [80, 50], [80, 60], [0, 60], h: 14) at {x: -9, y: 4, z: 2}", asks)] {
            let (b, f, s) = solved(&src);
            let whole = b.parts[0].grams().unwrap();
            for k in [0.25, 0.6, 1.] {
                let gone = k * s.goes;
                let lines = f.going.as_ref().unwrap().cut(gone as f32, &src).expect("a cut").expect("lines");
                let (at, text) = studies::at_end_of(&src, "side", &lines).unwrap();
                let mut cut = src.clone();
                cut.insert_str(at, &text);
                let b = build(&cut);
                let left = b.parts[0].grams().unwrap() / whole;
                assert!((1. - left - gone).abs() < 0.02, "{k}: {} of {gone}\n{lines:?}", 1. - left);
                let solved = reads(&cut, 1);
                assert!(solved >= 3.);
                // (About as strong as the slider says: weaker by a third at most, as `without` has it.)
                let k = s.has / s.at(gone).stress / solved;
                assert!((0.5..1.34).contains(&k), "{gone}: safety {k} of what it is");
                let said = prompt(&s, gone, Some(Ok(lines.clone())), "side", "d");
                assert!(lines.iter().all(|l| said.contains(l.as_str())) && said.contains("at least 3×") && said.contains(&format!("about {}%", percent(gone))) && said.contains("simple shapes"), "{said}");
            }
        }
    }

    #[test]
    fn it_never_comes_apart() {
        // (What a view shows, by what is left of the part's own skin and the cuts that meet there.)
        let pieces = |f: &Field| {
            let key = |p: Vec3| (p * 20.).round().as_ivec3();
            let mut up: HashMap<glam::IVec3, glam::IVec3> = HashMap::new();
            fn root(up: &HashMap<glam::IVec3, glam::IVec3>, mut k: glam::IVec3) -> glam::IVec3 {
                while let Some(n) = up.get(&k).filter(|n| **n != k) {
                    k = *n;
                }
                k
            }
            for t in &f.triangles {
                let k = t.map(|i| key(f.nodes[i as usize].pos));
                for i in 0..3 {
                    let (a, b) = (root(&up, k[i]), root(&up, k[(i + 1) % 3]));
                    up.insert(a, b);
                    up.entry(b).or_insert(b);
                }
            }
            up.iter().filter(|(k, v)| k == v).count()
        };
        let (_, mut f, s) = solved(&shelf(14., "", "check spare_material(side, safety: 3) <= 0.2"));
        assert!(s.goes > 0.95 * s.can);
        for k in [0., 0.5, 1.] {
            f.take((k * s.goes) as f32);
            assert_eq!(pieces(&f), 1, "{k}");
        }
        // A rod is half needed all over: there is next to no shape in it to show.
        let (_, _, s) = solved(&format!("{HEAD}part peg {{ rod = cylinder(d: 8, h: 60) }}\nfixed peg.rod.bottom\nload 5 N on peg.rod.top toward +x\ncheck spare_material(peg) <= 0.2\n"));
        assert!(s.can > 0.2 && s.goes < 0.5 * s.can && s.cut.is_none(), "{s:?}");
        let card = Row::plain("Not needed", String::new(), How::Fails);
        let l = lists(How::Fails, Some(&card), &s);
        assert_eq!((l.len(), l[0].rows[0].name.as_str()), (1, "Make it thinner or hollow"));
    }

    #[test]
    fn a_part_cut_open_does_as_the_slider_says() {
        let asks = "check spare_material(side, safety: 3) <= 0.2\ncheck safety_factor(side) >= 3\ncheck deflection(side) <= 2 mm";
        for (thick, open) in [(14., "[8, 18], [8, 52], [54, 52], [54, 45]"), (7., "[8, 18], [8, 52], [54, 52], [54, 45]"), (14., "[5, 14], [5, 54], [62, 54], [62, 49]")] {
            let (_, _, s) = solved(&shelf(thick, "", asks));
            let cut = shelf(thick, &format!("open = cut polygon({open}, h: 40) at {{x: 0, y: -5, z: 0}} along +y"), asks);
            let grams = |src: &str| build(src).parts[0].grams().unwrap();
            let gone = 1. - grams(&cut) / s.grams.unwrap();
            assert!(gone > 0.25 && gone < s.can + 0.02, "{gone} of {}", s.can);
            // (What is recommended costs little, and any more would not.)
            let (best, more) = (s.at(s.best()), s.at(s.best() + 0.02));
            assert!(best.gone > 0.1 && best.gone < s.goes && best.stress < 1.12 && best.bend < 1.26, "{best:?}");
            assert!(more.stress > 1.11 || more.bend > 1.25, "{more:?}");
            let x = s.at(gone);
            let (safety, far) = (reads(&cut, 1), reads(&cut, 2));
            // (Not by far too bad, and no better than its sharp corners make it.)
            let (k, d) = (s.has / x.stress / safety, s.far.unwrap() * x.bend / far);
            assert!((0.65..1.25).contains(&k) && (0.97..1.4).contains(&d), "{gone}: safety {k}, deflection {d} of what they are");
        }
    }

    #[test]
    fn the_fix_says_what_its_holes_leave_and_only_one_is_given() {
        let asks = "check spare_material(side, safety: 3) <= 0.2";
        let src = shelf(14., "", asks);
        let (b, f, s) = solved(&src);
        let r: Vec<Read> = b.checks.iter().map(|c| read(c, &b)).collect::<Vec<_>>();
        let summary = answers::summary(&b, &r);
        let all = tested::all(&b, &r, &summary, &[]);
        let card = all.iter().flat_map(|g| &g.parts).flat_map(|p| p.blocks.iter()).find(|x| x.title == tested::SPARES).unwrap().rows[0].clone();
        assert_eq!((card.name.as_str(), card.how, card.more.as_str(), card.words.as_str()), ("Not needed", How::Fails, "60 N", "At most 20%, keeping a safety factor of 3×"));
        let l = lists(How::Fails, Some(&card), &s);
        assert!(l.len() == 1 && l[0].title == vibration::FIX && l[0].rows[0].name.ends_with("round holes"), "{:?}", l[0].rows);
        // The same holes, written in the design.
        let told = f.told.as_ref().unwrap();
        let (at, text) = studies::at_end_of(&src, "side", &told.lines).unwrap();
        let mut cut = src.clone();
        cut.insert_str(at, &text);
        let left = reads(&cut, 0);
        assert!((s.cut.as_ref().unwrap().leaves.unwrap() - left).abs() < 0.005 && l[0].rows[0].words.contains(&format!("{}% is still not needed", figures((100. * left).round()))), "{left} {}", l[0].rows[0].words);
        // One that passes gets them as a suggestion, where they are worth it.
        let fine = Row { how: How::Passes, ..card };
        let l = lists(How::Passes, Some(&fine), &s);
        assert!(l.len() == 1 && l[0].title == tested::SUGGESTION && !l[0].rows[0].words.contains("not needed"));
        let small = Spared { cut: s.cut.clone().map(|c| Cut { weighs: 0.97, ..c }), ..s.clone() };
        assert!(lists(How::Passes, Some(&fine), &small).is_empty() && lists(How::Fails, Some(&fine), &s).is_empty());
        assert!(lists(How::Passes, Some(&fine), &Spared { cut: None, ..s }).is_empty());
    }

    #[test]
    fn one_too_near_its_limit_says_so() {
        let b = build(&format!("{HEAD}part strap {{ bar = box(90, 12, h: 4) }}\nfixed strap.bar.side(-x)\nload 6 N on strap.bar.side(+x) toward -z\ncheck spare_material(strap, safety: 3) <= 0.3\n"));
        let said = answers::why_not(&b, &b.checks[0]);
        assert!(said.starts_with("Its safety factor is 2.") && said.contains("already under the 3× it is to keep"), "{said}");
    }
}
