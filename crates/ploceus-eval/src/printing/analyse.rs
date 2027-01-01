//! What a part needs to print lying on one side: the faces that overhang past 45 degrees, the
//! flat undersides that bridge between walls (and how far), the ledges that stick out over
//! nothing, the islands that start in mid-air, and how much of it touches the bed.
//!
//! Worked on the part's mesh, whose vertices lie on its exact faces, with every triangle
//! knowing its B-rep face: each finding names the face (`arm.bottom`) and where it is in the
//! model's own coordinates.

use ploceus_geom::math::Math;
use super::pose::Rot;
use ploceus_geom::{Surface, Vec3, v3};
use ploceus_kernel::{Body, Mesh};
use std::collections::HashMap;

/// A thread flank this wide (mm) prints without support on an upright thread: a pitch of 4 or so.
const THREAD_FLANK: f64 = 2.6;

/// A face steeper than this from vertical, facing down, needs support (45 degrees: a chamfer
/// at 45 prints, so a hair of tolerance is allowed).
pub const OVERHANG_DEG: f64 = 45.0;
/// Walls this close (mm) hold a sloping roof between them, whatever its slope.
const CLOSE: f64 = 5.0;

/// What the analysis needs to know about the printer and material.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub nozzle: f64,
    pub layer: f64,
    /// The longest flat bridge the material spans between two walls, mm.
    pub max_bridge: f64,
    /// The largest horizontal round hole that prints without support (its top arc sags but
    /// holds), mm.
    pub max_hole: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A face steeper than 45 degrees from vertical, facing down (its steepest, degrees).
    Overhang { deg: f64 },
    /// A flat underside held by a wall on one side only, sticking out this far.
    Ledge { reach: f64 },
    /// A flat underside between walls: spans this far.
    Bridge { span: f64 },
    /// A flat underside or lowest point with nothing under it and no wall: it starts in air.
    Island,
    /// A horizontal round hole too big to bridge its top (diameter).
    Hole { d: f64 },
}

#[derive(Clone, Debug)]
pub struct Issue {
    /// The face, as `feature.role` (with `[n]` for one copy of several).
    pub face: String,
    pub kind: Kind,
    /// mm² that needs support (0 for a bridge that holds).
    pub area: f64,
    /// Where, in the model's coordinates.
    pub lo: Vec3,
    pub hi: Vec3,
    /// How high above the bed it is, lying this way.
    pub height: f64,
    /// For a ledge: the feature whose wall holds it up (most of its held edge), for a brace.
    pub wall: Option<String>,
    /// For a bridge: the spot furthest from any wall, in the model's coordinates.
    pub widest: Option<Vec3>,
}

#[derive(Clone, Debug, Default)]
pub struct Analysis {
    pub side: String,
    /// Size lying this way: across x, y on the bed and the height.
    pub size: [f64; 3],
    /// mm² of the part on the bed.
    pub contact: f64,
    /// The faces on the bed.
    pub contact_faces: Vec<String>,
    /// mm² the first layer holds on by: `contact` plus what of a curved bottom lies within the
    /// first layer (squashed onto the bed, seen from below): a rod lying down holds by a strip.
    pub foot: f64,
    /// mm² that needs support.
    pub support: f64,
    /// Faces that need support (or bridge too far), largest first.
    pub issues: Vec<Issue>,
    /// Flat undersides that bridge and hold.
    pub bridges: Vec<Issue>,
    pub islands: usize,
    /// mm² of faces within 45 degrees of level (tops and bottoms), for the print-mass model.
    pub flat_area: f64,
    /// mm², the whole surface.
    pub area: f64,
}

/// The mesh with what every orientation needs worked out once: each edge's two triangles,
/// each vertex's neighbours, each face's name.
pub struct Prepared {
    pub mesh: Mesh,
    /// For each triangle and each of its three edges (v[k] to v[k+1]): the triangle across it.
    across: Vec<[u32; 3]>,
    /// Each vertex's neighbouring vertices, and the triangles round it.
    nbrs: Vec<Vec<u32>>,
    vtris: Vec<Vec<u32>>,
    /// Each B-rep face's name.
    names: Vec<String>,
    /// Each B-rep face's surface, if it is a round hole (axis, radius) or round boss.
    round: Vec<Option<(Vec3, Vec3, f64)>>,
    /// Each B-rep face's exact surface, where its normal is worked out exactly.
    exact: Vec<Option<Exact>>,
    /// The surfaces of the other curved faces (tori, sweeps, lofts), and the normals found on
    /// them so far, by triangle: looked up only where a flat triangle seems to overhang.
    curved: Vec<Option<Surface>>,
    on_curved: Vec<std::sync::OnceLock<Option<Vec3>>>,
    /// Which B-rep faces are flat.
    flat: Vec<bool>,
}

/// A curved surface whose normal at a point is known exactly (the mesh's flat triangles lean
/// off it by up to a few degrees).
#[derive(Clone, Copy)]
enum Exact {
    Cylinder { o: Vec3, axis: Vec3 },
    Cone { o: Vec3, axis: Vec3, tan: f64 },
    Sphere { o: Vec3 },
}

impl Exact {
    /// The normal at `c` (model coordinates), pointing the same way as `approx`.
    fn normal(&self, c: Vec3, approx: Vec3) -> Option<Vec3> {
        let n = match *self {
            Exact::Cylinder { o, axis } => {
                let d = c - o;
                (d - axis * axis.dot(d)).try_normalized()?
            }
            Exact::Cone { o, axis, tan } => {
                let d = c - o;
                let r = (d - axis * axis.dot(d)).try_normalized()?;
                (r - axis * tan).try_normalized()?
            }
            Exact::Sphere { o } => (c - o).try_normalized()?,
        };
        Some(if n.dot(approx) < 0.0 { -n } else { n })
    }
}

const NONE: u32 = u32::MAX;

impl Prepared {
    pub fn new(body: &Body, mesh: Mesh) -> Prepared {
        let mut edge: HashMap<(u32, u32), u32> = HashMap::with_capacity(mesh.triangles.len() * 2);
        for (i, t) in mesh.triangles.iter().enumerate() {
            for k in 0..3 {
                edge.insert((t[k], t[(k + 1) % 3]), i as u32);
            }
        }
        let across = mesh.triangles.iter().map(|t| [0, 1, 2].map(|k| edge.get(&(t[(k + 1) % 3], t[k])).copied().unwrap_or(NONE))).collect();
        let mut nbrs = vec![Vec::new(); mesh.positions.len()];
        let mut vtris = vec![Vec::new(); mesh.positions.len()];
        for (i, t) in mesh.triangles.iter().enumerate() {
            for &v in t {
                vtris[v as usize].push(i as u32);
            }
        }
        for t in &mesh.triangles {
            for k in 0..3 {
                let (a, b) = (t[k] as usize, t[(k + 1) % 3]);
                if !nbrs[a].contains(&b) {
                    nbrs[a].push(b);
                }
                if !nbrs[b as usize].contains(&t[k]) {
                    nbrs[b as usize].push(t[k]);
                }
            }
        }
        let flat = (0..body.faces.len()).map(|i| matches!(body.surface_of(ploceus_kernel::FaceId(i as u32)), Surface::Plane { .. })).collect();
        let names = body.faces.iter().map(|f| f.tag.to_string()).collect();
        let round = (0..body.faces.len())
            .map(|i| match body.surface_of(ploceus_kernel::FaceId(i as u32)) {
                Surface::Cylinder { frame, radius } => Some((frame.origin, frame.z, *radius)),
                _ => None,
            })
            .collect();
        let exact = (0..body.faces.len())
            .map(|i| match body.surface_of(ploceus_kernel::FaceId(i as u32)) {
                Surface::Cylinder { frame, .. } => Some(Exact::Cylinder { o: frame.origin, axis: frame.z }),
                Surface::Cone { frame, half_angle, .. } => Some(Exact::Cone { o: frame.origin, axis: frame.z, tan: half_angle.dtan() }),
                Surface::Sphere { frame, .. } => Some(Exact::Sphere { o: frame.origin }),
                _ => None,
            })
            .collect();
        let curved: Vec<Option<Surface>> = (0..body.faces.len())
            .map(|i| Some(body.surface_of(ploceus_kernel::FaceId(i as u32))).filter(|s| matches!(s, Surface::Torus { .. } | Surface::Spline(_))).cloned())
            .collect();
        let on_curved = if curved.iter().any(Option::is_some) { vec![std::sync::OnceLock::new(); mesh.triangles.len()] } else { Vec::new() };
        Prepared { mesh, across, nbrs, vtris, names, round, exact, curved, on_curved, flat }
    }

    /// The surface's own normal under the middle of triangle `i` of a torus, sweep or loft
    /// (model coordinates). A narrow band round a bend leans up to 30 degrees off in its flat
    /// triangles: a 45 degree edge there is no overhang.
    fn normal_on_curved(&self, i: usize, approx: Vec3) -> Option<Vec3> {
        let s = self.curved.get(self.mesh.tri_face[i].ix())?.as_ref()?;
        let n = (*self.on_curved.get(i)?.get_or_init(|| {
            let t = self.mesh.triangles[i];
            let mid = t.iter().fold(Vec3::ZERO, |s, &v| s + self.mesh.positions[v as usize]) / 3.0;
            let uv = s.project(mid);
            s.normal(uv.x, uv.y).try_normalized()
        }))?;
        // (Far from its triangle: the projection landed on another stretch of the surface.)
        let n = if n.dot(approx) < 0.0 { -n } else { n };
        (n.dot(approx) > 0.7).then_some(n)
    }

    fn name(&self, tri: usize) -> &str {
        self.names.get(self.mesh.tri_face[tri].ix()).map_or("?", |s| s.as_str())
    }
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// The analysis of the part lying with `side` down.
pub fn analyse(p: &Prepared, side: &str, s: &Settings) -> Analysis {
    let rot = Rot::for_side(side);
    let m = &p.mesh;
    let q: Vec<Vec3> = m.positions.iter().map(|&x| rot.apply(x)).collect();
    let mut a = Analysis { side: side.to_string(), ..Analysis::default() };
    if q.is_empty() {
        return a;
    }
    let (mut lo, mut hi) = (q[0], q[0]);
    for v in &q {
        lo = v3(lo.x.min(v.x), lo.y.min(v.y), lo.z.min(v.z));
        hi = v3(hi.x.max(v.x), hi.y.max(v.y), hi.z.max(v.z));
    }
    let r6 = |x: f64| (x * 1e6).round() / 1e6;
    a.size = [r6(hi.x - lo.x), r6(hi.y - lo.y), r6(hi.z - lo.z)];
    let bed = lo.z;
    let n_tri = m.triangles.len();
    let limit = -(OVERHANG_DEG.to_radians().dsin()) - 1e-4;
    let mut normal = Vec::with_capacity(n_tri);
    let mut area = Vec::with_capacity(n_tri);
    let inv = rot.inverse();
    let mut flats = Vec::with_capacity(n_tri);
    for t in &m.triangles {
        let [x, y, z] = t.map(|i| q[i as usize]);
        let c = (y - x).cross(z - x);
        let l = c.length();
        area.push(l / 2.0);
        flats.push(if l > 1e-15 { c / l } else { Vec3::ZERO });
    }
    // Whether the surface under a flat triangle may lean less than the limit though the triangle
    // leans more: it is off by no more than the triangle and those beside it differ.
    let limit_deg = OVERHANG_DEG.to_radians();
    let unsure = |i: usize| {
        let n = flats[i];
        let bend = p.across[i].iter().map(|&j| if j == NONE { 1.0 } else { n.dot(flats[j as usize]).clamp(-1.0, 1.0).dacos() }).fold(0.0, f64::max);
        (-n.z).clamp(-1.0, 1.0).dasin() - bend.max(0.02) < limit_deg
    };
    for (i, t) in m.triangles.iter().enumerate() {
        let flat = flats[i];
        // On a round face, the exact normal at the triangle's middle.
        let exact = p.exact.get(m.tri_face[i].ix()).copied().flatten().and_then(|e| {
            let mid = t.iter().fold(Vec3::ZERO, |s, &v| s + m.positions[v as usize]) / 3.0;
            e.normal(mid, inv.apply(flat)).map(|n| rot.apply(n))
        });
        let exact = exact.or_else(|| if flat.z < limit && unsure(i) { p.normal_on_curved(i, inv.apply(flat)).map(|n| rot.apply(n)) } else { None });
        normal.push(exact.unwrap_or(flat));
    }
    a.area = area.iter().sum();
    let level = |n: Vec3| n.z < -0.9995;
    // A round side that dips a hair below a flat foot (its facets' error, at most) is pressed level
    // with it: under half a layer the first layer takes it up.
    let hair = (0.6 * s.layer).clamp(0.06, 0.15);
    let foot = (0..n_tri)
        .filter(|&i| level(normal[i]))
        .map(|i| (m.triangles[i].iter().map(|&v| q[v as usize].z).fold(f64::MIN, f64::max), area[i]))
        .filter(|&(z, _)| z < bed + hair)
        .collect::<Vec<(f64, f64)>>();
    // (The foot is all that lies at one height, of however many triangles or legs.)
    let foot = {
        let mut tris = foot;
        tris.sort_by(|a, b| a.0.total_cmp(&b.0));
        tris.chunk_by(|a, b| b.0 - a.0 < 1e-4).map(|c| (c[c.len() - 1].0, c.iter().map(|x| x.1).sum::<f64>())).fold((bed, 0.0), |a, b| if b.1 > a.1 { b } else { a })
    };
    let bed = if foot.1 > 10.0 { foot.0.max(bed) } else { bed };
    let first_layer = bed + 0.5 * s.layer.max(0.05);
    let mut kind = vec![0u8; n_tri]; // 0 nothing, 1 bed, 2 overhang (sloped or curved), 3 level underside
    for i in 0..n_tri {
        let n = normal[i];
        if n.z.abs() > 0.7071 {
            a.flat_area += area[i];
        }
        if n.z >= limit || area[i] <= 0.0 {
            continue;
        }
        let t = m.triangles[i];
        let top = t.iter().map(|&v| q[v as usize].z).fold(f64::MIN, f64::max);
        if level(n) && top < bed + 1e-3 {
            kind[i] = 1;
            a.contact += area[i];
            let nm = p.name(i);
            if !a.contact_faces.iter().any(|f| f == nm) {
                a.contact_faces.push(nm.to_string());
            }
            continue;
        }
        // Within the first layer: squashed onto the bed, it prints.
        if top < first_layer {
            continue;
        }
        // Level regions are flat faces; a round face's lowest strip is part of its curve.
        let flat = p.flat.get(m.tri_face[i].ix()).copied().unwrap_or(true);
        kind[i] = if level(n) && flat { 3 } else { 2 };
    }
    // What the first layer holds on by: every downward face's part within it, seen from below
    // (each triangle clipped at the first layer's height, so it does not hang on how the
    // mesh's facets fall on a curved bottom).
    for (i, t) in m.triangles.iter().enumerate() {
        if normal[i].z >= 0.0 || t.iter().all(|&v| q[v as usize].z >= first_layer) {
            continue;
        }
        a.foot += below_area(t.map(|v| q[v as usize]), first_layer);
    }
    let model_box = |tris: &[usize]| {
        let mut lo = v3(f64::MAX, f64::MAX, f64::MAX);
        let mut hi = -lo;
        for &i in tris {
            for &v in &m.triangles[i] {
                let x = m.positions[v as usize];
                lo = v3(lo.x.min(x.x), lo.y.min(x.y), lo.z.min(x.z));
                hi = v3(hi.x.max(x.x), hi.y.max(x.y), hi.z.max(x.z));
            }
        }
        (lo, hi)
    };
    // A ledge a line or two wide prints out over the edge.
    let two_lines = (2.0 * s.nozzle).max(0.5) + 1e-6;
    // A shoulder of three or four sags a little and holds (a bearing's stop, a thread's ridge).
    let few_lines = (4.0 * s.nozzle).max(1.0) + 1e-6;
    // Level undersides: regions of touching level triangles at one height.
    let mut seen = vec![false; n_tri];
    let mut on_region = vec![false; m.positions.len()];
    for start in 0..n_tri {
        if kind[start] != 3 || seen[start] {
            continue;
        }
        let h = q[m.triangles[start][0] as usize].z;
        let mut region = vec![start];
        seen[start] = true;
        let mut k = 0;
        while k < region.len() {
            let i = region[k];
            k += 1;
            for &j in &p.across[i] {
                if j != NONE && !seen[j as usize] && kind[j as usize] == 3 && (q[m.triangles[j as usize][0] as usize].z - h).abs() < 1e-3 {
                    seen[j as usize] = true;
                    region.push(j as usize);
                }
            }
        }
        // Its boundary: anchored where the triangle across goes down from it (a wall under the
        // edge), free where it goes up.
        let mut anchored: Vec<(Vec3, Vec3)> = Vec::new();
        // The features of the walls under its held edges, by length.
        let mut walls: HashMap<&str, f64> = HashMap::new();
        let mut free: Vec<(Vec3, Vec3)> = Vec::new();
        for &i in &region {
            let t = m.triangles[i];
            on_region[t[0] as usize] = true;
            on_region[t[1] as usize] = true;
            on_region[t[2] as usize] = true;
            for e in 0..3 {
                let j = p.across[i][e];
                if j != NONE && seen[j as usize] && kind[j as usize] == 3 {
                    continue;
                }
                let (va, vb) = (t[e], t[(e + 1) % 3]);
                let down = j != NONE && {
                    let tj = m.triangles[j as usize];
                    let c = tj.iter().find(|&&v| v != va && v != vb).copied().unwrap_or(va);
                    q[c as usize].z < h - 1e-3
                };
                if down {
                    anchored.push((q[va as usize], q[vb as usize]));
                    let feat = p.name(j as usize).split(['.', '[']).next().unwrap_or("");
                    *walls.entry(feat).or_default() += (q[va as usize] - q[vb as usize]).length();
                } else {
                    free.push((q[va as usize], q[vb as usize]));
                }
            }
        }
        let ar: f64 = region.iter().map(|&i| area[i]).sum();
        // Named after its largest face.
        let mut by: HashMap<&str, f64> = HashMap::new();
        for &i in &region {
            *by.entry(p.name(i)).or_default() += area[i];
        }
        let face = by.iter().max_by(|x, y| x.1.total_cmp(y.1)).map_or("?".to_string(), |(n, _)| n.to_string());
        let (blo, bhi) = model_box(&region);
        let height = h - bed;
        if anchored.is_empty() {
            a.islands += 1;
            a.support += ar;
            a.issues.push(Issue { face, kind: Kind::Island, area: ar, lo: blo, hi: bhi, height, wall: None, widest: None });
            continue;
        }
        let samples = sample_points(&region, &m.triangles, &q, &area);
        let near = |pt: Vec3| anchored.iter().map(|&(x, y)| seg_dist(pt, x, y)).fold(f64::MAX, f64::min);
        let (spot, (far, r)) = samples.iter().map(|&pt| (pt, near(pt))).enumerate().max_by(|x, y| x.1.1.total_cmp(&y.1.1)).unwrap_or((0, (Vec3::ZERO, 0.0)));
        // Held from the other side too: a wall straight across from the nearest one.
        let other = if r > 1e-6 {
            let (x, y) = anchored.iter().min_by(|u, w| seg_dist(far, u.0, u.1).total_cmp(&seg_dist(far, w.0, w.1))).copied().unwrap_or_default();
            let to = closest_on_seg(far, x, y) - far;
            let u = v3(to.x, to.y, 0.0).try_normalized().unwrap_or(Vec3::X);
            anchored.iter().filter_map(|&(x, y)| ray_seg(far, -u, x, y)).fold(None, |b: Option<f64>, t| Some(b.map_or(t, |b| b.min(t))))
        } else {
            None
        };
        // Else the way a slicer finds to lay its lines from wall to wall: one direction for the
        // whole face, every line of it ending on a wall both ways (walls not quite facing each
        // other, or not square to the middle).
        // (Where the way straight across is only too long, a direction counts if it is short enough:
        // most fall out at the middle.)
        let enough = if other.is_some_and(|t| t <= 4.0 * r + 1.0) { s.max_bridge } else { f64::INFINITY };
        let across = if other.is_none_or(|t| t > 4.0 * r + 1.0 || r + t > s.max_bridge) && r > two_lines {
            let mid = far;
            let far: Vec<Vec3> = std::iter::once(mid).chain(samples.iter().copied().filter(|&pt| near(pt) > two_lines)).collect();
            let reach = |pt: Vec3, u: Vec3| {
                let hit = |segs: &[(Vec3, Vec3)]| segs.iter().filter_map(|&(x, y)| ray_seg(pt, u, x, y)).fold(f64::INFINITY, f64::min);
                let wall = hit(&anchored);
                (wall.is_finite() && wall <= hit(&free) + 1e-6).then_some(wall)
            };
            (0..36)
                .filter_map(|k| {
                    let (s, c) = (k as f64 * 5.0).to_radians().dsin_cos();
                    let u = v3(c, s, 0.0);
                    // (Past the ends of the walls by a line or a few, as at the round side of a disc or
                    // where a bore cuts the end off: the lines beside it carry it.)
                    let line = |pt: Vec3| Some(reach(pt, u)? + reach(pt, -u)?).filter(|w| *w <= enough);
                    let by = v3(-s, c, 0.0);
                    far.iter().map(|&pt| line(pt).or_else(|| [two_lines, -two_lines, few_lines, -few_lines].iter().find_map(|k| line(pt + by * *k)))).try_fold(0.0f64, |m, x| Some(m.max(x?)))
                })
                .reduce(f64::min)
        } else {
            None
        };
        // (The shorter of the two: a slicer turns its lines the way that is.)
        match other.filter(|t| *t <= 4.0 * r + 1.0).map(|t| r + t).into_iter().chain(across).reduce(f64::min) {
            Some(span) => {
                let over = span > s.max_bridge;
                // (The same samples where the part is modelled.)
                let widest = sample_points(&region, &m.triangles, &m.positions, &area).get(spot).copied();
                // (6.04 mm is not "6 mm, more than 6".)
                let shown = if over && r1(span) <= s.max_bridge { (span * 100.0).ceil() / 100.0 } else { r1(span) };
                let b = Issue { face, kind: Kind::Bridge { span: shown }, area: if over { ar } else { 0.0 }, lo: blo, hi: bhi, height, wall: None, widest };
                if over {
                    a.support += ar;
                    a.issues.push(b);
                } else {
                    a.bridges.push(b);
                }
            }
            _ => {
                if r > few_lines {
                    a.support += ar;
                    let wall = walls.iter().filter(|w| !w.0.is_empty()).max_by(|x, y| x.1.total_cmp(y.1).then_with(|| y.0.cmp(x.0))).map(|w| w.0.to_string());
                    a.issues.push(Issue { face, kind: Kind::Ledge { reach: r1(r) }, area: ar, lo: blo, hi: bhi, height, wall, widest: None });
                }
            }
        }
    }
    // Sloped and curved overhangs, by face.
    let up = rot.up();
    let mut by_face: HashMap<u32, Vec<usize>> = HashMap::new();
    for i in 0..n_tri {
        if kind[i] == 2 {
            by_face.entry(m.tri_face[i].0).or_default().push(i);
        }
    }
    let mut faces: Vec<(u32, Vec<usize>)> = by_face.into_iter().collect();
    faces.sort_by_key(|f| f.0);
    // Sticking out no more than a line or two from a wall all along it (raised lettering).
    let is_narrow = |tris: &[usize]| {
        let walls: Vec<(Vec3, Vec3)> = tris
            .iter()
            .flat_map(|&i| (0..3).map(move |e| (i, e)))
            .filter_map(|(i, e)| {
                let (a, b, j) = (q[m.triangles[i][e] as usize], q[m.triangles[i][(e + 1) % 3] as usize], p.across[i][e]);
                if j == NONE || kind[j as usize] == 2 && m.tri_face[j as usize] == m.tri_face[i] {
                    return None;
                }
                // (The steeper half of a small round in a corner is what its other half grows from.)
                let own = m.tri_face[j as usize] == m.tri_face[i];
                // Beside a face lying on the bed (a peg's flat): the bed is the wall.
                if m.triangles[j as usize].iter().all(|&v| q[v as usize].z < bed + 1e-3) {
                    return Some((a, b));
                }
                if normal[j as usize].z.abs() > if own { 0.75 } else { 0.5 } {
                    return None;
                }
                // The wall runs on down from the edge, across it (not up, as a fin's own sides do).
                let along = (b - a).try_normalized()?;
                let c = m.triangles[j as usize].iter().fold(Vec3::ZERO, |s, &v| s + q[v as usize]) / 3.0 - a;
                ((c - along * c.dot(along)).z < 0.0).then_some((a, b))
            })
            .collect();
        // (Points across each facet too: the corners of a long one may all be at walls far apart.)
        let near = |x: Vec3| walls.iter().any(|&(a, b)| seg_dist(x, a, b) <= few_lines);
        !walls.is_empty()
            && tris.iter().flat_map(|&i| m.triangles[i]).all(|v| near(q[v as usize]))
            && sample_points(tris, &m.triangles, &q, &area).into_iter().all(near)
    };
    let narrow: Vec<bool> = faces.iter().map(|(_, tris)| is_narrow(tris)).collect();
    let narrow_faces: std::collections::HashSet<u32> = faces.iter().zip(&narrow).filter(|(_, n)| **n).map(|((f, _), _)| *f).collect();
    // A round core between two walls (a spool on its edge): each line under it, along its axis, ends
    // on a wall both ways, so it bridges like a flat one. The longest such line; none where one ends
    // in the air.
    let tree: std::cell::OnceCell<crate::checks::Bvh> = std::cell::OnceCell::new();
    let bridged = |axis: Vec3, tris: &[usize]| -> Option<f64> {
        let tree = tree.get_or_init(|| crate::checks::Bvh::new(m.clone()));
        let down = inv.apply(v3(0.0, 0.0, -0.02));
        let far = s.max_bridge;
        tris.iter().try_fold(0.0f64, |most, &i| {
            let c = m.triangles[i].iter().fold(Vec3::ZERO, |x, &v| x + m.positions[v as usize]) / 3.0 + down;
            let to = |u: Vec3| {
                let (t, j) = tree.first_hit_segment(c, c + u * far, u, far, 1e-4, |_| true)?;
                (normal[j].z.abs() < 0.5 || narrow_faces.contains(&m.tri_face[j].0)).then_some(t)
            };
            Some(most.max(to(axis)? + to(-axis)?)).filter(|t| *t <= far)
        })
    };
    for ((f, tris), narrow) in faces.into_iter().zip(narrow) {
        let ar: f64 = tris.iter().map(|&i| area[i]).sum();
        if ar < 0.5 {
            continue;
        }
        if narrow {
            continue;
        }
        let (blo, bhi) = model_box(&tris);
        let height = tris.iter().flat_map(|&i| m.triangles[i]).map(|v| q[v as usize].z).fold(f64::MAX, f64::min) - bed;
        let face = p.names.get(f as usize).cloned().unwrap_or_default();
        // A round hole lying level: small ones bridge their top arc.
        if let Some(Some((o, axis, r))) = p.round.get(f as usize)
            && axis.dot(up).abs() < 0.1
        {
            let i = tris[0];
            let c = m.triangles[i].iter().map(|&v| m.positions[v as usize]).fold(Vec3::ZERO, |s, x| s + x) / 3.0;
            let radial = (c - *o) - *axis * axis.dot(c - *o);
            let n_model = rot.inverse().apply(normal[i]);
            let concave = n_model.dot(radial) < 0.0;
            if concave {
                if 2.0 * r <= s.max_hole + 1e-9 {
                    continue;
                }
                a.support += ar;
                a.issues.push(Issue { face, kind: Kind::Hole { d: r1(2.0 * r) }, area: ar, lo: blo, hi: bhi, height, wall: None, widest: None });
                continue;
            }
            if let Some(span) = bridged(axis.normalized(), &tris) {
                a.bridges.push(Issue { face, kind: Kind::Bridge { span: r1(span) }, area: 0.0, lo: blo, hi: bhi, height, wall: None, widest: None });
                continue;
            }
        }
        let deg = tris.iter().map(|&i| (-normal[i].z).clamp(-1.0, 1.0).dasin().to_degrees()).fold(0.0, f64::max);
        // A few degrees past 45 prints, and so does a slope a few lines wide in all (a round at
        // the foot of a wall, a thread's flank).
        let (z0, z1) = tris.iter().flat_map(|&i| m.triangles[i]).map(|v| q[v as usize].z).fold((f64::MAX, f64::MIN), |a, z| (a.0.min(z), a.1.max(z)));
        if deg <= OVERHANG_DEG + 5.0 || (z1 - z0) * deg.min(89.9).to_radians().dtan() <= few_lines {
            continue;
        }
        // A thread's flank climbs round an upright core: each turn stands on it, a strip `width` wide
        // (its area over its length, half its outline), and prints so far out.
        if face.contains(".flank(") {
            let edge: f64 = tris.iter().flat_map(|&i| (0..3).map(move |e| (i, e))).filter(|&(i, e)| p.across[i][e] == NONE || m.tri_face[p.across[i][e] as usize].0 != f).map(|(i, e)| q[m.triangles[i][e] as usize].distance(q[m.triangles[i][(e + 1) % 3] as usize])).sum();
            let width = 2.0 * ar / edge.max(1e-9);
            if width <= THREAD_FLANK && deg <= 65.0 {
                continue;
            }
        }
        // The sloping roof of a slot a few mm wide: every line of it runs from one wall to the other.
        let n = normal[tris[0]];
        if let Some(level) = n.cross(Vec3::Z).try_normalized()
            && tris.iter().all(|&i| normal[i].dot(n) > 0.9999)
            && bridged(inv.apply(level), &tris).is_some_and(|w| w <= CLOSE)
        {
            continue;
        }
        // The top of a small arch, coming down on both sides (the round of a hoop's peak): it closes
        // over as the top of a level hole of that size does.
        // (As wide as it is in the widest direction it comes down in.)
        let arch = (0..8).map(|k| (k as f64 * std::f64::consts::PI / 8.0).dsin_cos()).filter_map(|(sin, cos)| {
            let at = |v: Vec3| (v.x * cos + v.y * sin, v.z);
            let all: Vec<(f64, f64)> = tris.iter().flat_map(|&i| m.triangles[i]).map(|v| at(q[v as usize])).collect();
            let (lo, hi) = all.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
            let w = hi - lo;
            let top = |from: f64, to: f64| all.iter().filter(|p| p.0 >= lo + from * w - 1e-9 && p.0 <= lo + to * w + 1e-9).map(|p| p.1).fold(f64::MIN, f64::max);
            (top(0.0, 0.05).max(top(0.95, 1.0)) < top(0.3, 0.7) - 0.1 * w).then_some(w)
        });
        if arch.max_by(f64::total_cmp).is_some_and(|w| w <= std::f64::consts::FRAC_1_SQRT_2 * s.max_hole) {
            continue;
        }
        // (Slivers along the seam of a curved wall, a speck in all: nothing to put a support under.)
        if ar < 2.0 {
            continue;
        }
        a.support += ar;
        a.issues.push(Issue { face, kind: Kind::Overhang { deg: deg.round() }, area: ar, lo: blo, hi: bhi, height, wall: None, widest: None });
    }
    // Lowest points of curved undersides that start in air (the bottom of a ball held up).
    for v in 0..q.len() {
        if on_region[v] || q[v].z < first_layer || p.nbrs[v].is_empty() {
            continue;
        }
        if !p.nbrs[v].iter().all(|&w| q[w as usize].z > q[v].z + 1e-6) {
            continue;
        }
        // Facing down there (a dimple's floor faces up).
        let tris: Vec<usize> = p.vtris[v].iter().map(|&i| i as usize).collect();
        let nz: f64 = tris.iter().map(|&i| normal[i].z * area[i]).sum();
        if nz >= 0.0 {
            continue;
        }
        // Beside a wall that goes on down (the foot of a raised letter): it grows from the wall.
        let beside = |w: usize| {
            let d = q[w] - q[v];
            d.x.dhypot(d.y) <= two_lines && d.z.abs() <= first_layer - bed && p.nbrs[w].iter().any(|&u| q[u as usize].z < q[v].z - (first_layer - bed))
        };
        if (0..q.len()).any(beside) {
            continue;
        }
        let i = *tris.iter().max_by(|x, y| area[**x].total_cmp(&area[**y])).unwrap();
        let x = m.positions[v];
        a.islands += 1;
        a.issues.push(Issue { face: p.name(i).to_string(), kind: Kind::Island, area: 1.0, lo: x, hi: x, height: q[v].z - bed, wall: None, widest: None });
        a.support += 1.0;
    }
    // One finding per face and kind: the pieces of one face (both sides of a T) together.
    let mut merged: Vec<Issue> = Vec::new();
    for i in std::mem::take(&mut a.issues) {
        let same = |x: &Issue| x.face == i.face && std::mem::discriminant(&x.kind) == std::mem::discriminant(&i.kind) && !matches!(i.kind, Kind::Island);
        match merged.iter_mut().find(|x| same(x)) {
            Some(x) => {
                x.area += i.area;
                x.lo = v3(x.lo.x.min(i.lo.x), x.lo.y.min(i.lo.y), x.lo.z.min(i.lo.z));
                x.hi = v3(x.hi.x.max(i.hi.x), x.hi.y.max(i.hi.y), x.hi.z.max(i.hi.z));
                x.height = x.height.min(i.height);
                x.kind = match (&x.kind, &i.kind) {
                    (Kind::Overhang { deg: a }, Kind::Overhang { deg: b }) => Kind::Overhang { deg: a.max(*b) },
                    (Kind::Ledge { reach: a }, Kind::Ledge { reach: b }) => Kind::Ledge { reach: a.max(*b) },
                    (Kind::Bridge { span: a }, Kind::Bridge { span: b }) => Kind::Bridge { span: a.max(*b) },
                    (k, _) => k.clone(),
                };
            }
            None => merged.push(i),
        }
    }
    a.issues = merged;
    a.issues.sort_by(|x, y| y.area.total_cmp(&x.area).then_with(|| x.face.cmp(&y.face)));
    a
}

/// The area seen from above of the part of triangle `t` below height `h`.
fn below_area(t: [Vec3; 3], h: f64) -> f64 {
    let mut poly: Vec<Vec3> = Vec::with_capacity(4);
    for k in 0..3 {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        if a.z <= h {
            poly.push(a);
        }
        if (a.z <= h) != (b.z <= h) {
            let u = (h - a.z) / (b.z - a.z);
            poly.push(a + (b - a) * u);
        }
    }
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let twice: f64 = (0..n).map(|k| poly[k].x * poly[(k + 1) % n].y - poly[(k + 1) % n].x * poly[k].y).sum();
    twice.abs() / 2.0
}

/// Points over a region (its vertices, edge middles and an even scatter inside each triangle),
/// at most a few hundred.
fn sample_points(region: &[usize], tris: &[[u32; 3]], q: &[Vec3], area: &[f64]) -> Vec<Vec3> {
    let total: f64 = region.iter().map(|&i| area[i]).sum();
    let step = (total / 300.0).sqrt().max(0.25);
    let mut out = Vec::new();
    for &i in region {
        let [x, y, z] = tris[i].map(|v| q[v as usize]);
        out.extend([x, y, z, (x + y) / 2.0, (y + z) / 2.0, (z + x) / 2.0, (x + y + z) / 3.0]);
        let n = ((area[i].sqrt() / step).ceil() as usize).clamp(1, 24);
        for a in 0..=n {
            for b in 0..=(n - a) {
                let (u, w) = (a as f64 / n as f64, b as f64 / n as f64);
                out.push(x + (y - x) * u + (z - x) * w);
            }
        }
        if out.len() > 1500 {
            break;
        }
    }
    out
}

fn closest_on_seg(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let (p2, a2, b2) = (v3(p.x, p.y, 0.0), v3(a.x, a.y, 0.0), v3(b.x, b.y, 0.0));
    let d = b2 - a2;
    let l = d.length_sq();
    let t = if l < 1e-18 { 0.0 } else { ((p2 - a2).dot(d) / l).clamp(0.0, 1.0) };
    let c = a2 + d * t;
    v3(c.x, c.y, p.z)
}

fn seg_dist(p: Vec3, a: Vec3, b: Vec3) -> f64 {
    let c = closest_on_seg(p, a, b);
    ((c.x - p.x).powi(2) + (c.y - p.y).powi(2)).sqrt()
}

/// Where a ray from `o` along `d` (in xy) crosses the segment a-b, if it does.
fn ray_seg(o: Vec3, d: Vec3, a: Vec3, b: Vec3) -> Option<f64> {
    let e = v3(b.x - a.x, b.y - a.y, 0.0);
    let den = d.x * e.y - d.y * e.x;
    if den.abs() < 1e-12 {
        return None;
    }
    let w = v3(a.x - o.x, a.y - o.y, 0.0);
    let t = (w.x * e.y - w.y * e.x) / den;
    let u = (w.x * d.y - w.y * d.x) / den;
    (t > 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&u)).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_of_a_triangle_below_a_height() {
        // A right triangle 2 x 2 rising from z 0 at x 0 to z 1 at x 2: below z 0.5 is the
        // strip x < 1, a trapezoid of area 2 - 0.5 = 1.5.
        let t = [v3(0.0, 0.0, 0.0), v3(2.0, 0.0, 1.0), v3(0.0, 2.0, 0.0)];
        assert!((below_area(t, 0.5) - 1.5).abs() < 1e-12);
        assert!((below_area(t, 2.0) - 2.0).abs() < 1e-12);
        assert_eq!(below_area(t, -1.0), 0.0);
    }
}
