//! Beams found from the geometry (TODO 7.S2): a part held on one flat end (a cantilever: an
//! arm, a hook's shank, a shelf bracket) or on two opposite ends (a rib, a bridge), loaded
//! across. The part is cut into sections along the line from where it is held; each section's
//! area, centroid and second moments come from the mesh, so any section works (a rib with a
//! flange, a taper, a hole through it). Moments from the loads beyond each section (and the
//! part's own weight, section by section), stress from the general flexure formula at every
//! boundary point, deflection from the curvature integrated twice plus shear. A part that is
//! not a clean beam (held by round faces, too stubby, curved, in two pieces, twisted) is
//! refused with why, and the build goes to FEA. Steps in the section are sharp inside
//! corners: Roark/Peterson stress concentration with the fillet that brings it down (7.S5).

use super::section::{Slice, slice};
use ploceus_geom::math::Math;
use super::{Answer, Corner, Probe, SimMat, fmt_pt, g};
use crate::loads::{LoadCase, LoadKind};
use ploceus_geom::Vec3;
use ploceus_kernel::{Body, Mesh};

/// A force on the part at a point (a load spread over faces is many of these).
#[derive(Clone, Copy, Debug)]
pub(crate) struct PF {
    pub at: Vec3,
    pub f: Vec3,
}

/// The forces of a case on part `pname` (not its weight), or why a beam cannot take them.
pub(crate) fn forces(pname: &str, case: &LoadCase) -> Result<Vec<PF>, String> {
    let mut out = Vec::new();
    for l in case.loads.iter().filter(|l| l.part == pname) {
        match l.kind {
            LoadKind::Torque if l.of_height => return Err(format!("`{}` stands off it and twists it: the beam models here bend, they do not twist", l.text)),
            LoadKind::Torque => return Err(format!("`{}` twists it (a torque): the beam models here bend, they do not twist", l.text)),
            LoadKind::Force => match (&l.faces, l.spread) {
                (Some(f), true) => {
                    let tot: f64 = f.areas.iter().sum();
                    let shares = f.pushed(l.direction).unwrap_or_else(|| f.areas.iter().map(|a| l.direction * (a / tot.max(1e-12))).collect());
                    for (t, k) in f.triangles.iter().zip(shares).filter(|x| x.1 != Vec3::ZERO) {
                        spread(t, k * l.magnitude, &mut out);
                    }
                }
                _ => out.push(PF { at: l.point, f: l.direction * l.magnitude }),
            },
            LoadKind::Pressure => {
                let f = l.faces.as_ref().ok_or("a pressure without faces")?;
                for ((t, n), a) in f.triangles.iter().zip(&f.normals).zip(&f.areas) {
                    spread(t, *n * (-l.magnitude * a), &mut out);
                }
            }
        }
    }
    Ok(out)
}

/// A force `f` spread over triangle `t`, as forces at the centres of small pieces of it (a
/// face's few long triangles would otherwise load the beam at a few far-off points, and a cut
/// between them would see a twist that is not there).
fn spread(t: &[Vec3; 3], f: Vec3, out: &mut Vec<PF>) {
    let longest = (t[1] - t[0]).length().max((t[2] - t[1]).length()).max((t[0] - t[2]).length());
    let m = ((longest / 1.5).ceil() as usize).clamp(1, 24);
    let w = f * (1.0 / (m * m) as f64);
    let at = |i: f64, j: f64| t[0] + (t[1] - t[0]) * (i / m as f64) + (t[2] - t[0]) * (j / m as f64);
    for i in 0..m {
        for j in 0..m - i {
            let (a, b) = (i as f64, j as f64);
            out.push(PF { at: (at(a, b) + at(a + 1.0, b) + at(a, b + 1.0)) / 3.0, f: w });
            if i + j + 1 < m {
                out.push(PF { at: (at(a + 1.0, b) + at(a, b + 1.0) + at(a + 1.0, b + 1.0)) / 3.0, f: w });
            }
        }
    }
}

/// Where a part is held in a case: groups of coplanar flat supports, each with its centroid,
/// outward normal and area.
fn held(pname: &str, case: &LoadCase) -> Result<Vec<(Vec3, Vec3, f64, Vec<String>)>, String> {
    let mut groups: Vec<(Vec3, Vec3, f64, Vec<String>)> = Vec::new();
    for s in case.supports.iter().filter(|s| s.part == pname) {
        let n = s.faces.normal;
        if n.length() < 0.5 {
            return Err(format!("it is held by `{}`, round or many-sided faces (holes, pins, a whole outline): a beam needs a flat end", s.what));
        }
        // Each face of the support must face the same way (one flat end).
        if s.faces.normals.iter().any(|m| m.dot(n) < 0.98) {
            return Err(format!("`{}` faces several ways: a beam needs a flat end", s.what));
        }
        let c = s.faces.centroid;
        match groups.iter_mut().find(|(gc, gn, _, _)| gn.dot(n) > 0.98 && (c - *gc).dot(n).abs() < 0.5) {
            Some(gr) => {
                let a = gr.2 + s.faces.area;
                gr.0 = (gr.0 * gr.2 + c * s.faces.area) / a;
                gr.2 = a;
                gr.3.push(s.what.clone());
            }
            None => groups.push((c, n, s.faces.area, vec![s.what.clone()])),
        }
    }
    Ok(groups)
}

/// Peterson / Roark stress concentration for a stepped flat bar in bending (opposite shoulder
/// fillets), Kt = C1 + C2(2h/D) + C3(2h/D)² + C4(2h/D)³ with h = (D − d)/2 the step and r the
/// fillet radius; valid for 0.1 ≤ h/r ≤ 20 (Roark, "Formulas for Stress and Strain", Table
/// 17.1; Pilkey, "Peterson's Stress Concentration Factors"). Returns Kt and whether h/r was
/// clamped to the table (a sharper corner: Kt is at least this).
pub(crate) fn kt_step_bending(big: f64, small: f64, r: f64) -> (f64, bool) {
    let h = ((big - small) / 2.0).max(0.0);
    if h <= 1e-9 || big <= 0.0 {
        return (1.0, false);
    }
    let raw = h / r.max(1e-9);
    let x = raw.clamp(0.1, 20.0);
    let s = x.sqrt();
    let (c1, c2, c3, c4) = if x <= 2.0 {
        (1.006 + 0.967 * s + 0.013 * x, -0.270 - 2.372 * s + 0.708 * x, 0.662 + 1.157 * s - 0.908 * x, -0.405 + 0.249 * s - 0.200 * x)
    } else {
        (1.058 + 1.002 * s - 0.038 * x, -3.652 + 1.639 * s - 0.436 * x, 6.170 - 5.687 * s + 1.175 * x, -2.558 + 3.046 * s - 0.701 * x)
    };
    let q = 2.0 * h / big;
    ((c1 + c2 * q + c3 * q * q + c4 * q * q * q).max(1.0), raw > 20.0)
}

/// The effective radius of a corner printed sharp: about half the nozzle's line.
pub(crate) fn sharp_radius() -> f64 {
    0.5 * crate::printer::current().nozzle
}

const STATIONS: usize = 160;

struct Line {
    origin: Vec3,
    e: Vec3,
    /// Fixed at both ends, the far one at `length`.
    both: bool,
    length: f64,
}

/// The reduced beam answer for part `pm` in `case`, or why it is not a clean beam.
pub(crate) fn solve(pm: &crate::PartModel, body: &Body, mesh: &Mesh, case: &LoadCase, mat: &SimMat) -> Result<Answer, String> {
    let _ = body;
    let pf = forces(&pm.name, case)?;
    let groups = held(&pm.name, case)?;
    let weight = case.gravity.as_ref().filter(|g| g.parts.iter().any(|p| p.0 == pm.name)).map(|g| g.accel);
    if pf.is_empty() && weight.is_none() {
        return Err("nothing loads it in this case".into());
    }
    let line = match groups.len() {
        0 => return Err("nothing holds it in this case".into()),
        1 => {
            let (c, n, _, _) = &groups[0];
            let e = -*n;
            Line { origin: *c, e, both: false, length: 0.0 }
        }
        2 if groups[0].1.dot(groups[1].1) < -0.98 => {
            let (a, b) = (&groups[0], &groups[1]);
            let e = -a.1;
            let length = (b.0 - a.0).dot(e);
            if length <= 0.0 {
                return Err("its two held faces face away from each other".into());
            }
            Line { origin: a.0, e, both: true, length }
        }
        n => return Err(format!("it is held in {n} places that are not one flat end or two opposite ends")),
    };
    let Line { origin, e, both, .. } = line;
    let proj = |p: Vec3| (p - origin).dot(e);
    let (smin, smax) = mesh.positions.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(proj(*p)), b.max(proj(*p))));
    let length = if both { line.length } else { smax };
    if !(length > 1e-6) {
        return Err("the part has no length beyond where it is held".into());
    }
    if smin < -0.01 * length - 0.05 && !both {
        return Err(format!("material reaches {} mm behind the held face: it is held part way along, not at an end", g(-smin)));
    }
    // Bending direction: the loads' resultant across the line.
    let total: Vec3 = pf.iter().fold(Vec3::ZERO, |a, p| a + p.f) + weight.unwrap_or(Vec3::ZERO);
    let across = total - e * total.dot(e);
    let u = across.try_normalized().unwrap_or_else(|| e.any_perpendicular().normalized());
    let v = e.cross(u);
    // Sections.
    let n = STATIONS;
    let ds = length / n as f64;
    let mut ss: Vec<f64> = (0..=n).map(|k| (k as f64 * ds).clamp(1e-4 * length, length * (1.0 - 1e-4))).collect();
    // (A groove narrower than they are apart gets the one nearest to it.)
    let mut level: Vec<f64> = mesh
        .triangles
        .iter()
        .filter_map(|t| {
            let [a, b, c] = t.map(|k| mesh.positions[k as usize]);
            let up = (b - a).cross(c - a);
            (up.dot(e).abs() > 0.999 * up.length() && up.length() > 1e-9).then(|| proj(a))
        })
        .filter(|s| *s > 0.0 && *s < length)
        .collect();
    level.sort_by(f64::total_cmp);
    level.dedup_by(|a, b| *a - *b < 1e-3);
    for w in level.windows(2).filter(|w| w[1] - w[0] < 1.5 * ds && w[1] - w[0] > 0.05) {
        let mid = 0.5 * (w[0] + w[1]);
        let k = ((mid / ds).round() as usize).clamp(1, n - 1);
        if ss[k] - w[0] < 0.1 * (w[1] - w[0]) || w[1] - ss[k] < 0.1 * (w[1] - w[0]) {
            ss[k] = mid;
        }
    }
    let idx: Vec<usize> = (0..=n).collect();
    let slices: Vec<Slice> = ploceus_kernel::par::map(&idx, |&k| slice(mesh, origin, e, u, v, ss[k], mat.core.as_ref()));
    let last_load = pf.iter().map(|p| proj(p.at)).fold(0.0f64, f64::max).min(length);
    let reach = if weight.is_some() && !both { length } else if both { length } else { last_load };
    for (k, s) in slices.iter().enumerate() {
        if ss[k] > reach + ds {
            break;
        }
        if s.area <= 0.0 {
            return Err(format!("there is no material {} mm out from where it is held: the load does not reach it along a straight line", g(ss[k])));
        }
        if s.pieces > 1 {
            return Err(format!("{} mm out from where it is held it is in {} separate pieces (two arms or legs share the load)", g(ss[k]), s.pieces));
        }
    }
    // Slender enough, and straight.
    let in_reach: Vec<usize> = (1..=n).filter(|&k| ss[k] <= reach + 1e-9 && slices[k].area > 0.0).collect();
    if in_reach.len() < 8 {
        return Err("the loads act too close to where it is held for a beam".into());
    }
    let mut depths: Vec<f64> = in_reach.iter().map(|&k| slices[k].depth_along((1.0, 0.0))).collect();
    depths.sort_by(f64::total_cmp);
    let depth = depths[depths.len() / 2];
    if reach < 4.0 * depth {
        return Err(format!("it reaches {} mm but is {} mm deep: under 4 times its depth, too stubby for beam theory", g(reach), g(depth)));
    }
    let k0 = in_reach[in_reach.len() / 4];
    let k1 = *in_reach.last().unwrap();
    let (c0, c1) = (slices[k0].centroid, slices[k1].centroid);
    let dir = (c1 - c0).try_normalized().unwrap_or(e);
    // (Sections are cut level with the held face. Of a bar that leaves it at a slant they are longer than it is thick, and a
    // mitred end of 45 degrees had half the stress.)
    let slant = dir.dot(e).clamp(-1.0, 1.0).dacos().to_degrees();
    if slant > 10.0 {
        return Err(format!("it runs off {} degrees from square to the face it is held by", g(slant)));
    }
    let mut bend = 0.0f64;
    for &k in &in_reach[in_reach.len() / 4..] {
        let d = slices[k].centroid - c0;
        bend = bend.max((d - dir * d.dot(dir)).length());
    }
    if bend > 0.5 * depth {
        return Err(format!("its centreline strays {} mm from a straight line (it bends or curves, like a hook): a straight beam is rough", g(bend)));
    }
    // Wide, and pushed at one spot: what that takes spreads by about as much as it runs, so by where it is held not all of the width
    // carries it yet. (A shelf 80 mm wide pushed 36 mm out has a quarter to a third more in its middle than a beam, one pushed 76 mm out has no more.)
    let (left, right) = slices[k0].pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.1), a.1.max(p.1)));
    let (from, to) = pf.iter().map(|p| (proj(p.at), (p.at - c0).dot(v))).fold((f64::INFINITY, f64::NEG_INFINITY), |a, (out, w)| (a.0.min(w - out), a.1.max(w + out)));
    if !pf.is_empty() && (from > left + 1e-6 * reach || to < right - 1e-6 * reach) {
        return Err(format!("it is {} mm wide and pushed at one spot {} mm out, which not all of that width carries by where it is held", g(right - left), g(reach)));
    }
    // Weight, section by section, as forces.
    let mut all = pf.clone();
    if let Some(a) = weight {
        let rho = mat.density();
        for k in 0..n {
            let (sa, sb) = (&slices[k], &slices[k + 1]);
            if sa.area <= 0.0 || sb.area <= 0.0 {
                continue;
            }
            let m = rho * 0.5 * (sa.mass + sb.mass) * (ss[k + 1] - ss[k]);
            all.push(PF { at: (sa.centroid + sb.centroid) * 0.5, f: a * m });
        }
    }
    let e_mod = mat.e_along(e);
    // (How it shears, sliding along the one and the other of the ways across it.)
    let (g_u, g_v) = (mat.frame().shear_modulus(e, u), mat.frame().shear_modulus(e, v));
    let g_mod = g_u.min(g_v);
    // Moment, axial force and shear at each section from forces beyond it (and unknowns at the
    // far end for a beam fixed at both).
    // Swept from the far end: the forces beyond section k add up to F and Σ p × f, and their
    // moment about the section's centre c is Σ (p − c) × f = Σ p × f − c × F.
    let mut order: Vec<(f64, PF)> = all.iter().map(|p| (proj(p.at), *p)).filter(|(s, _)| !both || *s < length).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut ext: Vec<(Vec3, f64, Vec3)> = vec![(Vec3::ZERO, 0.0, Vec3::ZERO); n + 1];
    let (mut f_sum, mut pxf) = (Vec3::ZERO, Vec3::ZERO);
    let mut next = 0;
    for k in (0..=n).rev() {
        while next < order.len() && order[next].0 > ss[k] {
            let p = order[next].1;
            f_sum = f_sum + p.f;
            pxf = pxf + p.at.cross(p.f);
            next += 1;
        }
        let c = if slices[k].area > 0.0 { slices[k].centroid } else { origin + e * ss[k] };
        ext[k] = (pxf - c.cross(f_sum), f_sum.dot(e), f_sum - e * f_sum.dot(e));
    }
    // Curvature and shear strain → slope and deflection (vectors across the line).
    let integrate = |mv: &[(Vec3, f64, Vec3)]| -> (Vec<Vec3>, Vec<Vec3>) {
        let mut kap = Vec::with_capacity(n + 1);
        let mut gam = Vec::with_capacity(n + 1);
        for k in 0..=n {
            let s = &slices[k];
            let (m, _, vv) = mv[k];
            match s.inv_i() {
                Some(ii) => {
                    let (mu, mvv) = (m.dot(u), m.dot(v));
                    let a = (-mvv, mu);
                    let ku = (ii[0][0] * a.0 + ii[0][1] * a.1) / e_mod;
                    let kv = (ii[1][0] * a.0 + ii[1][1] * a.1) / e_mod;
                    kap.push(u * ku + v * kv);
                    gam.push((u * (vv.dot(u) / g_u) + v * (vv.dot(v) / g_v)) * (1.0 / ((5.0 / 6.0) * s.area)));
                }
                None => {
                    kap.push(Vec3::ZERO);
                    gam.push(Vec3::ZERO);
                }
            }
        }
        let mut th = vec![Vec3::ZERO; n + 1];
        let mut w = vec![Vec3::ZERO; n + 1];
        for k in 1..=n {
            let h = ss[k] - ss[k - 1];
            th[k] = th[k - 1] - (kap[k] + kap[k - 1]) * (0.5 * h);
            w[k] = w[k - 1] + (th[k] + th[k - 1]) * (0.5 * h) + (gam[k] + gam[k - 1]) * (0.5 * h);
        }
        (th, w)
    };
    let mut mv = ext.clone();
    if both {
        // Unknown force (u, v) and moment (u, v) at the far end, so it neither moves nor turns.
        let cl = slices[n].centroid;
        let unit = |j: usize| -> Vec<(Vec3, f64, Vec3)> {
            (0..=n)
                .map(|k| {
                    let c = if slices[k].area > 0.0 { slices[k].centroid } else { origin + e * ss[k] };
                    match j {
                        0 => ((cl - c).cross(u), 0.0, u),
                        1 => ((cl - c).cross(v), 0.0, v),
                        2 => (u, 0.0, Vec3::ZERO),
                        _ => (v, 0.0, Vec3::ZERO),
                    }
                })
                .collect()
        };
        let (th0, w0) = integrate(&ext);
        let cols: Vec<Vec<(Vec3, f64, Vec3)>> = (0..4).map(unit).collect();
        let resp: Vec<(Vec<Vec3>, Vec<Vec3>)> = cols.iter().map(|c| integrate(c)).collect();
        let row = |th: &Vec<Vec3>, w: &Vec<Vec3>| [w[n].dot(u), w[n].dot(v), th[n].dot(u), th[n].dot(v)];
        let b0 = row(&th0, &w0);
        let mut a = [[0.0; 5]; 4];
        for (j, (th, w)) in resp.iter().enumerate() {
            let r = row(th, w);
            for i in 0..4 {
                a[i][j] = r[i];
            }
        }
        for i in 0..4 {
            a[i][4] = -b0[i];
        }
        let x = gauss4(a).ok_or("the beam's end conditions could not be solved")?;
        for k in 0..=n {
            for j in 0..4 {
                mv[k].0 = mv[k].0 + cols[j][k].0 * x[j];
                mv[k].2 = mv[k].2 + cols[j][k].2 * x[j];
            }
        }
    }
    let (_, w) = integrate(&mv);
    // Stress at every boundary point of every section.
    let (mut smax, mut s_at) = (0.0f64, origin);
    let (mut tau_worst, mut turned) = (0.0f64, 0.0f64);
    let mut sig = vec![0.0f64; n + 1];
    for k in 0..=n {
        let s = &slices[k];
        let Some(ii) = s.inv_i() else { continue };
        let (m, nn, _) = mv[k];
        let a = (-m.dot(v), m.dot(u));
        let (gu, gv) = (ii[0][0] * a.0 + ii[0][1] * a.1, ii[1][0] * a.0 + ii[1][1] * a.1);
        let (j, far) = s.twist();
        let tau = m.dot(e).abs() * far / j.max(1e-12);
        // A channel or an angle twists under a load through its middle too: by what the load is off
        // where it would only bend, about as far as the middle is from half its width.
        let (lo, hi) = s.pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        let off = if s.hollow { 0.0 } else { (0.5 * (lo + hi)).abs() * mv[k].2.length() };
        turned += (m.dot(e).abs() + off) / (g_mod * j.max(1e-12)) * ds;
        tau_worst = tau_worst.max((m.dot(e).abs() + off) * far / j.max(1e-12));
        let mut best = (0.0f64, (0.0, 0.0));
        for p in &s.pts {
            let st = nn / s.area + p.0 * gu + p.1 * gv;
            let eq = (st * st + 3.0 * tau * tau).sqrt();
            if eq > best.0 {
                best = (eq, *p);
            }
        }
        sig[k] = best.0;
        if best.0 > smax {
            smax = best.0;
            s_at = s.centroid + u * best.1.0 + v * best.1.1;
        }
    }
    if smax > 0.0 && tau_worst / smax > 0.4 {
        return Err("the loads twist it a lot (off its centreline): a bending beam is rough".into());
    }
    let (mut dmax, mut d_k) = (0.0f64, 0usize);
    for (k, wk) in w.iter().enumerate() {
        if slices[k].area > 0.0 && wk.length() > dmax {
            dmax = wk.length();
            d_k = k;
        }
    }
    // (Turned by its loads, what is off its middle goes further than the middle does.)
    let wide = all.iter().map(|p| (p.at - origin - e * proj(p.at)).dot(v).abs()).fold(0.0, f64::max).max(0.5 * slices[k0].depth_along((0.0, 1.0)));
    if dmax > 0.0 && turned * wide * if both { 0.25 } else { 1.0 } > 0.15 * dmax {
        return Err("the loads twist it (they act off the line it would only bend about): a bending beam is rough".into());
    }
    let defl_dir = w[d_k].try_normalized().unwrap_or(u);
    // Buckling of a column: compression along the line.
    let comp = -ext[0].1;
    let bend0 = sig[0];
    let buckling = if comp > 0.0 {
        // The energy form with the first mode of an even column as the shape, each section's own
        // stiffness weighed by the bending there: a thin tip of a cantilever bends little, so it
        // does not set the whole column's load (the least I over the whole length did).
        let turn = if both { 2.0 } else { 0.5 } * std::f64::consts::PI;
        let least: Vec<(f64, f64)> = in_reach.iter().map(|&k| (((ss[k] - ss[in_reach[0]]) / reach).clamp(0.0, 1.0), slices[k].i_min())).filter(|(_, i)| *i > 0.0).collect();
        let imin = least.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
        let slope: f64 = least.iter().map(|(x, _)| (turn / reach * (turn * x).dsin()).powi(2)).sum();
        let give: f64 = least.iter().map(|(x, i)| (turn * x).dcos().powi(2) / (e_mod * i)).sum();
        let pcr = if give > 0.0 { slope / give } else { f64::INFINITY };
        Some((pcr / comp, format!("Euler column {}, {} mm, I from {} mm⁴ up: buckles at {} N against {} N", if both { "fixed at both ends" } else { "fixed at one end, free at the other" }, g(reach), g(imin), g(pcr), g(comp))))
    } else if comp < 0.0 && in_reach.iter().all(|&k| slices[k].area > 0.0 && sig[k] < 2.0 * -comp / slices[k].area) {
        // (Pulled in every fibre.)
        Some((f64::INFINITY, "it is pulled along its length, not pressed: nothing to buckle".to_string()))
    } else {
        None
    };
    let _ = bend0;
    // Section steps: sharp inside corners.
    let corners: Vec<Corner> = steps(&slices, &ss, &sig, mesh, body, origin, e, u, v, reach, ds).into_iter().filter(|c| c.nominal >= 0.05 * smax).collect();
    let shape = describe(&slices[k0], u, v);
    let kind = if both { "beam fixed at both ends" } else { "cantilever beam" };
    let tier = format!("reduced: {kind} {} mm along {}, section {shape}", g(if both { length } else { reach }), super::mat::side_name(e));
    let yld = mat.yield_along(e);
    let mut assumptions = vec![
        "Euler-Bernoulli bending with Timoshenko shear, sections cut from the solid every ".to_string() + &g(ds) + " mm",
        format!("E {} MPa along the beam ({}{})", g(e_mod), mat.m.name, mat.way_note(e).replace(['(', ')'], "")),
        if both { "fully fixed at both held faces".into() } else { "fully fixed at the held face".into() },
        "linear elastic, small deflection; each part on its own".into(),
    ];
    if weight.is_some() {
        assumptions.push("its own weight section by section".into());
    }
    let mut notes = Vec::new();
    if dmax > 0.1 * reach {
        notes.push(format!("deflection {} mm is over a tenth of its {} mm reach: linear theory is off", g(dmax), g(reach)));
    }
    let profile: Vec<(f64, Vec3)> = (0..=n).map(|k| (ss[k], w[k])).collect();
    Ok(Answer {
        tier,
        off: (Some(0.0), Some(0.0)),
        lasts: None,
        lasts_off: None,
        buckling_off: Some(0.0),
        leans: Default::default(),
        fea: false,
        max_defl: dmax,
        defl_at: slices[d_k].centroid,
        defl_dir,
        stress: smax,
        stress_at: s_at,
        stress_dir: e,
        layer_tension: None,
        weakest: None,
        safety: if smax > 0.0 { yld / smax } else { f64::INFINITY },
        safety_why: format!("against {} yield {} MPa along the beam{}", mat.m.name, g(yld), mat.way_note(e)),
        assumptions,
        notes,
        probe: Probe::Beam { origin, e, profile },
        buckling,
        corners,
    })
}

/// Solve a 4×4 system given as an augmented matrix.
fn gauss4(mut a: [[f64; 5]; 4]) -> Option<[f64; 4]> {
    for c in 0..4 {
        let p = (c..4).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-300 {
            return None;
        }
        a.swap(c, p);
        for r in 0..4 {
            if r != c {
                let f = a[r][c] / a[c][c];
                for k in c..5 {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
    }
    Some([a[0][4] / a[0][0], a[1][4] / a[1][1], a[2][4] / a[2][2], a[3][4] / a[3][3]])
}

fn describe(s: &Slice, u: Vec3, v: Vec3) -> String {
    let _ = (u, v);
    format!("{} deep × {} wide, {} mm²", g(s.depth_along((1.0, 0.0))), g(s.depth_along((0.0, 1.0))), g(s.full))
}

/// Steps in the section along the beam: where the depth in the bending direction changes by
/// more than a tenth within a short run, a shoulder with an inside corner. The fillet radius
/// already there is read from how long the change takes.
#[allow(clippy::too_many_arguments)]
fn steps(slices: &[Slice], ss: &[f64], sig: &[f64], mesh: &Mesh, body: &Body, origin: Vec3, e: Vec3, u: Vec3, v: Vec3, reach: f64, ds: f64) -> Vec<Corner> {
    let _ = v;
    let n = slices.len() - 1;
    let d: Vec<f64> = slices.iter().map(|s| if s.area > 0.0 { s.depth_along((1.0, 0.0)) } else { 0.0 }).collect();
    let mut out = Vec::new();
    let mut k = 0;
    while k < n {
        if ss[k] > reach {
            break;
        }
        if d[k] <= 0.0 || d[k + 1] <= 0.0 || (d[k] - d[k + 1]).abs() < 0.02 * d[k].max(d[k + 1]) {
            k += 1;
            continue;
        }
        // A run of change in one direction.
        let shrink = d[k + 1] < d[k];
        let mut j = k + 1;
        while j < n && d[j + 1] > 0.0 && ((d[j + 1] < d[j]) == shrink) && (d[j] - d[j + 1]).abs() >= 0.005 * d[j] {
            j += 1;
        }
        let (big, small) = if shrink { (d[k], d[j]) } else { (d[j], d[k]) };
        if big / small < 1.1 {
            k = j;
            continue;
        }
        // Growing from the held face itself (the bevelled end of a rod held by that end): what is
        // left sharp there is an outside edge, and no shoulder faces the support.
        if !shrink && k == 0 {
            k = j;
            continue;
        }
        let run = ss[j] - ss[k];
        // An abrupt step happens within one station: sharp as printed.
        let mut r_est = if j - k <= 1 { 0.0 } else { (run - ds).max(0.0) };
        // A round there: the radius of the curved faces the cut meets only around the step.
        let local = |a: usize, b: usize| -> Vec<u32> { (a..=b.min(n)).flat_map(|i| slices[i].faces.iter().copied()).collect() };
        let outside: Vec<u32> = local(k.saturating_sub(3), k.saturating_sub(2)).into_iter().chain(local((j + 2).min(n), (j + 3).min(n))).collect();
        let round = local(k, j + 1)
            .into_iter()
            .filter(|f| !outside.contains(f))
            .filter_map(|f| match body.surfaces.get(body.faces.get(f as usize)?.surface.ix())? {
                ploceus_geom::Surface::Cylinder { radius, .. } => Some(*radius),
                ploceus_geom::Surface::Torus { minor, .. } => Some(*minor),
                _ => None,
            })
            .filter(|r| *r < big)
            .fold(0.0f64, f64::max);
        if round > 0.0 {
            r_est = round;
        }
        let sharp = r_est < 0.3;
        let r = if sharp { sharp_radius() } else { r_est };
        let (kt, clamped) = kt_step_bending(big, small, r);
        // The small side, just past the step: its nominal stress.
        let ks = if shrink { (j + 1).min(n) } else { k.saturating_sub(1) };
        let nominal = sig[ks].max(sig[if shrink { j } else { k }]);
        let at_s = if shrink { ss[j] } else { ss[k] };
        // The shoulder face and the member: for the fix line.
        let shoulder = face_facing(mesh, body, origin, e, if shrink { e } else { -e }, at_s, run + 2.0 * ds);
        let member = slices[ks].faces.iter().filter_map(|&f| body.faces.get(f as usize).map(|x| x.tag.feature.clone())).fold(Vec::<(String, usize)>::new(), |mut acc, f| {
            match acc.iter_mut().find(|x| x.0 == f) {
                Some(x) => x.1 += 1,
                None => acc.push((f, 1)),
            }
            acc
        });
        let member = member.into_iter().max_by_key(|x| x.1).map(|x| x.0);
        let at = slices[ks].centroid + u * (0.5 * small);
        let h = (big - small) / 2.0;
        // The fillet that brings Kt to 1.5 or below, within the step and the member.
        let mut fix_r = None;
        for cand in [0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 15.0, 20.0] {
            if cand > h.max(0.5) || cand > small {
                break;
            }
            fix_r = Some(cand);
            if kt_step_bending(big, small, cand).0 <= 1.5 {
                break;
            }
        }
        out.push(Corner { at, big, small, r, sharp, kt, at_least: clamped, nominal, shoulder, member, fix_r: fix_r.map(|fr| (fr, kt_step_bending(big, small, fr).0)) });
        k = j;
    }
    out
}

/// The face (as `feature.role`) whose triangles near station `s` face `dir`.
fn face_facing(mesh: &Mesh, body: &Body, origin: Vec3, e: Vec3, dir: Vec3, s: f64, within: f64) -> Option<String> {
    let mut best: Option<(f64, usize)> = None;
    let mut area: Vec<(usize, f64)> = Vec::new();
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let p = [mesh.positions[t[0] as usize], mesh.positions[t[1] as usize], mesh.positions[t[2] as usize]];
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        let a = n.length() * 0.5;
        if a <= 1e-12 || n.normalized().dot(dir) < 0.95 {
            continue;
        }
        let c = (p[0] + p[1] + p[2]) / 3.0;
        if ((c - origin).dot(e) - s).abs() > within {
            continue;
        }
        match area.iter_mut().find(|x| x.0 == f.ix()) {
            Some(x) => x.1 += a,
            None => area.push((f.ix(), a)),
        }
    }
    for (f, a) in area {
        if best.is_none_or(|b| a > b.0) {
            best = Some((a, f));
        }
    }
    let f = &body.faces[best?.1];
    Some(format!("{}.{}", f.tag.feature, f.tag.role))
}

/// A short text for a corner, for the digest.
pub(crate) fn corner_text(c: &Corner, part: &str, yield_: f64) -> (String, Option<String>) {
    let peak = c.kt * c.nominal;
    let what = match (&c.shoulder, &c.member) {
        (Some(sh), Some(m)) => format!("where `{part}.{m}` meets `{part}.{sh}`"),
        (None, Some(m)) => format!("at the root of `{part}.{m}`"),
        _ => "at a step in its section".to_string(),
    };
    let rtxt = if c.sharp { format!("left sharp (taken as r {} mm, half a nozzle's line)", g(c.r)) } else { format!("a {} mm round", g(c.r)) };
    let mut msg = format!(
        "{what}, {} {}, the section steps from {} to {} mm deep with the inside corner {rtxt}: stress concentration Kt {}{} raises the {} MPa there to about {} MPa{}",
        "near",
        fmt_pt(c.at),
        g(c.big),
        g(c.small),
        if c.at_least { "at least " } else { "" },
        g(c.kt),
        g(c.nominal),
        g(peak),
        if yield_ > 0.0 { format!(" ({}% of yield)", g(100.0 * peak / yield_)) } else { String::new() }
    );
    // A round already as big as the one that would help: nothing more to say.
    let fix_r = c.fix_r.filter(|(r, kt)| *r > c.r * 1.01 && *kt < c.kt - 0.02);
    let fix = match (fix_r, &c.shoulder, &c.member) {
        (Some((r, kt)), Some(sh), Some(m)) => {
            msg += &format!("; a {} mm fillet brings Kt to {} and the stress to about {} MPa", g(r), g(kt), g(kt * c.nominal));
            Some(format!("round the inside corner as the part's last line: `root_round = fillet edges({sh}, {m}) {}` (Kt {} → {}, {} → {} MPa)", g(r), g(c.kt), g(kt), g(peak), g(kt * c.nominal)))
        }
        (Some((r, kt)), _, _) => {
            msg += &format!("; a {} mm fillet brings Kt to {} and the stress to about {} MPa", g(r), g(kt), g(kt * c.nominal));
            Some(format!("round that inside corner with a {} mm fillet (Kt {} → {})", g(r), g(c.kt), g(kt)))
        }
        _ => None,
    };
    (msg, fix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peterson_kt_falls_as_the_fillet_grows() {
        // D/d = 2, r/d = 0.1: about 1.95 (Roark Table 17.1, opposite shoulder fillets).
        let (k, c) = kt_step_bending(2.0, 1.0, 0.1);
        assert!((k - 1.951).abs() < 0.01 && !c, "{k}");
        let mut last = f64::INFINITY;
        for r in [0.05, 0.1, 0.2, 0.3, 0.5] {
            let (k, _) = kt_step_bending(2.0, 1.0, r);
            assert!(k < last, "{r}: {k}");
            last = k;
        }
        // No step, no concentration.
        assert_eq!(kt_step_bending(1.0, 1.0, 0.1).0, 1.0);
    }
}
