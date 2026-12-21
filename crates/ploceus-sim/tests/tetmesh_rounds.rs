//! Meshing parts with small rounds: a fillet is tessellated in narrow strips whose facets meet
//! at shallow creases. Protecting every such crease as if it were a sharp edge cascaded into
//! ever smaller triangles (fine FEA of a shelf with a 0.8 mm fillet ran for minutes), and
//! nothing stopped the mesher at its deadline: now it stops there, with what it was doing.

use ploceus_sim::tetmesh::*;
use std::time::{Duration, Instant};
use ploceus_sim_testmods::timing;

/// An outline with every corner rounded by `r` in `seg` facets.
fn rounded_outline(pts: &[[f64; 2]], r: f64, seg: usize) -> Vec<[f64; 2]> {
    let n = pts.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (p, a, b) = (pts[i], pts[(i + n - 1) % n], pts[(i + 1) % n]);
        let u = |q: [f64; 2]| {
            let d = [q[0] - p[0], q[1] - p[1]];
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
            [d[0] / l, d[1] / l]
        };
        let (ua, ub) = (u(a), u(b));
        let half = (ua[0] * ub[0] + ua[1] * ub[1]).clamp(-1.0, 1.0).acos() / 2.0;
        let t = r / half.tan();
        let bis = [ua[0] + ub[0], ua[1] + ub[1]];
        let bl = (bis[0] * bis[0] + bis[1] * bis[1]).sqrt();
        let c = [p[0] + bis[0] / bl * r / half.sin(), p[1] + bis[1] / bl * r / half.sin()];
        let s = [p[0] + ua[0] * t, p[1] + ua[1] * t];
        let e = [p[0] + ub[0] * t, p[1] + ub[1] * t];
        let a0 = (s[1] - c[1]).atan2(s[0] - c[0]);
        let mut a1 = (e[1] - c[1]).atan2(e[0] - c[0]);
        // the short way round
        while a1 - a0 > std::f64::consts::PI {
            a1 -= std::f64::consts::TAU;
        }
        while a0 - a1 > std::f64::consts::PI {
            a1 += std::f64::consts::TAU;
        }
        for k in 0..=seg {
            let ang = a0 + (a1 - a0) * k as f64 / seg as f64;
            out.push([c[0] + r * ang.cos(), c[1] + r * ang.sin()]);
        }
    }
    out
}

/// The shelf's section (deck, fence, leg and brace in one outline) with 0.8 mm rounds on every
/// corner, 70 mm long: long narrow facet strips along the length.
fn shelf() -> (Vec<P3>, Vec<[u32; 3]>) {
    let outline = [[-2.8, 0.0], [67.2, 0.0], [67.2, 4.0], [1.2, 4.0], [-0.8, 10.0], [-2.8, 10.0]];
    prism_surface(&rounded_outline(&outline, 0.8, 8), 0.0, 70.0)
}

#[test]
fn the_mesher_stops_at_its_deadline() {
    let (v, t) = shelf();
    let vol = enclosed_volume(&v, &t);
    let h = (vol * 12.5 / 200_000.0).cbrt();
    let slow = timing::starved();
    let t0 = Instant::now();
    let r = tetrahedralize(&v, &t, &SizeGrid::constant(h), &TetMeshOptions { deadline: Some(Instant::now() + Duration::from_millis(150)), ..Default::default() });
    let took = t0.elapsed();
    match r {
        Err(e @ MeshError::Budget { .. }) => assert!(e.to_string().starts_with("ran out of time "), "{e}"),
        Ok(m) => panic!("a 200k-element mesh in 150 ms? {:?}", m.stats),
        Err(e) => panic!("{e}"),
    }
    assert!(took < timing::limit(Duration::from_millis(1500), slow), "{took:?}");
}
