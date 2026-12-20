//! Booleans that fail where the shapes touch in a way exact arithmetic cannot settle: a
//! plane lying along a loft's ruling, a cylinder tangent to a face along a line, two circles
//! touching at one point on a shared cap, a curve turning back a hair from an edge. The
//! faces meet without crossing, or cross at an angle too small to follow, and the boolean
//! comes out with edges used once or loops it cannot rebuild.
//!
//! Such a failure is a property of the placement, not of the shapes: moved a hundredth of a
//! millimetre, the same operation builds. So when a boolean fails where a face of each shape
//! is tangent to the other (normals parallel at the place the failure names), the same
//! operation is tried with the second shape moved 0.01 mm along each axis; the first move
//! that builds a valid, watertight solid becomes the fix in the refusal ("move `peg` 0.01 mm
//! along +x: tried, it builds"). The geometry is never changed silently: the refusal says
//! what to change, and that change is known to work. When no small move builds, the
//! original failure stands (it is then a kernel fault to fix, not a placement).

use crate::KernelError;
use crate::topo::Body;
use panda_geom::{Frame, Vec3};

/// The moves tried, smallest first (mm): well under any printer's resolution.
const STEPS: [f64; 2] = [0.01, 0.05];

/// Whether `e` is a boolean failure of the kind a placement causes (as opposed to a
/// refusal already in plain words, or a budget running out).
pub fn placement_failure(e: &KernelError) -> bool {
    let m = &e.message;
    m.starts_with("boolean produced an invalid body") || m.starts_with("could not rebuild face") || m.starts_with("could not ")
}

/// The name a refusal uses for a body: its feature (from its faces' tags).
fn feature_of(b: &Body) -> String {
    b.faces.first().map(|f| f.tag.feature.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| "the second shape".to_string())
}

/// Where the failure happened, if its message says ("near Vec3 { x, y, z }").
fn place_in(m: &str) -> Option<Vec3> {
    let i = m.find("near Vec3 {")?;
    let rest = &m[i + "near Vec3 {".len()..];
    let end = rest.find('}')?;
    let nums: Vec<f64> = rest[..end].split(',').filter_map(|kv| kv.split(':').nth(1)?.trim().parse().ok()).collect();
    (nums.len() == 3).then(|| Vec3 { x: nums[0], y: nums[1], z: nums[2] })
}

/// The faces of `b` passing within 1e-3 mm of `p` (on their surface, inside their edges'
/// box), with their unit normal there.
fn faces_at(b: &Body, p: Vec3) -> Vec<(String, Vec3)> {
    let mut out: Vec<(String, Vec3)> = Vec::new();
    for (i, f) in b.faces.iter().enumerate() {
        let s = b.surface_of(crate::topo::FaceId(i as u32));
        let uv = s.project(p);
        if s.eval(uv.x, uv.y).distance(p) > 1e-3 {
            continue;
        }
        let (mut lo, mut hi) = (Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY }, Vec3 { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY, z: f64::NEG_INFINITY });
        for &l in &f.loops {
            for &c in &b.loops[l.ix()].coedges {
                let e = &b.edges[b.coedges[c.ix()].edge.ix()];
                let (q, r) = e.curve.bounds(e.t0, e.t1);
                lo = lo.min(q);
                hi = hi.max(r);
            }
        }
        let g = 1e-3;
        let inside = p.x >= lo.x - g && p.x <= hi.x + g && p.y >= lo.y - g && p.y <= hi.y + g && p.z >= lo.z - g && p.z <= hi.z + g;
        let name = f.tag.to_string();
        if (inside || f.loops.is_empty()) && !out.iter().any(|o| o.0 == name) {
            out.push((name, s.normal(uv.x, uv.y)));
        }
    }
    out
}

/// Normals closer than this (sine of the angle) count as tangent: about 0.06 degrees.
const TANGENT: f64 = 1e-3;

/// Where boolean failure `e` happened, when a face of `a` and a face of `b` are tangent (or
/// flush) there: the place and the faces through it.
fn tangent_contact(a: &Body, b: &Body, e: &KernelError) -> Option<(Vec3, Vec<String>)> {
    let p = place_in(&e.message)?;
    let (fa, fb) = (faces_at(a, p), faces_at(b, p));
    let tangent = fa.iter().any(|x| fb.iter().any(|y| x.1.cross(y.1).length() <= TANGENT));
    tangent.then(|| (p, fa.into_iter().chain(fb).map(|f| f.0).collect()))
}

/// The refusal for boolean failure `e` between `a` and `b`, when it happened where a face of
/// each is tangent to the other and moving `b` a hair makes `run` (the same operation, on
/// `a` and a moved `b`) build a valid, watertight solid: None otherwise (the failure is then
/// the kernel's, and stands).
pub fn refusal(a: &Body, b: &Body, e: &KernelError, run: &dyn Fn(&Body) -> Result<Body, KernelError>) -> Option<KernelError> {
    if !placement_failure(e) || a.faces.is_empty() || b.faces.is_empty() {
        return None;
    }
    let (p, faces) = tangent_contact(a, b, e)?;
    let dirs: [(Vec3, &str); 6] = [
        (Vec3::X, "+x"),
        (Vec3 { x: -1.0, y: 0.0, z: 0.0 }, "-x"),
        (Vec3::Y, "+y"),
        (Vec3 { x: 0.0, y: -1.0, z: 0.0 }, "-y"),
        (Vec3::Z, "+z"),
        (Vec3 { x: 0.0, y: 0.0, z: -1.0 }, "-z"),
    ];
    for step in STEPS {
        for (d, name) in dirs {
            if crate::budget::guard("trying a small move of a boolean's shape").is_err() {
                return None;
            }
            let moved = b.placed(&Frame::WORLD.offset(d * step));
            let Ok(r) = run(&moved) else { continue };
            if !crate::check::check(&r).is_valid() || !crate::tessellate(&r, &crate::MeshParams::default()).is_watertight() {
                continue;
            }
            let feature = feature_of(b);
            return Some(
                KernelError::new(format!(
                    "the shapes touch near ({:.3}, {:.3}, {:.3}) ({}) without crossing: faces tangent there, which the kernel cannot settle exactly",
                    p.x,
                    p.y,
                    p.z,
                    faces.join(", ")
                ))
                .hint(format!(
                    "move `{feature}` {step} mm along {name} (tried: it then builds), or make the touching faces either meet exactly flush or cross by at least 0.05 mm"
                )),
            );
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_place_from_a_message() {
        let m = "could not rebuild face a.side: edges cross without a shared vertex near Vec3 { x: -7.5, y: 7.5, z: 7.25 }";
        assert_eq!(place_in(m), Some(Vec3 { x: -7.5, y: 7.5, z: 7.25 }));
        assert_eq!(place_in("boolean produced an invalid body: edge 1 is used by 1 coedges"), None);
    }

    #[test]
    fn only_placement_failures_are_retried() {
        assert!(placement_failure(&KernelError::new("boolean produced an invalid body: edge 3 is used by 1 coedges")));
        assert!(placement_failure(&KernelError::new("could not rebuild face b.top: a hole lies outside every boundary")));
        assert!(!placement_failure(&KernelError::new("the result is empty")));
        assert!(!placement_failure(&KernelError::new("the shapes nearly touch: a.side and b.side are 1e-5 mm apart")));
    }
}
