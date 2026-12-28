//! Where water goes on a part: the basins it fills (each with its volume, depth and lowest
//! point), where each one spills over and what it spills into, where rain runs off the part,
//! and for basins with drain holes how long they take to empty (Torricelli orifice flow) and
//! what surface tension keeps back in small holes.
//!
//! Water falls from above and runs downhill. The part is sampled as vertical columns (the
//! air between its surfaces, column by column) and flooded from every way out in order of
//! height (priority flood), so water stands wherever every way out climbs over something; the
//! flood also records which way each spot drains, giving spill paths and run-off. Holes
//! straight through a floor are drains: the basins are found with them plugged, then drained
//! through them. Openings in side walls drain at once to their sill.
//!
//! Units: mm, mm³ (1 ml = 1000 mm³), seconds. Gravity is `down` (default -z).

use crate::solidmesh::{SolidMesh, fmt_point};
use ploceus_geom::{Vec3, v3};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

const G_MM: f64 = 9806.65; // mm/s²
/// Surface tension of water, N/m, and density, kg/m³.
const SIGMA_WATER: f64 = 0.072;
const RHO_WATER: f64 = 1000.0;

#[derive(Clone, Debug)]
pub struct WaterOptions {
    pub down: Vec3,
    /// Column spacing in mm; `None` picks about 1/200 of the part's footprint.
    pub cell: Option<f64>,
    /// The part stands on a counter (water through a hole reaches it and stays), instead of
    /// being held up (water through a hole falls away).
    pub on_counter: bool,
    /// Count what surface tension holds back above small drain holes.
    pub surface_tension: bool,
    /// Discharge coefficient of drain holes (0.61 sharp-edged, ~0.8 for a hole longer than wide).
    pub cd: f64,
    /// Shallower than this (mm) is a film, not a pool.
    pub min_depth: f64,
}

impl Default for WaterOptions {
    fn default() -> Self {
        WaterOptions { down: -Vec3::Z, cell: None, on_counter: false, surface_tension: true, cd: 0.61, min_depth: 0.2 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SpillTo {
    /// Into another basin (its index).
    Basin(usize),
    /// Off the part, last touching it near this point.
    OffPart(Vec3),
    /// Down under the part (through a gap below it).
    Under(Vec3),
}

#[derive(Clone, Debug)]
pub struct Drain {
    /// Centre of the hole, at the floor it drains.
    pub at: Vec3,
    pub area_mm2: f64,
    /// Diameter of a round hole with that area.
    pub diameter_mm: f64,
    /// Depth of water surface tension holds above it (0 when not counted).
    pub held_head_mm: f64,
}

#[derive(Clone, Debug)]
pub struct Basin {
    /// Water it holds when full (drain holes plugged), mm³.
    pub volume: f64,
    pub deepest: f64,
    /// Water surface height when full (along -down), mm, and the lowest point of its floor.
    pub level: f64,
    pub lowest: Vec3,
    /// Wetted plan area when full, mm².
    pub area: f64,
    pub lo: Vec3,
    pub hi: Vec3,
    /// Where it overflows (the lowest point of its rim) and where that water goes.
    pub sill: Vec3,
    pub spills_to: SpillTo,
    pub drains: Vec<Drain>,
    /// Seconds from full until its drains stop running; `None` without drains.
    pub drain_time_s: Option<f64>,
    /// Water left once it has drained as far as it will (all of it without drains), mm³.
    pub left: f64,
    /// Of `left`, what surface tension holds above small holes, mm³.
    pub held_by_tension: f64,
}

#[derive(Clone, Debug)]
pub struct Runoff {
    /// Middle of the edge or lip it runs off (flow-weighted), and the corners of its extent.
    pub at: Vec3,
    pub lo: Vec3,
    pub hi: Vec3,
    /// Share of the rain landing on the part that leaves here.
    pub share: f64,
    pub under: bool,
}

#[derive(Clone, Debug)]
pub struct WaterResult {
    pub basins: Vec<Basin>,
    /// Water left standing on the part after everything has drained, mm³.
    pub left: f64,
    pub runoff: Vec<Runoff>,
    pub cell: f64,
    pub notes: Vec<String>,
}

impl WaterResult {
    /// Lines for the digest.
    pub fn facts(&self, part: &str) -> Vec<String> {
        let mut out = Vec::new();
        if self.basins.is_empty() {
            out.push(format!("water on `{part}`: runs off everywhere, nothing pools"));
        } else {
            out.push(format!(
                "water on `{part}`: {} basin(s), {:.2} ml when full, {:.2} ml left after draining",
                self.basins.len(),
                self.basins.iter().map(|b| b.volume).sum::<f64>() / 1000.0,
                self.left / 1000.0
            ));
        }
        for (i, b) in self.basins.iter().enumerate() {
            let to = match &b.spills_to {
                SpillTo::Basin(j) => format!("into basin {}", j + 1),
                SpillTo::OffPart(p) => format!("off the part near {} mm", fmt_point(*p)),
                SpillTo::Under(p) => format!("down under the part near {} mm", fmt_point(*p)),
            };
            out.push(format!(
                "  basin {}: {:.2} ml, {:.1} mm deep, lowest at {} mm; overflows at {} mm {to}",
                i + 1,
                b.volume / 1000.0,
                b.deepest,
                fmt_point(b.lowest),
                fmt_point(b.sill)
            ));
            match b.drain_time_s {
                None => out.push(format!(
                    "    no drain: holds all of it; add a drain hole at its lowest point {} mm, or slope the floor to an edge",
                    fmt_point(b.lowest)
                )),
                Some(t) => {
                    let holes: Vec<String> = b.drains.iter().map(|d| format!("{:.1} mm at {}", d.diameter_mm, fmt_point(d.at))).collect();
                    let mut line = format!("    drains through {} hole(s) ({}) in {}", b.drains.len(), holes.join(", "), fmt_time(t));
                    if b.left > 1.0 {
                        line.push_str(&format!(", leaving {:.2} ml", b.left / 1000.0));
                        if b.held_by_tension > 1.0 {
                            let d = b.drains.iter().map(|d| d.diameter_mm).fold(0.0, f64::max);
                            let head = b.drains.iter().map(|d| d.held_head_mm).fold(f64::INFINITY, f64::min);
                            let d2 = (d * 2.0).max(6.0).ceil();
                            line.push_str(&format!(
                                " ({:.2} ml, {head:.1} mm deep, held by surface tension over holes this small; a {d2:.0} mm hole holds {:.1} mm, and a floor sloping down to the hole lets the rest go)",
                                b.held_by_tension / 1000.0,
                                head * d / d2
                            ));
                        }
                    }
                    out.push(line);
                }
            }
        }
        for r in self.runoff.iter().take(3) {
            out.push(format!(
                "  rain leaves {} along {}..{} mm ({:.0}%)",
                if r.under { "underneath" } else { "over the edge" },
                fmt_point(r.lo.min(r.hi)),
                fmt_point(r.hi.max(r.lo)),
                100.0 * r.share
            ));
        }
        out.extend(self.notes.iter().map(|n| format!("  note: {n}")));
        out
    }
}

fn fmt_time(t: f64) -> String {
    if t < 1.0 {
        format!("{:.2} s", t)
    } else if t < 120.0 {
        format!("{:.0} s", t)
    } else if t < 7200.0 {
        format!("{:.0} min", t / 60.0)
    } else {
        format!("{:.1} h", t / 3600.0)
    }
}

const SKY: f64 = f64::INFINITY;

/// The column map: air intervals per column, bottom up.
struct Columns {
    nx: usize,
    ny: usize,
    cell: f64,
    x0: f64,
    y0: f64,
    /// Every column's, one column after another; where each starts (and the end); and the column
    /// each is in.
    air: Vec<(f64, f64)>,
    start: Vec<usize>,
    of: Vec<u32>,
}

impl Columns {
    fn nodes(&self) -> usize {
        self.air.len()
    }
    fn cell_of(&self, node: usize) -> usize {
        self.of[node] as usize
    }
    fn at(&self, k: usize) -> &[(f64, f64)] {
        &self.air[self.start[k]..self.start[k + 1]]
    }
    fn xy(&self, k: usize) -> (f64, f64) {
        (self.x0 + (k % self.nx) as f64 * self.cell, self.y0 + (k / self.nx) as f64 * self.cell)
    }
    fn sky(&self, k: usize) -> usize {
        self.start[k + 1] - 1
    }
}

/// The columns beside column `k` of a map `nx` by `ny`.
fn beside(k: usize, nx: usize, ny: usize) -> impl Iterator<Item = usize> {
    let (i, j) = (k % nx, k / nx);
    [(i > 0, k.wrapping_sub(1)), (i + 1 < nx, k + 1), (j > 0, k.wrapping_sub(nx)), (j + 1 < ny, k + nx)].into_iter().filter(|x| x.0).map(|x| x.1)
}

struct Flood {
    level: Vec<f64>,
    /// The node each was reached from (`usize::MAX` for a way out).
    parent: Vec<usize>,
    /// Nodes in the order the flood reached them.
    order: Vec<usize>,
}

/// Priority flood from every way out through air the columns share.
fn flood(c: &Columns) -> Flood {
    let n = c.nodes();
    // The lowest first; of those as low, the last node (height and node in one number).
    let key = |v: f64, node: usize| Reverse((((v.max(-1e9) * 1e6) as i64 as u64 ^ 1 << 63) as u128) << 64 | !node as u64 as u128);
    let mut level = vec![f64::NAN; n];
    let mut parent = vec![usize::MAX; n];
    let mut order = Vec::with_capacity(n);
    let mut first = Vec::new();
    let (nx, ny) = (c.nx, c.ny);
    for k in 0..nx * ny {
        let rim = k % nx == 0 || k / nx == 0 || k % nx == nx - 1 || k / nx == ny - 1;
        for (i, &(base, _)) in c.at(k).iter().enumerate() {
            if rim || base == f64::NEG_INFINITY {
                level[c.start[k] + i] = base;
                first.push(key(base, c.start[k] + i));
            }
        }
    }
    // (Each is put in once: when it gets its level.)
    let mut heap = BinaryHeap::from(first);
    while let Some(Reverse(top)) = heap.pop() {
        let a = !(top as u64) as usize;
        order.push(a);
        let (ba, ca) = c.air[a];
        for q in beside(c.cell_of(a), nx, ny) {
            for (m, &(bb, cb)) in c.at(q).iter().enumerate() {
                let b = c.start[q] + m;
                if !level[b].is_nan() || ca.min(cb) - ba.max(bb) < 0.3 {
                    continue;
                }
                level[b] = level[a].max(ba.max(bb));
                parent[b] = a;
                heap.push(key(level[b], b));
            }
        }
    }
    Flood { level, parent, order }
}

/// Whether what stands there is a ring or a pipe rather than a vessel with drain holes, by which of
/// the columns over a grid `nx` wide have nothing in them: one opening straight through takes a
/// fifth of the room it takes up or more, or all of them together a third (a floor of honeycomb).
/// A counter is no floor to that: it lets go of its water when it is picked up, or wets the
/// counter.
pub fn is_a_ring(empty: &[bool], nx: usize) -> bool {
    let ny = empty.len() / nx;
    let mut seen: Vec<bool> = empty.iter().map(|e| !e).collect();
    // The size of the joined empty columns round `k`.
    let mut group = |k: usize| {
        let mut stack = vec![k];
        let mut size = 0;
        while let Some(k) = stack.pop() {
            if std::mem::replace(&mut seen[k], true) {
                continue;
            }
            size += 1;
            let (i, j) = (k % nx, k / nx);
            stack.extend([(i > 0, k.wrapping_sub(1)), (i + 1 < nx, k + 1), (j > 0, k.wrapping_sub(nx)), (j + 1 < ny, k + nx)].into_iter().filter(|q| q.0).map(|q| q.1));
        }
        size
    };
    // (The corner is outside: the grid goes past the part all round.)
    let outside = group(0);
    let (largest, all) = (0..empty.len()).map(&mut group).fold((0, 0), |(l, a), n| (l.max(n), a + n));
    let room = empty.len() - outside;
    largest > 0 && (5 * largest >= room || 3 * all >= room)
}

/// Analyse water on a closed mesh of one part.
pub fn analyse(mesh: &SolidMesh, opts: &WaterOptions) -> WaterResult {
    let (m, rows) = mesh.with_down(opts.down);
    let to_world = |p: Vec3| rows[0] * p.x + rows[1] * p.y + rows[2] * p.z;
    let empty = WaterResult { basins: Vec::new(), left: 0.0, runoff: Vec::new(), cell: 0.0, notes: Vec::new() };
    let Some((lo, hi)) = m.bounds() else { return empty };
    let ext = (hi.x - lo.x).max(hi.y - lo.y);
    let cell = opts.cell.unwrap_or((ext / 200.0).max(0.25));
    let (nx, ny) = (((hi.x - lo.x) / cell).ceil() as usize + 4, ((hi.y - lo.y) / cell).ceil() as usize + 4);
    // Column centres a little off round numbers, so they do not fall exactly on a wall.
    let (x0, y0) = (lo.x + (-1.5 + 0.0371) * cell, lo.y + (-1.5 + 0.0619) * cell);
    let (from, zs) = m.crossings(x0, y0, cell, nx, ny);
    let hits = |k: usize| -> &[f64] { &zs[from[k]..from[k + 1]] };
    let empty_columns: Vec<bool> = (0..nx * ny).map(|k| hits(k).is_empty()).collect();
    let under = if opts.on_counter && !is_a_ring(&empty_columns, nx) { lo.z } else { f64::NEG_INFINITY };
    // The map with the air of each column from `put`.
    let columns = |put: &dyn Fn(usize, &mut Vec<(f64, f64)>)| -> Columns {
        let (mut air, mut start, mut of) = (Vec::with_capacity(2 * nx * ny), Vec::with_capacity(nx * ny + 1), Vec::with_capacity(2 * nx * ny));
        start.push(0);
        for k in 0..nx * ny {
            put(k, &mut air);
            of.resize(air.len(), k as u32);
            start.push(air.len());
        }
        Columns { nx, ny, cell, x0, y0, air, start, of }
    };
    let column_air = |k: usize, col: &mut Vec<(f64, f64)>| {
        let h = hits(k);
        let [first, .., last] = h else {
            // (Nothing there, or one crossing: solid to nothing.)
            match h {
                [] => col.push((under, SKY)),
                _ => col.extend([(under, h[0]), (h[0], SKY)]),
            }
            return;
        };
        col.push((under, *first));
        if h.len() % 2 == 0 {
            col.extend(h[1..h.len() - 1].chunks(2).map(|p| (p[0], p[1])));
        }
        col.push((*last, SKY));
    };

    // Holes straight through: empty columns walled in by the part (not joined to the map's
    // edge through other empty columns). Each joined group is one hole.
    let is_empty = |k: usize| from[k] == from[k + 1];
    let mut hole_id = vec![usize::MAX; nx * ny];
    let mut outside = vec![false; nx * ny];
    let mut stack: Vec<usize> = (0..nx * ny).filter(|&k| (k % nx == 0 || k / nx == 0 || k % nx == nx - 1 || k / nx == ny - 1) && is_empty(k)).collect();
    for &k in &stack {
        outside[k] = true;
    }
    let nb = |k: usize| beside(k, nx, ny);
    while let Some(k) = stack.pop() {
        for q in nb(k) {
            if is_empty(q) && !outside[q] {
                outside[q] = true;
                stack.push(q);
            }
        }
    }
    let mut holes: Vec<Vec<usize>> = Vec::new();
    for k in 0..nx * ny {
        if is_empty(k) && !outside[k] && hole_id[k] == usize::MAX {
            let id = holes.len();
            let mut cells = vec![k];
            hole_id[k] = id;
            let mut i = 0;
            while i < cells.len() {
                for q in nb(cells[i]) {
                    if is_empty(q) && !outside[q] && hole_id[q] == usize::MAX {
                        hole_id[q] = id;
                        cells.push(q);
                    }
                }
                i += 1;
            }
            holes.push(cells);
        }
    }
    // Each hole's area, on a grid of its own (counted in the map's cells, a small one is up to a
    // fifth out): what is open of its cells and those round them.
    let mut hole_area: Vec<f64> = holes.iter().enumerate().map(|(h, cells)| {
        let (mut i, mut j) = ((usize::MAX, 0), (usize::MAX, 0));
        for &k in cells {
            i = (i.0.min(k % nx), i.1.max(k % nx));
            j = (j.0.min(k / nx), j.1.max(k / nx));
        }
        let (wi, wj) = (i.1 - i.0 + 3, j.1 - j.0 + 3);
        let n = (160 / wi.max(wj)).max(1);
        let fine = cell / n as f64;
        // (The middles of its cells, each of the map's cells being n of them each way.)
        let at = |o: f64, i: usize| o + (i as f64 - 1.5) * cell + 0.5 * fine;
        let (from, _) = m.crossings(at(x0, i.0), at(y0, j.0), fine, wi * n, wj * n);
        let mine = |c: usize| {
            let k = (j.0 - 1 + c / (wi * n) / n) * nx + i.0 - 1 + c % (wi * n) / n;
            hole_id[k] == h || (hole_id[k] == usize::MAX && !outside[k] && nb(k).any(|q| hole_id[q] == h))
        };
        (0..wi * n * wj * n).filter(|&c| from[c] == from[c + 1] && mine(c)).count() as f64 * fine * fine
    }).collect();
    // Holes of one size are told alike, or the largest by a hair would seem to run on alone.
    let mut by_area: Vec<usize> = (0..holes.len()).collect();
    by_area.sort_by(|&a, &b| hole_area[a].total_cmp(&hole_area[b]).then(a.cmp(&b)));
    let mut rest = &by_area[..];
    while let Some(&first) = rest.first() {
        let n = rest.iter().take_while(|&&h| hole_area[h] <= 1.02 * hole_area[first]).count();
        let mean = rest[..n].iter().map(|&h| hole_area[h]).sum::<f64>() / n as f64;
        rest[..n].iter().for_each(|&h| hole_area[h] = mean);
        rest = &rest[n..];
    }
    // Plug each hole at the lowest top surface around it.
    let mut plug = vec![f64::INFINITY; holes.len()];
    for (h, cells) in holes.iter().enumerate() {
        for &k in cells {
            for q in nb(k) {
                if let Some(&top) = hits(q).last() {
                    plug[h] = plug[h].min(top);
                }
            }
        }
    }
    let open = columns(&column_air);
    // (With no hole through it, both are one.)
    let shut = (!holes.is_empty()).then(|| columns(&|k, col| if hole_id[k] != usize::MAX { col.push((plug[hole_id[k]], SKY)) } else { column_air(k, col) }));
    let plugged = shut.as_ref().unwrap_or(&open);
    let mut floods = crate::pool::map(1 + shut.is_some() as usize, |i| flood(if i == 0 { &open } else { plugged }));
    let own = shut.is_some().then(|| floods.pop().expect("two"));
    let fb = floods.pop().expect("one at least");
    let fa = own.as_ref().unwrap_or(&fb);

    // Depth of standing water in a node: up to its level, or to the ceiling over it (under a
    // can's shoulder, in its spout).
    let ends = |c: &Columns, s: usize| -> (f64, f64) { c.air[s] };
    let depth = |c: &Columns, f: &Flood, s: usize| -> f64 {
        let (base, top) = ends(c, s);
        if f.level[s].is_nan() || base == f64::NEG_INFINITY { 0.0 } else { (f.level[s].min(top) - base).max(0.0) }
    };
    // The same air with the holes open.
    let opened = |s: usize| -> usize {
        let k = plugged.cell_of(s);
        if hole_id[k] != usize::MAX { open.sky(k) } else { open.start[k] + s - plugged.start[k] }
    };
    let on_part = |k: usize| !is_empty(k) || hole_id[k] != usize::MAX;
    let wet: Vec<bool> = (0..plugged.nodes()).map(|s| on_part(plugged.cell_of(s)) && depth(plugged, fa, s) > opts.min_depth).collect();
    // Basins: joined wet air.
    let mut basin_of = vec![usize::MAX; plugged.nodes()];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for k in 0..plugged.nodes() {
        if wet[k] && basin_of[k] == usize::MAX {
            let id = groups.len();
            let mut cells = vec![k];
            basin_of[k] = id;
            let mut i = 0;
            while i < cells.len() {
                let (ba, ca) = ends(plugged, cells[i]);
                for c in nb(plugged.cell_of(cells[i])) {
                    for (m, &(bb, cb)) in plugged.at(c).iter().enumerate() {
                        let q = plugged.start[c] + m;
                        if wet[q] && basin_of[q] == usize::MAX && ca.min(cb) - ba.max(bb) >= 0.3 {
                            basin_of[q] = id;
                            cells.push(q);
                        }
                    }
                }
                i += 1;
            }
            groups.push(cells);
        }
    }
    let a_cell = cell * cell;
    let st = if opts.surface_tension { 4.0 * SIGMA_WATER / (RHO_WATER * 9.80665) * 1e6 } else { 0.0 }; // m² to mm²: head (mm) = st / d (mm)
    let mut basins = Vec::new();
    let mut notes = Vec::new();
    let mut total_left = 0.0;
    for (bi, cells) in groups.iter().enumerate() {
        let mut volume = 0.0;
        let mut deepest = 0.0;
        let mut level = f64::NEG_INFINITY;
        let mut lowest = (f64::INFINITY, 0usize);
        let (mut blo, mut bhi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        let mut floors = Vec::with_capacity(cells.len());
        for &k in cells {
            let d = depth(plugged, fa, k);
            let (base, top) = ends(plugged, k);
            let (x, y) = plugged.xy(plugged.cell_of(k));
            volume += d * a_cell;
            if d > deepest {
                deepest = d;
            }
            level = level.max(fa.level[k]);
            if base < lowest.0 {
                lowest = (base, k);
            }
            blo = blo.min(v3(x, y, base));
            bhi = bhi.max(v3(x, y, base + d));
            floors.push((base, top));
        }
        let (lx, ly) = plugged.xy(plugged.cell_of(lowest.1));
        // The sill: where the flood first came into this basin from outside it.
        let mut sill = (f64::INFINITY, usize::MAX);
        for &k in cells {
            let p = fa.parent[k];
            if p != usize::MAX {
                if basin_of[p] != bi && fa.level[p] < sill.0 + 1e-9 {
                    sill = (fa.level[p].max(level), p);
                }
            }
        }
        let (sill_at, spills_to) = if sill.1 == usize::MAX {
            let p = v3(lx, ly, level);
            (p, SpillTo::OffPart(p))
        } else {
            let sk = plugged.cell_of(sill.1);
            let (sx, sy) = plugged.xy(sk);
            let sill_at = v3(sx, sy, level);
            // Follow the drainage tree from the sill to a way out or another basin.
            let mut node = sill.1;
            let mut last_on_part = sill_at;
            let mut to = None;
            while node != usize::MAX {
                let k = plugged.cell_of(node);
                if basin_of[node] != usize::MAX && basin_of[node] != bi {
                    to = Some(SpillTo::Basin(basin_of[node]));
                    break;
                }
                if on_part(k) {
                    let (x, y) = plugged.xy(k);
                    last_on_part = v3(x, y, plugged.air[node].0.max(lo.z));
                }
                if fa.parent[node] == usize::MAX {
                    // A way out in a column of the part is the air under it; else off its edge.
                    to = Some(if on_part(k) { SpillTo::Under(last_on_part) } else { SpillTo::OffPart(last_on_part) });
                    break;
                }
                node = fa.parent[node];
            }
            (sill_at, to.unwrap_or(SpillTo::OffPart(last_on_part)))
        };
        // Drain holes inside the basin.
        let mut hole_ids: Vec<usize> = cells.iter().map(|&s| hole_id[plugged.cell_of(s)]).filter(|&h| h != usize::MAX).collect();
        hole_ids.sort_unstable();
        hole_ids.dedup();
        let mut drains = Vec::new();
        let mut hole_z = Vec::new();
        for &h in &hole_ids {
            // A hole draining onto the counter under the part only drains if water can get
            // away there: the open flood says whether it does.
            let k0 = holes[h][0];
            let s = open.sky(k0);
            let escapes = !fb.level[s].is_nan() && fb.level[s] <= plug[h] - opts.min_depth;
            if !escapes {
                notes.push(format!(
                    "the hole near {} mm reaches the counter under the part and the water cannot get away there: raise the part on feet so it drains",
                    fmt_point(to_world(v3(open.xy(k0).0, open.xy(k0).1, plug[h])))
                ));
                continue;
            }
            let area = hole_area[h];
            let (sx, sy) = holes[h].iter().fold((0.0, 0.0), |(a, b), &k| (a + open.xy(k).0, b + open.xy(k).1));
            let c = v3(sx / holes[h].len() as f64, sy / holes[h].len() as f64, plug[h]);
            let d = (4.0 * area / std::f64::consts::PI).sqrt();
            drains.push(Drain { at: to_world(c), area_mm2: area, diameter_mm: d, held_head_mm: st / d });
            hole_z.push(plug[h]);
        }
        // Water left: the open flood (side openings and holes drain), raised to what
        // surface tension holds over the drain holes.
        let cap_level = drains.iter().zip(&hole_z).map(|(d, z)| z + d.held_head_mm).fold(f64::INFINITY, f64::min);
        let mut left = 0.0;
        let mut by_tension = 0.0;
        let mut end_level = f64::NEG_INFINITY;
        for &k in cells {
            let (base, top) = ends(plugged, k);
            let full = fa.level[k].min(top);
            let open_d = depth(&open, &fb, opened(k));
            let open_level = if open_d > opts.min_depth { base + open_d } else { base };
            let held = if drains.is_empty() { full } else { open_level.max(cap_level.min(full)) };
            if open_d > opts.min_depth {
                end_level = end_level.max(open_level);
            }
            left += (held - base).max(0.0) * a_cell;
            if !drains.is_empty() {
                by_tension += (held - open_level).max(0.0) * a_cell;
            }
        }
        let drain_time_s = (!drains.is_empty()).then(|| {
            let z_stop = cap_level.max(end_level).min(level);
            drain_time(&floors, a_cell, level, z_stop, &drains, &hole_z, opts.cd)
        });
        total_left += left;
        basins.push(Basin {
            volume,
            deepest,
            level,
            lowest: to_world(v3(lx, ly, lowest.0)),
            area: {
                // (Seen from above: a cell once, however many pools it has over each other.)
                let mut at: Vec<usize> = cells.iter().map(|&s| plugged.cell_of(s)).collect();
                at.sort_unstable();
                at.dedup();
                at.len() as f64 * a_cell
            },
            lo: to_world(blo),
            hi: to_world(bhi),
            sill: to_world(sill_at),
            spills_to: match spills_to {
                SpillTo::OffPart(p) => SpillTo::OffPart(to_world(p)),
                SpillTo::Under(p) => SpillTo::Under(to_world(p)),
                b => b,
            },
            drains,
            drain_time_s,
            left,
            held_by_tension: by_tension,
        });
    }

    // Run-off: rain on each column of the part follows the drainage tree (with holes open)
    // to a way out.
    let n = open.nodes();
    let mut flow = vec![0.0; n];
    let mut rain = 0.0;
    for k in 0..nx * ny {
        if on_part(k) {
            flow[open.sky(k)] += 1.0;
            rain += 1.0;
        }
    }
    // Where it leaves the part: a node on the part whose water next goes off it (or is a way
    // out itself: the air under a part held up).
    let mut exits: Vec<(Vec3, f64, bool)> = Vec::new();
    for &a in fb.order.iter().rev() {
        let k = open.cell_of(a);
        let p = fb.parent[a];
        let leaves = on_part(k) && (p == usize::MAX || !on_part(open.cell_of(p)));
        if leaves && flow[a] > 0.0 {
            let (x, y) = open.xy(k);
            let base = open.air[a].0;
            let under = a != open.sky(k) || hole_id[k] != usize::MAX;
            let z = if base.is_finite() { base } else { hits(k).first().copied().unwrap_or(lo.z) };
            exits.push((v3(x, y, z), flow[a], under));
        } else if p != usize::MAX {
            flow[p] += flow[a];
        }
    }
    // Group exits that touch (single linkage, two cells apart in 3D): one group is one edge
    // or lip the rain runs off.
    let n_ex = exits.len();
    let mut group: Vec<usize> = (0..n_ex).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    let reach = 2.01 * cell;
    let mut by_x: Vec<usize> = (0..n_ex).collect();
    by_x.sort_by(|&i, &j| exits[i].0.x.total_cmp(&exits[j].0.x));
    for a in 0..n_ex {
        for b in a + 1..n_ex {
            let (i, j) = (by_x[a], by_x[b]);
            if exits[j].0.x - exits[i].0.x > reach {
                break;
            }
            if exits[i].2 == exits[j].2 && (exits[i].0 - exits[j].0).length() <= reach {
                let (ri, rj) = (root(&mut group, i), root(&mut group, j));
                group[ri] = rj;
            }
        }
    }
    let mut sums: std::collections::BTreeMap<usize, (Vec3, f64, Vec3, Vec3, bool)> = std::collections::BTreeMap::new();
    for i in 0..n_ex {
        let r = root(&mut group, i);
        let (p, w, u) = exits[i];
        let e = sums.entry(r).or_insert((Vec3::ZERO, 0.0, p, p, u));
        e.0 += p * w;
        e.1 += w;
        e.2 = e.2.min(p);
        e.3 = e.3.max(p);
    }
    let mut groups_r: Vec<(Vec3, f64, Vec3, Vec3, bool)> = sums.into_values().collect();
    groups_r.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut runoff: Vec<Runoff> = Vec::new();
    for g in groups_r.into_iter().take(5) {
        if rain > 0.0 && g.1 / rain > 0.01 {
            runoff.push(Runoff { at: to_world(g.0 / g.1), lo: to_world(g.2), hi: to_world(g.3), share: g.1 / rain, under: g.4 });
        }
    }
    if (0..nx * ny).any(|k| hits(k).len() % 2 == 1) {
        notes.push("some columns crossed the surface an odd number of times (an edge or an open mesh); they were read as solid between".into());
    }
    WaterResult { basins, left: total_left, runoff, cell, notes }
}

/// Time to fall from `from` to `to` (water surface heights) through the drains, with the
/// basin's plan area at each height from its floor heights. Torricelli: each hole passes
/// `cd · a · √(2 g (h − held))` while its head is above what surface tension holds.
fn drain_time(floors: &[(f64, f64)], a_cell: f64, from: f64, to: f64, drains: &[Drain], hole_z: &[f64], cd: f64) -> f64 {
    if from <= to {
        return 0.0;
    }
    // Open water at a height: the floors below it less the ceilings below it.
    let sorted = |v: &dyn Fn(&(f64, f64)) -> f64| {
        let mut v: Vec<f64> = floors.iter().map(v).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let (from_z, to_z) = (sorted(&|f| f.0), sorted(&|f| f.1));
    let area_at = |z: f64| (from_z.partition_point(|&f| f < z) - to_z.partition_point(|&f| f < z)) as f64 * a_cell;
    let q_at = |z: f64| -> f64 {
        drains.iter().zip(hole_z).map(|(d, &hz)| {
            let h = z - hz - d.held_head_mm;
            if h > 0.0 { cd * d.area_mm2 * (2.0 * G_MM * h).sqrt() } else { 0.0 }
        }).sum()
    };
    // Steps in s = √(z − to), so the flow ∝ √head near the end stays smooth: dz = 2 s ds.
    let s_max = (from - to).sqrt();
    let steps = 2000;
    let ds = s_max / steps as f64;
    let mut t = 0.0;
    for i in 0..steps {
        let s = (i as f64 + 0.5) * ds;
        let z = to + s * s;
        let q = q_at(z);
        if q <= 0.0 {
            return f64::INFINITY;
        }
        t += area_at(z) * 2.0 * s * ds / q;
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prismatic_drain_is_torricelli() {
        // Area A, one hole a at z = 0, from 10 mm: t = A / (cd a) √(2 H / g).
        let floors = vec![(0.0, SKY); 400];
        let d = Drain { at: Vec3::ZERO, area_mm2: 4.0, diameter_mm: 2.26, held_head_mm: 0.0 };
        let t = drain_time(&floors, 1.0, 10.0, 0.0, &[d], &[0.0], 0.6);
        let exact = 400.0 / (0.6 * 4.0) * (2.0 * 10.0 / G_MM).sqrt();
        assert!((t - exact).abs() < 1e-3 * exact, "{t} vs {exact}");
    }
}
