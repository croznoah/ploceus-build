//! Validation of a finished body, and of the mesh that is exported from it.
//!
//! [`validate`] runs on every build: the checker's topology and geometry tests (closed,
//! manifold, oriented, edges on their faces), then the tests the checker does not make: the
//! body is not inside out, no two faces pass through each other (self-intersection), and no
//! face or edge is a sliver below tolerance. [`validate_mesh`] tests a mesh before it is
//! written to a file: closed, manifold, consistently oriented, outward, no degenerate
//! triangles and no triangles crossing. Every problem lists the faces it is about, by their
//! tags, so the caller can say which feature made it.

use crate::check::{Defect, check_located};
use crate::mesh::{Mesh, MeshParams, tessellate};
use crate::topo::{Body, FaceId, Tag};
use ploceus_geom::{Surface, Vec3};
use std::collections::HashMap;

/// What is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A boundary does not close (a gap a slicer would have to guess across).
    Open,
    /// An edge shared by more than two faces, or a vertex where separate fans meet.
    NonManifold,
    /// Faces disagree about which side is outside.
    Orientation,
    /// The body (or a mesh) is inside out: its volume is negative.
    InsideOut,
    /// Two faces pass through each other.
    SelfIntersection,
    /// A face narrower, or an edge shorter, than the tolerance: a modelling accident.
    Sliver,
    /// Curves off their faces, bookkeeping, degenerate triangles.
    Geometry,
}

impl Kind {
    /// Whether the problem makes the solid invalid (a sliver alone leaves it valid).
    pub fn breaks_solid(self) -> bool {
        !matches!(self, Kind::Sliver)
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Open => "not closed",
            Kind::NonManifold => "not manifold",
            Kind::Orientation => "faces disagree on which side is outside",
            Kind::InsideOut => "inside out",
            Kind::SelfIntersection => "faces pass through each other",
            Kind::Sliver => "sliver",
            Kind::Geometry => "edges off their faces",
        }
    }
}

/// One problem: its kind, a sentence, the faces it is about (their tags) and a point near it.
#[derive(Clone, Debug)]
pub struct Problem {
    pub kind: Kind,
    pub message: String,
    pub faces: Vec<Tag>,
    pub at: Option<Vec3>,
    /// A size that goes with the problem: a sliver's width or length, a crossing's depth (mm).
    pub size: Option<f64>,
}

impl Problem {
    /// Only an edge too short, not a face too narrow (whose message names it as a face).
    pub(crate) fn is_short_edge(&self) -> bool {
        self.kind == Kind::Sliver && !self.message.starts_with("face ")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Validation {
    pub problems: Vec<Problem>,
}

impl Validation {
    /// No problem that breaks the solid (slivers are reported, but the solid stands).
    pub fn is_valid(&self) -> bool {
        self.problems.iter().all(|p| !p.kind.breaks_solid())
    }
    pub fn is_clean(&self) -> bool {
        self.problems.is_empty()
    }
    pub fn of_kind(&self, k: Kind) -> impl Iterator<Item = &Problem> {
        self.problems.iter().filter(move |p| p.kind == k)
    }
}

/// Tolerances the validator works to.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// A face narrower than this (twice its area over its boundary length) is a sliver (mm).
    pub sliver_width: f64,
    /// An edge shorter than this is a sliver (mm).
    pub short_edge: f64,
    /// Chord tolerance of the mesh the self-intersection test runs on (mm). Faces must pass
    /// through each other by more than twice this to count, so a mesh's own chord error
    /// never reads as a crossing.
    pub chord_tol: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { sliver_width: 1e-3, short_edge: 1e-4, chord_tol: 0.02 }
    }
}

/// Validate a body with the default limits.
pub fn validate(b: &Body) -> Validation {
    validate_with(b, &Limits::default())
}

pub fn validate_with(b: &Body, lim: &Limits) -> Validation {
    let mut out = Validation::default();
    let tags = |fs: &[FaceId]| -> Vec<Tag> {
        let mut v: Vec<Tag> = Vec::new();
        for f in fs {
            if let Some(face) = b.faces.get(f.ix())
                && !v.contains(&face.tag)
            {
                v.push(face.tag.clone());
            }
        }
        v
    };
    // 1. Topology and geometry (the checker).
    let (found, _) = check_located(b);
    let topo_broken = !found.is_empty();
    for f in found {
        let kind = match f.defect {
            Defect::Open => Kind::Open,
            Defect::NonManifold => Kind::NonManifold,
            Defect::Orientation => Kind::Orientation,
            Defect::Geometry | Defect::Topology => Kind::Geometry,
        };
        out.problems.push(Problem { kind, message: f.message, faces: tags(&f.faces), at: None, size: None });
    }
    if b.faces.is_empty() {
        return out;
    }
    // The tests below need a closed, consistent boundary to mean anything.
    if topo_broken {
        return out;
    }
    // 2. Inside out.
    let integ = crate::mass::all_integrals(b);
    let volume: f64 = integ.iter().map(|r| r[0]).sum();
    if volume <= 0.0 {
        out.problems.push(Problem {
            kind: Kind::InsideOut,
            message: format!("the solid is inside out (volume {volume:.3} mm³): its faces point inward"),
            faces: Vec::new(),
            at: None,
            size: None,
        });
    }
    // 3. Slivers: faces and edges below tolerance.
    let lengths: Vec<f64> = b.edges.iter().map(|e| curve_length(&e.curve, e.t0, e.t1)).collect();
    for (ei, e) in b.edges.iter().enumerate() {
        if lengths[ei] < lim.short_edge && e.start != e.end {
            let fs = b.edge_faces(crate::topo::EdgeId(ei as u32));
            let names: Vec<String> = tags(&fs).iter().map(|t| t.to_string()).collect();
            out.problems.push(Problem {
                kind: Kind::Sliver,
                message: format!("{} meet almost tangentially or almost line up: the edge between them, near {}, is only {} mm long", names.join(" and "), { let p = e.curve.eval(0.5 * (e.t0 + e.t1)); format!("({}, {}, {})", short(p.x), short(p.y), short(p.z)) }, sci(lengths[ei])),
                faces: tags(&fs),
                at: Some(e.curve.eval(0.5 * (e.t0 + e.t1))),
                size: Some(lengths[ei]),
            });
        }
    }
    for (fi, f) in b.faces.iter().enumerate() {
        let area = integ[fi][4].abs();
        let perimeter: f64 = f.loops.iter().flat_map(|l| &b.loops[l.ix()].coedges).map(|c| lengths[b.coedges[c.ix()].edge.ix()]).sum();
        if perimeter <= 0.0 {
            continue;
        }
        let width = 2.0 * area / perimeter;
        if width < lim.sliver_width {
            // Its neighbours: the faces across its edges.
            let id = FaceId(fi as u32);
            let mut near = vec![id];
            for l in &f.loops {
                for c in &b.loops[l.ix()].coedges {
                    for g in b.edge_faces(b.coedges[c.ix()].edge) {
                        if !near.contains(&g) {
                            near.push(g);
                        }
                    }
                }
            }
            let at = f.loops.first().and_then(|l| b.loops[l.ix()].coedges.first()).map(|c| b.vertices[b.coedge_start(*c).ix()].point);
            out.problems.push(Problem {
                kind: Kind::Sliver,
                message: format!("face {} is a sliver only {} mm wide{} ({} mm² over {} mm of edge)", f.tag, sci(width), at.map_or(String::new(), |p| format!(" near {}", show(p))), sci(area), short(perimeter)),
                faces: tags(&near),
                at,
                size: Some(width),
            });
        }
    }
    // 4. Faces passing through each other, on a mesh fine enough that its chord error is
    // well under what counts.
    let mesh = tessellate(b, &MeshParams { chord_tol: lim.chord_tol, max_angle: 0.2 });
    for x in confirmed(b, &mesh, crossings(&mesh, 2.0 * lim.chord_tol, 8), lim.chord_tol) {
        let (fa, fb) = (mesh.tri_face[x.a], mesh.tri_face[x.b]);
        let (ta, tb) = (&b.faces[fa.ix()].tag, &b.faces[fb.ix()].tag);
        let message = if fa == fb {
            format!("face {ta} passes through itself near {}", show(x.at))
        } else {
            format!("faces {ta} and {tb} pass through each other near {} (by {} mm)", show(x.at), short(x.depth))
        };
        out.problems.push(Problem { kind: Kind::SelfIntersection, message, faces: tags(&[fa, fb]), at: Some(x.at), size: Some(x.depth) });
    }
    // 5. Separate shells nested the right way round: a shell inside an even number of others
    // bounds material (outward), inside an odd number it bounds a void (inward). A solid
    // wholly inside another (material counted twice) or a void turned outward is not a
    // valid solid, though no faces cross.
    if out.of_kind(Kind::SelfIntersection).next().is_none() && out.of_kind(Kind::InsideOut).next().is_none() {
        out.problems.extend(nesting(b, &mesh, &integ, &tags));
    }
    out
}

/// The crossings of `mesh` that are there on a mesh ten times as fine too. Two faces a gap
/// narrower than the chord error apart (a post 0.01 mm inside a round pocket's wall) have
/// triangles that cross, and by more than that error where a long triangle reaches over a short
/// one: it is the chords that cross, not the faces.
fn confirmed(b: &Body, mesh: &Mesh, found: Vec<Crossing>, chord_tol: f64) -> Vec<Crossing> {
    if found.is_empty() {
        return found;
    }
    let pair = |m: &Mesh, x: &Crossing| {
        let (p, q) = (m.tri_face[x.a], m.tri_face[x.b]);
        if p.0 <= q.0 { (p, q) } else { (q, p) }
    };
    let mut keep = vec![false; b.faces.len()];
    for x in &found {
        let (p, q) = pair(mesh, x);
        keep[p.ix()] = true;
        keep[q.ix()] = true;
    }
    let tol = 0.1 * chord_tol;
    let fine = crate::mesh::tessellate_faces(b, &MeshParams { chord_tol: tol, max_angle: 0.2 }, &keep);
    let real: Vec<(FaceId, FaceId)> = crossings(&fine, 2.0 * tol, 4096).iter().map(|x| pair(&fine, x)).collect();
    found.into_iter().filter(|x| real.contains(&pair(mesh, x))).collect()
}

/// The faces of `b` in connected pieces (faces joined through shared edges).
fn pieces(b: &Body) -> Vec<Vec<FaceId>> {
    let n = b.faces.len();
    let mut up: Vec<usize> = (0..n).collect();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    // The faces on each edge, in one pass over the coedges (as `edge_faces` gives them).
    let mut on_edge: Vec<Vec<FaceId>> = vec![Vec::new(); b.edges.len()];
    for (i, c) in b.coedges.iter().enumerate() {
        on_edge[c.edge.ix()].push(b.face_of_coedge(crate::topo::CoedgeId(i as u32)));
    }
    for fs in &on_edge {
        for w in fs.windows(2) {
            let (a, c) = (root(&mut up, w[0].ix()), root(&mut up, w[1].ix()));
            if a != c {
                up[a] = c;
            }
        }
    }
    let mut groups: HashMap<usize, Vec<FaceId>> = HashMap::new();
    for i in 0..n {
        let r = root(&mut up, i);
        groups.entry(r).or_default().push(FaceId(i as u32));
    }
    let mut out: Vec<Vec<FaceId>> = groups.into_values().collect();
    out.sort_by_key(|g| g[0].0);
    out
}

/// Problems with how the body's separate shells sit inside one another (see `validate_with`).
fn nesting(b: &Body, mesh: &Mesh, integ: &[[f64; 5]], tags: &dyn Fn(&[FaceId]) -> Vec<Tag>) -> Vec<Problem> {
    let shells = pieces(b);
    if shells.len() < 2 {
        return Vec::new();
    }
    let mut shell_of = vec![0usize; b.faces.len()];
    for (s, fs) in shells.iter().enumerate() {
        for f in fs {
            shell_of[f.ix()] = s;
        }
    }
    let ns = shells.len();
    let volume: Vec<f64> = shells.iter().map(|fs| fs.iter().map(|f| integ[f.ix()][0]).sum()).collect();
    let mut tris: Vec<Vec<[Vec3; 3]>> = vec![Vec::new(); ns];
    for (t, tri) in mesh.triangles.iter().enumerate() {
        if let Some(f) = mesh.tri_face.get(t) {
            tris[shell_of[f.ix()]].push(tri.map(|i| mesh.positions[i as usize]));
        }
    }
    let bbox = |ts: &[[Vec3; 3]]| {
        let (mut lo, mut hi) = (ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), ploceus_geom::v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        for t in ts {
            for p in t {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
        }
        (lo, hi)
    };
    let boxes: Vec<(Vec3, Vec3)> = tris.iter().map(|t| bbox(t)).collect();
    // Probe points of each shell: centres of a few of its largest triangles.
    let probes: Vec<Vec<Vec3>> = tris
        .iter()
        .map(|ts| {
            let mut by: Vec<(f64, Vec3)> = ts.iter().map(|t| ((t[1] - t[0]).cross(t[2] - t[0]).length(), (t[0] + t[1] + t[2]) * (1.0 / 3.0))).collect();
            by.sort_by(|a, c| c.0.total_cmp(&a.0));
            by.iter().take(3).map(|x| x.1).collect()
        })
        .collect();
    // `container[i]`: the shells i lies inside.
    let mut container: Vec<Vec<usize>> = vec![Vec::new(); ns];
    for i in 0..ns {
        for j in 0..ns {
            if i == j || probes[i].is_empty() || tris[j].is_empty() {
                continue;
            }
            let ((li, hi_), (lj, hj)) = (boxes[i], boxes[j]);
            // (With some room: a ball touching the hollow it lies in may stick out of the
            // hollow's mesh by a chord's sag. The rays below decide.)
            let r = 0.02 * (hi_ - li).length();
            if li.x < lj.x - r || li.y < lj.y - r || li.z < lj.z - r || hi_.x > hj.x + r || hi_.y > hj.y + r || hi_.z > hj.z + r {
                continue;
            }
            let votes = probes[i].iter().filter(|&&p| ray_inside(&tris[j], p)).count();
            if 2 * votes > probes[i].len() {
                container[i].push(j);
            }
        }
    }
    let mut out = Vec::new();
    for i in 0..ns {
        let depth = container[i].len();
        let outward = volume[i] > 0.0;
        if outward == (depth % 2 == 0) {
            continue;
        }
        // The innermost shell around it (the one inside the most others).
        let around = container[i].iter().copied().max_by_key(|&j| container[j].len());
        let mut fs = shells[i].clone();
        if let Some(j) = around {
            fs.extend(shells[j].iter().copied());
        }
        let own = tags(&shells[i]);
        let names: Vec<String> = own.iter().take(3).map(|t| t.to_string()).collect();
        let at = probes[i].first().copied();
        let (kind, message) = if outward {
            (Kind::SelfIntersection, format!("a separate solid (faces {}) lies wholly inside the rest of the part: its material is counted twice", names.join(", ")))
        } else if depth == 0 {
            (Kind::InsideOut, format!("a separate piece (faces {}) is inside out: it bounds a void with nothing round it", names.join(", ")))
        } else {
            (Kind::InsideOut, format!("a hollow inside the part (faces {}) is turned the wrong way: its faces point into the void", names.join(", ")))
        };
        out.push(Problem { kind, message, faces: tags(&fs), at, size: None });
    }
    out
}

/// Whether `p` is inside the closed triangle surface `tris` (crossings of a ray, odd = inside).
fn ray_inside(tris: &[[Vec3; 3]], p: Vec3) -> bool {
    // A direction unlikely to graze an edge of a modelled (axis-aligned, round) shape.
    let d = ploceus_geom::v3(0.5773, 0.4174, 0.7016).normalized();
    let mut n = 0;
    for t in tris {
        let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
        let h = d.cross(e2);
        let a = e1.dot(h);
        if a.abs() < 1e-14 {
            continue;
        }
        let f = 1.0 / a;
        let s = p - t[0];
        let u = f * s.dot(h);
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = f * d.dot(q);
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        if f * e2.dot(q) > 1e-9 {
            n += 1;
        }
    }
    n % 2 == 1
}

/// Validate a mesh before it is written. `b` (the body it was made from) names the faces.
pub fn validate_mesh(m: &Mesh, b: Option<&Body>) -> Validation {
    let mut out = Validation::default();
    let tag_of = |t: usize| -> Vec<Tag> {
        match (b, m.tri_face.get(t)) {
            (Some(b), Some(f)) => b.faces.get(f.ix()).map(|f| vec![f.tag.clone()]).unwrap_or_default(),
            _ => Vec::new(),
        }
    };
    let pos = |i: u32| m.positions[i as usize];
    if m.triangles.is_empty() {
        out.problems.push(Problem { kind: Kind::Open, message: "the mesh has no triangles".into(), faces: Vec::new(), at: None, size: None });
        return out;
    }
    // Degenerate triangles: a corner used twice, or an index past the vertex list.
    let mut degenerate = Vec::new();
    for (t, tri) in m.triangles.iter().enumerate() {
        if tri.iter().any(|&i| i as usize >= m.positions.len()) || tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
            degenerate.push(t);
        }
    }
    if let Some(&t) = degenerate.first() {
        out.problems.push(Problem {
            kind: Kind::Geometry,
            message: format!("{} degenerate triangle{} (a corner used twice)", degenerate.len(), plural(degenerate.len())),
            faces: tag_of(t),
            at: m.triangles[t].iter().find(|&&i| (i as usize) < m.positions.len()).map(|&i| pos(i)),
            size: None,
        });
        return out;
    }
    // Edges: each undirected edge twice, once each way.
    let mut directed: HashMap<(u32, u32), (u32, usize)> = HashMap::new();
    for (t, tri) in m.triangles.iter().enumerate() {
        for k in 0..3 {
            directed.entry((tri[k], tri[(k + 1) % 3])).or_insert((0, t)).0 += 1;
        }
    }
    let (mut open, mut many, mut flipped) = (Vec::new(), Vec::new(), Vec::new());
    for (&(a, c), &(n, t)) in &directed {
        let back = directed.get(&(c, a)).map_or(0, |x| x.0);
        let total = n + back;
        if a < c || back == 0 {
            if total == 1 {
                open.push((a, c, t));
            } else if total > 2 {
                if a < c || back == 0 {
                    many.push((a, c, t));
                }
            } else if n == 2 || back == 2 {
                flipped.push((a, c, t));
            }
        }
    }
    let mut report = |kind: Kind, list: &mut Vec<(u32, u32, usize)>, what: &str| {
        if list.is_empty() {
            return;
        }
        list.sort_unstable();
        let (a, c, t) = list[0];
        let mut faces = tag_of(t);
        for &(_, _, t2) in list.iter().skip(1).take(16) {
            for g in tag_of(t2) {
                if !faces.contains(&g) {
                    faces.push(g);
                }
            }
        }
        out.problems.push(Problem {
            kind,
            message: format!("{} mesh edge{} {what}, the first near {}", list.len(), plural(list.len()), show((pos(a) + pos(c)) * 0.5)),
            faces,
            at: Some((pos(a) + pos(c)) * 0.5),
            size: None,
        });
    };
    report(Kind::Open, &mut open, "with a triangle on one side only (a hole in the surface)");
    report(Kind::NonManifold, &mut many, "shared by more than two triangles");
    report(Kind::Orientation, &mut flipped, "used twice the same way (neighbouring triangles face opposite ways)");
    if !out.problems.is_empty() {
        return out;
    }
    // Vertices: the triangles round each one form a single fan.
    let mut fans: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
    for tri in &m.triangles {
        for k in 0..3 {
            fans.entry(tri[k]).or_default().push((tri[(k + 1) % 3], tri[(k + 2) % 3]));
        }
    }
    let mut pinched: Vec<u32> = Vec::new();
    for (&v, fan) in &fans {
        // Walk the fan from its first triangle: next triangle starts where this one ends.
        let next: HashMap<u32, u32> = fan.iter().copied().collect();
        let (start, _) = fan[0];
        let mut cur = start;
        let mut seen = 0;
        loop {
            let Some(&n) = next.get(&cur) else { break };
            seen += 1;
            cur = n;
            if cur == start || seen > fan.len() {
                break;
            }
        }
        if seen != fan.len() {
            pinched.push(v);
        }
    }
    if !pinched.is_empty() {
        pinched.sort_unstable();
        let v = pinched[0];
        let t = m.triangles.iter().position(|tri| tri.contains(&v)).unwrap_or(0);
        out.problems.push(Problem {
            kind: Kind::NonManifold,
            message: format!("{} mesh vertex{} where separate pieces of surface touch at a point, the first at {}", pinched.len(), if pinched.len() == 1 { "" } else { "es" }, show(pos(v))),
            faces: tag_of(t),
            at: Some(pos(v)),
            size: None,
        });
    }
    let v = m.volume();
    if v <= 0.0 {
        out.problems.push(Problem { kind: Kind::InsideOut, message: format!("the mesh is inside out (volume {v:.3} mm³)"), faces: Vec::new(), at: None, size: None });
    }
    // Triangles that cut across a round instead of following it: closed, and the wrong shape.
    if let Some(b) = b
        && let Some((t, off)) = strays(m, b)
    {
        let at = m.triangles[t].iter().fold(Vec3::ZERO, |s, &i| s + pos(i)) / 3.0;
        out.problems.push(Problem {
            kind: Kind::Geometry,
            message: format!("a triangle near {} lies {} mm off the surface it stands for", show(at), short(off)),
            faces: tag_of(t),
            at: Some(at),
            size: Some(off),
        });
    }
    // Crossing triangles: anything past a hair counts in what is sent to a printer.
    let scale = mesh_size(m);
    for x in crossings(m, 1e-6 * scale.max(1.0), 8) {
        let mut faces = tag_of(x.a);
        for g in tag_of(x.b) {
            if !faces.contains(&g) {
                faces.push(g);
            }
        }
        out.problems.push(Problem {
            kind: Kind::SelfIntersection,
            message: format!("mesh triangles pass through each other near {} (by {} mm)", show(x.at), short(x.depth)),
            faces,
            at: Some(x.at),
            size: Some(x.depth),
        });
    }
    out
}

/// The triangle whose middle is furthest off the round face it is on, when that is far past
/// any meshing tolerance (0.1 mm): its corners lie on the face, so it cuts across it. Only on
/// cylinders, cones, spheres and tori, where the distance is a formula.
fn strays(m: &Mesh, b: &Body) -> Option<(usize, f64)> {
    const LIMIT: f64 = 0.1;
    let mut worst: Option<(usize, f64)> = None;
    for (t, tri) in m.triangles.iter().enumerate() {
        let Some(f) = m.tri_face.get(t).filter(|f| f.ix() < b.faces.len()) else { continue };
        let s = b.surface_of(*f);
        if matches!(s, Surface::Plane { .. } | Surface::Spline(_)) {
            continue;
        }
        let off = |p: Vec3| {
            let uv = s.project(p);
            s.eval(uv.x, uv.y).distance(p)
        };
        let p = tri.map(|i| m.positions[i as usize]);
        // (A cylinder's or sphere's sag is never more than the triangle's size: most are tiny.)
        if p[0].distance(p[1]).max(p[1].distance(p[2])) < LIMIT {
            continue;
        }
        let mid = off((p[0] + p[1] + p[2]) / 3.0);
        // (Triangles of a lattice core carry a face they are not on.)
        if mid > worst.map_or(LIMIT, |w| w.1) && p.iter().all(|&q| off(q) < 1e-3) {
            worst = Some((t, mid));
        }
    }
    worst
}

// ---------------------------------------------------------------------------------------
// Crossing triangles

/// Two triangles of a mesh that pass through each other.
#[derive(Clone, Copy, Debug)]
pub struct Crossing {
    pub a: usize,
    pub b: usize,
    /// A point on both.
    pub at: Vec3,
    /// How far each passes through the other (the smaller of the two).
    pub depth: f64,
}

/// Triangle pairs that share no corner and pass through each other by more than `eps`
/// (each has a corner more than `eps` either side of the other's plane, and the two cross
/// over more than `eps` along their common line). At most `max` are returned, one per pair
/// of B-rep faces, in a deterministic order.
pub fn crossings(m: &Mesh, eps: f64, max: usize) -> Vec<Crossing> {
    let mut pairs: Vec<(FaceId, FaceId)> = Vec::new();
    let mut out = Vec::new();
    for x in deepest_first(m, eps, max) {
        let (fa, fb) = (m.tri_face.get(x.a).copied().unwrap_or(FaceId(0)), m.tri_face.get(x.b).copied().unwrap_or(FaceId(0)));
        let key = if fa.0 <= fb.0 { (fa, fb) } else { (fb, fa) };
        if pairs.contains(&key) {
            continue;
        }
        pairs.push(key);
        out.push(x);
        if out.len() >= max {
            break;
        }
    }
    out
}

/// As [`crossings`], with every pair of triangles, not one per pair of faces: the deepest
/// `max` of them.
pub(crate) fn every_crossing(m: &Mesh, eps: f64, max: usize) -> Vec<Crossing> {
    let mut all = deepest_first(m, eps, max);
    all.truncate(max);
    all
}

/// The crossing pairs of triangles, the deepest first (where there are many, each chunk of
/// triangles stops looking soon after `4 * max`).
fn deepest_first(m: &Mesh, eps: f64, max: usize) -> Vec<Crossing> {
    let mut all = match crate::tri_pairs::crossing_pairs(m, eps, 4 * max) {
        Some(every) => every,
        None => many_crossings(m, eps, max),
    };
    all.sort_by(|x, y| y.depth.total_cmp(&x.depth).then(x.a.cmp(&y.a)).then(x.b.cmp(&y.b)));
    all
}

/// Crossings of a mesh with more than `4 * max` of them: up to about that many from each
/// chunk of triangles, in triangle order.
pub(crate) fn many_crossings(m: &Mesh, eps: f64, max: usize) -> Vec<Crossing> {
    let n = m.triangles.len();
    let flats: Vec<Flat> = m.triangles.iter().map(|t| Flat::new(t.map(|i| m.positions[i as usize]))).collect();
    let boxes: Vec<(Vec3, Vec3)> = flats.iter().map(Flat::bounds).collect();
    let bvh = Bvh::new(&boxes);
    // Chunks of triangles on several threads; results in triangle order.
    let chunks: Vec<(usize, usize)> = (0..n).step_by(2048).map(|s| (s, (s + 2048).min(n))).collect();
    let found: Vec<Vec<Crossing>> = crate::par::map(&chunks, |&(s, e)| {
        let mut out = Vec::new();
        let mut hits = Vec::new();
        for i in s..e {
            let (lo, hi) = boxes[i];
            hits.clear();
            bvh.query(i + 1, lo, hi, &mut hits);
            let ti = m.triangles[i];
            for &j in &hits {
                let tj = m.triangles[j];
                if ti.iter().any(|v| tj.contains(v)) {
                    continue;
                }
                if let Some((at, depth)) = tri_cross(&flats[i], &flats[j], eps) {
                    out.push(Crossing { a: i, b: j, at, depth });
                }
            }
            if out.len() > 4 * max {
                break;
            }
        }
        out
    });
    found.into_iter().flatten().collect()
}

/// A triangle ready to be tested against many others: its corners, its unit normal, and the
/// length of its normal before that (twice its area).
pub(crate) struct Flat {
    p: [Vec3; 3],
    n: Vec3,
    size: f64,
}

impl Flat {
    pub(crate) fn new(p: [Vec3; 3]) -> Flat {
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        let size = n.length();
        Flat { p, n: n * (1.0 / size), size }
    }
    pub(crate) fn bounds(&self) -> (Vec3, Vec3) {
        let [a, b, c] = self.p;
        (a.min(b).min(c), a.max(b).max(c))
    }
    pub(crate) fn boxes_meet(&self, o: &Flat) -> bool {
        let ((lo, hi), (l, h)) = (self.bounds(), o.bounds());
        !(l.x > hi.x || l.y > hi.y || l.z > hi.z || h.x < lo.x || h.y < lo.y || h.z < lo.z)
    }
}

/// Whether triangles `p` and `q` pass through each other by more than `eps`: a point on both
/// and the depth, or `None`.
pub(crate) fn tri_cross(p: &Flat, q: &Flat, eps: f64) -> Option<(Vec3, f64)> {
    if p.size < 1e-300 || q.size < 1e-300 {
        return None;
    }
    let (np, nq) = (p.n, q.n);
    let (p, q) = (p.p, q.p);
    // Corners of each against the other's plane.
    let dq: [f64; 3] = q.map(|x| np.dot(x - p[0]));
    let straddles = |d: &[f64; 3]| d.iter().any(|&x| x > eps) && d.iter().any(|&x| x < -eps);
    if !straddles(&dq) {
        return None;
    }
    let dp: [f64; 3] = p.map(|x| nq.dot(x - q[0]));
    if !straddles(&dp) {
        return None;
    }
    // Each triangle's stretch of the line where the planes meet.
    let dir = np.cross(nq);
    let dl = dir.length();
    if dl < 1e-12 {
        return None;
    }
    let dir = dir * (1.0 / dl);
    let interval = |t: &[Vec3; 3], d: &[f64; 3]| -> Option<(f64, f64, Vec3, Vec3)> {
        // Points where the triangle's edges cross the other plane (d changes sign).
        let (mut pts, mut n) = ([Vec3::ZERO; 3], 0);
        for k in 0..3 {
            let (a, b) = (k, (k + 1) % 3);
            if (d[a] > 0.0) != (d[b] > 0.0) {
                let s = d[a] / (d[a] - d[b]);
                pts[n] = t[a] + (t[b] - t[a]) * s;
                n += 1;
            }
        }
        if n < 2 {
            return None;
        }
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut plo, mut phi) = (pts[0], pts[0]);
        for &x in &pts[..n] {
            let s = x.dot(dir);
            if s < lo {
                lo = s;
                plo = x;
            }
            if s > hi {
                hi = s;
                phi = x;
            }
        }
        Some((lo, hi, plo, phi))
    };
    let (a0, a1, pa0, pa1) = interval(&p, &dp)?;
    let (b0, b1, pb0, pb1) = interval(&q, &dq)?;
    let (lo, hi) = (a0.max(b0), a1.min(b1));
    if hi - lo <= eps {
        return None;
    }
    // A point on both: the middle of the overlap, on p's segment.
    let mid = 0.5 * (lo + hi);
    let at = |x0: f64, x1: f64, p0: Vec3, p1: Vec3| if x1 - x0 > 1e-300 { p0 + (p1 - p0) * ((mid - x0) / (x1 - x0)) } else { p0 };
    let pt = (at(a0, a1, pa0, pa1) + at(b0, b1, pb0, pb1)) * 0.5;
    let depth = |d: &[f64; 3]| {
        let up = d.iter().cloned().fold(0.0f64, f64::max);
        let down = -d.iter().cloned().fold(0.0f64, f64::min);
        up.min(down)
    };
    Some((pt, depth(&dq).min(depth(&dp)).min(hi - lo)))
}

/// A bounding-volume tree over boxes, for finding the ones that meet a query box (see
/// `many_crossings`; `tri_pairs` for the ordinary case).
struct Bvh {
    nodes: Vec<Node>,
    order: Vec<usize>,
    /// In `order`'s order, once built.
    boxes: Vec<(Vec3, Vec3)>,
}

struct Node {
    lo: Vec3,
    hi: Vec3,
    /// Leaf: (start, count) into `order`; inner: children at (left, right) with count 0.
    a: usize,
    b: usize,
    leaf: bool,
    /// The last box under it, as given.
    last: usize,
}

impl Bvh {
    fn new(boxes: &[(Vec3, Vec3)]) -> Bvh {
        let mut t = Bvh { nodes: Vec::new(), order: (0..boxes.len()).collect(), boxes: boxes.to_vec() };
        let n = boxes.len();
        t.build(0, n);
        t.boxes = t.order.iter().map(|&i| boxes[i]).collect();
        t
    }
    fn build(&mut self, s: usize, e: usize) -> usize {
        let (mut lo, mut hi) = (ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), ploceus_geom::v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        let mut last = 0;
        for &i in &self.order[s..e] {
            lo = lo.min(self.boxes[i].0);
            hi = hi.max(self.boxes[i].1);
            last = last.max(i);
        }
        let id = self.nodes.len();
        self.nodes.push(Node { lo, hi, a: s, b: e - s, leaf: true, last });
        if e - s <= 8 {
            return id;
        }
        let ext = hi - lo;
        let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
        let c = |i: usize, bx: &[(Vec3, Vec3)]| (bx[i].0[axis] + bx[i].1[axis]) * 0.5;
        let mid = (s + e) / 2;
        let boxes = &self.boxes;
        self.order[s..e].select_nth_unstable_by(mid - s, |&x, &y| c(x, boxes).total_cmp(&c(y, boxes)));
        let l = self.build(s, mid);
        let r = self.build(mid, e);
        self.nodes[id] = Node { lo, hi, a: l, b: r, leaf: false, last };
        id
    }
    /// The boxes from `first` on that meet (`lo`, `hi`).
    fn query(&self, first: usize, lo: Vec3, hi: Vec3, out: &mut Vec<usize>) {
        let mut stack = vec![0usize];
        while let Some(k) = stack.pop() {
            let n = &self.nodes[k];
            if n.last < first || n.lo.x > hi.x || n.lo.y > hi.y || n.lo.z > hi.z || n.hi.x < lo.x || n.hi.y < lo.y || n.hi.z < lo.z {
                continue;
            }
            if n.leaf {
                for (&i, &(bl, bh)) in self.order[n.a..n.a + n.b].iter().zip(&self.boxes[n.a..n.a + n.b]) {
                    if i >= first && !(bl.x > hi.x || bl.y > hi.y || bl.z > hi.z || bh.x < lo.x || bh.y < lo.y || bh.z < lo.z) {
                        out.push(i);
                    }
                }
            } else {
                stack.push(n.a);
                stack.push(n.b);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------

fn curve_length(c: &ploceus_geom::Curve, t0: f64, t1: f64) -> f64 {
    const N: usize = 16;
    let mut len = 0.0;
    let mut prev = c.eval(t0);
    for k in 1..=N {
        let p = c.eval(t0 + (t1 - t0) * k as f64 / N as f64);
        len += p.distance(prev);
        prev = p;
    }
    len
}

fn mesh_size(m: &Mesh) -> f64 {
    let (mut lo, mut hi) = (ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), ploceus_geom::v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in &m.positions {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    (hi - lo).length()
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn show(p: Vec3) -> String {
    format!("({}, {}, {})", short(p.x), short(p.y), short(p.z))
}

fn short(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    let s = format!("{r:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

fn sci(x: f64) -> String {
    if x >= 0.01 { short(x) } else { format!("{x:.1e}") }
}
