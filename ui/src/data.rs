//! Dummy data standing in for the agent and project store while those are
//! rebuilt in Rust. Shapes follow what the old app showed. Designs opened from
//! `.panda` files (`ModelKind::File`) come from the kernel instead (`real.rs`).

use egui::Color32;

use crate::theme::hex;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ModelKind {
    SensorBox,
    Gearbox,
    Enclosure,
    BroomHolder,
    Latch,
    SpurGear,
    Tray,
    Planter,
    PhoneStand,
    Empty,
    /// A real `.panda` file: project `id`, build generation `rev` (see `real.rs`).
    File { id: u32, rev: u32 },
}

#[derive(Clone)]
pub struct Project {
    pub id: u32,
    pub title: String,
    pub theme: Color32,
    /// Minutes since the last edit.
    pub edited_min: u32,
    pub created_rank: u32,
    pub starred: bool,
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

impl Project {
    pub fn edited(&self) -> String {
        ago(self.edited_min)
    }
}

pub fn ago(min: u32) -> String {
    match min {
        0 => "just now".into(),
        1 => "1 minute ago".into(),
        m if m < 60 => format!("{m} minutes ago"),
        m if m < 120 => "1 hour ago".into(),
        m if m < 1440 => format!("{} hours ago", m / 60),
        m if m < 2880 => "1 day ago".into(),
        m => format!("{} days ago", m / 1440),
    }
}

pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub tint: Color32,
    pub theme: Color32,
    pub model: ModelKind,
    pub img: &'static [u8],
    /// CSS hue-rotate applied to the (orange) template render.
    pub hue: f32,
}

pub fn templates() -> Vec<Template> {
    vec![
        Template { id: "planter", name: "Fluted planter", tint: hex(0xfce8da), theme: hex(0xe8823a), model: ModelKind::Planter, img: include_bytes!("../assets/templates/planter.png"), hue: 0.0 },
        Template { id: "stand", name: "Phone stand", tint: hex(0xe2ebfa), theme: hex(0x4f7fe0), model: ModelKind::PhoneStand, img: include_bytes!("../assets/templates/stand.png"), hue: 195.0 },
        Template { id: "gear", name: "Spur gear", tint: hex(0xe4f1e9), theme: hex(0x33a36b), model: ModelKind::SpurGear, img: include_bytes!("../assets/templates/gear.png"), hue: 128.0 },
        Template { id: "tray", name: "Desk organizer", tint: hex(0xeee7fa), theme: hex(0x8b62d9), model: ModelKind::Tray, img: include_bytes!("../assets/templates/tray.png"), hue: 240.0 },
    ]
}

pub fn projects() -> Vec<Project> {
    let p = |id, title: &str, theme, edited_min, model| Project {
        id,
        title: title.into(),
        theme: hex(theme),
        edited_min,
        created_rank: id,
        starred: false,
        working: false,
        model,
        canvas: [220.0, 220.0, 250.0],
        bed: false,
        file: None,
    };
    vec![
        p(1, "Bike Telemetry Sensor Box for 31.8mm Downtube", 0x33a36b, 1500, ModelKind::SensorBox),
        p(2, "Gearbox (live test)", 0x6b7a90, 1560, ModelKind::Gearbox),
        p(3, "PCB enclosure", 0x33a36b, 1620, ModelKind::Enclosure),
        p(4, "Broom holder", 0x33a36b, 1700, ModelKind::BroomHolder),
        p(5, "National Hardware steel painted gate latch", 0x4f7fe0, 3000, ModelKind::Latch),
        p(6, "20-Tooth Spur Gear with 12 mm Bore", 0x33a36b, 3100, ModelKind::SpurGear),
        p(7, "Three-Compartment Desk Organizer Tray", 0x8b62d9, 3200, ModelKind::Tray),
    ]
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
        ModelKind::BroomHolder => vec![part("holder", "Broom holder", [90.0, 40.0, 52.0], "BRM-001", 22.0)],
        ModelKind::Latch => vec![
            part("keeper", "Keeper", [60.0, 30.0, 70.0], "LAT-001", 14.0),
            part("bar", "Latch bar", [140.0, 12.0, 20.0], "LAT-002", 9.0),
        ],
        ModelKind::SpurGear => vec![part("gear", "Spur gear", [84.0, 84.0, 12.0], "GEAR-001", 48.0)],
        ModelKind::Tray => vec![part("tray", "Organizer tray", [140.0, 86.0, 30.0], "TRAY-001", 61.0)],
        ModelKind::Planter => vec![part("planter", "Fluted planter", [80.0, 80.0, 70.0], "PLT-001", 52.0)],
        ModelKind::PhoneStand => vec![part("stand", "Phone stand", [68.0, 80.0, 90.0], "STD-001", 40.0)],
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
