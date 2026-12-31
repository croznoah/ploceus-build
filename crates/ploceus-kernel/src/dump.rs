//! A lossless text form of a [`Body`]: every surface, curve, pcurve, vertex, edge, loop and face
//! with its tag, numbers written so they read back to the same bits. For reproducing a kernel
//! problem without the language: `ploceus explain` writes the operands of a failed operation in
//! this form, and a kernel test loads them back with [`load`].
//!
//! ```text
//! ploceus-brep 1
//! surfaces 2
//! plane 0 0 0  1 0 0  0 1 0  0 0 1
//! cyl 0 0 0  1 0 0  0 1 0  0 0 1  5
//! vertices 1
//! 0 0 0 1e-6
//! ...
//! ```
//!
//! The file is a stream of whitespace-separated tokens (strings are quoted); the line breaks
//! and section names are there for people reading it, and are checked when it is read.

use crate::topo::{Body, Coedge, CoedgeId, Edge, EdgeId, Face, FaceId, Loop, LoopId, Shell, ShellId, SurfId, Tag, Vertex, VertexId};
use ploceus_geom::curve::Section;
use ploceus_geom::nurbs::{SplineCurve, SplineSurface};
use ploceus_geom::pcurve::Track;
use ploceus_geom::{Curve, Frame, PCurve, Surface, Vec2, Vec3};
use std::fmt::Write as _;
use std::sync::Arc;

const HEADER: &str = "ploceus-brep 1";

/// The body as text ([`load`] reads it back to an equal body).
pub fn save(b: &Body) -> String {
    let mut w = W(String::new());
    w.0.push_str(HEADER);
    w.nl();
    w.word("surfaces");
    w.int(b.surfaces.len());
    w.nl();
    for s in &b.surfaces {
        w.surface(s);
        w.nl();
    }
    w.word("vertices");
    w.int(b.vertices.len());
    w.nl();
    for v in &b.vertices {
        w.vec3(v.point);
        w.num(v.tol);
        w.nl();
    }
    w.word("edges");
    w.int(b.edges.len());
    w.nl();
    for e in &b.edges {
        w.int(e.start.ix());
        w.int(e.end.ix());
        w.num(e.t0);
        w.num(e.t1);
        w.num(e.tol);
        w.curve(&e.curve);
        w.nl();
    }
    w.word("coedges");
    w.int(b.coedges.len());
    w.nl();
    for c in &b.coedges {
        w.int(c.edge.ix());
        w.int(c.forward as usize);
        w.int(c.loop_.ix());
        w.pcurve(&c.pcurve);
        w.nl();
    }
    w.word("loops");
    w.int(b.loops.len());
    w.nl();
    for l in &b.loops {
        w.int(l.face.ix());
        w.ints(l.coedges.iter().map(|c| c.ix()));
        w.nl();
    }
    w.word("faces");
    w.int(b.faces.len());
    w.nl();
    for f in &b.faces {
        w.int(f.surface.ix());
        w.int(f.sense as usize);
        w.int(f.shell.ix());
        w.ints(f.loops.iter().map(|l| l.ix()));
        w.tag(&f.tag);
        w.int(f.merged.len());
        for t in &f.merged {
            w.tag(t);
        }
        w.nl();
    }
    w.word("shells");
    w.int(b.shells.len());
    w.nl();
    for s in &b.shells {
        w.ints(s.faces.iter().map(|f| f.ix()));
        w.nl();
    }
    // (Only of a body that has any: the file of any other is as it always was.)
    if !b.made.is_empty() {
        w.word("made");
        w.int(b.made.len());
        w.nl();
        for m in &b.made {
            w.tag(&m.tag);
            w.int(m.left.len());
            for rings in std::iter::once(&m.rings).chain(&m.left) {
                w.int(rings.len());
                for r in rings.iter() {
                    w.int(r.len());
                    r.iter().for_each(|q| w.vec3(*q));
                }
            }
            w.nl();
        }
    }
    w.word("end");
    w.nl();
    w.0
}

/// Reads [`save`]'s text back. The error says where the text stopped making sense.
pub fn load(text: &str) -> Result<Body, String> {
    let mut r = R { toks: tokens(text)?, at: 0 };
    for h in HEADER.split(' ') {
        r.expect(h)?;
    }
    let mut b = Body::default();
    r.expect("surfaces")?;
    for _ in 0..r.int()? {
        b.surfaces.push(r.surface()?);
    }
    r.expect("vertices")?;
    for _ in 0..r.int()? {
        let point = r.vec3()?;
        b.vertices.push(Vertex { point, tol: r.num()? });
    }
    r.expect("edges")?;
    for _ in 0..r.int()? {
        let (start, end) = (VertexId(r.int()? as u32), VertexId(r.int()? as u32));
        let (t0, t1, tol) = (r.num()?, r.num()?, r.num()?);
        b.edges.push(Edge { curve: r.curve()?, t0, t1, start, end, tol });
    }
    r.expect("coedges")?;
    for _ in 0..r.int()? {
        let edge = EdgeId(r.int()? as u32);
        let forward = r.int()? != 0;
        let loop_ = LoopId(r.int()? as u32);
        b.coedges.push(Coedge { edge, forward, pcurve: r.pcurve()?, loop_ });
    }
    r.expect("loops")?;
    for _ in 0..r.int()? {
        let face = FaceId(r.int()? as u32);
        b.loops.push(Loop { face, coedges: r.ints()?.into_iter().map(|i| CoedgeId(i as u32)).collect() });
    }
    r.expect("faces")?;
    for _ in 0..r.int()? {
        let surface = SurfId(r.int()? as u32);
        let sense = r.int()? != 0;
        let shell = ShellId(r.int()? as u32);
        let loops = r.ints()?.into_iter().map(|i| LoopId(i as u32)).collect();
        let tag = r.tag()?;
        let mut merged = Vec::new();
        for _ in 0..r.int()? {
            merged.push(r.tag()?);
        }
        b.faces.push(Face { surface, sense, loops, shell, tag, merged });
    }
    r.expect("shells")?;
    for _ in 0..r.int()? {
        b.shells.push(Shell { faces: r.ints()?.into_iter().map(|i| FaceId(i as u32)).collect() });
    }
    let at = r.at;
    if r.expect("made").is_err() {
        r.at = at;
    } else {
        for _ in 0..r.int()? {
            let tag = r.tag()?;
            let n = r.int()?;
            let mut all = Vec::new();
            for _ in 0..=n {
                let mut rings = Vec::new();
                for _ in 0..r.int()? {
                    let n = r.int()?;
                    rings.push((0..n).map(|_| r.vec3()).collect::<Result<Vec<_>, _>>()?);
                }
                all.push(Arc::new(rings));
            }
            b.made.push(crate::topo::Made { tag, rings: all.remove(0), left: all });
        }
    }
    r.expect("end")?;
    check_ids(&b)?;
    Ok(b)
}

/// Every id in range, so a damaged file is an error here and not a panic in the kernel.
fn check_ids(b: &Body) -> Result<(), String> {
    let bad = |what: &str, i: usize, n: usize| if i < n { Ok(()) } else { Err(format!("{what} {i} out of range (there are {n})")) };
    for e in &b.edges {
        bad("vertex", e.start.ix(), b.vertices.len())?;
        bad("vertex", e.end.ix(), b.vertices.len())?;
    }
    for c in &b.coedges {
        bad("edge", c.edge.ix(), b.edges.len())?;
        bad("loop", c.loop_.ix(), b.loops.len())?;
    }
    for l in &b.loops {
        bad("face", l.face.ix(), b.faces.len())?;
        for c in &l.coedges {
            bad("coedge", c.ix(), b.coedges.len())?;
        }
    }
    for f in &b.faces {
        bad("surface", f.surface.ix(), b.surfaces.len())?;
        bad("shell", f.shell.ix(), b.shells.len())?;
        for l in &f.loops {
            bad("loop", l.ix(), b.loops.len())?;
        }
    }
    for s in &b.shells {
        for f in &s.faces {
            bad("face", f.ix(), b.faces.len())?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Writing

struct W(String);

impl W {
    fn sep(&mut self) {
        if !self.0.is_empty() && !self.0.ends_with('\n') && !self.0.ends_with(' ') {
            self.0.push(' ');
        }
    }
    fn nl(&mut self) {
        while self.0.ends_with(' ') {
            self.0.pop();
        }
        self.0.push('\n');
    }
    fn word(&mut self, s: &str) {
        self.sep();
        self.0.push_str(s);
    }
    /// `{:?}` of an f64 is the shortest text that reads back to the same bits.
    fn num(&mut self, x: f64) {
        self.sep();
        if x == x.trunc() && x.abs() < 1e15 {
            let _ = write!(self.0, "{}", x as i64);
            if x == 0.0 && x.is_sign_negative() {
                self.0.truncate(self.0.len() - 1);
                self.0.push_str("-0");
            }
        } else {
            let _ = write!(self.0, "{x:?}");
        }
    }
    fn int(&mut self, i: usize) {
        self.sep();
        let _ = write!(self.0, "{i}");
    }
    fn ints(&mut self, it: impl ExactSizeIterator<Item = usize>) {
        self.int(it.len());
        for i in it {
            self.int(i);
        }
    }
    fn nums(&mut self, xs: &[f64]) {
        self.int(xs.len());
        for &x in xs {
            self.num(x);
        }
    }
    fn vec3(&mut self, v: Vec3) {
        self.num(v.x);
        self.num(v.y);
        self.num(v.z);
    }
    fn vec2(&mut self, v: Vec2) {
        self.num(v.x);
        self.num(v.y);
    }
    fn vec3s(&mut self, vs: &[Vec3]) {
        self.int(vs.len());
        for &v in vs {
            self.vec3(v);
        }
    }
    fn frame(&mut self, f: &Frame) {
        self.vec3(f.origin);
        self.vec3(f.x);
        self.vec3(f.y);
        self.vec3(f.z);
    }
    fn string(&mut self, s: &str) {
        self.sep();
        self.0.push('"');
        for c in s.chars() {
            match c {
                '"' => self.0.push_str("\\\""),
                '\\' => self.0.push_str("\\\\"),
                '\n' => self.0.push_str("\\n"),
                c => self.0.push(c),
            }
        }
        self.0.push('"');
    }
    fn tag(&mut self, t: &Tag) {
        self.string(&t.feature);
        self.string(&t.role);
        self.int(t.instance as usize);
    }
    fn surface(&mut self, s: &Surface) {
        match s {
            Surface::Plane { frame } => {
                self.word("plane");
                self.frame(frame);
            }
            Surface::Cylinder { frame, radius } => {
                self.word("cyl");
                self.frame(frame);
                self.num(*radius);
            }
            Surface::Cone { frame, radius, half_angle } => {
                self.word("cone");
                self.frame(frame);
                self.num(*radius);
                self.num(*half_angle);
            }
            Surface::Sphere { frame, radius } => {
                self.word("sphere");
                self.frame(frame);
                self.num(*radius);
            }
            Surface::Torus { frame, major, minor } => {
                self.word("torus");
                self.frame(frame);
                self.num(*major);
                self.num(*minor);
            }
            Surface::Spline(sp) => {
                self.word("spline");
                self.spline_surface(sp);
            }
        }
    }
    fn spline_surface(&mut self, s: &SplineSurface) {
        self.int(s.du);
        self.int(s.dv);
        self.int(s.nu);
        self.int(s.nv);
        self.int(s.closed_u as usize);
        self.int(s.closed_v as usize);
        self.num(s.tol);
        self.nums(&s.ku);
        self.nums(&s.kv);
        self.vec3s(&s.ctrl);
        self.nums(&s.weights);
        match &s.base {
            None => self.word("nobase"),
            Some(b) => {
                self.word("base");
                self.spline_surface(b);
            }
        }
    }
    fn curve(&mut self, c: &Curve) {
        match c {
            Curve::Line { origin, dir } => {
                self.word("line");
                self.vec3(*origin);
                self.vec3(*dir);
            }
            Curve::Circle { frame, radius } => {
                self.word("circle");
                self.frame(frame);
                self.num(*radius);
            }
            Curve::Section(s) => {
                self.word("section");
                self.frame(&s.base);
                self.num(s.radius);
                self.num(s.slope);
                self.int((s.branch as i64 + 128) as usize);
                self.num(s.tube);
                self.surface(&s.other);
            }
            Curve::Spline(sp) => {
                self.word("bspline");
                self.int(sp.degree);
                self.int(sp.closed as usize);
                self.num(sp.tol);
                self.nums(&sp.knots);
                self.vec3s(&sp.ctrl);
                self.nums(&sp.weights);
            }
        }
    }
    fn pcurve(&mut self, p: &PCurve) {
        match p {
            PCurve::Line { origin, dir } => {
                self.word("pline");
                self.vec2(*origin);
                self.vec2(*dir);
            }
            PCurve::Circle { center, ax, ay } => {
                self.word("pcircle");
                self.vec2(*center);
                self.vec2(*ax);
                self.vec2(*ay);
            }
            PCurve::OnSurface { curve, surf, t_c, uv_c, slope, vslope, track } => {
                self.word("on");
                self.num(*t_c);
                self.vec2(*uv_c);
                self.num(*slope);
                self.num(*vslope);
                match track {
                    None => self.word("notrack"),
                    Some(t) => {
                        self.word("track");
                        self.num(t.t0);
                        self.num(t.t1);
                        self.int(t.uv.len());
                        for &p in &t.uv {
                            self.vec2(p);
                        }
                    }
                }
                self.curve(curve);
                self.surface(surf);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// Reading

fn tokens(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut it = text.chars().peekable();
    while let Some(&c) = it.peek() {
        if c.is_whitespace() {
            it.next();
        } else if c == '#' {
            // A comment to the end of the line.
            for c in it.by_ref() {
                if c == '\n' {
                    break;
                }
            }
        } else if c == '"' {
            it.next();
            let mut s = String::from("\"");
            loop {
                match it.next() {
                    None => return Err("a string runs to the end of the file".into()),
                    Some('"') => break,
                    Some('\\') => match it.next() {
                        Some('n') => s.push('\n'),
                        Some(c) => s.push(c),
                        None => return Err("a string runs to the end of the file".into()),
                    },
                    Some(c) => s.push(c),
                }
            }
            out.push(s);
        } else {
            let mut s = String::new();
            while let Some(&c) = it.peek() {
                if c.is_whitespace() {
                    break;
                }
                s.push(c);
                it.next();
            }
            out.push(s);
        }
    }
    Ok(out)
}

struct R {
    toks: Vec<String>,
    at: usize,
}

impl R {
    fn next(&mut self) -> Result<&str, String> {
        let t = self.toks.get(self.at).ok_or_else(|| "the file ends too soon".to_string())?;
        self.at += 1;
        Ok(t)
    }
    fn expect(&mut self, w: &str) -> Result<(), String> {
        let at = self.at;
        let t = self.next()?;
        if t == w { Ok(()) } else { Err(format!("token {at}: expected `{w}`, found `{t}`")) }
    }
    fn num(&mut self) -> Result<f64, String> {
        let at = self.at;
        let t = self.next()?;
        t.parse().map_err(|_| format!("token {at}: expected a number, found `{t}`"))
    }
    fn int(&mut self) -> Result<usize, String> {
        let at = self.at;
        let t = self.next()?;
        t.parse().map_err(|_| format!("token {at}: expected a count or an index, found `{t}`"))
    }
    fn ints(&mut self) -> Result<Vec<usize>, String> {
        let n = self.int()?;
        (0..n).map(|_| self.int()).collect()
    }
    fn nums(&mut self) -> Result<Vec<f64>, String> {
        let n = self.int()?;
        (0..n).map(|_| self.num()).collect()
    }
    fn vec3(&mut self) -> Result<Vec3, String> {
        Ok(Vec3 { x: self.num()?, y: self.num()?, z: self.num()? })
    }
    fn vec2(&mut self) -> Result<Vec2, String> {
        Ok(Vec2 { x: self.num()?, y: self.num()? })
    }
    fn vec3s(&mut self) -> Result<Vec<Vec3>, String> {
        let n = self.int()?;
        (0..n).map(|_| self.vec3()).collect()
    }
    fn frame(&mut self) -> Result<Frame, String> {
        Ok(Frame { origin: self.vec3()?, x: self.vec3()?, y: self.vec3()?, z: self.vec3()? })
    }
    fn string(&mut self) -> Result<String, String> {
        let at = self.at;
        let t = self.next()?;
        t.strip_prefix('"').map(str::to_string).ok_or_else(|| format!("token {at}: expected a quoted string, found `{t}`"))
    }
    fn tag(&mut self) -> Result<Tag, String> {
        Ok(Tag { feature: self.string()?, role: self.string()?, instance: self.int()? as u32 })
    }
    fn surface(&mut self) -> Result<Surface, String> {
        let at = self.at;
        Ok(match self.next()? {
            "plane" => Surface::Plane { frame: self.frame()? },
            "cyl" => Surface::Cylinder { frame: self.frame()?, radius: self.num()? },
            "cone" => Surface::Cone { frame: self.frame()?, radius: self.num()?, half_angle: self.num()? },
            "sphere" => Surface::Sphere { frame: self.frame()?, radius: self.num()? },
            "torus" => Surface::Torus { frame: self.frame()?, major: self.num()?, minor: self.num()? },
            "spline" => Surface::Spline(Arc::new(self.spline_surface()?)),
            t => return Err(format!("token {at}: expected a surface (plane, cyl, cone, sphere, torus, spline), found `{t}`")),
        })
    }
    fn spline_surface(&mut self) -> Result<SplineSurface, String> {
        let (du, dv, nu, nv) = (self.int()?, self.int()?, self.int()?, self.int()?);
        let (cu, cv) = (self.int()? != 0, self.int()? != 0);
        let tol = self.num()?;
        let (ku, kv, ctrl, weights) = (self.nums()?, self.nums()?, self.vec3s()?, self.nums()?);
        let ok = (1..=ploceus_geom::nurbs::MAX_DEG).contains(&du) && (1..=ploceus_geom::nurbs::MAX_DEG).contains(&dv) && ku.len() == nu + du + 1 && kv.len() == nv + dv + 1 && ctrl.len() == nu * nv && (weights.is_empty() || weights.len() == ctrl.len());
        if !ok {
            return Err(format!("token {}: a spline surface whose degrees, knots and control points do not agree", self.at));
        }
        let mut s = SplineSurface::new(du, dv, ku, kv, nu, nv, ctrl, weights, cu, cv, tol);
        let at = self.at;
        match self.next()? {
            "nobase" => {}
            "base" => s.base = Some(Arc::new(self.spline_surface()?)),
            t => return Err(format!("token {at}: expected `base` or `nobase`, found `{t}`")),
        }
        Ok(s)
    }
    fn curve(&mut self) -> Result<Curve, String> {
        let at = self.at;
        Ok(match self.next()? {
            "line" => Curve::Line { origin: self.vec3()?, dir: self.vec3()? },
            "circle" => Curve::Circle { frame: self.frame()?, radius: self.num()? },
            "section" => {
                let base = self.frame()?;
                let (radius, slope) = (self.num()?, self.num()?);
                let branch = (self.int()? as i64 - 128) as i8;
                let tube = self.num()?;
                Curve::Section(Section::new(base, radius, slope, self.surface()?, branch, tube))
            }
            "bspline" => {
                let (degree, closed, tol) = (self.int()?, self.int()? != 0, self.num()?);
                let (knots, ctrl, weights) = (self.nums()?, self.vec3s()?, self.nums()?);
                if !(1..=ploceus_geom::nurbs::MAX_DEG).contains(&degree) || knots.len() != ctrl.len() + degree + 1 || !(weights.is_empty() || weights.len() == ctrl.len()) {
                    return Err(format!("token {}: a spline curve whose degree, knots and control points do not agree", self.at));
                }
                Curve::Spline(Arc::new(SplineCurve::new(degree, knots, ctrl, weights, closed, tol)))
            }
            t => return Err(format!("token {at}: expected a curve (line, circle, section, bspline), found `{t}`")),
        })
    }
    fn pcurve(&mut self) -> Result<PCurve, String> {
        let at = self.at;
        Ok(match self.next()? {
            "pline" => PCurve::Line { origin: self.vec2()?, dir: self.vec2()? },
            "pcircle" => PCurve::Circle { center: self.vec2()?, ax: self.vec2()?, ay: self.vec2()? },
            "on" => {
                let t_c = self.num()?;
                let uv_c = self.vec2()?;
                let (slope, vslope) = (self.num()?, self.num()?);
                let at = self.at;
                let track = match self.next()? {
                    "notrack" => None,
                    "track" => {
                        let (t0, t1) = (self.num()?, self.num()?);
                        let n = self.int()?;
                        let uv = (0..n).map(|_| self.vec2()).collect::<Result<Vec<_>, _>>()?;
                        if uv.is_empty() {
                            return Err(format!("token {at}: a track with no points"));
                        }
                        Some(Arc::new(Track { t0, t1, uv }))
                    }
                    t => return Err(format!("token {at}: expected `track` or `notrack`, found `{t}`")),
                };
                let curve = self.curve()?;
                PCurve::OnSurface { curve, surf: self.surface()?, t_c, uv_c, slope, vslope, track }
            }
            t => return Err(format!("token {at}: expected a pcurve (pline, pcircle, on), found `{t}`")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlendKind, BoolOp, ExtrudeNames, MeshParams, Profile, blend, boolean, check, extrude, mass_props, tessellate};
    use ploceus_geom::v3;

    fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
        extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
    }

    /// Saved, loaded and saved again: the same text, a valid body, the same volume to the bit.
    fn round_trip(b: &Body) {
        let text = save(b);
        let back = load(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(save(&back), text);
        assert!(check(&back).is_valid(), "{:?}", check(&back).problems);
        assert_eq!(mass_props(&back).volume.to_bits(), mass_props(b).volume.to_bits());
        assert_eq!(tessellate(&back, &MeshParams::default()).triangles.len(), tessellate(b, &MeshParams::default()).triangles.len());
    }

    #[test]
    fn planes_cylinders_tori_and_sections_round_trip() {
        let a = block("a", v3(0.0, 0.0, 0.0), 30.0, 20.0, 10.0);
        let pin = extrude(&Frame::WORLD.offset(v3(4.0, 0.0, -5.0)), &Profile::circle(4.0, "side"), 30.0, &ExtrudeNames::new("pin")).unwrap();
        let cut = boolean(&a, &pin, BoolOp::Subtract).unwrap();
        let edges: Vec<_> = (0..cut.edges.len() as u32).map(crate::EdgeId).filter(|&e| crate::edge_is_sharp_outside(&cut, e)).take(4).collect();
        let round = blend(&cut, &edges, BlendKind::Fillet, 1.5, "round").unwrap();
        round_trip(&a);
        round_trip(&cut);
        round_trip(&round);
    }

    #[test]
    fn splines_round_trip() {
        let a = block("a", v3(0.0, 0.0, 0.0), 30.0, 20.0, 10.0);
        let pin = extrude(&Frame::WORLD.offset(v3(4.0, 0.0, -5.0)), &Profile::circle(4.0, "side"), 30.0, &ExtrudeNames::new("pin")).unwrap();
        round_trip(&crate::as_splines(&boolean(&a, &pin, BoolOp::Union).unwrap(), true));
    }

    #[test]
    fn a_failed_blend_is_kept_and_fails_the_same_from_its_dump() {
        let a = block("a", v3(0.0, 0.0, 0.0), 10.0, 10.0, 5.0);
        let edges: Vec<_> = (0..a.edges.len() as u32).map(crate::EdgeId).collect();
        crate::capture::start();
        let r = blend(&a, &edges, BlendKind::Fillet, 30.0, "too_big");
        let kept = crate::capture::stop();
        assert!(r.is_err());
        let f = kept.iter().find(|f| f.call.feature() == Some("too_big")).expect("the failed blend is kept");
        assert_eq!(f.call.name(), "blend_sized");
        assert!(f.call.rust().starts_with("blend_sized(&b, &[EdgeId(0), "), "{}", f.call.rust());
        let back: Vec<Body> = f.operands.iter().map(|b| load(&save(b)).unwrap()).collect();
        assert_eq!(f.call.replay(&back).map(|e| e.message), Some(f.error.message.clone()));
    }

    #[test]
    fn a_damaged_file_is_an_error_not_a_panic() {
        let text = save(&block("a", v3(0.0, 0.0, 0.0), 10.0, 10.0, 10.0));
        assert!(load(&text.replace("ploceus-brep 1", "ploceus-brep 2")).is_err());
        assert!(load(&text[..text.len() / 2]).is_err());
        // An index past the end.
        let k = text.find("\nfaces ").unwrap() + 1;
        let first = k + text[k..].find('\n').unwrap() + 1;
        let sp = first + text[first..].find(' ').unwrap();
        let bad = format!("{}99{}", &text[..first], &text[sp..]);
        assert!(load(&bad).unwrap_err().contains("surface 99 out of range"), "{:?}", load(&bad).err());
    }
}
