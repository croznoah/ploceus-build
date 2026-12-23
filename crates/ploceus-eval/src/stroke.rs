//! `stroke([0, 0], [30, 0], [30, 20], w: 5, r: 8)`: the outline of a line of one width through
//! points, for hooks, clips, brackets and channels: its bends round about the middle of the line,
//! so both sides stay `w` apart.

use crate::Fail;
use crate::expr::{R, as_len, polygon_fix};
use crate::value::Value;
use ploceus_geom::{Vec2, v2};
use ploceus_kernel::Profile;
use ploceus_lang::{Diag, Span};

struct Pt {
    p: Vec2,
    r: f64,
    smooth: bool,
    name: Option<String>,
}

/// The outline, and how many points the line has.
pub(crate) fn outline(items: Vec<(Value, Span)>, w: f64, r_all: f64, round: bool, s: Span) -> R<(Profile, usize)> {
    const EG: &str = "e.g. `stroke([0, 0], [30, 0], [30, 20], w: 5, r: 8)`: the middle of the line through its points, `w` wide, its bends of radius 8";
    let bad = |m: String, at: Span| Fail::D(Diag::error("E0340", m, at).fix(EG));
    // One list of points, or the points one by one.
    let items: Vec<(Value, Span)> = match items.as_slice() {
        [(Value::List(xs), sp)] if xs.iter().all(|x| matches!(x, Value::List(_) | Value::Record(_))) => xs.iter().map(|x| (x.clone(), *sp)).collect(),
        [(Value::LocalPoints(ps), sp)] => ps.iter().map(|p| (Value::List(vec![Value::Num(p.x, None), Value::Num(p.y, None)]), *sp)).collect(),
        _ => items,
    };
    let mut pts: Vec<Pt> = Vec::new();
    for (k, (v, sp)) in items.iter().enumerate() {
        let (v, name) = crate::everyday::point_name(v);
        if let Some(run) = crate::freeform::run_points(&v) {
            pts.extend(run.into_iter().map(|p| Pt { p, r: 0.0, smooth: true, name: None }));
            continue;
        }
        let nums: Vec<f64> = match &v {
            Value::List(xs) => xs.iter().map(|x| as_len(x, *sp)).collect::<R<_>>()?,
            Value::Record(fs) => fs.iter().map(|(_, x)| as_len(x, *sp)).collect::<R<_>>()?,
            o => return Err(bad(format!("point {} of the stroke is {}, not [x, y]", k + 1, o.describe()), *sp)),
        };
        if let Some(n) = &name
            && !crate::everyday::valid_point_name(n)
        {
            return Err(bad(format!("point {} of the stroke is named `{n}`, which cannot name a face", k + 1), *sp));
        }
        match nums.as_slice() {
            [x, y] => pts.push(Pt { p: v2(*x, *y), r: r_all, smooth: false, name }),
            [x, y, r] => pts.push(Pt { p: v2(*x, *y), r: *r, smooth: false, name }),
            _ => return Err(bad(format!("point {} of the stroke has {} numbers; write [x, y], or [x, y, r] to round that bend", k + 1, nums.len()), *sp)),
        }
    }
    let n = pts.len();
    if n < 2 {
        return Err(bad(format!("a stroke needs at least 2 points (got {n})"), s));
    }
    if let Some(k) = (1..n).find(|&k| pts[k].p.distance(pts[k - 1].p) < 1e-6) {
        return Err(bad(format!("points {} and {} of the stroke are the same", k, k + 1), s));
    }
    let along = |a: usize, b: usize| (pts[b].p - pts[a].p).normalized();
    let left = |d: Vec2| v2(-d.y, d.x);
    let half = w / 2.0;
    // Both sides of the line, point by point: where it is, its radius, smooth or not.
    let mut sides: [Vec<(Vec2, f64, bool)>; 2] = [Vec::new(), Vec::new()];
    for i in 0..n {
        let pt = &pts[i];
        if i == 0 || i == n - 1 {
            let d = if i == 0 { along(0, 1) } else { along(n - 2, n - 1) };
            // A round end is a half circle round the end point: the line reaches that much further.
            let p = pt.p + d * (if !round { 0.0 } else if i == 0 { -half } else { half });
            sides[0].push((p + left(d) * half, 0.0, false));
            sides[1].push((p - left(d) * half, 0.0, false));
            continue;
        }
        let (a, b) = (along(i - 1, i), along(i, i + 1));
        let (cos, turn) = (a.dot(b), a.cross(b));
        if cos < -0.985 {
            return Err(Fail::D(
                Diag::error("E0341", format!("the stroke turns straight back on itself at point {}", i + 1), s)
                    .fix("make a U-turn of two bends: `[0, 0], [30, 0], [30, 12], [0, 12]` with `r: 6` is a half circle at the end"),
            ));
        }
        if pt.smooth {
            let d = along(i - 1, i + 1);
            sides[0].push((pt.p + left(d) * half, 0.0, true));
            sides[1].push((pt.p - left(d) * half, 0.0, true));
            continue;
        }
        // The two sides' corners lie on the line halving the bend.
        let m = (left(a) + left(b)) * (half / (1.0 + cos));
        let (r_in, r_out) = if pt.r > 0.0 { ((pt.r - half).max(0.0), pt.r + half) } else { (0.0, 0.0) };
        let (rl, rr) = if turn > 0.0 { (r_in, r_out) } else { (r_out, r_in) };
        sides[0].push((pt.p + m, rl, false));
        sides[1].push((pt.p - m, rr, false));
    }
    let mut names: Vec<(usize, String)> = Vec::new();
    // Counter-clockwise: along the right side, back along the left.
    let cap = if round { half } else { 0.0 };
    let [l, rt] = sides;
    let ring: Vec<(Vec2, f64, bool)> = rt.into_iter().chain(l.into_iter().rev()).collect();
    let mut all: Vec<(Vec2, f64, bool)> = ring;
    for k in [0, n - 1, n, 2 * n - 1] {
        all[k].1 = cap;
    }
    // Its two ends, and the bends by their points' names.
    names.push((n, "end".into()));
    names.push((2 * n, "start".into()));
    for (i, p) in pts.iter().enumerate() {
        if let Some(nm) = p.name.as_ref().filter(|_| i > 0 && i < n - 1) {
            names.push((i + 1, nm.clone()));
        }
    }
    let smooth = all.iter().any(|p| p.2);
    let made = if smooth { ploceus_kernel::polygon_smooth(&all) } else { ploceus_kernel::polygon(&all.iter().map(|p| (p.0, p.1)).collect::<Vec<_>>()) };
    let mut p = made.map_err(|m| {
        // (Its points are the outline's, not the ones written.)
        let (m, fix) = if m.contains("do not fit") {
            ("the stroke's bends do not fit between its points".to_string(), "make `r:` smaller or the points further apart: a square bend needs `r` of straight line on both sides of it (two bends, `2 * r` between them), and a rounded end half of `w`")
        } else if m.contains("crosses itself") {
            (format!("the stroke, {} mm wide, runs into itself", ploceus_lang::units::trim(w)), "move the points apart, or make `w:` smaller")
        } else {
            (m.clone(), polygon_fix(&m))
        };
        Fail::D(Diag::error("E0341", m, s).fix(fix))
    })?;
    crate::everyday::name_segments(&mut p, &names);
    Ok((p, n))
}
