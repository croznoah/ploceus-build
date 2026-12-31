//! Plates and pressure vessels found from the geometry (TODO 7.S2): a thin flat part held all
//! round its edge and pushed on its face (a lid, a wall, a window), and a hollow round part
//! with a pressure on its whole inside (a tank, a bottle, a pipe), with flat ends counted as
//! clamped discs. Anything else is not a clean case and goes to FEA.

use super::{Answer, Probe, SimMat, g};
use crate::loads::{LoadCase, LoadKind};
use ploceus_geom::{Surface, Vec3};
use ploceus_kernel::{Body, FaceId, Mesh};
use ploceus_sim::reduced::{Edges, Plate, PlateShape, PressureShell, ShellKind, principal_extents};

/// A thin plate held round its edge, loaded across its face.
pub(crate) fn plate(pm: &crate::PartModel, body: &Body, mesh: &Mesh, case: &LoadCase, mat: &SimMat) -> Result<Answer, String> {
    let _ = body;
    let (axes, ext) = principal_extents(&mesh.positions);
    let (l, w, t) = (ext[0], ext[1], ext[2]);
    let nrm = axes[2];
    if !(t > 0.0 && l / t >= 8.0 && w / t >= 8.0) {
        return Err(format!("{} × {} × {} mm is not a thin plate (8 times wider than thick)", g(l), g(w), g(t)));
    }
    let loads: Vec<_> = case.loads.iter().filter(|x| x.part == pm.name).collect();
    if case.supports.iter().any(|s| s.part == pm.name && !s.faces.stretches.is_empty()) || loads.iter().any(|l| l.faces.as_ref().is_some_and(|f| !f.stretches.is_empty())) {
        return Err("only a stretch of its faces is held or pushed on (`within`)".into());
    }
    if loads.is_empty() {
        return Err("nothing loads it in this case".into());
    }
    mat.even_across(nrm)?;
    let bends = super::mat::wall_of(&mat.core, nrm, t).0;
    let mut force = 0.0;
    let mut face_area = 0.0f64;
    for x in &loads {
        let f = x.faces.as_ref().filter(|_| x.spread || x.kind == LoadKind::Pressure).ok_or_else(|| format!("`{}` acts at a point: a plate formula takes a load spread over its face", x.text))?;
        if f.normal.dot(nrm).abs() < 0.98 {
            return Err(format!("`{}` is not on the plate's face", x.text));
        }
        face_area = face_area.max(f.area);
        let r = x.resultant();
        if r.dot(nrm).abs() < 0.98 * r.length() {
            return Err(format!("`{}` does not push straight across the plate", x.text));
        }
        force += r.dot(nrm);
    }
    if case.gravity.as_ref().is_some_and(|gv| gv.parts.iter().any(|p| p.0 == pm.name)) {
        // Its own weight across it, as a pressure.
        let gv = case.gravity.as_ref().unwrap();
        let mass = gv.parts.iter().find(|p| p.0 == pm.name).map_or(0.0, |p| p.1);
        force += (gv.accel * mass).dot(nrm);
    }
    // Held all round its edge.
    let edge_area: f64 = mesh
        .triangles
        .iter()
        .map(|tr| {
            let p = [mesh.positions[tr[0] as usize], mesh.positions[tr[1] as usize], mesh.positions[tr[2] as usize]];
            let n = (p[1] - p[0]).cross(p[2] - p[0]);
            if n.length() > 0.0 && n.normalized().dot(nrm).abs() < 0.1 { n.length() * 0.5 } else { 0.0 }
        })
        .sum();
    let mut held = 0.0;
    for s in case.supports.iter().filter(|s| s.part == pm.name) {
        if s.faces.normals.iter().any(|n| n.dot(nrm).abs() > 0.1) {
            return Err(format!("it is held by `{}`, which is not its edge: a plate formula needs it held round the edge", s.what));
        }
        held += s.faces.area;
    }
    if held < 0.85 * edge_area {
        return Err(format!("it is held on {}% of its edge: a plate formula needs it held all round", g(100.0 * held / edge_area.max(1e-9))));
    }
    let shape = if face_area >= 0.95 * l * w {
        PlateShape::Rect { a: l, b: w }
    } else if (l - w).abs() < 0.03 * l && (face_area - std::f64::consts::PI * l * l / 4.0).abs() < 0.05 * face_area {
        PlateShape::Circle { d: l }
    } else {
        return Err("its outline is neither a rectangle nor a circle".into());
    };
    let q = force.abs() / face_area.max(1e-9);
    let in_plane = axes[1];
    let e = mat.e_along(in_plane);
    let mut r = Plate { shape, thickness: t, e: e * bends, poisson: mat.m.poisson, edges: Edges::Clamped, pressure: q }.solve()?;
    // (The stress is its solid faces'.)
    r.max_stress /= bends;
    let mid = mesh.positions.iter().fold(Vec3::ZERO, |a, p| a + *p) / mesh.positions.len().max(1) as f64;
    let centre = {
        let c = mid;
        let lo = mesh.positions.iter().map(|p| (*p - c).dot(axes[0])).fold(f64::INFINITY, f64::min);
        let hi = mesh.positions.iter().map(|p| (*p - c).dot(axes[0])).fold(f64::NEG_INFINITY, f64::max);
        let lo2 = mesh.positions.iter().map(|p| (*p - c).dot(axes[1])).fold(f64::INFINITY, f64::min);
        let hi2 = mesh.positions.iter().map(|p| (*p - c).dot(axes[1])).fold(f64::NEG_INFINITY, f64::max);
        c + axes[0] * (0.5 * (lo + hi)) + axes[1] * (0.5 * (lo2 + hi2))
    };
    let stress_at = match shape {
        PlateShape::Rect { .. } => centre + axes[1] * (w / 2.0),
        PlateShape::Circle { .. } => centre + axes[0] * (l / 2.0),
    };
    let dir = -nrm * force.signum();
    let yld = mat.yield_along(in_plane);
    let mut assumptions = r.assumptions.clone();
    assumptions.push(format!("E {} MPa in the plate's plane ({})", g(e), mat.m.name));
    Ok(Answer {
        tier: format!("reduced: {}", r.facts()[0].split(':').next().unwrap_or("plate")),
        off: (Some(0.0), Some(0.0)),
        lasts: None,
        lasts_off: None,
        buckling_off: Some(0.0),
        leans: Default::default(),
        fea: false,
        max_defl: r.max_deflection,
        defl_at: centre,
        defl_dir: dir,
        stress: r.max_stress,
        stress_at,
        stress_dir: in_plane,
        layer_tension: None,
        weakest: None,
        safety: yld / r.max_stress.max(1e-12),
        safety_why: format!("against {} yield {} MPa in the plate's plane", mat.m.name, g(yld)),
        assumptions,
        notes: r.warnings.clone(),
        probe: Probe::Max,
        buckling: None,
        corners: Vec::new(),
    })
}

/// A round hollow part with a pressure over its whole inside.
pub(crate) fn vessel(pm: &crate::PartModel, body: &Body, case: &LoadCase, mat: &SimMat) -> Result<Answer, String> {
    let loads: Vec<_> = case.loads.iter().filter(|x| x.part == pm.name).collect();
    if case.supports.iter().any(|s| s.part == pm.name && !s.faces.stretches.is_empty()) || loads.iter().any(|l| l.faces.as_ref().is_some_and(|f| !f.stretches.is_empty())) {
        return Err("only a stretch of its faces is held or pushed on (`within`)".into());
    }
    if loads.is_empty() || loads.iter().any(|x| x.kind != LoadKind::Pressure) || loads.len() > 1 {
        return Err("not one pressure on its inside".into());
    }
    let l = loads[0];
    let p = l.magnitude;
    let f = l.faces.as_ref().ok_or("no faces")?;
    let mut faces: Vec<usize> = f.face_of.clone();
    faces.sort();
    faces.dedup();
    let surf = |i: usize| body.surface_of(FaceId(i as u32)).clone();
    // The round inside: one cylinder or sphere radius.
    let mut round: Option<Surface> = None;
    let mut caps: Vec<usize> = Vec::new();
    for &i in &faces {
        match surf(i) {
            s @ (Surface::Cylinder { .. } | Surface::Sphere { .. }) => {
                if let Some(r0) = &round
                    && radius(r0) != radius(&s)
                {
                    return Err("its inside is not one round bore".into());
                }
                round = Some(s);
            }
            Surface::Plane { .. } => caps.push(i),
            _ => return Err("its inside is not round".into()),
        }
    }
    let round = round.ok_or("the pressure is not on a round bore")?;
    // A port in the wall takes the hoop stress of what it cuts: three times it at its edge. The wall is
    // whole when its faces end only square across it.
    let whole = |s: &Surface| {
        let of = |i: usize| match (s, &surf(i)) {
            (Surface::Cylinder { frame: a, radius: r }, Surface::Cylinder { frame: b, radius: q }) => (r - q).abs() < 1e-6 && a.z.cross(b.z).length() < 1e-6 && (b.origin - a.origin).cross(a.z).length() < 1e-4,
            (Surface::Sphere { frame: a, radius: r }, Surface::Sphere { frame: b, radius: q }) => (r - q).abs() < 1e-6 && (b.origin - a.origin).length() < 1e-4,
            _ => false,
        };
        (0..body.edges.len()).all(|e| {
            let sides = body.edge_faces(ploceus_kernel::EdgeId(e as u32));
            let on = sides.iter().filter(|f| of(f.ix())).count();
            if on == 0 || on == sides.len() {
                return true;
            }
            let Surface::Cylinder { frame, .. } = s else { return false };
            let c = &body.edges[e];
            let at = |t: f64| (c.curve.eval(c.t0 + (c.t1 - c.t0) * t) - frame.origin).dot(frame.z);
            [0.25, 0.5, 0.75, 1.0].iter().all(|t| (at(*t) - at(0.0)).abs() < 1e-3)
        })
    };
    if !whole(&round) {
        return Err("its round wall has an opening in it, and the stress gathers at its edge".into());
    }
    // Balanced: the pressure covers the whole inside.
    let ri = radius(&round);
    if l.resultant().length() > 0.05 * p * std::f64::consts::PI * ri * ri {
        return Err("the pressure does not cover a closed inside (it does not balance)".into());
    }
    let (kind, ro) = match &round {
        Surface::Cylinder { frame, radius } => {
            let ro = body
                .surfaces
                .iter()
                .filter_map(|s| match s {
                    Surface::Cylinder { frame: f2, radius: r2 } if *r2 > radius + 1e-6 && f2.z.cross(frame.z).length() < 1e-6 && (f2.origin - frame.origin).cross(frame.z).length() < 1e-4 => Some(*r2),
                    _ => None,
                })
                .fold(f64::INFINITY, f64::min);
            (if caps.is_empty() { ShellKind::OpenCylinder } else { ShellKind::ClosedCylinder }, ro)
        }
        Surface::Sphere { frame, radius } => {
            let ro = body
                .surfaces
                .iter()
                .filter_map(|s| match s {
                    Surface::Sphere { frame: f2, radius: r2 } if *r2 > radius + 1e-6 && (f2.origin - frame.origin).length() < 1e-4 => Some(*r2),
                    _ => None,
                })
                .fold(f64::INFINITY, f64::min);
            (ShellKind::Sphere, ro)
        }
        _ => unreachable!(),
    };
    if !ro.is_finite() {
        return Err("no round outside around the bore to make its wall".into());
    }
    let wall = ro - ri;
    let e = mat.e_along(Vec3::X.cross(mat.up).try_normalized().unwrap_or(Vec3::X));
    let mut sh = PressureShell { kind, inner_radius: ri, wall, e, poisson: mat.m.poisson, pressure: p }.solve()?;
    // A wall thick enough to have infill in it: solid inside and out. (Along the bore its layers
    // may be the walls or the tops: the thinner.)
    if let Some((c, w)) = mat.core.map(|c| (c, c.sides.min(c.flats))).filter(|(_, w)| wall > 2.0 * w + 1e-6) {
        let (hoop, grows) = ploceus_sim::infill::bore(ri, ro, w, c.stiff, mat.m.poisson, kind == ShellKind::Sphere);
        let ring = |a: f64, b: f64| b * b - a * a;
        let along = ring(ri, ro) / (ring(ri, ro) - (1.0 - c.stiff) * ring(ri + w, ro - w));
        let more = if kind == ShellKind::ClosedCylinder { hoop.max(along) } else { hoop };
        for s in [&mut sh.hoop_stress, &mut sh.axial_stress] {
            *s *= more;
        }
        sh.radial_growth *= grows;
    }
    let bore_pt = f.nearest(f.centroid + f.centroid.cross(Vec3::Z).try_normalized().unwrap_or(Vec3::X) * (2.0 * ri + 1.0));
    let (mut stress, mut stress_at, mut what) = (sh.max_stress(), bore_pt, format!("hoop stress {} MPa at the bore", g(sh.hoop_stress)));
    let (mut defl, mut defl_at) = (sh.radial_growth, bore_pt);
    let mut assumptions = sh.assumptions.clone();
    // Flat ends: clamped discs under the pressure.
    for c in &caps {
        let (a, ctr) = ploceus_kernel::face_area_centroid(body, FaceId(*c as u32));
        let Surface::Plane { frame } = surf(*c) else { continue };
        let n_out = if body.faces[*c].sense { frame.z } else { -frame.z };
        // Into the material: against the face's outward normal (which points into the hollow).
        let hits: Vec<f64> = ploceus_kernel::ray_hits(body, ctr - n_out * 1e-6, -n_out).into_iter().map(|h| h.0).filter(|t| *t > 1e-5).collect();
        let Some(tc) = hits.iter().cloned().reduce(f64::min) else { continue };
        let d = 2.0 * (a.abs() / std::f64::consts::PI).sqrt();
        let bends = super::mat::wall_of(&mat.core, n_out, tc).0;
        let mut pr = Plate { shape: PlateShape::Circle { d }, thickness: tc, e: e * bends, poisson: mat.m.poisson, edges: Edges::Clamped, pressure: p }.solve()?;
        pr.max_stress /= bends;
        if pr.max_stress > stress {
            stress = pr.max_stress;
            stress_at = ctr + frame.x * (d / 2.0) - n_out * 0.0;
            what = format!("bending at the rim of the flat end ⌀{} × {} mm: {} MPa", g(d), g(tc), g(pr.max_stress));
        }
        if pr.max_deflection > defl {
            defl = pr.max_deflection;
            defl_at = ctr;
        }
        assumptions.push(format!("flat end ⌀{} × {} mm as a clamped disc (Roark)", g(d), g(tc)));
    }
    let yld = mat.yield_along(Vec3::X.cross(mat.up).try_normalized().unwrap_or(Vec3::X));
    Ok(Answer {
        tier: format!("reduced: pressure vessel, {}", sh.facts()[0].split(':').next().unwrap_or("shell")),
        off: (Some(0.0), Some(0.0)),
        lasts: None,
        lasts_off: None,
        buckling_off: Some(0.0),
        leans: Default::default(),
        fea: false,
        max_defl: defl,
        defl_at,
        defl_dir: Vec3::ZERO,
        stress,
        stress_at,
        stress_dir: Vec3::X.cross(mat.up).try_normalized().unwrap_or(Vec3::X),
        layer_tension: None,
        weakest: None,
        safety: yld / stress.max(1e-12),
        safety_why: format!("against {} yield {} MPa ({what})", mat.m.name, g(yld)),
        assumptions,
        notes: Vec::new(),
        probe: Probe::Max,
        buckling: None,
        corners: Vec::new(),
    })
}

fn radius(s: &Surface) -> f64 {
    match s {
        Surface::Cylinder { radius, .. } | Surface::Sphere { radius, .. } => (radius * 1e6).round() / 1e6,
        _ => 0.0,
    }
}
