//! What is dragged, seen where the pointer has it before it is built there (`viewer/nudge.rs` draws
//! it): how far it was to go for each text that is built on the way, so that whichever of them is on
//! screen the rest of the way is known.

use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

use glam::{Quat, Vec3};

use super::{Hand, write};
use crate::real::{Build, Doc};
use crate::viewer::{self, Nudge, Way};

/// Something on its way.
pub(super) struct Ahead {
    part: &'static str,
    /// The features that go, whole; and the side that is pulled.
    whole: Vec<String>,
    side: Option<(String, u32, String)>,
    /// Only this one of several that are alike.
    nth: Option<u32>,
    /// It is round, and gets wider: these of its sides (by their roles). How far that is is the x of
    /// `texts` and `to`.
    round: Vec<String>,
    /// From the view to the part as it is built.
    turn: Quat,
    /// How far each text has it, and how far it is to be by now.
    texts: Vec<(u64, Vec3)>,
    to: Vec3,
}

fn key(text: &str) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(text)
}

/// What stands on `feature` of `part` in the design `text`, or on its side `side`, and on that again.
pub(super) fn standing(b: &Build, text: &str, part: &str, feature: &str, side: Option<(u32, String)>) -> Vec<String> {
    let on: Vec<(String, (String, u32, String))> = b.part(part).map_or(vec![], |p| p.features.iter().filter_map(|f| Some((f.name.clone(), write::on_side(text, part, &f.name)?))).collect());
    let mut all: Vec<String> = vec![];
    loop {
        let goes = |on: &(String, u32, String)| all.contains(&on.0) || on.0 == feature && side.as_ref().is_none_or(|s| s.0 == on.1 && s.1 == on.2);
        let more: Vec<String> = on.iter().filter(|(f, on)| f != feature && !all.contains(f) && goes(on)).map(|o| o.0.clone()).collect();
        if more.is_empty() {
            return all;
        }
        all.extend(more);
    }
}

impl Ahead {
    /// `whole` moves, or its side `side` is pulled, in the design `text`; with all that stands on it.
    /// `turn`: how the part is turned in the view.
    pub fn new(b: &Build, text: &str, part: &'static str, feature: &str, side: Option<(u32, String)>, turn: Quat) -> Self {
        let side = side.map(|(nth, role)| (feature.to_string(), nth, role));
        let mut whole: Vec<String> = if side.is_none() { vec![feature.into()] } else { vec![] };
        whole.extend(standing(b, text, part, feature, side.as_ref().map(|s| (s.1, s.2.clone()))));
        Self { part, whole, side, nth: None, round: vec![], turn: turn.inverse(), texts: vec![(key(text), Vec3::ZERO)], to: Vec3::ZERO }
    }

    /// Only the `nth` of several.
    pub fn only(self, nth: Option<u32>) -> Self {
        Self { nth, ..self }
    }

    /// All of the part, if so.
    pub fn and_all(mut self, b: &Build, all: bool) -> Self {
        if all && let Some(p) = b.part(self.part) {
            self.whole = p.features.iter().map(|f| f.name.clone()).collect();
        }
        self
    }

    /// What is round of `feature` (by the side `role`, where it is that that is held) gets wider, all
    /// of those there are of it.
    pub fn wider(b: &Build, text: &str, part: &'static str, feature: &str, role: Option<&str>) -> Option<Self> {
        let p = b.part(part)?;
        let own = |f: &crate::real::Face| f.feature == feature && f.surface == "cylinder" && role.is_none_or(|r| r == f.role);
        let all: Vec<u32> = (0..p.faces.len() as u32).filter(|f| own(&p.faces[*f as usize])).collect();
        let r = p.faces[*all.first()? as usize].radius?;
        // (The end of a slot goes with its sides, and a rounded corner with what it is of.)
        if all.iter().any(|f| p.faces[*f as usize].radius.is_none_or(|x| (x - r).abs() > 1e-3) || !viewer::round(p, *f)) {
            return None;
        }
        let mut round: Vec<String> = all.iter().map(|f| p.faces[*f as usize].role.clone()).collect();
        round.dedup();
        Some(Self { part, whole: vec![feature.into()], side: None, nth: None, round, turn: Quat::IDENTITY, texts: vec![(key(text), Vec3::ZERO)], to: Vec3::ZERO })
    }

    /// It is to be `by` from where it was (in the view), which is what `text` says.
    pub fn goes(&mut self, text: &str, by: Vec3) {
        self.to = by;
        let k = key(text);
        self.texts.retain(|t| t.0 != k);
        self.texts.push((k, by));
    }
}

impl Hand {
    /// How far what is dragged is from where the build on screen has it.
    pub fn ahead(&mut self, b: Option<&Build>, doc: Option<&Doc>) -> Option<Nudge> {
        let (a, b, doc) = (self.ahead.as_mut()?, b?, doc?);
        if self.pull.is_none() && self.shift.is_none() {
            // (Let go of: until it is built, or is not to be.)
            if doc.shows_text() || self.land.is_none() && !doc.holding() && doc.settled() {
                self.ahead = None;
                return None;
            }
            if !doc.holding() && self.land.is_none() {
                a.to = a.texts.iter().find(|t| t.0 == key(&doc.text)).map_or(a.to, |t| t.1);
            }
        }
        let on = key(doc.on_screen());
        let by = a.turn * (a.to - a.texts.iter().find(|t| t.0 == on)?.1);
        let p = b.part(a.part)?;
        let goes = |f: &crate::real::Face| a.whole.contains(&f.feature) && a.nth.is_none_or(|n| n == f.instance) && (a.round.is_empty() || a.round.contains(&f.role));
        let faces = p.faces.iter().enumerate().filter(|(_, f)| goes(f) || a.side.as_ref().is_some_and(|s| s.0 == f.feature && s.1 == f.instance && s.2 == f.role));
        let round = !a.round.is_empty();
        Some(Nudge { part: a.part, faces: faces.map(|f| f.0 as u32).collect(), by: if round { Way::Wider(by.x) } else { Way::By(by) }, pulls: a.side.is_some() || round })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_on_it_goes_with_it() {
        let src = "part a material PLA {\n  body = box(40, 30, h: 20)\n  peg = add box(6, 6, h: 5) on body.top\n  hole = cut hole(d: 2, depth: 3) on peg.top\n  tab = add box(6, 4, h: 5) on body.side(+x)\n}\n";
        let b = crate::real::sketch(src, None);
        let of = |feature: &str, side: Option<(u32, String)>| Ahead::new(&b, src, "a", feature, side, Quat::IDENTITY).whole;
        assert_eq!(of("peg", None), ["peg", "hole"]);
        assert_eq!(of("body", Some((0, "top".into()))), ["peg", "hole"]);
        assert_eq!(of("tab", None), ["tab"]);
    }
}
