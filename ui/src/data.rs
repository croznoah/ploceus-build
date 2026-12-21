//! The designs open in the app and what the panels read of them. Every design is
//! a `.panda` file (`ModelKind::File`, built by the kernel in `real.rs`); a design
//! with no build yet is `Empty`. The other `ModelKind`s are the old mock-up's
//! sample designs: nothing creates them any more, and they (with their dummy
//! parts and builds below) go once the panels that still match on them are wired.

use egui::Color32;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ModelKind {
    SensorBox,
    Gearbox,
    Enclosure,
    Latch,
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
    pub number: &'static str,
    pub rev: &'static str,
    pub material: &'static str,
    pub volume_cm3: f32,
    pub visible: bool,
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
                number: "",
                rev: "",
                material: crate::real::intern(p.material.as_deref().unwrap_or("")),
                volume_cm3: (p.volume / 1000.0) as f32,
                visible: true,
            })
            .collect();
    }
    let part = |name, label, dims, number, volume_cm3| Part {
        name,
        label,
        dims,
        reference: false,
        number,
        rev: "A",
        material: "PETG",
        volume_cm3,
        visible: true,
    };
    match kind {
        ModelKind::SensorBox => vec![
            part("box", "Sensor box body", [79.0, 31.8, 29.0], "BTSB-001", 33.2),
            part("lid", "Sliding top door", [79.0, 31.8, 8.2], "BTSB-002", 10.8),
            Part { reference: true, number: "", ..part("downtube", "31.8 mm downtube", [120.0, 31.8, 31.8], "", 0.0) },
        ],
        ModelKind::Gearbox => vec![
            Part { rev: "B", ..part("housing", "Housing", [160.0, 130.0, 80.0], "GLT-001", 312.4) },
            Part { rev: "B", ..part("cover", "Cover", [160.0, 110.0, 18.0], "GLT-002", 106.7) },
        ],
        ModelKind::Enclosure => vec![
            part("base", "Enclosure base", [92.0, 66.0, 28.0], "PCB-001", 31.0),
            part("lid", "Lid", [92.0, 66.0, 6.0], "PCB-002", 12.4),
        ],
        ModelKind::Latch => vec![
            part("keeper", "Keeper", [60.0, 30.0, 70.0], "LAT-001", 14.0),
            part("bar", "Latch bar", [140.0, 12.0, 20.0], "LAT-002", 9.0),
        ],
        ModelKind::Empty | ModelKind::File { .. } => vec![],
    }
}

// ---------------------------------------------------------------- builds

/// One build of the design's model (the strip at the model view's bottom right).
#[derive(Clone)]
pub struct Build {
    pub n: u32,
    pub caption: &'static str,
    pub change: &'static str,
    /// Checks passed / total.
    pub checks: Option<(u32, u32)>,
    /// Parts this build changed, with a short note per part.
    pub changed: Vec<(&'static str, &'static str)>,
}

pub fn builds(kind: ModelKind) -> Vec<Build> {
    match kind {
        ModelKind::Gearbox => vec![Build {
            n: 1,
            caption: "Update BOSS_R to 3.0 mm",
            change: "Same sizes, details changed",
            checks: Some((6, 6)),
            changed: vec![("housing", "bosses resized")],
        }],
        ModelKind::Enclosure => vec![
            Build { n: 1, caption: "First draft", change: "2 parts", checks: Some((4, 5)), changed: vec![("base", "new part"), ("lid", "new part")] },
            Build { n: 2, caption: "Vent slots on the base", change: "Same sizes, details changed", checks: Some((5, 5)), changed: vec![("base", "vent slots added")] },
        ],
        _ => vec![],
    }
}
