//! A number is dragged: to the right for more, to the left for less, by a step every few points.
//! Those on the model (`hand.rs`), on the pill of a tool (`bar.rs`), and on the part's card: how
//! large it is, and how full.

use egui::{CursorIcon, Key, Ui, pos2, vec2};
use glam::Vec3;

use super::trace::{Of, Traced, Tracer, What};
use super::{Hand, Pull, Rail, Stage, Typed, Typing, made, step};
use crate::real::{Build, Doc, Part};

/// How far the pointer goes for one step, points.
pub(super) const EACH: f32 = 5.0;

/// Whole steps that the pointer has gone.
pub(super) fn steps(went: f32) -> i32 {
    (went / EACH).trunc() as i32
}

/// Millimetres for a point the pointer goes, of a size: a step every few, and more of what is large.
pub(super) fn per(step: f64, size: f32) -> f32 {
    (step as f32 / EACH).max(size.abs() / 400.0)
}

/// A number on the pill in mid drag.
pub(super) struct Scrub {
    /// Which of the bits.
    pub bit: usize,
    /// Where it was taken hold of, and what it was.
    pub x: f32,
    pub from: Option<String>,
}

impl Scrub {
    /// It goes with the pointer. `far`: one step; `of`: the unit it is in.
    pub fn go(&mut self, ui: &Ui, typing: &mut Typing, far: f64, of: usize) -> Typed {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            return Typed::Drop;
        }
        let from = self.from.get_or_insert_with(|| typing.text.clone());
        let n = ui.input(|i| i.pointer.latest_pos()).map_or(0, |p| steps(p.x - self.x));
        let to = if n == 0 { Some(from.clone()) } else { step::on(from, n as f64 * far, of) };
        if let Some(to) = to.filter(|t| *t != typing.text && !t.is_empty()) {
            typing.text = to;
            return Typed::Step;
        }
        if ui.input(|i| i.pointer.any_down()) { Typed::Open } else { Typed::Let }
    }
}

/// What is being done to a number on the part's card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Hold {
    /// The pointer is on it.
    Over,
    /// It was taken hold of, here.
    Taken(egui::Pos2),
}

/// The numbers on the part's card: which of its three sizes is wanted, and how full it is.
#[derive(Default)]
pub(super) struct Card {
    want: Option<(&'static str, usize, Hold)>,
    tracer: Tracer,
    /// What is known of each of the three, for the design as it is.
    known: (String, Vec<(What, Traced)>),
    fill: Option<Fill>,
}

/// How full the prints are, in mid drag.
struct Fill {
    x: f32,
    from: f64,
    to: f64,
    text: String,
    before: Option<std::sync::Arc<Build>>,
}

/// The side a part ends at along an axis, and which size of it that is.
fn end(p: &Part, axis: usize) -> Option<(What, Of)> {
    let n = Vec3::AXES[axis];
    let what = |f: &crate::real::Face| What { part: p.name, feature: f.feature.clone(), face: Some((f.role.clone(), f.instance)) };
    let flat = p.faces.iter().filter(|f| !f.feature.is_empty() && f.plane.is_some_and(|(at, m)| m.dot(n) > 0.9999 && (at[axis] - p.hi[axis]).abs() < 0.02));
    if let Some(f) = flat.max_by(|a, b| a.area.total_cmp(&b.area)) {
        return Some((what(f), Of::Out));
    }
    // (Something round is as wide as that.)
    let wide = (p.hi - p.lo)[axis] as f64;
    let round = p.faces.iter().find(|f| f.surface == "cylinder" && !f.feature.is_empty() && f.radius.is_some_and(|r| (2.0 * r - wide).abs() < 0.05));
    round.map(|f| (what(f), Of::Diameter))
}

impl Hand {
    /// One of the three numbers of how large `part` is.
    pub fn sized_on_card(&mut self, part: &'static str, axis: usize, how: Hold) {
        // (What is held is not let go of for being pointed at.)
        if !matches!(self.card.want, Some((_, _, Hold::Taken(_)))) {
            self.card.want = Some((part, axis, how));
        }
    }

    /// Whether each of them can be changed, as far as that is known.
    pub fn card_sizes(&self, b: &Build, part: &str) -> [Option<bool>; 3] {
        let Some(p) = b.part(part) else { return [None; 3] };
        [0, 1, 2].map(|axis| match end(p, axis) {
            None => Some(false),
            Some((what, of)) => {
                let k = self.card.known.1.iter().find(|k| k.0 == what)?;
                if k.1.of(of).is_some() { Some(true) } else { k.1.done.then_some(false) }
            }
        })
    }

    /// How full the prints are taken hold of at `x`.
    pub fn fills(&mut self, doc: &mut Doc, b: &Build, x: f32, now: f64) {
        self.put_away(doc, now);
        if self.land.is_some() {
            return;
        }
        let from = (b.machine.infill * 1000.0).round() / 10.0;
        self.card.fill = Some(Fill { x, from, to: from, text: doc.text.clone(), before: crate::real::get(doc.kind()) });
    }

    /// How full they are by now, while that is dragged.
    pub fn filling(&self) -> Option<f64> {
        self.card.fill.as_ref().map(|f| f.to)
    }

    pub(super) fn card_numbers(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc, free: bool) {
        self.filled(ui, s, doc);
        let ctx = ui.ctx().clone();
        let Some((part, axis, how)) = self.card.want else { return };
        let down = ui.input(|i| i.pointer.any_down());
        let over = how == Hold::Over || !down;
        if over {
            self.card.want = None;
        }
        if self.pull.is_some() || self.adjust.out() || !free || !doc.shows_text() || doc.holding() {
            return;
        }
        let Some((p, (what, of))) = s.real.and_then(|b| b.part(part)).and_then(|p| Some((p, end(p, axis)?))) else { return };
        if self.card.known.0 != doc.text {
            self.card.known = (doc.text.clone(), vec![]);
        }
        if !self.card.known.1.iter().any(|k| k.0 == what && k.1.done) {
            let folder = doc.path.parent().map(std::path::Path::to_path_buf);
            let got = self.card.tracer.ask(&ctx, &doc.text, folder, Some(what.clone())).clone();
            self.card.known.1.retain(|k| k.0 != what);
            self.card.known.1.push((what.clone(), got));
        }
        let Hold::Taken(from) = how else { return };
        if over {
            return;
        }
        let known = self.card.known.1.iter().find(|k| k.0 == what).map(|k| &k.1);
        let Some(n) = known.and_then(|k| k.of(of)).cloned() else {
            // (It is waited for, with the pointer held.)
            if known.is_some_and(|k| k.done) {
                self.card.want = None;
            }
            return;
        };
        self.card.want = None;
        let size = (p.hi - p.lo)[axis];
        let rail = Rail::Line { from, dir: vec2(1.0, 0.0), per: per(s.step(ui), size) };
        // (About its middle, as on the model: what stands on it stays in the middle of it too.)
        let k = n.k;
        self.typing = None;
        self.begin(s, doc, Pull { scrub: true, ..Pull::new(what, of, n, k, rail, vec![]) }, from);
        ctx.request_repaint();
    }

    fn filled(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc) {
        let Some(f) = &mut self.card.fill else { return };
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        ui.ctx().request_repaint();
        let (esc, down, fine, at) = ui.input(|i| (i.key_pressed(Key::Escape), i.pointer.any_down(), i.modifiers.shift, i.pointer.latest_pos().unwrap_or(pos2(f.x, 0.0))));
        let to = full(f.from, steps(at.x - f.x), if fine { 1.0 } else { 5.0 });
        if to != f.to && down && !esc {
            f.to = to;
            let text = if to == f.from { Some(f.text.clone()) } else { made::put(&f.text, "", &made::Say::Printer("infill", format!("{to}"))).map(|t| t.0) };
            if let Some(text) = text {
                doc.hold(text, s.now);
            }
        }
        if down && !esc {
            return;
        }
        let Some(f) = self.card.fill.take() else { return };
        if esc || f.to == f.from {
            doc.drop_held(s.now);
        } else {
            self.before = f.before;
            self.landed(&format!("Infill {}%", f.to), s.at.part, None, None, doc, s.now);
        }
    }

    pub(super) fn fills_now(&self) -> bool {
        self.card.fill.is_some()
    }
}

/// So many steps from `from`, on whole ones, and never nothing at all.
fn full(from: f64, steps: i32, each: f64) -> f64 {
    if steps == 0 { from } else { (((from / each).round() + steps as f64) * each).clamp(each, 100.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::real::sketch;

    #[test]
    fn a_step_is_every_few_points_either_way() {
        assert_eq!([0.0, 4.9, 5.0, 26.0, -4.9, -5.0, -11.0].map(steps), [0, 0, 1, 5, 0, -1, -2]);
        // A step at a time for what is small, and more for what is large.
        assert_eq!(per(1.0, 40.0), 0.2);
        assert_eq!(per(1.0, 400.0), 1.0);
    }

    #[test]
    fn how_full_goes_by_whole_steps_and_never_to_nothing() {
        assert_eq!([full(100.0, -3, 5.0), full(100.0, 2, 5.0), full(15.0, -9, 5.0), full(12.0, 1, 5.0), full(12.0, 0, 5.0), full(20.0, 3, 1.0)], [85.0, 100.0, 5.0, 15.0, 12.0, 23.0]);
    }

    #[test]
    fn each_size_of_a_part_has_a_side_to_go_by() {
        let b = sketch("part a material PLA {\n  body = box(40, 30, h: 20)\n  knob = add cylinder(d: 8, h: 6) on body.top\n}\npart r material PLA {\n  rod = cylinder(d: 12, h: 30)\n}\n", None);
        let on = |p: &str, axis| end(b.part(p).unwrap(), axis).map(|(w, of)| (w.feature, w.face.unwrap().0, of));
        assert_eq!(on("a", 0), Some(("body".into(), "side(+x)".into(), Of::Out)));
        assert_eq!(on("a", 2), Some(("knob".into(), "top".into(), Of::Out)));
        assert_eq!(on("r", 1).map(|o| (o.0, o.2)), Some(("rod".into(), Of::Diameter)));
        assert_eq!(on("r", 2), Some(("rod".into(), "top".into(), Of::Out)));
    }
}
