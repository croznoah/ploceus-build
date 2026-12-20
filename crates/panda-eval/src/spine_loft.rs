//! `loft(a, b, c, along: path(…))`: a loft whose outlines stand square to a path at distances
//! along it (`at: [0, 30, 80]`, else spread evenly over its length), bending with the path
//! (see `panda_kernel::loft_along`).

use crate::Fail;
use crate::expr::{R, as_len};
use crate::freeform::{PathSpec, Spec, build_path, freeform, path_desc};
use crate::value::Value;
use panda_geom::{Vec3, v3};
use panda_kernel::sweep::SweepNames;
use panda_kernel::{Body, KernelError, Profile};
use panda_lang::Diag;
use panda_lang::diag::Span;
use panda_lang::units::trim;

fn err(msg: impl Into<String>, span: Span) -> Fail {
    Fail::D(Diag::error("E0575", msg, span))
}

fn reach(sections: &[Profile]) -> f64 {
    sections.iter().map(panda_kernel::sweep::reach).fold(0.0, f64::max)
}

/// The loft's value: outlines, the path, where along it each stands.
pub(crate) fn parse(profiles: Vec<(Profile, String)>, spine: PathSpec, at: Option<(Value, Span)>, total: Option<f64>, ruled: Option<bool>, s: Span) -> R<Value> {
    if total.is_some() {
        return Err(Fail::D(
            Diag::error("E0575", "a loft `along` a path takes its length from the path, not `h:`", s)
                .fix("leave out `h:`; give each outline's distance along the path with `at: [0, 30, 80]`, or none to spread them evenly"),
        ));
    }
    let ps: Vec<Profile> = profiles.iter().map(|p| p.0.clone()).collect();
    let path = build_path(&spine, reach(&ps)).map_err(|m| Fail::D(Diag::error("E0574", m, s).fix("e.g. path([0, 0, 0], [0, 0, 40], [30, 0, 40], r: 15): corners rounded wider than the outlines reach")))?;
    let len = path.length();
    let n = profiles.len();
    let dists: Vec<f64> = match at {
        Some((Value::List(xs), sp)) => xs.iter().map(|x| match x {
            Value::List(_) => Err(err("along a path, `at` gives each outline's distance along it: `at: [0, 30, 80]`", sp)),
            _ => as_len(x, sp),
        }).collect::<R<_>>()?,
        Some((v, sp)) => return Err(err(format!("`at` takes a distance along the path per outline, got {}", v.describe()), sp)),
        None => (0..n).map(|k| len * k as f64 / (n - 1) as f64).collect(),
    };
    if dists.len() != n {
        return Err(err(format!("`at` gives {} distances for {} outlines", dists.len(), n), s));
    }
    if dists.windows(2).any(|w| w[1] <= w[0]) || dists[0] < -1e-9 || dists[n - 1] > len + 1e-6 {
        return Err(Fail::D(
            Diag::error("E0575", format!("the outlines' distances along the path must go up, from 0 to its length ({} mm)", trim(len)), s)
                .fix(format!("e.g. `at: [0, {}, {}]`", trim(len / 2.0), trim(len))),
        ));
    }
    let smooth = !ruled.unwrap_or(n == 2);
    let d = format!(
        "loft {} ({}) along {}",
        profiles.iter().map(|p| p.1.clone()).collect::<Vec<_>>().join(" to "),
        if smooth { "smooth" } else { "ruled" },
        path_desc(&spine)
    );
    let sections = ps.into_iter().zip(dists.into_iter().map(|z| v3(0.0, 0.0, z))).collect();
    Ok(freeform(Spec::Loft { sections, smooth, spine: Some(spine) }, None, d))
}

/// The parameter on `path` at distance `d` along it.
fn param_at(path: &panda_kernel::Path, d: f64) -> f64 {
    let (a, b) = path.domain();
    let c = path.spine();
    let (mut lo, mut hi) = (a, b);
    for _ in 0..100 {
        let m = 0.5 * (lo + hi);
        if c.length(a, m) < d {
            lo = m;
        } else {
            hi = m;
        }
    }
    0.5 * (lo + hi)
}

pub(crate) fn build(sections: &[(Profile, Vec3)], smooth: bool, spine: &PathSpec, feature: &str) -> Result<Body, KernelError> {
    let ps: Vec<Profile> = sections.iter().map(|s| s.0.clone()).collect();
    let path = build_path(spine, reach(&ps)).map_err(KernelError::new)?;
    let (a, b) = path.domain();
    let len = path.length();
    let vs: Vec<f64> = sections
        .iter()
        .map(|s| if s.1.z <= 1e-9 { a } else if s.1.z >= len - 1e-9 { b } else { param_at(&path, s.1.z) })
        .collect();
    panda_kernel::loft_along(&ps, &path, &vs, smooth, &SweepNames::new(feature))
}
