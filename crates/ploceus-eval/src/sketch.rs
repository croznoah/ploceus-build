//! Constrained sketches: points placed by relations instead of coordinates, solved into an
//! outline that `polygon(…)` takes like a list of points.
//!
//! ```text
//! sketch plate {
//!   a = point(0, 0, fixed)
//!   b = point(60, 0)
//!   c = point(60, 20)
//!   d = point(25, 40)
//!   e = point(0, 40)
//!   horizontal(a, b)
//!   length(a, b, width)
//!   vertical(b, c)
//!   length(b, c, 20)
//!   vertical(e, a)
//!   horizontal(d, e)
//!   length(e, a, 40)
//!   angle(c, d, 135)
//!   outline(a, b, c, round(d, 5), e)
//! }
//! body = polygon(plate, h: 4)
//! ```
//! The solver (Levenberg-Marquardt on the constraint residuals) starts from the points as
//! written, so they also say which of several solutions is meant. The digest says whether the
//! sketch is fully constrained, and if not, which points can still move.

use ploceus_geom::math::Math;
use crate::value::Value;
use crate::{Ev, Fail, Model};
use ploceus_lang::ast::{Arg, Expr, ExprKind, Ident};
use ploceus_lang::units::trim;
use ploceus_lang::{Diag, Span};
use std::collections::HashMap;

enum C {
    /// Residuals of the point coordinates `x` (x0, y0, x1, y1, …).
    F(Box<dyn Fn(&[f64]) -> Vec<f64>>),
}

struct Con {
    text: String,
    span: Span,
    f: C,
    n: usize,
}

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Diag {
    Diag::error(code, msg, span)
}

const KINDS: &[&str] = &["point", "fix", "horizontal", "vertical", "length", "distance", "dx", "dy", "angle", "parallel", "perpendicular", "equal", "midpoint", "on_line", "symmetric", "outline"];

pub(crate) fn solve(ev: &mut Ev, name: &Ident, lines: &[(Option<Ident>, Expr)], model: &mut Model) {
    match run(ev, name, lines) {
        Ok((v, note)) => {
            ev.vars.insert(name.name.clone(), v);
            model.notes.push(crate::Note::new("N0400", note));
        }
        Err(d) => ev.diags.push(d),
    }
}

fn run(ev: &mut Ev, name: &Ident, lines: &[(Option<Ident>, Expr)]) -> Result<(Value, String), Diag> {
    let mut pts: Vec<(String, f64, f64, bool)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    // Points first, so constraints may come in any order.
    for (label, e) in lines {
        let ExprKind::Call { callee, args } = &e.kind else { continue };
        let ExprKind::Name(f) = &callee.kind else { continue };
        if f != "point" {
            continue;
        }
        let Some(label) = label else {
            return Err(err("E0590", "a point needs a name: `a = point(0, 0)`", e.span));
        };
        let mut nums = Vec::new();
        let mut fixed = false;
        for a in args {
            if matches!(&a.value.kind, ExprKind::Name(n) if n == "fixed") {
                fixed = true;
                continue;
            }
            nums.push(num(ev, &a.value)?);
        }
        if nums.len() != 2 {
            return Err(err("E0590", "`point` takes its starting x and y: `point(10, 20)` (add `fixed` to pin it there)", e.span));
        }
        index.insert(label.name.clone(), pts.len());
        pts.push((label.name.clone(), nums[0], nums[1], fixed));
    }
    if pts.is_empty() {
        return Err(err("E0590", format!("sketch `{}` has no points", name.name), name.span).fix("start with `a = point(0, 0, fixed)` and a point per corner"));
    }
    // Variables: the coordinates of points that are not fixed.
    let mut var: Vec<Option<usize>> = Vec::new();
    let mut x0: Vec<f64> = Vec::new();
    for p in &pts {
        if p.3 {
            var.push(None);
        } else {
            var.push(Some(x0.len()));
            x0.push(p.1);
            x0.push(p.2);
        }
    }
    let fixed: Vec<(f64, f64)> = pts.iter().map(|p| (p.1, p.2)).collect();
    let var = std::rc::Rc::new(var);
    let fixed = std::rc::Rc::new(fixed);
    let at = {
        let (var, fixed) = (var.clone(), fixed.clone());
        move |x: &[f64], i: usize| -> (f64, f64) {
            match var[i] {
                Some(k) => (x[k], x[k + 1]),
                None => fixed[i],
            }
        }
    };
    let mut cons: Vec<Con> = Vec::new();
    let mut outline: Option<Vec<(usize, f64)>> = None;
    for (label, e) in lines {
        let ExprKind::Call { callee, args } = &e.kind else {
            return Err(err("E0591", "each sketch line is a point (`a = point(0, 0)`) or a constraint like `horizontal(a, b)`", e.span));
        };
        let ExprKind::Name(f) = &callee.kind else {
            return Err(err("E0591", "expected a constraint name", e.span));
        };
        let f = f.as_str();
        if f == "point" {
            continue;
        }
        let _ = label;
        let p = |a: &Arg| -> Result<usize, Diag> {
            match &a.value.kind {
                ExprKind::Name(n) => index.get(n).copied().ok_or_else(|| {
                    let mut d = err("E0592", format!("no point `{n}` in sketch `{}`", name.name), a.value.span);
                    if let Some(s) = ploceus_lang::diag::suggest(n, index.keys().map(|s| s.as_str())) {
                        d = d.fix(format!("did you mean `{s}`?"));
                    }
                    d
                }),
                _ => Err(err("E0592", "expected a point's name", a.value.span)),
            }
        };
        let need = |n: usize| -> Result<(), Diag> {
            if args.len() < n {
                Err(err("E0593", format!("`{f}` takes {n} values"), e.span).fix(usage(f)))
            } else {
                Ok(())
            }
        };
        let text = src_text(f, args);
        let a2 = at.clone();
        let (fun, n): (Box<dyn Fn(&[f64]) -> Vec<f64>>, usize) = match f {
            "fix" => {
                need(1)?;
                let i = p(&args[0])?;
                let (tx, ty) = if args.len() >= 3 { (num(ev, &args[1].value)?, num(ev, &args[2].value)?) } else { (pts[i].1, pts[i].2) };
                (Box::new(move |x| {
                    let (px, py) = a2(x, i);
                    vec![px - tx, py - ty]
                }), 2)
            }
            "horizontal" | "vertical" => {
                need(2)?;
                let (i, j) = (p(&args[0])?, p(&args[1])?);
                let h = f == "horizontal";
                (Box::new(move |x| {
                    let (a, b) = (a2(x, i), a2(x, j));
                    vec![if h { b.1 - a.1 } else { b.0 - a.0 }]
                }), 1)
            }
            "length" | "distance" => {
                need(3)?;
                let (i, j, l) = (p(&args[0])?, p(&args[1])?, num(ev, &args[2].value)?);
                (Box::new(move |x| {
                    let (a, b) = (a2(x, i), a2(x, j));
                    vec![((b.0 - a.0).dhypot(b.1 - a.1)) - l]
                }), 1)
            }
            "dx" | "dy" => {
                need(3)?;
                let (i, j, v) = (p(&args[0])?, p(&args[1])?, num(ev, &args[2].value)?);
                let isx = f == "dx";
                (Box::new(move |x| {
                    let (a, b) = (a2(x, i), a2(x, j));
                    vec![if isx { b.0 - a.0 - v } else { b.1 - a.1 - v }]
                }), 1)
            }
            "angle" => {
                need(3)?;
                let (i, j, deg) = (p(&args[0])?, p(&args[1])?, num(ev, &args[2].value)?);
                let (s, c) = deg.to_radians().dsin_cos();
                (Box::new(move |x| {
                    let (a, b) = (a2(x, i), a2(x, j));
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let l = dx.dhypot(dy).max(1e-12);
                    // Along the direction (not against it): both the cross and the dot terms.
                    vec![(dy * c - dx * s) / l, (dx * c + dy * s) / l - 1.0]
                }), 2)
            }
            "parallel" | "perpendicular" | "equal" => {
                need(4)?;
                let (i, j, k, m) = (p(&args[0])?, p(&args[1])?, p(&args[2])?, p(&args[3])?);
                let kind = f.to_string();
                (Box::new(move |x| {
                    let (a, b, c, d) = (a2(x, i), a2(x, j), a2(x, k), a2(x, m));
                    let (u, v) = ((b.0 - a.0, b.1 - a.1), (d.0 - c.0, d.1 - c.1));
                    let (lu, lv) = (u.0.dhypot(u.1).max(1e-12), v.0.dhypot(v.1).max(1e-12));
                    vec![match kind.as_str() {
                        "parallel" => (u.0 * v.1 - u.1 * v.0) / (lu * lv),
                        "perpendicular" => (u.0 * v.0 + u.1 * v.1) / (lu * lv),
                        _ => lu - lv,
                    }]
                }), 1)
            }
            "midpoint" => {
                need(3)?;
                let (m, i, j) = (p(&args[0])?, p(&args[1])?, p(&args[2])?);
                (Box::new(move |x| {
                    let (q, a, b) = (a2(x, m), a2(x, i), a2(x, j));
                    vec![2.0 * q.0 - a.0 - b.0, 2.0 * q.1 - a.1 - b.1]
                }), 2)
            }
            "on_line" => {
                need(3)?;
                let (q, i, j) = (p(&args[0])?, p(&args[1])?, p(&args[2])?);
                (Box::new(move |x| {
                    let (r, a, b) = (a2(x, q), a2(x, i), a2(x, j));
                    let (ux, uy) = (b.0 - a.0, b.1 - a.1);
                    let l = ux.dhypot(uy).max(1e-12);
                    vec![(ux * (r.1 - a.1) - uy * (r.0 - a.0)) / l]
                }), 1)
            }
            "symmetric" => {
                // symmetric(a, b): mirror images across the y axis (x = 0); `about: x` for
                // the x axis (y = 0).
                need(2)?;
                let (i, j) = (p(&args[0])?, p(&args[1])?);
                let about_x = args.iter().any(|a| a.name.as_ref().is_some_and(|n| n.name == "about") && matches!(&a.value.kind, ExprKind::Name(n) if n == "x"));
                (Box::new(move |x| {
                    let (a, b) = (a2(x, i), a2(x, j));
                    if about_x { vec![a.0 - b.0, a.1 + b.1] } else { vec![a.0 + b.0, a.1 - b.1] }
                }), 2)
            }
            "outline" => {
                let mut o = Vec::new();
                for a in args {
                    match &a.value.kind {
                        ExprKind::Call { callee, args: ra } if matches!(&callee.kind, ExprKind::Name(n) if n == "round") => {
                            if ra.len() != 2 {
                                return Err(err("E0594", "`round(point, radius)` rounds that corner", a.value.span));
                            }
                            o.push((p(&ra[0])?, num(ev, &ra[1].value)?));
                        }
                        _ => o.push((p(a)?, 0.0)),
                    }
                }
                if o.len() < 3 {
                    return Err(err("E0594", "an outline needs at least three points, in order round the shape", e.span));
                }
                outline = Some(o);
                continue;
            }
            other => {
                let mut d = err("E0591", format!("`{other}` is not a sketch constraint"), callee.span);
                d = match ploceus_lang::diag::suggest(other, KINDS.iter().copied()) {
                    Some(s) => d.fix(format!("did you mean `{s}`?")),
                    None => d.fix(format!("constraints: {}", KINDS[1..KINDS.len() - 1].join(", "))),
                };
                return Err(d);
            }
        };
        cons.push(Con { text, span: e.span, f: C::F(fun), n });
    }
    let Some(outline) = outline else {
        return Err(err("E0594", format!("sketch `{}` has no outline", name.name), name.span).fix("add `outline(a, b, c, …)` listing the points in order round the shape"));
    };
    let resid = |x: &[f64]| -> Vec<f64> {
        let mut r = Vec::new();
        for c in &cons {
            let C::F(f) = &c.f;
            r.extend(f(x));
        }
        r
    };
    let n = x0.len();
    let scale = pts.iter().map(|p| p.1.abs().max(p.2.abs())).fold(1.0, f64::max);
    let mut x = x0.clone();
    let mut lambda = 1e-3;
    let jac = |x: &[f64]| -> (Vec<f64>, Vec<Vec<f64>>) {
        let r0 = resid(x);
        let mut j = vec![vec![0.0; n]; r0.len()];
        for k in 0..n {
            let h = 1e-7 * scale;
            let mut xp = x.to_vec();
            xp[k] += h;
            let mut xm = x.to_vec();
            xm[k] -= h;
            let (rp, rm) = (resid(&xp), resid(&xm));
            for (i, row) in j.iter_mut().enumerate() {
                row[k] = (rp[i] - rm[i]) / (2.0 * h);
            }
        }
        (r0, j)
    };
    let norm = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>();
    for _ in 0..200 {
        let (r, j) = jac(&x);
        let e0 = norm(&r);
        if e0 < 1e-24 || n == 0 {
            break;
        }
        // (J^T J + lambda diag) dx = -J^T r
        let mut a = vec![vec![0.0; n + 1]; n];
        for p in 0..n {
            for q in 0..n {
                a[p][q] = (0..r.len()).map(|i| j[i][p] * j[i][q]).sum();
            }
            a[p][n] = -(0..r.len()).map(|i| j[i][p] * r[i]).sum::<f64>();
        }
        let mut improved = false;
        for _ in 0..12 {
            let mut m = a.clone();
            for p in 0..n {
                m[p][p] += lambda * (1.0 + m[p][p]);
            }
            let Some(dx) = gauss(m) else {
                lambda *= 10.0;
                continue;
            };
            let xn: Vec<f64> = x.iter().zip(&dx).map(|(a, b)| a + b).collect();
            if norm(&resid(&xn)) < e0 {
                x = xn;
                lambda = (lambda / 3.0).max(1e-12);
                improved = true;
                break;
            }
            lambda *= 10.0;
        }
        if !improved {
            break;
        }
    }
    let (r, j) = jac(&x);
    // Constraints left unmet: they contradict each other (or the starting points are on the
    // wrong side of a solution the solver cannot reach).
    let mut bad: Vec<(f64, &Con)> = Vec::new();
    let mut k = 0;
    for c in &cons {
        let worst = r[k..k + c.n].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        if worst > 1e-6 * scale.max(1.0) {
            bad.push((worst, c));
        }
        k += c.n;
    }
    if !bad.is_empty() {
        bad.sort_by(|a, b| b.0.total_cmp(&a.0));
        let list = bad.iter().take(3).map(|(_, c)| format!("`{}`", c.text)).collect::<Vec<_>>().join(", ");
        return Err(err("E0595", format!("sketch `{}` cannot meet all its constraints: {list} {} not met", name.name, if bad.len() == 1 { "is" } else { "are" }), bad[0].1.span)
            .fix("two constraints probably fix the same size differently (a length and a dx, an angle and a horizontal): remove one, or move the starting points closer to the shape you mean"));
    }
    // Degrees of freedom left: unknowns minus the rank of the constraints at the solution.
    let rank = rank(&j);
    let free = n - rank.min(n);
    let mut note = format!("sketch `{}`: {} points, {} constraints, ", name.name, pts.len(), cons.len());
    if free == 0 {
        note += "fully constrained";
    } else {
        // Which points can move: those with a part in the constraints' null space.
        let movers = null_movers(&j, n, &var, &pts);
        note += &format!("{free} degree{} of freedom left ({} can still move; their starting positions decide)", if free == 1 { "" } else { "s" }, movers.join(", "));
        ev.diags.push(
            Diag::warning("W0590", format!("sketch `{}` is not fully constrained: {free} degree{} of freedom left, {} can still move", name.name, if free == 1 { "" } else { "s" }, movers.join(", ")), name.span)
                .fix("add constraints (a length, an angle, horizontal/vertical, fix) until it is fully constrained, or accept that the starting points decide"),
        );
    }
    let coords = |i: usize| at(&x, i);
    let list: Vec<Value> = outline
        .iter()
        .map(|&(i, r)| {
            let (px, py) = coords(i);
            let mut v = vec![Value::Num(px, None), Value::Num(py, None)];
            if r > 0.0 {
                v.push(Value::Num(r, None));
            }
            // The point's name goes with it: the polygon's side from it is `side(name)` too.
            // Names that cannot name a face (`r`, `h`, `x`, …) are left off: the sketch still
            // builds, and its sides keep their numbers.
            if crate::everyday::valid_point_name(&pts[i].0) {
                v.push(Value::Str(pts[i].0.clone()));
            }
            Value::List(v)
        })
        .collect();
    let shown = outline.iter().map(|&(i, _)| {
        let (px, py) = coords(i);
        format!("{} ({}, {})", pts[i].0, trim((px * 100.0).round() / 100.0), trim((py * 100.0).round() / 100.0))
    });
    note += &format!(": {}", shown.collect::<Vec<_>>().join(", "));
    Ok((Value::List(list), note))
}

fn num(ev: &Ev, e: &Expr) -> Result<f64, Diag> {
    match ev.eval(e, None, false) {
        Ok(Value::Num(v, _)) => Ok(v),
        Ok(other) => Err(err("E0596", format!("expected a number, got {}", other.describe()), e.span)),
        Err(Fail::D(d)) => Err(d),
        Err(_) => Err(err("E0596", "this value depends on a feature that failed", e.span)),
    }
}

fn usage(f: &str) -> String {
    match f {
        "horizontal" | "vertical" => format!("`{f}(a, b)`"),
        "length" | "distance" => format!("`{f}(a, b, 40)`"),
        "dx" | "dy" => format!("`{f}(a, b, 25)`: b is 25 from a along {}", if f == "dx" { "x" } else { "y" }),
        "angle" => "`angle(a, b, 30)`: the line from a to b points 30 degrees up from +x".into(),
        "parallel" | "perpendicular" | "equal" => format!("`{f}(a, b, c, d)`: line a-b and line c-d"),
        "midpoint" => "`midpoint(m, a, b)`".into(),
        "on_line" => "`on_line(p, a, b)`".into(),
        "symmetric" => "`symmetric(a, b)` (across the y axis) or `symmetric(a, b, about: x)`".into(),
        "fix" => "`fix(a)` or `fix(a, 10, 20)`".into(),
        _ => String::new(),
    }
}

fn src_text(f: &str, args: &[Arg]) -> String {
    let a: Vec<String> = args
        .iter()
        .map(|a| match &a.value.kind {
            ExprKind::Name(n) => n.clone(),
            ExprKind::Num { value, unit } => format!("{}{}", trim(*value), unit.clone().unwrap_or_default()),
            _ => "…".into(),
        })
        .collect();
    format!("{f}({})", a.join(", "))
}

fn gauss(mut m: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let n = m.len();
    for c in 0..n {
        let p = (c..n).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs()))?;
        if m[p][c].abs() < 1e-300 {
            return None;
        }
        m.swap(c, p);
        for r in 0..n {
            if r != c {
                let f = m[r][c] / m[c][c];
                for k in c..=n {
                    m[r][k] -= f * m[c][k];
                }
            }
        }
    }
    Some((0..n).map(|i| m[i][n] / m[i][i]).collect())
}

fn rank(j: &[Vec<f64>]) -> usize {
    let mut m: Vec<Vec<f64>> = j.to_vec();
    let rows = m.len();
    let cols = m.first().map_or(0, |r| r.len());
    let big = m.iter().flatten().fold(0.0f64, |a, v| a.max(v.abs())).max(1e-12);
    let mut r = 0;
    for c in 0..cols {
        let Some(p) = (r..rows).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs())) else { break };
        if m[p][c].abs() < 1e-8 * big {
            continue;
        }
        m.swap(r, p);
        for i in 0..rows {
            if i != r {
                let f = m[i][c] / m[r][c];
                for k in c..cols {
                    m[i][k] -= f * m[r][k];
                }
            }
        }
        r += 1;
        if r == rows {
            break;
        }
    }
    r
}

/// Points with a component in the null space of J (they can move without breaking a
/// constraint): unknowns not pinned down by the row-reduced constraints.
fn null_movers(j: &[Vec<f64>], n: usize, var: &[Option<usize>], pts: &[(String, f64, f64, bool)]) -> Vec<String> {
    let mut m: Vec<Vec<f64>> = j.to_vec();
    let rows = m.len();
    let big = m.iter().flatten().fold(0.0f64, |a, v| a.max(v.abs())).max(1e-12);
    let mut pivots = Vec::new();
    let mut r = 0;
    for c in 0..n {
        if r == rows {
            break;
        }
        let Some(p) = (r..rows).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs())) else { break };
        if m[p][c].abs() < 1e-8 * big {
            continue;
        }
        m.swap(r, p);
        let pv = m[r][c];
        for k in 0..n {
            m[r][k] /= pv;
        }
        for i in 0..rows {
            if i != r {
                let f = m[i][c];
                for k in 0..n {
                    m[i][k] -= f * m[r][k];
                }
            }
        }
        pivots.push(c);
        r += 1;
    }
    let free: Vec<usize> = (0..n).filter(|c| !pivots.contains(c)).collect();
    // Null-space vectors: one per free unknown.
    let mut moving = vec![false; n];
    for &f in &free {
        moving[f] = true;
        for (row, &pc) in pivots.iter().enumerate() {
            if m[row][f].abs() > 1e-9 {
                moving[pc] = true;
            }
        }
    }
    pts.iter()
        .enumerate()
        .filter(|(i, _)| var[*i].is_some_and(|k| moving[k] || moving[k + 1]))
        .map(|(_, p)| format!("`{}`", p.0))
        .collect()
}
