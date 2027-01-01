//! `loft(a, b, c, along: path(…))`: a loft whose outlines stand square to a path at distances
//! along it (`at: [0, 30, 80]`, else spread evenly over its length), bending with the path
//! (see `ploceus_kernel::loft_along`). `rail: path(…)` (with or without `along`): a guide curve
//! the outline is scaled to reach all along (see `ploceus_kernel::loft_guided`); without
//! `along` the loft runs straight up, its outlines at heights as usual.

use crate::Fail;
use crate::expr::{R, as_len};
use crate::freeform::{PathSpec, Spec, build_path, freeform, path_desc};
use crate::value::Value;
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::sweep::SweepNames;
use ploceus_kernel::{Body, KernelError, Profile};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::trim;

fn err(msg: impl Into<String>, span: Span) -> Fail {
    Fail::D(Diag::error("E0575", msg, span))
}

fn reach(sections: &[Profile]) -> f64 {
    sections.iter().map(ploceus_kernel::sweep::reach).fold(0.0, f64::max)
}

/// The loft's value: outlines, the path, where along it each stands.
#[allow(clippy::too_many_arguments)]
pub(crate) fn parse(profiles: Vec<(Profile, String)>, spine: Option<PathSpec>, rail: Option<PathSpec>, at: Option<(Value, Span)>, total: Option<f64>, ruled: Option<bool>, s: Span) -> R<Value> {
    let n = profiles.len();
    let (spine, straight) = match spine {
        Some(p) => (p, None),
        None => {
            // A rail on a straight loft: the spine runs straight up through the heights.
            let hs: Vec<f64> = match (&at, total) {
                (Some((Value::List(xs), sp)), _) => xs.iter().map(|x| match x {
                    Value::List(_) => Err(err("a loft with a `rail` stands its outlines at heights: `at: [0, 20, 50]` (no [x, y, z] origins)", *sp)),
                    _ => as_len(x, *sp),
                }).collect::<R<_>>()?,
                (Some((v, sp)), _) => return Err(err(format!("`at` takes a height per outline, got {}", v.describe()), *sp)),
                (None, Some(h)) => (0..n).map(|k| h * k as f64 / (n - 1) as f64).collect(),
                (None, None) => return Err(err("how tall? a loft needs `h:` (outlines spread evenly) or `at: [0, 10, 30]` (a height per outline)", s)),
            };
            if hs.len() != n || hs.windows(2).any(|w| w[1] <= w[0]) {
                return Err(err("loft heights must go up, one per outline in order", s));
            }
            (PathSpec::Poly { pts: vec![v3(0.0, 0.0, hs[0]), v3(0.0, 0.0, hs[n - 1])], radii: vec![0.0, 0.0] }, Some(hs))
        }
    };
    if straight.is_none() && total.is_some() {
        return Err(Fail::D(
            Diag::error("E0575", "a loft `along` a path takes its length from the path, not `h:`", s)
                .fix("leave out `h:`; give each outline's distance along the path with `at: [0, 30, 80]`, or none to spread them evenly"),
        ));
    }
    let ps: Vec<Profile> = profiles.iter().map(|p| p.0.clone()).collect();
    let path = build_path(&spine, reach(&ps)).map_err(|m| Fail::D(Diag::error("E0574", m, s).fix("e.g. path([0, 0, 0], [0, 0, 40], [30, 0, 40], r: 15): corners rounded wider than the outlines reach")))?;
    let len = path.length();
    let dists: Vec<f64> = match (at, &straight) {
        (_, Some(hs)) => hs.iter().map(|h| h - hs[0]).collect(),
        (at, None) => match at {
        Some((Value::List(xs), sp)) => xs.iter().map(|x| match x {
            Value::List(_) => Err(err("along a path, `at` gives each outline's distance along it: `at: [0, 30, 80]`", sp)),
            _ => as_len(x, sp),
        }).collect::<R<_>>()?,
        Some((v, sp)) => return Err(err(format!("`at` takes a distance along the path per outline, got {}", v.describe()), sp)),
        None => (0..n).map(|k| len * k as f64 / (n - 1) as f64).collect(),
        },
    };
    // Shares of the path (`at: [0, 0.4, 1]`): it runs on far past 1 mm, so that is no distance.
    let shares = straight.is_none() && len > 2.0 && dists.len() == n && dists[0] == 0.0 && dists[n - 1] == 1.0;
    let dists: Vec<f64> = if shares { dists.iter().map(|x| x * len).collect() } else { dists };
    if dists.len() != n {
        return Err(err(format!("`at` gives {} distances for {} outlines", dists.len(), n), s));
    }
    // The path's length as written in a digest or fix (to 0.001 mm) reaches its end.
    let mut dists = dists;
    if straight.is_none() && dists[n - 1] > len && dists[n - 1] <= len + 1e-3 {
        dists[n - 1] = len;
    }
    if dists.windows(2).any(|w| w[1] <= w[0]) || dists[0] < -1e-9 || dists[n - 1] > len + 1e-6 {
        return Err(Fail::D(
            Diag::error("E0575", format!("the outlines' distances along the path must go up, from 0 to its length ({} mm)", trim(len)), s)
                .fix(format!("e.g. `at: [{}]` (spread evenly from end to end)", (0..n).map(|k| trim(len * k as f64 / (n - 1) as f64)).collect::<Vec<_>>().join(", "))),
        ));
    }
    let smooth = !ruled.unwrap_or(n == 2);
    let mut d = format!("loft {} ({})", profiles.iter().map(|p| p.1.clone()).collect::<Vec<_>>().join(" to "), if smooth { "smooth" } else { "ruled" });
    match &straight {
        Some(hs) => d.push_str(&format!(" h{}", trim(hs[n - 1] - hs[0]))),
        None => d.push_str(&format!(" along {} ({} mm long)", path_desc(&spine), trim((len * 100.0).round() / 100.0))),
    }
    if let Some(r) = &rail {
        d.push_str(&format!(" guided by a rail ({})", path_desc(r)));
    }
    let mut sections: Vec<_> = ps.into_iter().zip(dists.into_iter().map(|z| v3(0.0, 0.0, z))).collect();
    crate::freeform::alike(&mut sections);
    Ok(freeform(Spec::Loft { sections, smooth, spine: Some(spine), rail }, None, d))
}

/// The parameter on `path` at distance `d` along it.
fn param_at(path: &ploceus_kernel::Path, d: f64) -> f64 {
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

pub(crate) fn build(sections: &[(Profile, Vec3)], smooth: bool, spine: &PathSpec, rail: Option<&PathSpec>, feature: &str) -> Result<Body, KernelError> {
    let ps: Vec<Profile> = sections.iter().map(|s| s.0.clone()).collect();
    let path = build_path(spine, reach(&ps)).map_err(KernelError::new)?;
    let (a, b) = path.domain();
    let len = path.length();
    let vs: Vec<f64> = sections
        .iter()
        .map(|s| if s.1.z <= 1e-9 { a } else if s.1.z >= len - 1e-9 { b } else { param_at(&path, s.1.z) })
        .collect();
    let rail = match rail {
        Some(r) => Some(build_path(r, 0.0).map_err(KernelError::new)?.spine()),
        None => None,
    };
    ploceus_kernel::spine::loft_guided(&ps, &path, &vs, smooth, rail.as_ref(), &SweepNames::new(feature))
}
