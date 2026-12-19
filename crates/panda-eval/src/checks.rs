//! Checks that run on every build, and the measures `check` lines compare.
//!
//! - Walls too thin to print (W0530): opposite, nearly parallel faces closer than two lines
//!   of a 0.4 mm nozzle. Wedge tips, thread ridges and gear teeth are not walls (their faces
//!   are not parallel) and are left alone; overhangs and supports are the slicer's business.
//! - Threads on two parts that share an axis but will not screw together (W0531, W0532).
//! - Measures for `check`: `min_wall(part)`, `volume(part)` or `volume(part.feature)`,
//!   `width/depth/height(part)` and `gap(a, b)`, so a design's requirements are re-tested on
//!   every build (`check volume(mug.cavity) >= 350 ml`).

use crate::{Ev, PartModel};
use panda_geom::{Frame, Vec3, v3};
use panda_kernel::{Body, FaceId, Mesh, MeshParams};
use panda_lang::ast::{Arg, Expr, ExprKind, File, Item};
use panda_lang::diag::{Diag, Span};
use panda_lang::units::{Dim, trim};

/// Thinner than this does not print as a wall: two lines of a 0.4 mm nozzle.
pub(crate) const MIN_WALL: f64 = 0.8;
/// A thin patch smaller than this (mm²) is a detail, not a wall.
const MIN_AREA: f64 = 0.5;
/// Opposite faces count as a wall when their normals are within about 25 degrees of facing.
const FACING: f64 = -0.9;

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
}

impl ThreadRec {
    pub fn new(feature: &str, size: &str, d: f64, pitch: f64, real: bool, internal: bool, frame: &Frame, len: f64) -> ThreadRec {
        // An added thread stands out of its face; a cut one goes in.
        let dir = if internal { -frame.z } else { frame.z };
        ThreadRec { feature: feature.to_string(), size: size.to_string(), d, pitch, real, internal, origin: frame.origin, dir, len }
    }
}

// ---------------------------------------------------------------------------------------
// Rays against a mesh

/// Triangles of a mesh in a bounding-volume tree, for rays.
pub(crate) struct Bvh {
    pub m: Mesh,
    nodes: Vec<Node>,
    order: Vec<u32>,
}

struct Node {
    lo: Vec3,
    hi: Vec3,
    /// A leaf holds `n` triangles from `order[a..]`; an inner node (n = 0) has children `a`, `b`.
    a: u32,
    b: u32,
    n: u32,
}

impl Bvh {
    pub(crate) fn new(m: Mesh) -> Bvh {
        let mut order: Vec<u32> = (0..m.triangles.len() as u32).collect();
        let cent: Vec<Vec3> = m.triangles.iter().map(|t| (m.positions[t[0] as usize] + m.positions[t[1] as usize] + m.positions[t[2] as usize]) / 3.0).collect();
        let mut nodes = Vec::new();
        if !order.is_empty() {
            let n = order.len();
            Self::build(&m, &cent, &mut order, 0, n, &mut nodes);
        }
        Bvh { m, nodes, order }
    }

    fn build(m: &Mesh, cent: &[Vec3], order: &mut [u32], start: usize, end: usize, nodes: &mut Vec<Node>) -> u32 {
        let (mut lo, mut hi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        for &t in &order[start..end] {
            for &i in &m.triangles[t as usize] {
                let p = m.positions[i as usize];
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        let id = nodes.len() as u32;
        nodes.push(Node { lo, hi, a: start as u32, b: 0, n: (end - start) as u32 });
        if end - start <= 4 {
            return id;
        }
        let ext = hi - lo;
        let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
        let mid = (start + end) / 2;
        order[start..end].select_nth_unstable_by(mid - start, |&p, &q| cent[p as usize][axis].total_cmp(&cent[q as usize][axis]));
        let a = Self::build(m, cent, order, start, mid, nodes);
        let b = Self::build(m, cent, order, mid, end, nodes);
        nodes[id as usize] = Node { lo, hi, a, b, n: 0 };
        id
    }

    /// The nearest triangle the ray o + t d (t > tmin) crosses: (t, triangle).
    pub(crate) fn first_hit(&self, o: Vec3, d: Vec3, tmin: f64) -> Option<(f64, usize)> {
        let mut best: Option<(f64, usize)> = None;
        if self.nodes.is_empty() {
            return None;
        }
        let inv = v3(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut stack = vec![0u32];
        while let Some(k) = stack.pop() {
            let nd = &self.nodes[k as usize];
            let limit = best.map_or(f64::INFINITY, |b| b.0);
            if !slab(o, inv, nd.lo, nd.hi, limit) {
                continue;
            }
            if nd.n == 0 {
                stack.push(nd.a);
                stack.push(nd.b);
                continue;
            }
            for &t in &self.order[nd.a as usize..(nd.a + nd.n) as usize] {
                let tri = self.m.triangles[t as usize].map(|i| self.m.positions[i as usize]);
                if let Some(s) = ray_triangle(o, d, tri)
                    && s > tmin
                    && best.is_none_or(|b| s < b.0)
                {
                    best = Some((s, t as usize));
                }
            }
        }
        best
    }
}

impl Bvh {
    /// How many triangles the ray o + t d (t > tmin) crosses.
    fn count_hits(&self, o: Vec3, d: Vec3, tmin: f64) -> usize {
        if self.nodes.is_empty() {
            return 0;
        }
        let inv = v3(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut n = 0;
        let mut stack = vec![0u32];
        while let Some(k) = stack.pop() {
            let nd = &self.nodes[k as usize];
            if !slab(o, inv, nd.lo, nd.hi, f64::INFINITY) {
                continue;
            }
            if nd.n == 0 {
                stack.push(nd.a);
                stack.push(nd.b);
                continue;
            }
            for &t in &self.order[nd.a as usize..(nd.a + nd.n) as usize] {
                let tri = self.m.triangles[t as usize].map(|i| self.m.positions[i as usize]);
                if ray_triangle(o, d, tri).is_some_and(|s| s > tmin) {
                    n += 1;
                }
            }
        }
        n
    }
}

/// Whether two bodies may share space: some edge of one mesh crosses a triangle of the
/// other, or one lies inside the other. False means they are apart (or only touch), so the
/// exact intersection need not be computed: that boolean is slow for parts that nest closely
/// without touching (a lid's thread round a jar's).
pub(crate) fn meshes_may_overlap(ta: &Bvh, tb: &Bvh) -> bool {
    let (a, b) = (&ta.m, &tb.m);
    let crosses = |m: &Mesh, other: &Bvh| {
        m.triangles.iter().any(|t| {
            (0..3).any(|k| {
                let (p, q) = (m.positions[t[k] as usize], m.positions[t[(k + 1) % 3] as usize]);
                // Each edge is shared by two triangles: test it once.
                t[k] < t[(k + 1) % 3] && other.first_hit(p, q - p, 1e-9).is_some_and(|(s, _)| s < 1.0 - 1e-9)
            })
        })
    };
    // A point just inside one, tested against the other by ray parity (an odd direction, so
    // the ray does not run along edges).
    let inside = |m: &Mesh, other: &Bvh| {
        let Some(t) = m.triangles.first() else { return false };
        let [p, q, r] = t.map(|i| m.positions[i as usize]);
        let Some(n) = (q - p).cross(r - p).try_normalized() else { return false };
        let o = (p + q + r) / 3.0 - n * 1e-3;
        other.count_hits(o, v3(0.5773, 0.5774, 0.5775), 0.0) % 2 == 1
    };
    crosses(a, &tb) || crosses(b, &ta) || inside(a, &tb) || inside(b, &ta)
}

fn slab(o: Vec3, inv: Vec3, lo: Vec3, hi: Vec3, limit: f64) -> bool {
    let (mut t0, mut t1) = (0.0f64, limit);
    for k in 0..3 {
        let (a, b) = ((lo[k] - 1e-9 - o[k]) * inv[k], (hi[k] + 1e-9 - o[k]) * inv[k]);
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        if a.is_nan() || b.is_nan() {
            continue;
        }
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return false;
        }
    }
    true
}

fn ray_triangle(o: Vec3, d: Vec3, [a, b, c]: [Vec3; 3]) -> Option<f64> {
    let (e1, e2) = (b - a, c - a);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    Some(e2.dot(q) * inv)
}

// ---------------------------------------------------------------------------------------
// Wall thickness

/// Thin walls of one body: per pair of faces, the thinnest spot, where, and how much area.
#[derive(Clone, Debug)]
pub(crate) struct Wall {
    pub thick: f64,
    pub at: Vec3,
    pub faces: (FaceId, FaceId),
    pub area: f64,
}

/// Walls between opposite faces of `b` (thickness measured straight in from each face),
/// grouped by face pair: the thinnest spot of each pair and the area thinner than `under`.
/// Faces of `skip` features (threads) are left out.
pub(crate) fn walls(b: &Body, skip: &[String], under: f64) -> Vec<Wall> {
    let bvh = Bvh::new(panda_kernel::tessellate(b, &MeshParams { chord_tol: 0.02, max_angle: 0.25 }));
    let m = &bvh.m;
    let skipped = |f: FaceId| skip.iter().any(|s| *s == b.faces[f.ix()].tag.feature);
    let mut groups: Vec<Wall> = Vec::new();
    for (i, t) in m.triangles.iter().enumerate() {
        let f = m.tri_face[i];
        if skipped(f) {
            continue;
        }
        let [p, q, r] = t.map(|k| m.positions[k as usize]);
        let n = (q - p).cross(r - p);
        let area2 = n.length();
        if area2 < 1e-12 {
            continue;
        }
        let n = n / area2;
        let g = (p + q + r) / 3.0;
        let Some((s, j)) = bvh.first_hit(g, -n, 1e-4) else { continue };
        let [a2, b2, c2] = m.triangles[j].map(|k| m.positions[k as usize]);
        let Some(nj) = (b2 - a2).cross(c2 - a2).try_normalized() else { continue };
        let fj = m.tri_face[j];
        if nj.dot(n) > FACING || skipped(fj) || s >= under {
            continue;
        }
        let key = if f.0 <= fj.0 { (f, fj) } else { (fj, f) };
        let at = g - n * (s / 2.0);
        match groups.iter_mut().find(|w| w.faces == key) {
            Some(w) => {
                w.area += area2 / 2.0;
                if s < w.thick {
                    w.thick = s;
                    w.at = at;
                }
            }
            None => groups.push(Wall { thick: s, at, faces: key, area: area2 / 2.0 }),
        }
    }
    groups.retain(|w| w.area >= MIN_AREA);
    // The mesh cuts corners on curved faces: measure the thinnest spot on the exact surfaces.
    for w in &mut groups {
        let (sa, sb) = (b.surface_of(w.faces.0), b.surface_of(w.faces.1));
        let near = |s: &panda_geom::Surface, p: Vec3| {
            let uv = s.project(p);
            s.eval(uv.x, uv.y)
        };
        let mut p = w.at;
        let mut d = f64::INFINITY;
        for _ in 0..4 {
            let (qa, qb) = (near(sa, p), near(sb, p));
            d = qa.distance(qb);
            p = (qa + qb) / 2.0;
        }
        if (d - w.thick).abs() < 0.1 * w.thick.max(0.5) {
            w.thick = d;
            w.at = p;
        }
    }
    groups.sort_by(|a, b| a.thick.total_cmp(&b.thick));
    groups
}

fn thread_features(pm: &PartModel) -> Vec<String> {
    pm.threads.iter().map(|t| t.feature.clone()).collect()
}

fn part_spans(file: &File) -> Vec<(String, Span)> {
    file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some((p.name.name.clone(), p.name.span)) } else { None }).collect()
}

fn pt(p: Vec3) -> String {
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    format!("({}, {}, {})", r(p.x), r(p.y), r(p.z))
}

/// W0530 for every printed part: walls thinner than two nozzle lines.
pub(crate) fn thin_walls(ev: &mut Ev, file: &File) {
    let spans = part_spans(file);
    let mut out = Vec::new();
    for pm in ev.parts.iter().filter(|p| !p.reference) {
        let Some(b) = &pm.body else { continue };
        let Some(&(_, span)) = spans.iter().find(|(n, _)| *n == pm.name) else { continue };
        let ws = walls(b, &thread_features(pm), MIN_WALL);
        for w in ws.iter().take(3) {
            let (fa, fb) = (&b.faces[w.faces.0.ix()].tag, &b.faces[w.faces.1.ix()].tag);
            let between = if fa == fb { format!("across `{fa}`") } else { format!("between `{fa}` and `{fb}`") };
            out.push(
                Diag::warning(
                    "W0530",
                    format!(
                        "`{}` has a wall {} mm thick {between} near {} ({} mm² of it under {} mm): thinner than two lines of a 0.4 mm nozzle, it prints weak, with gaps, or not at all",
                        pm.name,
                        trim((w.thick * 100.0).round() / 100.0),
                        pt(w.at),
                        trim(w.area.round().max(1.0)),
                        trim(MIN_WALL)
                    ),
                    span,
                )
                .fix("make it 1.2 mm or more (three lines), or solid if it need not be a wall"),
            );
        }
    }
    ev.diags.extend(out);
}

// ---------------------------------------------------------------------------------------
// Threads

/// W0531 / W0532: threads on two parts that share an axis and overlap along it (a lid on a
/// jar, a printed nut on a printed bolt) but will not screw together.
pub(crate) fn thread_pairs(ev: &mut Ev, file: &File) -> Vec<String> {
    let spans = part_spans(file);
    let mut notes = Vec::new();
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
            let printed = !pe.reference && !pint.reference;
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
                notes.push(format!("threads `{ne}` and `{ni}` are both cosmetic: they screw together only after the hole is tapped and the rod cut with a die"));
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
                notes.push(format!("threads `{ne}` and `{ni}` screw together: {} mm clearance on the diameter", trim(c)));
            }
        }
    }
    ev.diags.extend(out);
    notes
}

/// Whether parts `i` and `j` are joined by threads on a common axis (they come apart by
/// unscrewing, not in a straight line).
pub(crate) fn screwed(ev: &Ev, i: usize, j: usize) -> bool {
    ev.parts[i].threads.iter().any(|a| {
        ev.parts[j].threads.iter().any(|b| {
            let off = b.origin - a.origin;
            a.internal != b.internal && a.dir.dot(b.dir).abs() > 0.999 && (off - a.dir * off.dot(a.dir)).length() < 0.5
        })
    })
}

// ---------------------------------------------------------------------------------------
// Measures for `check`

pub(crate) const MEASURES: &[&str] = &["min_wall", "volume", "width", "depth", "height", "gap"];

impl Ev {
    fn measure_target(&self, e: &Expr) -> Result<(&PartModel, Option<String>), String> {
        let (part, feat) = match &e.kind {
            ExprKind::Name(n) => (n.clone(), None),
            ExprKind::Field { base, field } => match &base.kind {
                ExprKind::Name(n) => (n.clone(), Some(field.name.clone())),
                _ => return Err("give a part, or part.feature".into()),
            },
            _ => return Err("give a part, or part.feature".into()),
        };
        let pm = self.part_index.get(&part).and_then(|&i| self.parts.get(i)).ok_or_else(|| format!("no part `{part}` (write the check below the parts)"))?;
        Ok((pm, feat))
    }

    /// The value of a measure call, with its unit and how to show it.
    pub(crate) fn measure(&self, name: &str, args: &[Arg]) -> Result<(f64, Dim), String> {
        let pos: Vec<&Expr> = args.iter().filter(|a| a.name.is_none()).map(|a| &a.value).collect();
        let first = pos.first().ok_or_else(|| format!("`{name}` needs a part"))?;
        let (pm, feat) = self.measure_target(first)?;
        let body = || pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name));
        let bounds = || body().and_then(|b| b.bounds().ok_or_else(|| format!("`{}` is empty", pm.name)));
        match name {
            "volume" => match feat {
                None => Ok((panda_kernel::mass_props(body()?).volume, Dim::VOLUME)),
                Some(f) => {
                    let i = pm.features.iter().position(|r| r.name == f).ok_or_else(|| format!("`{}` has no feature `{f}`", pm.name))?;
                    let after = pm.features[i].volume.ok_or_else(|| format!("`{}.{f}` did not build", pm.name))?;
                    let before = pm.features[..i].iter().rev().find_map(|r| r.volume).unwrap_or(0.0);
                    Ok(((after - before).abs(), Dim::VOLUME))
                }
            },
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
            "min_wall" => {
                let ws = walls(body()?, &thread_features(pm), f64::INFINITY);
                ws.first().map(|w| (w.thick, Dim::LENGTH)).ok_or_else(|| format!("`{}` has no walls between opposite faces", pm.name))
            }
            "gap" => {
                let second = pos.get(1).ok_or("`gap` needs two parts: gap(lid, box)")?;
                let (pb, _) = self.measure_target(second)?;
                let (a, b) = (body()?, pb.body.as_ref().ok_or_else(|| format!("`{}` did not build", pb.name))?);
                let params = MeshParams { chord_tol: 0.02, max_angle: 0.25 };
                let (ma, mb) = (panda_kernel::tessellate(a, &params), panda_kernel::tessellate(b, &params));
                let reach = match (crate::mesh_box(&ma), crate::mesh_box(&mb)) {
                    (Some(x), Some(y)) => (x.1.max(y.1) - x.0.min(y.0)).length(),
                    _ => return Err("an empty part".into()),
                };
                let mut touch = Vec::new();
                let (d1, _) = crate::nearest(&ma, &mb, reach, &mut touch);
                let (d2, _) = crate::nearest(&mb, &ma, reach, &mut touch);
                Ok((d1.min(d2), Dim::LENGTH))
            }
            _ => Err(format!("unknown measure `{name}`")),
        }
    }
}
