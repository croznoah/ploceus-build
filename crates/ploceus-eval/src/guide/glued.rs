//! What is glued, taped or pasted in each step: when the second of the two goes in.

use super::*;
use crate::adhesives::Form;

#[derive(Clone, Debug)]
pub struct Glued {
    /// "Superglue".
    pub name: String,
    pub form: &'static Form,
    /// What to do, and how long it takes.
    pub text: String,
    /// The parts, by index: the faces to mark are where the first lies on the second.
    pub pairs: Vec<(usize, usize)>,
    /// What buys it: index into `Model::hardware`.
    pub line: Option<usize>,
}

pub(super) fn put(w: &Work, g: &mut Guide) {
    let m = w.model;
    for gl in m.glues.iter().chain(&m.pastes) {
        let (a, b) = gl.parts;
        let at = |s: &Stage, i: usize| s.pieces.iter().any(|p| p.item == Item::Part(i));
        let there = |s: &Stage, i: usize| at(s, i) || s.before.contains(&Item::Part(i));
        let Some(s) = g.stages.iter_mut().find(|s| (at(s, a) || at(s, b)) && there(s, a) && there(s, b)) else { continue };
        // (Marked on the one that goes in, or on the smaller of two that do.)
        let big = |i: usize| w.solids[i].as_ref().map_or(0.0, size);
        let turn = |i: usize| s.pieces.iter().find(|p| p.item == Item::Part(i)).map_or(-1, |p| p.turn as i64);
        let pair = if (turn(a), -big(a)) >= (turn(b), -big(b)) { (a, b) } else { (b, a) };
        let (name, form, then) = match &gl.with {
            Some(w) => (w.name.clone(), w.kind.map_or(&Form::Glue, |k| &k.form), w.kind.map_or("Hold it for as long as its packet says.", |k| k.then)),
            None => ("Glue".into(), &Form::Glue, "Hold it for as long as its packet says."),
        };
        if let Some(had) = s.glued.iter_mut().find(|h| h.name == name) {
            had.pairs.push(pair);
            had.text = had.text.replacen("marked face.", "marked faces.", 1);
            continue;
        }
        let line = m.hardware.iter().position(|l| l.kind == crate::glues::KIND && (l.title.as_ref().unwrap_or(&l.words)).eq_ignore_ascii_case(&name));
        s.glued.push(Glued { text: format!("{name} on the marked face. {then}"), name, form, pairs: vec![pair], line });
    }
}
