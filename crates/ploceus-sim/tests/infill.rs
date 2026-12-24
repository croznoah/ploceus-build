//! Parts printed with solid walls round a sparse infill, against composite beam theory and
//! against the same walls modelled as walls.

use ploceus_sim::fea::{Elastic, FeaOptions, FeaProblem, FeaResult, Load, Support, solve};
use ploceus_sim::infill::{Core, infill_stiffness};
use ploceus_sim::tetmesh::box_surface;
use std::time::Duration;

const E: f64 = 2300.0;
const NU: f64 = 0.35;

/// A bar along x, `b` wide and `h` high, held at x = 0 and pushed down at its end.
fn bar(l: f64, b: f64, h: f64, p: f64, core: Option<Core>) -> FeaResult {
    let (vertices, triangles) = box_surface([0.0; 3], [l, b, h]);
    let at = |x: f64| -> Vec<u32> { (0..triangles.len() as u32).filter(|&t| triangles[t as usize].iter().all(|&v| (vertices[v as usize][0] - x).abs() < 1e-9)).collect() };
    let (held, tip) = (at(0.0), at(l));
    let material = Elastic::isotropic(E, NU, 1240.0).printed(core);
    let options = FeaOptions { budget: Duration::from_secs(60), ..Default::default() };
    solve(&FeaProblem { supports: vec![Support::fixed("wall", held)], loads: vec![Load::force("tip", tip, [0.0, 0.0, -p])], vertices, triangles, material, options }).unwrap()
}

/// Second moment and area, weighed by stiffness, of `b` x `h` with `s` of wall at the sides and `f` at top and bottom.
fn section(b: f64, h: f64, s: f64, f: f64, k: f64) -> (f64, f64) {
    let (bi, hi) = (b - 2.0 * s, h - 2.0 * f);
    ((b * h.powi(3) - (1.0 - k) * bi * hi.powi(3)) / 12.0, b * h - (1.0 - k) * bi * hi)
}

#[test]
fn a_sparse_bar_bends_as_its_walls_and_infill_do() {
    let (l, b, h, p) = (120.0, 12.0, 12.0, 10.0);
    for fill in [0.15, 0.4] {
        let core = Core::new(fill, [0.0, 0.0, 1.0], 0.9, 0.8).unwrap();
        let r = bar(l, b, h, p, Some(core));
        let k = infill_stiffness(fill);
        let (i, _) = section(b, h, 0.9, 0.8, k);
        // The upright walls and the infill carry the shear.
        let shear = 1.2 * p * l / (E / (2.0 * (1.0 + NU)) * (2.0 * 0.9 * h + k * (b - 1.8) * h));
        let want = p * l.powi(3) / (3.0 * E * i) + shear;
        let got = r.max_displacement.value;
        assert!((got / want - 1.0).abs() < 0.04, "{fill}: tip {got} against {want}");
        // The stress along the top: right on the whole, and nowhere far off (an element is a few
        // walls thick).
        let of = |q: usize| {
            let x = 40.0 + q as f64 * 1.7;
            let s = r.stress_at([x, b * (0.15 + 0.07 * (q * 7 % 10) as f64), h - 1e-6]).unwrap()[0];
            s / (p * (l - x) * (h / 2.0) / i)
        };
        let s: Vec<f64> = (0..30).map(of).collect();
        let mean = s.iter().sum::<f64>() / 30.0;
        assert!((mean - 1.0).abs() < 0.03, "{fill}: {mean} of the stress in theory");
        assert!(s.iter().all(|s| (s - 1.0).abs() < 0.15), "{fill}: {s:?}");
        assert!(r.imbalance() < 1e-3);
    }
}

#[test]
fn how_it_lies_decides_which_walls_are_layers() {
    // On its side: four layers of 0.2 at the sides and two lines on top.
    let of = |up| bar(100.0, 8.0, 14.0, 10.0, Core::new(0.15, up, 1.35, 0.4)).max_displacement.value;
    let (flat, side) = (of([0.0, 0.0, 1.0]), of([0.0, 1.0, 0.0]));
    let i = |s, f| section(8.0, 14.0, s, f, infill_stiffness(0.15)).0;
    let want = i(0.4, 1.35) / i(1.35, 0.4);
    assert!((flat / side / want - 1.0).abs() < 0.05, "{} against {want}", flat / side);
}

#[test]
fn a_thin_part_and_a_full_one_are_solid() {
    let core = Core::new(0.15, [0.0, 0.0, 1.0], 0.9, 0.8);
    let (thin, solid) = (bar(40.0, 10.0, 1.5, 0.5, core), bar(40.0, 10.0, 1.5, 0.5, None));
    assert_eq!(thin.max_displacement.value, solid.max_displacement.value);
    assert_eq!(thin.max_von_mises.value, solid.max_von_mises.value);
    assert!(Core::new(1.0, [0.0, 0.0, 1.0], 0.9, 0.8).is_none());
}

#[test]
fn it_weighs_what_it_prints_with() {
    let (l, b, h) = (80.0, 10.0, 10.0);
    let (vertices, triangles) = box_surface([0.0; 3], [l, b, h]);
    let held = (0..triangles.len() as u32).filter(|&t| triangles[t as usize].iter().all(|&v| vertices[v as usize][0] < 1e-9)).collect();
    let material = Elastic::isotropic(E, NU, 1240.0).printed(Core::new(0.2, [0.0, 0.0, 1.0], 0.9, 0.8));
    let r = solve(&FeaProblem { supports: vec![Support::fixed("wall", held)], loads: vec![Load::gravity([0.0, 0.0, -1.0])], vertices, triangles, material, options: FeaOptions { budget: Duration::from_secs(60), ..Default::default() } }).unwrap();
    let inside = (l - 1.8) * (b - 1.8) * (h - 1.6);
    let want = 1240e-9 * 9.80665 * (l * b * h - 0.8 * inside);
    let got = r.reactions[0].force[2];
    assert!((got / want - 1.0).abs() < 0.02, "{got} N against {want}");
}

#[test]
fn heat_crosses_infill_slower_than_plastic() {
    use ploceus_sim::infill::infill_conductivity;
    use ploceus_sim::solidmesh::SolidMesh;
    use ploceus_sim::thermal::{Boundary, Region, ThermalOptions, ThermalPart, ThermalSetup, solve};
    use ploceus_geom::v3;
    // A slab 20 mm thick, hot below and cold above, its sides against foam.
    let (w, t, k) = (40.0, 20.0, 0.13);
    let (v, tri) = box_surface([0.0; 3], [w, w, t]);
    let mesh = SolidMesh::new(v.iter().map(|p| v3(p[0], p[1], p[2])).collect(), tri);
    let flow = |core| {
        let part = ThermalPart { core, ..ThermalPart::new("slab", mesh.clone(), k) };
        let mut s = ThermalSetup::new(vec![part], 20.0);
        let face = |z: f64| Region::Box { lo: v3(-1.0, -1.0, z - 0.01), hi: v3(w + 1.0, w + 1.0, z + 0.01) };
        s.boundaries = vec![Boundary::Insulated { region: Region::Whole }, Boundary::Fixed { region: face(0.0), temp_c: 60.0 }, Boundary::Fixed { region: face(t), temp_c: 20.0 }];
        let r = solve(&s, &ThermalOptions { cell: Some(0.5), max_cells: 400_000, budget: Duration::from_secs(60), ..Default::default() }).unwrap();
        // Up through it: from how warm it is just inside the bottom.
        let at = |z: f64| r.temp_at(v3(w / 2.0, w / 2.0, z)).unwrap();
        (at(5.25) - at(14.75)) / 9.5
    };
    let (solid, sparse) = (flow(None), flow(Core::new(0.15, [0.0, 0.0, 1.0], 0.9, 0.8)));
    assert!((solid - 40.0 / t).abs() < 0.02, "{solid} K/mm");
    // Nearly all of the drop is over the infill: it is the skins that pass heat on.
    let ki = infill_conductivity(0.15, k);
    assert!((ki - 0.0379).abs() < 5e-4, "{ki}");
    let want = 40.0 / (t - 1.6 + 1.6 * ki / k);
    assert!((sparse / want - 1.0).abs() < 0.03, "{sparse} against {want} K/mm");
}

#[test]
fn a_bore_in_a_sparse_wall() {
    use ploceus_sim::infill::bore;
    // All solid: nothing changes. With nothing between, the inner wall holds all of it.
    let (h, g) = bore(20.0, 26.0, 0.9, 1.0, NU, false);
    assert!((h - 1.0).abs() < 1e-12 && (g - 1.0).abs() < 1e-12);
    let lame = |ri: f64, ro: f64| (ro * ro + ri * ri) / (ro * ro - ri * ri);
    let (h, _) = bore(20.0, 26.0, 0.9, 1e-9, NU, false);
    assert!((h - lame(20.0, 20.9) / lame(20.0, 26.0)).abs() < 1e-4, "{h}");
    let (h, _) = bore(20.0, 26.0, 0.9, 0.06, NU, false);
    assert!(h > 1.5 && h < lame(20.0, 20.9) / lame(20.0, 26.0), "{h}");
    let (h, g) = bore(20.0, 26.0, 0.9, 1e-9, NU, true);
    let ball = |ri: f64, ro: f64| (ro.powi(3) + 2.0 * ri.powi(3)) / (2.0 * (ro.powi(3) - ri.powi(3)));
    assert!((h - ball(20.0, 20.9) / ball(20.0, 26.0)).abs() < 1e-4 && g > 1.0, "{h}");
}
