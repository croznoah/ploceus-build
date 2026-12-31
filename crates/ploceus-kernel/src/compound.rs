//! Many tool bodies as one, for one boolean against a whole pattern.
//!
//! A pattern of n copies (holes round a flange, vents in a grid) used to be joined one copy
//! at a time, each union reading the whole tool built so far: n - 1 booleans growing with n.
//! Copies whose boxes do not meet cannot share a point, so they are simply put side by side
//! in one body, each its own shell, with no boolean at all; only copies that overlap (or
//! touch) are joined, and those in a balanced order (pairs, then pairs of pairs), so every
//! face takes part in about log2 n unions rather than n. The part then meets the whole
//! pattern in one boolean.

use crate::topo::{Body, CoedgeId, EdgeId, FaceId, LoopId, ShellId, SurfId, VertexId};
use crate::{BoolOp, KernelError, boolean};
use ploceus_geom::Vec3;

thread_local! {
    /// How many times `combine` on this thread fell back from the balanced joins to joining
    /// one copy at a time (a join between partial unions failed). A safety net: tests check
    /// it stays unused.
    static FALLBACKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The number of fallbacks so far on this thread (see `FALLBACKS`).
pub fn fallbacks() -> usize {
    FALLBACKS.with(|f| f.get())
}

/// `b` added to `a` as separate shells (their points must not meet: see `combine`).
pub fn append(a: &mut Body, b: &Body) {
    let (ns, nv, ne, nc, nl, nf, nsh) = (a.surfaces.len() as u32, a.vertices.len() as u32, a.edges.len() as u32, a.coedges.len() as u32, a.loops.len() as u32, a.faces.len() as u32, a.shells.len() as u32);
    a.surfaces.extend(b.surfaces.iter().cloned());
    a.vertices.extend(b.vertices.iter().cloned());
    a.edges.extend(b.edges.iter().map(|e| {
        let mut e = e.clone();
        e.start = VertexId(e.start.0 + nv);
        e.end = VertexId(e.end.0 + nv);
        e
    }));
    a.coedges.extend(b.coedges.iter().map(|c| {
        let mut c = c.clone();
        c.edge = EdgeId(c.edge.0 + ne);
        c.loop_ = LoopId(c.loop_.0 + nl);
        c
    }));
    a.loops.extend(b.loops.iter().map(|l| {
        let mut l = l.clone();
        l.face = FaceId(l.face.0 + nf);
        l.coedges = l.coedges.iter().map(|c| CoedgeId(c.0 + nc)).collect();
        l
    }));
    a.faces.extend(b.faces.iter().map(|f| {
        let mut f = f.clone();
        f.surface = SurfId(f.surface.0 + ns);
        f.loops = f.loops.iter().map(|l| LoopId(l.0 + nl)).collect();
        f.shell = ShellId(f.shell.0 + nsh);
        f
    }));
    a.made.extend(b.made.iter().cloned());
    a.shells.extend(b.shells.iter().map(|s| {
        let mut s = s.clone();
        s.faces = s.faces.iter().map(|f| FaceId(f.0 + nf)).collect();
        s
    }));
}

/// The tools as one body: the union of all of them. Copies whose boxes are apart are put
/// side by side as shells; the ones that meet are joined by booleans, in a balanced order.
pub fn combine(tools: Vec<Body>) -> Result<Body, KernelError> {
    let n = tools.len();
    if n <= 1 {
        return tools.into_iter().next().ok_or_else(|| KernelError::new("nothing to combine"));
    }
    // Boxes padded a little: tools that touch must be joined (their touching faces merge).
    let pad = 1e-3;
    let boxes: Vec<Option<(Vec3, Vec3)>> = tools.iter().map(|t| t.bounds().map(|(lo, hi)| (lo - Vec3 { x: pad, y: pad, z: pad }, hi + Vec3 { x: pad, y: pad, z: pad }))).collect();
    let meet = |i: usize, j: usize| match (boxes[i], boxes[j]) {
        (Some((alo, ahi)), Some((blo, bhi))) => alo.x <= bhi.x && blo.x <= ahi.x && alo.y <= bhi.y && blo.y <= ahi.y && alo.z <= bhi.z && blo.z <= ahi.z,
        // No box (an empty body): leave it to a boolean.
        _ => true,
    };
    // Groups of tools connected through meeting boxes (union-find).
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for i in 0..n {
        for j in i + 1..n {
            if meet(i, j) {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                if a != b {
                    parent[b.max(a)] = a.min(b);
                }
            }
        }
    }
    // Groups in the order of their first tool, tools in order within each.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut group_of: Vec<Option<usize>> = vec![None; n];
    for i in 0..n {
        let r = root(&mut parent, i);
        match group_of[r] {
            Some(g) => groups[g].push(i),
            None => {
                group_of[r] = Some(groups.len());
                groups.push(vec![i]);
            }
        }
    }
    let mut tools: Vec<Option<Body>> = tools.into_iter().map(Some).collect();
    let mut out: Option<Body> = None;
    for g in groups {
        let group: Vec<Body> = g.iter().map(|&i| tools[i].take().expect("each tool used once")).collect();
        // Balanced: join neighbours in pairs until one is left. Pairs of joined copies can
        // meet along shared faces (opposite radial holes are coaxial): if a join between
        // them fails, the copies are joined one at a time instead, each onto the growing body.
        let joined = if group.len() <= 2 {
            // The same join either way.
            balanced(group)?
        } else {
            match balanced(group.clone()) {
                Ok(b) => b,
                Err(e) => {
                    FALLBACKS.with(|f| f.set(f.get() + 1));
                    let mut it = group.into_iter();
                    let first = it.next().expect("a group has a tool");
                    it.try_fold(first, |a, b| boolean(&a, &b, BoolOp::Union)).map_err(|_| e)?
                }
            }
        };
        match &mut out {
            None => out = Some(joined),
            Some(o) => append(o, &joined),
        }
    }
    Ok(out.expect("two or more tools"))
}

/// The tools joined in pairs, then pairs of pairs, until one is left.
fn balanced(mut level: Vec<Body>) -> Result<Body, KernelError> {
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let mut it = level.into_iter();
        while let Some(a) = it.next() {
            match it.next() {
                Some(b) => next.push(boolean(&a, &b, BoolOp::Union)?),
                None => next.push(a),
            }
        }
        level = next;
    }
    Ok(level.pop().expect("a group has a tool"))
}
