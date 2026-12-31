//! Where a part has material that carries next to nothing, and round holes that take it out.
//!
//! ```text
//! let r: Lightened = lighten(&cases, &allowed, &LightenOptions::default())?;
//! r.kept                 // how much of it is needed (0.7: 30% can go)
//! r.density              // per element: 1 needed, 0 not
//! holes(&r, &problem, …) // round holes where it is not
//! ```
//!
//! Topology optimisation (SIMP): each element's stiffness goes by the cube of how much of it is
//! there, and each step takes a little more away where that costs the least stiffness, over all the
//! load cases together, until one of them is stressed or bends as much more than the whole part as
//! is allowed. What is held, pushed or named to be kept stays. Along an axis, all of what is in
//! line with it goes or stays, so that what goes can be cut straight through.

use ploceus_geom::math::Math;
use crate::fea::{self, FeaError, FeaProblem, Load, Model, SupportKind, tet10_strain_energy};
use crate::multigrid::{Elements, System};
use crate::sparse::CgOptions;
use crate::tetmesh::{P3, SizeGrid, closest_on_tri, norm};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct LightenOptions {
    pub budget: Duration,
    /// Take away only what can be cut straight through this way (a unit vector).
    pub along: Option<P3>,
    /// How much stays round what is held and pushed, mm.
    pub keep: f64,
    /// Never less than this of it.
    pub least: f64,
    pub size: Option<f64>,
    pub tets: usize,
}

impl Default for LightenOptions {
    fn default() -> Self {
        LightenOptions { budget: Duration::from_secs(86_400), along: None, keep: 3.0, least: 0.15, size: None, tets: 5000 }
    }
}

/// How much more than the whole part a load case may stress it and bend it (1.5: half as much
/// again; infinity: as much as it likes).
#[derive(Clone, Copy, Debug)]
pub struct Allowed {
    pub stress: f64,
    pub bend: f64,
}

/// One step on the way.
#[derive(Clone, Copy, Debug)]
pub struct Taken {
    pub kept: f64,
    /// The worst case's stress and bend, of the whole part's.
    pub stress: f64,
    pub bend: f64,
}

#[derive(Clone, Debug)]
pub struct Lightened {
    pub mesh: fea::QuadMesh,
    /// How much of the part's volume is needed.
    pub kept: f64,
    pub density: Vec<f64>,
    /// The same per node.
    pub at_nodes: Vec<f64>,
    /// What had to stay whatever it carries.
    pub fixed: Vec<bool>,
    pub steps: Vec<Taken>,
    /// Which case stops more from going, and whether by its stress (else its bend).
    pub stopped_by: Option<(usize, bool)>,
    pub size: f64,
    pub time: Duration,
}

/// Cubed: half an element is an eighth as stiff, so none stays half there.
const POWER: i32 = 3;
const LEAST: f64 = 1e-3;

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How far apart, seen along `along`.
fn apart(d: P3, along: Option<P3>) -> f64 {
    match along {
        None => norm(d),
        Some(a) => {
            let t = dot(d, a);
            norm([d[0] - t * a[0], d[1] - t * a[1], d[2] - t * a[2]])
        }
    }
}

/// The triangles of a case that are held or pushed.
fn needed(p: &FeaProblem) -> Vec<u32> {
    let mut out: Vec<u32> = p.supports.iter().flat_map(|s| s.triangles.iter().copied()).collect();
    for l in &p.loads {
        match l {
            Load::Force { triangles, .. } | Load::Pressure { triangles, .. } | Load::Torque { triangles, .. } => out.extend(triangles),
            Load::Point { point, .. } => {
                let near = |t: &[u32; 3]| norm(sub(*point, closest_on_tri(*point, p.vertices[t[0] as usize], p.vertices[t[1] as usize], p.vertices[t[2] as usize])));
                out.extend((0..p.triangles.len()).min_by(|&a, &b| near(&p.triangles[a]).total_cmp(&near(&p.triangles[b]))).map(|t| t as u32));
            }
            Load::Gravity { .. } | Load::Warmth(_) | Load::Pull(_) => {}
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether each point has to stay, by how near it is to what is held or pushed.
fn stays(cases: &[FeaProblem], at: &[P3], keep: f64, along: Option<P3>) -> Vec<bool> {
    let p = &cases[0];
    let mut tris: Vec<u32> = cases.iter().flat_map(needed).collect();
    tris.sort_unstable();
    tris.dedup();
    let flat = |q: P3| along.map_or(q, |a| { let t = dot(q, a); [q[0] - t * a[0], q[1] - t * a[1], q[2] - t * a[2]] });
    let points: Vec<P3> = cases.iter().flat_map(|c| &c.loads).filter_map(|l| if let Load::Point { point, .. } = l { Some(flat(*point)) } else { None }).collect();
    let tris: Vec<([P3; 3], P3, P3)> = tris
        .iter()
        // (Seen along the way it is cut, a face square to that way covers what is behind it.)
        .map(|&t| p.triangles[t as usize].map(|v| flat(p.vertices[v as usize])))
        .map(|t| (t, std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min) - keep), std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) + keep)))
        .collect();
    crate::pool::runs(at.len(), 128, |i| {
        let q = flat(at[i]);
        points.iter().any(|p| norm(sub(*p, q)) < keep + 1.0)
            || tris.iter().any(|(t, lo, hi)| (0..3).all(|k| q[k] >= lo[k] && q[k] <= hi[k]) && {
                // (Seen edge on, a triangle is a line.)
                let d = closest_on_tri(q, t[0], t[1], t[2]);
                let d = if d.iter().all(|x| x.is_finite()) { norm(sub(q, d)) } else { (0..3).map(|k| crate::fea::seg_dist(q, t[k], t[(k + 1) % 3])).fold(f64::INFINITY, f64::min) };
                d < keep
            })
    })
}

/// How much of a part may go at all when it is cut along each of these ways: the share of it that
/// nothing holds or pushes.
pub fn free_along(cases: &[FeaProblem], keep: f64, ways: &[P3]) -> Vec<f64> {
    let p = &cases[0];
    // (By the middles of its triangles, weighed by their size: near enough to choose by.)
    let mids: Vec<(P3, f64)> = p.triangles.iter().map(|t| {
        let v = t.map(|i| p.vertices[i as usize]);
        let (a, b) = (sub(v[1], v[0]), sub(v[2], v[0]));
        let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        (std::array::from_fn(|k| (v[0][k] + v[1][k] + v[2][k]) / 3.0), norm(n))
    }).collect();

    let at: Vec<P3> = mids.iter().map(|m| m.0).collect();
    let all: f64 = mids.iter().map(|m| m.1).sum();
    ways.iter().map(|&w| stays(cases, &at, keep, Some(w)).iter().zip(&mids).filter(|s| !s.0).map(|s| s.1.1).sum::<f64>() / all).collect()
}

/// What of a part its load cases need. All are the same shape and material; `allowed` goes with
/// them one for one.
pub fn lighten(cases: &[FeaProblem], allowed: &[Allowed], opts: &LightenOptions) -> Result<Lightened, FeaError> {
    let start = Instant::now();
    let deadline = start + opts.budget;
    let out_of_time = || FeaError::OutOfTime { stage: "taking material away".into(), budget: opts.budget, used: None };
    let Some(first) = cases.first() else { return Err(FeaError::NoLoads) };
    let (lo, hi) = fea::bbox(&first.vertices);
    let volume = crate::tetmesh::enclosed_volume(&first.vertices, &first.triangles).abs();
    let h = opts.size.unwrap_or_else(|| fea::auto_size(volume, opts.tets));
    let longest = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    let size = SizeGrid::uniform(lo, hi, h, ((longest / (h * 0.5)).ceil() as usize).clamp(4, 96));
    let mut models: Vec<Model> = Vec::new();
    // (Element by element the same in every case, whatever each is loaded on.)
    let areas = fea::outlines(&cases.iter().collect::<Vec<_>>());
    for c in cases {
        let mut c = c.clone();
        c.options.areas = Some(areas.clone());
        c.options.surface = None;
        // (What only pushes is taken to stay on.)
        for s in &mut c.supports {
            if s.kind == SupportKind::Pushes {
                s.kind = SupportKind::Slide;
            }
        }
        let made = fea::build_model(&c, &size, Some(deadline), c.options.max_tets).or_else(|e| match e {
            FeaError::NotHeld { .. } => {
                c.supports.iter_mut().for_each(|s| s.kind = SupportKind::Fixed);
                fea::build_model(&c, &size, Some(deadline), c.options.max_tets)
            }
            e => Err(e),
        })?;
        models.push(made.0);
    }
    let mesh = models[0].mesh.clone();
    let ne = mesh.tets.len();
    let mid: Vec<P3> = (0..ne).map(|e| { let c = mesh.corner_points(e); std::array::from_fn(|k| (0..4).map(|i| c[i][k]).sum::<f64>() / 4.0) }).collect();
    let vol: Vec<f64> = (0..ne).map(|e| { let c = mesh.corner_points(e); crate::tetmesh::tet_volume(c[0], c[1], c[2], c[3]).abs() }).collect();
    let all: f64 = vol.iter().sum();
    let fixed = stays(cases, &mid, opts.keep, opts.along);
    // Each element's neighbours within a filter's reach: nothing thinner than that is left.
    let reach = 1.6 * h;
    let near: Vec<(Vec<(u32, f32)>, f32)> = {
        let flat = |p: P3| opts.along.map_or(p, |a| { let t = dot(p, a); [p[0] - t * a[0], p[1] - t * a[1], p[2] - t * a[2]] });
        let cell = |p: P3| flat(p).map(|x| (x / reach).floor() as i32);
        let mut grid: std::collections::HashMap<[i32; 3], Vec<u32>> = Default::default();
        mid.iter().enumerate().for_each(|(i, p)| grid.entry(cell(*p)).or_default().push(i as u32));
        crate::pool::runs(ne, 64, |e| {
            let c = cell(mid[e]);
            let mut out = Vec::new();
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        for &i in grid.get(&[c[0] + x, c[1] + y, c[2] + z]).into_iter().flatten() {
                            let d = apart(sub(mid[i as usize], mid[e]), opts.along);
                            if d < reach {
                                out.push((i, ((reach - d) * vol[i as usize]) as f32));
                            }
                        }
                    }
                }
            }
            let all: f32 = out.iter().map(|o| o.1).sum();
            out.iter_mut().for_each(|o| o.1 /= all);
            (out, all)
        })
    };
    // The filter's other way round: per element, those it counts for, and how much for each.
    let all_of: Vec<f32> = near.iter().map(|n| n.1).collect();
    let near: Vec<Vec<(u32, f32)>> = near.into_iter().map(|n| n.0).collect();
    let far: Vec<Vec<(u32, f32)>> = crate::pool::runs(ne, 64, |i| {
        let mut out: Vec<(u32, f32)> = near[i].iter().map(|&(e, _)| (e, ((reach - apart(sub(mid[i], mid[e as usize]), opts.along)) * vol[i]) as f32 / all_of[e as usize])).collect();
        out.sort_unstable_by_key(|o| o.0);
        out
    });
    let smooth = |x: &[f64]| -> Vec<f64> { crate::pool::runs(ne, 128, |e| near[e].iter().map(|&(i, w)| f64::from(w) * x[i as usize]).sum()) };
    let spread = |x: &[f64]| -> Vec<f64> { crate::pool::runs(ne, 128, |i| far[i].iter().map(|&(e, w)| f64::from(w) * x[e as usize]).sum()) };
    let round = spread(&vol);
    let tensors: Vec<_> = models.iter().map(|m| fea::tensor_of(&m.d)).collect();
    let blocks = crate::pool::runs(ne, 64, |e| Box::new(fea::stiffness(&mesh, e, &tensors[0])));
    let mut u: Vec<Vec<f64>> = models.iter().map(|m| vec![0.0; m.f.len()]).collect();
    let kin = crate::multigrid::Kin::default();
    let stiff = |d: f64| LEAST + (1.0 - LEAST) * d.powi(POWER);
    // Every case solved with that much of each element there: per element the energy it stores (as
    // if whole), and per case how stressed and how bent.
    let solve = |density: &[f64], u: &mut [Vec<f64>]| -> Result<(Vec<f64>, Vec<(f64, f64)>), FeaError> {
        let mut cost = vec![0.0; ne];
        let mut worst = Vec::new();
        let scaled = |e: usize| {
            let (s, b) = (stiff(density[e]), &blocks[e]);
            crate::multigrid::Element { quadratic: b.quadratic.map(|m| m.map(|x| s * x)), linear: b.linear.map(|m| m.map(|x| s * x)), curved: b.curved }
        };
        // (Held the same way as the one before: the same equations, solved side by side.)
        let mut c = 0;
        while c < models.len() {
            let m = &models[c];
            let many = models[c..].iter().take_while(|n| n.proj == m.proj).count();
            let system = System::new(&Elements { nodes: mesh.nodes.len(), tets: &mesh.tets, blocks: &scaled, free: &m.proj, at: &mesh.nodes, worth: if mesh.through.is_empty() { crate::multigrid::worth::ROUGHLY } else { crate::multigrid::worth::LAYER }, kin: Some(&kin), last: &[], changes: false }, m.threads);
            let from: Vec<std::sync::Mutex<&mut Vec<f64>>> = u[c..c + many].iter_mut().map(std::sync::Mutex::new).collect();
            let late = crate::pool::map(many, |k| {
                let u = &mut **from[k].lock().unwrap_or_else(|e| e.into_inner());
                system.solve(&models[c + k].f, u, &CgOptions { tol: 1e-4, max_iter: 1500, deadline: Some(deadline), threads: m.threads }, false).timed_out
            });
            if late.contains(&true) || Instant::now() > deadline {
                return Err(out_of_time());
            }
            c += many;
        }
        for (c, m) in models.iter().enumerate() {
            let at: Vec<P3> = u[c].chunks_exact(3).map(|x| [x[0], x[1], x[2]]).collect();
            let own = crate::pool::runs(ne, 64, |e| tet10_strain_energy(&mesh, e, &m.d, &at));
            let whole: f64 = own.iter().zip(density).map(|(o, d)| o.0 * stiff(*d)).sum();
            // Cases count alike, however big their loads.
            own.iter().zip(&mut cost).for_each(|(o, c)| *c += o.0 / whole.max(1e-300));
            // The most stressed half percent of what is there.
            let mut by: Vec<(f64, f64)> = own.iter().zip(density).zip(&vol).zip(&fixed).filter(|x| !*x.1).map(|(((o, d), v), _)| (o.1 * d.sqrt(), v * d)).collect();
            by.sort_by(|a, b| b.0.total_cmp(&a.0));
            let some = 0.005 * by.iter().map(|b| b.1).sum::<f64>();
            let (mut sum, mut took) = (0.0, 0.0);
            for (s, v) in by {
                if took >= some {
                    break;
                }
                sum += s * v;
                took += v;
            }
            worst.push((sum / took.max(1e-300), at.iter().map(|x| norm(*x)).fold(0.0, f64::max)));
        }
        Ok((cost, worst))
    };
    let mut x: Vec<f64> = vec![1.0; ne];
    let mut density = smooth(&x);
    let (mut cost, whole) = solve(&density, &mut u)?;
    let mut steps = vec![Taken { kept: 1.0, stress: 1.0, bend: 1.0 }];
    let mut good = (density.clone(), 1.0);
    let mut stopped_by = None;
    let must: f64 = vol.iter().zip(&fixed).filter(|v| *v.1).map(|v| v.0).sum::<f64>() / all;
    let least = opts.least.max(must + 0.02);
    let mut target: f64 = 1.0;
    let mut held = 0;
    while target > least {
        target = (target * 0.95).max(least);
        // The usual rule: more where it saves the most for its size, a little at a time.
        let gain = {
            let raw: Vec<f64> = (0..ne).map(|e| f64::from(POWER) * density[e].powi(POWER - 1) * cost[e]).collect();
            spread(&raw).iter().zip(&round).map(|(g, v)| g / v).collect::<Vec<f64>>()
        };
        let next = |by: f64| -> Vec<f64> { (0..ne).map(|e| if fixed[e] { 1.0 } else { (x[e] * (gain[e] / by).sqrt()).clamp((x[e] - 0.2).max(0.0), (x[e] + 0.2).min(1.0)) }).collect() };
        let (mut a, mut b) = (1e-300, gain.iter().fold(0.0, |m: f64, g| m.max(*g)) * 1e3);
        let mut taken = x.clone();
        for _ in 0..80 {
            let by = (a * b).sqrt();
            taken = next(by);
            let d: f64 = taken.iter().zip(&vol).map(|(x, v)| x * v).sum::<f64>() / all;
            if d > target { a = by } else { b = by }
            if b / a < 1.0 + 1e-6 {
                break;
            }
        }
        x = taken;
        density = smooth(&x);
        // (What has to stay does, whatever its neighbours.)
        density.iter_mut().zip(&fixed).for_each(|(d, f)| if *f { *d = 1.0 });
        let (c, worst) = solve(&density, &mut u)?;
        cost = c;
        let kept = density.iter().zip(&vol).map(|(d, v)| d * v).sum::<f64>() / all;
        let mut now = Taken { kept, stress: 0.0, bend: 0.0 };
        let mut over = None;
        for (c, (w, a)) in worst.iter().zip(&whole).enumerate().map(|(c, x)| (c, x)) {
            let (s, b) = (w.0 / a.0.max(1e-300), w.1 / a.1.max(1e-300));
            now.stress = now.stress.max(s);
            now.bend = now.bend.max(b);
            if s > allowed[c].stress {
                over = Some((c, true));
            } else if b > allowed[c].bend {
                over = over.or(Some((c, false)));
            }
        }
        steps.push(now);
        if over.is_none() {
            good = (density.clone(), kept);
            stopped_by = None;
            held = 0;
            continue;
        }
        stopped_by = over;
        // (A step can be stressed until what it moved settles: it gets two more.)
        held += 1;
        if held > 2 {
            break;
        }
        target /= 0.95;
    }
    let (density, kept) = good;
    let (mut at_nodes, mut w) = (vec![0.0; mesh.nodes.len()], vec![0.0; mesh.nodes.len()]);
    for (e, t) in mesh.tets.iter().enumerate() {
        for &v in t {
            at_nodes[v as usize] += vol[e] * density[e];
            w[v as usize] += vol[e];
        }
    }
    at_nodes.iter_mut().zip(&w).for_each(|(a, w)| *a /= w.max(1e-300));
    Ok(Lightened { mesh, kept, density, at_nodes, fixed, steps, stopped_by, size: h, time: start.elapsed() })
}

/// A round hole straight through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    pub at: P3,
    pub r: f64,
}

/// Round holes along `along` where a part so lightened needs nothing: each as big as there is room
/// for, `wall` mm from the outside, from each other and from what is needed; none smaller across
/// than `least`, or than a sixth of its depth (a nuisance to print). Where the part has steps, a
/// hole keeps off the sides of each: it never comes out along one as a groove.
pub fn holes(r: &Lightened, along: P3, wall: f64, least: f64, most: usize) -> Vec<Hole> {
    // A picture of it, seen along the way it is cut.
    let up = if along[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let cross = |a: P3, b: P3| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let unit = |a: P3| { let l = norm(a); a.map(|x| x / l) };
    let s = unit(cross(up, along));
    let t = cross(along, s);
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let mut depth = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &r.mesh.nodes {
        let q = [dot(*p, s), dot(*p, t)];
        (0..2).for_each(|k| { lo[k] = lo[k].min(q[k]); hi[k] = hi[k].max(q[k]); });
        depth = (depth.0.min(dot(*p, along)), depth.1.max(dot(*p, along)));
    }
    let cell = (r.size / 6.0).max((hi[0] - lo[0]).max(hi[1] - lo[1]) / 400.0);
    let n = [((hi[0] - lo[0]) / cell).ceil() as usize + 3, ((hi[1] - lo[1]) / cell).ceil() as usize + 3];
    // Per cell: how much of what is behind it is needed at most (none: there is no part there), and
    // how much there is.
    let mut needed = vec![-1.0f64; n[0] * n[1]];
    let mut thick = vec![0.0f64; n[0] * n[1]];
    for (e, _) in r.mesh.tets.iter().enumerate() {
        let c = r.mesh.corner_points(e).map(|p| [(dot(p, s) - lo[0]) / cell + 1.0, (dot(p, t) - lo[1]) / cell + 1.0]);
        let b = |k: usize| (c.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min).floor().max(0.0) as usize, (c.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max).ceil() as usize).min(n[k] - 1));
        let ((i0, i1), (j0, j1)) = (b(0), b(1));
        let inside = |p: [f64; 2]| {
            // In the shadow of a tetrahedron: in one of its faces' .
            [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]].iter().any(|f| {
                let side = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
                let [x, y, z] = f.map(|i| c[i]);
                let (d, e, g) = (side(x, y), side(y, z), side(z, x));
                (d >= -1e-9 && e >= -1e-9 && g >= -1e-9) || (d <= 1e-9 && e <= 1e-9 && g <= 1e-9)
            })
        };
        let mut on = Vec::new();
        for j in j0..=j1 {
            for i in i0..=i1 {
                if inside([i as f64, j as f64]) {
                    let to = &mut needed[j * n[0] + i];
                    *to = to.max(if r.fixed[e] { 1.0 } else { r.density[e] });
                    on.push(j * n[0] + i);
                }
            }
        }
        let [a, b, c, d] = r.mesh.corner_points(e);
        let to = |p: P3| -> P3 { std::array::from_fn(|k| p[k] - a[k]) };
        let volume = dot(cross(to(b), to(c)), to(d)).abs() / 6.0;
        on.iter().for_each(|&i| thick[i] += volume / (on.len() as f64 * cell * cell));
    }
    // Sides of the part that run along the way it is cut: there it ends, for some of its depth.
    let mut sides = vec![false; n[0] * n[1]];
    for f in &r.mesh.boundary {
        let [a, b, c] = [f.v[0], f.v[1], f.v[2]].map(|v| r.mesh.nodes[v as usize]);
        let to = |p: P3| -> P3 { std::array::from_fn(|k| p[k] - a[k]) };
        let w = cross(to(b), to(c));
        if dot(w, along).abs() > 0.3 * norm(w) {
            continue;
        }
        let q = [a, b, c].map(|p| [(dot(p, s) - lo[0]) / cell + 1.0, (dot(p, t) - lo[1]) / cell + 1.0]);
        let long = (0..3).map(|k| (q[k][0] - q[(k + 1) % 3][0]).dhypot(q[k][1] - q[(k + 1) % 3][1])).fold(0.0, f64::max);
        let m = long.ceil() as usize + 1;
        for i in 0..=m {
            for j in 0..=m - i {
                let (x, y) = (i as f64 / m as f64, j as f64 / m as f64);
                let at = |k: usize| (q[0][k] + x * (q[1][k] - q[0][k]) + y * (q[2][k] - q[0][k])).round() as usize;
                sides[at(1).min(n[1] - 1) * n[0] + at(0).min(n[0] - 1)] = true;
            }
        }
    }
    // How far each empty cell is from the nearest needed one or the outside.
    let bad: Vec<[f64; 2]> = (0..needed.len()).filter(|&i| needed[i] < 0.0 || needed[i] > 0.5 || sides[i]).map(|i| [(i % n[0]) as f64, (i / n[0]) as f64]).collect();
    // (Only those beside a free one count.)
    let edge: Vec<([f64; 2], bool)> = bad
        .iter()
        .filter(|b| {
            let (i, j) = (b[0] as usize, b[1] as usize);
            (j.saturating_sub(1)..=(j + 1).min(n[1] - 1)).any(|j| (i.saturating_sub(1)..=(i + 1).min(n[0] - 1)).any(|i| (0.0..=0.5).contains(&needed[j * n[0] + i])))
        })
        .map(|&b| (b, b[1] as usize * n[0] + b[0] as usize)).map(|(b, i)| (b, needed[i] < 0.0 || sides[i]))
        .collect();
    let free: Vec<usize> = (0..needed.len()).filter(|&i| (0.0..=0.5).contains(&needed[i]) && !sides[i]).collect();
    // (What is needed starts past the edge of its smeared picture: only the outside needs a wall.)
    let mut room: Vec<f64> = crate::pool::runs(free.len(), 64, |k| {
        let p = [(free[k] % n[0]) as f64, (free[k] / n[0]) as f64];
        edge.iter().map(|(b, out)| ((p[0] - b[0]).powi(2) + (p[1] - b[1]).powi(2)).sqrt() * cell - if *out { wall } else { 0.0 }).fold(f64::INFINITY, f64::min)
    });
    let mut out: Vec<Hole> = Vec::new();
    while out.len() < most {
        let Some(k) = (0..free.len()).filter(|&k| 12.0 * room[k] >= thick[free[k]]).max_by(|&a, &b| room[a].total_cmp(&room[b])) else { break };
        // To the half millimetre, and round sizes.
        let rad = (2.0 * room[k]).floor() / 2.0;
        if 2.0 * rad < least {
            break;
        }
        let at = |k: usize| [((free[k] % n[0]) as f64 - 1.0) * cell + lo[0], ((free[k] / n[0]) as f64 - 1.0) * cell + lo[1]];
        let p = at(k);
        let d = 0.5 * (depth.0 + depth.1);
        out.push(Hole { at: std::array::from_fn(|i| s[i] * p[0] + t[i] * p[1] + along[i] * d), r: rad });
        for (j, r) in room.iter_mut().enumerate() {
            let q = at(j);
            *r = r.min(((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() - rad - wall);
        }
    }
    out
}
