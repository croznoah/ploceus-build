//! How exact a part is to be made, for whoever makes it: what it is measured from, how far off each
//! size and face may be, and how smooth a face is.
//!
//! ```text
//! datum A arm.base.bottom                       // what it lies on when it is measured
//! tolerance arm.bore H7                         // a fit: 8 mm is 8 to 8.015
//! tolerance arm.bore 0.05                       // plus or minus; `limits [0, 0.02]` for uneven ones
//! tolerance width(arm) 0.1                      // also depth, height, distance(arm.a.top, arm.b.top)
//! tolerance arm.base.top flatness 0.05          // the shape of a face
//! tolerance arm.bore position 0.1 to A, B       // where it is, from the datums
//! tolerance arm general fine                    // sizes that say nothing: ISO 2768-1 f
//! finish arm.base.top Ra 1.6                    // how smooth, µm
//! ```
//!
//! They go on the drawing (`ploceus-drawing`), into `stackup`, and against what the way a part is
//! made holds: finer than that and the part, or `makeable`, says so.

pub mod limits;

use crate::material::{Made, Of};
use crate::making::Finding;
use crate::value::Value;
use crate::{Ev, Fail, PartModel};
pub use limits::General;
use ploceus_geom::math::Math;
use ploceus_geom::{Surface, Vec3, v3};
use ploceus_kernel::{Body, FaceId};
use ploceus_lang::ast::{Expr, ExprKind, File, Item};
use ploceus_lang::units::Dim;
use ploceus_lang::{Diag, Span};

/// A shape a face, or a place an axis, is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Flatness,
    Straightness,
    Roundness,
    Cylindricity,
    Parallelism,
    Perpendicularity,
    Angularity,
    Position,
    Coaxiality,
    Runout,
    TotalRunout,
    Profile,
}

impl Kind {
    pub const ALL: [Kind; 12] = [
        Kind::Flatness,
        Kind::Straightness,
        Kind::Roundness,
        Kind::Cylindricity,
        Kind::Parallelism,
        Kind::Perpendicularity,
        Kind::Angularity,
        Kind::Position,
        Kind::Coaxiality,
        Kind::Runout,
        Kind::TotalRunout,
        Kind::Profile,
    ];
    pub fn word(self) -> &'static str {
        ["flatness", "straightness", "roundness", "cylindricity", "parallelism", "perpendicularity", "angularity", "position", "coaxiality", "runout", "total_runout", "profile"][self as usize]
    }
    /// Whether it says nothing without a datum. (A position or profile may go without.)
    fn needs(self) -> bool {
        matches!(self, Kind::Parallelism | Kind::Perpendicularity | Kind::Angularity | Kind::Coaxiality | Kind::Runout | Kind::TotalRunout)
    }
    /// The shape of the face alone, which is measured from nothing.
    fn alone(self) -> bool {
        matches!(self, Kind::Flatness | Kind::Straightness | Kind::Roundness | Kind::Cylindricity)
    }
}

/// What a line is about: one flat face, or a round one (of a hole made several times, every copy).
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Flat { o: Vec3, n: Vec3 },
    /// How far out it is, and each axis: a point on it, and which way it runs.
    Round { r: f64, axes: Vec<(Vec3, Vec3)>, hole: bool },
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// As the design names it, without its part: `base.top`.
    pub said: String,
    pub faces: Vec<usize>,
    pub shape: Shape,
    /// A spot on it.
    pub at: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Datum(char),
    /// How wide something round is. `fit`: as a fit's letters.
    Size { d: f64, fit: Option<String>, lo: f64, hi: f64 },
    /// How far it is along `dir` from one flat face to another; `whole`: from end to end of the part.
    Length { dir: Vec3, from: f64, to: f64, lo: f64, hi: f64, whole: bool },
    /// `round`: it may be off as far every way about, so its zone is a cylinder.
    Form { kind: Kind, zone: f64, round: bool, to: Vec<char> },
    /// Ra, µm.
    Finish(f64),
    General(General),
}

/// One line.
#[derive(Clone, Debug, PartialEq)]
pub struct Precise {
    pub part: String,
    /// `None`: the whole part.
    pub place: Option<Place>,
    pub what: What,
    pub span: Span,
}

thread_local! {
    static INCHES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While it lives, lengths are written in inches on this thread (a drawing is made; see
/// [`in_inches`]).
pub struct Inches(bool);

impl Drop for Inches {
    fn drop(&mut self) {
        INCHES.set(self.0);
    }
}

/// Write lengths in inches (or, with `false`, in millimetres) until the guard goes.
pub fn in_inches(on: bool) -> Inches {
    Inches(INCHES.replace(on))
}

pub fn inches() -> bool {
    INCHES.get()
}

/// `Ra 1.6`, or on a drawing in inches `Ra 63 µin`.
pub fn roughness(ra: f64) -> String {
    if inches() { format!("Ra {} µin", (ra / 0.0254).round()) } else { format!("Ra {}", num(ra)) }
}

/// `0.0105`, `8`: a length to a tenth of a micron, a very small one to a hundredth (in inches: to a
/// ten-thousandth).
pub fn num(x: f64) -> String {
    let x = if inches() { x / 25.4 } else { x };
    let s = if x.abs() < 0.01 && !inches() { format!("{x:.5}") } else { format!("{x:.4}") };
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// `±0.05`, `+0.015/0`, `-0.005/-0.014`.
pub fn bounds(lo: f64, hi: f64) -> String {
    let one = |x: f64| if x.abs() < 5e-6 { "0".to_string() } else { format!("{}{}", if x > 0.0 { "+" } else { "" }, num(x)) };
    if (lo + hi).abs() < 5e-6 { format!("±{}", num(hi)) } else { format!("({}/{})", one(hi), one(lo)) }
}

/// What follows a diameter: `H7 (+0.021/0)`, `±0.05`.
pub fn after(fit: &Option<String>, lo: f64, hi: f64) -> String {
    let b = bounds(lo, hi);
    match fit {
        Some(f) if b.starts_with('(') => format!("{f} {b}"),
        Some(f) => format!("{f} ({b})"),
        None => b,
    }
}

impl Precise {
    /// `position 0.1 to A, B`, `Ø8 H7 (+0.015/0)`.
    pub fn said(&self) -> String {
        match &self.what {
            What::Datum(c) => format!("datum {c}"),
            What::Size { d, fit, lo, hi } => format!("Ø{} {}", num(*d), after(fit, *lo, *hi)),
            What::Length { from, to, lo, hi, .. } => format!("{} {}", num((to - from).abs()), bounds(*lo, *hi)),
            What::Form { kind, zone, to, .. } => {
                let to = to.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", ");
                format!("{} {}{}{to}", kind.word().replace('_', " "), num(*zone), if to.is_empty() { "" } else { " to " })
            }
            What::Finish(ra) => roughness(*ra),
            What::General(g) => format!("ISO 2768-1 class {}", g.letter()),
        }
    }
    /// What it is of, as the design names it.
    pub fn of(&self) -> String {
        match &self.place {
            Some(p) => p.said.clone(),
            None => self.part.clone(),
        }
    }
}

/// The digest's list of them.
pub fn digest_lines(m: &crate::Model) -> String {
    if m.precise.is_empty() {
        return String::new();
    }
    let mut o = String::from("\nprecision (on the drawing)\n");
    for p in &m.precise {
        let size = match &p.what {
            What::Size { d, lo, hi, .. } => format!(": {} to {} mm", num(d + lo), num(d + hi)),
            What::Length { from, to, lo, hi, .. } => format!(": {} to {} mm", num((to - from).abs() + lo), num((to - from).abs() + hi)),
            _ => String::new(),
        };
        let of = p.place.as_ref().map_or(p.part.clone(), |x| if matches!(p.what, What::Length { .. }) { x.said.clone() } else { format!("{}.{}", p.part, x.said) });
        o += &format!("  {of}: {}{size}\n", p.said());
    }
    o
}

// ---- Reading them --------------------------------------------------------------------------

type Told<T> = Result<T, Option<Diag>>;

pub(crate) fn read(ev: &Ev, file: &File) -> (Vec<Precise>, Vec<Diag>) {
    let (mut out, mut diags): (Vec<Precise>, Vec<Diag>) = Default::default();
    // Datums whose own line is wrong: what names them needs no error of its own.
    let mut broken: Vec<&str> = Vec::new();
    // (Datums first: a line may name one written below it.)
    for datum in [true, false] {
        for it in &file.items {
            let Item::Precise { kind, of, word, value, to, span } = it else { continue };
            if (kind.name == "datum") != datum {
                continue;
            }
            let l = Line { ev, of, span: *span };
            let word = word.as_ref().map(|w| w.name.as_str());
            let got = match kind.name.as_str() {
                "datum" => l.datum(word.unwrap_or_default(), &out),
                "finish" => l.finish(word, value.as_ref()),
                _ => l.tolerance(word, value.as_ref(), &to.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), &out, &broken),
            };
            match got {
                Ok(p) => {
                    let same = |q: &&Precise| q.part == p.part && q.place.as_ref().map(|x| &x.faces) == p.place.as_ref().map(|x| &x.faces) && rival(&q.what, &p.what);
                    if let Some(q) = out.iter().find(same) {
                        diags.push(l.bad(format!("`{}` already has {}", crate::expr::render(of), q.said()), "keep one of the two lines").expect("it says so"));
                    } else {
                        out.push(p);
                    }
                }
                Err(d) => {
                    diags.extend(d);
                    if datum {
                        broken.extend(word);
                    }
                }
            }
        }
    }
    out.sort_by_key(|p| p.span.start);
    // What a printed part cannot hold; the others' are told with how they are made.
    for p in &out {
        let Some(pm) = ev.parts.iter().find(|q| q.name == p.part) else { continue };
        if crate::material::of(pm).is_some_and(|o| o.made == Made::Printed)
            && let Some((says, fix)) = finer(pm, p)
        {
            diags.push(Diag::warning("W0646", format!("`{}` (printed): {says}", pm.name), p.span).path(pm.name.clone()).fix(fix));
        }
    }
    (out, diags)
}

/// Two lines on one thing that cannot both hold.
fn rival(a: &What, b: &What) -> bool {
    match (a, b) {
        (What::Length { dir: d, from: f, to: t, .. }, What::Length { dir, from, to, .. }) => d.cross(*dir).length() < 1e-6 && (f - from).abs() < 1e-3 && (t - to).abs() < 1e-3,
        (What::Form { kind: a, .. }, What::Form { kind: b, .. }) => a == b,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

struct Line<'a> {
    ev: &'a Ev,
    of: &'a Expr,
    span: Span,
}

impl Line<'_> {
    fn bad(&self, m: impl Into<String>, fix: impl Into<String>) -> Option<Diag> {
        Some(Diag::error("E0646", m, self.span).fix(fix))
    }
    fn made(&self, i: usize, place: Option<Place>, what: What) -> Precise {
        Precise { part: self.ev.parts[i].name.clone(), place, what, span: self.span }
    }
    fn eval(&self, e: &Expr) -> Told<Value> {
        self.ev.eval(e, None, false).map_err(|f| if let Fail::D(d) = f { Some(d) } else { None })
    }
    /// A length over nothing, mm.
    fn length(&self, e: Option<&Expr>, eg: &str) -> Told<f64> {
        let Some(e) = e else { return Err(self.bad("it does not say how much", eg)) };
        match self.eval(e)? {
            Value::Num(x, d) if x > 0.0 && d.is_none_or(|d| d == Dim::LENGTH || d.is_none()) => Ok(x),
            Value::Num(x, d) if d.is_none_or(|d| d == Dim::LENGTH || d.is_none()) => Err(self.bad(format!("{} is no room to be off", num(x)), eg)),
            v => Err(self.bad(format!("how far it may be off is a length in mm, got {}", v.describe()), eg)),
        }
    }

    /// The part it names, if it names a whole one.
    fn part(&self) -> Told<Option<usize>> {
        Ok(if matches!(self.of.kind, ExprKind::Name(_)) && let Value::Part(i) = self.eval(self.of)? { Some(i) } else { None })
    }

    /// The faces `e` names.
    fn place(&self, e: &Expr) -> Told<(usize, Place)> {
        let (i, p) = crate::loads::faces_named(self.ev, e)?;
        let said = crate::expr::render(e);
        let pm = &self.ev.parts[i];
        let Some(b) = &pm.body else { return Err(None) };
        let mut faces = p.face_of.clone();
        faces.sort_unstable();
        faces.dedup();
        let shape = shape(b, &mut faces);
        let mid = |t: &[Vec3; 3]| (t[0] + t[1] + t[2]) * (1.0 / 3.0);
        // (On a face it kept, at the biggest piece of it.)
        let area = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).length();
        let at = p.triangles.iter().zip(&p.face_of).filter(|(_, f)| faces.contains(f)).max_by(|a, b| area(a.0).total_cmp(&area(b.0))).map_or(p.centroid, |t| mid(t.0));
        let said = said.strip_prefix(&format!("{}.", pm.name)).unwrap_or(&said).to_string();
        Ok((i, Place { said, faces, shape, at }))
    }

    fn datum(&self, word: &str, before: &[Precise]) -> Told<Precise> {
        const EG: &str = "e.g. `datum A arm.base.bottom`, then `to A` on a tolerance";
        let mut cs = word.chars();
        let (Some(c), None) = (cs.next(), cs.next()) else { return Err(self.bad(format!("a datum is one capital letter, not `{word}`"), EG)) };
        // (ISO 5459 leaves out the letters that read as numbers, or as something else on a drawing.)
        if !c.is_ascii_uppercase() || "IOQX".contains(c) {
            return Err(self.bad(format!("a datum is a capital letter other than I, O, Q and X, not `{word}`"), EG));
        }
        let (i, p) = self.place(self.of)?;
        if before.iter().any(|q| q.what == What::Datum(c) && q.part == self.ev.parts[i].name) {
            return Err(self.bad(format!("`{}` already has a datum {c}", self.ev.parts[i].name), "give this one the next letter"));
        }
        match &p.shape {
            Shape::Other => Err(self.bad(format!("`{}` is not one flat face or one round one, so nothing can be measured from it", crate::expr::render(self.of)), "name one: `arm.base.bottom`, `arm.base.side(-x)`, or a hole, `arm.bore`")),
            Shape::Round { axes, .. } if axes.len() > 1 => Err(self.bad(format!("`{}` is {} holes, and a datum is one", crate::expr::render(self.of), axes.len()), "name one copy: `arm.holes[1]`")),
            _ => Ok(self.made(i, Some(p), What::Datum(c))),
        }
    }

    fn finish(&self, word: Option<&str>, value: Option<&Expr>) -> Told<Precise> {
        const EG: &str = "e.g. `finish arm.base.top Ra 1.6`: 3.2 is as milled, 1.6 smooth, 0.8 fine";
        if word != Some("Ra") {
            return Err(self.bad("a finish is said by its roughness, Ra in µm", EG));
        }
        let Some(v) = value else { return Err(self.bad("it does not say how rough it may be", EG)) };
        let ra = match self.eval(v)? {
            Value::Num(x, d) if d.is_none_or(|d| d.is_none()) && (0.012..=50.0).contains(&x) => x,
            _ => return Err(self.bad("Ra is a bare number of µm, 0.012 to 50", EG)),
        };
        if let Some(i) = self.part()? {
            return Ok(self.made(i, None, What::Finish(ra)));
        }
        let (i, p) = self.place(self.of)?;
        Ok(self.made(i, Some(p), What::Finish(ra)))
    }

    /// Plus or minus, or both limits.
    fn room(&self, word: Option<&str>, value: Option<&Expr>, eg: &str) -> Told<(f64, f64)> {
        let Some("limits") = word else { return self.length(value, eg).map(|x| (-x, x)) };
        const EG: &str = "e.g. `limits [-0.01, 0.02]`: the least and the most it may be off, mm";
        let Some(v) = value else { return Err(self.bad("`limits` takes the least and the most it may be off", EG)) };
        let is = |v: &Value| if let Value::Num(x, d) = v && d.is_none_or(|d| d == Dim::LENGTH || d.is_none()) { Some(*x) } else { None };
        match self.eval(v)? {
            Value::List(l) if l.len() == 2 && let (Some(a), Some(b)) = (is(&l[0]), is(&l[1])) => {
                if a < b { Ok((a, b)) } else { Err(self.bad(format!("the least it may be off ({}) is not under the most ({})", num(a), num(b)), EG)) }
            }
            _ => Err(self.bad("`limits` takes two lengths in a list", EG)),
        }
    }

    fn tolerance(&self, word: Option<&str>, value: Option<&Expr>, to: &[&str], before: &[Precise], broken: &[&str]) -> Told<Precise> {
        let kind = word.and_then(|w| Kind::ALL.iter().copied().find(|k| k.word() == w));
        // A param's name: how far it may be off.
        if let (None, None, Some(w)) = (kind, value, word)
            && w != "limits" && w != "general" && !limits::is_fit(w)
            && self.ev.vars.get(w).is_some()
        {
            let named = Expr { kind: ExprKind::Name(w.to_string()), span: self.of.span };
            return self.tolerance(None, Some(&named), to, before, broken);
        }
        if kind.is_none() && !to.is_empty() {
            return Err(self.bad("`to` names datums, which a size is not measured from", "leave out `to …`, or say what is held to them: `position 0.1 to A, B`, `parallelism 0.05 to A`"));
        }
        if let ExprKind::Call { callee, args } = &self.of.kind
            && let ExprKind::Name(f) = &callee.kind
            && matches!(f.as_str(), "width" | "depth" | "height" | "distance")
        {
            if kind.is_some() {
                return Err(self.bad(format!("{} is of a face, not of a length", word.unwrap_or_default()), "name the face: `tolerance arm.base.top flatness 0.05`"));
            }
            return self.size_along(f, args, word, value);
        }
        if word == Some("general") {
            return self.general(value);
        }
        if let Some(i) = self.part()? {
            let n = &self.ev.parts[i].name;
            return Err(self.bad(format!("`{n}` is a whole part: a tolerance is of one size or face of it"), format!("e.g. `tolerance width({n}) 0.1`, `tolerance {n}.base.top flatness 0.05`, or for every other size `tolerance {n} general fine`")));
        }
        let (i, p) = self.place(self.of)?;
        let what = match kind {
            Some(k) => self.form(k, i, &p, value, to, before, broken)?,
            None => self.size(&p, word, value)?,
        };
        Ok(self.made(i, Some(p), what))
    }

    /// `general fine`: the word was read as the value's name.
    fn general(&self, value: Option<&Expr>) -> Told<Precise> {
        let words = General::ALL.map(General::word).join(", ");
        let Some(i) = self.part()? else {
            self.eval(self.of)?;
            return Err(self.bad("`general` is for a whole part", "e.g. `tolerance arm general medium`"));
        };
        let said = value.and_then(|v| if let ExprKind::Name(n) = &v.kind { Some(n.as_str()) } else { None });
        match General::ALL.iter().find(|g| Some(g.word()) == said) {
            Some(g) => Ok(self.made(i, None, What::General(*g))),
            None => Err(self.bad("`general` takes a class of ISO 2768-1", format!("one of {words}: medium is what a shop holds without being asked"))),
        }
    }

    fn size(&self, p: &Place, word: Option<&str>, value: Option<&Expr>) -> Told<What> {
        let name = crate::expr::render(self.of);
        let kinds = || Kind::ALL.map(Kind::word).join(", ");
        if let Some(w) = word.filter(|w| *w != "limits" && !limits::is_fit(w)) {
            let near = ploceus_lang::diag::suggest(w, Kind::ALL.iter().map(|k| k.word()).chain(["limits", "general"]));
            return Err(self.bad(format!("`{w}` is not a kind of tolerance"), near.map_or_else(|| format!("a fit (`H7`), `limits [0, 0.02]`, `general medium`, or one of: {}", kinds()), |n| format!("did you mean `{n}`?"))));
        }
        let Shape::Round { r, hole, .. } = p.shape else {
            return Err(self.bad(format!("`{name}` has no one size across: only something round does"), format!("for a length write `tolerance distance({name}, <the face across from it>) 0.05`, `width(…)`, `depth(…)` or `height(…)`; for the face itself, `flatness 0.05`")));
        };
        let d = 2.0 * r;
        if let Some(w) = word.filter(|w| limits::is_fit(w)) {
            if value.is_some() {
                return Err(self.bad(format!("`{w}` says how much by itself"), format!("leave out what follows `{w}`")));
            }
            if limits::of_hole(w) != hole {
                let other = if hole { w.to_ascii_uppercase() } else { w.to_ascii_lowercase() };
                let (is, letters) = if hole { ("a hole", "a hole's fit has a capital letter") } else { ("a shaft", "a shaft's fit has a small letter") };
                return Err(self.bad(format!("`{name}` is {is}, and `{w}` is a fit for the other"), format!("{letters}: `{other}`; H7 with g6 slides, H7 with p6 is pressed in")));
            }
            let (lo, hi) = limits::fit(w, d).map_err(|e| self.bad(e, "H7 and g6 are the usual pair; or say the limits yourself: `limits [0, 0.02]`"))?;
            return Ok(What::Size { d, fit: Some(w.into()), lo, hi });
        }
        let (lo, hi) = self.room(word, value, "e.g. `H7`, `0.05` (plus or minus), or `limits [0, 0.02]`")?;
        if d + lo <= 0.0 {
            return Err(self.bad(format!("`{name}` is {} mm across, and that leaves nothing of it", num(d)), "make it smaller than the size itself"));
        }
        Ok(What::Size { d, fit: None, lo, hi })
    }

    fn size_along(&self, f: &str, args: &[ploceus_lang::ast::Arg], word: Option<&str>, value: Option<&Expr>) -> Told<Precise> {
        const EG: &str = "e.g. `tolerance width(arm) 0.1`, `tolerance distance(arm.base.bottom, arm.boss.top) limits [0, 0.05]`";
        if word.is_some_and(|w| w != "limits") {
            return Err(self.bad(format!("a length takes how far it may be off, not `{}`", word.unwrap_or_default()), EG));
        }
        let (lo, hi) = self.room(word, value, EG)?;
        let (i, dir, a, b) = if f == "distance" {
            let [x, y] = args else { return Err(self.bad("`distance` is between two flat faces of one part", EG)) };
            let ((i, p), (j, q)) = (self.place(&x.value)?, self.place(&y.value)?);
            if i != j {
                return Err(self.bad(format!("those faces are of two parts, `{}` and `{}`, and a drawing is of one", self.ev.parts[i].name, self.ev.parts[j].name), format!("say how exact each part is; `check stackup({}, {}) >= 0.1` adds them up", self.ev.parts[i].name, self.ev.parts[j].name)));
            }
            let (Shape::Flat { o, n }, Shape::Flat { o: o2, n: n2 }) = (&p.shape, &q.shape) else {
                return Err(self.bad("`distance` is between two flat faces", EG));
            };
            if n.cross(*n2).length() > 1e-6 {
                return Err(self.bad("those faces are not parallel, so there is no one distance between them", "say `perpendicularity` or `angularity` of the one to a datum on the other"));
            }
            (i, *n, o.dot(*n), o2.dot(*n))
        } else {
            let [x] = args else { return Err(self.bad(format!("`{f}` is of one part"), EG)) };
            let Value::Part(i) = self.eval(&x.value)? else {
                return Err(self.bad(format!("`{f}` here is of a whole part"), "for a length inside it name the two faces: `distance(arm.base.bottom, arm.base.top)`"));
            };
            let Some((l, h)) = self.ev.parts[i].body.as_ref().and_then(|b| b.bounds()) else { return Err(None) };
            let dir = match f { "width" => Vec3::X, "depth" => Vec3::Y, _ => Vec3::Z };
            (i, dir, l.dot(dir), h.dot(dir))
        };
        let (dir, from, to) = if a <= b { (dir, a, b) } else { (-dir, -a, -b) };
        // Along an axis, the way it points.
        let (dir, from, to) = if dir.x + dir.y + dir.z < 0.0 { (-dir, -to, -from) } else { (dir, from, to) };
        if to - from + lo <= 0.0 {
            return Err(self.bad(format!("it is {} mm long, and that leaves nothing of it", num(to - from)), "make it smaller than the length itself"));
        }
        let pm = &self.ev.parts[i];
        let whole = pm.body.as_ref().is_some_and(|b| {
            let c = b.bounds().unwrap_or_default();
            let across = [Vec3::X, Vec3::Y, Vec3::Z].iter().any(|k| k.dot(dir).abs() > 1.0 - 1e-9);
            across && (c.0.dot(dir) - from).abs() < 1e-3 && (c.1.dot(dir) - to).abs() < 1e-3
        });
        let place = Place { said: crate::expr::render(self.of), faces: Vec::new(), shape: Shape::Other, at: pm.body.as_ref().and_then(|b| b.bounds()).map_or(Vec3::ZERO, |b| (b.0 + b.1) * 0.5) };
        Ok(self.made(i, Some(place), What::Length { dir, from, to, lo, hi, whole }))
    }

    fn form(&self, k: Kind, i: usize, p: &Place, value: Option<&Expr>, to: &[&str], before: &[Precise], broken: &[&str]) -> Told<What> {
        let (pm, name, w) = (&self.ev.parts[i], crate::expr::render(self.of), k.word());
        let zone = self.length(value, &format!("e.g. `{w} 0.05`{}", if k.needs() { ", then `to A`" } else { "" }))?;
        let round = matches!(p.shape, Shape::Round { .. });
        let wrong = |is: &str, fix: &str| Err(self.bad(format!("{w} is of {is}, and `{name}` is not one"), fix));
        match k {
            Kind::Flatness if !matches!(p.shape, Shape::Flat { .. }) => return wrong("one flat face", if round { "of something round say `roundness` or `cylindricity`" } else { "name one face: `arm.base.top`" }),
            Kind::Roundness | Kind::Cylindricity | Kind::Coaxiality | Kind::Position if !round => return wrong("something round", "name a hole or a round boss; of a flat face say `flatness`, or `profile 0.1 to A` for where it is"),
            Kind::Profile | Kind::Runout | Kind::TotalRunout => {}
            _ if p.shape == Shape::Other => return wrong("one flat face or one round one", "name one: `arm.base.top`, `arm.bore`"),
            _ => {}
        }
        if k.alone() && !to.is_empty() {
            return Err(self.bad(format!("{w} is the shape of the face alone, measured from nothing"), "leave out `to …`; to hold it level with another face say `parallelism 0.05 to A`"));
        }
        if k.needs() && to.is_empty() {
            return Err(self.bad(format!("{w} is measured from a datum, and none is named"), format!("add `datum A {}.<the face it is measured from>`, and end this line with `to A`", pm.name)));
        }
        let mut letters: Vec<char> = Vec::new();
        let mut datums: Vec<&Place> = Vec::new();
        for t in to {
            let found = before.iter().find(|q| q.part == pm.name && matches!(q.what, What::Datum(c) if t.chars().eq([c])));
            let Some(q) = found else {
                if broken.contains(t) {
                    return Err(None);
                }
                let has: Vec<String> = before.iter().filter(|q| q.part == pm.name).filter_map(|q| if let What::Datum(c) = q.what { Some(c.to_string()) } else { None }).collect();
                return Err(self.bad(format!("`{}` has no datum `{t}`", pm.name), if has.is_empty() { format!("add `datum {t} {}.<a face>`", pm.name) } else { format!("it has {}; or add `datum {t} {}.<a face>`", has.join(", "), pm.name) }));
            };
            let c = t.chars().next().expect("it is one");
            let on = q.place.as_ref().expect("a datum is on a face");
            if letters.contains(&c) {
                return Err(self.bad(format!("datum {c} is named twice"), "name each once, the one it rests on first"));
            }
            if on.faces == p.faces {
                return Err(self.bad(format!("`{name}` is datum {c} itself, and cannot be measured from itself"), "measure the other faces from it, and give this one a shape: `flatness`, `cylindricity`"));
            }
            letters.push(c);
            datums.push(on);
        }
        if letters.len() > 3 {
            return Err(self.bad("three datums hold a part still, and more say nothing", "keep the first three"));
        }
        let mut cylinder = round && matches!(k, Kind::Position | Kind::Coaxiality);
        if let Some(d) = datums.first() {
            cylinder |= self.stands(k, p, d, &name, letters[0])?;
        }
        Ok(What::Form { kind: k, zone, round: cylinder, to: letters })
    }

    /// Whether the part as drawn stands to its datum the way the line says; and whether an axis may
    /// be off that way every way about.
    fn stands(&self, k: Kind, p: &Place, d: &Place, name: &str, c: char) -> Told<bool> {
        let way = |s: &Shape| match s {
            Shape::Flat { n, .. } => Some((*n, false)),
            Shape::Round { axes, .. } => axes.first().map(|a| (a.1, true)),
            Shape::Other => None,
        };
        let (Some((a, axis)), Some((b, from_axis))) = (way(&p.shape), way(&d.shape)) else { return Ok(false) };
        // How far from parallel the face or axis is, degrees: a flat face lies square to its normal.
        let between = a.dot(b).abs().min(1.0).dacos().to_degrees();
        let angle = if axis == from_axis { between } else { 90.0 - between };
        let off = |should: &str, fix: String| Err(self.bad(format!("`{name}` is at {}° to datum {c} as drawn, so it can never be {should}", num((angle * 100.0).round() / 100.0)), fix));
        let turn = |k: Kind| format!("say `{}`, or change the datum", k.word());
        let right = if angle < 0.01 { Kind::Parallelism } else if angle > 89.99 { Kind::Perpendicularity } else { Kind::Angularity };
        match k {
            Kind::Parallelism if right != k => return off("parallel to it", turn(right)),
            Kind::Perpendicularity if right != k => return off("square to it", turn(right)),
            Kind::Coaxiality | Kind::Runout | Kind::TotalRunout => {
                let Shape::Round { axes: da, .. } = &d.shape else {
                    return Err(self.bad(format!("{} is about an axis, and datum {c} (`{}`) is flat", k.word().replace('_', " "), d.said), format!("put datum {c} on something round, the hole or shaft it turns in")));
                };
                if let Shape::Round { axes, .. } = &p.shape
                    && k == Kind::Coaxiality
                    && axes.iter().any(|x| x.1.cross(da[0].1).length() > 1e-6 || (x.0 - da[0].0).cross(da[0].1).length() > 1e-3)
                {
                    return Err(self.bad(format!("`{name}` is not on the axis of datum {c} as drawn"), "say `position` for where it is"));
                }
            }
            _ => {}
        }
        Ok(axis && match k {
            Kind::Perpendicularity => !from_axis,
            Kind::Parallelism => from_axis,
            _ => false,
        })
    }
}

/// What the faces of one name are together; of a hole with a seat or a cone, `faces` keeps its bore.
fn shape(b: &Body, faces: &mut Vec<usize>) -> Shape {
    let surface = |f: usize| b.surface_of(FaceId(f as u32)).clone();
    // Round first: a hole's name covers its flat bottom too.
    let mut round: Vec<(usize, f64, Vec3, Vec3, bool)> = Vec::new();
    // (A rounded corner is a piece of a cylinder, and has no size across.)
    let mut corner = false;
    for &f in faces.iter() {
        if matches!(surface(f), Surface::Cylinder { .. })
            && let Some(r) = ploceus_kernel::round_place(b, &[FaceId(f as u32)])
        {
            corner |= !ploceus_kernel::goes_round(b, FaceId(f as u32));
            round.push((f, r.radius, r.axis.origin, r.axis.z.normalized(), !r.convex));
        }
    }
    let flat: Vec<(Vec3, Vec3)> = faces.iter().filter_map(|&f| if let Surface::Plane { frame } = surface(f) { Some((frame.origin, b.face_normal(FaceId(f as u32), 0.0, 0.0))) } else { None }).collect();
    let all_holes = !round.is_empty() && round.iter().all(|r| r.4);
    if flat.len() == faces.len() && let Some(&(o, n)) = flat.first() {
        let one = flat.iter().all(|(p, m)| m.dot(n) > 1.0 - 1e-9 && ((*p - o).dot(n)).abs() < 1e-4);
        return if one { Shape::Flat { o, n } } else { Shape::Other };
    }
    // Something round that stands out may be named with its flat ends: `arm.pin`.
    let pin = round.len() + flat.len() == faces.len() && round.iter().all(|r| !r.4 && flat.iter().all(|x| x.1.cross(r.3).length() < 1e-6));
    if round.is_empty() || corner || !(all_holes || pin) {
        return Shape::Other;
    }
    // A hole's bore is the narrowest; a shaft with steps has to name one.
    let r = round.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
    if !all_holes && round.iter().any(|x| (x.1 - r).abs() > 1e-4) {
        return Shape::Other;
    }
    round.retain(|x| (x.1 - r).abs() < 1e-4);
    let mut axes: Vec<(Vec3, Vec3)> = Vec::new();
    for x in &round {
        if !axes.iter().any(|a| a.1.cross(x.3).length() < 1e-6 && (x.2 - a.0).cross(a.1).length() < 1e-3) {
            axes.push((x.2, x.3));
        }
    }
    *faces = round.iter().map(|x| x.0).collect();
    Shape::Round { r, axes, hole: all_holes }
}

// ---- Against how it is made ----------------------------------------------------------------

/// How far off a way of making leaves a length, plus or minus mm, when asked for its best; `None`:
/// no shop's figure was found.
fn holds(pm: &PartModel, o: &Of, len: f64, along: Vec3) -> Option<f64> {
    Some(match o.made {
        // Finish milling and fine boring: grade 6.
        Made::Machined => limits::grade(6, len.min(500.0))? / 2.0,
        // A laser: to 12 in, and past it.
        Made::Sheet | Made::Cut => if len <= 305.0 { 0.13 } else { 0.25 },
        Made::Moulded => 0.08 + 0.002 * len,
        Made::Cast if o.row.name.contains("die cast") || o.row.name.starts_with("Zinc") => (0.003 * len).max(0.08),
        Made::Cast => General::Coarse.at(len),
        Made::Printed => crate::stackup::printed(pm, len, along),
    })
}

/// A line finer than its part's way of making holds: what it says, and what to do.
fn finer(pm: &PartModel, p: &Precise) -> Option<(String, String)> {
    let o = crate::material::of(pm)?;
    let how = match o.made {
        Made::Machined => "milling and turning",
        Made::Sheet | Made::Cut => "cutting sheet",
        Made::Moulded => "moulding",
        Made::Cast => "casting",
        Made::Printed => "this printer",
    };
    let after = |asked: &str| match o.made {
        Made::Machined => format!("ground, honed or reamed after, at a cost: keep it only where it matters, or ask for {asked}"),
        Made::Printed => format!("ask for {asked}, or leave the hole small and ream it, or make the part `made: machined`"),
        _ => format!("ask for {asked}, or leave stock there and have it machined after"),
    };
    let (is, of) = (p.said(), p.of());
    match &p.what {
        What::Size { lo, hi, .. } | What::Length { lo, hi, .. } => {
            let (len, along) = match &p.what {
                What::Size { d, .. } => (*d, if let Some(Shape::Round { axes, .. }) = p.place.as_ref().map(|x| &x.shape) { axes[0].1.any_perpendicular().normalized() } else { Vec3::X }),
                What::Length { from, to, dir, .. } => (to - from, *dir),
                _ => return None,
            };
            let best = holds(pm, &o, len, along)?;
            // (To the micron the fit's table is rounded to.)
            if hi - lo >= 2.0 * best - 1.1e-3 {
                return None;
            }
            let best = (best * 1000.0).round() / 1000.0;
            let bends = if o.made == Made::Sheet { ", and ±0.38 mm across a bend" } else { "" };
            let which = if o.made == Made::Printed { "about ±" } else { "±" };
            Some((format!("`{of}` ({is}) is finer than {how} holds, {which}{} mm there{bends}", num(best)), after(&format!("±{}", num(best)))))
        }
        What::Form { kind, zone, .. } => {
            let best = match (o.made, kind) {
                (Made::Machined, _) => 0.01,
                (Made::Moulded, Kind::Flatness) => if span(pm, p) <= 100.0 { 0.4 } else { 0.8 },
                (Made::Printed, _) => crate::printer::current().nozzle / 4.0,
                _ => return None,
            };
            (*zone < best - 1e-6).then(|| (format!("`{of}` ({is}) is finer than {how} holds, about {} mm", num(best)), after(&num(best))))
        }
        What::Finish(ra) if o.made == Made::Machined && *ra < 0.4 - 1e-9 => Some((format!("`{of}` ({is}) is smoother than a cutter leaves, Ra 0.4 at its best"), "ground or polished after, at a cost: 1.6 is a smooth face, 0.8 a fine one".into())),
        _ => None,
    }
}

/// How far a line's faces reach, mm.
fn span(pm: &PartModel, p: &Precise) -> f64 {
    let (Some(b), Some(x)) = (&pm.body, &p.place) else { return 0.0 };
    let (mut lo, mut hi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
    for q in x.faces.iter().flat_map(|f| b.faces[*f].loops.iter()).flat_map(|l| b.loops[l.ix()].coedges.iter()) {
        let e = &b.edges[b.coedges[q.ix()].edge.ix()];
        for t in [e.t0, (e.t0 + e.t1) / 2.0, e.t1] {
            let v = e.curve.eval(t);
            lo = v3(lo.x.min(v.x), lo.y.min(v.y), lo.z.min(v.z));
            hi = v3(hi.x.max(v.x), hi.y.max(v.y), hi.z.max(v.z));
        }
    }
    if lo.x.is_finite() { (hi - lo).length() } else { 0.0 }
}

/// The lines of a part that is not printed that ask more than its making holds.
pub(crate) fn too_fine(ev: &Ev, pm: &PartModel) -> Option<Finding> {
    if crate::material::of(pm)?.made == Made::Printed {
        return None;
    }
    let all: Vec<(&Precise, (String, String))> = ev.precise.iter().filter(|p| p.part == pm.name).filter_map(|p| Some((p, finer(pm, p)?))).collect();
    let (_, (_, fix)) = all.first()?;
    let spots: Vec<Vec3> = all.iter().filter_map(|(p, _)| Some(p.place.as_ref()?.at)).collect();
    Some(Finding {
        code: "W0773",
        title: "Tolerances too fine",
        says: all.iter().map(|x| x.1.0.as_str()).collect::<Vec<_>>().join("; "),
        fix: fix.clone(),
        at: spots.first().copied().unwrap_or(Vec3::ZERO),
        more: spots.iter().skip(1).copied().collect(),
    })
}

/// What `pm`'s own lines say about the length from `a` to `b` along `n`: the least and the most it
/// may be off, and in what words.
pub(crate) fn along(ev: &Ev, pm: &PartModel, a: f64, b: f64, n: Vec3) -> Option<(f64, f64, String)> {
    let mine = || ev.precise.iter().filter(|p| p.part == pm.name);
    let (lo, hi) = (a.min(b), a.max(b));
    let exact = mine().find_map(|p| {
        let What::Length { dir, from, to, lo: l, hi: h, .. } = &p.what else { return None };
        let s = dir.dot(n);
        if s.abs() < 1.0 - 1e-9 {
            return None;
        }
        let (x, y) = ((from * s).min(to * s), (from * s).max(to * s));
        ((x - lo).abs() < 0.02 && (y - hi).abs() < 0.02).then(|| (*l, *h, format!("{} from its `tolerance` line", bounds(*l, *h))))
    });
    exact.or_else(|| {
        let What::General(g) = mine().find(|p| matches!(p.what, What::General(_)))?.what else { return None };
        let t = g.at(hi - lo);
        Some((-t, t, format!("±{} (ISO 2768-1 {})", num(t), g.letter())))
    })
}

/// The class of general tolerance a part's drawing gives: its own, or what its way of making is
/// usually held to (none for one printed, moulded or cast: the standard is of cut and bent metal).
pub fn general(m: &crate::Model, pm: &PartModel) -> Option<General> {
    let own = m.precise.iter().filter(|p| p.part == pm.name).find_map(|p| if let What::General(g) = p.what { Some(g) } else { None });
    own.or_else(|| matches!(crate::material::of(pm)?.made, Made::Machined | Made::Sheet | Made::Cut).then_some(General::Medium))
}
