//! All the numbers of a feature that is there, on the bar, to be typed over or dragged one by one,
//! with the model going along.

use egui::{Pos2, Ui};

use super::super::{UNITS, length_text};
use super::bar::Bit;
use super::numbers::{self, Fig, Kind};
use super::{Field, Hand, Stage, pretty, refusal, red_tag, write};
use crate::real::Doc;
use crate::widgets;

/// The one whose numbers they are.
struct Live {
    part: &'static str,
    name: String,
    /// The design as it was, as it is now, and as it last did build.
    base: String,
    cur: String,
    good: Option<String>,
    /// The numbers that are not what they were to begin with.
    vals: Vec<(String, f64)>,
}

#[derive(Default)]
pub struct Adjust {
    on: Option<Live>,
}

/// What a bit of the bar is for.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Num(usize),
    Done,
    Nothing,
}

/// A number as it is typed: a unit, and how far one step is (none: as lengths are).
type Raw = Option<(&'static str, f64)>;

/// How a number reads on the bar, and what it is typed in.
fn reads(f: &Fig, unit: usize) -> (String, Raw) {
    match f.kind {
        Kind::Length => (format!("{} {}", length_text(f.value as f32, unit), UNITS[unit].0), None),
        Kind::Count => (write::num(f.value), Some(("", 1.0))),
        Kind::Angle => (format!("{}°", write::num(f.value)), Some(("°", 5.0))),
    }
}

impl Live {
    fn figs(&self) -> Vec<Fig> {
        numbers::of_feature(&self.cur, self.part, &self.name)
    }

    /// The design with its numbers as they are to be.
    fn text(&self) -> String {
        self.vals.iter().fold(self.base.clone(), |src, (key, v)| {
            let figs = numbers::of_feature(&src, self.part, &self.name);
            figs.iter().find(|f| f.key == *key).map_or(src.clone(), |f| numbers::put(&src, f, *v))
        })
    }

    fn set(&mut self, key: &str, v: f64) {
        match self.vals.iter_mut().find(|x| x.0 == key) {
            Some(x) => x.1 = v,
            None => self.vals.push((key.into(), v)),
        }
        self.cur = self.text();
    }
}

impl Adjust {
    /// It is open.
    pub fn out(&self) -> bool {
        self.on.is_some()
    }

    pub fn drop_it(&mut self) {
        self.on = None;
    }

    /// Something of it was changed, and did build.
    pub fn changed(&self) -> bool {
        self.on.as_ref().is_some_and(|l| l.good.is_some())
    }
}

impl Hand {
    /// Change the numbers of something that is there.
    pub(super) fn adjust(&mut self, doc: &mut Doc, part: &'static str, feature: String, now: f64) {
        if numbers::of_feature(&doc.text, part, &feature).is_empty() {
            self.wrong("It has no numbers of its own to change", now);
            return;
        }
        self.put_away(doc, now);
        self.turn += 1;
        self.note = None;
        self.adjust.on = Some(Live { part, name: feature, base: doc.text.clone(), cur: doc.text.clone(), good: None, vals: vec![] });
    }

    /// Its bar, and done with by a click beside it.
    pub(super) fn adjusts(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc) {
        self.adjust_bar(ui, s, doc);
        if !self.adjust.out() || self.land.is_some() {
            return;
        }
        let Some(l) = &mut self.adjust.on else { return };
        if doc.shows_text() && doc.holding() {
            l.good = Some(l.cur.clone());
        }
        if doc.settled() && !doc.shows_text() {
            let why = failed(doc).unwrap_or("That does not fit".into());
            let bar = s.foot - 12.0 - 40.0 - 20.0;
            let w = widgets::text_width(ui, &why, crate::theme::sans(12.5, 560)) + 18.0;
            red_tag(ui, s, Pos2::new((s.free.center().x - w / 2.0).max(s.ws.left() + 12.0), bar), &why);
        }
        let enter = s.keys && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if self.typing.is_none() && (s.resp.clicked() || enter) {
            self.adjusted(doc, s.now);
            ui.ctx().request_repaint();
        }
    }

    /// It is as it should be: it stays, as it last did build.
    pub(super) fn adjusted(&mut self, doc: &mut Doc, now: f64) {
        let Some(l) = self.adjust.on.take() else { return };
        self.typing = None;
        if !doc.holding() {
            // (Nothing of it was changed.)
            return;
        }
        if doc.settled() && !doc.shows_text() {
            let why = failed(doc);
            let Some(good) = l.good else {
                doc.drop_held(now);
                self.wrong(why.unwrap_or("That does not fit".into()), now);
                return;
            };
            doc.hold(good, now);
        }
        self.landed(&format!("{} changed", pretty(&l.name)), Some(l.part), Some(l.name), None, doc, now);
    }

    fn adjust_bar(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc) {
        let Some(l) = &self.adjust.on else {
            self.bar.leave(ui, s);
            return;
        };
        let figs = l.figs();
        let mut bits = vec![(Bit::Say(pretty(&l.name)), Does::Nothing)];
        let mut raws = vec![];
        for (n, f) in figs.iter().take(7).enumerate() {
            let (text, raw) = reads(f, s.unit);
            raws.push(raw);
            bits.push((Bit::Num(f.label, text), Does::Num(n)));
        }
        bits.push((Bit::Go("Done"), Does::Done));
        let which = self.typing.as_ref().and_then(|t| if let Field::Num(n) = t.field { bits.iter().position(|b| b.1 == Does::Num(n)) } else { None });
        let (bits, does): (Vec<Bit>, Vec<Does>) = bits.into_iter().unzip();
        let did = self.bar.show(ui, s, "numbers", bits, which.zip(self.typing.as_mut()));
        let next = did.typed == Some(super::Typed::Next);
        if let Some((Field::Num(n), v, _)) = self.number(did.typed, s.unit)
            && let Some(f) = figs.get(n)
        {
            let v = match f.kind {
                Kind::Count => v.round().max(1.0),
                Kind::Angle => v,
                Kind::Length => v.max(0.01),
            };
            if let Some(l) = &mut self.adjust.on
                && v != f.value
            {
                l.set(&f.key, v);
                doc.hold(l.cur.clone(), s.now);
            }
            if next {
                self.type_num(&figs, &raws, n + 1, s.unit);
            }
            ui.ctx().request_repaint();
        }
        let Some(i) = did.clicked else { return };
        ui.ctx().request_repaint();
        match does[i] {
            Does::Num(n) => self.type_num(&figs, &raws, n, s.unit),
            Does::Done => self.adjusted(doc, s.now),
            Does::Nothing => {}
        }
    }

    /// Type over the `n`th number on the bar.
    fn type_num(&mut self, figs: &[Fig], raws: &[Raw], n: usize, unit: usize) {
        let (Some(f), Some(raw)) = (figs.get(n), raws.get(n)) else { return };
        let text = if raw.is_some() { write::num(f.value) } else { length_text(f.value as f32, unit) };
        self.typed(Field::Num(n), text);
        if let Some(t) = &mut self.typing {
            t.raw = *raw;
        }
    }
}

/// Why it did not build.
fn failed(doc: &Doc) -> Option<String> {
    doc.failing().map(refusal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_of_a_feature_can_be_another_and_builds() {
        let src = "part a material PLA {\n  body = box(40, 30, h: 20)\n  g = add gear(teeth: 20, module: 1, h: 6, helix: 20) on body.top at {x: 5}\n  p = cut hole(d: 3, depth: 4) on body.side(+x) at row(3, 7)\n}\n";
        for (name, n) in [("body", 3), ("g", 4), ("p", 4)] {
            let mut l = Live { part: "a", name: name.into(), base: src.into(), cur: src.into(), good: None, vals: vec![] };
            let figs = l.figs();
            assert_eq!(figs.len(), n, "{name}");
            for f in &figs {
                l.set(&f.key, f.value + 1.0);
                // (Set again, it is what it was set to last.)
                l.set(&f.key, f.value + 0.5 * f64::from(f.kind != Kind::Count) + f64::from(f.kind == Kind::Count));
            }
            for (was, is) in figs.iter().zip(l.figs()) {
                assert_eq!(is.value, was.value + if was.kind == Kind::Count { 1.0 } else { 0.5 }, "{name}: {}", was.label);
            }
            let b = crate::real::sketch(&l.cur, None);
            assert_eq!(b.errors, 0, "{}", l.cur);
        }
    }
}
