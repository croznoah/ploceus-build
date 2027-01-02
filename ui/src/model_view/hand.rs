//! Editing the design by hand, on the model itself: a size is typed over or dragged
//! (`trace.rs` finds the number it comes from), a side is pulled by an edge (`edge.rs`),
//! a hole is dragged to where it should be (`moves.rs`), and all the numbers of a feature are
//! changed on a bar at the foot of the view (`adjust.rs`). What a part is made of is changed on its
//! card (`made.rs`), and its color
//! (`paint.rs`). All of it is a change of the design's text (`write.rs`), built as it is made and
//! written once it is known to build. What is new is asked for in the chat.

mod adjust;
mod ahead;
mod bar;
mod dropper;
mod edge;
pub(crate) mod flat;
pub(crate) mod made;
mod moves;
mod others;
pub(crate) mod numbers;
pub(crate) mod paint;
mod rows;
pub(crate) mod scrub;
pub(crate) mod sizes;
mod slide;
pub(crate) mod step;
pub(crate) mod trace;
pub(crate) mod write;

use std::path::Path;
use std::sync::Arc;

use egui::{Align2, Color32, CursorIcon, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Quat, Vec3};

use super::measure::{Marks, Measurement, Tag};
use super::menu::{Place, pretty};
use super::{ORANGE, PickPart, UNITS, length_text, pick};
use crate::data::ModelKind;
use crate::icons;
use crate::real::{Build, Doc};
use crate::theme::{Theme, alpha, mono, sans};
use crate::viewer::Camera;
use crate::widgets::{self, MenuItem, cr, galley, put};
use flat::{Flat, dashed};
pub(crate) use rows::Todo;
use trace::{Number, Of, Tracer, What};

/// What the view is, for what is done on it.
pub(crate) struct Stage<'a> {
    pub t: &'a Theme,
    pub ws: Rect,
    /// What the card leaves of the view, and where the tools begin.
    pub free: Rect,
    pub foot: f32,
    pub now: f64,
    pub cam: &'a Camera,
    pub kind: ModelKind,
    pub real: Option<&'a Build>,
    pub picks: &'a [PickPart],
    pub offsets: &'a [(&'static str, Vec3)],
    pub rotations: &'a [(&'static str, Quat)],
    pub shown: &'a dyn Fn(&str) -> bool,
    pub clip: Option<(Vec3, f32)>,
    pub unit: usize,
    pub resp: &'a Response,
    pub at: &'a Place,
    pub measured: Option<&'a Measurement>,
    /// Nothing else has the keys.
    pub keys: bool,
}

impl Stage<'_> {
    pub fn to(&self, v: Vec3) -> Option<Pos2> {
        self.cam.project(v, self.ws.size()).map(|q| q + self.ws.min.to_vec2())
    }

    pub fn ray(&self, at: Pos2) -> (Vec3, Vec3) {
        let (o, d) = self.cam.ray(at - self.ws.min.to_vec2(), self.ws.size());
        (o, d.normalize())
    }

    /// How a part is turned and moved.
    pub fn place(&self, part: &str) -> (Quat, Vec3) {
        (self.rotations.iter().find(|r| r.0 == part).map_or(Quat::IDENTITY, |r| r.1), self.offsets.iter().find(|o| o.0 == part).map_or(Vec3::ZERO, |o| o.1))
    }

    pub fn hit(&self, at: Pos2) -> Option<(&'static str, u32, f32)> {
        let (o, d) = self.ray(at);
        // (What is bought, or only there for reference, is not for changing.)
        pick(self.picks, self.offsets, self.rotations, self.shown, |_| false, self.clip, o, d).filter(|h| self.real.and_then(|b| b.part(h.0)).is_none_or(|p| !p.reference && !p.bought))
    }

    fn painter(&self, ui: &Ui) -> egui::Painter {
        ui.painter().with_clip_rect(self.ws.intersect(ui.clip_rect()))
    }

    /// Millimetres a step is, as it is set, or a tenth of that with Shift held.
    pub fn step(&self, ui: &Ui) -> f64 {
        step::now(self.unit).0 * if ui.input(|i| i.modifiers.shift) { 0.1 } else { 1.0 }
    }

    fn len(&self, d: f32) -> String {
        format!("{} {}", length_text(d, self.unit), UNITS[self.unit].0)
    }

    pub fn flat(&self, part: &'static str, face: u32) -> Option<Flat> {
        Flat::of(self.real?, self.picks, part, face, self.place(part)).filter(|f| f.name.is_some())
    }
}

/// What there is to change: some part that is the design's own, and the one that is selected.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Offers {
    pub any: bool,
    pub part: bool,
}

/// Something for the view, or the app, to do.
pub(crate) enum Act {
    Go(Place),
    /// See to it that all of what is shown is in view.
    Whole,
    /// Open a menu; what is picked there comes back through [`Hand::picked`].
    Menu(Vec<MenuItem>, Pos2),
}

/// What is being typed, and for what.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Field {
    Size(Of),
    /// One of the numbers on the bar.
    Num(usize),
    /// How far a step is.
    Step,
}

struct Typing {
    field: Field,
    text: String,
    /// It is new: it takes the keys, with all of it selected.
    fresh: bool,
    /// It was entered, and waits for where its number is to be known.
    sent: bool,
    /// Why it cannot be that.
    bad: Option<String>,
    /// Since when it is up.
    at: f64,
    /// What it was to begin with.
    first: String,
    /// It went by a step, and is to be seen on the model.
    live: bool,
    /// What it changes, once some of it is seen: how large that was, and the design it was in.
    base: Option<(f64, String, Option<Arc<Build>>)>,
    /// It is no length: what stands after it, and how far a step goes.
    raw: Option<(&'static str, f64)>,
    /// Where it stays while the pointer is on it, wherever its size goes.
    pin: Option<Pos2>,
}

/// What became of a field this frame.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Typed {
    Open,
    /// It went up or down by a step.
    Step,
    /// It was dragged, and let go of as it is.
    Let,
    Done,
    Next,
    Drop,
}

/// A side in mid pull.
struct Pull {
    what: What,
    of: Of,
    number: Number,
    /// Millimetres it comes out for one of the number, and how far all of it goes meanwhile, for
    /// what is across from it to stay.
    k: f64,
    slid: f64,
    /// What it goes along, and the edges it had.
    rail: Rail,
    edges: Vec<[Vec3; 2]>,
    /// Where on its way it was taken hold of, and how far it is since.
    grip: f32,
    out: f32,
    to: f64,
    /// The end of what it may be was reached.
    end: bool,
    text: String,
    before: Option<Arc<Build>>,
    /// The ways there were to pull, where it is an edge that is held.
    fork: Option<edge::Fork>,
    /// It is the number that is dragged, from side to side.
    scrub: bool,
}

/// What something that is pulled goes along.
#[derive(Clone, Copy, Debug)]
enum Rail {
    /// Out of the model, from a point of it.
    Way { from: Vec3, way: Vec3 },
    /// A line on screen, with so many millimetres to a point of it.
    Line { from: Pos2, dir: egui::Vec2, per: f32 },
}

impl Rail {
    /// How far along it the pointer is at `at`.
    fn reach(&self, s: &Stage, at: Pos2) -> Option<f32> {
        match *self {
            Rail::Way { from, way } => along(s.ray(at), from, way),
            Rail::Line { from, dir, per } => Some((at - from).dot(dir) * per),
        }
    }
}

/// A change that is made, once it is known to build.
struct Land {
    said: String,
    go: Option<Place>,
    before: Option<Arc<Build>>,
    /// What it is of, to go red if a check does not hold with it.
    of: Option<Of>,
    at: f64,
}

/// What went wrong, said over the tools for a while. (What went well is seen on the model.)
struct Note {
    text: String,
    /// It is of a check that no longer holds, and stays as long as that is so.
    check: bool,
    at: f64,
}

/// A check that no longer holds since a change by hand.
struct Broken {
    check: String,
    why: String,
    of: Option<Of>,
}

/// All that is done by hand on one design.
#[derive(Default)]
pub(crate) struct Hand {
    /// The design it is on.
    design: Option<u32>,
    now: f64,
    /// Goes up each time a tool comes out: what is of that time begins anew.
    turn: u32,
    offer: Option<(ModelKind, Place, Offers)>,
    /// The part that is open for what is inside it: across which axis, and from which end.
    open: Option<(&'static str, usize, f32)>,
    pub step_back: Option<bool>,
    pub picked: Option<usize>,
    tracer: Tracer,
    typing: Option<Typing>,
    pull: Option<Pull>,
    shift: Option<moves::Shift>,
    compass: moves::Compass,
    /// What of that is not built yet, to be seen all the same.
    ahead: Option<ahead::Ahead>,
    /// What went along with it.
    along: Option<others::Along>,
    lift: moves::Lift,
    land: Option<Land>,
    /// How the design was before the gesture that lands.
    before: Option<Arc<Build>>,
    note: Option<Note>,
    broken: Option<Broken>,
    /// The sizes on the model as they were last drawn.
    tags: Vec<Tag>,
    hot: Option<Of>,
    /// The end of a size that the pointer is on.
    hot_end: Option<(Of, usize)>,
    /// One of the handles is under the pointer.
    held: bool,
    /// The pass one of those last had the pointer, which the view then has not.
    over: Option<u64>,
    /// Until when the sizes are to be seen, how much they are, and what they are of.
    seen: (f64, f32),
    sized: Option<Place>,
    edge: edge::Edges,
    /// The side that would move, or does, by an edge of it.
    aim: Option<(&'static str, u32)>,
    adjust: adjust::Adjust,
    paint: Option<paint::Paint>,
    /// The numbers on the part's card that are dragged.
    card: scrub::Card,
    /// A number of the design that is on its way, by a slider in the chat.
    turn_of: Option<sizes::Turn>,
    /// The click that is on its way only puts away what was being typed or picked.
    closes: bool,
    /// To do to a feature, from its row in the parts menu.
    pub todo: Option<rows::Todo>,
    /// Something was just made, and the pointer has not moved since: it is not what is under that
    /// which is of interest.
    still: bool,
    /// A feature of this part that is on its way to another name.
    pub renamed: Option<(&'static str, String, String)>,
    asking: Option<rows::Asking>,
    /// What the last menu was for.
    menu: Option<Field>,
    /// How wide the pill of options is, and what it had.
    bar: bar::Bar,
    go: Vec<Act>,
}

/// How far `p` is off the line between two points.
fn off_line(p: Pos2, [a, b]: [Pos2; 2]) -> f32 {
    let d = b - a;
    let k = if d.length_sq() < 1e-3 { 0.0 } else { ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0) };
    p.distance(a + d * k)
}

/// Where `(o, d)` comes nearest to the line through `p` along `a`.
fn along((o, d): (Vec3, Vec3), p: Vec3, a: Vec3) -> Option<f32> {
    let (r, b) = (o - p, d.dot(a));
    let k = 1.0 - b * b;
    (k > 1e-3).then(|| (r.dot(a) - r.dot(d) * b) / k)
}

impl Hand {
    /// It is on this design from now on: true if it was on another, which is left as it is.
    pub fn on(&mut self, design: u32) -> Option<u32> {
        if self.design == Some(design) {
            return None;
        }
        let was = self.design;
        *self = Self { design: Some(design), turn: self.turn + 1, ..Self::default() };
        was
    }

    fn id(&self, salt: &str) -> Id {
        Id::NULL.with(("hand", salt, self.turn))
    }

    /// The pointer is pressed: what is typed or picked is done with then, and the click that comes of
    /// it is for nothing more.
    pub fn pressed(&mut self) {
        self.closes = self.typing.is_some() || self.paint.is_some();
    }

    pub fn closes(&self) -> bool {
        self.closes
    }

    /// It takes the clicks on the model.
    pub fn takes(&self) -> bool {
        self.adjust.out()
    }

    /// Something is being changed right now.
    pub fn busy(&self) -> bool {
        self.pull.is_some() || self.shift.is_some() || self.land.is_some() || self.adjust.out() || self.typing.is_some() || self.asking.is_some() || self.paint.is_some() || self.fills_now() || self.turn_of.is_some()
    }

    /// The numbers of a feature are open on their bar.
    pub fn numbers(&self) -> bool {
        self.adjust.out()
    }

    /// They are, or a card: something else at the foot or another page puts it away.
    pub fn holds_place(&self) -> bool {
        self.adjust.out() || self.paint.is_some()
    }

    /// The pointer is on something to take hold of, and nothing is held: the view under it still
    /// zooms. (It is drawn after the view: this is from the pass before.)
    pub fn over(&self, ctx: &egui::Context) -> bool {
        self.over.is_some_and(|n| ctx.cumulative_pass_nr() <= n + 1) && !ctx.input(|i| i.pointer.any_down())
    }

    /// `r` is one of those.
    fn takes_pointer(&mut self, r: &Response) {
        if r.hovered() {
            self.over = Some(r.ctx.cumulative_pass_nr());
        }
    }

    /// It follows the pointer, build by build.
    pub fn in_hand(&self) -> bool {
        self.busy_with_it() || self.adjust.out()
    }

    fn busy_with_it(&self) -> bool {
        self.pull.is_some() || self.shift.is_some() || self.typing.as_ref().is_some_and(|t| t.base.is_some())
    }

    /// The side to light up for an edge the pointer is on: the one that would move, or none as long
    /// as it could be either.
    pub fn aims(&self) -> Option<Option<(&'static str, u32)>> {
        (self.aim.is_some() || self.edge.hovered()).then_some(self.aim)
    }

    /// Open the menu of how far a step is, at `at`.
    pub fn steps(&mut self, unit: usize, at: Pos2) {
        let items = step::all(unit).iter().enumerate().map(|(i, s)| MenuItem::plain(s.1).checked(i == step::picked())).collect();
        (self.menu, self.picked) = (Some(Field::Step), None);
        self.go.push(Act::Menu(items, at));
    }

    /// The half of a part that is out of the way, for what is inside it to be seen: foam or lattice
    /// that is selected. (Of `at`, in a build `b`; the way out of it, and how far.)
    pub fn opened(&mut self, ctx: &egui::Context, b: Option<&Build>, at: &Place, cam: &Camera) -> Option<(Vec3, f32)> {
        let core = |part: &str, f: &str| b.and_then(|b| b.model.as_ref()).is_some_and(|m| m.parts.iter().any(|p| p.name == part && ploceus_eval::infill::is_core(p, f)));
        let part = at.part.filter(|p| at.feature.as_deref().is_some_and(|f| core(p, f)));
        if let Some(p) = part.filter(|p| self.open.is_none_or(|o| o.0 != *p)) {
            // The half that is nearest goes, whichever way that is now.
            let d = cam.dir();
            let axis = usize::from(d.y.abs() > d.x.abs());
            self.open = Some((p, axis, if d[axis] < 0.0 { -1.0 } else { 1.0 }));
        }
        let k = widgets::tween(ctx, Id::NULL.with("hand-open"), if part.is_some() { 1.0 } else { 0.0 }, 0.55, widgets::ease);
        let (name, axis, way) = self.open?;
        let Some(p) = b.and_then(|b| b.part(name)).filter(|_| k > 0.0) else {
            self.open = self.open.filter(|_| part.is_some());
            return None;
        };
        let (near, far) = if way > 0.0 { (p.hi[axis], p.lo[axis]) } else { (-p.lo[axis], -p.hi[axis]) };
        let mut n = Vec3::ZERO;
        n[axis] = way;
        Some((n, near + 0.01 + (far - near) / 2.0 * k))
    }

    /// What the pointer is on lights up, for a click on it.
    pub fn points(&self) -> bool {
        self.land.is_none() && !self.still && !self.busy_with_it() && !self.takes()
    }

    /// What can be changed, with this selected.
    pub fn offers(&mut self, kind: ModelKind, real: Option<&Build>, text: &str, at: &Place) -> Offers {
        if let Some(o) = self.offer.as_ref().filter(|o| o.0 == kind && o.1 == *at) {
            return o.2;
        }
        let can = Self::fits(real, text, at);
        self.offer = Some((kind, at.clone(), can));
        can
    }

    fn fits(real: Option<&Build>, text: &str, at: &Place) -> Offers {
        let Some(b) = real else { return Offers::default() };
        let file = ploceus_lang::parser::parse(text).0;
        let ours = |p: &crate::real::Part| !p.reference && !p.bought && write::part_of(&file, p.name).is_some();
        match at.part {
            None => Offers { any: b.parts.iter().any(ours), part: false },
            Some(part) => {
                let own = b.part(part).is_some_and(ours);
                Offers { any: own, part: own }
            }
        }
    }

    /// Whatever is being done goes, and is not done.
    pub fn put_away(&mut self, doc: &mut Doc, now: f64) {
        self.painted(doc, now);
        if self.adjust.changed() {
            self.adjusted(doc, now);
        } else if self.land.is_none() {
            doc.drop_held(now);
        }
        (self.typing, self.pull, self.shift, self.asking) = (None, None, None, None);
        self.turn_of = None;
        self.adjust.drop_it();
    }

    fn wrong(&mut self, text: impl Into<String>, now: f64) {
        self.note = Some(Note { text: text.into(), check: false, at: now });
    }

    /// What `doc` holds is to stay, if it builds. `feature`: what is new in `part`, to go to.
    fn landed(&mut self, said: &str, part: Option<&'static str>, feature: Option<String>, of: Option<Of>, doc: &mut Doc, now: f64) {
        doc.let_go();
        let before = self.before.take().or_else(|| crate::real::get(doc.kind()));
        let go = part.zip(feature).map(|(part, f)| Place { feature: Some(f), ..Place::part(part) });
        self.land = Some(Land { said: said.into(), go, before, of, at: now });
    }

    /// See to what was made: keep it once it is built, or say why it cannot be.
    pub fn settle(&mut self, ctx: &egui::Context, doc: &mut Doc, now: f64) {
        self.now = now;
        self.still &= ctx.input(|i| i.pointer.delta() == egui::Vec2::ZERO);
        self.let_go_of(ctx, doc, now);
        if let Some(forth) = self.step_back.take()
            && self.land.is_none()
            && self.pull.is_none()
            && self.shift.is_none()
        {
            // (What is not done with yet is what goes first.)
            let half = !forth && (self.adjust.out() || self.paint.is_some()) && doc.holding();
            if half {
                doc.drop_held(now);
                self.adjust.drop_it();
                self.paint = None;
            }
            self.put_away(doc, now);
            if half {
                self.note = None;
            } else if doc.step_back(forth, now).is_some() {
                (self.broken, self.note) = (None, None);
            }
        }
        if let Some(l) = &self.land {
            let bad = doc.refused().map(refusal);
            // (What takes its time to check is kept once its shapes are there.)
            let good = doc.settled() || doc.shows_text() && (now - l.at > 0.6 || doc.takes_long());
            if let Some(why) = bad {
                doc.drop_held(now);
                self.land = None;
                self.wrong(why, now);
            } else if good {
                let l = self.land.take().unwrap_or_else(|| unreachable!());
                self.still = true;
                if let Err(e) = doc.keep(&l.said) {
                    self.wrong(format!("Could not save it: {e}"), now);
                }
                self.look_over(l.before.as_deref(), doc.latest.as_deref(), l.of);
                self.go.extend(l.go.map(Act::Go));
                self.go.push(Act::Whole);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
        // (Put right since, or the check is gone.)
        if self.broken.as_ref().is_some_and(|b| doc.latest.as_ref().is_some_and(|l| !l.partial && l.checks.iter().all(|c| c.text != b.check || c.pass != Some(false)))) {
            self.broken = None;
        }
    }

    /// A check that held before and does not now.
    fn look_over(&mut self, before: Option<&Build>, now: Option<&Build>, of: Option<Of>) {
        let (Some(a), Some(b)) = (before, now) else { return };
        let held = |text: &str| a.checks.iter().any(|c| c.text == text && c.pass == Some(true));
        if let Some(c) = b.checks.iter().find(|c| c.pass == Some(false) && held(&c.text)) {
            self.broken = Some(Broken { check: c.text.clone(), why: why(&c.text, &c.detail), of });
        }
    }

    /// The sizes that can be changed, and how each looks.
    pub fn marks(&self, ctx: &egui::Context, m: Option<&Measurement>, seen: Option<&Measurement>, unit: usize) -> Marks {
        let known = self.tracer.known();
        let mut out = Marks::default();
        if self.adjust.out() || m.is_none() {
            return out;
        }
        out.keep = self.compass.at.clone();
        out.can = known.numbers.iter().map(|n| n.0).collect();
        out.own = known.numbers.iter().filter(|n| n.1.own).map(|n| n.0).collect();
        // (What is on its way is said as what it comes to.)
        let on_way = seen.map(trace::sizes).unwrap_or_default();
        for (of, size) in m.map(trace::sizes).unwrap_or_default() {
            let now = on_way.iter().find(|s| s.0 == of).map_or(size, |s| s.1);
            let (was, is) = (length_text(now, unit), length_text(self.exactly(of, size), unit));
            if was != is {
                out.says.push((of, was, is));
            }
        }
        for of in &out.can {
            let k = widgets::tween(ctx, Id::NULL.with(("hand-tag", of)), if self.hot == Some(*of) { 1.0 } else { 0.0 }, 0.14, widgets::css_ease);
            if k > 0.0 {
                out.hot.push((*of, k));
            }
        }
        for t in &self.tags {
            for e in 0..2 {
                let k = widgets::tween(ctx, Id::NULL.with(("hand-end", t.of, e)), if self.hot_end == Some((t.of, e)) { 1.0 } else { 0.0 }, 0.14, widgets::css_ease);
                if k > 0.0 {
                    out.hot_end.push((t.of, e, k));
                }
            }
        }
        if let Some(Typing { field: Field::Size(of), text, pin, .. }) = &self.typing {
            out.typing = Some((*of, text.clone(), *pin));
        }
        // (What is pulled is what a check goes red for; before that it is any of them.)
        if let Some(b) = &self.broken {
            out.bad = b.of.or(self.pull.as_ref().map(|_| Of::Out)).or(out.can.first().copied());
        }
        out
    }

    /// How much of the sizes is to be seen: they are there for what the pointer is on, for a while
    /// after something is picked or made, and as they are changed; else the model is left clean.
    pub fn sizes_seen(&mut self, ctx: &egui::Context, at: &Place, on: bool, now: f64) -> f32 {
        if self.sized.as_ref() != Some(at) {
            self.sized = Some(at.clone());
            self.seen.0 = now + 2.2;
        }
        let by = |p: Pos2| self.tags.iter().any(|t| t.r.expand(12.0).contains(p) || off_line(p, t.ends) < 16.0);
        let near = self.seen.1 > 0.0 && ctx.input(|i| i.pointer.hover_pos().filter(|_| !i.pointer.any_down())).is_some_and(by);
        let own = matches!(&self.typing, Some(Typing { field: Field::Size(_), .. }));
        if on || near || own || self.held || self.edge.hovered() {
            self.seen.0 = self.seen.0.max(now + 0.4);
        }
        let show = match &self.pull {
            // (A side that is pulled says itself how far it is.)
            Some(p) => matches!(p.rail, Rail::Line { .. }),
            None => own || self.shift.is_none() && now < self.seen.0,
        };
        if show && self.pull.is_none() && widgets::freeze().is_none() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((self.seen.0 - now + 0.01).clamp(0.01, 3.0)));
        }
        self.seen.1 = widgets::tween(ctx, Id::NULL.with("hand-seen"), if show { 1.0 } else { 0.0 }, if show { 0.16 } else { 0.24 }, widgets::css_ease);
        self.seen.1
    }

    /// All of it, over the model. `tags`: where the sizes were drawn.
    pub fn show(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc, tags: Vec<Tag>) -> Vec<Act> {
        let ctx = ui.ctx().clone();
        if self.takes() && s.resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::Grab);
        }
        let what = self.what(s);
        // (While it is being changed what was found holds for what it is changed from.)
        if !doc.holding() && self.land.is_none() {
            let folder = doc.path.parent().map(Path::to_path_buf);
            let trace = what.clone().filter(|_| !self.adjust.out() && doc.shows_text());
            self.tracer.ask(&ctx, &doc.text, folder, trace);
        }
        if self.menu == Some(Field::Step)
            && let Some(i) = self.picked.take()
        {
            self.menu = None;
            step::pick(i);
        }
        let free = self.land.is_none() && self.paint.is_none();
        (self.held, self.aim) = (false, None);
        self.sizes(ui, s, doc, tags, free);
        self.card_numbers(ui, s, doc, free);
        self.pulling(ui, s, doc);
        if !self.adjust.out() {
            self.shifts(ui, s, doc, free);
            self.edges(ui, s, doc, free && !self.compass.near());
        }
        if self.adjust.out() {
            self.adjusts(ui, s, doc);
        }
        if !self.adjust.out() {
            self.bar.leave(ui, s);
        }
        if s.keys && self.adjust.out() && !self.bar.scrubs() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.adjust.drop_it();
            self.put_away(doc, s.now);
            ctx.request_repaint();
        }
        self.rows(ui, s, doc);
        self.paint_card(ui, s, doc);
        self.tell_others(ui, s);
        self.notes(ui, s);
        std::mem::take(&mut self.go)
    }

    /// What is selected, in the design's own names.
    fn what(&self, s: &Stage) -> Option<What> {
        let part = s.at.part?;
        let p = s.real?.part(part).filter(|p| !p.reference && !p.bought)?;
        match s.at.face {
            Some(f) => {
                let own = p.sized_as(f).is_none();
                let f = p.faces.get(f as usize)?;
                Some(What { part, feature: f.feature.clone(), face: own.then(|| (f.role.clone(), f.instance)) })
            }
            None => Some(What { part, feature: s.at.feature.clone()?, face: None }),
        }
    }

    // ------------------------------------------------------------ sizes

    /// The sizes drawn on the model, clicked and typed over.
    fn sizes(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc, tags: Vec<Tag>, free: bool) {
        let ctx = ui.ctx().clone();
        self.tags = tags;
        (self.hot, self.hot_end) = (None, None);
        let can = self.seen.1 > 0.5 && !self.adjust.out() && self.pull.is_none() && self.shift.is_none() && free;
        let known: Vec<Of> = self.tracer.known().numbers.iter().map(|n| n.0).collect();
        let sizes = s.measured.map(trace::sizes).unwrap_or_default();
        for Tag { r, of, ends } in self.tags.clone() {
            if !can || !known.contains(&of) || self.typing.as_ref().is_some_and(|t| t.field == Field::Size(of)) {
                continue;
            }
            let (line, size) = (ends[1] - ends[0], sizes.iter().find(|x| x.0 == of).map_or(0.0, |x| x.1));
            let (dir, per) = (line.normalized(), size / line.length().max(1.0));
            let number = self.tracer.known().of(of).cloned();
            // Its ends are pulled, each as far as the pointer goes; the number is dragged from side to
            // side, whichever way its line lies: to the right is more.
            let mut grips = vec![(None, vec2(1.0, 0.0))];
            if line.length() > 26.0 && of != Of::Radius {
                grips.extend([(Some(0), -dir), (Some(1), dir)]);
            }
            for (end, dir) in grips {
                let Some(n) = number.clone().filter(|_| line.length() > 4.0) else { continue };
                let (area, k, slid) = match end {
                    None => (r.expand(3.0), n.k, 0.0),
                    Some(e) => {
                        let k = n.k / 2.0 + if e == 1 { n.mid } else { -n.mid };
                        // (One that stays where it is goes for the other.)
                        let k = if k.abs() < 0.1 * n.k.abs() { n.k } else { k };
                        let (k, slid) = n.stays(e).map_or((k, 0.0), |by| (n.k, by));
                        (Rect::from_center_size(ends[e], vec2(20.0, 20.0)), k, slid)
                    }
                };
                let id = Id::NULL.with(("hand-size", of, end));
                let resp = ui.interact(area, id, if end.is_none() { Sense::click_and_drag() } else { Sense::drag() }).on_hover_cursor(edge::across(dir));
                self.takes_pointer(&resp);
                let per = if end.is_none() { scrub::per(s.step(ui), size) } else { per };
                if resp.hovered() && end.is_some() {
                    self.hot_end = end.map(|e| (of, e));
                }
                if resp.drag_started()
                    && let Some(what) = self.what(s)
                    && let Some(from) = ui.input(|i| i.pointer.press_origin())
                {
                    self.begin(s, doc, Pull { slid, scrub: end.is_none(), ..Pull::new(what, of, n, k, Rail::Line { from, dir, per }, vec![]) }, from);
                    ctx.request_repaint();
                    return;
                }
                if end.is_some() {
                    continue;
                }
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Change this size"));
                if resp.hovered() {
                    self.hot = Some(of);
                }
                if resp.clicked() {
                    self.type_size(s, of);
                    ctx.request_repaint();
                }
            }
        }
        // The one being typed.
        let Some(Typing { field: Field::Size(of), .. }) = self.typing else { return };
        let Some(r) = self.tags.iter().find(|t| t.of == of).map(|t| t.r) else {
            self.untype(doc, s.now);
            return;
        };
        let known = self.tracer.known().clone();
        let Some(typing) = self.typing.as_mut() else { return };
        let sent = typing.sent;
        let got = field(ui, s, r, typing, match of { Of::Diameter => "⌀", Of::Radius => "R", _ => "" });
        // (Its buttons are not to go from under the pointer.)
        typing.pin = ui.input(|i| i.pointer.hover_pos()).filter(|p| r.expand(4.0).contains(*p)).map(|_| typing.pin.unwrap_or(r.center()));
        typing.live |= got == Typed::Step;
        if let Some(why) = &typing.bad {
            under(ui, s, r, why);
        }
        if got == Typed::Drop {
            self.untype(doc, s.now);
            return;
        }
        let measured = s.measured.map(trace::sizes).unwrap_or_default().iter().find(|x| x.0 == of).map_or(0.0, |x| x.1 as f64);
        let size = typing.base.as_ref().map_or(measured, |b| b.0);
        let between = |n: &Number| {
            if let Some(size) = n.called(n.within(n.for_size(size, write::read(&typing.text, UNITS[s.unit].2 as f64).unwrap_or(size)))) {
                return format!("The nearest screw is {size}");
            }
            let (lo, hi) = n.range.unwrap_or_default();
            let (a, b) = (size + (lo - n.value) * n.k, size + (hi - n.value) * n.k);
            format!("Between {} and {}", length_text(a.min(b) as f32, s.unit), s.len(a.max(b) as f32))
        };
        if matches!(got, Typed::Open | Typed::Step) && !sent {
            // By a step it is seen at once. (As soon as it is known where its number is.)
            if typing.live && (known.done || known.of(of).is_some()) {
                typing.live = false;
                if let Some((n, mm)) = known.of(of).zip(write::read(&typing.text, UNITS[s.unit].2 as f64)) {
                    let v = n.for_size(size, mm);
                    if n.within(v) == v {
                        let base = typing.base.get_or_insert_with(|| (size, doc.text.clone(), crate::real::get(s.kind)));
                        let text = n.put(&base.1, v);
                        doc.hold(text, s.now);
                    } else {
                        typing.bad = Some(between(n));
                    }
                } else {
                    typing.bad = Some("It follows from other sizes".into());
                }
                ctx.request_repaint();
            }
            return;
        }
        let next = got == Typed::Next;
        let Some(mm) = write::read(&typing.text, UNITS[s.unit].2 as f64).filter(|v| *v > 0.0) else {
            // (Nothing that can be read: it was not meant.)
            if got == Typed::Done && !ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.untype(doc, s.now);
            } else {
                (typing.bad, typing.fresh) = (Some("That is not a size".into()), true);
            }
            return;
        };
        let Some(n) = known.of(of) else {
            typing.sent = !known.done;
            if known.done {
                typing.bad = Some("It follows from other sizes".into());
            }
            return;
        };
        let v = n.for_size(size, mm);
        if (mm - size).abs() < 0.005 {
            self.untype(doc, s.now);
        } else if n.within(v) != v {
            (typing.bad, typing.fresh) = (Some(between(n)), true);
        } else {
            let said = format!("{} to {}", length_text(size as f32, s.unit), s.len(mm as f32));
            let (text, before) = typing.base.take().map_or((doc.text.clone(), None), |b| (b.1, b.2));
            doc.hold(n.put(&text, v), s.now);
            (self.typing, self.before) = (None, before);
            self.landed(&said, s.at.part, None, Some(of), doc, s.now);
            if next && let Some(to) = self.tags.iter().cycle().skip_while(|t| t.of != of).skip(1).map(|t| t.of).find(|t| known.of(*t).is_some()) {
                self.type_size(s, to);
            }
        }
    }

    fn exactly(&self, of: Of, size: f32) -> f32 {
        self.tracer.known().numbers.iter().find(|n| n.0 == of).map_or(size, |n| n.1.exactly(size))
    }

    fn type_size(&mut self, s: &Stage, of: Of) {
        let size = s.measured.map(trace::sizes).unwrap_or_default().iter().find(|x| x.0 == of).map_or(0.0, |x| x.1);
        self.typed(Field::Size(of), length_text(self.exactly(of, size), s.unit));
    }

    fn typed(&mut self, field: Field, text: String) {
        self.typing = Some(Typing { field, first: text.clone(), text, fresh: true, sent: false, bad: None, at: self.now, live: false, base: None, raw: None, pin: None });
    }

    /// It is not to be changed after all.
    fn untype(&mut self, doc: &mut Doc, now: f64) {
        if self.typing.take().is_some_and(|t| t.base.is_some()) {
            doc.drop_held(now);
        }
    }

    /// The number in the field of a tool, where that is to be used: it was entered, it went by a
    /// step, or it is as it was to begin with, for one that is given up. And whether it is done with.
    fn number(&mut self, got: Option<Typed>, unit: usize) -> Option<(Field, f64, bool)> {
        let t = self.typing.as_mut()?;
        let unit = if t.raw.is_some() { 0 } else { unit };
        let read = |text: &str| write::read(text, UNITS[unit].2 as f64);
        let (field, v, done) = match got? {
            Typed::Open => return None,
            Typed::Let => {
                self.typing = None;
                return None;
            }
            Typed::Step => {
                t.live = true;
                (t.field, read(&t.text), false)
            }
            Typed::Done | Typed::Next => (t.field, read(&t.text), true),
            Typed::Drop => (t.field, read(&t.first).filter(|_| t.live), false),
        };
        if got != Some(Typed::Step) {
            self.typing = None;
        }
        v.map(|v| (field, v, done))
    }

    // ------------------------------------------------------------ pulling

    /// Something is taken hold of at `at`, and goes with the pointer from now on.
    fn begin(&mut self, s: &Stage, doc: &Doc, mut p: Pull, at: Pos2) {
        let (Some(grip), Some(b)) = (p.rail.reach(s, at), s.real) else { return };
        (p.grip, p.text, p.before) = (grip, doc.text.clone(), crate::real::get(s.kind));
        // (A flat side goes straight out; a round one, or a size, is seen as it is built.)
        self.along = p.before.clone().map(|base| {
            let (role, nth) = p.what.face.clone().map_or((String::new(), None), |(r, n)| (r, Some(n)));
            let held = others::Held { part: p.what.part, feature: p.what.feature.clone(), line: others::line(&role).into(), nth, all: p.what.face.is_none(), part_too: false };
            let on = ahead::standing(b, &p.text, p.what.part, &p.what.feature, p.what.face.as_ref().filter(|_| p.of == Of::Out).map(|(r, n)| (*n, r.clone())));
            others::Along::new(held, on, base)
        });
        let flat = p.what.of(b).and_then(|(part, f)| b.part(part)?.faces.get(f as usize)?.plane).is_some();
        self.ahead = p.what.face.clone().filter(|_| flat && matches!(p.rail, Rail::Way { .. })).map(|(role, nth)| ahead::Ahead::new(b, &p.text, p.what.part, &p.what.feature, Some((nth, role)), s.place(p.what.part).0));
        if p.of == Of::Diameter {
            let role = p.what.face.as_ref().map(|f| f.0.as_str());
            self.ahead = ahead::Ahead::wider(b, &p.text, p.what.part, &p.what.feature, role);
        }
        (self.note, self.pull) = (None, Some(p));
    }

    /// What is held goes as far as the pointer does, by whole steps.
    fn pulling(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc) {
        let ctx = ui.ctx().clone();
        let pointer = ui.input(|i| i.pointer.interact_pos());
        self.turned(s, doc, pointer);
        let Some(p) = &mut self.pull else { return };
        ctx.set_cursor_icon(if p.scrub { CursorIcon::ResizeHorizontal } else { CursorIcon::Grabbing });
        if let Some(t) = pointer.and_then(|at| p.rail.reach(s, at)) {
            let step = s.step(ui) / p.unit();
            let raw = p.number.value + (t - p.grip) as f64 / p.k;
            let fine = ui.input(|i| i.modifiers.shift);
            let v = p.number.stops(raw, fine).unwrap_or_else(|| step::snap(p.number.value, raw, step));
            let least = if p.number.value > 0.0 { step.min(p.number.value) } else { f64::MIN };
            let v = p.number.within(v.max(least));
            p.end = p.number.range.is_some_and(|(lo, hi)| raw < lo - step || raw > hi + step);
            p.out = ((v - p.number.value) * p.k) as f32;
            if v != p.to {
                p.to = v;
                let text = p.number.put_slid(&p.text, v, p.slid);
                match (&mut self.ahead, p.rail) {
                    (Some(a), _) if p.of == Of::Diameter => a.goes(&text, Vec3::X * ((v - p.number.value) * p.number.k / 2.0) as f32),
                    (Some(a), Rail::Way { way, .. }) => a.goes(&text, way * p.out),
                    _ => {}
                }
                doc.hold(text, s.now);
            }
        }
        let ended = if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            Some(false)
        } else if !ui.input(|i| i.pointer.any_down()) {
            Some(p.to != p.number.value)
        } else {
            None
        };
        // (As it is pulled it is looked over all the while.)
        let (before, of) = (p.before.clone(), Some(p.of));
        if doc.latest.as_ref().is_some_and(|l| !l.partial) && doc.shows_text() {
            self.broken = None;
            self.look_over(before.as_deref(), doc.latest.clone().as_deref(), of);
        }
        if let Some(p) = &self.pull {
            self.pulled(ui, s, p, pointer, doc.failing().map(refusal));
            self.aim = p.fork.as_ref().and_then(|_| p.what.of(s.real?));
        }
        if let Some(kept) = ended
            && let Some(p) = self.pull.take()
        {
            if kept {
                let said = format!("{} by {}", pretty(&p.what.feature), p.change(s));
                self.before = p.before;
                self.landed(&said, s.at.part, None, Some(p.of), doc, s.now);
            } else {
                doc.drop_held(s.now);
                self.broken = None;
            }
            // (What it is now is seen for a moment.)
            self.seen.0 = s.now + 1.4;
        }
        ctx.request_repaint();
    }

    /// Where the side was, dashed, and how much it is by now. `refused`: why it cannot be that.
    fn pulled(&self, ui: &Ui, s: &Stage, p: &Pull, pointer: Option<Pos2>, refused: Option<String>) {
        let painter = s.painter(ui);
        let shade = Stroke::new(1.5, alpha(s.t.text, 0.55));
        for run in super::traced::runs(&p.edges) {
            let on: Vec<Pos2> = run.iter().filter_map(|v| s.to(*v)).collect();
            dashed(&painter, &on, shade, 5.0, 4.0);
        }
        if let Some(f) = &p.fork {
            f.draw(s, &painter, ui.ctx(), p.out);
        }
        // (What is said of it, and under that what is wrong with it.)
        let mut under = 8.0f32;
        if let Some(at) = pointer {
            let end = p.number.range.filter(|_| p.end).map(|(lo, hi)| if p.to <= lo { "as small as it may be" } else if p.to >= hi { "as large as it may be" } else { "" });
            let end = end.filter(|e| !e.is_empty());
            let text = match end {
                Some(e) => format!("{}, {e}", p.said(s)),
                _ => p.said(s),
            };
            // (A size that is pulled by itself says so itself.)
            if matches!(p.rail, Rail::Way { .. }) || end.is_some() {
                // (Clear of the arrows.)
                let (off, align) = p.fork.as_ref().map_or((vec2(20.0, -22.0), Align2::LEFT_CENTER), edge::Fork::beside);
                let said = dark_tag(ui, &painter, at + off, &text, align);
                under = under.max(said.bottom() - at.y + 18.0);
            }
        }
        if let Some(why) = refused.as_ref().or(self.broken.as_ref().map(|b| &b.why))
            && let Some(at) = pointer
        {
            red_tag(ui, s, at + vec2(20.0, under), why);
        }
    }

    // ------------------------------------------------------------ notes

    /// What there is to say that went wrong with the last change, over the tools.
    fn notes(&mut self, ui: &mut Ui, s: &Stage) {
        let ctx = ui.ctx().clone();
        const STAYS: f64 = 6.0;
        let id = Id::NULL.with("hand-note");
        // (A check that broke is said as long as it is so.)
        let quiet = self.pull.is_some() || self.shift.is_some() || self.adjust.out();
        if self.note.is_none()
            && !quiet
            && let Some(b) = self.broken.as_ref().filter(|b| self.land.is_none() && s.real.is_some_and(|r| !r.partial && r.checks.iter().any(|c| c.text == b.check)))
        {
            let why = b.why.clone();
            self.note = Some(Note { text: why, check: true, at: s.now });
        }
        if let Some(n) = &self.note {
            let stays = n.check && self.broken.is_some();
            if s.now - n.at > STAYS && !stays && widgets::freeze().is_none() {
                self.note = None;
            } else if n.check && self.broken.is_none() {
                self.note = None;
            } else if !stays {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((STAYS + 0.02 - (s.now - n.at)).max(0.0)));
            }
        }
        let on = self.note.is_some() && self.pull.is_none();
        let k = widgets::tween(&ctx, id.with("k"), if on { 1.0 } else { 0.0 }, 0.28, widgets::ease);
        if let Some(n) = &self.note {
            ctx.data_mut(|d| d.insert_temp(id, n.text.clone()));
        }
        if k <= 0.0 {
            return;
        }
        let Some(text) = ctx.data(|d| d.get_temp::<String>(id)) else { return };
        // (Over the options of a tool that is out.)
        let y = s.foot - 12.0 - 46.0 * self.bar.k - 20.0;
        let most = (s.free.width() - 40.0).max(160.0);
        let g = widgets::galley_elide(ui, &text, sans(13.0, 540), s.t.text, most - 60.0);
        let w = g.size().x + 58.0;
        let r = Rect::from_center_size(pos2(s.free.center().x, y), vec2(w, 40.0));
        ui.scope(|ui| {
            ui.multiply_opacity(k);
            ui.with_visual_transform(egui::emath::TSTransform::from_translation(vec2(0.0, 10.0 * (1.0 - k))), |ui| {
                let _ = ui.interact(r, id.with("cover"), Sense::click_and_drag());
                let p = ui.painter().clone();
                widgets::tools_ground(&p, s.t, r);
                icons::paint(&p, icons::TRIANGLE_ALERT, pos2(r.left() + 24.0, r.center().y), 15.0, s.t.bad);
                put(&p, pos2(r.left() + 41.0, r.center().y), Align2::LEFT_CENTER, g);
            });
        });
    }
}

impl Pull {
    fn new(what: What, of: Of, number: Number, k: f64, rail: Rail, edges: Vec<[Vec3; 2]>) -> Self {
        let to = number.value;
        Self { what, of, number, k, slid: 0.0, rail, edges, grip: 0.0, out: 0.0, to, end: false, text: String::new(), before: None, fork: None, scrub: false }
    }

    /// "42 mm  +2": what it comes to, where the number is a size by itself, and how much more that is.
    fn said(&self, s: &Stage) -> String {
        let d = ((self.to - self.number.value) * self.unit()) as f32;
        if let Some(size) = self.number.called(self.to) {
            return format!("{size}  {}", s.len(self.to as f32));
        }
        if self.unit() != 1.0 || self.number.value <= 0.0 || d == 0.0 {
            return if d == 0.0 && self.number.value > 0.0 && self.unit() == 1.0 { s.len(self.to as f32) } else { self.change(s) };
        }
        format!("{}  {}{}", s.len(self.to as f32), if d >= 0.0 { "+" } else { "" }, length_text(d, s.unit))
    }

    /// Millimetres for one of its number.
    fn unit(&self) -> f64 {
        // (A number in inches goes in its own steps.)
        if self.k.abs() > 5.0 { self.k.abs() } else { 1.0 }
    }

    /// "+20 mm": how much more of the size it is.
    fn change(&self, s: &Stage) -> String {
        let d = ((self.to - self.number.value) * self.unit()) as f32;
        format!("{}{}", if d >= 0.0 { "+" } else { "" }, s.len(d))
    }
}

/// Why a change cannot be, of the error it makes.
fn refusal(d: &crate::real::Diag) -> String {
    match d.code.as_str() {
        "E0532" => "A rounded or beveled edge would be gone".into(),
        _ => short(&plain(&d.message)),
    }
}

/// The first of what is said, where that goes on and on.
fn short(text: &str) -> String {
    let first = text.split([';', ':']).next().unwrap_or(text).trim();
    let first = if first.chars().count() < 12 { text } else { first };
    if first.chars().count() > 110 { first.chars().take(108).collect::<String>() + "…" } else { first.into() }
}

/// What a build says of an error, without what is only of use in the Files tab.
fn plain(message: &str) -> String {
    let m = message.replace('`', "");
    let m = m.split(['\n', ';']).next().unwrap_or_default().trim();
    let mut c = m.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// "66 g, and it should be at most 60 g", of a check and what it came to.
fn why(text: &str, detail: &str) -> String {
    let ops = [("<=", "at most"), (">=", "at least"), ("==", "exactly"), ("<", "less than"), (">", "more than")];
    let Some((op, word)) = ops.iter().find(|o| text.contains(o.0)) else { return plain(if detail.is_empty() { text } else { detail }) };
    let (what, want) = text.split_once(op).unwrap_or((text, ""));
    let want = want.trim();
    // (`mass(tray) is 74.4 g (PLA, solid)`: the number of it.)
    let said = detail.strip_prefix(what.trim()).and_then(|d| d.trim_start().strip_prefix("is ")).unwrap_or(detail);
    let is = plain(said.split([',', '(', ';']).next().unwrap_or_default().trim());
    // (What it came to, where that is said by itself; else what is asked of.)
    if is.starts_with(|c: char| c.is_ascii_digit() || c == '-') && is.len() < 24 {
        let is = rounded(&is, want);
        format!("{is}, and it should be {word} {want}")
    } else {
        let (f, of) = what.trim().split_once('(').unwrap_or((what.trim(), ""));
        let of = of.trim_end_matches(|c: char| c != ')').trim_end_matches(')').split(',').next().unwrap_or_default().replace(['.', '_'], " ");
        let f = pretty(f);
        if of.is_empty() { format!("{f} should be {word} {want}") } else { format!("{f} of the {of} should be {word} {want}") }
    }
}

/// "68.4 g" of "68.448 g": no finer than it is told by, but never so that it reads as what is wanted.
fn rounded(is: &str, want: &str) -> String {
    let (n, unit) = is.split_once(' ').map_or((is, String::new()), |(n, u)| (n, format!(" {u}")));
    let first = |s: &str| s.split_whitespace().next().and_then(|n| n.parse::<f64>().ok());
    let Some(v) = first(n) else { return is.into() };
    let to = |d: i32| (v * 10f64.powi(d)).round() / 10f64.powi(d);
    let r = (if v.abs() >= 10.0 { 1 } else { 2 }..3).map(to).find(|r| Some(*r) != first(want)).unwrap_or(v);
    write::num(r) + &unit
}

/// The one one moves with: any way, unless it is one of its arrows that is held (`own`: it is not).
fn mover(ui: &mut Ui, t: &Theme, c: Pos2, k: f32, resp: &Response, own: bool) {
    let h = widgets::anim_with(ui, resp.id.with("h"), own && (resp.hovered() || resp.dragged()), 0.16, widgets::ease);
    let r = 11.0 * k * (1.0 + 0.14 * h);
    let p = ui.painter();
    p.circle_filled(c + vec2(0.0, 1.5), r + 1.5, alpha(Color32::BLACK, 0.16 * k));
    p.circle(c, r, Color32::WHITE, Stroke::new(1.5, ORANGE));
    icons::paint(p, icons::MOVE, c, 13.0 * k, widgets::lerp_color(ORANGE, t.text, 0.0));
}

/// A few words on a dark ground, at the pointer.
fn dark_tag(ui: &Ui, p: &egui::Painter, at: Pos2, text: &str, align: Align2) -> Rect {
    let g = galley(ui, text, mono(12.0, 600), Color32::WHITE);
    let r = align.anchor_size(at, g.size() + vec2(18.0, 11.0));
    p.rect_filled(r, cr(8.0), Color32::from_rgba_unmultiplied(0x23, 0x1f, 0x1c, 235));
    put(p, r.center(), Align2::CENTER_CENTER, g);
    r
}

/// The same for what is not right.
fn red_tag(ui: &Ui, s: &Stage, at: Pos2, text: &str) {
    let g = galley(ui, text, sans(12.5, 560), Color32::WHITE);
    let r = Align2::LEFT_CENTER.anchor_size(at, g.size() + vec2(18.0, 11.0));
    let r = r.translate(vec2((s.ws.right() - 12.0 - r.right()).min(0.0), 0.0));
    let p = s.painter(ui);
    p.rect_filled(r, cr(8.0), s.t.bad);
    put(&p, r.center(), Align2::CENTER_CENTER, g);
}

/// Why, under the field that is being typed in.
fn under(ui: &Ui, s: &Stage, r: Rect, why: &str) {
    let g = galley(ui, why, sans(12.0, 560), Color32::WHITE);
    let r = Align2::CENTER_TOP.anchor_size(r.center_bottom() + vec2(0.0, 6.0), g.size() + vec2(16.0, 9.0));
    s.painter(ui).rect_filled(r, cr(7.0), s.t.bad);
    put(&s.painter(ui), r.center(), Align2::CENTER_CENTER, g);
}

/// How wide the two arrows of a field are.
pub(super) const ARROWS: f32 = 17.0;

/// Where they are, in the field `r`.
fn beside(r: Rect) -> Rect {
    r.with_min_x(r.right() - ARROWS - 2.0)
}

/// Up and down at the end of the field `r`, `k` of the way there, and the keys for it: how many
/// steps it goes. One that is held goes on.
fn arrows(ui: &mut Ui, t: &Theme, r: Rect, id: Id, k: f32) -> i32 {
    const WAITS: f64 = 0.4;
    const EACH: f64 = 0.07;
    let ctx = ui.ctx().clone();
    let mut by = 0;
    if ctx.memory(|m| m.has_focus(id)) {
        let keys = |key| ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, key)) as i32;
        by += keys(egui::Key::ArrowUp) - keys(egui::Key::ArrowDown);
    }
    let all = beside(r);
    for (way, icon) in [(1, icons::CHEVRON_UP), (-1, icons::CHEVRON_DOWN)] {
        let half = if way > 0 { all.with_max_y(all.center().y) } else { all.with_min_y(all.center().y) };
        let own = id.with(("arrow", way));
        let resp = ui.interact(half, own, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if way > 0 { "More" } else { "Less" }));
        let now = ui.input(|i| i.time);
        if resp.is_pointer_button_down_on() {
            // (When it goes on by the next.)
            let next = ctx.data(|d| d.get_temp::<f64>(own));
            if next.is_none_or(|n| now >= n) {
                by += way;
                ctx.data_mut(|d| d.insert_temp(own, now + if next.is_none() { WAITS } else { EACH }));
            }
            ctx.request_repaint();
        } else {
            ctx.data_mut(|d| d.remove::<f64>(own));
        }
        let h = widgets::hover_css(ui, &resp);
        let c = pos2(all.center().x - 1.0, all.center().y - way as f32 * 4.0);
        icons::paint(ui.painter(), icon, c, 10.0, alpha(widgets::lerp_color(t.muted, ORANGE, h), k));
    }
    by
}

/// How far a step of it goes.
fn far(ui: &Ui, s: &Stage, typing: &Typing) -> f64 {
    match typing.raw {
        Some((_, far)) => if ui.input(|i| i.modifiers.shift) { 1.0 } else { far },
        None => s.step(ui),
    }
}

/// A size being typed, in `r`: what became of it.
fn field(ui: &mut Ui, s: &Stage, r: Rect, typing: &mut Typing, before: &str) -> Typed {
    // (What is no length is read as it is.)
    let of = if typing.raw.is_some() { 0 } else { s.unit };
    let (t, unit) = (s.t, typing.raw.map_or(UNITS[s.unit].0, |r| r.0));
    let far = far(ui, s, typing);
    let ctx = ui.ctx().clone();
    let id = Id::NULL.with(("hand-field", std::mem::discriminant(&typing.field), if let Field::Num(n) = typing.field { n } else { 0 }));
    let k = widgets::play(&ctx, typing.at, 0.0, 0.16, widgets::ease);
    let ink = if typing.bad.is_some() { t.bad } else { ORANGE };
    let _ = ui.interact(r, id.with("cover"), Sense::click_and_drag());
    let p = ui.painter().clone();
    let ring = r.expand(1.5 * k);
    p.rect_filled(r.expand(4.5 * k), cr(12.0), alpha(ink, 0.2 * k));
    p.rect(ring, cr(9.0), t.surface, Stroke::new(1.5, ink), StrokeKind::Inside);
    let font = mono(11.5, 600);
    // Up and down, with the keys or with the two at its end.
    let by = arrows(ui, t, r, id, k) as f64 * far;
    let stepped = by != 0.0 && step::on(&typing.text, by, of).is_some_and(|text| {
        (typing.text, typing.bad, typing.fresh) = (text, None, true);
        true
    });
    // (They leave the number the keys.)
    typing.fresh |= ui.input(|i| (i.pointer.any_down() || i.pointer.any_released()) && i.pointer.interact_pos().is_some_and(|p| beside(r).contains(p)));
    let (mut left, mut right) = (r.left() + 8.0, r.right() - 4.0 - ARROWS);
    if !before.is_empty() {
        let g = put(&p, pos2(left, r.center().y), Align2::LEFT_CENTER, galley(ui, before, font.clone(), t.muted));
        left = g.right() + 4.0;
    }
    if !unit.is_empty() {
        let g = put(&p, pos2(right, r.center().y), Align2::RIGHT_CENTER, galley(ui, unit, font.clone(), t.muted));
        right = g.left() - 4.0;
    }
    if typing.fresh {
        // (All of it, for the first key to take its place.)
        let mut st = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(typing.text.chars().count()))));
        st.store(&ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
    }
    let edit = egui::TextEdit::singleline(&mut typing.text).id(id).frame(egui::Frame::NONE).font(font).text_color(t.text).align(Align2::LEFT_CENTER).margin(egui::Margin::ZERO);
    let edit = ui.put(Rect::from_min_max(pos2(left, r.top() + 1.0), pos2(right.max(left + 8.0), r.bottom() - 1.0)), edit);
    if edit.changed() {
        typing.bad = None;
    }
    let (enter, esc, tab) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Tab)));
    let was_fresh = std::mem::take(&mut typing.fresh);
    if was_fresh {
        // (The click that opened it was beside it, and took the keys away again.)
        ctx.memory_mut(|m| m.request_focus(id));
    }
    let got = if esc {
        Typed::Drop
    } else if edit.lost_focus() && !was_fresh {
        if tab && !enter { Typed::Next } else { Typed::Done }
    } else if stepped {
        Typed::Step
    } else {
        Typed::Open
    };
    if got != Typed::Open {
        ctx.request_repaint();
    }
    got
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_that_broke_is_said_in_words() {
        assert_eq!(why("mass(lid) <= 60 g", "66 g"), "66 g, and it should be at most 60 g");
        assert_eq!(why("mass(tray) <= 62 g", "mass(tray) is 74.4 g (PLA, solid as modelled)"), "74.4 g, and it should be at most 62 g");
        assert_eq!(why("mass(tray) <= 62 g", "mass(tray) is 68.448 g"), "68.4 g, and it should be at most 62 g");
        assert_eq!(why("mass(tray) <= 62 g", "mass(tray) is 62.04 g"), "62.04 g, and it should be at most 62 g");
        assert_eq!(why("min_wall(case) >= 1.2", "0.8 mm, at the window"), "0.8 mm, and it should be at least 1.2");
        assert_eq!(why("size(case).x < 80", ""), "Size of the case should be less than 80");
        assert_eq!(why("fits(lid, case)", "the `lid` runs into `case`; move it"), "The lid runs into case");
    }

    #[test]
    fn a_pointer_is_followed_along_the_way_a_side_goes() {
        // From the front, straight at a point 7 up the way.
        let eye = Vec3::new(3.0, -100.0, 7.0);
        assert!((along((eye, Vec3::Y), Vec3::ZERO, Vec3::Z).unwrap() - 7.0).abs() < 1e-4);
        assert_eq!(along((eye, Vec3::Z), Vec3::ZERO, Vec3::Z), None);
    }
}
