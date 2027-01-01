//! Mass on every build: parts that are solid where a shell would do (W0670, an 800 g solid head
//! seen only in the bill of materials), and the centre of mass, inertia and balance of parts
//! that turn on a hinge (what spins, what swings, how hard gravity turns it).

use ploceus_geom::math::Math;
use super::{Cx, pt, r1};
use crate::motion::{Joint, JointKind};
use ploceus_geom::{Vec3, v3};
use ploceus_lang::ast::{File, Item};
use ploceus_lang::units::{Dim, show, trim};
use ploceus_lang::Diag;

/// Below this mass (g) as modelled a solid part is not worth hollowing (sliced with the usual
/// infill it prints at about a quarter of that).
const HEAVY_G: f64 = 500.0;
/// Material deeper than this (mm) from any surface counts as core a wall would not need.
const CORE_MM: f64 = 5.0;
/// Share of the part that must be core to warn.
const CORE_SHARE: f64 = 0.5;

/// Share of a solid deeper than `depth` mm from its surface, on a voxel grid: (share, cell).
pub(crate) fn core_share(m: &ploceus_kernel::Mesh, depth: f64) -> Option<(f64, f64)> {
    let mesh = super::solid_mesh(m);
    let (lo, hi) = mesh.bounds()?;
    let ext = hi - lo;
    let cell = ((ext.x * ext.y * ext.z / 80_000.0).dcbrt()).max(depth / 4.0).max(0.5);
    let n = [(ext.x / cell).ceil() as usize + 2, (ext.y / cell).ceil() as usize + 2, (ext.z / cell).ceil() as usize + 2];
    let idx = |i: usize, j: usize, k: usize| (k * n[1] + j) * n[0] + i;
    let o = lo - v3(cell, cell, cell);
    let cols = mesh.column_crossings(o.x + 0.5 * cell, o.y + 0.5 * cell, cell, n[0], n[1]);
    let big = u32::MAX / 4;
    let mut d = vec![0u32; n[0] * n[1] * n[2]];
    let mut solid = 0usize;
    for j in 0..n[1] {
        for i in 0..n[0] {
            for (za, zb) in ploceus_sim::solidmesh::solid_intervals(&cols[j * n[0] + i]) {
                let k0 = ((za - o.z) / cell - 0.5).ceil().max(0.0) as usize;
                let k1 = ((zb - o.z) / cell - 0.5).floor();
                if k1 < 0.0 {
                    continue;
                }
                for k in k0..=(k1 as usize).min(n[2] - 1) {
                    if d[idx(i, j, k)] == 0 {
                        d[idx(i, j, k)] = big;
                        solid += 1;
                    }
                }
            }
        }
    }
    if solid == 0 {
        return None;
    }
    // City-block distance to the nearest empty cell, two passes (in 3-units per cell, with
    // diagonal steps of 4 and 5: a chamfer metric within a few percent of true distance).
    let w = |di: i64, dj: i64, dk: i64| -> u32 {
        match di.abs() + dj.abs() + dk.abs() {
            1 => 3,
            2 => 4,
            _ => 5,
        }
    };
    let (nx, ny, nz) = (n[0] as i64, n[1] as i64, n[2] as i64);
    let fwd: Vec<(i64, i64, i64)> = (-1..=1).flat_map(|dk| (-1..=1).flat_map(move |dj| (-1..=1).map(move |di| (di, dj, dk)))).filter(|&(di, dj, dk)| (dk, dj, di) < (0, 0, 0)).collect();
    for pass in 0..2 {
        let range: Vec<i64> = if pass == 0 { (0..nx * ny * nz).collect() } else { (0..nx * ny * nz).rev().collect() };
        for c in range {
            let (i, j, k) = (c % nx, (c / nx) % ny, c / (nx * ny));
            let cur = d[c as usize];
            if cur == 0 {
                continue;
            }
            let mut best = cur;
            for &(di, dj, dk) in &fwd {
                let (di, dj, dk) = if pass == 0 { (di, dj, dk) } else { (-di, -dj, -dk) };
                let (a, b, e) = (i + di, j + dj, k + dk);
                let v = if a < 0 || b < 0 || e < 0 || a >= nx || b >= ny || e >= nz { 0 } else { d[idx(a as usize, b as usize, e as usize)] };
                best = best.min(v.saturating_add(w(di, dj, dk)));
            }
            d[c as usize] = best;
        }
    }
    // A cell's distance is to the middle of the empty cell: the surface is half a cell nearer.
    // Each cell counts by the share of its depth span past `depth` (exact for flat faces).
    let core: f64 = d.iter().filter(|&&x| x > 0).map(|&x| {
        let mid = (x as f64 / 3.0 - 0.5) * cell;
        ((mid + 0.5 * cell - depth) / cell).clamp(0.0, 1.0)
    }).sum();
    Some((core / solid as f64, cell))
}

/// W0670: a heavy part that is mostly solid core.
pub(crate) fn heavy_solids(cx: &Cx, file: &File) {
    let spans = crate::checks::part_spans(file);
    // A design that asks for weight (`check mass(base) >= 800 g`) means it.
    let weighed: Vec<String> = file
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Check { expr, .. } | Item::Require { expr, .. } => Some(crate::expr::check_text(expr).replace(' ', "")),
            _ => None,
        })
        .collect();
    for (i, p) in cx.ev.parts.iter().enumerate() {
        if p.given || p.body.is_none() {
            continue;
        }
        // (Solid, as modelled.)
        let Some((g, mat)) = crate::material::mass_of(p) else { continue };
        // (Solid stock is what a block, a bar or a casting is.)
        if crate::material::of(p).is_some_and(|o| o.made != crate::material::Made::Printed) {
            continue;
        }
        if g < HEAVY_G || weighed.iter().any(|w| w.contains(&format!("mass({})>", p.name))) {
            continue;
        }
        // (Where the part says how it is filled, what it weighs is what counts.)
        let said = p.infill.is_some() || crate::printer::current().given.contains(&"infill");
        let printed = said.then(|| crate::material::weight_of(p)).flatten().map(|w| w.grams);
        if printed.is_some_and(|w| w < HEAVY_G) {
            continue;
        }
        // Cheap first: for half a part to lie deeper than CORE_MM its volume must be at least
        // ~1.6 CORE_MM times its area (a cube 48 mm across, a slab 20 mm thick, a rod 34 mm
        // round); sealed hollows and thin shapes stop here without a voxel pass.
        let Some(mp) = p.mass_props() else { continue };
        if mp.volume < 1.4 * CORE_MM * mp.area {
            continue;
        }
        let Some(m) = cx.mesh(i) else { continue };
        let Some((share, _)) = core_share(&m, CORE_MM) else { continue };
        if share < CORE_SHARE {
            continue;
        }
        let density = g / mp.volume; // g/mm³
        let shelled = (mp.area * 3.0 * density).min(g);
        let infill = ((mp.area * 1.2 * density) + 0.15 * (g - mp.area * 1.2 * density).max(0.0)).min(g);
        let span = spans.iter().find(|(n, _)| *n == p.name).map(|s| s.1).unwrap_or_default();
        cx.diags.borrow_mut().push(
            Diag::warning(
                "W0670",
                format!(
                    "`{}` is {} of solid {mat} as modelled{}, and {}% of it is more than {} mm from any surface: weight no wall needs. With 3 mm walls it would be about {}{}",
                    p.name,
                    show(g * 1e-6, Dim::MASS),
                    printed.map_or(String::new(), |w| format!(" ({} with the infill it has)", show(w * 1e-6, Dim::MASS))),
                    trim((share * 100.0).round()),
                    trim(CORE_MM),
                    show(shelled * 1e-6, Dim::MASS),
                    if said { String::new() } else { format!("; printed solid it takes that much filament and time (with 15% infill, about {})", show(infill * 1e-6, Dim::MASS)) }
                ),
                span,
            )
            .path(p.name.clone())
            .fix(format!("hollow it: add `void = shell 3` as the last line of `{}` (a sealed hollow; `shell <face> 3` leaves it open there), or if the weight is wanted (a base that must not tip), say so with `check mass({}) >= {}`", p.name, p.name, show((g * 0.9).round() * 1e-6, Dim::MASS))),
        );
    }
}

/// A moving group's mass (kg), centre of mass, and inertia tensor about it (kg·mm²).
pub(crate) fn group_inertia(cx: &Cx, parts: &[usize]) -> Option<(f64, Vec3, [[f64; 3]; 3])> {
    let mut items = Vec::new();
    for &i in parts {
        let m = cx.mesh(i)?;
        let w = cx.weight(i).ok()?;
        let g = w.grams;
        let mm = super::tri_mesh(&m).mass();
        if mm.volume <= 0.0 {
            continue;
        }
        let rho = g * 1e-3 / mm.volume; // kg/mm³
        items.push((g * 1e-3, w.at, mm.inertia.0.map(|r| r.map(|x| x * rho))));
    }
    let total: f64 = items.iter().map(|x| x.0).sum();
    if total <= 0.0 {
        return None;
    }
    let com = items.iter().fold(Vec3::ZERO, |a, x| a + x.1 * x.0) / total;
    let mut inertia = [[0.0; 3]; 3];
    for (m, c, ic) in &items {
        let d = (*c - com).to_array();
        let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        for r in 0..3 {
            for s in 0..3 {
                inertia[r][s] += ic[r][s] + m * (if r == s { d2 } else { 0.0 } - d[r] * d[s]);
            }
        }
    }
    Some((total, com, inertia))
}

/// The parts that move with a joint: its part, what it carries, and joints mounted on it.
pub(crate) fn moving_set(cx: &Cx, j: &Joint) -> Vec<usize> {
    let joints = &cx.model.joints;
    let mut names = vec![j.part.clone()];
    names.extend(j.carries.iter().cloned());
    let mut k = 0;
    while k < names.len() {
        let n = names[k].clone();
        for c in joints.iter().filter(|x| x.parent.as_deref() == Some(n.as_str())) {
            if !names.contains(&c.part) {
                names.push(c.part.clone());
                names.extend(c.carries.iter().filter(|x| !names.contains(x)).cloned().collect::<Vec<_>>());
            }
        }
        k += 1;
    }
    names.iter().filter_map(|n| cx.ev.part_index.get(n).copied()).filter(|&i| cx.ev.parts[i].body.is_some()).collect()
}

/// Gravity's turning moment about a hinge (N·mm) on mass `m` (kg) at `com`, with the joint at
/// value `deg` (positive: it turns the part the way its value grows).
pub(crate) fn gravity_torque(j: &Joint, m: f64, com: Vec3, deg: f64, g: Vec3) -> f64 {
    let at = j.pose(deg).to_world(com);
    let r = at - j.point;
    // Force in N: kg · mm/s² / 1000.
    j.axis.dot(r.cross(g * (m / 1000.0)))
}

/// The `balance:` facts: every part on a hinge.
pub(crate) fn balance_facts(cx: &Cx) -> Vec<String> {
    let mut out = Vec::new();
    let g = v3(0.0, 0.0, -ploceus_lang::units::G_MM);
    // Parts on a closed loop move as the loop does, not one joint at a time.
    let looped = crate::loops::looped(cx.model);
    for j in cx.model.joints.iter().filter(|j| j.kind == JointKind::Hinge && !looped.contains(&j.part)) {
        let set = moving_set(cx, j);
        let Some((m, com, inertia)) = group_inertia(cx, &set) else { continue };
        let r = com - j.point;
        let off = r - j.axis * r.dot(j.axis);
        let e = off.length();
        let n = j.axis.to_array();
        let i_c: f64 = (0..3).map(|a| (0..3).map(|b| n[a] * inertia[a][b] * n[b]).sum::<f64>()).sum();
        let i_axis = i_c + m * e * e; // kg·mm²
        let with: Vec<String> = set.iter().skip(1).map(|&i| format!("`{}`", cx.ev.parts[i].name)).collect();
        let who = if with.is_empty() { format!("`{}`", j.part) } else { format!("`{}` with {}", j.part, with.join(", ")) };
        let full = j.range.1 - j.range.0 >= 359.0 || j.follows.is_some();
        // (Swung part of the way about an upright axis, neither weight nor spin asks anything of it:
        // no line for each link of a chain.)
        if !full && j.axis.cross(Vec3::Z).length() < 1e-6 && cx.model.joints.len() > 4 {
            continue;
        }
        let mut s = format!(
            "balance: {who} ({}) turns about {} through {}: centre of mass {} at {} mm from the axis, inertia {} g·mm² about it",
            show(m * 1e-3, Dim::MASS),
            axis_name(j.axis),
            pt(j.point),
            pt(com),
            r1(e),
            trim((i_axis * 1000.0).round())
        );
        if full {
            let unb = m * 1000.0 * e; // g·mm
            s += &format!(
                "; it spins: unbalance {} g·mm{}",
                trim((unb * 10.0).round() / 10.0),
                if e < 0.05 { " (balanced)".to_string() } else { format!(" (at 600 rpm it shakes its bearing with {} N; centre the mass on the axis to cut it)", trim((m * e * 1e-3 * (600.0f64 * std::f64::consts::TAU / 60.0).powi(2) * 100.0).round() / 100.0)) }
            );
        }
        // Nothing to say but that it runs true: short, and the same for each of three planets.
        if full && e < 0.05 {
            s = format!("balance: {who} ({}) runs true: its centre of mass is on its axis, inertia {} g·mm² about it", show(m * 1e-3, Dim::MASS), trim((i_axis * 1000.0).round()));
        }
        // Gravity: none about a vertical axis.
        if j.axis.cross(Vec3::Z).length() > 1e-6 && e > 0.05 {
            let steps = 72;
            let (mut best, mut at) = (0.0f64, j.range.0);
            let (mut least, mut least_at) = (f64::INFINITY, j.range.0);
            let (a0, a1) = if full { (0.0, 360.0) } else { j.range };
            for k in 0..=steps {
                let v = a0 + (a1 - a0) * k as f64 / steps as f64;
                let t = gravity_torque(j, m, com, v, g);
                if t.abs() > best.abs() {
                    best = t;
                    at = v;
                }
                if t.abs() < least {
                    least = t.abs();
                    least_at = v;
                }
            }
            s += &format!(
                "; gravity turns it with up to {} (at {}{}) and least, {}, at {}{}",
                show(best.abs(), Dim::TORQUE),
                trim(at.round()),
                j.unit(),
                show((least * 10.0).round() / 10.0, Dim::TORQUE),
                trim(least_at.round()),
                j.unit()
            );
        }
        out.push(s);
    }
    out
}

/// An axis as a reader says it: `the x axis`, or its direction when it is slanted.
fn axis_name(a: Vec3) -> String {
    for (k, n) in ["x", "y", "z"].iter().enumerate() {
        if a.to_array()[k].abs() > 1.0 - 1e-9 {
            return format!("the {n} axis");
        }
    }
    format!("the axis ({}, {}, {})", trim((a.x * 1000.0).round() / 1000.0), trim((a.y * 1000.0).round() / 1000.0), trim((a.z * 1000.0).round() / 1000.0))
}
