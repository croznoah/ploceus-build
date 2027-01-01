//! `stroke([0, 0], [30, 0], [30, 20], w: 5, r: 8)`: the outline of a line of one width through
//! points, for hooks, clips, brackets and channels: its bends round about the middle of the line,
//! so both sides stay `w` apart.

use crate::Fail;
use crate::expr::{R, as_len, polygon_fix};
use crate::value::Value;
use ploceus_geom::{Vec2, v2};
use ploceus_geom::math::Math;
use ploceus_kernel::{Profile, Seg};
use ploceus_lang::units::trim;
use ploceus_lang::{Diag, Span};

struct Pt {
    p: Vec2,
    r: f64,
    smooth: bool,
    name: Option<String>,
}

/// The outline, and how many points the line has.
pub(crate) fn outline(items: Vec<(Value, Span)>, w: f64, r_all: f64, round: [bool; 2], s: Span) -> R<(Profile, usize)> {
    const EG: &str = "e.g. `stroke([0, 0], [30, 0], [30, 20], w: 5, r: 8)`: the middle of the line through its points, `w` wide, its bends of radius 8";
    let bad = |m: String, at: Span| Fail::D(Diag::error("E0340", m, at).fix(EG));
    let items: Vec<(Value, Span)> = match items.as_slice() {
        [(Value::LocalPoints(ps), sp)] => ps.iter().map(|p| (Value::List(vec![Value::Num(p.x, None), Value::Num(p.y, None)]), *sp)).collect(),
        _ => crate::expr::one_by_one(items),
    };
    if items.iter().any(|(v, _)| crate::freeform::bow_points(&item(v).0).is_some()) {
        return with_arcs(&items, w, r_all, round, s);
    }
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
            let p = pt.p + d * (if !round[usize::from(i > 0)] { 0.0 } else if i == 0 { -half } else { half });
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
    let [l, rt] = sides;
    let ring: Vec<(Vec2, f64, bool)> = rt.into_iter().chain(l.into_iter().rev()).collect();
    let mut all: Vec<(Vec2, f64, bool)> = ring;
    for (k, end) in [(0, 0), (n - 1, 1), (n, 1), (2 * n - 1, 0)] {
        all[k].1 = if round[end] { half } else { 0.0 };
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
            // (An end of the line that comes back onto it: meant as a loop.)
            let meets = |end: usize| {
                let p = pts[end].p;
                (0..n - 1).filter(|&i| i != end && i + 1 != end).any(|i| {
                    let (a, b) = (pts[i].p, pts[i + 1].p);
                    let k = ((p - a).dot(b - a) / (b - a).dot(b - a).max(1e-12)).clamp(0.0, 1.0);
                    (a + (b - a) * k - p).length() < w
                })
            };
            (format!("the stroke, {} mm wide, runs into itself", ploceus_lang::units::trim(w)), if meets(0) || meets(n - 1) {
                "one line cannot close on itself: end it before it comes back, and close the loop with a second stroke that starts inside it and ends inside it (`side = add stroke(…)`); or draw the ring as an outline and `cut` the hole out of it"
            } else {
                "move the points apart, or make `w:` smaller"
            })
        } else {
            (m.clone(), polygon_fix(&m))
        };
        Fail::D(Diag::error("E0341", m, s).fix(fix))
    })?;
    crate::everyday::name_segments(&mut p, &names);
    Ok((p, n))
}

/// A point, an arc or a run of the line, and its name (`bore: arc(…)` holds the arc as a list of one).
fn item(v: &Value) -> (Value, Option<String>) {
    let (v, name) = crate::everyday::point_name(v);
    match &v {
        Value::List(xs) if xs.len() == 1 && (crate::freeform::bow_points(&xs[0]).is_some() || crate::freeform::run_points(&xs[0]).is_some()) => (xs[0].clone(), name),
        _ => (v, name),
    }
}

/// `stroke([0, 30], arc([0, 0], r: 12, from: 60, to: -240), [0, 30], w: 3)`: a line with arcs among its
/// points, for clips and loops. The line runs straight to where an arc starts and from where it ends.
fn with_arcs(items: &[(Value, Span)], w: f64, r_all: f64, round: [bool; 2], s: Span) -> R<(Profile, usize)> {
    let bad = |m: String, at: Span| Fail::D(Diag::error("E0340", m, at).fix("e.g. `stroke([20, 30], arc([0, 0], r: 12, from: 60, to: -240), [-20, 30], w: 3)`: points and arcs, each `arc` by its centre, in the order the line runs through them"));
    // The line's middle, piece by piece, each with its name if it has one.
    let mut mid: Vec<(Seg, Option<String>)> = Vec::new();
    let mut at: Option<Vec2> = None;
    // A bend waits for the point after it: where it is, its radius, its name.
    let mut bend: Option<(Vec2, f64, Option<String>)> = None;
    let line = |a: Vec2, b: Vec2| Seg::Line { a, b, role: String::new() };
    let to = |mid: &mut Vec<(Seg, Option<String>)>, at: &mut Option<Vec2>, bend: &mut Option<(Vec2, f64, Option<String>)>, p: Vec2| -> R<()> {
        let Some(from) = *at else {
            *at = Some(p);
            return Ok(());
        };
        let mut from = from;
        if let Some((c, r, name)) = bend.take() {
            let (a, b) = ((c - from).normalized(), (p - c).normalized());
            let turn = a.cross(b).datan2(a.dot(b));
            let used = r * (turn.abs() / 2.0).dtan();
            if turn.abs() < 1e-9 {
                mid.push((line(from, c), None));
                from = c;
            } else {
                if used > (c - from).length() + 1e-9 || used > (p - c).length() + 1e-9 {
                    return Err(Fail::D(Diag::error("E0341", format!("the stroke's bend of {} mm at ({}, {}) does not fit between the points beside it", trim(r), trim(c.x), trim(c.y)), s).fix("make its `r:` smaller, or the points further apart")));
                }
                let (p0, p1) = (c - a * used, c + b * used);
                if p0.distance(from) > 1e-6 {
                    mid.push((line(from, p0), None));
                }
                let o = p0 + v2(-a.y, a.x) * (r * turn.signum());
                mid.push((Seg::Arc { c: o, r, a0: (p0.y - o.y).datan2(p0.x - o.x), sweep: turn, role: String::new() }, name));
                from = p1;
            }
        }
        if p.distance(from) > 1e-6 {
            mid.push((line(from, p), None));
        }
        *at = Some(p);
        Ok(())
    };
    for (k, (v, sp)) in items.iter().enumerate() {
        let (v, name) = item(v);
        if let Some(n) = name.as_ref().filter(|n| !crate::everyday::valid_point_name(n)) {
            return Err(bad(format!("point {} of the stroke is named `{n}`, which cannot name a face", k + 1), *sp));
        }
        if let Some(bow) = crate::freeform::bow_points(&v) {
            let (c, r, a0, sweep) = crate::freeform::bow_arc(&v).expect("an arc");
            let ends = (bow[0].0, bow[bow.len() - 1].0);
            to(&mut mid, &mut at, &mut bend, ends.0)?;
            mid.push((Seg::Arc { c, r, a0, sweep, role: String::new() }, name));
            at = Some(ends.1);
            continue;
        }
        if crate::freeform::run_points(&v).is_some() {
            return Err(bad("a stroke takes a `spline(…)` or an `arc(…)` among its points, not both".into(), *sp));
        }
        let nums: Vec<f64> = match &v {
            Value::List(xs) => xs.iter().map(|x| as_len(x, *sp)).collect::<R<_>>()?,
            Value::Record(fs) => fs.iter().map(|(_, x)| as_len(x, *sp)).collect::<R<_>>()?,
            o => return Err(bad(format!("point {} of the stroke is {}, not [x, y]", k + 1, o.describe()), *sp)),
        };
        let (p, r) = match nums.as_slice() {
            [x, y] => (v2(*x, *y), r_all),
            [x, y, r] => (v2(*x, *y), *r),
            _ => return Err(bad(format!("point {} of the stroke has {} numbers; write [x, y], or [x, y, r] to round that bend", k + 1, nums.len()), *sp)),
        };
        // (Beside an arc its own turn is the bend: only a corner between two straight pieces is rounded.)
        let arc = |i: Option<usize>| i.and_then(|i| items.get(i)).is_some_and(|(v, _)| crate::freeform::bow_points(&item(v).0).is_some());
        let inner = k > 0 && k + 1 < items.len();
        let on_arc = at.is_some_and(|a| a.distance(p) < 1e-6) || arc(Some(k + 1)) && crate::freeform::bow_points(&item(&items[k + 1].0).0).is_some_and(|b| b[0].0.distance(p) < 1e-6);
        if inner && r > 0.0 && !on_arc {
            // The bend before it ends on the way here.
            let half_way = match (&bend, at) {
                (Some((c, ..)), Some(_)) => Some(*c + (p - *c) * 0.5),
                _ => None,
            };
            if let Some(h) = half_way {
                to(&mut mid, &mut at, &mut bend, h)?;
            }
            bend = Some((p, r, name));
        } else {
            to(&mut mid, &mut at, &mut bend, p)?;
        }
    }
    // (Two halves of one straight piece, between two bends, are one.)
    let mut whole: Vec<(Seg, Option<String>)> = Vec::new();
    for (g, name) in mid {
        if let (Some((Seg::Line { a: a0, b: b0, .. }, None)), Seg::Line { a, b, .. }) = (whole.last_mut(), &g)
            && b0.distance(*a) < 1e-9
            && (*b0 - *a0).normalized().cross((*b - *a).normalized()).abs() < 1e-9
            && (*b0 - *a0).dot(*b - *a) > 0.0
        {
            *b0 = *b;
            continue;
        }
        whole.push((g, name));
    }
    let n = whole.len();
    let segs: Vec<Seg> = whole.iter().map(|x| x.0.clone()).collect();
    let outer = ploceus_kernel::draft::band(&segs, w / 2.0, round).map_err(|e| {
        let fix = if e.message.contains("into itself") {
            "one line cannot close on itself: leave a gap where it comes back, or draw a ring as `tube`"
        } else if e.message.contains("tight") {
            "make the arc's `r:` more than half of `w:`"
        } else {
            "give the pieces beside a sharp corner more length, or make `w:` smaller"
        };
        Fail::D(Diag::error("E0341", format!("this stroke cannot be drawn: {}", e.message), s).fix(fix))
    })?;
    let mut p = Profile { outer, holes: vec![] };
    let mut names: Vec<(usize, String)> = vec![(n + 1, "end".into()), (2 * n + 2, "start".into())];
    for (k, (g, name)) in whole.iter().enumerate() {
        if let Some(nm) = name {
            // Its hollow side: what a clip holds with.
            let hollow = matches!(g, Seg::Arc { sweep, .. } if *sweep < 0.0);
            names.push((if hollow { k + 1 } else { 2 * n + 1 - k }, nm.clone()));
        }
    }
    crate::everyday::name_segments(&mut p, &names);
    Ok((p, items.len()))
}

