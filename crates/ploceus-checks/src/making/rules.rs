//! The limits the making checks hold a part to: what shops publish as usual, the easier of two
//! where they differ. `docs/material-sources.md` has the pages.

use crate::material::{Class, Material};

/// How much deeper than the cutter is wide a corner may be (Hubs and Protolabs: cutters are 3 to 4
/// times as long as wide; past that they bend and chatter).
pub const REACH: f64 = 4.0;
/// A slot deeper than this many of its widths takes no cutter (Xometry: 3 to 5; Hubs: "deep" is 6).
pub const SLOT: f64 = 6.0;
/// A corner radius that goes easily: this share of the depth (SendCutSend; Hubs asks for a third).
pub const EASY_CORNER: f64 = 0.2;
/// Hole depth in diameters (Hubs: 4 usual, 10 typical, 40 with special drills).
pub const HOLE_DEPTH: f64 = 10.0;
/// The smallest hole a shop drills without asking, mm (Hubs).
pub const HOLE_LEAST: f64 = 1.0;

/// The thinnest wall left standing by a cutter, mm (Hubs and Xometry: 0.8 in metal, 1.5 in plastic).
pub fn milled_wall(m: &Material) -> f64 {
    if m.class.is_metal() || m.class == Class::Composite { 0.8 } else { 1.5 }
}

/// Bent sheet, in thicknesses: the shortest leg, measured outside (Protolabs, Fictiv, Xometry), and
/// from a hole's edge to where the bend begins (Xometry).
pub const LEG: f64 = 4.0;
pub const HOLE_TO_BEND: f64 = 2.5;
/// The smallest punched or cut hole in sheet that is bent, in thicknesses (Protolabs, Xometry).
pub const SHEET_HOLE: f64 = 1.0;
/// The smallest hole and web cut out of flat sheet, in thicknesses (SendCutSend, laser).
pub const CUT_HOLE: f64 = 0.5;
pub const CUT_WEB: f64 = 0.5;
/// How wide one pass of a laser cuts metal sheet, mm.
pub const SLIT: (f64, f64) = (0.099, 0.351);

/// The least draft, degrees, and a comfortable one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draft {
    pub least: f64,
    pub good: f64,
}

/// Walls of a moulded or cast part, mm: the thinnest that fills, the thickest that cools without
/// sinking (none for what is cast), and how many times its usual wall a spot may be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walls {
    pub least: f64,
    pub most: Option<f64>,
    pub uneven: f64,
}

pub fn draft(m: &Material) -> Draft {
    match m.name {
        // Protolabs: half a degree at least, 2 for most parts.
        _ if m.class == Class::Plastic => Draft { least: 0.5, good: 2.0 },
        // Zinc: the zinc association. Aluminium: Xometry, outside faces.
        n if n.starts_with("Zinc") => Draft { least: 0.5, good: 1.0 },
        n if n.contains("die cast") => Draft { least: 1.0, good: 2.0 },
        // Sand: SFSA.
        _ => Draft { least: 1.0, good: 2.0 },
    }
}

pub fn walls(m: &Material) -> Walls {
    // Plastics: Protolabs' table.
    let plastic = |least: f64, most: f64| Walls { least, most: Some(most), uneven: 1.5 };
    let cast = |least: f64| Walls { least, most: None, uneven: 2.0 };
    match m.name {
        n if n.contains("ABS") => plastic(1.14, 3.56),
        n if n.contains("POM") => plastic(0.76, 3.05),
        n if n.contains("PMMA") => plastic(0.64, 12.7),
        n if n.contains("Nylon") => plastic(0.76, 2.92),
        "Polycarbonate" => plastic(1.02, 3.81),
        "HDPE" => plastic(0.76, 5.08),
        "Polypropylene" => plastic(0.89, 3.81),
        "HIPS" => plastic(0.89, 3.81),
        _ if m.class == Class::Plastic => plastic(1.0, 4.0),
        // Die casting: Wikipedia and Xometry. Sand: Bralla, sections up to 300 mm.
        n if n.starts_with("Zinc") => cast(0.63),
        n if n.contains("die cast") => cast(0.89),
        _ if m.class == Class::Aluminium => cast(3.0),
        n if n.contains("iron") => cast(5.0),
        _ if matches!(m.class, Class::Steel | Class::Stainless) => cast(8.0),
        _ => cast(3.0),
    }
}
