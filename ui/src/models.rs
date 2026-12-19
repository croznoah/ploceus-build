//! Procedural stand-in models for the dummy designs. Z is up, units are mm.
//! Designs opened from `.panda` files get their meshes from the kernel
//! (`real.rs`); `build` hands those out the same way.

use glam::{Mat4, Vec2, Vec3, vec2, vec3};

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
    /// (mesh, shade) where shade multiplies the part colour (details like slots are darker).
    pub meshes: Vec<(Mesh, f32)>,
    /// Exact edges (real parts); otherwise feature edges are found from the mesh.
    pub edges: Option<Vec<[Vec3; 2]>>,
    /// Real parts: (B-rep face, first triangle, count) of the first mesh, so
    /// one face can be drawn again highlighted.
    pub faces: Vec<(u32, u32, u32)>,
}

impl Mesh {
    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3) {
        self.tris.push([a, b, c]);
    }
    pub fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }
    pub fn append(&mut self, o: Mesh) {
        self.tris.extend(o.tris);
        self.normals.clear();
    }
    pub fn transformed(mut self, m: Mat4) -> Mesh {
        for t in &mut self.tris {
            for v in t.iter_mut() {
                *v = m.transform_point3(*v);
            }
        }
        // Mirroring transforms flip winding.
        if m.determinant() < 0.0 {
            for t in &mut self.tris {
                t.swap(1, 2);
            }
        }
        self
    }

    /// Extrude a CCW outline with CW-or-any holes from z0 to z1.
    pub fn extrude(outer: &[Vec2], holes: &[Vec<Vec2>], z0: f32, z1: f32) -> Mesh {
        let mut m = Mesh::default();
        let mut pts: Vec<[f64; 2]> = outer.iter().map(|p| [p.x as f64, p.y as f64]).collect();
        let mut hole_idx: Vec<u32> = vec![];
        for h in holes {
            hole_idx.push(pts.len() as u32);
            pts.extend(h.iter().map(|p| [p.x as f64, p.y as f64]));
        }
        let mut tris: Vec<u32> = vec![];
        earcut::Earcut::new().earcut(pts.iter().copied(), &hole_idx, &mut tris);
        let p3 = |i: u32, z: f32| vec3(pts[i as usize][0] as f32, pts[i as usize][1] as f32, z);
        for t in tris.chunks(3) {
            // Orient each cap triangle by its computed normal.
            let (a, b, c) = (p3(t[0], z1), p3(t[1], z1), p3(t[2], z1));
            if (b - a).cross(c - a).z >= 0.0 {
                m.tri(a, b, c);
                m.tri(p3(t[0], z0), p3(t[2], z0), p3(t[1], z0));
            } else {
                m.tri(a, c, b);
                m.tri(p3(t[0], z0), p3(t[1], z0), p3(t[2], z0));
            }
        }
        let ring = |m: &mut Mesh, loop_: &[Vec2], outward: bool| {
            let ccw = signed_area(loop_) > 0.0;
            for i in 0..loop_.len() {
                let (a, b) = (loop_[i], loop_[(i + 1) % loop_.len()]);
                let (a0, b0, a1, b1) = (a.extend(z0), b.extend(z0), a.extend(z1), b.extend(z1));
                if ccw == outward {
                    m.quad(a0, b0, b1, a1);
                } else {
                    m.quad(b0, a0, a1, b1);
                }
            }
        };
        ring(&mut m, outer, true);
        for h in holes {
            ring(&mut m, h, false);
        }
        m
    }

    pub fn boxed(min: Vec3, max: Vec3) -> Mesh {
        Mesh::extrude(&rect(min.truncate(), max.truncate()), &[], min.z, max.z)
    }

    /// A cylinder (or tube when `inner > 0`) along Z from z0 to z1 at (x, y).
    pub fn tube(c: Vec2, r: f32, inner: f32, z0: f32, z1: f32, segs: usize) -> Mesh {
        let outer = circle(c, r, segs);
        let holes = if inner > 0.0 { vec![circle(c, inner, segs)] } else { vec![] };
        Mesh::extrude(&outer, &holes, z0, z1)
    }
}

fn signed_area(p: &[Vec2]) -> f32 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let (u, v) = (p[i], p[(i + 1) % p.len()]);
        a += u.x * v.y - v.x * u.y;
    }
    a / 2.0
}

pub fn rect(min: Vec2, max: Vec2) -> Vec<Vec2> {
    vec![min, vec2(max.x, min.y), max, vec2(min.x, max.y)]
}

pub fn circle(c: Vec2, r: f32, segs: usize) -> Vec<Vec2> {
    (0..segs).map(|i| c + Vec2::from_angle(i as f32 / segs as f32 * std::f32::consts::TAU) * r).collect()
}

/// A rounded rectangle centred on `c`, CCW.
pub fn rrect(c: Vec2, w: f32, h: f32, r: f32) -> Vec<Vec2> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut out = vec![];
    let corners = [(w / 2.0 - r, -h / 2.0 + r, -90.0f32), (w / 2.0 - r, h / 2.0 - r, 0.0), (-w / 2.0 + r, h / 2.0 - r, 90.0), (-w / 2.0 + r, -h / 2.0 + r, 180.0)];
    for (x, y, a0) in corners {
        for i in 0..=6 {
            let a = (a0 + i as f32 * 15.0).to_radians();
            out.push(c + vec2(x, y) + vec2(a.cos(), a.sin()) * r);
        }
    }
    out
}

/// Rotate a mesh built along Z so its axis runs along X (or Y).
fn along_x() -> Mat4 {
    Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2)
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

// ---------------------------------------------------------------- the dummy designs

pub fn build(kind: ModelKind) -> Vec<ModelPart> {
    let part = |name, meshes| ModelPart { name, reference: false, color: None, meshes, edges: None, faces: vec![] };
    match kind {
        ModelKind::File { .. } => {
            let Some(b) = crate::real::get(kind) else { return vec![] };
            b.parts
                .iter()
                .map(|p| ModelPart {
                    name: p.name,
                    reference: p.reference,
                    color: p.color,
                    meshes: vec![(Mesh { tris: p.tris.clone(), normals: p.normals.clone() }, 1.0)],
                    edges: Some(p.edges.clone()),
                    faces: p.face_ranges.clone(),
                })
                .collect()
        }
        ModelKind::SensorBox => {
            // Body (z 6..35): an open tray with 4 mm walls, a band with two strap slots
            // through it, and a saddle that sits on the 31.8 mm downtube. Slabs share
            // faces; feature_edges cancels the hidden ones.
            let tray = Mesh::extrude(&rect(vec2(-39.5, -15.9), vec2(39.5, 15.9)), &[rect(vec2(-35.5, -11.9), vec2(35.5, 11.9))], 24.0, 35.0);
            let slots: Vec<Vec<Vec2>> = [-20.0f32, 20.0].iter().map(|&x| rrect(vec2(x, 21.0), 20.0, 3.4, 1.7)).collect();
            // XZ profile extruded along Y.
            let band = Mesh::extrude(&rect(vec2(-39.5, 18.0), vec2(39.5, 24.0)), &slots, -15.9, 15.9)
                .transformed(Mat4::from_cols(Vec3::X.extend(0.0), Vec3::Z.extend(0.0), Vec3::Y.extend(0.0), glam::Vec4::W));
            // YZ profile with a concave arc (r 16.5 around the tube axis), extruded along X.
            let mut prof = vec![vec2(-15.9, 18.0), vec2(-15.9, 6.0)];
            let a0 = (6.0f32 / 16.5).asin();
            for i in 0..=32 {
                let a = std::f32::consts::PI - a0 - (std::f32::consts::PI - 2.0 * a0) * i as f32 / 32.0;
                prof.push(vec2(a.cos() * 16.5, a.sin() * 16.5));
            }
            prof.extend([vec2(15.9, 6.0), vec2(15.9, 18.0)]);
            let saddle = Mesh::extrude(&prof, &[], -39.5, 39.5)
                .transformed(Mat4::from_cols(Vec3::Y.extend(0.0), Vec3::Z.extend(0.0), Vec3::X.extend(0.0), glam::Vec4::W));
            let mut body = tray;
            body.append(band);
            body.append(saddle);
            // Sliding door (z 29.55..37.75): top plate with rails that run inside the walls.
            let mut lid = Mesh::boxed(vec3(-39.5, -15.9, 35.0), vec3(39.5, 15.9, 37.75));
            for y in [-11.9f32, 9.9] {
                lid.append(Mesh::boxed(vec3(-35.0, y, 29.55), vec3(35.0, y + 2.0, 35.0)));
            }
            let mut vents = Mesh::default();
            for i in 0..4 {
                let y = -4.5 + i as f32 * 3.0;
                vents.append(Mesh::boxed(vec3(18.0, y - 0.6, 37.75), vec3(34.0, y + 0.6, 38.05)));
            }
            let tube = Mesh::tube(Vec2::ZERO, 15.9, 0.0, -60.0, 60.0, 64).transformed(along_x());
            vec![
                part("box", vec![(body, 1.0)]),
                part("lid", vec![(lid, 1.0), (vents, 0.6)]),
                ModelPart { name: "downtube", reference: true, color: None, meshes: vec![(tube, 1.0)], edges: None, faces: vec![] },
            ]
        }
        ModelKind::Gearbox => {
            let mut housing = Mesh::extrude(&rrect(Vec2::ZERO, 120.0, 84.0, 8.0), &[], 0.0, 54.0);
            // Bearing bosses on the front.
            for x in [-28.0, 22.0] {
                let boss = Mesh::tube(vec2(x, 30.0), 17.0, 12.5, 0.0, 6.0, 48);
                housing.append(boss.transformed(Mat4::from_translation(vec3(0.0, -42.0, 0.0)) * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2)));
            }
            // Fins on the right and mounting feet.
            for i in 0..5 {
                let y = -30.0 + i as f32 * 15.0;
                housing.append(Mesh::boxed(vec3(60.0, y - 1.5, 4.0), vec3(66.0, y + 1.5, 50.0)));
            }
            for (x, y) in [(-50.0, -48.0), (40.0, -48.0)] {
                housing.append(Mesh::extrude(&rrect(vec2(x, y), 18.0, 12.0, 2.0), &[circle(vec2(x, y), 3.0, 20)], 0.0, 4.0));
            }
            let mut holes = vec![];
            for (x, y) in [(-55.0, -37.0), (55.0, -37.0), (-55.0, 37.0), (55.0, 37.0), (0.0, -39.0), (0.0, 39.0)] {
                holes.push(circle(vec2(x, y), 2.0, 16));
            }
            let mut cover = Mesh::extrude(&rrect(Vec2::ZERO, 124.0, 88.0, 10.0), &holes, 54.0, 60.0);
            cover.append(Mesh::tube(vec2(0.0, 6.0), 9.0, 5.5, 60.0, 66.0, 40));
            vec![part("housing", vec![(housing, 1.0)]), part("cover", vec![(cover, 1.0)])]
        }
        ModelKind::Enclosure => {
            let mut base = Mesh::extrude(&rrect(Vec2::ZERO, 92.0, 66.0, 4.0), &[], 0.0, 24.0);
            let mut vents = Mesh::default();
            for i in 0..6 {
                let x = -14.0 + i as f32 * 4.5;
                vents.append(Mesh::boxed(vec3(x - 0.8, -33.3, 8.0), vec3(x + 0.8, -32.8, 18.0)));
            }
            base.append(Mesh::extrude(&rrect(Vec2::ZERO, 88.0, 62.0, 3.0), &[], 24.0, 25.0));
            let holes: Vec<Vec<Vec2>> = [(-41.0, -28.0), (41.0, -28.0), (-41.0, 28.0), (41.0, 28.0)].iter().map(|&(x, y)| circle(vec2(x, y), 1.6, 16)).collect();
            let lid = Mesh::extrude(&rrect(Vec2::ZERO, 92.0, 66.0, 4.0), &holes, 25.0, 31.0);
            vec![part("base", vec![(base, 1.0), (vents, 0.6)]), part("lid", vec![(lid, 1.0)])]
        }
        ModelKind::BroomHolder => {
            let plate_holes = vec![circle(vec2(-32.0, 26.0), 2.2, 20), circle(vec2(32.0, 26.0), 2.2, 20)];
            let plate = Mesh::extrude(&rect(vec2(-45.0, 0.0), vec2(45.0, 52.0)), &plate_holes, 0.0, 6.0)
                .transformed(Mat4::from_translation(vec3(0.0, 20.0, 0.0)) * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2));
            // C clip: ring sector open to the front.
            let mut outer = vec![];
            let mut inner = vec![];
            for i in 0..=40 {
                let a = (-50.0 + i as f32 * (280.0 / 40.0)).to_radians() + std::f32::consts::FRAC_PI_2 * 2.0;
                let d = Vec2::from_angle(a);
                outer.push(vec2(0.0, -2.0) + d * 17.0);
                inner.push(vec2(0.0, -2.0) + d * 13.0);
            }
            inner.reverse();
            outer.extend(inner);
            let clip = Mesh::extrude(&outer, &[], 12.0, 44.0).transformed(Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2 * 0.0));
            let arm = Mesh::boxed(vec3(-6.0, 6.0, 12.0), vec3(6.0, 14.5, 44.0));
            let mut m = plate;
            m.append(clip);
            m.append(arm);
            vec![part("holder", vec![(m, 1.0)])]
        }
        ModelKind::Latch => {
            let mut keeper = Mesh::extrude(&rrect(Vec2::ZERO, 40.0, 30.0, 3.0), &[circle(vec2(-12.0, 0.0), 2.5, 16), circle(vec2(12.0, 0.0), 2.5, 16)], 0.0, 4.0);
            keeper.append(Mesh::boxed(vec3(-4.0, -15.0, 4.0), vec3(4.0, 15.0, 52.0)));
            keeper.append(Mesh::boxed(vec3(-4.0, -15.0, 46.0), vec3(18.0, 15.0, 52.0)));
            let mut bar = Mesh::boxed(vec3(4.0, -5.0, 26.0), vec3(120.0, 5.0, 34.0));
            bar.append(Mesh::extrude(&rrect(vec2(124.0, 0.0), 16.0, 22.0, 6.0), &[circle(vec2(124.0, 0.0), 3.0, 18)], 26.0, 34.0));
            vec![part("keeper", vec![(keeper, 1.0)]), part("bar", vec![(bar, 1.0)])]
        }
        ModelKind::SpurGear => {
            let teeth = 20;
            let (rr, rt) = (36.0, 42.0);
            let mut prof = vec![];
            for i in 0..teeth {
                let a0 = i as f32 / teeth as f32 * std::f32::consts::TAU;
                let step = std::f32::consts::TAU / teeth as f32;
                for (f, r) in [(0.0, rr), (0.18, rr), (0.32, rt), (0.58, rt), (0.72, rr)] {
                    prof.push(Vec2::from_angle(a0 + f * step) * r);
                }
            }
            let mut holes = vec![circle(Vec2::ZERO, 14.0, 48)];
            for k in 0..6 {
                holes.push(circle(Vec2::from_angle(k as f32 / 6.0 * std::f32::consts::TAU) * 25.0, 5.5, 32));
            }
            let mut gear = Mesh::extrude(&prof, &holes, 0.0, 8.0);
            gear.append(Mesh::tube(Vec2::ZERO, 14.0, 6.0, 0.0, 12.0, 48));
            vec![part("gear", vec![(gear, 1.0)])]
        }
        ModelKind::Tray | ModelKind::Planter | ModelKind::PhoneStand => {
            let outer = rrect(Vec2::ZERO, 140.0, 86.0, 8.0);
            let holes = vec![rrect(vec2(-34.0, 0.0), 66.0, 78.0, 5.0), rrect(vec2(35.0, 20.0), 62.0, 37.0, 5.0), rrect(vec2(35.0, -20.0), 62.0, 37.0, 5.0)];
            let mut tray = Mesh::extrude(&outer, &holes, 2.0, 30.0);
            tray.append(Mesh::extrude(&outer, &[], 0.0, 2.0));
            vec![part("tray", vec![(tray, 1.0)])]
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
