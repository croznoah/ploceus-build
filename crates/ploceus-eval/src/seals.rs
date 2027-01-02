//! An O-ring in the groove a `hardware` line puts it at (`hardware 68x3 o ring x1 at body.groove`):
//! which way the groove runs is read from its floor, so a groove round a rounded rectangle is
//! followed as well as a round one, a shaft's or a bore's as well as one in a face. It is drawn
//! pressed, and how far it is pressed, stretched and how full the groove is are said, with a
//! warning where that does not seal and the ring or groove that would.
//!
//! The limits are the usual ones for a seal that does not move (Parker O-Ring Handbook, ORD 5700,
//! sections 3 and 4): pressed by 20 to 30 % of its cord (under about 10 % it leaks, over 40 % it is
//! crushed), stretched by 1 to 5 %, the groove at most 85 % full (rubber does not shrink), and
//! turned in no corner tighter than 3 cords.

use crate::catalog::{self, Item as Bought};
use crate::hardware::spans;
use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Surface, Vec3};
use ploceus_kernel::{Body, FaceId};
use ploceus_lang::diag::{Diag, Span};
use ploceus_lang::units::trim;
use std::f64::consts::{PI, TAU};

pub(crate) struct Seal {
    /// What the hardware note says after where it goes.
    pub said: String,
    pub diags: Vec<Diag>,
    /// The ring as it lies there, and the frame it is drawn in.
    pub design: String,
    pub at: Frame,
}

/// The groove a ring lies in.
struct Groove {
    /// On the floor, z out of the groove (a face's) or along the shaft or bore.
    at: Frame,
    /// Length of the wall the ring lies on, the floor's width, and how deep it is cut.
    round: f64,
    width: f64,
    depth: f64,
    /// Tightest corner of that wall, when it is not simply round.
    corner: Option<f64>,
    way: Way,
    /// What goes through its floor.
    breaks: Vec<Break>,
}

/// A hole through a groove's floor, or a notch in the floor's side.
struct Break {
    by: String,
    at: Vec3,
    /// How near the wall the ring lies on it comes, and how far from it it goes.
    from: f64,
    to: f64,
    /// It takes some of a wall with it: how long and how wide the groove is can't be read.
    wall: bool,
}

enum Way {
    /// In a flat face: the inner wall's outline, in `at`.
    Face(Vec<[f64; 2]>),
    /// Round a shaft (`out`) or inside a bore, its floor `r` from the axis.
    Round { r: f64, out: bool },
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}
fn pct(x: f64) -> String {
    trim((x * 100.0).round())
}

/// How far a ray that starts in the material goes to leave it (0: it starts in the open).
fn leaves(b: &Body, o: Vec3, dir: Vec3) -> f64 {
    if !crate::inside_body(b, o) {
        return 0.0;
    }
    ploceus_kernel::ray_hits(b, o, dir).into_iter().map(|h| h.0).filter(|t| *t > 1e-6).min_by(f64::total_cmp).unwrap_or(0.0)
}

/// The stretches of a loop round a groove's floor (facing `z`) beside which what is under the floor is missing, each with the
/// edge it is on; and the others.
fn missing_beside(b: &Body, l: usize, z: Vec3) -> (Vec<([Vec3; 2], usize)>, Vec<[Vec3; 2]>) {
    let (mut gone, mut there) = (Vec::new(), Vec::new());
    for &c in &b.loops[l].coedges {
        let ce = &b.coedges[c.ix()];
        let e = &b.edges[ce.edge.ix()];
        let mut ts = e.curve.sample_params(e.t0, e.t1, 0.02, 0.15);
        if !ce.forward {
            ts.reverse();
        }
        for w in ts.windows(2) {
            let (p, q) = (e.curve.eval(w[0]), e.curve.eval(w[1]));
            // (The face is on the left of its loops.)
            let Some(out) = (q - p).cross(z).try_normalized() else { continue };
            if crate::inside_body(b, (p + q) * 0.5 + out * 0.05 - z * 0.02) {
                there.push([p, q]);
            } else {
                gone.push(([p, q], ce.edge.ix()));
            }
        }
    }
    (gone, there)
}

/// What is beside a face across one of its edges.
fn across(b: &Body, edge: usize, f: FaceId) -> String {
    b.edge_faces(ploceus_kernel::topo::EdgeId(edge as u32)).into_iter().find(|o| *o != f).map(|o| b.faces[o.ix()].tag.feature.to_string()).unwrap_or_default()
}

fn off_line(p: Vec3, [a, c]: [Vec3; 2]) -> f64 {
    let d = c - a;
    (p - a - d * ((p - a).dot(d) / d.dot(d).max(1e-300)).clamp(0.0, 1.0)).length()
}

/// A loop of a face as points, the length round it and its tightest arc.
fn outline(b: &Body, l: usize) -> (Vec<Vec3>, f64, f64) {
    let (mut out, mut tight): (Vec<Vec3>, f64) = (Vec::new(), f64::INFINITY);
    for &c in &b.loops[l].coedges {
        let ce = &b.coedges[c.ix()];
        let e = &b.edges[ce.edge.ix()];
        if let ploceus_geom::Curve::Circle { radius, .. } = &e.curve {
            tight = tight.min(*radius);
        }
        let mut ts = e.curve.sample_params(e.t0, e.t1, 0.02, 0.15);
        if !ce.forward {
            ts.reverse();
        }
        out.extend(ts[..ts.len() - 1].iter().map(|&t| e.curve.eval(t)));
    }
    let n = out.len();
    let len = (0..n).map(|i| (out[(i + 1) % n] - out[i]).length()).sum();
    // A sharp corner has no arc at all.
    let sharp = (0..n).any(|i| {
        let (a, c) = ((out[i] - out[(i + n - 1) % n]).try_normalized(), (out[(i + 1) % n] - out[i]).try_normalized());
        a.zip(c).is_some_and(|(a, c)| a.dot(c) < 0.8)
    });
    (out, len, if sharp { 0.0 } else { tight })
}

/// The groove `feat` cut (or, where a post was put back inside it, bounds) in the part.
fn grooves(b: &Body, feat: &str) -> Vec<Groove> {
    let mine = |f: usize| b.faces[f].tag.feature == feat;
    let mut out: Vec<Groove> = Vec::new();
    for f in (0..b.faces.len()).filter(|&f| mine(f)) {
        let id = FaceId(f as u32);
        let loops = &b.faces[f].loops;
        let g = match b.surface_of(id) {
            Surface::Plane { frame } if loops.len() >= 2 => {
                let z = b.face_normal(id, 0.0, 0.0);
                let x = frame.x;
                let at = Frame { origin: frame.origin, x, y: z.cross(x), z };
                // (The two longest are its walls, what is left are holes in it.)
                let mut all: Vec<(usize, (Vec<Vec3>, f64, f64))> = loops.iter().map(|l| (l.ix(), outline(b, l.ix()))).collect();
                all.sort_by(|a, c| c.1.1.total_cmp(&a.1.1));
                let order: Vec<usize> = all.iter().map(|a| a.0).collect();
                let mut all = all.into_iter().map(|a| a.1);
                let (Some(outer), Some(inner)) = (all.next(), all.next()) else { continue };
                let two = |p: &Vec3| [(*p - at.origin).dot(at.x), (*p - at.origin).dot(at.y)];
                let area = |p: &[Vec3]| {
                    let q: Vec<[f64; 2]> = p.iter().map(two).collect();
                    (0..q.len()).map(|i| (q[i], q[(i + 1) % q.len()])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>().abs() / 2.0
                };
                let width = 2.0 * (area(&outer.0) - area(&inner.0)) / (inner.1 + outer.1);
                // How deep: up the walls beside the floor to the first of the two rims.
                let rise = |p: &Vec3, side: f64| {
                    let dir = (*p - inner.0.iter().fold(Vec3::ZERO, |s, q| s + *q) / inner.0.len() as f64).try_normalized().unwrap_or(at.x);
                    leaves(b, *p + dir * (0.05 * side) + z * 0.02, z) + 0.02
                };
                // (Of a groove round a shaft, the sides are such faces too, with a wall on one side only.)
                let wall = |p: &[Vec3], side: f64| {
                    let mut up: Vec<f64> = p.iter().step_by((p.len() / 12).max(1)).map(|p| rise(p, side)).collect();
                    up.sort_by(f64::total_cmp);
                    up[up.len() / 2]
                };
                let depth = wall(&inner.0, -1.0).min(wall(&outer.0, 1.0));
                if depth < 0.05 || width < 0.05 {
                    continue;
                }
                let round = inner.2.is_finite() && (inner.1 - TAU * inner.2).abs() < 0.01 * inner.1;
                let sides: Vec<_> = order.iter().map(|&l| missing_beside(b, l, z)).collect();
                let wall = &sides[1].1;
                let breaks = sides
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| !s.0.is_empty() && !wall.is_empty())
                    .map(|(k, s)| {
                        let off = |p: Vec3| wall.iter().map(|w| off_line(p, *w)).fold(f64::INFINITY, f64::min);
                        let (from, to) = s.0.iter().flat_map(|(w, _)| w).map(|p| off(*p)).fold((f64::INFINITY, 0.0f64), |a, d| (a.0.min(d), a.1.max(d)));
                        Break { by: across(b, s.0[0].1, id), at: s.0[s.0.len() / 2].0[0], from, to, wall: k < 2 }
                    })
                    .collect();
                Groove { at, breaks, round: inner.1, width, depth, corner: (!round && inner.2.is_finite()).then_some(inner.2), way: Way::Face(inner.0.iter().map(two).collect()) }
            }
            Surface::Cylinder { frame, radius } => {
                // A band all the way round, its rims square to the axis (a seam may run between them).
                let up = |p: &Vec3| (*p - frame.origin).dot(frame.z);
                let all: Vec<(usize, Vec<Vec3>)> = loops.iter().map(|l| (l.ix(), outline(b, l.ix()).0)).collect();
                let (lo, hi) = all.iter().flat_map(|l| &l.1).map(up).fold((f64::MAX, f64::MIN), |a, h| (a.0.min(h), a.1.max(h)));
                // (A loop clear of both rims is a hole in it.)
                let (holes, rims): (Vec<_>, Vec<_>) = all.iter().partition(|l| l.1.iter().all(|p| (up(p) - lo).min(hi - up(p)) > 0.01));
                let hs: Vec<f64> = rims.iter().flat_map(|l| &l.1).map(up).collect();
                if !ploceus_kernel::goes_round(b, id) || hs.iter().any(|h| (h - lo).min(hi - h) > 0.01) {
                    continue;
                }
                let mid = frame.origin + frame.z * ((lo + hi) / 2.0);
                let out = b.face_normal(id, 0.0, (lo + hi) / 2.0).dot(frame.x) > 0.0;
                // The walls beside it, just past either rim.
                let wall = |h: f64| {
                    let o = frame.origin + frame.z * h + frame.x * (radius + if out { 0.02 } else { -0.02 });
                    let dir = if out { frame.x } else { -frame.x };
                    leaves(b, o, dir) + 0.02
                };
                let depth = wall(lo - 0.05).min(wall(hi + 0.05));
                if depth < 0.05 {
                    continue;
                }
                let breaks = holes.iter().map(|(l, p)| Break { by: across(b, b.coedges[b.loops[*l].coedges[0].ix()].edge.ix(), id), at: p[0], from: 0.0, to: f64::INFINITY, wall: false }).collect();
                Groove { breaks, at: Frame { origin: mid, ..*frame }, round: TAU * radius, width: hi - lo, depth, corner: None, way: Way::Round { r: *radius, out } }
            }
            _ => continue,
        };
        out.push(g);
    }
    out
}

/// What closes a groove over the ring.
struct Lid {
    /// How far from the floor it lies, over most of the way round, and what it is.
    off: f64,
    name: String,
    /// Where it lies furthest from the floor, and how far: none where nothing is over the ring there.
    least: (Vec3, Option<f64>),
}

/// What lies over the ring in its groove: the first other part, looked for all the way round.
fn closed_at(ev: &crate::Ev, own: usize, g: &Groove, cs: f64) -> Option<Lid> {
    // (About a place a millimetre: a screw hole in the lid right over the ring is no less of a leak than a lid that ends there.)
    let n = ((g.round / 1.0) as usize).clamp(16, 400);
    let rays: Vec<(Vec3, Vec3)> = match &g.way {
        Way::Face(p) => along(&middle(p, (0.5 * cs).min(0.5 * g.width)), n).iter().map(|q| (g.at.to_world(ploceus_geom::v3(q[0], q[1], 0.0)), g.at.z)).collect(),
        Way::Round { r, out } => (0..n)
            .map(|k| {
                let a = TAU * k as f64 / n as f64 + 0.2;
                let d = g.at.x * a.dcos() + g.at.y * a.dsin();
                (g.at.origin + d * *r, if *out { d } else { -d })
            })
            .collect(),
    };
    let first = |(o, d): (Vec3, Vec3), of: &[usize]| {
        of.iter()
            .filter_map(|&k| spans(ev.parts[k].body.as_ref()?, o + d * 0.02, d).iter().map(|s| s.0 + 0.02).filter(|t| *t < g.depth + cs).min_by(f64::total_cmp).map(|t| (t, k)))
            // (A ring drawn as a part of its own lies on the floor.)
            .filter(|(t, _)| *t > 0.1 * cs)
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let others: Vec<usize> = (0..ev.parts.len()).filter(|k| *k != own).collect();
    // (By eight of them what it is, and the rest of the parts only where that is not over the ring.)
    let mut over: Vec<usize> = rays.iter().step_by(n / 8).filter_map(|r| first(*r, &others)).map(|f| f.1).collect();
    over.sort_unstable();
    over.dedup();
    if over.is_empty() {
        return None;
    }
    let found: Vec<(Vec3, Option<(f64, usize)>)> = rays.iter().map(|r| (r.0, first(*r, &over).or_else(|| first(*r, &others)))).collect();
    let far = |f: &Option<(f64, usize)>| f.map_or(f64::INFINITY, |f| f.0);
    let least = found.iter().max_by(|a, b| far(&a.1).total_cmp(&far(&b.1)))?;
    let mut all: Vec<(f64, usize)> = found.iter().filter_map(|f| f.1).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (off, k) = all[all.len() / 2];
    Some(Lid { off, name: ev.parts[k].name.clone(), least: (least.0, least.1.map(|f| f.0)) })
}

/// So many places along a closed outline, as far from each other all the way round.
fn along(p: &[[f64; 2]], n: usize) -> Vec<[f64; 2]> {
    let side = |i: usize| {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
    };
    let whole: f64 = (0..p.len()).map(side).sum();
    let (mut i, mut before, mut out) = (0, 0.0, Vec::with_capacity(n));
    for k in 0..n {
        let s = whole * k as f64 / n as f64;
        while i + 1 < p.len() && before + side(i) < s {
            before += side(i);
            i += 1;
        }
        let (a, b, t) = (p[i], p[(i + 1) % p.len()], ((s - before) / side(i).max(1e-12)).clamp(0.0, 1.0));
        out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
    }
    out
}

/// An outline moved out by `w` (the inner wall's, given counter-clockwise or not).
fn middle(p: &[[f64; 2]], w: f64) -> Vec<[f64; 2]> {
    let n = p.len();
    let twice: f64 = (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[i][1] * p[(i + 1) % n][0]).sum();
    let s = if twice > 0.0 { 1.0 } else { -1.0 };
    let normal = |a: [f64; 2], b: [f64; 2]| {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let l = (x * x + y * y).sqrt().max(1e-12);
        [s * y / l, -s * x / l]
    };
    (0..n)
        .map(|i| {
            let (a, b) = (normal(p[(i + n - 1) % n], p[i]), normal(p[i], p[(i + 1) % n]));
            let k = w / (1.0 + a[0] * b[0] + a[1] * b[1]).max(0.3);
            [p[i][0] + k * (a[0] + b[0]), p[i][1] + k * (a[1] + b[1])]
        })
        .collect()
}

/// The rings in the grooves `feat` of part `pi`; none where that is no groove they can be read from.
pub(crate) fn rings(ev: &crate::Ev, it: &Bought, words: &str, pi: usize, feat: &str, span: Span) -> Vec<Seal> {
    let Some(b) = ev.parts[pi].body.as_ref() else { return Vec::new() };
    let all = grooves(b, crate::value::split_copy(feat).0);
    all.iter().filter_map(|g| ring(ev, it, words, pi, feat, g, span)).collect()
}

fn ring(ev: &crate::Ev, it: &Bought, words: &str, pi: usize, feat: &str, g: &Groove, span: Span) -> Option<Seal> {
    let (id, cs) = (it.value("id")?, it.value("cs")?);
    let path = format!("{}.{feat}", ev.parts[pi].name);
    let lid = closed_at(ev, pi, g, cs);
    let gland = lid.as_ref().map_or(g.depth, |l| l.off);
    let squeeze = 1.0 - gland / cs;
    let bore = matches!(g.way, Way::Round { out: false, .. });
    // In a bore it is pushed outwards: its outside against the floor.
    let stretch = if bore { (g.round / PI) / (id + 2.0 * cs) - 1.0 } else { g.round / PI / id - 1.0 };
    let fill = PI / 4.0 * cs * cs / (gland * g.width);
    let mut said = format!(
        "in a groove {} mm wide and {} mm deep{}; pressed {} % of its cord{}, {} {} %, the groove {} % full",
        trim(r1(g.width)),
        trim((g.depth * 100.0).round() / 100.0),
        match (&g.way, g.corner) {
            (Way::Face(_), Some(r)) => format!(" that is not round (corners r {})", trim(r1(r))),
            _ => String::new(),
        },
        pct(squeeze.max(0.0)),
        match &lid {
            Some(l) if (l.off - g.depth).abs() > 0.02 => format!(" by `{}`, {} mm from the floor", l.name, trim((l.off * 100.0).round() / 100.0)),
            Some(l) => format!(" by `{}`", l.name),
            None => " once closed level with the groove (nothing in the design closes it)".into(),
        },
        if stretch >= 0.0 { "stretched" } else { "squashed round by" },
        pct(stretch.abs()),
        pct(fill)
    );
    let mut wrong: Vec<(String, String)> = Vec::new();
    let mut warn = |what: String, fix: String| wrong.push((what, fix));
    // (It lies against the wall, and seals along the middle of its cord.)
    let broken = g.breaks.iter().find(|k| k.from < 0.75 * cs && k.to > 0.25 * cs);
    if let Some(k) = broken {
        warn(format!("leaks at {}: `{}` goes through the floor of the groove, right under it", crate::sim::fmt_pt(k.at), k.by), format!("keep `{}` outside the groove, {} mm or more from its walls", k.by, trim(r1(0.5 * cs).max(1.0))));
    }
    // (With a piece of its wall gone there is no telling how long the way round is.)
    let unread = g.breaks.iter().any(|k| k.wall);
    if unread {
        said = format!("in a groove {} mm deep whose wall is cut into, so that how long and how full it is was not checked", trim((g.depth * 100.0).round() / 100.0));
    }
    if let Some(Lid { off, name, least: (at, t) }) = &lid
        && 1.0 - off / cs >= 0.1
    {
        let at = crate::sim::fmt_pt(*at);
        match t.map(|t| 1.0 - t / cs) {
            None => warn(format!("is not covered all the way round: `{name}` is not over it at {at}"), format!("make `{name}` reach over the whole groove, with no hole or edge over the ring")),
            Some(p) if p < 0.1 => warn(format!("is pressed {} % of its cord by `{name}`, but {} at {at}: it leaks there", pct(squeeze), if p <= 0.0 { "not at all".into() } else { format!("only {} %", pct(p)) }), format!("keep `{name}` as far from the groove's floor all the way round (off centre, one side opens by as much as the other closes)")),
            _ => {}
        }
    }
    // The size that lies in this groove with 2 % of stretch, of those sold with this cord.
    let wants = |id: f64| if bore { (g.round / PI) / (id + 2.0 * cs) - 1.0 } else { g.round / PI / id - 1.0 };
    let (lo, hi, aim) = if bore { (-0.03, 0.0, -0.01) } else { (-0.001, 0.05, 0.02) };
    let better = it.entry.sizes.iter().filter_map(|s| {
        let o = Bought::sized(it.entry, s)?;
        let w = wants(o.value("id")?);
        ((o.value("cs")? - cs).abs() < 1e-6 && (lo..=hi).contains(&w)).then(|| (w, s.clone()))
    });
    let better = better.min_by(|a, b| (a.0 - aim).abs().total_cmp(&(b.0 - aim).abs()));
    if !unread && (stretch > 0.06 || stretch < if bore { -0.04 } else { -0.03 }) {
        let what = if stretch > 0.0 { format!("is stretched {} %: over about 5 % it thins and cracks early", pct(stretch)) } else { format!("is {} % longer than the way round: it buckles out of the groove", pct(-stretch)) };
        let fix = match &better {
            Some((_, s)) => format!("the size for this groove: `{}`", words.replacen(&it.size(), s, 1)),
            None => {
                let want = if bore { g.round / PI / (1.0 + aim) - 2.0 * cs } else { g.round / PI / (1.0 + aim) };
                format!("an inside diameter near {} mm fits this groove (no such size with a {} mm cord in the catalogue: change the groove, or join it from cord)", trim(r1(want)), trim(cs))
            }
        };
        warn(what, fix);
    }
    let deep = |p: f64| trim((cs * (1.0 - p) * 20.0).round() / 20.0);
    if squeeze < 0.1 {
        let what = if squeeze <= 0.0 { format!("is not pressed at all: its cord is {} mm and there is {} mm of room", trim(cs), trim((gland * 100.0).round() / 100.0)) } else { format!("is pressed only {} % of its cord: under about 10 % it leaks", pct(squeeze)) };
        warn(what, format!("leave {} mm from the groove's floor to what closes it: a quarter of the cord pressed", deep(0.25)));
    } else if squeeze > 0.4 {
        warn(format!("is pressed {} % of its cord: over about 40 % it is crushed", pct(squeeze)), format!("leave {} mm from the groove's floor to what closes it: a quarter of the cord pressed", deep(0.25)));
    }
    if !unread && squeeze >= 0.1 && fill > 0.95 {
        warn(format!("fills {} % of the groove: rubber does not shrink, so the lid does not close", pct(fill)), format!("make the groove {} mm wide (75 % full)", trim((PI / 4.0 * cs * cs / (gland * 0.75) * 10.0).ceil() / 10.0)));
    }
    if !unread && g.width < cs - 0.02 {
        warn(format!("does not go in: the groove is {} mm wide, its cord {} mm", trim(r1(g.width)), trim(cs)), format!("make the groove about {} mm wide", trim(r1(1.4 * cs))));
    }
    if let Some(r) = g.corner.filter(|r| !unread && *r < 2.9 * cs) {
        said += &format!(". The inner corners are tighter ({} mm) than the {} mm a {} mm cord wants (3 cords): it lifts off there", trim(r1(r)), trim(3.0 * cs), trim(cs));
    }
    // (All in one: of two warnings about one line with one code only the first is kept.)
    let diags = if wrong.is_empty() {
        Vec::new()
    } else {
        let (what, fix): (Vec<String>, Vec<String>) = wrong.into_iter().unzip();
        vec![Diag::warning("W0594", format!("the {words} in `{path}` {}", what.join("; and it ")), span).path(path.clone()).fix(fix.join("; and "))]
    };
    // Drawn as it lies: as wide as its cord pressed to this height, against the wall it hugs.
    let h = gland.min(cs);
    let wide = (PI / 4.0 * cs * cs / h).min(g.width.max(0.2 * cs));
    let design = match &g.way {
        Way::Face(p) => {
            let list = |q: &[[f64; 2]]| q.iter().map(|v| format!("[{:.3}, {:.3}]", v[0], v[1])).collect::<Vec<_>>().join(", ");
            format!("part item bought {{\n  body = polygon({}, h: {h:.3})\n  mid = cut polygon({}, h: {:.3}) at {{x: 0, y: 0, z: -1}}\n}}\n", list(&middle(p, wide)), list(p), h + 2.0)
        }
        Way::Round { r, out } => {
            let (a, c) = if *out { (*r, r + h) } else { (r - h, *r) };
            format!("part item bought {{\n  body = tube(od: {:.3}, id: {:.3}, h: {wide:.3}) at {{x: 0, y: 0, z: {:.3}}}\n}}\n", 2.0 * c, 2.0 * a, -wide / 2.0)
        }
    };
    Some(Seal { said, diags, design, at: g.at })
}

/// Whether the words are a ring of round cord.
pub(crate) fn is_ring(it: &Bought) -> bool {
    it.entry.name.starts_with("o_ring")
}

/// How far down its hole a set screw sits, and what is said of it. Asked for (`depth: 5`), or
/// screwed in until its tip presses on what lies on its axis; else level with the face. Last, the
/// other part it presses on.
pub(crate) fn set_screw(ev: &crate::Ev, pi: usize, fr: &Frame, (d, l): (f64, f64), depth: Option<f64>) -> Option<(f64, String, Option<usize>)> {
    let dir = -fr.z;
    let o = fr.origin - dir * 0.01;
    // Its thread: material just outside a tapped hole's wall.
    let b = ev.parts[pi].body.as_ref()?;
    let hole: Vec<(f64, f64)> = spans(b, o + fr.x * (0.5 * d + 0.05), dir).into_iter().map(|(a, z)| (a - 0.01, z - 0.01)).collect();
    let first = *hole.first()?;
    let tip_at = |k: usize| {
        let q = ev.parts[k].body.as_ref()?;
        spans(q, o, dir).into_iter().map(|s| s.0 - 0.01).filter(|t| *t > 0.05).min_by(f64::total_cmp).map(|t| (t, k))
    };
    let stop = (0..ev.parts.len()).filter_map(tip_at).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(t, _)| *t < first.1 + l - 0.8 * d);
    let down = depth.or(stop.as_ref().map(|s| s.0 - l)).unwrap_or(0.0);
    let held: f64 = hole.iter().map(|(a, z)| (z.min(down + l) - a.max(down)).max(0.0)).sum();
    let place = if down.abs() < 0.05 { "level with the face".to_string() } else if down > 0.0 { format!("{} mm down from the face", trim(r1(down))) } else { format!("standing {} mm out of the face", trim(r1(-down))) };
    let end = match &stop {
        Some((t, n)) if (t - down - l).abs() < 0.05 => format!(", its tip against `{}`", ev.parts[*n].name),
        Some((t, n)) if down + l < *t => format!(", its tip {} mm short of `{}`", trim(r1(t - down - l)), ev.parts[*n].name),
        Some((t, n)) => format!(", its tip {} mm into `{}`", trim(r1(down + l - t)), ev.parts[*n].name),
        None => String::new(),
    };
    let on = stop.as_ref().filter(|(t, n)| *n != pi && *t <= down + l + 0.05).map(|s| s.1);
    Some((down, format!(": {} mm long, {place}{end}, {} mm of thread held", trim(l), trim(r1(held))), on))
}

/// A set screw that stops on the part it is threaded in, short of the shaft further along its
/// axis: how short, of which part, and how deep the hole has to be to let it through.
pub(crate) fn short_of(ev: &crate::Ev, pi: usize, fr: &Frame, l: f64, down: f64) -> Option<(f64, String, f64)> {
    let (dir, o) = (-fr.z, fr.origin + fr.z * 0.01);
    let first = |k: usize, from: f64| spans(ev.parts[k].body.as_ref()?, o, dir).into_iter().map(|s| s.0 - 0.01).filter(|t| *t > from).min_by(f64::total_cmp);
    let tip = down + l;
    // (Within a screw's length of it: a shaft across the box is not what it is for.)
    let (at, k) = (0..ev.parts.len()).filter(|&k| k != pi).filter_map(|k| Some((first(k, tip - 0.05)?, k))).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 - tip > 0.15 && x.0 - tip < l)?;
    let own = first(pi, 0.05).is_some_and(|t| t < at - 0.05);
    own.then(|| (at - tip, ev.parts[k].name.clone(), at))
}

/// A screw, pin or bearing of a CAD file drawn into its seat there: the two share a ring round one
/// axis, no thicker than a thread is deep, and nothing else.
pub(crate) fn only_a_ring(common: &Body) -> bool {
    let walls: Vec<(Frame, f64)> = (0..common.faces.len()).filter_map(|f| if let Surface::Cylinder { frame, radius } = common.surface_of(FaceId(f as u32)) { Some((*frame, *radius)) } else { None }).collect();
    let off = |f: &Frame, p: Vec3| ((p - f.origin) - f.z * (p - f.origin).dot(f.z)).length();
    walls.iter().any(|(f, outer)| {
        walls.iter().filter(|(g, inner)| *inner < *outer && *inner >= 0.7 * outer && g.z.dot(f.z).abs() > 0.9999 && off(f, g.origin) < 0.05).any(|(_, inner)| {
            common.edges.iter().all(|e| (0..5).all(|k| (inner - 0.05..=outer + 0.05).contains(&off(f, e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 4.0)))))
        })
    })
}

/// A thread drawn at its full diameter in its own tapped hole: the two share the rings of
/// material the thread cuts, and nothing else. `own`: the parts whose threads they may be, for
/// those of no size in the tables (`thread(d: 16, pitch: 1.5)`).
pub(crate) fn only_threads(common: &Body, own: [&crate::PartModel; 2]) -> bool {
    let walls: Vec<(Frame, f64)> = common
        .faces
        .iter()
        .enumerate()
        .filter_map(|(f, _)| match common.surface_of(FaceId(f as u32)) {
            Surface::Cylinder { frame, radius } => Some((*frame, *radius)),
            _ => None,
        })
        .collect();
    let off = |f: &Frame, p: Vec3| ((p - f.origin) - f.z * (p - f.origin).dot(f.z)).length();
    // The holes tapped by a name that says the pitch too: `M12x1.5 tap`, a BSP thread, a hose
    // fitting's port.
    let named: Vec<(f64, f64, f64)> = own
        .iter()
        .flat_map(|p| &p.features)
        .filter_map(|f| {
            let spec = f.summary.strip_prefix("hole d")?.split_once(" (")?.1.split(')').next()?;
            if let Some(size) = spec.strip_suffix(" tap").or_else(|| spec.strip_suffix(" tap, printed")) {
                return catalog::thread(size).map(|t| (t.d, t.tap, t.pitch));
            }
            let words: Vec<String> = spec.split_whitespace().next_back().into_iter().map(String::from).collect();
            let kind = if spec.starts_with("Pipe thread") { "bsp thread" } else if spec.starts_with("Push-in tube fitting") { "push fitting" } else { return None };
            let it = catalog::find(&words.into_iter().chain(kind.split(' ').map(String::from)).collect::<Vec<_>>(), &[]).ok()?;
            Some((it.value("d")?, it.value("tap_d")?, it.value("pitch").unwrap_or(1.3)))
        })
        .collect();
    // Pairs of walls round one axis, the inner the hole tapped for the outer.
    let rings: Vec<(Frame, f64, f64)> = walls
        .iter()
        .filter_map(|(f, r)| {
            let same = |d: f64| (d - 2.0 * r).abs() < 0.02;
            let known = catalog::thread(&format!("M{}", trim(2.0 * r))).filter(|t| same(t.d)).map(|t| (t.tap, t.pitch));
            let drawn = own.iter().flat_map(|p| &p.threads).filter(|t| !t.internal && !t.real && same(t.d)).map(|t| (t.d - t.pitch, t.pitch));
            // (A hole is as wide as its drill, or as a cut thread's crests: a little less.)
            let taps: Vec<(f64, f64)> = known.into_iter().chain(drawn).chain(named.iter().filter(|t| same(t.0)).map(|t| (t.1, t.2))).collect();
            let fits = |q: f64| taps.iter().any(|(tap, p)| (-0.16 - 0.1 * p..0.16).contains(&(2.0 * q - tap)));
            walls.iter().find(|(g, q)| fits(*q) && g.z.dot(f.z).abs() > 0.9999 && off(f, g.origin) < 0.02).map(|(_, q)| (*f, *q, *r))
        })
        .collect();
    !rings.is_empty()
        && common.edges.iter().all(|e| {
            (0..5).all(|k| {
                let p = e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 4.0);
                rings.iter().any(|(f, a, z)| (a - 0.02..=z + 0.02).contains(&off(f, p)))
            })
        })
}
