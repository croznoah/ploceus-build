//! How well an added feature is joined to the part: a tilted plate that meets a wall only
//! along an edge passes as one solid but snaps off at the first knock once printed.
//!
//! The joint's outline is the new edges between the added shape's faces and the rest; its
//! area is the body's surface the shape covered (A_body - (A_result - A_shape_kept), over the
//! faces the joint runs over: the face it sits on, or the opening where it is sunk in). Their ratio gives the joint's width (2·area /
//! outline: the strip's width for a long joint, half the width for a round or square one),
//! compared with the shape's own thickness (2·volume / area, likewise).

use panda_geom::Vec3;
use panda_geom::Surface;
use std::collections::HashMap;
use panda_kernel::{Body, EdgeId, FaceId, MassProps, Tag, face_area_centroid};

pub(crate) struct Joint {
    /// "along an edge" or "over a sliver".
    pub how: &'static str,
    /// Width of the joint, mm (rounded).
    pub width: f64,
    /// Thickness of the added shape, mm (rounded).
    pub thick: f64,
}

/// Length of an edge, from points along it.
fn edge_length(b: &Body, e: EdgeId) -> f64 {
    let ed = &b.edges[e.ix()];
    const N: usize = 16;
    let mut prev: Option<Vec3> = None;
    let mut len = 0.0;
    for k in 0..=N {
        let t = ed.t0 + (ed.t1 - ed.t0) * k as f64 / N as f64;
        let p = ed.curve.eval(t);
        if let Some(q) = prev {
            len += (p - q).length();
        }
        prev = Some(p);
    }
    len
}

/// A joint narrower than this share of the added shape's thickness is a sliver.
const SHARE: f64 = 1.0 / 3.0;

/// The joint of a shape (`mt`: its size) just added to `body` as feature `name`, giving
/// `result`, if it is a line or a sliver: narrower than a third of the shape's thickness.
/// `None` for a sound joint, or one that is not a joint at all (a shape left apart, W0511).
pub(crate) fn barely_joined(mt: &MassProps, body: &Body, result: &Body, name: &str) -> Option<Joint> {
    if mt.area <= 0.0 || mt.volume <= 0.0 || result.shells.len() > body.shells.len() {
        return None;
    }
    let thick = 2.0 * mt.volume / mt.area;
    let ours = |f: FaceId| result.faces[f.ix()].tag.feature == name;
    // Slivers come from flat and round shapes set at an angle; a swept, lofted or toroidal
    // shape's faces cost too much to measure on every build.
    let costly = |b: &Body, f: usize| matches!(b.surfaces[b.faces[f].surface.ix()], Surface::Spline(_) | Surface::Torus { .. });
    if (0..result.faces.len()).any(|f| result.faces[f].tag.feature == name && costly(result, f)) {
        return None;
    }
    let mut kept = 0.0;
    for (i, f) in result.faces.iter().enumerate() {
        if f.tag.feature == name {
            kept += face_area_centroid(result, FaceId(i as u32)).0.abs();
        }
    }
    let mut outline = 0.0;
    // The body's faces the joint runs over, by their tags.
    let mut touched: Vec<&Tag> = Vec::new();
    for (i, uses) in result.edge_uses().iter().enumerate() {
        let e = EdgeId(i as u32);
        let fs: Vec<FaceId> = uses.iter().map(|c| result.face_of_coedge(*c)).collect();
        let (Some(a), Some(b)) = (fs.iter().find(|f| ours(**f)), fs.iter().find(|f| !ours(**f))) else { continue };
        let tb = &result.faces[b.ix()].tag;
        if !touched.contains(&tb) {
            touched.push(tb);
        }
        // A seam between the shape's face and a face it is flush with (a tab level with the
        // part's bottom) is not an edge of the joint.
        let ed = &result.edges[i];
        let mid = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
        let flush = match (result.surface_of(*a).implicit(mid), result.surface_of(*b).implicit(mid)) {
            (Some((_, ga)), Some((_, gb))) => ga.normalized().dot(gb.normalized()).abs() > 1.0 - 1e-6,
            _ => false,
        };
        if !flush {
            outline += edge_length(result, e);
        }
    }
    if outline <= 0.0 {
        return None;
    }
    // First the shape's own surface it lost: at least the joint's area (more where sunk in:
    // a corner poked 0.3 mm into a wall loses twice its joint). Most joints are plainly sound
    // by that measure and cost nothing more.
    let lost = (mt.area - kept).max(0.0);
    if 2.0 * lost / outline >= thick {
        return None;
    }
    // The body's surface it covered: the joint itself. Only faces whose tags the joint runs
    // over, or that the union removed or split, can have changed.
    let mut counts: HashMap<&Tag, (usize, usize)> = HashMap::new();
    for f in &body.faces {
        counts.entry(&f.tag).or_default().0 += 1;
    }
    for f in &result.faces {
        counts.entry(&f.tag).or_default().1 += 1;
    }
    for f in &body.faces {
        if counts[&f.tag].0 != counts[&f.tag].1 && !touched.contains(&&f.tag) {
            touched.push(&f.tag);
        }
    }
    let area_of = |b: &Body| -> Option<f64> {
        let mut a = 0.0;
        for (i, f) in b.faces.iter().enumerate() {
            if touched.contains(&&f.tag) {
                if costly(b, i) {
                    return None;
                }
                a += face_area_centroid(b, FaceId(i as u32)).0.abs();
            }
        }
        Some(a)
    };
    let (Some(before), Some(after)) = (area_of(body), area_of(result)) else { return None };
    let covered = before - after;
    let width = 2.0 * covered.max(0.0) / outline;
    if std::env::var("PANDA_JOINT_DEBUG").is_ok() {
        eprintln!("JOINT {name} width {width:.3} thick {thick:.3} covered {covered:.2} lost {lost:.2} outline {outline:.2}");
    }
    if width >= SHARE * thick {
        return None;
    }
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    Some(Joint { how: if width < 0.05 { "along an edge" } else { "over a sliver" }, width: r2(width), thick: r2(thick) })
}

/// Where feature `name` (its shape `tool`, combined with `body` by `op` into `result`)
/// leaves solids of the part touching only along a line or at a point: zero thickness there
/// (the kernel keeps the two as separate shells). The warning's message and its fix: a move of
/// the shape that was tried and leaves no such contact.
pub(crate) fn zero_thickness(body: &Body, tool: &Body, result: &Body, name: &str, part: &str, op: panda_kernel::BoolOp) -> Option<(String, String)> {
    if result.shells.len() < 2 {
        return None;
    }
    let ours = |c: &panda_kernel::Contact| c.faces.0.feature == name || c.faces.1.feature == name;
    let cs: Vec<panda_kernel::Contact> = panda_kernel::contacts(result).into_iter().filter(|c| ours(c)).collect();
    let c = cs.iter().find(|c| c.line).or(cs.first())?;
    let r = |x: f64| if x.abs() < 5e-4 { 0.0 } else { (x * 1000.0).round() / 1000.0 };
    let at = format!("({}, {}, {})", r(c.at.x), r(c.at.y), r(c.at.z));
    let how = if c.line { "along a line" } else { "at a single point" };
    let cutting = op == panda_kernel::BoolOp::Subtract;
    let message = if cutting {
        format!("`{name}` leaves `{part}` with solids touching only {how} near {at}: zero thickness there, so it prints as separate pieces or with a crack")
    } else {
        format!("`{name}` meets the rest of `{part}` only {how} near {at}: zero thickness there, so it prints as a separate piece or snaps off")
    };
    // A move of the shape that leaves no zero-thickness contact (tried here).
    let dirs = [(Vec3::X, "+x"), (-Vec3::X, "-x"), (Vec3::Y, "+y"), (-Vec3::Y, "-y"), (Vec3::Z, "+z"), (-Vec3::Z, "-z")];
    // Toward the contact first (into the part, for an added shape), then the rest.
    let centre = tool.bounds().map(|(lo, hi)| (lo + hi) * 0.5).unwrap_or(c.at);
    let mut order: Vec<(Vec3, &str)> = dirs.to_vec();
    order.sort_by(|a, b| (b.0.dot(c.at - centre)).total_cmp(&a.0.dot(c.at - centre)));
    for step in [0.2, 0.5] {
        for &(d, dn) in &order {
            if panda_kernel::budget::guard("trying a move that clears a zero-thickness contact").is_err() {
                break;
            }
            let moved = tool.placed(&panda_geom::Frame::WORLD.offset(d * step));
            let Ok(r) = panda_kernel::feature_boolean(body, &moved, op) else { continue };
            if !panda_kernel::check(&r).is_valid() || panda_kernel::contacts(&r).iter().any(|c| ours(c)) {
                continue;
            }
            // An added shape must then join the part (no more pieces than before).
            if !cutting && r.shells.len() > body.shells.len() {
                continue;
            }
            let then = if cutting { "no wall of zero thickness is left" } else { "it then joins the part as one solid" };
            return Some((message, format!("move `{name}` {step} mm along {dn} (tried: {then}), or make it overlap what it touches by 0.2 mm or more, or stand clear by 0.2 mm or more")));
        }
    }
    Some((message, if cutting { "make the cut smaller, or larger so it breaks through, by 0.2 mm or more" } else { "sink it 0.2 mm or more into what it should join, or leave a gap of 0.2 mm or more" }.to_string()))
}
