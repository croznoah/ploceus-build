//! How near two meshes or bodies come, and whether a point is inside one.

use crate::{kept, neartree};
use ploceus_geom::Vec3;
use ploceus_kernel::Body;
use std::collections::HashMap;

pub const TOUCH: f64 = 0.03;

pub fn trim1(x: f64) -> String {
    ploceus_lang::units::trim((x * 10.0).round() / 10.0)
}

pub fn trim2(x: f64) -> String {
    ploceus_lang::units::trim((x * 100.0).round() / 100.0)
}

pub fn mesh_box(m: &ploceus_kernel::Mesh) -> Option<(Vec3, Vec3)> {
    let mut it = m.positions.iter();
    let f = *it.next()?;
    Some(it.fold((f, f), |(lo, hi), &p| (lo.min(p), hi.max(p))))
}

pub fn box_gap(a: &(Vec3, Vec3), b: &(Vec3, Vec3)) -> f64 {
    let dx = (a.0.x - b.1.x).max(b.0.x - a.1.x).max(0.0);
    let dy = (a.0.y - b.1.y).max(b.0.y - a.1.y).max(0.0);
    let dz = (a.0.z - b.1.z).max(b.0.z - a.1.z).max(0.0);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// The triangles of a mesh whose faces pass `keep`, as a mesh of their own.
pub fn sub_mesh(m: &ploceus_kernel::Mesh, keep: impl Fn(ploceus_kernel::FaceId) -> bool) -> ploceus_kernel::Mesh {
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut out = ploceus_kernel::Mesh { positions: Vec::new(), triangles: Vec::new(), tri_face: Vec::new() };
    for (t, f) in m.triangles.iter().zip(&m.tri_face) {
        if !keep(*f) {
            continue;
        }
        let mut tri = [0u32; 3];
        for k in 0..3 {
            tri[k] = *map.entry(t[k]).or_insert_with(|| {
                out.positions.push(m.positions[t[k] as usize]);
                out.positions.len() as u32 - 1
            });
        }
        out.triangles.push(tri);
        out.tri_face.push(*f);
    }
    out
}

/// How close an added feature's faces come to each other feature's (within `reach`): those it
/// touches (distance 0) and those it nearly meets, with the nearest point.
/// Each gap also says whether the two sides face each other across it (each nearest facet's
/// outward normal points at the other side): two faces offset side by side (a ridge's
/// underside beside a skirt's rim, both facing down) are not a gap anything stops short across.
pub fn feature_gaps(body: &Body, name: &str, others: &[String], reach: f64) -> Vec<(String, f64, Vec3, bool)> {
    let m = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.2 });
    let mine = sub_mesh(&m, |f| body.faces[f.ix()].tag.feature == name);
    if mine.triangles.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for o in others.iter().filter(|o| o.as_str() != name) {
        let theirs = sub_mesh(&m, |f| body.faces[f.ix()].tag.feature == *o);
        if theirs.triangles.is_empty() {
            continue;
        }
        let mut touch = Vec::new();
        let (d1, p1) = nearest(&mine, &theirs, reach, &mut touch);
        let (d2, p2) = nearest(&theirs, &mine, reach, &mut touch);
        let (d, p) = if d1 <= d2 { (d1, p1) } else { (d2, p2) };
        if d < reach {
            // The facets nearest the gap's midpoint on each side, with their outward normals;
            // at an edge or corner several tie, and any of them may be the one facing across.
            let side = |mesh: &ploceus_kernel::Mesh| -> Vec<(Vec3, Vec3)> {
                let c: Vec<(f64, Vec3, Vec3)> = mesh
                    .triangles
                    .iter()
                    .map(|t| {
                        let [x, y, z] = t.map(|k| mesh.positions[k as usize]);
                        let q = closest_on_triangle(p, x, y, z);
                        (q.distance(p), q, (y - x).cross(z - x))
                    })
                    .filter(|c| c.2.length() > 1e-12)
                    .collect();
                let best = c.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
                c.into_iter().filter(|c| c.0 <= best + 1e-4).map(|c| (c.1, c.2.normalized())).collect()
            };
            let (sa, sb) = (side(&mine), side(&theirs));
            let facing = sa.is_empty()
                || sb.is_empty()
                || sa.iter().any(|&(qa, na)| {
                    sb.iter().any(|&(qb, nb)| {
                        let ab = qb - qa;
                        ab.length() < 1e-9 || (na.dot(ab) > 0.2 * ab.length() && nb.dot(-ab) > 0.2 * ab.length())
                    })
                });
            out.push((o.clone(), d, p, facing));
        }
    }
    out
}

/// The thinnest material between a cut feature's faces and the rest of the part, leaving out
/// the faces it was cut through (they meet it): the web left around a hole. Only material
/// counts, so the gap's middle must be inside the part.
pub fn web_around(body: &Body, name: &str, axis: Vec3, reach: f64) -> Option<(f64, Vec3)> {
    let mine_ids: Vec<usize> = (0..body.faces.len()).filter(|&i| body.faces[i].tag.feature == name).collect();
    if mine_ids.is_empty() {
        return None;
    }
    let mut skip: std::collections::HashSet<usize> = mine_ids.iter().copied().collect();
    for &i in &mine_ids {
        for &l in &body.faces[i].loops {
            for c in &body.loops[l.ix()].coedges {
                for f in body.edge_faces(body.coedges[c.ix()].edge) {
                    skip.insert(f.ix());
                }
            }
        }
    }
    let m = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.2 });
    // From the hole's walls (its bore, countersink, counterbore), not the floor of a blind hole.
    let mine = sub_mesh(&m, |f| body.faces[f.ix()].tag.feature == name && body.faces[f.ix()].tag.role != "floor");
    // Sideways material only: faces square to the hole's axis (the floor under a blind hole,
    // the part's top and bottom) are not the web around it.
    let square = |f: ploceus_kernel::FaceId| matches!(body.surface_of(f), ploceus_geom::Surface::Plane { frame } if frame.z.cross(axis).length() < 1e-6);
    // A pocket on the hole's own axis (room for its head, cut as a feature of its own) is part of
    // the same hole: the ledge between the two is no web beside it.
    let round = |f: usize| match body.surface_of(ploceus_kernel::FaceId(f as u32)) {
        ploceus_geom::Surface::Cylinder { frame, .. } | ploceus_geom::Surface::Cone { frame, .. } => Some((frame.origin, frame.z)),
        _ => None,
    };
    let bores: Vec<(Vec3, Vec3)> = mine_ids.iter().filter_map(|&i| round(i)).collect();
    let coaxial = |f: ploceus_kernel::FaceId| round(f.ix()).is_some_and(|(o, z)| bores.iter().any(|(p, a)| z.cross(*a).length() < 1e-6 && (o - *p).cross(*a).length() < 1e-3));
    let rest = sub_mesh(&m, |f| !skip.contains(&f.ix()) && !square(f) && !coaxial(f));
    if rest.triangles.is_empty() {
        return None;
    }
    let mut touch = Vec::new();
    let (d1, p1) = nearest(&mine, &rest, reach, &mut touch);
    let (d2, p2) = nearest(&rest, &mine, reach, &mut touch);
    let (d, p) = if d1 <= d2 { (d1, p1) } else { (d2, p2) };
    // The thinnest point is often on the part's top or bottom face: there some rays start
    // into the material and some out of it. Material if any says inside.
    let solid = [(0.31, 0.52, 0.795), (0.31, 0.52, -0.795), (-0.62, 0.41, 0.3), (0.57, -0.44, -0.2)]
        .iter()
        .any(|&(x, y, z)| ploceus_kernel::ray_hits(body, p, ploceus_geom::v3(x, y, z).normalized()).len() % 2 == 1);
    (d < reach && d > 1e-3 && solid).then_some((d, p))
}

/// The smallest distance from a vertex of `a` to a triangle of `b` (within `reach`), and the
/// midpoint of that shortest segment.
pub fn nearest(a: &ploceus_kernel::Mesh, b: &ploceus_kernel::Mesh, reach: f64, touch: &mut Vec<Vec3>) -> (f64, Vec3) {
    static FOUND: kept::Kept<(f64, Vec3, Vec<Vec3>)> = kept::Kept::new(512);
    let Some(bb) = mesh_box(b) else { return (f64::INFINITY, Vec3::default()) };
    let mut k = kept::Key::new(6);
    k.mesh(&a.positions, &a.triangles);
    k.mesh(&b.positions, &b.triangles);
    k.num(reach);
    let found = FOUND.get(
        k,
        || {
            let mut touch = Vec::new();
            let (d, m) = nearest_with(&edge_points(a), &tree_of(b), bb, reach, &mut touch);
            (d, m, touch)
        },
        |_| true,
    );
    touch.extend_from_slice(&found.2);
    (found.0, found.1)
}

pub fn nearest_with(pts: &[Vec3], tree: &TriTree, bb: (Vec3, Vec3), reach: f64, touch: &mut Vec<Vec3>) -> (f64, Vec3) {
    let pad = ploceus_geom::v3(reach, reach, reach);
    let (lo, hi) = (bb.0 - pad, bb.1 + pad);
    let mut best = (reach, Vec3::default(), false);
    let mut hint = usize::MAX;
    for &p in pts {
        if p.x < lo.x || p.y < lo.y || p.z < lo.z || p.x > hi.x || p.y > hi.y || p.z > hi.z {
            continue;
        }
        if let Some((d, q, t)) = tree.nearest_tri_hint(p, best.0.max(TOUCH), hint) {
            hint = t;
            if d < TOUCH {
                touch.push(p);
            }
            if d < best.0 {
                best = (d, (p + q) * 0.5, true);
            }
        }
    }
    if best.2 { (best.0, best.1) } else { (f64::INFINITY, Vec3::default()) }
}

/// A mesh's vertices, and points every millimetre along its edges: a straight edge has vertices
/// only at its ends, and a lid on a rim or a phone on a lip touches along it.
pub fn edge_points(a: &ploceus_kernel::Mesh) -> Vec<Vec3> {
    let mut samples: Vec<Vec3> = a.positions.clone();
    let mut seen = std::collections::HashSet::new();
    for t in &a.triangles {
        for k in 0..3 {
            let (i, j) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
            if !seen.insert((i, j)) {
                continue;
            }
            let (p, q) = (a.positions[i as usize], a.positions[j as usize]);
            let n = (p.distance(q) / 1.0).floor() as usize;
            for s in 1..=n {
                samples.push(p + (q - p) * (s as f64 / (n + 1) as f64));
            }
        }
    }
    samples
}

/// A bounding-volume tree over a mesh's triangles, for nearest-point queries.
/// Compact 60-byte BVH node (fits in one 64-byte cache line).
pub struct TriNode {
    pub lo: Vec3,
    pub hi: Vec3,
    /// >= 0: left child index (`b` is right child, `mid` is split index in `order`);
    /// < 0: leaf start `-a - 1` (`b` is count).
    pub a: i32,
    pub b: u32,
    pub mid: u32,
}

/// The tree of a mesh, kept by the mesh's content: the phases that look at the parts ask for the
/// same ones, and an edit leaves most parts as they were.
pub fn tree_of(m: &ploceus_kernel::Mesh) -> std::sync::Arc<KeptTree> {
    static TREES: kept::Kept<KeptTree> = kept::Kept::new(192);
    let mut k = kept::Key::new(4);
    k.mesh(&m.positions, &m.triangles);
    TREES.get(k, || KeptTree { tree: TriTree::new(m), near: Default::default() }, |_| true)
}

/// A `TriTree`, and the faster one for many questions (`neartree`) once someone needs it.
pub struct KeptTree {
    pub tree: TriTree,
    pub near: std::sync::OnceLock<neartree::NearTree>,
}

impl KeptTree {
    pub fn near(&self) -> &neartree::NearTree {
        self.near.get_or_init(|| neartree::NearTree::new(&self.tree.tris))
    }
}

impl std::ops::Deref for KeptTree {
    type Target = TriTree;
    fn deref(&self) -> &TriTree {
        &self.tree
    }
}

pub struct TriTree {
    pub tris: Vec<[Vec3; 3]>,
    pub nodes: Vec<TriNode>,
    pub order: Vec<usize>,
    /// The triangles as `order` has them, each with its box.
    pub placed: Vec<([Vec3; 3], Vec3, Vec3)>,
    /// Where each triangle is in `order`.
    pub place: Vec<u32>,
}

/// Branchless `max(x, 0.0)` without NaN checks (compiles to a single `maxsd` on x86_64).
#[inline(always)]
pub fn max0(x: f64) -> f64 {
    if x > 0.0 { x } else { 0.0 }
}

/// The squared distance from a point to a box (branchless `maxsd` per axis).
#[inline(always)]
pub fn box_d2(p: Vec3, lo: &Vec3, hi: &Vec3) -> f64 {
    let dx = max0(lo.x - p.x) + max0(p.x - hi.x);
    let dy = max0(lo.y - p.y) + max0(p.y - hi.y);
    let dz = max0(lo.z - p.z) + max0(p.z - hi.z);
    dx * dx + dy * dy + dz * dz
}

pub struct TriBuildItem {
    pub lo: Vec3,
    pub hi: Vec3,
    pub c: [f64; 3],
    pub idx: usize,
}

#[inline(always)]
pub fn half_area_v3(lo: Vec3, hi: Vec3) -> f64 {
    let d = hi - lo;
    d.x * (d.y + d.z) + d.y * d.z
}

impl TriTree {
    pub fn new(m: &ploceus_kernel::Mesh) -> TriTree {
        let tris: Vec<[Vec3; 3]> = m
            .triangles
            .iter()
            .map(|t| [m.positions[t[0] as usize], m.positions[t[1] as usize], m.positions[t[2] as usize]])
            .collect();
        let mut items: Vec<TriBuildItem> = tris
            .iter()
            .enumerate()
            .map(|(idx, v)| {
                let lo = v[0].min(v[1]).min(v[2]);
                let hi = v[0].max(v[1]).max(v[2]);
                let c = (lo + hi) * 0.5;
                TriBuildItem { lo, hi, c: [c.x, c.y, c.z], idx }
            })
            .collect();
        let mut nodes = Vec::with_capacity(items.len().saturating_mul(2).min(1 << 20));
        if !items.is_empty() {
            Self::build_sah(&mut items, 0, &mut nodes, 0);
        }
        let mut order = Vec::with_capacity(items.len());
        let mut placed = Vec::with_capacity(items.len());
        let mut place = vec![0u32; items.len()];
        for (at, it) in items.iter().enumerate() {
            order.push(it.idx);
            placed.push((tris[it.idx], it.lo, it.hi));
            place[it.idx] = at as u32;
        }
        TriTree { tris, nodes, order, placed, place }
    }

    pub fn build_sah(items: &mut [TriBuildItem], base: usize, nodes: &mut Vec<TriNode>, depth: usize) -> usize {
        let mut lo = items[0].lo;
        let mut hi = items[0].hi;
        let mut clo = items[0].c;
        let mut chi = items[0].c;
        for it in &items[1..] {
            lo = lo.min(it.lo);
            hi = hi.max(it.hi);
            for k in 0..3 {
                if it.c[k] < clo[k] { clo[k] = it.c[k]; }
                if it.c[k] > chi[k] { chi[k] = it.c[k]; }
            }
        }
        let me = nodes.len();
        let len = items.len();
        nodes.push(TriNode { lo, hi, a: -(base as i32) - 1, b: len as u32, mid: 0 });
        if len <= 8 || depth >= 60 {
            return me;
        }
        const BINS: usize = 8;
        let inf = ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let ninf = ploceus_geom::v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut best_cost = f64::INFINITY;
        let mut best_axis = 0usize;
        let mut best_split = 0.0f64;
        for axis in 0..3 {
            let ext = chi[axis] - clo[axis];
            if ext <= 1e-12 {
                continue;
            }
            let mut count = [0u32; BINS];
            let mut blo = [inf; BINS];
            let mut bhi = [ninf; BINS];
            let scale = BINS as f64 / ext;
            let origin = clo[axis];
            for it in items.iter() {
                let b = (((it.c[axis] - origin) * scale) as usize).min(BINS - 1);
                count[b] += 1;
                blo[b] = blo[b].min(it.lo);
                bhi[b] = bhi[b].max(it.hi);
            }
            let mut r_area = [0.0f64; BINS - 1];
            let mut r_cnt = [0u32; BINS - 1];
            let (mut rlo, mut rhi) = (inf, ninf);
            let mut rc = 0u32;
            for i in (1..BINS).rev() {
                rc += count[i];
                if count[i] > 0 {
                    rlo = rlo.min(blo[i]);
                    rhi = rhi.max(bhi[i]);
                }
                r_cnt[i - 1] = rc;
                r_area[i - 1] = if rc > 0 { half_area_v3(rlo, rhi) } else { 0.0 };
            }
            let (mut llo, mut lhi) = (inf, ninf);
            let mut lc = 0u32;
            for i in 0..BINS - 1 {
                lc += count[i];
                if count[i] > 0 {
                    llo = llo.min(blo[i]);
                    lhi = lhi.max(bhi[i]);
                }
                let rc = r_cnt[i];
                if lc > 0 && rc > 0 {
                    let cost = lc as f64 * half_area_v3(llo, lhi) + rc as f64 * r_area[i];
                    if cost < best_cost {
                        best_cost = cost;
                        best_axis = axis;
                        best_split = origin + ext * ((i + 1) as f64 / BINS as f64);
                    }
                }
            }
        }
        let mid_off = if best_cost.is_finite() {
            let mut i = 0usize;
            let mut j = len;
            while i < j {
                if items[i].c[best_axis] < best_split {
                    i += 1;
                } else {
                    j -= 1;
                    items.swap(i, j);
                }
            }
            if i == 0 || i == len { len / 2 } else { i }
        } else {
            let ext = hi - lo;
            let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
            let m = len / 2;
            items.select_nth_unstable_by(m, |p, q| p.c[axis].total_cmp(&q.c[axis]));
            m
        };
        let (left, right) = items.split_at_mut(mid_off);
        let l = Self::build_sah(left, base, nodes, depth + 1);
        let r = Self::build_sah(right, base + mid_off, nodes, depth + 1);
        nodes[me].a = l as i32;
        nodes[me].b = r as u32;
        nodes[me].mid = (base + mid_off) as u32;
        me
    }

    /// The nearest point of the mesh to `p`, if closer than `limit`, and its triangle.
    /// Of triangles equally near, the first in the tree's order; of those within 1e-9 (the
    /// point on the mesh), the last. Nearer children are searched first, so the bound
    /// tightens early.
    pub fn nearest_tri(&self, p: Vec3, limit: f64) -> Option<(f64, Vec3, usize)> {
        self.nearest_tri_hint(p, limit, usize::MAX)
    }

    /// As `nearest_tri`, testing triangle `hint` first to tighten the search radius before
    /// traversing the BVH (bit-exact with `nearest_tri`, including tie-breaking by `order`).
    pub fn nearest_tri_hint(&self, p: Vec3, limit: f64, hint: usize) -> Option<(f64, Vec3, usize)> {
        if self.nodes.is_empty() {
            return None;
        }
        let nodes = &self.nodes;
        // (distance, point, place in `order`)
        let mut best: Option<(f64, Vec3, usize)> = None;
        let mut lim = limit;
        if hint < self.tris.len() {
            let v = &self.tris[hint];
            let q = closest_on_triangle(p, v[0], v[1], v[2]);
            let d = p.distance(q);
            if d < lim {
                lim = d.max(1e-9);
                best = Some((d, q, self.place[hint] as usize));
            }
        }
        let mut lim2 = lim * lim;
        let mut lim2_hi = lim2 * (1.0 + 1e-14);
        let mut stack = [(0u32, 0.0f64); 128];
        let mut top = 0;
        let (mut n, mut d2) = (0usize, box_d2(p, &nodes[0].lo, &nodes[0].hi));
        loop {
            if !(d2 > lim2_hi || (best.is_none() && d2 >= lim2)) {
                let nd = &nodes[n];
                if nd.a >= 0 {
                    // The nearer child next; skip pushing the farther child if already beyond lim2_hi.
                    let (l, r) = (nd.a as usize, nd.b as usize);
                    let dl = box_d2(p, &nodes[l].lo, &nodes[l].hi);
                    let dr = box_d2(p, &nodes[r].lo, &nodes[r].hi);
                    if dl <= dr {
                        if dr <= lim2_hi {
                            stack[top] = (r as u32, dr);
                            top += 1;
                        }
                        (n, d2) = (l, dl);
                    } else {
                        if dl <= lim2_hi {
                            stack[top] = (l as u32, dl);
                            top += 1;
                        }
                        (n, d2) = (r, dr);
                    }
                    continue;
                }
                let a = (-nd.a - 1) as usize;
                let cnt = nd.b as usize;
                for (off, (v, lo, hi)) in self.placed[a..a + cnt].iter().enumerate() {
                    // The triangle's box first: no nearer than that.
                    if box_d2(p, lo, hi) > lim2_hi {
                        continue;
                    }
                    let q = closest_on_triangle(p, v[0], v[1], v[2]);
                    let qd2 = (p - q).length_sq();
                    if qd2 > lim2_hi {
                        continue;
                    }
                    let d = qd2.sqrt();
                    let at = a + off;
                    if TriTree::better(d, at, best.map(|b| (b.0, b.2)), lim) {
                        lim = d.max(1e-9);
                        lim2 = lim * lim;
                        lim2_hi = lim2 * (1.0 + 1e-14);
                        best = Some((d, q, at));
                    }
                }
            }
            if top == 0 {
                break;
            }
            top -= 1;
            (n, d2) = (stack[top].0 as usize, stack[top].1);
        }
        best.map(|(d, q, at)| (d, q, self.order[at]))
    }

    /// Whether a triangle `d` away, at `at` in the order, goes before the best so far.
    pub fn better(d: f64, at: usize, best: Option<(f64, usize)>, lim: f64) -> bool {
        match best {
            None => d < lim,
            Some((_, bat)) if d < 1e-9 && lim <= 1e-9 => at > bat,
            Some((bd, bat)) => d < bd || (d == bd && at < bat),
        }
    }

    /// Which of `found` is `nearest_tri(p, limit)`, given that every triangle closer than
    /// `limit` is among them: the same search, going only where they are. (No other triangle
    /// is ever taken, so none moves the bound.)
    pub fn first_met(&self, p: Vec3, limit: f64, found: &[(f64, Vec3, usize)]) -> Option<(f64, Vec3, usize)> {
        let mut places = [(0u32, 0u32); 16];
        if found.len() > places.len() {
            return self.nearest_tri(p, limit);
        }
        for (i, f) in found.iter().enumerate() {
            places[i] = (self.place[f.2], i as u32);
        }
        let places = &mut places[..found.len()];
        places.sort_unstable();
        let node_d2 = |n: usize| box_d2(p, &self.nodes[n].lo, &self.nodes[n].hi);
        let mut best: Option<(f64, usize, usize)> = None;
        let mut lim = limit;
        // Nodes to come back to: which, its distance, its run of `order` and of `places`.
        // (Each holds one of `found` at least.)
        let mut stack = [(0usize, 0.0f64, 0usize, 0usize, 0usize, 0usize); 16];
        let mut top = 1;
        stack[0] = (0, node_d2(0), 0, self.order.len(), 0, places.len());
        while top > 0 {
            top -= 1;
            let (n, d2, a, b, i, j) = stack[top];
            if i == j || d2 > lim * lim || (best.is_none() && d2 >= lim * lim) {
                continue;
            }
            let c = self.nodes[n].a;
            if c < 0 {
                for &(at, k) in &places[i..j] {
                    let (at, d) = (at as usize, found[k as usize].0);
                    let (_, lo, hi) = &self.placed[at];
                    if box_d2(p, lo, hi) <= lim * lim && TriTree::better(d, at, best.map(|b| (b.0, b.1)), lim) {
                        lim = d.max(1e-9);
                        best = Some((d, at, k as usize));
                    }
                }
                continue;
            }
            let (l, r, mid) = (c as usize, self.nodes[n].b as usize, self.nodes[n].mid as usize);
            let m = i + places[i..j].partition_point(|x| (x.0 as usize) < mid);
            let (left, right) = ((l, a, mid, i, m), (r, mid, b, m, j));
            let mut push = |(n, a, b, i, j): (usize, usize, usize, usize, usize), d2: f64| {
                stack[top] = (n, d2, a, b, i, j);
                top += 1;
            };
            if m == i {
                push(right, node_d2(r));
            } else if m == j {
                push(left, node_d2(l));
            } else {
                // The nearer child next.
                let (dl, dr) = (node_d2(l), node_d2(r));
                if dl <= dr {
                    push(right, dr);
                    push(left, dl);
                } else {
                    push(left, dl);
                    push(right, dr);
                }
            }
        }
        best.map(|b| found[b.2])
    }
}

/// The face of `mesh` nearest to `p`.
pub fn nearest_face(mesh: &ploceus_kernel::Mesh, p: Vec3) -> Option<ploceus_kernel::FaceId> {
    let to = |t: &[u32; 3]| {
        let [x, y, z] = t.map(|k| mesh.positions[k as usize]);
        closest_on_triangle(p, x, y, z).distance(p)
    };
    let at = (0..mesh.triangles.len()).map(|i| (to(&mesh.triangles[i]), i)).min_by(|u, v| u.0.total_cmp(&v.0))?.1;
    Some(mesh.tri_face[at])
}

/// The gap between two bodies found on their meshes (`d`, near `m`), settled on the exact
/// faces whose facets are nearest there: each point moved in turn to the exact surface nearest
/// the other. Kept only if it agrees with the meshes to within their sag.
pub fn exact_gap(a: &Body, ma: &ploceus_kernel::Mesh, b: &Body, mb: &ploceus_kernel::Mesh, m: Vec3, d: f64) -> f64 {
    if !d.is_finite() || d <= 1e-6 {
        return d;
    }
    let near_faces = |mesh: &ploceus_kernel::Mesh, p: Vec3| -> Vec<ploceus_kernel::FaceId> {
        let mut best: Vec<(f64, ploceus_kernel::FaceId)> = Vec::new();
        for (i, t) in mesh.triangles.iter().enumerate() {
            let [x, y, z] = t.map(|k| mesh.positions[k as usize]);
            let q = closest_on_triangle(p, x, y, z);
            best.push((q.distance(p), mesh.tri_face[i]));
        }
        best.sort_by(|u, v| u.0.total_cmp(&v.0));
        let lim = best.first().map_or(0.0, |b| b.0) + 0.05;
        let mut out: Vec<ploceus_kernel::FaceId> = best.into_iter().take_while(|b| b.0 <= lim).map(|b| b.1).collect();
        out.dedup();
        out.truncate(4);
        out
    };
    let (fa, fb) = (near_faces(ma, m), near_faces(mb, m));
    let onto = |body: &Body, faces: &[ploceus_kernel::FaceId], p: Vec3| -> Option<Vec3> {
        faces.iter().map(|&f| {
            let s = body.surface_of(f);
            let uv = s.project(p);
            s.eval(uv.x, uv.y)
        }).min_by(|u, v| u.distance(p).total_cmp(&v.distance(p)))
    };
    let (Some(mut pa), Some(mut pb)) = (onto(a, &fa, m), onto(b, &fb, m)) else { return d };
    for _ in 0..8 {
        let (Some(na), Some(nb)) = (onto(a, &fa, pb), onto(b, &fb, pa)) else { return d };
        pa = na;
        pb = nb;
    }
    // Both points on their faces (not on a face's surface carried past its edge).
    let inside = |body: &Body, faces: &[ploceus_kernel::FaceId], p: Vec3| {
        faces.iter().any(|&f| {
            let s = body.surface_of(f);
            let fp = ploceus_kernel::uvpoly::FacePoly::new(&ploceus_kernel::uvpoly::face_loops(body, f), s);
            ploceus_kernel::uvpoly::point_on_face(s, &fp, p, 1e-4)
        })
    };
    let e = pa.distance(pb);
    if (e - d).abs() <= 0.05 && inside(a, &fa, pa) && inside(b, &fb, pb) { e } else { d }
}

/// Closest point to `p` on triangle abc (Ericson, Real-Time Collision Detection 5.1.5).
pub fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// Is a point inside a body? Counted along two skew rays, which must agree.
pub fn inside_body(b: &Body, q: Vec3) -> bool {
    let odd = |d: Vec3| ploceus_kernel::ray_hits(b, q, d.normalized()).into_iter().filter(|(t, _)| *t > 1e-6).count() % 2 == 1;
    odd(Vec3 { x: 0.31, y: 0.57, z: 0.76 }) && odd(Vec3 { x: -0.62, y: 0.23, z: -0.75 })
}
