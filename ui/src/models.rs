//! Meshes for the 3D view. Z is up, units are mm. Designs opened from `.weave`
//! files get their meshes from the kernel (`real.rs`) and `build` hands those out.

use glam::{Vec3, vec3};

use crate::data::ModelKind;

/// Flat-shaded triangles with a per-mesh shade multiplier (1.0 = the part colour).
#[derive(Default, Clone)]
pub struct Mesh {
    pub tris: Vec<[Vec3; 3]>,
    /// Per-corner normals (smooth shading); empty for flat shading.
    pub normals: Vec<[Vec3; 3]>,
}

/// A part drawn without a colour of its own.
pub const DEFAULT_COLOR: egui::Color32 = egui::Color32::from_rgb(0x4a, 0x6f, 0xa1);

pub struct ModelPart {
    pub name: &'static str,
    pub reference: bool,
    /// The colour the design gives it; none draws it in `DEFAULT_COLOR`.
    pub color: Option<egui::Color32>,
    /// A colour for each face, over the part's (none: all of one).
    pub look: Vec<egui::Color32>,
    /// (mesh, shade) where shade multiplies the part colour (details like slots are darker).
    pub meshes: Vec<(Mesh, f32)>,
    /// Exact edges (real parts); otherwise feature edges are found from the mesh.
    pub edges: Option<Vec<[Vec3; 2]>>,
    /// Real parts: (B-rep face, first triangle, count) of the first mesh, so
    /// one face can be drawn again highlighted.
    pub faces: Vec<(u32, u32, u32)>,
}

/// Feature edges: boundary edges and edges whose faces meet at more than `angle_deg`.
pub fn feature_edges(meshes: &[&Mesh], angle_deg: f32) -> Vec<[Vec3; 2]> {
    use std::collections::HashMap;
    let q = |v: Vec3| ((v.x * 1000.0).round() as i64, (v.y * 1000.0).round() as i64, (v.z * 1000.0).round() as i64);
    let mut map: HashMap<((i64, i64, i64), (i64, i64, i64)), (Vec3, Vec3, Vec<Vec3>)> = HashMap::new();
    for m in meshes {
        for t in &m.tris {
            let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
            if n == Vec3::ZERO {
                continue;
            }
            for i in 0..3 {
                let (a, b) = (t[i], t[(i + 1) % 3]);
                let (ka, kb) = (q(a), q(b));
                let key = if ka < kb { (ka, kb) } else { (kb, ka) };
                map.entry(key).or_insert_with(|| (a, b, vec![])).2.push(n);
            }
        }
    }
    let cos = angle_deg.to_radians().cos();
    map.into_values()
        .filter(|(_, _, ns)| {
            // Faces met back to back (where two slabs touch) are hidden: drop them.
            let ns: Vec<&Vec3> = ns.iter().filter(|n| !ns.iter().any(|m| n.dot(*m) < -0.999)).collect();
            if ns.is_empty() {
                return false;
            }
            ns.len() == 1 || ns.iter().any(|n| n.dot(*ns[0]) < cos)
        })
        .map(|(a, b, _)| [a, b])
        .collect()
}

pub fn build(kind: ModelKind) -> Vec<ModelPart> {
    match kind {
        ModelKind::File { .. } => {
            let Some(b) = crate::real::get(kind) else { return vec![] };
            b.parts
                .iter()
                .map(|p| ModelPart {
                    name: p.name,
                    reference: p.reference,
                    color: p.color,
                    look: p.look.clone(),
                    meshes: [Mesh { tris: p.tris.clone(), normals: p.normals.clone() }, p.core.clone()].into_iter().filter(|m| !m.tris.is_empty()).map(|m| (m, 1.0)).collect(),
                    edges: Some(p.edges.clone()),
                    faces: p.face_ranges.clone(),
                })
                .collect()
        }
        ModelKind::Empty => vec![],
    }
}

/// Bounds of the printed (non-reference) parts, or all if there are none.
pub fn bounds(parts: &[ModelPart]) -> (Vec3, Vec3) {
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    let any_printed = parts.iter().any(|p| !p.reference);
    for p in parts.iter().filter(|p| !any_printed || !p.reference) {
        for (m, _) in &p.meshes {
            for t in &m.tris {
                for v in t {
                    lo = lo.min(*v);
                    hi = hi.max(*v);
                }
            }
        }
    }
    if lo.x > hi.x {
        return (vec3(-50.0, -50.0, 0.0), vec3(50.0, 50.0, 50.0));
    }
    (lo, hi)
}
