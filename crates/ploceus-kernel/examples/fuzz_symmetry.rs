//! Operand-order symmetry of the fuzz families: union and intersection of every case are run
//! as (a, b) and as (b, a), and with `--rotate` with both operands
//! turned about a tilted axis first (the same shapes off the grid of directions). A union or intersection is the
//! same solid whichever operand comes first, so each pair must agree: both valid with equal
//! volumes, or both refused. Reports, per family: cases, refused in either order, failed
//! (invalid or panicked) in either order, asymmetric (one order refused, the other valid) and
//! wrong (both valid, volumes apart).
//!
//!     cargo run --profile iter -p ploceus-kernel --example fuzz_symmetry -- --seed 0x5e11
//!         [--families near] [--n 1000] [--threads N] [--rotate] [--list]
//!
//! Exit status 1 when any case is wrong or failed.

#[path = "../tests/support/fuzzgen.rs"]
mod fuzzgen;

use fuzzgen::*;
use ploceus_geom::{Frame, Vec3};
use ploceus_kernel::{BoolOp, Body};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Volumes this close (relative) agree: a feature boolean snaps the second operand's
/// near-coaxial side onto the first's (`boolean_operand`), so swapping the operands moves a
/// face by up to the snap distance (1e-5 mm over 100 mm2 is 1e-3 mm3, ~4e-6 of a small part).
const VOL_TOL: f64 = 1e-4;

fn parse_seed(s: &str) -> Option<u64> {
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

#[derive(Default, Clone, Copy)]
struct Tally {
    cases: usize,
    refused: usize,
    failed: usize,
    asymmetric: usize,
    wrong: usize,
}

/// What one operation gave: `Ok(volume)`, `Err(Ok(why))` refused, `Err(Err(why))` failed.
type Got = Result<f64, Result<String, String>>;

fn run(a: &Body, b: &Body, op: BoolOp) -> Got {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| op_vol(a, b, op))) {
        Ok(Ok(Ok(v))) => Ok(v),
        Ok(Ok(Err(why))) => Err(Ok(why)),
        Ok(Err(why)) => Err(Err(why)),
        Err(_) => Err(Err(format!("{op:?}: panicked"))),
    }
}

/// The body turned about a tilted axis (off every grid direction) and moved a little.
fn turned(b: &Body) -> Body {
    let z = Vec3 { x: 0.3, y: -0.2, z: 1.0 }.normalized();
    b.placed(&Frame::new(Vec3 { x: 0.37, y: -1.21, z: 0.83 }, z, Vec3::X))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let seed = get("--seed").and_then(|s| parse_seed(&s)).unwrap_or(0x5e11);
    let n: u64 = get("--n").and_then(|s| s.parse().ok()).unwrap_or(1000);
    let threads: usize = get("--threads").and_then(|s| s.parse().ok()).unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()));
    let rotate = args.iter().any(|a| a == "--rotate");
    let list = args.iter().any(|a| a == "--list");
    let families: Vec<Family> = match get("--families") {
        Some(l) => l.split(',').map(|f| Family::parse(f.trim()).unwrap_or_else(|| panic!("unknown family {f}"))).collect(),
        None => vec![Family::Near],
    };
    let mut bad = false;
    for family in families {
        let next = AtomicUsize::new(0);
        let tally = Mutex::new(Tally::default());
        let lines = Mutex::new(Vec::<String>::new());
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed) as u64;
                        if index >= n {
                            break;
                        }
                        let Ok(Some(c)) = std::panic::catch_unwind(|| make_case(family, seed, index)) else { continue };
                        let (a, b) = if rotate { (turned(&c.a), turned(&c.b)) } else { (c.a.clone(), c.b.clone()) };
                        let mut t = Tally { cases: 1, ..Tally::default() };
                        let mut notes = Vec::new();
                        for op in [BoolOp::Union, BoolOp::Intersect] {
                            let (x, y) = (run(&a, &b, op), run(&b, &a, op));
                            let name = |g: &Got| match g {
                                Ok(v) => format!("{v:.9}"),
                                Err(Ok(w)) => format!("refused ({})", w.chars().take(90).collect::<String>()),
                                Err(Err(w)) => format!("FAILED ({})", w.chars().take(90).collect::<String>()),
                            };
                            match (&x, &y) {
                                (Err(Err(_)), _) | (_, Err(Err(_))) => t.failed = 1,
                                (Err(Ok(_)), _) | (_, Err(Ok(_))) => t.refused = 1,
                                _ => {}
                            }
                            match (&x, &y) {
                                (Ok(u), Ok(v)) if (u - v).abs() > VOL_TOL * (u.abs() + v.abs() + 1.0) => t.wrong = 1,
                                (Ok(_), Err(Ok(_))) | (Err(Ok(_)), Ok(_)) => t.asymmetric = 1,
                                _ => {}
                            }
                            let differ = match (&x, &y) {
                                (Ok(u), Ok(v)) => (u - v).abs() > VOL_TOL * (u.abs() + v.abs() + 1.0),
                                (Ok(_), Err(_)) | (Err(_), Ok(_)) => true,
                                (Err(Err(_)), _) | (_, Err(Err(_))) => true,
                                _ => false,
                            };
                            if differ {
                                notes.push(format!("{} {seed:#x} {index} {op:?}: a,b {} | b,a {}", family.name(), name(&x), name(&y)));
                            }
                        }
                        let mut g = tally.lock().unwrap();
                        g.cases += t.cases;
                        g.refused += t.refused;
                        g.failed += t.failed;
                        g.asymmetric += t.asymmetric;
                        g.wrong += t.wrong;
                        lines.lock().unwrap().extend(notes);
                    }
                });
            }
        });
        let t = tally.into_inner().unwrap();
        let mut lines = lines.into_inner().unwrap();
        lines.sort();
        if list {
            for l in &lines {
                println!("{l}");
            }
        }
        let pct = |k: usize| 100.0 * k as f64 / t.cases.max(1) as f64;
        println!(
            "{} seed {seed:#x}{}: {} cases, refused {} ({:.2}%), failed {} ({:.2}%), asymmetric {} ({:.2}%), wrong {}",
            family.name(),
            if rotate { " rotated" } else { "" },
            t.cases,
            t.refused,
            pct(t.refused),
            t.failed,
            pct(t.failed),
            t.asymmetric,
            pct(t.asymmetric),
            t.wrong
        );
        bad |= t.wrong > 0 || t.failed > 0;
    }
    let disagreements = ploceus_kernel::boolean::classify_disagreements();
    println!("classification disagreements: {disagreements}");
    std::process::exit(if bad { 1 } else { 0 });
}
