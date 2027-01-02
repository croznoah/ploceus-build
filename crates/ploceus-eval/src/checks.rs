//! Checks that run on every build, and the measures `check` lines compare.
//!
//! - Walls too thin to print (W0530): opposite, nearly parallel faces closer than two lines
//!   of a 0.4 mm nozzle. Wedge tips, thread ridges and gear teeth are not walls (their faces
//!   are not parallel) and are left alone; overhangs and supports are the slicer's business.
//! - Threads on two parts that share an axis but will not screw together (W0531, W0532).
//! - Measures for `check`: `min_wall(part)`, `volume(part)` or `volume(part.feature)`,
//!   `width/depth/height(part)` and `gap(a, b)`, so a design's requirements are re-tested on
//!   every build (`check volume(mug.cavity) >= 350 ml`).
//! - Motion when let go (`moves`, `lands`), followed by the quasi-static engine in `rigid`.

use ploceus_geom::math::Math;
use crate::reads::{Fp, body_key};
use crate::value::Value;
use crate::material::Weight;
use crate::{Ev, PartModel};
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::{Body, Mesh, MeshParams};
use ploceus_lang::ast::{Arg, BinOp, Expr, ExprKind, File, Item};
use ploceus_lang::diag::{Diag, Span};
use ploceus_lang::units::{Dim, trim};


/// A thread feature, where it is: its axis runs from `origin` along `dir` for `len`.
#[derive(Clone, Debug)]
pub(crate) struct ThreadRec {
    pub feature: String,
    pub size: String,
    pub d: f64,
    pub pitch: f64,
    pub real: bool,
    pub internal: bool,
    pub origin: Vec3,
    pub dir: Vec3,
    pub len: f64,
    /// A point on the middle of its ridge (or groove): with the axis and pitch, how it is turned.
    pub ridge: Vec3,
}

impl ThreadRec {
    pub fn new(feature: &str, size: &str, d: f64, pitch: f64, real: bool, internal: bool, frame: &Frame, len: f64, ridge: Vec3) -> ThreadRec {
        // An added thread stands out of its face; a cut one goes in.
        let dir = if internal { -frame.z } else { frame.z };
        ThreadRec { feature: feature.to_string(), size: size.to_string(), d, pitch, real, internal, origin: frame.origin, dir, len, ridge }
    }

    /// Whether the two share an axis (either way round).
    pub fn coaxial(&self, other: &ThreadRec) -> bool {
        let off = other.origin - self.origin;
        self.dir.dot(other.dir).abs() > 0.999 && (off - self.dir * off.dot(self.dir)).length() < 0.5
    }

    /// How far this thread has to turn about `axis` (its own, either way round), in degrees from
    /// 0 to 360, for its ridge to run down the middle of `other`'s groove. (Every thread is right
    /// handed, and a right-hand helix is one from either end.)
    pub fn out_of_step(&self, other: &ThreadRec, axis: Vec3) -> f64 {
        let f = Frame::from_normal(other.origin, axis);
        let start = |t: &ThreadRec| {
            let q = f.to_local(t.ridge);
            q.z / t.pitch - q.y.datan2(q.x) / std::f64::consts::TAU
        };
        (start(self) - start(other)).rem_euclid(1.0) * 360.0
    }
}

// ---------------------------------------------------------------------------------------
// Rays against a mesh

/// Pre-packed triangle vertices in BVH leaf order (a, b - a, c - a, original triangle index).
#[derive(Clone, Copy)]
struct PackedTri {
    a: Vec3,
    e1: Vec3,
    e2: Vec3,
    idx: u32,
}

/// Triangles of a mesh in a bounding-volume tree, for rays.
pub(crate) struct Bvh {
    pub m: Mesh,
    nodes: Vec<Node>,
    tris: Vec<PackedTri>,
}

static PART_BVHS: crate::kept::Kept<Bvh> = crate::kept::Kept::new(256);

/// Tessellate `b` with `params` and build its `Bvh`, reusing a cached `Arc<Bvh>` keyed by
/// `(body_key, chord_tol, max_angle)` across phases (`overlaps` <-> `motion`) and across
/// one-line edit rebuilds for unchanged parts.
pub(crate) fn cached_bvh(b: &Body, bk: crate::reads::Key, params: &MeshParams) -> std::sync::Arc<Bvh> {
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
struct Node {
    lo: [f32; 3],
    hi: [f32; 3],
    /// A leaf holds `n` triangles from `tris[a..]`; an inner node (`n == 0`) has children `k + 1` and `a`.
    a: u32,
    n: u32,
}

#[inline(always)]
fn lo_f32(p: Vec3) -> [f32; 3] {
    [(p.x as f32).next_down(), (p.y as f32).next_down(), (p.z as f32).next_down()]
}

#[inline(always)]
fn hi_f32(p: Vec3) -> [f32; 3] {
    [(p.x as f32).next_up(), (p.y as f32).next_up(), (p.z as f32).next_up()]
}

impl Node {
    #[inline(always)]
    fn lo_v3(&self) -> Vec3 {
        v3(self.lo[0] as f64, self.lo[1] as f64, self.lo[2] as f64)
    }
    #[inline(always)]
    fn hi_v3(&self) -> Vec3 {
        v3(self.hi[0] as f64, self.hi[1] as f64, self.hi[2] as f64)
    }
}

#[inline(always)]
fn safe_inv(x: f64) -> f64 {
    if x.abs() < 1e-150 {
        if x.is_sign_negative() { -1e150 } else { 1e150 }
    } else {
        1.0 / x
    }
}

/// Precomputed per-triangle bounds & centroid for fast O(N) SAH-binned BVH construction.
struct BuildTri {
    lo: [f32; 3],
    hi: [f32; 3],
    c: [f32; 3],
    idx: u32,
}

#[inline(always)]
fn half_area_f32(lo: [f32; 3], hi: [f32; 3]) -> f32 {
    let dx = hi[0] - lo[0];
    let dy = hi[1] - lo[1];
    let dz = hi[2] - lo[2];
    dx * (dy + dz) + dy * dz
}

impl Bvh {
    pub(crate) fn new(m: Mesh) -> Bvh {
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

    fn build(items: &mut [BuildTri], base: usize, nodes: &mut Vec<Node>, depth: usize) -> u32 {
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
    pub(crate) fn first_hit(&self, o: Vec3, d: Vec3, tmin: f64) -> Option<(f64, usize)> {
        self.first_hit_before(o, d, tmin, f64::INFINITY)
    }

    /// As `first_hit`, for crossings before `tmax` only: boxes beyond it are not opened.
    pub(crate) fn first_hit_before(&self, o: Vec3, d: Vec3, tmin: f64, tmax: f64) -> Option<(f64, usize)> {
        self.first_hit_where(o, d, tmin, tmax, |_| true)
    }

    /// As `first_hit_before`, for triangles `keep` accepts only (those the ray enters, say).
    pub(crate) fn first_hit_where(&self, o: Vec3, d: Vec3, tmin: f64, tmax: f64, keep: impl Fn(usize) -> bool) -> Option<(f64, usize)> {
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
    pub(crate) fn first_hit_segment(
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
    pub(crate) fn may_hold(&self, p: Vec3) -> bool {
        self.nodes.first().is_some_and(|n| {
            let (lo, hi) = (n.lo_v3(), n.hi_v3());
            p.x >= lo.x && p.y >= lo.y && p.z >= lo.z && p.x <= hi.x && p.y <= hi.y && p.z <= hi.z
        })
    }
    /// Whether a point is inside the mesh, by a skew ray that does not run along faces or edges.
    pub(crate) fn holds(&self, p: Vec3) -> bool {
        self.count_hits(p, v3(0.5773, 0.6123, 0.5401).normalized(), 0.0) % 2 == 1
    }
    /// How many triangles the ray o + t d (t > tmin) crosses.
    pub(crate) fn count_hits(&self, o: Vec3, d: Vec3, tmin: f64) -> usize {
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
fn xform_box(lo: Vec3, hi: Vec3, orig: Vec3, ax: Vec3, ay: Vec3, az: Vec3) -> (Vec3, Vec3) {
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
pub(crate) fn meshes_may_overlap(ta: &Bvh, tb: &Bvh) -> bool {
    meshes_may_overlap_posed(ta, &Frame::WORLD, tb, &Frame::WORLD)
}

/// As `meshes_may_overlap`, with `xf_a` and `xf_b` placing each mesh's local frame in world space.
/// Avoids rebuilding BVHs or running exact B-rep booleans across motion sweeps where parts do not meet.
/// (Many poses of the same two: [`crate::swept::meets`].)
pub(crate) fn meshes_may_overlap_posed(ta: &Bvh, xf_a: &Frame, tb: &Bvh, xf_b: &Frame) -> bool {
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
pub(crate) struct Xf {
    pub o: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl Xf {
    /// From `src`'s coordinates to `dst`'s.
    pub(crate) fn between(src: &Frame, dst: &Frame) -> Xf {
        let dir = |d: Vec3| v3(d.dot(dst.x), d.dot(dst.y), d.dot(dst.z));
        Xf { o: dst.to_local(src.origin), x: dir(src.x), y: dir(src.y), z: dir(src.z) }
    }
    #[inline(always)]
    pub(crate) fn point(&self, p: Vec3) -> Vec3 {
        self.o + self.x * p.x + self.y * p.y + self.z * p.z
    }
    pub(crate) fn dir(&self, d: Vec3) -> Vec3 {
        self.x * d.x + self.y * d.y + self.z * d.z
    }
    #[inline(always)]
    pub(crate) fn aabb(&self, lo: Vec3, hi: Vec3) -> (Vec3, Vec3) {
        xform_box(lo, hi, self.o, self.x, self.y, self.z)
    }
    /// Whether the box of all of `ta` reaches that of `tb`.
    pub(crate) fn boxes_meet(&self, ta: &Bvh, tb: &Bvh) -> bool {
        let (alo, ahi) = self.aabb(ta.nodes[0].lo_v3(), ta.nodes[0].hi_v3());
        let (blo, bhi) = (tb.nodes[0].lo_v3(), tb.nodes[0].hi_v3());
        !(alo.x > bhi.x || blo.x > ahi.x || alo.y > bhi.y || blo.y > ahi.y || alo.z > bhi.z || blo.z > ahi.z)
    }
}

/// Whether an edge of `src`, placed by `xf` in `dst`'s coordinates, crosses a triangle of `dst`.
pub(crate) fn crosses(src: &Bvh, dst: &Bvh, xf: &Xf) -> bool {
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
pub(crate) struct Crossing<'a> {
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
struct Corners([[f64; 12]; 3]);

impl Corners {
    /// (A leaf bigger than the usual four triangles is never `beside` anything.)
    #[inline(always)]
    fn of(t: &Bvh, n: &Node, xf: &Xf) -> Option<Corners> {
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

trait Beside {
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
    pub(crate) fn run(&mut self) {
        let far = |t: &Bvh| t.nodes[0].lo.iter().chain(&t.nodes[0].hi).fold(0.0f64, |m, &v| m.max(f64::from(v).abs()));
        self.pad = 1e-6 * (1.0 + far(self.a) + far(self.b));
        self.look(0, 0, 0, self.to.len());
    }

    /// Branch `i` of `a` against branch `j` of `b` in the poses `from..upto` not known to cross yet.
    fn look(&mut self, i: u32, j: u32, mut from: usize, mut upto: usize) {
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
    fn leaves(&self, src: &Bvh, ns: &Node, dst: &Bvh, nd: &Node, xf: &Xf) -> bool {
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
pub(crate) fn inside_of(src: &Bvh, dst: &Bvh, xf: &Xf) -> bool {
    let Some(t) = src.m.triangles.first() else { return false };
    let [p, q, r] = t.map(|i| xf.point(src.m.positions[i as usize]));
    let Some(n) = (q - p).cross(r - p).try_normalized() else { return false };
    let pt = (p + q + r) / 3.0 - n * 1e-3;
    dst.count_hits(pt, v3(0.5773, 0.5774, 0.5775), 0.0) % 2 == 1
}

impl Bvh {
    /// The box of the whole mesh.
    pub(crate) fn bounds(&self) -> (Vec3, Vec3) {
        (self.nodes[0].lo_v3(), self.nodes[0].hi_v3())
    }
    /// Whether the box from `lo` to `hi` meets that of a few triangles together (a leaf's).
    pub(crate) fn any_box(&self, lo: Vec3, hi: Vec3) -> bool {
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
    pub(crate) fn any_near(&self, lo: Vec3, hi: Vec3, is: impl Fn(usize) -> bool) -> bool {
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
    pub(crate) fn each_leaf(&self, open: impl Fn(Vec3, Vec3) -> bool, mut each: impl FnMut(usize)) {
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
fn slab(o: Vec3, inv: Vec3, lo: [f32; 3], hi: [f32; 3], limit: f64) -> bool {
    slab_at(o, inv, lo, hi, limit).is_some()
}

/// Where the ray enters the box (0 from inside), when that is before `limit`.
/// Boxes are pre-padded and outward-rounded at build time, and `inv` is finite, so branchless
/// `min`/`max` produces exact, NaN-free slab bounds.
#[inline(always)]
fn slab_at(o: Vec3, inv: Vec3, lo: [f32; 3], hi: [f32; 3], limit: f64) -> Option<f64> {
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
fn ray_packed(o: Vec3, d: Vec3, tri: &PackedTri) -> Option<f64> {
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

// ---------------------------------------------------------------------------------------
// Wall thickness

pub(crate) use crate::walls::{Wall, walls, walls_from};

/// What [`non_text_walls`] leaves out: the features thin on purpose, and the texts.
fn not_walls(pm: &PartModel) -> (Vec<String>, Vec<&str>) {
    // A living hinge's strip and a flexure's blade are thin on purpose (their own notes size them).
    let skip = crate::mech::thin_on_purpose(pm);
    // Strokes of lettering and the gaps between them are W0600, said once per text.
    let text = pm.features.iter().filter(|f| f.summary.starts_with("text \"")).map(|f| f.name.as_str()).collect();
    (skip, text)
}

fn non_text_walls(pm: &PartModel, b: &Body, under: f64) -> Vec<Wall> {
    let (skip, text) = not_walls(pm);
    let deepest = pm.threads.iter().filter(|t| !t.real && t.internal).map(|t| 0.62 * t.pitch).fold(0.0, f64::max);
    // (Left out of the search itself: with no limit it gives the thinnest wall only.)
    let mut own = thread_features(pm);
    own.extend(text.iter().map(|t| t.to_string()));
    let mut ws = walls(b, &skip, &own, under + deepest);
    // (A thread drawn without its helix is a plain bore: the tap still cuts its full depth.)
    let taps: Vec<(&str, f64)> = pm.threads.iter().filter(|t| !t.real && t.internal).map(|t| (t.feature.as_str(), 0.5 * t.d)).collect();
    if !taps.is_empty() {
        for w in &mut ws {
            for f in [w.faces.0, w.faces.1] {
                let face = &b.faces[f.ix()];
                if let ploceus_geom::Surface::Cylinder { radius, .. } = b.surface_of(f)
                    && let Some((_, r)) = taps.iter().find(|t| t.0 == face.tag.feature && t.1 > *radius)
                    && *radius > 0.7 * r
                {
                    w.thick = (w.thick - (r - radius)).max(0.0);
                }
            }
        }
        ws.sort_by(|a, b| a.thick.total_cmp(&b.thick));
    }
    // (A wall written as just the limit is not under it.)
    ws.retain(|w| w.thick < under - 1e-3);
    ws
}

/// What of a part is thinner than one line of the nozzle, or, lying flat, than one layer.
pub(crate) fn too_thin_to_print(pm: &PartModel, p: &crate::printer::Printer, up: Vec3) -> Option<String> {
    let b = pm.body.as_ref()?;
    non_text_walls(pm, b, p.nozzle).into_iter().filter(|w| w.area >= 3.0).find_map(|w| {
        let uv = b.surface_of(w.faces.0).project(w.at);
        let flat = b.face_normal(w.faces.0, uv.x, uv.y).dot(up).abs() > 0.7;
        let (least, what) = if flat { (p.layer, "layer") } else { (p.nozzle, "line of the nozzle") };
        (w.thick < least - 5e-3).then(|| {
            format!("`{}` is only {} mm thick near {} (between `{}` and `{}`), less than one {what} ({} mm): it does not print", pm.name, trim((w.thick * 100.0).round() / 100.0), pt(w.at), b.faces[w.faces.0.ix()].tag, b.faces[w.faces.1.ix()].tag, trim(least))
        })
    })
}

fn thread_features(pm: &PartModel) -> Vec<String> {
    pm.threads.iter().map(|t| t.feature.clone()).collect()
}

pub(crate) fn part_spans(file: &File) -> Vec<(String, Span)> {
    file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some((p.name.name.clone(), p.name.span)) } else { None }).collect()
}

pub(crate) fn pt(p: Vec3) -> String {
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    format!("({}, {}, {})", r(p.x), r(p.y), r(p.z))
}

/// W0530 for every printed part: walls thinner than two nozzle lines.
pub(crate) fn thin_walls(ev: &mut Ev, file: &File) {
    let spans = part_spans(file);
    let mut out = Vec::new();
    let todo: Vec<(&PartModel, &Body, Span, usize)> = ev
        .parts
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.given && crate::material::is_printed(p))
        .filter_map(|(i, pm)| Some((pm, pm.body.as_ref()?, spans.iter().find(|(n, _)| *n == pm.name)?.1, i)))
        .collect();
    // Each part's walls on its own thread; reported in part order. Two lines of the printer's
    // nozzle (`printer { nozzle: … }`, 0.4 mm when none is given).
    let printer = crate::printer::current();
    let min_wall = printer.min_wall();
    let key = |&(pm, _, _, i): &(&PartModel, &Body, Span, usize)| {
        let (skip, text) = not_walls(pm);
        Fp::new("thin walls").key(ev.parts.body(i)).debug(&skip).debug(&thread_features(pm)).debug(&text).num(min_wall).end()
    };
    let found = crate::cache::memo_all(&todo, key, |(pm, b, ..)| non_text_walls(pm, b, min_wall));
    for (&(pm, b, span, _), ws) in todo.iter().zip(found) {
        // (A spot smaller than this prints as part of what is round it; `min_wall` still tells.)
        for w in ws.iter().filter(|w| w.area >= 3.0).take(3) {
            let (fa, fb) = (&b.faces[w.faces.0.ix()].tag, &b.faces[w.faces.1.ix()].tag);
            let between = if fa == fb { format!("across `{fa}`") } else { format!("between `{fa}` and `{fb}`") };
            // Lying flat on the bed (a card, a stencil), it is so many layers thick, not lines wide.
            let up = crate::everyday::print_up(&pm.name).0;
            let level = |f: ploceus_kernel::FaceId| matches!(b.surface_of(f), ploceus_geom::Surface::Plane { frame } if frame.z.dot(up).abs() > 0.99);
            let flat = level(w.faces.0) && level(w.faces.1);
            if flat && w.thick >= 0.55 {
                continue;
            }
            out.push(
                Diag::warning(
                    "W0530",
                    format!(
                        "`{}` has a wall {} mm thick {between} near {} ({} mm² of it under {} mm): thinner than two lines of a {} mm nozzle{}, it prints weak, with gaps, or not at all",
                        pm.name,
                        trim((w.thick * 100.0).round() / 100.0),
                        pt(w.at),
                        trim(w.area.round().max(1.0)),
                        trim(min_wall),
                        trim(printer.nozzle),
                        if printer.given.contains(&"nozzle") { "" } else { " (assumed: no `printer { nozzle: … }`)" }
                    ),
                    span,
                )
                .fix(if w.thick < 0.05 {
                    "two faces run into each other there and leave a sliver with no thickness: move one of the two features away from the other, let them overlap clearly, or leave one out".to_string()
                } else {
                    // (Inside and outside corner of one wall: their radii do not go together.)
                    let round = |t: &ploceus_kernel::Tag| t.role.starts_with("round(");
                    let corner = if round(fa) && round(fb) { "; in the corner of a wall, the inner radius is the outer one less the wall, so that both turn about one centre" } else { "" };
                    // (What is left between two of the part's features: it is they that are to move.)
                    let first = pm.features.first().map_or("", |f| f.name.as_str());
                    let apart = if fa.feature != fb.feature && fa.feature != first && fb.feature != first { format!(", `{}` and `{}` further apart or narrower", fa.feature, fb.feature) } else { String::new() };
                    format!("make it {} mm or more (three lines){apart}, or solid if it need not be a wall{corner}", trim(printer.sturdy_wall()))
                }),
            );
        }
    }
    ev.diags.extend(out);
}

// ---------------------------------------------------------------------------------------
// Threads

/// W0531 / W0532: threads on two parts that share an axis and overlap along it (a lid on a
/// jar, a printed nut on a printed bolt) but will not screw together.
pub(crate) fn thread_pairs(ev: &mut Ev, file: &File) -> Vec<crate::Note> {
    let spans = part_spans(file);
    let mut notes: Vec<crate::Note> = Vec::new();
    let mut out = Vec::new();
    let all: Vec<(usize, ThreadRec)> = ev.parts.iter().enumerate().flat_map(|(i, p)| p.threads.iter().map(move |t| (i, t.clone()))).collect();
    for (x, (pi, a)) in all.iter().enumerate() {
        for (pj, b) in &all[x + 1..] {
            if pi == pj || a.internal == b.internal {
                continue;
            }
            // Same axis (either way round), and overlapping along it.
            if a.dir.dot(b.dir).abs() < 0.999 {
                continue;
            }
            let off = b.origin - a.origin;
            if (off - a.dir * off.dot(a.dir)).length() > 0.5 {
                continue;
            }
            let along = |t: &ThreadRec| {
                let (s0, s1) = ((t.origin - a.origin).dot(a.dir), (t.origin + t.dir * t.len - a.origin).dot(a.dir));
                (s0.min(s1), s0.max(s1))
            };
            let ((a0, a1), (b0, b1)) = (along(a), along(b));
            if a1.min(b1) - a0.max(b0) < 0.5 * a.pitch.min(b.pitch) {
                continue;
            }
            let (ext, int) = if a.internal { ((*pj, b), (*pi, a)) } else { ((*pi, a), (*pj, b)) };
            let (pe, pint) = (&ev.parts[ext.0], &ev.parts[int.0]);
            let (ne, ni) = (format!("{}.{}", pe.name, ext.1.feature), format!("{}.{}", pint.name, int.1.feature));
            let span = spans.iter().find(|(n, _)| *n == pint.name).or_else(|| spans.iter().find(|(n, _)| *n == pe.name)).map(|s| s.1);
            let Some(span) = span else { continue };
            let printed = !pe.given && !pint.given;
            if (ext.1.pitch - int.1.pitch).abs() > 1e-6 {
                out.push(
                    Diag::warning("W0531", format!("`{ni}` ({}) and `{ne}` ({}) share an axis but have different pitches ({} and {} mm): they will not screw together", int.1.size, ext.1.size, trim(int.1.pitch), trim(ext.1.pitch)), span)
                        .fix("give both the same pitch"),
                );
                continue;
            }
            if printed && ext.1.real != int.1.real {
                let (cos, real) = if ext.1.real { (&ni, &ne) } else { (&ne, &ni) };
                out.push(
                    Diag::warning("W0531", format!("`{real}` is a modelled thread but `{cos}` is cosmetic (no helix): as printed they will not screw together"), span)
                        .fix(format!("add `real: true` to `{cos}` too")),
                );
                continue;
            }
            if printed && !ext.1.real {
                notes.push(crate::Note::new("N0203", format!("threads `{ne}` and `{ni}` are both cosmetic: they screw together only after the hole is tapped and the rod cut with a die")));
                continue;
            }
            // Diametral clearance between the internal and external thread.
            let c = int.1.d - ext.1.d;
            let p = ext.1.pitch;
            // Radial overlap of the flanks (basic: 5/8 of the fundamental triangle).
            let overlap = 0.541 * p - c / 2.0;
            if c < 0.0 {
                out.push(
                    Diag::warning("W0532", format!("`{ni}` (d {}) is smaller than `{ne}` (d {}): the threads will not go together", trim(int.1.d), trim(ext.1.d)), span)
                        .fix(format!("make the internal thread larger than the external one: for printed threads about {} mm (d {})", trim(0.6), trim(ext.1.d + 0.6))),
                );
            } else if printed && c < 0.3 {
                out.push(
                    Diag::warning("W0532", format!("`{ni}` (d {}) is only {} mm larger than `{ne}` (d {}): printed threads this tight bind or fuse", trim(int.1.d), trim(c), trim(ext.1.d)), span)
                        .fix(format!("for printed threads make the internal one 0.4 to 0.8 mm larger (d {})", trim(ext.1.d + 0.6))),
                );
            } else if overlap < 0.3 * p {
                out.push(
                    Diag::warning("W0532", format!("`{ni}` (d {}) is {} mm larger than `{ne}` (d {}): the flanks overlap only {} mm of a {} mm pitch and will strip", trim(int.1.d), trim(c), trim(ext.1.d), trim((overlap * 100.0).round() / 100.0), trim(p)), span)
                        .fix(format!("keep the internal thread within about {} mm of the external one (d {})", trim(0.4 * p), trim(ext.1.d + 0.6f64.min(0.4 * p)))),
                );
            } else {
                notes.push(crate::Note::new("N0203", format!("threads `{ne}` and `{ni}` screw together: {} mm clearance on the diameter, {} mm between their flanks", trim(c), trim((c * 25.0).round() / 100.0))));
            }
        }
    }
    ev.diags.extend(out);
    notes
}

/// Two parts whose modelled threads screw together but as modelled run into each other, turned
/// out of step: what to write so they mesh. (`j` stands below `i` in the design, so its line can
/// name `i`'s thread.)
pub(crate) fn step_fix(ev: &Ev, i: usize, j: usize) -> Option<String> {
    let (pi, pj) = (&ev.parts[i], &ev.parts[j]);
    let (a, b) = pi.threads.iter().flat_map(|a| pj.threads.iter().map(move |b| (a, b))).find(|(a, b)| {
        a.real && b.real && a.internal != b.internal && (a.pitch - b.pitch).abs() < 1e-6 && a.coaxial(b)
    })?;
    let turn = b.out_of_step(a, b.dir);
    // (In step within a few degrees: they meet for another reason.)
    if !(4.0..=356.0).contains(&turn) {
        return None;
    }
    Some(format!(
        "the two threads are {} degrees out of step: add `mates: {}.{}` inside the `thread(…)` of `{}.{}`, which turns it to mesh and keeps it meshed when sizes change",
        trim(turn.min(360.0 - turn).round()), pi.name, a.feature, pj.name, b.feature
    ))
}

/// Whether parts `i` and `j` are joined by threads on a common axis (they come apart by
/// unscrewing, not in a straight line).
pub(crate) fn screwed(ev: &Ev, i: usize, j: usize) -> bool {
    ev.parts[i].threads.iter().any(|a| {
        ev.parts[j].threads.iter().any(|b| {
            a.internal != b.internal && a.coaxial(b)
        })
    }) || in_tapped(&ev.parts[i], &ev.parts[j])
        || in_tapped(&ev.parts[j], &ev.parts[i])
}

/// Whether `a` has a screw thread drawn as a plain rod that sits in a hole `b` has tapped for it
/// (`hole(M10 tap)`).
fn in_tapped(a: &crate::PartModel, b: &crate::PartModel) -> bool {
    let Some(body) = &b.body else { return false };
    a.threads.iter().filter(|t| !t.internal && !t.real).any(|t| {
        let Some(tap) = crate::catalog::thread(&t.size).map(|c| c.tap) else { return false };
        body.faces.iter().enumerate().any(|(k, f)| match body.surface_of(ploceus_kernel::FaceId(k as u32)) {
            ploceus_geom::Surface::Cylinder { frame, radius } if f.tag.role == "bore" => {
                let off = frame.origin - t.origin;
                (2.0 * radius - tap).abs() < 0.16
                    && frame.z.dot(t.dir).abs() > 0.999
                    && (off - t.dir * off.dot(t.dir)).length() < 0.2
                    && body.bounds().is_some_and(|(lo, hi)| {
                        let (p, q) = (t.origin, t.origin + t.dir * t.len);
                        (0..3).all(|k| p[k].min(q[k]) <= hi[k] && p[k].max(q[k]) >= lo[k])
                    })
            }
            _ => false,
        })
    })
}

// ---------------------------------------------------------------------------------------
// Measures for `check`

/// Measures that take one copy of a feature made several times (`width(comb.slots[2])`), and
/// measure each copy on its own when given the whole feature.
pub(crate) const COPY_MEASURES: &[&str] = &["width", "depth", "height", "top", "bottom"];

/// The named arguments a measure takes.
fn measure_named(name: &str) -> &'static [&'static str] {
    match name {
        "width" | "depth" | "height" | "top" | "bottom" | "gap" => &["pose"],
        "clearance" => &["on", "in", "to", "pose"],
        "tip_angle" => &["with", "pose", "case"],
        "water_held" => &["pose", "case"],
        "moves" => &["load", "at", "toward", "friction", "against"],
        "stackup" | "stackup_rss" => &["tolerance", "along"],
        _ => &[],
    }
}

/// The named arguments of the checks that pass or fail by themselves, and of the simulated ones that
/// do not look for strays (`None`: it does, or it is none of ours).
fn check_named(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "assembles" => &["budget"],
        "assembly_order" => &["first", "budget"],
        "fits_bed" => &["bed"],
        "looks" => &["seen"],
        "single_solid" | "printable" | "makeable" | "plugs_in" | "meshes" | "visible" | "thermal_fit" | "drain_time" | "water_left" | "pullout" | "strip_torque" => &[],
        "snap_strain" => &["once"],
        "hinge_strain" => &["angle", "cycles"],
        "bearing" => &["load", "toward"],
        "seated" => &["on", "in", "to"],
        "latched" => &["on", "onto", "in", "to"],
        "temperature" => &["after", "case"],
        "keeps_shape" => &["in", "margin", "load", "case"],
        "air_rise" | "airflow" => &["cfd", "case"],
        "stays_upright" => &["push", "at", "toward", "with", "dynamic"],
        "stays_put" => &["slope", "with"],
        "survives_drop" => &["from", "with"],
        "cycle" => &[],
        "drive_torque" => &["case", "gravity"],
        "holds_at" => &["at", "friction", "spring", "rest", "case", "gravity"],
        "drive_time" => &["motor", "speed", "friction", "case", "gravity"],
        "wear" => &["cycles", "case", "gravity"],
        "one_way" => &["free"],
        "gear_safety" => &["torque", "cycles"],
        "sequence" => &[],
        _ => return None,
    })
}

/// A named argument the check would pass over: said, so that nothing is judged without it.
pub(crate) fn stray_arg(name: &str, args: &[Arg]) -> Option<String> {
    let known = check_named(name)?;
    let n = args.iter().filter_map(|a| a.name.as_ref()).find(|n| !known.contains(&n.name.as_str()))?;
    let near = ploceus_lang::diag::suggest(&n.name, known.iter().copied()).map_or(String::new(), |k| format!(" (did you mean `{k}:`?)"));
    let why = match (name, n.name.as_str()) {
        ("assembly_order" | "assembles", "pose") => "; it looks at the parts as they are drawn: draw them the way they are put together",
        (_, "friction") => "; it is worked out without rubbing",
        _ => "",
    };
    let takes = if known.is_empty() { "no named arguments".to_string() } else { known.iter().map(|k| format!("`{k}:`")).collect::<Vec<_>>().join(", ") };
    Some(format!("`{name}` has no `{}:`{near}; it takes {takes}{why}", n.name))
}

/// A named argument the measure does not take: what it does take, and the nearest name.
pub(crate) fn check_measure_args(name: &str, args: &[Arg]) -> Result<(), String> {
    // More parts than the measure reads is an error, never silently dropped.
    let pos = args.iter().filter(|a| a.name.is_none()).count();
    let most = match name {
        "min_wall" | "stackup" | "stackup_rss" => usize::MAX,
        "gap" | "clearance" => 2,
        _ => 1,
    };
    if pos > most {
        return Err(match name {
            "gap" | "clearance" => format!("`{name}` is between two parts or features, `{name}(lid, box)`; it got {pos}: write one check per pair"),
            "tip_angle" => format!("`tip_angle` measures one part; parts that stand with it go in `with:`: `tip_angle(base, with: [arm, head])`"),
            _ => format!("`{name}` measures one part or feature, `{name}(box)`; it got {pos}: write one check per part"),
        });
    }
    let known = measure_named(name);
    for a in args {
        let Some(n) = &a.name else { continue };
        if known.contains(&n.name.as_str()) {
            continue;
        }
        let near = ploceus_lang::diag::suggest(&n.name, known.iter().copied()).map_or(String::new(), |k| format!(" (did you mean `{k}:`?)"));
        let takes = if known.is_empty() {
            format!("`{name}` takes no named arguments, only what it measures (`{name}(part)` or `{name}(part.feature)`)")
        } else {
            format!("`{name}` takes {}", known.iter().map(|k| format!("`{k}:`")).collect::<Vec<_>>().join(", "))
        };
        return Err(format!("`{name}` has no `{}:` argument{near}; {takes}", n.name));
    }
    Ok(())
}

pub(crate) const MEASURES: &[&str] = &["visible", "min_wall", "volume", "width", "depth", "height", "bottom", "top", "gap", "tip_angle", "water_held", "moves", "mass", "stackup", "stackup_rss", "clearance", "overhang_area", "printed_mass", "filament", "setups", "flat_length", "flat_width"];

impl Ev {
    /// The material a `mass` check weighed, for its detail.
    pub(crate) fn measure_mass_note(&self, args: &[Arg]) -> String {
        let Some(first) = args.iter().find(|a| a.name.is_none()) else { return String::new() };
        let Ok((pm, _)) = self.measure_target(&first.value) else { return String::new() };
        match crate::matprops::mass(pm) {
            Some((_, name, true)) => format!(" ({name} assumed: say its material, `part {} material …`; solid, as modelled)", pm.name),
            Some((_, name, false)) => format!(" ({name}, solid as modelled)"),
            None => String::new(),
        }
    }

    /// Where the water stands, for the detail of a `water_held` check.
    pub(crate) fn measure_pools(&self, args: &[Arg]) -> String {
        let Some(first) = args.iter().find(|a| a.name.is_none()) else { return String::new() };
        let Ok((pm, _)) = self.measure_target(&first.value) else { return String::new() };
        let Some(b) = pm.body.as_ref() else { return String::new() };
        let p = water_held(b);
        let r = |x: f64| trim((x * 10.0).round() / 10.0);
        // Its holes let it out where something holds it up, and the counter closes them.
        let freed = if p.volume < 1.0 { 0.0 } else { p.volume - crate::cache::memo(|| pools_key(body_key(b), false), || water_held_mesh(&ploceus_kernel::tessellate(b, &MeshParams { chord_tol: 0.05, max_angle: 0.3 }), false)).volume };
        let shut = if freed > 0.1 * p.volume {
            format!("; {} of it stands over holes right through the part, which the flat counter it lies on closes: feet under it, or a channel in its underside from the holes out to the edge, let it run off", if freed > 0.95 * p.volume { "all".into() } else { format!("{} ml", r(freed / 1000.0)) })
        } else {
            String::new()
        };
        // (Which way it would have to run is what shows the thing that dams it.)
        let some = p.each.iter().take(3).filter(|e| e.0 > 0.05 * p.volume).map(|(v, low, over)| format!("{} ml deepest at {}, until it runs over at {}", trim((v / 10.0).round() / 100.0), pt(*low), pt(*over))).collect::<Vec<_>>();
        let each = match some.len() {
            0 => String::new(),
            1 => format!("; {}", some[0]),
            n => format!("; in {}{n} pools: {}", if p.each.len() > n { "mostly " } else { "" }, some.join("; ")),
        };
        format!(", up to {} mm deep, within x {}..{}, y {}..{}, z {}..{}{each}{shut}", r(p.deepest), r(p.lo.x), r(p.hi.x), r(p.lo.y), r(p.hi.y), r(p.lo.z), r(p.hi.z))
    }

    /// Where the thinnest wall is, for the detail of a `min_wall` check.
    pub(crate) fn measure_wall(&self, args: &[Arg]) -> String {
        let Ok((pm, w, others)) = self.thinnest_wall(args) else { return String::new() };
        let Some(b) = pm.body.as_ref() else { return String::new() };
        let (fa, fb) = (&b.faces[w.faces.0.ix()].tag, &b.faces[w.faces.1.ix()].tag);
        let between = if fa == fb { format!("across `{fa}`") } else { format!("between `{fa}` and `{fb}`") };
        // Several parts: which one is thinnest, and what the others came to.
        let of = if others.is_empty() {
            String::new()
        } else {
            let rest = others.iter().map(|(n, t)| format!("`{n}` {} mm", trim((t * 100.0).round() / 100.0))).collect::<Vec<_>>().join(", ");
            format!(" in `{}` (thinnest of {} parts; {rest})", pm.name, others.len() + 1)
        };
        format!("{of}, {between} near {}", pt(w.at))
    }

    /// What to do where the thinnest wall is a rounded outside corner with a sharp one inside it.
    pub(crate) fn sharp_in_rounded(&self, args: &[Arg]) -> String {
        let Ok((pm, w, _)) = self.thinnest_wall(args) else { return String::new() };
        let Some(b) = pm.body.as_ref() else { return String::new() };
        // Two faces that meet in a thin edge there: no size makes that thicker.
        let (f, g) = w.faces;
        if f != g && let Some(deg) = (0..b.edges.len() as u32).map(ploceus_kernel::EdgeId).filter(|&e| { let s = b.edge_faces(e); s.contains(&f) && s.contains(&g) }).filter_map(|e| {
            let ed = &b.edges[e.ix()];
            let p = ed.curve.eval((ed.t0 + ed.t1) / 2.0);
            let n = [f, g].map(|f| { let uv = b.surface_of(f).project(p); b.face_normal(f, uv.x, uv.y) });
            Some(180.0 - n[0].dot(n[1]).clamp(-1.0, 1.0).acos().to_degrees()).filter(|d| *d < 40.0)
        }).min_by(f64::total_cmp) {
            return format!("; fix: these two faces meet in a sharp edge of about {}° there, thin whatever the sizes are: turn or move one so that they meet more squarely, or end the tip in a flat or a round (one sharp edge like that may also be left as it is: say so, and check `min_wall` of the other features)", trim(deg.round().max(1.0)));
        }
        let round = |f: ploceus_kernel::FaceId| matches!(b.surface_of(f), ploceus_geom::Surface::Cylinder { .. }) && b.faces[f.ix()].tag.role.starts_with("corner(");
        let flat = |f: ploceus_kernel::FaceId| matches!(b.surface_of(f), ploceus_geom::Surface::Plane { .. }) && b.faces[f.ix()].tag.role.starts_with("side(");
        let (inner, outer) = match w.faces {
            (r, s) if round(r) && flat(s) => (s, r),
            (s, r) if round(r) && flat(s) => (r, s),
            _ => return String::new(),
        };
        let (inner, outer) = if flat(inner) { (inner, outer) } else { (outer, inner) };
        let ploceus_geom::Surface::Cylinder { radius, .. } = b.surface_of(outer) else { return String::new() };
        let (i, o) = (&b.faces[inner.ix()].tag.feature, &b.faces[outer.ix()].tag.feature);
        if i == o {
            return String::new();
        }
        format!("; fix: the corner of `{i}` is sharp inside the rounded one of `{o}` (r {}): round it by that less the wall, `fillet {i}.edges(along: z) …`, or `r:` where the shape takes one", trim((radius * 100.0).round() / 100.0))
    }

    /// The thinnest wall over every part `min_wall(a, b, …)` names: the part it is in, the
    /// wall, and each other part's own thinnest wall (name, mm).
    pub(crate) fn thinnest_wall(&self, args: &[Arg]) -> Result<(&PartModel, Wall, Vec<(String, f64)>), String> {
        // A list of parts, `min_wall([base, arm])`, is the same as giving them one by one.
        let pos: Vec<&Expr> = args
            .iter()
            .filter(|a| a.name.is_none())
            .flat_map(|a| match &a.value.kind {
                ExprKind::List(items) => items.iter().collect::<Vec<_>>(),
                _ => vec![&a.value],
            })
            .collect();
        if pos.is_empty() {
            return Err("`min_wall` needs a part: `min_wall(box)`, or several: `min_wall(base, arm)`".into());
        }
        let mut all: Vec<(&PartModel, Wall)> = Vec::new();
        for e in pos {
            let (pm, feat) = self.measure_target(e)?;
            if let Some(f) = feat {
                return Err(format!("`min_wall` measures whole parts: write `min_wall({})`, not `min_wall({}.{f})`", pm.name, pm.name));
            }
            let b = pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?;
            let w = non_text_walls(pm, b, f64::INFINITY).into_iter().next().ok_or_else(|| format!("`{}` has no walls between opposite faces", pm.name))?;
            all.push((pm, w));
        }
        let k = (0..all.len()).min_by(|&i, &j| all[i].1.thick.total_cmp(&all[j].1.thick)).expect("at least one part");
        let others = all.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, (p, w))| (p.name.clone(), w.thick)).collect();
        let (pm, w) = all.swap_remove(k);
        Ok((pm, w, others))
    }

    /// The box round the face `part.feature.face` names, as it is on the finished part; None
    /// where that is not what is written.
    fn face_box(&self, e: &Expr) -> Result<Option<(Vec3, Vec3)>, String> {
        let whole = crate::expr::render(e);
        if whole.matches('.').count() < 2 {
            return Ok(None);
        }
        let Ok(Value::Faces(crate::value::PartRef::Other(i), name, roles)) = self.eval(e, None, false) else { return Ok(None) };
        let (feat, copy) = crate::value::split_copy(&name);
        let pm = &self.parts[i];
        let b = pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?;
        let of = |t: &ploceus_kernel::Tag| t.feature == feat && roles.contains(&t.role) && crate::value::is_copy(t.instance, copy);
        let boxes = b.all_face_bounds();
        b.faces
            .iter()
            .zip(boxes)
            .filter(|(f, _)| of(&f.tag) || f.merged.iter().any(of))
            .filter_map(|(_, x)| x)
            .reduce(|(a, z), (c, d)| (a.min(c), z.max(d)))
            .map(Some)
            .ok_or_else(|| format!("nothing of `{whole}` is left on the finished part"))
    }

    pub(crate) fn measure_target(&self, e: &Expr) -> Result<(&PartModel, Option<String>), String> {
        if let ExprKind::Index { base, .. } = &e.kind {
            let whole = crate::expr::render(base);
            return Err(format!("this measure takes the whole feature, `{whole}`: one copy (`{}`) is measured by {}", crate::expr::render(e), COPY_MEASURES.join(", ")));
        }
        let (part, feat) = match &e.kind {
            ExprKind::Name(n) => (n.clone(), None),
            ExprKind::Field { base, field } => match &base.kind {
                ExprKind::Name(n) => (n.clone(), Some(field.name.clone())),
                _ => return Err("give a part, or part.feature (a single face only to `top`, `bottom`, `width`, `depth` and `height`)".into()),
            },
            ExprKind::List(v) => return Err(format!("this measure takes one part or part.feature, not a list of {}: write a check for each, or measure the one that carries the rest", v.len())),
            _ => return Err("give a part, or part.feature (a single face only to `top`, `bottom`, `width`, `depth` and `height`)".into()),
        };
        let pm = self.part_index.get(&part).and_then(|&i| self.parts.get(i)).ok_or_else(|| format!("no part `{part}` (write the check below the parts)"))?;
        Ok((pm, feat))
    }

    /// `gap(a, b)` and where it is.
    pub(crate) fn measure_gap(&self, args: &[ploceus_lang::ast::Arg]) -> Result<(f64, String), String> {
        let pos: Vec<&Expr> = args.iter().filter(|a| a.name.is_none()).map(|a| &a.value).collect();
        let [a, b, ..] = pos.as_slice() else { return Err("`gap` needs two parts: gap(lid, box)".into()) };
        let ((pa, fa), (pb, fb)) = (self.gap_target(a)?, self.gap_target(b)?);
        gap_of(pa, fa.as_deref(), pb, fb.as_deref()).map(|g| (g.0, g.2))
    }

    /// What a gap is measured from: a part, a feature, or one face (`pad.blade.side(+x)`).
    pub(crate) fn gap_target(&self, e: &Expr) -> Result<(&PartModel, Option<String>), String> {
        let text = crate::expr::render(e);
        let mut names = text.splitn(3, '.');
        if let (Some(part), Some(feat), Some(role)) = (names.next(), names.next(), names.next())
            && let Some(pm) = self.part_index.get(part).and_then(|&i| self.parts.get(i))
            && let Some(b) = pm.body.as_ref()
        {
            let of: Vec<&str> = b.faces.iter().flat_map(|f| std::iter::once(&f.tag).chain(&f.merged)).filter(|t| t.feature == feat).map(|t| t.role.as_str()).collect();
            if of.contains(&role) {
                return Ok((pm, Some(format!("{feat}.{role}"))));
            }
            if !of.is_empty() {
                let mut have: Vec<String> = of.iter().map(|r| format!("{part}.{feat}.{r}")).collect();
                have.sort();
                have.dedup();
                return Err(format!("`{part}.{feat}` has no face `{role}`; its faces are: {}", have.join(", ")));
            }
        }
        self.measure_target(e)
    }

    /// `part`, `part.feature`, or `part.feature[k]`: one copy of a feature made several times
    /// (counted from 1 in the order its places were written).
    pub(crate) fn measure_target_copy(&self, e: &Expr) -> Result<(&PartModel, Option<String>, Option<u32>), String> {
        let ExprKind::Index { base, index } = &e.kind else {
            return self.measure_target(e).map(|(pm, f)| (pm, f, None));
        };
        let (pm, feat) = self.measure_target(base)?;
        let Some(f) = feat else {
            return Err(format!("`{}` is a whole part: pick a copy of one of its features, like `{}.slots[2]`", pm.name, pm.name));
        };
        let n = pm.feats.iter().find(|x| x.name == f).map_or(1, |x| x.instances.len());
        match self.eval(index, None, false) {
            Ok(Value::Num(v, None)) if v.fract() == 0.0 && v >= 1.0 && v <= n as f64 => Ok((pm, Some(f), Some(v as u32))),
            _ => Err(format!("`{}.{f}` is made {n} time{}: pick a copy from [1] to [{n}]", pm.name, if n == 1 { "" } else { "s" })),
        }
    }

    /// Each copy's world box of `part.feature` (copy number, box): one box per place it was
    /// made, only copy `k` when one is picked.
    pub(crate) fn copy_boxes(&self, pm: &PartModel, f: &str, k: Option<u32>) -> Result<Vec<(u32, (Vec3, Vec3))>, String> {
        let r = pm.features.iter().find(|r| r.name == f).ok_or_else(|| format!("`{}` has no feature `{f}`", pm.name))?;
        let all = crate::copy_boxes(pm, r);
        if all.is_empty() {
            return Err(format!("`{}.{f}` has no measured extent", pm.name));
        }
        let out: Vec<_> = all.into_iter().filter(|(n, _)| crate::value::is_copy(*n, k)).collect();
        if out.is_empty() {
            return Err(format!("`{}.{f}[{}]` has no measured extent of its own", pm.name, k.unwrap_or(0)));
        }
        Ok(out)
    }

    /// A size, top or bottom of each copy of a feature made several times (copy, value). None
    /// for a part, one copy, or a feature made once.
    pub(crate) fn copy_values(&self, name: &str, args: &[Arg]) -> Option<Vec<(u32, f64)>> {
        if !COPY_MEASURES.contains(&name) {
            return None;
        }
        let first = args.iter().find(|a| a.name.is_none())?;
        let (pm, feat, k) = self.measure_target_copy(&first.value).ok()?;
        let boxes = self.copy_boxes(pm, feat.as_deref()?, k).ok()?;
        let of = |(lo, hi): &(Vec3, Vec3)| match name {
            "width" => hi.x - lo.x,
            "depth" => hi.y - lo.y,
            "height" => hi.z - lo.z,
            "top" => hi.z,
            _ => lo.z,
        };
        (boxes.len() > 1).then(|| boxes.iter().map(|(n, b)| (*n, of(b))).collect())
    }

    fn copies_measured_of(&self, name: &str, pm: &PartModel, feat: &str, k: Option<u32>) -> Result<(f64, u32, usize), String> {
        let boxes = self.copy_boxes(pm, feat, k)?;
        let of = |(lo, hi): &(Vec3, Vec3)| match name {
            "width" => hi.x - lo.x,
            "depth" => hi.y - lo.y,
            "height" => hi.z - lo.z,
            "top" => -hi.z,
            _ => lo.z,
        };
        let (n, b) = boxes.iter().min_by(|a, b| of(&a.1).total_cmp(&of(&b.1))).expect("copy_boxes gives at least one");
        let v = of(b);
        Ok((if name == "top" { -v } else { v }, *n, boxes.len()))
    }

    /// A check on a feature made several times holds only if it holds for every copy: the
    /// copy that decides it (the least for `>=`, the most for `<=`, else the first that fails)
    /// and the words for it, ` (smallest of 24 copies, [3]; each copy must pass)`.
    pub(crate) fn decisive_copy(name: &str, vals: &[(u32, f64)], fails: impl Fn(f64) -> bool, op: BinOp) -> (f64, String) {
        let least = vals.iter().min_by(|a, b| a.1.total_cmp(&b.1)).copied().unwrap_or((0, 0.0));
        let most = vals.iter().max_by(|a, b| a.1.total_cmp(&b.1)).copied().unwrap_or((0, 0.0));
        let size = !matches!(name, "top" | "bottom");
        let (pick, which) = match op {
            BinOp::Ge | BinOp::Gt => (least, if size { "smallest" } else { "lowest" }),
            BinOp::Le | BinOp::Lt => (most, if size { "largest" } else { "highest" }),
            _ => match vals.iter().find(|(_, v)| fails(*v)) {
                Some(&c) => (c, "off"),
                None => (least, "all"),
            },
        };
        let count = vals.len();
        let words = match which {
            "off" => format!(" (copy [{}] of {count}; each copy is measured on its own and must pass)", pick.0),
            "all" => format!(" (all {count} copies; each copy is measured on its own)"),
            w => format!(" ({w} of {count} copies, [{}]; each copy is measured on its own and must pass)", pick.0),
        };
        (pick.1, words)
    }

    /// `volume` of a feature made several times: all of them together.
    pub(crate) fn measure_volume_note(&self, args: &[Arg]) -> String {
        let Some(first) = args.iter().find(|a| a.name.is_none()) else { return String::new() };
        let Ok((pm, Some(f))) = self.measure_target(&first.value) else { return String::new() };
        match pm.feats.iter().find(|x| x.name == f).map_or(1, |x| x.instances.len()) {
            n if n > 1 => format!(", all {n} copies together"),
            _ => String::new(),
        }
    }

    /// `visible(phone.ph.side(-y))` or `visible(phone.screen)`: the percent of those faces'
    /// area seen straight on, nothing of any other part in front of it; and what covers the rest.
    pub(crate) fn measure_visible(&self, args: &[Arg]) -> Result<(f64, String), String> {
        let first = args.iter().find(|a| a.name.is_none()).ok_or("`visible` needs faces: `visible(phone.screen)` or `visible(phone.body.side(-y))`")?;
        let (i, feat, roles): (usize, String, Option<Vec<String>>) = match &first.value.kind {
            ExprKind::Field { base, field } if matches!(&base.kind, ExprKind::Name(_)) => {
                let ExprKind::Name(p) = &base.kind else { unreachable!() };
                let i = *self.part_index.get(p).ok_or_else(|| format!("no part `{p}` (write the check below the parts)"))?;
                (i, field.name.clone(), None)
            }
            _ => match self.eval(&first.value, None, false) {
                Ok(Value::Faces(crate::value::PartRef::Other(i), name, roles)) => (i, crate::value::split_copy(&name).0.to_string(), Some(roles)),
                _ => return Err("give the faces to see: a feature (`visible(phone.screen)`) or a face (`visible(phone.body.side(-y))`)".into()),
            },
        };
        let pm = self.parts.get(i).ok_or("no such part")?;
        let b = pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?;
        let m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.3 });
        let (mut seen, mut all) = (0.0, 0.0);
        // The faces meant: by their own name, by the one the outline gives them, or by the way they look.
        let sel = crate::value::FaceSel::of(&feat, roles.clone());
        let mut faces: Vec<usize> = b.faces.iter().enumerate().filter(|(_, f)| sel.has(&f.tag) || roles.is_some() && f.merged.iter().any(|t| sel.has(t))).map(|(k, _)| k).collect();
        if faces.is_empty()
            && let Some(ways) = crate::loads::turned_to(pm, b, &m, &sel, roles.as_deref())
        {
            faces = ways.iter().filter(|w| w.0 > 0.9).map(|w| w.1).collect();
        }
        let mut by: Vec<(String, f64)> = Vec::new();
        for (t, f) in m.triangles.iter().zip(&m.tri_face) {
            if !faces.contains(&f.ix()) {
                continue;
            }
            let [a, bb, c] = t.map(|k| m.positions[k as usize]);
            let cr = (bb - a).cross(c - a);
            let area = cr.length() / 2.0;
            if area < 1e-9 {
                continue;
            }
            let n = cr * (1.0 / cr.length());
            all += area;
            let over = |p: Vec3| {
                let q = p + n * 0.05;
                self.parts.iter().enumerate().filter(|(j, o)| *j != i && o.body.is_some()).find(|(j, _)| self.rays(*j, q, n).iter().any(|h| h.0 > 0.0)).map(|(j, _)| j)
            };
            // In small ones about 2 mm across, each looked at in its middle and near its corners, and in quarters of it where those do not agree.
            // (By one place each, 5 mm apart on a large face, three bars 2 mm wide covered 1.8% for 3.)
            let k = ((area.sqrt() / 2.0).ceil() as usize).clamp(1, 100);
            let at = |u: usize, v: usize| a + (bb - a) * (u as f64 / k as f64) + (c - a) * (v as f64 / k as f64);
            let mut open: Vec<([Vec3; 3], f64, u32)> = Vec::new();
            for u in 0..k {
                for v in 0..k - u {
                    let w = area / (k * k) as f64;
                    open.push(([at(u, v), at(u + 1, v), at(u, v + 1)], w, 0));
                    if u + v + 1 < k {
                        open.push(([at(u + 1, v), at(u + 1, v + 1), at(u, v + 1)], w, 0));
                    }
                }
            }
            while let Some((t, w, deep)) = open.pop() {
                let mid = (t[0] + t[1] + t[2]) / 3.0;
                let hit = over(mid);
                if deep < 5 && t.iter().any(|&p| over(p + (mid - p) * 0.05) != hit) {
                    let half = [(t[0] + t[1]) * 0.5, (t[1] + t[2]) * 0.5, (t[2] + t[0]) * 0.5];
                    open.extend([[t[0], half[0], half[2]], [half[0], t[1], half[1]], [half[2], half[1], t[2]], half].map(|t| (t, 0.25 * w, deep + 1)));
                    continue;
                }
                match hit.map(|j| &self.parts[j]) {
                    None => seen += w,
                    Some(o) => match by.iter_mut().find(|e| e.0 == o.name) {
                        Some(e) => e.1 += w,
                        None => by.push((o.name.clone(), w)),
                    },
                }
            }
        }
        if all == 0.0 {
            return Err(format!("`{}` has no faces from `{feat}` left to see", pm.name));
        }
        // (As said, to a tenth: exactly 90 is not 89.99.)
        let pct = (1000.0 * seen / all).round() / 10.0;
        by.sort_by(|x, y| y.1.total_cmp(&x.1));
        let covered = by.iter().map(|(n, a)| format!("`{n}` covers {}%", trim((100.0 * a / all).round()))).collect::<Vec<_>>().join(", ");
        Ok((pct, format!(" of {} mm², seen straight on{}", trim(all.round()), if covered.is_empty() { String::new() } else { format!("; {covered}") })))
    }

    /// The value of a measure call, with its unit and how to show it.
    pub(crate) fn measure(&self, name: &str, args: &[Arg]) -> Result<(f64, Dim), String> {
        if name == "visible" {
            return self.measure_visible(args).map(|(v, _)| (v, Dim::NONE));
        }
        check_measure_args(name, args)?;
        // Every part named, the thinnest of them (`measure_wall` says which part).
        if name == "min_wall" {
            return self.thinnest_wall(args).map(|(_, w, _)| (w.thick, Dim::LENGTH));
        }
        let pos: Vec<&Expr> = args.iter().filter(|a| a.name.is_none()).map(|a| &a.value).collect();
        let first = pos.first().ok_or_else(|| format!("`{name}` needs a part"))?;
        // Of one face (`bottom(tray.pocket.floor)`): where that lies on the finished part.
        if COPY_MEASURES.contains(&name)
            && let Some((lo, hi)) = self.face_box(first)?
        {
            let d = hi - lo;
            let v = match name {
                "width" => d.x,
                "depth" => d.y,
                "height" => d.z,
                "top" => hi.z,
                _ => lo.z,
            };
            return Ok((v, Dim::LENGTH));
        }
        // Each copy of a feature made several times on its own (or the one picked).
        if COPY_MEASURES.contains(&name) && matches!(first.kind, ExprKind::Index { .. } | ExprKind::Field { .. }) {
            let (pm, feat, k) = self.measure_target_copy(first)?;
            if let Some(f) = feat {
                let (v, _, _) = self.copies_measured_of(name, pm, &f, k)?;
                return Ok((v, Dim::LENGTH));
            }
        }
        let (pm, feat) = if name == "gap" { self.gap_target(first)? } else { self.measure_target(first)? };
        if name == "setups" {
            return crate::making::setups(pm).map(|n| (n, Dim::NONE));
        }
        // Laid flat: the longer side of what it is cut from, and the shorter.
        if let "flat_length" | "flat_width" = name {
            return crate::making::laid(pm).map(|s| (if name == "flat_length" { s.x.max(s.y) } else { s.x.min(s.y) }, Dim::LENGTH));
        }
        // As printed: the support it needs, its printed mass and filament (`printing`).
        if crate::printing::MEASURES.contains(&name) {
            if let Some(f) = &feat {
                return Err(format!("`{name}` measures a whole part: write `{name}({})`, not `{name}({}.{f})`", pm.name, pm.name));
            }
            return crate::printing::measure(name, pm, &crate::printing::loads());
        }
        let body = || pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name));
        // Use the same world extent as the digest. A cutter's extent is
        // clipped to the stock at that step, even if later edits remove it.
        let bounds = || match feat.as_deref() {
            Some(f) => pm.features.iter().find(|r| r.name == f)
                .ok_or_else(|| format!("`{}` has no feature `{f}`", pm.name))?
                .extent.ok_or_else(|| format!("`{}.{f}` has no measured extent", pm.name)),
            None => body().and_then(|b| b.bounds().ok_or_else(|| format!("`{}` is empty", pm.name))),
        };
        match name {
            // Solid volume times the density of its material (its own, else the printer's).
            "mass" => {
                if let Some(f) = &feat {
                    return Err(format!("`mass` weighs a whole part: write `mass({})`, not `mass({}.{f})`", pm.name, pm.name));
                }
                body()?;
                let (m, _, _) = crate::matprops::mass(pm).ok_or_else(|| crate::material::untold(pm))?;
                Ok((m, Dim::MASS))
            }
            "volume" => match feat {
                None => Ok((body().map(|_| pm.mass_props().unwrap_or_default().volume)?, Dim::VOLUME)),
                Some(f) => {
                    let i = pm.features.iter().position(|r| r.name == f).ok_or_else(|| format!("`{}` has no feature `{f}`", pm.name))?;
                    let after = pm.features[i].volume.ok_or_else(|| format!("`{}.{f}` did not build", pm.name))?;
                    let before = pm.features[..i].iter().rev().find_map(|r| r.volume).unwrap_or(0.0);
                    Ok(((after - before).abs(), Dim::VOLUME))
                }
            },
            "bottom" | "top" => {
                let (lo, hi) = bounds()?;
                Ok((if name == "bottom" { lo.z } else { hi.z }, Dim::LENGTH))
            }
            "width" | "depth" | "height" => {
                let (lo, hi) = bounds()?;
                let d = hi - lo;
                Ok((
                    match name {
                        "width" => d.x,
                        "depth" => d.y,
                        _ => d.z,
                    },
                    Dim::LENGTH,
                ))
            }
            "gap" => {
                let second = pos.get(1).ok_or("`gap` needs two parts: gap(lid, box)")?;
                let (pb, feat_b) = self.gap_target(second)?;
                gap_of(pm, feat.as_deref(), pb, feat_b.as_deref()).map(|g| (g.0, Dim::LENGTH))
            }
            "tip_angle" => {
                let mut group = vec![pm];
                for a in args.iter().filter(|a| a.name.as_ref().is_some_and(|n| n.name == "with")) {
                    for it in self.with_each(&a.value) {
                        group.push(self.measure_target(&it)?.0);
                    }
                }
                let mut bodies = Vec::new();
                for p in &group {
                    let b = p.body.as_ref().ok_or_else(|| format!("`{}` did not build", p.name))?;
                    let w = self.weight_with(p).ok_or_else(|| crate::material::untold(p))?;
                    bodies.push((b, w));
                }
                let names: Vec<&str> = group.iter().map(|p| p.name.as_str()).collect();
                bodies.extend(self.feet_of(&names));
                tip_angle(&bodies).map(|a| (a, Dim::ANGLE))
            }
            "water_held" => Ok((water_held(body()?).volume, Dim::VOLUME)),
            "moves" => self.measure_moves(args).map(|(v, _)| (v, Dim::LENGTH)),
            "stackup" | "stackup_rss" => crate::stackup::measure(self, args, name == "stackup_rss").map(|(v, _)| (v, Dim::LENGTH)),
            "clearance" => crate::seat::clearance(self, args).map(|(v, _)| (v, Dim::LENGTH)),
            _ => Err(format!("unknown measure `{name}`")),
        }
    }
}

impl Ev {
    /// The parts `with:` names, one by one: `with: [phone, bit]`, where `bit` alone stands for all of
    /// `bit[1]`, `bit[2]`, ….
    pub(crate) fn with_each(&self, e: &Expr) -> Vec<Expr> {
        let items = match &e.kind {
            ExprKind::List(v) => v.clone(),
            _ => vec![e.clone()],
        };
        // (`[for i in 1..n: bit[i]]` too: the numbers put in.)
        let whole = |e: &Expr| match self.eval(e, None, false) {
            Ok(Value::Num(v, _)) if v.fract() == 0.0 && v.abs() < 1e4 => Some(v as i64),
            _ => None,
        };
        let items: Vec<Expr> = items
            .into_iter()
            .flat_map(|it| match &it.kind {
                ExprKind::For { var, lo, hi: Some(hi), body } if let (Some(a), Some(b)) = (whole(lo), whole(hi)) => (a..=b)
                    .map(|i| {
                        let one = crate::expr::with_value(body, &var.name, &ExprKind::Num { value: i as f64, unit: None });
                        match &one.kind {
                            ExprKind::Index { base, index } if let (ExprKind::Name(n), Some(k)) = (&base.kind, whole(index)) => Expr { kind: ExprKind::Name(format!("{n}{k}")), span: one.span },
                            _ => one,
                        }
                    })
                    .collect(),
                _ => vec![it],
            })
            .collect();
        items
            .into_iter()
            .flat_map(|it| {
                let ExprKind::Name(n) = &it.kind else { return vec![it] };
                if self.part_index.contains_key(n) {
                    return vec![it];
                }
                let all: Vec<Expr> = (0..).skip_while(|k| *k == 0 && !self.part_index.contains_key(&format!("{n}0"))).map(|k| format!("{n}{k}")).take_while(|m| self.part_index.contains_key(m)).map(|m| Expr { kind: ExprKind::Name(m), ..it.clone() }).collect();
                if all.is_empty() { vec![it] } else { all }
            })
            .collect()
    }

    /// What a part weighs with the bought things in it, and where.
    pub(crate) fn weight_with(&self, p: &PartModel) -> Option<Weight> {
        let w = crate::material::weight_of(p)?;
        Some(self.bought.iter().filter(|b| b.0 == p.name).fold(w, |w, (_, b)| {
            let grams = w.grams + b.grams;
            Weight { grams, at: (w.at * w.grams + b.at * b.grams) / grams.max(1e-12), ..w }
        }))
    }

    /// How much of the weight of `parts` is screws and the like, said after it. Not called bought:
    /// a `part … bought` is weighed as a part of its own.
    pub(crate) fn bought_text<'a>(&self, parts: impl Iterator<Item = &'a str>) -> String {
        let of: Vec<&str> = parts.collect();
        let g: f64 = self.bought.iter().filter(|b| of.contains(&b.0.as_str())).map(|b| b.1.grams).sum();
        if g < 0.05 { String::new() } else { format!(" with {} g of screws and other hardware", trim(if g < 10.0 { (g * 10.0).round() / 10.0 } else { g.round() })) }
    }

    /// The bought feet the parts `group` stand on (stick-on pads, castors), which are not in it: under
    /// it, and lower. They are where it touches the floor, whether or not the check names them.
    fn feet(&self, group: &[&str]) -> Vec<&PartModel> {
        let boxed = |p: &PartModel| p.body.as_ref().and_then(|b| b.bounds());
        let of: Vec<(Vec3, Vec3)> = self.parts.iter().filter(|p| group.contains(&p.name.as_str())).filter_map(boxed).collect();
        let Some((low, top)) = of.iter().map(|b| (b.0.z, b.1.z)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else { return Vec::new() };
        self.parts
            .iter()
            .filter(|p| p.bought && !group.contains(&p.name.as_str()))
            .filter(|p| boxed(p).is_some_and(|(l, h)| l.z < low - 0.2 && h.z > low - 0.5 && h.z < low + 0.15 * (top - low).max(20.0) && of.iter().any(|(a, b)| l.x < b.x && h.x > a.x && l.y < b.y && h.y > a.y)))
            .collect()
    }

    /// Those feet, each with its weight (none told: next to nothing).
    fn feet_of(&self, group: &[&str]) -> Vec<(&Body, Weight)> {
        let told = |p: &PartModel| self.weight_with(p);
        self.feet(group).into_iter().filter_map(|p| Some((p.body.as_ref()?, told(p).unwrap_or(Weight { grams: 0.0, at: p.body.as_ref()?.bounds()?.0, material: "" })))).collect()
    }

    /// Said beside `tip_angle(seat)` when the part stands on others it was not asked with: the
    /// figure is of the part by itself, on its own lowest points.
    pub(crate) fn stands_on(&self, args: &[Arg]) -> String {
        let mut group: Vec<String> = Vec::new();
        for a in args {
            group.extend(self.with_each(&a.value).iter().filter_map(|e| Some(self.measure_target(e).ok()?.0.name.clone())));
        }
        let mut bodies: Vec<(&Body, Weight)> = self.parts.iter().filter(|p| group.contains(&p.name)).filter_map(|p| Some((p.body.as_ref()?, self.weight_with(p)?))).collect();
        let named: Vec<&str> = group.iter().map(String::as_str).collect();
        let feet: Vec<&str> = self.feet(&named).iter().map(|p| p.name.as_str()).collect();
        bodies.extend(self.feet_of(&named));
        // (The heaviest first; a family of ten is told by its sum.)
        let mut each: Vec<(&str, f64, bool, bool)> = self.parts.iter().filter(|p| group.contains(&p.name)).filter_map(|p| Some((p.name.as_str(), self.weight_with(p)?.grams, !p.given && crate::material::is_printed(p), crate::material::mass_of(p).is_some_and(|m| m.1 == crate::material::ASSUMED)))).collect();
        each.sort_by(|a, b| b.1.total_cmp(&a.1));
        let g = |x: f64| if x >= 10.0 { trim(x.round()) } else { trim((x * 10.0).round() / 10.0) };
        let mut weighed: Vec<String> = each.iter().take(3).map(|(n, w, printed, assumed)| format!("`{n}` {} g{}", g(*w), if *assumed { " taken as solid PLA, as neither its material nor `weighs` is given" } else if *printed { " as printed" } else { "" })).collect();
        if each.len() > 3 {
            weighed.push(format!("{} more {} g", each.len() - 3, g(each[3..].iter().map(|x| x.1).sum())));
        }
        let weighed = if weighed.is_empty() { String::new() } else { format!(" (weighed: {})", weighed.join(", ")) };
        let rocks = weighed + &match tip(&bodies) {
            Ok(t) if t.angle == 0.0 => " (it lies on a round face, with its weight on the middle of it: it rolls)".to_string(),
            Ok(t) if t.rocks > 0.0 => format!(" (rocked {} deg onto its feet first: as modelled one of them is lower than the rest)", trim((t.rocks.to_degrees() * 100.0).round() / 100.0)),
            _ => String::new(),
        };
        let rocks = rocks + &match &feet[..] {
            [] => String::new(),
            [a] => format!(" (standing on `{a}`)"),
            [a, .., b] => format!(" (standing on `{a}` to `{b}`)"),
        };
        // The push that starts to tip it, level, where it has the longest arm: the weight's moment about
        // the edge it goes over, over the height of its top.
        let rocks = rocks + &match tip(&bodies) {
            Ok(t) if t.angle > 0.0 && t.rocks == 0.0 => {
                let grams: f64 = bodies.iter().map(|b| b.1.grams).sum();
                let at = bodies.iter().fold(0.0, |z, b| z + b.1.at.z * b.1.grams) / grams.max(1e-9);
                let (lo, hi) = bodies.iter().filter_map(|b| b.0.bounds()).fold((f64::MAX, f64::MIN), |a, b| (a.0.min(b.0.z), a.1.max(b.1.z)));
                let push = grams * 9.81e-3 * (at - lo) * t.angle.dtan() / (hi - lo).max(1e-9);
                if t.angle.to_degrees() < 85.0 && push > 0.0 { format!(" (a push of {} N, level at its top, {} mm up, starts to tip it{})", trim(if push < 10.0 { (push * 10.0).round() / 10.0 } else { push.round() }), trim((hi - lo).round()), way(&t, &bodies)) } else { String::new() }
            }
            _ => String::new(),
        };
        let boxed = |p: &PartModel| p.body.as_ref().and_then(|b| b.bounds());
        let of: Vec<(Vec3, Vec3)> = self.parts.iter().filter(|p| group.contains(&p.name)).filter_map(boxed).collect();
        let Some(low) = of.iter().map(|b| b.0.z).min_by(f64::total_cmp) else { return rocks };
        let mut under: Vec<&str> = self
            .parts
            .iter()
            .filter(|p| !p.outside() && !group.contains(&p.name) && !feet.contains(&p.name.as_str()))
            .filter(|p| boxed(p).is_some_and(|(l, h)| l.z < low - 1.0 && h.z > low - 1.0 && of.iter().any(|(a, b)| l.x < b.x && h.x > a.x && l.y < b.y && h.y > a.y)))
            .map(|p| p.name.as_str())
            .collect();
        under.truncate(4);
        let bought = self.bought_text(group.iter().map(String::as_str));
        rocks + &bought + &match (under.first(), group.first()) {
            (Some(u), Some(g)) => format!(" (of `{g}` by itself, on its own lowest points; {} reach{} lower: for the whole thing, `tip_angle({u}, with: [{}])`)", under.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", "), if under.len() == 1 { "es" } else { "" }, under[1..].iter().copied().chain(group.iter().map(String::as_str)).collect::<Vec<_>>().join(", ")),
            _ => String::new(),
        }
    }
}

/// What of a triangle is inside a box (with a hundredth to spare).
fn clipped(t: &[Vec3; 3], (lo, hi): (Vec3, Vec3)) -> Vec<Vec3> {
    let mut p = t.to_vec();
    for k in 0..3 {
        for (at, side) in [(lo[k] - 0.01, 1.0), (hi[k] + 0.01, -1.0)] {
            let in_by = |q: &Vec3| (q[k] - at) * side;
            let mut out = Vec::with_capacity(p.len() + 1);
            for i in 0..p.len() {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                let (x, y) = (in_by(&a), in_by(&b));
                if x >= 0.0 {
                    out.push(a);
                }
                if (x >= 0.0) != (y >= 0.0) {
                    out.push(a + (b - a) * (x / (x - y)));
                }
            }
            p = out;
        }
    }
    p
}

/// The smallest gap between two parts (or their features' faces), as `gap(a, b)` measures it.
pub(crate) fn gap_of(pm: &PartModel, feat: Option<&str>, pb: &PartModel, feat_b: Option<&str>) -> Result<(f64, Vec3, String), String> {
    let (a, b) = (pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?, pb.body.as_ref().ok_or_else(|| format!("`{}` did not build", pb.name))?);
    let params = MeshParams { chord_tol: 0.02, max_angle: 0.25 };
    // (Bounds first: most pairs are clear of each other.)
    let near = matches!((a.bounds(), b.bounds()), (Some(p), Some(q)) if (0..3).all(|i| p.0.to_array()[i] < q.1.to_array()[i] && q.0.to_array()[i] < p.1.to_array()[i]));
    let (ma_full, mb_full) = (ploceus_kernel::tessellate(a, &params), ploceus_kernel::tessellate(b, &params));
    // Whether a face the feature is part of is another's too: then only the feature's own stretch
    // of it counts, and the exact faces, which have no such line on them, are not asked.
    let shared = std::cell::Cell::new(false);
    let submesh = |of: &PartModel, body: &Body, mesh: ploceus_kernel::Mesh, part_name: &str, f: Option<&str>| -> Result<ploceus_kernel::Mesh, String> {
        let Some(fname) = f else { return Ok(mesh) };
        let own = fname.split('.').next().unwrap_or(fname);
        let boxes: Vec<(Vec3, Vec3)> = of.features.iter().filter(|x| x.name == own).flat_map(|x| crate::copy_boxes(of, x)).map(|b| b.1).collect();
        let several = |f: ploceus_kernel::FaceId| matches!(body.surface_of(f), ploceus_geom::Surface::Plane { .. }) && std::iter::once(&body.faces[f.ix()].tag).chain(&body.faces[f.ix()].merged).any(|t| t.feature != own);
        let keep: Vec<bool> = body
            .faces
            .iter()
            .map(|face| {
                // `blade`, or one face of it: `blade.bottom`.
                let is = |t: &ploceus_kernel::Tag| t.feature == fname || fname.strip_prefix(t.feature.as_str()).and_then(|r| r.strip_prefix('.')) == Some(t.role.as_str());
                is(&face.tag) || face.merged.iter().any(is)
            })
            .collect();
        if !keep.iter().any(|&k| k) {
            return Err(format!("`{part_name}` has no faces left from `{fname}`"));
        }
        let mut remap = vec![u32::MAX; mesh.positions.len()];
        let mut positions = Vec::new();
        let mut triangles = Vec::new();
        let mut tri_face = Vec::new();
        for (i, &t) in mesh.triangles.iter().enumerate() {
            let fid = mesh.tri_face[i];
            if keep.get(fid.ix()).copied().unwrap_or(false) {
                if !boxes.is_empty() && several(fid) {
                    let whole = t.map(|i| mesh.positions[i as usize]);
                    for b in &boxes {
                        let left = clipped(&whole, *b);
                        for k in 2..left.len() {
                            let n = positions.len() as u32;
                            positions.extend([left[0], left[k - 1], left[k]]);
                            triangles.push([n, n + 1, n + 2]);
                            tri_face.push(fid);
                        }
                    }
                    shared.set(true);
                    continue;
                }
                let nt = t.map(|idx| {
                    let slot = &mut remap[idx as usize];
                    if *slot == u32::MAX {
                        *slot = positions.len() as u32;
                        positions.push(mesh.positions[idx as usize]);
                    }
                    *slot
                });
                triangles.push(nt);
                tri_face.push(fid);
            }
        }
        if triangles.is_empty() {
            return Err(format!("`{part_name}` has no faces left from `{fname}`"));
        }
        let mut out = mesh;
        out.positions = positions;
        out.triangles = triangles;
        out.tri_face = tri_face;
        Ok(out)
    };
    let ma = submesh(pm, a, ma_full, &pm.name, feat)?;
    let mb = submesh(pb, b, mb_full, &pb.name, feat_b)?;
    let reach = match (crate::mesh_box(&ma), crate::mesh_box(&mb)) {
        (Some(x), Some(y)) => (x.1.max(y.1) - x.0.min(y.0)).length(),
        _ => return Err("an empty part".into()),
    };
    // One inside the other, or partly in it: no gap, however far apart their skins are.
    if near {
        let buried = |m: &Mesh, of: &Body| {
            let bvh = cached_bvh(of, crate::reads::body_key(of), &params);
            let tree = crate::TriTree::new(&bvh.m);
            // (Corners, and the middles of facets: of two boxes as high and as wide as each other, no corner is inside.)
            let mid = m.triangles.iter().step_by((m.triangles.len() / 4000).max(1)).map(|t| t.map(|i| m.positions[i as usize])).map(|[a, b, c]| (a + b + c) * (1.0 / 3.0));
            m.positions.iter().step_by((m.positions.len() / 4000).max(1)).copied().chain(mid).find(|p| bvh.may_hold(*p) && bvh.holds(*p) && tree.nearest_tri(*p, 0.02).is_none())
        };
        if let Some(p) = buried(&ma, b).or_else(|| buried(&mb, a)) {
            return Ok((0.0, p, format!(": they overlap, near {}", pt(p))));
        }
        // (Nor is any place of a rod that goes right through a plate inside that, where its mesh has none there.)
        let (ta, tb) = (cached_bvh(a, crate::reads::body_key(a), &params), cached_bvh(b, crate::reads::body_key(b), &params));
        let same = Xf::between(&Frame::WORLD, &Frame::WORLD);
        if crosses(&ta, &tb, &same) || crosses(&tb, &ta, &same) {
            let p = match ploceus_kernel::boolean(a, b, ploceus_kernel::BoolOp::Intersect) {
                Ok(both) => Some(ploceus_kernel::mass_props(&both)).filter(|m| m.volume > 0.01).and_then(|_| both.bounds()),
                Err(e) if e.is(ploceus_kernel::FaultKind::Empty) => None,
                Err(_) => match (a.bounds(), b.bounds()) {
                    (Some(p), Some(q)) => crate::mech::sampled_overlap(&ta, &tb, p.0.max(q.0), p.1.min(q.1)).map(|m| (m.1, m.2)),
                    _ => None,
                },
            };
            if let Some((lo, hi)) = p {
                let p = (lo + hi) * 0.5;
                return Ok((0.0, p, format!(": they overlap, near {}", pt(p))));
            }
        }
    }
    let mut touch = Vec::new();
    let (d1, m1) = crate::nearest(&ma, &mb, reach, &mut touch);
    let (d2, m2) = crate::nearest(&mb, &ma, reach, &mut touch);
    let (d, m) = if d1 <= d2 { (d1, m1) } else { (d2, m2) };
    // The meshes' facets cut inside curves: settle it on the exact faces nearest
    // there (a 0.4 mm gap round a pin measures 0.4, not 0.397).
    let face = |body: &Body, mesh: &ploceus_kernel::Mesh, part: &str, asked: Option<&str>| {
        if let Some(f) = asked {
            return format!("{part}.{f}");
        }
        crate::nearest_face(mesh, m).map_or(part.to_string(), |f| format!("{part}.{}", body.faces[f.ix()].tag.feature))
    };
    let whose = format!(" at the closest, near {}, between `{}` and `{}`", pt(m), face(a, &ma, &pm.name, feat), face(b, &mb, &pb.name, feat_b));
    let exact = crate::exact_gap(a, &ma, b, &mb, m, d);
    Ok((if shared.get() && (exact - d).abs() > 0.05 { d } else { exact }, m, whose))
}

// ---------------------------------------------------------------------------------------
// How it stands and what it holds

/// How far the bodies, standing together as modelled on their lowest points, can be tilted
/// before they fall over (radians): the least, over the edges of the footprint, of the angle
/// between straight down and the line from the centre of mass to that edge. Negative when the
/// centre of mass is already outside the footprint (it falls over on its own). Each body
/// comes with its mass in grams.
pub(crate) fn tip_angle(bodies: &[(&Body, Weight)]) -> Result<f64, String> {
    tip(bodies).map(|t| t.angle)
}

/// How it would fall: the least tilt, the footprint edge it falls over (its middle), and
/// how much of its plan view the footprint covers.
pub(crate) struct Tip {
    pub angle: f64,
    pub edge: (f64, f64),
    /// Square to that edge, out past it; and whether it tips nearly as easily every other way.
    pub over: (f64, f64),
    pub even: bool,
    pub cover: f64,
    /// How far it rocks onto its feet first (radians), where it does not rest as modelled.
    pub rocks: f64,
}

/// ` toward -y`: which way it goes over most easily, over the middle of the edge it stands on there.
fn way(t: &Tip, bodies: &[(&Body, Weight)]) -> String {
    let grams: f64 = bodies.iter().map(|b| b.1.grams).sum::<f64>().max(1e-9);
    let c = bodies.iter().fold(Vec3::ZERO, |z, b| z + b.1.at * (b.1.grams / grams));
    let d = v3(t.over.0, t.over.1, 0.0);
    // (Round about one way as well as another: none is worth naming.)
    let r = v3(t.edge.0 - c.x, t.edge.1 - c.y, 0.0);
    if d.length() < 0.5 || r.length() < 1e-6 || t.even { String::new() } else { format!(" {}", heading(d)) }
}

pub(crate) fn tip(bodies: &[(&Body, Weight)]) -> Result<Tip, String> {
    let params = MeshParams { chord_tol: 0.05, max_angle: 0.3 };
    let meshes: Vec<Mesh> = bodies.iter().map(|(b, _)| ploceus_kernel::tessellate(b, &params)).collect();
    let group: Vec<(&Mesh, Weight)> = bodies.iter().zip(&meshes).map(|((_, w), mesh)| (mesh, *w)).collect();
    let t = tip_meshes(&group)?;
    Ok(if t.rocks == 0.0 && t.angle > 0.0 && rolls(bodies, &meshes) { Tip { angle: 0.0, ..t } } else { t })
}

/// Whether the bodies lie on nothing but round faces about one level axis, with their weight on
/// that axis: they roll, however wide the patch that a chord of the mesh rests on.
pub(crate) fn rolls(bodies: &[(&Body, Weight)], meshes: &[Mesh]) -> bool {
    let floor = meshes.iter().flat_map(|m| m.positions.iter().map(|p| p.z)).fold(f64::INFINITY, f64::min);
    let mut about: Option<(Vec3, Vec3, f64)> = None;
    for ((b, _), m) in bodies.iter().zip(meshes) {
        for (t, f) in m.triangles.iter().zip(&m.tri_face) {
            if !t.iter().any(|&k| m.positions[k as usize].z < floor + 1e-3) {
                continue;
            }
            // (The flat end of a rod comes down to the same line.)
            let uv = |p: Vec3| b.surface_of(*f).project(p);
            let low = t.iter().map(|&k| m.positions[k as usize]).find(|p| p.z < floor + 1e-3).expect("one is");
            let n = { let q = uv(low); b.face_normal(*f, q.x, q.y) };
            let (o, a, r) = match b.surface_of(*f) {
                ploceus_geom::Surface::Cylinder { frame, radius, .. } => (frame.origin, frame.z, *radius),
                ploceus_geom::Surface::Plane { .. } if n.z.abs() < 1e-6 => continue,
                _ => return false,
            };
            if a.z.abs() > 1e-6 {
                return false;
            }
            match about {
                None => about = Some((o, a, r)),
                Some((p, d, _)) if d.cross(a).length() < 1e-6 && (o - p).cross(d).length() < 1e-3 => {}
                _ => return false,
            }
        }
    }
    let Some((o, a, r)) = about else { return false };
    let mass: f64 = bodies.iter().map(|b| b.1.grams).sum();
    let com = bodies.iter().fold(Vec3::ZERO, |s, b| s + b.1.at * b.1.grams) / mass;
    let off = (com - o) - a * (com - o).dot(a);
    // (Hanging under the axis, it rolls back.)
    off.length() < 0.01 * r
}

/// How far a thing rocks onto its feet without being said to fall over: 2 degrees.
const ROCKS: f64 = 0.035;

/// The small turns (about a point, round a level axis, radians) that a thing not standing as
/// modelled makes until it rests: a foot a hair lower than the others, or one alone on the floor.
/// None when it takes more than a couple of degrees: then it falls over.
pub(crate) fn rocks(points: impl Iterator<Item = Vec3>, mut com: Vec3) -> Vec<(Vec3, Vec3, f64)> {
    let mut pts: Vec<Vec3> = points.collect();
    let (mut turns, mut all) = (Vec::new(), 0.0);
    for _ in 0..12 {
        let floor = pts.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        let mut foot: Vec<(f64, f64)> = pts.iter().filter(|p| p.z < floor + 1e-3).map(|p| (p.x, p.y)).collect();
        let mut hull = convex_hull(&mut foot);
        if hull.len() < 3 {
            // (On one point or along a line: from end to end of that.)
            let by = |a: &&(f64, f64), b: &&(f64, f64)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1));
            hull = [foot.iter().min_by(by), foot.iter().max_by(by)].into_iter().flatten().copied().collect();
        }
        let c = v3(com.x, com.y, floor);
        // The nearest of the footprint to under the centre of mass, if that is not in it.
        let mut near = (f64::INFINITY, c);
        let mut out = hull.len() < 3;
        for i in 0..hull.len() {
            let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
            let (a, b) = (v3(a.0, a.1, floor), v3(b.0, b.1, floor));
            let e = b - a;
            out |= e.cross(c - a).z < 0.0;
            let q = a + e * ((c - a).dot(e) / e.dot(e).max(1e-18)).clamp(0.0, 1.0);
            if q.distance(c) < near.0 {
                near = (q.distance(c), q);
            }
        }
        if !out || near.0 < 1e-6 {
            return turns;
        }
        let q = near.1;
        let u = (c - q).normalized();
        // Over that point the way it leans, until something else is down.
        let reach = pts.iter().filter_map(|p| { let s = (*p - q).dot(u); (s > 1e-3 && p.z > floor + 1e-3).then(|| (p.z - floor).datan2(s)) }).fold(f64::INFINITY, f64::min);
        all += reach;
        if all.partial_cmp(&ROCKS) != Some(std::cmp::Ordering::Less) {
            return Vec::new();
        }
        let turn = (q, v3(0.0, 0.0, 1.0).cross(u), reach);
        pts.iter_mut().for_each(|p| *p = turned(*p, &turn));
        com = turned(com, &turn);
        turns.push(turn);
    }
    turns
}

/// `p` after one of those turns.
pub(crate) fn turned(p: Vec3, (o, axis, angle): &(Vec3, Vec3, f64)) -> Vec3 {
    let (v, s, c) = (p - *o, angle.dsin(), angle.dcos());
    *o + v * c + axis.cross(v) * s + *axis * (axis.dot(v) * (1.0 - c))
}

/// `tip` with each body's mesh already made.
pub(crate) fn tip_meshes(bodies: &[(&Mesh, Weight)]) -> Result<Tip, String> {
    let as_is = tip_as_is(bodies);
    if as_is.as_ref().is_ok_and(|t| t.angle >= 0.0) {
        return as_is;
    }
    let mass: f64 = bodies.iter().map(|b| b.1.grams).sum();
    let com = bodies.iter().fold(Vec3::ZERO, |s, b| s + b.1.at * b.1.grams) / mass;
    let turns = rocks(bodies.iter().flat_map(|b| b.0.positions.iter().copied()), com);
    if turns.is_empty() {
        return as_is;
    }
    let turn = |p: Vec3| turns.iter().fold(p, turned);
    let meshes: Vec<Mesh> = bodies.iter().map(|(m, _)| { let mut m = (*m).clone(); m.positions.iter_mut().for_each(|p| *p = turn(*p)); m }).collect();
    let group: Vec<(&Mesh, Weight)> = meshes.iter().zip(bodies).map(|(m, b)| (m, Weight { at: turn(b.1.at), ..b.1 })).collect();
    let t = tip_as_is(&group)?;
    Ok(Tip { rocks: turns.iter().map(|t| t.2).sum(), ..t })
}

/// `tip_meshes` with nothing rocked onto its feet first.
fn tip_as_is(bodies: &[(&Mesh, Weight)]) -> Result<Tip, String> {
    let meshes: Vec<&Mesh> = bodies.iter().map(|(m, _)| *m).collect();
    let floor = meshes.iter().flat_map(|m| m.positions.iter().map(|p| p.z)).fold(f64::INFINITY, f64::min);
    if !floor.is_finite() {
        return Err("nothing to stand".into());
    }
    // The footprint: every point within a twentieth of a millimetre of the floor.
    let mut foot: Vec<(f64, f64)> = meshes.iter().flat_map(|m| m.positions.iter().filter(|p| p.z < floor + 0.05).map(|p| (p.x, p.y))).collect();
    let (mut mass, mut moment) = (0.0, Vec3::ZERO);
    for (_, w) in bodies {
        mass += w.grams;
        moment = moment + w.at * w.grams;
    }
    let com = moment / mass;
    let hull = convex_hull(&mut foot);
    if hull.len() < 3 {
        return Err("it stands on a point or a line, so any push tips it".into());
    }
    let h = (com.z - floor).max(1e-9);
    // Signed distance from the centre of mass (seen from above) to each hull edge, inside positive.
    let n = hull.len();
    let mut least = (f64::INFINITY, (0.0, 0.0));
    let (mut over, mut most) = ((0.0, 0.0), f64::NEG_INFINITY);
    for i in 0..n {
        let (a, b) = (hull[i], hull[(i + 1) % n]);
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let len = (ex * ex + ey * ey).sqrt();
        if len < 1e-9 {
            continue;
        }
        let d = (ex * (com.y - a.1) - ey * (com.x - a.0)) / len;
        let ang = d.datan2(h);
        most = most.max(ang);
        if ang < least.0 {
            over = (ey / len, -ex / len);
            least = (ang, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
        }
    }
    let area = (0..n).map(|i| hull[i].0 * hull[(i + 1) % n].1 - hull[(i + 1) % n].0 * hull[i].1).sum::<f64>().abs() / 2.0;
    let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    for m in &meshes[..1] {
        for p in m.positions.iter() {
            lo = (lo.0.min(p.x), lo.1.min(p.y));
            hi = (hi.0.max(p.x), hi.1.max(p.y));
        }
    }
    let plan = ((hi.0 - lo.0) * (hi.1 - lo.1)).max(1e-9);
    Ok(Tip { angle: least.0, edge: least.1, over, even: most - least.0 < 0.03, cover: area / plan, rocks: 0.0 })
}

/// Notes on how each printed part behaves in use, as modelled: water left standing on it
/// after a rinse, and a part that stands on its own but tips over easily (with the reference
/// objects that rest on it). Parts held up by another part (mounted, hung) are left out.
pub(crate) fn use_notes(ev: &mut Ev) -> (Vec<crate::Note>, Vec<Option<Mesh>>) {
    let params = MeshParams { chord_tol: 0.05, max_angle: 0.3 };
    let n = ev.parts.len();
    let meshes: Vec<Option<Mesh>> = ploceus_kernel::par::map(&ev.parts, |p| p.body.as_ref().map(|b| ploceus_kernel::tessellate(b, &params)));
    let boxes: Vec<Option<(Vec3, Vec3)>> = meshes.iter().map(|m| m.as_ref().and_then(crate::mesh_box)).collect();
    // Touching, or as close as a printed fit's play (a clip on a rim with 0.5 mm a side).
    let touching = |i: usize, j: usize| -> bool {
        let (Some(a), Some(b)) = (&boxes[i], &boxes[j]) else { return false };
        if (0..3).any(|k| a.0[k] > b.1[k] + 1.0 || b.0[k] > a.1[k] + 1.0) {
            return false;
        }
        crate::cache::memo(
            || Fp::new("touching").key(ev.parts.body(i)).key(ev.parts.body(j)).end(),
            || {
                let mut t = Vec::new();
                crate::nearest(meshes[i].as_ref().unwrap(), meshes[j].as_ref().unwrap(), 1.0, &mut t).0 <= 0.8
            },
        )
    };
    let mut tippy = Vec::new();
    let mut wet: Vec<(usize, f64, f64)> = Vec::new();
    for i in 0..n {
        let pm = &ev.parts[i];
        let (Some(_), Some(bx)) = (pm.body.as_ref(), boxes[i]) else { continue };
        if pm.given {
            continue;
        }
        // Held up by another part (a shelf on a bracket, a dish on a sink rim): not standing.
        let floor = bx.0.z;
        // (Nor under `mounted on wall`.)
        let held = ev.mounted || (0..n).any(|j| j != i && boxes[j].is_some_and(|o| o.0.z < floor - 0.1) && touching(i, j));
        let on = |counter: bool| crate::cache::memo(|| pools_key(ev.parts.body(i), counter), || water_held_mesh(meshes[i].as_ref().unwrap(), counter));
        let mut pools = on(!held);
        // Nor what a hole right through to the table keeps (a spacer's bore, the hole a candle is
        // pushed out by): the table is no plug. (`check water_held(…)` does count it.)
        if !held && pools.volume >= 500.0 && pools.lo.z < floor + 0.05 {
            pools = on(false);
        }
        // Under a lid or cover (another part over the whole pool, starting at or above its
        // top): no water falls in.
        let covered = (0..n).any(|j| {
            j != i
                && !ev.parts[j].given
                && boxes[j].is_some_and(|o| o.0.z >= pools.hi.z - 1.0 && o.0.x <= pools.lo.x && o.1.x >= pools.hi.x && o.0.y <= pools.lo.y && o.1.y >= pools.hi.y)
        });
        if pools.volume >= 500.0 && !covered {
            wet.push((i, pools.volume / 1000.0, pools.deepest));
        }
        if held {
            continue;
        }
        // What rests on it: reference objects touching it from above its floor.
        let mut group: Vec<(&Mesh, Weight)> = Vec::new();
        let (mut names, mut carried) = (Vec::new(), Vec::new());
        let Some(w) = crate::material::weight_of(pm) else { continue };
        group.push((meshes[i].as_ref().unwrap(), w));
        for j in 0..n {
            let o = &ev.parts[j];
            if j == i || !o.given || o.fixed || !touching(i, j) {
                continue;
            }
            let Some(ob) = boxes[j] else { continue };
            let Some(pb) = boxes[i] else { continue };
            // Skip if the reference part is below/clamped rather than resting on top:
            // a clip wrapping a desk spans both below and above the desk.
            let wraps = ob.0.z > floor + 0.5 && ob.1.z < pb.1.z - 0.5 && ((ob.1.x - ob.0.x) > (pb.1.x - pb.0.x) * 1.2 || (ob.1.y - ob.0.y) > (pb.1.y - pb.0.y) * 1.2);
            if ob.0.z > floor + 0.5 && !wraps
                && o.body.is_some()
                && let Some(ow) = crate::material::weight_of(o)
            {
                group.push((meshes[j].as_ref().unwrap(), ow));
                names.push(format!("`{}`", o.name));
                carried.push(j);
            }
        }
        // A hook or a part standing on a corner is not meant to stand; a base under most of
        // its plan view is.
        // Alone it only matters when it nearly falls over by itself; with something on it, a
        // small tilt matters.
        // What stands beside it under the same thing carries it too (four feet under one stand): they
        // stand or fall together, and are told of once.
        let beside: Vec<usize> = (0..n)
            .filter(|&k| {
                k != i
                    && !ev.parts[k].given
                    && boxes[k].is_some_and(|b| (b.0.z - floor).abs() < 0.5)
                    && carried.iter().any(|&j| touching(k, j))
            })
            .collect();
        if beside.first().is_some_and(|&k| k < i) {
            continue;
        }
        for &k in &beside {
            if let (Some(m), Some(w)) = (meshes[k].as_ref(), crate::material::weight_of(&ev.parts[k])) {
                group.push((m, w));
            }
        }
        let limit = if names.is_empty() { 5f64 } else { 10f64 };
        let Ok(t) = tip_meshes(&group) else { continue };
        if t.cover < 0.15 || t.angle >= limit.to_radians() {
            continue;
        }
        let all: String = beside.iter().map(|&k| format!(", `{}`", ev.parts[k].name)).collect();
        let with = if names.is_empty() { String::new() } else { format!("{all} with {} on {}", names.join(", "), if beside.is_empty() { "it" } else { "them" }) };
        let deg = trim((t.angle.to_degrees() * 10.0).round() / 10.0);
        let how = if t.angle < 0.0 {
            format!("falls over as it stands (its centre of mass is past the edge of its footprint near x {}, y {})", trim(t.edge.0.round()), trim(t.edge.1.round()))
        } else {
            format!("tips over if tilted {deg} deg, over the edge of its footprint near x {}, y {}", trim(t.edge.0.round()), trim(t.edge.1.round()))
        };
        tippy.push(format!("`{}`{with} {how}", pm.name));
    }
    for (i, ml, deep) in wet {
        ev.parts[i].water = Some((ml, deep));
    }
    let mut notes: Vec<crate::Note> = Vec::new();
    for t in tippy {
        notes.push(crate::Note::new("N0305", format!("stability: {t}. A bump or a reach knocks it over: widen or lengthen the base on that side, or keep the weight lower")));
    }
    (notes, meshes)
}

/// Convex hull, counter-clockwise (monotone chain).
pub(crate) fn convex_hull(pts: &mut [(f64, f64)]) -> Vec<(f64, f64)> {
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut lower: Vec<(f64, f64)> = Vec::new();
    for &p in pts.iter() {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 1e-12 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(f64, f64)> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 1e-12 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Water left standing on a part after it is rinsed from above, as it sits (on its lowest
/// point, on a flat counter): mm³, the area it covers and where.
#[derive(Clone)]
pub(crate) struct Pools {
    pub volume: f64,
    pub deepest: f64,
    pub lo: Vec3,
    pub hi: Vec3,
    /// Each pool of its own, largest first: how much, its deepest point, and the lowest way out
    /// of it, at the height the water stands.
    pub each: Vec<(f64, Vec3, Vec3)>,
}

/// Water falls everywhere from above and runs downhill; it stays wherever every way out
/// climbs over something (priority flood on a height map seen from above). Through-holes
/// reach the counter: water there gets away only if there is a gap under the part to run
/// out through (feet, a raised base); a part flat on the counter keeps it.
pub(crate) fn water_held(b: &Body) -> Pools {
    crate::cache::memo(|| pools_key(body_key(b), true), || water_held_mesh(&ploceus_kernel::tessellate(b, &MeshParams { chord_tol: 0.05, max_angle: 0.3 }), true))
}

/// Pools on a body meshed as [`water_held`] and [`use_notes`] both do.
fn pools_key(body: crate::reads::Key, on_counter: bool) -> crate::reads::Key {
    Fp::new("pools 5").key(body).int(on_counter as usize).end()
}

/// A priority flood spends much of its time running across a flat floor. Keep the
/// current height's frontier in a bit set, in the same highest-node-first order as
/// the heap, which still holds other heights: checked first.
/// Each node enters once. Larger maps use the heap for everything.
struct Flood {
    other: std::collections::BinaryHeap<(std::cmp::Reverse<i64>, usize)>,
    height: std::cmp::Reverse<i64>,
    bits: Vec<u64>,
    groups: [u64; 64],
    occupied: u64,
}

impl Flood {
    fn new(n: usize, base: f64) -> Self {
        let words = if n <= 64 * 64 * 64 { n.div_ceil(64) } else { 0 };
        Self {
            other: Default::default(),
            height: Self::key(base),
            bits: vec![0; words],
            groups: [0; 64],
            occupied: 0,
        }
    }

    fn key(z: f64) -> std::cmp::Reverse<i64> {
        std::cmp::Reverse((z.max(-1e9) * 1e6) as i64)
    }

    fn push(&mut self, z: f64, i: usize) {
        let k = Self::key(z);
        if k != self.height || self.bits.is_empty() {
            self.other.push((k, i));
            return;
        }
        self.bits[i / 64] |= 1 << (i % 64);
        self.groups[i / 4096] |= 1 << (i / 64 % 64);
        self.occupied |= 1 << (i / 4096);
    }

    fn pop(&mut self) -> Option<usize> {
        if self.occupied == 0 {
            let (k, i) = self.other.pop()?;
            self.height = k;
            return Some(i);
        }
        let high = |x: u64| 63 - x.leading_zeros() as usize;
        let g = high(self.occupied);
        let w = g * 64 + high(self.groups[g]);
        let i = w * 64 + high(self.bits[w]);
        if self.other.peek().is_some_and(|&x| x > (self.height, i)) {
            return self.other.pop().map(|x| x.1);
        }
        self.bits[w] ^= 1 << (i % 64);
        if self.bits[w] == 0 {
            self.groups[g] ^= 1 << (w % 64);
            if self.groups[g] == 0 {
                self.occupied ^= 1 << g;
            }
        }
        Some(i)
    }
}

/// `water_held` on a mesh of the part; `on_counter` false for a part held up by another (hung
/// on a sink rim, on a bracket), where water through a hole falls away.
pub(crate) fn water_held_mesh(m: &Mesh, on_counter: bool) -> Pools {
    let none = Pools { volume: 0.0, deepest: 0.0, lo: Vec3::ZERO, hi: Vec3::ZERO, each: Vec::new() };
    let Some((lo, hi)) = crate::mesh_box(m) else { return none };
    let ext = (hi.x - lo.x).max(hi.y - lo.y);
    // (No coarser than sees a wall of two printed lines: a dish 200 mm across ran out through its own.)
    let cell = (ext / 160.0).max(0.4).min((ext / 700.0).max(0.6));
    // Two empty cells round the outside: the counter, where water runs away.
    let (nx, ny) = (((hi.x - lo.x) / cell).ceil() as usize + 4, ((hi.y - lo.y) / cell).ceil() as usize + 4);
    // Cell centres a little off round numbers, so they do not fall exactly on a wall.
    let at = |i: usize, j: usize| (lo.x + (i as f64 - 1.5 + 0.0371) * cell, lo.y + (j as f64 - 1.5 + 0.0619) * cell);
    let floor = lo.z;
    // Every surface over each cell centre, as a ray straight down would cross them: the part's
    // solid and the air between, column by column.
    // A column through a single solid usually has just the two crossings.
    let mut hits = vec![smallvec::SmallVec::<[f64; 2]>::new(); nx * ny];
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| m.positions[i as usize]);
        let det = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        if det.abs() < 1e-12 {
            continue;
        }
        let gi = |x: f64| (x - lo.x) / cell + 1.5 - 0.0371;
        let gj = |y: f64| (y - lo.y) / cell + 1.5 - 0.0619;
        let (i0, i1) = (gi(a.x.min(b.x).min(c.x)).ceil().max(0.0) as usize, (gi(a.x.max(b.x).max(c.x)).floor() as usize).min(nx - 1));
        let (j0, j1) = (gj(a.y.min(b.y).min(c.y)).ceil().max(0.0) as usize, (gj(a.y.max(b.y).max(c.y)).floor() as usize).min(ny - 1));
        for j in j0..=j1 {
            for i in i0..=i1 {
                let (x, y) = at(i, j);
                let u = ((x - a.x) * (c.y - a.y) - (c.x - a.x) * (y - a.y)) / det;
                let v = ((b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y)) / det;
                if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
                    continue;
                }
                hits[j * nx + i].push(a.z + u * (b.z - a.z) + v * (c.z - a.z));
            }
        }
    }
    // The air in each column, bottom up: (floor of it, ceiling). The lowest runs down to the
    // counter (or away, for a part held up); the highest is open to the sky, where rain falls.
    // A column whose crossings do not pair up (a ray through an edge) keeps only its lowest
    // and highest surface, as if solid between.
    const SKY: f64 = f64::INFINITY;
    let through: Vec<bool> = hits.iter().map(|h| h.is_empty()).collect();
    let under = if on_counter && !ploceus_sim::water::is_a_ring(&through, nx) { floor } else { f64::NEG_INFINITY };
    // Store all the air intervals together, with both directions of the index.
    // The flood now goes from a node to its cell without searching the column offsets.
    let mut start = Vec::with_capacity(nx * ny + 1);
    let mut air = Vec::with_capacity(2 * nx * ny);
    let mut cell_of = Vec::with_capacity(2 * nx * ny);
    for (k, h) in hits.iter_mut().enumerate() {
        start.push(air.len());
        h.sort_by(f64::total_cmp);
        h.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
        if h.is_empty() {
            air.push((under, SKY));
        } else {
            // An interval shorter than the required clearance shares no passable
            // gap with any neighbour. Omission preserves the relative node order.
            if h[0] - under >= 0.3 {
                air.push((under, h[0]));
            }
            if h.len() % 2 == 0 {
                for p in h[1..h.len() - 1].chunks_exact(2) {
                    air.push((p[0], p[1]));
                }
            }
            air.push((h[h.len() - 1], SKY));
        }
        cell_of.resize(air.len(), k);
    }
    start.push(air.len());
    drop(hits);
    // Priority flood from every way out, through air the columns share: water stays wherever
    // every way out climbs over something. Gaps under 0.3 mm do not let it through.
    let mut level = vec![f64::NAN; air.len()];
    // The highest place on each one's lowest way out: what the water would run over.
    let mut sill: Vec<usize> = (0..air.len()).collect();
    let mut heap = Flood::new(air.len(), under);
    for k in 0..nx * ny {
        let rim = k % nx == 0 || k / nx == 0 || k % nx == nx - 1 || k / nx == ny - 1;
        for n in start[k]..start[k + 1] {
            let base = air[n].0;
            // The rim of the map, and air open below a part held up.
            if rim || base == f64::NEG_INFINITY {
                level[n] = base;
                heap.push(base, n);
            }
        }
    }
    while let Some(a) = heap.pop() {
        let k = cell_of[a];
        let (ba, ca) = air[a];
        let (i, j) = (k % nx, k / nx);
        for (di, dj) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
            let (x, y) = (i as i64 + di, j as i64 + dj);
            if x < 0 || y < 0 || x >= nx as i64 || y >= ny as i64 {
                continue;
            }
            let q = y as usize * nx + x as usize;
            for b in start[q]..start[q + 1] {
                let (bb, cb) = air[b];
                if !level[b].is_nan() || ca.min(cb) - ba.max(bb) < 0.3 {
                    continue;
                }
                // (A ceiling on the way is no lid on the level: water under it is pressed up past it.)
                level[b] = level[a].max(ba.max(bb));
                if level[b] <= level[a] {
                    sill[b] = sill[a];
                }
                heap.push(level[b], b);
            }
        }
    }
    // Water held: up to its level, or to the ceiling over it (under a can's shoulder, in its
    // spout). Air nothing reaches is closed in and holds none. Shallower than a fifth of a
    // millimetre is a film, not a pool (and facet noise).
    let mut out = Pools { volume: 0.0, deepest: 0.0, lo: v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), hi: v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), each: Vec::new() };
    let mut wet = vec![false; air.len()];
    for n in 0..air.len() {
        let (base, top) = air[n];
        if level[n].is_nan() || base == f64::NEG_INFINITY {
            continue;
        }
        let d = level[n].min(top) - base;
        if d > 0.2 {
            let k = cell_of[n];
            let (x, y) = at(k % nx, k / nx);
            out.volume += d * cell * cell;
            out.deepest = out.deepest.max(d);
            out.lo = v3(out.lo.x.min(x), out.lo.y.min(y), out.lo.z.min(base));
            out.hi = v3(out.hi.x.max(x), out.hi.y.max(y), out.hi.z.max(base + d));
            wet[n] = true;
        }
    }
    // One pool: the wet columns that stand side by side, at one level.
    for n in 0..air.len() {
        if !wet[n] {
            continue;
        }
        wet[n] = false;
        let (mut volume, mut deepest) = (0.0, n);
        let deep = |n: usize| level[n].min(air[n].1) - air[n].0;
        let mut todo = vec![n];
        while let Some(a) = todo.pop() {
            volume += deep(a) * cell * cell;
            if deep(a) > deep(deepest) {
                deepest = a;
            }
            // (No wet column is on the rim of the map.)
            let k = cell_of[a];
            for q in [k - 1, k + 1, k - nx, k + nx] {
                for b in start[q]..start[q + 1] {
                    if wet[b] && (level[a] - level[b]).abs() < 1e-6 && air[a].1.min(air[b].1) - air[a].0.max(air[b].0) >= 0.3 {
                        wet[b] = false;
                        todo.push(b);
                    }
                }
            }
        }
        let spot = |n: usize, z: f64| {
            let (x, y) = at(cell_of[n] % nx, cell_of[n] / nx);
            v3(x, y, z)
        };
        out.each.push((volume, spot(deepest, air[deepest].0), spot(sill[deepest], level[deepest])));
    }
    out.each.sort_by(|a, b| b.0.total_cmp(&a.0));
    if out.volume == 0.0 { none } else { out }
}

// ---------------------------------------------------------------------------------------
// How it moves when let go: `moves` and `lands`

/// Friction between printed parts, and between a part and what it rests on, unless a check
/// gives its own (PLA on PLA is about 0.3 to 0.4).
pub(crate) const FRICTION: f64 = 0.3;

/// What a part let go meets as friction: a ball rolls (the engine slides parts, so a ball's
/// rolling resistance stands in for it), anything else slides on PLA.
pub(crate) fn friction_for(pm: &PartModel) -> f64 {
    let ball = pm.body.as_ref().is_some_and(|b| !b.faces.is_empty() && (0..b.faces.len()).all(|i| matches!(b.surface_of(ploceus_kernel::FaceId(i as u32)), ploceus_geom::Surface::Sphere { .. })));
    if ball { 0.02 } else { FRICTION }
}

pub(crate) fn owner_name(o: &crate::rigid::Owner) -> String {
    if o.feature.is_empty() { format!("`{}`", o.part) } else { format!("`{}.{}`", o.part, o.feature) }
}

fn dir_word(d: &str) -> Option<Vec3> {
    let sign = if d.starts_with('-') { -1.0 } else { 1.0 };
    Some(match d.trim_start_matches(['+', '-']) {
        "x" => Vec3::X * sign,
        "y" => Vec3::Y * sign,
        "z" => Vec3::Z * sign,
        _ => return None,
    })
}

/// Where a translation mostly goes, in words: "down", "toward -x".
pub(crate) fn heading(d: Vec3) -> String {
    let a = [d.x.abs(), d.y.abs(), d.z.abs()];
    let k = if a[0] >= a[1] && a[0] >= a[2] { 0 } else if a[1] >= a[2] { 1 } else { 2 };
    let s = [d.x, d.y, d.z][k];
    match (k, s >= 0.0) {
        (2, false) => "down".into(),
        (2, true) => "up".into(),
        (k, pos) => format!("toward {}{}", if pos { "+" } else { "-" }, ["x", "y", "z"][k]),
    }
}

/// What the motion checks were given: the moving part, the parts held fixed and how it is
/// pushed.
struct MotionSetup<'a> {
    moving: &'a PartModel,
    fixed: Vec<&'a PartModel>,
    motion: crate::rigid::Motion,
    /// What is said of the load, for the detail: " with 49 N at (…)".
    load: String,
}

impl Ev {
    fn motion_setup(&self, name: &str, args: &[Arg], extra: &[&str]) -> Result<MotionSetup<'_>, String> {
        let pos: Vec<&Expr> = args.iter().filter(|a| a.name.is_none()).map(|a| &a.value).collect();
        let first = pos.first().ok_or_else(|| format!("`{name}` needs a part: {name}(hook, …)"))?;
        let (moving, _) = self.measure_target(first)?;
        moving.body.as_ref().ok_or_else(|| format!("`{}` did not build", moving.name))?;
        let named = |k: &str| args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == k));
        for a in args {
            if let Some(n) = &a.name
                && !["load", "at", "toward", "friction", "against"].contains(&n.name.as_str())
                && !extra.contains(&n.name.as_str())
            {
                let mut known = vec!["load", "at", "toward", "friction", "against"];
                known.extend(extra);
                return Err(format!("`{name}` has no `{}:`; it takes {}", n.name, known.iter().map(|k| format!("`{k}:`")).collect::<Vec<_>>().join(", ")));
            }
        }
        let ev = |e: &Expr| self.eval(e, None, true).map_err(|f| match f {
            crate::Fail::D(d) => d.message,
            crate::Fail::Cascade(f) => format!("depends on `{f}`, which failed"),
        });
        let friction = match named("friction") {
            None => friction_for(moving),
            Some(a) => match ev(&a.value)? {
                Value::Num(x, d) if (d.is_none() || d == Some(Dim::NONE)) && x >= 0.0 => x,
                v => return Err(format!("`friction:` takes a number like 0.3 (0 for none), got {}", v.describe())),
            },
        };
        let force = match named("load") {
            None => 0.0,
            Some(a) => match ev(&a.value)? {
                Value::Num(x, d) if ploceus_lang::units::as_force(x, d).is_some() => ploceus_lang::units::as_force(x, d).unwrap_or(x),
                v => return Err(format!("`load:` takes a force like 50 N, or a weight like 5 kg, got {}", v.describe())),
            },
        };
        let toward = match named("toward") {
            None => -Vec3::Z,
            Some(a) => match ev(&a.value)? {
                Value::Dir(d) => dir_word(&d).ok_or_else(|| format!("`toward:` takes +x, -y, -z and so on, got {d}"))?,
                v => return Err(format!("`toward:` takes a direction like -z or +y, got {}", v.describe())),
            },
        };
        let com = moving.mass_props().map(|m| m.centroid).unwrap_or_default();
        let at = match named("at") {
            None => com,
            Some(a) => match ev(&a.value)? {
                Value::Point(p) => p,
                Value::Record(fs) => {
                    let g = |n: &str| fs.iter().find(|(k, _)| k == n).and_then(|(_, v)| if let Value::Num(x, _) = v { Some(*x) } else { None });
                    let (Some(x), Some(y), Some(z)) = (g("x"), g("y"), g("z")) else {
                        return Err("`at:` takes a point with all of x, y and z: {x: 0, y: -40, z: 30}".into());
                    };
                    v3(x, y, z)
                }
                Value::Feature(pr, f) | Value::Faces(pr, f, _) if matches!(pr, crate::value::PartRef::Other(_)) => {
                    let crate::value::PartRef::Other(i) = pr else { unreachable!() };
                    let (base, copy) = crate::value::split_copy(&f);
                    let fi = self.parts[i].feats.iter().find(|x| x.name == base).ok_or_else(|| format!("no feature `{f}`"))?;
                    let inst = fi.first(copy);
                    // A face: the middle of it; a feature: its centroid.
                    let face = match ev(&a.value)? {
                        Value::Faces(_, _, roles) => inst.faces.iter().find(|(r, p)| roles.contains(r) && p.is_some()).and_then(|(_, p)| p.clone()),
                        _ => None,
                    };
                    match face {
                        Some(fp) => fp.frame.to_world(v3((fp.lo.x + fp.hi.x) / 2.0, (fp.lo.y + fp.hi.y) / 2.0, 0.0)),
                        None => inst.centroid,
                    }
                }
                v => return Err(format!("`at:` takes a point {{x, y, z}} or a feature of the part (hook.tip), got {}", v.describe())),
            },
        };
        if named("at").is_some() && named("load").is_none() {
            return Err("`at:` is where a load pushes: give the load too, `load: 5 kg, at: …`".into());
        }
        let fixed: Vec<&PartModel> = match named("against") {
            None => self.parts.iter().filter(|p| p.name != moving.name && p.body.is_some()).collect(),
            Some(a) => {
                let items: Vec<&Expr> = match &a.value.kind {
                    ExprKind::List(v) => v.iter().collect(),
                    _ => vec![&a.value],
                };
                let mut out = Vec::new();
                for it in items {
                    let (p, _) = self.measure_target(it)?;
                    p.body.as_ref().ok_or_else(|| format!("`{}` did not build", p.name))?;
                    out.push(p);
                }
                out
            }
        };
        let size = moving.body.as_ref().and_then(|b| b.bounds()).map(|(lo, hi)| (hi - lo).length()).unwrap_or(10.0);
        let loads = if force != 0.0 { vec![(toward.normalized() * force, at)] } else { Vec::new() };
        let load = if force != 0.0 {
            let dir = if named("toward").is_some() { format!(" toward {}", heading(toward).trim_start_matches("toward ")) } else { String::new() };
            format!(" under {} N{dir} at {}", trim((force * 10.0).round() / 10.0), pt(at))
        } else {
            String::new()
        };
        Ok(MotionSetup { moving, fixed, motion: crate::rigid::Motion { friction, loads, limit: size.max(20.0), within: None }, load })
    }

    fn release(&self, s: &MotionSetup) -> Result<crate::rigid::Outcome, String> {
        let body = s.moving.body.as_ref().ok_or_else(|| format!("`{}` did not build", s.moving.name))?;
        let w = crate::material::weight_of(s.moving).ok_or_else(|| crate::material::untold(s.moving))?;
        let (mass, com) = (w.grams, w.at);
        let mut fixed: Vec<crate::rigid::Fixed> = s.fixed.iter().map(|p| crate::rigid::Fixed { name: &p.name, body: p.body.as_ref().unwrap(), mesh: None }).collect();
        // Its screws hold it, as they do on every build (`screwpins`).
        let pins = crate::screwpins::pins(self, &s.moving.name);
        fixed.extend(pins.iter().flat_map(|p| p.bodies.iter().map(|b| crate::rigid::Fixed { name: &p.label, body: b, mesh: None })));
        if fixed.is_empty() {
            return Err(format!("nothing else is modelled for `{}` to rest on", s.moving.name));
        }
        let o = crate::rigid::release(body, mass, com, &fixed, &s.motion);
        if let Some((w, d, at)) = o.overlap {
            return Err(format!(
                "`{}` overlaps {} by {} mm near {} as modelled: model it where it rests, touching or clear, so its motion can be followed",
                s.moving.name,
                owner_name(&o.owners[w]),
                trim((d * 100.0).round() / 100.0),
                pt(at)
            ));
        }
        Ok(o)
    }

    /// `moves(part, load: …, at: …)`: how far it moves, released as modelled, before it is
    /// held; with what holds it, or how it comes loose.
    pub(crate) fn measure_moves(&self, args: &[Arg]) -> Result<(f64, String), String> {
        use crate::rigid::End;
        let s = self.motion_setup("moves", args, &[])?;
        let o = self.release(&s)?;
        let screws = crate::screwpins::said(&crate::screwpins::pins(self, &s.moving.name));
        let r1 = |x: f64| trim((x * 10.0).round() / 10.0);
        let deg = o.turned.to_degrees();
        let turn = if deg >= 0.5 { format!(", turning {} deg", r1(deg)) } else { String::new() };
        let text = match o.end {
            End::Held | End::Wedged => {
                let how = if o.end == End::Wedged { "wedged against" } else { "held by" };
                if o.moved < 0.05 {
                    format!("{}: it stays put, {how} {}", s.load, patch_list(&o, &o.rests))
                } else {
                    format!("{}: it settles{turn}, then is {how} {}", s.load, patch_list(&o, &o.rests))
                }
            }
            End::FellOut | End::TooFar | End::Steps => {
                let what = match &o.pivot {
                    Some(p) if deg >= 10.0 => format!("it turns {} deg about {}", r1(deg), patch_list(&o, std::slice::from_ref(p))),
                    _ => match o.path.first() {
                        Some(&w) => format!("it slides {} along {}{turn}", heading(o.shift), owner_name(&o.owners[w])),
                        None => "nothing holds it".into(),
                    },
                };
                let end = match o.end {
                    End::FellOut => "falls clear of everything".to_string(),
                    End::TooFar => format!("is still going after {} mm", r1(o.moved)),
                    _ => "is still moving".to_string(),
                };
                format!("{}: it comes loose: {what} and {end}", s.load)
            }
            End::Overlaps => unreachable!("reported above"),
        };
        Ok((o.moved, format!("{text}{screws}")))
    }

    /// `lands(part, in: tray)`: let go where it is modelled, does it come to rest on (or in)
    /// the target? Pass or fail, and where it ends up.
    pub(crate) fn check_lands(&self, args: &[Arg]) -> Result<(bool, String), String> {
        use crate::rigid::End;
        let target = args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "in" || n.name == "on")).ok_or("`lands` needs where it should end up: lands(die, in: tray)")?;
        let (tp, tf) = self.measure_target(&target.value)?;
        if let Some(f) = &tf
            && !tp.feats.iter().any(|x| x.name == *f)
        {
            return Err(format!("`{}` has no feature `{f}`", tp.name));
        }
        let mut s = self.motion_setup("lands", args, &["in", "on"])?;
        if s.moving.name == tp.name {
            return Err("`lands` takes the part that falls, then where it should land: lands(die, in: tray)".into());
        }
        // Long enough to cross the whole design.
        let span = s.fixed.iter().filter_map(|p| p.body.as_ref()?.bounds()).fold(None, |acc: Option<(Vec3, Vec3)>, (lo, hi)| Some(acc.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi)))));
        s.motion.limit = span.map_or(1000.0, |(lo, hi)| 4.0 * (hi - lo).length() + 100.0);
        let o = self.release(&s)?;
        let want = |w: usize| o.owners[w].part == tp.name && tf.as_ref().is_none_or(|f| o.owners[w].feature == *f);
        let tname = match &tf {
            Some(f) => format!("`{}.{f}`", tp.name),
            None => format!("`{}`", tp.name),
        };
        let resting: Vec<usize> = o.rests.iter().flat_map(|p| p.owners.iter().copied()).collect();
        let along: Vec<String> = o.path.iter().filter(|&&w| !want(w) && !resting.contains(&w)).map(|&w| owner_name(&o.owners[w])).collect();
        let via = if along.is_empty() { String::new() } else { format!(", after touching {}", along.join(", ")) };
        let centre = pt(o.center);
        let name = &s.moving.name;
        // (In it, not across its rim, where it has one: lower in the middle than round it.)
        let rim = tp.body.as_ref().and_then(|b| b.bounds().map(|x| (b, x))).and_then(|(b, (lo, hi))| {
            let above = Vec3 { x: 0.5 * (lo.x + hi.x), y: 0.5 * (lo.y + hi.y), z: hi.z + 1.0 };
            let down = ploceus_kernel::ray_hits(b, above, -Vec3::Z).into_iter().map(|h| h.0).filter(|t| *t > 0.0).fold(f64::INFINITY, f64::min);
            (down > 1.5).then_some(hi.z)
        });
        let within = target.name.as_ref().is_none_or(|n| n.name != "in") || tf.is_some() || rim.is_none_or(|z| o.rests.iter().any(|p| p.lo.z < z - 0.05));
        Ok(match o.end {
            End::Held | End::Wedged if resting.iter().any(|&w| want(w)) && !within => (false, format!("`{name}` comes to rest on the rim of {tname}, not in it, with its centre at {centre}{via} (meant to lie on top of it: `lands({name}, on: {})`)", tp.name)),
            End::Held | End::Wedged if resting.iter().any(|&w| want(w)) => (true, format!("`{name}` comes to rest on {tname} with its centre at {centre}{via}")),
            End::Held | End::Wedged => (false, format!("`{name}` stops on {} with its centre at {centre} and never reaches {tname}{via}", patch_list(&o, &o.rests))),
            End::FellOut => (false, format!("`{name}` falls clear of everything near x {}, y {}, missing {tname}{via}", trim(o.center.x.round()), trim(o.center.y.round()))),
            _ => (false, format!("`{name}` is still moving at {centre} after {} steps{via}", o.steps)),
        })
    }
}

/// Patches of contact in words: "`board.hole` near (0, -1.5, 37.5) and `board` near (…)".
fn patch_list(o: &crate::rigid::Outcome, ps: &[crate::rigid::Patch]) -> String {
    let each: Vec<String> = ps
        .iter()
        .take(4)
        .map(|p| {
            let names: Vec<String> = p.owners.iter().take(2).map(|&w| owner_name(&o.owners[w])).collect();
            // A spot, or a strip or an area: where it runs.
            let r = |x: f64| trim((x * 10.0).round() / 10.0);
            let span = |a: f64, b: f64| if b - a < 1.0 { r((a + b) / 2.0) } else { format!("{}..{}", r(a), r(b)) };
            let at = if (p.hi - p.lo).length() < 2.0 { format!("near {}", pt(p.at)) } else { format!("over x {}, y {}, z {}", span(p.lo.x, p.hi.x), span(p.lo.y, p.hi.y), span(p.lo.z, p.hi.z)) };
            format!("{} {at}", names.join(" and "))
        })
        .collect();
    let more = if ps.len() > 4 { format!(" and {} more places", ps.len() - 4) } else { String::new() };
    format!("{}{more}", each.join(", "))
}

#[test]
fn flood_matches_heap_including_ties_and_descending_levels() {
    for size in [65, 16385, 262145] {
        let mut flood = Flood::new(size, 0.0);
        let mut heap = std::collections::BinaryHeap::new();
        for i in 0..size.min(20000) {
            let z = [0.0, 0.0, 0.0000001, 1.0, -3.0, f64::NEG_INFINITY][i % 6];
            let node = size - 1 - i;
            flood.push(z, node);
            heap.push((Flood::key(z), node));
            if i % 3 == 2 {
                assert_eq!(flood.pop(), heap.pop().map(|x| x.1));
            }
        }
        while let Some((_, n)) = heap.pop() {
            assert_eq!(flood.pop(), Some(n));
        }
        assert_eq!(flood.pop(), None);
    }
}
