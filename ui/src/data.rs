//! The designs open in the app and what the panels read of them. Every design is
//! a `.panda` file (`ModelKind::File`, built by the kernel in `real.rs`); a design
//! with no build yet is `Empty`. The other `ModelKind`s are the old mock-up's
//! sample designs: nothing creates them any more, and they (with their dummy
//! parts and builds below) go once the panels that still match on them are wired.

use egui::Color32;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ModelKind {
    Empty,
    /// A real `.panda` file: project `id`, build generation `rev` (see `real.rs`).
    File { id: u32, rev: u32 },
}

#[derive(Clone)]
pub struct Project {
    pub id: u32,
    pub title: String,
    pub theme: Color32,
    /// Panda is changing the design (params lock their fields). Nothing sets it yet.
    pub working: bool,
    pub model: ModelKind,
    /// Build volume w × d × h in mm.
    pub canvas: [f32; 3],
    /// Show the print bed (and its build volume) in the 3D view. Off by default:
    /// turned on in Properties › Canvas.
    pub bed: bool,
    /// The `.panda` file this design is opened from (real kernel data).
    pub file: Option<std::path::PathBuf>,
}

// ---------------------------------------------------------------- design content

#[derive(Clone)]
pub struct Part {
    pub name: &'static str,
    pub label: &'static str,
    pub dims: [f32; 3],
    pub reference: bool,
}

pub fn parts(kind: ModelKind) -> Vec<Part> {
    if let ModelKind::File { .. } = kind {
        // A real build: names, sizes and volumes from the kernel.
        let Some(b) = crate::real::get(kind) else { return vec![] };
        return b
            .parts
            .iter()
            .map(|p| Part {
                name: p.name,
                label: p.name,
                dims: (p.hi - p.lo).to_array(),
                reference: p.reference,
            })
            .collect();
    }
    vec![]
}
