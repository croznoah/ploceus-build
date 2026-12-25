//! `check installs_over(cap, cables)`: a part goes on over something already in place.
//!
//! A cable grommet's cap goes on over cables already through the hole; a clip goes on over a
//! cable already laid; a bracket goes on round a pipe or a rod already fixed. What is in place
//! carries on past what is modelled (a cable has a plug at each end, a pipe runs on), so the
//! part cannot be threaded over an end: what is in place is treated as endless along its
//! length. Moving along that length then changes nothing, and the part goes on only by a
//! straight move square to it, through an opening at least as wide as what is in place.
//!
//! So the test is in the plane square to the length: both parts are projected onto it (their
//! shadows along it), and for each of 72 directions the part slides off: a cell of the in-place
//! shadow is in the way when the part's shadow has a cell behind it along that direction. The
//! width of what is in the way, across the direction, is how much the opening would have to
//! flex (or what is in place squeeze) to go on that way: none means it goes on freely.
//! Turning it on is not tried; `assembles` plans slides and turns past finite parts.

use ploceus_geom::math::Math;
use crate::{Ev, PartModel, Value};
use ploceus_geom::{Vec3, v3};
use ploceus_lang::ast::{Arg, ExprKind};
use ploceus_lang::units::trim;

/// A part's shadow on a grid in the plane square to `axis`.
struct Grid {
    e1: Vec3,
    e2: Vec3,
    lo: (f64, f64),
    h: f64,
    w: usize,
    n: usize,
}

impl Grid {
    fn fill(&self, mesh: &ploceus_kernel::Mesh) -> Vec<bool> {
        let mut m = vec![false; self.w * self.n];
        let to = |p: Vec3| ((p.dot(self.e1) - self.lo.0) / self.h, (p.dot(self.e2) - self.lo.1) / self.h);
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|i| to(mesh.positions[i as usize]));
            let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            if area.abs() < 1e-12 {
                continue;
            }
            let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
            let x1 = (a.0.max(b.0).max(c.0).ceil().max(0.0) as usize).min(self.w - 1);
            let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
            let y1 = (a.1.max(b.1).max(c.1).ceil().max(0.0) as usize).min(self.n - 1);
            for y in y0..=y1 {
                let py = y as f64 + 0.5;
                for x in x0..=x1 {
                    let px = x as f64 + 0.5;
                    let w0 = ((b.0 - px) * (c.1 - py) - (b.1 - py) * (c.0 - px)) / area;
                    let w1 = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) / area;
                    if w0 >= -1e-9 && w1 >= -1e-9 && 1.0 - w0 - w1 >= -1e-9 {
                        m[y * self.w + x] = true;
                    }
                }
            }
        }
        m
    }
}

/// The long direction of a mesh (its points' principal axis), and how much longer it is than
/// it is wide (length over the larger width).
fn long_axis(mesh: &ploceus_kernel::Mesh) -> (Vec3, f64) {
    let pts = &mesh.positions;
    let n = pts.len().max(1) as f64;
    let c = pts.iter().fold(v3(0.0, 0.0, 0.0), |a, p| a + *p) * (1.0 / n);
    let mut m = [[0.0f64; 3]; 3];
    for p in pts {
        let d = *p - c;
        let d = [d.x, d.y, d.z];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += d[i] * d[j];
            }
        }
    }
    // Power iteration from the box's longest side.
    let (lo, hi) = pts.iter().fold((v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), p| (a.min(*p), b.max(*p)));
    let d = hi - lo;
    let mut v = if d.x >= d.y && d.x >= d.z { [1.0, 0.1, 0.1] } else if d.y >= d.z { [0.1, 1.0, 0.1] } else { [0.1, 0.1, 1.0] };
    for _ in 0..64 {
        let w = [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2]);
        let l = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        if l < 1e-12 {
            break;
        }
        v = w.map(|x| x / l);
    }
    let a = v3(v[0], v[1], v[2]).normalized();
    // Snap to a world axis when within a degree of one.
    let a = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().find(|x| x.dot(a).abs() > 0.9998).map_or(a, |x| if x.dot(a) < 0.0 { -x } else { x });
    let (e1, e2) = perp(a);
    let span = |e: Vec3| {
        let (mn, mx) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(mn, mx), p| (mn.min(p.dot(e)), mx.max(p.dot(e))));
        mx - mn
    };
    (a, span(a) / span(e1).max(span(e2)).max(1e-9))
}

fn perp(a: Vec3) -> (Vec3, Vec3) {
    let t = if a.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    let e1 = t.cross(a).normalized();
    let e1 = if a.z.abs() >= 0.9 { Vec3::X - a * Vec3::X.dot(a) } else { e1 }.normalized();
    let e2 = a.cross(e1).normalized();
    (e1, e2)
}

/// "+y", "-x", or the vector, for a direction.
fn word(d: Vec3) -> String {
    for (v, n) in [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")] {
        if d.dot(v) > 0.985 {
            return format!("+{n}");
        }
        if d.dot(v) < -0.985 {
            return format!("-{n}");
        }
    }
    let r = |x: f64| trim((x * 100.0).round() / 100.0);
    format!("[{}, {}, {}]", r(d.x), r(d.y), r(d.z))
}

fn direction(ev: &Ev, e: &ploceus_lang::ast::Expr) -> Result<Vec3, String> {
    // A bare axis (`along: z`) reads as a name.
    if let ExprKind::Name(n) = &e.kind {
        match n.as_str() {
            "x" => return Ok(Vec3::X),
            "y" => return Ok(Vec3::Y),
            "z" => return Ok(Vec3::Z),
            _ => {}
        }
    }
    let d = match ev.eval(e, None, false) {
        Ok(Value::Dir(s)) => {
            let mut acc = Vec3::ZERO;
            let mut sign = 1.0;
            for c in s.chars() {
                match c {
                    '+' => sign = 1.0,
                    '-' => sign = -1.0,
                    'x' => acc = acc + Vec3::X * sign,
                    'y' => acc = acc + Vec3::Y * sign,
                    'z' => acc = acc + Vec3::Z * sign,
                    _ => {}
                }
            }
            acc
        }
        Ok(Value::Record(fs)) => {
            let g = |n: &str| fs.iter().find(|(k, _)| k == n).and_then(|(_, v)| if let Value::Num(x, _) = v { Some(*x) } else { None }).unwrap_or(0.0);
            v3(g("x"), g("y"), g("z"))
        }
        Ok(Value::Point(p)) => p,
        _ => Vec3::ZERO,
    };
    if d.length() < 1e-12 {
        return Err("give a direction: +x, -y, z, or {x: 1, z: 1}".into());
    }
    Ok(d.normalized())
}

pub(crate) struct Result_ {
    pub pass: bool,
    pub detail: String,
}

/// `check installs_over(cap, cables)`, `opening: +y` (which way the opening it goes on through
/// must face: a rod that lifts out upward needs `opening: +z`), `along: z` (the length of what
/// is in place, when it is not plainly long and thin).
pub(crate) fn check(ev: &Ev, args: &[Arg]) -> Result<Result_, String> {
    let names: Vec<String> = args
        .iter()
        .filter(|a| a.name.is_none())
        .map(|a| match &a.value.kind {
            ExprKind::Name(n) => Ok(n.clone()),
            _ => Err("`installs_over` takes two parts: `installs_over(cap, cables)` (the part that goes on, then what is already in place)".to_string()),
        })
        .collect::<Result<_, _>>()?;
    let [mover, fixed] = names.as_slice() else {
        return Err("`installs_over` takes two parts: `installs_over(cap, cables)` (the part that goes on, then what is already in place: a cable, rod, pipe or shaft, modelled as a `reference` part)".into());
    };
    let named = |k: &str| args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == k)).map(|a| &a.value);
    if let Some(a) = args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name != "opening" && n.name != "along")) {
        return Err(format!("`installs_over` has no `{}`; it takes `opening:` (which way the opening it goes on through faces, +z for a rod that lifts out upward) and `along:` (the length of what is in place)", a.name.as_ref().unwrap().name));
    }
    let part = |n: &str| -> Result<&PartModel, String> { ev.part_index.get(n).and_then(|&i| ev.parts.get(i)).ok_or_else(|| format!("no part `{n}` (write the check below the parts)")) };
    let (p, r) = (part(mover)?, part(fixed)?);
    let params = ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.2 };
    let pm = ploceus_kernel::tessellate(p.body.as_ref().ok_or_else(|| format!("`{mover}` did not build"))?, &params);
    let rm = ploceus_kernel::tessellate(r.body.as_ref().ok_or_else(|| format!("`{fixed}` did not build"))?, &params);
    let axis = match named("along") {
        Some(e) => direction(ev, e)?,
        None => {
            let (a, ratio) = long_axis(&rm);
            if ratio < 2.0 {
                return Err(format!(
                    "`{fixed}` is not long and thin (only {}x longer than it is wide), so which way it runs on is not clear: give it, `installs_over({mover}, {fixed}, along: z)`",
                    trim((ratio * 10.0).round() / 10.0)
                ));
            }
            a
        }
    };
    let (e1, e2) = perp(axis);
    // The grid: both shadows, a cell about a 400th of their size (0.05 to 0.5 mm).
    let mut lo = (f64::INFINITY, f64::INFINITY);
    let mut hi = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for q in pm.positions.iter().chain(&rm.positions) {
        let (u, v) = (q.dot(e1), q.dot(e2));
        lo = (lo.0.min(u), lo.1.min(v));
        hi = (hi.0.max(u), hi.1.max(v));
    }
    let size = (hi.0 - lo.0).max(hi.1 - lo.1);
    let h = (size / 400.0).clamp(0.05, 0.5);
    let pad = 2.0 * h;
    let lo = (lo.0 - pad, lo.1 - pad);
    let g = Grid { e1, e2, lo, h, w: ((hi.0 - lo.0 + pad) / h).ceil() as usize + 1, n: ((hi.1 - lo.1 + pad) / h).ceil() as usize + 1 };
    let ps = g.fill(&pm);
    let rs_full = g.fill(&rm);
    // One cell of clearance: what only touches as modelled (a cable resting in its clip) is not
    // in the way.
    let mut rs = rs_full.clone();
    for y in 0..g.n {
        for x in 0..g.w {
            let i = y * g.w + x;
            if rs_full[i] && (x == 0 || y == 0 || x + 1 == g.w || y + 1 == g.n || !rs_full[i - 1] || !rs_full[i + 1] || !rs_full[i - g.w] || !rs_full[i + g.w]) {
                rs[i] = false;
            }
        }
    }
    let rcells: Vec<(f64, f64)> = (0..g.n).flat_map(|y| (0..g.w).map(move |x| (x, y))).filter(|&(x, y)| rs[y * g.w + x]).map(|(x, y)| (x as f64 + 0.5, y as f64 + 0.5)).collect();
    let pcells: Vec<(f64, f64)> = (0..g.n).flat_map(|y| (0..g.w).map(move |x| (x, y))).filter(|&(x, y)| ps[y * g.w + x]).map(|(x, y)| (x as f64 + 0.5, y as f64 + 0.5)).collect();
    if rcells.is_empty() || pcells.is_empty() {
        return Err(format!("`{fixed}` or `{mover}` casts no shadow square to its length: is `along:` its length?"));
    }
    // As modelled, the part sits where it is once on: round what is in place, or against it.
    // Off to one side, sliding away from it proves nothing.
    let bbox = |cells: &[(f64, f64)]| cells.iter().fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |b, &(x, y)| (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)));
    let (pb, rb) = (bbox(&pcells), bbox(&rcells));
    let apart = h * (pb.0 - rb.2).max(rb.0 - pb.2).max(pb.1 - rb.3).max(rb.1 - pb.3).max(0.0);
    if apart > 2.0 + 2.0 * h {
        return Err(format!(
            "`{mover}` is not round `{fixed}` as modelled: seen along {}, it is {} mm off to one side, so going on over it is not what this tests. Place `{mover}` where it sits once installed (round or against `{fixed}`), then check it",
            word(axis),
            trim((apart * 10.0).round() / 10.0)
        ));
    }
    let overlap = rcells.iter().filter(|(x, y)| ps[*y as usize * g.w + *x as usize]).count();
    let opening = match named("opening") {
        Some(e) => {
            let d = direction(ev, e)?;
            let d = d - axis * d.dot(axis);
            if d.length() < 0.2 {
                return Err(format!("`opening:` runs along `{fixed}`, which is endless that way: give a side square to it"));
            }
            Some(d.normalized())
        }
        None => None,
    };
    // For each direction the part slides off along (and so comes on from), the width of what
    // is in the way across it.
    const N: usize = 72;
    // (direction slid off along, width in the way across it, width of what is in place across it)
    let mut res: Vec<(Vec3, f64, f64)> = Vec::new();
    for k in 0..N {
        let th = k as f64 * std::f64::consts::TAU / N as f64;
        let (c, s) = (th.dcos(), th.dsin());
        let u = e1 * c + e2 * s;
        // Slid off along u, what is in place leaves through the side facing -u.
        if opening.is_some_and(|f| f.dot(-u) < std::f64::consts::FRAC_1_SQRT_2 - 1e-9) {
            continue;
        }
        // Bins across the direction (one cell wide): the least along-coordinate of the part.
        let across = |(x, y): (f64, f64)| -x * s + y * c;
        let along = |(x, y): (f64, f64)| x * c + y * s;
        let mut minp: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
        for &q in &pcells {
            let b = across(q).floor() as i64;
            let t = along(q);
            minp.entry(b).and_modify(|m| *m = m.min(t)).or_insert(t);
        }
        let mut blocked: std::collections::HashSet<i64> = std::collections::HashSet::new();
        let mut wide: std::collections::HashSet<i64> = std::collections::HashSet::new();
        for &q in &rcells {
            let b = across(q).floor() as i64;
            wide.insert(b);
            if minp.get(&b).is_some_and(|m| *m < along(q) - 0.5) {
                blocked.insert(b);
            }
        }
        res.push((u, blocked.len() as f64 * h, wide.len() as f64 * h));
    }
    let tol = 1.5 * h;
    let mut tight: Vec<(Vec3, f64)> = Vec::new();
    // The grid is coarse: the ways it lets through are measured on the skins themselves, each and
    // a little to either side.
    let exact = |u: Vec3| -> f64 {
        const BIN: f64 = 0.02;
        let v = axis.cross(u);
        let span = rm.positions.iter().map(|p| p.dot(v)).fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(x), a.1.max(x)));
        let n = (((span.1 - span.0) / BIN).ceil() as usize).clamp(1, 20_000);
        let bin = (span.1 - span.0) / n as f64;
        // The least (`far` false) or the most of each bin along `u`, over the triangles.
        let edge = |m: &ploceus_kernel::Mesh, far: bool| {
            let none = if far { f64::NEG_INFINITY } else { f64::INFINITY };
            let mut out = vec![none; n];
            for t in &m.triangles {
                let q = t.map(|k| { let p = m.positions[k as usize]; (p.dot(v) - span.0, p.dot(u)) });
                let (a, b) = q.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(x.0), a.1.max(x.0)));
                if b <= 0.0 || a >= span.1 - span.0 {
                    continue;
                }
                let from = ((a / bin - 0.5).ceil().max(0.0)) as usize;
                for (k, o) in out.iter_mut().enumerate().skip(from) {
                    let x = (k as f64 + 0.5) * bin;
                    if x > b {
                        break;
                    }
                    for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                        let (p, r) = (q[i], q[j]);
                        if (p.0 - x) * (r.0 - x) <= 0.0 && (p.0 - r.0).abs() > 1e-12 {
                            let y = p.1 + (r.1 - p.1) * (x - p.0) / (r.0 - p.0);
                            *o = if far { o.max(y) } else { o.min(y) };
                        }
                    }
                }
            }
            out
        };
        edge(&pm, false).iter().zip(edge(&rm, true)).filter(|(p, r)| **p < r - 0.05).count() as f64 * bin
    };
    let near: Vec<usize> = (0..res.len()).filter(|&i| res[i].1 <= tol).collect();
    let measured = ploceus_kernel::par::map(&near, |&i| {
        let u = res[i].0;
        let side = axis.cross(u);
        [0.0f64, 0.5, -0.5, 1.0, -1.0, 1.5, -1.5, 2.0, -2.0, 2.5, -2.5].iter().map(|d| { let a = d.to_radians(); (u * a.dcos() + side * a.dsin()).normalized() }).map(|u| (u, exact(u))).find(|x| x.1 <= 0.03).unwrap_or_else(|| (u, exact(u)))
    });
    for (&i, (u, w)) in near.iter().zip(measured) {
        res[i] = (u, if w <= 0.03 { 0.0 } else { w.max(tol + 1e-6) }, res[i].2);
        if w > 0.03 {
            tight.push((u, w));
        }
    }
    let free: Vec<Vec3> = res.iter().filter(|(_, w, _)| *w <= tol).map(|(u, _, _)| *u).collect();
    let len_word = word(axis);
    let modelled = if overlap > rcells.len() / 50 { format!(" (they overlap as modelled: `{mover}` presses on `{fixed}`)") } else { String::new() };
    if !free.is_empty() {
        // The middle of the widest run of free directions.
        let best = res.iter().filter(|(_, w, _)| *w <= tol).map(|(u, _, _)| *u).max_by(|a, b| {
            let score = |u: &Vec3| res.iter().filter(|(v, w, _)| *w <= tol && v.dot(*u) > 0.95).count();
            score(a).cmp(&score(b))
        }).unwrap();
        let spread = res.iter().filter(|(v, w, _)| *w <= tol && v.dot(best) > 0.0).count();
        return Ok(Result_ {
            pass: true,
            detail: format!(
                "`{mover}` goes on over `{fixed}` through its opening facing {} (`{mover}` moving {} onto it){}, with `{fixed}` in place and taken as running on past its ends along {len_word} (no threading over an end); {} of {N} straight ways on are open{modelled}",
                word(-best),
                word(-best),
                if spread >= N / 2 - 1 { ", or from almost any side" } else { "" },
                free.len()
            ),
        });
    }
    let (mut bu, mut bw, r_width) = res.iter().cloned().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    if let Some(t) = tight.iter().min_by(|a, b| a.1.total_cmp(&b.1)) {
        (bu, bw) = *t;
    }
    let r1 = |x: f64| trim((x * 100.0).round() / 100.0);
    let flex = bw < 0.4 * r_width && bw <= 3.0;
    Ok(Result_ {
        pass: false,
        detail: format!(
            "`{mover}` cannot go on over `{fixed}` with `{fixed}` in place (taken as running on past its ends along {len_word}, as a cable with a plug at each end or a fixed pipe does, so not threaded over an end){}: every straight way on is closed. The least closed is through the side facing {}, where {} mm of the {} mm across `{fixed}` is in the way: {}{modelled}",
            if opening.is_some() { " through an opening facing that way" } else { "" },
            word(-bu),
            r1(bw),
            r1(r_width),
            if flex {
                format!("the opening is {} mm too narrow, so it goes on only if it flexes that much (a clip's lips) or `{fixed}` squeezes", r1(bw))
            } else {
                format!("open `{mover}` to its edge there (a slot out through the rim, as wide as `{fixed}` plus clearance), split it in two, or hinge it")
            }
        ),
    })
}
