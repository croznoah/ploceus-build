//! Fuzz the tetrahedral mesher: random star-shaped prisms, ring sectors and boxes, randomly
//! rotated and sized. Every case must mesh, conform to the surface, keep the exact volume,
//! have only positive elements, and map boundary faces to input triangles facing the same way.

use ploceus_sim::tetmesh::*;

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
}

fn rotate(v: &mut [P3], rng: &mut Rng) {
    // random rotation from a random unit quaternion
    let (u1, u2, u3) = (rng.f(), rng.f(), rng.f());
    let tau = std::f64::consts::TAU;
    let q = [(1.0 - u1).sqrt() * (tau * u2).sin(), (1.0 - u1).sqrt() * (tau * u2).cos(), u1.sqrt() * (tau * u3).sin(), u1.sqrt() * (tau * u3).cos()];
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let m = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    for p in v.iter_mut() {
        *p = [0, 1, 2].map(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2]);
    }
}

fn shape(rng: &mut Rng, kind: usize) -> (Vec<P3>, Vec<[u32; 3]>) {
    match kind {
        0 => {
            let n = 5 + (rng.f() * 10.0) as usize;
            let poly: Vec<[f64; 2]> = (0..n)
                .map(|k| {
                    let a = std::f64::consts::TAU * (k as f64 + rng.range(-0.3, 0.3)) / n as f64;
                    let r = rng.range(4.0, 20.0);
                    [r * a.cos(), r * a.sin()]
                })
                .collect();
            prism_surface(&poly, 0.0, rng.range(2.0, 25.0))
        }
        1 => {
            let a = rng.range(3.0, 12.0);
            let b = a + rng.range(1.5, 10.0);
            let span = if rng.f() < 0.3 { std::f64::consts::TAU } else { rng.range(0.5, 5.5) };
            let seg = 8 + (rng.f() * 40.0) as usize;
            ring_sector_surface(a, b, 0.0, span, 0.0, rng.range(1.0, 15.0), seg)
        }
        _ => box_surface([0.0; 3], [rng.range(1.0, 40.0), rng.range(1.0, 40.0), rng.range(1.0, 40.0)]),
    }
}

#[test]
fn random_shapes_mesh_and_conform() {
    let mut rng = Rng(0x5eed_1234);
    let mut total_tets = 0;
    let mut worst_dihedral = 180.0f64;
    for case in 0..60 {
        let kind = case % 3;
        let (mut v, t) = shape(&mut rng, kind);
        rotate(&mut v, &mut rng);
        let vol = enclosed_volume(&v, &t);
        let h = vol.cbrt() * rng.range(0.08, 0.4);
        let m = tetrahedralize(&v, &t, &SizeGrid::constant(h), &TetMeshOptions::default()).unwrap_or_else(|e| panic!("case {case} kind {kind}: {e}"));
        assert!(m.stats.conforming, "case {case} kind {kind}: {:?}", m.stats);
        assert!((m.stats.volume - vol).abs() < 1e-7 * vol, "case {case}: volume {} vs {vol}", m.stats.volume);
        for tet in &m.tets {
            let p = tet.map(|x| m.points[x as usize]);
            assert!(tet_volume(p[0], p[1], p[2], p[3]) > 0.0, "case {case}: inverted element");
        }
        for f in &m.boundary {
            let s = t[f.source_tri as usize];
            let ns = cross(sub(v[s[1] as usize], v[s[0] as usize]), sub(v[s[2] as usize], v[s[0] as usize]));
            let p = f.v.map(|x| m.points[x as usize]);
            let nf = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            assert!(dot3(unit(ns), unit(nf)) > 0.99, "case {case} kind {kind}: boundary face mapped to a triangle facing elsewhere");
        }
        total_tets += m.tets.len();
        worst_dihedral = worst_dihedral.min(m.stats.min_dihedral_deg);
    }
    eprintln!("60 shapes, {total_tets} tets, worst min dihedral {worst_dihedral:.2} deg");
    // thin faceted rings still leave a few poor elements next to the facets (see the quality
    // test in tetmesh.rs); nothing may be flat
    assert!(worst_dihedral > 0.1, "worst min dihedral {worst_dihedral}");
}
