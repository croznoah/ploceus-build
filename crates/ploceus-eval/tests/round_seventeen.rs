//! Faults met in round 17 of the agent runs.
use ploceus_eval::{Model, digest, evaluate};

fn said<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.diags.iter().filter(|d| d.code == code).map(|d| d.message.as_str()).collect()
}

/// A figure cut off level: points of its round sides hung below the flat foot (0.12 mm at a
/// tolerance of 0.05), so it was said to stand on nothing.
#[test]
fn a_figure_cut_off_level_stands_on_its_foot() {
    let m = evaluate("design t\npart a material PLA print: -z {\n  belly = ellipsoid(88, 64, h: 52) at {x: 0, y: 0, z: 13}\n  feet = add ellipsoid(14, 20, h: 46) at {x: 35, y: -18, z: 17}\n  flat = cut box(200, 200, h: 60) at {x: 0, y: 0, z: -60}\n}\n");
    assert!(said(&m, "W0754").is_empty() && said(&m, "W0751").is_empty(), "{:?}", m.diags);
    let body = m.parts[0].body.as_ref().unwrap();
    for (chord_tol, max_angle) in [(0.05, 0.3), (0.01, 0.1)] {
        let k = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol, max_angle });
        let low = k.positions.iter().map(|p| p.z).fold(f64::MAX, f64::min);
        assert!(low > -chord_tol, "{low} below the foot at a tolerance of {chord_tol}");
    }
}

/// Of several load cases the worst is named before the long rest of the line.
#[test]
#[ignore = "nightly: ten minutes: many cases"]
fn the_worst_case_is_named_first() {
    let m = evaluate("design t\npart a material PETG {\n  base = box(40, 40, h: 6)\n  post = add box(10, 10, h: 40) on base.top\n}\npart cap material PETG {\n  lid = box(14, 14, h: 4) at {x: 0, y: 0, z: 46}\n}\nfixed a.base.bottom\nload 20 N on cap.lid.top toward -z\nloadcase knock { load 20 N on a.post.side(+x) toward -x }\ncheck assembly_safety(a) >= 1.1\n");
    let c = &m.checks[0];
    assert!(c.detail.contains(" in case knock, the worst of 2, at ("), "{}", c.detail);
}

/// A screw takes the insert it comes to first, not one of its size at the far end of the post.
#[test]
fn a_screw_takes_the_nearest_insert() {
    let m = evaluate("design t\npart base material PETG {\n  slab = box(30, 30, h: 3)\n  way = cut hole(M3) through on slab.bottom\n}\npart post material PETG {\n  body = box(20, 20, h: 60) at {x: 0, y: 0, z: 3}\n  low = cut hole(M3 insert, depth: 7) on body.bottom\n  high = cut hole(M3 insert, depth: 7) on body.top\n}\nhardware M3 heat-set insert x1 at post.high\nhardware M3 heat-set insert x1 at post.low\nhardware M3x10 pan screw x1 at base.way\n");
    assert!(!m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error), "{:?}", m.diags);
    assert!(said(&m, "W0582").is_empty(), "{:?}", m.diags);
    assert!(m.notes.iter().any(|n| n.text.contains("past the mouth of the insert in `post.low`")), "{:?}", m.notes);
}

/// The bevelled end of a rod held by that end is an outside edge, not a corner to round.
#[test]
fn a_bevel_at_the_held_end_is_no_inside_corner() {
    let src = |bevel: &str| format!("design t\npart rod material steel {{\n  bar = cylinder(d: 8, h: 120) at {{x: 0, y: 0, z: 0}} along +x\n{bevel}}}\nfixed rod.bar.bottom\nload 60 N on rod.bar.top toward -z\ncheck safety_factor(rod) >= 1\n");
    let m = evaluate(&src("  ease = chamfer bar.bottom.edges 0.5\n"));
    assert!(said(&m, "W0644").is_empty(), "{:?}", m.diags);
}

/// A floor that is mostly holes holds no water, whatever it stands on.
#[test]
fn a_honeycomb_floor_holds_no_water() {
    let src = |af: f64| format!("design t\npart tray material PLA {{\n  body = box(80, 60, h: 20)\n  room = cut box(75, 55, depth: 18) on body.top\n  comb = cut hex(af: {af}, depth: 2) on room.floor at hexgrid(10, w: 70, h: 50)\n}}\ncheck water_held(tray) <= 1 ml\n");
    let m = evaluate(&src(8.0));
    let text = digest(&m, &src(8.0), "t.weave");
    assert_eq!(m.checks[0].pass, Some(true), "{} {:?}", m.checks[0].detail, m.diags);
    assert!(!text.contains("of water standing"), "{text}");
}
