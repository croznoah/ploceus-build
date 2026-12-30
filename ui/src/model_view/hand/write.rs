//! What is done by hand on the model, as lines of the design: a gesture is only ever a change of
//! its text, so the chat, the Files tab and the history all see the same thing.

use glam::Vec3;
use ploceus_eval::edit::{self, Op};
use ploceus_lang::Span;
use ploceus_lang::ast::{Clause, Expr, ExprKind, Feature, FeatureOp, File, Item};

use crate::real::Face;

/// A number as one writes it: no more digits than count.
pub fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// The part `name` as it is written, and its feature.
pub fn part_of<'a>(file: &'a File, name: &str) -> Option<&'a ploceus_lang::ast::Part> {
    file.items.iter().find_map(|i| match i {
        Item::Part(p) if p.name.name == name => Some(p),
        _ => None,
    })
}

pub fn feature_of<'a>(file: &'a File, part: &str, feature: &str) -> Option<&'a Feature> {
    part_of(file, part)?.features.iter().find(|f| f.name.name == feature)
}

/// All that a part is made from.
pub fn features(part: &ploceus_lang::ast::Part) -> &[Feature] {
    &part.features
}

/// What a side is called in the design: `body.top`, `posts[2].side`.
pub fn face_name(f: &Face) -> Option<String> {
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let (role, which) = f.role.split_once('(').map_or((f.role.as_str(), ""), |(r, w)| (r, w));
    if !word(&f.feature) || !word(role) || !(which.is_empty() || which.ends_with(')')) {
        return None;
    }
    let nth = if f.instance > 0 { format!("[{}]", f.instance) } else { String::new() };
    Some(format!("{}{nth}.{}", f.feature, f.role))
}

/// A name for a new feature of `part`: `base`, or the first of `base2`, `base3`, … that is free.
pub fn fresh(src: &str, part: &str, base: &str) -> String {
    let (file, _) = ploceus_lang::parser::parse(src);
    let mut taken: Vec<&str> = file
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Param(p) => Some(&p.name),
            Item::Let { name, .. } | Item::Sketch { name, .. } => Some(name),
            Item::Part(p) => Some(&p.name),
            Item::Component(c) => Some(&c.name),
            _ => None,
        })
        .map(|n| n.name.as_str())
        .collect();
    taken.extend(part_of(&file, part).into_iter().flat_map(|p| p.features.iter().map(|f| f.name.name.as_str())));
    (1..).map(|i| if i == 1 { base.to_string() } else { format!("{base}{i}") }).find(|n| !taken.contains(&n.as_str())).unwrap_or_default()
}

/// Which two of x, y and z say where something is on a side that looks along `n`.
pub fn across(n: Vec3) -> [usize; 2] {
    let a = n.abs();
    // (A top face, or as good as one, goes by x and y.)
    if a.z >= a.x.max(a.y) - 1e-4 {
        [0, 1]
    } else if a.y >= a.x {
        [0, 2]
    } else {
        [1, 2]
    }
}

/// `{x: 3, y: 4}` for a point on a side that looks along `n`, in the part's own coordinates.
pub fn record(p: Vec3, n: Vec3) -> String {
    let [a, b] = across(n);
    let axis = ["x", "y", "z"];
    format!("{{{}: {}, {}: {}}}", axis[a], num(tidy(p[a])), axis[b], num(tidy(p[b])))
}

/// Without what the arithmetic left behind it.
pub fn tidy(v: f32) -> f64 {
    let v = v as f64;
    let r = (v * 100.0).round() / 100.0;
    if (v - r).abs() < 2e-3 { r } else { (v * 1000.0).round() / 1000.0 }
}

/// A new line at the end of `part`.
#[cfg(test)]
pub fn append(src: &str, part: &str, line: &str) -> Result<String, String> {
    edit::apply(src, &[Op::Append { target: part.into(), text: line.into() }], None).map(|a| a.src)
}

/// The text with `span` replaced.
pub fn splice(src: &str, span: Span, text: &str) -> String {
    format!("{}{text}{}", &src[..span.start as usize], &src[span.end as usize..])
}

/// The same in several places at once.
pub fn splice_each(src: &str, mut all: Vec<(Span, String)>) -> String {
    all.sort_by_key(|a| std::cmp::Reverse(a.0.start));
    all.iter().fold(src.to_string(), |s, (at, text)| splice(&s, *at, text))
}

/// Where a feature is put, as far as that can be changed by moving it: on one side, at one place.
#[derive(Clone, Debug, PartialEq)]
pub struct Stood {
    /// The side it is on: feature, number in its pattern, role.
    pub on: (String, u32, String),
    /// The `at {…}` there is, or where one would go.
    at: Result<Span, usize>,
    /// It cuts.
    pub cuts: bool,
}

pub fn stood(src: &str, part: &str, feature: &str) -> Option<Stood> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let FeatureOp::Shape { mode, clauses, .. } = &feature_of(&file, part, feature)?.op else { return None };
    let find = |k: &str| clauses.iter().find(|c| c.kw.name == k);
    if clauses.iter().any(|c| matches!(c.kw.name.as_str(), "repeat" | "along" | "mirror" | "for")) {
        return None;
    }
    let on = find("on")?.value.as_ref()?;
    let at = match find("at").and_then(|c| c.value.as_ref().map(|v| (c, v))) {
        None => Err(on.span.end as usize),
        // (Worked out from something else it is not a place to be dragged from.)
        Some((_, v)) => match &v.kind {
            ExprKind::Record(fields) if fields.iter().all(|f| literal(&f.1).is_some()) => Ok(v.span),
            _ => return None,
        },
    };
    Some(Stood { on: side(src, on)?, at, cuts: *mode == ploceus_lang::ast::Mode::Cut })
}

/// The side a feature is on: feature, number in its pattern, role.
pub fn on_side(src: &str, part: &str, feature: &str) -> Option<(String, u32, String)> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let FeatureOp::Shape { clauses, .. } = &feature_of(&file, part, feature)?.op else { return None };
    side(src, clauses.iter().find(|c| c.kw.name == "on")?.value.as_ref()?)
}

/// Where a feature is put that stands on nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Free {
    /// The `{…}` there is, or where one would go.
    at: Result<Span, usize>,
    said: [Option<f64>; 3],
    /// It is what its part begins with, and the part is put on another.
    pub first: bool,
    pub mated: bool,
}

pub fn free(src: &str, part: &str, feature: &str) -> Option<Free> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let FeatureOp::Shape { mode, shape, clauses } = &feature_of(&file, part, feature)?.op else { return None };
    if clauses.iter().any(|c| matches!(c.kw.name.as_str(), "on" | "repeat" | "mirror" | "for" | "between")) {
        return None;
    }
    let first = *mode == ploceus_lang::ast::Mode::Base;
    let mut said = [None; 3];
    let at = match clauses.iter().find(|c| c.kw.name == "at") {
        None if first => Err(shape.span.end as usize),
        None => return None,
        Some(c) => {
            let ExprKind::Record(fields) = &c.value.as_ref()?.kind else { return None };
            for (k, v) in fields {
                said[["x", "y", "z"].iter().position(|a| *a == k.name)?] = Some(literal(v)?);
            }
            Ok(c.value.as_ref()?.span)
        }
    };
    let mated = file.items.iter().any(|i| matches!(i, Item::Assembly { lines, .. } if lines.iter().any(|l| l.subject.name == part)));
    Some(Free { at, said, first, mated })
}

impl Free {
    /// The design with it `by` further.
    pub fn put(&self, src: &str, by: Vec3) -> String {
        let to = |i: usize| self.said[i].unwrap_or(0.0) + by[i] as f64;
        let all: Vec<String> = (0..3).filter(|i| self.said[*i].is_some() || by[*i].abs() > 1e-4).map(|i| format!("{}: {}", ["x", "y", "z"][i], num(tidy(to(i) as f32)))).collect();
        match self.at {
            _ if all.is_empty() => src.to_string(),
            Ok(span) => splice(src, span, &format!("{{{}}}", all.join(", "))),
            Err(end) => splice(src, Span::new(end, end), &format!(" at {{{}}}", all.join(", "))),
        }
    }
}

/// A way in the design's words: `+z`, or as three numbers.
fn said_way(d: Vec3) -> String {
    let i = (0..3).max_by(|a, b| d[*a].abs().total_cmp(&d[*b].abs())).unwrap_or(2);
    if d[i].abs() > 0.9999 {
        return format!("{}{}", if d[i] < 0.0 { "-" } else { "+" }, ["x", "y", "z"][i]);
    }
    format!("[{}]", [d.x, d.y, d.z].map(|v| num(tidy(v))).join(", "))
}

/// The design with `feature` where it is, at `p` and looking along `n`, but no longer on a side.
pub fn lifted(src: &str, part: &str, feature: &str, p: Vec3, n: Vec3) -> Option<String> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let FeatureOp::Shape { mode, clauses, .. } = &feature_of(&file, part, feature)?.op else { return None };
    if clauses.iter().any(|c| !matches!(c.kw.name.as_str(), "on" | "at" | "spin" | "tilt" | "toward" | "draft")) {
        return None;
    }
    let whole = |k: &str| clauses.iter().find(|c| c.kw.name == k).and_then(|c| Some(Span::new(c.kw.span.start as usize, c.value.as_ref()?.span.end as usize)));
    let way = said_way(if *mode == ploceus_lang::ast::Mode::Cut { -n } else { n });
    let v = |v: f32| num(tidy(v));
    let words = format!("at {{x: {}, y: {}, z: {}}}{}", v(p.x), v(p.y), v(p.z), if way == "+z" { String::new() } else { format!(" along {way}") });
    let (on, at) = (whole("on")?, whole("at"));
    let mut all = vec![(on, words)];
    if let Some(at) = at {
        // (With the space before it.)
        let from = src[..at.start as usize].trim_end().len();
        all.push((Span::new(from, at.end as usize), String::new()));
    }
    all.sort_by_key(|a| std::cmp::Reverse(a.0.start));
    Some(all.iter().fold(src.to_string(), |s, (at, t)| splice(&s, *at, t)))
}

/// What `body.side(-y)` or `posts[2].top` names.
pub(super) fn side(src: &str, e: &Expr) -> Option<(String, u32, String)> {
    let text = src.get(e.span.start as usize..e.span.end as usize)?;
    let (of, role) = text.split_once('.')?;
    let (of, nth) = match of.split_once('[') {
        Some((of, n)) => (of, n.trim_end_matches(']').trim().parse().ok()?),
        None => (of, 0),
    };
    Some((of.trim().into(), nth, role.chars().filter(|c| !c.is_whitespace()).collect()))
}

/// A number written out, with its sign.
pub fn literal(e: &Expr) -> Option<f64> {
    match &e.kind {
        ExprKind::Num { value, .. } => Some(*value),
        ExprKind::Neg(x) => literal(x).map(|v| -v),
        _ => None,
    }
}

impl Stood {
    /// What it says of x, y and z.
    pub fn place(&self, src: &str) -> Option<[Option<f64>; 3]> {
        let span = self.at.ok()?;
        let all = text_of(src, span)?.trim_matches(['{', '}']).split(',').filter_map(|f| f.split_once(':'));
        let mut out = [None; 3];
        for (k, v) in all {
            let i = ["x", "y", "z"].iter().position(|a| *a == k.trim())?;
            out[i] = Some(v.replace(' ', "").parse().ok()?);
        }
        Some(out)
    }

    /// The design with it at `at` (none: in the middle of its side).
    pub fn put(&self, src: &str, at: Option<&str>) -> String {
        match (self.at, at) {
            (Ok(span), Some(at)) => splice(src, span, at),
            (Err(end), Some(at)) => splice(src, Span::new(end, end), &format!(" at {at}")),
            (Ok(span), None) => {
                // (With the word before it.)
                let head = src[..span.start as usize].trim_end();
                let from = head.strip_suffix("at").map_or(head, str::trim_end).len();
                splice(src, Span::new(from, span.end as usize), "")
            }
            (Err(_), None) => src.to_string(),
        }
    }
}

/// What a shape is called when it is added, and when it is cut.
const PAIRS: [(&str, &str); 4] = [("block", "pocket"), ("boss", "hole"), ("rib", "slot"), ("shape", "cutout")];

/// The shape that `feature` adds or cuts, where it can as well be the other: whether it is cut, the
/// word for that, and the shape. (A hole for a screw is nothing to stand up.)
fn turns<'a>(file: &'a File, src: &str, part: &str, feature: &str) -> Option<(bool, Span, &'a Expr, &'a [Clause])> {
    let f = feature_of(file, part, feature)?;
    let FeatureOp::Shape { mode, shape, clauses } = &f.op else { return None };
    let cuts = match mode {
        ploceus_lang::ast::Mode::Add => false,
        ploceus_lang::ast::Mode::Cut => true,
        _ => return None,
    };
    let ExprKind::Call { args, .. } = &shape.kind else { return None };
    if text_of(src, shape.span)?.starts_with("hole") && !args.iter().any(|a| a.name.as_ref().is_some_and(|n| n.name == "d")) {
        return None;
    }
    let from = f.name.span.end as usize;
    let at = from + src.get(from..shape.span.start as usize)?.find(if cuts { "cut" } else { "add" })?;
    Some((cuts, Span::new(at, at + 3), shape, clauses))
}

fn text_of(src: &str, span: Span) -> Option<&str> {
    src.get(span.start as usize..span.end as usize)
}

pub fn flips(src: &str, part: &str, feature: &str) -> Option<bool> {
    let (file, _) = ploceus_lang::parser::parse(src);
    turns(&file, src, part, feature).map(|t| t.0)
}

/// The design with `feature` cut out where it was added, or added where it was cut; what it is called
/// then, and whether it is cut now.
pub fn flip(src: &str, part: &str, feature: &str) -> Option<(String, String, bool)> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let (cuts, word, shape, clauses) = turns(&file, src, part, feature)?;
    let ExprKind::Call { args, .. } = &shape.kind else { return None };
    let mut to = text_of(src, shape.span)?.to_string();
    let mut out = src.to_string();
    if cuts {
        // What went all the way through has no height of its own.
        if let Some(c) = clauses.iter().find(|c| c.kw.name == "through") {
            let end = c.value.as_ref().map_or(c.kw.span.end, |v| v.span.end) as usize;
            let head = out[..c.kw.span.start as usize].trim_end().len();
            out.replace_range(head..end, "");
        }
        if !args.iter().any(|a| a.name.as_ref().is_some_and(|n| n.name == "h" || n.name == "depth")) {
            to.insert_str(to.rfind(')')?, ", h: 10");
        }
        if let Some(rest) = to.strip_prefix("hole") {
            to = format!("cylinder{rest}");
        }
    }
    let out = splice(&splice(&out, shape.span, &to), word, if cuts { "add" } else { "cut" });
    // (A pocket that stands up is no pocket.)
    let plain = feature.trim_end_matches(|c: char| c.is_ascii_digit());
    let other = PAIRS.iter().find_map(|(a, b)| if cuts { (*b == plain).then_some(*a) } else { (*a == plain).then_some(*b) });
    if let Some(name) = other.map(|n| fresh(&out, part, n))
        && let Ok(a) = edit::apply(&out, &[Op::Rename { target: format!("{part}.{feature}"), to: name.clone() }], None)
    {
        return Some((a.src, name, !cuts));
    }
    Some((out, feature.to_string(), !cuts))
}

/// `feature` of `part` once more, a little aside, and what it is called.
pub fn copy(src: &str, part: &str, feature: &str, aside: f64) -> Option<(String, String)> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let f = feature_of(&file, part, feature)?;
    let FeatureOp::Shape { clauses, .. } = &f.op else { return None };
    let on = clauses.iter().find(|c| c.kw.name == "on")?;
    let name = fresh(src, part, feature.trim_end_matches(|c: char| c.is_ascii_digit()));
    let after_name = src.get(f.name.span.end as usize..f.span.end as usize)?;
    let line = format!("{name}{after_name}");
    let to = edit::apply(src, &[Op::InsertAfter { target: format!("{part}.{feature}"), text: line }], None).ok()?.src;
    // (Along the first way there is on its side.)
    let axis = match on.value.as_ref().and_then(|v| side(src, v)) {
        Some((_, _, role)) if role.contains("x)") => 1,
        _ => 0,
    };
    let at: Option<&Clause> = clauses.iter().find(|c| c.kw.name == "at");
    let moved = match at.and_then(|c| c.value.as_ref()).map(|v| &v.kind) {
        None => format!("{{{}: {}}}", ["x", "y"][axis], num(aside)),
        Some(ExprKind::Record(fields)) => {
            let mut all: Vec<(String, f64)> = fields.iter().map(|(k, v)| Some((k.name.clone(), literal(v)?))).collect::<Option<_>>()?;
            let key = ["x", "y"][axis];
            match all.iter_mut().find(|(k, _)| k == key) {
                Some(f) => f.1 += aside,
                None => all.insert(0, (key.into(), aside)),
            }
            format!("{{{}}}", all.iter().map(|(k, v)| format!("{k}: {}", num(*v))).collect::<Vec<_>>().join(", "))
        }
        // (A pattern goes over itself, to be changed from there.)
        Some(_) => return Some((to, name)),
    };
    let to = stood(&to, part, &name)?.put(&to, Some(&moved));
    Some((to, name))
}

/// What someone typed for a size, in millimetres: `40`, `4 cm`, `1/2 in`, `20 + 5`. Plain numbers
/// are in `unit` (mm each).
pub fn read(text: &str, unit: f64) -> Option<f64> {
    let text = text.trim().trim_start_matches(['⌀', 'R', 'r', '=']).trim().replace(',', ".").replace('×', "*");
    let mut at = Reader { s: text.as_bytes(), i: 0, unit };
    let v = at.sum()?;
    at.space();
    (at.i == at.s.len() && v.0.is_finite()).then(|| if v.1 { v.0 } else { v.0 * unit })
}

/// Reads a sum; each value is with whether it has a unit yet.
struct Reader<'a> {
    s: &'a [u8],
    i: usize,
    unit: f64,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn take(&mut self, of: &[u8]) -> Option<u8> {
        self.space();
        let c = *self.s.get(self.i).filter(|c| of.contains(c))?;
        self.i += 1;
        Some(c)
    }

    fn sum(&mut self) -> Option<(f64, bool)> {
        let mut a = self.product()?;
        while let Some(op) = self.take(b"+-") {
            let b = self.product()?;
            // (One of them in a unit: the other is in the one that is on.)
            let (x, y) = if a.1 == b.1 { (a.0, b.0) } else { (if a.1 { a.0 } else { a.0 * self.unit }, if b.1 { b.0 } else { b.0 * self.unit }) };
            a = (if op == b'+' { x + y } else { x - y }, a.1 || b.1);
        }
        Some(a)
    }

    fn product(&mut self) -> Option<(f64, bool)> {
        let mut a = self.one()?;
        while let Some(op) = self.take(b"*/") {
            let b = self.one()?;
            // (`1/2 in`: the unit is of all of it.)
            a = (if op == b'*' { a.0 * b.0 } else { a.0 / b.0 }, a.1 || b.1);
            if op == b'/' && b.1 {
                let k = self.last_unit()?;
                a.0 *= k * k;
            }
        }
        Some(a)
    }

    /// The unit just read.
    fn last_unit(&self) -> Option<f64> {
        let s = std::str::from_utf8(&self.s[..self.i]).ok()?.trim_end();
        UNITS.iter().find(|u| s.ends_with(u.0)).map(|u| u.1)
    }

    fn one(&mut self) -> Option<(f64, bool)> {
        self.space();
        if self.take(b"-").is_some() {
            return self.one().map(|v| (-v.0, v.1));
        }
        if self.take(b"(").is_some() {
            let v = self.sum()?;
            self.take(b")")?;
            return Some(v);
        }
        let from = self.i;
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
            self.i += 1;
        }
        let v: f64 = std::str::from_utf8(&self.s[from..self.i]).ok()?.parse().ok()?;
        self.space();
        let rest = std::str::from_utf8(&self.s[self.i..]).ok()?;
        match UNITS.iter().find(|u| rest.starts_with(u.0)) {
            Some((word, k)) => {
                self.i += word.len();
                Some((v * k, true))
            }
            None => Some((v, false)),
        }
    }
}

/// (Longer words first: `mm` before `m`.)
const UNITS: [(&str, f64); 7] = [("mm", 1.0), ("cm", 10.0), ("in", 25.4), ("ft", 304.8), ("\"", 25.4), ("'", 304.8), ("m", 1000.0)];

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "design t \"t\"\nparam wall = 2\npart a material PLA {\n  body = box(40, 30, h: 20)\n  hole = cut hole(d: 5) on body.top at {x: 3, y: 4} through // for the cable\n  peg = add cylinder(d: 6, h: 5) on body.side(-y)\n  row = cut hole(d: 2) on body.top at [{x: 1}, {x: 9}]\n}\n";

    #[test]
    fn what_is_typed_for_a_size_is_read_as_one_means_it() {
        let mm = |s: &str| read(s, 1.0).map(|v| (v * 1000.0).round() / 1000.0);
        assert_eq!((mm("40"), mm(" 4 cm "), mm("1/2 in"), mm("20 + 5"), mm("⌀ 3,5")), (Some(40.0), Some(40.0), Some(12.7), Some(25.0), Some(3.5)));
        assert_eq!((mm("(2+3)*4"), mm("1\""), mm("40 mm - 2")), (Some(20.0), Some(25.4), Some(38.0)));
        assert_eq!(read("2", 25.4), Some(50.8));
        // Of two values the one without a unit is in the one that is on.
        assert_eq!(read("1 + 5 mm", 25.4).map(|v| (v * 10.0).round()), Some(304.0));
        for s in ["", "forty", "4 +", "4 4", "3 mmm", "1/0"] {
            assert_eq!(read(s, 1.0), None, "{s}");
        }
    }

    #[test]
    fn a_thing_is_moved_by_what_says_where_it_is() {
        let hole = stood(SRC, "a", "hole").unwrap();
        assert_eq!((hole.on.clone(), hole.cuts), (("body".into(), 0, "top".into()), true));
        let moved = hole.put(SRC, Some("{x: 7, y: 8}"));
        assert_eq!(moved, SRC.replace("{x: 3, y: 4}", "{x: 7, y: 8}"));
        // In the middle of its side it need not say so.
        assert_eq!(hole.put(SRC, None), SRC.replace(" at {x: 3, y: 4}", ""));
        let peg = stood(SRC, "a", "peg").unwrap();
        assert_eq!(peg.on.2, "side(-y)");
        assert_eq!(peg.put(SRC, Some("{x: 1, z: 2}")), SRC.replace("body.side(-y)", "body.side(-y) at {x: 1, z: 2}"));
        // A pattern has no one place, and the first shape is on nothing.
        assert_eq!((stood(SRC, "a", "row"), stood(SRC, "a", "body")), (None, None));
    }

    #[test]
    fn a_copy_is_beside_what_it_is_of() {
        let (src, name) = copy(SRC, "a", "hole", 10.0).unwrap();
        assert_eq!(name, "hole2");
        assert!(src.contains("  hole2 = cut hole(d: 5) on body.top at {x: 13, y: 4} through\n"), "{src}");
        let (src, name) = copy(&src, "a", "hole2", 10.0).unwrap();
        assert!(name == "hole3" && src.contains("hole3 = cut hole(d: 5) on body.top at {x: 23, y: 4} through"), "{src}");
        assert!(copy(SRC, "a", "peg", 8.0).unwrap().0.contains("peg2 = add cylinder(d: 6, h: 5) on body.side(-y) at {x: 8}"));
    }

    #[test]
    fn places_are_said_by_what_runs_across_the_side() {
        let p = Vec3::new(1.0, 2.5, 3.00001);
        assert_eq!(record(p, Vec3::Z), "{x: 1, y: 2.5}");
        assert_eq!(record(p, -Vec3::Y), "{x: 1, z: 3}");
        assert_eq!(record(p, Vec3::X), "{y: 2.5, z: 3}");
        assert_eq!(record(p, Vec3::new(0.6, 0.8, 0.0)), "{x: 1, z: 3}");
        assert_eq!((num(-0.0), num(12.5), num(1.0 / 3.0)), ("0".into(), "12.5".into(), "0.333".into()));
    }

    #[test]
    fn what_is_added_can_be_cut_out_and_back() {
        let src = "design t \"T\"\n\npart a material PLA {\n  body = box(40, 30, h: 10)\n  block = add box(10, 8, h: 5) on body.top at {x: 4}\n  hole = cut hole(d: 6) on body.top at {x: -9} through\n  pin = cut hole(M3 clearance) on body.top at {x: -15} through\n}\n";
        let (cut, name, cuts) = flip(src, "a", "block").unwrap();
        assert!(cuts && name == "pocket" && cut.contains("pocket = cut box(10, 8, h: 5) on body.top at {x: 4}\n"), "{cut}");
        assert_eq!(flip(&cut, "a", "pocket").unwrap().0, src);
        let (up, name, cuts) = flip(src, "a", "hole").unwrap();
        assert!(!cuts && name == "boss" && up.contains("boss = add cylinder(d: 6, h: 10) on body.top at {x: -9}\n"), "{up}");
        for s in [&cut, &up] {
            assert_eq!(crate::real::sketch(s, None).errors, 0, "{s}");
        }
        // What it all is made from is neither, and a screw's hole stays one.
        assert_eq!((flips(src, "a", "body"), flips(src, "a", "pin")), (None, None));
    }
}
