//! Airflow: enclosures and their vents found from the geometry, fans from `fan` lines, and
//! the ploceus-sim network model of rooms, openings and fans: the flow through each enclosure and how far its air warms.
//!
//! Finding the vents: the made parts are voxelised and closed (dilated, then eroded) by
//! `CLOSE` mm. Air the closed solid seals in is an enclosure's inside; the cells the closing
//! filled that touch both that inside and the room are its openings, each measured across
//! (its cells seen along the axis it runs through) and at its height (for the chimney effect).
//! Openings wider than twice `CLOSE` are not closed, so a box with an open top is open, not
//! an enclosure; but when a heat source or fan is then in no enclosure, a second pass closes
//! openings up to twice `WIDE` in flat walls (lids, floors, sides) and takes them as vents.
//! Spaces joined by openings between them (bays through an inner wall, a channel, a duct) are
//! one network, an air node per space. `airflow(box, cfd: true)` adds a coarse potential-flow
//! field of the air inside (ploceus-sim `airflow_cfd`): flow per opening and dead air.

use super::{Answer, Climate, Cx, Res, named, pt, r1};
use ploceus_geom::{Vec3, v3};
use ploceus_lang::units::{Dim, trim};
use ploceus_sim::airflow::{self, BranchKind, Network};
use ploceus_sim::regions::Regions;
use ploceus_sim::thermal::Stream;
use std::collections::{BTreeMap, HashMap};

/// Openings up to twice this across (mm) count as vents.
const CLOSE: f64 = 8.0;
/// Uncovered openings up to twice this across (mm) are taken as vents when a heat source or fan
/// is in no enclosure at `CLOSE` (a box with an open top or a big cut-out).
const WIDE: f64 = 24.0;
/// Cells in the first vent-finding grid, at most.
const FIRST_CELLS: f64 = 1.5e6;
/// And in the finest: about a gigabyte.
const MOST_CELLS: f64 = 6e7;
/// No finer than this (mm): a gap narrower than it, between a lid and its box, counts as shut.
const FINEST: f64 = 0.25;
/// The openings are found on finer grids until their area changes by less than this share of it.
const SETTLED: f64 = 0.04;

#[derive(Clone, Debug)]
pub(crate) struct Vent {
    /// Open area (mm²), middle, the axis it runs through (0 x, 1 y, 2 z), the part whose wall it
    /// is in, and the face it is cut through.
    pub area: f64,
    pub at: Vec3,
    pub axis: usize,
    pub part: usize,
    pub face: Option<String>,
    /// A fan in it: size (mm), blowing in.
    pub fan: Option<(f64, bool, String)>,
    /// The inside air cells it opens onto (for the CFD), and whether it is an uncovered opening
    /// over 16 mm (found by the wide pass).
    pub cells: Vec<usize>,
    pub wide: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Enclosure {
    /// The part whose walls hold it.
    pub part: usize,
    pub lo: Vec3,
    pub hi: Vec3,
    pub volume: f64,
    pub vents: Vec<Vent>,
    pub fans: usize,
    pub heat_w: f64,
    /// Its air temperature (°C) and the air flowing through (m³/h), when solved.
    pub air_c: Option<f64>,
    pub flow_m3h: f64,
    /// Heat lost through its walls (W) and their conductance (W/K) from air inside to room.
    pub wall_w: f64,
    pub wall_ua: f64,
    pub lines: Vec<String>,
    /// Its air cells in the run's grid (for the CFD), and the other spaces it opens into.
    pub cells: Vec<usize>,
    pub joined: Vec<usize>,
}

pub(crate) struct AirRun {
    pub enclosures: Vec<Enclosure>,
    pub cell: f64,
    /// The vent-finding grid (cells per axis, corner) the enclosures' cells are in.
    pub n: [usize; 3],
    pub lo: Vec3,
    pub ambient_c: f64,
    pub notes: Vec<String>,
    /// What is to be said before anything of it is known: how what looks like a fan blows.
    pub unsaid: Option<String>,
    /// By what share of them the openings' areas may be off, for the grid they were found on.
    pub off: f64,
}

/// The enclosures and vents of the made parts (no heat or fans yet), kept between builds by
/// the meshes they were found from.
#[derive(Clone)]
pub(crate) struct Geometry {
    enclosures: Vec<(usize, Vec3, Vec3, f64, Vec<Vent>)>,
    cell: f64,
    /// Openings between two inside spaces (indices into `enclosures`): a duct or channel, a
    /// wall with a hole between two bays.
    inner: Vec<(usize, usize, Vent)>,
    /// The voxel grid (cells per axis, corner) and each enclosure's air cells (for the CFD).
    n: [usize; 3],
    lo: Vec3,
    cells: Vec<Vec<usize>>,
    /// By what share of it the openings' area changed from the grid before.
    off: f64,
}

impl Geometry {
    /// By what share the openings of any one space differ from those another grid gave.
    fn changed(&self, before: &Geometry) -> f64 {
        let open = |g: &Geometry| -> Vec<f64> {
            let inner = |i: usize| g.inner.iter().filter(|x| x.0 == i || x.1 == i).map(|x| x.2.area).sum::<f64>();
            g.enclosures.iter().enumerate().map(|(i, e)| e.4.iter().map(|v| v.area).sum::<f64>() + inner(i)).collect()
        };
        let (now, then) = (open(self), open(before));
        if now.len() != then.len() {
            return 1.0;
        }
        now.iter().zip(&then).map(|(a, b)| if a == b { 0.0 } else { (a - b).abs() / a.max(*b) }).fold(0.0, f64::max)
    }
}

struct Grid {
    n: [usize; 3],
    lo: Vec3,
    cell: f64,
}

impl Grid {
    fn idx(&self, i: usize, j: usize, k: usize) -> usize {
        (k * self.n[1] + j) * self.n[0] + i
    }
    fn ijk(&self, c: usize) -> [usize; 3] {
        [c % self.n[0], (c / self.n[0]) % self.n[1], c / (self.n[0] * self.n[1])]
    }
    fn centre(&self, c: usize) -> Vec3 {
        let [i, j, k] = self.ijk(c);
        self.lo + v3(i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5) * self.cell
    }
    fn len(&self) -> usize {
        self.n[0] * self.n[1] * self.n[2]
    }
    fn neighbours(&self, c: usize) -> [Option<(usize, usize)>; 6] {
        let [i, j, k] = self.ijk(c);
        let [nx, ny, nz] = self.n;
        [
            (i > 0).then(|| (c - 1, 0)),
            (i + 1 < nx).then(|| (c + 1, 0)),
            (j > 0).then(|| (c - nx, 1)),
            (j + 1 < ny).then(|| (c + nx, 1)),
            (k > 0).then(|| (c - nx * ny, 2)),
            (k + 1 < nz).then(|| (c + nx * ny, 2)),
        ]
    }
}

/// The wide pass: close big openings in walls only. A 3D closing that wide would fill the
/// inside of any box under 2 x `WIDE` too, so each slice across x, y and z that is mostly solid
/// (a lid, a floor, a side wall: at least 40% of the solid's outline seen along that axis) is
/// closed in its own plane by `r` cells, which fills the holes in it and nothing behind it.
fn close_walls(g: &Grid, solid: &[bool], r: usize) -> Vec<bool> {
    let mut out = vec![false; g.len()];
    for axis in 0..3 {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let at = |s: usize, ia: usize, jb: usize| {
            let mut q = [0usize; 3];
            q[axis] = s;
            q[a] = ia;
            q[b] = jb;
            g.idx(q[0], q[1], q[2])
        };
        // The solid's outline seen along the axis.
        let mut outline = 0usize;
        for jb in 0..g.n[b] {
            for ia in 0..g.n[a] {
                if (0..g.n[axis]).any(|s| solid[at(s, ia, jb)]) {
                    outline += 1;
                }
            }
        }
        let sg = Grid { n: { let mut n = [1usize; 3]; n[0] = g.n[a]; n[1] = g.n[b]; n }, lo: g.lo, cell: g.cell };
        let all: Vec<usize> = (0..g.n[axis]).collect();
        let closed = ploceus_kernel::par::map(&all, |&s| {
            let slice: Vec<bool> = (0..g.n[b]).flat_map(|jb| (0..g.n[a]).map(move |ia| (ia, jb))).map(|(ia, jb)| solid[at(s, ia, jb)]).collect();
            let count = slice.iter().filter(|x| **x).count();
            ((count as f64) >= 0.4 * outline as f64 && count != 0).then(|| close_octagon(&sg, &slice, r))
        });
        for (s, closed) in closed.iter().enumerate().filter_map(|(s, c)| Some((s, c.as_ref()?))) {
            for jb in 0..g.n[b] {
                for ia in 0..g.n[a] {
                    if closed[jb * g.n[a] + ia] {
                        out[at(s, ia, jb)] = true;
                    }
                }
            }
        }
    }
    out
}

/// Close a flat (one cell thick) set in its plane with a near-round octagon of radius `r` cells:
/// a round hole up to `2r` across fills, a slot up to about `1.85r` (a square would reach `r√2`
/// along its diagonals and fill round holes 40% wider than asked). The octagon is a square of
/// half-width `0.414 k` grown by a diamond of `0.586 k`, with its corners within `r`.
fn close_octagon(g: &Grid, set: &[bool], r: usize) -> Vec<bool> {
    // Its corners (a + b, a) lie at 1.082 k from the centre: keep them within `r`, so no round
    // hole wider than 2r fills (a slot fills up to about 0.92 of that).
    let k = (r as f64 / 1.0824).round() as usize;
    let a = (0.414 * k as f64).round() as usize;
    let b = k - a.min(k);
    let nx = g.n[0];
    let diamond = |x: Vec<bool>, steps: usize, dilate: bool| -> Vec<bool> {
        let mut cur = x;
        let mut next = cur.clone();
        for _ in 0..steps {
            next.copy_from_slice(&cur);
            // Each cell with the ones beside it: whole rows moved over by one, and up and down.
            for (to, from) in next.chunks_exact_mut(nx).zip(cur.chunks_exact(nx)) {
                merge(&mut to[1..], &from[..nx - 1], dilate);
                merge(&mut to[..nx - 1], &from[1..], dilate);
            }
            merge(&mut next[nx..], &cur[..cur.len() - nx], dilate);
            let up = cur.len() - nx;
            merge(&mut next[..up], &cur[nx..], dilate);
            std::mem::swap(&mut cur, &mut next);
        }
        cur
    };
    let dilated = diamond(grow(g, set, a, true), b, true);
    grow(g, &diamond(dilated, b, false), a, false)
}

/// Add the cells of `from` to `to`, or (eroding) leave only those in both.
fn merge(to: &mut [bool], from: &[bool], dilate: bool) {
    if dilate {
        to.iter_mut().zip(from).for_each(|(x, y)| *x |= *y);
    } else {
        to.iter_mut().zip(from).for_each(|(x, y)| *x &= *y);
    }
}

/// Dilate (or erode) a voxel set by `r` cells with a cube, axis by axis.
fn grow(g: &Grid, set: &[bool], r: usize, dilate: bool) -> Vec<bool> {
    let mut cur = set.to_vec();
    let mut next = vec![false; set.len()];
    // Combine whole contiguous slabs instead of walking one strided column
    // at a time. A run of radius w and its copies shifted by at most w + 1
    // cover every cell of the enlarged run, including at a clipped boundary.
    let mut stride = 1;
    for n in g.n {
        let size = stride * n;
        let radius = r.min(n.saturating_sub(1));
        let mut w = 0;
        while w < radius {
            let step = (w + 1).min(radius - w);
            let shift = step * stride;
            for (src, dst) in cur.chunks_exact(size).zip(next.chunks_exact_mut(size)) {
                dst.copy_from_slice(src);
                merge(&mut dst[shift..], &src[..size - shift], dilate);
                merge(&mut dst[..size - shift], &src[shift..], dilate);
            }
            std::mem::swap(&mut cur, &mut next);
            w += step;
        }
        stride = size;
    }
    cur
}

/// `plugs`: boxes over openings a fan covers that are too wide for the closing (a 38 mm hole
/// for a 40 mm fan): their empty cells are closed like a vent's, so the space behind them is
/// still an enclosure, with that opening one vent. `stand_in`: reference parts that fill what they
/// stand in (a display in its window, a socket in its hole).
fn geometry(cx: &Cx, stand_in: &[usize], plugs: &[(Vec3, Vec3)], close: f64) -> Option<Geometry> {
    let made: Vec<usize> = (0..cx.ev.parts.len()).filter(|&i| !cx.ev.parts[i].given && cx.ev.parts[i].body.is_some()).collect();
    if made.is_empty() {
        return None;
    }
    let meshes: Vec<(usize, std::rc::Rc<ploceus_kernel::Mesh>)> = made.iter().filter_map(|&i| Some((i, cx.mesh(i)?))).collect();
    let fill: Vec<(usize, std::rc::Rc<ploceus_kernel::Mesh>)> = stand_in.iter().filter_map(|&i| Some((i, cx.mesh(i)?))).collect();
    // Holes a gland or a blind plug closes: where it sits, the way out, its radius.
    let shut: Vec<(Vec3, Vec3, f64)> = cx.model.hardware.iter().filter(|l| l.kind == "gland").filter_map(|l| Some((l, l.dims.iter().find(|d| d.0 == "diameter" || d.0 == "d")?.1))).flat_map(|(l, d)| l.placed.iter().map(move |(_, f)| (f.origin, f.z, 0.5 * d + 1.0))).collect();
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        meshes.len().hash(&mut h);
        for (i, m) in meshes.iter().chain(&fill) {
            i.hash(&mut h);
            for p in &m.positions {
                p.x.to_bits().hash(&mut h);
                p.y.to_bits().hash(&mut h);
                p.z.to_bits().hash(&mut h);
            }
            m.triangles.hash(&mut h);
        }
        for (l, u) in plugs {
            for x in [l.x, l.y, l.z, u.x, u.y, u.z] {
                x.to_bits().hash(&mut h);
            }
        }
        for (o, z, r) in &shut {
            for x in [o.x, o.y, o.z, z.x, z.y, z.z, *r] {
                x.to_bits().hash(&mut h);
            }
        }
        close.to_bits().hash(&mut h);
        h.finish()
    };
    static GEO: crate::kept::Kept<Geometry> = crate::kept::Kept::new(64);
    let mut k = crate::kept::Key::new(6);
    k.word(key);
    let (mut lo, mut hi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in meshes.iter().flat_map(|m| &m.1.positions) {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let ext = hi - lo;
    let cells = |c: f64| {
        let r = (close / c).ceil() + 3.0;
        (ext.x / c + 2.0 * r) * (ext.y / c + 2.0 * r) * (ext.z / c + 2.0 * r)
    };
    let find = |cell: f64| geometry_now(cx, &made, &meshes, &fill, plugs, &shut, close, (lo, ext), cell);
    // On a finer grid until the openings are as large as they were on the one before.
    let settled = || {
        let mut cell = 0.5f64;
        while cells(cell) > FIRST_CELLS {
            cell *= 1.1;
        }
        let mut found = find(cell);
        loop {
            let finer = (cell / 1.5).max(FINEST);
            if finer > 0.95 * cell || cells(finer) > MOST_CELLS {
                break found;
            }
            cell = finer;
            let mut next = find(cell);
            next.off = next.changed(&found);
            found = next;
            if found.off <= SETTLED {
                break found;
            }
        }
    };
    Some((*GEO.get(k, settled, |_| true)).clone())
}

#[allow(clippy::too_many_arguments)]
fn geometry_now(cx: &Cx, made: &[usize], meshes: &[(usize, std::rc::Rc<ploceus_kernel::Mesh>)], fill: &[(usize, std::rc::Rc<ploceus_kernel::Mesh>)], plugs: &[(Vec3, Vec3)], shut: &[(Vec3, Vec3, f64)], close: f64, (lo, ext): (Vec3, Vec3), cell: f64) -> Geometry {
    let r = (close.min(CLOSE) / cell).ceil() as usize;
    let pad = (close / cell).ceil() as usize + 3;
    let g = Grid {
        n: [(ext.x / cell).ceil() as usize + 2 * pad, (ext.y / cell).ceil() as usize + 2 * pad, (ext.z / cell).ceil() as usize + 2 * pad],
        lo: lo - v3(pad as f64, pad as f64, pad as f64) * cell,
        cell,
    };
    // Solid cells and which part owns them; thin walls keep the cell their middle is in.
    let mut owner = vec![u16::MAX; g.len()];
    // Cells of what fills an opening, where no wall is.
    let mut filled = vec![false; if fill.is_empty() && shut.is_empty() { 0 } else { g.len() }];
    for (pi, (_, m)) in meshes.iter().chain(fill).enumerate() {
        let fills = pi >= meshes.len();
        for axis in [2usize, 0, 1] {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            let comp = |v: Vec3, i: usize| [v.x, v.y, v.z][i];
            let turned = ploceus_sim::solidmesh::SolidMesh::new(m.positions.iter().map(|&q| v3(comp(q, a), comp(q, b), comp(q, axis))).collect(), m.triangles.clone());
            let cols = turned.column_crossings(comp(g.lo, a) + 0.5 * cell, comp(g.lo, b) + 0.5 * cell, cell, g.n[a], g.n[b]);
            let lo_h = comp(g.lo, axis);
            for jb in 0..g.n[b] {
                for ia in 0..g.n[a] {
                    for (za, zb) in ploceus_sim::solidmesh::solid_intervals(&cols[jb * g.n[a] + ia]) {
                        let at = |h: usize| {
                            let mut q = [0usize; 3];
                            q[a] = ia;
                            q[b] = jb;
                            q[axis] = h;
                            g.idx(q[0], q[1], q[2])
                        };
                        let k0 = ((za - lo_h) / cell - 0.5).ceil().max(0.0);
                        let k1 = ((zb - lo_h) / cell - 0.5).floor();
                        if k1 >= k0 {
                            if axis == 2 {
                                for k in k0 as usize..=(k1 as usize).min(g.n[axis] - 1) {
                                    if fills { filled[at(k)] = true } else { owner[at(k)] = pi as u16 }
                                }
                            }
                            continue;
                        }
                        let k = (((za + zb) / 2.0 - lo_h) / cell).floor();
                        if k >= 0.0 && (k as usize) < g.n[axis] && zb - za > 1e-9 {
                            let c = at(k as usize);
                            if fills {
                                filled[c] = true;
                            } else if owner[c] == u16::MAX {
                                owner[c] = pi as u16;
                            }
                        }
                    }
                }
            }
        }
    }
    let solid: Vec<bool> = owner.iter().map(|&o| o != u16::MAX).collect();
    let mut closed = grow(&g, &grow(&g, &solid, r, true), r, false);
    if close > CLOSE {
        for (c, w) in close_walls(&g, &solid, (close / cell).ceil() as usize).into_iter().enumerate() {
            closed[c] |= w;
        }
    }
    for (l, u) in plugs {
        for c in 0..g.len() {
            if !closed[c] && inside(g.centre(c), *l, *u) {
                closed[c] = true;
            }
        }
    }
    for (o, z, r) in shut {
        for c in 0..g.len() {
            let q = g.centre(c) - *o;
            let up = q.dot(*z);
            if !solid[c] && (-12.0..=cell).contains(&up) && (q - *z * up).length() <= *r {
                (closed[c], filled[c]) = (true, true);
            }
        }
    }
    // The room is what reaches the grid's edge through cells the closing left empty; the other
    // empty cells are inside spaces.
    const UNSET: u32 = Regions::NONE;
    const ROOM: u32 = Regions::ROOM;
    let regions = Regions::new(g.n, |c| !closed[c]);
    let air = regions.cells(g.len());
    let mut stack = Vec::new();
    let mut spaces: Vec<(Vec<(u32, u32)>, Vec3, Vec3)> = vec![(Vec::new(), v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)); regions.count];
    for (&(from, to), &of) in regions.runs.iter().zip(&regions.of) {
        if of != ROOM {
            let (runs, l, h) = &mut spaces[of as usize];
            runs.push((from, to));
            for p in [g.centre(from as usize), g.centre(to as usize - 1)] {
                *l = l.min(p);
                *h = h.max(p);
            }
        }
    }
    let half = v3(cell, cell, cell) * 0.5;
    for (_, l, h) in &mut spaces {
        (*l, *h) = (*l - half, *h + half);
    }
    // Openings: cells the closing filled, grouped, that touch an inside space and the room.
    let plug: Vec<bool> = (0..g.len()).map(|c| closed[c] && !solid[c] && !filled.get(c).is_some_and(|f| *f)).collect();
    let mut seen = vec![false; g.len()];
    let mut dist = vec![u32::MAX; g.len()];
    let mut vents: Vec<(u32, Vent)> = Vec::new();
    let mut inner_raw: Vec<(u32, u32, Vent)> = Vec::new();
    for c in 0..g.len() {
        if !plug[c] || seen[c] {
            continue;
        }
        let mut comp = Vec::new();
        seen[c] = true;
        stack.push(c);
        let mut insides: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut room = false;
        let mut by_axis = [0usize; 3];
        let mut walls: BTreeMap<u16, usize> = BTreeMap::new();
        // Cells of the opening next to the room (a wide opening's area is these, seen along it).
        let mut at_room: Vec<usize> = Vec::new();
        while let Some(a) = stack.pop() {
            comp.push(a);
            for (d, ax) in g.neighbours(a).into_iter().flatten() {
                if plug[d] {
                    if !seen[d] {
                        seen[d] = true;
                        stack.push(d);
                    }
                } else if solid[d] {
                    *walls.entry(owner[d]).or_default() += 1;
                } else if air[d] == ROOM {
                    room = true;
                    by_axis[ax] += 1;
                    at_room.push(a);
                } else if air[d] != UNSET {
                    insides.entry(air[d]).or_default().push(d);
                    by_axis[ax] += 1;
                }
            }
        }
        // The inside spaces it touches, most touched first.
        let mut ins: Vec<(u32, Vec<usize>)> = insides.into_iter().collect();
        ins.sort_by(|x, y| y.1.len().cmp(&x.1.len()).then(x.0.cmp(&y.0)));
        let between = !room && ins.len() >= 2;
        if ins.is_empty() || !(room || between) {
            continue;
        }
        let space = ins[0].0;
        let axis = (0..3).max_by_key(|&k| by_axis[k]).unwrap_or(2);
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut proj = std::collections::HashSet::new();
        let mut sum = Vec3::ZERO;
        let wide = close > CLOSE;
        for &x in &comp {
            sum += g.centre(x);
        }
        // A wide pass's closing also fills the inside corners near the opening: its area is the
        // part of it next to the room.
        let (mut ea, mut eb) = ((usize::MAX, 0usize), (usize::MAX, 0usize));
        for &x in if wide && !between { &at_room } else { &comp } {
            let q = g.ijk(x);
            proj.insert((q[a], q[b]));
            ea = (ea.0.min(q[a]), ea.1.max(q[a]));
            eb = (eb.0.min(q[b]), eb.1.max(q[b]));
        }
        // Over 16 mm across both ways: only the wide pass would have found it.
        let across = ((ea.1 + 1).saturating_sub(ea.0)).min((eb.1 + 1).saturating_sub(eb.0)) as f64 * cell;
        let wide = wide && across > 2.0 * CLOSE + cell;
        let at = sum / comp.len() as f64;
        let wall = walls.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or(0) as usize;
        let part = meshes.get(wall).map_or(made[0], |m| m.0);
        let area = proj.len() as f64 * cell * cell;
        // With a baffle behind it, the space round the baffle is closed with it, and what is seen
        // through them all is more than the air gets through: its narrowest is what counts.
        let (area, at) = match narrowest(&g, &comp, &mut dist, |d| if plug[d] || solid[d] { None } else if between { [ins[0].0, ins[1].0].iter().position(|&s| s == air[d]) } else if air[d] == ROOM { Some(0) } else { (air[d] != UNSET).then_some(1) }) {
            Some((n, middle)) if !wide && (n as f64) * cell * cell < 0.8 * area => (n as f64 * cell * cell, middle),
            _ => (area, at),
        };
        // A crevice of a cell or two between parts is not a vent.
        if area < 2.0 * cell * cell {
            continue;
        }
        let mut touch = ins[0].1.clone();
        touch.sort_unstable();
        touch.dedup();
        let v = Vent { area, at, axis, part, face: super::face_near(cx, part, at), fan: None, cells: touch, wide: wide && !between };
        if between {
            inner_raw.push((ins[0].0, ins[1].0, v));
        } else {
            vents.push((space, v));
        }
    }
    let mut enclosures = Vec::new();
    let mut space_cells = Vec::new();
    let mut index_of: HashMap<usize, usize> = HashMap::new();
    for (si, (runs, l, h)) in spaces.iter().enumerate() {
        let volume = runs.iter().map(|r| (r.1 - r.0) as usize).sum::<usize>() as f64 * cell.powi(3);
        // A crumb of air between two parts is not an enclosure.
        if volume < 2000.0 {
            continue;
        }
        index_of.insert(si, enclosures.len());
        space_cells.push(runs.iter().flat_map(|r| r.0 as usize..r.1 as usize).collect());
        // The part whose walls hold it: the one owning most solid cells next to its air.
        // (No inside space reaches the grid's edge: every cell has all its neighbours.)
        let mut count: BTreeMap<u16, usize> = BTreeMap::new();
        for &(from, to) in runs {
            let (from, to, layer) = (from as usize, to as usize, g.n[0] * g.n[1]);
            let ends = [from - 1..from, to..to + 1];
            for beside in ends.into_iter().chain([-(layer as isize), -(g.n[0] as isize), g.n[0] as isize, layer as isize].map(|by| from.wrapping_add_signed(by)..to.wrapping_add_signed(by))) {
                owner[beside].iter().filter(|&&o| o != u16::MAX).for_each(|&o| *count.entry(o).or_default() += 1);
            }
        }
        let w = count.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or(0) as usize;
        let part = meshes.get(w).map_or(made[0], |m| m.0);
        let vs: Vec<Vent> = vents.iter().filter(|(s, _)| *s as usize == si).map(|(_, v)| v.clone()).collect();
        enclosures.push((part, *l, *h, volume, vs));
    }
    let inner = inner_raw.into_iter().filter_map(|(a, b, v)| Some((*index_of.get(&(a as usize))?, *index_of.get(&(b as usize))?, v))).collect();
    Geometry { enclosures, cell, inner, n: g.n, lo: g.lo, cells: space_cells, off: 1.0 }
}

/// The narrowest way through an opening's cells from what `side` calls 0 to what it calls 1: how
/// many cell faces it is wide, and its middle. Every front of cells equally far from one side is
/// a way across the opening that all the air must cross.
fn narrowest(g: &Grid, comp: &[usize], dist: &mut [u32], side: impl Fn(usize) -> Option<usize>) -> Option<(usize, Vec3)> {
    let mut best: Option<(usize, Vec3)> = None;
    for from in 0..2 {
        let next = |c: usize| g.neighbours(c).into_iter().flatten().map(|(d, _)| d);
        // The faces the opening shows to that side.
        let mut front: Vec<usize> = comp.iter().copied().filter(|&c| next(c).any(|d| side(d) == Some(from))).collect();
        let mut faces: Vec<(usize, usize)> = front.iter().flat_map(|&c| next(c).filter(|&d| side(d) == Some(from)).map(move |d| (c, d))).collect();
        front.iter().for_each(|&c| dist[c] = 0);
        let inside: std::collections::HashSet<usize> = comp.iter().copied().collect();
        let mut through = false;
        for step in 1.. {
            if !faces.is_empty() && best.is_none_or(|b| faces.len() < b.0) {
                let mid = faces.iter().fold(Vec3::ZERO, |s, &(c, d)| s + (g.centre(c) + g.centre(d)) * 0.5) / faces.len() as f64;
                best = Some((faces.len(), mid));
            }
            // Past the first cell that opens onto the other side, a front no longer closes it off.
            if front.iter().any(|&c| next(c).any(|d| side(d) == Some(1 - from))) {
                through = true;
                break;
            }
            faces = front.iter().flat_map(|&c| next(c).filter(|d| inside.contains(d) && dist[*d] == u32::MAX).map(move |d| (c, d))).collect();
            if faces.is_empty() {
                break;
            }
            front = faces.iter().map(|f| f.1).collect();
            front.sort_unstable();
            front.dedup();
            front.iter().for_each(|&c| dist[c] = step);
        }
        comp.iter().for_each(|&c| dist[c] = u32::MAX);
        if !through {
            return None;
        }
    }
    best
}

/// Where a source's heat is (for which enclosure it warms).
fn source_at(cx: &Cx, s: &super::Source) -> Vec3 {
    match s.region {
        ploceus_sim::thermal::Region::Box { lo, hi } => (lo + hi) * 0.5,
        ploceus_sim::thermal::Region::Sphere { center, .. } => center,
        ploceus_sim::thermal::Region::Whole => cx.ev.parts[s.part].body.as_ref().and_then(|b| b.bounds()).map_or(Vec3::ZERO, |(l, h)| (l + h) * 0.5),
    }
}

/// How much of a source's heat goes into the air of the enclosure `lo`..`hi` of part `of`. Of a part
/// heated whole it is as much as of its surface is in there: a sun shield or a shroud round the box has
/// its middle in there too, and gives its heat to the room, and a board that fills its case gives half
/// of it to what is above it and half to what is below. (Its middle is in neither, and it warmed nothing.)
fn warms(cx: &Cx, s: &super::Source, of: usize, lo: Vec3, hi: Vec3) -> f64 {
    let whole = matches!(s.region, ploceus_sim::thermal::Region::Whole);
    if s.part == of || !whole {
        return if inside(source_at(cx, s), lo, hi) { 1.0 } else { 0.0 };
    }
    let Some(b) = cx.ev.parts[s.part].body.as_ref() else { return 0.0 };
    let Some((l, h)) = b.bounds() else { return 0.0 };
    if inside(l, lo, hi) && inside(h, lo, hi) {
        return 1.0;
    }
    if (0..3).any(|k| l[k] > hi[k] || h[k] < lo[k]) {
        return 0.0;
    }
    // (Every 3 mm of it: of a flat plate its mesh has four places.)
    let mesh = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.5, max_angle: 0.5 });
    let (mut within, mut all) = (0.0, 0.0);
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
        let area = 0.5 * (b - a).cross(c - a).length();
        let out = (b - a).cross(c - a).normalized() * 0.2;
        let n = (((b - a).length().max((c - a).length()).max((c - b).length()) / 3.0).ceil() as usize).clamp(1, 60);
        let each = area / (n * n) as f64;
        for i in 0..n {
            for j in 0..n {
                // (Both ways round a cell, the other half turned over.)
                let (u, v) = ((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
                let (u, v) = if u + v > 1.0 { (1.0 - u, 1.0 - v) } else { (u, v) };
                all += each;
                if inside(a + (b - a) * u + (c - a) * v + out, lo, hi) {
                    within += each;
                }
            }
        }
    }
    if all > 0.0 { within / all } else { 0.0 }
}

/// Whether a source is all of the enclosure's own walls: half of what they give goes to the room from their outside.
fn walls_heat(s: &super::Source, of: usize) -> bool {
    s.part == of && matches!(s.region, ploceus_sim::thermal::Region::Whole)
}

fn inside(p: Vec3, lo: Vec3, hi: Vec3) -> bool {
    p.x >= lo.x && p.y >= lo.y && p.z >= lo.z && p.x <= hi.x && p.y <= hi.y && p.z <= hi.z
}

/// The airflow of a case (made once per build).
pub(crate) fn run(cx: &Cx, case: &str, c: &Climate) -> std::rc::Rc<Res<AirRun>> {
    if let Some(r) = cx.air_runs.borrow().get(case) {
        return r.clone();
    }
    let r = std::rc::Rc::new(solve(cx, c));
    cx.air_runs.borrow_mut().insert(case.to_string(), r.clone());
    r
}

/// Whether a part is named as something that blows: `fan`, `fan40`, `top_fan`, `blower`, not `infant`.
fn named_fan(name: &str) -> bool {
    name.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphabetic()).any(|w| matches!(w, "fan" | "fans" | "blower"))
}

/// Fans (lines, or reference parts named like a fan) with no vent of an enclosure near them:
/// the box over the opening each covers, to plug and look again.
fn fan_plugs(cx: &Cx, c: &Climate, geo: &Geometry) -> Vec<(Vec3, Vec3)> {
    let vents = || geo.enclosures.iter().flat_map(|e| e.4.iter());
    let mut plugs = Vec::new();
    for f in &c.fans {
        if vents().any(|v| v.at.distance(f.at) <= f.size_mm * 0.75 + 5.0) {
            continue;
        }
        // Across the wall: a cell and a half all round, and 4 mm each way along the faces'
        // normal (a hole's own wall already spans the wall's thickness).
        let n = v3(f.normal.x.abs(), f.normal.y.abs(), f.normal.z.abs());
        let grow = v3(1.5, 1.5, 1.5) * geo.cell + n * 4.0;
        plugs.push((f.lo - grow, f.hi + grow));
    }
    for p in cx.ev.parts.iter().filter(|p| p.given && named_fan(&p.name)) {
        let Some((l, h)) = p.body.as_ref().and_then(|b| b.bounds()) else { continue };
        let g = v3(3.0, 3.0, 3.0);
        if vents().any(|v| inside(v.at, l - g, h + g)) {
            continue;
        }
        let g = v3(4.0, 4.0, 4.0);
        plugs.push((l - g, h + g));
    }
    plugs
}

/// `airflow::solve`, its answer kept by the whole network: finding how warm an enclosure gets
/// solves some forty of them, and an edit seldom moves an opening.
fn flow(net: &Network) -> Result<airflow::AirflowResult, airflow::AirflowError> {
    use airflow::{Branch, Node, NodeKind};
    static SOLVED: crate::kept::Kept<Result<airflow::AirflowResult, airflow::AirflowError>> = crate::kept::Kept::new(4096);
    let mut k = crate::kept::Key::new(8);
    let Network { nodes, branches, walls } = net;
    k.word(nodes.len() as u64);
    for Node { name, kind } in nodes {
        k.text(name);
        let (tag, a, b) = match kind {
            NodeKind::Room { pressure_pa, temp_c } => (0, *pressure_pa, *temp_c),
            NodeKind::Inside { heat_w } => (1, *heat_w, 0.0),
        };
        k.word(tag);
        k.num(a);
        k.num(b);
    }
    k.word(walls.len() as u64);
    for (node, ua) in walls {
        k.word(*node as u64);
        k.num(*ua);
    }
    k.word(branches.len() as u64);
    for Branch { name, from, to, kind, z_from_mm, z_to_mm } in branches {
        k.text(name);
        k.word(*from as u64);
        k.word(*to as u64);
        k.num(*z_from_mm);
        k.num(*z_to_mm);
        let mut all = |tag: u64, xs: &[f64]| {
            k.word(tag);
            k.word(xs.len() as u64);
            xs.iter().for_each(|x| k.num(*x));
        };
        match kind {
            BranchKind::Orifice { area_mm2, cd } => all(0, &[*area_mm2, *cd]),
            BranchKind::Duct { length_mm, diameter_mm, roughness_mm, k_fittings } => all(1, &[*length_mm, *diameter_mm, *roughness_mm, *k_fittings]),
            BranchKind::PowerLaw { pa, at_m3h, n } => all(2, &[*pa, *at_m3h, *n]),
            BranchKind::Fan { curve } => all(3, &curve.iter().flat_map(|c| [c.0, c.1]).collect::<Vec<f64>>()),
        }
    }
    (*SOLVED.get(k, || airflow::solve(net), |_| true)).clone()
}

/// Reference parts that keep air out of what they stand in: all but fans.
fn stand_ins(cx: &Cx, c: &Climate) -> Vec<usize> {
    let g = v3(3.0, 3.0, 3.0);
    let blows = |l: Vec3, h: Vec3| c.fans.iter().any(|f| inside(f.at, l - g, h + g) || inside((l + h) * 0.5, f.lo - g, f.hi + g));
    (0..cx.ev.parts.len())
        .filter(|&i| {
            let p = &cx.ev.parts[i];
            p.given && !named_fan(&p.name) && !["grille", "filter"].iter().any(|w| p.name.to_ascii_lowercase().contains(w)) && p.body.as_ref().and_then(|b| b.bounds()).is_some_and(|(l, h)| !blows(l, h))
        })
        .collect()
}

fn solve(cx: &Cx, c: &Climate) -> Res<AirRun> {
    let stand_in = stand_ins(cx, c);
    let geo = geometry(cx, &stand_in, &[], CLOSE).ok_or("no made parts")?;
    let plugs = fan_plugs(cx, c, &geo);
    let geo = if plugs.is_empty() { geo } else { geometry(cx, &stand_in, &plugs, CLOSE).unwrap_or(geo) };
    // A heat source or fan in no enclosure: look again closing openings up to 2 x `WIDE`, so an
    // uncovered opening over 16 mm (an open top, a big cut-out) is a vent, not "no enclosure".
    // A fan sits on the wall's outside face, past the air inside by the wall: it is held by an
    // enclosure it is within a wall's thickness (`CLOSE`) of.
    let held = |g: &Geometry, p: Vec3, by: f64| g.enclosures.iter().any(|e| inside(p, e.1 - v3(by, by, by), e.2 + v3(by, by, by)));
    let orphans: Vec<(Vec3, f64)> = c.sources.iter().map(|s| (source_at(cx, s), 0.0)).chain(c.fans.iter().map(|f| (f.at, CLOSE))).filter(|&(p, by)| !held(&geo, p, by)).collect();
    let geo = if orphans.is_empty() {
        geo
    } else {
        match geometry(cx, &stand_in, &plugs, WIDE) {
            Some(w) if orphans.iter().any(|&(p, by)| held(&w, p, by)) => w,
            _ => geo,
        }
    };
    let amb = c.ambient_c();
    let mut notes = Vec::new();
    let mut out = Vec::new();
    // Fans: each `fan` line goes in the opening nearest it.
    let fans: Vec<(Vec3, f64, Vec3, String)> = c.fans.iter().map(|f| (f.at, f.size_mm, f.toward, format!("`{}`", f.text))).collect();
    let mut unsaid: Option<String> = None;
    let mut loose: Vec<String> = Vec::new();
    // Reference parts named like a fan, over an opening, that no `fan` line says how they blow.
    for (i, p) in cx.ev.parts.iter().enumerate() {
        if !p.given || !named_fan(&p.name) {
            continue;
        }
        let Some((l, h)) = p.body.as_ref().and_then(|b| b.bounds()) else { continue };
        let g = v3(3.0, 3.0, 3.0);
        // Down in a duct, or a little way off its opening: the opening it blows along its axis at.
        let d = h - l;
        let thin = (0..3).min_by(|a, b| d[*a].total_cmp(&d[*b])).unwrap_or(2);
        let wide = (0..3).filter(|a| *a != thin).map(|a| d[a]).fold(0.0, f64::max);
        let along = match thin { 0 => v3(1.0, 0.0, 0.0), 1 => v3(0.0, 1.0, 0.0), _ => v3(0.0, 0.0, 1.0) };
        let over = |k: f64| g + along * (k * wide);
        let at = |k: f64| geo.enclosures.iter().flat_map(|e| &e.4).any(|v| inside(v.at, l - over(k), h + over(k)) && (k == 0.0 || v.axis == thin));
        let Some(k) = [0.0, 0.25, 0.5].into_iter().find(|k| at(*k)) else {
            loose.push(p.name.clone());
            continue;
        };
        for (part, lo, hi, _, vents) in &geo.enclosures {
            if let Some(v) = vents.iter().find(|v| inside(v.at, l - over(k), h + over(k)) && (k == 0.0 || v.axis == thin)) {
                let size = [d.x, d.y, d.z].iter().enumerate().filter(|(k, _)| *k != v.axis).map(|(_, x)| *x).fold(0.0, f64::max);
                let size = super::heat::FANS.iter().map(|f| f.0).min_by(|a, b| (a - size).abs().total_cmp(&(b - size).abs())).unwrap_or(40.0);
                if !fans.iter().any(|f| f.0.distance(v.at) < size) {
                    unsaid.get_or_insert_with(|| {
                        let into = crate::part::lean_name(-outward(v, lo, hi));
                        let opening = super::face_near(cx, *part, v.at).unwrap_or_else(|| "<the opening>".into());
                        format!("not proven: `{}` looks like a fan, and no line says that it is one, or which way it blows. Write `fan {} mm on {opening} toward {into}` (that is blowing in); if it is no fan, name it something else", cx.ev.parts[i].name, trim(size))
                    });
                }
            }
        }
    }
    let mut placed = vec![false; fans.len()];
    // Spaces joined by openings between them (a duct, a channel, bays through a wall) are one
    // system of air nodes, solved together.
    let mut sys: Vec<usize> = (0..geo.enclosures.len()).collect();
    fn root(s: &mut [usize], mut i: usize) -> usize {
        while s[i] != i {
            s[i] = s[s[i]];
            i = s[i];
        }
        i
    }
    for (a, b, _) in &geo.inner {
        let (ra, rb) = (root(&mut sys, *a), root(&mut sys, *b));
        sys[ra] = rb;
    }
    let roots: Vec<usize> = (0..geo.enclosures.len()).map(|i| root(&mut sys, i)).collect();
    let mut deferred: Vec<usize> = Vec::new();
    for (si, (part, lo, hi, volume, vents)) in geo.enclosures.iter().enumerate() {
        let mut vents = vents.clone();
        for (k, f) in fans.iter().enumerate() {
            if placed[k] {
                continue;
            }
            let near = vents.iter().enumerate().filter(|(_, v)| v.fan.is_none()).min_by(|a, b| a.1.at.distance(f.0).total_cmp(&b.1.at.distance(f.0))).filter(|(_, v)| v.at.distance(f.0) <= f.1 * 0.75 + 5.0).map(|(j, _)| j);
            if let Some(j) = near {
                // A grille under the fan (slots or holes within its frame, in the same wall)
                // is one opening for it.
                let (axis, plane) = (vents[j].axis, vents[j].at.to_array()[vents[j].axis]);
                let under: Vec<usize> = (0..vents.len()).filter(|&q| q != j && vents[q].fan.is_none() && vents[q].axis == axis && (vents[q].at.to_array()[axis] - plane).abs() < 3.0 && vents[q].at.distance(vents[j].at) <= f.1 * 0.6).collect();
                vents[j].area += under.iter().map(|&q| vents[q].area).sum::<f64>();
                let more: Vec<usize> = under.iter().flat_map(|&q| vents[q].cells.clone()).collect();
                vents[j].cells.extend(more);
                vents[j].fan = Some((f.1, f.2.dot(outward(&vents[j], lo, hi)) < 0.0, f.3.clone()));
                for q in under.into_iter().rev() {
                    vents.remove(q);
                }
                placed[k] = true;
            }
        }
        let heat_w: f64 = c.sources.iter().map(|s| s.watts * warms(cx, s, *part, *lo, *hi) * if walls_heat(s, *part) { 0.5 } else { 1.0 }).sum();
        let nfans = vents.iter().filter(|v| v.fan.is_some()).count();
        let joined: Vec<usize> = geo.inner.iter().filter_map(|(a, b, _)| if *a == si { Some(*b) } else if *b == si { Some(*a) } else { None }).collect();
        let mut e = Enclosure { part: *part, lo: *lo, hi: *hi, volume: *volume, vents, fans: nfans, heat_w, air_c: None, flow_m3h: 0.0, wall_w: 0.0, wall_ua: 0.0, lines: Vec::new(), cells: geo.cells[si].clone(), joined };
        if roots.iter().filter(|&&r| r == roots[si]).count() > 1 {
            // Solved with the spaces it opens into, below.
            deferred.push(out.len());
            out.push(e);
            continue;
        }
        if e.vents.is_empty() {
            e.lines.push("sealed: no openings (the heat solve lumps its air)".into());
            out.push(e);
            continue;
        }
        // Heat leaves the air two ways: out of the openings with the air, and through the
        // walls (inside film, the wall, outside film: what a sealed box would lose). Solve for
        // the air temperature where the two add up to the heat put in: the openings' flow
        // grows with how warm the air is, so bisect on the rise.
        let ua = wall_ua(cx, *part, *lo, *hi);
        let net_for = |q: f64| {
            let mut net = Network::default();
            let room = net.room("room", amb);
            let inn = net.inside("inside", q);
            for (k, v) in e.vents.iter().enumerate() {
                let z = v.at.z;
                match &v.fan {
                    Some((size, blows_in, _)) => {
                        let curve = super::heat::fan_curve(*size);
                        let (a, b) = if *blows_in { (room, inn) } else { (inn, room) };
                        let to = through(&mut net, &format!("fan{k}"), b, *size, v);
                        net.add(&format!("fan{k}"), a, to, BranchKind::Fan { curve }, z);
                    }
                    None => {
                        net.add(&format!("vent{k}"), room, inn, BranchKind::Orifice { area_mm2: v.area, cd: 0.61 }, z);
                    }
                }
            }
            net
        };
        let rise_of = |q: f64| flow(&net_for(q)).ok().and_then(|r| r.node("inside").map(|n| n.temp_c - amb)).unwrap_or(0.0);
        let mut q_vent = heat_w;
        if heat_w > 0.0 && ua > 0.0 {
            let (mut a, mut b) = (0.0f64, rise_of(heat_w).max(0.0).min(heat_w / ua));
            for _ in 0..40 {
                let m = 0.5 * (a + b);
                if rise_of((heat_w - ua * m).max(0.0)) > m {
                    a = m;
                } else {
                    b = m;
                }
            }
            q_vent = (heat_w - ua * 0.5 * (a + b)).max(0.0);
        }
        let net = net_for(q_vent);
        e.wall_w = heat_w - q_vent;
        e.wall_ua = ua;
        if heat_w > 0.0 {
            e.lines.push(format!("{} W leaves through the walls ({} W/K), {} W with the air", trim((e.wall_w * 100.0).round() / 100.0), trim((ua * 1000.0).round() / 1000.0), trim((q_vent * 100.0).round() / 100.0)));
        }
        match flow(&net) {
            Ok(r) => {
                let node = r.node("inside").cloned();
                if let Some(n) = node {
                    e.flow_m3h = n.inflow_m3h;
                    if heat_w > 0.0 || nfans > 0 {
                        e.air_c = Some(n.temp_c);
                    }
                }
                for (k, v) in e.vents.iter().enumerate() {
                    let b = r.branch(&if v.fan.is_some() { format!("fan{k}") } else { format!("vent{k}") }).cloned();
                    let Some(b) = b else { continue };
                    let dirn = if v.fan.is_some() {
                        if b.m3h >= 0.0 { "blows" } else { "is pushed back" }
                    } else if b.m3h > 1e-6 {
                        "in"
                    } else if b.m3h < -1e-6 {
                        "out"
                    } else {
                        "still"
                    };
                    let what = what(v);
                    let how = if v.fan.is_some() {
                        if b.fan_stalled { " (STALLED: too little opening for it)".to_string() } else { String::new() }
                    } else {
                        format!(" ({} m/s)", trim((b.speed * 100.0).round() / 100.0))
                    };
                    e.lines.push(format!(
                        "{what} at {}{} {dirn} {} m³/h{how}",
                        pt(v.at),
                        v.face.as_ref().map(|f| format!(" (`{f}`)")).unwrap_or_else(|| format!(" (in `{}`)", cx.ev.parts[v.part].name)),
                        trim((b.m3h.abs() * 100.0).round() / 100.0)
                    ));
                }
                notes.extend(r.notes.iter().cloned());
            }
            Err(err) => {
                // The heat has only the walls left to go by.
                e.lines.clear();
                e.lines.push(match err {
                    airflow::AirflowError::Stagnant { .. } => format!("{} opening(s) but no way for air to flow through: add a second opening higher up (the warm air leaves at the top, cool air comes in low) or a fan", e.vents.len()),
                    err => format!("not solved: {err}"),
                });
                by_walls(&mut e, amb, ua);
            }
        }
        out.push(e);
    }
    // `out` holds the spaces in the geometry's order: index = space.
    let mut done = std::collections::HashSet::new();
    for &i in &deferred {
        if done.insert(roots[i]) {
            let members: Vec<usize> = deferred.iter().copied().filter(|&j| roots[j] == roots[i]).collect();
            solve_system(cx, amb, &mut out, &members, &geo.inner, &mut notes);
        }
    }
    for name in loose {
        notes.push(format!("`{name}` is not counted as a fan, as no opening is on its axis beside it: say where it blows, `fan 40 mm on <faces of the opening> toward <dir>`"));
    }
    for (k, f) in fans.iter().enumerate() {
        if !placed[k] {
            notes.push(format!("{} is not over an opening of an enclosure: cut the opening it blows through (a grille `through wall`) where it sits, near {}", f.3, pt(f.0)));
        }
    }
    Ok(AirRun { enclosures: out, cell: geo.cell, n: geo.n, lo: geo.lo, ambient_c: amb, notes, unsaid, off: geo.off })
}

/// How fast the air a fan drives goes past what is in its box, m/s, along which axis, and the streams it comes in by.
///
/// The push it comes in with (its flow times its speed, through the fan or, where that blows out, through the other
/// openings) spread over all of the box across its way: a jet keeps its push while it widens and slows. What stands
/// in a stream, straight behind its opening, is met by that at its own speed. (Ten boxes with a part or a sink in
/// them, worked out in full with k-omega SST: from 6% too cool to 52% too warm, the last where fins are 1 mm apart.)
pub(crate) fn past(e: &Enclosure) -> (f64, usize, Vec<Stream>) {
    let size = (e.hi - e.lo).to_array();
    let blows_in = |v: &&Vent| matches!(v.fan, Some((_, true, _)));
    let mut ins: Vec<&Vent> = e.vents.iter().filter(blows_in).collect();
    if ins.is_empty() {
        ins = e.vents.iter().filter(|v| v.fan.is_none()).collect();
    }
    let open: f64 = ins.iter().map(|v| v.area).sum::<f64>().max(1.0) * 1e-6;
    let at = e.flow_m3h.max(0.0) / 3600.0 / open;
    let across = |v: &Vent| (size[0] * size[1] * size[2] / size[v.axis].max(1e-6)).max(1.0) * 1e-6;
    let mut push = [0.0f64; 3];
    ins.iter().for_each(|v| push[v.axis] += at * at * v.area * 1e-6 / across(v));
    let way = (0..3).max_by(|&a, &b| push[a].total_cmp(&push[b]).then(b.cmp(&a))).unwrap_or(0);
    let mid = ((e.lo + e.hi) * 0.5).to_array();
    let streams = ins.iter().map(|v| Stream { at: v.at, axis: v.axis, up: v.at.to_array()[v.axis] < mid[v.axis], wide: v.area.max(0.0).sqrt(), speed: at }).collect();
    ((push[0] + push[1] + push[2]).sqrt(), way, streams)
}

/// The way out of a space `lo`..`hi` through one of its openings.
fn outward(v: &Vent, lo: &Vec3, hi: &Vec3) -> Vec3 {
    let (at, mid) = (v.at.to_array()[v.axis], ((*lo + *hi) * 0.5).to_array()[v.axis]);
    let axis = [Vec3::X, Vec3::Y, Vec3::Z][v.axis];
    if at < mid { -axis } else { axis }
}

/// What an opening is, for the lines: a fan, an uncovered opening over 16 mm, or a vent.
fn what(v: &Vent) -> String {
    match &v.fan {
        Some((size, blows_in, src)) => format!("{} mm fan ({src}, {})", trim(*size), if *blows_in { "in" } else { "out" }),
        None if v.wide => format!("uncovered opening {} mm² (over {} mm across: taken as a vent)", trim(v.area.round()), trim(2.0 * CLOSE)),
        None => format!("opening {} mm²", trim(v.area.round())),
    }
}

/// A warmed space no air passes through: all its heat leaves by its walls, as if it were shut.
fn by_walls(e: &mut Enclosure, amb: f64, ua: f64) {
    e.wall_ua = ua;
    if e.heat_w > 0.0 && ua > 0.0 {
        e.wall_w = e.heat_w;
        e.air_c = Some(amb + e.heat_w / ua);
        e.lines.push(format!("taken as shut: all {} W leaves through its walls ({} W/K)", trim((e.heat_w * 100.0).round() / 100.0), trim((ua * 1000.0).round() / 1000.0)));
    }
}

/// A space's name in a system's lines: its part, and where it is.
fn space_name(cx: &Cx, e: &Enclosure) -> String {
    format!("`{}` space at {}", cx.ev.parts[e.part].name, pt((e.lo + e.hi) * 0.5))
}

/// Spaces joined by openings between them: one network, an air node per space, the openings
/// between them as orifices (an elongated space, a channel, is a node too, its flow reported).
/// Each space loses heat through its walls too: all of it, where no air passes through.
fn solve_system(cx: &Cx, amb: f64, out: &mut [Enclosure], members: &[usize], inner: &[(usize, usize, Vent)], notes: &mut Vec<String>) {
    let ua: Vec<f64> = members.iter().map(|&i| wall_ua(cx, out[i].part, out[i].lo, out[i].hi)).collect();
    let heat: Vec<f64> = members.iter().map(|&i| out[i].heat_w).collect();
    let links: Vec<&(usize, usize, Vent)> = inner.iter().filter(|(a, b, _)| members.contains(a) && members.contains(b)).collect();
    let mut net = Network::default();
    let room = net.room("room", amb);
    let nodes: Vec<usize> = members.iter().enumerate().map(|(m, _)| net.inside(&format!("space{m}"), heat[m])).collect();
    for (m, &i) in members.iter().enumerate() {
        for (k, v) in out[i].vents.iter().enumerate() {
            match &v.fan {
                Some((size, blows_in, _)) => {
                    let curve = super::heat::fan_curve(*size);
                    let (a, b) = if *blows_in { (room, nodes[m]) } else { (nodes[m], room) };
                    let to = through(&mut net, &format!("fan{m}_{k}"), b, *size, v);
                    net.add(&format!("fan{m}_{k}"), a, to, BranchKind::Fan { curve }, v.at.z);
                }
                None => {
                    net.add(&format!("vent{m}_{k}"), room, nodes[m], BranchKind::Orifice { area_mm2: v.area, cd: 0.61 }, v.at.z);
                }
            }
        }
    }
    for (l, (a, b, v)) in links.iter().enumerate() {
        let (ma, mb) = (members.iter().position(|x| x == a).unwrap_or(0), members.iter().position(|x| x == b).unwrap_or(0));
        net.add(&format!("link{l}"), nodes[ma], nodes[mb], BranchKind::Orifice { area_mm2: v.area, cd: 0.61 }, v.at.z);
    }
    for (m, node) in nodes.iter().enumerate() {
        net.walls.push((*node, ua[m]));
    }
    let result = flow(&net);
    let names: Vec<String> = members.iter().map(|&i| space_name(cx, &out[i])).collect();
    match result {
        Ok(r) => {
            for (m, &i) in members.iter().enumerate() {
                let e = &mut out[i];
                e.wall_ua = ua[m];
                let mut still = false;
                if let Some(n) = r.node(&format!("space{m}")) {
                    e.flow_m3h = n.inflow_m3h;
                    e.wall_w = ua[m] * (n.temp_c - amb);
                    // (Under a hundredth of what the walls take away.)
                    still = heat[m] > 0.0 && n.inflow_m3h / 3600.0 * airflow::air_density(n.temp_c) * airflow::CP_AIR < 0.01 * ua[m];
                    if heat.iter().any(|&h| h > 0.0) || e.fans > 0 || members.iter().any(|&j| j != i) {
                        e.air_c = Some(n.temp_c);
                    }
                }
                e.lines.push(format!("one of {} air spaces joined by openings between them, solved together (an air node each)", members.len()));
                if still {
                    e.lines.push(format!("next to no air passes through it (its openings are at one height, or lead nowhere), so its {} W leaves through its walls ({} W/K): one opening low and one high would carry it out", trim((heat[m] * 100.0).round() / 100.0), trim((ua[m] * 1000.0).round() / 1000.0)));
                } else if heat[m] > 0.0 {
                    e.lines.push(format!("{} W leaves through its walls ({} W/K), {} W with the air", trim((e.wall_w * 100.0).round() / 100.0), trim((ua[m] * 1000.0).round() / 1000.0), trim(((heat[m] - e.wall_w).max(0.0) * 100.0).round() / 100.0)));
                }
                for (k, v) in e.vents.clone().iter().enumerate() {
                    let name = if v.fan.is_some() { format!("fan{m}_{k}") } else { format!("vent{m}_{k}") };
                    let Some(b) = r.branch(&name) else { continue };
                    let dirn = if b.m3h > 1e-6 { "in" } else if b.m3h < -1e-6 { "out" } else { "still" };
                    let speed = if v.fan.is_some() { String::new() } else { format!(" ({} m/s)", trim((b.speed * 100.0).round() / 100.0)) };
                    e.lines.push(format!("{} at {} {dirn} {} m³/h{speed}", what(v), pt(v.at), trim((b.m3h.abs() * 100.0).round() / 100.0)));
                }
            }
            for (l, (a, b, v)) in links.iter().enumerate() {
                let Some(f) = r.branch(&format!("link{l}")) else { continue };
                let (ma, mb) = (members.iter().position(|x| x == a).unwrap_or(0), members.iter().position(|x| x == b).unwrap_or(0));
                let (from, to) = if f.m3h >= 0.0 { (ma, mb) } else { (mb, ma) };
                let line = format!(
                    "inner opening {} mm² at {} carries {} m³/h from the {} to the {} ({} m/s)",
                    trim(v.area.round()),
                    pt(v.at),
                    trim((f.m3h.abs() * 100.0).round() / 100.0),
                    names[from],
                    names[to],
                    trim((f.speed * 100.0).round() / 100.0)
                );
                out[*a].lines.push(line.clone());
                out[*b].lines.push(line);
            }
            notes.extend(r.notes.iter().cloned());
        }
        Err(err) => {
            for &i in members {
                out[i].lines.push(match &err {
                    airflow::AirflowError::Stagnant { .. } => "no way for air to flow through these joined spaces: an opening to the room at each end (or a fan)".to_string(),
                    other => format!("not solved: {other}"),
                });
            }
            for (m, &i) in members.iter().enumerate() {
                by_walls(&mut out[i], amb, ua[m]);
            }
        }
    }
}

fn tier(a: &AirRun) -> String {
    format!(
        "tier: airflow network (each space one mixed air node; openings found on a {} mm grid, up to {} mm across (wider under a fan, and up to {} mm in a flat wall when a heat source is otherwise in no enclosure); sharp-edged, Cd 0.61; the heat put into the air leaves by the openings and through the walls (films 4 and 8 W/m²K); all of it is taken to go into the inside air (of what warms the walls themselves, half), so a heatsink that reaches outside makes the real rise smaller)",
        trim((a.cell * 100.0).round() / 100.0),
        trim(2.0 * CLOSE),
        trim(2.0 * WIDE)
    )
}

/// Where a fan of `size` mm at opening `v` blows to, on its way to `to`: through what of the opening is narrower than the
/// fan itself, which its curve knows nothing of.
fn through(net: &mut Network, name: &str, to: usize, size: f64, v: &Vent) -> usize {
    // (The bore of a fan is some 95% as wide as its frame.)
    let own = std::f64::consts::FRAC_PI_4 * (0.95 * size).powi(2);
    if v.area >= 0.98 * own {
        return to;
    }
    let area_mm2 = v.area.max(1.0) / (1.0 - (v.area / own).powi(2)).sqrt();
    let mouth = net.inside(&format!("{name} opening"), 0.0);
    net.add(&format!("{name} opening"), mouth, to, BranchKind::Orifice { area_mm2, cd: 0.61 }, v.at.z);
    mouth
}

/// Conductance (W/K) from the air in an enclosure to the room through its walls: the inside
/// box's area, films of 4 W/m²K inside and 8 outside (what the heat solve uses), and the wall
/// at the part's mean thickness (twice its volume over its area, for a shell).
pub(crate) fn wall_ua(cx: &Cx, part: usize, lo: Vec3, hi: Vec3) -> f64 {
    let d = (hi - lo) * 1e-3;
    let area = 2.0 * (d.x * d.y + d.y * d.z + d.z * d.x);
    let k = super::thermal_material(cx, part).map_or(0.2, |m| m.0.k);
    let t = cx.ev.parts[part].mass_props().map_or(2.0, |p| (2.0 * p.volume / p.area.max(1e-9)).clamp(0.8, 10.0)) * 1e-3;
    area / (1.0 / 4.0 + t / k + 1.0 / 8.0)
}

/// The enclosure of a part (its walls hold it).
fn enclosure_of<'a>(a: &'a AirRun, cx: &Cx, i: usize) -> Res<&'a Enclosure> {
    // Of a part's spaces, the one with the heat in it (then the biggest).
    a.enclosures.iter().filter(|e| e.part == i).max_by(|x, y| x.heat_w.total_cmp(&y.heat_w).then(x.volume.total_cmp(&y.volume))).ok_or_else(|| {
        format!(
            "`{}` holds no enclosed air: an opening wider than {} mm ({} mm in a flat wall round a heat source or fan), or no inside space (an enclosure needs walls all round, with vents smaller than that)",
            cx.ev.parts[i].name,
            trim(2.0 * CLOSE),
            trim(2.0 * WIDE)
        )
    })
}

/// `air_rise(box)` (inside air above the room) and `airflow(box)` (air through it).
pub(crate) fn check(cx: &Cx, name: &str, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    let first = super::sole(name, args)?.ok_or_else(|| format!("`{name}` needs a part: `{name}(box)`"))?;
    let i = cx.part_arg(first)?;
    let (case, c) = cx.climate(args)?;
    let run = run(cx, &case, &c);
    let a = run.as_ref().as_ref().map_err(|e| e.clone())?;
    if let Some(w) = &a.unsaid {
        return Err(w.clone());
    }
    let e = enclosure_of(a, cx, i)?;
    let lines = if e.lines.is_empty() { String::new() } else { format!("; {}", e.lines.join("; ")) };
    let cfd = match named(args, "cfd") {
        None => false,
        Some(x) => match cx.eval(x)? {
            crate::Value::Bool(b) => b,
            other => return Err(format!("`cfd:` is `true` (a coarse flow field inside) or `false`, got {}", other.describe())),
        },
    };
    if cfd {
        if name != "airflow" {
            return Err(format!("`cfd:` goes on `airflow(…)` (flow per opening and dead air): `check airflow({}, cfd: true) >= 1 m3/h`; `{name}` comes from the network", cx.ev.parts[e.part].name));
        }
        let (q, text, off) = cfd_run(cx, a, e)?;
        return Ok(Answer::Near(q * 1e9 / 3600.0, Dim::FLOW, text, (off + a.off * q) * 1e9 / 3600.0));
    }
    if name == "airflow" {
        let inner = if e.joined.is_empty() { String::new() } else { format!(" to the room and {} into other spaces", e.joined.len()) };
        // (The air goes as the openings, or less.)
        let q = e.flow_m3h * 1e9 / 3600.0;
        return Ok(Answer::Near(q, Dim::FLOW, format!(" through {} opening(s){inner} with {} W inside{lines} [{}]", e.vents.len(), trim(e.heat_w), tier(a)), a.off * q));
    }
    // Sealed: the heat solve's lumped air (a space whose only openings lead into other spaces
    // is not sealed: the network solved it with them).
    if e.vents.is_empty() && e.joined.is_empty() {
        if c.sources.is_empty() {
            return Ok(Answer::Measure(0.0, Dim::TEMP_DELTA, format!(" (sealed, and nothing heats it: no `heat` line) [{}]", tier(a))));
        }
        let h = super::heat::run(cx, &case, &c);
        let h = h.as_ref().as_ref().map_err(|e| e.clone())?;
        let cav = h.r.cavities.iter().filter(|x| inside(x.at, e.lo, e.hi)).max_by(|x, y| x.volume.total_cmp(&y.volume)).ok_or("the heat solve found no sealed air there")?;
        return Ok(Answer::Measure(cav.temp_c - a.ambient_c, Dim::TEMP_DELTA, format!(" (sealed: no openings; its air at {} °C) [{}]", r1(cav.temp_c), h.tier_of_all())));
    }
    let t = e.air_c.unwrap_or(a.ambient_c);
    let rise = t - a.ambient_c;
    if e.air_c.is_none() && e.heat_w > 0.0 {
        return Err(format!("no air flows through `{}`, so its air keeps warming: {}", cx.ev.parts[i].name, e.lines.join("; ")));
    }
    Ok(Answer::Near(rise, Dim::TEMP_DELTA, format!(" ({} W inside, {} m³/h through it){lines} [{}]", trim(e.heat_w), trim((e.flow_m3h * 100.0).round() / 100.0), tier(a)), a.off * rise))
}

/// The coarse CFD of an enclosure (`airflow(box, cfd: true)`): potential flow on its air cells
/// (on finer ones until its flow settles), the openings by the network's laws, ploceus-sim
/// `airflow_cfd`. Returns the flow through it (m³/h), the text, and by how much the flow may be off.
fn cfd_run(cx: &Cx, a: &AirRun, e: &Enclosure) -> Res<(f64, String, f64)> {
    const CFD_CELLS: [usize; 4] = [15_000, 50_000, 160_000, 500_000];
    if !e.joined.is_empty() {
        return Err("the coarse CFD runs on one air space; this one opens into others (the network gives their flows)".into());
    }
    if e.vents.is_empty() {
        return Err(format!("`{}` is sealed: no openings, no flow for the CFD to find", cx.ev.parts[e.part].name));
    }
    // The air's cells taken together by whole numbers, fewer and fewer of them: solved again until
    // the flow no longer changes.
    let fits = |most: usize| (1..).find(|f| e.cells.len() / (f * f * f) <= most).unwrap_or(1);
    let mut tries: Vec<usize> = CFD_CELLS.iter().map(|&n| fits(n)).collect();
    tries.dedup();
    if tries.len() == 1 {
        tries.insert(0, tries[0] + 1);
    }
    let mut found: Option<(f64, String)> = None;
    let mut off = f64::INFINITY;
    let mut why = String::new();
    for f in tries {
        match cfd_on(a, e, f) {
            Ok(x) => {
                let before = found.replace(x).map(|b| b.0);
                let now = found.as_ref().map_or(0.0, |x| x.0);
                off = before.map_or(f64::INFINITY, |b| (now - b).abs());
                if off <= 0.03 * now.abs() {
                    break;
                }
            }
            // (Too coarse for its openings, or it did not come to rest: the others say.)
            Err(w) => why = w,
        }
    }
    let (q, mut text) = found.ok_or(why)?;
    if off.is_finite() {
        text += &format!("; a coarser grid says the same within {} m³/h", trim((off * 100.0).ceil() / 100.0));
    }
    Ok((q, text + "]", off))
}

/// The same with `f` of the air's cells, each way, taken as one.
fn cfd_on(a: &AirRun, e: &Enclosure, f: usize) -> Res<(f64, String)> {
    use ploceus_sim::airflow_cfd::{self as cfd, AirGrid, CfdSettings, Opening, OpeningKind};
    let n = [a.n[0].div_ceil(f), a.n[1].div_ceil(f), a.n[2].div_ceil(f)];
    let coarse = |c: usize| {
        let (i, j, k) = (c % a.n[0], (c / a.n[0]) % a.n[1], c / (a.n[0] * a.n[1]));
        (k / f * n[1] + j / f) * n[0] + i / f
    };
    let mut air = vec![false; n[0] * n[1] * n[2]];
    for &c in &e.cells {
        air[coarse(c)] = true;
    }
    let g = AirGrid { n, lo: [a.lo.x, a.lo.y, a.lo.z], cell: a.cell * f as f64, air };
    let op: Vec<Opening> = e
        .vents
        .iter()
        .enumerate()
        .map(|(k, v)| {
            let mut cells: Vec<usize> = v.cells.iter().map(|&c| coarse(c)).filter(|&c| g.air[c]).collect();
            cells.sort_unstable();
            cells.dedup();
            let kind = match &v.fan {
                Some((size, blows_in, _)) => OpeningKind::Fan { curve: super::heat::fan_curve(*size), blows_in: *blows_in },
                None => OpeningKind::Vent { area_mm2: v.area, cd: 0.61 },
            };
            Opening { name: format!("{k}"), kind, cells, z_mm: v.at.z }
        })
        .collect();
    let set = CfdSettings { room_c: a.ambient_c, inside_c: e.air_c.unwrap_or(a.ambient_c), budget: crate::sim::within(), ..CfdSettings::default() };
    let r = cfd::solve(&g, &op, &set).map_err(|w| format!("the coarse CFD did not run: {w}"))?;
    let into: f64 = r.flows.iter().map(|x| x.1.max(0.0)).sum();
    let mut parts: Vec<String> = e
        .vents
        .iter()
        .zip(r.flows.iter().zip(&r.network))
        .map(|(v, ((_, q), (_, w)))| {
            format!(
                "{} at {} {} {} m³/h (one-node network {})",
                what(v),
                pt(v.at),
                if *q > 1e-6 { "in" } else if *q < -1e-6 { "out" } else { "still" },
                trim((q.abs() * 100.0).round() / 100.0),
                trim((w.abs() * 100.0).round() / 100.0)
            )
        })
        .collect();
    parts.push(format!("air speed inside {} m/s on average", trim((r.mean_speed * 1000.0).round() / 1000.0)));
    match r.dead_zone {
        Some((ml, at)) if r.dead_share > 0.02 => parts.push(format!(
            "dead air (under a tenth of that): {}% of the volume, the biggest pocket {} ml around {}: move an opening toward it, or add one there, to sweep it",
            trim((r.dead_share * 100.0).round()),
            trim(ml.round()),
            pt(v3(at[0], at[1], at[2]))
        )),
        _ => parts.push("no dead air (everywhere moves at a tenth of the mean speed or more)".into()),
    }
    if !r.converged {
        return Err("not proven: the flow inside does not come to rest".into());
    }
    Ok((
        into,
        format!(
            " through {} opening(s): {} [tier: coarse CFD on request: potential flow (no jets, swirl or viscosity) on {} cells of {} mm, the openings by the network's orifice and fan laws with the approach speeds from the field, one air temperature",
            e.vents.len(),
            parts.join("; "),
            g.air.iter().filter(|x| **x).count(),
            trim((g.cell * 100.0).round() / 100.0)
        ),
    ))
}

/// The `airflow:` facts: each enclosure with heat or a fan, its openings and flows.
pub(crate) fn facts(cx: &Cx) -> Vec<String> {
    let mut out = Vec::new();
    for (case, c) in &cx.climates {
        if c.sources.is_empty() && c.fans.is_empty() {
            continue;
        }
        let run = run(cx, case, c);
        let label = if case == "main" { String::new() } else { format!(" (case {case})") };
        match run.as_ref() {
            Err(e) => out.push(format!("airflow{label}: not solved: {e}")),
            Ok(a) => {
                for e in a.enclosures.iter().filter(|e| e.heat_w > 0.0 || e.fans > 0) {
                    let air = e.air_c.map(|t| format!(", its air {} °C ({} K over the room)", r1(t), r1(t - a.ambient_c))).unwrap_or_default();
                    out.push(format!(
                        "airflow{label}: `{}` encloses {} ml of air with {} W in it{air}, {} m³/h through it: {} [{}]",
                        cx.ev.parts[e.part].name,
                        trim((e.volume / 1000.0).round()),
                        trim(e.heat_w),
                        trim((e.flow_m3h * 100.0).round() / 100.0),
                        e.lines.join("; "),
                        tier(a)
                    ));
                }
                out.extend(a.notes.iter().map(|n| format!("airflow{label}: {n}")));
            }
        }
    }
    out
}

#[test]
fn slab_growth_matches_clipped_neighbourhoods() {
    for n in [[1, 7, 1], [13, 9, 4], [3, 8, 12]] {
        let g = Grid { n, lo: Vec3::ZERO, cell: 1.0 };
        for r in [0, 1, 3, 5, 15] {
            for dilate in [true, false] {
                let set: Vec<_> = (0..g.len()).map(|i| (i % 97 == 0) == dilate).collect();
                let result = grow(&g, &set, r, dilate);
                for (i, &got) in result.iter().enumerate() {
                    let a = g.ijk(i);
                    let hit = (0..g.len()).any(|j| {
                        let b = g.ijk(j);
                        set[j] == dilate && (0..3).all(|k| a[k].abs_diff(b[k]) <= r)
                    });
                    assert_eq!(got, hit == dilate, "{n:?} {a:?} {r} {dilate}");
                }
            }
        }
    }
}
