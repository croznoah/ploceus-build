//! Feature sequences `panda seqfuzz` generated that break, reduced with `panda reduce` to the
//! lines that matter. Known failures are ignored until they pass
//! (`cargo test --release -p panda-eval seqfuzz_known:: -- --ignored`); when one passes, drop
//! the `#[ignore]` so it stays fixed.

use panda_eval::evaluate;

/// Every part built, its solid valid and its mesh too (what export checks), and no error.
fn builds_valid(src: &str) -> Result<(), String> {
    let m = evaluate(src);
    let errs: Vec<String> = m.diags.iter().filter(|d| d.code.starts_with('E')).map(|d| format!("{}: {}", d.code, d.message)).collect();
    if !errs.is_empty() {
        return Err(errs.join("\n"));
    }
    for p in &m.parts {
        let b = p.body.as_ref().ok_or(format!("{} has no body", p.name))?;
        let v = panda_kernel::validate(b);
        if !v.is_valid() {
            return Err(format!("{}: {:?}", p.name, v.problems));
        }
        let mesh = panda_kernel::tessellate(b, &panda_kernel::MeshParams::default());
        let v = panda_kernel::validate_mesh(&mesh, Some(b));
        if !v.is_valid() {
            return Err(format!("{} mesh: {:?}", p.name, v.problems));
        }
    }
    Ok(())
}

/// Seed 0x5e91 program 0: a shell of a chamfered rounded box with a cut in its top makes faces
/// that cross (E0598) instead of building or refusing.
#[test]
#[ignore = "known failure: shell after a chamfer makes crossing faces"]
fn shell_of_a_chamfered_rounded_box() {
    let src = "part p {\n  base = rounded_box(size(10, 10), h: 3)\n  f1 = chamfer base.top.edges 2\n  f2 = cut box(1, 1, h: 1) on base.top at {y: 1}\n  f3 = shell base.bottom 2\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9b1 program 25: `fillet outside` of a 1 mm plate with a boss and a pocket inset
/// through it: mesh triangles of the pocket and the rounds pass through each other (0.03 mm).
#[test]
#[ignore = "known failure: fillet outside over a pocket through a thin plate"]
fn fillet_outside_over_a_pocket_in_a_thin_plate() {
    let src = "part p {\n  base = box(60, 20, h: 1)\n  f9 = add cylinder(d: 4, h: 1) on base.top at {x: 23.625}\n  f13 = cut pocket(inset: 5, depth: 1) on base.top\n  soft = fillet outside 1\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9b1 program 74: rounding the top of a 1 mm rounded plate with holes through it:
/// the round's faces cross each other (E0598 in the full program; here its mesh triangles
/// cross) where it should refuse or build.
#[test]
#[ignore = "known failure: a round over holes in a thin rounded plate"]
fn round_of_a_thin_plate_with_holes() {
    let src = "part p {\n  base = rounded_box(size(20, 10), h: 1)\n  f4 = cut hole(d: 2) on base.top at {x: -2.031, y: -1.719} through\n  f6 = cut hole(d: 2) on base.top at row(2, 8) through\n  f7 = fillet base.top.edges 0.4\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9b1 program 92: a hole cut through a rounded hole rim, tangent to a boss:
/// "boolean produced an invalid body" (E0520 with no fix that applies).
#[test]
#[ignore = "known failure: a cut tangent to a boss through a rounded rim"]
fn hole_through_a_round_tangent_to_a_boss() {
    let src = "part p {\n  base = cylinder(d: 30, h: 13)\n  f2 = cut hole(d: 2) on base.top at row(2, 5) through\n  f4 = fillet f2.opening.edges 1\n  f5 = add cylinder(d: 1, h: 2) on base.top at {x: 2}\n  f6 = cut hole(d: 3) on base.top at row(2, 8) through\n}\n";
    builds_valid(src).unwrap();
}
