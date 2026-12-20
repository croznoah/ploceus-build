//! Pcurves of section curves that wind round the axis of a surface they are not based on.
//!
//! A section curve's parameter is its base's angle (a cylinder or cone). On the other
//! surface its pcurve is a projection unwrapped near the piece's middle, which holds while
//! the curve stays within half a turn of it. A cylinder round a cone's axis (or a cone round
//! a cylinder's) meets it in a loop that goes once round both axes: on the other surface u
//! runs a whole period too, and the ends of a piece that starts and stops on that surface's
//! seam would land a period apart from where the curve runs. Such a pcurve gets a `Track`:
//! u sampled along the curve and unwrapped continuously.

use panda_geom::{Section, Surface, Track, Vec2};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

const N: usize = 512;

/// The track of section `sec` on `s` over the defined run of its parameter round `t_c`
/// (within half a period either way), anchored at `uv_c` there; None when u moves less than
/// half a turn over it (the plain unwrapping is right).
pub(crate) fn winding_track(sec: &Section, s: &Surface, t_c: f64, uv_c: Vec2) -> Option<Arc<Track>> {
    let step = TAU / N as f64;
    let at = |k: i64| -> Option<Vec2> {
        let t = t_c + k as f64 * step;
        sec.eval_defined(t).map(|p| s.project(p))
    };
    // Walk out from t_c each way while the curve is defined, unwrapping u (and v, if
    // periodic) continuously.
    let half = (N / 2) as i64;
    let mut walk = |dir: i64| -> Vec<Vec2> {
        let mut out = Vec::new();
        let mut prev = uv_c;
        for k in 1..=half {
            let Some(mut uv) = at(dir * k) else { break };
            uv.x += ((prev.x - uv.x) / TAU).round() * TAU;
            if s.v_period().is_some() {
                uv.y += ((prev.y - uv.y) / TAU).round() * TAU;
            }
            // A jump of more than a quarter turn between neighbouring samples: the curve is
            // not followable here (a pole, a singular point); stop.
            if (uv.x - prev.x).abs() > PI / 2.0 {
                break;
            }
            out.push(uv);
            prev = uv;
        }
        out
    };
    let fwd = walk(1);
    let back = walk(-1);
    let lo = back.iter().chain(&fwd).map(|p| p.x).fold(uv_c.x, f64::min);
    let hi = back.iter().chain(&fwd).map(|p| p.x).fold(uv_c.x, f64::max);
    if hi - lo < PI {
        return None;
    }
    let t0 = t_c - back.len() as f64 * step;
    let t1 = t_c + fwd.len() as f64 * step;
    let mut uv: Vec<Vec2> = back.into_iter().rev().collect();
    uv.push(uv_c);
    uv.extend(fwd);
    Some(Arc::new(Track { t0, t1, uv }))
}
