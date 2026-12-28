//! Flat outlines from a DXF file, given a thickness: each closed outline a plate, the closed
//! ones inside it its holes.

use super::Piece;
use super::geo::{Cv, Run, Sf, chains};
use super::p21::P21;
use crate::{FaultKind, KernelError};
use ploceus_geom::math::Math;
use ploceus_geom::{Frame, SplineCurve, Vec3, v3};
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

type R<T> = Result<T, KernelError>;

/// Ends this close (mm) meet.
const MEET: f64 = 0.01;

#[derive(Default, Clone)]
struct Ent<'a> {
    kind: &'a str,
    v: Vec<(i32, &'a str)>,
    /// A polyline's corners.
    of: Vec<Ent<'a>>,
}

impl<'a> Ent<'a> {
    fn get(&self, code: i32) -> Option<&'a str> {
        self.v.iter().find(|x| x.0 == code).map(|x| x.1)
    }
    fn num(&self, code: i32) -> f64 {
        self.get(code).and_then(|s| s.parse().ok()).unwrap_or(0.0)
    }
    fn all(&self, code: i32) -> Vec<f64> {
        self.v.iter().filter(|x| x.0 == code).filter_map(|x| x.1.parse().ok()).collect()
    }
    fn at(&self, code: i32) -> Vec3 {
        v3(self.num(code), self.num(code + 10), 0.0)
    }
}

/// Where a block goes: a point is scaled, turned and moved.
#[derive(Clone, Copy)]
struct Put {
    x: Vec3,
    y: Vec3,
    o: Vec3,
}

impl Put {
    fn at(&self, p: Vec3) -> Vec3 {
        self.o + self.x * p.x + self.y * p.y
    }
    fn then(&self, inner: &Put) -> Put {
        let d = |v: Vec3| self.x * v.x + self.y * v.y;
        Put { x: d(inner.x), y: d(inner.y), o: self.at(inner.o) }
    }
    /// A run of an arc or line, or a B-spline, seen there. Circles stay round only in even scale.
    fn run(&self, r: &Run) -> Run {
        let even = self.x.dot(self.y).abs() < 1e-9 * self.x.length_sq() && (self.x.length() - self.y.length()).abs() < 1e-9 * self.x.length();
        match &r.cv {
            Cv::Circle(f, rad) if even => {
                let (a, b, c) = (self.at(r.cv.at(r.t0)), self.at(r.cv.at((r.t0 + r.t1) / 2.0)), self.at(f.origin));
                let turns = self.x.cross(self.y).z < 0.0;
                let _ = b;
                let g = Frame::new(c, Vec3::Z, a - c);
                let sweep = r.t1 - r.t0;
                let cv = Cv::Circle(g, rad * self.x.length());
                // (In a mirror it runs the other way: from its end, then.)
                if turns {
                    let g = Frame::new(c, Vec3::Z, self.at(r.cv.at(r.t1)) - c);
                    Run { cv: Cv::Circle(g, rad * self.x.length()), t0: 0.0, t1: sweep, forward: !r.forward }
                } else {
                    Run { cv, t0: 0.0, t1: sweep, forward: r.forward }
                }
            }
            Cv::Line(..) => {
                let l = Run::line(self.at(r.cv.at(r.t0)), self.at(r.cv.at(r.t1)));
                if r.forward { l } else { l.turned() }
            }
            Cv::Spline { deg, knots, poles, w } => Run { cv: Cv::Spline { deg: *deg, knots: knots.clone(), poles: poles.iter().map(|p| self.at(*p)).collect(), w: w.clone() }, ..r.clone() },
            // As the rational B-spline it is, a quarter at most at a time (made so by `arcs`).
            _ => r.clone(),
        }
    }
}

/// An arc of an ellipse (half axes `a` and `b`, any two across) as rational B-splines.
fn arcs(o: Vec3, a: Vec3, b: Vec3, t0: f64, t1: f64) -> Vec<Run> {
    let n = ((t1 - t0) / (PI / 2.0)).ceil().max(1.0) as usize;
    let on = |t: f64, k: f64| o + a * (t.dcos() * k) + b * (t.dsin() * k);
    (0..n)
        .map(|i| {
            let s = (t1 - t0) / n as f64;
            let (u, v) = (t0 + s * i as f64, t0 + s * (i + 1) as f64);
            let w = (s / 2.0).dcos();
            Run::new(Cv::Spline { deg: 2, knots: vec![0., 0., 0., 1., 1., 1.], poles: vec![on(u, 1.0), on((u + v) / 2.0, 1.0 / w), on(v, 1.0)], w: vec![1.0, w, 1.0] }, 0.0, 1.0)
        })
        .collect()
}

/// From `a` to `b`, bulging by the tangent of a quarter of the arc between them.
fn bulge(a: Vec3, b: Vec3, k: f64) -> Run {
    if k.abs() < 1e-9 {
        return Run::line(a, b);
    }
    let mid = (a + b) * 0.5;
    let across = Vec3::Z.cross(b - a);
    let c = mid + across * ((1.0 - k * k) / (4.0 * k));
    let sweep = 4.0 * k.abs().datan();
    let r = a.distance(c);
    if k > 0.0 { Run::new(Cv::Circle(Frame::new(c, Vec3::Z, a - c), r), 0.0, sweep) } else { Run::new(Cv::Circle(Frame::new(c, Vec3::Z, b - c), r), 0.0, sweep).turned() }
}

fn corners(ps: &[(Vec3, f64)], closed: bool) -> Vec<Run> {
    let n = ps.len();
    (0..if closed { n } else { n.saturating_sub(1) }).map(|i| (ps[i], ps[(i + 1) % n])).filter(|(a, b)| a.0.distance(b.0) > 1e-9).map(|(a, b)| bulge(a.0, b.0, a.1)).collect()
}

fn runs(e: &Ent, blocks: &HashMap<&str, (Vec3, Vec<Ent>)>, deep: usize, missed: &mut Vec<String>) -> Vec<Run> {
    // Drawn on paper, not the model; or a layer that never prints.
    if e.num(67) == 1.0 || e.get(8).is_some_and(|l| l.eq_ignore_ascii_case("defpoints")) {
        return vec![];
    }
    let own = match e.kind {
        "LINE" => vec![Run::line(e.at(10), e.at(11))],
        "CIRCLE" => vec![Run::new(Cv::Circle(Frame { origin: e.at(10), ..Frame::WORLD }, e.num(40)), 0.0, TAU)],
        "ARC" => {
            let (a, b) = (e.num(50).to_radians(), e.num(51).to_radians());
            vec![Run::new(Cv::Circle(Frame::new(e.at(10), Vec3::Z, v3(a.dcos(), a.dsin(), 0.0)), e.num(40)), 0.0, (b - a).rem_euclid(TAU))]
        }
        "ELLIPSE" => {
            let (c, a, k) = (e.at(10), e.at(11), e.num(40));
            let (t0, t1) = (e.num(41), if e.get(42).is_some() { e.num(42) } else { TAU });
            let side = if e.num(230) < 0.0 { -1.0 } else { 1.0 };
            arcs(c, a, Vec3::Z.cross(a) * (k * side), t0, if t1 <= t0 { t1 + TAU } else { t1 })
        }
        "LWPOLYLINE" => {
            let mut ps: Vec<(Vec3, f64)> = vec![];
            for (c, v) in &e.v {
                let v: f64 = v.parse().unwrap_or(0.0);
                match c {
                    10 => ps.push((v3(v, 0.0, 0.0), 0.0)),
                    20 => ps.last_mut().into_iter().for_each(|p| p.0.y = v),
                    42 => ps.last_mut().into_iter().for_each(|p| p.1 = v),
                    _ => {}
                }
            }
            corners(&ps, e.num(70) as i64 & 1 == 1)
        }
        "POLYLINE" => corners(&e.of.iter().filter(|v| v.num(70) as i64 & 16 == 0).map(|v| (v.at(10), v.num(42))).collect::<Vec<_>>(), e.num(70) as i64 & 1 == 1),
        "SPLINE" => {
            let pts = |a: i32| e.all(a).iter().zip(e.all(a + 10)).map(|(x, y)| v3(*x, y, 0.0)).collect::<Vec<_>>();
            let (deg, knots, poles, w) = (e.num(71) as usize, e.all(40), pts(10), e.all(41));
            if deg >= 1 && poles.len() > deg && knots.len() == poles.len() + deg + 1 {
                let (a, b) = (knots[deg], knots[poles.len()]);
                vec![Run::new(Cv::Spline { deg, w: if w.len() == poles.len() && w.iter().any(|x| (x - w[0]).abs() > 1e-9) { w } else { vec![] }, knots, poles }, a, b)]
            } else {
                // Only the points it goes through.
                let ps = pts(11);
                if ps.len() < 2 {
                    return vec![];
                }
                let s = SplineCurve::interpolate(&ps, false);
                let (a, b) = s.domain();
                vec![Run::new(Cv::Spline { deg: s.degree, knots: s.knots.clone(), poles: s.ctrl.clone(), w: s.weights.clone() }, a, b)]
            }
        }
        "INSERT" => {
            let Some((base, inside)) = e.get(2).and_then(|n| blocks.get(n)).filter(|_| deep < 16) else { return vec![] };
            let s = |c: i32| if e.get(c).is_some() { e.num(c) } else { 1.0 };
            let (t, sx, sy) = (e.num(50).to_radians(), s(41), s(42));
            let (x, y) = (v3(t.dcos(), t.dsin(), 0.0) * sx, v3(-t.dsin(), t.dcos(), 0.0) * sy);
            let mut out = vec![];
            for c in 0..(s(70) as usize).clamp(1, 1000) {
                for r in 0..(s(71) as usize).clamp(1, 1000) {
                    let step = v3(t.dcos(), t.dsin(), 0.0) * (e.num(44) * c as f64) + v3(-t.dsin(), t.dcos(), 0.0) * (e.num(45) * r as f64);
                    let put = Put { x, y, o: e.at(10) + step - x * base.x - y * base.y };
                    out.extend(inside.iter().flat_map(|i| runs(i, blocks, deep + 1, missed)).map(|r| put.run(&r)));
                }
            }
            out
        }
        "3DSOLID" | "BODY" | "REGION" | "3DFACE" | "MESH" | "SURFACE" => {
            missed.push(e.kind.to_string());
            vec![]
        }
        _ => vec![],
    };
    // Drawn from behind: x the other way (a line's and spline's ends are given as they are).
    if e.num(230) < 0.0 && !matches!(e.kind, "LINE" | "SPLINE" | "ELLIPSE") {
        let m = Put { x: -Vec3::X, y: Vec3::Y, o: Vec3::ZERO };
        return own.iter().map(|r| m.then(&Put { x: Vec3::X, y: Vec3::Y, o: Vec3::ZERO }).run(r)).collect();
    }
    own
}

/// The file's closed outlines (mm), and how many lines close nothing.
fn outlines(text: &str, unit: Option<f64>) -> R<(Vec<Vec<Run>>, usize)> {
    let mut lines = text.lines().map(str::trim);
    let mut pairs = vec![];
    while let (Some(c), Some(v)) = (lines.next(), lines.next()) {
        let Ok(c) = c.parse::<i32>() else { return Err(KernelError::new("this is not a DXF file in its text form").kind(FaultKind::Unreadable).hint("save it as an ASCII DXF")) };
        pairs.push((c, v));
    }
    let mut section = "";
    let mut units = 0;
    let (mut ents, mut blocks): (Vec<Ent>, HashMap<&str, (Vec3, Vec<Ent>)>) = (vec![], HashMap::new());
    let mut block: Option<Ent> = None;
    let mut inside: Vec<Ent> = vec![];
    let mut i = 0;
    while i < pairs.len() {
        let (c, v) = pairs[i];
        i += 1;
        if c == 9 && v == "$INSUNITS" {
            units = pairs.get(i).and_then(|p| p.1.parse().ok()).unwrap_or(0);
        }
        if c != 0 {
            continue;
        }
        let from = i;
        while pairs.get(i).is_some_and(|p| p.0 != 0) && !(v == "SECTION" && i > from) {
            i += 1;
        }
        let e = Ent { kind: v, v: pairs[from..i].to_vec(), of: vec![] };
        match (v, section) {
            ("SECTION", _) => section = e.get(2).unwrap_or(""),
            ("ENDSEC", _) => section = "",
            ("BLOCK", _) => {
                block = Some(e);
                inside.clear();
            }
            ("ENDBLK", _) => {
                if let Some(b) = block.take() {
                    blocks.insert(b.get(2).unwrap_or(""), (b.at(10), std::mem::take(&mut inside)));
                }
            }
            (_, "ENTITIES" | "BLOCKS") => {
                let to = if section == "BLOCKS" { &mut inside } else { &mut ents };
                match (v, to.last_mut()) {
                    ("VERTEX", Some(p)) if p.kind == "POLYLINE" => p.of.push(e),
                    ("SEQEND", _) => {}
                    _ => to.push(e),
                }
            }
            _ => {}
        }
    }
    let k = match units {
        1 => 25.4,
        2 => 304.8,
        5 => 10.0,
        6 => 1000.0,
        8 => 25.4e-6,
        9 => 0.0254,
        13 => 1e-3,
        14 => 100.0,
        4 => 1.0,
        _ => unit.unwrap_or(1.0),
    };
    let mut missed = vec![];
    let scale = Put { x: Vec3::X * k, y: Vec3::Y * k, o: Vec3::ZERO };
    let mut all: Vec<Run> = ents.iter().flat_map(|e| runs(e, &blocks, 0, &mut missed)).map(|r| scale.run(&r)).filter(|r| r.length() > 1e-6).collect();
    if all.is_empty() {
        return Err(if missed.is_empty() { KernelError::new("the DXF file has no lines, arcs or outlines in it").kind(FaultKind::NoSolids) } else {
            KernelError::new("the DXF file holds 3D bodies, which only AutoCAD reads from it").kind(FaultKind::Unsupported).hint("export them as STEP")
        });
    }
    // The same line drawn twice is one.
    let mut once: Vec<Run> = vec![];
    let mut seen: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for r in all.drain(..) {
        let m = r.at(0.5);
        let at = seen.entry([m.x, m.y, r.length()].map(|x| (x * 1e3).round() as i64)).or_default();
        let ends = |r: &Run| { let (a, b) = (r.at(0.0), r.at(1.0)); if (a.x, a.y) < (b.x, b.y) { (a, b) } else { (b, a) } };
        if !at.iter().any(|i| { let (a, b) = (ends(&once[*i]), ends(&r)); a.0.distance(b.0) + a.1.distance(b.1) < 1e-3 }) {
            at.push(once.len());
            once.push(r);
        }
    }
    let mut open = 0;
    let mut out = vec![];
    for (c, closed) in chains(once, MEET) {
        if closed { out.push(c) } else { open += c.len() }
    }
    Ok((out, open))
}

fn polygon(l: &[Run]) -> Vec<Vec3> {
    l.iter().flat_map(|r| { let n = if matches!(r.cv, Cv::Line(..)) { 1 } else { 24 }; (0..n).map(|i| r.at(i as f64 / n as f64)).collect::<Vec<_>>() }).collect()
}

fn area(p: &[Vec3]) -> f64 {
    (0..p.len()).map(|i| p[i].cross(p[(i + 1) % p.len()]).z).sum::<f64>() / 2.0
}

fn inside(p: Vec3, of: &[Vec3]) -> bool {
    let mut odd = false;
    for i in 0..of.len() {
        let (a, b) = (of[i], of[(i + 1) % of.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            odd = !odd;
        }
    }
    odd
}

pub fn pieces(text: &str, unit: Option<f64>, thick: Option<f64>) -> R<Vec<Piece>> {
    let (loops, open) = outlines(text, unit)?;
    if loops.is_empty() {
        return Err(KernelError::new(format!("the DXF file has no closed outline: its {open} lines do not join up")).kind(FaultKind::NoSolids).hint("join the lines of the outline in the program it is from"));
    }
    let Some(h) = thick.filter(|h| *h > 0.0) else {
        return Err(KernelError::new("the file is a flat outline and does not say how thick the part is").kind(FaultKind::NoSolids).hint("give its thickness, e.g. `h: 3`"));
    };
    let shapes: Vec<(Vec<Run>, Vec<Vec3>)> = loops.into_iter().map(|l| { let p = polygon(&l); (l, p) }).collect();
    let around: Vec<Vec<usize>> = (0..shapes.len()).map(|i| {
        let mut o: Vec<usize> = (0..shapes.len()).filter(|&j| i != j && area(&shapes[j].1).abs() > area(&shapes[i].1).abs() && inside(shapes[i].1[0], &shapes[j].1)).collect();
        o.sort_by(|a, b| area(&shapes[*a].1).abs().total_cmp(&area(&shapes[*b].1).abs()));
        o
    }).collect();
    let mut out = vec![];
    for i in 0..shapes.len() {
        if around[i].len() % 2 == 1 {
            continue;
        }
        let holes = (0..shapes.len()).filter(|&j| around[j].len() % 2 == 1 && around[j][0] == i);
        let text = plate(std::iter::once(i).chain(holes).map(|j| shapes[j].0.as_slice()), h);
        out.push(Piece { text, places: vec![Frame::WORLD], ..Default::default() });
    }
    if open > 0 {
        out[0].note = Some(format!("{open} lines that close no outline left out"));
    }
    Ok(out)
}

/// A plate from its outline and its holes.
fn plate<'a>(loops: impl Iterator<Item = &'a [Run]>, h: f64) -> R<String> {
    let mut p = P21::default();
    let up = Frame { origin: Vec3::Z * h, ..Frame::WORLD };
    let (mut faces, mut top, mut bottom) = (vec![], vec![], vec![]);
    for (k, l) in loops.enumerate() {
        // The face is on the left: round the outline one way, round holes the other.
        let mut l = l.to_vec();
        if (area(&polygon(&l)) > 0.0) != (k == 0) {
            l = l.into_iter().rev().map(Run::turned).collect();
        }
        // (A lone circle stands on one corner.)
        let n = l.len();
        let at: Vec<Vec3> = l.iter().map(|r| r.at(0.0)).collect();
        let lo: Vec<u32> = at.iter().map(|q| p.vertex(*q)).collect();
        let hi: Vec<u32> = at.iter().map(|q| p.vertex(up.to_world(*q))).collect();
        let posts: Vec<u32> = (0..n).map(|i| { let c = p.line(at[i], Vec3::Z); p.edge(lo[i], hi[i], c, true) }).collect();
        let (mut round_top, mut round_bottom) = (vec![], vec![]);
        for (i, r) in l.iter().enumerate() {
            let j = (i + 1) % n;
            let edge = |p: &mut P21, r: &Run, v: &[u32]| -> R<u32> {
                let c = r.cv.write(p)?;
                Ok(if r.forward { p.edge(v[i], v[j], c, true) } else { p.edge(v[j], v[i], c, true) })
            };
            let (a, b) = (edge(&mut p, r, &lo)?, edge(&mut p, &r.moved(&up), &hi)?);
            let side = Sf::Extruded(Box::new(r.cv.clone()), Vec3::Z).write(&mut p)?;
            let f = r.forward;
            let bd = p.bound(&[(a, f), (posts[j], true), (b, !f), (posts[i], false)], true);
            faces.push(p.face(&[bd], side, f));
            round_top.push((b, f));
            round_bottom.push((a, !f));
        }
        round_bottom.reverse();
        top.push(p.bound(&round_top, k == 0));
        bottom.push(p.bound(&round_bottom, k == 0));
    }
    let (t, b) = (p.plane(&up), p.plane(&Frame::WORLD));
    faces.push(p.face(&top, t, true));
    faces.push(p.face(&bottom, b, false));
    p.solid(&[faces]);
    Ok(p.text())
}
