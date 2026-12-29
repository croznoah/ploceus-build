//! Light cores without huge B-reps: `core = cut gyroid(cell: 10, wall: 0.8, skin: 1.6)`.
//!
//! The part's B-rep keeps its exact outside. The core is a field: the part's inside deeper than
//! the skin, where the pattern (a gyroid sheet or a cubic strut lattice) is empty, is void.
//! Volumes and mass come from the field: the pattern's fill fraction (integrated over one
//! periodic cell) times the core's volume (from the inside depth on a grid). Export meshes the
//! void's boundary by marching tetrahedra and adds it to the exact outside's mesh, so the
//! printer gets one closed, manifold mesh: the skin outside, the core's walls inside.
//!
//! Depth inside the part is a Euclidean distance transform of the inside on a grid, whose
//! inside is found exactly per grid column from the outside's mesh (each column's crossings).

use ploceus_geom::math::Math;
use crate::PartModel;
use crate::mech::{InfillKind, InfillSpec, MechSpec};
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::{FaceId, Mesh, MeshParams, tessellate};
use std::collections::HashMap;
use std::f64::consts::TAU;

/// What a core does to its part.
#[derive(Clone, Debug)]
pub struct Core {
    /// The pattern's fill: the share of the core that is material.
    pub solid_fraction: f64,
    /// The region deeper than the skin, mm³.
    pub core_volume: f64,
    /// What the core removes, mm³.
    pub void_volume: f64,
}

/// The pattern's material field at `p`: positive inside a wall or strut, about the distance
/// (mm) to its surface near it.
pub fn pattern(sp: &InfillSpec, p: Vec3) -> f64 {
    match sp.kind {
        InfillKind::Gyroid => {
            let k = TAU / sp.cell;
            let (sx, cx) = (k * p.x).dsin_cos();
            let (sy, cy) = (k * p.y).dsin_cos();
            let (sz, cz) = (k * p.z).dsin_cos();
            let g = sx * cy + sy * cz + sz * cx;
            let grad = v3(cx * cy - sz * sx, -sx * sy + cy * cz, -sy * sz + cz * cx) * k;
            sp.wall / 2.0 - g.abs() / grad.length().max(1e-3 * k)
        }
        InfillKind::Lattice => {
            let f = |x: f64| x - (x / sp.cell).round() * sp.cell;
            let (fx, fy, fz) = (f(p.x), f(p.y), f(p.z));
            let d = (fy * fy + fz * fz).sqrt().min((fx * fx + fz * fz).sqrt()).min((fx * fx + fy * fy).sqrt());
            sp.wall / 2.0 - d
        }
    }
}

/// The share of space the pattern fills, from one periodic cell sampled finely.
pub fn fill_fraction(sp: &InfillSpec) -> f64 {
    let n = 64;
    let mut inside = 0usize;
    for i in 0..n {
        for j in 0..n {
            for k in 0..n {
                let p = v3(i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5) * (sp.cell / n as f64);
                if pattern(sp, p) > 0.0 {
                    inside += 1;
                }
            }
        }
    }
    inside as f64 / (n * n * n) as f64
}

/// A voxel grid over a box: `n` points per axis, spacing `h`, from `lo` (points, not cells).
struct Grid {
    lo: Vec3,
    h: f64,
    n: [usize; 3],
}

impl Grid {
    fn at(&self, i: usize, j: usize, k: usize) -> Vec3 {
        self.lo + v3(i as f64, j as f64, k as f64) * self.h
    }
    fn idx(&self, i: usize, j: usize, k: usize) -> usize {
        (k * self.n[1] + j) * self.n[0] + i
    }
    fn len(&self) -> usize {
        self.n[0] * self.n[1] * self.n[2]
    }
}

/// Inside each grid point, from the mesh's crossings along each (x, y) column.
fn inside_grid(m: &Mesh, g: &Grid) -> Vec<bool> {
    let mut cross: Vec<Vec<f64>> = vec![Vec::new(); g.n[0] * g.n[1]];
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| m.positions[i as usize]);
        let (lo_x, hi_x) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
        let (lo_y, hi_y) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
        let i0 = ((lo_x - g.lo.x) / g.h).ceil().max(0.0) as usize;
        let i1 = (((hi_x - g.lo.x) / g.h).floor() as isize).min(g.n[0] as isize - 1);
        let j0 = ((lo_y - g.lo.y) / g.h).ceil().max(0.0) as usize;
        let j1 = (((hi_y - g.lo.y) / g.h).floor() as isize).min(g.n[1] as isize - 1);
        if i1 < i0 as isize || j1 < j0 as isize {
            continue;
        }
        let det = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        if det.abs() < 1e-18 {
            continue;
        }
        for j in j0..=j1 as usize {
            for i in i0..=i1 as usize {
                let (px, py) = (g.lo.x + i as f64 * g.h, g.lo.y + j as f64 * g.h);
                // Barycentric coordinates of the column in the triangle's xy shadow; edges
                // shared by two triangles count once (half-open rule on the weights).
                let w1 = ((px - a.x) * (c.y - a.y) - (c.x - a.x) * (py - a.y)) / det;
                let w2 = ((b.x - a.x) * (py - a.y) - (px - a.x) * (b.y - a.y)) / det;
                let w0 = 1.0 - w1 - w2;
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let z = a.z * w0 + b.z * w1 + c.z * w2;
                    cross[j * g.n[0] + i].push(z);
                }
            }
        }
    }
    let mut inside = vec![false; g.len()];
    for j in 0..g.n[1] {
        for i in 0..g.n[0] {
            let c = &mut cross[j * g.n[0] + i];
            if c.len() < 2 {
                continue;
            }
            c.sort_by(|a, b| a.total_cmp(b));
            c.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            for pair in c.chunks(2).filter(|p| p.len() == 2) {
                let k0 = ((pair[0] - g.lo.z) / g.h).ceil().max(0.0) as usize;
                let k1 = (((pair[1] - g.lo.z) / g.h).floor() as isize).min(g.n[2] as isize - 1);
                for k in k0 as isize..=k1 {
                    let ix = g.idx(i, j, k as usize);
                    inside[ix] = true;
                }
            }
        }
    }
    inside
}

/// Squared distance transform along one line (Felzenszwalb and Huttenlocher), in place.
/// Points far from any outside point carry `BIG`.
fn edt_1d(f: &mut [f64], v: &mut [usize], z: &mut [f64], out: &mut [f64]) {
    let n = f.len();
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        let fq = f[q] + (q * q) as f64;
        let mut s = (fq - (f[v[k]] + (v[k] * v[k]) as f64)) / (2.0 * (q - v[k]) as f64);
        while s <= z[k] {
            if k == 0 {
                break;
            }
            k -= 1;
            s = (fq - (f[v[k]] + (v[k] * v[k]) as f64)) / (2.0 * (q - v[k]) as f64);
        }
        if s <= z[k] {
            // Only when k == 0: the new parabola is lower everywhere.
            v[0] = q;
            z[0] = f64::NEG_INFINITY;
            z[1] = f64::INFINITY;
            continue;
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f64::INFINITY;
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        out[q] = (q as f64 - p as f64).powi(2) + f[p];
    }
    f.copy_from_slice(out);
}

const BIG: f64 = 1e20;

/// Distance (mm) from each inside point to the nearest outside point, less half a step (the
/// surface lies between them): the depth inside the part. Outside points get 0.
fn depth_grid(inside: &[bool], g: &Grid) -> Vec<f64> {
    let mut d: Vec<f64> = inside.iter().map(|&i| if i { BIG } else { 0.0 }).collect();
    let [nx, ny, nz] = g.n;
    let nmax = nx.max(ny).max(nz).max(1);
    // Every line along one axis: `lines` of them, line `l`'s point `t` at `at(l, t)` of `d`.
    let along = |d: &mut [f64], n: usize, lines: usize, at: &dyn Fn(usize, usize) -> usize| {
        let (mut f, mut v, mut z, mut out) = (vec![0.0; nmax], vec![0usize; nmax], vec![0.0; nmax + 1], vec![0.0; nmax]);
        for l in 0..lines {
            for t in 0..n {
                f[t] = d[at(l, t)];
            }
            edt_1d(&mut f[..n], &mut v[..n], &mut z[..n + 1], &mut out[..n]);
            for t in 0..n {
                d[at(l, t)] = f[t];
            }
        }
    };
    // Along x and y a layer at a time, then along z a sheet (one y) at a time.
    let layers: Vec<std::sync::Mutex<&mut [f64]>> = d.chunks_mut((nx * ny).max(1)).map(std::sync::Mutex::new).collect();
    ploceus_kernel::par::map(&layers, |layer| {
        let layer = &mut **layer.lock().unwrap();
        along(layer, nx, ny, &|j, i| j * nx + i);
        along(layer, ny, nx, &|i, j| j * nx + i);
    });
    drop(layers);
    let sheets = ploceus_kernel::par::map(&(0..ny).collect::<Vec<_>>(), |&j| {
        let mut sheet: Vec<f64> = (0..nz).flat_map(|k| &d[(k * ny + j) * nx..][..nx]).copied().collect();
        along(&mut sheet, nz, nx, &|i, k| k * nx + i);
        sheet
    });
    for (j, sheet) in sheets.iter().enumerate() {
        for k in 0..nz {
            d[(k * ny + j) * nx..][..nx].copy_from_slice(&sheet[k * nx..][..nx]);
        }
    }
    d.iter().zip(inside).map(|(&s, &i)| if i { (s.sqrt() - 0.5) * g.h } else { 0.0 }).collect()
}

fn grid_for(lo: Vec3, hi: Vec3, h: f64) -> Grid {
    // Off the part's own coordinates by an odd fraction, so columns do not run along edges.
    let pad = 2.0 * h;
    let lo = lo - v3(pad, pad, pad) + v3(0.1234567, 0.2345678, 0.0345678) * h;
    let n = [(((hi.x + pad - lo.x) / h).ceil() as usize + 1).max(2), (((hi.y + pad - lo.y) / h).ceil() as usize + 1).max(2), (((hi.z + pad - lo.z) / h).ceil() as usize + 1).max(2)];
    Grid { lo, h, n }
}

/// The core of a part, if it has one: how much it fills and removes.
pub fn core_of(pm: &PartModel) -> Option<Core> {
    let sp = spec_of(pm)?;
    let b = pm.body.as_ref()?;
    let (lo, hi) = b.bounds()?;
    // Asked for by the note and the bill of materials: worked out once per part and pattern.
    static CORES: crate::kept::Kept<Option<Core>> = crate::kept::Kept::new(64);
    let mut key = crate::kept::Key::new(7);
    key.text(&format!("{}|{:?}|{:?}|{:?}|{}|{}", pm.name, sp, lo, hi, b.faces.len(), pm.mass_props().map_or(0.0, |m| m.volume)));
    CORES.get(key, || core_measured(sp, b, lo, hi), |_| true).as_ref().clone()
}

fn core_measured(sp: &InfillSpec, b: &ploceus_kernel::Body, lo: Vec3, hi: Vec3) -> Option<Core> {
    let d = hi - lo;
    // About 1.2 million points over the part, and at least 3 across the skin.
    let h = (d.x * d.y * d.z / 1.2e6).dcbrt().max(1e-3).min(sp.skin / 3.0).max((d.x * d.y * d.z / 8e6).dcbrt());
    let g = grid_for(lo, hi, h);
    let m = tessellate(b, &MeshParams { chord_tol: (h / 4.0).max(0.01), max_angle: 0.3 });
    let inside = inside_grid(&m, &g);
    let depth = depth_grid(&inside, &g);
    // Each point stands for a cell of h³; a smooth step across the skin's edge.
    let step = |x: f64| (x / h + 0.5).clamp(0.0, 1.0);
    let (mut core, mut void) = (0.0, 0.0);
    // (Each layer's terms found apart, then summed point by point in order.)
    let layers: Vec<usize> = (0..g.n[2]).collect();
    for (cores, voids) in ploceus_kernel::par::map(&layers, |&k| {
        let (mut core, mut void) = (Vec::new(), Vec::new());
        for j in 0..g.n[1] {
            for i in 0..g.n[0] {
                let ix = g.idx(i, j, k);
                if !inside[ix] {
                    continue;
                }
                let a = sp.skin - depth[ix];
                core.push(step(-a));
                // The void is the field the export meshes: in the core and empty in the pattern
                // (the pattern lines up with the core's edge however it falls, so this is
                // summed, not the core times the cell's emptiness).
                if a < h {
                    void.push(step(-a.max(pattern(sp, g.at(i, j, k)))));
                }
            }
        }
        (core, void)
    }) {
        cores.iter().for_each(|x| core += x);
        voids.iter().for_each(|x| void += x);
    }
    let cell = h * h * h;
    Some(Core { solid_fraction: fill_fraction(sp), core_volume: core * cell, void_volume: void * cell })
}

/// The walls of a part's core by themselves, pointing into the void, on a grid of up to so many
/// points: what there is to see where the part is cut open. (Of a large part they are drawn as
/// thick as such a grid can hold: thinner ones would be lost between its points.)
pub fn walls(pm: &PartModel, max_points: usize) -> Option<Mesh> {
    let sp = spec_of(pm)?;
    let b = pm.body.as_ref()?;
    let (lo, hi) = b.bounds()?;
    static WALLS: crate::kept::Kept<Option<Mesh>> = crate::kept::Kept::new(8);
    let mut key = crate::kept::Key::new(8);
    key.text(&format!("{}|{:?}|{:?}|{:?}|{}|{}|{max_points}", pm.name, sp, lo, hi, b.faces.len(), pm.mass_props().map_or(0.0, |m| m.volume)));
    let made = || {
        let outside = tessellate(b, &MeshParams { chord_tol: 0.05, max_angle: 0.3 });
        let (n, at) = (outside.triangles.len(), outside.positions.len() as u32);
        let d = hi - lo;
        let sp = InfillSpec { wall: sp.wall.max(1.4 * (d.x * d.y * d.z / max_points as f64).dcbrt()), ..sp.clone() };
        let mut m = cored(&sp, lo, hi, outside, max_points);
        // (What it is in comes first: only what was added is left.)
        m.triangles.drain(..n);
        m.tri_face.drain(..n);
        m.positions.drain(..at as usize);
        m.triangles.iter_mut().flatten().for_each(|i| *i -= at);
        Some(m)
    };
    WALLS.get(key, made, |_| true).as_ref().clone()
}

/// Whether `feature` is a core of the part.
pub fn is_core(pm: &PartModel, feature: &str) -> bool {
    pm.mechs.iter().any(|r| r.feature == feature && matches!(r.spec.as_ref(), MechSpec::Infill(_)))
}

/// Whether the part has a gyroid or lattice core.
pub fn has_core(pm: &PartModel) -> bool {
    spec_of(pm).is_some()
}

fn spec_of(pm: &PartModel) -> Option<&InfillSpec> {
    pm.mechs.iter().rev().find_map(|r| match r.spec.as_ref() {
        MechSpec::Infill(s) => Some(s),
        _ => None,
    })
}

/// The part's export mesh with its core: the exact outside's `mesh`, and the void's walls
/// meshed from the field on a grid of step `h` (or finer than a third of the wall), pointing
/// into the void. Unchanged for a part without a core.
pub fn with_core(pm: &PartModel, mesh: Mesh, max_points: usize) -> Mesh {
    let Some(sp) = spec_of(pm) else { return mesh };
    let Some(b) = pm.body.as_ref() else { return mesh };
    let Some((lo, hi)) = b.bounds() else { return mesh };
    cored(sp, lo, hi, mesh, max_points)
}

fn cored(sp: &InfillSpec, lo: Vec3, hi: Vec3, mesh: Mesh, max_points: usize) -> Mesh {
    let d = hi - lo;
    let h = (sp.wall / 3.0).min(sp.skin / 3.0).max((d.x * d.y * d.z / max_points as f64).dcbrt());
    let g = grid_for(lo, hi, h);
    let inside = inside_grid(&mesh, &g);
    let depth = depth_grid(&inside, &g);
    // The void's field: negative in the core where the pattern is empty.
    let mut f = vec![0.0f64; g.len()];
    for k in 0..g.n[2] {
        for j in 0..g.n[1] {
            for i in 0..g.n[0] {
                let ix = g.idx(i, j, k);
                let a = sp.skin - if inside[ix] { depth[ix] } else { -h };
                let p = pattern(sp, g.at(i, j, k));
                let v = a.max(p);
                // Nothing exactly on the surface: every crossing falls inside an edge.
                f[ix] = if v.abs() < 1e-9 { 1e-9 } else { v };
            }
        }
    }
    let mut out = mesh;
    march(&g, &f, &mut out);
    out
}

/// Marching tetrahedra (six per cube, the same split everywhere, so neighbouring cubes agree)
/// over `f`, appending the surface f = 0 to `m`, each triangle facing toward smaller f.
fn march(g: &Grid, f: &[f64], m: &mut Mesh) {
    const CUBE: [[usize; 3]; 8] = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];
    // Kuhn's split along the 0-6 diagonal.
    const TETS: [[usize; 4]; 6] = [[0, 1, 2, 6], [0, 2, 3, 6], [0, 3, 7, 6], [0, 7, 4, 6], [0, 4, 5, 6], [0, 5, 1, 6]];
    let mut edge_vert: HashMap<(usize, usize), u32> = HashMap::new();
    let face = FaceId(u32::MAX);
    let mut vertex = |a: usize, b: usize, pa: Vec3, pb: Vec3, fa: f64, fb: f64, m: &mut Mesh| -> u32 {
        let key = if a < b { (a, b) } else { (b, a) };
        *edge_vert.entry(key).or_insert_with(|| {
            let t = fa / (fa - fb);
            m.positions.push(pa + (pb - pa) * t);
            (m.positions.len() - 1) as u32
        })
    };
    for k in 0..g.n[2] - 1 {
        for j in 0..g.n[1] - 1 {
            for i in 0..g.n[0] - 1 {
                let ids: [usize; 8] = CUBE.map(|c| g.idx(i + c[0], j + c[1], k + c[2]));
                let vals: [f64; 8] = ids.map(|x| f[x]);
                if vals.iter().all(|v| *v > 0.0) || vals.iter().all(|v| *v < 0.0) {
                    continue;
                }
                let pts: [Vec3; 8] = CUBE.map(|c| g.at(i + c[0], j + c[1], k + c[2]));
                for t in TETS {
                    let neg: Vec<usize> = t.iter().copied().filter(|&c| vals[c] < 0.0).collect();
                    let pos: Vec<usize> = t.iter().copied().filter(|&c| vals[c] >= 0.0).collect();
                    if neg.is_empty() || pos.is_empty() {
                        continue;
                    }
                    let cn = neg.iter().map(|&c| pts[c]).fold(Vec3::ZERO, |s, p| s + p) / neg.len() as f64;
                    let cp = pos.iter().map(|&c| pts[c]).fold(Vec3::ZERO, |s, p| s + p) / pos.len() as f64;
                    // Toward the void (smaller f).
                    let toward = cn - cp;
                    let mut cut = |a: usize, b: usize, m: &mut Mesh| vertex(ids[a], ids[b], pts[a], pts[b], vals[a], vals[b], m);
                    let emit = |q: [u32; 3], m: &mut Mesh| {
                        let [a, b, c] = q.map(|x| m.positions[x as usize]);
                        let n = (b - a).cross(c - a);
                        let q = if n.dot(toward) >= 0.0 { q } else { [q[0], q[2], q[1]] };
                        if q[0] != q[1] && q[1] != q[2] && q[0] != q[2] {
                            m.triangles.push(q);
                            m.tri_face.push(face);
                        }
                    };
                    match (neg.len(), pos.len()) {
                        (1, 3) => {
                            let q = [cut(neg[0], pos[0], m), cut(neg[0], pos[1], m), cut(neg[0], pos[2], m)];
                            emit(q, m);
                        }
                        (3, 1) => {
                            let q = [cut(pos[0], neg[0], m), cut(pos[0], neg[1], m), cut(pos[0], neg[2], m)];
                            emit(q, m);
                        }
                        _ => {
                            // Two and two: a quad, as two triangles round its edge loop.
                            let (a0, a1, b0, b1) = (neg[0], neg[1], pos[0], pos[1]);
                            let q = [cut(a0, b0, m), cut(a0, b1, m), cut(a1, b1, m), cut(a1, b0, m)];
                            emit([q[0], q[1], q[2]], m);
                            emit([q[0], q[2], q[3]], m);
                        }
                    }
                }
            }
        }
    }
}

/// Volume enclosed by a closed, outward mesh (divergence theorem).
pub fn mesh_volume(m: &Mesh) -> f64 {
    m.triangles.iter().map(|t| {
        let [a, b, c] = t.map(|i| m.positions[i as usize]);
        a.dot(b.cross(c)) / 6.0
    }).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_by_itself_has_the_shape_it_is_exported_with() {
        let m = crate::evaluate("part a material PLA {\n  body = box(30, 24, h: 16)\n  core = cut gyroid(cell: 10, wall: 1, skin: 2)\n}\n");
        let pm = &m.parts[0];
        let w = walls(pm, 200_000).unwrap();
        assert!(w.triangles.len() > 1000 && w.triangles.len() == w.tri_face.len());
        assert!(w.triangles.iter().flatten().all(|i| (*i as usize) < w.positions.len()));
        // What they go round is what the core takes away, and all of it is under the skin.
        let void = core_of(pm).unwrap().void_volume;
        assert!((mesh_volume(&w).abs() - void).abs() < 0.05 * void, "{} {void}", mesh_volume(&w));
        assert!(w.positions.iter().all(|p| p.x.abs() < 13.3 && p.y.abs() < 10.3 && p.z > 1.7 && p.z < 14.3));
        assert!(is_core(pm, "core") && !is_core(pm, "body"));
    }

    #[test]
    fn edt_matches_brute_force() {
        let g = Grid { lo: Vec3::ZERO, h: 1.0, n: [9, 7, 6] };
        let inside: Vec<bool> = (0..g.len()).map(|ix| {
            let i = ix % 9;
            let j = (ix / 9) % 7;
            let k = ix / 63;
            i > 0 && i < 8 && j > 0 && j < 6 && k > 0 && k < 5 && !(i == 4 && j == 3 && k == 2)
        }).collect();
        let d = depth_grid(&inside, &g);
        for k in 0..6 {
            for j in 0..7 {
                for i in 0..9 {
                    let ix = g.idx(i, j, k);
                    if !inside[ix] {
                        continue;
                    }
                    let mut best = f64::INFINITY;
                    for kk in 0..6 {
                        for jj in 0..7 {
                            for ii in 0..9 {
                                if !inside[g.idx(ii, jj, kk)] {
                                    let dd = ((ii as f64 - i as f64).powi(2) + (jj as f64 - j as f64).powi(2) + (kk as f64 - k as f64).powi(2)).sqrt();
                                    best = best.min(dd);
                                }
                            }
                        }
                    }
                    assert!((d[ix] - (best - 0.5)).abs() < 1e-9, "{i} {j} {k}: {} vs {}", d[ix], best - 0.5);
                }
            }
        }
    }

    #[test]
    fn gyroid_and_lattice_fill_fractions() {
        // A cubic lattice of struts r = s/2 in cell c: three cylinders less their overlaps,
        // 3πr²c − 8√2 r³ per cell (for r < c/2).
        let sp = InfillSpec { kind: InfillKind::Lattice, cell: 10.0, wall: 2.0, skin: 1.0 };
        let r: f64 = 1.0;
        let want = (3.0 * std::f64::consts::PI * r * r * 10.0 - 8.0 * 2f64.sqrt() * r * r * r) / 1000.0;
        let got = fill_fraction(&sp);
        assert!((got - want).abs() < 0.003, "{got} vs {want}");
        // A gyroid sheet t thick fills about t × its area per cell (3.09 c² for the gyroid).
        let sp = InfillSpec { kind: InfillKind::Gyroid, cell: 10.0, wall: 0.8, skin: 1.0 };
        let want = 3.0919 * 100.0 * 0.8 / 1000.0;
        let got = fill_fraction(&sp);
        assert!((got - want).abs() < 0.08 * want, "{got} vs {want}");
    }
}
