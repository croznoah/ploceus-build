//! Text as exact solids: a line of glyphs from a TrueType font, turned into profiles whose
//! straight pieces are lines and whose quadratic Béziers are exact degree-2 B-splines (a run
//! of smooth Béziers becomes one spline, with knots spaced so it passes through the same
//! on-curve points), then extruded. Counters (the holes in o, e, a, 8) are profile holes.
//!
//! Sizes: `size` is the height of the capitals (the 'H'), the baseline sits `size / 2`
//! below the anchor point, so capitals are centred on it; `align` puts the anchor at the
//! left end, the middle or the right end of the ink.

use ploceus_geom::math::Math;
use crate::font::{FIGTREE_BOLD, FIGTREE_REGULAR, Font, layout};
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::topo::{Body, CoedgeId, EdgeId, FaceId, LoopId, ShellId, SurfId, VertexId};
use crate::{BoolOp, ExtrudeNames, KernelError, boolean, extrude};
use ploceus_geom::{Frame, SplineCurve, Vec2, v2, v3};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct TextStyle {
    /// Height of the capitals, mm.
    pub size: f64,
    /// Extra space between letters, mm (may be negative, to close them up).
    pub spacing: f64,
    pub align: Align,
}

/// A line of text as profiles in the plane (mm), with what the layout found.
#[derive(Clone, Debug)]
pub struct TextOutline {
    /// One profile per separate piece of ink (a glyph's outer contour with its counters).
    pub profiles: Vec<Profile>,
    /// The ink's box.
    pub lo: Vec2,
    pub hi: Vec2,
    /// Characters the font has no glyph for (left out).
    pub missing: Vec<char>,
    /// Indices of profiles that overlap another (joined by a boolean when made solid).
    pub overlapping: Vec<Vec<usize>>,
}

/// The bundled font for a weight.
pub fn bundled(bold: bool) -> &'static [u8] {
    if bold { FIGTREE_BOLD } else { FIGTREE_REGULAR }
}

/// From one line of a text to the next, in heights of its capitals.
const LINE: f64 = 1.6;

/// Lay out `text` in the font and turn its glyphs into exact profiles. Lines (`\n`) stand one
/// below the other, each placed by `align`, the block's middle at the origin.
pub fn outline(font_data: &[u8], text: &str, style: &TextStyle) -> Result<TextOutline, String> {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() < 2 {
        return line_outline(font_data, text, style);
    }
    let mut all = TextOutline { profiles: Vec::new(), lo: v2(f64::INFINITY, f64::INFINITY), hi: v2(f64::NEG_INFINITY, f64::NEG_INFINITY), missing: Vec::new(), overlapping: Vec::new() };
    for (i, l) in lines.iter().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let o = line_outline(font_data, l, style)?;
        let d = v2(0.0, ((lines.len() - 1) as f64 / 2.0 - i as f64) * LINE * style.size);
        all.profiles.extend(o.profiles.iter().map(|p| Profile { outer: shift(&p.outer, d), holes: p.holes.iter().map(|h| shift(h, d)).collect() }.normalized()));
        (all.lo, all.hi) = (v2(all.lo.x.min(o.lo.x), all.lo.y.min(o.lo.y + d.y)), v2(all.hi.x.max(o.hi.x), all.hi.y.max(o.hi.y + d.y)));
        all.missing.extend(o.missing);
    }
    if all.profiles.is_empty() {
        return Err("the text has no visible characters".into());
    }
    all.missing.sort_unstable();
    all.missing.dedup();
    all.overlapping = clusters(&all.profiles);
    Ok(all)
}

fn line_outline(font_data: &[u8], text: &str, style: &TextStyle) -> Result<TextOutline, String> {
    let font = Font::parse(font_data)?;
    if !(style.size > 0.0) {
        return Err("the text size must be positive".into());
    }
    let upem = font.units_per_em();
    let cap = font
        .contours(font.glyph('H'))
        .iter()
        .flatten()
        .map(|p| p.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let cap = if cap.is_finite() && cap > 0.0 { cap } else { 0.7 * upem };
    let k = style.size / cap;
    let (glyphs, _) = layout(&font, text);
    let mut missing = Vec::new();
    let mut per_glyph: Vec<Vec<ProfileLoop>> = Vec::new();
    for (i, (ch, (g, pen))) in text.chars().zip(glyphs).enumerate() {
        if g == 0 && !ch.is_whitespace() {
            if !missing.contains(&ch) {
                missing.push(ch);
            }
            continue;
        }
        let ox = pen * k + style.spacing * i as f64;
        let map = |x: f64, y: f64| v2(x * k + ox, y * k);
        let loops: Vec<ProfileLoop> = font.contours(g).iter().filter_map(|c| contour_loop(c, &map)).collect();
        // Fonts may draw a glyph with contours that cross (a stroke laid over a bowl): the
        // ink is where they wind round, so trace the edge of that.
        let loops = resolve(loops);
        if !loops.is_empty() {
            per_glyph.push(loops);
        }
    }
    let mut profiles: Vec<Profile> = Vec::new();
    for loops in per_glyph {
        profiles.extend(group(loops));
    }
    if profiles.is_empty() {
        return Err(if missing.is_empty() { "the text has no visible characters".into() } else { format!("the font has none of these characters: {}", missing.iter().collect::<String>()) });
    }
    // Ink box, then move the anchor where `align` puts it.
    let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in &profiles {
        for s in &p.outer.segs {
            for q in s.sample(8) {
                lo = v2(lo.x.min(q.x), lo.y.min(q.y));
                hi = v2(hi.x.max(q.x), hi.y.max(q.y));
            }
        }
    }
    let dx = match style.align {
        Align::Left => -lo.x,
        Align::Center => -(lo.x + hi.x) / 2.0,
        Align::Right => -hi.x,
    };
    let d = v2(dx, -style.size / 2.0);
    let profiles: Vec<Profile> = profiles
        .into_iter()
        .map(|p| Profile { outer: shift(&p.outer, d), holes: p.holes.iter().map(|h| shift(h, d)).collect() }.normalized())
        .collect();
    let overlapping = clusters(&profiles);
    Ok(TextOutline { profiles, lo: lo + d, hi: hi + d, missing, overlapping })
}

fn shift(l: &ProfileLoop, d: Vec2) -> ProfileLoop {
    ProfileLoop { segs: l.segs.iter().map(|s| s.mapped(|p| p + d)).collect() }
}

/// One piece of a contour: a line, or a quadratic Bézier (start, control, end).
#[derive(Clone, Copy)]
enum Piece {
    Line(Vec2, Vec2),
    Quad(Vec2, Vec2, Vec2),
}

/// A TrueType contour (on- and off-curve points) as an exact profile loop.
fn contour_loop(c: &[(f64, f64, bool)], map: &dyn Fn(f64, f64) -> Vec2) -> Option<ProfileLoop> {
    let pts: Vec<(Vec2, bool)> = c.iter().map(|p| (map(p.0, p.1), p.2)).collect();
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let mid = |a: Vec2, b: Vec2| (a + b) * 0.5;
    let (start, order): (Vec2, Vec<usize>) = match pts.iter().position(|p| p.1) {
        Some(s) => (pts[s].0, (1..=n).map(|k| (s + k) % n).collect()),
        None => (mid(pts[0].0, pts[1].0), (1..=n).map(|k| k % n).collect()),
    };
    // The pieces, the last one closing back to the start.
    let mut pieces: Vec<Piece> = Vec::new();
    let mut cur = start;
    let mut ctrl: Option<Vec2> = None;
    for (idx, i) in order.iter().enumerate() {
        let (p, on) = pts[*i];
        let last = idx + 1 == order.len();
        let p = if last && on { start } else { p };
        if on {
            match ctrl.take() {
                Some(cp) => pieces.push(Piece::Quad(cur, cp, p)),
                None => pieces.push(Piece::Line(cur, p)),
            }
            cur = p;
        } else {
            if let Some(cp) = ctrl {
                let m = mid(cp, p);
                pieces.push(Piece::Quad(cur, cp, m));
                cur = m;
            }
            ctrl = Some(p);
        }
    }
    if let Some(cp) = ctrl {
        pieces.push(Piece::Quad(cur, cp, start));
    }
    // Degenerate pieces: nothing, or a straight Bézier (exactly a line).
    let eps = 1e-9 * pieces.iter().map(|p| match p { Piece::Line(a, b) | Piece::Quad(a, _, b) => a.distance(*b) }).fold(0.0, f64::max).max(1e-9);
    let pieces: Vec<Piece> = pieces
        .into_iter()
        .filter_map(|p| match p {
            Piece::Line(a, b) => (a.distance(b) > eps).then_some(Piece::Line(a, b)),
            Piece::Quad(a, c, b) => {
                if a.distance(b) <= eps && a.distance(c) <= eps {
                    None
                } else if (c - a).cross(b - a).abs() <= eps * a.distance(b).max(eps) && (c - a).dot(b - a) >= 0.0 && (c - b).dot(a - b) >= 0.0 {
                    (a.distance(b) > eps).then_some(Piece::Line(a, b))
                } else {
                    Some(Piece::Quad(a, c, b))
                }
            }
        })
        .collect();
    if pieces.len() < 2 {
        return None;
    }
    // Runs of Béziers that join smoothly: the shared on-curve point lies on the line
    // between the two controls (strictly between them).
    let smooth = |p: &Piece, q: &Piece| -> Option<f64> {
        let (Piece::Quad(_, c1, b), Piece::Quad(_, c2, _)) = (p, q) else { return None };
        let d = *c2 - *c1;
        let l2 = d.dot(d);
        if l2 <= eps * eps {
            return None;
        }
        if (*b - *c1).cross(d).abs() > 1e-9 * l2 {
            return None;
        }
        let s = (*b - *c1).dot(d) / l2;
        (s > 1e-6 && s < 1.0 - 1e-6).then_some(s)
    };
    let mut segs: Vec<Seg> = Vec::new();
    let mut i = 0;
    while i < pieces.len() {
        match pieces[i] {
            Piece::Line(a, b) => {
                segs.push(Seg::Line { a, b, role: "side".into() });
                i += 1;
            }
            Piece::Quad(..) => {
                let mut run = vec![pieces[i]];
                let mut ratios = Vec::new();
                while i + run.len() < pieces.len() && run.len() < 8 {
                    match smooth(run.last().unwrap(), &pieces[i + run.len()]) {
                        Some(s) => {
                            ratios.push(s);
                            run.push(pieces[i + run.len()]);
                        }
                        None => break,
                    }
                }
                i += run.len();
                segs.push(spline_run(&run, &ratios));
            }
        }
    }
    // A loop that is one smooth spline: split it so it has two pieces.
    if segs.len() == 1 && let Seg::Spline { .. } = &segs[0] {
        segs = pieces.iter().map(|p| spline_run(&[*p], &[])).collect();
    }
    let lp = ProfileLoop { segs };
    lp.check_closed(1e-7).ok()?;
    (lp.signed_area().abs() > 1e-12).then_some(lp)
}

/// Quadratic Béziers joined smoothly as one exact degree-2 B-spline: control points are the
/// run's ends and its controls; the knot spans keep each shared on-curve point where it is
/// (the point splits the controls' line in the ratio of the spans either side of its knot).
fn spline_run(run: &[Piece], ratios: &[f64]) -> Seg {
    let mut ctrl = Vec::with_capacity(run.len() + 2);
    let mut spans = vec![1.0];
    for (k, p) in run.iter().enumerate() {
        let Piece::Quad(a, c, _) = *p else { unreachable!("runs are of Béziers") };
        if k == 0 {
            ctrl.push(v3(a.x, a.y, 0.0));
        }
        ctrl.push(v3(c.x, c.y, 0.0));
        if k + 1 < run.len() {
            let s = ratios[k];
            let prev = spans[k];
            spans.push(prev * (1.0 - s) / s);
        }
    }
    let Piece::Quad(_, _, end) = run[run.len() - 1] else { unreachable!() };
    ctrl.push(v3(end.x, end.y, 0.0));
    let total: f64 = spans.iter().sum();
    let mut interior = Vec::new();
    let mut acc = 0.0;
    for s in &spans[..spans.len() - 1] {
        acc += s / total;
        interior.push(acc);
    }
    let knots = ploceus_geom::nurbs::clamped_knots(2, 0.0, 1.0, &interior);
    let curve = SplineCurve::new(2, knots, ctrl, Vec::new(), false, 0.0);
    Seg::Spline { curve: Arc::new(curve), t0: 0.0, t1: 1.0, role: "side".into() }
}

/// A glyph's loops as profiles: loops wound like its largest are outlines, the others the
/// counters inside the smallest outline that holds them.
/// A point of a segment, `u` from 0 at its start to 1 at its end.
fn seg_at(s: &Seg, u: f64) -> Vec2 {
    match s {
        Seg::Line { a, b, .. } => *a + (*b - *a) * u,
        Seg::Arc { c, r, a0, sweep, .. } => {
            let t = a0 + sweep * u;
            *c + v2(t.dcos(), t.dsin()) * *r
        }
        Seg::Spline { curve, t0, t1, .. } => {
            let p = curve.eval(t0 + (t1 - t0) * u);
            v2(p.x, p.y)
        }
    }
}

/// The part of a segment from `ua` to `ub`, its ends put exactly at `pa` and `pb` where the
/// segment's kind allows.
fn seg_part(s: &Seg, ua: f64, ub: f64, pa: Vec2, pb: Vec2) -> Seg {
    match s {
        Seg::Line { role, .. } => Seg::Line { a: pa, b: pb, role: role.clone() },
        Seg::Arc { c, r, a0, sweep, role } => Seg::Arc { c: *c, r: *r, a0: a0 + sweep * ua, sweep: sweep * (ub - ua), role: role.clone() },
        Seg::Spline { curve, t0, t1, role } => Seg::Spline { curve: curve.clone(), t0: t0 + (t1 - t0) * ua, t1: t0 + (t1 - t0) * ub, role: role.clone() },
    }
}

/// Loops (which may cross themselves and each other) traced round where they wind
/// (the non-zero rule TrueType fills by): the ink on the left of each loop. Loops that do
/// not cross come back as they are.
fn resolve(loops: Vec<ProfileLoop>) -> Vec<ProfileLoop> {
    // Every segment, sampled.
    let segs: Vec<&Seg> = loops.iter().flat_map(|l| &l.segs).collect();
    let n_of = |s: &Seg| if matches!(s, Seg::Line { .. }) { 1 } else { 64 };
    let samples: Vec<Vec<Vec2>> = segs.iter().map(|s| (0..=n_of(s)).map(|k| seg_at(s, k as f64 / n_of(s) as f64)).collect()).collect();
    let boxes: Vec<(Vec2, Vec2)> = samples.iter().map(|p| p.iter().fold((v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), q| (v2(lo.x.min(q.x), lo.y.min(q.y)), v2(hi.x.max(q.x), hi.y.max(q.y))))).collect();
    // Crossings: where the sampled polylines cross, refined on the exact segments.
    let mut cuts: Vec<Vec<(f64, Vec2)>> = vec![Vec::new(); segs.len()];
    let mut any = false;
    for i in 0..segs.len() {
        for j in i + 1..segs.len() {
            let (a, b) = (boxes[i], boxes[j]);
            if a.1.x < b.0.x || b.1.x < a.0.x || a.1.y < b.0.y || b.1.y < a.0.y {
                continue;
            }
            let (pi, pj) = (&samples[i], &samples[j]);
            for ki in 0..pi.len() - 1 {
                for kj in 0..pj.len() - 1 {
                    let (p, e) = (pi[ki], pi[ki + 1] - pi[ki]);
                    let (q, f) = (pj[kj], pj[kj + 1] - pj[kj]);
                    let den = e.cross(f);
                    if den.abs() < 1e-18 {
                        continue;
                    }
                    let w = q - p;
                    let (s0, t0) = (w.cross(f) / den, w.cross(e) / den);
                    if !(-1e-9..=1.0 + 1e-9).contains(&s0) || !(-1e-9..=1.0 + 1e-9).contains(&t0) {
                        continue;
                    }
                    // Refine (u, v) on the segments themselves (Newton, differences for slopes).
                    let (ni, nj) = (n_of(segs[i]) as f64, n_of(segs[j]) as f64);
                    let (mut u, mut v) = ((ki as f64 + s0) / ni, (kj as f64 + t0) / nj);
                    for _ in 0..20 {
                        let r = seg_at(segs[i], u) - seg_at(segs[j], v);
                        if r.length() < 1e-13 {
                            break;
                        }
                        let h = 1e-7;
                        let du = (seg_at(segs[i], u + h) - seg_at(segs[i], u - h)) * (0.5 / h);
                        let dv = (seg_at(segs[j], v + h) - seg_at(segs[j], v - h)) * (-0.5 / h);
                        let det = du.cross(dv);
                        if det.abs() < 1e-18 {
                            break;
                        }
                        u -= r.cross(dv) / det;
                        v -= du.cross(r) / det;
                    }
                    let (x, y) = (seg_at(segs[i], u), seg_at(segs[j], v));
                    // Ends meeting ends are the loops' own corners, not crossings.
                    let inner = |w: f64| w > 1e-7 && w < 1.0 - 1e-7;
                    if x.distance(y) < 1e-8 && inner(u) && inner(v) {
                        let m = (x + y) * 0.5;
                        if !cuts[i].iter().any(|c| (c.0 - u).abs() < 1e-7) {
                            cuts[i].push((u, m));
                        }
                        if !cuts[j].iter().any(|c| (c.0 - v).abs() < 1e-7) {
                            cuts[j].push((v, m));
                        }
                        any = true;
                    }
                }
            }
        }
    }
    if !any {
        return loops;
    }
    // Split at the crossings; keep the pieces with ink on one side only, ink on the left.
    let polys: Vec<Vec<Vec2>> = loops
        .iter()
        .map(|l| l.segs.iter().flat_map(|s| {
            let n = if matches!(s, Seg::Line { .. }) { 1 } else { 256 };
            (0..n).map(move |k| seg_at(s, k as f64 / n as f64))
        }).collect())
        .collect();
    let winding = |p: Vec2| -> i32 {
        let mut w = 0;
        for poly in &polys {
            for k in 0..poly.len() {
                let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
                if a.y <= p.y {
                    if b.y > p.y && (b - a).cross(p - a) > 0.0 {
                        w += 1;
                    }
                } else if b.y <= p.y && (b - a).cross(p - a) < 0.0 {
                    w -= 1;
                }
            }
        }
        w
    };
    let mut pieces: Vec<Seg> = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        let mut c = cuts[i].clone();
        c.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut stops = vec![(0.0, s.start())];
        stops.extend(c);
        stops.push((1.0, s.end()));
        for w in stops.windows(2) {
            let ((ua, pa), (ub, pb)) = (w[0], w[1]);
            let um = (ua + ub) / 2.0;
            let m = seg_at(s, um);
            let d = seg_at(s, (um + 1e-6).min(1.0)) - seg_at(s, (um - 1e-6).max(0.0));
            if d.length() < 1e-15 {
                continue;
            }
            let n = v2(-d.y, d.x) * (1.0 / d.length());
            let (wl, wr) = (winding(m + n * 0.01), winding(m - n * 0.01));
            if (wl != 0) == (wr != 0) {
                continue;
            }
            let piece = seg_part(s, ua, ub, pa, pb);
            pieces.push(if wl != 0 { piece } else { piece.reversed() });
        }
    }
    // Chain the pieces into loops, end to start.
    let mut out = Vec::new();
    let mut used = vec![false; pieces.len()];
    for k in 0..pieces.len() {
        if used[k] {
            continue;
        }
        used[k] = true;
        let mut segs = vec![pieces[k].clone()];
        let first = pieces[k].start();
        loop {
            let end = segs.last().unwrap().end();
            if end.distance(first) < 1e-6 && segs.len() > 1 {
                break;
            }
            let next = (0..pieces.len()).filter(|&j| !used[j]).min_by(|&a, &b| pieces[a].start().distance(end).total_cmp(&pieces[b].start().distance(end)));
            match next {
                Some(j) if pieces[j].start().distance(end) < 1e-6 => {
                    used[j] = true;
                    segs.push(pieces[j].clone());
                }
                _ => break,
            }
        }
        if segs.last().unwrap().end().distance(first) < 1e-6 {
            out.push(ProfileLoop { segs });
        }
    }
    out
}

fn group(loops: Vec<ProfileLoop>) -> Vec<Profile> {
    let areas: Vec<f64> = loops.iter().map(|l| l.signed_area()).collect();
    let big = areas.iter().copied().fold(0.0f64, |a, b| if b.abs() > a.abs() { b } else { a });
    let outer: Vec<usize> = (0..loops.len()).filter(|&i| areas[i].signum() == big.signum()).collect();
    let polys: Vec<Vec<Vec2>> = loops.iter().map(polyline).collect();
    let mut profiles: Vec<Profile> = outer.iter().map(|&i| Profile { outer: loops[i].clone(), holes: Vec::new() }).collect();
    for i in (0..loops.len()).filter(|i| !outer.contains(i)) {
        // A point just inside the hole's own outline is in the ink round it.
        let probe = loops[i].segs[0].sample(2)[1];
        let host = outer
            .iter()
            .enumerate()
            .filter(|(_, o)| inside(&polys[**o], probe))
            .min_by(|a, b| areas[*a.1].abs().total_cmp(&areas[*b.1].abs()))
            .map(|(k, _)| k);
        if let Some(k) = host {
            profiles[k].holes.push(loops[i].clone());
        }
    }
    profiles
}

/// A loop as a polygon fine enough for inside tests and stroke measures.
fn polyline(l: &ProfileLoop) -> Vec<Vec2> {
    polyline_by(l, 0.05)
}

fn polyline_by(l: &ProfileLoop, step: f64) -> Vec<Vec2> {
    let mut out = Vec::new();
    for s in &l.segs {
        let n = match s {
            Seg::Line { .. } => 1,
            _ => ((s.length() / step).ceil() as usize).clamp(4, 64),
        };
        let pts = s.sample(n);
        out.extend_from_slice(&pts[..n]);
    }
    out
}

fn inside(poly: &[Vec2], p: Vec2) -> bool {
    let mut odd = false;
    let n = poly.len();
    for k in 0..n {
        let (a, c) = (poly[k], poly[(k + 1) % n]);
        if (a.y > p.y) != (c.y > p.y) {
            let x = a.x + (p.y - a.y) / (c.y - a.y) * (c.x - a.x);
            if x > p.x {
                odd = !odd;
            }
        }
    }
    odd
}

fn seg_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let o = |p: Vec2, q: Vec2, r: Vec2| (q - p).cross(r - p);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

/// Groups of profiles whose ink overlaps or touches (kerned pairs that run into each other,
/// glyphs drawn as overlapping strokes); single profiles are left out.
fn clusters(profiles: &[Profile]) -> Vec<Vec<usize>> {
    let polys: Vec<Vec<Vec2>> = profiles.iter().map(|p| polyline(&p.outer)).collect();
    let boxes: Vec<(Vec2, Vec2)> = polys
        .iter()
        .map(|p| p.iter().fold((v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), q| (v2(lo.x.min(q.x), lo.y.min(q.y)), v2(hi.x.max(q.x), hi.y.max(q.y)))))
        .collect();
    let n = profiles.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while p[r] != r {
            r = p[r];
        }
        p[i] = r;
        r
    }
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (boxes[i], boxes[j]);
            if a.1.x < b.0.x - 1e-6 || b.1.x < a.0.x - 1e-6 || a.1.y < b.0.y - 1e-6 || b.1.y < a.0.y - 1e-6 {
                continue;
            }
            let (p, q) = (&polys[i], &polys[j]);
            let touch = inside(p, q[0])
                || inside(q, p[0])
                || (0..p.len()).any(|s| {
                    let (a0, a1) = (p[s], p[(s + 1) % p.len()]);
                    (0..q.len()).any(|t| seg_cross(a0, a1, q[t], q[(t + 1) % q.len()]))
                })
                || p.iter().any(|x| q.iter().any(|y| x.distance(*y) < 1e-6));
            if touch {
                let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
                parent[ri] = rj;
            }
        }
    }
    let roots: Vec<usize> = (0..n).map(|i| root(&mut parent, i)).collect();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        match groups.iter_mut().find(|g| roots[g[0]] == roots[i]) {
            Some(g) => g.push(i),
            None => groups.push(vec![i]),
        }
    }
    groups.retain(|g| g.len() > 1);
    groups
}

/// The text made solid: each profile extruded from `z0` by `h` along `frame.z`, pieces of
/// ink that overlap joined, the rest put side by side in one body (they are disjoint).
pub fn solid(t: &TextOutline, frame: &Frame, z0: f64, h: f64, names: &ExtrudeNames) -> Result<Body, KernelError> {
    solid_inner(t, frame, z0, h, names).map_err(|e| e.within(crate::FaultOp::Text))
}

fn solid_inner(t: &TextOutline, frame: &Frame, z0: f64, h: f64, names: &ExtrudeNames) -> Result<Body, KernelError> {
    crate::budget::guard("making lettering")?;
    let start = frame.offset(v3(0.0, 0.0, z0));
    let mut done = vec![false; t.profiles.len()];
    let mut out = Body::default();
    for g in &t.overlapping {
        let mut acc: Option<Body> = None;
        for &i in g {
            done[i] = true;
            let b = extrude(&start, &t.profiles[i], h, names)?;
            acc = Some(match acc {
                None => b,
                Some(a) => boolean(&a, &b, BoolOp::Union)?,
            });
        }
        if let Some(b) = acc {
            append(&mut out, &b);
        }
    }
    for (i, p) in t.profiles.iter().enumerate() {
        if !done[i] {
            append(&mut out, &extrude(&start, p, h, names)?);
        }
    }
    Ok(out)
}

/// Put the shells of `src` into `dst` as they are (the caller knows they do not meet).
pub fn append(dst: &mut Body, src: &Body) {
    let (ns, nv, ne, nc, nl, nf, nsh) = (dst.surfaces.len() as u32, dst.vertices.len() as u32, dst.edges.len() as u32, dst.coedges.len() as u32, dst.loops.len() as u32, dst.faces.len() as u32, dst.shells.len() as u32);
    dst.surfaces.extend(src.surfaces.iter().cloned());
    dst.vertices.extend(src.vertices.iter().cloned());
    dst.edges.extend(src.edges.iter().map(|e| {
        let mut e = e.clone();
        e.start = VertexId(e.start.0 + nv);
        e.end = VertexId(e.end.0 + nv);
        e
    }));
    dst.coedges.extend(src.coedges.iter().map(|c| {
        let mut c = c.clone();
        c.edge = EdgeId(c.edge.0 + ne);
        c.loop_ = LoopId(c.loop_.0 + nl);
        c
    }));
    dst.loops.extend(src.loops.iter().map(|l| {
        let mut l = l.clone();
        l.face = FaceId(l.face.0 + nf);
        for c in &mut l.coedges {
            *c = CoedgeId(c.0 + nc);
        }
        l
    }));
    dst.faces.extend(src.faces.iter().map(|f| {
        let mut f = f.clone();
        f.surface = SurfId(f.surface.0 + ns);
        f.shell = ShellId(f.shell.0 + nsh);
        for l in &mut f.loops {
            *l = LoopId(l.0 + nl);
        }
        f
    }));
    dst.shells.extend(src.shells.iter().map(|s| {
        let mut s = s.clone();
        for f in &mut s.faces {
            *f = FaceId(f.0 + nf);
        }
        s
    }));
}

/// The text standing on a flat face of `b` (or, `cut`, sunk `h` into it), joined without a
/// general boolean: the face gets a hole round each piece of ink, the counters stay as
/// faces of their own on the same plane, and the lettering's sides close the gap. None
/// when the text is not wholly inside one flat face, with nothing else of `b` in its way
/// (it overhangs an edge, crosses a hole, meets a boss): then use `boolean`.
pub fn imprint(b: &Body, t: &TextOutline, frame: &Frame, h: f64, cut: bool, names: &ExtrudeNames) -> Option<Body> {
    use ploceus_geom::Surface;
    if !(h > 0.0) {
        return None;
    }
    // The ink's outlines in the text's plane, and points of them.
    let polys: Vec<Vec<Vec2>> = t.profiles.iter().map(|p| polyline(&p.outer)).collect();
    // The face: flat, facing the way the text stands, the text's plane in it.
    let face = (0..b.faces.len()).map(|i| FaceId(i as u32)).find(|&f| {
        let fc = &b.faces[f.ix()];
        let Surface::Plane { frame: pf } = b.surface_of(f) else { return false };
        let n = if fc.sense { pf.z } else { -pf.z };
        n.dot(frame.z) > 1.0 - 1e-9 && (frame.origin - pf.origin).dot(n).abs() < 1e-7 && inside_face(b, f, pf, frame, &polys)
    })?;
    let fc = b.faces[face.ix()].clone();
    let Surface::Plane { frame: pf } = *b.surface_of(face) else { return None };
    let mut tb = if cut {
        reversed(&solid(t, frame, -h, h, names).ok()?)
    } else {
        solid(t, frame, 0.0, h, names).ok()?
    };
    // Nothing else of `b` where the lettering goes.
    let (lo, hi) = tb.bounds()?;
    let (lo, hi) = (lo + v3(1e-6, 1e-6, 1e-6), hi - v3(1e-6, 1e-6, 1e-6));
    for f in 0..b.faces.len() {
        if f == face.ix() {
            continue;
        }
        let (flo, fhi) = face_box(b, FaceId(f as u32))?;
        if flo.x < hi.x && fhi.x > lo.x && flo.y < hi.y && fhi.y > lo.y && flo.z < hi.z && fhi.z > lo.z {
            return None;
        }
    }
    for f in &mut tb.faces {
        f.merged.clear();
    }
    let mut out = b.clone();
    let (nshells, nf0) = (out.shells.len(), out.faces.len());
    append(&mut out, &tb);
    let n_out = if fc.sense { pf.z } else { -pf.z };
    let mut dead = Vec::new();
    for fi in nf0..out.faces.len() {
        let id = FaceId(fi as u32);
        out.faces[fi].shell = fc.shell;
        let contact = match out.surface_of(id) {
            Surface::Plane { frame: tf } => {
                let n = if out.faces[fi].sense { tf.z } else { -tf.z };
                n.dot(n_out) < -1.0 + 1e-9 && (tf.origin - pf.origin).dot(n_out).abs() < 1e-7
            }
            _ => false,
        };
        if !contact {
            out.shells[fc.shell.ix()].faces.push(id);
            continue;
        }
        // Its outer loop is a hole in the face; each counter is a face of its own there.
        let loops = std::mem::take(&mut out.faces[fi].loops);
        for (k, l) in loops.into_iter().enumerate() {
            let owner = if k == 0 {
                out.faces[face.ix()].loops.push(l);
                face
            } else {
                let mut island = fc.clone();
                island.loops = vec![l];
                out.faces.push(island);
                let nid = FaceId(out.faces.len() as u32 - 1);
                out.shells[fc.shell.ix()].faces.push(nid);
                nid
            };
            out.loops[l.ix()].face = owner;
            for c in out.loops[l.ix()].coedges.clone() {
                let e = out.coedges[c.ix()].edge;
                out.coedges[c.ix()].pcurve = crate::extrude::pcurve_on_plane(&out.edges[e.ix()].curve, &pf);
            }
        }
        dead.push(id);
    }
    out.shells.truncate(nshells);
    drop_faces(&mut out, &dead);
    crate::check::check(&out).is_valid().then_some(out)
}

/// Whether the outlines (in `frame`'s plane) lie inside face `f` on plane `pf`, clear of its
/// edges, with none of its holes inside them.
fn inside_face(b: &Body, f: FaceId, pf: &Frame, frame: &Frame, polys: &[Vec<Vec2>]) -> bool {
    let to_f = |p: Vec2| {
        let l = pf.to_local(frame.to_world(v3(p.x, p.y, 0.0)));
        v2(l.x, l.y)
    };
    let ink: Vec<Vec<Vec2>> = polys.iter().map(|p| p.iter().map(|&q| to_f(q)).collect()).collect();
    let rims: Vec<Vec<Vec2>> = b.faces[f.ix()]
        .loops
        .iter()
        .map(|&l| {
            let mut pts = Vec::new();
            for &c in &b.loops[l.ix()].coedges {
                let (t0, t1) = b.coedge_range(c);
                let pc = &b.coedges[c.ix()].pcurve;
                let n = if matches!(b.edges[b.coedges[c.ix()].edge.ix()].curve, ploceus_geom::Curve::Line { .. }) { 1 } else { 32 };
                pts.extend((0..n).map(|k| pc.eval(t0 + (t1 - t0) * k as f64 / n as f64)));
            }
            pts
        })
        .collect();
    let Some((outer, holes)) = rims.split_first() else { return false };
    let inside = |poly: &[Vec2], p: Vec2| {
        let mut c = false;
        for k in 0..poly.len() {
            let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                c = !c;
            }
        }
        c
    };
    let seg_dist = |p: Vec2, a: Vec2, b: Vec2| {
        let d = b - a;
        let s = ((p - a).dot(d) / d.dot(d).max(1e-300)).clamp(0.0, 1.0);
        (a + d * s).distance(p)
    };
    const CLEAR: f64 = 0.01;
    for poly in &ink {
        for &p in poly {
            if !inside(outer, p) || holes.iter().any(|h| inside(h, p)) {
                return false;
            }
            for r in &rims {
                for k in 0..r.len() {
                    if seg_dist(p, r[k], r[(k + 1) % r.len()]) < CLEAR {
                        return false;
                    }
                }
            }
        }
    }
    // A hole of the face inside a piece of ink, or a rim corner too close to the ink.
    for r in &rims {
        for &q in r {
            for poly in &ink {
                if inside(poly, q) {
                    return false;
                }
                for k in 0..poly.len() {
                    if seg_dist(q, poly[k], poly[(k + 1) % poly.len()]) < CLEAR {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// A box round a face: its edges', grown to the whole surface where it can bulge past them
/// (spheres, tori; a spline's control points).
pub(crate) fn face_box(b: &Body, f: FaceId) -> Option<(ploceus_geom::Vec3, ploceus_geom::Vec3)> {
    use ploceus_geom::{Surface, Vec3};
    let mut acc: Option<(Vec3, Vec3)> = None;
    let mut grow = |lo: Vec3, hi: Vec3| acc = Some(acc.map_or((lo, hi), |(a, c)| (a.min(lo), c.max(hi))));
    for &l in &b.faces[f.ix()].loops {
        for &c in &b.loops[l.ix()].coedges {
            let e = &b.edges[b.coedges[c.ix()].edge.ix()];
            let (lo, hi) = e.curve.bounds(e.t0, e.t1);
            grow(lo, hi);
        }
    }
    match b.surface_of(f) {
        Surface::Sphere { frame, radius } => grow(frame.origin - v3(*radius, *radius, *radius), frame.origin + v3(*radius, *radius, *radius)),
        Surface::Torus { frame, major, minor } => grow(frame.origin - v3(major + minor, major + minor, major + minor), frame.origin + v3(major + minor, major + minor, major + minor)),
        Surface::Spline(sp) => {
            for &p in &sp.ctrl {
                grow(p, p);
            }
        }
        _ => {}
    }
    acc
}

/// The body turned inside out: every face's normal and every loop's direction reversed.
pub(crate) fn reversed(b: &Body) -> Body {
    let mut r = b.clone();
    for f in &mut r.faces {
        f.sense = !f.sense;
    }
    for l in &mut r.loops {
        l.coedges.reverse();
    }
    for c in &mut r.coedges {
        c.forward = !c.forward;
    }
    r
}

/// Remove faces (whose loops have been taken away), renumbering the rest.
pub(crate) fn drop_faces(b: &mut Body, dead: &[FaceId]) {
    if dead.is_empty() {
        return;
    }
    let mut map = vec![u32::MAX; b.faces.len()];
    let mut n = 0u32;
    for (i, m) in map.iter_mut().enumerate() {
        if !dead.contains(&FaceId(i as u32)) {
            *m = n;
            n += 1;
        }
    }
    let mut i = 0;
    b.faces.retain(|_| {
        let keep = map[i] != u32::MAX;
        i += 1;
        keep
    });
    for l in &mut b.loops {
        l.face = FaceId(map[l.face.ix()]);
    }
    for s in &mut b.shells {
        s.faces.retain(|f| map[f.ix()] != u32::MAX);
        for f in &mut s.faces {
            *f = FaceId(map[f.ix()]);
        }
    }
}

/// The thinnest stroke of ink (measured straight across, between sides that face each
/// other) and the narrowest gap between pieces of ink, where either is under `limit` over
/// more than a speck of outline: (width, where).
pub fn thin_spots(t: &TextOutline, limit: f64) -> (Option<(f64, Vec2)>, Option<(f64, Vec2)>) {
    thin_spots_grown(t, limit, 1.0)
}

/// As [`thin_spots`], were the text `times` as large. (Told in the sizes it has.)
pub fn thin_spots_grown(t: &TextOutline, limit: f64, times: f64) -> (Option<(f64, Vec2)>, Option<(f64, Vec2)>) {
    let limit = limit / times;
    // Normalised profiles: ink on the left of every loop's direction.
    let mut segs: Vec<(Vec2, Vec2)> = Vec::new();
    for p in &t.profiles {
        for l in std::iter::once(&p.outer).chain(&p.holes) {
            let poly = polyline_by(l, 0.05 / times);
            for k in 0..poly.len() {
                segs.push((poly[k], poly[(k + 1) % poly.len()]));
            }
        }
    }
    let left = |a: Vec2, b: Vec2| {
        let d = b - a;
        v2(-d.y, d.x) * (1.0 / d.length().max(1e-300))
    };
    // Only sides within `limit` of a ray can stop it there: bucket the sides in cells
    // `limit` across.
    let cell = |p: Vec2| ((p.x / limit).floor() as i64, (p.y / limit).floor() as i64);
    let mut grid: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    for (j, &(c, d)) in segs.iter().enumerate() {
        let (lo, hi) = (cell(v2(c.x.min(d.x), c.y.min(d.y))), cell(v2(c.x.max(d.x), c.y.max(d.y))));
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                grid.entry((x, y)).or_default().push(j);
            }
        }
    }
    let mut seen = vec![usize::MAX; segs.len()];
    let mut stamp = 0usize;
    let mut ink = (f64::INFINITY, v2(0.0, 0.0), 0.0);
    let mut gap = (f64::INFINITY, v2(0.0, 0.0), 0.0);
    for (i, &(a, b)) in segs.iter().enumerate() {
        let len = a.distance(b);
        if len < 1e-9 {
            continue;
        }
        let n = left(a, b);
        let o = (a + b) * 0.5;
        for (dir, acc, sign) in [(n, &mut ink, -1.0), (-n, &mut gap, 1.0)] {
            let mut best = f64::INFINITY;
            let z = o + dir * limit;
            let (lo, hi) = (cell(v2(o.x.min(z.x), o.y.min(z.y))), cell(v2(o.x.max(z.x), o.y.max(z.y))));
            stamp += 1;
            let mut near = Vec::new();
            for x in lo.0..=hi.0 {
                for y in lo.1..=hi.1 {
                    for &j in grid.get(&(x, y)).map_or(&[][..], |v| &v[..]) {
                        if seen[j] != stamp {
                            seen[j] = stamp;
                            near.push(j);
                        }
                    }
                }
            }
            for j in near {
                let (c, d) = segs[j];
                if j == i {
                    continue;
                }
                // Facing: the other side's ink normal points back along the ray (a stroke)
                // or on along it (the far side of a gap).
                if sign * left(c, d).dot(dir) < 0.9 {
                    continue;
                }
                let e = d - c;
                let den = dir.cross(e);
                if den.abs() < 1e-14 {
                    continue;
                }
                let w = c - o;
                let s = w.cross(e) / den;
                let u = w.cross(dir) / den;
                if s > 1e-6 && s < best && (-1e-9..=1.0 + 1e-9).contains(&u) {
                    best = s;
                }
            }
            if best < limit {
                acc.2 += len;
                if best < acc.0 {
                    acc.0 = best;
                    acc.1 = o + dir * (best / 2.0);
                }
            }
        }
    }
    let pick = |a: (f64, Vec2, f64)| (a.0.is_finite() && a.2 * times >= 0.3).then_some((a.0, a.1));
    (pick(ink), pick(gap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mass_props;

    fn style(size: f64) -> TextStyle {
        TextStyle { size, spacing: 0.0, align: Align::Center }
    }

    #[test]
    fn block_i_volume_is_outline_area_times_depth() {
        // 'I' in Figtree is a plain bar: four straight sides.
        let t = outline(FIGTREE_REGULAR, "I", &style(10.0)).unwrap();
        assert_eq!(t.profiles.len(), 1);
        let p = &t.profiles[0];
        assert!(p.holes.is_empty() && p.outer.segs.iter().all(|s| matches!(s, Seg::Line { .. })));
        let area = p.area();
        let b = solid(&t, &Frame::WORLD, 0.0, 2.0, &ExtrudeNames::new("t")).unwrap();
        assert!(crate::check(&b).is_valid());
        let v = mass_props(&b).volume;
        assert!((v - 2.0 * area).abs() < 1e-9 * v, "{v} vs {}", 2.0 * area);
        // Capitals are `size` tall, centred on the anchor.
        assert!((t.hi.y - t.lo.y - 10.0).abs() < 1e-9 && (t.hi.y + t.lo.y).abs() < 1e-9, "{:?} {:?}", t.lo, t.hi);
    }

    #[test]
    fn counters_are_holes_and_curves_are_exact() {
        let t = outline(FIGTREE_REGULAR, "o8B", &style(8.0)).unwrap();
        // o: one hole; 8: two; B: two.
        let holes: Vec<usize> = t.profiles.iter().map(|p| p.holes.len()).collect();
        assert_eq!(holes, vec![1, 2, 2]);
        // The profiles' curves pass through the font's on-curve points exactly: the area
        // from Green's theorem on the exact splines matches a fine polygon of the outline.
        for p in &t.profiles {
            let poly_area = |l: &ProfileLoop| {
                let mut a = 0.0;
                for s in &l.segs {
                    let q = s.sample(400);
                    for w in q.windows(2) {
                        a += w[0].cross(w[1]) / 2.0;
                    }
                }
                a
            };
            let exact: f64 = std::iter::once(&p.outer).chain(&p.holes).map(|l| l.signed_area()).sum();
            let poly: f64 = std::iter::once(&p.outer).chain(&p.holes).map(poly_area).sum();
            assert!((exact - poly).abs() < 1e-4 * exact.abs(), "{exact} vs {poly}");
        }
        let b = solid(&t, &Frame::WORLD, 0.0, 1.0, &ExtrudeNames::new("t")).unwrap();
        let r = crate::check(&b);
        assert!(r.is_valid(), "{:?}", r.problems);
        let v = mass_props(&b).volume;
        let area: f64 = t.profiles.iter().map(|p| p.area()).sum();
        assert!((v - area).abs() < 1e-6 * v, "{v} vs {area}");
    }

    #[test]
    fn bezier_runs_pass_through_the_on_curve_points() {
        // Every on-curve point of the glyphs (given or implied between two controls) is a
        // segment end or the point at a spline's knot, to round-off.
        let f = Font::parse(FIGTREE_REGULAR).unwrap();
        for ch in ['S', 'g', '@', '&', 'e', 'Q'] {
            for c in f.contours(f.glyph(ch)) {
                let map = |x: f64, y: f64| v2(x * 0.01, y * 0.01);
                let lp = contour_loop(&c, &map).unwrap();
                let mut knots_at: Vec<Vec2> = Vec::new();
                for s in &lp.segs {
                    knots_at.push(s.start());
                    if let Seg::Spline { curve, .. } = s {
                        for t in curve.breaks(0.0, 1.0) {
                            let p = curve.eval(t);
                            knots_at.push(v2(p.x, p.y));
                        }
                    }
                }
                let n = c.len();
                for i in 0..n {
                    let (x, y, on) = c[i];
                    let j = (i + 1) % n;
                    let want = if on { Some(map(x, y)) } else if !c[j].2 { Some(map((x + c[j].0) / 2.0, (y + c[j].1) / 2.0)) } else { None };
                    if let Some(w) = want {
                        let d = knots_at.iter().map(|k| k.distance(w)).fold(f64::INFINITY, f64::min);
                        // A point dropped as a degenerate piece sits on a straight line.
                        assert!(d < 1e-9 || lp.segs.iter().any(|s| s.sample(1000).iter().any(|q| q.distance(w) < 1e-4)), "{ch}: {w:?} is {d} off");
                    }
                }
            }
        }
    }

    #[test]
    fn thin_strokes_are_found() {
        let small = outline(FIGTREE_REGULAR, "HI", &style(3.0)).unwrap();
        let (ink, _) = thin_spots(&small, 0.8);
        let (w, _) = ink.expect("3 mm capitals have strokes under 0.8 mm");
        assert!(w > 0.2 && w < 0.8, "{w}");
        let big = outline(FIGTREE_BOLD, "HI", &style(10.0)).unwrap();
        assert!(thin_spots(&big, 0.8).0.is_none());
    }
}
