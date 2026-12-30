//! Which number of the design a size on the model comes from. Each number the thing depends on is
//! nudged by itself and the design built again: the one that moves the size is the one to change,
//! whatever is worked out on the way (a wall added on both sides, a param three files of lines up).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use glam::Vec3;
use ploceus_lang::Span;
use ploceus_lang::ast::{BinOp, Expr, ExprKind, FeatureOp, File, Item};

use super::super::measure::{self, Measurement};
use super::super::{PickPart, faces_of};
use super::{others::{self, Held}, slide::{self, Slide}, write};
use crate::real::{self, Build};

/// A size on the model.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Of {
    /// A side of the box round a whole feature.
    Box(usize),
    /// A flat side's own two.
    U,
    V,
    Diameter,
    Radius,
    /// How long or deep something round is.
    Length,
    /// How far out a flat side is: what pulling it changes.
    Out,
}

/// The sizes of what is measured, as they are drawn on it.
pub fn sizes(m: &Measurement) -> Vec<(Of, f32)> {
    let mut out = vec![];
    let one = match &m.whole {
        Some(w) => match (&w.one, w.ball) {
            (Some(one), _) => Some(one),
            (_, Some(r)) => return vec![(Of::Diameter, 2.0 * r)],
            _ => {
                let s = w.each.unwrap_or(w.hi - w.lo);
                return (0..3).map(|i| (Of::Box(i), s[i])).collect();
            }
        },
        None => m.face.as_ref(),
    };
    let Some(f) = one else { return out };
    match (f.disc.filter(|_| f.normal.is_some()), f.rect, f.radius) {
        (Some(r), ..) => out.push((Of::Diameter, 2.0 * r)),
        (_, Some((_, u, v)), _) => out.extend([(Of::U, u.length()), (Of::V, v.length())]),
        (_, _, Some(r)) => {
            out.push(if f.arc { (Of::Radius, r) } else { (Of::Diameter, 2.0 * r) });
            out.extend(f.axis_span.map(|(a, b)| (Of::Length, b - a)));
        }
        _ => {}
    }
    if m.whole.is_none() && let Some(n) = f.normal {
        out.push((Of::Out, f.centroid.dot(n)));
    }
    out
}

/// Where a size begins and ends along itself, and which way that is.
fn ends(m: &Measurement, of: Of) -> Option<(f32, f32, Vec3)> {
    let f = m.whole.as_ref().map_or(m.face.as_ref(), |w| w.one.as_ref());
    match (of, m.whole.as_ref()) {
        (Of::Box(i), Some(w)) => {
            let (lo, hi) = if w.each.is_some() { w.first } else { (w.lo, w.hi) };
            Some((lo[i], hi[i], Vec3::AXES[i]))
        }
        (Of::U | Of::V, _) => {
            let (c, u, v) = f?.rect?;
            let side = if of == Of::U { u } else { v };
            let d = side.try_normalize()?;
            Some((c.dot(d), (c + side).dot(d), d))
        }
        (Of::Length, _) => {
            let ((c, d), (a, b)) = (f?.axis?, f?.axis_span?);
            Some((c.dot(d) + a, c.dot(d) + b, d))
        }
        _ => None,
    }
}

/// The number a size comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Number {
    /// Where it is written (in each of these places).
    pub at: Vec<Span>,
    pub value: f64,
    /// Millimetres of the size for one of it.
    pub k: f64,
    /// Millimetres its middle goes along it for one of it: a height grows from its foot, a width
    /// both ways. (Of how far out a side is: how far all of it has to go that way, for the side
    /// across from it to stay where it is.)
    pub mid: f64,
    /// What to change besides, for one end of it to stay where it is.
    pub slide: Option<Slide>,
    /// It is on the line of the thing itself, not of something that it goes through or stands on.
    pub own: bool,
    /// The param it is, and between what that is kept.
    pub name: Option<String>,
    pub range: Option<(f64, f64)>,
    /// It is not written there by itself.
    pub says: Says,
    /// What else goes by it.
    pub others: Option<String>,
}

/// How a number is written, where it is not just that.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Says {
    #[default]
    Itself,
    /// The size of a screw, `M3 clearance`, for how wide its hole is.
    Screw(Screw),
    /// How far a side of an outline is from where it was: what each of the places had, and how much
    /// more that is for one of it.
    Side(Vec<(f64, f64)>),
}

/// A hole for a screw: the words after its size, and how wide it is for each size there is.
#[derive(Clone, Debug, PartialEq)]
pub struct Screw {
    rest: String,
    sizes: Vec<(&'static str, f64)>,
}

impl Screw {
    /// What `M3 clearance` says, and how wide that is.
    fn of(text: &str) -> Option<(Self, f64)> {
        let mut words = text.split_whitespace();
        let size = words.next()?;
        let rest: Vec<&str> = words.collect();
        let has = |all: &[&str]| rest.iter().any(|w| all.contains(w));
        let wide = |size: &str| {
            let t = ploceus_eval::catalog::thread(size)?;
            Some(if has(&["tap"]) {
                t.tap + if has(&["printed"]) { 0.1 } else { 0.0 }
            } else if has(&["countersunk", "csk"]) {
                t.csk.map(|_| t.clearance)?
            } else if has(&["counterbore", "counterbored", "cbore"]) {
                t.cbore.map(|_| t.clearance)?
            } else if rest.is_empty() || has(&["clearance"]) {
                t.clearance
            } else {
                return None;
            })
        };
        let now = size.starts_with('M').then(|| wide(size))??;
        const SIZES: [&str; 12] = ["M1.6", "M2", "M2.5", "M3", "M4", "M5", "M6", "M8", "M10", "M12", "M16", "M20"];
        let sizes = SIZES.iter().filter_map(|s| Some((*s, wide(s)?))).collect();
        Some((Self { rest: rest.join(" "), sizes }, now))
    }

    /// Nothing but how wide it is: any other width will do as well.
    fn plain(&self) -> bool {
        self.rest.is_empty() || self.rest == "clearance"
    }

    fn nearest(&self, v: f64) -> Option<(&'static str, f64)> {
        self.sizes.iter().copied().min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs()))
    }

    fn text(&self, v: f64) -> String {
        match self.nearest(v) {
            Some((size, wide)) if !self.plain() || (wide - v).abs() < 0.005 => format!("{size} {}", self.rest).trim_end().into(),
            _ => format!("d: {}", write::num(v)),
        }
    }
}

impl Number {
    /// What is written in each of its places where it is `v`.
    fn texts(&self, v: f64) -> Vec<(Span, String)> {
        let text = |i: usize| match &self.says {
            Says::Itself => write::num(v),
            Says::Screw(s) => s.text(v),
            Says::Side(all) => all.get(i).map_or(String::new(), |(was, k)| write::num(((was + k * v) * 100.0).round() / 100.0)),
        };
        self.at.iter().enumerate().map(|(i, at)| (*at, text(i))).collect()
    }

    /// The nearest it can be to `v` as it is dragged: a hole for a screw goes from one size of those
    /// to the next. (`fine`: as wide as it is said, where nothing else goes by the screw.)
    pub fn stops(&self, v: f64, fine: bool) -> Option<f64> {
        match &self.says {
            Says::Screw(s) if !(fine && s.plain()) => s.nearest(v).map(|n| n.1),
            _ => None,
        }
    }

    /// What it is called at `v`, where that is more than how large it is: `M4`.
    pub fn called(&self, v: f64) -> Option<&'static str> {
        match &self.says {
            Says::Screw(s) => s.nearest(v).filter(|n| (n.1 - v).abs() < 0.005).map(|n| n.0),
            _ => None,
        }
    }

    /// What it has to be for the size to be `to` where it is `from`.
    pub fn for_size(&self, from: f64, to: f64) -> f64 {
        let v = self.value + (to - from) / self.k;
        (v * 1000.0).round() / 1000.0
    }

    /// The size as it is written, where `size` is that but for the facets a round end is measured by.
    pub fn exactly(&self, size: f32) -> f32 {
        let v = (self.value * self.k).abs() as f32;
        if (v - size).abs() < 0.03 { v } else { size }
    }

    /// The design with it at `v`.
    pub fn put(&self, src: &str, v: f64) -> String {
        write::splice_each(src, self.texts(v))
    }

    /// The same, with all of it `by` further along for each one of it, so that one end stays.
    pub fn put_slid(&self, src: &str, v: f64, by: f64) -> String {
        match &self.slide {
            Some(s) if by != 0.0 && v != self.value => s.put(src, self.texts(v), by * (v - self.value)),
            _ => self.put(src, v),
        }
    }

    /// How far all of it goes for one of it, for the other end than `end` to stay where it is.
    pub fn stays(&self, end: usize) -> Option<f64> {
        self.slide.as_ref()?;
        Some(if end == 1 { self.k / 2.0 - self.mid } else { -self.mid - self.k / 2.0 })
    }

    /// `v`, as far as it may go.
    pub fn within(&self, v: f64) -> f64 {
        if let Says::Screw(s) = &self.says && !s.plain() {
            return s.nearest(v).map_or(v, |n| n.1);
        }
        self.range.map_or(v, |(lo, hi)| v.clamp(lo, hi))
    }
}

/// What is measured: a feature of a part, or one side of it.
#[derive(Clone, PartialEq, Debug)]
pub struct What {
    pub part: &'static str,
    pub feature: String,
    /// The side: its role, and its number in a pattern.
    pub face: Option<(String, u32)>,
}

impl What {
    /// That side, as it is in a build.
    pub fn of(&self, b: &crate::real::Build) -> Option<(&'static str, u32)> {
        let (role, nth) = self.face.as_ref()?;
        let i = b.part(self.part)?.faces.iter().position(|f| f.feature == self.feature && f.role == *role && f.instance == *nth)?;
        Some((self.part, i as u32))
    }
}

impl What {
    /// It in a build, measured.
    fn measured(&self, b: &Build) -> Option<Measurement> {
        let p = b.part(self.part)?;
        let picks = [PickPart { name: p.name, reference: p.reference, tris: p.tris.clone(), face: p.tri_face.clone(), core: vec![] }];
        match &self.face {
            Some((role, nth)) => {
                let i = p.faces.iter().position(|f| f.feature == self.feature && f.role == *role && f.instance == *nth)?;
                Some(measure::measure(&picks, Some(b), (p.name, i as u32), &[], &[]))
            }
            None => measure::measure_feature(&picks, b, p.name, &faces_of(p, &self.feature), &[], &[]),
        }
    }

    /// How far along `n` what it is of goes, from where to where. (Of several the same, the one; and
    /// of what a component is made of, that: the `bore` of a gear.)
    fn reach(&self, b: &Build, n: Vec3) -> Option<(f32, f32)> {
        let (p, nth) = (b.part(self.part)?, self.face.as_ref().map_or(0, |f| f.1));
        let of = |role: &str| role.rsplit_once('.').map_or(String::new(), |r| r.0.into());
        let line = self.face.as_ref().map(|f| of(&f.0));
        let own = |f: &u32| p.faces.get(*f as usize).is_some_and(|f| f.feature == self.feature && f.instance == nth && line.as_ref().is_none_or(|l| of(&f.role) == *l));
        let all = p.tris.iter().zip(&p.tri_face).filter(|(_, f)| own(f)).flat_map(|(t, _)| t.map(|v| v.dot(n)));
        let (lo, hi) = all.fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        (lo <= hi).then_some((lo, hi))
    }

    fn normal(m: &Measurement) -> Option<Vec3> {
        m.face.as_ref()?.normal
    }
}

/// A number that may be it.
#[derive(Clone, Debug)]
struct Candidate {
    at: Vec<Span>,
    value: f64,
    name: Option<String>,
    range: Option<(f64, f64)>,
    /// It says where the thing is, not how large.
    place: bool,
    /// It says how many times something is taken: the `2` of `2*wall`.
    times: bool,
    says: Says,
}

impl Candidate {
    fn number(&self) -> Number {
        Number { at: self.at.clone(), value: self.value, k: 1.0, mid: 0.0, slide: None, own: false, name: self.name.clone(), range: self.range, says: self.says.clone(), others: None }
    }
}

/// How many are tried.
const MOST: usize = 28;

/// The line that a side is of, where that is one of a component's: `hub.side` of what is a `gear(…)`
/// is the `hub` of that.
fn within<'a>(file: &'a File, part: &str, feature: &str, role: &str) -> Option<(&'a str, &'a ploceus_lang::ast::Feature)> {
    let mut f = write::feature_of(file, part, feature)?;
    let mut role = role;
    let mut got = None;
    while let FeatureOp::Shape { shape, .. } = &f.op
        && let ExprKind::Call { callee, .. } = &shape.kind
        && let ExprKind::Name(n) = &callee.kind
        && let Some(c) = file.items.iter().find_map(|i| if let Item::Component(c) = i { Some(c).filter(|c| c.name.name == *n) } else { None })
    {
        // (What it begins with goes without its name.)
        let named = role.split_once('.').and_then(|(own, rest)| Some((c.features.iter().find(|x| x.name.name == own)?, rest)));
        let Some((next, rest)) = named.or_else(|| Some((c.features.first()?, role))) else { break };
        (f, role) = (next, rest);
        got = Some((c.name.name.as_str(), next));
    }
    got
}

/// The numbers a feature depends on, the nearest first: those on its own line, then what that names.
/// (Of a side of it, `role`: those of the line of a component that makes that before all.)
fn candidates(file: &File, src: &str, part: &str, feature: &str, role: Option<&str>) -> Vec<Candidate> {
    enum To {
        Feature(String, String),
        Top(String),
    }
    let mut out: Vec<Candidate> = vec![];
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut queue = std::collections::VecDeque::from([To::Feature(part.into(), feature.into())]);
    if let Some((c, f)) = role.and_then(|r| within(file, part, feature, r)) {
        queue.push_front(To::Feature(c.into(), f.name.name.clone()));
    }
    let owner = |name: &str| {
        file.items.iter().find_map(|i| match i {
            Item::Part(p) if p.name.name == name => Some(&p.features),
            Item::Component(c) if c.name.name == name => Some(&c.features),
            _ => None,
        })
    };
    while let Some(next) = queue.pop_front() {
        if out.len() >= MOST {
            break;
        }
        let key = match &next {
            To::Feature(p, f) => (p.clone(), f.clone()),
            To::Top(n) => (String::new(), n.clone()),
        };
        if !seen.insert(key) {
            continue;
        }
        let (own, exprs): (String, Vec<(&Expr, bool)>) = match &next {
            To::Feature(p, f) => {
                let Some(f) = owner(p).and_then(|fs| fs.iter().find(|x| x.name.name == *f)) else { continue };
                let (mut es, clauses) = match &f.op {
                    FeatureOp::Shape { shape, clauses, .. } => (vec![(shape, false)], clauses),
                    FeatureOp::Dress { edges, size, clauses, .. } => (vec![(size, false), (edges, true)], clauses),
                };
                es.extend(clauses.iter().filter_map(|c| Some((c.value.as_ref()?, matches!(c.kw.name.as_str(), "at" | "spin" | "repeat")))));
                (p.clone(), es)
            }
            To::Top(n) => {
                let e = file.items.iter().find_map(|i| match i {
                    Item::Param(p) if p.name.name == *n => {
                        // (By itself it is the param, with what that may be.)
                        if let ExprKind::Num { value, unit } = &p.value.kind {
                            let ends = p.range.as_ref().and_then(|(a, b)| Some((write::literal(a)?, write::literal(b)?)));
                            out.push(Candidate { at: vec![digits(src, p.value.span, unit)], value: *value, name: Some(n.clone()), range: ends, place: false, times: false, says: Says::Itself });
                            return Some(None);
                        }
                        Some(Some(&p.value))
                    }
                    Item::Let { name, value, .. } if name.name == *n => Some(Some(value)),
                    _ => None,
                });
                let Some(Some(e)) = e else { continue };
                (String::new(), vec![(e, false)])
            }
        };
        for (e, place) in exprs {
            let mut names = vec![];
            walk(src, e, place, &mut out, &mut names);
            for (of, n) in names {
                let to = match of {
                    Some(p) if owner(&p).is_some() => To::Feature(p, n),
                    // (`posts.top`: a feature of its own, and `lid.top` a part's.)
                    Some(f) if owner(&own).is_some_and(|fs| fs.iter().any(|x| x.name.name == f)) => To::Feature(own.clone(), f),
                    Some(_) => continue,
                    None if owner(&own).is_some_and(|fs| fs.iter().any(|x| x.name.name == n)) => To::Feature(own.clone(), n),
                    None => {
                        // A component's own shapes.
                        if let Some(Item::Component(c)) = file.items.iter().find(|i| matches!(i, Item::Component(c) if c.name.name == n)) {
                            queue.extend(c.features.iter().map(|f| To::Feature(n.clone(), f.name.name.clone())));
                            continue;
                        }
                        To::Top(n)
                    }
                };
                queue.push_back(to);
            }
        }
    }
    // (`side(3)` of an outline: the third of those first, whatever else there is.)
    let nth = role.and_then(|r| r.rsplit_once("side(")?.1.trim_end_matches(')').parse::<usize>().ok());
    if let Some(nth) = nth {
        let mut k = 0;
        let mut far: Vec<(usize, Candidate)> = out.into_iter().map(|c| {
            let of = matches!(c.says, Says::Side(_));
            k += usize::from(of);
            (if of { (k - 1).abs_diff(nth) } else { usize::MAX }, c)
        }).collect();
        far.sort_by_key(|f| f.0);
        out = far.into_iter().map(|f| f.1).collect();
    }
    out.truncate(MOST);
    out
}

/// What is worked out from the number at `at`, by name: params, lets and sketches.
pub(super) fn from_it(file: &File, src: &str, at: Span) -> HashSet<String> {
    let mut out = HashSet::new();
    let within = |s: Span| at.start >= s.start && at.end <= s.end;
    loop {
        let n = out.len();
        for i in &file.items {
            match i {
                Item::Param(p) if within(p.value.span) || mentions(src, &p.value, &out) => _ = out.insert(p.name.name.clone()),
                Item::Let { name, value, .. } if within(value.span) || mentions(src, value, &out) => _ = out.insert(name.name.clone()),
                Item::Sketch { name, lines, .. } if lines.iter().any(|l| within(l.1.span) || mentions(src, &l.1, &out)) => _ = out.insert(name.name.clone()),
                _ => {}
            }
        }
        if out.len() == n {
            return out;
        }
    }
}

/// One of `names` is in `e`.
pub(super) fn mentions(src: &str, e: &Expr, names: &HashSet<String>) -> bool {
    let mut all = vec![];
    if !names.is_empty() {
        walk(src, e, false, &mut vec![], &mut all);
    }
    all.iter().any(|(of, n)| of.is_none() && names.contains(n))
}

/// The digits of a number, without its unit.
fn digits(src: &str, span: Span, unit: &Option<String>) -> Span {
    let text = &src[span.start as usize..span.end as usize];
    let n = if unit.is_some() { text.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '_'))).unwrap_or(text.len()) } else { text.len() };
    Span::new(span.start as usize, span.start as usize + n)
}

/// The numbers in `e`, and what it names: `name`, or `of.name`.
fn walk(src: &str, e: &Expr, place: bool, out: &mut Vec<Candidate>, names: &mut Vec<(Option<String>, String)>) {
    match &e.kind {
        ExprKind::Num { value, unit } => out.push(Candidate { at: vec![digits(src, e.span, unit)], value: *value, name: None, range: None, place, times: false, says: Says::Itself }),
        ExprKind::Name(n) => names.push((None, n.clone())),
        ExprKind::Field { base, field } => match &base.kind {
            ExprKind::Name(b) => names.push((Some(b.clone()), field.name.clone())),
            _ => walk(src, base, place, out, names),
        },
        ExprKind::Call { callee, args } => {
            let called = |w: &str| matches!(&callee.kind, ExprKind::Name(n) if n == w);
            if called("hole")
                && let Some(a) = args.first().filter(|a| a.name.is_none())
                && let Some((screw, wide)) = src.get(a.value.span.start as usize..a.value.span.end as usize).and_then(Screw::of)
            {
                let range = screw.sizes.first().zip(screw.sizes.last()).map(|(a, b)| (if screw.plain() { 0.5 } else { a.1 }, b.1));
                out.push(Candidate { at: vec![a.value.span], value: wide, name: None, range, place, times: false, says: Says::Screw(screw) });
            }
            let outline = called("polygon");
            if outline {
                sides(args, out);
            }
            walk(src, callee, place, out, names);
            args.iter().for_each(|a| walk(src, &a.value, place, out, names));
        }
        // (`posts[2]`: which one, not how much.)
        ExprKind::Index { base, .. } => walk(src, base, place, out, names),
        ExprKind::Binary { op, lhs, rhs } => {
            let from = out.len();
            walk(src, lhs, place, out, names);
            let half = out.len();
            walk(src, rhs, place, out, names);
            // (Beside a name; two numbers are a size worked out.)
            if matches!(op, BinOp::Mul | BinOp::Div) {
                let plain = |e: &Expr| write::literal(e).is_some();
                match (plain(lhs), plain(rhs)) {
                    (true, false) => out[from..half].iter_mut().for_each(|c| c.times = true),
                    (false, true) => out[half..].iter_mut().for_each(|c| c.times = true),
                    _ => {}
                }
            }
        }
        ExprKind::Neg(x) => walk(src, x, place, out, names),
        ExprKind::Record(f) => f.iter().for_each(|f| walk(src, &f.1, place, out, names)),
        ExprKind::List(l) => l.iter().for_each(|x| walk(src, x, place, out, names)),
        ExprKind::For { body, .. } => walk(src, body, place, out, names),
        ExprKind::Range { .. } | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Words(_) => {}
    }
}

/// The sides of an outline, each to go straight out with the two next to it longer or shorter for it.
/// (One that is at the same x, or y, at both its ends has the one number there.)
fn sides(args: &[ploceus_lang::ast::Arg], out: &mut Vec<Candidate>) {
    let points: Vec<[&Expr; 2]> = args
        .iter()
        .flat_map(|a| match &a.value.kind {
            ExprKind::List(l) if l.iter().all(|x| matches!(x.kind, ExprKind::List(_))) => l.iter().collect::<Vec<_>>(),
            _ => vec![&a.value],
        })
        .filter_map(|p| match &p.kind {
            // (A corner's radius is its third.)
            ExprKind::List(l) if l.len() >= 2 => Some([&l[0], &l[1]]),
            _ => None,
        })
        .collect();
    let n = points.len();
    if n < 3 {
        return;
    }
    let at = |i: usize| -> Option<glam::DVec2> {
        let p = points[i % n];
        Some(glam::dvec2(write::literal(p[0])?, write::literal(p[1])?))
    };
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let along = (0..2).find_map(|x| Some((x, write::literal(a[x])?)).filter(|(x, v)| write::literal(b[*x]) == Some(*v)));
        if let Some((axis, value)) = along {
            // (With the sign, for it to go through nothing.)
            out.push(Candidate { at: vec![a[axis].span, b[axis].span], value, name: None, range: None, place: false, times: false, says: Says::Itself });
            continue;
        }
        let Some((((p, a0), b0), q)) = at(i + n - 1).zip(at(i)).zip(at(i + 1)).zip(at(i + 2)) else { continue };
        let Some(way) = (b0 - a0).try_normalize().map(|d| glam::dvec2(d.y, -d.x)) else { continue };
        // Each end goes along the side next to it, by as much as takes it one further out.
        let go = |from: glam::DVec2, end: glam::DVec2| {
            let d = (end - from).normalize_or_zero();
            let k = d.dot(way);
            if k.abs() > 0.35 { d / k } else { way }
        };
        let (u, v) = (go(p, a0), go(q, b0));
        let all = [(a[0], a0.x, u.x), (a[1], a0.y, u.y), (b[0], b0.x, v.x), (b[1], b0.y, v.y)];
        let all: Vec<_> = all.into_iter().filter(|x| x.2.abs() > 1e-6).collect();
        out.push(Candidate { at: all.iter().map(|x| x.0.span).collect(), value: 0.0, name: None, range: None, place: false, times: false, says: Says::Side(all.iter().map(|x| (x.1, x.2)).collect()) });
    }
}

/// What came of tracing one thing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Traced {
    pub numbers: Vec<(Of, Number)>,
    /// There is no more to come.
    pub done: bool,
}

impl Traced {
    pub fn of(&self, of: Of) -> Option<&Number> {
        self.numbers.iter().find(|n| n.0 == of).map(|n| &n.1)
    }
}

type Rank = (bool, bool, bool, bool, bool, bool, usize);

/// How well a number suits a size: the smaller the better.
fn rank(of: Of, c: &Candidate, k: f64, size: f64, wide: f64, order: usize) -> Rank {
    // The size itself written out; else what it goes one to one with; else the nearest.
    let same = of != Of::Out && (c.value - size).abs() < 1e-3 && (k - 1.0).abs() < 1e-3;
    // (A side of what goes both ways from its middle goes half as far.)
    let one = |x: f64| (k.abs() - x).abs() < 1e-3;
    // What has to go a long way for a little, or is too little to be how large it is: the `1` of
    // `bw + 1`, which is soon at nothing.
    let odd = !(0.45..=2.05).contains(&k.abs());
    let slight = c.name.is_none() && matches!(c.says, Says::Itself) && (c.value * k).abs() < 0.15 * wide;
    (false, !same, c.times, odd, slight, !(one(1.0) || of == Of::Out && one(0.5)), order)
}

/// Trace all the sizes of `what`, telling `say` as they are found. `off`: nobody waits for it.
fn trace(src: &str, folder: Option<&std::path::Path>, what: &What, off: &AtomicBool, say: &(dyn Fn(Traced) + Sync)) {
    let (file, _) = ploceus_lang::parser::parse(src);
    let role = what.face.as_ref().map(|f| f.0.as_str());
    let all = candidates(&file, src, what.part, &what.feature, role);
    let base = &real::sketch(src, folder);
    let Some(m) = what.measured(base).filter(|_| !all.is_empty()) else { return };
    let (was, normal, errors, first) = (sizes(&m), What::normal(&m), base.errors, m);
    let lines = [write::feature_of(&file, what.part, &what.feature), role.and_then(|r| within(&file, what.part, &what.feature, r)).map(|w| w.1)].map(|f| f.map(|f| f.span));
    let own = |c: &Candidate| lines.iter().flatten().any(|l| c.at.iter().any(|a| a.start >= l.start && a.end <= l.end));
    // All that go for each, and whether that was looked into: it does, or it does not.
    let mut found: Vec<Vec<(Rank, Number, Option<bool>)>> = vec![vec![]; was.len()];
    // The side across from the one that is measured: where it is, and whether that is further along.
    let across = normal.zip(was.iter().find(|w| w.0 == Of::Out)).and_then(|(n, w)| {
        let (lo, hi) = what.reach(base, n)?;
        let near = |v: f32| (v - w.1).abs() < 0.02;
        (hi - lo > 0.05 && (near(lo) || near(hi))).then_some((n, near(lo), if near(lo) { hi } else { lo }))
    });
    let far = |b: &Build| across.and_then(|(n, high, at)| what.reach(b, n).map(|r| (if high { r.1 } else { r.0 }) - at));
    // How wide all of it is that way.
    let wide = normal.and_then(|n| what.reach(base, n)).map_or(0.0, |(lo, hi)| (hi - lo) as f64);
    // One nudged, and how far each size went.
    let nudged = |c: &Candidate| -> Option<(Vec<(f64, f64)>, bool)> {
        let d = if c.value.abs() >= 5.0 { 0.5 } else if c.value.abs() >= 1.0 { 0.1 } else { 0.02 };
        let number = c.number();
        for d in [d, -d] {
            // (Of a screw the next size.)
            let d = match &c.says {
                Says::Screw(s) => s.sizes.iter().map(|s| s.1 - c.value).filter(|x| x * d > 0.01).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(d),
                Says::Side(_) => d.signum() * 0.5,
                Says::Itself => d,
            };
            if off.load(Ordering::Relaxed) {
                return None;
            }
            let v = c.value + d;
            if c.range.is_some_and(|(lo, hi)| v < lo || v > hi) {
                continue;
            }
            let b = real::sketch(&number.put(src, v), folder);
            if b.errors > errors {
                continue;
            }
            let Some(m) = what.measured(&b) else { continue };
            let now = sizes(&m);
            if now.len() != was.len() || now.iter().zip(&was).any(|(a, b)| a.0 != b.0) {
                continue;
            }
            // (A side that is turned by it is not pulled by it.)
            let turned = matches!((What::normal(&m), normal), (Some(a), Some(b)) if a.dot(b) < 0.99999);
            // (Nor by what puts all of it elsewhere, but for what is cut out: the floor under a pocket
            // is thicker with that higher up. That is where nothing else will do.)
            let goes = normal.and_then(|n| Some((what.reach(base, n)?, what.reach(&b, n)?)));
            let out = now.iter().zip(&was).find(|x| x.0.0 == Of::Out).map_or(0.0, |(a, b)| a.1 - b.1);
            let whole = goes.is_some_and(|(a, b)| a.1 - a.0 > 0.05 && (b.0 - a.0 - out).abs() < 2e-3 && (b.1 - a.1 - out).abs() < 2e-3);
            let turned = turned || whole && !across.is_some_and(|a| a.1);
            let mid = |of: Of| match (ends(&m, of), ends(&first, of)) {
                _ if of == Of::Out => far(&b).unwrap_or(0.0) as f64 / d,
                (Some(a), Some(b)) if a.2.dot(b.2) > 0.999 => ((a.0 + a.1 - b.0 - b.1) / 2.0) as f64 / d,
                _ => 0.0,
            };
            return Some((now.iter().zip(&was).map(|(a, b)| if turned && a.0 == Of::Out { (0.0, 0.0) } else { ((a.1 - b.1) as f64 / d, mid(a.0)) }).collect(), whole));
        }
        None
    };
    // What it takes for one end of a size to stay, tried out.
    let held = |of: Of, n: &Number| -> Option<Slide> {
        let (way, by) = match of {
            Of::Out => (normal?, n.mid),
            _ => (ends(&first, of)?.2, if n.k.abs() > 2.0 * n.mid.abs() + 0.02 { n.k / 2.0 - n.mid } else { -n.mid - n.k / 2.0 }),
        };
        if by.abs() < 0.02 {
            return None;
        }
        let d = [1.0, -1.0].into_iter().find(|d| n.within(n.value + d) == n.value + d && n.value + d > 0.0)?;
        let holds = |slide: &Slide| {
            let b = real::sketch(&slide.put(src, n.texts(n.value + d), by * d), folder);
            let Some(m) = what.measured(&b).filter(|_| b.errors <= errors) else { return false };
            if of == Of::Out {
                let out = sizes(&m).iter().find(|s| s.0 == of).zip(was.iter().find(|s| s.0 == of)).map(|(a, b)| (a.1 - b.1) as f64);
                return far(&b).is_some_and(|v| v.abs() < 0.01) && out.is_some_and(|v| (v - n.k * d).abs() < 0.02) && What::normal(&m).is_some_and(|x| x.dot(way) > 0.99999);
            }
            ends(&m, of).zip(ends(&first, of)).is_some_and(|(a, b)| {
                let (lo, hi) = (a.0 - b.0, a.1 - b.1);
                a.2.dot(b.2) > 0.999 && lo.abs().min(hi.abs()) < 0.01 && ((hi - lo) as f64 - n.k * d).abs() < 0.02
            })
        };
        slide::ways(&file, src, base, what, &n.at, way).into_iter().find(holds)
    };
    // It goes on as it began: a millimetre or so further it is as much more as it should be. (Only for
    // what is worked out in a way of its own, the root of something; a sum is even.)
    let even = |of: Of, size: f64, n: &Number| -> bool {
        let sum = (n.k * 4.0).fract() == 0.0 && n.k.abs() <= 2.0;
        if sum && !matches!(n.says, Says::Side(_)) || matches!(n.says, Says::Screw(_)) {
            return true;
        }
        [1.5, -1.5].into_iter().map(|d| n.within(n.value + d / n.k)).any(|v| {
            let want = (v - n.value) * n.k;
            let b = real::sketch(&n.put(src, v), folder);
            let is = what.measured(&b).filter(|_| b.errors <= errors).and_then(|m| sizes(&m).into_iter().find(|s| s.0 == of).map(|s| s.1 as f64 - size));
            want.abs() > 0.05 && is.is_some_and(|is| (is - want).abs() < 0.1 * want.abs() + 0.02)
        })
    };
    for (n, batch) in all.chunks(4).enumerate() {
        let got: Vec<Option<(Vec<(f64, f64)>, bool)>> = std::thread::scope(|s| {
            let runs: Vec<_> = batch.iter().map(|c| s.spawn(|| nudged(c))).collect();
            runs.into_iter().map(|r| r.join().ok().flatten()).collect()
        });
        if off.load(Ordering::Relaxed) {
            return;
        }
        for (i, (c, ks)) in batch.iter().zip(got).enumerate() {
            let Some((ks, whole)) = ks else { continue };
            for (j, (k, mid)) in ks.into_iter().enumerate() {
                let (of, size) = was[j];
                // (A side is pulled by itself: what the one across goes by, it goes as well.)
                let (raw, k) = (k, if of == Of::Out && (k - mid).abs() > 0.02 { k - mid } else { k });
                let mid = if of == Of::Out { if k == raw { 0.0 } else { -mid } } else { mid };
                if k.abs() < 0.02 || of == Of::Out && c.place {
                    continue;
                }
                // (Half, once, twice: what the mesh is off by is not of the design.)
                let near = (k * 4.0).round() / 4.0;
                let k = if near != 0.0 && (k - near).abs() < 0.03 * near.abs() { near } else { k };
                let round = (mid * 4.0).round() / 4.0;
                let mid = if (mid - round).abs() < 0.01 { round } else { mid };
                let mut r = rank(of, c, k, size as f64, if of == Of::Out { wide } else { size as f64 }, n * 4 + i);
                r.0 = whole && of == Of::Out;
                found[j].push((r, Number { k, mid, own: own(c), ..c.number() }, None));
            }
        }
        // One end of each is to stay as the other is pulled, where that can be; and what does not go
        // as far as it is pulled is not what it goes by. (The best that will do.)
        std::thread::scope(|s| {
            for (all, &(of, size)) in found.iter_mut().zip(&was) {
                let (held, even) = (&held, &even);
                s.spawn(move || {
                    all.sort_by(|a, b| a.0.cmp(&b.0));
                    while let Some((_, number, does)) = all.iter_mut().find(|x| x.2 != Some(false)).filter(|x| x.2.is_none()) {
                        number.slide = if matches!(number.says, Says::Itself) { held(of, number) } else { None };
                        if of == Of::Out && number.slide.is_none() && number.mid != 0.0 {
                            // (Then both go. One that only stays is not to be pulled.)
                            (number.k, number.mid) = (number.k - number.mid, 0.0);
                        }
                        *does = Some(number.k.abs() >= 0.02 && even(of, size as f64, number));
                        if *does == Some(true) && let Some((role, nth)) = &what.face && matches!(of, Of::Out | Of::Diameter) {
                            let v = [1.0, -1.0].map(|d| number.value + d / number.k).into_iter().find(|v| number.within(*v) == *v).unwrap_or(number.value);
                            let v = number.stops(v + 0.3, false).unwrap_or(v);
                            let b = real::sketch(&number.put_slid(src, v, if of == Of::Out { number.mid } else { 0.0 }), folder);
                            let held = Held { part: what.part, feature: what.feature.clone(), line: others::line(role).into(), nth: Some(*nth), ..Held::default() };
                            let on = super::ahead::standing(base, src, what.part, &what.feature, (of == Of::Out).then(|| (*nth, role.clone())));
                            let all: Vec<_> = others::between(base, &b, &held).into_iter().filter(|o| o.part != what.part || !on.contains(&o.feature)).collect();
                            number.others = others::names(&all, &held);
                        }
                    }
                });
            }
        });
        if off.load(Ordering::Relaxed) {
            return;
        }
        let best: Vec<Option<&(Rank, Number, Option<bool>)>> = found.iter().map(|all| all.iter().find(|x| x.2 == Some(true))).collect();
        let numbers = was.iter().zip(&best).filter_map(|(w, b)| Some((w.0, b.as_ref()?.1.clone()))).collect();
        say(Traced { numbers, done: false });
        // (All as good as it gets.)
        if best.iter().all(|b| b.as_ref().is_some_and(|b| !b.0.1)) {
            break;
        }
    }
}

/// What the tracing is for: the text of the design, and the thing.
#[derive(Clone, PartialEq)]
struct Key {
    text: String,
    what: What,
}

/// Traces what is selected, on a thread of its own.
#[derive(Default)]
pub struct Tracer {
    on: Option<Key>,
    got: Traced,
    run: Option<(mpsc::Receiver<Traced>, Arc<AtomicBool>)>,
}

impl Tracer {
    /// What is known of `what` in the design `text` by now. (Asked for anew, it is worked on.)
    pub fn ask(&mut self, ctx: &egui::Context, text: &str, folder: Option<PathBuf>, what: Option<What>) -> &Traced {
        let same = self.on.as_ref().is_some_and(|k| k.text == text && Some(&k.what) == what.as_ref());
        if !same {
            self.stop();
            if let Some(what) = what {
                let key = Key { text: text.to_string(), what };
                self.on = Some(key.clone());
                let (tx, rx) = mpsc::channel();
                let off = Arc::new(AtomicBool::new(false));
                self.run = Some((rx, off.clone()));
                let ctx = ctx.clone();
                let work = move || {
                    let tell = |t: Traced| {
                        let _ = tx.send(t);
                        ctx.request_repaint();
                    };
                    let last = std::sync::Mutex::new(Traced::default());
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        trace(&key.text, folder.as_deref(), &key.what, &off, &|t| {
                            *last.lock().unwrap() = t.clone();
                            tell(t);
                        });
                    }));
                    let numbers = last.into_inner().map(|t| t.numbers).unwrap_or_default();
                    tell(Traced { numbers, done: true });
                };
                if std::thread::Builder::new().name("ploceus-trace".into()).spawn(work).is_err() {
                    self.got.done = true;
                }
            }
        }
        while let Some(t) = self.run.as_ref().and_then(|r| r.0.try_recv().ok()) {
            self.got = t;
        }
        &self.got
    }

    pub fn known(&self) -> &Traced {
        &self.got
    }

    fn stop(&mut self) {
        if let Some((_, off)) = self.run.take() {
            off.store(true, Ordering::Relaxed);
        }
        (self.on, self.got) = (None, Traced::default());
    }
}

impl Drop for Tracer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn traced(src: &str, part: &str, feature: &str, face: Option<(&str, u32)>) -> Vec<(Of, Number)> {
        let got = std::sync::Mutex::new(Traced::default());
        let what = What { part: real::intern(part), feature: feature.into(), face: face.map(|(r, n)| (r.into(), n)) };
        trace(src, None, &what, &AtomicBool::new(false), &|t| *got.lock().unwrap() = t);
        got.into_inner().unwrap().numbers
    }

    /// What it reads with that size changed by `by`.
    fn with(src: &str, got: &[(Of, Number)], of: Of, by: f64) -> String {
        let n = &got.iter().find(|n| n.0 == of).unwrap_or_else(|| panic!("{of:?} is not in {got:?}")).1;
        n.put(src, n.for_size(0.0, by))
    }

    const CASE: &str = "param inner = 60 in 30..80\nparam wall = 2\nlet outer = inner + 2 * wall\npart case material PLA {\n  body = box(outer, 40, h: 20)\n  boss = add cylinder(d: 10, h: 6) on body.top at {x: 10}\n  bore = cut hole(d: 4.5, depth: 5) on boss.top\n}\n";

    #[test]
    fn a_size_is_traced_through_what_it_is_worked_out_from() {
        let body = traced(CASE, "case", "body", None);
        // Outside it is 64: the room inside goes with it one to one, the wall two to one.
        assert_eq!(with(CASE, &body, Of::Box(0), 6.0), CASE.replace("inner = 60", "inner = 66"));
        assert_eq!(with(CASE, &body, Of::Box(1), -10.0), CASE.replace("40", "30"));
        assert_eq!(with(CASE, &body, Of::Box(2), 5.0), CASE.replace("h: 20", "h: 25"));
        let inner = &body.iter().find(|n| n.0 == Of::Box(0)).unwrap().1;
        assert_eq!((inner.name.as_deref(), inner.range, inner.within(90.0)), (Some("inner"), Some((30.0, 80.0)), 80.0));
    }

    #[test]
    fn a_side_is_pulled_by_its_own_line_first() {
        // The top of the boss is as high as the case and the boss are: it is the boss's.
        let top = traced(CASE, "case", "boss", Some(("top", 0)));
        assert_eq!(with(CASE, &top, Of::Out, 3.0), CASE.replace("h: 6", "h: 9"));
        assert_eq!(with(CASE, &top, Of::Diameter, 2.0), CASE.replace("d: 10", "d: 12"));
        // (And by itself, however much of that is the side across from it.)
        let side = traced(CASE, "case", "body", Some(("side(-y)", 0)));
        assert_eq!(with(CASE, &side, Of::Out, 1.0), CASE.replace("40", "41"));
        let bore = traced(CASE, "case", "bore", Some(("side", 0)));
        let bore = if bore.is_empty() { traced(CASE, "case", "bore", None) } else { bore };
        assert_eq!(with(CASE, &bore, Of::Diameter, 0.5), CASE.replace("4.5", "5"));
        assert_eq!(with(CASE, &bore, Of::Length, -1.0), CASE.replace("depth: 5", "depth: 4"));
    }

    #[test]
    fn a_straight_side_of_an_outline_goes_with_both_its_ends() {
        let src = "part l material PLA {\n  body = polygon([0, 0], [40, 0], [40, 10], [10, 10], [10, 30], [0, 30], h: 5)\n}\n";
        let b = real::sketch(src, None);
        let p = b.part("l").unwrap();
        let right = p.faces.iter().find(|f| f.plane.is_some_and(|(c, n)| n.x > 0.99 && c.x > 39.0)).unwrap();
        let got = traced(src, "l", "body", Some((&right.role, 0)));
        assert_eq!(with(src, &got, Of::Out, 5.0), src.replace("[40,", "[45,"));
    }

    #[test]
    fn what_no_number_says_is_left_alone() {
        // From another file, or of a part that is not there.
        assert!(traced("part a material PLA { body = sphere(d: 9) }\n", "b", "body", None).is_empty());
        let ball = "part a material PLA { body = sphere(d: 9) }\n";
        assert_eq!(with(ball, &traced(ball, "a", "body", None), Of::Diameter, 3.0), ball.replace('9', "12"));
    }

    #[test]
    fn the_floor_of_a_pocket_is_pulled_by_how_thick_it_is() {
        let src = "param floor = 2\nparam room = 20\nlet tall = floor + room\npart a material PLA {\n  body = box(40, 30, h: tall)\n  hollow = cut pocket(inset: 2, depth: room) on body.top\n  peg = add cylinder(d: 5, h: 6) at {x: 0, y: 0, z: tall}\n}\n";
        // By its depth it would be the top that goes: the floor is as thick as is said.
        assert_eq!(with(src, &traced(src, "a", "hollow", Some(("floor", 0))), Of::Out, 1.0), src.replace("floor = 2", "floor = 3"));
        // (What stands on something is not pulled by how high that is.)
        assert_eq!(with(src, &traced(src, "a", "peg", Some(("top", 0))), Of::Out, 1.0), src.replace("h: 6", "h: 7"));
    }

    #[test]
    fn a_hole_for_a_screw_goes_by_the_sizes_there_are() {
        let of = |words: &str| {
            let src = format!("part a material PLA {{\n  body = box(40, 30, h: 10)\n  hole = cut hole({words}) on body.top through\n}}\n");
            let n = traced(&src, "a", "hole", Some(("bore", 0))).into_iter().find(|n| n.0 == Of::Diameter).unwrap_or_else(|| panic!("{words}")).1;
            (src, n)
        };
        let (src, n) = of("M3 clearance");
        let wider = n.stops(4.7, false).unwrap();
        assert_eq!((n.called(n.value), n.called(wider)), (Some("M3"), Some("M4")));
        assert!(n.put(&src, wider).contains("hole(M4 clearance)"), "{}", n.put(&src, wider));
        // Or as wide as it is said, as nothing else goes by the screw.
        assert_eq!((n.stops(3.8, true), n.called(3.8)), (None, None));
        assert!(n.put(&src, 3.8).contains("hole(d: 3.8)"), "{}", n.put(&src, 3.8));
        // (One a thread is cut in is for a screw there is.)
        let (src, n) = of("M3 tap");
        let v = n.stops(n.value + 0.9, true).unwrap();
        assert!(n.put(&src, v).contains("hole(M4 tap)"), "{}", n.put(&src, v));
    }
}
