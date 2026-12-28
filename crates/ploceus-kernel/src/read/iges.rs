//! IGES (`.igs`, `.iges`): solids where the file has them, else its trimmed surfaces, sewn
//! together where they share edges.

use super::Piece;
use super::geo::{Cv, Face, Run, Sewn, Sf, chains};
use super::p21::P21;
use crate::{FaultKind, KernelError};
use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3, v3};
use std::collections::HashMap;
use std::f64::consts::TAU;

type R<T> = Result<T, KernelError>;

/// Edges and corners of neighbouring faces this close (mm) are one.
const SEW: f64 = 5e-3;

fn bad<T>(m: impl Into<String>) -> R<T> {
    Err(KernelError::new(m).kind(FaultKind::Unreadable))
}

#[derive(Clone, Debug)]
enum Val {
    None,
    Num(f64),
    Str(String),
}

struct Ent {
    kind: i64,
    form: i64,
    place: usize,
    colour: i64,
    label: String,
    /// It is a part of another one, and nothing by itself.
    dependent: bool,
    p: Vec<Val>,
}

/// A turn and a shift, in a mirror too: IGES draws a circle clockwise that way.
struct Put {
    m: [Vec3; 3],
    o: Vec3,
}

impl Put {
    fn dir(&self, d: Vec3) -> Vec3 {
        self.m[0] * d.x + self.m[1] * d.y + self.m[2] * d.z
    }
    fn point(&self, p: Vec3) -> Vec3 {
        self.dir(p) + self.o
    }
    fn mirrors(&self) -> bool {
        self.m[0].cross(self.m[1]).dot(self.m[2]) < 0.0
    }
    fn frame(&self) -> R<Frame> {
        if self.mirrors() {
            return Err(KernelError::new("a solid in the IGES file is placed mirrored, which Ploceus does not read").kind(FaultKind::Unsupported).hint("export the part as STEP"));
        }
        Ok(Frame { origin: self.o, x: self.m[0], y: self.m[1], z: self.m[2] })
    }
    /// The mirror first (z the other way), then the turn that is left.
    fn turn(&self) -> Frame {
        Frame { origin: self.o, x: self.m[0], y: self.m[1], z: self.m[0].cross(self.m[1]) }
    }
    fn run(&self, r: Run) -> Run {
        let r = if self.mirrors() { Run { cv: r.cv.mirrored(), ..r } } else { r };
        r.moved(&self.turn())
    }
    /// A surface, and whether it looks the other way than the same one in STEP.
    fn surface(&self, (s, back): (Sf, bool)) -> (Sf, bool) {
        let (s, back) = if self.mirrors() { (s.mirrored(), back != !s.turns_in_a_mirror()) } else { (s, back) };
        (s.moved(&self.turn()), back)
    }
}

struct File {
    e: HashMap<usize, Ent>,
    unit: f64,
}

/// Values up to the end of the record: numbers, and strings as `5Hhello`.
fn values(s: &str, sep: u8, end: u8) -> Vec<Val> {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        let from = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i > from && b.get(i) == Some(&b'H') {
            let n: usize = s[from..i].parse().unwrap_or(0);
            let to = (i + 1 + n).min(b.len());
            out.push(Val::Str(String::from_utf8_lossy(&b[i + 1..to]).trim().to_string()));
            i = to;
            while i < b.len() && b[i] != sep && b[i] != end {
                i += 1;
            }
        } else {
            while i < b.len() && b[i] != sep && b[i] != end {
                i += 1;
            }
            let t: String = String::from_utf8_lossy(&b[from..i]).chars().filter(|c| *c != ' ').collect::<String>().replace(['D', 'd'], "E");
            out.push(if t.is_empty() { Val::None } else { t.parse().map_or(Val::None, Val::Num) });
        }
        if i >= b.len() || b[i] == end {
            break;
        }
        i += 1;
    }
    out
}

fn parse(bytes: &[u8]) -> R<File> {
    // (Lines of 80 bytes, whatever letters are in them.)
    let mut sections: HashMap<u8, Vec<&[u8]>> = HashMap::new();
    for l in bytes.split(|c| *c == b'\n') {
        let l = l.strip_suffix(b"\r").unwrap_or(l);
        if l.len() >= 73 {
            sections.entry(l[72]).or_default().push(l);
        }
    }
    let (Some(d), Some(p)) = (sections.get(&b'D'), sections.get(&b'P')) else { return bad("this is not an IGES file, or it is cut short") };
    let text = |l: &[&[u8]], n: usize| l.iter().map(|x| String::from_utf8_lossy(&x[..n]).replace('\u{fffd}', "?")).collect::<String>();
    let global = text(sections.get(&b'G').map_or(&[][..], Vec::as_slice), 72);
    // The first two values say what stands between values and at the end of them.
    let mark = |s: &str| s.strip_prefix("1H").and_then(|r| r.bytes().next());
    let sep = mark(&global).unwrap_or(b',');
    let rest = if global.starts_with("1H") { global.get(4..).unwrap_or_default() } else { global.get(1..).unwrap_or_default() };
    let end = mark(rest).unwrap_or(b';');
    let rest = if rest.starts_with("1H") { rest.get(4..).unwrap_or_default() } else { rest.get(1..).unwrap_or_default() };
    let g = values(rest, sep, end);
    let unit = match (g.get(11), g.get(12)) {
        (Some(Val::Num(n)), name) => match (*n as i64, name) {
            (2, _) => 1.0,
            (4, _) => 304.8,
            (6, _) => 1000.0,
            (7, _) => 1e6,
            (8, _) => 0.0254,
            (9, _) => 1e-3,
            (10, _) => 10.0,
            (11, _) => 25.4e-6,
            (3, Some(Val::Str(s))) if s.eq_ignore_ascii_case("MM") => 1.0,
            (3, Some(Val::Str(s))) if s.eq_ignore_ascii_case("CM") => 10.0,
            (3, Some(Val::Str(s))) if s.eq_ignore_ascii_case("M") => 1000.0,
            _ => 25.4,
        },
        _ => 25.4,
    };
    let field = |l: &[u8], k: usize| String::from_utf8_lossy(&l[k * 8..k * 8 + 8]).trim().to_string();
    let int = |l: &[u8], k: usize| field(l, k).parse::<i64>().unwrap_or(0);
    let mut e = HashMap::with_capacity(d.len() / 2);
    for (i, two) in d.chunks_exact(2).enumerate() {
        let (from, n) = (int(two[0], 1).max(1) as usize - 1, int(two[1], 3).max(0) as usize);
        let Some(lines) = p.get(from..(from + n).min(p.len())) else { return bad("the IGES file ends before all of its shapes") };
        let mut v = values(&text(lines, 64), sep, end);
        if !v.is_empty() {
            v.remove(0);
        }
        let status = format!("{:0>8}", field(two[0], 8));
        let number = field(two[1], 8);
        e.insert(2 * i + 1, Ent {
            kind: int(two[0], 0),
            form: int(two[1], 4),
            place: int(two[0], 6).max(0) as usize,
            colour: int(two[1], 2),
            label: format!("{}{}", field(two[1], 7), if number == "0" { String::new() } else { number }),
            dependent: matches!(status.get(2..4), Some("01" | "03")),
            p: v,
        });
    }
    Ok(File { e, unit })
}

impl File {
    fn get(&self, de: usize) -> R<&Ent> {
        self.e.get(&de).map_or_else(|| bad("the IGES file refers to a shape that is not there"), Ok)
    }
    fn num(e: &Ent, k: usize) -> f64 {
        if let Some(Val::Num(x)) = e.p.get(k) { *x } else { 0.0 }
    }
    fn int(e: &Ent, k: usize) -> usize {
        Self::num(e, k).max(0.0) as usize
    }
    /// A pointer (some are written negative, to say what kind of one they are).
    fn to(e: &Ent, k: usize) -> usize {
        Self::num(e, k).abs() as usize
    }
    fn nums(e: &Ent, from: usize, n: usize) -> R<Vec<f64>> {
        let l = from.checked_add(n).and_then(|to| e.p.get(from..to));
        l.map_or_else(|| bad("a shape in the IGES file is cut short"), |l| Ok(l.iter().map(|v| if let Val::Num(x) = v { *x } else { 0.0 }).collect()))
    }
    fn vec(&self, e: &Ent, k: usize) -> Vec3 {
        v3(Self::num(e, k), Self::num(e, k + 1), Self::num(e, k + 2)) * self.unit
    }
    fn vecs(&self, e: &Ent, from: usize, n: usize) -> R<Vec<Vec3>> {
        Ok(Self::nums(e, from, n.saturating_mul(3))?.chunks_exact(3).map(|c| v3(c[0], c[1], c[2]) * self.unit).collect())
    }

    /// Where an entity's transformation matrix puts it.
    fn place(&self, de: usize, deep: usize) -> R<Put> {
        if de == 0 {
            return Ok(Put { m: [Vec3::X, Vec3::Y, Vec3::Z], o: Vec3::ZERO });
        }
        let e = self.get(de)?;
        let m = Self::nums(e, 0, 12)?;
        let c = |k: usize| v3(m[k], m[4 + k], m[8 + k]);
        if deep > 16 || c(0).cross(c(1)).distance(c(2)).min(c(0).cross(c(1)).distance(-c(2))) > 1e-4 {
            return Err(KernelError::new("a shape in the IGES file is placed scaled, which Ploceus does not read").kind(FaultKind::Unsupported).hint("export the part as STEP"));
        }
        let own = Put { m: [c(0), c(1), c(2)], o: c(3) * self.unit };
        let out = self.place(e.place, deep + 1)?;
        Ok(Put { m: own.m.map(|a| out.dir(a)), o: out.point(own.o) })
    }

    fn point(&self, de: usize) -> R<Vec3> {
        let e = self.get(de)?;
        Ok(self.place(e.place, 0)?.point(self.vec(e, 0)))
    }
    fn direction(&self, de: usize) -> R<Vec3> {
        let e = self.get(de)?;
        let d = v3(Self::num(e, 0), Self::num(e, 1), Self::num(e, 2));
        self.place(e.place, 0)?.dir(d).try_normalized().map_or_else(|| bad("a direction in the IGES file has no length"), Ok)
    }

    /// A curve in its pieces, one after another.
    fn curve(&self, de: usize, deep: usize) -> R<Vec<Run>> {
        let e = self.get(de)?;
        if deep > 16 {
            return bad("the IGES file has a curve that is made of itself");
        }
        let n = |k| Self::num(e, k) * self.unit;
        let own = match e.kind {
            110 => vec![Run::line(self.vec(e, 0), self.vec(e, 3))],
            100 => {
                let (c, a, b) = (v3(n(1), n(2), n(0)), v3(n(3), n(4), n(0)), v3(n(5), n(6), n(0)));
                let f = Frame::new(c, Vec3::Z, a - c);
                let l = f.to_local(b);
                let t = l.y.datan2(l.x).rem_euclid(TAU);
                vec![Run::new(Cv::Circle(f, a.distance(c)), 0.0, if a.distance(b) < 1e-9 || t < 1e-9 { TAU } else { t })]
            }
            102 => {
                let mut all = vec![];
                for k in 0..Self::int(e, 0) {
                    all.extend(self.curve(Self::to(e, 1 + k), deep + 1)?);
                }
                all
            }
            104 => vec![self.conic(e)?],
            106 => {
                let (flat, k, from) = (Self::int(e, 0), Self::int(e, 1), if Self::int(e, 0) == 1 { 3 } else { 2 });
                let ps: Vec<Vec3> = match flat {
                    1 => Self::nums(e, from, k.saturating_mul(2))?.chunks_exact(2).map(|c| v3(c[0], c[1], Self::num(e, 2)) * self.unit).collect(),
                    2 => self.vecs(e, from, k)?,
                    _ => Self::nums(e, from, k.saturating_mul(6))?.chunks_exact(6).map(|c| v3(c[0], c[1], c[2]) * self.unit).collect(),
                };
                ps.windows(2).filter(|w| w[0].distance(w[1]) > 1e-9).map(|w| Run::line(w[0], w[1])).collect()
            }
            126 => {
                let (k, deg) = (Self::int(e, 0), Self::int(e, 1));
                let (nk, np) = (k + deg + 2, k + 1);
                let knots = Self::nums(e, 6, nk)?;
                let w = Self::nums(e, 6 + nk, np)?;
                let poles = self.vecs(e, 6 + nk + np, np)?;
                let ends = (Self::num(e, 6 + nk + 4 * np), Self::num(e, 7 + nk + 4 * np));
                if deg == 0 || k < deg {
                    return bad("a B-spline in the IGES file has no knots");
                }
                let even = w.iter().all(|x| (x - w[0]).abs() < 1e-9 * w[0].abs());
                if deg == 1 && np == 2 {
                    vec![Run::line(poles[0], poles[1])]
                } else {
                    let (a, b) = (knots[deg], knots[np]);
                    let (t0, t1) = if ends.1 > ends.0 { (ends.0.max(a), ends.1.min(b)) } else { (a, b) };
                    vec![Run::new(Cv::Spline { deg, knots, poles, w: if even { vec![] } else { w } }, t0, t1)]
                }
            }
            k => return Err(self.unread(k)),
        };
        let f = self.place(e.place, 0)?;
        Ok(own.into_iter().map(|r| f.run(r)).collect())
    }

    fn unread(&self, kind: i64) -> KernelError {
        KernelError::new(format!("the IGES file has a kind of shape Ploceus does not read (entity {kind})")).kind(FaultKind::Unsupported).hint("export the part as STEP, which every CAD program that writes IGES can")
    }

    /// `A x^2 + C y^2 + D x + E y + F = 0`, about its own axes.
    fn conic(&self, e: &Ent) -> R<Run> {
        let u = self.unit;
        let c = Self::nums(e, 0, 11)?;
        let (a, cc, d, ee, f) = (c[0], c[2], c[3], c[4], c[5]);
        let z = c[6] * u;
        let (s, t) = (v3(c[7] * u, c[8] * u, z), v3(c[9] * u, c[10] * u, z));
        let at = |x: Vec3| Frame::new(v3(0.0, 0.0, z), Vec3::Z, x);
        match e.form {
            1 if -f / a > 0.0 && -f / cc > 0.0 => {
                let (ra, rb) = ((-f / a).sqrt() * u, (-f / cc).sqrt() * u);
                let on = |p: Vec3| (p.y / rb).datan2(p.x / ra);
                let (t0, t1) = (on(s), on(t));
                // (The half axis along x is the longer one, or the ellipse is stood on its side.)
                let t1 = if s.distance(t) < 1e-9 { t0 + TAU } else { t0 + (t1 - t0).rem_euclid(TAU) };
                Ok(if ra >= rb { Run::new(Cv::Ellipse(at(Vec3::X), ra, rb), t0, t1) } else { Run::new(Cv::Ellipse(at(Vec3::Y), rb, ra), t0 - TAU / 4.0, t1 - TAU / 4.0) })
            }
            2 => {
                let (ra, rb) = ((f / a).abs().sqrt() * u, (f / cc).abs().sqrt() * u);
                let side = if -f / a > 0.0 { v3(s.x.signum(), 0.0, 0.0) } else { v3(0.0, s.y.signum(), 0.0) };
                let (g, ra, rb) = (at(side), if side.x == 0.0 { rb } else { ra }, if side.x == 0.0 { ra } else { rb });
                let on = |p: Vec3| { let y = g.to_local(p).y / rb; (y + (y * y + 1.0).sqrt()).dln() };
                Ok(ordered(Cv::Hyperbola(g, ra, rb), on(s), on(t)))
            }
            3 => {
                // x^2 = -E/A y, or y^2 = -D/C x.
                let (axis, four) = if a.abs() > cc.abs() { (v3(0.0, -(ee / a).signum(), 0.0), (ee / a).abs()) } else { (v3(-(d / cc).signum(), 0.0, 0.0), (d / cc).abs()) };
                let g = at(axis);
                Ok(ordered(Cv::Parabola(g, four * u / 4.0), g.to_local(s).y, g.to_local(t).y))
            }
            _ => bad("a conic in the IGES file is none"),
        }
    }

    /// One curve that a surface is swept from.
    fn single(&self, de: usize) -> R<Run> {
        let c = self.curve(de, 0)?;
        match c.as_slice() {
            [one] => Ok(Run { cv: one.cv.piece(one.t0, one.t1), ..one.clone() }),
            _ => Err(KernelError::new("a surface in the IGES file is swept from several curves at once").kind(FaultKind::Unsupported).hint("export the part as STEP")),
        }
    }

    /// A surface, and whether it looks the other way than the same one in STEP.
    fn surface(&self, de: usize) -> R<(Sf, bool)> {
        let e = self.get(de)?;
        let u = self.unit;
        let own = match e.kind {
            108 => {
                let n = v3(Self::num(e, 0), Self::num(e, 1), Self::num(e, 2));
                let Some(z) = n.try_normalized() else { return bad("a plane in the IGES file has no direction") };
                Sf::Plane(Frame::from_normal(z * (Self::num(e, 3) * u / n.length()), z))
            }
            128 => {
                let (k1, k2, m1, m2) = (Self::int(e, 0), Self::int(e, 1), Self::int(e, 2), Self::int(e, 3));
                let (nu, nv, a, b) = (k1 + 1, k2 + 1, k1 + m1 + 2, k2 + m2 + 2);
                let ku = Self::nums(e, 9, a)?;
                let kv = Self::nums(e, 9 + a, b)?;
                let w = Self::nums(e, 9 + a + b, nu.saturating_mul(nv))?;
                let ps = self.vecs(e, 9 + a + b + nu * nv, nu * nv)?;
                if m1 == 0 || m2 == 0 || k1 < m1 || k2 < m2 {
                    return bad("a B-spline in the IGES file has no knots");
                }
                let even = w.iter().all(|x| (x - w[0]).abs() < 1e-9 * w[0].abs());
                // (u runs fastest there, v here.)
                let order = || (0..nu).flat_map(|i| (0..nv).map(move |j| j * nu + i));
                Sf::Spline { du: m1, dv: m2, ku, kv, nv, poles: order().map(|i| ps[i]).collect(), w: if even { vec![] } else { order().map(|i| w[i]).collect() } }
            }
            120 => {
                let axis = self.single(Self::to(e, 0))?;
                let (o, d) = (axis.at(0.0), axis.at(1.0) - axis.at(0.0));
                let c = self.single(Self::to(e, 1))?;
                let arc = if matches!(c.cv, Cv::Circle(..)) { Cv::Part(Box::new(c.cv), c.t0, c.t1) } else { c.cv };
                Sf::Revolved(Box::new(arc), o, d.normalized())
            }
            122 => {
                let c = self.single(Self::to(e, 0))?;
                let Some(d) = (self.vec(e, 1) - c.at(0.0)).try_normalized() else { return bad("a surface in the IGES file is swept nowhere") };
                Sf::Extruded(Box::new(c.cv), d)
            }
            118 => {
                let (a, b) = (self.single(Self::to(e, 0))?, self.single(Self::to(e, 1))?);
                ruled(&a, &if Self::int(e, 2) == 1 { b.turned() } else { b }).ok_or_else(|| self.unread(118))?
            }
            140 => {
                let ((s, back), d) = (self.surface(Self::to(e, 4))?, Self::num(e, 3) * u);
                return Ok(self.place(e.place, 0)?.surface((Sf::Offset(Box::new(s), if back { -d } else { d }), back)));
            }
            190 | 192 | 194 | 196 | 198 => {
                let at = self.point(Self::to(e, 0))?;
                // Where its axis and its reference direction stand among the values.
                let (axis, r) = match e.kind { 190 => (1, 2), 192 => (1, 3), 194 => (1, 4), 196 => (2, 3), _ => (1, 4) };
                let z = if Self::to(e, axis) > 0 { self.direction(Self::to(e, axis))? } else { Vec3::Z };
                let f = if e.form == 1 && Self::to(e, r) > 0 { Frame::new(at, z, self.direction(Self::to(e, r))?) } else { Frame::from_normal(at, z) };
                let n = |k| Self::num(e, k) * u;
                match e.kind {
                    190 => Sf::Plane(f),
                    192 => Sf::Cylinder(f, n(2)),
                    194 => Sf::Cone(f, n(2), Self::num(e, 3).to_radians()),
                    196 => Sf::Sphere(f, n(1)),
                    _ => Sf::Torus(f, n(2), n(3)),
                }
            }
            k => return Err(self.unread(k)),
        };
        // (A surface of revolution counts along its curve first here, round its axis first there.)
        let back = matches!(own, Sf::Revolved(..));
        Ok(self.place(e.place, 0)?.surface((own, back)))
    }

    /// The boundary a trimmed surface's curve draws, in space: with the face on its left as the
    /// surface looks, round the outside or round a hole. The file draws it on the flat of the
    /// surface's two counts as well, which tells the way it goes.
    fn boundary(&self, de: usize, outer: bool) -> R<Vec<Run>> {
        let all = self.drawn(de)?;
        let e = self.get(de)?;
        if e.kind == 142 && Self::to(e, 2) > 0
            && let Ok(flat) = self.curve(Self::to(e, 2), 0)
        {
            let ps: Vec<Vec3> = flat.iter().flat_map(|r| (0..=16).map(|i| r.at(i as f64 / 16.0)).collect::<Vec<_>>()).collect();
            let around: f64 = (0..ps.len()).map(|i| (ps[i] - ps[0]).cross(ps[(i + 1) % ps.len()] - ps[0]).z).sum();
            if around != 0.0 && (around > 0.0) != outer {
                return Ok(all.into_iter().rev().map(Run::turned).collect());
            }
        }
        Ok(all)
    }

    fn drawn(&self, de: usize) -> R<Vec<Run>> {
        let e = self.get(de)?;
        let mut all = if e.kind == 142 {
            if Self::to(e, 3) == 0 {
                return Err(KernelError::new("the IGES file draws a face's edges only on its surface, not in space").kind(FaultKind::Unsupported).hint("export it again with 3D (model space) trimming curves, or as STEP"));
            }
            self.curve(Self::to(e, 3), 0)?
        } else if e.kind == 141 {
            let mut all = vec![];
            let mut k = 4;
            for _ in 0..Self::int(e, 3) {
                all.extend(self.curve(Self::to(e, k), 0)?);
                k += 3 + Self::int(e, k + 2);
            }
            all
        } else {
            self.curve(de, 0)?
        };
        // Each on from the one before. (One that closes on itself runs as it is written.)
        for k in 0..all.len() {
            let (prev, next) = (k.checked_sub(1).map(|p| all[p].at(1.0)), all.get(k + 1).cloned());
            let r = &all[k];
            let (a, b) = (r.at(0.0), r.at(1.0));
            let turn = match (prev, next) {
                (Some(p), _) => b.distance(p) + SEW < a.distance(p),
                (None, Some(n)) => a.distance(n.at(0.0)).min(a.distance(n.at(1.0))) + SEW < b.distance(n.at(0.0)).min(b.distance(n.at(1.0))),
                _ => false,
            };
            if turn {
                all[k] = r.clone().turned();
            }
        }
        // (Not one after another at all: put in order.)
        if (0..all.len()).any(|k| all[k].at(1.0).distance(all[(k + 1) % all.len()].at(0.0)) > 20.0 * SEW) {
            let c = chains(all.clone(), 20.0 * SEW);
            if let [(one, true)] = c.as_slice() {
                return Ok(one.clone());
            }
        }
        Ok(all)
    }

    /// A surface with its edges.
    fn face(&self, de: usize) -> R<Face> {
        let e = self.get(de)?;
        let at = self.place(e.place, 0)?;
        let (on, loops) = match e.kind {
            144 => {
                let on = self.surface(Self::to(e, 0))?;
                let mut loops = vec![];
                if Self::int(e, 1) == 1 && Self::to(e, 3) > 0 {
                    loops.push(self.boundary(Self::to(e, 3), true)?);
                } else {
                    loops.push(whole(&on.0).ok_or_else(|| KernelError::new("the IGES file has a face without edges").kind(FaultKind::Unsupported).hint("export the part as STEP"))?);
                }
                for k in 0..Self::int(e, 2) {
                    loops.push(self.boundary(Self::to(e, 4 + k), false)?);
                }
                (on, loops)
            }
            143 => {
                let on = self.surface(Self::to(e, 1))?;
                (on, (0..Self::int(e, 2)).map(|k| self.boundary(Self::to(e, 3 + k), k == 0)).collect::<R<Vec<_>>>()?)
            }
            _ => {
                let on = self.surface(de)?;
                let l = whole(&on.0).ok_or_else(|| self.unread(e.kind))?;
                return Ok(Face { same: !on.1, on: on.0, loops: vec![l] });
            }
        };
        let (on, back) = at.surface(on);
        Ok(Face { on, same: !back, loops: loops.into_iter().map(|l| l.into_iter().map(|r| at.run(r)).collect()).collect() })
    }

    /// The faces of a shell of a solid.
    fn shell(&self, de: usize, outward: bool) -> R<Vec<Face>> {
        let e = self.get(de)?;
        let mut out = vec![];
        for k in 0..Self::int(e, 0) {
            let (f, same) = (self.get(Self::to(e, 1 + 2 * k))?, Self::int(e, 2 + 2 * k) == 1);
            let mut loops = vec![];
            for l in 0..Self::int(f, 1) {
                let lp = self.get(Self::to(f, 3 + l))?;
                let mut runs = vec![];
                let mut at = 1;
                for _ in 0..Self::int(lp, 0) {
                    let (kind, list, i, fwd, more) = (Self::int(lp, at), Self::to(lp, at + 1), Self::int(lp, at + 2), Self::int(lp, at + 3) == 1, Self::int(lp, at + 4));
                    at += 5 + 2 * more;
                    if kind == 1 {
                        continue;
                    }
                    let ed = self.get(list)?;
                    let b = 1 + 5 * i.max(1).saturating_sub(1);
                    let c = self.curve(Self::to(ed, b), 0)?;
                    let v = |k: usize| -> R<Vec3> { Ok(self.vec(self.get(Self::to(ed, b + k))?, 3 * Self::int(ed, b + k + 1).max(1) - 2)) };
                    // (Its curve runs from its first corner, or it is to be turned.)
                    let (s, t) = (v(1)?, v(3)?);
                    let c = chained(c, s, t);
                    if fwd { runs.extend(c) } else { runs.extend(c.into_iter().rev().map(Run::turned)) }
                }
                loops.push(runs);
            }
            // (Loops run with the face on their left as its surface looks, not as it does.)
            let same = same == outward;
            if !same {
                loops = loops.into_iter().map(|l| l.into_iter().rev().map(Run::turned).collect()).collect();
            }
            let (on, back) = self.surface(Self::to(f, 0))?;
            out.push(Face { on, same: same != back, loops });
        }
        Ok(out)
    }

    fn colour(&self, e: &Ent) -> Option<[f64; 3]> {
        Some(match e.colour {
            c if c < 0 => {
                let c = self.e.get(&(-c as usize)).filter(|c| c.kind == 314)?;
                [0, 1, 2].map(|k| Self::num(c, k) / 100.0)
            }
            2 => [1., 0., 0.],
            3 => [0., 1., 0.],
            4 => [0., 0., 1.],
            5 => [1., 1., 0.],
            6 => [1., 0., 1.],
            7 => [0., 1., 1.],
            _ => return None,
        })
    }

    /// A name property among what stands behind an entity's own `n` values, else its label.
    fn name(&self, e: &Ent, n: usize) -> String {
        let mut at = n;
        for _ in 0..2 {
            let k = Self::int(e, at);
            for i in 1..=k.min(e.p.len()) {
                if let Some(Val::Str(s)) = self.e.get(&Self::to(e, at + i)).filter(|x| x.kind == 406 && x.form == 15).and_then(|x| x.p.get(1)) {
                    return s.clone();
                }
            }
            at += 1 + k;
        }
        // (Most programs number them there, which says nothing.)
        if e.label.chars().filter(|c| c.is_ascii_digit()).count() * 2 >= e.label.len() { String::new() } else { e.label.clone() }
    }
}

fn ordered(cv: Cv, a: f64, b: f64) -> Run {
    if a <= b { Run::new(cv, a, b) } else { Run::new(cv, b, a).turned() }
}

/// An edge's pieces from `s` to `t`.
fn chained(c: Vec<Run>, s: Vec3, t: Vec3) -> Vec<Run> {
    let Some((a, b)) = c.first().zip(c.last()).map(|(a, b)| (a.at(0.0), b.at(1.0))) else { return c };
    if a.distance(s) + b.distance(t) > a.distance(t) + b.distance(s) + 1e-9 { c.into_iter().rev().map(Run::turned).collect() } else { c }
}

/// Straight lines from one curve to another.
fn ruled(a: &Run, b: &Run) -> Option<Sf> {
    // (Turned, its poles the other way round; all of it, or none.)
    let parts = |r: &Run| -> Option<(usize, Vec<f64>, Vec<Vec3>, Vec<f64>)> {
        match &r.cv {
            Cv::Line(..) => Some((1, vec![0., 0., 1., 1.], vec![r.at(0.0), r.at(1.0)], vec![])),
            Cv::Spline { deg, knots, poles, w } => {
                let (lo, hi) = (knots[0], knots[knots.len() - 1]);
                if (r.t0 - knots[*deg]).abs() + (r.t1 - knots[poles.len()]).abs() > 1e-9 {
                    return None;
                }
                let mut k: Vec<f64> = knots.iter().map(|x| (x - lo) / (hi - lo)).collect();
                let (mut p, mut w) = (poles.clone(), w.clone());
                if !r.forward {
                    k = k.iter().rev().map(|x| 1.0 - x).collect();
                    p.reverse();
                    w.reverse();
                }
                Some((*deg, k, p, w))
            }
            _ => None,
        }
    };
    let ((da, ka, pa, wa), (db, kb, pb, wb)) = (parts(a)?, parts(b)?);
    if da != db || ka.len() != kb.len() || ka.iter().zip(&kb).any(|(x, y)| (x - y).abs() > 1e-9) {
        return None;
    }
    let w = if wa.is_empty() && wb.is_empty() { vec![] } else {
        let one = |w: Vec<f64>| if w.is_empty() { vec![1.0; pa.len()] } else { w };
        one(wa).into_iter().zip(one(wb)).flat_map(|(x, y)| [x, y]).collect()
    };
    Some(Sf::Spline { du: da, dv: 1, ku: ka, kv: vec![0., 0., 1., 1.], nv: 2, poles: pa.iter().zip(&pb).flat_map(|(x, y)| [*x, *y]).collect(), w })
}

/// The edges a B-spline surface ends at by itself.
fn whole(s: &Sf) -> Option<Vec<Run>> {
    let Sf::Spline { du, dv, ku, kv, nv, poles, w } = s else { return None };
    let nu = poles.len() / nv;
    let side = |deg: usize, k: &[f64], at: Vec<usize>| {
        let n = at.len();
        let ps: Vec<Vec3> = at.iter().map(|i| poles[*i]).collect();
        // (A side of no length is a pole.)
        ps.iter().any(|p| p.distance(ps[0]) > SEW).then(|| Run::new(Cv::Spline { deg, knots: k.to_vec(), w: if w.is_empty() { vec![] } else { at.iter().map(|i| w[*i]).collect() }, poles: ps }, k[deg], k[n]))
    };
    let u = |j: usize| side(*du, ku, (0..nu).map(|i| i * nv + j).collect());
    let v = |i: usize| side(*dv, kv, (0..*nv).map(|j| i * nv + j).collect());
    Some([u(0), v(nu - 1), u(nv - 1).map(Run::turned), v(0).map(Run::turned)].into_iter().flatten().collect())
}

pub fn pieces(bytes: &[u8]) -> R<Vec<Piece>> {
    let f = parse(bytes)?;
    let mut all: Vec<usize> = f.e.keys().copied().collect();
    all.sort_unstable();
    let mut out = vec![];
    // What is there by itself, and what is placed by it.
    let mut todo: Vec<(usize, Frame, Vec<String>, usize)> = all.iter().rev().filter(|i| !f.e[i].dependent).map(|i| (*i, Frame::WORLD, vec![], 0)).collect();
    // The innermost group each is in.
    let mut group: HashMap<usize, (usize, usize)> = HashMap::new();
    for i in &all {
        let e = &f.e[i];
        if e.kind == 402 && matches!(e.form, 1 | 7 | 14 | 15) {
            let n = File::int(e, 0);
            for k in 1..=n.min(e.p.len()) {
                let g = group.entry(File::to(e, k)).or_insert((n, *i));
                *g = (*g).min((n, *i));
            }
        }
    }
    struct Loose {
        face: Face,
        colour: Option<[f64; 3]>,
        name: String,
        group: usize,
    }
    let mut loose: Vec<(Vec<String>, Vec<Loose>)> = vec![];
    let mut solids: HashMap<usize, usize> = HashMap::new();
    let mut failed = None;
    while let Some((i, at, within, deep)) = todo.pop() {
        let e = &f.e[&i];
        match e.kind {
            408 if deep < 32 => {
                let g = Frame { origin: f.vec(e, 1), ..Frame::WORLD };
                let at = at.compose(&f.place(e.place, 0)?.frame()?).compose(&g);
                let Some(def) = f.e.get(&File::to(e, 0)).filter(|d| d.kind == 308) else { continue };
                let mut within = within;
                if let Some(Val::Str(s)) = def.p.get(1).filter(|v| matches!(v, Val::Str(s) if !s.is_empty())) {
                    within.push(s.clone());
                }
                for k in (0..File::int(def, 2)).rev() {
                    let c = File::to(def, 3 + k);
                    if f.e.contains_key(&c) {
                        todo.push((c, at, within.clone(), deep + 1));
                    }
                }
            }
            186 => {
                let at = at.compose(&f.place(e.place, 0)?.frame()?);
                if let Some(k) = solids.get(&i) {
                    let p: &mut Piece = &mut out[*k];
                    p.places.push(at);
                    continue;
                }
                let text = (|| {
                    let mut shells = vec![f.shell(File::to(e, 0), File::int(e, 1) == 1)?];
                    for k in 0..File::int(e, 2) {
                        shells.push(f.shell(File::to(e, 3 + 2 * k), File::int(e, 4 + 2 * k) == 1)?);
                    }
                    let ends: Vec<usize> = shells.iter().scan(0, |n, s| { *n += s.len(); Some(*n) }).collect();
                    let sewn = Sewn::new(shells.into_iter().flatten().collect(), SEW);
                    let (mut p, mut vs, mut es) = (P21::default(), HashMap::new(), HashMap::new());
                    let mut ids = vec![];
                    let mut from = 0;
                    for to in ends {
                        ids.push(sewn.write(&mut p, &(from..to).collect::<Vec<_>>(), &mut vs, &mut es)?);
                        from = to;
                    }
                    p.solid(&ids);
                    Ok(p.text())
                })();
                solids.insert(i, out.len());
                out.push(Piece { text, places: vec![at], name: f.name(e, 3 + 2 * File::int(e, 2)), within, colour: f.colour(e), ..Default::default() });
            }
            143 | 144 | 128 | 118 => match f.face(i) {
                Ok(mut face) => {
                    if at != Frame::WORLD {
                        face.on = face.on.moved(&at);
                        face.loops.iter_mut().flatten().for_each(|r| *r = r.moved(&at));
                    }
                    let name = f.name(e, if e.kind == 144 { 4 + File::int(e, 2) } else { usize::MAX / 4 });
                    let one = Loose { face, colour: f.colour(e), name, group: group.get(&i).map_or(0, |g| g.1) };
                    match loose.iter_mut().find(|l| l.0 == within) {
                        Some(l) => l.1.push(one),
                        None => loose.push((within, vec![one])),
                    }
                }
                Err(e) => failed = failed.or(Some(e)),
            },
            _ => {}
        }
    }
    // (Surfaces next to solids are drawings on the side.)
    if out.is_empty() {
        // (Without one of its faces a solid is not the same solid, and nothing says which it was of.)
        if let Some(e) = failed {
            return Err(e);
        }
        for (within, l) in loose {
            // Each group of faces by itself, where that is a solid each: parts that touch share
            // edges too. (Else the groups are of something else, layers perhaps.)
            let mut by: std::collections::BTreeMap<usize, Vec<Loose>> = Default::default();
            l.into_iter().for_each(|x| by.entry(x.group).or_default().push(x));
            let sew = |l: &[Loose]| Sewn::new(l.iter().map(|x| x.face.clone()).collect(), SEW);
            let mut sets: Vec<(Sewn, Vec<Loose>)> = by.into_values().map(|l| (sew(&l), l)).collect();
            if sets.len() > 1 && sets.iter().any(|(s, _)| s.open(&(0..s.faces.len()).collect::<Vec<_>>()).is_some()) {
                let all: Vec<Loose> = sets.into_iter().flat_map(|s| s.1).map(|x| Loose { group: 0, ..x }).collect();
                sets = vec![(sew(&all), all)];
            }
            for (sewn, said) in sets {
            for g in sewn.groups() {
                let mut p = P21::default();
                let text = match sewn.open(&g) {
                    Some((n, at)) => Err(KernelError::new(format!("its {} faces do not close up: {n} edges have a face on one side only, the first near ({:.2}, {:.2}, {:.2})", g.len(), at.x, at.y, at.z)).kind(FaultKind::NoSolids).hint("export the part again as a solid (IGES \"solid\" or \"B-rep\" option), or as STEP")),
                    None => sewn.write(&mut p, &g, &mut HashMap::new(), &mut HashMap::new()).map(|faces| {
                        p.solid(&[faces]);
                        p.text()
                    }),
                };
                let first = &said[g[0]];
                // One colour and name, where all of its faces have it.
                let colour = first.colour.filter(|_| g.iter().all(|i| said[*i].colour == first.colour));
                let name = if g.iter().all(|i| said[*i].name == first.name) { first.name.clone() } else { String::new() };
                out.push(Piece { text, loose: Some(said[g[0]].group), places: vec![Frame::WORLD], name: if name.is_empty() { within.last().cloned().unwrap_or_default() } else { name }, within: within.clone(), colour, ..Default::default() });
            }
            }
        }
    }
    if out.is_empty() { bad("the IGES file has no solids or faces in it").map_err(|e: KernelError| e.kind(FaultKind::NoSolids).hint("export the part as a solid, not as a drawing or wireframe; or as STEP")) } else { Ok(out) }
}
