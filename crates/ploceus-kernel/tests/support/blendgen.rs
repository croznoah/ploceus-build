//! Fuzz families for blends and shells, beyond boolean pairs: each case is a base body built
//! from meaningful combinations (a tab cut by a hole, blocks meeting flush, a box with a
//! spigot) and one operation on it whose answer is constrained.
//!
//! - `fillet` (feasibility): one edge set of a simple body whose available material is known
//!   in closed form (`limit`), blended at a size from well inside it to past it. Inside the
//!   limit a refusal is a kernel limit; past it, a built result must still be valid.
//! - `junction`: every sharp edge at one vertex where 3, 4 or 5 edges meet (flush blocks and
//!   bosses on a grid make the higher degrees), blended together.
//! - `seqblend`: filleting filleted geometry: vertical edges, then the top outline (which now
//!   runs over the first rounds), or the other way round, at sizes either side of the first.
//! - `interrupted`: an outline cut by a hole, a notch, a pocket or a boss, blended all round
//!   (the case behind E0904: a round whose edge stops short).
//! - `shell`: thin, curved, lofted and spigot bodies hollowed out, against closed forms where
//!   there is one.
//!
//! As in `fuzzgen`, a case is made from (family, seed, index) alone. A built result must be a
//! valid closed solid with a watertight mesh agreeing with its volume, take material from
//! outside edges and add it at inside ones, and match its closed form; a refusal in plain
//! words is counted, never a failure; a kernel-bug message or a panic is a failure. The
//! relations (`metamorph`) add: the same edges in another order, the base moved rigidly, one
//! thread against several, and caches cold against warm.

#![allow(dead_code)]

use super::fuzzgen::*;
use super::metamorph::*;
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::*;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendFamily {
    Fillet = 11,
    Junction = 12,
    SeqBlend = 13,
    Interrupted = 14,
    Shell = 15,
}

impl BlendFamily {
    pub const ALL: [BlendFamily; 5] = [BlendFamily::Fillet, BlendFamily::Junction, BlendFamily::SeqBlend, BlendFamily::Interrupted, BlendFamily::Shell];
    pub fn name(self) -> &'static str {
        match self {
            BlendFamily::Fillet => "fillet",
            BlendFamily::Junction => "junction",
            BlendFamily::SeqBlend => "seqblend",
            BlendFamily::Interrupted => "interrupted",
            BlendFamily::Shell => "shell",
        }
    }
    pub fn parse(s: &str) -> Option<BlendFamily> {
        BlendFamily::ALL.into_iter().find(|f| f.name() == s)
    }
    fn rng(self, seed: u64, index: u64) -> Rng {
        let mut z = seed ^ (self as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ index.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        Rng(z | 1)
    }
}

/// The operation a case checks.
#[derive(Clone, Debug)]
pub enum Op {
    Blend { edges: Vec<EdgeId>, kind: BlendKind, size: f64 },
    Shell { thickness: f64, open: Vec<FaceId> },
}

pub struct BlendCase {
    pub family: BlendFamily,
    pub seed: u64,
    pub index: u64,
    pub base: Body,
    pub op: Op,
    pub what: String,
    /// Feasibility: the size the body has material for (fillet family), and the bucket of
    /// size / limit the case is in.
    pub limit: Option<f64>,
    /// The result's volume in closed form, where there is one.
    pub exact: Option<f64>,
    /// A label for tallies: junction degree, the interrupting feature, the shell's body.
    pub class: String,
}

/// A refusal of a blend or shell that is the kernel failing, not the request being impossible.
pub fn kernel_failure(m: &str) -> bool {
    m.contains("kernel bug") || m.contains("invalid body") || m.contains("could not rebuild")
}

fn plain(m: &str) -> bool {
    !kernel_failure(m)
}

// ---------------------------------------------------------------------------------------
// Picking edges and faces by geometry

fn block(at: Vec3, w: f64, d: f64, h: f64, name: &str) -> Option<Body> {
    Shape::Block { at, w, d, h }.body(name)
}

fn cyl(at: Vec3, r: f64, h: f64, name: &str) -> Option<Body> {
    Shape::Cyl { at, r, h }.body(name)
}

pub fn sharp_edges(b: &Body) -> Vec<EdgeId> {
    (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).len() == 2 && !edge_is_smooth(b, e)).collect()
}

fn ends(b: &Body, e: EdgeId) -> (Vec3, Vec3) {
    let ed = &b.edges[e.ix()];
    (ed.curve.eval(ed.t0), ed.curve.eval(ed.t1))
}

/// A planar face's outward normal.
fn plane_normal(b: &Body, f: FaceId) -> Option<Vec3> {
    match b.surface_of(f) {
        ploceus_geom::Surface::Plane { frame } => Some(if b.faces[f.ix()].sense { frame.z } else { -frame.z }),
        _ => None,
    }
}

/// The planar face facing +z (or -z with `up` false) that lies highest (lowest), with the
/// largest area among those at that height.
pub fn cap_face(b: &Body, up: bool) -> Option<FaceId> {
    let s = if up { 1.0 } else { -1.0 };
    (0..b.faces.len() as u32)
        .map(FaceId)
        .filter(|&f| plane_normal(b, f).is_some_and(|n| n.z * s > 1.0 - 1e-9))
        .map(|f| {
            let (a, c) = face_area_centroid(b, f);
            (f, c.z * s, a)
        })
        .max_by(|x, y| (x.1, x.2).partial_cmp(&(y.1, y.2)).unwrap())
        .map(|x| x.0)
}

/// The sharp edges bounding face `f`.
pub fn face_edges(b: &Body, f: FaceId) -> Vec<EdgeId> {
    sharp_edges(b).into_iter().filter(|&e| b.edge_faces(e).contains(&f)).collect()
}

/// Straight sharp edges running along z.
pub fn vertical_edges(b: &Body) -> Vec<EdgeId> {
    sharp_edges(b)
        .into_iter()
        .filter(|&e| {
            let (p, q) = ends(b, e);
            (p.x - q.x).abs() < 1e-9 && (p.y - q.y).abs() < 1e-9 && (p.z - q.z).abs() > 1e-6
        })
        .collect()
}

/// The sharp edges at each vertex, by vertex.
fn edges_at_vertices(b: &Body) -> Vec<Vec<EdgeId>> {
    let mut at = vec![Vec::new(); b.vertices.len()];
    for e in sharp_edges(b) {
        let ed = &b.edges[e.ix()];
        at[ed.start.ix()].push(e);
        if ed.end != ed.start {
            at[ed.end.ix()].push(e);
        }
    }
    at
}

/// The number of edges (sharp or not) at vertex `v`.
fn degree(b: &Body, v: usize) -> usize {
    b.edges.iter().map(|e| (e.start.ix() == v) as usize + (e.end.ix() == v && e.end != e.start) as usize).sum()
}

fn union(a: Option<Body>, b: Option<Body>) -> Option<Body> {
    boolean(&a?, &b?, BoolOp::Union).ok()
}

fn cut(a: Option<Body>, b: Option<Body>) -> Option<Body> {
    boolean(&a?, &b?, BoolOp::Subtract).ok()
}

/// Bucket of size / limit for the feasibility tally.
pub fn bucket(ratio: f64) -> &'static str {
    if ratio < 0.85 {
        "<0.85"
    } else if ratio < 0.99 {
        "0.85-0.99"
    } else if ratio <= 1.01 {
        "=1"
    } else if ratio <= 1.2 {
        "1.01-1.2"
    } else {
        ">1.2"
    }
}

// ---------------------------------------------------------------------------------------
// Cases

pub fn make_blend_case(family: BlendFamily, seed: u64, index: u64) -> Option<BlendCase> {
    let mut g = family.rng(seed, index);
    let kind = if g.int(0, 2) == 0 { BlendKind::Chamfer } else { BlendKind::Fillet };
    let mk = |base: Body, op: Op, what: String, limit: Option<f64>, exact: Option<f64>, class: String| Some(BlendCase { family, seed, index, base, op, what, limit, exact, class });
    match family {
        BlendFamily::Fillet => {
            let ratio = g.pick(&[0.3, 0.6, 0.9, 0.97, 1.0, 1.03, 1.3, 2.0]);
            let (w, d, h) = (g.int(2, 8) as f64 * 2.5, g.int(2, 8) as f64 * 2.5, g.int(1, 6) as f64 * 2.5);
            let (base, edges, limit, how) = match g.int(0, 4) {
                0 => {
                    let b = block(v3(0.0, 0.0, 0.0), w, d, h, "base")?;
                    let top = cap_face(&b, true)?;
                    let lim = h.min(w / 2.0).min(d / 2.0);
                    (b.clone(), face_edges(&b, top), lim, format!("block {w} x {d} x {h}, top outline"))
                }
                1 => {
                    let b = block(v3(0.0, 0.0, 0.0), w, d, h, "base")?;
                    let e = *vertical_edges(&b).first()?;
                    (b, vec![e], w.min(d), format!("block {w} x {d} x {h}, one vertical edge"))
                }
                2 => {
                    let r = w / 2.0;
                    let b = cyl(v3(0.0, 0.0, 0.0), r, h, "base")?;
                    let top = cap_face(&b, true)?;
                    (b.clone(), face_edges(&b, top), r.min(h), format!("cylinder r {r} h {h}, top edge"))
                }
                3 => {
                    // A plate with a through hole: the hole's top rim, the material is the plate's
                    // thickness and the wall to the nearest side.
                    let (w, d) = (w.max(15.0), d.max(15.0));
                    let hr = g.pick(&[2.0, 3.0, 4.0]);
                    let off = g.real(-1.0, 1.0) * (w / 2.0 - hr - 2.0).max(0.0);
                    let b = cut(block(v3(0.0, 0.0, 0.0), w, d, h, "base"), cyl(v3(off, 0.0, -1.0), hr, h + 2.0, "hole"))?;
                    let top = cap_face(&b, true)?;
                    let rim: Vec<EdgeId> = face_edges(&b, top).into_iter().filter(|&e| {
                        let (p, _) = ends(&b, e);
                        ((p.x - off).powi(2) + p.y.powi(2)).sqrt() < hr + 1e-6
                    }).collect();
                    let wall = (w / 2.0 - off.abs() - hr).min(d / 2.0 - hr);
                    (b, rim, h.min(wall), format!("plate {w} x {d} x {h} with hole r {hr} at x {off:.3}, hole rim"))
                }
                _ => {
                    // An L bracket's inside corner (adds material): limited by the legs.
                    let (leg, t) = (g.int(2, 6) as f64 * 2.5, g.pick(&[2.5, 5.0]));
                    let b = union(block(v3(0.0, 0.0, 0.0), w.max(10.0), d, t, "foot"), block(v3(-w.max(10.0) / 2.0 + t / 2.0, 0.0, 0.0), t, d, leg + t, "leg"))?;
                    let inside: Vec<EdgeId> = sharp_edges(&b).into_iter().filter(|&e| !edge_is_sharp_outside(&b, e)).collect();
                    let lim = leg.min(w.max(10.0) - t);
                    (b, inside, lim, format!("L bracket foot {} x {d} x {t}, leg {leg}, inside corner", w.max(10.0)))
                }
            };
            if edges.is_empty() {
                return None;
            }
            let size = (ratio * limit * 1000.0).round() / 1000.0;
            let what = format!("{how}: {kind:?} {size} (limit {limit}, ratio {ratio})");
            mk(base, Op::Blend { edges, kind, size }, what, Some(limit), None, bucket(ratio).into())
        }
        BlendFamily::Junction => {
            // Two or three blocks or bosses on a 2.5 mm grid, often flush: vertices where 3, 4
            // or 5 edges meet.
            let mut body = block(v3(0.0, 0.0, 0.0), g.int(2, 6) as f64 * 5.0, g.int(2, 6) as f64 * 5.0, g.int(1, 3) as f64 * 5.0, "a")?;
            let mut parts = vec!["block".to_string()];
            for k in 0..g.int(1, 2) {
                let at = v3(g.int(-3, 3) as f64 * 2.5, g.int(-3, 3) as f64 * 2.5, g.int(0, 2) as f64 * 5.0);
                let (s, p) = if g.int(0, 3) == 0 {
                    (cyl(at, g.pick(&[2.5, 5.0]), g.int(1, 3) as f64 * 5.0, &format!("p{k}")), format!("boss at {at:?}"))
                } else {
                    let (w, d, h) = (g.int(1, 4) as f64 * 5.0, g.int(1, 4) as f64 * 5.0, g.int(1, 3) as f64 * 5.0);
                    (block(at, w, d, h, &format!("p{k}")), format!("block {w}x{d}x{h} at {at:?}"))
                };
                let op = if g.int(0, 3) == 0 { BoolOp::Subtract } else { BoolOp::Union };
                body = boolean(&body, &s?, op).ok()?;
                parts.push(format!("{op:?} {p}"));
            }
            let at = edges_at_vertices(&body);
            // Prefer the highest degree, then the vertex the case's random number lands on.
            let pick = g.next();
            let mut vs: Vec<usize> = (0..at.len()).filter(|&v| at[v].len() >= 3).collect();
            if vs.is_empty() {
                return None;
            }
            vs.sort_by_key(|&v| std::cmp::Reverse(degree(&body, v).min(5)));
            let top = degree(&body, vs[0]).min(5);
            let same: Vec<usize> = vs.iter().copied().filter(|&v| degree(&body, v).min(5) == top).collect();
            let v = same[(pick % same.len() as u64) as usize];
            let edges = at[v].clone();
            let size = g.pick(&[0.5, 1.0, 1.5, 2.5]);
            let mixed = edges.iter().any(|&e| edge_is_sharp_outside(&body, e)) && edges.iter().any(|&e| !edge_is_sharp_outside(&body, e));
            let class = format!("degree {}{}", degree(&body, v), if mixed { " mixed" } else { "" });
            let what = format!("{}: {kind:?} {size} on the {} sharp edges at {:?} ({class})", parts.join(", "), edges.len(), body.vertices[v].point);
            mk(body, Op::Blend { edges, kind, size }, what, None, None, class)
        }
        BlendFamily::SeqBlend => {
            let (w, d, h) = (g.int(3, 8) as f64 * 2.5, g.int(3, 8) as f64 * 2.5, g.int(2, 6) as f64 * 2.5);
            let base = if g.coin() {
                block(v3(0.0, 0.0, 0.0), w, d, h, "base")?
            } else {
                // A boss on the block: the second blend's outline meets it too.
                union(block(v3(0.0, 0.0, 0.0), w, d, h, "base"), cyl(v3(g.int(-1, 1) as f64 * 2.5, 0.0, h), g.pick(&[2.5, 4.0]), 5.0, "boss"))?
            };
            let r1 = g.pick(&[1.0, 2.0, 3.0]);
            let r2 = r1 * g.pick(&[0.5, 0.99, 1.0, 1.01, 1.5]);
            let verticals_first = g.int(0, 2) != 0;
            let first: Vec<EdgeId> = if verticals_first { vertical_edges(&base) } else { face_edges(&base, cap_face(&base, true)?) };
            if first.is_empty() {
                return None;
            }
            let k1 = if g.int(0, 3) == 0 { BlendKind::Chamfer } else { BlendKind::Fillet };
            let once = blend(&base, &first, k1, r1, "r1").ok()?;
            let second = if verticals_first {
                face_edges(&once, cap_face(&once, true)?)
            } else {
                vertical_edges(&once)
            };
            if second.is_empty() {
                return None;
            }
            let r2 = (r2 * 1000.0).round() / 1000.0;
            let class = format!("{} then {}", if verticals_first { "verticals" } else { "top" }, if verticals_first { "top" } else { "verticals" });
            let what = format!("block {w} x {d} x {h}: {k1:?} {r1} on the {class}, then {kind:?} {r2}");
            mk(once, Op::Blend { edges: second, kind, size: r2 }, what, None, None, class)
        }
        BlendFamily::Interrupted => {
            // A tab whose top outline is broken by a feature crossing one side.
            let (w, d, h) = (g.int(4, 8) as f64 * 2.5, g.int(3, 6) as f64 * 2.5, g.pick(&[2.5, 4.0, 5.0]));
            let tab = block(v3(0.0, 0.0, 0.0), w, d, h, "tab");
            let x = g.real(-0.3, 0.3) * w;
            // How far into the tab the feature reaches past the +y side (negative: it stops short).
            let into = g.pick(&[-0.4, 0.0, 0.3, 1.0, 2.0]);
            let feat = g.int(0, 3);
            let (base, how) = match feat {
                0 => {
                    let r = g.pick(&[1.5, 2.5, 3.0]);
                    (cut(tab, cyl(v3(x, d / 2.0 + r - into, -1.0), r, h + 2.0, "hole")), format!("hole r {r}"))
                }
                1 => {
                    let nw = g.pick(&[3.0, 5.0]);
                    (cut(tab, block(v3(x, d / 2.0 + 2.5 - into, -1.0), nw, 5.0, h + 2.0, "notch")), format!("notch {nw} wide"))
                }
                2 => {
                    let pw = g.pick(&[4.0, 6.0]);
                    let depth = h * g.pick(&[0.5, 1.0]) ;
                    (cut(tab, block(v3(x, d / 2.0 + 2.5 - into, h - depth), pw, 5.0, depth + 1.0, "pocket")), format!("pocket {pw} wide {depth} deep"))
                }
                _ => {
                    let r = g.pick(&[2.0, 3.0]);
                    let bh = g.pick(&[h, 2.5, 5.0]);
                    (union(tab, cyl(v3(x, d / 2.0 + r - into, 0.0), r, bh, "boss")), format!("boss r {r} h {bh}"))
                }
            };
            let base = base?;
            let top = cap_face(&base, true)?;
            let edges = face_edges(&base, top);
            if edges.is_empty() {
                return None;
            }
            let size = g.pick(&[0.3, 0.6, 1.0, 1.5]);
            let class = how.split_whitespace().next().unwrap_or("").to_string();
            let what = format!("tab {w} x {d} x {h} with a {how} crossing its +y side at x {x:.3} ({into} mm in): {kind:?} {size} round the top");
            mk(base, Op::Blend { edges, kind, size }, what, None, None, class)
        }
        BlendFamily::Shell => {
            let ratio = g.pick(&[0.1, 0.3, 0.6, 0.9, 0.98, 1.02]);
            let open_top = g.int(0, 3) != 0;
            let (w, d, h) = (g.int(2, 8) as f64 * 5.0, g.int(2, 8) as f64 * 5.0, g.int(2, 6) as f64 * 5.0);
            let (body, lim, class, exact): (Body, f64, &str, Box<dyn Fn(f64) -> Option<f64>>) = match g.int(0, 5) {
                0 => (block(v3(0.0, 0.0, 0.0), w, d, h, "body")?, w.min(d) / 2.0, "box", Box::new(move |t| Some(if open_top { w * d * h - (w - 2.0 * t) * (d - 2.0 * t) * (h - t) } else { w * d * h - (w - 2.0 * t) * (d - 2.0 * t) * (h - 2.0 * t) }))),
                1 => {
                    let r = w / 2.0;
                    (cyl(v3(0.0, 0.0, 0.0), r, h, "body")?, r, "cylinder", Box::new(move |t| Some(if open_top { PI * r * r * h - PI * (r - t).powi(2) * (h - t) } else { PI * r * r * h - PI * (r - t).powi(2) * (h - 2.0 * t) })))
                }
                2 => (Shape::Rounded { at: v3(0.0, 0.0, 0.0), w: w.max(10.0), d: d.max(10.0), h, r: 2.5 }.body("body")?, w.min(d).max(10.0) / 2.0, "rounded box", Box::new(|_| None)),
                3 => {
                    let r = w / 2.0;
                    (Shape::Ball { at: v3(0.0, 0.0, 0.0), r }.body("body")?, r, "ball", Box::new(move |t| Some(4.0 / 3.0 * PI * (r.powi(3) - (r - t).powi(3)))))
                }
                4 => {
                    let l = Shape::Loft { at: v3(0.0, 0.0, 0.0), h, outlines: [(0, w, d), (2, w.min(d) * 0.6, 0.0), (0, 0.0, 0.0)], n: 2, smooth: false };
                    (l.body("body")?, w.min(d) * 0.3, "loft", Box::new(|_| None))
                }
                _ => {
                    // A box with a spigot on top: the shell runs up into it.
                    let sr = g.pick(&[2.5, 4.0, 5.0]);
                    let b = union(block(v3(0.0, 0.0, 0.0), w.max(15.0), d.max(15.0), h, "body"), cyl(v3(0.0, 0.0, h), sr, 5.0, "spigot"))?;
                    (b, sr, "spigot", Box::new(|_| None))
                }
            };
            // A closed shell has walls top and bottom too; an open one has a floor.
            let lim = if class == "ball" { lim } else if open_top { lim.min(h) } else { lim.min(h / 2.0) };
            let t = ((ratio * lim) * 1000.0).round() / 1000.0;
            if t <= 0.05 {
                return None;
            }
            // The ball has no flat top: it is shelled closed.
            let open: Vec<FaceId> = if open_top && class != "ball" { cap_face(&body, true).into_iter().collect() } else { vec![] };
            let exact = if class == "ball" || open.len() == usize::from(open_top) { exact(t) } else { None };
            let what = format!("{class} {w} x {d} x {h}, shell {t} (limit {lim}, ratio {ratio}), {}", if open.is_empty() { "closed" } else { "open top" });
            mk(body, Op::Shell { thickness: t, open }, what, Some(lim), exact, format!("{class} {}", bucket(ratio)))
        }
    }
}

/// Runs the case's operation on `base` (the case's own base, or a variant of it).
pub fn run_op(base: &Body, op: &Op) -> Res {
    match op {
        Op::Blend { edges, kind, size } => res_of(|| blend(base, edges, *kind, *size, "r"), plain),
        // A shell whose walls fill the body is refused as "the result is empty": a refusal
        // (without a fix line: the evaluator gives E0546 with one), not a wrong result.
        Op::Shell { thickness, open } => match res_of(|| shell(base, *thickness, open, "walls"), plain) {
            Res::Empty => Res::Refused("the result is empty".into()),
            r => r,
        },
    }
}

/// The case's checks on a built result: material goes the right way, the closed form holds.
fn check_result(c: &BlendCase, r: &Res) -> Result<(), String> {
    let Res::Solid { vol, .. } = r else { return Ok(()) };
    let v0 = mass_props(&c.base).volume;
    match &c.op {
        Op::Blend { edges, .. } => {
            let outside: Vec<bool> = edges.iter().map(|&e| edge_is_sharp_outside(&c.base, e)).collect();
            if outside.iter().all(|&o| o) && *vol >= v0 || outside.iter().all(|&o| !o) && *vol <= v0 {
                return Err(format!("volume {v0:.6} -> {vol:.6} goes the wrong way"));
            }
        }
        Op::Shell { thickness, .. } => {
            // Past the limit the body is thinner than two walls (one for an open top), which
            // the kernel documents as coming out solid, unchanged ("parts thinner than two
            // walls have no inside"). Unchanged is right there; anything else past it is not.
            let thin = c.limit.is_some_and(|l| *thickness > l + 1e-9);
            if thin && (*vol - v0).abs() <= 1e-9 * v0 {
                return Ok(());
            }
            if *vol <= 0.0 || *vol >= v0 {
                return Err(format!("shell volume {vol:.6} outside (0, {v0:.6})"));
            }
        }
    }
    if let Some(want) = c.exact
        && (want - vol).abs() > 1e-6 * want.abs() + 1e-6
    {
        return Err(format!("volume {vol:.9}, closed form {want:.9}"));
    }
    Ok(())
}

/// A case's outcome and its metamorphic findings.
pub struct BlendOutcome {
    pub outcome: Outcome,
    pub findings: Vec<Finding>,
}

/// Checks case `c`; then each of `relations` that applies to blends (order, rigid, threads,
/// cache).
pub fn check_blend_case(c: &BlendCase, relations: &[Relation]) -> BlendOutcome {
    let base = run_op(&c.base, &c.op);
    let outcome = match &base {
        Res::Failed(m) => Outcome::Failed(m.clone()),
        Res::Refused(m) => Outcome::Refused(m.clone()),
        Res::Empty => Outcome::Failed("the result is empty".into()),
        r => match check_result(c, r) {
            Ok(()) => Outcome::Ok,
            Err(e) => Outcome::Failed(e),
        },
    };
    let opname = match &c.op {
        Op::Blend { kind: BlendKind::Fillet, .. } => "fillet",
        Op::Blend { .. } => "chamfer",
        Op::Shell { .. } => "shell",
    };
    let mut findings = Vec::new();
    for &rel in relations {
        match rel {
            Relation::EdgeOrder => {
                let Op::Blend { edges, kind, size } = &c.op else { continue };
                if edges.len() < 2 {
                    continue;
                }
                // Reversed, and started from the middle (a closed chain from another edge).
                let mut rev = edges.clone();
                rev.reverse();
                let mut rot = edges.clone();
                rot.rotate_left(edges.len() / 2);
                for (name, es) in [("reversed", rev), ("rotated", rot)] {
                    let v = run_op(&c.base, &Op::Blend { edges: es, kind: *kind, size: *size });
                    findings.extend(compare(rel, &format!("{opname} {name}"), &base, &v, Tol::round_off()));
                }
            }
            Relation::Rigid => {
                let (fr, _) = rigid_frame(c.index);
                let v = run_op(&c.base.placed(&fr), &c.op);
                findings.extend(compare(rel, opname, &base, &v, Tol { rel: 1e-7, k: 1.0, frame: Some(fr) }));
            }
            Relation::Threads => {
                let v = ploceus_kernel::par::with_threads(1, || run_op(&c.base, &c.op));
                findings.extend(compare(rel, &format!("{opname} 1 vs N"), &base, &v, Tol::exact()));
            }
            Relation::Cache => {
                let cold = ploceus_kernel::pair_cache::cold(|| run_op(&c.base, &c.op));
                findings.extend(compare(rel, &format!("{opname} first vs cold"), &base, &cold, Tol::exact()));
            }
            Relation::Nurbs => {
                // One edge, as `random_blends` does: the general rolling-ball blend on the
                // spline form must agree with the exact one.
                let Op::Blend { edges, .. } = &c.op else { continue };
                if edges.len() != 1 {
                    continue;
                }
                let sb = as_splines(&c.base, c.index % 2 == 0);
                let v = run_op(&sb, &c.op);
                findings.extend(compare(rel, opname, &base, &v, Tol { rel: 1e-6, k: 1.0, frame: None }));
            }
            _ => {}
        }
    }
    BlendOutcome { outcome, findings }
}

/// Chain shrinking: for a blend case that fails, the smallest set of its edges (dropped one at a
/// time while the failure stays) that still fails, with the failure. None when the case does
/// not fail or is not a blend of several edges.
pub fn shrink(c: &BlendCase) -> Option<(Vec<EdgeId>, String)> {
    let Op::Blend { edges, kind, size } = &c.op else { return None };
    let fails = |es: &[EdgeId]| match run_op(&c.base, &Op::Blend { edges: es.to_vec(), kind: *kind, size: *size }) {
        Res::Failed(m) => Some(m),
        _ => None,
    };
    let mut why = fails(edges)?;
    let mut keep = edges.clone();
    let mut i = 0;
    while keep.len() > 1 && i < keep.len() {
        let mut fewer = keep.clone();
        fewer.remove(i);
        match fails(&fewer) {
            Some(m) => {
                keep = fewer;
                why = m;
            }
            None => i += 1,
        }
    }
    Some((keep, why))
}
