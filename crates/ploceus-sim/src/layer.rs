//! One layer of elements through a part that is the same thickness all over: sheet, bent or flat,
//! and thin shells. Meshed as any other solid it needs elements about as small as it is thick,
//! hundreds of thousands of them on a sheet a hand across; quadratic elements bend rightly when
//! many times wider than that.
//!
//! One skin of the part is taken as it is, its triangles made as large as the sizes ask, and set
//! again on the other side a thickness further in. Each pair of triangles is three tetrahedra.

use crate::tetmesh::{BoundaryFace, HashMap, MeshError, MeshStats, P3, SizeGrid, SurfMesh, TetMesh, TetMeshOptions, TriIndex, add, cross, dist, dot3, enclosed_volume, norm, scale, shapes, sub, tet_volume, unit, weld};
use ploceus_geom::math::Math;

/// What of a part's surface is one skin of it, and how far in the other lies.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// Triangles of the part's surface.
    pub side: Vec<u32>,
    pub t: f64,
}

impl Layer {
    /// No element need be smaller: closer to a rim than most of its thickness a sheet no longer bends
    /// as one, and what a rigid clamp does there no real one does.
    pub fn least(&self) -> f64 {
        0.7 * self.t
    }
}

/// Elements the solid needs at a size as large as its thickness `t`.
pub fn as_solid(volume: f64, t: f64) -> usize {
    crate::tetmesh::estimate_tets(volume, t)
}

/// The size at which one layer over a part of this volume has about `n` elements.
pub fn size_for(volume: f64, t: f64, n: usize) -> f64 {
    (3.0 * volume / t / (0.433 * n.max(1) as f64)).sqrt().max(t)
}

/// The most cells of the map of sizes over a sheet, about.
const CELLS: f64 = 1e6;

/// The sizes asked for, smaller at the rim's rounds: a fifth of the radius around holes and in
/// notches, where stress gathers over about that much, and about as large as the facets where the
/// rim is rounded off. `wider`: that many times as large there, down to half the radius, for a
/// sheet with more holes than its mesh may have elements for.
fn sizes(size: &SizeGrid, wider: f64, layer: &Layer, pts: &[P3], side: &[[u32; 3]], lo: P3, hi: P3) -> SizeGrid {
    let ext = sub(hi, lo);
    let longest = ext[0].max(ext[1]).max(ext[2]);
    let most = size.vals.iter().copied().fold(0.0, f64::max);
    // Cells about as large as the sheet is thick, or as many as there may be: what is small round a
    // hole is small all over each cell the hole touches, and a tray's fifty slots in cells twice
    // their width were ten times the elements they are worth.
    let cell = (ext.iter().map(|e| e.max(layer.t)).product::<f64>() / CELLS).dcbrt().max(layer.t);
    let mut fine = SizeGrid::uniform(lo, hi, most, ((longest / cell).ceil() as usize).clamp(8, 512));
    let [nx, ny, _] = fine.dims;
    let at = |i: usize| -> P3 { std::array::from_fn(|k| fine.origin[k] + [i % nx, (i / nx) % ny, i / (nx * ny)][k] as f64 * fine.cell) };
    let vals = crate::pool::runs(fine.vals.len(), 4096, |i| size.at(at(i)).max(layer.least()));
    fine.vals = vals;
    // The rim, each edge with the triangle on its left: where it leads, and that one's normal.
    let mut met: HashMap<(u32, u32), u32> = HashMap::default();
    for f in side {
        (0..3).for_each(|k| *met.entry((f[k].min(f[(k + 1) % 3]), f[k].max(f[(k + 1) % 3]))).or_default() += 1);
    }
    let mut rim: Vec<(u32, u32, P3)> = Vec::new();
    for f in side {
        let p = f.map(|v| pts[v as usize]);
        let up = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        rim.extend((0..3).map(|k| (f[k], f[(k + 1) % 3], up)).filter(|e| met[&(e.0.min(e.1), e.0.max(e.1))] == 1));
    }
    let next: HashMap<u32, u32> = rim.iter().map(|e| (e.0, e.1)).collect();
    for &(a, b, up) in &rim {
        let Some(&c) = next.get(&b) else { continue };
        let [p, q, w] = [a, b, c].map(|v| pts[v as usize]);
        let (d, e) = (sub(q, p), sub(w, q));
        let (l, m) = (norm(d), norm(e));
        // (The odd bit where a load's patch ends is no small round, and a sharp corner none at all.)
        let turn = dot3(cross(d, e), up).datan2(dot3(d, e));
        // (A small hole's facets are all as short.)
        if l.min(m) < (0.1 * layer.t).min(0.5 * l.max(m)) || !(0.02..0.9).contains(&turn.abs()) {
            continue;
        }
        let radius = 0.5 * (l + m) / turn.abs();
        let h = if turn < 0.0 { (radius / 5.0).max(0.12 * layer.t).max((wider * radius / 5.0).min(radius / 2.0)) } else { (1.5 * l.max(m)).max(0.75 * layer.t) };
        if h < most {
            fine.refine_ball(q, 0.5 * l.max(m), h);
        }
    }
    fine.limit_gradation(0.5);
    fine
}

/// The mesh, or that this is no part of one thickness (`NotConforming`).
pub fn mesh(vertices: &[P3], triangles: &[[u32; 3]], layer: &Layer, size: &SizeGrid, opts: &TetMeshOptions) -> Result<TetMesh, MeshError> {
    let t = layer.t;
    let side: Vec<[u32; 3]> = layer.side.iter().map(|&i| triangles[i as usize]).collect();
    // The skin alone, its corners numbered anew.
    let given = side;
    let (all, side) = weld(vertices, &given);
    let mut new = vec![u32::MAX; all.len()];
    let mut pts: Vec<P3> = Vec::new();
    let side: Vec<[u32; 3]> = side
        .iter()
        .map(|f| {
            f.map(|v| {
                if new[v as usize] == u32::MAX {
                    new[v as usize] = pts.len() as u32;
                    pts.push(all[v as usize]);
                }
                new[v as usize]
            })
        })
        .collect();
    if side.is_empty() {
        return Err(MeshError::Empty);
    }
    let index = TriIndex::new(vertices, triangles);
    let (lo, hi) = crate::fea::bbox(vertices);
    let made = |wider: f64| {
        let size = sizes(size, wider, layer, &pts, &side, lo, hi);
        let mut skin = SurfMesh::new(pts.clone(), side.clone());
        skin.deadline = opts.deadline;
        // (Slivers are off the plane they are in by rounding alone. Facets of a bend are 30 degrees apart.)
        skin.level = 0.9986;
        if !opts.areas.is_empty() {
            skin.keep(vertices, &given, &layer.side.iter().map(|&i| opts.areas[i as usize]).collect::<Vec<_>>());
        }
        skin.flip_all();
        skin.refine_creases(&size, opts.max_tets / 2);
        skin.refine(&size, opts.max_tets / 2);
        (size, skin)
    };
    let (mut size, mut skin) = made(1.0);
    for wider in [1.6, 2.5] {
        if 3 * skin.tris.len() > opts.max_tets && opts.deadline.is_none_or(|d| std::time::Instant::now() < d) {
            (size, skin) = made(wider);
        }
    }
    if opts.deadline.is_some_and(|d| std::time::Instant::now() > d) {
        return Err(MeshError::Budget { stage: "refining the sheet's skin", missing: 0, at: None });
    }
    let (skin_pts, tris) = (skin.pts, skin.tris);
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        let least = size.vals.iter().copied().fold(f64::INFINITY, f64::min);
        eprintln!("  one layer: {} triangles of the part's, {} made of them, sizes {least:.2} to {:.2} mm", layer.side.len(), tris.len(), size.vals.iter().copied().fold(0.0, f64::max));
    }
    if 3 * tris.len() > opts.max_tets {
        return Err(MeshError::TooManyElements { estimated: 3 * tris.len(), cap: opts.max_tets, suggested_size: 0.0 });
    }
    // Which way is in, at each corner: across the triangles there, by the angle each takes.
    let n = skin_pts.len();
    let mut out = vec![[0.0; 3]; n];
    for f in &tris {
        let p = f.map(|v| skin_pts[v as usize]);
        let nrm = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        for k in 0..3 {
            let (u, v) = (sub(p[(k + 1) % 3], p[k]), sub(p[(k + 2) % 3], p[k]));
            out[f[k] as usize] = add(out[f[k] as usize], scale(nrm, norm(cross(u, v)).datan2(dot3(u, v))));
        }
    }
    let scale_len = dist(lo, hi);
    let mut points = skin_pts.clone();
    points.extend(skin_pts.iter().zip(&out).map(|(p, o)| sub(*p, scale(unit(*o), t))));
    // (A chord of a round is off it by a little.)
    let off = crate::pool::runs(n, 256, |i| index.distance(points[n + i])).into_iter().fold(0.0, f64::max);
    if off > 0.2 * t {
        return Err(MeshError::NotConforming { volume_error: off / t, missing: 0 });
    }
    let mut tets = Vec::with_capacity(3 * tris.len());
    for f in &tris {
        // (Cut the same way from both sides of every wall between two: by the corners' numbers.)
        let mut v = *f;
        v.sort_unstable();
        let [a, b, c] = v;
        let [a2, b2, c2] = v.map(|x| x + n as u32);
        for mut e in [[a, b, c, c2], [a, b, b2, c2], [a, a2, b2, c2]] {
            let p = e.map(|x| points[x as usize]);
            let vol = tet_volume(p[0], p[1], p[2], p[3]);
            if vol < 0.0 {
                e.swap(0, 1);
            }
            if vol.abs() <= 1e-9 * t * t * t {
                return Err(MeshError::NotConforming { volume_error: 1.0, missing: 1 });
            }
            tets.push(e);
        }
    }
    let of = |e: &[u32; 4]| { let p = e.map(|x| points[x as usize]); tet_volume(p[0], p[1], p[2], p[3]) };
    let volume: f64 = tets.iter().map(of).sum();
    let whole = enclosed_volume(vertices, triangles);
    // (Countersinks and the like it has not. A lid it has not either, and at the end of a tube a twentieth of
    // the weight is much of what slows it.)
    if (volume - whole).abs() > 0.015 * whole {
        return Err(MeshError::NotConforming { volume_error: (volume - whole).abs() / whole, missing: 0 });
    }
    const FACE: [[usize; 3]; 4] = [[1, 2, 3], [0, 3, 2], [0, 1, 3], [0, 2, 1]];
    let key = |mut f: [u32; 3]| { f.sort_unstable(); f };
    let mut met: HashMap<[u32; 3], u32> = HashMap::default();
    for e in &tets {
        FACE.iter().for_each(|f| *met.entry(key(f.map(|k| e[k]))).or_default() += 1);
    }
    let outside: Vec<([u32; 3], u32)> = tets.iter().enumerate().flat_map(|(i, e)| FACE.map(|f| (f.map(|k| e[k]), i as u32))).filter(|(f, _)| met[&key(*f)] == 1).collect();
    let boundary = crate::pool::runs(outside.len(), 128, |i| {
        let (v, tet) = outside[i];
        let p = v.map(|x| points[x as usize]);
        let nrm = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        let mid = scale(add(add(p[0], p[1]), p[2]), 1.0 / 3.0);
        // The part's triangle there that looks the same way: a rim is not the skin beside it.
        let pen = |k: u32| (1.0 - dot3(index.normals[k as usize], nrm)).max(0.0) * 4.0 * t;
        BoundaryFace { v, tet, source_tri: index.nearest_by(mid, pen).0 }
    });
    let (min_dihedral_deg, poor_tets) = shapes(&tets, &points);
    let stats = MeshStats { tets: tets.len(), points: points.len(), surface_points: points.len(), min_dihedral_deg, poor_tets, volume, surface_volume: whole, rounds: 0, conforming: true, surface_gap: off };
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        eprintln!("  one layer: {} tets, {:.2e} off, volume off {:.1e}, {scale_len:.0} mm across", stats.tets, off, (volume - whole).abs() / whole);
    }
    let through = out.iter().chain(&out).map(|o| unit(*o)).collect();
    Ok(TetMesh { points, tets, boundary, stats, through })
}

/// The stress at the corners of a mesh of one layer, from the elements around each. Quadratic
/// elements bend evenly, each its own amount, so their mean is right only in the middle of them:
/// along a rim, where a sheet is held and carries the most, it is that of half an element further
/// in. A slope through the elements around carries it on to the corner, where the sheet is flat.
pub(crate) fn slopes(mesh: &crate::fea::QuadMesh, es: &[[[f64; 6]; 4]], weight: &[f64], stress: &mut [[f64; 6]]) {
    let n = mesh.nodes.len();
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut corner = vec![false; n];
    for (e, t) in mesh.tets.iter().enumerate() {
        t[..4].iter().for_each(|&v| {
            around[v as usize].push(e as u32);
            corner[v as usize] = true;
        });
    }
    // An element that is flat, and through which way.
    let flat: Vec<Option<P3>> = mesh
        .tets
        .iter()
        .map(|t| {
            let w = t[..4].iter().map(|&v| mesh.through[v as usize]).collect::<Vec<_>>();
            w.iter().all(|x| dot3(*x, w[0]) > 0.9998).then(|| w[0])
        })
        .collect();
    let made = crate::pool::runs(n, 64, |v| -> Option<[f64; 6]> {
        if !corner[v] {
            return None;
        }
        let (at, w) = (mesh.nodes[v], mesh.through[v]);
        let same = |e: u32| flat[e as usize].is_some_and(|x| dot3(x, w) > 0.9998);
        if !around[v].iter().all(|&e| same(e)) {
            return None;
        }
        // Those around it, and those around them.
        let mut near: Vec<u32> = around[v].iter().flat_map(|&e| mesh.tets[e as usize][..4].iter().flat_map(|&c| around[c as usize].iter().copied())).filter(|&e| same(e)).collect();
        near.sort_unstable();
        near.dedup();
        let a = unit(cross(w, if w[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let b = cross(w, a);
        // Each element's stress at this depth, above its middle, for a plane through them all.
        let (mut m, mut r) = ([[0.0; 3]; 3], [[0.0; 6]; 3]);
        for &e in &near {
            let p = mesh.corner_points(e as usize);
            let mid = scale(add(add(p[0], p[1]), add(p[2], p[3])), 0.25);
            let d = sub(mid, at);
            let on = sub(mid, scale(w, dot3(d, w)));
            let vol = tet_volume(p[0], p[1], p[2], p[3]);
            let l: [f64; 4] = std::array::from_fn(|k| {
                let mut q = p;
                q[k] = on;
                tet_volume(q[0], q[1], q[2], q[3]) / vol
            });
            let s = crate::fea::stress_at_bary(&es[e as usize], l);
            let x = [1.0, dot3(d, a), dot3(d, b)];
            // (Nearer ones count far more: beside a hole it falls off within one or two.)
            let by = weight[e as usize] / (1.0 + 4.0 * (x[1] * x[1] + x[2] * x[2]) / weight[e as usize].dcbrt().powi(2)).powi(2);
            for i in 0..3 {
                (0..3).for_each(|j| m[i][j] += by * x[i] * x[j]);
                (0..6).for_each(|k| r[i][k] += by * x[i] * s[k]);
            }
        }
        // (By Cramer's rule, the plane's height at the corner.)
        let det = |c: [[f64; 3]; 3]| dot3(c[0], cross(c[1], c[2]));
        let whole = det(m);
        if !(whole > 1e-3 * m[0][0] * m[1][1] * m[2][2]) {
            return None;
        }
        Some(std::array::from_fn(|k| {
            let mut c = m;
            (0..3).for_each(|i| c[i][0] = r[i][k]);
            det(c) / whole
        }))
    });
    for (s, m) in stress.iter_mut().zip(made) {
        if let Some(m) = m {
            *s = m;
        }
    }
    // Between two corners: half of each.
    for t in &mesh.tets {
        for (k, &(p, q)) in crate::multigrid::EDGES.iter().enumerate() {
            let (p, q) = (stress[t[p] as usize], stress[t[q] as usize]);
            stress[t[4 + k] as usize] = std::array::from_fn(|i| 0.5 * (p[i] + q[i]));
        }
    }
}
