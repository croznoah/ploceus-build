//! The flat pattern of a part out of sheet: its outline and holes laid flat, with a line where each
//! bend goes. Read off the finished part, so it is what has to be cut for the part to come out as
//! drawn, however its bends were written.
//!
//! One side of the sheet is followed from flat to bend to flat. Flats keep their shape; a bend
//! unrolls to the length of the layer in it that neither stretches nor shortens, `angle · (r + K·t)`
//! ([`neutral`]).

use super::shape::{Round, Shape};
use super::{flat, mm};
use crate::material::Material;
use ploceus_geom::math::Math;
use ploceus_geom::{Curve, Frame, Surface, Vec2, Vec3, v2};
use ploceus_kernel::topo::CoedgeId;
use ploceus_kernel::{EdgeId, FaceId};
use std::collections::{BTreeMap, VecDeque};
use std::f64::consts::{PI, TAU};

/// A closed line to cut along: a circle, or points with the bulge of the line from each to the next
/// (`tan` of a quarter of its angle, positive to the left; 0 is straight), as DXF has it.
#[derive(Clone, Debug, PartialEq)]
pub enum Cut {
    Circle { at: Vec2, r: f64 },
    Path(Vec<(Vec2, f64)>),
}

/// Where the sheet is bent: the middle of the bend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fold {
    pub from: Vec2,
    pub to: Vec2,
    /// Degrees it turns through, and the radius inside it.
    pub angle: f64,
    pub r: f64,
    /// Towards whoever looks at the pattern.
    pub up: bool,
    /// How much of the sheet goes into it, and the share of the thickness where its length is kept.
    pub length: f64,
    pub k: f64,
}

/// A part laid flat, its lower left corner at the origin.
#[derive(Clone, Debug, PartialEq)]
pub struct Flat {
    pub t: f64,
    pub size: Vec2,
    /// The outline first, then what is cut out of it.
    pub cuts: Vec<Cut>,
    pub folds: Vec<Fold>,
    /// What the cutter leaves for later: recesses, countersinks, threads.
    pub after: Vec<String>,
}

impl Flat {
    /// Turned to lie along its longest straight edge or another, whichever takes the smallest
    /// rectangle of sheet: a part that stands askew in the design is not cut from a bigger one.
    pub fn squared(mut self) -> Flat {
        let outline = self.cuts[0].points(0.05);
        let bounds = |a: f64| {
            outline.iter().map(|p| turned(*p, a)).fold((v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
                (v2(lo.x.min(p.x), lo.y.min(p.y)), v2(hi.x.max(p.x), hi.y.max(p.y)))
            })
        };
        let takes = |a: f64| {
            let (lo, hi) = bounds(a);
            (hi.x - lo.x) * (hi.y - lo.y)
        };
        let Cut::Path(p) = &self.cuts[0] else { return self };
        let mut best = (takes(0.0) * 0.98, 0.0);
        for (i, (a, bulge)) in p.iter().enumerate() {
            let e = p[(i + 1) % p.len()].0 - *a;
            if *bulge != 0.0 || e.length() < 0.05 * self.size.x.max(self.size.y) {
                continue;
            }
            // (By as little as it takes: within 45° either way.)
            let quarter = std::f64::consts::FRAC_PI_2;
            let way = e.y.datan2(e.x);
            let turn = (way / quarter).round() * quarter - way;
            if takes(turn) < best.0 - 1e-6 * best.0 {
                best = (takes(turn), turn);
            }
        }
        let a = best.1;
        if a == 0.0 {
            return self;
        }
        let (lo, hi) = bounds(a);
        let to = |p: Vec2| turned(p, a) - lo;
        for c in &mut self.cuts {
            match c {
                Cut::Circle { at, .. } => *at = to(*at),
                Cut::Path(p) => p.iter_mut().for_each(|x| x.0 = to(x.0)),
            }
        }
        for f in &mut self.folds {
            (f.from, f.to) = (to(f.from), to(f.to));
        }
        self.size = hi - lo;
        self
    }
}

impl Cut {
    /// As points no further than `tol` from it, closed (the first is not repeated).
    pub fn points(&self, tol: f64) -> Vec<Vec2> {
        match self {
            Cut::Circle { at, r } => {
                let n = steps(*r, TAU, tol);
                (0..n).map(|k| *at + turned(v2(*r, 0.0), TAU * k as f64 / n as f64)).collect()
            }
            Cut::Path(p) => {
                let mut out = Vec::new();
                for (i, &(a, bulge)) in p.iter().enumerate() {
                    let b = p[(i + 1) % p.len()].0;
                    out.push(a);
                    if bulge != 0.0 {
                        let (c, r, turn) = arc(a, b, bulge);
                        let n = steps(r, turn.abs(), tol);
                        out.extend((1..n).map(|k| c + turned(a - c, turn * k as f64 / n as f64)));
                    }
                }
                out
            }
        }
    }
    /// What it encloses: over 0 anticlockwise.
    fn area(&self) -> f64 {
        let p = self.points(0.01);
        0.5 * (0..p.len()).map(|i| cross(p[i], p[(i + 1) % p.len()])).sum::<f64>()
    }
    fn moved(&mut self, d: Vec2) {
        match self {
            Cut::Circle { at, .. } => *at = *at + d,
            Cut::Path(p) => p.iter_mut().for_each(|x| x.0 = x.0 + d),
        }
    }
}

fn cross(a: Vec2, b: Vec2) -> f64 {
    a.x * b.y - a.y * b.x
}

fn turned(v: Vec2, a: f64) -> Vec2 {
    let (s, c) = (a.dsin(), a.dcos());
    v2(v.x * c - v.y * s, v.x * s + v.y * c)
}

fn steps(r: f64, turn: f64, tol: f64) -> usize {
    ((turn / (2.0 * (1.0 - (tol / r.max(tol)).min(1.0)).dacos()).max(1e-3)).ceil() as usize).clamp(2, 720)
}

/// The centre, radius and turn (left over 0) of the arc from `a` to `b`.
pub fn arc(a: Vec2, b: Vec2, bulge: f64) -> (Vec2, f64, f64) {
    let d = b - a;
    let turn = 4.0 * bulge.datan();
    let mid = (a + b) * 0.5;
    // The centre is to the left of the chord for a left turn under half way round.
    let c = mid + v2(-d.y, d.x) * ((1.0 - bulge * bulge) / (4.0 * bulge));
    (c, (a - c).length(), turn)
}

/// Where the layer that keeps its length lies in a bend of inside radius `r`, as a share of the
/// thickness from the inside: what the material's own row says, else what a shop measures on its
/// press in tight bends (SendCutSend's table, r up to about 1.5 t) and DIN 6935 once that gives
/// more, in wide ones. (DIN alone comes out up to a quarter short in tight bends of aluminium.)
pub fn neutral(m: &Material, r: f64, t: f64) -> f64 {
    use crate::material::Class;
    m.neutral.unwrap_or_else(|| {
        let shop = match m.class {
            Class::Aluminium => 0.42,
            Class::Steel => 0.37,
            Class::Plastic => 0.33,
            _ => 0.36,
        };
        (0.5 * (0.65 + 0.5 * (r / t).max(1e-3).dlog10())).clamp(shop, 0.5)
    })
}

/// Why a part has no flat pattern, and where, when it laps over itself.
#[derive(Debug)]
pub struct Stop {
    pub why: String,
    pub laps: Vec<Vec3>,
}

impl From<String> for Stop {
    fn from(why: String) -> Stop {
        Stop { why, laps: Vec::new() }
    }
}

impl From<&str> for Stop {
    fn from(why: &str) -> Stop {
        why.to_string().into()
    }
}

const CLOSED: &str = "it closes on itself: leave a gap where it is to be joined";

/// How points of a face go to the flat.
#[derive(Clone, Copy, Debug)]
enum Way {
    /// `at + u2 · (p − o)·u3 + v2 · (p − o)·v3`
    Plane { o: Vec3, u3: Vec3, v3: Vec3, at: Vec2, u2: Vec2, v2: Vec2 },
    /// Round `axis` through `c`, from `o` (on the bend) going `ahead`: `at` + the way ahead by the
    /// angle times `keeps`, and along the axis as it is.
    Round { c: Vec3, axis: Vec3, o: Vec3, ahead: Vec3, at: Vec2, a2: Vec2, ahead2: Vec2, keeps: f64 },
}

impl Way {
    fn turn(&self, p: Vec3) -> f64 {
        let Way::Round { c, axis, o, ahead, .. } = self else { return 0.0 };
        let radial = |q: Vec3| { let v = q - *c; v - *axis * v.dot(*axis) };
        let (e, v) = (radial(*o).normalized(), radial(p));
        let a = v.dot(*ahead).datan2(v.dot(e));
        if a < -1e-6 { a + TAU } else { a.max(0.0) }
    }
    fn to(&self, p: Vec3) -> Vec2 {
        match self {
            Way::Plane { o, u3, v3, at, u2, v2 } => *at + *u2 * (p - *o).dot(*u3) + *v2 * (p - *o).dot(*v3),
            Way::Round { axis, o, at, a2, ahead2, keeps, .. } => *at + *ahead2 * (self.turn(p) * keeps) + *a2 * (p - *o).dot(*axis),
        }
    }
    /// Which way is ahead at `p`, in the part, for a bend.
    fn ahead(&self, p: Vec3) -> Vec3 {
        let Way::Round { c, axis, o, ahead, .. } = self else { return Vec3::ZERO };
        let v = *o - *c;
        let e = (v - *axis * v.dot(*axis)).normalized();
        let a = self.turn(p);
        *ahead * a.dcos() - e * a.dsin()
    }
}

/// The part laid flat, or why it cannot be.
pub fn bent(s: &Shape, m: &Material, threads: &[(Vec3, Vec3, String)]) -> Result<Flat, Stop> {
    let (t, share) = flat::sheet(s).ok_or("it has no thickness")?;
    if share < 0.4 {
        return Err("it is not sheet: no one thickness runs through it".into());
    }
    if let Some(c) = flat::folds(s, t).first() {
        return Err(format!("the fold between {} is sharp: round it, {} mm inside and {} mm outside, and its length is known", super::cutter::names(s, c.faces.into_iter()), mm(t), mm(2.0 * t)).into());
    }
    let planes: Vec<(FaceId, Vec3, Vec3, f64)> = (0..s.b.faces.len())
        .map(|i| FaceId(i as u32))
        .filter(|f| matches!(s.b.surface_of(*f), Surface::Plane { .. }) && !s.skipped(*f))
        .filter_map(|f| {
            let e = &s.b.edges[s.b.edges_of_face(f).first()?.ix()];
            let p = e.curve.eval(e.t0);
            Some((f, p, s.normal(f, p), ploceus_kernel::mass::face_area(s.b, f)))
        })
        .collect();
    let first = planes.iter().max_by(|a, b| a.3.total_cmp(&b.3));
    // Rolled more than it is flat: unrolled from one of its straight ends.
    let round = s.rounds.iter().map(|r| (r, ploceus_kernel::mass::face_area(s.b, r.face))).max_by(|a, b| a.1.total_cmp(&b.1)).filter(|r| first.is_none_or(|f| r.1 > f.3));
    if let Some((r, _)) = round {
        let end = coedges(s, r.face).into_iter().find(|(_, e)| matches!(s.b.edges[e.ix()].curve, Curve::Line { .. }) && s.b.edge_faces(*e).iter().any(|g| *g != r.face && matches!(s.b.surface_of(*g), Surface::Plane { .. })));
        let Some((c, e)) = end else { return Err(CLOSED.into()) };
        let ed = &s.b.edges[e.ix()];
        let (p, run) = (ed.curve.eval(0.5 * (ed.t0 + ed.t1)), (ed.curve.eval(ed.t1) - ed.curve.eval(ed.t0)).normalized());
        // Into the face, which is on the left of its edges.
        let ahead = s.normal(r.face, p).cross(if s.b.coedges[c.ix()].forward { run } else { -run }).normalized();
        // (Not mirrored: along the axis, ahead and out of the face are right-handed.)
        let axis = if r.axis.cross(ahead).dot(s.normal(r.face, p)) < 0.0 { -r.axis } else { r.axis };
        let inside = if r.hollow { r.r } else { r.r - t };
        if inside < 0.0 {
            return Err(rounded(s, r.face).into());
        }
        let k = neutral(m, inside, t);
        let way = Way::Round { c: r.mid, axis, o: p, ahead, at: v2(0.0, 0.0), a2: v2(1.0, 0.0), ahead2: v2(0.0, 1.0), keeps: inside + k * t };
        let roll = fold(s, r.face, &way, inside, k, r.hollow, r.mid, axis);
        return lay(s, t, follow(s, m, t, r.face, way, vec![roll])?, threads);
    }
    let first = first.ok_or("it has no flat face to lay it down by")?;
    let from = |p: &(FaceId, Vec3, Vec3, f64)| {
        let f = Frame::from_normal(p.1, p.2);
        follow(s, m, t, p.0, Way::Plane { o: p.1, u3: f.x, v3: f.y, at: v2(0.0, 0.0), u2: v2(1.0, 0.0), v2: v2(0.0, 1.0) }, Vec::new())
    };
    let one = from(first);
    // Seen from the side most of its bends come towards, as a press brake's operator wants it.
    let down = one.as_ref().map_or(true, |w| 2 * w.folds.iter().filter(|f| f.up).count() < w.folds.len());
    let other = || planes.iter().filter(|p| p.2.dot(first.2) < -0.9999 && ((p.1 - first.1).dot(first.2) + t).abs() < 0.05 * t).max_by(|a, b| a.3.total_cmp(&b.3));
    let skin = match other().filter(|_| down).map(from) {
        Some(Ok(two)) => two,
        _ => one?,
    };
    lay(s, t, skin, threads)
}

/// Flat stock cut straight through, `t` thick along `a`.
pub fn cut(s: &Shape, a: Vec3, t: f64, threads: &[(Vec3, Vec3, String)]) -> Result<Flat, Stop> {
    let side = |n: Vec3| -> Result<Flat, Stop> {
        let far = s.spots.iter().map(|x| x.p.dot(n)).fold(f64::NEG_INFINITY, f64::max);
        let o = n * far;
        let f = Frame::from_normal(o, n);
        let way = Way::Plane { o, u3: f.x, v3: f.y, at: v2(0.0, 0.0), u2: v2(1.0, 0.0), v2: v2(0.0, 1.0) };
        let on = |f: FaceId| {
            let e = s.b.edges_of_face(f).first().map(|e| { let e = &s.b.edges[e.ix()]; e.curve.eval(e.t0) });
            matches!(s.b.surface_of(f), Surface::Plane { .. }) && e.is_some_and(|p| (p.dot(n) - far).abs() < 1e-4 && s.normal(f, p).dot(n) > 0.9999)
        };
        let ways = (0..s.b.faces.len()).map(|i| FaceId(i as u32)).filter(|f| on(*f)).map(|f| (f, way)).collect();
        lay(s, t, Skin { ways, folds: Vec::new() }, threads)
    };
    // The side with more of it: the other may be bevelled, or have the recesses in it.
    let solid = |f: &Flat| f.cuts.iter().map(|c| c.area()).sum::<f64>();
    match (side(a), side(-a)) {
        (Ok(p), Ok(q)) => Ok(if solid(&q) > solid(&p) + 1e-3 { q } else { p }),
        (Ok(p), _) | (_, Ok(p)) => Ok(p),
        (Err(e), _) => Err(e),
    }
}

/// One side of the sheet: how each of its faces goes to the flat, and its bends.
struct Skin {
    ways: BTreeMap<FaceId, Way>,
    folds: Vec<Fold>,
}

/// Follow the side of the sheet that `first` is on, from bend to bend.
/// (`folds`: that it starts in one.)
fn follow(s: &Shape, m: &Material, t: f64, first: FaceId, way: Way, mut folds: Vec<(Vec3, Vec3, Fold)>) -> Result<Skin, String> {
    let mut ways: BTreeMap<FaceId, Way> = BTreeMap::from([(first, way)]);
    let mut todo = VecDeque::from([first]);
    while let Some(f) = todo.pop_front() {
        let way = ways[&f];
        for (c, e) in coedges(s, f) {
            if !ploceus_kernel::edge_is_smooth(s.b, e) {
                continue;
            }
            let Some(g) = s.b.edge_faces(e).into_iter().find(|g| *g != f) else { continue };
            let ed = &s.b.edges[e.ix()];
            // The middle of the edge, and which way it goes on over it.
            let p = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
            let (a, b) = (ed.curve.eval(ed.t0), ed.curve.eval(ed.t1));
            let flat_edge = (b - a).length() > 1e-6 && matches!(ed.curve, Curve::Line { .. });
            let next = match (s.b.surface_of(f), s.b.surface_of(g)) {
                (Surface::Plane { .. }, Surface::Plane { .. }) => way,
                (from, Surface::Plane { .. } | Surface::Cylinder { .. }) if flat_edge => {
                    let run = (b - a).normalized();
                    let ahead = match from {
                        // Out of a flat: its loops go round it with the inside on the left.
                        Surface::Plane { .. } => { let d = if s.b.coedges[c.ix()].forward { run } else { -run }; d.cross(s.normal(f, p)).normalized() }
                        _ => way.ahead(p) * if way.turn(p) < 1e-4 { -1.0 } else { 1.0 },
                    };
                    let at = way.to(p);
                    let (a2, ahead2) = match way {
                        Way::Plane { u3, v3, u2, v2, .. } => (u2 * run.dot(u3) + v2 * run.dot(v3), u2 * ahead.dot(u3) + v2 * ahead.dot(v3)),
                        Way::Round { axis, a2, ahead2, .. } => (a2 * run.dot(axis).signum(), ahead2 * if way.turn(p) < 1e-4 { -1.0 } else { 1.0 }),
                    };
                    match s.b.surface_of(g) {
                        Surface::Cylinder { frame, radius } => {
                            let axis = frame.z.normalized();
                            if axis.cross(run).length() > 1e-4 {
                                return Err(rounded(s, g));
                            }
                            let axis = if axis.dot(run) < 0.0 { -axis } else { axis };
                            let hollow = { let v = p - frame.origin; (v - axis * v.dot(axis)).dot(s.normal(g, p)) < 0.0 };
                            let r = if hollow { *radius } else { *radius - t };
                            if r < -0.02 * t {
                                return Err(rounded(s, g));
                            }
                            let r = r.max(0.0);
                            let k = neutral(m, r, t);
                            let w = Way::Round { c: frame.origin, axis, o: p, ahead, at, a2, ahead2, keeps: r + k * t };
                            if !ways.contains_key(&g) {
                                folds.push(fold(s, g, &w, r, k, hollow, frame.origin, axis));
                            }
                            w
                        }
                        _ => Way::Plane { o: p, u3: run, v3: ahead, at, u2: a2, v2: ahead2 },
                    }
                }
                (_, Surface::Plane { .. } | Surface::Cylinder { .. }) => return Err(rounded(s, g)),
                _ => return Err(format!("`{}` curves two ways or tapers, so it does not lie flat", s.label(g))),
            };
            match ways.get(&g) {
                // Met again: it has to come to the same place.
                Some(had) => {
                    if had.to(a).distance(next.to(a)) > 0.02 || had.to(b).distance(next.to(b)) > 0.02 {
                        return Err(CLOSED.into());
                    }
                }
                None => {
                    ways.insert(g, next);
                    todo.push_back(g);
                }
            }
        }
    }
    // The halves of one bend are one.
    let mut out: Vec<(Vec3, Vec3, Fold)> = Vec::new();
    for (c, a, f) in folds {
        let same = |x: &(Vec3, Vec3, Fold)| { let v = x.0 - c; x.1.cross(a).length() < 1e-6 && (v - a * v.dot(a)).length() < 1e-4 && (x.2.r - f.r).abs() < 1e-4 };
        match out.iter_mut().find(|x| same(x) && beside(&x.2, &f)) {
            Some(x) => {
                // Its middle moves over by half of what is added.
                let g = x.2;
                let d = (g.to - g.from).normalized();
                let over = v2(-d.y, d.x) * (cross(d, f.from - g.from).signum() * 0.5 * f.length);
                x.2 = Fold { from: g.from + over, to: g.to + over, angle: g.angle + f.angle, length: g.length + f.length, ..g };
            }
            None => out.push((c, a, f)),
        }
    }
    Ok(Skin { ways, folds: out.into_iter().map(|(_, _, f)| f).collect() })
}

/// A bend with a hole or a notch in it is one stroke of the press all the same: its pieces are one
/// line, unless there is sheet between them that stays flat (tabs at either end of a tray).
fn strokes(folds: Vec<Fold>, cuts: &[Cut], t: f64) -> Vec<Fold> {
    let edges: Vec<Vec<Vec2>> = cuts.iter().map(|c| c.points(0.05)).collect();
    let sheet = |p: Vec2| {
        let over = |c: &Vec<Vec2>| (0..c.len()).filter(|&i| { let (a, b) = (c[i], c[(i + 1) % c.len()]); (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) }).count();
        edges.iter().map(over).sum::<usize>() % 2 == 1
    };
    let mut out: Vec<Fold> = Vec::new();
    for f in folds {
        let d = (f.to - f.from).normalized();
        let ends = |g: &Fold| { let (a, b) = (g.from.dot(d), g.to.dot(d)); (a.min(b), a.max(b)) };
        let (lo, hi) = ends(&f);
        let bare = |g: &Fold| {
            let (a, b) = ends(g);
            let (from, to) = if a > hi { (hi, a) } else { (b, lo) };
            let n = ((to - from) / (0.5 * t)).ceil().clamp(1.0, 2000.0) as usize;
            to - from < 0.02 || !(0..n).any(|k| sheet(f.from + d * (from + (to - from) * (k as f64 + 0.5) / n as f64 - f.from.dot(d))))
        };
        let same = |g: &Fold| g.up == f.up && (g.r - f.r).abs() < 1e-4 && (g.angle - f.angle).abs() < 0.01 && cross(d, g.from - f.from).abs() < 1e-3 && cross(d, g.to - f.from).abs() < 1e-3 && bare(g);
        match out.iter_mut().find(|g| same(g)) {
            Some(g) => {
                let ends = [g.from, g.to, f.from, f.to];
                let far = |a: &&Vec2, b: &&Vec2| a.dot(d).total_cmp(&b.dot(d));
                (g.from, g.to) = (*ends.iter().min_by(far).unwrap_or(&g.from), *ends.iter().max_by(far).unwrap_or(&g.to));
            }
            None => out.push(f),
        }
    }
    out
}

/// Two bends about one axis with nothing between them (not two tabs in a row along it).
fn beside(a: &Fold, b: &Fold) -> bool {
    let d = (a.to - a.from).normalized();
    let across = cross(d, b.from - a.from).abs();
    (across - 0.5 * (a.length + b.length)).abs() < 0.05
}

fn rounded(s: &Shape, f: FaceId) -> String {
    format!("`{}` rounds an edge of the sheet: sheet is cut square, so leave its edges sharp", s.label(f))
}

#[allow(clippy::too_many_arguments)]
fn fold(s: &Shape, g: FaceId, w: &Way, r: f64, k: f64, up: bool, c: Vec3, axis: Vec3) -> (Vec3, Vec3, Fold) {
    let Way::Round { o, at, a2, ahead2, keeps, .. } = *w else { unreachable!("a bend is round") };
    let (mut lo, mut hi, mut turn) = (f64::INFINITY, f64::NEG_INFINITY, 0.0f64);
    for e in s.b.edges_of_face(g) {
        let ed = &s.b.edges[e.ix()];
        for i in 0..=8 {
            let p = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * i as f64 / 8.0);
            let z = (p - o).dot(axis);
            (lo, hi, turn) = (lo.min(z), hi.max(z), turn.max(w.turn(p)));
        }
    }
    let mid = at + ahead2 * (0.5 * turn * keeps);
    (c, axis, Fold { from: mid + a2 * lo, to: mid + a2 * hi, angle: turn.to_degrees(), r, up, length: turn * keeps, k })
}

fn coedges(s: &Shape, f: FaceId) -> Vec<(CoedgeId, EdgeId)> {
    s.b.faces[f.ix()].loops.iter().flat_map(|l| s.b.loops[l.ix()].coedges.iter().map(|c| (*c, s.b.coedges[c.ix()].edge))).collect()
}

/// One stretch of the outline.
struct Piece {
    pts: Vec<(Vec2, f64)>,
    end: Vec2,
}

/// The edges of the skin in the flat, joined up.
fn lay(s: &Shape, t: f64, skin: Skin, threads: &[(Vec3, Vec3, String)]) -> Result<Flat, Stop> {
    let mut after: Vec<String> = Vec::new();
    let mut whole: Vec<Cut> = Vec::new();
    let mut open: Vec<Piece> = Vec::new();
    for (&f, way) in &skin.ways {
        for l in &s.b.faces[f.ix()].loops {
            let all = &s.b.loops[l.ix()].coedges;
            let on: Vec<CoedgeId> = all.iter().copied().filter(|c| s.b.edge_faces(s.b.coedges[c.ix()].edge).iter().all(|g| *g == f || !skin.ways.contains_key(g))).collect();
            // (A bend all in one face meets itself at a seam, which is not an edge of the sheet.)
            let on: Vec<CoedgeId> = on.into_iter().filter(|c| s.b.edge_faces(s.b.coedges[c.ix()].edge).iter().any(|g| *g != f)).collect();
            if on.is_empty() {
                continue;
            }
            if on.len() == all.len() && let Some(d) = blind(s, f, &on, t) {
                // Not through: a countersink over its hole, or something for later.
                match drilled(s, f, &on, way) {
                    Some((c, r)) => {
                        whole.push(Cut::Circle { at: c, r });
                        after.push(format!("countersink `{}`", s.label(beyond(s, f, on[0]))));
                    }
                    None => after.push(format!("`{}`, {} mm deep", s.label(beyond(s, f, on[0])), mm(d))),
                }
                continue;
            }
            for c in on {
                match piece(s, f, c, way) {
                    Ok(p) => open.push(p),
                    Err(c) => whole.push(c),
                }
            }
        }
    }
    whole.extend(join(open)?);
    for (o, a, name) in threads {
        // A tapped hole: cut to what the tap needs, its thread for later.
        let hit = skin.ways.iter().find_map(|(f, w)| {
            let p = match s.b.surface_of(*f) { Surface::Plane { frame } if frame.z.cross(*a).length() < 1e-3 => *o - *a * ((*o - frame.origin).dot(frame.z) / a.dot(frame.z)), _ => return None };
            Some(w.to(p))
        });
        if hit.is_some() {
            after.push(name.clone());
        }
    }
    after.sort();
    after.dedup();
    whole.sort_by(|a, b| b.area().total_cmp(&a.area()));
    let outer = whole.iter().filter(|c| matches!(c, Cut::Path(_)) && c.area() > 0.0).count() + whole.iter().filter(|c| matches!(c, Cut::Circle { .. })).count().min(usize::from(!whole.iter().any(|c| matches!(c, Cut::Path(_)) && c.area() > 0.0)));
    if outer == 0 {
        return Err("its outline does not close".into());
    }
    if outer > 1 {
        return Err("it lies flat in more than one piece: each is a part of its own".into());
    }
    // A round part: the outline is the largest circle, whatever is cut out of it.
    let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in whole[0].points(0.005) {
        lo = v2(lo.x.min(p.x), lo.y.min(p.y));
        hi = v2(hi.x.max(p.x), hi.y.max(p.y));
    }
    let (r, size) = (v2(-lo.x, -lo.y), hi - lo);
    whole.iter_mut().for_each(|c| c.moved(r));
    let folds = strokes(skin.folds.into_iter().map(|f| Fold { from: f.from + r, to: f.to + r, ..f }).collect(), &whole, t);
    let flat = Flat { t, size, cuts: whole, folds, after };
    if let Some(p) = laps(&flat) {
        // The faces that come together there, and where that is on the part.
        let p = p - r;
        let mut near: Vec<(f64, Vec3, String)> = skin.ways.iter().filter_map(|(f, w)| {
            let on = coedges(s, *f).into_iter().flat_map(|(_, e)| { let e = &s.b.edges[e.ix()]; (0..=64).map(|k| e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 64.0)) });
            let q = on.min_by(|a, b| w.to(*a).distance(p).total_cmp(&w.to(*b).distance(p)))?;
            Some((w.to(q).distance(p), q, s.label(*f)))
        }).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (one, other) = (near.first().cloned(), near.iter().find(|n| n.1.distance(near[0].1) > t).cloned());
        let at = |n: &(f64, Vec3, String)| format!("`{}` at ({}, {}, {})", n.2, mm(n.1.x), mm(n.1.y), mm(n.1.z));
        let laps: Vec<Vec3> = one.iter().chain(&other).map(|n| n.1).collect();
        let what = match (&one, &other) {
            (Some(a), Some(b)) => format!(": {} and {} would be cut from the same place", at(a), at(b)),
            _ => String::new(),
        };
        return Err(Stop { why: format!("it laps over itself laid flat{what}: cut one of them back or shorten its leg, or make it of two parts"), laps });
    }
    // All of the part has to be in it: its area times the thickness is the part's volume, but for
    // the recesses and a bend's middle layer being longer than the one that keeps its length.
    let area = flat.cuts[0].area().abs() - flat.cuts[1..].iter().map(|c| c.area().abs()).sum::<f64>();
    let more: f64 = flat.folds.iter().map(|f| f.angle.to_radians() * (0.5 - f.k) * t * f.from.distance(f.to)).sum();
    let volume = ploceus_kernel::mass_props(s.b).volume;
    // (More of the part than of the pattern: an ear put on across a bend, say, that no whole bend
    // leads to.)
    let missing = volume / t - (area + more);
    if missing * t > 0.006 * volume + 0.05 * t * t * t {
        if flat.folds.is_empty() {
            return Err("a flat pattern is cut straight through one thickness of sheet, and part of it is not: rounded or chamfered edges, engraving and recesses stop it (leave them out of the drawing for the cutter, with a param that turns them off, and do them after cutting)".into());
        }
        return Err(format!("{} mm² of it does not follow from the rest over a whole bend, so it would be missing from the pattern: keep what is added to the sheet clear of its bends", mm(missing.round())).into());
    }
    if ((area + more) * t - volume).abs() > 0.03 * volume + 0.02 * t * t * t && flat.after.is_empty() {
        return Err("not all of it lies on one sheet".into());
    }
    Ok(flat)
}

/// The face over the edge `c` from `f`.
fn beyond(s: &Shape, f: FaceId, c: CoedgeId) -> FaceId {
    s.b.edge_faces(s.b.coedges[c.ix()].edge).into_iter().find(|g| *g != f).unwrap_or(f)
}

/// How deep the sheet is cut just outside this loop, if not through.
fn blind(s: &Shape, f: FaceId, on: &[CoedgeId], t: f64) -> Option<f64> {
    let mut deep: f64 = 0.0;
    for c in on {
        let ce = &s.b.coedges[c.ix()];
        let ed = &s.b.edges[ce.edge.ix()];
        for x in [0.27, 0.5, 0.73] {
            let u = ed.t0 + (ed.t1 - ed.t0) * x;
            let p = ed.curve.eval(u);
            let d = (ed.curve.eval(u + 1e-4 * (ed.t1 - ed.t0)) - p).normalized() * if ce.forward { 1.0 } else { -1.0 };
            let n = s.normal(f, p);
            // Out over the edge, where there is no sheet.
            // (And a little further: the flats a round hole is probed on stand inside it.)
            for out in [(0.01 * t).min(0.02), 0.15] {
                let q = p + d.cross(n).normalized() * out + n * 1e-3;
                match s.far(q, -n) {
                    Some(d) if d < 0.98 * t => deep = deep.max(d),
                    _ => return None,
                }
            }
        }
    }
    (deep > 0.0).then_some(deep)
}

/// The hole through the middle of a round loop: where it is in the flat, and its radius.
fn drilled(s: &Shape, f: FaceId, on: &[CoedgeId], way: &Way) -> Option<(Vec2, f64)> {
    let Curve::Circle { frame, .. } = &s.b.edges[s.b.coedges[on[0].ix()].edge.ix()].curve else { return None };
    let n = s.normal(f, frame.origin);
    let on_axis = |p: Vec3| { let v = p - frame.origin; (v - n * v.dot(n)).length() < 1e-3 };
    let bores = s.holes().filter(|h: &&Round| h.axis.cross(n).length() < 1e-4 && on_axis(h.mid)).map(|h| h.r);
    // (A countersink all the way through has no bore: the small end of it.)
    let cone = beyond(s, f, on[0]);
    let ends = s.b.edges_of_face(cone).into_iter().filter_map(|e| match &s.b.edges[e.ix()].curve {
        Curve::Circle { frame: c, radius } if matches!(s.b.surface_of(cone), Surface::Cone { .. }) && on_axis(c.origin) => Some(*radius),
        _ => None,
    });
    let r = bores.chain(ends).min_by(f64::total_cmp)?;
    // (Through: nothing below its middle.)
    s.far(frame.origin + n * 1e-3, -n).is_none().then(|| (way.to(frame.origin), r))
}

/// An edge of the skin in the flat, the sheet on its left; a whole circle is a cut of its own.
fn piece(s: &Shape, f: FaceId, c: CoedgeId, way: &Way) -> Result<Piece, Cut> {
    let ce = &s.b.coedges[c.ix()];
    let ed = &s.b.edges[ce.edge.ix()];
    let (t0, t1) = if ce.forward { (ed.t0, ed.t1) } else { (ed.t1, ed.t0) };
    let at = |x: f64| way.to(ed.curve.eval(t0 + (t1 - t0) * x));
    let (a, b) = (at(0.0), at(1.0));
    match (&ed.curve, way) {
        (Curve::Line { .. }, Way::Plane { .. }) => Ok(Piece { pts: vec![(a, 0.0)], end: b }),
        (Curve::Circle { frame, radius }, Way::Plane { .. }) => {
            let turn = (t1 - t0) * s.normal(f, frame.origin).dot(frame.z).signum();
            if turn.abs() > TAU - 1e-6 {
                return Err(Cut::Circle { at: way.to(frame.origin), r: *radius });
            }
            // (Over half way round, an arc's bulge grows without end: in two.)
            if turn.abs() > PI {
                let bulge = (turn / 8.0).dtan();
                return Ok(Piece { pts: vec![(a, bulge), (at(0.5), bulge)], end: b });
            }
            Ok(Piece { pts: vec![(a, (turn / 4.0).dtan())], end: b })
        }
        _ => {
            // On a bend, or a free curve: points close enough together, and fewer where it is straight.
            let mut pts: Vec<Vec2> = (0..=64).map(|k| at(k as f64 / 64.0)).collect();
            thin_out(&mut pts, 0.002);
            pts.pop();
            Ok(Piece { pts: pts.into_iter().map(|p| (p, 0.0)).collect(), end: b })
        }
    }
}

/// Drop points nearer than `tol` to the line through those kept (Douglas and Peucker).
fn thin_out(p: &mut Vec<Vec2>, tol: f64) {
    fn keep(p: &[Vec2], a: usize, b: usize, tol: f64, on: &mut [bool]) {
        let d = p[b] - p[a];
        let len = d.length();
        let off = |q: Vec2| if len < 1e-9 { q.distance(p[a]) } else { (cross(d, q - p[a]) / len).abs() };
        let Some(k) = (a + 1..b).max_by(|x, y| off(p[*x]).total_cmp(&off(p[*y]))).filter(|k| off(p[*k]) > tol) else { return };
        on[k] = true;
        keep(p, a, k, tol, on);
        keep(p, k, b, tol, on);
    }
    let n = p.len();
    if n < 3 {
        return;
    }
    let mut on = vec![false; n];
    (on[0], on[n - 1]) = (true, true);
    // (In two halves: a closed curve starts where it ends.)
    on[n / 2] = p[0].distance(p[n - 1]) < tol;
    if on[n / 2] {
        keep(p, 0, n / 2, tol, &mut on);
        keep(p, n / 2, n - 1, tol, &mut on);
    } else {
        keep(p, 0, n - 1, tol, &mut on);
    }
    let mut i = 0;
    p.retain(|_| { i += 1; on[i - 1] });
}

/// Pieces end to end, as closed lines.
fn join(mut open: Vec<Piece>) -> Result<Vec<Cut>, String> {
    const NEAR: f64 = 0.02;
    let mut out = Vec::new();
    while let Some(mut p) = open.pop() {
        loop {
            if p.end.distance(p.pts[0].0) < NEAR {
                break;
            }
            let next = open.iter().enumerate().map(|(i, q)| (q.pts[0].0.distance(p.end), i)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 < NEAR);
            let Some((_, i)) = next else { return Err("its outline does not close".into()) };
            let q = open.swap_remove(i);
            p.pts.extend(q.pts);
            p.end = q.end;
        }
        out.push(tidy(p.pts));
    }
    Ok(out)
}

/// Straight runs in one line, and a circle that came in pieces as a circle.
fn tidy(mut p: Vec<(Vec2, f64)>) -> Cut {
    if p.len() > 1 && p.iter().all(|x| x.1 != 0.0) {
        let arcs: Vec<_> = (0..p.len()).map(|i| arc(p[i].0, p[(i + 1) % p.len()].0, p[i].1)).collect();
        if arcs.iter().all(|a| a.0.distance(arcs[0].0) < 1e-4 && (a.1 - arcs[0].1).abs() < 1e-4) && (arcs.iter().map(|a| a.2).sum::<f64>().abs() - TAU).abs() < 1e-3 {
            return Cut::Circle { at: arcs[0].0, r: arcs[0].1 };
        }
    }
    let mut i = 0;
    while p.len() > 3 && i < p.len() {
        let n = p.len();
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let (d, e) = (b.0 - a.0, c.0 - b.0);
        if a.1 == 0.0 && b.1 == 0.0 && cross(d, e).abs() < 1e-6 * (d.length() * e.length()).max(1e-6) && d.dot(e) >= 0.0 {
            p.remove(i);
        } else {
            i += 1;
        }
    }
    Cut::Path(p)
}

/// Whether any two of its lines cross.
/// Where its lines cross, if they do.
fn laps(f: &Flat) -> Option<Vec2> {
    let segs: Vec<(usize, usize, usize, Vec2, Vec2)> = f.cuts.iter().enumerate().flat_map(|(k, c)| {
        let p = c.points(0.1);
        let n = p.len();
        (0..n).map(move |i| (k, i, n, p[i], p[(i + 1) % n])).collect::<Vec<_>>()
    }).collect();
    let mut by_x: Vec<usize> = (0..segs.len()).collect();
    let left = |i: usize| segs[i].3.x.min(segs[i].4.x);
    let right = |i: usize| segs[i].3.x.max(segs[i].4.x);
    by_x.sort_by(|a, b| left(*a).total_cmp(&left(*b)));
    for (n, &i) in by_x.iter().enumerate() {
        for &j in &by_x[n + 1..] {
            if left(j) > right(i) {
                break;
            }
            let ((k, a, m, p, q), (l, b, _, u, v)) = (segs[i], segs[j]);
            if k == l && ((a + 1) % m == b || (b + 1) % m == a) {
                continue;
            }
            let side = |p: Vec2, q: Vec2, r: Vec2| cross(q - p, r - p) / q.distance(p).max(1e-9);
            let (x, y, z, w) = (side(p, q, u), side(p, q, v), side(u, v, p), side(u, v, q));
            // (Touching, as at a slit's end, is not crossing.)
            if x * y < 0.0 && z * w < 0.0 && x.abs().min(y.abs()) > 1e-3 && z.abs().min(w.abs()) > 1e-3 {
                return Some(p + (q - p) * (z / (z - w)));
            }
        }
    }
    None
}
