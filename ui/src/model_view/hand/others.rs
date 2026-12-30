//! What else goes, when something is dragged: a number that other things are worked out from too, a
//! part that is made to fit, what a component is used for elsewhere. That is seen as it happens, and
//! for a moment after: where each was as a ghost, what it is now lit up, and what it is called.

use std::sync::Arc;

use egui::{Align2, Ui, vec2};
use glam::Vec3;

use super::{Hand, Stage, dark_tag, pretty};
use crate::real::{Build, Face, Part};
use crate::viewer::{self, Ghost};
use crate::widgets;

/// How long it is seen after it is done, seconds.
const STAYS: f64 = 1.6;

/// Something of a part that is not as it was.
#[derive(Clone, PartialEq, Debug)]
pub struct Other {
    pub part: &'static str,
    /// The feature, and of a component the line of that.
    pub feature: String,
    pub line: String,
    /// Its sides, as they were and as they are.
    pub was: Vec<u32>,
    pub is: Vec<u32>,
}

/// What is dragged.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Held {
    pub part: &'static str,
    pub feature: String,
    pub line: String,
    /// The one of several.
    pub nth: Option<u32>,
    /// All of it, whatever it is made of.
    pub all: bool,
    /// All of its part goes.
    pub part_too: bool,
}

/// The line of a component a side is of: `hub` of `hub.side`.
pub fn line(role: &str) -> &str {
    role.rsplit_once('.').map_or("", |r| r.0)
}

impl Held {
    pub fn whole(self) -> Self {
        Self { all: true, ..self }
    }

    fn is(&self, part: &str, f: &Face) -> bool {
        self.part == part && self.part_too || self.part == part && self.feature == f.feature && (self.all || self.line == line(&f.role)) && self.nth.is_none_or(|n| n == f.instance)
    }
}

/// How a side lies, however much of it there is.
#[derive(PartialEq)]
enum Lies {
    Flat(Vec3, f32),
    Round(Vec3, Vec3, f32),
    /// Any other, by the box round it.
    Box(Vec3, Vec3),
}

impl Lies {
    fn of(p: &Part, i: u32) -> Self {
        let f = &p.faces[i as usize];
        if let Some((c, n)) = f.plane {
            return Self::Flat(n, c.dot(n));
        }
        if let (Some((c, d)), Some(r)) = (viewer::axis(p, i), f.radius) {
            return Self::Round(c - d * c.dot(d), d, r as f32);
        }
        let on = p.face_ranges.iter().find(|x| x.0 == i).map_or(0..0, |&(_, a, n)| a as usize..(a + n) as usize);
        let (lo, hi) = p.tris[on].iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        Self::Box(lo, hi)
    }

    fn near(&self, o: &Self) -> bool {
        const FAR: f32 = 0.02;
        match (self, o) {
            (Self::Flat(n, a), Self::Flat(m, b)) => n.dot(*m) > 0.99999 && (a - b).abs() < FAR,
            (Self::Round(c, d, r), Self::Round(e, f, s)) => d.dot(*f) > 0.99999 && c.distance(*e) < FAR && (r - s).abs() < FAR,
            (Self::Box(a, b), Self::Box(c, d)) => (*a - *c).abs().max_element() < 5.0 * FAR && (*b - *d).abs().max_element() < 5.0 * FAR,
            _ => false,
        }
    }
}

/// The two are the same thing.
fn same(p: &Part, q: &Part) -> bool {
    p.tris.len() == q.tris.len() && p.lo == q.lo && p.hi == q.hi && p.edges == q.edges && p.tris == q.tris
}

/// What is not where it was, or not as large, from the one build to the other: all but what is held.
/// (What only has more or less cut off it by that is as it was.)
pub fn between(a: &Build, b: &Build, held: &Held) -> Vec<Other> {
    let mut out: Vec<Other> = vec![];
    for p in a.parts.iter().filter(|p| !p.bought || p.ours) {
        let Some(q) = b.part(p.name).filter(|q| !same(p, q)) else { continue };
        let key = |f: &'_ Face| (f.feature.clone(), line(&f.role).to_string(), f.instance);
        // The sides of what is held, and those next to them: what they reach to is not of their own.
        let next = |p: &Part| -> std::collections::HashSet<u32> { p.edge_faces.iter().filter(|e| e.iter().any(|f| held.is(p.name, &p.faces[*f as usize]))).flatten().copied().collect() };
        let (by, by_q) = (next(p), next(q));
        let lies = |p: &Part| (0..p.faces.len() as u32).map(|i| Lies::of(p, i)).collect::<Vec<_>>();
        let (la, lb) = (lies(p), lies(q));
        let of = |p: &Part, f: &(String, String, u32)| (0..p.faces.len() as u32).filter(|i| key(&p.faces[*i as usize]) == *f).collect::<Vec<u32>>();
        let mut keys: Vec<(String, String, u32)> = p.faces.iter().filter(|f| !f.feature.is_empty() && !held.is(p.name, f)).map(key).collect();
        keys.sort();
        keys.dedup();
        for k in keys {
            let (was, is) = (of(p, &k), of(q, &k));
            if is.is_empty() {
                // (There is no more of it to be seen: it went into something else.)
                continue;
            }
            // (A rounded edge is of what it is on: it goes with that.)
            let dress = p.feature(&k.0).is_some() && was.iter().all(|i| !matches!(la[*i as usize], Lies::Flat(..)) && p.faces[*i as usize].surface != "cylinder");
            let gone = was.iter().any(|i| {
                let l = &la[*i as usize];
                let cut = matches!(l, Lies::Box(..)) && by.contains(i);
                !cut && !is.iter().any(|j| l.near(&lb[*j as usize]) || matches!(lb[*j as usize], Lies::Box(..)) && by_q.contains(j))
            });
            if gone && !(dress && p.name == held.part) {
                out.push(Other { part: p.name, feature: k.0, line: k.1, was, is });
            }
        }
    }
    out
}

/// Their names, in a few words: other parts by theirs, and what is of the same part by its own.
pub fn names(all: &[Other], held: &Held) -> Option<String> {
    let mut names: Vec<String> = vec![];
    let mut more = 0;
    for o in all {
        if o.part == held.part && o.feature == held.feature && o.line == held.line {
            more += 1;
            continue;
        }
        let own = if o.line.is_empty() { &o.feature } else { &o.line };
        let name = pretty(if o.part == held.part { own.rsplit('.').next().unwrap_or(own) } else { o.part });
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if more > 0 {
        names.insert(0, if more == 1 { "the other one".into() } else { format!("the {more} others like it") });
    }
    const MOST: usize = 3;
    let left = names.len().saturating_sub(MOST);
    if left > 1 {
        names.truncate(MOST);
        names.push(format!("{left} more"));
    }
    let last = names.pop()?;
    Some(if names.is_empty() { last } else { format!("{} and {last}", names.join(", ")) })
}

/// What went along since something was taken hold of.
pub(super) struct Along {
    held: Held,
    /// What stands on it goes with it, as anyone would think.
    on: Vec<String>,
    base: Arc<Build>,
    /// What is on screen, by the build it is of.
    of: Option<(crate::data::ModelKind, Vec<Other>)>,
    ghosts: Vec<Ghost>,
    /// It was let go of.
    left: Option<f64>,
}

impl Along {
    pub fn new(held: Held, on: Vec<String>, base: Arc<Build>) -> Self {
        Self { held, on, base, of: None, ghosts: vec![], left: None }
    }

    fn told(&self) -> Option<String> {
        let all: Vec<Other> = self.of.as_ref()?.1.iter().filter(|o| o.part != self.held.part || !self.on.contains(&o.feature)).cloned().collect();
        names(&all, &self.held)
    }
}

/// Lit, or a ghost: how much, and what.
#[derive(Default)]
pub struct Seen {
    pub ghosts: Vec<Ghost>,
    pub lit: Vec<(&'static str, Vec<u32>)>,
    pub k: f32,
    /// It is to be seen now, and is not on its way out.
    pub on: bool,
}

impl Hand {
    /// What goes along with what is dragged, for the view to draw.
    pub fn others(&mut self, ctx: &egui::Context, device: &egui_wgpu::wgpu::Device, real: Option<&Arc<Build>>, kind: crate::data::ModelKind, now: f64) -> Seen {
        let holds = self.pull.is_some() || self.shift.is_some() || self.typing.as_ref().is_some_and(|t| t.base.is_some()) || self.land.is_some();
        let id = egui::Id::NULL.with("hand-others");
        let on = match &mut self.along {
            Some(a) => {
                if holds { a.left = None } else { _ = a.left.get_or_insert(now) }
                a.left.is_none_or(|t| now - t < STAYS)
            }
            None => false,
        };
        let k = widgets::tween(ctx, id, if on { 1.0 } else { 0.0 }, if on { 0.12 } else { 0.35 }, widgets::css_ease);
        let (Some(a), Some(b)) = (&mut self.along, real) else { return Seen::default() };
        if !on && k <= 0.0 {
            self.along = None;
            return Seen::default();
        }
        if a.of.as_ref().is_none_or(|o| o.0 != kind) {
            // (What is let go of and not to be is as it was: nothing went.)
            let all = between(&a.base, b, &a.held);
            let was = |all: &[Other]| all.iter().map(|o| (o.part, o.was.clone())).collect::<Vec<_>>();
            if a.of.as_ref().is_none_or(|o| was(&o.1) != was(&all)) {
                let mut parts: Vec<(&'static str, Vec<u32>)> = vec![];
                for o in &all {
                    match parts.iter_mut().find(|p| p.0 == o.part) {
                        Some(p) => p.1.extend(&o.was),
                        None => parts.push((o.part, o.was.clone())),
                    }
                }
                a.ghosts = parts.iter().filter_map(|(name, faces)| Some(Ghost::new(device, a.base.part(name)?, faces))).collect();
            }
            a.of = Some((kind, all));
        }
        if a.left.is_some() && widgets::freeze().is_none() {
            ctx.request_repaint();
        }
        let mut lit: Vec<(&'static str, Vec<u32>)> = vec![];
        for o in a.of.iter().flat_map(|o| &o.1) {
            match lit.iter_mut().find(|l| l.0 == o.part) {
                Some(l) => l.1.extend(&o.is),
                None => lit.push((o.part, o.is.clone())),
            }
        }
        Seen { ghosts: a.ghosts.clone(), lit, k, on }
    }

    /// What they are, over the tools.
    pub(super) fn tell_others(&self, ui: &mut Ui, s: &Stage) {
        let ctx = ui.ctx().clone();
        let id = egui::Id::NULL.with("hand-others-told");
        // (The number that an arrow goes by is known to move them before it is taken hold of.)
        let ahead = self.edge.hot_others();
        let said = self.along.as_ref().filter(|a| a.left.is_none_or(|t| s.now - t < STAYS)).and_then(Along::told).map(|n| format!("Also changes {n}")).or(ahead.map(|n| format!("Also changes {n}")));
        let k = widgets::tween(&ctx, id, if said.is_some() && self.note.is_none() { 1.0 } else { 0.0 }, 0.16, widgets::css_ease);
        if let Some(t) = &said {
            ctx.data_mut(|d| d.insert_temp(id, t.clone()));
        }
        let Some(text) = ctx.data(|d| d.get_temp::<String>(id)).filter(|_| k > 0.0) else { return };
        let mut p = s.painter(ui);
        p.multiply_opacity(k);
        dark_tag(ui, &p, egui::pos2(s.free.center().x, s.foot - 32.0) + vec2(0.0, 6.0 * (1.0 - k)), &text, Align2::CENTER_CENTER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::real::sketch;

    fn went(src: &str, from: &str, to: &str, part: &str, feature: &str) -> (Vec<(String, String)>, Option<String>) {
        assert!(src.contains(from));
        let (a, b) = (sketch(src, None), sketch(&src.replacen(from, to, 1), None));
        assert_eq!((a.errors, b.errors), (0, 0));
        let held = Held { part: crate::real::intern(part), feature: feature.into(), ..Held::default() };
        let all = between(&a, &b, &held);
        (all.iter().map(|o| (o.part.to_string(), o.feature.clone())).collect(), names(&all, &held))
    }

    const BOX: &str = "param w = 40\nparam bore = 5\npart body material PLA {\n  shell = box(w, 30, h: 20)\n  hole = cut hole(d: bore, depth: 6) on shell.top at {x: 4}\n  slot = cut slot(12, 4, depth: 3) on shell.top at {y: 9}\n}\npart lid material PLA {\n  plate = box(w, 30, h: 3) at {z: 30}\n  hole = cut hole(d: bore) on plate.top through\n}\n";

    #[test]
    fn a_number_that_two_parts_go_by_moves_both() {
        let (all, said) = went(BOX, "w = 40", "w = 46", "body", "shell");
        assert_eq!(all, [("lid".to_string(), "plate".to_string())]);
        assert_eq!(said.as_deref(), Some("Lid"));
        let (all, _) = went(BOX, "bore = 5", "bore = 7", "body", "hole");
        assert_eq!(all, [("lid".to_string(), "hole".to_string())]);
    }

    #[test]
    fn what_is_only_cut_into_is_as_it_was() {
        // A hole that is moved, or that comes to be over the edge of what it is in.
        for to in ["{x: 9}", "{x: 19}"] {
            assert_eq!(went(BOX, "{x: 4}", to, "body", "hole"), (vec![], None), "{to}");
        }
        assert_eq!(went(BOX, "slot(12, 4", "slot(16, 5", "body", "slot"), (vec![], None));
    }

    #[test]
    fn others_like_it_are_told_of_as_such() {
        let src = "part a material PLA {\n  b = box(60, 30, h: 5)\n  holes = cut hole(d: 4) on b.top at row(4, 12) through\n}\n";
        let (a, b) = (sketch(src, None), sketch(&src.replace("d: 4", "d: 6"), None));
        let held = Held { part: crate::real::intern("a"), feature: "holes".into(), nth: Some(1), ..Held::default() };
        let all = between(&a, &b, &held);
        assert_eq!((all.len(), names(&all, &held).as_deref()), (3, Some("the 3 others like it")));
    }

    #[test]
    fn what_stays_where_it_is_as_a_side_is_pulled_is_not_told_of() {
        let src = "param w = 60\npart body material PLA {\n  shell = box(w, 40, h: 25)\n  room = cut pocket(inset: 3, depth: 20) on shell.top\n  screw = cut hole(M4 clearance) on shell.side(+x) at {y: 8, z: 12} through wall\n  port = cut hole(d: 8) on shell.side(-y) at {x: -10, z: 12} through wall\n}\n";
        let (_, said) = went(src, "param w = 60\npart body material PLA {\n  shell = box(w, 40, h: 25)", "param w = 58\npart body material PLA {\n  shell = box(w, 40, h: 25) at {x: -1}", "body", "shell");
        assert_eq!(said.as_deref(), Some("Room"));
    }
}
