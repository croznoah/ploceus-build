//! A shell whose wall thickness follows a straight law across the part: `t(p) = a + b (d·p)`,
//! from `t0` at the part's lowest point along `d` to `t1` at its highest (`shell 2..4 along z`).
//! Each wall varies continuously across its face, measured square to the face from each of
//! its points. Moving the points of a flat face by `-n t(p)` is an affine map, so the inside
//! face is a plane again (tilted); a cylinder or cone whose axis runs along `d` moves onto a
//! cone. The inside is the body with every face moved onto its moved surface
//! (`offset::offset_onto`), and the shell is the body less the inside.

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::boolean::{BoolOp, boolean_strict as boolean};
use crate::topo::{Body, FaceId, Tag};
use ploceus_geom::{Frame, Surface, Vec3};

/// The law: thickness at a point.
#[derive(Clone, Copy, Debug)]
pub struct Law {
    pub dir: Vec3,
    pub a: f64,
    pub b: f64,
}

impl Law {
    /// From `t0` at the lowest point of `body` along `dir` to `t1` at the highest.
    pub fn across(body: &Body, dir: Vec3, t0: f64, t1: f64) -> Result<Law, KernelError> {
        let dir = dir.normalized();
        let (lo, hi) = body.bounds().ok_or_else(|| KernelError::new("there is no body to shell"))?;
        let corners = [lo, hi, Vec3 { x: lo.x, y: lo.y, z: hi.z }, Vec3 { x: lo.x, y: hi.y, z: lo.z }, Vec3 { x: hi.x, y: lo.y, z: lo.z }, Vec3 { x: hi.x, y: hi.y, z: lo.z }, Vec3 { x: hi.x, y: lo.y, z: hi.z }, Vec3 { x: lo.x, y: hi.y, z: hi.z }];
        let (s0, s1) = corners.iter().map(|c| c.dot(dir)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| (a.min(s), b.max(s)));
        if !(s1 - s0 > 1e-9) {
            return Err(KernelError::new("the part has no length along the law's direction"));
        }
        let b = (t1 - t0) / (s1 - s0);
        Ok(Law { dir, a: t0 - b * s0, b })
    }
    pub fn at(&self, p: Vec3) -> f64 {
        self.a + self.b * self.dir.dot(p)
    }
}

/// Surface `s` (outward normal `n` = its natural normal flipped when `!sense`) with each point
/// moved by `-n t(p)`. Planes and cylinders or cones round an axis along the law.
fn moved(s: &Surface, sense: bool, law: &Law) -> Result<Surface, KernelError> {
    let sg = if sense { 1.0 } else { -1.0 };
    match s {
        Surface::Plane { frame } => {
            let n = frame.z * sg;
            // p -> p - n (a + b d·p): an affine map; a plane goes to a plane.
            let map = |p: Vec3| p - n * law.at(p);
            let lin = |v: Vec3| v - n * (law.b * law.dir.dot(v));
            let (o, x, y) = (map(frame.origin), lin(frame.x), lin(frame.y));
            let z = x.cross(y);
            if z.length() < 1e-9 {
                return Err(KernelError::new("the wall thickness changes so fast that a face folds over").kind(crate::FaultKind::Folds));
            }
            let z = z.normalized();
            // The natural normal keeps its side of the face.
            let z = if z.dot(frame.z) < 0.0 { -z } else { z };
            Ok(Surface::Plane { frame: Frame::new(o, z, x.normalized()) })
        }
        Surface::Cylinder { frame, radius } | Surface::Cone { frame, radius, .. } => {
            if frame.z.cross(law.dir).length() > 1e-9 {
                return Err(KernelError::new("a round face whose axis does not run along the law: its inside would not be round").kind(crate::FaultKind::LawOffAxis).hint("run the law along the round face's axis, or give the shell one thickness"));
            }
            let slope = match s {
                Surface::Cone { half_angle, .. } => half_angle.dtan(),
                _ => 0.0,
            };
            // A point at height h, radius r(h) = radius + slope h, moves by -t(h) along the
            // outward normal (sg (1, -slope) / sqrt(1 + slope²) in radius and height): both
            // linear in h, so the moved points lie on a line in (radius, height), a cone.
            let ca = 1.0 / (1.0 + slope * slope).sqrt();
            let t_at = |h: f64| law.at(frame.origin + frame.z * h);
            let at = |h: f64| (radius + slope * h - sg * t_at(h) * ca, h + sg * t_at(h) * slope * ca);
            let ((ra, ha), (rb, hb)) = (at(0.0), at(1.0));
            let k = (rb - ra) / (hb - ha);
            let r0 = ra - k * ha;
            let r1 = r0 + k;
            if r0 <= 1e-9 && r1 <= 1e-9 {
                return Err(KernelError::new("the walls are thicker than a round face's radius"));
            }
            if k.abs() < 1e-12 {
                return Ok(Surface::Cylinder { frame: *frame, radius: r0 });
            }
            Ok(Surface::Cone { frame: *frame, radius: r0, half_angle: k.datan() })
        }
        _ => Err(KernelError::new("only flat faces and round faces along the law take a varying wall so far").hint("give the shell one thickness (`shell <faces> 3`), or `with` a thickness per face")),
    }
}

/// Hollow `b` with walls following `law`; the faces in `open` are removed. The inside faces
/// are tagged `<feature>.<role>` after the outside face they follow (`bottom` as `floor`,
/// `top` as `ceiling`).
pub fn shell_law(b: &Body, law: &Law, open: &[FaceId], feature: &str) -> Result<Body, KernelError> {
    crate::budget::guard("hollowing with a varying wall")?;
    let mut surfs = Vec::with_capacity(b.faces.len());
    for (i, f) in b.faces.iter().enumerate() {
        let s = b.surface_of(FaceId(i as u32));
        surfs.push(if open.contains(&FaceId(i as u32)) {
            // The inside runs out through an open face.
            crate::offset::offset_surface(s, if f.sense { 1.0 } else { -1.0 })?
        } else {
            moved(s, f.sense, law).map_err(|e| {
                let m = format!("{} ({})", e.message, f.tag);
                e.reworded(m).op(crate::FaultOp::Shell).stage(crate::Stage::OffsetFace).entity(crate::fault::tag_entity(&f.tag, Some(s), "face"))
            })?
        });
    }
    let mut inner = crate::offset::offset_onto(b, surfs)?;
    for f in &mut inner.faces {
        let role = match f.tag.role.as_str() {
            "bottom" => "floor".to_string(),
            "top" => "ceiling".to_string(),
            r => r.to_string(),
        };
        f.tag = Tag { feature: feature.to_string(), role, instance: f.tag.instance };
        f.merged.clear();
    }
    let out = boolean(b, &inner, BoolOp::Subtract)?;
    Ok(out)
}
