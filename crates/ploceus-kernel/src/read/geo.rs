//! Curves and surfaces on their way from a file to [`P21`]: what IGES and OpenCascade's BREP
//! have in common.

use super::p21::P21;
use crate::{FaultKind, KernelError};
use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub enum Cv {
    Line(Vec3, Vec3),
    Circle(Frame, f64),
    Ellipse(Frame, f64, f64),
    /// A parabola of this focal length, or a hyperbola with these half axes, about its frame.
    Parabola(Frame, f64),
    Hyperbola(Frame, f64, f64),
    Spline { deg: usize, knots: Vec<f64>, poles: Vec<Vec3>, w: Vec<f64> },
    /// From here to there along another. (A whole circle turned about its own diameter covers
    /// the ball twice, once from each side: which arc of it is meant tells the way it looks.)
    Part(Box<Cv>, f64, f64),
}

#[derive(Clone, Debug)]
pub enum Sf {
    Plane(Frame),
    Cylinder(Frame, f64),
    Cone(Frame, f64, f64),
    Sphere(Frame, f64),
    Torus(Frame, f64, f64),
    Extruded(Box<Cv>, Vec3),
    Revolved(Box<Cv>, Vec3, Vec3),
    Offset(Box<Sf>, f64),
    Spline { du: usize, dv: usize, ku: Vec<f64>, kv: Vec<f64>, nv: usize, poles: Vec<Vec3>, w: Vec<f64> },
}

/// `cosh`, `sinh`.
fn hyper(u: f64) -> (f64, f64) {
    let (a, b) = (u.dexp(), (-u).dexp());
    ((a + b) / 2.0, (a - b) / 2.0)
}

fn flip(p: Vec3) -> Vec3 {
    Vec3 { z: -p.z, ..p }
}

impl Cv {
    pub fn moved(&self, f: &Frame) -> Cv {
        match self {
            Cv::Line(o, d) => Cv::Line(f.to_world(*o), f.dir_to_world(*d)),
            Cv::Circle(g, r) => Cv::Circle(f.compose(g), *r),
            Cv::Ellipse(g, a, b) => Cv::Ellipse(f.compose(g), *a, *b),
            Cv::Parabola(g, l) => Cv::Parabola(f.compose(g), *l),
            Cv::Hyperbola(g, a, b) => Cv::Hyperbola(f.compose(g), *a, *b),
            Cv::Spline { deg, knots, poles, w } => Cv::Spline { deg: *deg, knots: knots.clone(), poles: poles.iter().map(|p| f.to_world(*p)).collect(), w: w.clone() },
            Cv::Part(c, a, b) => Cv::Part(Box::new(c.moved(f)), *a, *b),
        }
    }

    /// Seen in a mirror: z the other way.
    pub fn mirrored(&self) -> Cv {
        // (Which way it runs, from x to y, is seen in it too.)
        let f = |g: &Frame| Frame { origin: flip(g.origin), x: flip(g.x), y: flip(g.y), z: flip(g.x).cross(flip(g.y)) };
        match self {
            Cv::Line(o, d) => Cv::Line(flip(*o), flip(*d)),
            Cv::Circle(g, r) => Cv::Circle(f(g), *r),
            Cv::Ellipse(g, a, b) => Cv::Ellipse(f(g), *a, *b),
            Cv::Parabola(g, l) => Cv::Parabola(f(g), *l),
            Cv::Hyperbola(g, a, b) => Cv::Hyperbola(f(g), *a, *b),
            Cv::Spline { deg, knots, poles, w } => Cv::Spline { deg: *deg, knots: knots.clone(), poles: poles.iter().map(|p| flip(*p)).collect(), w: w.clone() },
            Cv::Part(c, a, b) => Cv::Part(Box::new(c.mirrored()), *a, *b),
        }
    }

    pub fn at(&self, t: f64) -> Vec3 {
        let on = |f: &Frame, x: f64, y: f64| f.origin + f.x * x + f.y * y;
        match self {
            Cv::Part(c, ..) => c.at(t),
            Cv::Line(o, d) => *o + *d * t,
            Cv::Circle(f, r) => on(f, r * t.dcos(), r * t.dsin()),
            Cv::Ellipse(f, a, b) => on(f, a * t.dcos(), b * t.dsin()),
            Cv::Parabola(f, l) => on(f, t * t / (4.0 * l), t),
            Cv::Hyperbola(f, a, b) => {
                let (c, s) = hyper(t);
                on(f, a * c, b * s)
            }
            // De Boor's steps, at any degree (a file's may be past what the kernel's splines take).
            Cv::Spline { deg, knots, poles, w } => {
                let k = (*deg..poles.len()).rev().find(|k| knots[*k] <= t && knots[*k] < knots[*k + 1]).unwrap_or(*deg);
                let mut d: Vec<(Vec3, f64)> = (0..=*deg).map(|j| k - deg + j).map(|i| { let v = w.get(i).copied().unwrap_or(1.0); (poles[i] * v, v) }).collect();
                for r in 1..=*deg {
                    for j in (r..=*deg).rev() {
                        let (a, b) = (knots[j + k - deg], knots[j + 1 + k - r]);
                        let s = if b > a { (t - a) / (b - a) } else { 0.0 };
                        d[j] = (d[j - 1].0 * (1.0 - s) + d[j].0 * s, d[j - 1].1 * (1.0 - s) + d[j].1 * s);
                    }
                }
                d[*deg].0 * (1.0 / d[*deg].1)
            }
        }
    }

    /// The piece between two parameters as STEP readers take it: conics that run on for ever
    /// as the one arc of a rational B-spline that they are.
    pub fn piece(&self, t0: f64, t1: f64) -> Cv {
        let (f, mid, w) = match self {
            Cv::Part(c, ..) => return c.piece(t0, t1),
            Cv::Parabola(f, l) => (f, (t0 * t1 / (4.0 * l), (t0 + t1) / 2.0), vec![]),
            Cv::Hyperbola(f, a, b) => {
                let ((c, s), (w, _)) = (hyper((t0 + t1) / 2.0), hyper((t1 - t0) / 2.0));
                (f, (a * c / w, b * s / w), vec![1.0, w, 1.0])
            }
            _ => return self.clone(),
        };
        Cv::Spline { deg: 2, knots: vec![0., 0., 0., 1., 1., 1.], poles: vec![self.at(t0), f.origin + f.x * mid.0 + f.y * mid.1, self.at(t1)], w }
    }

    pub fn write(&self, p: &mut P21) -> Result<u32, KernelError> {
        Ok(match self {
            Cv::Line(o, d) => p.line(*o, *d),
            Cv::Circle(f, r) => p.circle(f, *r),
            Cv::Ellipse(f, a, b) => p.ellipse(f, *a, *b),
            Cv::Parabola(..) | Cv::Hyperbola(..) => return Err(KernelError::new("a surface in the file is swept from a parabola or hyperbola without ends").kind(FaultKind::Unsupported).hint("export the part as STEP")),
            Cv::Spline { deg, knots, poles, w } => p.spline(*deg, knots, poles, w),
            Cv::Part(c, a, b) => {
                let c = c.write(p)?;
                p.part(c, *a, *b)
            }
        })
    }
}

/// A piece of a curve, run one way or the other.
#[derive(Clone, Debug)]
pub struct Run {
    pub cv: Cv,
    pub t0: f64,
    pub t1: f64,
    pub forward: bool,
}

impl Run {
    pub fn new(cv: Cv, t0: f64, t1: f64) -> Run {
        Run { cv, t0, t1, forward: true }
    }
    pub fn line(a: Vec3, b: Vec3) -> Run {
        Run::new(Cv::Line(a, (b - a).try_normalized().unwrap_or(Vec3::X)), 0.0, a.distance(b))
    }
    pub fn turned(mut self) -> Run {
        self.forward = !self.forward;
        self
    }
    /// A share `s` of the way along it.
    pub fn at(&self, s: f64) -> Vec3 {
        self.cv.at(self.t0 + (self.t1 - self.t0) * if self.forward { s } else { 1.0 - s })
    }
    pub fn moved(&self, f: &Frame) -> Run {
        Run { cv: self.cv.moved(f), ..self.clone() }
    }
    pub fn length(&self) -> f64 {
        (0..16).map(|i| self.at(i as f64 / 16.0).distance(self.at((i + 1) as f64 / 16.0))).sum()
    }
    /// How far a point is from it.
    fn off(&self, p: Vec3) -> f64 {
        let d = |s: f64| self.at(s).distance(p);
        let k = (0..=64).min_by(|a, b| d(*a as f64 / 64.0).total_cmp(&d(*b as f64 / 64.0))).unwrap_or(0) as f64;
        let (mut a, mut b) = (((k - 1.0) / 64.0).max(0.0), ((k + 1.0) / 64.0).min(1.0));
        for _ in 0..40 {
            let (x, y) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
            if d(x) < d(y) { b = y } else { a = x }
        }
        d((a + b) / 2.0)
    }
}

/// Pieces in any order and any way round as chains, each run end to end. Whether it closes.
pub fn chains(mut left: Vec<Run>, tol: f64) -> Vec<(Vec<Run>, bool)> {
    let mut out = vec![];
    left.reverse();
    while let Some(r) = left.pop() {
        let mut c = vec![r];
        loop {
            let (start, end) = (c[0].at(0.0), c[c.len() - 1].at(1.0));
            if start.distance(end) <= tol && (c.len() > 1 || c[0].length() > 4.0 * tol) {
                out.push((c, true));
                break;
            }
            let gap = |r: &Run, p: Vec3| r.at(0.0).distance(p).min(r.at(1.0).distance(p));
            let near = |p: Vec3, left: &[Run]| (0..left.len()).rev().map(|i| (gap(&left[i], p), i)).filter(|x| x.0 <= tol).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1);
            if let Some(i) = near(end, &left) {
                let r = left.remove(i);
                c.push(if r.at(0.0).distance(end) <= r.at(1.0).distance(end) { r } else { r.turned() });
            } else if let Some(i) = near(start, &left) {
                let r = left.remove(i);
                c.insert(0, if r.at(1.0).distance(start) <= r.at(0.0).distance(start) { r } else { r.turned() });
            } else {
                out.push((c, false));
                break;
            }
        }
    }
    out
}

/// A face on its own, as files of surfaces have them.
#[derive(Clone, Debug)]
pub struct Face {
    pub on: Sf,
    /// Whether it looks the way its surface does.
    pub same: bool,
    pub loops: Vec<Vec<Run>>,
}

/// Faces whose edges have been matched: what is one edge in two faces is one.
pub struct Sewn {
    pub faces: Vec<Face>,
    points: Vec<Vec3>,
    /// The runs of each loop as (edge, forward).
    uses: Vec<Vec<Vec<(usize, bool)>>>,
    /// Each edge's ends and curve.
    edges: Vec<(usize, usize, Run)>,
}

impl Sewn {
    pub fn new(faces: Vec<Face>, tol: f64) -> Sewn {
        let mut s = Sewn { faces, points: vec![], uses: vec![], edges: vec![] };
        let cell = |p: Vec3| [p.x, p.y, p.z].map(|x| (x / (4.0 * tol)).floor() as i64);
        let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        let mut between: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for f in &s.faces {
            let mut loops = vec![];
            for l in &f.loops {
                let mut es = vec![];
                for r in l {
                    let mut point = |p: Vec3| {
                        let k = cell(p);
                        let near = (0..27).map(|i| [k[0] + i % 3 - 1, k[1] + i / 3 % 3 - 1, k[2] + i / 9 - 1]).flat_map(|k| grid.get(&k).into_iter().flatten().copied()).find(|i| s.points[*i].distance(p) <= tol);
                        near.unwrap_or_else(|| {
                            s.points.push(p);
                            grid.entry(k).or_default().push(s.points.len() - 1);
                            s.points.len() - 1
                        })
                    };
                    let (a, b) = (point(r.cv.at(r.t0)), point(r.cv.at(r.t1)));
                    if a == b && r.length() <= 4.0 * tol {
                        continue;
                    }
                    let same = between.entry((a.min(b), a.max(b))).or_default();
                    let mid = r.at(0.5);
                    let e = same.iter().copied().find(|e| s.edges[*e].2.off(mid) <= 4.0 * tol && r.off(s.edges[*e].2.at(0.5)) <= 4.0 * tol).unwrap_or_else(|| {
                        s.edges.push((a, b, Run { forward: true, ..r.clone() }));
                        same.push(s.edges.len() - 1);
                        s.edges.len() - 1
                    });
                    let o = &s.edges[e];
                    // The way it runs: by its ends, or for a closed one by where it goes first.
                    let along = if o.0 != o.1 { o.0 == a } else {
                        let q = r.cv.at(r.t0 + (r.t1 - r.t0) * 0.1);
                        o.2.at(0.1).distance(q) <= o.2.at(0.9).distance(q)
                    };
                    es.push((e, along == r.forward));
                }
                if !es.is_empty() {
                    loops.push(es);
                }
            }
            s.uses.push(loops);
        }
        s
    }

    /// How many edges of some of the faces have not two sides, and where the first is.
    pub fn open(&self, which: &[usize]) -> Option<(usize, Vec3)> {
        let mut n: std::collections::BTreeMap<usize, usize> = Default::default();
        which.iter().flat_map(|f| self.uses[*f].iter().flatten()).for_each(|e| *n.entry(e.0).or_default() += 1);
        let odd: Vec<usize> = n.into_iter().filter(|x| x.1 % 2 == 1).map(|x| x.0).collect();
        odd.first().map(|e| (odd.len(), self.edges[*e].2.at(0.5)))
    }

    /// The faces in groups that share edges, in order.
    pub fn groups(&self) -> Vec<Vec<usize>> {
        let mut of: Vec<usize> = (0..self.faces.len()).collect();
        fn root(of: &mut [usize], mut i: usize) -> usize {
            while of[i] != i {
                of[i] = of[of[i]];
                i = of[i];
            }
            i
        }
        let mut first: HashMap<usize, usize> = HashMap::new();
        for (f, l) in self.uses.iter().enumerate() {
            for (e, _) in l.iter().flatten() {
                let (a, b) = (root(&mut of, *first.entry(*e).or_insert(f)), root(&mut of, f));
                of[a.max(b)] = a.min(b);
            }
        }
        let mut out: Vec<Vec<usize>> = vec![];
        let mut at: HashMap<usize, usize> = HashMap::new();
        for f in 0..self.faces.len() {
            let r = root(&mut of, f);
            let k = *at.entry(r).or_insert_with(|| {
                out.push(vec![]);
                out.len() - 1
            });
            out[k].push(f);
        }
        out
    }

    /// Some of the faces, written out.
    pub fn write(&self, p: &mut P21, which: &[usize], verts: &mut HashMap<usize, u32>, edges: &mut HashMap<usize, u32>) -> Result<Vec<u32>, KernelError> {
        let mut out = vec![];
        for &f in which {
            let on = self.faces[f].on.write(p)?;
            let mut bounds = vec![];
            for l in &self.uses[f] {
                let mut run = vec![];
                for (e, fwd) in l {
                    if !edges.contains_key(e) {
                        let (a, b, r) = &self.edges[*e];
                        let c = r.cv.piece(r.t0, r.t1).write(p)?;
                        let [a, b] = [a, b].map(|v| *verts.entry(*v).or_insert_with(|| p.vertex(self.points[*v])));
                        edges.insert(*e, p.edge(a, b, c, true));
                    }
                    run.push((edges[e], *fwd));
                }
                bounds.push(p.bound(&run, bounds.is_empty()));
            }
            out.push(p.face(&bounds, on, self.faces[f].same));
        }
        Ok(out)
    }
}

impl Sf {
    pub fn moved(&self, f: &Frame) -> Sf {
        match self {
            Sf::Plane(g) => Sf::Plane(f.compose(g)),
            Sf::Cylinder(g, r) => Sf::Cylinder(f.compose(g), *r),
            Sf::Cone(g, r, a) => Sf::Cone(f.compose(g), *r, *a),
            Sf::Sphere(g, r) => Sf::Sphere(f.compose(g), *r),
            Sf::Torus(g, a, b) => Sf::Torus(f.compose(g), *a, *b),
            Sf::Extruded(c, d) => Sf::Extruded(Box::new(c.moved(f)), f.dir_to_world(*d)),
            Sf::Revolved(c, o, d) => Sf::Revolved(Box::new(c.moved(f)), f.to_world(*o), f.dir_to_world(*d)),
            Sf::Offset(s, d) => Sf::Offset(Box::new(s.moved(f)), *d),
            Sf::Spline { du, dv, ku, kv, nv, poles, w } => Sf::Spline { du: *du, dv: *dv, ku: ku.clone(), kv: kv.clone(), nv: *nv, poles: poles.iter().map(|p| f.to_world(*p)).collect(), w: w.clone() },
        }
    }

    /// Seen in a mirror: z the other way.
    pub fn mirrored(&self) -> Sf {
        let f = |g: &Frame| Frame { origin: flip(g.origin), x: flip(g.x), y: flip(g.z).cross(flip(g.x)), z: flip(g.z) };
        match self {
            Sf::Plane(g) => Sf::Plane(f(g)),
            Sf::Cylinder(g, r) => Sf::Cylinder(f(g), *r),
            Sf::Cone(g, r, a) => Sf::Cone(f(g), *r, *a),
            Sf::Sphere(g, r) => Sf::Sphere(f(g), *r),
            Sf::Torus(g, a, b) => Sf::Torus(f(g), *a, *b),
            Sf::Extruded(c, d) => Sf::Extruded(Box::new(c.mirrored()), flip(*d)),
            Sf::Revolved(c, o, d) => Sf::Revolved(Box::new(c.mirrored()), flip(*o), flip(*d)),
            // (What is swept or fitted looks the other way in it.)
            Sf::Offset(s, d) => Sf::Offset(Box::new(s.mirrored()), if s.turns_in_a_mirror() { -d } else { *d }),
            Sf::Spline { du, dv, ku, kv, nv, poles, w } => Sf::Spline { du: *du, dv: *dv, ku: ku.clone(), kv: kv.clone(), nv: *nv, poles: poles.iter().map(|p| flip(*p)).collect(), w: w.clone() },
        }
    }

    /// Whether what looks out of it looks in when both are seen in a mirror.
    pub fn turns_in_a_mirror(&self) -> bool {
        matches!(self, Sf::Extruded(..) | Sf::Spline { .. }) || matches!(self, Sf::Offset(s, _) if s.turns_in_a_mirror())
    }

    pub fn write(&self, p: &mut P21) -> Result<u32, KernelError> {
        Ok(match self {
            Sf::Plane(f) => p.plane(f),
            Sf::Cylinder(f, r) => p.cylinder(f, *r),
            Sf::Cone(f, r, a) => p.cone(f, *r, *a),
            Sf::Sphere(f, r) => p.sphere(f, *r),
            Sf::Torus(f, a, b) => p.torus(f, *a, *b),
            Sf::Extruded(c, d) => {
                let c = c.write(p)?;
                p.extruded(c, *d)
            }
            Sf::Revolved(c, o, d) => {
                let c = c.write(p)?;
                p.revolved(c, *o, *d)
            }
            Sf::Offset(s, d) => {
                let s = s.write(p)?;
                p.offset(s, *d)
            }
            Sf::Spline { du, dv, ku, kv, nv, poles, w } => p.spline_surface(*du, *dv, ku, kv, *nv, poles, w),
        })
    }
}

/// Knots of a curve that closes on itself (each written once, with how often it comes), as
/// those of one with ends: how many of the poles come again after the last, and all the knots.
pub fn opened(deg: usize, knots: &[(f64, usize)]) -> (usize, Vec<f64>) {
    let period = knots[knots.len() - 1].0 - knots[0].0;
    let once: Vec<f64> = knots[..knots.len() - 1].iter().flat_map(|(k, m)| std::iter::repeat_n(*k, *m)).collect();
    let (p, first) = (once.len() as i64, knots[0].1 as i64);
    let front = deg as i64 + 1 - first;
    let count = p + front + deg as i64 + 1;
    let all = (0..count).map(|i| i - front).map(|i| once[i.rem_euclid(p) as usize] + period * i.div_euclid(p) as f64).collect();
    (front.max(0) as usize, all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::v3;

    #[test]
    fn open_ended_conics_are_the_same_curves() {
        let f = Frame::new(v3(1.0, 2.0, 3.0), v3(1.0, 1.0, 0.0), v3(0.0, 0.0, 1.0));
        for c in [Cv::Parabola(f, 2.0), Cv::Hyperbola(f, 3.0, 2.0)] {
            let s = c.piece(-0.7, 1.9);
            for i in 0..=20 {
                // On the curve itself, by its equation.
                let q = f.to_local(s.at(i as f64 / 20.0));
                let off = match c {
                    Cv::Parabola(..) => q.x - q.y * q.y / 8.0,
                    _ => (q.x / 3.0).powi(2) - (q.y / 2.0).powi(2) - 1.0,
                };
                assert!(off.abs() < 1e-12 && q.z.abs() < 1e-12, "{off}");
            }
            assert!(s.at(1.0).distance(c.at(1.9)) < 1e-12);
        }
    }

    #[test]
    fn a_closed_spline_opened_closes() {
        let poles: Vec<Vec3> = (0..6).map(|i| v3((i as f64).dcos() * 5.0, (i as f64).dsin() * 5.0, 0.0)).collect();
        let ks: Vec<(f64, usize)> = (0..=6).map(|i| (i as f64, 1)).collect();
        let (more, knots) = opened(3, &ks);
        assert_eq!((more, knots.len()), (3, 6 + 3 + 4));
        let c = Cv::Spline { deg: 3, knots, poles: (0..9).map(|i| poles[i % 6]).collect(), w: vec![] };
        assert!(c.at(0.0).distance(c.at(6.0 - 1e-12)) < 1e-9);
    }
}
