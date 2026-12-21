//! Cases the metamorphic nightly found (`fuzz_nightly --ops 33000 --seed 0x3e7a1001`, every
//! family and relation; replay one with `--seed 0x3e7a1001 --case family:index --relations r`).
//!
//! Known failures are listed, ignored, until they pass:
//! `cargo test --release -p ploceus-kernel metamorphic_known:: -- --ignored`. When one passes,
//! move it to `fixed` below (it must stay fixed). Investigation cases (one form refusing where
//! an equivalent one builds) run in CI: both forms must stay safe (valid or refused in plain
//! words), and each says whether it is still asymmetric.

#[path = "support/blendgen.rs"]
mod blendgen;
#[path = "support/fuzzgen.rs"]
mod fuzzgen;
#[path = "support/metamorph.rs"]
mod metamorph;

use blendgen::*;
use fuzzgen::*;
use metamorph::*;

const SEED: u64 = 0x3e7a_1001;

/// (family, index, relation): the findings of `relation` on the case, and the case's own
/// outcome when it failed.
fn run(seed: u64, family: &str, index: u64, relation: Option<Relation>) -> (Option<String>, Vec<Finding>) {
    let rels: Vec<Relation> = relation.into_iter().collect();
    if let Some(f) = Family::parse(family) {
        let c = make_case(f, seed, index).expect("case builds");
        let base = match check_case(&c) {
            Outcome::Failed(e) => Some(e),
            _ => None,
        };
        (base, check_relations(&c, &rels))
    } else {
        let f = BlendFamily::parse(family).expect("family");
        let c = make_blend_case(f, seed, index).expect("case builds");
        let o = check_blend_case(&c, &rels);
        let base = match o.outcome {
            Outcome::Failed(e) => Some(e),
            _ => None,
        };
        (base, o.findings)
    }
}

fn failures_of(cases: &[(&str, u64, Option<Relation>)]) -> Vec<String> {
    failures_at(SEED, cases)
}

fn failures_at(seed: u64, cases: &[(&str, u64, Option<Relation>)]) -> Vec<String> {
    let mut out = Vec::new();
    for &(family, index, rel) in cases {
        if std::env::var("PLOCEUS_CASE").is_ok_and(|only| !format!("{family} {index}").contains(only.as_str())) {
            continue;
        }
        match std::panic::catch_unwind(|| run(seed, family, index, rel)) {
            Err(_) => out.push(format!("{family} {index}: panicked")),
            Ok((base, fs)) => {
                if let Some(e) = base {
                    out.push(format!("{family} {index}: {e}"));
                }
                for f in fs.iter().filter(|f| f.class.is_failure()) {
                    out.push(format!("{family} {index}: {} [{}] {}", f.class.name(), f.signature, f.detail));
                }
            }
        }
    }
    out
}

/// Fixed (was a known failure): a second fillet just under the first (r2 = 0.99 r1) round the
/// top of a box whose vertical edges were rounded r1 gave "boolean produced an invalid body"
/// (Euler-Poincare fails). The corner's round is a spindle torus whose major radius (r1 - r2,
/// 0.01-0.03 mm) is far under the ray-torus root grid's step: a crossing of the torus and of
/// its inner lemon cancelled in one step, so whole faces were classified inside the tool.
/// The ray is now solved one sheet at a time (`intersect::torus_ray`). Seed 0x3e7a1001 and
/// the unseen seed 0x7b1e0d01 (where it was all 7 seqblend failures).
#[test]
fn sequential_fillet_just_under_the_first() {
    let cases: Vec<(&str, u64, Option<Relation>)> = [216, 225, 441, 493, 576, 884, 985].iter().map(|&i| ("seqblend", i, None)).collect();
    let mut f = failures_of(&cases);
    f.extend(failures_at(0x7b1e_0d01, &[126, 181, 252, 293, 351, 593, 609].map(|i| ("seqblend", i, None))));
    assert!(f.is_empty(), "{}", f.join("\n"));
}

/// Spline-form operands on the unseen seed: torus-torus union "edges cross without a shared
/// vertex", blob-blob intersection invalid.
#[test]
#[ignore = "known failure: spline family on seed 0x3e7a1001"]
fn known_spline_family() {
    let f = failures_of(&[("splines", 335, None), ("splines", 537, None)]);
    assert!(f.is_empty(), "{}", f.join("\n"));
}

/// The same request moved rigidly (an odd rotation, quarter and half turns) fails where the
/// case builds: invalid bodies and meshes that are not watertight, and a fillet at a mixed
/// three-edge corner whose volume changes by 2-3 mm^3 under the odd rotation (one of the two
/// results is wrong; both pass every validity check).
#[test]
#[ignore = "known failure: results that depend on placement"]
fn known_rigid_move_failures() {
    let r = Some(Relation::Rigid);
    let f = failures_of(&[
        ("junction", 16, r),
        ("junction", 964, r),
        ("loftloft", 133, r),
        ("loftloft", 162, r),
        ("loftloft", 176, r),
        ("pairs", 116, r),
        ("seqblend", 415, r),
        ("seqblend", 56, r),
        ("seqblend", 760, r),
        ("splines", 416, r),
    ]);
    assert!(f.is_empty(), "{}", f.join("\n"));
}

/// Scaled by 0.5/2/3.7 or with operands swapped, the boolean fails where the case builds.
#[test]
#[ignore = "known failure: results that depend on scale or operand order"]
fn known_scale_and_swap_failures() {
    let f = failures_of(&[("round", 8, Some(Relation::Scale)), ("splines", 78, Some(Relation::Swap))]);
    assert!(f.is_empty(), "{}", f.join("\n"));
}

/// The exact NURBS form of a blend's body fails with a kernel-bug message ("could not
/// rebuild face r.tool1: edges cross", "tool edge does not lie on its spline surface", a
/// mesh far from the exact volume) where the analytic form refuses precisely (the round is
/// too big for the corner) or builds: the general rolling-ball blend does not check what the
/// analytic one checks. 175 cases in the run; a sample.
#[test]
#[ignore = "known failure: blends on spline faces past what fits"]
fn known_spline_form_blends() {
    let r = Some(Relation::Nurbs);
    let f = failures_of(&[("fillet", 136, r), ("fillet", 21, r), ("fillet", 29, r), ("fillet", 289, r), ("fillet", 30, r), ("seqblend", 9, r), ("seqblend", 15, r), ("seqblend", 995, r)]);
    assert!(f.is_empty(), "{}", f.join("\n"));
}

/// Near-coincident operands in exact NURBS form: invalid bodies, slivers with no interior,
/// "could not decide whether a face is inside", where the analytic form builds (the analytic
/// pairs are settled by closed forms the spline path does not have). 112 cases; a sample.
#[test]
#[ignore = "known failure: near-coincident spline faces"]
fn known_spline_form_near() {
    let r = Some(Relation::Nurbs);
    let f = failures_of(&[("near", 4, r), ("near", 7, r), ("near", 36, r), ("near", 47, r), ("near", 154, r), ("near", 236, r), ("near", 300, r), ("near", 383, r), ("near", 436, r), ("near", 992, r)]);
    assert!(f.is_empty(), "{}", f.join("\n"));
}

/// The plain cases that failed on the second unseen seed (`fuzz_nightly --ops 33000 --seed
/// 0x3e7a2002 --relations none`): invalid booleans of lofts, of a ball and a torus, of blobs,
/// meshes that are not watertight, and the near-equal sequential fillet again.
#[test]
#[ignore = "known failure: base cases of seed 0x3e7a2002"]
fn known_unseen_seed_base_failures() {
    let f = failures_at(
        0x3e7a_2002,
        &[
            ("loft", 135, None),
            ("loftloft", 15, None),
            ("loftloft", 112, None),
            ("loftloft", 394, None),
            ("loftloft", 626, None),
            ("round", 33, None),
            ("round", 365, None),
            ("splines", 755, None),
            ("seqblend", 483, None),
            ("seqblend", 736, None),
        ],
    );
    assert!(f.is_empty(), "{}", f.join("\n"));
}

/// Investigation cases: one form refuses where an equivalent one builds. Each form must stay
/// safe; the test says which are still asymmetric (persisted with their signatures by the
/// nightly's `--investigate`).
#[test]
fn asymmetries_stay_safe() {
    let cases: [(&str, u64, Relation); 12] = [
        ("near", 1465, Relation::Swap), // seed 0xa001: the case that showed operand order matters
        ("loft", 565, Relation::Swap),
        ("loftloft", 566, Relation::SelfOp),
        ("pairs", 116, Relation::Rigid),
        ("splines", 416, Relation::Rigid),
        ("loftloft", 162, Relation::Rigid),
        ("loftloft", 776, Relation::Rigid),
        ("round", 8, Relation::Scale),
        ("splines", 443, Relation::Scale),
        ("interrupted", 210, Relation::EdgeOrder),
        ("interrupted", 461, Relation::EdgeOrder),
        ("junction", 415, Relation::EdgeOrder),
    ];
    let known_fail = ["pairs 116", "splines 416", "loftloft 162", "round 8"];
    let mut unsafe_ = Vec::new();
    for (family, index, rel) in cases {
        let seed = if index == 1465 { 0xa001 } else { SEED };
        let fs = if let Some(f) = Family::parse(family) {
            check_relations(&make_case(f, seed, index).unwrap(), &[rel])
        } else {
            check_blend_case(&make_blend_case(BlendFamily::parse(family).unwrap(), seed, index).unwrap(), &[rel]).findings
        };
        let id = format!("{family} {index}");
        let asym: Vec<&Finding> = fs.iter().filter(|f| f.class == Class::Asymmetric).collect();
        eprintln!("{id} ({}): {}", rel.name(), if asym.is_empty() { "now symmetric".to_string() } else { asym.iter().map(|f| f.signature.clone()).collect::<Vec<_>>().join("; ") });
        if !known_fail.contains(&id.as_str()) {
            unsafe_.extend(fs.iter().filter(|f| f.class.is_failure()).map(|f| format!("{id}: {} {}", f.signature, f.detail)));
        }
    }
    assert!(unsafe_.is_empty(), "{}", unsafe_.join("\n"));
}

/// Found by the verifier on seeds no campaign had used (`metamorphic::fillet_junctions` with
/// `PLOCEUS_FUZZ_SEED=0x6d21c5 PLOCEUS_FUZZ=900`, `fuzz_nightly --ops 1500 --seed 0x4b1d0005`
/// and `--ops 11000 --seed 0x51c0ffe7`). Under the odd rotation (0.7 rad about (0.31, -0.57, 0.76)), a fillet on a
/// mixed three-edge corner gives another valid solid than the case and the quarter, half and
/// z turns (which agree with each other to 1e-12): junction 84 comes out with exactly the
/// unfilleted volume (4125 mm^3) and one face fewer, junction 8 13 mm^3 more. The rotated
/// result is the wrong one. And loft 0's intersection is an invalid body with the operands
/// swapped.
#[test]
#[ignore = "known failure: mixed-corner fillets under an odd rotation, a swapped loft intersection"]
fn known_unseen_seed_relation_failures() {
    let r = Some(Relation::Rigid);
    let mut f = failures_at(0x6d_21c5, &[("junction", 8, r), ("junction", 56, r), ("junction", 84, r)]);
    f.extend(failures_at(0x4b1d_0005, &[("loft", 0, Some(Relation::Swap))]));
    // fuzz_nightly --ops 11000 --seed 0x51c0ffe7 (all relations, second machine): the same
    // placement dependence in more families (meshes not watertight, a face that cannot be
    // rebuilt, another mixed-corner fillet volume).
    f.extend(failures_at(0x51c0_ffe7, &[("interrupted", 223, r), ("junction", 316, r), ("loft", 225, r), ("pairs", 307, r), ("seqblend", 328, r)]));
    assert!(f.is_empty(), "{}", f.join("\n"));
}
