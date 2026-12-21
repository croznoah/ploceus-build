//! Fuzz families for the hard cases: near-coincident and tangent geometry, spline surfaces
//! against spline surfaces, and lofts against lofts. Each must have 0 failures: every
//! boolean gives a valid solid obeying the volume identities, or a refusal in plain words.
//!
//! `PLOCEUS_FUZZ=N` scales the counts; `PLOCEUS_FUZZ_SEED` picks another seed;
//! `PLOCEUS_FUZZ_CASE=i` runs one case; `PLOCEUS_FUZZ_WHY=1` prints refusals.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::*;

fn seed() -> u64 {
    std::env::var("PLOCEUS_FUZZ_SEED").ok().and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()).unwrap_or(0x5eed_0001)
}

fn run(family: Family, div: u64, max_refused: f64) {
    let n = fuzz_count(div);
    let t = std::time::Instant::now();
    let (ok, refused, failures) = run_family(family, seed(), n);
    let pct = |k: usize| 100.0 * k as f64 / (n as f64).max(1.0);
    eprintln!("{}: {ok} checked, {refused} refused ({:.1}%), {} failed ({:.2}%) of {n} in {:?}", family.name(), pct(refused as usize), failures.len(), pct(failures.len()), t.elapsed());
    assert!(failures.is_empty(), "{} of {n} cases failed:\n{}", failures.len(), failures.join("\n"));
    // Refusals are tracked as closely as failures.
    assert!(refused as f64 <= max_refused * n as f64 + 1.0, "{refused} of {n} refused");
}

#[test]
fn near_coincident_and_tangent() {
    // About 4.5% refused at 1000 cases (seeds 0x5eed0001, 0xc0ffee) before contacts built as
    // touching shells and coaxial sides within 1e-5 mm snapped; 0% at 1000 cases (0x7c31).
    run(Family::Near, 1, 0.02);
}

#[test]
fn spline_against_spline() {
    run(Family::Splines, 10, 0.25);
}

#[test]
fn loft_against_loft() {
    run(Family::LoftLoft, 3, 0.25);
}
