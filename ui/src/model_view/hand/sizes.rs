//! The numbers a design is made from, by name: its params, and what a feature says itself
//! (`box.body.h`). The chat has sliders for those the agent shows (`lent.rs`); what is moved there
//! is built as it goes, and lands here as anything done by hand does.

use std::sync::Arc;

use ploceus_lang::Span;
use ploceus_lang::ast::{Expr, ExprKind, Item, Param};

use super::numbers::{self, Kind};
use super::write::{self, num};
use super::{Hand, pretty, refusal};
use crate::real::{Build, Doc};
use crate::shows::{Number, same};

/// One of them, with how far it may go.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Size {
    /// What it is called in the design.
    pub name: String,
    pub label: String,
    pub value: f64,
    pub range: (f64, f64),
    /// The only ones it may be, if the design says so.
    choices: Vec<f64>,
    step: f64,
    pub unit: Unit,
    at: Span,
    /// The unit that is written after it.
    wrote: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Unit {
    /// In mm, as the design has it: shown in what lengths are shown in.
    Length,
    Angle,
    Said(String),
    None,
}

/// A number that is written out.
fn plain(e: &Expr) -> Option<(f64, Option<String>)> {
    match &e.kind {
        ExprKind::Num { value, unit } => Some((*value, unit.clone())),
        ExprKind::Neg(e) => plain(e).map(|(v, u)| (-v, u)),
        _ => None,
    }
}

/// What it goes by: a few hundred steps from one end to the other, on round numbers.
fn step(lo: f64, hi: f64) -> f64 {
    let least = ((hi - lo) / 200.0).max(1e-3);
    let ten = 10f64.powf(least.log10().floor());
    [1.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= least * 0.999).unwrap_or(ten)
}

impl Size {
    fn new(name: &str, label: &str, value: f64, range: Option<(f64, f64)>, unit: Unit, at: Span, wrote: Option<String>) -> Size {
        // (Where the design does not say how far it may go: from half of it to twice that.)
        let (lo, hi) = range.filter(|r| r.1 > r.0).unwrap_or(if value == 0.0 { (-10.0, 10.0) } else { ((value / 2.0).min(value * 2.0), (value / 2.0).max(value * 2.0)) });
        let whole = unit == Unit::None && [value, lo, hi].iter().all(|v| v.fract() == 0.0);
        let count = unit == Unit::None && value.fract() == 0.0 && range.is_none();
        let (lo, hi) = if count { (lo.ceil().min(value), hi.floor()) } else { (lo, hi) };
        let step = if whole || count { 1.0 } else { step(lo, hi) };
        Size { name: name.into(), label: label.into(), value, range: (lo.min(value), hi.max(value)), choices: vec![], step, unit, at, wrote }
    }

    fn of_param(p: &Param, asked: &Number) -> Option<Size> {
        let (value, wrote) = plain(&p.value)?;
        let range = p.range.as_ref().and_then(|(lo, hi)| Some((plain(lo)?.0, plain(hi)?.0)));
        let mut choices: Vec<f64> = p.choices.iter().filter_map(|c| plain(c).map(|c| c.0)).collect();
        choices.sort_by(f64::total_cmp);
        let range = choices.first().zip(choices.last()).map(|(a, b)| (*a, *b)).or(range);
        let label = asked.label.clone().or_else(|| p.doc.clone().filter(|d| d.chars().count() <= 40)).unwrap_or_else(|| pretty(&p.name.name));
        let unit = match (asked.unit.as_deref(), wrote.as_deref()) {
            (_, Some("deg" | "°")) | (Some("deg" | "°"), None) => Unit::Angle,
            (_, Some("mm")) | (Some("mm"), None) => Unit::Length,
            (Some("count"), None) => Unit::None,
            (_, Some(u)) | (Some(u), None) if !u.is_empty() => Unit::Said(u.into()),
            _ => Unit::None,
        };
        Some(Size { choices, ..Size::new(&p.name.name, &label, value, range, unit, p.value.span, wrote) })
    }

    /// The nearest to `v` it can be.
    pub fn near(&self, v: f64) -> f64 {
        if let Some(c) = self.choices.iter().min_by(|a, b| (*a - v).abs().total_cmp(&(*b - v).abs())) {
            return *c;
        }
        // (Each end can be reached, wherever the steps fall.)
        let to = (v / self.step).round() * self.step;
        let (lo, hi) = self.range;
        if (v - lo).abs() < self.step * 0.5 { lo } else if (hi - v).abs() < self.step * 0.5 { hi } else { to.clamp(lo, hi) }
    }

    /// `v` with its unit, lengths in `unit`.
    pub fn says(&self, v: f64, unit: usize) -> String {
        match &self.unit {
            Unit::Length if unit == 0 => format!("{} mm", num(v)),
            Unit::Length => format!("{} {}", super::length_text(v as f32, unit), super::UNITS[unit].0),
            Unit::Angle => format!("{}°", num(v)),
            Unit::Said(u) => format!("{} {u}", num(v)),
            Unit::None => num(v),
        }
    }

    /// `src`, which it was read from, with it at `v`.
    fn put(&self, src: &str, v: f64) -> String {
        let unit = self.wrote.as_ref().map(|u| format!(" {u}")).unwrap_or_default();
        write::splice(src, self.at, &format!("{}{unit}", num(v)))
    }
}

/// Those of `asked` that `src` has as a number, or why one of them is none.
pub(crate) fn read(src: &str, asked: &[Number]) -> Vec<Result<Size, String>> {
    let file = ploceus_lang::parser::parse(src).0;
    let params: Vec<&Param> = file.items.iter().filter_map(|i| if let Item::Param(p) = i { Some(p) } else { None }).collect();
    let of = |a: &Number| {
        if let Some(p) = params.iter().find(|p| p.name.name == a.name).or_else(|| params.iter().find(|p| same(&p.name.name, &a.name))) {
            return Size::of_param(p, a).ok_or_else(|| format!("{} is worked out from others: show those.", p.name.name));
        }
        if let [part, feature, key] = a.name.split('.').collect::<Vec<_>>()[..] {
            let figs = numbers::of_feature(src, part, feature);
            if let Some(f) = figs.iter().find(|f| f.key == key).or_else(|| figs.iter().find(|f| same(f.label, key))) {
                let unit = match f.kind {
                    Kind::Length => Unit::Length,
                    Kind::Angle => Unit::Angle,
                    Kind::Count => Unit::None,
                };
                let label = a.label.clone().unwrap_or_else(|| format!("{} {}", pretty(feature), f.label.to_lowercase()));
                return Ok(Size::new(&a.name, &label, f.value, None, unit, f.span(), f.unit().map(String::from)));
            }
        }
        let names = params.iter().filter(|p| plain(&p.value).is_some()).map(|p| p.name.name.as_str()).collect::<Vec<_>>().join(", ");
        Err(format!("The design has no number {:?}. {}", a.name, if names.is_empty() { "It has no params; a feature's own number goes by part.feature.argument.".into() } else { format!("Its params: {names}.") }))
    };
    asked.iter().map(of).collect()
}

/// One of them on its way.
pub(super) struct Turn {
    size: Size,
    to: f64,
    text: String,
    before: Option<Arc<Build>>,
}

impl Hand {
    /// The slider of `size` is at `to`.
    pub fn turns(&mut self, doc: &mut Doc, size: &Size, to: f64, now: f64) {
        if self.turn_of.as_ref().is_none_or(|t| t.size.name != size.name) {
            self.put_away(doc, now);
            // (What was just let go of is still to be kept.)
            if self.land.is_some() {
                return;
            }
            self.note = None;
            self.turn_of = Some(Turn { size: size.clone(), to: size.value, text: doc.text.clone(), before: crate::real::get(doc.kind()) });
        }
        let Some(t) = &mut self.turn_of else { return };
        if to != t.to {
            t.to = to;
            doc.hold(if to == t.size.value { t.text.clone() } else { t.size.put(&t.text, to) }, now);
        }
    }

    /// Let go of, it stays as it is, if it builds.
    pub(super) fn let_go_of(&mut self, ctx: &egui::Context, doc: &mut Doc, now: f64) {
        if self.turn_of.is_none() {
            return;
        }
        let (esc, down) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.pointer.any_down()));
        ctx.request_repaint();
        if down && !esc {
            return;
        }
        let Some(t) = self.turn_of.take() else { return };
        if esc || t.to == t.size.value {
            doc.drop_held(now);
        } else {
            self.before = t.before;
            self.landed(&format!("{} {}", t.size.label, t.size.says(t.to, 0)), None, None, None, doc, now);
        }
    }

    /// What is wrong with what is being changed, or came of what was: why it cannot be, or the check
    /// that no longer holds.
    pub fn says(&self, doc: &Doc, now: f64) -> Option<String> {
        let note = self.note.as_ref().filter(|n| !n.check && now - n.at < 6.0).map(|n| n.text.clone());
        doc.failing().map(refusal).or(note).or_else(|| self.broken.as_ref().map(|b| b.why.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "param wall = 2.4 in 1.8..4\nparam vents = 7 in 3..9\nparam slope = 35 deg\nparam nut = 9 in [9, 15, 12] \"Nut trap\"\nlet out = wall * 2\nparam both = out\npart case material PLA {\n  body = box(40, 30, h: 20)\n}\n";

    fn ask(name: &str) -> Number {
        Number { name: name.into(), label: None, unit: None }
    }

    fn one(n: Number) -> Result<Size, String> {
        read(SRC, &[n]).remove(0)
    }

    #[test]
    fn a_number_is_a_param_or_a_features_own() {
        let w = one(Number { label: Some("Wall thickness".into()), unit: Some("mm".into()), ..ask("Wall") }).unwrap();
        assert_eq!((w.label.as_str(), w.value, w.range), ("Wall thickness", 2.4, (1.8, 4.0)));
        assert_eq!((w.says(2.4, 0), w.near(3.0123), w.near(3.99)), ("2.4 mm".into(), 3.0, 4.0));
        assert!(w.put(SRC, 3.05).starts_with("param wall = 3.05 in 1.8..4\n"));
        // What is counted goes by ones, and what may be only some things goes from one to the next.
        let v = one(ask("vents")).unwrap();
        assert_eq!((v.near(4.4), v.says(4.0, 0)), (4.0, "4".into()));
        let n = one(ask("nut")).unwrap();
        assert_eq!((n.label.as_str(), n.range, n.near(11.0)), ("Nut trap", (9.0, 15.0), 12.0));
        // Its unit stays; with no range it goes from half to twice as much.
        let s = one(ask("slope")).unwrap();
        assert_eq!((s.says(s.value, 0), s.range), ("35°".into(), (17.5, 70.0)));
        assert!(s.put(SRC, 40.0).contains("param slope = 40 deg\n"));
        let h = one(ask("case.body.h")).unwrap();
        assert_eq!((h.label.as_str(), h.value), ("Body height", 20.0));
        assert!(h.put(SRC, 25.0).contains("box(40, 30, h: 25)"));
    }

    #[test]
    fn what_is_no_number_says_what_there_is() {
        assert!(one(ask("both")).unwrap_err().contains("worked out"));
        assert!(one(ask("roof")).unwrap_err().contains("wall, vents, slope, nut"));
    }
}
