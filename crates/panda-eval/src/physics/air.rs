//! Airflow: enclosures and their vents found from the geometry, fans from `fan` lines (or
//! reference parts named like a fan over an opening), and the panda-sim network model of
//! rooms, openings and fans: the flow through each enclosure and how far its air warms.
//!
//! Finding the vents: the made parts are voxelised and closed (dilated, then eroded) by
//! `CLOSE` mm. Air the closed solid seals in is an enclosure's inside; the cells the closing
//! filled that touch both that inside and the room are its openings, each measured across
//! (its cells seen along the axis it runs through) and at its height (for the chimney effect).
//! Openings wider than twice `CLOSE` are not closed, so a box with an open top is open, not
//! an enclosure.

use super::{Answer, Climate, Cx, Res, named, positional, pt, r1};
use panda_geom::{Vec3, v3};
use panda_lang::units::{Dim, trim};
use panda_sim::airflow::{self, BranchKind, Network};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Openings up to twice this across (mm) count as vents.
const CLOSE: f64 = 8.0;
/// Most cells in the vent-finding grid.
const MAX_CELLS: f64 = 1.5e6;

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
}

pub(crate) struct AirRun {
    pub enclosures: Vec<Enclosure>,
    pub cell: f64,
    pub ambient_c: f64,
    pub notes: Vec<String>,
}

/// The enclosures and vents of the made parts (no heat or fans yet), kept between builds by
/// the meshes they were found from.
#[derive(Clone)]
struct Geometry {
    enclosures: Vec<(usize, Vec3, Vec3, f64, Vec<Vent>)>,
    cell: f64,
}

type GeoCache = Mutex<HashMap<u64, Geometry>>;

fn geo_cache() -> &'static GeoCache {
    static C: OnceLock<GeoCache> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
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

/// Dilate (or erode) a voxel set by `r` cells with a cube, axis by axis.
fn grow(g: &Grid, set: &[bool], r: usize, dilate: bool) -> Vec<bool> {
    let mut cur = set.to_vec();
    for axis in 0..3 {
        let n = g.n[axis];
        let stride = match axis {
            0 => 1,
            1 => g.n[0],
            _ => g.n[0] * g.n[1],
        };
        let mut next = cur.clone();
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut line = vec![0u32; n + 1];
        for jb in 0..g.n[b] {
            for ia in 0..g.n[a] {
                let mut base = [0usize; 3];
                base[a] = ia;
                base[b] = jb;
                let start = g.idx(base[0], base[1], base[2]);
                for t in 0..n {
                    let v = cur[start + t * stride];
                    line[t + 1] = line[t] + if v == dilate { 1 } else { 0 };
                }
                for t in 0..n {
                    let (lo, hi) = (t.saturating_sub(r), (t + r).min(n - 1));
                    let hits = line[hi + 1] - line[lo];
                    next[start + t * stride] = if dilate { hits > 0 } else { hits == 0 };
                }
            }
        }
        cur = next;
    }
    cur
}

/// `plugs`: boxes over openings a fan covers that are too wide for the closing (a 38 mm hole
/// for a 40 mm fan): their empty cells are closed like a vent's, so the space behind them is
/// still an enclosure, with that opening one vent.
fn geometry(cx: &Cx, plugs: &[(Vec3, Vec3)]) -> Option<Geometry> {
    let made: Vec<usize> = (0..cx.ev.parts.len()).filter(|&i| !cx.ev.parts[i].reference && cx.ev.parts[i].body.is_some()).collect();
    if made.is_empty() {
        return None;
    }
    let meshes: Vec<(usize, std::rc::Rc<panda_kernel::Mesh>)> = made.iter().filter_map(|&i| Some((i, cx.mesh(i)?))).collect();
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (i, m) in &meshes {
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
        h.finish()
    };
    if let Some(g) = geo_cache().lock().ok().and_then(|c| c.get(&key).cloned()) {
        return Some(g);
    }
    let (mut lo, mut hi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
    for (_, m) in &meshes {
        for p in &m.positions {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    let ext = hi - lo;
    let mut cell = 0.5f64;
    let cells = |c: f64| {
        let r = (CLOSE / c).ceil() + 3.0;
        (ext.x / c + 2.0 * r) * (ext.y / c + 2.0 * r) * (ext.z / c + 2.0 * r)
    };
    while cells(cell) > MAX_CELLS {
        cell *= 1.1;
    }
    let r = (CLOSE / cell).ceil() as usize;
    let pad = r + 3;
    let g = Grid {
        n: [(ext.x / cell).ceil() as usize + 2 * pad, (ext.y / cell).ceil() as usize + 2 * pad, (ext.z / cell).ceil() as usize + 2 * pad],
        lo: lo - v3(pad as f64, pad as f64, pad as f64) * cell,
        cell,
    };
    // Solid cells and which part owns them; thin walls keep the cell their middle is in.
    let mut owner = vec![u16::MAX; g.len()];
    for (pi, (_, m)) in meshes.iter().enumerate() {
        for axis in [2usize, 0, 1] {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            let comp = |v: Vec3, i: usize| [v.x, v.y, v.z][i];
            let turned = panda_sim::solidmesh::SolidMesh::new(m.positions.iter().map(|&q| v3(comp(q, a), comp(q, b), comp(q, axis))).collect(), m.triangles.clone());
            let cols = turned.column_crossings(comp(g.lo, a) + 0.5 * cell, comp(g.lo, b) + 0.5 * cell, cell, g.n[a], g.n[b]);
            let lo_h = comp(g.lo, axis);
            for jb in 0..g.n[b] {
                for ia in 0..g.n[a] {
                    for (za, zb) in panda_sim::solidmesh::solid_intervals(&cols[jb * g.n[a] + ia]) {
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
                                    owner[at(k)] = pi as u16;
                                }
                            }
                            continue;
                        }
                        let k = (((za + zb) / 2.0 - lo_h) / cell).floor();
                        if k >= 0.0 && (k as usize) < g.n[axis] && zb - za > 1e-9 {
                            let c = at(k as usize);
                            if owner[c] == u16::MAX {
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
    for (l, u) in plugs {
        for c in 0..g.len() {
            if !closed[c] && inside(g.centre(c), *l, *u) {
                closed[c] = true;
            }
        }
    }
    // The room: flood from the grid's edge through cells the closing left empty.
    const UNSET: u32 = u32::MAX;
    const ROOM: u32 = u32::MAX - 1;
    let mut air = vec![UNSET; g.len()];
    let mut stack = Vec::new();
    for c in 0..g.len() {
        let [i, j, k] = g.ijk(c);
        if (i == 0 || j == 0 || k == 0 || i + 1 == g.n[0] || j + 1 == g.n[1] || k + 1 == g.n[2]) && !closed[c] {
            air[c] = ROOM;
            stack.push(c);
        }
    }
    while let Some(c) = stack.pop() {
        for (d, _) in g.neighbours(c).into_iter().flatten() {
            if !closed[d] && air[d] == UNSET {
                air[d] = ROOM;
                stack.push(d);
            }
        }
    }
    // Inside spaces: empty cells the room does not reach.
    let mut spaces: Vec<(Vec<usize>, Vec3, Vec3)> = Vec::new();
    for c in 0..g.len() {
        if closed[c] || air[c] != UNSET {
            continue;
        }
        let id = spaces.len() as u32;
        let mut cells = Vec::new();
        air[c] = id;
        stack.push(c);
        while let Some(a) = stack.pop() {
            cells.push(a);
            for (d, _) in g.neighbours(a).into_iter().flatten() {
                if !closed[d] && air[d] == UNSET {
                    air[d] = id;
                    stack.push(d);
                }
            }
        }
        let (mut l, mut h) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        for &a in &cells {
            let p = g.centre(a);
            l = l.min(p);
            h = h.max(p);
        }
        let half = v3(cell, cell, cell) * 0.5;
        spaces.push((cells, l - half, h + half));
    }
    // Openings: cells the closing filled, grouped, that touch an inside space and the room.
    let plug: Vec<bool> = (0..g.len()).map(|c| closed[c] && !solid[c]).collect();
    let mut seen = vec![false; g.len()];
    let mut vents: Vec<(u32, Vent)> = Vec::new();
    for c in 0..g.len() {
        if !plug[c] || seen[c] {
            continue;
        }
        let mut comp = Vec::new();
        seen[c] = true;
        stack.push(c);
        let mut inside: Option<u32> = None;
        let mut room = false;
        let mut by_axis = [0usize; 3];
        let mut walls: HashMap<u16, usize> = HashMap::new();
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
                } else if air[d] != UNSET {
                    inside = Some(air[d]);
                    by_axis[ax] += 1;
                }
            }
        }
        let (Some(space), true) = (inside, room) else { continue };
        let axis = (0..3).max_by_key(|&k| by_axis[k]).unwrap_or(2);
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut proj = std::collections::HashSet::new();
        let mut sum = Vec3::ZERO;
        for &x in &comp {
            let q = g.ijk(x);
            proj.insert((q[a], q[b]));
            sum += g.centre(x);
        }
        let at = sum / comp.len() as f64;
        let wall = walls.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or(0) as usize;
        let part = meshes.get(wall).map_or(made[0], |m| m.0);
        let area = proj.len() as f64 * cell * cell;
        // A crevice of a cell or two between parts is not a vent.
        if area < 2.0 * cell * cell {
            continue;
        }
        vents.push((space, Vent { area, at, axis, part, face: super::face_near(cx, part, at), fan: None }));
    }
    let mut enclosures = Vec::new();
    for (si, (cells, l, h)) in spaces.iter().enumerate() {
        let volume = cells.len() as f64 * cell.powi(3);
        // A crumb of air between two parts is not an enclosure.
        if volume < 2000.0 {
            continue;
        }
        // The part whose walls hold it: the one owning most solid cells next to its air.
        let mut count: HashMap<u16, usize> = HashMap::new();
        for &a in cells {
            for (d, _) in g.neighbours(a).into_iter().flatten() {
                if solid[d] {
                    *count.entry(owner[d]).or_default() += 1;
                }
            }
        }
        let w = count.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or(0) as usize;
        let part = meshes.get(w).map_or(made[0], |m| m.0);
        let vs: Vec<Vent> = vents.iter().filter(|(s, _)| *s as usize == si).map(|(_, v)| v.clone()).collect();
        enclosures.push((part, *l, *h, volume, vs));
    }
    let geo = Geometry { enclosures, cell };
    if let Ok(mut c) = geo_cache().lock() {
        if c.len() > 64 {
            c.clear();
        }
        c.insert(key, geo.clone());
    }
    Some(geo)
}

/// Where a source's heat is (for which enclosure it warms).
fn source_at(cx: &Cx, s: &super::Source) -> Vec3 {
    match s.region {
        panda_sim::thermal::Region::Box { lo, hi } => (lo + hi) * 0.5,
        panda_sim::thermal::Region::Sphere { center, .. } => center,
        panda_sim::thermal::Region::Whole => cx.ev.parts[s.part].body.as_ref().and_then(|b| b.bounds()).map_or(Vec3::ZERO, |(l, h)| (l + h) * 0.5),
    }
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
    for p in cx.ev.parts.iter().filter(|p| p.reference && p.name.to_ascii_lowercase().contains("fan")) {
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

fn solve(cx: &Cx, c: &Climate) -> Res<AirRun> {
    let geo = geometry(cx, &[]).ok_or("no made parts")?;
    let plugs = fan_plugs(cx, c, &geo);
    let geo = if plugs.is_empty() { geo } else { geometry(cx, &plugs).unwrap_or(geo) };
    let amb = c.ambient_c();
    let mut notes = Vec::new();
    let mut out = Vec::new();
    // Fans: each `fan` line goes in the opening nearest it.
    let mut fans: Vec<(Vec3, f64, bool, String)> = c.fans.iter().map(|f| (f.at, f.size_mm, f.blows_in, format!("`{}`", f.text))).collect();
    // Reference parts named like a fan, over an opening: a fan blowing in (assumed).
    for (i, p) in cx.ev.parts.iter().enumerate() {
        if !p.reference || !p.name.to_ascii_lowercase().contains("fan") {
            continue;
        }
        let Some((l, h)) = p.body.as_ref().and_then(|b| b.bounds()) else { continue };
        let g = v3(3.0, 3.0, 3.0);
        for (_, _, _, _, vents) in &geo.enclosures {
            if let Some(v) = vents.iter().find(|v| inside(v.at, l - g, h + g)) {
                let d = h - l;
                let size = [d.x, d.y, d.z].iter().enumerate().filter(|(k, _)| *k != v.axis).map(|(_, x)| *x).fold(0.0, f64::max);
                let size = super::heat::FANS.iter().map(|f| f.0).min_by(|a, b| (a - size).abs().total_cmp(&(b - size).abs())).unwrap_or(40.0);
                if !fans.iter().any(|f| f.0.distance(v.at) < size) {
                    fans.push((v.at, size, true, format!("reference part `{}` (assumed blowing in; set it with `fan {} mm on <faces> toward <dir>`)", cx.ev.parts[i].name, trim(size))));
                }
            }
        }
    }
    let mut placed = vec![false; fans.len()];
    for (part, lo, hi, volume, vents) in &geo.enclosures {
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
                vents[j].fan = Some((f.1, f.2, f.3.clone()));
                for q in under.into_iter().rev() {
                    vents.remove(q);
                }
                placed[k] = true;
            }
        }
        let heat_w: f64 = c.sources.iter().filter(|s| inside(source_at(cx, s), *lo, *hi)).map(|s| s.watts).sum();
        let nfans = vents.iter().filter(|v| v.fan.is_some()).count();
        let mut e = Enclosure { part: *part, lo: *lo, hi: *hi, volume: *volume, vents, fans: nfans, heat_w, air_c: None, flow_m3h: 0.0, wall_w: 0.0, wall_ua: 0.0, lines: Vec::new() };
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
                        net.add(&format!("fan{k}"), a, b, BranchKind::Fan { curve }, z);
                    }
                    None => {
                        net.add(&format!("vent{k}"), room, inn, BranchKind::Orifice { area_mm2: v.area, cd: 0.61 }, z);
                    }
                }
            }
            net
        };
        let rise_of = |q: f64| airflow::solve(&net_for(q)).ok().and_then(|r| r.node("inside").map(|n| n.temp_c - amb)).unwrap_or(0.0);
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
        match airflow::solve(&net) {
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
                    let what = match &v.fan {
                        Some((size, blows_in, src)) => format!("{} mm fan ({src}, {})", trim(*size), if *blows_in { "in" } else { "out" }),
                        None => format!("opening {} mm²", trim(v.area.round())),
                    };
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
            Err(airflow::AirflowError::Stagnant { .. }) => {
                e.lines.push(format!("{} opening(s) but no way for air to flow through: add a second opening higher up (the warm air leaves at the top, cool air comes in low) or a fan", e.vents.len()));
            }
            Err(err) => e.lines.push(format!("not solved: {err}")),
        }
        out.push(e);
    }
    for (k, f) in fans.iter().enumerate() {
        if !placed[k] {
            notes.push(format!("{} is not over an opening of an enclosure: cut the opening it blows through (a grille `through wall`) where it sits, near {}", f.3, pt(f.0)));
        }
    }
    Ok(AirRun { enclosures: out, cell: geo.cell, ambient_c: amb, notes })
}

fn tier(a: &AirRun) -> String {
    format!(
        "tier: airflow network (each space one mixed air node; openings found on a {} mm grid, up to {} mm across (wider under a fan); sharp-edged, Cd 0.61; the heat put into the air leaves by the openings and through the walls (films 4 and 8 W/m²K))",
        trim((a.cell * 100.0).round() / 100.0),
        trim(2.0 * CLOSE)
    )
}

/// Conductance (W/K) from the air in an enclosure to the room through its walls: the inside
/// box's area, films of 4 W/m²K inside and 8 outside (what the heat solve uses), and the wall
/// at the part's mean thickness (twice its volume over its area, for a shell).
pub(crate) fn wall_ua(cx: &Cx, part: usize, lo: Vec3, hi: Vec3) -> f64 {
    let d = (hi - lo) * 1e-3;
    let area = 2.0 * (d.x * d.y + d.y * d.z + d.z * d.x);
    let (m, _) = super::thermal_material(cx, part);
    let t = cx.ev.parts[part].mass_props().map_or(2.0, |p| (2.0 * p.volume / p.area.max(1e-9)).clamp(0.8, 10.0)) * 1e-3;
    area / (1.0 / 4.0 + t / m.k + 1.0 / 8.0)
}

/// The enclosure of a part (its walls hold it).
fn enclosure_of<'a>(a: &'a AirRun, cx: &Cx, i: usize) -> Res<&'a Enclosure> {
    a.enclosures.iter().filter(|e| e.part == i).max_by(|x, y| x.volume.total_cmp(&y.volume)).ok_or_else(|| {
        format!(
            "`{}` holds no enclosed air: an opening wider than {} mm, or no inside space (an enclosure needs walls all round, with vents smaller than that)",
            cx.ev.parts[i].name,
            trim(2.0 * CLOSE)
        )
    })
}

/// `air_rise(box)` (inside air above the room) and `airflow(box)` (air through it).
pub(crate) fn check(cx: &Cx, name: &str, args: &[panda_lang::ast::Arg]) -> Res<Answer> {
    let first = positional(args).into_iter().next().ok_or_else(|| format!("`{name}` needs a part: `{name}(box)`"))?;
    let i = cx.part_arg(first)?;
    let (case, c) = cx.climate(args)?;
    let run = run(cx, &case, &c);
    let a = run.as_ref().as_ref().map_err(|e| e.clone())?;
    let e = enclosure_of(a, cx, i)?;
    let _ = named;
    let lines = if e.lines.is_empty() { String::new() } else { format!("; {}", e.lines.join("; ")) };
    if name == "airflow" {
        return Ok(Answer::Measure(e.flow_m3h * 1e9 / 3600.0, Dim::FLOW, format!(" through {} opening(s) with {} W inside{lines} [{}]", e.vents.len(), trim(e.heat_w), tier(a))));
    }
    // Sealed: the heat solve's lumped air.
    if e.vents.is_empty() {
        if c.sources.is_empty() {
            return Ok(Answer::Measure(0.0, Dim::TEMP_DELTA, format!(" (sealed, and nothing heats it: no `heat` line) [{}]", tier(a))));
        }
        let h = super::heat::run(cx, &case, &c);
        let h = h.as_ref().as_ref().map_err(|e| e.clone())?;
        let cav = h.r.cavities.iter().filter(|x| inside(x.at, e.lo, e.hi)).max_by(|x, y| x.volume.total_cmp(&y.volume)).ok_or("the heat solve found no sealed air there")?;
        return Ok(Answer::Measure(cav.temp_c - a.ambient_c, Dim::TEMP_DELTA, format!(" (sealed: no openings; its air at {} °C) [{}]", r1(cav.temp_c), h.tier())));
    }
    let t = e.air_c.unwrap_or(a.ambient_c);
    let rise = t - a.ambient_c;
    if e.air_c.is_none() && e.heat_w > 0.0 {
        return Err(format!("no air flows through `{}`, so its air keeps warming: {}", cx.ev.parts[i].name, e.lines.join("; ")));
    }
    Ok(Answer::Measure(rise, Dim::TEMP_DELTA, format!(" ({} W inside, {} m³/h through it){lines} [{}]", trim(e.heat_w), trim((e.flow_m3h * 100.0).round() / 100.0), tier(a))))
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
