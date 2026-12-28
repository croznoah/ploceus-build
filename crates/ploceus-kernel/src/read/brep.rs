//! OpenCascade's own files of shapes (`.brep`, `.brp`: FreeCAD, CadQuery, build123d, Salome),
//! written out as STEP for the one reader of solids. The text form, of all three versions.

use super::Piece;
use super::geo::{Cv, Sf, opened};
use super::p21::P21;
use crate::{FaultKind, KernelError};
use ploceus_geom::{Frame, Vec3, v3};
use std::collections::{BTreeMap, HashMap};

type R<T> = Result<T, KernelError>;

fn bad<T>(m: impl Into<String>) -> R<T> {
    Err(KernelError::new(m).kind(FaultKind::Unreadable))
}

struct Words<'a> {
    w: Vec<&'a str>,
    i: usize,
}

impl<'a> Words<'a> {
    fn next(&mut self) -> R<&'a str> {
        self.i += 1;
        self.w.get(self.i - 1).copied().map_or_else(|| bad("the BREP file ends before all of its shapes"), Ok)
    }
    fn num(&mut self) -> R<f64> {
        let w = self.next()?;
        w.parse().or_else(|_| bad(format!("the BREP file has `{w}` where a number goes")))
    }
    fn int(&mut self) -> R<usize> {
        Ok(self.num()?.max(0.0) as usize)
    }
    fn vec(&mut self) -> R<Vec3> {
        Ok(v3(self.num()?, self.num()?, self.num()?))
    }
    fn to(&mut self, word: &str) -> R<usize> {
        while self.next()? != word {}
        self.int()
    }
    /// A place and its axes: where, z, x, y. Whether they are left-handed.
    fn frame(&mut self) -> R<(Frame, bool)> {
        let (o, z, x, y) = (self.vec()?, self.vec()?, self.vec()?, self.vec()?);
        Ok((Frame::new(o, z, x), z.cross(x).dot(y) < 0.0))
    }
    fn knots(&mut self, n: usize) -> R<Vec<(f64, usize)>> {
        (0..n).map(|_| Ok((self.num()?, self.int()?))).collect()
    }
    /// Poles, each with its weight behind it when `rational`.
    fn poles(&mut self, n: usize, rational: bool) -> R<(Vec<Vec3>, Vec<f64>)> {
        let (mut p, mut w) = (vec![], vec![]);
        for _ in 0..n {
            p.push(self.vec()?);
            if rational {
                w.push(self.num()?);
            }
        }
        Ok((p, w))
    }

    fn curve(&mut self) -> R<Cv> {
        // (Seen with its axes left-handed, a circle turns the other way about its normal.)
        let turned = |(f, left): (Frame, bool)| if left { Frame::new(f.origin, -f.z, f.x) } else { f };
        Ok(match self.int()? {
            1 => Cv::Line(self.vec()?, self.vec()?),
            2 => Cv::Circle(turned(self.frame()?), self.num()?),
            3 => Cv::Ellipse(turned(self.frame()?), self.num()?, self.num()?),
            4 => Cv::Parabola(turned(self.frame()?), self.num()?),
            5 => Cv::Hyperbola(turned(self.frame()?), self.num()?, self.num()?),
            6 => {
                let (rational, deg) = (self.int()? == 1, self.int()?);
                let (poles, w) = self.poles(deg + 1, rational)?;
                Cv::Spline { deg, knots: [vec![0.0; deg + 1], vec![1.0; deg + 1]].concat(), poles, w }
            }
            7 => {
                let (rational, closed, deg, n, k) = (self.int()? == 1, self.int()? == 1, self.int()?, self.int()?, self.int()?);
                let (mut poles, mut w) = self.poles(n, rational)?;
                let ks = self.knots(k)?;
                let knots = flat(deg, closed, &ks, n)?;
                wrap(&mut poles, knots.1);
                wrap(&mut w, if rational { knots.1 } else { 0 });
                Cv::Spline { deg, knots: knots.0, poles, w }
            }
            8 => {
                let (a, b) = (self.num()?, self.num()?);
                Cv::Part(Box::new(self.curve()?), a, b)
            }
            _ => return Err(KernelError::new("a curve in the BREP file is an offset of another, which Ploceus does not read").kind(FaultKind::Unsupported).hint("export the part as STEP")),
        })
    }

    /// A surface, and whether its normal is the other way from the same one's in STEP.
    fn surface(&mut self) -> R<(Sf, bool)> {
        Ok(match self.int()? {
            1 => {
                let (f, left) = self.frame()?;
                (Sf::Plane(f), left)
            }
            2 => {
                let (f, left) = self.frame()?;
                (Sf::Cylinder(f, self.num()?), left)
            }
            3 => {
                let (f, left) = self.frame()?;
                (Sf::Cone(f, self.num()?, self.num()?), left)
            }
            4 => {
                let (f, left) = self.frame()?;
                (Sf::Sphere(f, self.num()?), left)
            }
            5 => {
                let (f, left) = self.frame()?;
                (Sf::Torus(f, self.num()?, self.num()?), left)
            }
            6 => {
                let d = self.vec()?;
                (Sf::Extruded(Box::new(self.curve()?), d), false)
            }
            7 => {
                let (o, d) = (self.vec()?, self.vec()?);
                (Sf::Revolved(Box::new(self.curve()?), o, d), false)
            }
            8 => {
                let (ru, rv, du, dv) = (self.int()? == 1, self.int()? == 1, self.int()?, self.int()?);
                let (poles, w) = self.poles((du + 1) * (dv + 1), ru || rv)?;
                let ends = |d: usize| [vec![0.0; d + 1], vec![1.0; d + 1]].concat();
                (Sf::Spline { du, dv, ku: ends(du), kv: ends(dv), nv: dv + 1, poles, w }, false)
            }
            9 => {
                let (ru, rv, cu, cv) = (self.int()? == 1, self.int()? == 1, self.int()? == 1, self.int()? == 1);
                let (du, dv, nu, nv, ku, kv) = (self.int()?, self.int()?, self.int()?, self.int()?, self.int()?, self.int()?);
                let rational = ru || rv;
                let (poles, w) = self.poles(nu.saturating_mul(nv).min(self.w.len()), rational)?;
                let (ku, kv) = (self.knots(ku)?, self.knots(kv)?);
                let (ku, more_u) = flat(du, cu, &ku, nu)?;
                let (kv, more_v) = flat(dv, cv, &kv, nv)?;
                let (mut ps, mut ws) = (vec![], vec![]);
                for i in 0..nu + more_u {
                    for j in 0..nv + more_v {
                        let at = (i % nu) * nv + j % nv;
                        ps.push(poles[at]);
                        if rational {
                            ws.push(w[at]);
                        }
                    }
                }
                (Sf::Spline { du, dv, ku, kv, nv: nv + more_v, poles: ps, w: ws }, false)
            }
            10 => {
                for _ in 0..4 {
                    self.num()?;
                }
                self.surface()?
            }
            11 => {
                let d = self.num()?;
                let (s, left) = self.surface()?;
                (Sf::Offset(Box::new(s), if left { -d } else { d }), left)
            }
            _ => return Err(KernelError::new("a surface in the BREP file is of a kind Ploceus does not read").kind(FaultKind::Unsupported).hint("export the part as STEP")),
        })
    }
}

fn wrap<T: Copy>(l: &mut Vec<T>, more: usize) {
    let n = l.len();
    (0..more).for_each(|i| l.push(l[i % n]));
}

/// Knots one by one, and how many of the poles come again after the last.
fn flat(deg: usize, closed: bool, k: &[(f64, usize)], poles: usize) -> R<(Vec<f64>, usize)> {
    if k.len() < 2 || deg == 0 {
        return bad("a B-spline in the BREP file has no knots");
    }
    let (more, all) = if closed { opened(deg, k) } else { (0, k.iter().flat_map(|(k, m)| std::iter::repeat_n(*k, *m)).collect()) };
    if all.len() != poles + more + deg + 1 {
        return bad("a B-spline in the BREP file has knots that do not match its poles");
    }
    Ok((all, more))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Vertex,
    Edge,
    Wire,
    Face,
    Shell,
    Solid,
    Group,
}

struct Shape {
    kind: Kind,
    point: Vec3,
    /// An edge's curve: which, where, from and to.
    curve: Option<(usize, usize, f64, f64)>,
    degenerate: bool,
    surface: Option<(usize, usize)>,
    /// Forward or reversed (or neither, for what is only inside), which, and where.
    of: Vec<(u8, usize, usize)>,
}

struct File {
    places: Vec<Frame>,
    curves: Vec<Cv>,
    surfaces: Vec<(Sf, bool)>,
    shapes: Vec<Shape>,
    top: Vec<(u8, usize, usize)>,
}

pub fn inverse(f: &Frame) -> Frame {
    let o = f.dir_to_local(-f.origin);
    Frame { origin: o, x: v3(f.x.x, f.y.x, f.z.x), y: v3(f.x.y, f.y.y, f.z.y), z: v3(f.x.z, f.y.z, f.z.z) }
}

fn parse(text: &str) -> R<File> {
    let Some(v) = text.get(..text.len().min(200)).or(text.get(..100)).and_then(|h| h.find("CASCADE Topology V").and_then(|i| h.as_bytes().get(i + 18).copied())) else {
        return Err(KernelError::new("this is not a BREP file in OpenCascade's text form").kind(FaultKind::Unreadable).hint("a binary one (.bin, .bbrep) has to be written again as text, or as STEP"));
    };
    let mut w = Words { w: text.split_ascii_whitespace().collect(), i: 0 };
    let n = w.to("Locations")?;
    // (The first is where things are anyway.)
    let mut places = vec![Frame::WORLD];
    for _ in 0..n {
        if w.int()? == 1 {
            let mut m = [0.0; 12];
            for x in &mut m {
                *x = w.num()?;
            }
            let c = |k: usize| v3(m[k], m[4 + k], m[8 + k]);
            let (x, y, z) = (c(0), c(1), c(2));
            if (x.length() - 1.0).abs() > 1e-6 || (x.cross(y) - z).length() > 1e-6 {
                return Err(KernelError::new("a shape in the BREP file is placed scaled or mirrored, which Ploceus does not read").kind(FaultKind::Unsupported).hint("export the part as STEP"));
            }
            places.push(Frame::new(c(3), z, x));
        } else {
            let mut f = Frame::WORLD;
            loop {
                let k = w.int()?;
                if k == 0 {
                    break;
                }
                let (times, Some(p)) = (w.num()? as i64, places.get(k).copied()) else { return bad("the BREP file places a shape by a place that is not there") };
                let p = if times < 0 { inverse(&p) } else { p };
                (0..times.unsigned_abs().min(64)).for_each(|_| f = f.compose(&p));
            }
            places.push(f);
        }
    }
    let n = w.to("Curves")?;
    let curves = (0..n).map(|_| w.curve()).collect::<R<Vec<_>>>()?;
    let n = w.to("Surfaces")?;
    let surfaces = (0..n).map(|_| w.surface()).collect::<R<Vec<_>>>()?;
    let n = w.to("TShapes")?;
    let link = |s: &str, at: usize| -> R<(u8, usize, usize)> {
        let k: usize = s.get(1..).and_then(|k| k.parse().ok()).filter(|k| *k >= 1 && *k <= n).map_or_else(|| bad("the BREP file has a shape made of one that is not there"), Ok)?;
        Ok((s.as_bytes()[0], n - k, at))
    };
    let mut shapes = Vec::with_capacity(n.min(1 << 20));
    for _ in 0..n {
        let kind = match w.next()? {
            "Ve" => Kind::Vertex,
            "Ed" => Kind::Edge,
            "Wi" => Kind::Wire,
            "Fa" => Kind::Face,
            "Sh" => Kind::Shell,
            "So" => Kind::Solid,
            "CS" | "Co" => Kind::Group,
            k => return bad(format!("the BREP file has a shape of an unknown kind, `{k}`")),
        };
        let mut s = Shape { kind, point: Vec3::ZERO, curve: None, degenerate: false, surface: None, of: vec![] };
        match kind {
            Kind::Vertex => {
                w.num()?;
                s.point = w.vec()?;
                loop {
                    w.num()?;
                    match w.int()? {
                        0 => break,
                        1 => w.i += 2,
                        _ => w.i += 3,
                    }
                }
            }
            Kind::Edge => {
                w.i += 3;
                s.degenerate = w.int()? == 1;
                // (Version 2 has the ends of what it draws on a face, too.)
                let ends = if v == b'2' { 4 } else { 0 };
                loop {
                    match w.int()? {
                        0 => break,
                        1 => {
                            let c = (w.int()?, w.int()?, w.num()?, w.num()?);
                            if c.0 > 0 {
                                s.curve.get_or_insert(c);
                            }
                        }
                        2 => w.i += 5 + ends,
                        3 => {
                            // How smooth it is stands right behind a number, or by itself.
                            w.i += 1;
                            if !w.next()?.contains(|c: char| c.is_ascii_alphabetic()) {
                                w.i += 1;
                            }
                            w.i += 4 + ends;
                        }
                        4 => w.i += 5,
                        5 => w.i += 2,
                        6 => w.i += 3,
                        7 => w.i += 4,
                        k => return bad(format!("the BREP file has an edge drawn in an unknown way ({k})")),
                    }
                }
            }
            Kind::Face => {
                w.i += 2;
                s.surface = Some((w.int()?, w.int()?));
                if w.w.get(w.i) == Some(&"2") {
                    w.i += 2;
                }
            }
            _ => {}
        }
        // Flags, then what it is made of.
        w.next()?;
        loop {
            match w.next()? {
                "*" => break,
                k => {
                    let at = w.int()?;
                    s.of.push(link(k, at)?);
                }
            }
        }
        shapes.push(s);
    }
    let mut top = vec![];
    while let Some(k) = w.w.get(w.i).copied() {
        w.i += 1;
        if !k.starts_with(['+', '-', 'i', 'e']) {
            break;
        }
        let at = w.int()?;
        top.push(link(k, at)?);
    }
    if top.is_empty() && !shapes.is_empty() {
        top.push((b'+', shapes.len() - 1, 0));
    }
    Ok(File { places, curves, surfaces, shapes, top })
}

type Key = (usize, [i64; 9]);

fn key(i: usize, f: &Frame) -> Key {
    (i, [f.origin.x, f.origin.y, f.origin.z, f.x.x, f.x.y, f.x.z, f.z.x, f.z.y, f.z.z].map(|x| (x * 1e7).round() as i64))
}

struct Writer<'a> {
    f: &'a File,
    p: P21,
    verts: HashMap<Key, u32>,
    edges: HashMap<Key, u32>,
}

impl Writer<'_> {
    fn place(&self, at: &Frame, k: usize) -> R<Frame> {
        match self.f.places.get(k) {
            Some(_) if k == 0 => Ok(*at),
            Some(p) => Ok(at.compose(p)),
            None => bad("the BREP file places a shape by a place that is not there"),
        }
    }

    /// An edge's ends, first and last along its curve.
    fn ends(&self, e: usize, at: &Frame) -> R<Option<[(Key, Vec3); 2]>> {
        let of = |way: u8| self.f.shapes[e].of.iter().find(|v| v.0 == way);
        let (Some(a), Some(b)) = (of(b'+'), of(b'-')) else { return Ok(None) };
        let end = |v: &(u8, usize, usize)| -> R<(Key, Vec3)> {
            let f = self.place(at, v.2)?;
            let p = f.to_world(self.f.shapes[v.1].point);
            Ok(((v.1, key(0, &Frame { origin: p, ..Frame::WORLD }).1), p))
        };
        Ok(Some([end(a)?, end(b)?]))
    }

    fn edge(&mut self, e: usize, at: &Frame) -> R<u32> {
        let k = key(e, at);
        if let Some(n) = self.edges.get(&k) {
            return Ok(*n);
        }
        let s = &self.f.shapes[e];
        let Some((c, place, t0, t1)) = s.curve else { return Err(KernelError::new("an edge in the BREP file is drawn only on its face, not in space").kind(FaultKind::Unsupported).hint("export the part as STEP")) };
        let Some(ends) = self.ends(e, at)? else { return bad("an edge in the BREP file has no ends") };
        let Some(curve) = self.f.curves.get(c - 1) else { return bad("an edge in the BREP file has a curve that is not there") };
        let curve = curve.moved(&self.place(at, place)?).piece(t0, t1).write(&mut self.p)?;
        let [a, b] = ends.map(|(k, p)| *self.verts.entry(k).or_insert_with(|| self.p.vertex(p)));
        let n = self.p.edge(a, b, curve, true);
        self.edges.insert(k, n);
        Ok(n)
    }

    fn face(&mut self, i: usize, at: &Frame, forward: bool) -> R<u32> {
        let s = &self.f.shapes[i];
        let (n, place) = s.surface.unwrap_or_default();
        let Some((surface, left)) = n.checked_sub(1).and_then(|n| self.f.surfaces.get(n)) else { return bad("a face in the BREP file has a surface that is not there") };
        let sid = surface.moved(&self.place(at, place)?).write(&mut self.p)?;
        let mut bounds = vec![];
        for (way, wi, wp) in &s.of {
            if self.f.shapes[*wi].kind != Kind::Wire || !matches!(way, b'+' | b'-') {
                continue;
            }
            let wf = self.place(at, *wp)?;
            let along = (*way == b'+') == forward;
            // The edges in use, each with its ends the way it is run.
            let mut left = vec![];
            for (ew, ei, ep) in &self.f.shapes[*wi].of {
                if self.f.shapes[*ei].degenerate || !matches!(ew, b'+' | b'-') {
                    continue;
                }
                let ef = self.place(&wf, *ep)?;
                let fwd = (*ew == b'+') == along;
                let Some([a, b]) = self.ends(*ei, &ef)? else { return bad("an edge in the BREP file has no ends") };
                left.push((*ei, ef, fwd, if fwd { (a.0, b.0) } else { (b.0, a.0) }));
            }
            if !along {
                left.reverse();
            }
            // One after another (they may be in any order).
            let mut run = vec![];
            let mut end: Option<Key> = None;
            while !left.is_empty() {
                // (A closed one where they stand goes before the next one on: it is not passed again.)
                let from = |e: Key| left.iter().position(|x| x.3 == (e, e)).or(left.iter().position(|x| x.3.0 == e));
                let k = end.and_then(from).unwrap_or(0);
                let (e, f, fwd, (_, b)) = left.remove(k);
                left.rotate_left(k);
                end = Some(b);
                run.push((self.edge(e, &f)?, fwd));
            }
            if !run.is_empty() {
                bounds.push(self.p.bound(&run, bounds.is_empty()));
            }
        }
        Ok(self.p.face(&bounds, sid, forward != *left))
    }

    /// The faces under a shape.
    fn faces(&mut self, i: usize, at: &Frame, forward: bool, deep: usize, out: &mut Vec<u32>) -> R<()> {
        if deep > 64 {
            return bad("the BREP file has a shape that is made of itself");
        }
        if self.f.shapes[i].kind == Kind::Face {
            out.push(self.face(i, at, forward)?);
            return Ok(());
        }
        for (way, k, p) in &self.f.shapes[i].of {
            if matches!(way, b'+' | b'-') && self.f.shapes[*k].kind != Kind::Edge && self.f.shapes[*k].kind != Kind::Vertex {
                let f = self.place(at, *p)?;
                self.faces(*k, &f, (*way == b'+') == forward, deep + 1, out)?;
            }
        }
        Ok(())
    }
}

/// The solids of a file, each written once with everywhere it is; and shells that no solid has.
pub fn pieces(text: &str) -> R<Vec<Piece>> {
    let f = parse(text)?;
    // Where every solid is.
    let mut found: Vec<(usize, Vec<Frame>)> = vec![];
    let mut index: BTreeMap<usize, usize> = BTreeMap::new();
    let mut todo: Vec<(usize, Frame, usize)> = vec![];
    let origin = |at: &Frame, k: usize| f.places.get(k).map_or_else(|| bad("the BREP file places a shape by a place that is not there"), |p| Ok(if k == 0 { *at } else { at.compose(p) }));
    for t in f.top.iter().rev() {
        todo.push((t.1, origin(&Frame::WORLD, t.2)?, 0));
    }
    while let Some((i, at, deep)) = todo.pop() {
        if deep > 64 || found.len() > 100_000 {
            return bad("the BREP file has a shape that is made of itself");
        }
        match f.shapes[i].kind {
            Kind::Solid | Kind::Shell | Kind::Face => {
                let k = *index.entry(i).or_insert_with(|| {
                    found.push((i, vec![]));
                    found.len() - 1
                });
                found[k].1.push(at);
            }
            Kind::Group => {
                for (_, k, p) in f.shapes[i].of.iter().rev() {
                    todo.push((*k, origin(&at, *p)?, deep + 1));
                }
            }
            _ => {}
        }
    }
    // (Loose faces and shells next to solids are drawings on the side.)
    if found.iter().any(|x| f.shapes[x.0].kind == Kind::Solid) {
        found.retain(|x| f.shapes[x.0].kind == Kind::Solid);
    }
    let loose: Vec<(usize, Vec<Frame>)> = found.iter().filter(|x| f.shapes[x.0].kind == Kind::Face).cloned().collect();
    found.retain(|x| f.shapes[x.0].kind != Kind::Face);
    let mut out: Vec<Piece> = vec![];
    for (i, places) in &found {
        let mut w = Writer { f: &f, p: P21::default(), verts: HashMap::new(), edges: HashMap::new() };
        let text = (|| {
            if f.shapes[*i].kind == Kind::Shell {
                let mut faces = vec![];
                w.faces(*i, &Frame::WORLD, true, 0, &mut faces)?;
                w.p.surfaces(&faces);
                return Ok(w.p.text());
            }
            let mut shells = vec![];
            for (way, k, p) in &f.shapes[*i].of {
                if f.shapes[*k].kind != Kind::Shell || !matches!(way, b'+' | b'-') {
                    continue;
                }
                let mut faces = vec![];
                let at = w.place(&Frame::WORLD, *p)?;
                w.faces(*k, &at, *way == b'+', 0, &mut faces)?;
                shells.push(faces);
            }
            w.p.solid(&shells);
            Ok(w.p.text())
        })();
        out.push(Piece { text, places: places.clone(), loose: (f.shapes[*i].kind == Kind::Shell).then_some(0), ..Default::default() });
    }
    if !loose.is_empty() {
        let mut w = Writer { f: &f, p: P21::default(), verts: HashMap::new(), edges: HashMap::new() };
        let text = (|| {
            let mut faces = vec![];
            for (i, at) in &loose {
                for at in at {
                    faces.push(w.face(*i, at, true)?);
                }
            }
            w.p.surfaces(&faces);
            Ok(w.p.text())
        })();
        out.push(Piece { text, places: vec![Frame::WORLD], loose: Some(0), ..Default::default() });
    }
    Ok(out)
}
