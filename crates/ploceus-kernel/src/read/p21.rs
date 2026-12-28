//! Writes the geometry and topology another format holds as a STEP file's: the one reader
//! (`step_read`), with all it mends and checks, then makes the solid. So a shape comes in the
//! same whichever file it is from.

use ploceus_geom::{Frame, Vec3};
use std::fmt::Write as _;

#[derive(Default)]
pub struct P21 {
    s: String,
    n: u32,
}

/// `#3,#4`.
fn refs(l: &[u32]) -> String {
    let mut s = String::with_capacity(l.len() * 6);
    for (i, r) in l.iter().enumerate() {
        let _ = write!(s, "{}#{r}", if i > 0 { "," } else { "" });
    }
    s
}

fn nums(l: &[f64]) -> String {
    l.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(",")
}

fn logical(b: bool) -> &'static str {
    if b { ".T." } else { ".F." }
}

/// Knots as the file has them: each once, with how often it comes.
fn counted(knots: &[f64]) -> (String, String) {
    let (mut m, mut k): (Vec<usize>, Vec<f64>) = (vec![], vec![]);
    for &x in knots {
        match k.last() {
            Some(&l) if (l - x).abs() <= 1e-12 * (1.0 + x.abs()) => *m.last_mut().unwrap() += 1,
            _ => {
                k.push(x);
                m.push(1);
            }
        }
    }
    (m.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","), nums(&k))
}

impl P21 {
    pub fn add(&mut self, what: impl std::fmt::Display) -> u32 {
        self.n += 1;
        let _ = writeln!(self.s, "#{}={what};", self.n);
        self.n
    }

    /// The whole file.
    pub fn text(&self) -> String {
        format!("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n", self.s)
    }

    pub fn point(&mut self, p: Vec3) -> u32 {
        self.add(format_args!("CARTESIAN_POINT('',({:?},{:?},{:?}))", p.x, p.y, p.z))
    }

    pub fn direction(&mut self, p: Vec3) -> u32 {
        self.add(format_args!("DIRECTION('',({:?},{:?},{:?}))", p.x, p.y, p.z))
    }

    pub fn place(&mut self, f: &Frame) -> u32 {
        let (o, z, x) = (self.point(f.origin), self.direction(f.z), self.direction(f.x));
        self.add(format_args!("AXIS2_PLACEMENT_3D('',#{o},#{z},#{x})"))
    }

    pub fn vector(&mut self, d: Vec3) -> u32 {
        let d = self.direction(d);
        self.add(format_args!("VECTOR('',#{d},1.)"))
    }

    // ---- curves ----

    pub fn line(&mut self, o: Vec3, d: Vec3) -> u32 {
        let (o, v) = (self.point(o), self.vector(d));
        self.add(format_args!("LINE('',#{o},#{v})"))
    }

    pub fn circle(&mut self, f: &Frame, r: f64) -> u32 {
        let f = self.place(f);
        self.add(format_args!("CIRCLE('',#{f},{r:?})"))
    }

    pub fn part(&mut self, of: u32, t0: f64, t1: f64) -> u32 {
        self.add(format_args!("TRIMMED_CURVE('',#{of},(PARAMETER_VALUE({t0:?})),(PARAMETER_VALUE({t1:?})),.T.,.PARAMETER.)"))
    }

    pub fn ellipse(&mut self, f: &Frame, a: f64, b: f64) -> u32 {
        let f = self.place(f);
        self.add(format_args!("ELLIPSE('',#{f},{a:?},{b:?})"))
    }

    /// A B-spline, rational where it has weights; its knots one by one.
    pub fn spline(&mut self, deg: usize, knots: &[f64], poles: &[Vec3], w: &[f64]) -> u32 {
        let ps: Vec<u32> = poles.iter().map(|p| self.point(*p)).collect();
        let ((m, k), ps) = (counted(knots), refs(&ps));
        if w.is_empty() {
            self.add(format_args!("B_SPLINE_CURVE_WITH_KNOTS('',{deg},({ps}),.UNSPECIFIED.,.F.,.F.,({m}),({k}),.UNSPECIFIED.)"))
        } else {
            self.add(format_args!(
                "(BOUNDED_CURVE() B_SPLINE_CURVE({deg},({ps}),.UNSPECIFIED.,.F.,.F.) B_SPLINE_CURVE_WITH_KNOTS(({m}),({k}),.UNSPECIFIED.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({})) REPRESENTATION_ITEM(''))",
                nums(w)
            ))
        }
    }

    // ---- surfaces ----

    pub fn plane(&mut self, f: &Frame) -> u32 {
        let f = self.place(f);
        self.add(format_args!("PLANE('',#{f})"))
    }

    pub fn cylinder(&mut self, f: &Frame, r: f64) -> u32 {
        let f = self.place(f);
        self.add(format_args!("CYLINDRICAL_SURFACE('',#{f},{r:?})"))
    }

    /// Of radius `r` at the frame's origin, wider along its z by `half` (radians).
    pub fn cone(&mut self, f: &Frame, r: f64, half: f64) -> u32 {
        // (The standard takes an angle of 0 to 90 degrees: turned about, it is one.)
        let (f, half) = if half < 0.0 { (Frame { y: -f.y, z: -f.z, ..*f }, -half) } else { (*f, half) };
        let f = self.place(&f);
        self.add(format_args!("CONICAL_SURFACE('',#{f},{r:?},{half:?})"))
    }

    pub fn sphere(&mut self, f: &Frame, r: f64) -> u32 {
        let f = self.place(f);
        self.add(format_args!("SPHERICAL_SURFACE('',#{f},{r:?})"))
    }

    pub fn torus(&mut self, f: &Frame, major: f64, minor: f64) -> u32 {
        let f = self.place(f);
        self.add(format_args!("TOROIDAL_SURFACE('',#{f},{major:?},{minor:?})"))
    }

    pub fn extruded(&mut self, curve: u32, d: Vec3) -> u32 {
        let v = self.vector(d);
        self.add(format_args!("SURFACE_OF_LINEAR_EXTRUSION('',#{curve},#{v})"))
    }

    pub fn revolved(&mut self, curve: u32, o: Vec3, axis: Vec3) -> u32 {
        let (o, d) = (self.point(o), self.direction(axis));
        let a = self.add(format_args!("AXIS1_PLACEMENT('',#{o},#{d})"));
        self.add(format_args!("SURFACE_OF_REVOLUTION('',#{curve},#{a})"))
    }

    pub fn offset(&mut self, of: u32, d: f64) -> u32 {
        self.add(format_args!("OFFSET_SURFACE('',#{of},{d:?},.F.)"))
    }

    /// A B-spline surface, its poles (and weights) row by row: v runs fastest.
    #[allow(clippy::too_many_arguments)]
    pub fn spline_surface(&mut self, du: usize, dv: usize, ku: &[f64], kv: &[f64], nv: usize, poles: &[Vec3], w: &[f64]) -> u32 {
        let ps: Vec<u32> = poles.iter().map(|p| self.point(*p)).collect();
        let ps = ps.chunks(nv).map(|r| format!("({})", refs(r))).collect::<Vec<_>>().join(",");
        let ((mu, ku), (mv, kv)) = (counted(ku), counted(kv));
        if w.is_empty() {
            self.add(format_args!("B_SPLINE_SURFACE_WITH_KNOTS('',{du},{dv},({ps}),.UNSPECIFIED.,.F.,.F.,.F.,({mu}),({mv}),({ku}),({kv}),.UNSPECIFIED.)"))
        } else {
            let w = w.chunks(nv).map(|r| format!("({})", nums(r))).collect::<Vec<_>>().join(",");
            self.add(format_args!(
                "(BOUNDED_SURFACE() B_SPLINE_SURFACE({du},{dv},({ps}),.UNSPECIFIED.,.F.,.F.,.F.) B_SPLINE_SURFACE_WITH_KNOTS(({mu}),({mv}),({ku}),({kv}),.UNSPECIFIED.) GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(({w})) REPRESENTATION_ITEM('') SURFACE())"
            ))
        }
    }

    // ---- topology ----

    pub fn vertex(&mut self, p: Vec3) -> u32 {
        let p = self.point(p);
        self.add(format_args!("VERTEX_POINT('',#{p})"))
    }

    /// From vertex `a` to `b` along `curve`, `same` way as it runs.
    pub fn edge(&mut self, a: u32, b: u32, curve: u32, same: bool) -> u32 {
        self.add(format_args!("EDGE_CURVE('',#{a},#{b},#{curve},{})", logical(same)))
    }

    /// A face's boundary: edges, each forward or not, in the order they are met.
    pub fn bound(&mut self, edges: &[(u32, bool)], outer: bool) -> u32 {
        let es: Vec<u32> = edges.iter().map(|(e, f)| self.add(format_args!("ORIENTED_EDGE('',*,*,#{e},{})", logical(*f)))).collect();
        let l = self.add(format_args!("EDGE_LOOP('',({}))", refs(&es)));
        self.add(format_args!("{}('',#{l},.T.)", if outer { "FACE_OUTER_BOUND" } else { "FACE_BOUND" }))
    }

    pub fn face(&mut self, bounds: &[u32], surface: u32, same: bool) -> u32 {
        self.add(format_args!("ADVANCED_FACE('',({}),#{surface},{})", refs(bounds), logical(same)))
    }

    /// A solid from the faces of its shells, the outer one first.
    pub fn solid(&mut self, shells: &[Vec<u32>]) -> u32 {
        let s: Vec<u32> = shells.iter().map(|f| self.add(format_args!("CLOSED_SHELL('',({}))", refs(f)))).collect();
        match s.as_slice() {
            [one] => self.add(format_args!("MANIFOLD_SOLID_BREP('',#{one})")),
            [outer, voids @ ..] => {
                let vs: Vec<u32> = voids.iter().map(|v| self.add(format_args!("ORIENTED_CLOSED_SHELL('',*,#{v},.T.)"))).collect();
                self.add(format_args!("BREP_WITH_VOIDS('',#{outer},({}))", refs(&vs)))
            }
            [] => 0,
        }
    }

    /// Faces that may close up into a solid, or not: one is made of them where they do.
    pub fn surfaces(&mut self, faces: &[u32]) -> u32 {
        let s = self.add(format_args!("OPEN_SHELL('',({}))", refs(faces)));
        self.add(format_args!("SHELL_BASED_SURFACE_MODEL('',(#{s}))"))
    }
}
