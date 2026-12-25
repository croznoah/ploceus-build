//! `check one_way(pawl, ratchet)`: a ratchet lets its wheel turn one way and holds it the other.
//!
//! Worked out across the two axes, which are parallel, in slices of the two parts: the pawl is
//! lifted clear and dropped on the wheel at every quarter degree of a turn, as its spring or its
//! weight drops it. Where turning the wheel lifts it gently, it clicks along; where it would have
//! to jump, a tooth has caught. Then the wheel is turned against each of those teeth, and the line
//! of the push at the contact says whether the load pulls the pawl in or out from under it.

use super::{Answer, Cx, Res, named, positional};
use crate::motion::{Joint, JointKind};
use crate::plan::dir_word;
use ploceus_geom::math::Math;
use ploceus_geom::{Vec2, Vec3, v2};
use ploceus_lang::ast::{Arg, Expr, ExprKind};
use ploceus_lang::units::trim;
use std::f64::consts::{PI, TAU};

/// How finely the wheel is turned.
const STEPS: usize = 1440;
/// Up a flank steeper than this (mm of lift over mm of travel, about 70 degrees) the wheel no
/// longer pushes the pawl up: with the friction of plastic on plastic it wedges.
const STEEP: f64 = 2.75;
/// Friction that may be there or not, as the tangent.
const RUB: f64 = 0.2;
/// The least a tooth has to catch by, mm.
const LEAST: f64 = 0.3;

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

#[derive(Clone, Copy)]
struct Seg {
    a: Vec2,
    b: Vec2,
}

fn turned(p: Vec2, c: Vec2, sin: f64, cos: f64) -> Vec2 {
    let d = p - c;
    c + v2(d.x * cos - d.y * sin, d.x * sin + d.y * cos)
}

fn turn(s: &[Seg], c: Vec2, by: f64) -> Vec<Seg> {
    let (sin, cos) = by.dsin_cos();
    s.iter().map(|s| Seg { a: turned(s.a, c, sin, cos), b: turned(s.b, c, sin, cos) }).collect()
}

/// The least and the most a segment is from `c`.
fn radii(s: &Seg, c: Vec2) -> (f64, f64) {
    let (a, b) = (s.a - c, s.b - c);
    let d = b - a;
    let t = if d.dot(d) > 0.0 { (-a.dot(d) / d.dot(d)).clamp(0.0, 1.0) } else { 0.0 };
    ((a + d * t).length(), a.length().max(b.length()))
}

/// Where the circle of radius `r` round `c` crosses a segment.
fn crossings(s: &Seg, c: Vec2, r: f64) -> impl Iterator<Item = Vec2> {
    let (a, d) = (s.a - c, s.b - s.a);
    let (k, l, m) = (d.dot(d), a.dot(d), a.dot(a) - r * r);
    let root = l * l - k * m;
    let s = *s;
    let ts = if root < 0.0 || k <= 0.0 { [f64::NAN; 2] } else { [(-l - root.sqrt()) / k, (-l + root.sqrt()) / k] };
    ts.into_iter().filter(|t| (-1e-9..=1.0 + 1e-9).contains(t)).map(move |t| s.a + d * t)
}

#[derive(Clone, Copy)]
struct Touch {
    by: f64,
    at: Vec2,
    /// Across the face touched, unit, either way.
    n: Vec2,
}

/// How far `moving` turns about `c` (`way`: +1 or -1) until it touches `fixed`, and where.
/// `counts` says which faces matter, by the place and the normal.
fn until_touch(moving: &[Seg], fixed: &[Seg], c: Vec2, way: f64, most: f64, counts: &dyn Fn(Vec2, Vec2) -> bool) -> Option<Touch> {
    let mut best: Option<Touch> = None;
    let angle = |p: Vec2| (p.y - c.y).datan2(p.x - c.x);
    let mut take = |from: Vec2, to: Vec2, at: Vec2, n: Vec2| {
        let mut by = (way * (angle(to) - angle(from))).rem_euclid(TAU);
        if by > TAU - 1e-7 {
            by = 0.0;
        }
        if by <= most && best.is_none_or(|b| by < b.by) && counts(at, n) {
            best = Some(Touch { by, at, n });
        }
    };
    let across = |s: &Seg| (s.b - s.a).perp().normalized();
    let ring = |s: &[Seg]| s.iter().map(|s| radii(s, c)).collect::<Vec<_>>();
    let (rm, rf) = (ring(moving), ring(fixed));
    for m in moving {
        let r = m.a.distance(c);
        for (f, k) in fixed.iter().zip(&rf) {
            if r >= k.0 - 1e-9 && r <= k.1 + 1e-9 {
                for q in crossings(f, c, r) {
                    take(m.a, q, q, across(f));
                }
            }
        }
    }
    for f in fixed {
        let r = f.a.distance(c);
        for (m, k) in moving.iter().zip(&rm) {
            if r >= k.0 - 1e-9 && r <= k.1 + 1e-9 {
                for q in crossings(m, c, r) {
                    let by = (way * (angle(f.a) - angle(q))).rem_euclid(TAU);
                    let (sin, cos) = (way * by).dsin_cos();
                    let n = across(m);
                    take(q, f.a, f.a, v2(n.x * cos - n.y * sin, n.x * sin + n.y * cos));
                }
            }
        }
    }
    best
}

/// A mesh cut square to `axis`, `z` along it.
fn slice(m: &ploceus_kernel::Mesh, axis: Vec3, (u, v): (Vec3, Vec3), z: f64) -> Vec<Seg> {
    let mut out = Vec::new();
    for t in &m.triangles {
        let p = t.map(|i| m.positions[i as usize]);
        // (A corner right in the plane counts as over it, so every cut is closed.)
        let h = p.map(|p| p.dot(axis) - z);
        // Down through the plane first, then up: the skin all runs the same way round, so every
        // corner of the cut starts just one piece.
        let (mut down, mut up) = (None, None);
        for k in 0..3 {
            let (i, j) = (k, (k + 1) % 3);
            if (h[i] >= 0.0) != (h[j] >= 0.0) {
                let q = p[i] + (p[j] - p[i]) * (h[i] / (h[i] - h[j]));
                *(if h[i] >= 0.0 { &mut down } else { &mut up }) = Some(v2(q.dot(u), q.dot(v)));
            }
        }
        if let (Some(a), Some(b)) = (down, up)
            && a.distance(b) > 1e-6
        {
            out.push(Seg { a, b });
        }
    }
    out
}

/// Whether `p` is in the material a cut runs round.
fn inside(s: &[Seg], p: Vec2) -> bool {
    s.iter().filter(|s| (s.a.y > p.y) != (s.b.y > p.y) && p.x < s.a.x + (p.y - s.a.y) / (s.b.y - s.a.y) * (s.b.x - s.a.x)).count() % 2 == 1
}

/// The stretches of radius the wheel sweeps as it turns.
fn swept(wheel: &[Seg], c: Vec2) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = wheel.iter().map(|s| radii(s, c)).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut join = |r: (f64, f64)| match out.last_mut() {
        Some(l) if r.0 <= l.1 + 1e-6 => l.1 = l.1.max(r.1),
        _ => out.push(r),
    };
    let mut end = 0.0;
    for r in all {
        // Between two skins it is all material, or all air.
        if r.0 > end + 1e-6 && inside(wheel, c + v2(0.6, 0.8) * (0.5 * (end + r.0))) {
            join((end, r.0));
        }
        join(r);
        end = f64::max(end, r.1);
    }
    out
}

fn joint_of<'a>(cx: &'a Cx, part: &str) -> Option<&'a Joint> {
    cx.model.joints.iter().find(|j| j.part == part).or_else(|| cx.model.joints.iter().find(|j| j.carries.iter().any(|c| c == part)))
}

fn part(cx: &Cx, e: &Expr) -> Res<(usize, String)> {
    let ExprKind::Name(n) = &e.kind else { return Err(format!("`one_way` takes two parts, the pawl and its wheel: `one_way(pawl, ratchet)`, not `{}`", crate::expr::render(e))) };
    let i = *cx.ev.part_index.get(n).ok_or_else(|| format!("no part `{n}`"))?;
    Ok((i, n.clone()))
}

/// One stretch of the turn where the wheel cannot lift the pawl: at which step, and how high it
/// would have to go.
struct Catch {
    at: usize,
    high: f64,
}

/// `one_way(pawl, ratchet)`, `free: -y`: the way it is meant to run free, the right hand's.
pub(super) fn one_way(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let pos = positional(args);
    let (Some(p), Some(w)) = (pos.first(), pos.get(1)) else { return Err("`one_way` takes the pawl, then the wheel it catches: `one_way(pawl, ratchet)`".into()) };
    let ((pi, pawl), (wi, wheel)) = (part(cx, p)?, part(cx, w)?);
    let pj = joint_of(cx, &pawl).filter(|j| j.kind == JointKind::Hinge).ok_or_else(|| format!("`{pawl}` has no hinge: say where it pivots in the `assembly` block, `{pawl} hinge +y at {{x: …, z: …}}` (a pawl that slides or bends is not worked out)"))?;
    // The wheel turns in the pawl's mount, or the pawl is carried round a wheel that stands still.
    let wj = joint_of(cx, &wheel).filter(|j| j.part != pj.part && j.kind == JointKind::Hinge);
    let carrier = pj.parent.as_ref().and_then(|p| joint_of(cx, p)).filter(|j| j.kind == JointKind::Hinge);
    let (turns, carried) = match (wj, carrier) {
        (Some(j), _) => (j, false),
        (None, Some(j)) => (j, true),
        _ => return Err(format!("`{wheel}` has no hinge: say what it turns about in the `assembly` block, `{wheel} hinge +y at {{x: …, z: …}} continuous` (or what carries the pawl round it)")),
    };
    let axis = turns.axis.normalized();
    if pj.axis.normalized().cross(axis).length() > 1e-3 {
        return Err(format!("the axes of `{pawl}` and `{wheel}` are not parallel: only a ratchet that lies in one plane is worked out"));
    }
    let want = match named(args, "free") {
        None => None,
        Some(e) => {
            let t = crate::expr::render(e).replace(' ', "");
            let (sign, name) = t.strip_prefix('-').map_or((1.0, t.trim_start_matches('+')), |r| (-1.0, r));
            let d = match name { "x" => Vec3::X, "y" => Vec3::Y, "z" => Vec3::Z, _ => return Err(format!("`free:` is the way it runs free, by the right hand: `free: -y`, got `{t}`")) } * sign;
            if d.dot(axis).abs() < 0.7 {
                return Err(format!("`free: {t}`: the wheel turns about {}", dir_word(axis)));
            }
            Some(d.dot(axis).signum())
        }
    };
    let (pm, wm) = (cx.mesh(pi).ok_or_else(|| format!("`{pawl}` did not build"))?, cx.mesh(wi).ok_or_else(|| format!("`{wheel}` did not build"))?);
    let u = if axis.x.abs() < 0.9 { axis.cross(Vec3::X) } else { axis.cross(Vec3::Y) }.normalized();
    let uv = (u, axis.cross(u));
    let flat = |p: Vec3| v2(p.dot(uv.0), p.dot(uv.1));
    let (o, c) = (flat(turns.point), flat(pj.point));
    let along = |m: &ploceus_kernel::Mesh| m.positions.iter().map(|p| p.dot(axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), z| (l.min(z), h.max(z)));
    let (a, b) = (along(&pm), along(&wm));
    let (lo, hi) = (a.0.max(b.0), a.1.min(b.1));
    if hi - lo < 0.05 {
        return Err(format!("`{pawl}` and `{wheel}` pass each other: along {} one is at {}..{}, the other at {}..{}", dir_word(axis), trim(r1(a.0)), trim(r1(a.1)), trim(r1(b.0)), trim(r1(b.1))));
    }
    let layers: Vec<(Vec<Seg>, Vec<Seg>)> = [0.17, 0.5, 0.83].iter().map(|k| lo + (hi - lo) * k + 1.3e-4).map(|z| (slice(&pm, axis, uv, z), slice(&wm, axis, uv, z))).filter(|(p, w)| !p.is_empty() && !w.is_empty()).collect();
    if layers.is_empty() {
        return Err(format!("nothing of `{pawl}` is over `{wheel}`"));
    }
    // Lifted clear of all the wheel sweeps, the shorter way.
    let sweeps: Vec<Vec<(f64, f64)>> = layers.iter().map(|(_, w)| swept(w, o)).collect();
    let clear = |by: f64| {
        layers.iter().zip(&sweeps).all(|((p, _), s)| {
            turn(p, c, by).iter().all(|k| {
                let r = radii(k, o);
                s.iter().all(|s| r.1 < s.0 + 1e-3 || r.0 > s.1 - 1e-3)
            })
        })
    };
    let lift = (0..=180).map(|k| 0.5 * k as f64).find_map(|d| {
        let by = d.to_radians();
        let ways: Vec<f64> = [1.0, -1.0].into_iter().filter(|s| clear(s * by)).collect();
        (!ways.is_empty()).then_some((by, ways))
    });
    let Some((by, ways)) = lift else { return Err(format!("`{pawl}` does not come clear of `{wheel}` within a quarter turn of its pivot either way, so it cannot click over its teeth: look at `{pawl}` lifted, and at where its pivot is")) };
    // Lifted, and of both parts only what can meet the other on the way down.
    let most = by + PI / 3.0;
    let lifted = |out: f64| -> Vec<(Vec<Seg>, Vec<Seg>)> {
        layers
            .iter()
            .map(|(p, w)| {
                let (near, top) = band(w, o);
                let far = band(p, c).1;
                let p: Vec<Seg> = turn(p, c, out * by).into_iter().filter(|s| { let (r, own) = (radii(s, o), radii(s, c).1.min(far)); r.0 - most * own <= top && r.1 + most * own >= near }).collect();
                let (reach, d) = (band(&p, c), c.distance(o));
                let w = w.iter().copied().filter(|s| { let r = radii(s, o); r.1 >= d - reach.1 && r.0 <= d + reach.1 }).collect();
                (p, w)
            })
            .collect()
    };
    let falls = |from: &[(Vec<Seg>, Vec<Seg>)], out: f64, theta: f64| -> Option<Touch> {
        from.iter()
            .filter_map(|(p, w)| {
                let reach = band(p, c);
                let w: Vec<Seg> = turn(w, o, theta).into_iter().filter(|s| { let r = radii(s, c); r.0 <= reach.1 + 1e-6 && r.1 >= reach.0 - 1e-6 }).collect();
                until_touch(p, &w, c, -out, most, &|_, _| true)
            })
            .min_by(|a, b| a.by.total_cmp(&b.by))
    };
    // (Drawn already clear: it falls the way that meets the wheel first.)
    let out = if let [one] = ways[..] { one } else {
        let first = |s: f64| { let from = lifted(s); (0..24).filter_map(|k| falls(&from, s, k as f64 * TAU / 24.0)).map(|t| t.by).fold(f64::INFINITY, f64::min) };
        if first(1.0) <= first(-1.0) { 1.0 } else { -1.0 }
    };
    // Where it comes to rest on the wheel, all the way round.
    let step = TAU / STEPS as f64;
    let each: Vec<usize> = (0..STEPS).collect();
    let from = lifted(out);
    let rest: Vec<Option<Touch>> = ploceus_kernel::par::map(&each, |&k| falls(&from, out, k as f64 * step));
    if let Some(k) = rest.iter().position(|r| r.is_none()) {
        return Err(format!("`{pawl}` falls past `{wheel}` with nothing to land on (the wheel {}° on from where it is drawn): it does not reach the teeth", trim(r1(k as f64 * step.to_degrees()))));
    }
    let rest: Vec<Touch> = rest.into_iter().flatten().collect();
    // How high it stands, mm at the place it touches, turning the wheel by `way`.
    let rise = |k: usize, way: f64| {
        let next = &rest[(k as i64 + way as i64).rem_euclid(STEPS as i64) as usize];
        (rest[k].by - next.by) * next.at.distance(c).max(rest[k].at.distance(c))
    };
    let catches = |way: f64| -> Vec<Catch> {
        let steep: Vec<bool> = (0..STEPS).map(|k| rise(k, way) > STEEP * rest[k].at.distance(o) * step).collect();
        let mut all: Vec<Catch> = Vec::new();
        let on = |k: i64| k.rem_euclid(STEPS as i64) as usize;
        for k in 0..STEPS {
            // Each run of steep steps once, from where it starts.
            if steep[k] && !steep[on(k as i64 - way as i64)] {
                let run = (0..STEPS as i64).map(|j| on(k as i64 + j * way as i64)).take_while(|&j| steep[j]);
                let high = run.map(|j| rise(j, way)).sum::<f64>();
                if high >= LEAST {
                    all.push(Catch { at: k, high });
                }
            }
        }
        all
    };
    let (fore, back) = (catches(1.0), catches(-1.0));
    let about = |way: f64| {
        // (Carried round a still wheel, the carrier goes the other way.)
        let d = axis * if carried { -way } else { way };
        format!("about {}", dir_word(d))
    };
    let mover = if carried { &turns.part } else { &wheel };
    let turning = rest.iter().map(|t| t.by).fold((f64::INFINITY, 0.0f64), |(l, h), b| (l.min(b), h.max(b)));
    let ride = (turning.1 - turning.0).to_degrees();
    let (free, held) = match (fore.is_empty(), back.is_empty()) {
        (true, false) => (1.0, &back),
        (false, true) => (-1.0, &fore),
        (true, true) => return Ok(Answer::Verdict(false, format!("`{mover}` turns both ways: `{pawl}` rides up and over every tooth, {}° at most, and no face is steep enough to stop it (steeper than about 70° to the way it travels, for at least {} mm). Make one side of each tooth, and the end of the pawl, stand square to the travel", trim(r1(ride)), trim(LEAST)))),
        (false, false) => return Ok(Answer::Verdict(false, format!("`{mover}` is held both ways: turning {} `{pawl}` meets a face too steep to ride up {} mm high, turning {} one {} mm high. Slope the back of each tooth (30 to 45° to the travel) the way it is to run free", about(1.0), trim(r1(high(&fore))), about(-1.0), trim(r1(high(&back)))))),
    };
    // Turned back against each tooth: does the push draw the pawl in?
    let back_way = -free;
    let mut arm = f64::NEG_INFINITY;
    let mut rubbed = f64::NEG_INFINITY;
    for k in held {
        // (Dropped in behind it, a hair off what it lies on.)
        let sunk = (k.at as i64 - back_way as i64 * 2).rem_euclid(STEPS as i64) as usize;
        let t = &rest[sunk];
        let theta = sunk as f64 * step;
        let hair = 0.03 / t.at.distance(c).max(1.0);
        let hit = layers
            .iter()
            .filter_map(|(p, w)| {
                let p = turn(p, c, out * (by - t.by + hair));
                let w = turn(w, o, theta);
                // Only faces the wheel comes at, not those it slides along.
                until_touch(&w, &p, o, back_way, 0.5, &|at, n| (at - o).perp().normalized().dot(n).abs() > 0.2)
            })
            .min_by(|a, b| a.by.total_cmp(&b.by));
        let Some(hit) = hit else { continue };
        let going = (hit.at - o).perp() * back_way;
        let n = if hit.n.dot(going) < 0.0 { -hit.n } else { hit.n };
        // How far to the lifting side of the pivot the push passes, mm.
        let lever = |n: Vec2| out * (hit.at - c).cross(n);
        arm = arm.max(lever(n));
        rubbed = rubbed.max([RUB, -RUB].map(|f| lever((n + n.perp() * f).normalized())).into_iter().fold(f64::INFINITY, f64::min));
    }
    let teeth = held.len();
    let mut at: Vec<usize> = held.iter().map(|h| h.at).collect();
    at.sort_unstable();
    let gaps: Vec<usize> = (0..teeth).map(|i| if i + 1 < teeth { at[i + 1] - at[i] } else { at[0] + STEPS - at[i] }).collect();
    let (least, slack) = (gaps.iter().min().copied().unwrap_or(0), gaps.iter().max().copied().unwrap_or(0));
    let deg = |k: usize| trim(r1(k as f64 * step.to_degrees()));
    let deep = held.iter().map(|h| h.high).fold(f64::INFINITY, f64::min);
    let catch = format!("held turning {} by {teeth} teeth, {} mm deep{}, after slipping back {}° at most", about(back_way), trim(r1(deep)), if high(held) > deep + 0.3 { " at the shallowest" } else { "" }, deg(slack));
    if arm.is_finite() && arm > 0.05 {
        let much = if rubbed > 0.05 { format!("the load pushes `{pawl}` out from under the tooth (the push passes {} mm to the lifting side of its pivot, more than friction makes up for)", trim(r1(arm))) } else { format!("only friction keeps `{pawl}` in: the push passes {} mm to the lifting side of its pivot, so shaken or greased it lets go", trim(r1(arm))) };
        return Ok(Answer::Verdict(false, format!("free turning {}, {catch}, but {much}. Undercut the holding face of the teeth and the end of the pawl by a few degrees, or move the pivot so that the line square to that face passes on its other side", about(free))));
    }
    let pull = if !arm.is_finite() { String::new() } else if arm < -0.05 { format!("; the load pulls `{pawl}` in (the push passes {} mm inside its pivot)", trim(r1(-arm))) } else { format!("; the push goes right through the pivot of `{pawl}`: a spring has to keep it in") };
    // What drops it in.
    let weight = cx.ev.parts[pi].mass_props().map(|m| m.centroid).filter(|_| axis.z.abs() < 0.9).map(|g| out * (flat(g) - c).cross(flat(-Vec3::Z)));
    let drops = match weight {
        Some(l) if l < -1.0 => format!("; its own weight drops it in ({} mm off its pivot), a spring makes sure of it", trim(r1(-l))),
        Some(l) if l > 1.0 => format!("; its weight hangs {} mm to the side that lifts it out: only a spring puts it in", trim(r1(l))),
        _ => "; only a spring puts it in".into(),
    };
    // Its own range has to let it down between the teeth and up over them, and nothing may be in
    // the way there.
    if pj.follows.is_none() && !pj.endless {
        let sign = pj.axis.dot(axis).signum() * out;
        let deep = rest.iter().max_by(|a, b| a.by.total_cmp(&b.by)).expect("it lands all round");
        let (down, up) = (sign * (by - turning.1).to_degrees(), sign * (by - turning.0).to_degrees());
        let past = |v: f64| (pj.range.0 - v).max(v - pj.range.1).max(0.0);
        let mm = |v: f64| past(v).to_radians() * deep.at.distance(c);
        let range = format!("{} to {}°", trim(pj.range.0), trim(pj.range.1));
        if mm(down) > (deep_of(held) - LEAST).max(0.0) {
            return Ok(Answer::Verdict(false, format!("`{pawl}` does not get down to the teeth: they stop `{mover}` with `{pawl}` at {}°, and its range is {range}. Give it a range that takes in {}°", trim(r1(down)), trim(r1(down)))));
        }
        if mm(up) > 0.05 {
            return Ok(Answer::Verdict(false, format!("`{pawl}` cannot lift over the teeth: it has to get to {}°, and its range is {range}, so `{mover}` jams both ways", trim(r1(up)))));
        }
        let (lo, hi) = (down.min(up), down.max(up));
        if let Some(h) = super::mech::runs_into(cx, &pj.part).find(|h| h.other != wheel && h.from < hi - 0.05 && h.to > lo + 0.05) {
            return Ok(Answer::Verdict(false, format!("`{pawl}` runs into `{}` on the way: it has to go from {}° to {}° to click over the teeth, and hits it from {} to {}°", h.other, trim(r1(down)), trim(r1(up)), trim(r1(h.from)), trim(r1(h.to)))));
        }
    }
    let ok = want.is_none_or(|w| (w * if carried { -1.0 } else { 1.0 } - free).abs() < 0.5);
    let wrong = if ok { String::new() } else { "the wrong way round: ".into() };
    // Uneven teeth are said, and get no table.
    let even = slack - least <= 3;
    let uneven = if even { String::new() } else { format!("; the teeth are uneven ({} to {}° apart)", deg(least), deg(slack)) };
    let table = if even && !carried && pj.follows.is_none() && cx.model.joints.iter().all(|j| j.part != pj.part || j.coupling.is_none()) {
        format!("; to show it clicking: `{} … {}`", pj.part, follows(&rest, by, out * pj.axis.dot(axis).signum(), teeth, turns, c))
    } else {
        String::new()
    };
    Ok(Answer::Verdict(ok, format!("{wrong}`{mover}` runs free turning {} (`{pawl}` lifts {}° over each tooth), and is {catch}{pull}{drops}{uneven}{table}", about(free), trim(r1(ride)))))
}

fn high(c: &[Catch]) -> f64 {
    c.iter().map(|c| c.high).fold(0.0, f64::max)
}

fn deep_of(c: &[Catch]) -> f64 {
    c.iter().map(|c| c.high).fold(f64::INFINITY, f64::min)
}

/// The least and most radius of a cut's skin round `c`.
fn band(s: &[Seg], c: Vec2) -> (f64, f64) {
    s.iter().map(|s| radii(s, c)).fold((f64::INFINITY, 0.0), |(l, h), r| (l.min(r.0), h.max(r.1)))
}

/// The pawl's line in the `assembly` block, that lifts it over each tooth: `follows drum steps […]`.
fn follows(rest: &[Touch], by: f64, sign: f64, teeth: usize, lead: &Joint, c: Vec2) -> String {
    let n = STEPS / teeth.max(1);
    let hair = |t: &Touch| 0.15 / t.at.distance(c).max(1.0);
    let up = |k: i64| {
        let t = &rest[k.rem_euclid(STEPS as i64) as usize];
        (by - t.by + hair(t)).to_degrees()
    };
    // (The highest of its neighbours: between two points it is never lower than it may be.)
    let pts: Vec<(f64, f64)> = (0..=n as i64).map(|k| (k as f64 / n as f64, (k - 1..=k + 1).map(up).fold(f64::NEG_INFINITY, f64::max))).collect();
    let mut keep = vec![0, pts.len() - 1];
    loop {
        // The point farthest under the lines so far, or far over them.
        let mut worst: Option<(f64, usize)> = None;
        for w in keep.windows(2) {
            let (p, q) = (pts[w[0]], pts[w[1]]);
            for (i, x) in pts.iter().enumerate().take(w[1]).skip(w[0] + 1) {
                let off = x.1 - (p.1 + (q.1 - p.1) * (x.0 - p.0) / (q.0 - p.0));
                let bad = if off > 0.0 { off / 0.1 } else { -off / 0.4 };
                if bad > 1.0 && worst.is_none_or(|w| bad > w.0) {
                    worst = Some((bad, i));
                }
            }
        }
        let Some((_, i)) = worst.filter(|_| keep.len() < 12) else { break };
        keep.push(i);
        keep.sort_unstable();
    }
    keep.pop();
    let two = |x: f64| trim((x * 1000.0).round() / 1000.0);
    let one = |x: f64| trim((x * 100.0).round() / 100.0);
    let mut points: Vec<(f64, f64)> = keep.iter().map(|&i| pts[i]).collect();
    // (After the last pair of the last tooth it stays as it is: up over the next one by then.)
    if let (Some(&first), Some(&last)) = (points.first(), points.last())
        && first.1 > last.1
        && last.0 < 0.98
    {
        points.push((0.99, first.1));
    }
    let (at, lift): (Vec<String>, Vec<String>) = points.iter().map(|p| (two(p.0), one(sign * p.1))).unzip();
    let pitch = trim((360_000.0 / teeth as f64).round() / 1000.0);
    let pitch = if (360.0 / teeth as f64 * 1000.0).fract().abs() < 1e-9 { pitch } else { format!("360 / {teeth}") };
    format!("follows {} steps [for k in 0..{}, j in 1..{}: [(k + [{}][j]) * {pitch}, [{}][j]]]`", lead.part, teeth - 1, at.len(), at.join(", "), lift.join(", ")).trim_end_matches('`').to_string()
}
