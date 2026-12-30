//! A tree of boxes over a body's triangles: where two bodies cross, and what is inside one.

use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::{Body, Mesh, MeshParams};

/// Pre-packed triangle vertices in BVH leaf order (a, b - a, c - a, original triangle index).
#[derive(Clone, Copy)]
pub struct PackedTri {
    pub a: Vec3,
    pub e1: Vec3,
    pub e2: Vec3,
    pub idx: u32,
}

/// Triangles of a mesh in a bounding-volume tree, for rays.
pub struct Bvh {
    pub m: Mesh,
    pub nodes: Vec<Node>,
    pub tris: Vec<PackedTri>,
}

pub static PART_BVHS: crate::kept::Kept<Bvh> = crate::kept::Kept::new(256);

/// Tessellate `b` with `params` and build its `Bvh`, reusing a cached `Arc<Bvh>` keyed by
/// `(body_key, chord_tol, max_angle)` across phases (`overlaps` <-> `motion`) and across
/// one-line edit rebuilds for unchanged parts.
pub fn cached_bvh(b: &Body, bk: crate::reads::Key, params: &MeshParams) -> std::sync::Arc<Bvh> {
    let mut k = crate::kept::Key::new(0x4256_4831);
    k.word(bk.0);
    k.word(bk.1);
    k.num(params.chord_tol);
    k.num(params.max_angle);
    PART_BVHS.get(k, || Bvh::new(ploceus_kernel::tessellate(b, params)), |_| true)
}

/// Compact 32-byte BVH node (2 nodes per 64-byte cache line) with conservative outward-rounded
/// single-precision bounds. Left child of inner node `k` is always `k + 1`; right child is `a`.
#[derive(Clone, Copy)]
pub struct Node {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    /// A leaf holds `n` triangles from `tris[a..]`; an inner node (`n == 0`) has children `k + 1` and `a`.
    pub a: u32,
    pub n: u32,
}

#[inline(always)]
pub fn lo_f32(p: Vec3) -> [f32; 3] {
    [(p.x as f32).next_down(), (p.y as f32).next_down(), (p.z as f32).next_down()]
}

#[inline(always)]
pub fn hi_f32(p: Vec3) -> [f32; 3] {
    [(p.x as f32).next_up(), (p.y as f32).next_up(), (p.z as f32).next_up()]
}

impl Node {
    #[inline(always)]
    pub fn lo_v3(&self) -> Vec3 {
        v3(self.lo[0] as f64, self.lo[1] as f64, self.lo[2] as f64)
    }
    #[inline(always)]
    pub fn hi_v3(&self) -> Vec3 {
        v3(self.hi[0] as f64, self.hi[1] as f64, self.hi[2] as f64)
    }
}

#[inline(always)]
pub fn safe_inv(x: f64) -> f64 {
    if x.abs() < 1e-150 {
        if x.is_sign_negative() { -1e150 } else { 1e150 }
    } else {
        1.0 / x
    }
}

/// Precomputed per-triangle bounds & centroid for fast O(N) SAH-binned BVH construction.
pub struct BuildTri {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub c: [f32; 3],
    pub idx: u32,
}

#[inline(always)]
pub fn half_area_f32(lo: [f32; 3], hi: [f32; 3]) -> f32 {
    let dx = hi[0] - lo[0];
    let dy = hi[1] - lo[1];
    let dz = hi[2] - lo[2];
    dx * (dy + dz) + dy * dz
}

impl Bvh {
    pub fn new(m: Mesh) -> Bvh {
        let mut items: Vec<BuildTri> = m
            .triangles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let p0 = m.positions[t[0] as usize];
                let p1 = m.positions[t[1] as usize];
                let p2 = m.positions[t[2] as usize];
                let lo = p0.min(p1).min(p2);
                let hi = p0.max(p1).max(p2);
                let pad = v3(1e-9, 1e-9, 1e-9);
                let c = (lo + hi) * 0.5;
                BuildTri {
                    lo: lo_f32(lo - pad),
                    hi: hi_f32(hi + pad),
                    c: [c.x as f32, c.y as f32, c.z as f32],
                    idx: i as u32,
                }
            })
            .collect();
        let mut nodes = Vec::with_capacity(items.len().saturating_mul(2).min(1 << 20));
        if !items.is_empty() {
            Self::build(&mut items, 0, &mut nodes, 0);
        }
        let tris: Vec<PackedTri> = items
            .iter()
            .map(|bt| {
                let tri = m.triangles[bt.idx as usize];
                let a = m.positions[tri[0] as usize];
                let b = m.positions[tri[1] as usize];
                let c = m.positions[tri[2] as usize];
                PackedTri { a, e1: b - a, e2: c - a, idx: bt.idx }
            })
            .collect();
        Bvh { m, nodes, tris }
    }

    pub fn build(items: &mut [BuildTri], base: usize, nodes: &mut Vec<Node>, depth: usize) -> u32 {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut clo = [f32::INFINITY; 3];
        let mut chi = [f32::NEG_INFINITY; 3];
        for bt in items.iter() {
            for k in 0..3 {
                if bt.lo[k] < lo[k] { lo[k] = bt.lo[k]; }
                if bt.hi[k] > hi[k] { hi[k] = bt.hi[k]; }
                if bt.c[k] < clo[k] { clo[k] = bt.c[k]; }
                if bt.c[k] > chi[k] { chi[k] = bt.c[k]; }
            }
        }
        let id = nodes.len() as u32;
        let len = items.len();
        nodes.push(Node { lo, hi, a: base as u32, n: len as u32 });
        if len <= 4 || depth >= 60 {
            return id;
        }
        // 8-bin Surface Area Heuristic split across all 3 axes for tight CAD BVH boxes
        // (separating giant planar triangles from dense small fillet triangles).
        const BINS: usize = 8;
        let mut best_cost = f32::INFINITY;
        let mut best_axis = 0usize;
        let mut best_split = 0.0f32;
        for axis in 0..3 {
            let ext = chi[axis] - clo[axis];
            if ext <= 1e-12 {
                continue;
            }
            let mut count = [0u32; BINS];
            let mut blo = [[f32::INFINITY; 3]; BINS];
            let mut bhi = [[f32::NEG_INFINITY; 3]; BINS];
            let scale = BINS as f32 / ext;
            let origin = clo[axis];
            for bt in items.iter() {
                let b = (((bt.c[axis] - origin) * scale) as usize).min(BINS - 1);
                count[b] += 1;
                for k in 0..3 {
                    if bt.lo[k] < blo[b][k] { blo[b][k] = bt.lo[k]; }
                    if bt.hi[k] > bhi[b][k] { bhi[b][k] = bt.hi[k]; }
                }
            }
            // Prefix from right (BINS-1 down to 1).
            let mut r_area = [0.0f32; BINS - 1];
            let mut r_cnt = [0u32; BINS - 1];
            let mut rlo = [f32::INFINITY; 3];
            let mut rhi = [f32::NEG_INFINITY; 3];
            let mut rc = 0u32;
            for i in (1..BINS).rev() {
                rc += count[i];
                if count[i] > 0 {
                    for k in 0..3 {
                        if blo[i][k] < rlo[k] { rlo[k] = blo[i][k]; }
                        if bhi[i][k] > rhi[k] { rhi[k] = bhi[i][k]; }
                    }
                }
                r_cnt[i - 1] = rc;
                r_area[i - 1] = if rc > 0 { half_area_f32(rlo, rhi) } else { 0.0 };
            }
            let mut llo = [f32::INFINITY; 3];
            let mut lhi = [f32::NEG_INFINITY; 3];
            let mut lc = 0u32;
            for i in 0..BINS - 1 {
                lc += count[i];
                if count[i] > 0 {
                    for k in 0..3 {
                        if blo[i][k] < llo[k] { llo[k] = blo[i][k]; }
                        if bhi[i][k] > lhi[k] { lhi[k] = bhi[i][k]; }
                    }
                }
                let rc = r_cnt[i];
                if lc > 0 && rc > 0 {
                    let cost = lc as f32 * half_area_f32(llo, lhi) + rc as f32 * r_area[i];
                    if cost < best_cost {
                        best_cost = cost;
                        best_axis = axis;
                        best_split = origin + ext * ((i + 1) as f32 / BINS as f32);
                    }
                }
            }
        }
        let mid = if best_cost.is_finite() {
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
            let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
            let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] { 0 } else if ext[1] >= ext[2] { 1 } else { 2 };
            let m = len / 2;
            items.select_nth_unstable_by(m, |p, q| p.c[axis].total_cmp(&q.c[axis]));
            m
        };
        let (left, right) = items.split_at_mut(mid);
        // Preserve the exact preorder (including ties between ray hits) while
        // building the independent subtrees on different cores. Only internal
        // right-child links need rebasing. Leaf offsets already refer to items.
        let right_id = if len >= 2048 && depth < 8 && ploceus_kernel::par::threads() > 1 {
            let (_, mut tail) = ploceus_kernel::par::both(
                || Self::build(left, base, nodes, depth + 1),
                || {
                    let mut tail = Vec::with_capacity(right.len());
                    Self::build(right, base + mid, &mut tail, depth + 1);
                    tail
                },
            );
            let first = nodes.len() as u32;
            for node in &mut tail {
                if node.n == 0 {
                    node.a += first;
                }
            }
            nodes.append(&mut tail);
            first
        } else {
            Self::build(left, base, nodes, depth + 1);
            Self::build(right, base + mid, nodes, depth + 1)
        };
        nodes[id as usize] = Node { lo, hi, a: right_id, n: 0 };
        id
    }

    /// The nearest triangle the ray o + t d (t > tmin) crosses: (t, triangle).
    pub fn first_hit(&self, o: Vec3, d: Vec3, tmin: f64) -> Option<(f64, usize)> {
        self.first_hit_before(o, d, tmin, f64::INFINITY)
    }

    /// As `first_hit`, for crossings before `tmax` only: boxes beyond it are not opened.
    pub fn first_hit_before(&self, o: Vec3, d: Vec3, tmin: f64, tmax: f64) -> Option<(f64, usize)> {
        self.first_hit_where(o, d, tmin, tmax, |_| true)
    }

    /// As `first_hit_before`, for triangles `keep` accepts only (those the ray enters, say).
    pub fn first_hit_where(&self, o: Vec3, d: Vec3, tmin: f64, tmax: f64, keep: impl Fn(usize) -> bool) -> Option<(f64, usize)> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<(f64, usize)> = None;
        let mut limit = tmax;
        let inv = v3(safe_inv(d.x), safe_inv(d.y), safe_inv(d.z));
        let mut stack = [(0u32, 0.0f64); 128];
        let mut top = 0;
        let root = &self.nodes[0];
        if let Some(t) = slab_at(o, inv, root.lo, root.hi, limit) {
            stack[0] = (0, t);
            top = 1;
        }
        while top > 0 {
            top -= 1;
            let (k, t0) = stack[top];
            if t0 > limit {
                continue;
            }
            let nd = &self.nodes[k as usize];
            if nd.n == 0 {
                let left = k + 1;
                let right = nd.a;
                let na = &self.nodes[left as usize];
                let nb = &self.nodes[right as usize];
                let ta = slab_at(o, inv, na.lo, na.hi, limit);
                let tb = slab_at(o, inv, nb.lo, nb.hi, limit);
                match (ta, tb) {
                    (Some(a), Some(b)) => {
                        if a <= b {
                            stack[top] = (right, b);
                            stack[top + 1] = (left, a);
                        } else {
                            stack[top] = (left, a);
                            stack[top + 1] = (right, b);
                        }
                        top += 2;
                    }
                    (Some(a), None) => {
                        stack[top] = (left, a);
                        top += 1;
                    }
                    (None, Some(b)) => {
                        stack[top] = (right, b);
                        top += 1;
                    }
                    (None, None) => {}
                }
                continue;
            }
            let start = nd.a as usize;
            let end = start + nd.n as usize;
            for tri in &self.tris[start..end] {
                if let Some(s) = ray_packed(o, d, tri)
                    && s > tmin
                    && s < limit
                    && keep(tri.idx as usize)
                {
                    limit = s;
                    best = Some((s, tri.idx as usize));
                }
            }
        }
        best
    }

    /// Segment query `a -> b` (`dir = (b - a) / len`, `len > 0`): returns the earliest hit in
    /// `(tmin, len)` accepted by `keep`, using a fast segment AABB pre-filter before `slab_at`.
    pub fn first_hit_segment(
        &self,
        a: Vec3,
        b: Vec3,
        dir: Vec3,
        len: f64,
        tmin: f64,
        keep: impl Fn(usize) -> bool,
    ) -> Option<(f64, usize)> {
        if self.nodes.is_empty() {
            return None;
        }
        let slo = lo_f32(a.min(b));
        let shi = hi_f32(a.max(b));
        let root = &self.nodes[0];
        if shi[0] < root.lo[0] || slo[0] > root.hi[0] || shi[1] < root.lo[1] || slo[1] > root.hi[1] || shi[2] < root.lo[2] || slo[2] > root.hi[2] {
            return None;
        }
        let mut best: Option<(f64, usize)> = None;
        let mut limit = len;
        let inv = v3(safe_inv(dir.x), safe_inv(dir.y), safe_inv(dir.z));
        let mut stack = [(0u32, 0.0f64); 128];
        let mut top = 0;
        if let Some(t) = slab_at(a, inv, root.lo, root.hi, limit) {
            stack[0] = (0, t);
            top = 1;
        }
        while top > 0 {
            top -= 1;
            let (k, t0) = stack[top];
            if t0 > limit {
                continue;
            }
            let nd = &self.nodes[k as usize];
            if nd.n == 0 {
                let left = k + 1;
                let right = nd.a;
                let na = &self.nodes[left as usize];
                let nb = &self.nodes[right as usize];
                let ta = if shi[0] >= na.lo[0] && slo[0] <= na.hi[0] && shi[1] >= na.lo[1] && slo[1] <= na.hi[1] && shi[2] >= na.lo[2] && slo[2] <= na.hi[2] {
                    slab_at(a, inv, na.lo, na.hi, limit)
                } else {
                    None
                };
                let tb = if shi[0] >= nb.lo[0] && slo[0] <= nb.hi[0] && shi[1] >= nb.lo[1] && slo[1] <= nb.hi[1] && shi[2] >= nb.lo[2] && slo[2] <= nb.hi[2] {
                    slab_at(a, inv, nb.lo, nb.hi, limit)
                } else {
                    None
                };
                match (ta, tb) {
                    (Some(ta), Some(tb)) => {
                        if ta <= tb {
                            stack[top] = (right, tb);
                            stack[top + 1] = (left, ta);
                        } else {
                            stack[top] = (left, ta);
                            stack[top + 1] = (right, tb);
                        }
                        top += 2;
                    }
                    (Some(ta), None) => {
                        stack[top] = (left, ta);
                        top += 1;
                    }
                    (None, Some(tb)) => {
                        stack[top] = (right, tb);
                        top += 1;
                    }
                    (None, None) => {}
                }
                continue;
            }
            let start = nd.a as usize;
            let end = start + nd.n as usize;
            for tri in &self.tris[start..end] {
                if let Some(s) = ray_packed(a, dir, tri)
                    && s > tmin
                    && s < limit
                    && keep(tri.idx as usize)
                {
                    limit = s;
                    best = Some((s, tri.idx as usize));
                }
            }
        }
        best
    }
}

impl Bvh {
    /// Whether a point is in the mesh's box.
    pub fn may_hold(&self, p: Vec3) -> bool {
        self.nodes.first().is_some_and(|n| {
            let (lo, hi) = (n.lo_v3(), n.hi_v3());
            p.x >= lo.x && p.y >= lo.y && p.z >= lo.z && p.x <= hi.x && p.y <= hi.y && p.z <= hi.z
        })
    }
    /// Whether a point is inside the mesh, by a skew ray that does not run along faces or edges.
    pub fn holds(&self, p: Vec3) -> bool {
        self.count_hits(p, v3(0.5773, 0.6123, 0.5401).normalized(), 0.0) % 2 == 1
    }
    /// How many triangles the ray o + t d (t > tmin) crosses.
    pub fn count_hits(&self, o: Vec3, d: Vec3, tmin: f64) -> usize {
        if self.nodes.is_empty() {
            return 0;
        }
        let inv = v3(safe_inv(d.x), safe_inv(d.y), safe_inv(d.z));
        let mut n = 0;
        let mut stack = [0u32; 128];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let k = stack[top];
            let nd = &self.nodes[k as usize];
            if !slab(o, inv, nd.lo, nd.hi, f64::INFINITY) {
                continue;
            }
            if nd.n == 0 {
                stack[top] = k + 1;
                stack[top + 1] = nd.a;
                top += 2;
                continue;
            }
            let start = nd.a as usize;
            let end = start + nd.n as usize;
            for tri in &self.tris[start..end] {
                if ray_packed(o, d, tri).is_some_and(|s| s > tmin) {
                    n += 1;
                }
            }
        }
        n
    }
}

/// Transform an AABB `[lo, hi]` by rigid map `map` (origin + 3 basis columns) into an AABB.
#[inline]
pub fn xform_box(lo: Vec3, hi: Vec3, orig: Vec3, ax: Vec3, ay: Vec3, az: Vec3) -> (Vec3, Vec3) {
    let c = (lo + hi) * 0.5;
    let e = (hi - lo) * 0.5;
    let nc = orig + ax * c.x + ay * c.y + az * c.z;
    let ne = v3(
        ax.x.abs() * e.x + ay.x.abs() * e.y + az.x.abs() * e.z,
        ax.y.abs() * e.x + ay.y.abs() * e.y + az.y.abs() * e.z,
        ax.z.abs() * e.x + ay.z.abs() * e.y + az.z.abs() * e.z,
    );
    (nc - ne, nc + ne)
}

/// Whether two bodies may share space: some edge of one mesh crosses a triangle of the
/// other, or one lies inside the other. False means they are apart (or only touch), so the
/// exact intersection need not be computed: that boolean is slow for parts that nest closely
/// without touching (a lid's thread round a jar's).
pub fn meshes_may_overlap(ta: &Bvh, tb: &Bvh) -> bool {
    meshes_may_overlap_posed(ta, &Frame::WORLD, tb, &Frame::WORLD)
}

/// As `meshes_may_overlap`, with `xf_a` and `xf_b` placing each mesh's local frame in world space.
/// Avoids rebuilding BVHs or running exact B-rep booleans across motion sweeps where parts do not meet.
/// (Many poses of the same two: [`crate::swept::meets`].)
pub fn meshes_may_overlap_posed(ta: &Bvh, xf_a: &Frame, tb: &Bvh, xf_b: &Frame) -> bool {
    if ta.nodes.is_empty() || tb.nodes.is_empty() {
        return false;
    }
    let to = Xf::between(xf_a, xf_b);
    if !to.boxes_meet(ta, tb) {
        return false;
    }
    let back = Xf::between(xf_b, xf_a);
    crosses(ta, tb, &to) || crosses(tb, ta, &back) || inside_of(ta, tb, &to) || inside_of(tb, ta, &back)
}

/// One mesh's coordinates in another's: where its origin is, and its axes.
#[derive(Clone, Copy)]
pub struct Xf {
    pub o: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl Xf {
    /// From `src`'s coordinates to `dst`'s.
    pub fn between(src: &Frame, dst: &Frame) -> Xf {
        let dir = |d: Vec3| v3(d.dot(dst.x), d.dot(dst.y), d.dot(dst.z));
        Xf { o: dst.to_local(src.origin), x: dir(src.x), y: dir(src.y), z: dir(src.z) }
    }
    #[inline(always)]
    pub fn point(&self, p: Vec3) -> Vec3 {
        self.o + self.x * p.x + self.y * p.y + self.z * p.z
    }
    pub fn dir(&self, d: Vec3) -> Vec3 {
        self.x * d.x + self.y * d.y + self.z * d.z
    }
    #[inline(always)]
    pub fn aabb(&self, lo: Vec3, hi: Vec3) -> (Vec3, Vec3) {
        xform_box(lo, hi, self.o, self.x, self.y, self.z)
    }
    /// Whether the box of all of `ta` reaches that of `tb`.
    pub fn boxes_meet(&self, ta: &Bvh, tb: &Bvh) -> bool {
        let (alo, ahi) = self.aabb(ta.nodes[0].lo_v3(), ta.nodes[0].hi_v3());
        let (blo, bhi) = (tb.nodes[0].lo_v3(), tb.nodes[0].hi_v3());
        !(alo.x > bhi.x || blo.x > ahi.x || alo.y > bhi.y || blo.y > ahi.y || alo.z > bhi.z || blo.z > ahi.z)
    }
}

/// Whether an edge of `src`, placed by `xf` in `dst`'s coordinates, crosses a triangle of `dst`.
pub fn crosses(src: &Bvh, dst: &Bvh, xf: &Xf) -> bool {
    let (dlo, dhi) = (dst.nodes[0].lo_v3(), dst.nodes[0].hi_v3());
    let mut stack = [0u32; 128];
    let mut top = 1usize;
    while top > 0 {
        top -= 1;
        let k = stack[top];
        let nd = &src.nodes[k as usize];
        let (nlo, nhi) = xf.aabb(nd.lo_v3(), nd.hi_v3());
        if nlo.x > dhi.x || dlo.x > nhi.x || nlo.y > dhi.y || dlo.y > nhi.y || nlo.z > dhi.z || dlo.z > nhi.z {
            continue;
        }
        if nd.n == 0 {
            stack[top] = k + 1;
            stack[top + 1] = nd.a;
            top += 2;
            continue;
        }
        let start = nd.a as usize;
        let end = start + nd.n as usize;
        for pt in &src.tris[start..end] {
            let t = src.m.triangles[pt.idx as usize];
            for k in 0..3 {
                let (u, v) = (t[k], t[(k + 1) % 3]);
                // Each edge is shared by two triangles: test it once.
                if u >= v {
                    continue;
                }
                let (p, q) = (xf.point(src.m.positions[u as usize]), xf.point(src.m.positions[v as usize]));
                if p.x.max(q.x) < dlo.x || p.x.min(q.x) > dhi.x || p.y.max(q.y) < dlo.y || p.y.min(q.y) > dhi.y || p.z.max(q.z) < dlo.z || p.z.min(q.z) > dhi.z {
                    continue;
                }
                if dst.first_hit_segment(p, q, q - p, 1.0 - 1e-9, 1e-9, |_| true).is_some() {
                    return true;
                }
            }
        }
    }
    false
}

/// At which of a motion's poses an edge of one mesh crosses a triangle of the other: as [`crosses`]
/// both ways says of each. The poses are looked at together: runs of them, for whole branches of
/// both trees, are ruled out by the box of where a branch gets to in all of them.
pub struct Crossing<'a> {
    pub a: &'a Bvh,
    pub b: &'a Bvh,
    /// Per pose, from `a`'s coordinates to `b`'s, and back.
    pub to: &'a [Xf],
    pub back: &'a [Xf],
    pub hit: &'a mut [bool],
    /// What rounding may add to a box.
    pub pad: f64,
}

/// A leaf's corners, placed: by coordinate, for doing several at once.
pub struct Corners([[f64; 12]; 3]);

impl Corners {
    /// (A leaf bigger than the usual four triangles is never `beside` anything.)
    #[inline(always)]
    pub fn of(t: &Bvh, n: &Node, xf: &Xf) -> Option<Corners> {
        let tris = &t.tris[n.a as usize..(n.a + n.n) as usize];
        if tris.len() > 4 {
            return None;
        }
        let mut out = [[0.0; 12]; 3];
        for i in 0..4 {
            let t = &tris[i.min(tris.len() - 1)];
            let (a, u, v) = (xf.point(t.a), xf.dir(t.e1), xf.dir(t.e2));
            for (k, p) in [a, a + u, a + v].into_iter().enumerate() {
                (out[0][3 * i + k], out[1][3 * i + k], out[2][3 * i + k]) = (p.x, p.y, p.z);
            }
        }
        Some(Corners(out))
    }
}

pub trait Beside {
    /// Whether all are on one side of a triangle's plane, by more than `tol`.
    fn beside(&self, t: &PackedTri, tol: f64) -> bool;
}

impl Beside for Option<Corners> {
    #[inline(always)]
    fn beside(&self, t: &PackedTri, tol: f64) -> bool {
        let Some(Corners([x, y, z])) = self else { return false };
        let n = t.e1.cross(t.e2);
        let tol = tol * (n.x.abs() + n.y.abs() + n.z.abs());
        let from = n.dot(t.a);
        let d: [f64; 12] = std::array::from_fn(|i| n.x * x[i] + n.y * y[i] + n.z * z[i] - from);
        let (mut over, mut under) = (true, true);
        for d in d {
            over &= d > tol;
            under &= d < -tol;
        }
        over || under
    }
}

impl Crossing<'_> {
    pub fn run(&mut self) {
        let far = |t: &Bvh| t.nodes[0].lo.iter().chain(&t.nodes[0].hi).fold(0.0f64, |m, &v| m.max(f64::from(v).abs()));
        self.pad = 1e-6 * (1.0 + far(self.a) + far(self.b));
        self.look(0, 0, 0, self.to.len());
    }

    /// Branch `i` of `a` against branch `j` of `b` in the poses `from..upto` not known to cross yet.
    pub fn look(&mut self, i: u32, j: u32, mut from: usize, mut upto: usize) {
        while from < upto && self.hit[from] {
            from += 1;
        }
        while from < upto && self.hit[upto - 1] {
            upto -= 1;
        }
        if from == upto {
            return;
        }
        let (na, nb) = (self.a.nodes[i as usize], self.b.nodes[j as usize]);
        let apart = |lo: Vec3, hi: Vec3, n: &Node, pad: f64| {
            let (nlo, nhi) = (n.lo_v3(), n.hi_v3());
            lo.x > nhi.x + pad || nlo.x > hi.x + pad || lo.y > nhi.y + pad || nlo.y > hi.y + pad || lo.z > nhi.z + pad || nlo.z > hi.z + pad
        };
        let size = |lo: Vec3, hi: Vec3| (hi.x - lo.x) + (hi.y - lo.y) + (hi.z - lo.z);
        // Where the one gets to in the other's coordinates, both ways.
        let swept = |of: &Node, xf: &[Xf]| {
            let (lo, hi) = (of.lo_v3(), of.hi_v3());
            let mut all = xf[from].aabb(lo, hi);
            for x in &xf[from + 1..upto] {
                let (l, h) = x.aabb(lo, hi);
                all = (all.0.min(l), all.1.max(h));
            }
            all
        };
        let (alo, ahi) = swept(&na, self.to);
        if apart(alo, ahi, &nb, self.pad) {
            return;
        }
        let (blo, bhi) = swept(&nb, self.back);
        if apart(blo, bhi, &na, self.pad) {
            return;
        }
        if na.n > 0 && nb.n > 0 {
            for k in from..upto {
                if self.hit[k] {
                    continue;
                }
                let (lo, hi) = self.to[k].aabb(na.lo_v3(), na.hi_v3());
                if apart(lo, hi, &nb, self.pad) {
                    continue;
                }
                let (lo, hi) = self.back[k].aabb(nb.lo_v3(), nb.hi_v3());
                if apart(lo, hi, &na, self.pad) {
                    continue;
                }
                // Most pairs of leaves whose boxes meet are apart all the same: on one side of each
                // of the triangles.
                let corners = Corners::of(self.a, &na, &self.to[k]);
                let tol = self.pad * 1e-3;
                if self.b.tris[nb.a as usize..(nb.a + nb.n) as usize].iter().all(|t| corners.beside(t, tol)) {
                    continue;
                }
                let corners = Corners::of(self.b, &nb, &self.back[k]);
                if self.a.tris[na.a as usize..(na.a + na.n) as usize].iter().all(|t| corners.beside(t, tol)) {
                    continue;
                }
                self.hit[k] = self.leaves(self.a, &na, self.b, &nb, &self.to[k]) || self.leaves(self.b, &nb, self.a, &na, &self.back[k]);
            }
            return;
        }
        let (sa, sb) = (size(na.lo_v3(), na.hi_v3()), size(nb.lo_v3(), nb.hi_v3()));
        // What the motion adds to the boxes: worth halving once it is what makes them big.
        let more = (size(alo, ahi) - sa).max(size(blo, bhi) - sb);
        if upto - from > 1 && more > 0.7 * sa.max(sb) {
            let half = (from + upto) / 2;
            self.look(i, j, from, half);
            self.look(i, j, half, upto);
        } else if nb.n > 0 || na.n == 0 && sa >= sb {
            self.look(i + 1, j, from, upto);
            self.look(na.a, j, from, upto);
        } else {
            self.look(i, j + 1, from, upto);
            self.look(i, nb.a, from, upto);
        }
    }

    /// Whether an edge of `src`'s leaf crosses a triangle of `dst`'s.
    pub fn leaves(&self, src: &Bvh, ns: &Node, dst: &Bvh, nd: &Node, xf: &Xf) -> bool {
        let (dlo, dhi) = (nd.lo_v3() - v3(self.pad, self.pad, self.pad), nd.hi_v3() + v3(self.pad, self.pad, self.pad));
        for pt in &src.tris[ns.a as usize..(ns.a + ns.n) as usize] {
            let t = src.m.triangles[pt.idx as usize];
            for k in 0..3 {
                let (u, v) = (t[k], t[(k + 1) % 3]);
                // Each edge is shared by two triangles: test it once.
                if u >= v {
                    continue;
                }
                let (p, q) = (xf.point(src.m.positions[u as usize]), xf.point(src.m.positions[v as usize]));
                if p.x.max(q.x) < dlo.x || p.x.min(q.x) > dhi.x || p.y.max(q.y) < dlo.y || p.y.min(q.y) > dhi.y || p.z.max(q.z) < dlo.z || p.z.min(q.z) > dhi.z {
                    continue;
                }
                let near = dst.tris[nd.a as usize..(nd.a + nd.n) as usize].iter().any(|tri| ray_packed(p, q - p, tri).is_some_and(|s| s > 1e-9 && s < 1.0 - 1e-9));
                // (Said the same way as for one pose: rounding decides where faces just touch.)
                if near && dst.first_hit_segment(p, q, q - p, 1.0 - 1e-9, 1e-9, |_| true).is_some() {
                    return true;
                }
            }
        }
        false
    }
}

/// A point just inside `src`, tested against `dst` by ray parity (an odd direction, so the ray
/// does not run along edges).
pub fn inside_of(src: &Bvh, dst: &Bvh, xf: &Xf) -> bool {
    let Some(t) = src.m.triangles.first() else { return false };
    let [p, q, r] = t.map(|i| xf.point(src.m.positions[i as usize]));
    let Some(n) = (q - p).cross(r - p).try_normalized() else { return false };
    let pt = (p + q + r) / 3.0 - n * 1e-3;
    dst.count_hits(pt, v3(0.5773, 0.5774, 0.5775), 0.0) % 2 == 1
}

impl Bvh {
    /// The box of the whole mesh.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        (self.nodes[0].lo_v3(), self.nodes[0].hi_v3())
    }
    /// Whether the box from `lo` to `hi` meets that of a few triangles together (a leaf's).
    pub fn any_box(&self, lo: Vec3, hi: Vec3) -> bool {
        let (lo, hi) = (lo_f32(lo), hi_f32(hi));
        let mut stack = [0u32; 128];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let k = stack[top];
            let nd = &self.nodes[k as usize];
            if (0..3).any(|i| nd.lo[i] > hi[i] || lo[i] > nd.hi[i]) {
                continue;
            }
            if nd.n > 0 {
                return true;
            }
            stack[top] = k + 1;
            stack[top + 1] = nd.a;
            top += 2;
        }
        false
    }
    /// Whether any triangle of the leaves whose boxes touch this one is as asked.
    pub fn any_near(&self, lo: Vec3, hi: Vec3, is: impl Fn(usize) -> bool) -> bool {
        let (lo, hi) = (lo_f32(lo), hi_f32(hi));
        let mut stack = [0u32; 128];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let k = stack[top];
            let nd = &self.nodes[k as usize];
            if (0..3).any(|i| nd.lo[i] > hi[i] || lo[i] > nd.hi[i]) {
                continue;
            }
            if nd.n > 0 {
                if self.tris[nd.a as usize..(nd.a + nd.n) as usize].iter().any(|t| is(t.idx as usize)) {
                    return true;
                }
                continue;
            }
            stack[top] = k + 1;
            stack[top + 1] = nd.a;
            top += 2;
        }
        false
    }
    /// Every triangle of the leaves that `open` lets it into, box by box.
    pub fn each_leaf(&self, open: impl Fn(Vec3, Vec3) -> bool, mut each: impl FnMut(usize)) {
        let mut stack = vec![0u32];
        while let Some(k) = stack.pop() {
            let nd = &self.nodes[k as usize];
            if !open(nd.lo_v3(), nd.hi_v3()) {
                continue;
            }
            if nd.n == 0 {
                stack.extend([k + 1, nd.a]);
            } else {
                self.tris[nd.a as usize..(nd.a + nd.n) as usize].iter().for_each(|t| each(t.idx as usize));
            }
        }
    }
}

#[inline(always)]
pub fn slab(o: Vec3, inv: Vec3, lo: [f32; 3], hi: [f32; 3], limit: f64) -> bool {
    slab_at(o, inv, lo, hi, limit).is_some()
}

/// Where the ray enters the box (0 from inside), when that is before `limit`.
/// Boxes are pre-padded and outward-rounded at build time, and `inv` is finite, so branchless
/// `min`/`max` produces exact, NaN-free slab bounds.
#[inline(always)]
pub fn slab_at(o: Vec3, inv: Vec3, lo: [f32; 3], hi: [f32; 3], limit: f64) -> Option<f64> {
    let ax = (lo[0] as f64 - o.x) * inv.x;
    let bx = (hi[0] as f64 - o.x) * inv.x;
    let ay = (lo[1] as f64 - o.y) * inv.y;
    let by = (hi[1] as f64 - o.y) * inv.y;
    let az = (lo[2] as f64 - o.z) * inv.z;
    let bz = (hi[2] as f64 - o.z) * inv.z;
    let t0 = 0.0f64.max(ax.min(bx)).max(ay.min(by)).max(az.min(bz));
    let t1 = limit.min(ax.max(bx)).min(ay.max(by)).min(az.max(bz));
    (t0 <= t1).then_some(t0)
}

#[inline(always)]
pub fn ray_packed(o: Vec3, d: Vec3, tri: &PackedTri) -> Option<f64> {
    let p = d.cross(tri.e2);
    let det = tri.e1.dot(p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - tri.a;
    let u = s.dot(p) * inv;
    if u < -1e-9 || u > 1.0 + 1e-9 {
        return None;
    }
    let q = s.cross(tri.e1);
    let v = d.dot(q) * inv;
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    Some(tri.e2.dot(q) * inv)
}
