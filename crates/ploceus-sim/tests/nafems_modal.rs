//! The published NAFEMS benchmarks for how solid parts ring ("The Standard NAFEMS Benchmarks", TNSB rev. 3,
//! October 1990). Lengths there are in m, here in mm.

use ploceus_sim::fea::*;
use ploceus_sim::modal::*;
use ploceus_sim::tetmesh::{P3, box_surface};

fn on(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    (0..t.len() as u32).filter(|&i| t[i as usize].iter().all(|&j| f(v[j as usize]))).collect()
}

fn slide(name: &str, triangles: Vec<u32>) -> Support {
    Support { name: name.into(), triangles, kind: SupportKind::Slide }
}

fn rings(v: Vec<P3>, t: Vec<[u32; 3]>, supports: Vec<Support>, size: f64, n: usize) -> Vec<f64> {
    let options = FeaOptions { size: Some(size), adaptive: false, ..Default::default() };
    let p = FeaProblem { vertices: v, triangles: t, material: Elastic::isotropic(200_000.0, 0.3, 8000.0), supports, loads: Vec::new(), options };
    modes(&p, &ModalOptions { modes: n, ..Default::default() }).unwrap().modes.iter().map(|m| m.hz).collect()
}

/// FV32: a flat plate that narrows from 5 m to 1 m over 10 m, held at its wide end, in its own plane.
#[test]
fn fv32_a_plate_that_narrows() {
    // (Kept in its plane by a face that slides: half of a plate twice as thick.)
    let (mut v, t) = box_surface([0.0, -0.5, 0.0], [10_000.0, 0.5, 50.0]);
    v.iter_mut().for_each(|p| p[1] *= 5000.0 - 0.4 * p[0]);
    let held = vec![Support::fixed("wide end", on(&v, &t, |p| p[0] == 0.0)), slide("under", on(&v, &t, |p| p[2] == 0.0))];
    let f = rings(v, t, held, 250.0, 6);
    let want = [44.623, 130.03, 162.70, 246.05, 379.90, 391.44];
    f.iter().zip(want).for_each(|(f, w)| println!("FV32: {f:.3} Hz, published {w} ({:+.2}%)", 100.0 * (f / w - 1.0)));
    assert!(f.iter().zip(want).all(|(f, w)| (f / w - 1.0).abs() < 0.01), "{f:?}");
}

/// FV52: a thick plate, 10 m square, held up along its four lower edges. A line holds up nothing in a solid
/// if it is thin enough, so how it rings hangs on how wide that is: what is published lies between a line of
/// a fiftieth and one of a twentieth of the thickness. (A quarter of it, even both ways: its first way to ring.)
#[test]
fn fv52_a_thick_plate() {
    let hz = |wide: f64, size: f64| {
        let c = [0.0, 5000.0 - wide, 5000.0];
        let v: Vec<P3> = (0..18).map(|i| [c[i % 3], c[i / 3 % 3], 1000.0 * (i / 9) as f64]).collect();
        let n = |i: usize, j: usize, k: usize| (9 * k + 3 * j + i) as u32;
        let mut t: Vec<[u32; 3]> = Vec::new();
        let mut quad = |a: u32, b: u32, c: u32, d: u32| t.extend([[a, b, c], [a, c, d]]);
        for i in 0..2 {
            for j in 0..2 {
                quad(n(i, j, 0), n(i, j + 1, 0), n(i + 1, j + 1, 0), n(i + 1, j, 0));
                quad(n(i, j, 1), n(i + 1, j, 1), n(i + 1, j + 1, 1), n(i, j + 1, 1));
            }
            quad(n(i, 0, 0), n(i + 1, 0, 0), n(i + 1, 0, 1), n(i, 0, 1));
            quad(n(i + 1, 2, 0), n(i, 2, 0), n(i, 2, 1), n(i + 1, 2, 1));
            quad(n(0, i + 1, 0), n(0, i, 0), n(0, i, 1), n(0, i + 1, 1));
            quad(n(2, i, 0), n(2, i + 1, 0), n(2, i + 1, 1), n(2, i, 1));
        }
        let low = |k: usize| on(&v, &t, |p| p[2] == 0.0 && p[k] >= c[1]);
        let mut edge = low(0);
        edge.extend(low(1).into_iter().filter(|i| !edge.contains(i)).collect::<Vec<_>>());
        let held = vec![slide("edge", edge), slide("x0", on(&v, &t, |p| p[0] == 0.0)), slide("y0", on(&v, &t, |p| p[1] == 0.0))];
        rings(v, t, held, size, 1)[0]
    };
    let (thin, thick) = (hz(20.0, 200.0), hz(50.0, 200.0));
    println!("FV52: {thin:.3} to {thick:.3} Hz, published 44.092");
    assert!(thin < 44.092 && 44.092 < thick && thick < 1.03 * thin, "{thin} to {thick}");
    // On a coarse mesh all of the line is held too: it is stiffer there, never softer. (Of a line narrower
    // than the elements only some was held, and it rang a tenth too slowly.)
    let coarse = hz(20.0, 300.0);
    assert!(coarse > thin && coarse < 1.01 * thin, "{coarse} on a coarse mesh, {thin} on a fine one");
}
