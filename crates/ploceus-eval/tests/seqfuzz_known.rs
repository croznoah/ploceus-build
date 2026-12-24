//! Feature sequences `ploceus seqfuzz` generated that break, reduced with `ploceus reduce` to the
//! lines that matter. Known failures are ignored until they pass
//! (`cargo test --release -p ploceus-eval seqfuzz_known:: -- --ignored`); when one passes, drop
//! the `#[ignore]` so it stays fixed.

use ploceus_eval::evaluate;

/// Every part built, its solid valid and its mesh too (what export checks), and no error.
fn builds_valid(src: &str) -> Result<(), String> {
    let m = evaluate(src);
    let errs: Vec<String> = m.diags.iter().filter(|d| d.code.starts_with('E')).map(|d| format!("{}: {}", d.code, d.message)).collect();
    if !errs.is_empty() {
        return Err(errs.join("\n"));
    }
    for p in &m.parts {
        let b = p.body.as_ref().ok_or(format!("{} has no body", p.name))?;
        let v = ploceus_kernel::validate(b);
        if !v.is_valid() {
            return Err(format!("{}: {:?}", p.name, v.problems));
        }
        let mesh = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams::default());
        let v = ploceus_kernel::validate_mesh(&mesh, Some(b));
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
    let src = "part p material PLA {\n  base = rounded_box(size(10, 10), h: 3)\n  f1 = chamfer base.top.edges 2\n  f2 = cut box(1, 1, h: 1) on base.top at {y: 1}\n  f3 = shell base.bottom 2\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9b1 program 25: `fillet outside` of a 1 mm plate with a boss and a pocket inset
/// through it: mesh triangles of the pocket and the rounds pass through each other (0.03 mm).
/// Fixed (mesh grid points kept a chord tolerance clear of face boundaries, `mesh.rs`).
#[test]
fn fillet_outside_over_a_pocket_in_a_thin_plate() {
    let src = "part p material PLA {\n  base = box(60, 20, h: 1)\n  f9 = add cylinder(d: 4, h: 1) on base.top at {x: 23.625}\n  f13 = cut pocket(inset: 5, depth: 1) on base.top\n  soft = fillet outside 1\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9b1 program 74: rounding the top of a 1 mm rounded plate with holes through it:
/// the round's faces cross each other (E0598 in the full program; here its mesh triangles
/// cross) where it should refuse or build.
#[test]
#[ignore = "known failure: a round over holes in a thin rounded plate"]
fn round_of_a_thin_plate_with_holes() {
    let src = "part p material PLA {\n  base = rounded_box(size(20, 10), h: 1)\n  f4 = cut hole(d: 2) on base.top at {x: -2.031, y: -1.719} through\n  f6 = cut hole(d: 2) on base.top at row(2, 8) through\n  f7 = fillet base.top.edges 0.4\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9b1 program 92: a hole cut through a rounded hole rim, tangent to a boss:
/// "boolean produced an invalid body" (E0520 with no fix that applies).
#[test]
#[ignore = "known failure: a cut tangent to a boss through a rounded rim"]
fn hole_through_a_round_tangent_to_a_boss() {
    let src = "part p material PLA {\n  base = cylinder(d: 30, h: 13)\n  f2 = cut hole(d: 2) on base.top at row(2, 5) through\n  f4 = fillet f2.opening.edges 1\n  f5 = add cylinder(d: 1, h: 2) on base.top at {x: 2}\n  f6 = cut hole(d: 3) on base.top at row(2, 8) through\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9a1 program 60: `fillet outside` of a rounded plate with a 1 mm pocket holding a block
/// and a boss: the rounds' mesh triangles pass through each other.
/// Fixed (mesh grid points kept a chord tolerance clear of face boundaries, `mesh.rs`).
#[test]
fn fillet_outside_over_blocks_in_a_shallow_pocket() {
    let src = "part p material PLA {\n  base = rounded_box(size(80, 20), h: 3)\n  f0 = cut pocket(inset: 1, depth: 1) on base.top\n  f2a = add box(8, 5, h: 3) on f0.floor at {x: -10.125}\n  f6 = add cylinder(d: 12, h: 1) on f0.floor at {x: -17.188, y: -1}\n  soft = fillet outside 1\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9a1 program 87 (e = 8.01): holes cut through rounded hole rims beside a block:
/// "boolean produced an invalid body" (E0520 with no fix that applies).
#[test]
#[ignore = "known failure: holes cut through rounded rims beside a block"]
fn holes_through_rounded_rims_beside_a_block() {
    let src = "part p material PLA {\n  base = box(65, 40, h: 25)\n  f0 = cut hole(d: 3) on base.top at row(2, 8) through\n  f2 = fillet f0.opening.edges 0.2\n  f3 = add box(10, 4, h: 8.01) on base.top at {x: -8}\n  f11 = cut hole(d: 3) on base.top at row(3, 5) through\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9a1 program 186: a block added across a boss whose top was rounded, on a tiny
/// rounded base: mesh triangles pass through each other.
/// Fixed (mesh grid points kept a chord tolerance clear of face boundaries, `mesh.rs`).
#[test]
fn a_block_on_a_rounded_boss_top() {
    let src = "part p material PLA {\n  base = rounded_box(size(1, 1), h: 1)\n  f3 = add cylinder(d: 4, h: 1) on base.top at {x: 1, y: -3.625}\n  f4 = fillet [f3.top.edges] 1\n  f6 = add box(2, 5, h: 1) on base.top at {x: 1, y: 0.688}\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x5e9a1 program 240: holes cut through the rounded rim of a blind hole next to a boss
/// in a 1 mm disc: mesh triangles pass through each other.
/// Fixed (mesh grid points kept a chord tolerance clear of face boundaries, `mesh.rs`).
#[test]
fn a_hole_through_a_rounded_blind_hole_rim_in_a_thin_disc() {
    let src = "part p material PLA {\n  base = cylinder(d: 50, h: 1)\n  f0 = cut hole(d: 6.5, depth: 1) on base.top at {x: -12.16, y: -4.56}\n  f1 = add cylinder(d: 3, h: 1) on base.top at {x: -11.91, y: -1.489}\n  f2 = fillet f0.opening.edges 0.7\n  f7 = cut hole(d: 3) on base.top at row(4, 8) through\n}\n";
    builds_valid(src).unwrap();
}

/// Found by the verifier with `ploceus limits` on a tray an agent would write: a 40 x 30 x 12
/// box shelled 1.5 from the top, its outside bottom edges then rounded. The round reaches the
/// cavity's inside corner only at r = 1.5 sqrt 2 / (sqrt 2 - 1) = 5.12 mm; it builds to 5.078,
/// and from 5.086 the result fails its check with faces passing through each other (E0598,
/// an invalid build by the corpus's rules, by 0.08-0.14 mm where the exact wall left is
/// 0.01-0.03 mm thick). Right would be building, or a geometric refusal naming the wall the
/// round breaks through.
#[test]
#[ignore = "known failure: a shelled tray's bottom round just under where it would break through"]
fn a_shelled_trays_bottom_round_under_the_breakthrough() {
    let src = "part p material PLA {\n  b = box(40, 30, h: 12)\n  s = shell b.top 1.5\n  r = fillet b.bottom.edges 5.09\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x77ab4 program 28 (verifier, an unseen seed), reduced by seqfuzz: a 4 mm hole cut
/// through the 0.2 mm round on a 1 mm hole's rim, on a plain box: "boolean produced an
/// invalid body" (E0520 with no fix line). The smallest form of the rounded-rim class above.
#[test]
#[ignore = "known failure: a hole through a small hole's rounded rim"]
fn a_hole_through_a_small_holes_rounded_rim() {
    let src = "part p material PLA {\n  base = box(20, 50, h: 30)\n  f3 = cut hole(d: 1) on base.top at {x: 4.625, y: 3} through\n  f8 = fillet f3.opening.edges 0.2\n  f9 = cut hole(d: 4) on base.top at {x: 2.188, y: 2.812} through\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x7b1e0d05 program 80 (e = 3): `fillet outside` of a disc with bosses over a through
/// pocket. The round at a boss's foot now runs on into the pocket's wall and is cut there
/// (blend_end at a crease between curved faces; before, that edge was left sharp). The B-rep is
/// valid; its mesh crosses (by 0.008 mm at the default chord tolerance, 0.004 at 0.0003) where
/// the round's end face on the pocket wall narrows to a cusp against the boss's side, the round
/// being tangent to that side (MESH-CROSS).
#[test]
#[ignore = "known failure: mesh of a round's cusp end face on a pocket wall crosses (MESH-CROSS)"]
fn fillet_outside_round_ending_on_a_pocket_wall_at_a_boss() {
    let src = "part p material PLA {\n  base = cylinder(d: 40, h: 1)\n  f2a = add box(10, 5, h: 3) on base.top at {x: -2}\n  f2 = add box(10, 5, h: 3) on base.top at {x: 6.874}\n  f3 = add cylinder(d: 12, h: 3) on base.top at {x: -5.357, y: -5.357}\n  f4 = chamfer [f2a.top.edges] 0.7\n  f5 = cut pocket(inset: 8, depth: 6) on base.top\n  soft = fillet outside 1\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x7b1e0d05 program 76: `fillet outside` of a rounded block with holes, bosses and a
/// pocket. As generated, it broke only once rounds ended on the curved faces they run into
/// (blend_end): valid B-rep, mesh crossing by 6e-4 mm where a round meets its end face, gone
/// at a chord tolerance of 0.003. Reduced (below), it crosses where the pocket's side meets a
/// round, with or without that change (MESH-CROSS: the two faces' triangles are placed
/// independently near their section).
#[test]
#[ignore = "known failure: mesh of a round meeting its end face crosses (MESH-CROSS)"]
fn fillet_outside_rounds_ending_on_curved_faces_in_a_pocket() {
    let src = "part p material PLA {\n  base = rounded_box(size(30, 40), h: 20)\n  f0 = cut hole(d: 8) on base.top at {x: 10, y: 4} through\n  f2 = chamfer f0.opening.edges 0.4\n  f7 = add cylinder(d: 3, h: 1) on base.top at {x: 11, y: -1}\n  f8 = fillet edges(base.top, base) 0.2\n  f9 = cut hole(d: 1) on base.top at {x: 1, y: 1} through\n  f10 = cut hole(d: 7) on base.top at {x: 11.25, y: -6.094} through\n  f12 = cut pocket(inset: 3, depth: 6) on base.top\n  soft = fillet outside 1\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x9c4d0e15 program 30 (e = 14.5, 14.51), found verifying todo/fnd-blends. Before the
/// branch its `f7` (a boss's foot round ending where the boss meets a hole's wall) was refused
/// E0904; it now ends on that wall (blend_end at a crease) and the program goes on to
/// `fillet outside`, whose mesh crosses where the pocket's wall meets the boss's rounds (by
/// 0.01 mm). Reduced below, without `f7`: the same crossing before and after the branch (the
/// family of `fillet_outside_over_a_pocket_in_a_thin_plate`, MESH-CROSS).
/// Fixed (mesh grid points kept a chord tolerance clear of face boundaries, `mesh.rs`).
#[test]
fn fillet_outside_over_a_pocket_cutting_into_a_boss() {
    let src = "part p material PLA {\n  base = rounded_box(size(20, 35), h: 2)\n  f3 = add cylinder(d: 5, h: 2) on base.top at {y: 11.5}\n  f6 = cut pocket(inset: 5, depth: 1) on base.top\n  soft = fillet outside 1\n}\n";
    builds_valid(src).unwrap();
}

/// Seed 0x9c4d0e16 program 54, found verifying todo/fnd-blends, reduced by hand: a small boss
/// overlapping a larger one, its top edge rounded. Refused E0904 before the branch; the round
/// now ends where it meets the larger boss's side (blend_end at a crease), and its mesh crossed
/// by 5e-4 mm there: a grid point of the round, under 1e-3 mm from its edge, lay past the
/// sliver triangles of the end face, whose edges leave the crease's corner at a cusp. The
/// B-rep was valid; grid points now stay a chord tolerance clear of face boundaries.
#[test]
fn a_round_ending_on_an_overlapping_boss() {
    let src = "part p material PLA {\n  base = cylinder(d: 35, h: 30)\n  f1 = add cylinder(d: 12, h: 8) on base.top at {x: 5.374, y: 2.687}\n  f4 = add cylinder(d: 5, h: 2) on base.top at {x: 2.39, y: -3.984}\n  soft = fillet edges(f4.top, f4) 0.6\n}\n";
    builds_valid(src).unwrap();
    builds_valid(&src.replace("edges(f4.top, f4) 0.6", "outside 0.6")).unwrap();
    // The generated program as it was.
    let src = "part p material PLA {\n  base = cylinder(d: 35, h: 30)\n  f0 = fillet edges(base.top, base) 1.3\n  f1 = add cylinder(d: 12, h: 8) on base.top at {x: 5.374, y: 2.687}\n  f2 = add box(10, 6, h: 6) on base.top at {x: 0, y: 14.5}\n  f3 = add cylinder(d: 3, h: 2) on base.top at {x: -8.374, y: -6.281}\n  f4 = add cylinder(d: 5, h: 2) on base.top at {x: 2.39, y: -3.984}\n  soft = fillet outside 0.6\n}\n";
    builds_valid(src).unwrap();
}
