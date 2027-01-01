//! Everyday features (TODO 4.1–4.6): directions given as any vector or face normal, copies
//! that face outward, faces named after an outline's points, rows measured from a face, one
//! size law shared by several features, ribs and gussets placed between two faces, and holes
//! shaped to print sideways.
//!
//! The evaluator (`part.rs`, `expr.rs`) calls in here from small hooks; the geometry and the
//! rules live here.

use ploceus_geom::math::Math;
use crate::Fail;
use crate::expr::R;
use crate::value::Value;
use ploceus_geom::{Frame, Vec2, Vec3, v2};
use ploceus_kernel::{FacePlace, Profile, ProfileLoop, Seg};
use ploceus_lang::units::trim;
use ploceus_lang::{Diag, Span};
use std::f64::consts::{FRAC_PI_4, PI, SQRT_2};

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Fail {
    Fail::D(Diag::error(code, msg, span))
}

/// Values worked out where they are used.
#[derive(Clone, Debug)]
pub enum Extra {
    /// `posts.top + 3.5`: the plane of a face moved out of it by `offset` (into it, when
    /// negative).
    FaceOffset { face: Value, offset: f64 },
    /// `row(4, 20, from: posts.top + 3.5)`: a row whose first point lies `offset` out of a
    /// face's plane, running on away from it.
    RowFrom { n: usize, pitch: f64, face: Value, offset: f64, across: Vec<f64> },
    /// `row(4, 20, along: y)`: a row running that way (part coordinates) across the face it is on.
    RowAlong { n: usize, pitch: f64, dir: Vec3 },
    /// `grid(3, 2, 10, 10) + {x: 5}`, `grid(…, center: {x: 10})`: points moved by `by` (part
    /// coordinates), after their middle is put at the coordinates in `centre`.
    Moved { points: Value, by: Vec3, centre: Vec<(String, f64)> },
    /// `law(1, 4, along: x)`: a size that follows position, the same for every feature that
    /// uses it.
    Law(Law),
}

impl Extra {
    pub fn describe(&self) -> String {
        match self {
            Extra::FaceOffset { face, offset } => format!("an offset of {} mm from {}", trim(*offset), face.describe()),
            Extra::RowFrom { n, across, .. } if across.len() > 1 => format!("a grid of {} points measured from a face", n * across.len()),
            Extra::RowFrom { n, .. } => format!("a row of {n} points measured from a face"),
            Extra::RowAlong { n, .. } => format!("a row of {n} points"),
            Extra::Moved { points, .. } => format!("{} moved", points.describe()),
            Extra::Law(l) => format!("a size law ({}..{} along {})", trim(l.lo), trim(l.hi), l.dir_name),
        }
    }
}

/// A size from `lo` to `hi` along `dir`. With a `span` (positions along `dir`, as part
/// coordinates), `lo` is at the first and `hi` at the second; without, over the whole part's
/// extent along `dir` where it is used.
#[derive(Clone, Debug)]
pub struct Law {
    pub lo: f64,
    pub hi: f64,
    pub dir: Vec3,
    pub dir_name: String,
    pub span: Option<(f64, f64)>,
    /// Where a law over the part was found to run when it was used (for the digest).
    pub resolved: Option<(f64, f64)>,
}

impl Law {
    /// The kernel's size: fixed ends along the direction, whatever edges it rounds.
    /// `part` is the box a law over the part runs across: the part's first shape, so every
    /// feature of the part that uses the law gets the same span.
    pub(crate) fn size(&mut self, part: Option<(Vec3, Vec3)>, s: Span) -> R<ploceus_kernel::Size> {
        let (a, b) = match self.span {
            Some(x) => x,
            None => {
                let (lo, hi) = part.ok_or_else(|| err("E0655", "a size law over the part needs a part to measure", s))?;
                // The box's reach along the direction: the lowest and highest corner.
                let mut v: Vec<f64> = Vec::new();
                for i in 0..8 {
                    let p = Vec3 { x: if i & 1 == 0 { lo.x } else { hi.x }, y: if i & 2 == 0 { lo.y } else { hi.y }, z: if i & 4 == 0 { lo.z } else { hi.z } };
                    v.push(p.dot(self.dir));
                }
                (v.iter().cloned().fold(f64::INFINITY, f64::min), v.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
            }
        };
        if b - a < 1e-6 {
            return Err(Fail::D(
                Diag::error("E0655", format!("the size law runs from {} to {} along {}: no length to grow over", trim(a), trim(b), self.dir_name), s)
                    .fix("give `from:` and `to:` further apart (positions along the direction), or a direction the part spreads along"),
            ));
        }
        if self.span.is_none() {
            self.resolved = Some((a, b));
        }
        Ok(ploceus_kernel::Size::along_span(self.lo, self.hi, self.dir, a, b))
    }

    pub fn show(&self) -> String {
        match self.span {
            Some((a, b)) => format!("{}..{} along {} from {} to {}", trim(self.lo), trim(self.hi), self.dir_name, trim(a), trim(b)),
            None => match self.resolved {
                Some((a, b)) => format!("{}..{} along {} over the part's first shape, from {} to {}", trim(self.lo), trim(self.hi), self.dir_name, trim(rd(a)), trim(rd(b))),
                None => format!("{}..{} along {} over the part", trim(self.lo), trim(self.hi), self.dir_name),
            },
        }
    }
}

fn rd(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// A direction written as a value: an axis (`+x`), a vector (`[1, 1, 0]`, `{x: 1, z: 1}`), or
/// a point used as one. `None` if the value is none of these.
pub fn vector(v: &Value) -> Option<(Vec3, String)> {
    let num = |x: &Value| match x {
        Value::Num(n, _) => Some(*n),
        _ => None,
    };
    let (d, shown) = match v {
        Value::Dir(d) => {
            // `+x+y` is a corner direction: the sum of its axes.
            let mut out = Vec3::ZERO;
            let mut rest = d.as_str();
            while !rest.is_empty() {
                let sign = if rest.starts_with('-') { -1.0 } else { 1.0 };
                rest = rest.trim_start_matches(['+', '-']);
                let Some(c) = rest.chars().next() else { break };
                out = out + match c {
                    'x' => Vec3::X,
                    'y' => Vec3::Y,
                    _ => Vec3::Z,
                } * sign;
                rest = &rest[1..];
            }
            (out, d.clone())
        }
        Value::Point(p) => (*p, format!("[{}, {}, {}]", trim(p.x), trim(p.y), trim(p.z))),
        Value::List(xs) if xs.len() == 3 => {
            let (x, y, z) = (num(&xs[0])?, num(&xs[1])?, num(&xs[2])?);
            (Vec3 { x, y, z }, format!("[{}, {}, {}]", trim(x), trim(y), trim(z)))
        }
        Value::Record(fs) => {
            let mut p = Vec3::ZERO;
            for (k, x) in fs {
                let n = num(x)?;
                match k.as_str() {
                    "x" => p.x = n,
                    "y" => p.y = n,
                    "z" => p.z = n,
                    _ => return None,
                }
            }
            (p, format!("[{}, {}, {}]", trim(p.x), trim(p.y), trim(p.z)))
        }
        _ => return None,
    };
    Some((d, shown))
}

/// How an `along` clause points each copy.
#[derive(Clone, Debug)]
pub enum Along {
    /// The same direction for every copy.
    Fixed(Vec3),
    /// Each copy points away from (toward) the middle of all the copies: radial copies facing
    /// outward (inward).
    Radial { out: bool },
}

impl Along {
    /// The direction for each point.
    pub(crate) fn dirs(&self, pts: &[Vec3], s: Span) -> R<Vec<Vec3>> {
        match self {
            Along::Fixed(d) => Ok(vec![*d; pts.len()]),
            Along::Radial { out } => {
                let c = middle(pts);
                let mut v = Vec::new();
                for p in pts {
                    let d = *p - c;
                    if pts.len() < 2 || d.length() < 1e-9 {
                        return Err(Fail::D(
                            Diag::error("E0654", format!("`{}` points each copy away from the middle of all of them, but {}", if *out { "outward" } else { "inward" }, if pts.len() < 2 { "there is only one copy" } else { "a copy is at that middle" }), s)
                                .fix("place copies round a centre (`at circle(6, d: 40)`), or give one direction (`along +x`, `along [1, 1, 0]`)"),
                        ));
                    }
                    v.push(if *out { d.normalized() } else { -d.normalized() });
                }
                Ok(v)
            }
        }
    }
}

/// The middle of a set of points.
pub fn middle(pts: &[Vec3]) -> Vec3 {
    let mut c = Vec3::ZERO;
    for p in pts {
        c = c + *p;
    }
    c * (1.0 / pts.len().max(1) as f64)
}

/// `outward` / `inward` written as a clause's value.
pub fn radial_word(e: &ploceus_lang::ast::Expr) -> Option<bool> {
    match &e.kind {
        ploceus_lang::ast::ExprKind::Name(n) if n == "outward" => Some(true),
        ploceus_lang::ast::ExprKind::Name(n) if n == "inward" => Some(false),
        _ => None,
    }
}

/// A free feature's frame for an arbitrary direction. Axis directions keep the frames they
/// always had; any other level or slanted direction has its y as near up (+z) as it can be,
/// so an outline drawn from the side reads upright. A cutter (`z` against `dir`) has the x of
/// what is added there, so its y points down: its outline is turned over with the others'.
pub fn free_frame(origin: Vec3, z: Vec3, dir: Vec3) -> Frame {
    let axis = [dir.x, dir.y, dir.z].iter().filter(|c| c.abs() > 1e-12).count() == 1;
    if axis {
        let x_hint = if dir.x.abs() > 0.5 { Vec3::Y } else { Vec3::X };
        return Frame::new(origin, z, x_hint);
    }
    if dir.z.abs() > 1.0 - 1e-9 {
        return Frame::new(origin, z, Vec3::X);
    }
    // x level and square to the direction: then y = dir × x is as near +z as it can be.
    let x = Vec3::Z.cross(dir).normalized();
    Frame { origin, x, y: z.cross(x), z }
}

/// Turn each frame about its own axis so its x points away from (toward) the middle of all
/// the copies (`spin outward`): slots that run radially, keys that face out.
pub(crate) fn spin_radial(frames: &mut [Frame], out: bool, s: Span) -> R<()> {
    let pts: Vec<Vec3> = frames.iter().map(|f| f.origin).collect();
    let c = middle(&pts);
    for f in frames.iter_mut() {
        let d = f.origin - c;
        let d = d - f.z * d.dot(f.z);
        if frames_len_ok(&pts) && d.length() > 1e-9 {
            let x = if out { d.normalized() } else { -d.normalized() };
            *f = Frame { origin: f.origin, x, y: f.z.cross(x), z: f.z };
        } else {
            return Err(Fail::D(
                Diag::error("E0654", format!("`spin {}` turns each copy to face away from the middle of all of them, but {}", if out { "outward" } else { "inward" }, if frames_len_ok(&pts) { "a copy is at that middle" } else { "there is only one copy" }), s)
                    .fix("place copies round a centre (`at circle(6, d: 40)`), or give an angle (`spin 30`)"),
            ));
        }
    }
    Ok(())
}

fn frames_len_ok(pts: &[Vec3]) -> bool {
    pts.len() >= 2
}

// ---- holes that print sideways ----

/// The shape of a hole's cross-section, for printing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HoleForm {
    Round,
    /// A circle with a 45-degree point on the side that is up when printed: no overhang
    /// flatter than 45 degrees.
    Teardrop,
    /// A square on its corner: every side at 45 degrees.
    Diamond,
    /// A teardrop where the hole lies within 45 degrees of level as printed, round otherwise.
    Auto,
}

impl HoleForm {
    pub fn parse(w: &str) -> Option<HoleForm> {
        Some(match w {
            "round" => HoleForm::Round,
            "teardrop" => HoleForm::Teardrop,
            "diamond" => HoleForm::Diamond,
            "auto" => HoleForm::Auto,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            HoleForm::Round => "round",
            HoleForm::Teardrop => "teardrop",
            HoleForm::Diamond => "diamond",
            HoleForm::Auto => "auto",
        }
    }
}

/// Everyday shapes worked out from where they go.
#[derive(Clone, Debug)]
pub enum Spec {
    /// A plain hole of radius `r` whose section suits the way it is printed.
    PrintHole { r: f64, form: HoleForm },
    /// A triangular rib in the inside corner between two faces (`rib`, `gusset`).
    Gusset(Gusset),
    /// A round boss of diameter `d` standing on a face, its foot rounded by `root`.
    Boss { d: f64, root: f64 },
}

#[derive(Clone, Debug)]
pub struct Gusset {
    /// How far it reaches along the first face and up the second; worked out when not given.
    pub legs: Option<(f64, f64)>,
    /// Its thickness; worked out when not given.
    pub t: Option<f64>,
    /// A round where its sides meet the two faces (0: sharp).
    pub root: f64,
    /// How many, spread along the corner (when no `at` is given).
    pub n: Option<usize>,
    /// The word it was written with (`rib`, `gusset`).
    pub word: String,
}

/// The way up when `part` is printed: away from the side it lies on (`print: -y` lies on its
/// -y side, so +y is up), +z unless the printer block says otherwise.
pub fn print_up(part: &str) -> (Vec3, String) {
    // `print: auto` is picked after the build: the holes are shaped lying as modelled, and
    // the printing check says if the side it picks turns them (W0758).
    let side = match crate::printer::current().side_while_built(part) {
        "auto" => "-z".to_string(),
        s => s.to_string(),
    };
    let sign = if side.starts_with('-') { -1.0 } else { 1.0 };
    let axis = match side.trim_start_matches(['+', '-']) {
        "x" => Vec3::X,
        "y" => Vec3::Y,
        _ => Vec3::Z,
    };
    let up = axis * -sign;
    let name = format!("{}{}", if sign < 0.0 { "+" } else { "-" }, side.trim_start_matches(['+', '-']));
    (up, name)
}

/// What a print-safe hole became at one placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chosen {
    Round,
    Teardrop,
    Diamond,
    /// Asked for a teardrop or diamond, but the hole stands upright as printed: no side is up.
    UprightRound,
}

/// The section of a hole of radius `r` cut along `fr.z`, for a part printed with `up` up.
pub fn print_hole(r: f64, form: HoleForm, fr: &Frame, up: Vec3) -> (Profile, Chosen) {
    let proj = up - fr.z * up.dot(fr.z);
    // Within 45 degrees of level: its roof overhangs more than 45 degrees.
    let level = fr.z.dot(up).abs() < FRAC_PI_4.dsin() + 1e-9;
    let chosen = match form {
        HoleForm::Round => Chosen::Round,
        HoleForm::Auto if level => Chosen::Teardrop,
        HoleForm::Auto => Chosen::Round,
        _ if proj.length() < 1e-6 => Chosen::UprightRound,
        HoleForm::Teardrop => Chosen::Teardrop,
        HoleForm::Diamond => Chosen::Diamond,
    };
    let tip = if proj.length() < 1e-6 { v2(0.0, 1.0) } else { v2(proj.dot(fr.x), proj.dot(fr.y)).normalized() };
    let p = match chosen {
        Chosen::Round | Chosen::UprightRound => Profile::circle(r, "bore"),
        Chosen::Teardrop => teardrop(r, tip),
        Chosen::Diamond => diamond(r, tip),
    };
    (p, chosen)
}

/// A circle of radius `r` with a 90-degree point at `r √2` toward `tip`: the round part is
/// `bore`, the two flats to the point `roof`. Area (3π/4 + 1) r².
pub fn teardrop(r: f64, tip: Vec2) -> Profile {
    let th = tip.y.datan2(tip.x);
    let at = |a: f64| v2(a.dcos(), a.dsin()) * r;
    let (t1, t2) = (at(th + FRAC_PI_4), at(th - FRAC_PI_4));
    let apex = v2(th.dcos(), th.dsin()) * (r * SQRT_2);
    let segs = vec![
        Seg::Arc { c: v2(0.0, 0.0), r, a0: th + FRAC_PI_4, sweep: 1.5 * PI, role: "bore".into() },
        Seg::Line { a: t2, b: apex, role: "roof".into() },
        Seg::Line { a: apex, b: t1, role: "roof".into() },
    ];
    Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized()
}

/// A square on its corner holding a circle of radius `r`, one corner toward `tip`. Area 4 r².
pub fn diamond(r: f64, tip: Vec2) -> Profile {
    let th = tip.y.datan2(tip.x);
    let big = r * SQRT_2;
    let v: Vec<Vec2> = (0..4).map(|k| {
        let a = th + k as f64 * PI / 2.0;
        v2(a.dcos(), a.dsin()) * big
    }).collect();
    let segs = (0..4).map(|k| Seg::Line { a: v[k], b: v[(k + 1) % 4], role: "bore".into() }).collect();
    Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized()
}

// ---- ribs and gussets ----

/// Where the copies of a rib go and its section: frames whose z runs along the corner (the
/// rib is extruded `t` along it), and the triangle in their x, y.
pub struct GussetGeo {
    /// The corner's middle, with x along the corner (for reading `at` points).
    pub corner: Frame,
    pub profile: Profile,
    pub t: f64,
    pub legs: (f64, f64),
    /// The faces' normals (first face, second face) and the line they meet on (a point, the
    /// direction).
    pub line: (Vec3, Vec3),
    /// The corner's reach along its line, measured from `corner.origin`.
    pub reach: (f64, f64),
    /// The frame to extrude from for a rib centred `s` along the line from the corner's
    /// middle.
    base: Frame,
    /// Spanning a gap between two facing walls, rather than filling a corner.
    pub web: bool,
}

impl GussetGeo {
    pub fn frame_at(&self, s: f64) -> Frame {
        Frame { origin: self.base.origin + self.line.1 * s, ..self.base }
    }
    /// Positions along the corner for `n` ribs spread evenly.
    pub fn spread(&self, n: usize) -> Vec<f64> {
        let (a, b) = self.reach;
        let len = b - a;
        (0..n).map(|i| a + len * (i as f64 + 0.5) / n as f64).collect()
    }
}

/// A rib in the inside corner between flat faces `fa` (it stands on, written first) and `fb`.
/// `names` are the two faces as written (for messages).
pub(crate) fn gusset(g: &Gusset, fa: &FacePlace, fb: &FacePlace, names: (&str, &str), sturdy: f64, solid: &dyn Fn(Vec3) -> bool, part: Option<(Vec3, Vec3)>, s: Span) -> R<GussetGeo> {
    let (na, nb) = (fa.frame.z, fb.frame.z);
    let e = na.cross(nb);
    if e.length() < 1e-6 {
        // Two walls facing each other across a gap: a web spans it.
        if na.dot(nb) < 0.0 && (fb.frame.origin - fa.frame.origin).dot(na) > 1e-6 {
            return web(g, fa, fb, names, sturdy, part, s);
        }
        return Err(Fail::D(
            Diag::error("E0652", format!("`{}` and `{}` are parallel and do not face each other across a gap, so they make no corner for a {} to fill and no gap to span", names.0, names.1, g.word), s)
                .fix("name two faces that meet at an inside corner, like a floor and a wall standing on it (`between base.top and wall.side(-y)`), or two walls facing each other (`between left.side(+x) and right.side(-x)`) for a web across the gap"),
        ));
    }
    // The line the two planes meet on.
    let (da, db) = (na.dot(fa.frame.origin), nb.dot(fb.frame.origin));
    let p0 = (nb.cross(e) * da + e.cross(na) * db) * (1.0 / e.length_sq());
    let e = e.normalized();
    let ua = (nb - na * na.dot(nb)).normalized();
    let ub = (na - nb * na.dot(nb)).normalized();
    let corners = |f: &FacePlace| -> Vec<Vec3> {
        let (lo, hi) = (f.lo, f.hi);
        match &f.outline {
            Some(o) => o.iter().map(|q| f.frame.to_world(ploceus_geom::v3(q.x, q.y, 0.0))).collect(),
            None => [v2(lo.x, lo.y), v2(hi.x, lo.y), v2(hi.x, hi.y), v2(lo.x, hi.y)].iter().map(|q| f.frame.to_world(ploceus_geom::v3(q.x, q.y, 0.0))).collect(),
        }
    };
    let (ca, cb) = (corners(fa), corners(fb));
    let reach = |cs: &[Vec3], u: Vec3| cs.iter().map(|c| (*c - p0).dot(u)).fold(f64::NEG_INFINITY, f64::max);
    let near = |cs: &[Vec3], u: Vec3| cs.iter().map(|c| (*c - p0).dot(u)).fold(f64::INFINITY, f64::min);
    let (room_a, room_b) = (reach(&ca, ua), reach(&cb, ub));
    if room_a <= 1e-6 || room_b <= 1e-6 {
        return Err(Fail::D(
            Diag::error("E0652", format!("`{}` and `{}` meet at an outside corner (or not at all): there is no inside corner for a {} to fill", names.0, names.1, g.word), s)
                .fix("name the floor and the face of the wall that stands on it facing the floor's open side (a wall's `side(-y)` when the floor runs off toward -y)"),
        ));
    }
    // Each face must reach the line where they meet, or the rib stands in a gap. A rounded
    // inside corner stops them short with material between: the rib fills over the round.
    for (cs, u, n) in [(&ca, ua, names.0), (&cb, ub, names.1)] {
        let gap = near(cs, u);
        let rounded = gap < 0.5 * room_a.min(room_b) && solid(p0 + (ua + ub) * (0.25 * gap));
        if gap > 1e-3 && !rounded {
            return Err(Fail::D(
                Diag::error("E0652", format!("`{n}` stops {} mm short of the corner where the two faces' planes meet, so a {} there would not touch it", trim((gap * 100.0).round() / 100.0), g.word), s)
                    .fix("name two faces that meet along an edge: a floor and a wall standing on it"),
            ));
        }
    }
    // Along the corner: where both faces are.
    let span = |cs: &[Vec3]| {
        let v: Vec<f64> = cs.iter().map(|c| (*c - p0).dot(e)).collect();
        (v.iter().cloned().fold(f64::INFINITY, f64::min), v.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
    };
    let ((a0, a1), (b0, b1)) = (span(&ca), span(&cb));
    let (lo, hi) = (a0.max(b0), a1.min(b1));
    if hi - lo < 1e-3 {
        return Err(Fail::D(
            Diag::error("E0652", format!("`{}` and `{}` do not overlap along the corner, so they share no edge for a {} to stand on", names.0, names.1, g.word), s)
                .fix("name faces that meet along an edge"),
        ));
    }
    let (la, lb) = match g.legs {
        Some((la, lb)) => {
            for (l, room, n) in [(la, room_a, names.0), (lb, room_b, names.1)] {
                if l > room + 1e-6 {
                    return Err(Fail::D(
                        Diag::error("E0653", format!("the {} reaches {} mm along `{n}`, but that face runs only {} mm from the corner", g.word, trim(l), trim((room * 100.0).round() / 100.0)), s)
                            .fix(format!("give a size of {} or less, or leave the size out and the {} is sized to the faces", trim((room * 10.0).floor() / 10.0), g.word)),
                    ));
                }
            }
            (la, lb)
        }
        // Half the shorter face: stiff, and clear of whatever is at the faces' far edges.
        None => {
            let l = 0.5 * room_a.min(room_b);
            (l, l)
        }
    };
    let t = g.t.unwrap_or_else(|| (0.2 * la.min(lb)).clamp(sturdy.max(1.6), 4.0));
    if t >= hi - lo + 1e-9 {
        return Err(Fail::D(
            Diag::error("E0653", format!("the {} is {} mm thick, but the corner is only {} mm long", g.word, trim(t), trim(((hi - lo) * 100.0).round() / 100.0)), s)
                .fix("give a smaller `t:`"),
        ));
    }
    // The section in a frame square to the corner: x along the first face, y toward the
    // second; z runs along the corner, flipped if need be to keep the frame right-handed.
    let mut z = e;
    let mut y = z.cross(ua);
    if y.dot(ub) < 0.0 {
        z = -e;
        y = z.cross(ua);
    }
    let (cg, sg) = (ua.dot(ub), y.dot(ub));
    let tip_b = v2(lb * cg, lb * sg);
    let segs = vec![
        Seg::Line { a: v2(0.0, 0.0), b: v2(la, 0.0), role: "foot".into() },
        Seg::Line { a: v2(la, 0.0), b: tip_b, role: "slope".into() },
        Seg::Line { a: tip_b, b: v2(0.0, 0.0), role: "heel".into() },
    ];
    let profile = Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized();
    let mid = (lo + hi) / 2.0;
    let centre = p0 + e * mid;
    // Extruded `t` along z from half a thickness back.
    let base = Frame { origin: centre - z * (t / 2.0), x: ua, y, z };
    let corner = Frame { origin: centre, x: e, y: ua, z: e.cross(ua) };
    Ok(GussetGeo { corner, profile, t, legs: (la, lb), line: (p0, e), reach: (lo - mid + t / 2.0, hi - mid - t / 2.0), base, web: false })
}

/// A web across the gap between two parallel faces facing each other (`fa` faces `fb`): a
/// plate square to both, as tall as they overlap (or `size:`, from the bottom), `t` thick.
fn web(g: &Gusset, fa: &FacePlace, fb: &FacePlace, names: (&str, &str), sturdy: f64, part: Option<(Vec3, Vec3)>, s: Span) -> R<GussetGeo> {
    let na = fa.frame.z;
    let gap = (fb.frame.origin - fa.frame.origin).dot(na);
    // Its height runs up where the walls stand upright; between a floor and a ceiling, along
    // the faces' longer shared extent (found below).
    let up = Vec3::Z - na * na.dot(Vec3::Z);
    let corners = |f: &FacePlace| -> Vec<Vec3> { [v2(f.lo.x, f.lo.y), v2(f.hi.x, f.lo.y), v2(f.hi.x, f.hi.y), v2(f.lo.x, f.hi.y)].iter().map(|q| f.frame.to_world(ploceus_geom::v3(q.x, q.y, 0.0))).collect() };
    let (ca, cb) = (corners(fa), corners(fb));
    let range = |cs: &[Vec3], d: Vec3| {
        let v: Vec<f64> = cs.iter().map(|c| c.dot(d)).collect();
        (v.iter().cloned().fold(f64::INFINITY, f64::min), v.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
    };
    // A cut's walls reach a little past the face it was cut into: keep to the part.
    let boxed: Vec<Vec3> = part.map(|(lo, hi)| (0..8).map(|i| Vec3 { x: if i & 1 == 0 { lo.x } else { hi.x }, y: if i & 2 == 0 { lo.y } else { hi.y }, z: if i & 4 == 0 { lo.z } else { hi.z } }).collect()).unwrap_or_default();
    let shared = |d: Vec3| {
        let ((a0, a1), (b0, b1)) = (range(&ca, d), range(&cb, d));
        let (p0, p1) = if boxed.is_empty() { (f64::NEG_INFINITY, f64::INFINITY) } else { range(&boxed, d) };
        (a0.max(b0).max(p0), a1.min(b1).min(p1))
    };
    let v = if up.length() > 0.1 {
        up.normalized()
    } else {
        let (x, y) = ((Vec3::X - na * na.dot(Vec3::X)).normalized(), (Vec3::Y - na * na.dot(Vec3::Y)).normalized());
        let (lx, ly) = (shared(x), shared(y));
        if lx.1 - lx.0 >= ly.1 - ly.0 { x } else { y }
    };
    let u = na.cross(v);
    let ((v0, v1), (u0, u1)) = (shared(v), shared(u));
    if v1 - v0 < 1e-3 || u1 - u0 < 1e-3 {
        return Err(Fail::D(
            Diag::error("E0652", format!("`{}` and `{}` face each other but do not overlap, so a {} between them would hang off one", names.0, names.1, g.word), s)
                .fix("name two walls that stand opposite each other"),
        ));
    }
    let room = v1 - v0;
    let h = match g.legs {
        Some((x, _)) if x > room + 1e-6 => {
            return Err(Fail::D(
                Diag::error("E0653", format!("the {} is {} mm tall, but the two faces share only {} mm", g.word, trim(x), trim((room * 100.0).round() / 100.0)), s)
                    .fix(format!("give a size of {} or less, or leave it out for the full height", trim((room * 10.0).floor() / 10.0))),
            ));
        }
        Some((x, _)) => x,
        None => room,
    };
    let t = g.t.unwrap_or_else(|| (0.1 * gap.min(h)).clamp(sturdy.max(1.6), 4.0));
    if t >= u1 - u0 + 1e-9 {
        return Err(Fail::D(Diag::error("E0653", format!("the {} is {} mm thick, but the faces are only {} mm wide", g.word, trim(t), trim(((u1 - u0) * 100.0).round() / 100.0)), s).fix("give a smaller `t:`")));
    }
    // The section in the frame (x across the gap, y up the web), from the bottom of the shared
    // stretch; z through its thickness.
    let segs = vec![
        Seg::Line { a: v2(0.0, 0.0), b: v2(gap, 0.0), role: "foot".into() },
        Seg::Line { a: v2(gap, 0.0), b: v2(gap, h), role: "heel".into() },
        Seg::Line { a: v2(gap, h), b: v2(0.0, h), role: "crest".into() },
        Seg::Line { a: v2(0.0, h), b: v2(0.0, 0.0), role: "end".into() },
    ];
    let profile = Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized();
    let mid = (u0 + u1) / 2.0;
    // A point on face A at the bottom of the shared stretch, in the middle across.
    let a0 = fa.frame.origin;
    let p = a0 + v * (v0 - a0.dot(v)) + u * (mid - a0.dot(u));
    let base = Frame { origin: p - u * (t / 2.0), x: na, y: v, z: u };
    let corner = Frame { origin: p, x: u, y: na, z: v };
    Ok(GussetGeo { corner, profile, t, legs: (gap, h), line: (p, u), reach: (u0 - mid + t / 2.0, u1 - mid - t / 2.0), base, web: true })
}

/// A rib's draft, from the tangent `taper` asked for: the taper it is built with (`None` for
/// none), the digest's words, and a warning when its tip comes out thinner than `wall`. `auto`
/// eases off to the steepest draft that keeps the tip `wall` thick; an angle that leaves no
/// tip at all is refused, with the steepest that builds as its fix.
#[allow(clippy::type_complexity)]
pub(crate) fn rib_draft(g: &GussetGeo, taper: f64, auto: bool, wall: f64, name: &str, part: &str, s: Span) -> R<(Option<f64>, (String, Option<Diag>))> {
    let top = g.profile.outer.segs.iter().map(|x| x.start().y).fold(0.0, f64::max);
    let root = if g.web { "bottom" } else { "floor" };
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    let deg = |t: f64| (t.datan().to_degrees() * 100.0).round() / 100.0;
    // The steepest draft, to 0.1 degree, that leaves a tip `w` thick.
    let most = |w: f64| ((((g.t - w) / (2.0 * top)).max(0.0)).datan().to_degrees() * 10.0).floor() / 10.0;
    let tip = |t: f64| g.t - 2.0 * top * t;
    let say = |t: f64, why: &str| format!(", draft {}°{why}: {} mm at the {root}, {} mm at the tip", trim(deg(t)), trim(r2(g.t)), trim(r2(tip(t))));
    if tip(taper) >= wall - 1e-9 {
        return Ok((Some(taper), (say(taper, ""), None)));
    }
    if auto {
        let m = most(wall);
        if m <= 0.0 {
            return Ok((None, (format!(", no draft: at {} mm thick any draft leaves the tip under the {} mm minimum wall", trim(r2(g.t)), trim(wall)), None)));
        }
        let t = m.to_radians().dtan();
        return Ok((Some(t), (say(t, &format!(" (eased from {}° to keep the tip {} mm thick)", trim(deg(taper)), trim(wall))), None)));
    }
    if tip(taper) <= 0.05 * g.t {
        let m = if most(wall) > 0.0 { most(wall) } else { most(0.1 * g.t) };
        return Err(Fail::D(
            Diag::error("E0657", format!("a {}° draft thins the {} mm rib to nothing {} mm above its {root}: its sides meet before its tip", trim(deg(taper)), trim(r2(g.t)), trim(r2(g.t / (2.0 * taper)))), s)
                .path(format!("{part}.{name}"))
                .fix(format!("`draft {}` (the steepest that leaves the tip printable), `draft auto`, or a thicker `t:`", trim(m))),
        ));
    }
    let warn = Diag::warning("W0653", format!("`{name}`'s {}° draft leaves its tip {} mm thick, under the {} mm minimum wall: it prints ragged or not at all", trim(deg(taper)), trim(r2(tip(taper))), trim(wall)), s)
        .path(format!("{part}.{name}"))
        .fix(format!("`draft {}` (the steepest that keeps the tip {} mm thick), or a thicker `t:` (at least {} mm)", trim(most(wall)), trim(wall), trim(((wall + 2.0 * top * taper) * 10.0).ceil() / 10.0)));
    Ok((Some(taper), (say(taper, ""), Some(warn))))
}

/// Name a rib's flat sides (the extrusion's ends) by the world direction they face when that
/// is a main axis, else `side(1)` and `side(2)`.
pub fn name_gusset_sides(tool: &mut ploceus_kernel::Body) {
    name_sides(tool, None)
}

/// As `name_gusset_sides`, for a rib extruded along `z`: its ends are named by the way they
/// face before any draft leans them (`side(+y)` stays `side(+y)` with `draft`).
pub fn name_gusset_sides_along(tool: &mut ploceus_kernel::Body, z: Vec3) {
    name_sides(tool, Some(z))
}

fn name_sides(tool: &mut ploceus_kernel::Body, z: Option<Vec3>) {
    let axes = [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")];
    for i in 0..tool.faces.len() {
        let role = tool.faces[i].tag.role.clone();
        let k = match role.as_str() {
            "top" => 2,
            "bottom" => 1,
            _ => continue,
        };
        let ploceus_geom::Surface::Plane { frame } = *tool.surface_of(ploceus_kernel::FaceId(i as u32)) else { continue };
        let n = if tool.faces[i].sense { frame.z } else { -frame.z };
        let n = match z {
            Some(z) => if n.dot(z) > 0.0 { z } else { -z },
            None => n,
        };
        tool.faces[i].tag.role = match axes.iter().find(|(a, _)| n.dot(*a).abs() > 1.0 - 1e-9) {
            Some((a, name)) => format!("side({}{name})", if n.dot(*a) > 0.0 { "+" } else { "-" }),
            None => format!("side({k})"),
        };
    }
}

// ---- named points in outlines ----

/// The name a polygon point carries, if any: written `name: [x, y]` in `polygon(…)`, or a
/// sketch point's name. Stored as a trailing text item of the point's list.
pub fn point_name(v: &Value) -> (Value, Option<String>) {
    match v {
        Value::List(xs) if matches!(xs.last(), Some(Value::Str(_))) => {
            let Some(Value::Str(n)) = xs.last() else { unreachable!() };
            (Value::List(xs[..xs.len() - 1].to_vec()), Some(n.clone()))
        }
        _ => (v.clone(), None),
    }
}

/// Separator between a profile segment's own role and the name its starting point was given:
/// `side(3)\u{1f}toe`. `split_named_roles` turns it into the role and an alias once the
/// solid is built.
pub const NAME_SEP: char = '\u{1f}';

/// Give named outline sides their names: a face whose role carries a point's name
/// (`side(3)` + `toe`) keeps its numbered role and also answers to `side(toe)` (and a rounded
/// corner to `round(toe)`).
pub fn split_named_roles(tool: &mut ploceus_kernel::Body) {
    for f in tool.faces.iter_mut() {
        if let Some((role, names)) = f.tag.role.clone().split_once(NAME_SEP) {
            let kind = role.split('(').next().unwrap_or("side");
            f.tag.role = role.to_string();
            for name in names.split(NAME_SEP) {
                let alias = ploceus_kernel::Tag { role: format!("{kind}({name})"), ..f.tag.clone() };
                f.merged.push(alias);
            }
        }
        // (A revolve's flat end is its `top`, and its side by number and name as well.)
        for k in 0..f.merged.len() {
            if let Some((role, names)) = f.merged[k].role.clone().split_once(NAME_SEP) {
                let kind = role.split('(').next().unwrap_or("side");
                f.merged[k].role = role.to_string();
                for name in names.split(NAME_SEP) {
                    let alias = ploceus_kernel::Tag { role: format!("{kind}({name})"), ..f.merged[k].clone() };
                    f.merged.push(alias);
                }
            }
        }
    }
}

/// A cut loft or sweep has a `bottom` and a `top`, as it was drawn. The one that ends in the
/// part is also its `floor`, and the other its `opening`, as of every other cut.
pub fn name_closed_end(tool: &mut ploceus_kernel::Body, part: &ploceus_kernel::Body) {
    let ends: Vec<(usize, bool)> = (0..tool.faces.len())
        .filter(|&i| matches!(tool.faces[i].tag.role.as_str(), "top" | "bottom"))
        .filter_map(|i| {
            let ploceus_geom::Surface::Plane { frame } = *tool.surface_of(ploceus_kernel::FaceId(i as u32)) else { return None };
            let n = if tool.faces[i].sense { frame.z } else { -frame.z };
            let at = ploceus_kernel::face_area_centroid(tool, ploceus_kernel::FaceId(i as u32)).1;
            Some((i, crate::inside_body(part, at + n * 0.02)))
        })
        .collect();
    // Right through, or shut in for now (a later cut opens it): by the way it was drawn, as a
    // straight cut placed by coordinates is.
    let told = ends.iter().filter(|e| e.1).count() == 1;
    for (i, closed) in ends {
        let closed = if told { closed } else { tool.faces[i].tag.role == "bottom" };
        let role = if closed { "floor" } else { "opening" };
        let t = ploceus_kernel::Tag { role: role.into(), ..tool.faces[i].tag.clone() };
        tool.faces[i].merged.push(t);
    }
}

/// The two flats of a hexagon that face y are named by that; they go by their numbers too, as
/// the other four do.
pub fn number_hex_flats(tool: &mut ploceus_kernel::Body) {
    let has = |r: &str| tool.faces.iter().any(|f| f.tag.role == r);
    if !["side(1)", "side(3)", "side(4)", "side(6)", "side(+y)", "side(-y)"].iter().all(|r| has(r)) || has("side(2)") || has("side(5)") {
        return;
    }
    for f in tool.faces.iter_mut() {
        let k = match f.tag.role.as_str() {
            "side(+y)" => 2,
            "side(-y)" => 5,
            _ => continue,
        };
        f.merged.push(ploceus_kernel::Tag { role: format!("side({k})"), ..f.tag.clone() });
    }
}

/// Mark the segments of a polygon profile with their points' names: the side from a named
/// point and the round at a named corner.
/// The pieces an `arc(…)` in an outline was made of, one arc again. It counts as one point: from
/// it on, sides and rounds are numbered by it. `bows`: from which point to which, and the item.
pub fn joined_arcs(segs: Vec<Seg>, bows: &[(usize, usize, usize)]) -> Vec<Seg> {
    let item = |k: usize| {
        // (Every other item is one point.)
        let before: usize = bows.iter().filter(|b| b.1 < k).map(|b| b.1 - b.0 - 1).sum();
        bows.iter().find(|b| (b.0 + 1..=b.1).contains(&k)).map_or(k - before, |b| b.0 + 1 - before)
    };
    let mut out: Vec<Seg> = Vec::with_capacity(segs.len());
    for mut s in segs {
        let role = match &mut s {
            Seg::Line { role, .. } | Seg::Arc { role, .. } | Seg::Spline { role, .. } => role,
        };
        if let Some((word, k)) = role.strip_suffix(')').and_then(|r| r.split_once('(')).and_then(|(w, k)| Some((w.to_string(), k.parse::<usize>().ok()?))) {
            *role = format!("{word}({})", item(k));
        }
        if let (Some(Seg::Arc { c: c0, r: r0, sweep: s0, role: n0, .. }), Seg::Arc { c, r, sweep, role, .. }) = (out.last_mut(), &s)
            && n0 == role
            && c0.distance(*c) < 1e-6
            && (*r0 - r).abs() < 1e-9
            && *s0 * sweep > 0.0
        {
            *s0 += sweep;
            continue;
        }
        out.push(s);
    }
    // (The outline may begin in the middle of one.)
    if out.len() > 2
        && let (Some(Seg::Arc { c: c1, r: r1, a0, sweep: s1, role: n1 }), Some(Seg::Arc { c, r, sweep, role, .. })) = (out.last().cloned(), out.first_mut())
        && n1 == *role
        && c1.distance(*c) < 1e-6
        && (r1 - *r).abs() < 1e-9
        && s1 * *sweep > 0.0
    {
        out[0] = Seg::Arc { c: c1, r: r1, a0, sweep: s1 + *sweep, role: n1 };
        out.pop();
    }
    out
}

pub fn name_segments(p: &mut Profile, names: &[(usize, String)]) {
    if names.is_empty() {
        return;
    }
    let mark = |seg: &mut Seg| {
        let role = match seg {
            Seg::Line { role, .. } | Seg::Arc { role, .. } | Seg::Spline { role, .. } => role,
        };
        let Some(k) = role.strip_prefix("side(").or_else(|| role.strip_prefix("round(")).and_then(|r| r.strip_suffix(')')).and_then(|r| r.parse::<usize>().ok()) else { return };
        for (_, n) in names.iter().filter(|(i, _)| *i == k) {
            role.push(NAME_SEP);
            role.push_str(n);
        }
    };
    for s in p.outer.segs.iter_mut() {
        mark(s);
    }
}

/// A point name must read as a face name: letters, digits and `_`, starting with a letter,
/// and not a direction or number.
pub fn valid_point_name(n: &str) -> bool {
    n.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !matches!(n, "x" | "y" | "z" | "h" | "depth" | "r")
}

// ---- rows measured from a face ----

/// Points of `row(n, pitch, from: face + offset)` on a placement face with frame `on`: the row
/// runs across the placement face away from the `from` face's plane (the way the offset
/// goes: out of the face for a positive offset, into it for a negative or zero one), centred
/// across, its first point `offset` from that plane.
pub(crate) fn row_from(n: usize, pitch: f64, from: &FacePlace, offset: f64, across: &[f64], on: &Frame, s: Span) -> R<Vec<Vec3>> {
    let nf = from.frame.z;
    let d = nf - on.z * nf.dot(on.z);
    if d.length() < 1e-6 {
        return Err(Fail::D(
            Diag::error("E0656", "the face a row is measured `from` lies parallel to the face the row is on, so it gives no direction to measure along", s)
                .fix("measure from a face square to the one the feature goes on (a side wall, the top of a post beside it), or give the points with `at {…}`"),
        ));
    }
    let dir = d.normalized() * if offset > 0.0 { 1.0 } else { -1.0 };
    // The row's line through the placement point; where on it the plane is `offset` away.
    let o = on.origin;
    let den = nf.dot(dir);
    let t0 = (offset - nf.dot(o - from.frame.origin)) / den;
    // A grid: rows side by side across the way it runs, centred on the placement point.
    let side = on.z.cross(dir);
    let across: &[f64] = if across.is_empty() { &[0.0] } else { across };
    Ok(across.iter().flat_map(|a| (0..n).map(move |i| o + dir * (t0 + i as f64 * pitch) + side * *a)).collect())
}
