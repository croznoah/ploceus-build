//! Metamorphic relations and the blend and shell fuzz families, CI-sized (the nightly runs
//! them at scale: `fuzz_nightly`, docs/agent-dev.md "Metamorphic fuzz").
//!
//! Equivalent inputs must give equivalent results: operands swapped, moved rigidly, scaled,
//! combined with themselves, built on one thread or several, with caches cold or warm, a
//! blend's edges in another order. A relation whose forms give different valid solids, or
//! whose variant fails, fails the test. One form building and the other refusing is an
//! investigation case: printed by signature (and persisted by the nightly), never hidden.
//!
//! `PLOCEUS_FUZZ=N` scales the counts; `PLOCEUS_FUZZ_SEED` picks another seed.

#[path = "support/blendgen.rs"]
mod blendgen;
#[path = "support/fuzzgen.rs"]
mod fuzzgen;
#[path = "support/metamorph.rs"]
mod metamorph;

use blendgen::*;
use fuzzgen::*;
use metamorph::*;
use std::collections::BTreeMap;

fn seed() -> u64 {
    std::env::var("PLOCEUS_FUZZ_SEED").ok().and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()).unwrap_or(0x3e7a_0001)
}

/// Prints the investigations by signature; panics on failures.
fn report(what: &str, failures: Vec<String>, found: Vec<(String, Finding)>) {
    let mut by: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for (id, f) in &found {
        let e = by.entry(f.signature.clone()).or_insert((0, format!("{id}: {}", f.detail)));
        e.0 += 1;
    }
    eprintln!("{what}: {} findings", found.len());
    for (sig, (n, eg)) in &by {
        eprintln!("  {n:4} {sig}\n       e.g. {eg}");
    }
    assert!(failures.is_empty(), "{} failed:\n{}", failures.len(), failures.join("\n"));
}

fn pair_sample(families: &[Family], div: u64, relations: &[Relation]) {
    let (seed, n) = (seed(), fuzz_count(div).max(2));
    let mut failures = Vec::new();
    let mut found = Vec::new();
    for &family in families {
        for index in 0..n {
            let id = format!("{} {seed:#x} {index}", family.name());
            let r = std::panic::catch_unwind(|| make_case(family, seed, index).map(|c| (check_case(&c), check_relations(&c, relations), c.what)));
            match r {
                Err(_) => failures.push(format!("{id}: panicked")),
                Ok(None) => {}
                Ok(Some((outcome, fs, what))) => {
                    if let Outcome::Failed(e) = outcome {
                        failures.push(format!("{id}: {e}\n    ({what})"));
                    }
                    for f in fs {
                        if f.class.is_failure() {
                            failures.push(format!("{id}: {} [{}] {}: {}\n    ({what})", f.class.name(), f.signature, f.op, f.detail));
                        }
                        found.push((id.clone(), f));
                    }
                }
            }
        }
    }
    report(&format!("{} cases of {families:?}", n as usize * families.len()), failures, found);
}

/// Swapped operands, rigid moves, scales, self-combination, threads and cold caches on the
/// grid, round and loft families.
#[test]
fn relations_on_boolean_pairs() {
    pair_sample(&[Family::Pairs, Family::Round, Family::Loft], 30, &[Relation::Swap, Relation::Rigid, Relation::Scale, Relation::SelfOp, Relation::Threads, Relation::Cache]);
}

/// The same on the near-coincident family, where operand order and placement meet the
/// kernel's tolerances.
#[test]
fn relations_on_near_coincident_pairs() {
    pair_sample(&[Family::Near], 15, &[Relation::Swap, Relation::Rigid, Relation::SelfOp, Relation::Threads]);
}

/// Analytic faces as exact NURBS: the same volumes (spline against spline intersections
/// that the kernel cannot settle are investigations, not failures).
#[test]
fn relations_nurbs_form() {
    pair_sample(&[Family::Pairs, Family::Round], 60, &[Relation::Nurbs]);
}

fn blend_sample(family: BlendFamily, div: u64) -> BTreeMap<String, (usize, usize)> {
    let (seed, n) = (seed(), fuzz_count(div).max(2));
    let relations = [Relation::EdgeOrder, Relation::Rigid, Relation::Threads, Relation::Cache];
    let mut failures = Vec::new();
    let mut found = Vec::new();
    // Per class: (built, refused).
    let mut classes: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for index in 0..n {
        let id = format!("{} {seed:#x} {index}", family.name());
        match std::panic::catch_unwind(|| make_blend_case(family, seed, index).map(|c| (check_blend_case(&c, &relations), c.what, c.class))) {
            Err(_) => failures.push(format!("{id}: panicked")),
            Ok(None) => {}
            Ok(Some((o, what, class))) => {
                let e = classes.entry(class).or_default();
                match o.outcome {
                    Outcome::Ok => e.0 += 1,
                    Outcome::Refused(_) => e.1 += 1,
                    Outcome::Failed(m) => failures.push(format!("{id}: {m}\n    ({what})")),
                }
                for f in o.findings {
                    if f.class.is_failure() {
                        failures.push(format!("{id}: {} [{}] {}: {}\n    ({what})", f.class.name(), f.signature, f.op, f.detail));
                    }
                    found.push((id.clone(), f));
                }
            }
        }
    }
    for (c, (b, r)) in &classes {
        eprintln!("{} {c}: {b} built, {r} refused", family.name());
    }
    report(&format!("{n} {} cases", family.name()), failures, found);
    classes
}

/// Fillets and chamfers from well inside the material a body has for them to past it.
/// Inside the limit, few refusals; past it, whatever builds is valid.
#[test]
fn fillet_feasibility() {
    let classes = blend_sample(BlendFamily::Fillet, 10);
    let (b, r) = classes.get("<0.85").copied().unwrap_or_default();
    // Well inside the material: a refusal there is a kernel limit, tracked as closely as a
    // failure. (Measured: see docs/agent-dev.md "Metamorphic fuzz".)
    assert!(r as f64 <= 0.35 * (b + r) as f64 + 1.0, "{r} of {} blends well inside the material refused", b + r);
}

#[test]
fn fillet_junctions() {
    blend_sample(BlendFamily::Junction, 10);
}

#[test]
fn sequential_blends() {
    blend_sample(BlendFamily::SeqBlend, 10);
}

#[test]
fn interrupted_outlines() {
    blend_sample(BlendFamily::Interrupted, 10);
}

#[test]
fn shells() {
    blend_sample(BlendFamily::Shell, 10);
}

/// One thread and several, caches cold and warm: the kernel's claim is bit-for-bit equal
/// results, so the comparison is exact (1e-9).
#[test]
fn threads_and_cold_caches_change_nothing() {
    let seed = seed();
    let mut failures = Vec::new();
    for (family, k) in [(Family::Splines, 0u64), (Family::LoftLoft, 1), (Family::Round, 2), (Family::Splines, 3)] {
        let Some(c) = make_case(family, seed, k) else { continue };
        for f in check_relations(&c, &[Relation::Threads, Relation::Cache]) {
            failures.push(format!("{} {seed:#x} {k}: {} [{}] {}", family.name(), f.class.name(), f.signature, f.detail));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The relations' own machinery: a swap that refuses one way and builds the other is found
/// and named as an asymmetry (near:0xa001:1465, the case that showed operand order matters).
#[test]
fn swap_relation_finds_operand_order_asymmetry() {
    let c = make_case(Family::Near, 0xa001, 1465).expect("case builds");
    let fs = check_relations(&c, &[Relation::Swap]);
    for f in &fs {
        assert!(!f.class.is_failure(), "{} {}", f.signature, f.detail);
    }
    // When the kernel settles this tangency both ways, this case leaves the investigations:
    // then it is a plain regression test (the relation must find nothing).
    if fs.is_empty() {
        eprintln!("near 0xa001 1465: union and intersect now agree in both operand orders");
    } else {
        for f in &fs {
            assert_eq!(f.class, Class::Asymmetric, "{}", f.signature);
            eprintln!("still asymmetric: {} ({})", f.signature, f.tag());
        }
    }
}

/// `pair_cache::cold` covers the modelled-thread memo too: a cold thread is modelled again
/// (not copied, not kept) and is the same solid as the kept one. (A size no other test uses,
/// so the counts are this test's own.)
#[test]
fn cold_caches_model_threads_afresh() {
    use ploceus_geom::Frame;
    let (d, p, len) = (7.37, 1.0, 6.0);
    let make = || ploceus_kernel::sweep::thread(&Frame::WORLD, d, p, (0.0, len), (p / 2.0, len - p / 2.0), 1e-7, "t").unwrap();
    let built = || ploceus_kernel::thread_memo::times_built(d, p, (0.0, len), (p / 2.0, len - p / 2.0), 1e-7);
    let warm = make();
    assert_eq!(built(), 1);
    let cold = ploceus_kernel::pair_cache::cold(make);
    assert_eq!(built(), 2, "a cold thread is modelled, not copied");
    let again = make();
    assert_eq!(built(), 2, "the warm one is still kept (cold kept nothing in its place)");
    let (vw, vc, va) = (ploceus_kernel::mass_props(&warm).volume, ploceus_kernel::mass_props(&cold).volume, ploceus_kernel::mass_props(&again).volume);
    assert_eq!(vw.to_bits(), vc.to_bits(), "cold {vc} against warm {vw}");
    assert_eq!(vw.to_bits(), va.to_bits());
}
