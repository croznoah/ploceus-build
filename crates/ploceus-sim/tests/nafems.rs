//! The published NAFEMS benchmarks for solid parts ("The Standard NAFEMS Benchmarks", TNSB rev. 3, October
//! 1990): the one stress each asks for, at the place it asks for it. Lengths there are in m, here in mm.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{P3, box_surface};
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

/// A surface of quads, each given to one of the faces that `on` puts a point on.
#[derive(Default)]
struct Shape {
    v: Vec<P3>,
    t: Vec<[u32; 3]>,
    face: Vec<u32>,
}

impl Shape {
    fn point(&mut self, p: P3) -> u32 {
        if let Some(i) = self.v.iter().position(|q| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-7)) {
            return i as u32;
        }
        self.v.push(p);
        self.v.len() as u32 - 1
    }

    /// Rows of points, counted so that right-handed is out of the part.
    fn sheet(&mut self, face: u32, rows: &[Vec<P3>]) {
        let rows: Vec<Vec<u32>> = rows.iter().map(|r| r.iter().map(|p| self.point(*p)).collect()).collect();
        for w in rows.windows(2) {
            for i in 1..w[0].len() {
                let (a, b, c, d) = (w[0][i - 1], w[0][i], w[1][i], w[1][i - 1]);
                for t in [[a, b, c], [a, c, d]] {
                    if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                        self.t.push(t);
                        self.face.push(face);
                    }
                }
            }
        }
    }

    fn on(&self, face: u32) -> Vec<u32> {
        (0..self.t.len() as u32).filter(|&i| self.face[i as usize] == face).collect()
    }

    fn solve(self, supports: Vec<Support>, loads: Vec<Load>, tets: usize, to: impl Fn(u32, P3) -> P3 + Send + Sync + 'static) -> FeaResult {
        struct Exact<F>(Vec<u32>, F);
        impl<F: Fn(u32, P3) -> P3 + Send + Sync> SurfaceSnap for Exact<F> {
            fn face_of(&self, tri: u32) -> u32 {
                self.0[tri as usize]
            }
            fn project(&self, face: u32, p: P3) -> Option<P3> {
                Some((self.1)(face, p))
            }
        }
        let options = FeaOptions { surface: Some(SurfaceRef(Arc::new(Exact(self.face, to)))), initial_tets: tets, ..Default::default() };
        solve(&FeaProblem { vertices: self.v, triangles: self.t, material: Elastic::isotropic(210_000.0, 0.3, 7800.0), supports, loads, options }).unwrap()
    }
}

fn slide(name: &str, triangles: Vec<u32>) -> Support {
    Support { name: name.into(), triangles, kind: SupportKind::Slide }
}

/// The stress at the node nearest a place.
fn there(r: &FeaResult, p: P3) -> [f64; 6] {
    let far = |q: &P3| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>();
    let i = (0..r.mesh.nodes.len()).min_by(|&a, &b| far(&r.mesh.nodes[a]).total_cmp(&far(&r.mesh.nodes[b]))).unwrap();
    assert!(far(&r.mesh.nodes[i]) < 1.0, "no node at {p:?}");
    r.stress[i]
}

fn near(got: f64, want: f64, by: f64, what: &str) {
    println!("{what}: {got:.2} MPa, published {want} ({:+.2}%)", 100.0 * (got / want - 1.0));
    assert!((got / want - 1.0).abs() < by, "{what}: {got} MPa, published {want}");
}

const INNER: [f64; 2] = [2000.0, 1000.0];
const OUTER: [f64; 2] = [3250.0, 2750.0];

/// The point of an ellipse nearest `p`.
fn on_ellipse([a, b]: [f64; 2], p: P3) -> P3 {
    let mut t = (p[1] / b).atan2(p[0] / a);
    for _ in 0..30 {
        let (s, c) = t.sin_cos();
        let (x, y, dx, dy) = (a * c - p[0], b * s - p[1], -a * s, b * c);
        t -= (x * dx + y * dy) / (dx * dx + dy * dy);
    }
    [a * t.cos(), b * t.sin(), p[2]]
}

/// The quarter of an oval ring LE1 and LE10 share, its sides in strips up to each of `z`. Faces: 0 top,
/// 1 bottom, 2 inside, 3 where y is 0, 4 where x is 0, and from 5 the strips of the outside.
fn oval(z: &[f64]) -> Shape {
    const N: usize = 24;
    let at = |[a, b]: [f64; 2], i: usize, z: f64| -> P3 {
        let (s, c) = (FRAC_PI_2 * i as f64 / N as f64).sin_cos();
        [if i == N { 0.0 } else { a * c }, if i == 0 { 0.0 } else { b * s }, z]
    };
    let round = |e: [f64; 2], z: f64| (0..=N).map(|i| at(e, i, z)).collect::<Vec<_>>();
    let back = |mut v: Vec<P3>| { v.reverse(); v };
    let (low, high) = (z[0], z[z.len() - 1]);
    let mut s = Shape::default();
    s.sheet(0, &[round(OUTER, high), round(INNER, high)]);
    s.sheet(1, &[round(INNER, low), round(OUTER, low)]);
    s.sheet(2, &z.iter().map(|&z| back(round(INNER, z))).collect::<Vec<_>>());
    s.sheet(3, &z.iter().map(|&z| vec![at(INNER, 0, z), at(OUTER, 0, z)]).collect::<Vec<_>>());
    s.sheet(4, &z.iter().map(|&z| vec![at(OUTER, N, z), at(INNER, N, z)]).collect::<Vec<_>>());
    for (k, w) in z.windows(2).enumerate() {
        s.sheet(5 + k as u32, &[round(OUTER, w[0]), round(OUTER, w[1])]);
    }
    s
}

fn oval_faces(face: u32, p: P3) -> P3 {
    match face {
        2 => on_ellipse(INNER, p),
        5.. => on_ellipse(OUTER, p),
        _ => p,
    }
}

/// LE1: a thin plate pulled outward all round its outer edge.
#[test]
fn le1_a_thin_plate_pulled_outward() {
    let s = oval(&[0.0, 100.0]);
    let held = vec![slide("y0", s.on(3)), slide("x0", s.on(4)), slide("under", s.on(1))];
    let pull = Load::Pressure { name: "out".into(), triangles: s.on(5), pressure: -10.0 };
    let r = s.solve(held, vec![pull], 30_000, oval_faces);
    near(there(&r, [2000.0, 0.0, 100.0])[1], 92.7, 0.02, "LE1");
}

/// LE10: a thick plate pressed down on its top. Its outside is held up along its middle line, here a strip
/// a hundredth of its height.
#[test]
fn le10_a_thick_plate_pressed_down() {
    let s = oval(&[0.0, 297.0, 303.0, 600.0]);
    let round = (5..8).flat_map(|f| s.on(f)).collect();
    let held = vec![
        slide("y0", s.on(3)),
        slide("x0", s.on(4)),
        Support { name: "round".into(), triangles: round, kind: SupportKind::Directions(vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]) },
        Support { name: "line".into(), triangles: s.on(6), kind: SupportKind::Directions(vec![[0.0, 0.0, 1.0]]) },
    ];
    let press = Load::Pressure { name: "top".into(), triangles: s.on(0), pressure: 1.0 };
    let r = s.solve(held, vec![press], 30_000, oval_faces);
    near(there(&r, [2000.0, 0.0, 600.0])[1], -5.38, 0.02, "LE10");
}

/// LE11: a hollow round body, a ball below and a cylinder on top, warmer outward and upward and held at
/// both ends.
#[test]
fn le11_a_hollow_body_warmed() {
    const N: usize = 16;
    const M: usize = 10;
    // Its cut, inside and outside, from the bottom up.
    let arc = |r: f64, z: f64| (0..=M).map(move |i| { let a = (z / r).asin() * i as f64 / M as f64; [r * a.cos(), r * a.sin()] });
    let neck = 1000.0 * 0.5f64.sqrt();
    let inside: Vec<[f64; 2]> = arc(1000.0, neck).chain([[neck, 1390.0], [neck, 1790.0]]).collect();
    let outside: Vec<[f64; 2]> = arc(1400.0, 700.0).chain([[1000.0, 1390.0], [1000.0, 1790.0]]).collect();
    let turned = |[r, z]: [f64; 2], i: usize| -> P3 {
        let (s, c) = (FRAC_PI_2 * i as f64 / N as f64).sin_cos();
        [if i == N { 0.0 } else { r * c }, if i == 0 { 0.0 } else { r * s }, z]
    };
    let ring = |p: [f64; 2]| (0..=N).map(|i| turned(p, i)).collect::<Vec<_>>();
    let back = |mut v: Vec<P3>| { v.reverse(); v };
    let rows = |of: &[[f64; 2]], turn: bool| of.iter().map(|p| if turn { back(ring(*p)) } else { ring(*p) }).collect::<Vec<_>>();
    let mut s = Shape::default();
    let last = inside.len() - 1;
    s.sheet(0, &[ring(outside[last]), ring(inside[last])]);
    s.sheet(1, &[ring(inside[0]), ring(outside[0])]);
    s.sheet(2, &inside.iter().zip(&outside).map(|(a, b)| vec![turned(*a, 0), turned(*b, 0)]).collect::<Vec<_>>());
    s.sheet(3, &inside.iter().zip(&outside).map(|(a, b)| vec![turned(*b, N), turned(*a, N)]).collect::<Vec<_>>());
    s.sheet(4, &rows(&inside[..=M], true));
    s.sheet(5, &rows(&inside[M..], true));
    s.sheet(6, &rows(&outside[..=M], false));
    s.sheet(7, &rows(&outside[M..=M + 1], false));
    s.sheet(8, &rows(&outside[M + 1..], false));
    let held = (0..4).map(|f| slide(["top", "bottom", "y0", "x0"][f as usize], s.on(f))).collect();
    let warm = Warmth { at: Arc::new(|p| (p[0].hypot(p[1]) + p[2]) / 1000.0), from: 0.0, growth: 2.3e-4, stiff: Arc::new(|_| 1.0) };
    let (c, d) = (outside[M], outside[M + 1]);
    let r = s.solve(held, vec![Load::Warmth(warm)], 30_000, move |face, p| {
        let r = p[0].hypot(p[1]);
        let round = |to: f64| [p[0] * to / r, p[1] * to / r, p[2]];
        let ball = |to: f64| { let f = to / r.hypot(p[2]); p.map(|x| x * f) };
        match face {
            4 => ball(1000.0),
            5 => round(neck),
            6 => ball(1400.0),
            7 => {
                let e = [d[0] - c[0], d[1] - c[1]];
                let t = ((r - c[0]) * e[0] + (p[2] - c[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1]);
                let to = c[0] + t * e[0];
                [p[0] * to / r, p[1] * to / r, c[1] + t * e[1]]
            }
            8 => round(1000.0),
            _ => p,
        }
    });
    near(there(&r, [1000.0, 0.0, 0.0])[2], -105.0, 0.02, "LE11");
    // Where the cone meets the cylinder, at 17 degrees, it is as round as both. (It was left on the flat
    // facets given, and the stress in that dent rose with every finer mesh.)
    let outer = r.mesh.boundary.iter().flat_map(|f| f.v).map(|i| r.mesh.nodes[i as usize]);
    let rim: Vec<f64> = outer.filter(|p| (p[2] - 1390.0).abs() < 0.01 && p[0].min(p[1]) > 1.0).map(|p| p[0].hypot(p[1])).filter(|r| *r > 900.0).collect();
    assert!(rim.len() > 30 && rim.iter().all(|r| (r - 1000.0).abs() < 1e-3), "{} on the rim, from {}", rim.len(), rim.iter().copied().fold(f64::INFINITY, f64::min));
    assert!(r.stats.refinements < 4, "{} times finer", r.stats.refinements);
}

/// T1: a plate 20 mm square, 1 mm round its middle a thousandth longer by heat. The stress along the edge
/// of that spot jumps there, from as much pressed as pulled, so what is asked for is just outside it: read
/// from where the stress is even across an element, by the way it falls off round a spot (a + b / r^2).
#[test]
fn t1_a_hot_spot_in_a_plate() {
    // (Thin, for the plate is a flat problem; a quarter of it.)
    let (v, t) = box_surface([0.0; 3], [10.0, 10.0, 0.1]);
    let held = (0..3).map(|k| slide(["x0", "y0", "under"][k], (0..t.len() as u32).filter(|&i| t[i as usize].iter().all(|&j| v[j as usize][k] == 0.0)).collect())).collect();
    let warm = Warmth { at: Arc::new(|p| if p[0].hypot(p[1]) < 1.0 { 100.0 } else { 0.0 }), from: 0.0, growth: 1e-5, stiff: Arc::new(|_| 1.0) };
    let options = FeaOptions { size: Some(0.2), adaptive: false, ..Default::default() };
    let r = solve(&FeaProblem { vertices: v, triangles: t, material: Elastic::isotropic(100_000.0, 0.3, 7800.0), supports: held, loads: vec![Load::Warmth(warm)], options }).unwrap();
    let mut sums = [0.0; 5];
    for (p, s) in r.mesh.nodes.iter().zip(&r.stress) {
        let r2 = p[0] * p[0] + p[1] * p[1];
        if (1.5 * 1.5..3.0 * 3.0).contains(&r2) {
            // Along the edge of the spot there.
            let hoop = (s[0] * p[1] * p[1] + s[1] * p[0] * p[0] - 2.0 * s[5] * p[0] * p[1]) / r2;
            let x = 1.0 / r2;
            [1.0, x, x * x, hoop, x * hoop].iter().zip(&mut sums).for_each(|(a, s)| *s += a);
        }
    }
    let [n, x, xx, y, xy] = sums;
    let b = (n * xy - x * y) / (n * xx - x * x);
    near((y - b * x) / n + b, 50.0, 0.02, "T1");
}
