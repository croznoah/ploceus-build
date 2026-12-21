//! End-to-end uses of the reduced models the way the evaluator will chain them: classify,
//! solve, check strength by print orientation, then creep and fatigue, and read the facts.

use ploceus_geom::Vec3;
use ploceus_sim::creep::{creep_along, deflection_after};
use ploceus_sim::fatigue::{fatigue_life, MeanStress};
use ploceus_sim::material::lookup;
use ploceus_sim::reduced::*;

#[test]
fn shelf_bracket_arm_over_a_year() {
    let petg = lookup("PETG").unwrap();
    let frame = petg.printed(Vec3::Z);
    let shape = ShapeDescriptor { extents: [120.0, 12.0, 8.0], ..Default::default() };
    let c = classify(&shape);
    assert_eq!(c.kind, ModelKind::Beam);
    // 2 kg of books at the tip of a 120 mm arm, 8 wide × 12 deep, printed lying flat (arm along x).
    let sec = Section::Rect { w: 8.0, h: 12.0 };
    let r = Beam::new(120.0, sec, frame.modulus_along(Vec3::X), Support::Cantilever)
        .with_shear(petg.g_xy())
        .point(120.0, 19.62)
        .solve()
        .unwrap();
    let facts = r.facts();
    assert!(facts[0].starts_with("beam (cantilever, 120 mm, rect 8 wide × 12 deep): deflection"), "{}", facts[0]);
    let s = r.safety(&frame, Vec3::X);
    assert!(s.factor > 1.0, "{}", s.text);
    // A year of holding the load: deflection grows, the result says by how much.
    let (d, cr) = deflection_after(petg, r.max_deflection, r.max_stress, 24.0 * 365.0, 23.0);
    assert!(d > r.max_deflection * 1.3, "{d} vs {}", r.max_deflection);
    assert!(cr.facts()[0].contains("deflections grow"));
    // Printed standing up, the same arm creeps more and is flagged.
    let standing = creep_along(&frame, Vec3::Z, r.max_stress, 24.0 * 365.0, 23.0);
    assert!(standing.total_strain > cr.total_strain);
    // Loading and unloading it daily for ten years.
    let f = fatigue_life(&frame, Vec3::X, 0.0, r.max_stress, MeanStress::Goodman);
    assert!(f.cycles > 3650.0, "{}", f.cycles_text());
}

#[test]
fn lid_plate_and_hook_facts() {
    let pla = lookup("PLA").unwrap();
    let c = classify(&ShapeDescriptor { extents: [100.0, 60.0, 2.0], ..Default::default() });
    assert_eq!(c.kind, ModelKind::Plate);
    let p = Plate { shape: PlateShape::Rect { a: 100.0, b: 60.0 }, thickness: 2.0, e: pla.e_xy, poisson: pla.poisson, edges: Edges::Clamped, pressure: 0.002 }
        .solve()
        .unwrap();
    assert!(p.facts()[0].contains("middle of the long edges"));
    let h = Hook { section: CurvedSection::Rect { b: 6.0, h: 5.0 }, bowl_radius: 8.0, shank: 25.0, e: pla.e_xy, load: 30.0 }.solve().unwrap();
    let f = h.facts();
    assert!(f[0].starts_with("hook (rect 6 wide × 5 deep, bowl radius 8 mm, shank 25 mm, 30 N): peak stress"), "{}", f[0]);
    assert!(f.last().unwrap().starts_with("assumes Winkler-Bach"));
}
