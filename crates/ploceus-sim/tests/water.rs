//! Water against known basins: a tray's pocket, a notched rim, two basins where one spills
//! into the other, a cup draining through a hole (Torricelli), side openings, a tilted tray,
//! and where rain runs off a slope.

use ploceus_geom::{Vec3, v3};
use ploceus_sim::solidmesh::SolidMesh;
use ploceus_sim::water::*;

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs()
}

/// A voxel solid of 1 mm cells over `dims`, solid where `f(x, y, z)` (cell centre) says.
fn solid(dims: [usize; 3], f: impl Fn(f64, f64, f64) -> bool) -> SolidMesh {
    SolidMesh::from_voxels(Vec3::ZERO, 1.0, dims, |i, j, k| f(i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5))
}

fn opts() -> WaterOptions {
    WaterOptions { cell: Some(0.5), surface_tension: false, ..Default::default() }
}

#[test]
fn tray_pocket_holds_its_volume() {
    let tray = solid([60, 40, 10], |x, y, z| !(x > 5.0 && x < 55.0 && y > 5.0 && y < 35.0 && z > 4.0));
    let r = analyse(&tray, &opts());
    assert_eq!(r.basins.len(), 1);
    let b = &r.basins[0];
    assert!(near(b.volume, 50.0 * 30.0 * 6.0, 1e-6), "{}", b.volume);
    assert!(near(b.deepest, 6.0, 1e-9) && near(b.level, 10.0, 1e-9));
    assert!(matches!(b.spills_to, SpillTo::OffPart(_)));
    assert_eq!(b.drain_time_s, None);
    assert!(near(r.left, 9000.0, 1e-6));
    let facts = r.facts("tray").join("\n");
    assert!(facts.contains("9.00 ml when full") && facts.contains("no drain"), "{facts}");
}

#[test]
fn a_notch_in_the_rim_sets_the_level() {
    let tray = solid([60, 40, 10], |x, y, z| {
        let pocket = x > 5.0 && x < 55.0 && y > 5.0 && y < 35.0 && z > 4.0;
        let notch = x > 54.0 && y > 15.0 && y < 25.0 && z > 7.0;
        !(pocket || notch)
    });
    let r = analyse(&tray, &opts());
    let b = &r.basins[0];
    assert!(near(b.volume, 50.0 * 30.0 * 3.0, 1e-6), "{}", b.volume);
    assert!(b.sill.x > 53.0 && b.sill.y > 14.0 && b.sill.y < 26.0, "{:?}", b.sill);
    match b.spills_to {
        SpillTo::OffPart(p) => assert!(p.x > 55.0, "{p:?}"),
        ref s => panic!("{s:?}"),
    }
}

#[test]
fn upper_basin_spills_into_lower_one() {
    // A: floor 4, spills through a notch at 8 into B; B: floor 2, spills out at 5.
    let block = solid([80, 30, 10], |x, y, z| {
        let a = x > 5.0 && x < 35.0 && y > 5.0 && y < 25.0 && z > 4.0;
        let b = x > 45.0 && x < 75.0 && y > 5.0 && y < 25.0 && z > 2.0;
        let ab = x > 34.0 && x < 46.0 && y > 12.0 && y < 18.0 && z > 8.0;
        let out = x > 74.0 && y > 12.0 && y < 18.0 && z > 5.0;
        !(a || b || ab || out)
    });
    let r = analyse(&block, &opts());
    assert_eq!(r.basins.len(), 2, "{:#?}", r.basins);
    let ia = r.basins.iter().position(|b| b.lowest.x < 40.0).unwrap();
    let ib = 1 - ia;
    assert!(near(r.basins[ia].volume, 30.0 * 20.0 * 4.0, 1e-6), "{}", r.basins[ia].volume);
    assert!(near(r.basins[ib].volume, 30.0 * 20.0 * 3.0, 1e-6), "{}", r.basins[ib].volume);
    assert_eq!(r.basins[ia].spills_to, SpillTo::Basin(ib));
    assert!(matches!(r.basins[ib].spills_to, SpillTo::OffPart(p) if p.x > 75.0));
    let facts = r.facts("block").join("\n");
    assert!(facts.contains(&format!("into basin {}", ib + 1)), "{facts}");
}

#[test]
fn cup_drains_through_its_floor_hole_in_torricelli_time() {
    // 30 x 30 cavity, floor at 5, 25 deep, a 4 x 4 hole through the floor; held up.
    let cup = solid([40, 40, 30], |x, y, z| {
        let cavity = x > 5.0 && x < 35.0 && y > 5.0 && y < 35.0 && z > 5.0;
        let hole = x > 18.0 && x < 22.0 && y > 18.0 && y < 22.0;
        !(cavity || hole)
    });
    let r = analyse(&cup, &opts());
    assert_eq!(r.basins.len(), 1);
    let b = &r.basins[0];
    assert!(near(b.volume, 900.0 * 25.0, 1e-6));
    assert_eq!(b.drains.len(), 1);
    assert!(near(b.drains[0].area_mm2, 16.0, 1e-9));
    let exact = 900.0 / (0.61 * 16.0) * (2.0 * 25.0 / 9806.65f64).sqrt();
    let t = b.drain_time_s.unwrap();
    assert!(near(t, exact, 0.01), "{t} vs {exact}");
    assert!(r.left < 1.0, "{}", r.left);
    // Surface tension holds water over a hole this small.
    let st = analyse(&cup, &WaterOptions { surface_tension: true, ..opts() });
    let b = &st.basins[0];
    let head = 4.0 * 0.072 / (1000.0 * 9.80665) * 1e6 / b.drains[0].diameter_mm;
    assert!(head > 6.0 && head < 7.0, "{head}");
    assert!(near(b.left, 900.0 * head, 0.01), "{} vs {}", b.left, 900.0 * head);
    assert!(b.drain_time_s.unwrap() < t);
    let facts = st.facts("cup").join("\n");
    eprintln!("{facts}\n{}", analyse(&cup, &opts()).facts("cup").join("\n"));
    assert!(facts.contains("held by surface tension"), "{facts}");
    // Standing on the counter the hole cannot drain: the note says to raise it.
    let oc = analyse(&cup, &WaterOptions { on_counter: true, ..opts() });
    assert!(oc.basins[0].drains.is_empty());
    assert!(oc.notes.iter().any(|n| n.contains("raise the part on feet")), "{:?}", oc.notes);
}

#[test]
fn side_opening_drains_to_its_sill() {
    let cup = solid([40, 40, 30], |x, y, z| {
        let cavity = x > 5.0 && x < 35.0 && y > 5.0 && y < 35.0 && z > 5.0;
        let slot = x > 34.0 && y > 18.0 && y < 22.0 && z > 15.0 && z < 18.0;
        !(cavity || slot)
    });
    let r = analyse(&cup, &opts());
    assert!(near(r.basins[0].volume, 900.0 * 10.0, 1e-6), "{}", r.basins[0].volume);
}

#[test]
fn tilted_tray_keeps_a_wedge() {
    // Tray pocket 50 (x) x 30 (y) x 6 deep, gravity 45° toward +x and down: the water left
    // is a right triangle 6 x 6 in section, 30 long.
    let tray = solid([60, 40, 10], |x, y, z| !(x > 5.0 && x < 55.0 && y > 5.0 && y < 35.0 && z > 4.0));
    let r = analyse(&tray, &WaterOptions { down: v3(1.0, 0.0, -1.0), cell: Some(0.2), ..opts() });
    let v: f64 = r.basins.iter().map(|b| b.volume).sum();
    assert!(near(v, 18.0 * 30.0, 0.08), "{v}");
    assert!(r.basins[0].lowest.x > 50.0, "{:?}", r.basins[0].lowest);
}

#[test]
fn rain_runs_off_the_low_edge_of_a_slope() {
    // Steps falling toward -x between two side walls.
    let roof = solid([40, 30, 20], |x, y, z| {
        let wall = y < 2.0 || y > 28.0;
        z < 2.0 + x / 2.0 || (wall && z < 20.0)
    });
    let r = analyse(&roof, &opts());
    assert!(r.basins.is_empty(), "{:#?}", r.basins);
    // Most leaves over the low edge, all along it; the rest is rain on the walls' flat tops
    // (4 of 30 mm) that falls off their outer sides.
    let main = &r.runoff[0];
    assert!(main.at.x < 1.0 && main.share > 0.8 && main.share <= 1.0, "{:#?}", r.runoff);
    assert!(main.lo.y < 3.0 && main.hi.y > 27.0, "{:?}..{:?}", main.lo, main.hi);
    let total: f64 = r.runoff.iter().map(|r| r.share).sum();
    assert!(total > 0.97, "{total}");
    let facts = r.facts("roof").join("\n");
    assert!(facts.contains("nothing pools") && facts.contains("rain leaves over the edge"), "{facts}");
}
