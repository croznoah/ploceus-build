//! Surface samples from the native quadratic tetrahedra. Subdivide each
//! boundary face at its midside nodes for both rasterization and probing.
use super::*;
use crate::viewer::FieldSurface;
use std::sync::{Arc, mpsc};

pub const METRICS: [(&str, &str); 2] = [("Von Mises stress", "MPa"), ("Displacement", "mm")];
pub fn palette(x: f32) -> Color32 {
    let stops = [0x2946bd, 0x158dda, 0x19bdad, 0xe6ce42, 0xf38234, 0xcc3545];
    let f = x.clamp(0., 1.) * 5.;
    let i = (f as usize).min(4);
    lerp_color(hex(stops[i]), hex(stops[i + 1]), f - i as f32)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Node {
    pos: Vec3,
    displacement: Vec3,
    values: [f32; 2],
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Field {
    nodes: Vec<Node>,
    triangles: Vec<[u32; 3]>,
    #[serde(skip)]
    surfaces: [Option<FieldSurface>; 2],
    pub range: [(f32, f32); 2],
    peaks: [usize; 2],
    pub forces: Vec<(String, [f64; 3])>,
    pub notes: Vec<String>,
    pub stats: String,
    pub fine: bool,
}

impl Field {
    pub(super) fn valid(&self) -> bool {
        !self.triangles.is_empty()
            && self.peaks.iter().all(|i| *i < self.nodes.len())
            && self.triangles.iter().flatten().all(|i| (*i as usize) < self.nodes.len())
    }
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.nodes.iter().fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(lo, hi), n| (lo.min(n.pos), hi.max(n.pos)))
    }
    pub(super) fn solve(model: &ploceus_eval::Model, part: &str, case: &str, fine: bool) -> Result<Self, String> {
        let r = ploceus_eval::sim::fea::field(model, part, case, fine)?;
        let point = |v: [f64; 3]| Vec3::from_array(v.map(|x| x as f32));
        let nodes: Vec<_> = r
            .mesh
            .nodes
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let displacement = point(r.displacement[i]);
                Node { pos: point(*p), displacement, values: [r.von_mises[i] as f32, displacement.length()] }
            })
            .collect();
        let mut range = [(f32::INFINITY, f32::NEG_INFINITY); 2];
        let mut peaks = [0; 2];
        let mut triangles = Vec::with_capacity(r.mesh.boundary.len() * 4);
        for face in r.mesh.boundary {
            let [a, b, c, ab, bc, ca] = face.v;
            triangles.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
            for i in face.v {
                for (k, v) in nodes[i as usize].values.iter().enumerate() {
                    range[k].0 = range[k].0.min(*v);
                    if *v > range[k].1 {
                        range[k].1 = *v;
                        peaks[k] = i as usize;
                    }
                }
            }
        }
        if triangles.is_empty() {
            return Err("No boundary triangles".into());
        }
        let mut notes = r.notes;
        notes.push(format!(
            "{} refinements · {} iterations · residual {:.2e} · {:.2} s",
            r.stats.refinements,
            r.stats.cg_iterations,
            r.stats.cg_residual,
            r.stats.total_time.as_secs_f64()
        ));
        if let Some(change) = r.peak_change {
            notes.push(format!("Peak stress changed by {:.1}% on the last refinement.", change * 100.));
        }
        if !r.converged || r.first_mesh_only.is_some() {
            notes.insert(0, "Refinement incomplete. Treat the surface peaks as estimates.".into());
        }
        if r.singular_peak {
            notes.insert(0, "Stress at the sharp edge rises with mesh refinement. Use a stress check to assess strength.".into());
        }
        let stats = format!("{} elements · {} nodes · {:.1}% estimated error", r.stats.tets, nodes.len(), r.error_estimate * 100.);
        let mut forces = vec![("Applied".into(), r.applied_total)];
        forces.extend(r.reactions.into_iter().map(|a| (a.support, a.force)));
        Ok(Self { forces, nodes, triangles, surfaces: [None, None], range, peaks, notes, stats, fine })
    }
    pub fn surface(&mut self, device: &egui_wgpu::wgpu::Device, k: usize) -> FieldSurface {
        let (lo, hi) = self.range[k];
        self.surfaces[k]
            .get_or_insert_with(|| {
                FieldSurface::new(
                    device,
                    self.triangles.iter().flatten().map(|i| {
                        let n = &self.nodes[*i as usize];
                        (n.pos, n.displacement, palette((n.values[k] - lo) / (hi - lo).max(f32::EPSILON)))
                    }),
                )
            })
            .clone()
    }
    pub fn peak(&self, k: usize, scale: f32) -> Vec3 {
        let n = &self.nodes[self.peaks[k]];
        n.pos + scale * n.displacement
    }
    pub fn sample(&self, k: usize, scale: f32, o: Vec3, d: Vec3, clip: Option<(Vec3, f32)>) -> Option<(Vec3, f32)> {
        let mut nearest = f32::INFINITY;
        let mut value = None;
        for tri in &self.triangles {
            let ns = tri.map(|i| &self.nodes[i as usize]);
            let points = ns.map(|n| n.pos + n.displacement * scale);
            if let Some((dist, u, v)) = intersection(points, o, d, clip)
                && dist < nearest
            {
                nearest = dist;
                let pos = ns[0].pos * (1. - u - v) + ns[1].pos * u + ns[2].pos * v;
                value = Some((pos, ns[0].values[k] * (1. - u - v) + ns[1].values[k] * u + ns[2].values[k] * v));
            }
        }
        value
    }
}

#[derive(Default)]
pub struct Study {
    pub result: Option<Field>,
    pub current: Option<runs::Run>,
    pub error: Option<String>,
    pub bounds: Option<(Vec3, Vec3)>,
    pending: Option<mpsc::Receiver<Result<runs::Snapshot, String>>>,
}
impl Study {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    fn worker(&mut self, ctx: egui::Context, job: impl FnOnce() -> Result<runs::Snapshot, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.error = None;
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|_| Err("The analysis worker stopped.".into()));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn start(&mut self, model: Arc<ploceus_eval::Model>, part: String, case: String, fine: bool, archive: &runs::Archive, ctx: egui::Context) {
        let dir = archive.dir.clone();
        let revision = archive.revision.clone();
        self.worker(ctx, move || runs::Snapshot::solve(&model, part, case, fine, &dir, revision));
    }
    pub fn restore(&mut self, run: runs::Run, archive: &runs::Archive, ctx: egui::Context) {
        let dir = archive.dir.clone();
        self.worker(ctx, move || runs::Snapshot::restore(run, &dir));
    }
    pub fn poll(&mut self, archive: &mut runs::Archive) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(Ok(snapshot)) => {
                if snapshot.warning.is_none() && !archive.entries.iter().any(|r| r.id == snapshot.run.id) {
                    archive.entries.insert(0, snapshot.run.clone());
                }
                self.bounds = Some(snapshot.field.bounds());
                self.current = Some(snapshot.run);
                self.result = Some(snapshot.field);
                self.error = snapshot.warning;
            }
            Ok(Err(e)) => self.error = Some(e),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.error = Some("The analysis worker stopped.".into()),
        }
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_follows_motion_and_respects_cut() {
        let nodes =
            [Vec3::ZERO, Vec3::X, Vec3::Y].into_iter().enumerate().map(|(i, pos)| Node { pos, displacement: Vec3::Z, values: [i as f32, 1.] }).collect();
        let f = Field {
            nodes,
            triangles: vec![[0, 1, 2]],
            surfaces: [None, None],
            range: [(0., 2.), (1., 1.)],
            peaks: [2, 0],
            notes: vec![],
            stats: String::new(),
            fine: false,
            forces: vec![],
        };
        let origin = Vec3::new(0.25, 0.25, 3.);
        assert_eq!(f.sample(0, 2., origin, -Vec3::Z, None), Some((Vec3::new(0.25, 0.25, 0.), 0.75)));
        assert_eq!(f.sample(0, 2., origin, -Vec3::Z, Some((Vec3::Z, 1.))), None);
        assert_eq!(f.peak(0, 2.), Vec3::Y + 2. * Vec3::Z);
    }

    #[test]
    fn solved_hook_has_two_surface_fields() {
        let model = ploceus_eval::evaluate(include_str!("../../../examples/cantilever_hook.weave"));
        let f = Field::solve(&model, "hook", "main", false).unwrap();
        assert!(f.range[0].1 > 10. && f.range[1].1 > 1.);
        assert!(f.range[1].0 < 1e-5);
        assert!(f.forces.len() >= 2);
        assert_eq!(palette(0.), hex(0x2946bd));
        assert_eq!(palette(1.), hex(0xcc3545));
    }
}
