//! Pulling one side of something and not the one across from it: it gets larger both ways from where
//! it is put, so it has to be put half as much further along, and with it whatever else in the design
//! goes by the same number (a hole that is `width / 2 - 5` from the middle of what is `width` wide).

use std::collections::HashSet;

use glam::{Quat, Vec3};
use ploceus_lang::Span;
use ploceus_lang::ast::{Expr, ExprKind, Feature, FeatureOp, File, Item, Mode};

use super::super::PickPart;
use super::flat::Flat;
use super::trace::{self, What};
use super::write;
use crate::real::Build;

/// What to change besides the number.
#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    /// Where these are put, for them to go that way.
    Along(Vec<Spot>, Vec3),
    /// Words for the line that puts the part on another: the side that is to stay is kept to one there.
    Kept(usize, String),
}

/// One `{x: …, y: …}`, or where one would go.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    span: Span,
    /// The word before it, where there is none yet.
    lead: &'static str,
    /// What it says of x, y and z, and what each is without that.
    said: [Option<Said>; 3],
    none: [Option<f64>; 3],
}

/// What is written for one way: and, of a list one of which is taken (`[50, 80, -52][i]`), where in
/// it that one is.
#[derive(Clone, Debug, PartialEq)]
struct Said {
    text: String,
    one: Option<std::ops::Range<usize>>,
}

impl Said {
    /// The `i`th of what a record says, whose own span is `all`. (A bracket round it is not of its
    /// expression.)
    fn of(src: &str, fields: &[(ploceus_lang::ast::Ident, Expr)], i: usize, all: Span) -> Self {
        let from = src.get(fields[i].0.span.end as usize..).and_then(|t| t.find(':')).map_or(fields[i].1.span.start as usize, |k| fields[i].0.span.end as usize + k + 1);
        let to = fields.get(i + 1).map_or((all.end as usize).saturating_sub(1), |n| n.0.span.start as usize);
        let whole = src.get(from..to).unwrap_or_default();
        let text = whole.trim_end().trim_end_matches(',').trim();
        let start = from + whole.len() - whole.trim_start().len();
        let one = one_of(&fields[i].1).map(|s| s.start as usize - start..s.end as usize - start).filter(|r| r.end <= text.len());
        Self { text: text.into(), one }
    }

    fn more(&self, by: f64) -> String {
        match &self.one {
            Some(r) => format!("{}{}{}", &self.text[..r.start], more(&self.text[r.clone()], by), &self.text[r.end..]),
            None => more(&self.text, by),
        }
    }
}

/// The one of a list that is taken, where that is written by its number (as it is for each of
/// several parts made alike) and is as it is or in a sum.
fn one_of(e: &Expr) -> Option<Span> {
    use ploceus_lang::ast::BinOp;
    match &e.kind {
        ExprKind::Index { base, index } => match (&base.kind, &index.kind) {
            (ExprKind::List(l), ExprKind::Num { value, .. }) => l.get((*value as usize).checked_sub(1)?).filter(|e| write::literal(e).is_some()).map(|e| e.span),
            _ => None,
        },
        ExprKind::Binary { op: BinOp::Add, lhs, rhs } => one_of(lhs).or_else(|| one_of(rhs)),
        ExprKind::Binary { op: BinOp::Sub, lhs, .. } => one_of(lhs),
        _ => None,
    }
}

const AXES: [&str; 3] = ["x", "y", "z"];

/// `text` and `by` more: `20 - 5` and 2 is `20 - 3`.
fn more(text: &str, by: f64) -> String {
    let num = |v: f64| write::num((v * 1000.0).round() / 1000.0);
    if let Ok(v) = text.replace(' ', "").parse::<f64>() {
        return num(v + by);
    }
    // (The last of a sum, where that is a number by itself.)
    let tail = text.rfind([' ']).filter(|i| text[..*i].ends_with([' ', '+', '-']) || text[..*i].ends_with(" +") || text[..*i].ends_with(" -"));
    let last = tail.and_then(|i| {
        let v: f64 = text[i + 1..].parse().ok()?;
        let head = text[..i].trim_end();
        let (head, sign) = head.strip_suffix('+').map(|h| (h, 1.0)).or_else(|| head.strip_suffix('-').map(|h| (h, -1.0)))?;
        // (Within brackets, or after a sign of its own, it is not of the whole.)
        let open = |c, d| head.matches(c).count() != head.matches(d).count();
        (head.ends_with(' ') && !open('(', ')') && !open('[', ']')).then_some((head.trim_end(), sign * v))
    });
    let (head, v) = last.map_or((text, by), |(h, v)| (h, v + by));
    match (v * 1000.0).round() / 1000.0 {
        0.0 => head.to_string(),
        v => format!("{head} {} {}", if v < 0.0 { "-" } else { "+" }, num(v.abs())),
    }
}

impl Spot {
    fn moved(&self, by: Vec3) -> (Span, String) {
        let mut out = vec![];
        for i in 0..3 {
            let d = by[i] as f64;
            match &self.said[i] {
                Some(t) => out.push(format!("{}: {}", AXES[i], if d.abs() > 1e-6 { t.more(d) } else { t.text.clone() })),
                None if d.abs() > 1e-6 => out.push(format!("{}: {}", AXES[i], more(&write::num(self.none[i].unwrap_or(0.0)), d))),
                None => {}
            }
        }
        (self.span, if out.is_empty() { String::new() } else { format!("{}{{{}}}", self.lead, out.join(", ")) })
    }
}

/// Where a feature is put that is not at one place of its own numbers: worked out from others, one of
/// several, or all of a pattern. Each of these goes for it to go. (`nth`: that one alone, where each
/// has a place of its own, from 1. `mid`: where it is without a word, for what is left out.)
pub fn places(src: &str, part: &str, feature: &str, nth: Option<u32>, mid: [Option<f64>; 3]) -> Option<Vec<Spot>> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let FeatureOp::Shape { clauses, .. } = &write::feature_of(&file, part, feature)?.op else { return None };
    if clauses.iter().any(|c| matches!(c.kw.name.as_str(), "between" | "mirror")) {
        return None;
    }
    let on = clauses.iter().any(|c| c.kw.name == "on");
    let none = if on { mid } else { [Some(0.0); 3] };
    let record = |e: &Expr| match &e.kind {
        ExprKind::Record(fields) if fields.iter().all(|f| AXES.contains(&f.0.name.as_str())) => {
            Some(Spot { span: e.span, lead: "", said: AXES.map(|k| fields.iter().position(|f| f.0.name == k).map(|i| Said::of(src, fields, i, e.span))), none })
        }
        _ => None,
    };
    // (In the middle of its side; what its part begins with is moved by its line as it is.)
    let at = clauses.iter().find(|c| c.kw.name == "at")?.value.as_ref()?;
    // (`grid(3, 2, 10) + {x: 5}`: all of them, that much further.)
    let more = || Spot { span: Span::new(at.span.end as usize, at.span.end as usize), lead: " + ", said: [None, None, None], none: [Some(0.0); 3] };
    Some(match &at.kind {
        ExprKind::Record(_) => vec![record(at)?],
        ExprKind::List(l) => {
            let all: Option<Vec<Spot>> = l.iter().map(record).collect();
            match (all, nth) {
                (Some(all), Some(n)) => vec![all.into_iter().nth((n as usize).checked_sub(1)?)?],
                (Some(all), None) => all,
                (None, _) => vec![more()],
            }
        }
        ExprKind::Binary { op: ploceus_lang::ast::BinOp::Add, rhs, .. } if let Some(mut r) = record(rhs) => {
            r.none = [Some(0.0); 3];
            vec![r]
        }
        // (Where another feature is, it stays with that.)
        ExprKind::Name(n) if write::feature_of(&file, part, n).is_some() => return None,
        ExprKind::Field { base, field } if matches!(&base.kind, ExprKind::Name(p) if write::feature_of(&file, p, &field.name).is_some()) => return None,
        ExprKind::Name(_) | ExprKind::Field { .. } | ExprKind::Call { .. } | ExprKind::Index { .. } | ExprKind::Binary { .. } => vec![more()],
        _ => return None,
    })
}

/// What a part is made from that is put by itself, all of it: with that the part goes as it is. (What
/// is on a side goes with that.) None where some of it is nowhere of its own.
pub fn whole(src: &str, part: &str) -> Option<Vec<Spot>> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let mut out = vec![];
    for f in write::features(write::part_of(&file, part)?) {
        let FeatureOp::Shape { mode, shape, clauses } = &f.op else { continue };
        let has = |k: &str| clauses.iter().any(|c| c.kw.name == k);
        let is = |all: &[&str]| matches!(&shape.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if all.contains(&n.as_str())));
        // (Where another part is, or bent at so far from nowhere.)
        if *mode == Mode::Base && has("on") || ["between", "mirror", "repeat", "for"].into_iter().any(has) || is(&["bend", "twist", "bulge", "pinch"]) {
            return None;
        }
        if has("on") || is(&["fit"]) {
            continue;
        }
        if has("at") {
            out.extend(places(src, part, &f.name.name, None, [Some(0.0); 3])?);
        } else {
            let end = shape.span.end as usize;
            out.push(Spot { span: Span::new(end, end), lead: " at ", said: [None, None, None], none: [Some(0.0); 3] });
        }
    }
    Some(out)
}

/// The design with all of these `by` further, in its part's own coordinates.
pub fn further(src: &str, spots: &[Spot], by: Vec3) -> Option<String> {
    // (What it does not say, and where that is is not known.)
    if spots.iter().any(|s| (0..3).any(|i| by[i].abs() > 1e-4 && s.said[i].is_none() && s.none[i].is_none())) {
        return None;
    }
    Some(write::splice_each(src, spots.iter().map(|s| s.moved(by)).collect()))
}

impl Slide {
    /// The design with the number as `all` has it, and all of it `by` further along.
    pub fn put(&self, src: &str, mut all: Vec<(Span, String)>, by: f64) -> String {
        match self {
            Slide::Along(spots, way) => all.extend(spots.iter().map(|s| s.moved(*way * by as f32))),
            Slide::Kept(at, words) => all.push((Span::new(*at, *at), words.clone())),
        }
        write::splice_each(src, all)
    }
}

/// What is taken along.
struct Ctx<'a> {
    src: &'a str,
    b: &'a Build,
    picks: Vec<PickPart>,
    /// What is worked out from the number.
    names: HashSet<String>,
}

impl Ctx<'_> {
    fn goes(&self, e: &Expr) -> bool {
        trace::mentions(self.src, e, &self.names)
    }

    /// Where the feature `f` of `part` is put, if it is to go `way` as well (`own`: it is what is
    /// pulled). `Err`: it is, and cannot be.
    fn spots(&self, part: &str, f: &Feature, way: Vec3, own: bool) -> Result<Vec<Spot>, ()> {
        let FeatureOp::Shape { mode, shape, clauses } = &f.op else { return Ok(vec![]) };
        // (Bent, or cut all through it as a whole, it is nowhere of its own.)
        let on = clauses.iter().find(|c| c.kw.name == "on").and_then(|c| c.value.as_ref());
        let at = clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref());
        if own && clauses.iter().any(|c| matches!(c.kw.name.as_str(), "repeat" | "mirror" | "for")) {
            return Err(());
        }
        let grows = own || self.goes(shape);
        let axes: Vec<usize> = (0..3).filter(|i| way[*i].abs() > 1e-4).collect();
        // The middle of the side it is on, which is where it goes without a word.
        let mut none = [Some(0.0); 3];
        if let Some(on) = on {
            none = [None; 3];
            if own {
                let (feature, nth, role) = write::side(self.src, on).ok_or(())?;
                let p = self.b.part(part).ok_or(())?;
                let face = p.faces.iter().position(|x| x.feature == feature && x.instance == nth && x.role == role).ok_or(())?;
                let flat = Flat::of(self.b, &self.picks, part, face as u32, (Quat::IDENTITY, Vec3::ZERO)).ok_or(())?;
                if flat.n.dot(way).abs() > 1e-3 {
                    return Err(());
                }
                let mid = flat.own(flat.mid());
                write::across(flat.n).into_iter().for_each(|i| none[i] = Some(write::tidy(mid[i])));
                if axes.iter().any(|i| none[*i].is_none()) {
                    return Err(());
                }
            }
        }
        let record = |fields: &[(ploceus_lang::ast::Ident, Expr)], span: Span| -> Result<Option<Spot>, ()> {
            let find = |k: &str| fields.iter().position(|f| f.0.name == k);
            let all = AXES.map(|k| find(k).map(|i| &fields[i].1));
            // (What it says itself is where it stays, unless that goes by the number; what it leaves
            // out goes with the side it is on.)
            let goes = axes.iter().any(|i| match all[*i] {
                Some(e) => grows || self.goes(e),
                None => grows && (own || on.is_none()),
            });
            if !goes {
                return Ok(None);
            }
            if fields.iter().any(|f| !AXES.contains(&f.0.name.as_str())) {
                return Err(());
            }
            Ok(Some(Spot { span, lead: "", said: AXES.map(|k| find(k).map(|i| Said::of(self.src, fields, i, span))), none }))
        };
        match at.map(|a| (&a.kind, a)) {
            None if own || on.is_none() && grows => {
                let base = *mode == Mode::Base || on.is_none();
                let end = if base { shape.span.end } else { on.map_or(shape.span.end, |o| o.span.end) } as usize;
                Ok(vec![Spot { span: Span::new(end, end), lead: " at ", said: [None, None, None], none }])
            }
            None => Ok(vec![]),
            Some((ExprKind::Record(fields), a)) => Ok(record(fields, a.span)?.into_iter().collect()),
            Some((ExprKind::List(l), _)) => {
                let mut out = vec![];
                for e in l {
                    match &e.kind {
                        ExprKind::Record(fields) => out.extend(record(fields, e.span)?),
                        _ if own || self.goes(e) => return Err(()),
                        _ => {}
                    }
                }
                Ok(out)
            }
            Some(_) if own => Err(()),
            // (A pattern is about the middle of its side.)
            Some((ExprKind::Call { args, .. }, _)) if on.is_some() => match args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "center")) {
                Some(c) => match &c.value.kind {
                    ExprKind::Record(fields) => Ok(record(fields, c.value.span)?.into_iter().collect()),
                    _ => Err(()),
                },
                None => Ok(vec![]),
            },
            Some((_, a)) => if self.goes(a) { Err(()) } else { Ok(vec![]) },
        }
    }
}

/// The ways there may be to have one end of `what` stay where it is as the other goes `way`, the
/// best first. (Whether they do is for the one who asks to try.) `at`: where the number is.
pub fn ways(file: &File, src: &str, b: &Build, what: &What, at: &[Span], way: Vec3) -> Vec<Slide> {
    let picks = b.parts.iter().map(|p| PickPart { core: vec![], name: p.name, reference: p.reference, tris: p.tris.clone(), face: p.tri_face.clone() }).collect();
    let names = at.first().map(|a| trace::from_it(file, src, *a)).unwrap_or_default();
    let cx = Ctx { src, b, picks, names };
    along(file, &cx, what, at, way).into_iter().chain(kept(file, &cx, what, way)).collect()
}

fn along(file: &File, cx: &Ctx, what: &What, at: &[Span], way: Vec3) -> Option<Slide> {
    let mine = cx.b.part(what.part)?;
    let own = (mine.stands.0.inverse() * way).normalize();
    let own = Vec3::from_array(own.to_array().map(|v| if v.abs() < 1e-5 { 0.0 } else { v }));
    let mut out = vec![];
    for item in &file.items {
        match item {
            Item::Part(p) => {
                let this = p.name.name == what.part;
                // (Another that is turned as it stands is put where it is by what turns it.)
                if !this && (cx.names.is_empty() || cx.b.part(&p.name.name).is_none_or(|q| q.stands.0.dot(mine.stands.0).abs() < 0.99999)) {
                    continue;
                }
                for f in &p.features {
                    out.extend(cx.spots(&p.name.name, f, own, this && f.name.name == what.feature).ok()?);
                }
            }
            // (A hinge that is put by it would have to go too.)
            Item::Assembly { lines, .. } if lines.iter().flat_map(|l| &l.clauses).any(|c| c.kw.name == "at" && c.value.as_ref().is_some_and(|v| cx.goes(v))) => return None,
            _ => {}
        }
    }
    // (The number is in one of them itself.)
    let clash = out.iter().any(|s| at.iter().any(|a| a.start < s.span.end && a.end > s.span.start));
    (!clash && !out.is_empty()).then_some(Slide::Along(out, own))
}

/// A part that is put on another is in the middle there: one of its sides is kept to one of that.
fn kept(file: &File, cx: &Ctx, what: &What, way: Vec3) -> Vec<Slide> {
    let line = file.items.iter().find_map(|i| match i {
        Item::Assembly { lines, .. } => lines.iter().find(|l| l.subject.name == what.part && l.clauses.iter().any(|c| c.kw.name == "on") && !l.clauses.iter().any(|c| c.kw.name == "align")),
        _ => None,
    });
    let Some((end, mine)) = line.and_then(|l| Some((l.clauses.last()?.value.as_ref()?.span.end as usize, cx.b.part(what.part)?))) else { return vec![] };
    let flush = |a: &(Vec3, Vec3), b: &(Vec3, Vec3)| a.1.dot(b.1) > 0.9999 && (a.0 - b.0).dot(a.1).abs() < 0.01;
    let mut out = vec![];
    for f in mine.faces.iter().filter(|f| f.feature == what.feature) {
        let Some(a) = f.plane.filter(|p| p.1.dot(way).abs() > 0.9999) else { continue };
        let Some(name) = write::face_name(f) else { continue };
        for q in cx.b.parts.iter().filter(|q| q.name != what.part && !q.bought) {
            let to = q.faces.iter().filter(|g| g.plane.is_some_and(|b| flush(&a, &b))).find_map(write::face_name);
            out.extend(to.map(|to| Slide::Kept(end, format!(" align {}.{name} to {}.{to}", what.part, q.name))));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::trace::{Number, Of, tests::traced};
    use super::*;
    use crate::real::sketch;

    #[test]
    fn a_place_goes_on_as_it_was_written() {
        for (a, by, b) in [("5", 2.5, "7.5"), ("-5", 5.0, "0"), ("w / 2", 2.0, "w / 2 + 2"), ("w / 2 - 5", 2.0, "w / 2 - 3"), ("w / 2 - 5", 5.0, "w / 2"), ("w - 5", 8.0, "w + 3"), ("(w - 5)", 1.0, "(w - 5) + 1"), ("w/2-5", 1.0, "w/2-5 + 1"), ("2 * 5", 1.0, "2 * 5 + 1")] {
            assert_eq!(more(a, by), b, "{a} and {by}");
        }
    }

    /// `at` of a hole in a design with these names in it, 2 and -1 further.
    fn further_on(at: &str, nth: Option<u32>) -> Option<String> {
        let src = format!("param half = 9\npart b {{\n  c = box(9, 9, h: 9)\n}}\npart a {{\n  body = box(90, 60, h: 5)\n  holes = cut hole(d: 3) on body.top at {at} through\n}}\n");
        let to = further(&src, &places(&src, "a", "holes", nth, [Some(0.0), Some(0.0), None])?, Vec3::new(2.0, -1.0, 0.0))?;
        let line = to.split("holes = cut hole(d: 3) on body.top at ").nth(1)?;
        Some(line.split(" through").next()?.to_string())
    }

    #[test]
    fn what_is_worked_out_goes_on_from_there() {
        for (at, nth, to) in [
            ("{x: half, y: -(half - 3.6)}", None, "{x: half + 2, y: -(half - 3.6) - 1}"),
            ("{x: 5}", None, "{x: 7, y: -1}"),
            // All of them, or the one that is picked (they are counted from 1).
            ("{x: 5}, {x: half}", None, "{x: 7, y: -1}, {x: half + 2, y: -1}"),
            ("[{x: 5}, {x: half}]", Some(2), "[{x: 5}, {x: half + 2, y: -1}]"),
            ("{x: 5}, {x: 9}", Some(1), "{x: 7, y: -1}, {x: 9}"),
            // A pattern as a whole, and again.
            ("grid(3, 2, 10)", None, "grid(3, 2, 10) + {x: 2, y: -1}"),
            ("grid(3, 2, 10) + {x: 2, y: -1}", None, "grid(3, 2, 10) + {x: 4, y: -2}"),
            // The one of a list that is taken.
            ("{x: [50, 80, -52][2], y: [4, 5][1] - 3}", None, "{x: [50, 82, -52][2], y: [3, 5][1] - 3}"),
        ] {
            assert_eq!(further_on(at, nth).as_deref(), Some(to), "{at}");
        }
        // Where something else is, it stays with that.
        assert_eq!((further_on("b.c", None), further_on("body", None)), (None, None));
    }

    #[test]
    fn a_part_goes_as_it_is() {
        let src = "param up = 9\npart pin material PLA {\n  rod = cylinder(d: 5, h: 14) along +x\n  flat = cut box(16, 6, h: 2) at {x: 7, z: up - 7.2}\n  tip = add cylinder(d: 3, h: 2) on rod.top\n}\n";
        let to = further(src, &whole(src, "pin").unwrap(), Vec3::new(3.0, 0.0, 1.0)).unwrap();
        let (a, b) = (sketch(src, None), sketch(&to, None));
        assert_eq!((a.errors, b.errors), (0, 0), "{to}");
        let (p, q) = (&a.parts[0], &b.parts[0]);
        assert!((p.volume - q.volume).abs() < 0.01, "{to}");
        assert!((q.lo - p.lo - Vec3::new(3.0, 0.0, 1.0)).length() < 0.01, "{to}");
        // (What is on another part, or is bent, is not.)
        assert!(whole("part a {\n  body = box(9, 9, h: 40)\n  turn = twist(90 deg, along: +z)\n}\n", "a").is_none());
    }

    /// The box round `feature` before and after its side `role` is pulled out by 6.
    fn pulled(src: &str, part: &str, feature: &str, role: &str) -> (String, [Vec3; 2], [Vec3; 2]) {
        let got = traced(src, part, feature, Some((role, 0)));
        let n: &Number = &got.iter().find(|n| n.0 == Of::Out).unwrap_or_else(|| panic!("{role} of {feature}: {got:?}")).1;
        let to = n.put_slid(src, n.value + 6.0 / n.k, n.mid);
        let of = |src: &str| {
            let b = sketch(src, None);
            assert_eq!(b.errors, 0, "{src}");
            let p = b.part(part).unwrap();
            let all = p.tris.iter().zip(&p.tri_face).filter(|(_, f)| p.faces[**f as usize].feature == feature).flat_map(|(t, _)| *t);
            let (lo, hi) = all.fold((Vec3::MAX, Vec3::MIN), |(a, b), v| (a.min(v), b.max(v)));
            [lo, hi]
        };
        let (a, b) = (of(src), of(&to));
        (to, a, b)
    }

    fn only(src: &str, part: &str, feature: &str, role: &str, way: Vec3) -> String {
        let (to, a, b) = pulled(src, part, feature, role);
        let (lo, hi) = (way.min(Vec3::ZERO) * 6.0, way.max(Vec3::ZERO) * 6.0);
        assert!((b[0] - a[0] - lo).length() < 0.02 && (b[1] - a[1] - hi).length() < 0.02, "{role}: {a:?} {b:?}\n{to}");
        to
    }

    #[test]
    fn only_the_side_that_is_pulled_goes() {
        let src = "part a material PLA {\n  body = box(32, 32, h: 18)\n  peg = add box(6, 8, h: 5) on body.top\n  tab = add box(6, 8, h: 5) on body.side(+x) at {z: 9}\n}\n";
        for (role, way) in [("side(+x)", Vec3::X), ("side(-x)", -Vec3::X), ("side(+y)", Vec3::Y), ("side(-y)", -Vec3::Y), ("top", Vec3::Z), ("bottom", -Vec3::Z)] {
            only(src, "a", "body", role, way);
        }
        let to = only(src, "a", "body", "side(+x)", Vec3::X);
        assert!(to.contains("body = box(38, 32, h: 18) at {x: 3}"), "{to}");
        only(src, "a", "peg", "side(+x)", Vec3::X);
        only(src, "a", "peg", "side(-y)", -Vec3::Y);
        let b = sketch(src, None);
        for f in b.part("a").unwrap().faces.iter().filter(|f| f.feature == "tab") {
            let to = only(src, "a", "tab", &f.role, f.plane.unwrap().1.round());
            assert_eq!(to.contains("h: 11"), f.plane.unwrap().1.x > 0.9, "{to}");
        }
    }

    #[test]
    fn what_goes_by_the_same_number_comes_along() {
        let src = "param w = 40\nparam wall = 2\nlet half = w / 2\npart a material PLA {\n  body = box(w, 30, h: 20)\n  room = cut box(w - 2 * wall, 26, h: 18) at {z: 2}\n  hole = cut hole(d: 3) on body.top at {x: half - 1, y: 0} through\n  far = cut hole(d: 3, depth: 3) on body.side(-y) at {x: 1 - half + 8, z: 10}\n  still = add box(2, 2, h: 5) on body.side(+y) at {x: -5, z: 10}\n}\n";
        let to = only(src, "a", "body", "side(+x)", Vec3::X);
        assert!(to.contains("w = 46") && to.contains("at {x: 3, z: 2}") && to.contains("half + 2") && to.contains("half + 11") && to.contains("at {x: -5, z: 10}"), "{to}");
    }

    #[test]
    fn a_lid_stays_flush_on_the_side_that_is_not_pulled() {
        let src = "part a material PLA {\n  b = box(40, 30, h: 20)\n}\npart lid material PLA {\n  p = box(40, 30, h: 3)\n}\nassembly {\n  lid on a.b.top\n}\n";
        let to = only(src, "lid", "p", "side(+x)", Vec3::X);
        assert!(to.contains("lid on a.b.top align lid.p.side(-x) to a.b.side(-x)"), "{to}");
        only(src, "a", "b", "side(+x)", Vec3::X);
    }
}
