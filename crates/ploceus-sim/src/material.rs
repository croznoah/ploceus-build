//! What parts are made of: the one material table every check and solver reads (the printed
//! plastics here, stock, cast, moulded and sheet materials in [`crate::stock`]), and the helper
//! that gives stiffness and strength along any direction of one that has a grain.
//!
//! Units: density g/cm³, moduli and strengths MPa (= N/mm²), strains as fractions (0.03 = 3 %),
//! temperatures °C, thermal conductivity W/(m·K), specific heat J/(kg·K), CTE 1/K.
//!
//! "xy" means along the layers (in the layer plane, along the extrusion roads), "z" means across
//! the layers (the print's up direction), where the layer bond is the weak link. Printed parts
//! are modelled as transversely isotropic about the print up-direction. A sheet built of plies
//! (plywood, carbon fibre) is the same about its thickness, and wood is about its grain, where
//! "z" is the strong way ([`Grain`]).
//!
//! Source classes (each number below is one of these; none is a guaranteed minimum):
//! - [DS] manufacturer datasheet typical values for 3D-printing filament (Prusament, Polymaker,
//!   BASF Forward AM, eSun, Bambu Lab TDS) for specimens printed at 100 % infill, XY and Z.
//! - [HB] polymer handbook / bulk-resin datasheet typical values (thermal properties, Poisson,
//!   friction) where printing does not change the property much.
//! - [LIT] fits from published studies on printed specimens. Creep: Findley power-law fits such as
//!   Mohammadizadeh 2019, Waseem 2020, to an order of magnitude; the modulus after 1000 h at room
//!   temperature comes out at 50–70 % of the short-term one (less for nylon and TPU). Fatigue: the curves
//!   by name below, each measured; TPU by [`SnCurve::printed`], and what holds short fibres as the
//!   plastic without them.
//! - [DG] plastics snap-fit design guides (Bayer/Covestro "Snap-Fit Joints for Plastics", BASF)
//!   for allowable strains, lowered for printed parts.
//!
//! Each material records which class each group of numbers comes from in its `sources` field.

use ploceus_geom::math::Math;
use ploceus_geom::Vec3;

/// Basquin S-N curve: stress amplitude σa = sf · (2N)^b for fully reversed loading (R = −1),
/// in the along-layer direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnCurve {
    /// Fatigue strength coefficient σf' (MPa).
    pub sf: f64,
    /// Basquin exponent b (negative).
    pub b: f64,
    /// Past this many cycles it loses no more (steel), or none if it always does.
    pub knee: Option<f64>,
    /// The curve is of the highest stress of each load, however far that swings: how printed plastics
    /// break (Ezeh and Susmel 2019, for R of -1 to 0.3).
    pub peak: bool,
}

/// Printed plastics as measured in pull, the mean of those tested. The curve is of the highest stress.
/// PLA: 6.7 MPa at 2e6, slope 5.1 (Ezeh and Susmel 2020; Martins et al. 2024 agree).
const TIRES_PLA: SnCurve = SnCurve { sf: 132.0, b: -0.196, knee: None, peak: true };
/// PETG: 20.4, 15.3 and 10.2 MPa for 13, 30 and 125 thousand (Martins et al. 2024).
const TIRES_PETG: SnCurve = SnCurve { sf: 480.0, b: -0.31, knee: None, peak: true };
/// ASA, of ±45° lines: 61 N^-0.152 (Rodrigues et al. 2026). ABS takes more in bending (Yankin et al.
/// 2023), and was not measured in pull for as long.
const TIRES_ASA: SnCurve = SnCurve { sf: 67.8, b: -0.152, knee: None, peak: true };
/// PA12: 312 N^-0.274 (the same). PA6 is no better (Terekhina et al. 2021).
const TIRES_PA: SnCurve = SnCurve { sf: 378.0, b: -0.274, knee: None, peak: true };
/// Polycarbonate: 107 N^-0.247 (the same).
const TIRES_PC: SnCurve = SnCurve { sf: 127.0, b: -0.247, knee: None, peak: true };

/// How much of what a polished metal bears over and over a machined face does (Shigley, 6-9).
pub(crate) fn machined(tensile: f64) -> f64 {
    (4.51 * tensile.dpowf(-0.265)).min(1.0)
}

impl SnCurve {
    /// Strength amplitude (MPa) at `cycles`, fully reversed. (Of a printed plastic, its highest stress.)
    pub fn at(&self, cycles: f64) -> f64 {
        self.sf * (2.0 * self.knee.map_or(cycles, |k| cycles.min(k))).dpowf(self.b)
    }
    /// Of a printed plastic that breaks at `tensile` and was not measured: a sixth of it at two million
    /// cycles, slope 5.1, as PLA has it. (Of those measured, 0.07 to 0.25 of it at a million.)
    pub const fn printed(tensile: f64) -> SnCurve {
        SnCurve { sf: 3.15 * tensile, b: -0.196, knee: None, peak: true }
    }
    /// The curve through 0.9 of the strength at a thousand cycles and a measured `amplitude` at
    /// `cycles` (Shigley, *Mechanical Engineering Design*, 6-8).
    pub fn through(tensile: f64, amplitude: f64, cycles: f64, knee: Option<f64>) -> SnCurve {
        let b = (amplitude / (0.9 * tensile)).dln() / (cycles / 1e3).dln();
        SnCurve { sf: amplitude / (2.0 * cycles).dpowf(b), b, knee, peak: false }
    }
}

/// Findley power-law creep: ε(t) = σ/E · (1 + a · f(σ) · t^n), t in hours at 23 °C, with the
/// stress nonlinearity f(σ) = sinh(σ/σn)/(σ/σn). Creep rupture: the stress that breaks the part
/// after t hours is UTS · (1 − k · log10(t / 0.01 h)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreepLaw {
    /// Creep coefficient a (strain multiple of the elastic strain at t = 1 h).
    pub a: f64,
    /// Time exponent n.
    pub n: f64,
    /// Nonlinearity stress σn (MPa): above roughly this stress creep speeds up.
    pub sigma_n: f64,
    /// Creep-rupture slope k: fraction of short-term strength lost per decade of time.
    pub rupture_k: f64,
    /// Glass, whose cracks grow slowly under a load it carried at first, in place of `rupture_k`:
    /// its strength goes as t^(-1/n) from the minute it was measured over. `(n, sure)`: `sure` is
    /// the share of its mean strength that all but a few bear.
    pub cracks: Option<(f64, f64)>,
}

impl CreepLaw {
    /// Hours the short-term strength of what cracks slowly is measured over: a minute.
    const MEASURED: f64 = 1.0 / 60.0;

    /// The share of its short-term strength left after `hours`.
    pub fn left(&self, hours: f64) -> f64 {
        match self.cracks {
            Some((n, sure)) => sure * (hours / Self::MEASURED).max(1.0).dpowf(-1.0 / n),
            None => (1.0 - self.rupture_k * (hours.max(crate::creep::T0_HOURS) / crate::creep::T0_HOURS).dlog10()).max(0.0),
        }
    }

    /// Hours until `share` of its short-term strength (under 1) breaks it.
    pub fn lasts(&self, share: f64) -> f64 {
        match self.cracks {
            Some((n, sure)) => Self::MEASURED * (share / sure).dpowf(-n),
            None => crate::creep::T0_HOURS * 10f64.dpowf((1.0 - share) / self.rupture_k),
        }
    }
}

/// What kind of thing a material is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    Plastic,
    Aluminium,
    Steel,
    Stainless,
    /// Brass, copper, titanium, magnesium, zinc.
    Metal,
    Wood,
    Composite,
    Rubber,
    /// Glass and porcelain: stiff, and it breaks before it bends.
    Ceramic,
}

impl Class {
    pub const ALL: [Class; 9] = [Class::Aluminium, Class::Steel, Class::Stainless, Class::Metal, Class::Plastic, Class::Wood, Class::Composite, Class::Rubber, Class::Ceramic];
    pub fn is_metal(self) -> bool {
        matches!(self, Class::Aluminium | Class::Steel | Class::Stainless | Class::Metal)
    }
    /// What a list of them is headed.
    pub fn title(self) -> &'static str {
        match self {
            Class::Plastic => "Plastics",
            Class::Aluminium => "Aluminium",
            Class::Steel => "Steel",
            Class::Stainless => "Stainless steel",
            Class::Metal => "Other metals",
            Class::Wood => "Wood",
            Class::Composite => "Composites",
            Class::Rubber => "Rubber",
            Class::Ceramic => "Glass and ceramic",
        }
    }
}

/// How a part is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Made {
    /// In layers, on a 3D printer.
    Printed,
    /// Cut from a block or bar with rotating tools.
    Machined,
    /// Bent from flat sheet.
    Sheet,
    /// Cut out of flat sheet, by laser, water jet or router.
    Cut,
    /// Injected into a mould.
    Moulded,
    /// Poured or injected as metal.
    Cast,
}

impl Made {
    pub const ALL: [Made; 6] = [Made::Machined, Made::Sheet, Made::Cut, Made::Moulded, Made::Cast, Made::Printed];
    /// As a design writes it: `made: machined`.
    pub fn word(self) -> &'static str {
        match self {
            Made::Printed => "printed",
            Made::Machined => "machined",
            Made::Sheet => "sheet",
            Made::Cut => "cut",
            Made::Moulded => "moulded",
            Made::Cast => "cast",
        }
    }
    /// By any of its spellings.
    pub fn named(word: &str) -> Option<Made> {
        Some(match word.to_ascii_lowercase().as_str() {
            "printed" | "print" => Made::Printed,
            "machined" | "milled" | "turned" | "cnc" => Made::Machined,
            "sheet" | "bent" | "folded" => Made::Sheet,
            "cut" | "laser" | "waterjet" | "routed" => Made::Cut,
            "moulded" | "molded" | "injected" => Made::Moulded,
            "cast" | "die_cast" | "diecast" => Made::Cast,
            _ => return None,
        })
    }
}

/// Whether a material is as strong every way, and which way the odd one out runs (`_z` in
/// [`Material`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Grain {
    /// The same every way.
    Even,
    /// Across the layers of a print: weaker.
    Layers,
    /// Through the thickness of a sheet built of plies or fibres: weaker.
    Sheet,
    /// Along the grain of wood: stronger.
    Along,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: &'static str,
    /// Spellings a design may use (compared without case, spaces, `-`, `_` or `+`).
    pub aliases: &'static [&'static str],
    /// g/cm³
    pub density: f64,
    /// Young's modulus along the layers (MPa).
    pub e_xy: f64,
    /// Young's modulus across the layers (MPa).
    pub e_z: f64,
    pub poisson: f64,
    /// Tensile strength along the layers (MPa).
    pub tensile_xy: f64,
    /// Tensile strength across the layers, the layer bond (MPa). Lower than along.
    pub tensile_z: f64,
    /// Tensile yield along the layers (MPa).
    pub yield_xy: f64,
    /// Elongation at break along the layers (fraction).
    pub elongation_xy: f64,
    /// Elongation at break across the layers (fraction).
    pub elongation_z: f64,
    /// Glass transition (°C); infinite for what has none.
    pub glass_transition: f64,
    /// Heat deflection temperature at 0.45 MPa (°C); infinite for what has none.
    pub hdt: f64,
    /// Softening (Vicat B / practical) temperature (°C).
    pub softening: f64,
    /// W/(m·K)
    pub thermal_conductivity: f64,
    /// J/(kg·K)
    pub specific_heat: f64,
    /// Linear thermal expansion (1/K), along the layers.
    pub cte: f64,
    /// `None`: nothing published that this table trusts.
    pub fatigue: Option<SnCurve>,
    pub creep: Option<CreepLaw>,
    /// Dry friction coefficient against itself.
    pub friction: f64,
    /// Strain a snap or flexure can take once (assembly only), along the layers.
    pub strain_single: f64,
    /// Strain it can take over and over (snaps that open and close), along the layers.
    pub strain_repeated: f64,
    /// Where the numbers come from, by group.
    pub sources: &'static str,
    pub class: Class,
    /// How parts of it are made unless they say.
    pub made: Made,
    pub grain: Grain,
    /// Shear modulus and strength along the layers, plies or grain (MPa), where measured.
    pub g_z: Option<f64>,
    pub shear_z: Option<f64>,
    /// Of plywood, whose plies run two ways square to each other: how stiff and strong the sheet is
    /// sheared in its own plane (MPa), far less than an even one of its stiffness along them.
    pub g_plane: Option<f64>,
    pub shear_plane: Option<f64>,
    /// Contraction across the odd way when pulled along it, where measured.
    pub poisson_z: Option<f64>,
    /// How warm it may get: under a light load (0.45 MPa) and a heavy one (1.8 MPa), °C. A
    /// plastic's heat deflection temperatures; for anything else, and for one that has none, the
    /// highest it is used at.
    pub warm: (f64, f64),
    /// Partly crystalline (nylon, PP, acetal): stays usable above its glass transition.
    pub semi_crystalline: bool,
    /// Worn away sliding on itself, dry, mm³/(N·m).
    pub wear: Option<f64>,
    /// Breaks without yielding first (cast iron, acrylic, wood): `yield_xy` is what breaks it.
    pub brittle: bool,
    /// The same plastic as moulded or as stock, for a printed one that has a row of its own there.
    pub solid: Option<&'static str>,
    /// A plastic sold as filament (or resin) as well.
    pub prints: bool,
    /// Bent as sheet: the least inside radius, in thicknesses.
    pub bend: Option<f64>,
    /// The layer of bent sheet that keeps its length: its share of the thickness from the inside
    /// (the K-factor). `None`: DIN 6935, by how tight the bend is.
    pub neutral: Option<f64>,
    /// A metal that creeps in a warm room (zinc).
    pub creeps_cold: bool,
    /// How well its surface radiates against a black one, where the design says (its finish).
    pub emissivity: Option<f64>,
}

/// What the printed plastics have in common.
const PRINTED: Material = Material {
    name: "",
    aliases: &[],
    density: 0.0,
    e_xy: 0.0,
    e_z: 0.0,
    poisson: 0.35,
    tensile_xy: 0.0,
    tensile_z: 0.0,
    yield_xy: 0.0,
    elongation_xy: 0.0,
    elongation_z: 0.0,
    glass_transition: 0.0,
    hdt: 0.0,
    softening: 0.0,
    thermal_conductivity: 0.2,
    specific_heat: 1500.0,
    cte: 0.0,
    fatigue: None,
    creep: None,
    friction: 0.35,
    strain_single: 0.0,
    strain_repeated: 0.0,
    sources: SRC_STD,
    class: Class::Plastic,
    made: Made::Printed,
    grain: Grain::Layers,
    g_z: None,
    shear_z: None,
    g_plane: None,
    shear_plane: None,
    poisson_z: None,
    warm: (0.0, 0.0),
    semi_crystalline: false,
    wear: None,
    brittle: false,
    solid: None,
    prints: true,
    bend: None,
    neutral: None,
    creeps_cold: false,
    emissivity: None,
};

const SRC_STD: &str = "mechanical [DS]; thermal, Poisson, friction [HB]; fatigue and creep [LIT]; snap strains [DG]";

/// The table: the one table of printed materials. `ploceus_eval::material` and `matprops` read
/// their printed materials (densities, `material(PLA).yield`, …) from here, so a check and a
/// simulation see the same numbers. Printed at 100 % infill, room temperature, dry (nylon: conditioned at 50 % RH).
pub const MATERIALS: &[Material] = &[
    Material {
        name: "PLA",
        aliases: &["pla", "plaplus", "pla+"],
        density: 1.24,
        e_xy: 3000.0,
        e_z: 2600.0,
        poisson: 0.35,
        tensile_xy: 50.0,
        tensile_z: 30.0,
        yield_xy: 50.0,
        elongation_xy: 0.04,
        elongation_z: 0.015,
        glass_transition: 60.0,
        hdt: 55.0,
        softening: 60.0,
        thermal_conductivity: 0.13,
        specific_heat: 1800.0,
        cte: 68e-6,
        fatigue: Some(TIRES_PLA),
        creep: Some(CreepLaw { a: 0.08, n: 0.25, sigma_n: 20.0, rupture_k: 0.08, cracks: None }),
        friction: 0.35,
        strain_single: 0.02,
        strain_repeated: 0.012,
        sources: SRC_STD,
        warm: (55.0, 52.0),
        wear: Some(2.0e-4),
        ..PRINTED
    },
    Material {
        name: "PETG",
        aliases: &["petg", "pet"],
        density: 1.27,
        e_xy: 2000.0,
        e_z: 1800.0,
        poisson: 0.38,
        tensile_xy: 48.0,
        tensile_z: 32.0,
        yield_xy: 45.0,
        elongation_xy: 0.08,
        elongation_z: 0.03,
        glass_transition: 80.0,
        hdt: 70.0,
        softening: 82.0,
        thermal_conductivity: 0.20,
        specific_heat: 1200.0,
        cte: 60e-6,
        fatigue: Some(TIRES_PETG),
        creep: Some(CreepLaw { a: 0.10, n: 0.25, sigma_n: 19.0, rupture_k: 0.08, cracks: None }),
        friction: 0.30,
        strain_single: 0.03,
        strain_repeated: 0.02,
        sources: SRC_STD,
        warm: (70.0, 64.0),
        wear: Some(1.5e-4),
        ..PRINTED
    },
    Material {
        // (Strength: the mean of nine sets of prints pulled, 25 to 44 MPa; `docs/material-sources.md`.)
        name: "ABS",
        aliases: &["abs"],
        density: 1.04,
        e_xy: 2100.0,
        e_z: 1800.0,
        poisson: 0.35,
        tensile_xy: 30.0,
        tensile_z: 19.0,
        yield_xy: 30.0,
        elongation_xy: 0.06,
        elongation_z: 0.02,
        glass_transition: 105.0,
        hdt: 95.0,
        softening: 100.0,
        thermal_conductivity: 0.17,
        specific_heat: 1400.0,
        cte: 90e-6,
        fatigue: Some(TIRES_ASA),
        creep: Some(CreepLaw { a: 0.10, n: 0.25, sigma_n: 16.0, rupture_k: 0.08, cracks: None }),
        friction: 0.40,
        strain_single: 0.025,
        strain_repeated: 0.015,
        sources: SRC_STD,
        warm: (95.0, 88.0),
        wear: Some(2.5e-4),
        solid: Some("ABS (moulded)"),
        ..PRINTED
    },
    Material {
        // (Strength: the mean of three sets, 19 to 45 MPa.)
        name: "ASA",
        aliases: &["asa"],
        density: 1.07,
        e_xy: 2000.0,
        e_z: 1800.0,
        poisson: 0.35,
        tensile_xy: 32.0,
        tensile_z: 21.0,
        yield_xy: 30.0,
        elongation_xy: 0.08,
        elongation_z: 0.025,
        glass_transition: 100.0,
        hdt: 95.0,
        softening: 98.0,
        thermal_conductivity: 0.17,
        specific_heat: 1300.0,
        cte: 95e-6,
        fatigue: Some(TIRES_ASA),
        creep: Some(CreepLaw { a: 0.10, n: 0.25, sigma_n: 17.0, rupture_k: 0.08, cracks: None }),
        friction: 0.40,
        strain_single: 0.025,
        strain_repeated: 0.015,
        sources: SRC_STD,
        warm: (95.0, 85.0),
        wear: Some(2.5e-4),
        ..PRINTED
    },
    Material {
        name: "TPU",
        aliases: &["tpu", "flex", "tpe", "tpu95a"],
        density: 1.21,
        e_xy: 26.0,
        e_z: 22.0,
        poisson: 0.48,
        tensile_xy: 35.0,
        tensile_z: 20.0,
        // Elastomer: no sharp yield; this is the stress at about 25 % strain, where linear
        // models stop being useful.
        yield_xy: 8.0,
        elongation_xy: 5.0,
        elongation_z: 3.0,
        glass_transition: -24.0,
        hdt: 50.0,
        softening: 80.0,
        thermal_conductivity: 0.19,
        specific_heat: 1800.0,
        cte: 160e-6,
        fatigue: Some(SnCurve::printed(35.0)),
        creep: Some(CreepLaw { a: 0.30, n: 0.20, sigma_n: 4.0, rupture_k: 0.10, cracks: None }),
        friction: 0.60,
        strain_single: 0.50,
        strain_repeated: 0.30,
        sources: SRC_STD,
        warm: (80.0, 60.0),
        wear: Some(1.0e-4),
        semi_crystalline: true,
        ..PRINTED
    },
    Material {
        // (Strength: the mean of three sets, 32 to 37 MPa.)
        name: "Nylon PA12",
        aliases: &["pa12", "nylon12", "nylon"],
        density: 1.01,
        e_xy: 1600.0,
        e_z: 1400.0,
        poisson: 0.40,
        tensile_xy: 34.0,
        tensile_z: 26.0,
        yield_xy: 30.0,
        elongation_xy: 0.15,
        elongation_z: 0.05,
        glass_transition: 45.0,
        hdt: 140.0,
        softening: 170.0,
        thermal_conductivity: 0.24,
        specific_heat: 1700.0,
        cte: 100e-6,
        fatigue: Some(TIRES_PA),
        creep: Some(CreepLaw { a: 0.15, n: 0.25, sigma_n: 15.0, rupture_k: 0.07, cracks: None }),
        friction: 0.30,
        strain_single: 0.05,
        strain_repeated: 0.03,
        sources: SRC_STD,
        warm: (140.0, 60.0),
        wear: Some(2.0e-5),
        semi_crystalline: true,
        ..PRINTED
    },
    Material {
        name: "Nylon PA6",
        aliases: &["pa6", "pa", "nylon6"],
        density: 1.14,
        e_xy: 2000.0,
        e_z: 1700.0,
        poisson: 0.40,
        tensile_xy: 55.0,
        tensile_z: 40.0,
        yield_xy: 50.0,
        elongation_xy: 0.10,
        elongation_z: 0.04,
        glass_transition: 50.0,
        hdt: 160.0,
        softening: 180.0,
        thermal_conductivity: 0.25,
        specific_heat: 1600.0,
        cte: 85e-6,
        fatigue: Some(TIRES_PA),
        creep: Some(CreepLaw { a: 0.18, n: 0.25, sigma_n: 18.0, rupture_k: 0.07, cracks: None }),
        friction: 0.30,
        strain_single: 0.05,
        strain_repeated: 0.03,
        sources: SRC_STD,
        warm: (160.0, 60.0),
        wear: Some(1.5e-5),
        semi_crystalline: true,
        ..PRINTED
    },
    Material {
        name: "PLA-CF",
        aliases: &["placf", "placarbon", "placarbonfiber", "placarbonfibre"],
        density: 1.29,
        e_xy: 6500.0,
        e_z: 3000.0,
        poisson: 0.33,
        tensile_xy: 55.0,
        tensile_z: 25.0,
        yield_xy: 52.0,
        elongation_xy: 0.02,
        elongation_z: 0.01,
        glass_transition: 60.0,
        hdt: 58.0,
        softening: 62.0,
        thermal_conductivity: 0.20,
        specific_heat: 1500.0,
        cte: 40e-6,
        fatigue: Some(TIRES_PLA),
        creep: Some(CreepLaw { a: 0.05, n: 0.25, sigma_n: 22.0, rupture_k: 0.07, cracks: None }),
        friction: 0.30,
        strain_single: 0.012,
        strain_repeated: 0.008,
        sources: SRC_STD,
        warm: (58.0, 55.0),
        wear: Some(1.5e-4),
        ..PRINTED
    },
    Material {
        name: "PETG-CF",
        aliases: &["petgcf", "petgcarbon", "petgcarbonfiber", "petgcarbonfibre"],
        density: 1.30,
        e_xy: 5000.0,
        e_z: 2400.0,
        poisson: 0.35,
        tensile_xy: 50.0,
        tensile_z: 28.0,
        yield_xy: 48.0,
        elongation_xy: 0.03,
        elongation_z: 0.012,
        glass_transition: 80.0,
        hdt: 75.0,
        softening: 82.0,
        thermal_conductivity: 0.25,
        specific_heat: 1250.0,
        cte: 35e-6,
        fatigue: Some(TIRES_PETG),
        creep: Some(CreepLaw { a: 0.06, n: 0.25, sigma_n: 20.0, rupture_k: 0.07, cracks: None }),
        friction: 0.30,
        strain_single: 0.015,
        strain_repeated: 0.01,
        sources: SRC_STD,
        warm: (75.0, 68.0),
        wear: Some(1.0e-4),
        ..PRINTED
    },
    Material {
        name: "PA-CF",
        aliases: &["pacf", "pa12cf", "pa6cf", "nyloncf", "nyloncarbon", "nyloncarbonfiber", "nyloncarbonfibre"],
        density: 1.15,
        e_xy: 7000.0,
        e_z: 2800.0,
        poisson: 0.36,
        tensile_xy: 80.0,
        tensile_z: 40.0,
        yield_xy: 75.0,
        elongation_xy: 0.03,
        elongation_z: 0.015,
        glass_transition: 55.0,
        hdt: 170.0,
        softening: 190.0,
        thermal_conductivity: 0.35,
        specific_heat: 1500.0,
        cte: 25e-6,
        fatigue: Some(TIRES_PA),
        creep: Some(CreepLaw { a: 0.08, n: 0.25, sigma_n: 30.0, rupture_k: 0.06, cracks: None }),
        friction: 0.30,
        strain_single: 0.015,
        strain_repeated: 0.01,
        sources: SRC_STD,
        warm: (170.0, 110.0),
        wear: Some(8.0e-6),
        semi_crystalline: true,
        ..PRINTED
    },
];

fn squash(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, ' ' | '-' | '_' | '+')).flat_map(char::to_lowercase).collect()
}

/// Find a material by name or alias (`"PETG"`, `"pa12"`, `"PLA-CF"`, `"nylon"`).
pub fn lookup(name: &str) -> Option<&'static Material> {
    let key = squash(name);
    // `pla+` squashes to `pla`, so check exact names before aliases.
    all().find(|m| squash(m.name) == key).or_else(|| all().find(|m| m.aliases.iter().any(|a| squash(a) == key)))
}

/// Whether `a` and `b` are spellings of one name.
pub fn same_name(a: &str, b: &str) -> bool {
    squash(a) == squash(b)
}

/// Every material: the printed plastics first, then [`crate::stock::STOCK`].
pub fn all() -> impl Iterator<Item = &'static Material> {
    MATERIALS.iter().chain(crate::stock::STOCK.iter())
}

/// All table names, for "did you mean" messages.
pub fn names() -> Vec<&'static str> {
    all().map(|m| m.name).collect()
}

impl Material {
    /// Its name as a design writes it: one word where it has one, with its number; else quoted.
    pub fn word(&self) -> String {
        let word = |w: &&str| w.starts_with(|c: char| c.is_ascii_alphabetic()) && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        let numbered = |w: &str| w.contains(|c: char| c.is_ascii_digit());
        let words: Vec<&str> = std::iter::once(self.name).chain(self.aliases.iter().copied()).filter(word).collect();
        words.iter().find(|w| numbered(w) == numbered(self.name)).or(words.first()).map_or_else(|| format!("\"{}\"", self.name), |w| w.to_string())
    }

    /// Shear modulus in the layer plane (MPa): isotropic relation, but of plywood.
    pub fn g_xy(&self) -> f64 {
        self.g_plane.unwrap_or(self.e_xy / (2.0 * (1.0 + self.poisson)))
    }
    /// Shear modulus across the layers (MPa). Assumption: isotropic relation on the across-layer
    /// modulus, since printed-part shear data is scarce.
    pub fn g_z(&self) -> f64 {
        self.g_z.unwrap_or(self.e_z / (2.0 * (1.0 + self.poisson)))
    }
    /// How much it narrows across the odd way when pulled along it.
    pub fn nu_z(&self) -> f64 {
        self.poisson_z.unwrap_or(self.poisson * self.e_z / self.e_xy)
    }
    /// Interlayer shear strength S (MPa). Assumption: S = Z·X/√(2X² + Z²) (about Z/√2), the
    /// largest value for which Tsai-Hill strength falls steadily from along to across the
    /// layers; measured printed interlayer shear is 0.6–0.75 of Z [LIT].
    pub fn shear_strength_z(&self) -> f64 {
        if let Some(s) = self.shear_z {
            return s;
        }
        let (x, z) = (self.tensile_xy, self.tensile_z);
        if self.grain == Grain::Even {
            return x / 3f64.sqrt();
        }
        z * x / (2.0 * x * x + z * z).sqrt()
    }
    /// Shear strength for thread stripping and pull-out (MPa), from the weaker (across-layer)
    /// tensile strength by von Mises: τ = σ/√3. Conservative for any screw direction.
    pub fn shear_strength(&self) -> f64 {
        self.shear_z.unwrap_or(self.tensile_z.min(self.tensile_xy) / 3f64.sqrt())
    }
    /// Yield strain along the layers.
    pub fn yield_strain(&self) -> f64 {
        self.yield_xy / self.e_xy
    }
    /// How deep the material that breaks at once is, in mm: twice its critical distance, (K / strength)² / π
    /// (the line method of Taylor, *The Theory of Critical Distances*, 2007). What a notch puts on less
    /// than that depth does not break it. None for a metal that gives: it yields at its highest spot long
    /// before anything breaks, and that it yields is what a strength check asks.
    ///
    /// Printed PLA: 4.6 mm and ABS 4.1, measured on notched bars (Ahmed and Susmel 2018; Ng and Susmel
    /// 2020), to within a fifth. The others by their toughness and strength as published, to a digit.
    pub fn carries(&self, printed: bool) -> Option<f64> {
        let is = |n: &str| self.name.starts_with(n);
        Some(match self.class {
            _ if is("Grey cast iron") => 7.0,
            Class::Ceramic => 0.1,
            c if c.is_metal() && !self.brittle => return None,
            c if c.is_metal() => 0.1,
            Class::Rubber => 8.0,
            Class::Wood | Class::Composite => 3.0,
            _ if self.brittle => 0.2,
            _ if is("PLA") && printed => 9.2,
            _ if printed => 8.2,
            _ => 2.0,
        })
    }

    /// The same of the bond between printed layers, which is less tough (K about 1.5 to 2 MPa√m).
    pub fn carries_across(&self, printed: bool) -> Option<f64> {
        self.carries(printed).map(|d| d.min(3.0))
    }

    /// The same of what breaks after `cycles` loads. Printed PLA: 16.4 N^-0.242 mm, twice (Ezeh and
    /// Susmel 2020), and no other printed plastic is measured. Metals: [`Material::crack_starts_in`]; cast iron 3 to 4.
    pub fn lasts(&self, printed: bool, cycles: f64) -> f64 {
        let once = self.carries(printed).unwrap_or(f64::INFINITY);
        if self.name.starts_with("Grey cast iron") {
            6.0
        } else if self.class == Class::Plastic && printed && !self.brittle {
            once.min(2.0 * 16.4 * cycles.max(1.0).dpowf(-0.242))
        } else {
            once.min(self.crack_starts_in(cycles))
        }
    }

    /// How deep the metal is that a crack under repeated loads starts in, in mm: twice (K / S)² / π, by the range of
    /// stress intensity K under which a crack does not grow and the range S a smooth bar bears for good, both to and fro
    /// (the line method of Taylor and Susmel). What breaks sooner does so by more of it: in steel as N^-0.33 (seven measured,
    /// 0.27 to 0.57), in aluminium as N^-0.1 (Hu, Berto, Hong and Susmel 2019, table 1; En3B Susmel and Taylor 2007), from the
    /// four millionth on: that has the five steels of that table right on average at a million.
    ///
    /// Of steels K is 135 / √HV MPa√m (Atzori, Rigon and Meneghetti; in F. Collini's thesis, Padova 2025, eq. 3.47), the
    /// hardness a third of the strength (ISO 18265). At a million loads that gives S235 1.4 mm, 304 1.0 and 1045 0.29; mild
    /// steels were measured at 1.0 and 1.4, 304L at 1.6, 1045 at 0.14. Titanium 7, the middle of eight (the same thesis, table 4.1);
    /// wrought aluminium 4 (2024; Susmel, ECF16, table 1). A356 and a magnesium (AM50) are Hu's. The rest is not known, and has
    /// 0.2 as all metals had once: a fifth of what mild steel has, and four times what a hard one has.
    fn crack_starts_in(&self, cycles: f64) -> f64 {
        const UNKNOWN: f64 = 0.2;
        // (Measured from there to about the last.)
        let n = cycles.clamp(1e5, 1e7);
        let is = |n: &str| self.name.starts_with(n);
        let (k, sooner) = match self.class {
            _ if is("Aluminium A356") => return 2.0 * 1.93 * n.dpowf(-0.088),
            _ if is("Magnesium") => return 2.0 * 56.62 * n.dpowf(-0.476),
            Class::Steel | Class::Stainless if self.made != Made::Cast => (135.0 / (self.tensile_xy / 3.2).sqrt(), 0.33),
            Class::Aluminium if self.made != Made::Cast => (4.0, 0.1),
            _ if is("Titanium") => (7.0, 0.0),
            _ => return UNKNOWN,
        };
        // (Of a polished bar, as both were measured on.)
        let bears = 2.0 * self.fatigue_strength(1e7) / machined(self.tensile_xy);
        let deep = 2.0 / std::f64::consts::PI * (k / bears).powi(2) * 1e3 * (4e6 / n).max(1.0).dpowf(sooner);
        // (No more than the softest steel measured, FeP04.)
        if deep.is_finite() { deep.min(2.0 * 45.5 * n.dpowf(-0.303)) } else { UNKNOWN }
    }

    /// Fatigue strength amplitude (MPa) at `cycles`, fully reversed, along the layers. NaN for a material
    /// with no fatigue data.
    pub fn fatigue_strength(&self, cycles: f64) -> f64 {
        self.fatigue.map_or(f64::NAN, |f| f.at(cycles))
    }
    /// What it conducts and holds of heat and how it grows, where they are known (one a design
    /// gives may leave them out).
    pub fn conducts(&self) -> Option<f64> {
        Some(self.thermal_conductivity).filter(|x| x.is_finite())
    }
    pub fn holds_heat(&self) -> Option<f64> {
        Some(self.specific_heat).filter(|x| x.is_finite())
    }
    pub fn grows(&self) -> Option<f64> {
        Some(self.cte).filter(|x| x.is_finite())
    }
    /// The temperature a loaded part of it gives way at, for one that softens.
    pub fn softens(&self) -> Option<f64> {
        Some(self.hdt).filter(|x| x.is_finite())
    }
    /// The same material the same every way: a printed plastic moulded or machined instead. As
    /// strong as along its layers, which it does not lose to a bond.
    pub fn evened(&self) -> Material {
        Material { e_z: self.e_xy, tensile_z: self.tensile_xy, elongation_z: self.elongation_xy, grain: Grain::Even, g_z: None, shear_z: None, g_plane: None, shear_plane: None, poisson_z: None, ..self.clone() }
    }
    /// A plastic sold as stock, printed: weaker, and more so across the layers, by as much as the
    /// printed plastics here lose on average.
    pub fn layered(&self) -> Material {
        Material {
            e_xy: 0.9 * self.e_xy,
            e_z: 0.8 * self.e_xy,
            tensile_xy: 0.85 * self.tensile_xy,
            tensile_z: 0.53 * self.tensile_xy,
            yield_xy: 0.85 * self.yield_xy,
            elongation_xy: self.elongation_xy.min(0.10),
            elongation_z: self.elongation_xy.min(0.10) * 0.4,
            fatigue: self.fatigue.map(|_| if self.name == "Polycarbonate" { TIRES_PC } else { SnCurve::printed(0.85 * self.tensile_xy) }),
            grain: Grain::Layers,
            ..self.clone()
        }
    }
    /// Orthotropic view of this material printed with `up` as the build direction.
    pub fn printed(&self, up: Vec3) -> PrintFrame<'_> {
        PrintFrame::new(self, up)
    }
}

/// The material oriented in space: `up` is the print build direction (across the layers);
/// `a`, `b` span the layer plane. Transversely isotropic about `up`.
#[derive(Clone, Debug)]
pub struct PrintFrame<'m> {
    pub material: &'m Material,
    pub up: Vec3,
    pub a: Vec3,
    pub b: Vec3,
}

/// 6×6 matrix in Voigt order [11, 22, 33, 23, 13, 12] with engineering shear strains.
pub type Mat6 = [[f64; 6]; 6];

impl<'m> PrintFrame<'m> {
    pub fn new(material: &'m Material, up: Vec3) -> PrintFrame<'m> {
        let up = up.try_normalized().unwrap_or(Vec3::Z);
        let a = up.any_perpendicular();
        let b = up.cross(a);
        PrintFrame { material, up, a, b }
    }

    /// The same with its plies along `way`, and square to it.
    pub fn laid(self, way: Vec3) -> PrintFrame<'m> {
        let Some(a) = (way - self.up * way.dot(self.up)).try_normalized() else { return self };
        PrintFrame { a, b: self.up.cross(a), ..self }
    }

    /// Of the pull `dir`, how much of it shears a sheet between its two ways: cos² · cos² of the two.
    fn between(&self, dir: Vec3) -> f64 {
        let d = dir.try_normalized().unwrap_or(self.a);
        let (p, q) = (d.dot(self.a), d.dot(self.b));
        p * p * q * q
    }

    /// Shear modulus of a cut square to `n` that slides along `d` (MPa).
    pub fn shear_modulus(&self, n: Vec3, d: Vec3) -> f64 {
        let s = self.compliance_world();
        let t = [2.0 * n.x * d.x, 2.0 * n.y * d.y, 2.0 * n.z * d.z, n.y * d.z + n.z * d.y, n.x * d.z + n.z * d.x, n.x * d.y + n.y * d.x];
        let give: f64 = (0..6).map(|i| t[i] * (0..6).map(|j| s[i][j] * t[j]).sum::<f64>()).sum();
        1.0 / give
    }

    /// Cosine squared of the angle between `dir` and the up (across-layer) direction.
    fn cos2_up(&self, dir: Vec3) -> f64 {
        let d = dir.try_normalized().unwrap_or(self.a);
        let c = d.dot(self.up);
        c * c
    }

    /// Young's modulus for uniaxial stress along `dir` (MPa): transversely isotropic compliance
    /// 1/E(θ) = s⁴/E_xy + c⁴/E_z + (1/G_z − 2ν/E_xy) s²c², θ measured from up.
    pub fn modulus_along(&self, dir: Vec3) -> f64 {
        let m = self.material;
        let c2 = self.cos2_up(dir);
        let s2 = 1.0 - c2;
        let mut inv = s2 * s2 / m.e_xy + c2 * c2 / m.e_z + (1.0 / m.g_z() - 2.0 * m.nu_z() / m.e_z) * s2 * c2;
        if let Some(g) = m.g_plane {
            inv += (1.0 / g - 2.0 * (1.0 + m.poisson) / m.e_xy) * self.between(dir);
        }
        1.0 / inv
    }

    /// Tensile strength for uniaxial stress along `dir` (MPa), Tsai-Hill:
    /// 1/σ² = s⁴/X² + c⁴/Z² + (1/S² − 1/X²) s²c², X along layers, Z across, S interlayer shear.
    pub fn strength_along(&self, dir: Vec3) -> f64 {
        let m = self.material;
        let c2 = self.cos2_up(dir);
        let s2 = 1.0 - c2;
        let (x, z, s) = (m.tensile_xy, m.tensile_z, m.shear_strength_z());
        // (The strength of the stronger way carries the coupling, whichever that is.)
        let strong = x.max(z);
        let mut inv = s2 * s2 / (x * x) + c2 * c2 / (z * z) + (1.0 / (s * s) - 1.0 / (strong * strong)) * s2 * c2;
        if let Some(t) = m.shear_plane {
            inv += (1.0 / (t * t) - 3.0 / (x * x)) * self.between(dir);
        }
        1.0 / inv.sqrt()
    }

    /// Elongation at break along `dir`, interpolated on cos²θ between the along and across values.
    pub fn elongation_along(&self, dir: Vec3) -> f64 {
        let c2 = self.cos2_up(dir);
        self.material.elongation_xy * (1.0 - c2) + self.material.elongation_z * c2
    }

    /// Allowed repeated strain along `dir`: the along-layer value, scaled down by the elongation
    /// ratio as the direction turns across the layers.
    pub fn strain_repeated_along(&self, dir: Vec3) -> f64 {
        self.material.strain_repeated * self.elongation_along(dir) / self.material.elongation_xy
    }

    /// Allowed one-time strain along `dir`, scaled the same way.
    pub fn strain_single_along(&self, dir: Vec3) -> f64 {
        self.material.strain_single * self.elongation_along(dir) / self.material.elongation_xy
    }

    /// Compliance in the print frame (axes a, b, up).
    pub fn compliance_local(&self) -> Mat6 {
        let m = self.material;
        let (e1, e3, nu) = (m.e_xy, m.e_z, m.poisson);
        let mut s = [[0.0; 6]; 6];
        s[0][0] = 1.0 / e1;
        s[1][1] = 1.0 / e1;
        s[2][2] = 1.0 / e3;
        s[0][1] = -nu / e1;
        s[1][0] = -nu / e1;
        // ν13 = ν (contraction across the layers under in-plane load); ν31 = ν·E3/E1 keeps symmetry.
        let n3 = m.nu_z() / e3;
        s[0][2] = -n3;
        s[2][0] = -n3;
        s[1][2] = -n3;
        s[2][1] = -n3;
        s[3][3] = 1.0 / m.g_z();
        s[4][4] = 1.0 / m.g_z();
        s[5][5] = 1.0 / m.g_xy();
        s
    }

    /// Stiffness in the print frame (inverse of the compliance).
    pub fn stiffness_local(&self) -> Mat6 {
        invert6(&self.compliance_local()).expect("material compliance is positive definite")
    }

    /// Stiffness in world axes (x, y, z), rotated from the print frame by the Bond matrix.
    pub fn stiffness_world(&self) -> Mat6 {
        let m = bond(self.rotation());
        let c = self.stiffness_local();
        mat6_mul(&mat6_mul(&m, &c), &transpose6(&m))
    }

    /// Compliance in world axes.
    pub fn compliance_world(&self) -> Mat6 {
        invert6(&self.stiffness_world()).expect("material stiffness is positive definite")
    }

    /// Q[i][j] = world_i · local_j (columns are a, b, up).
    fn rotation(&self) -> [[f64; 3]; 3] {
        let cols = [self.a, self.b, self.up];
        let mut q = [[0.0; 3]; 3];
        for (j, c) in cols.iter().enumerate() {
            q[0][j] = c.x;
            q[1][j] = c.y;
            q[2][j] = c.z;
        }
        q
    }
}

/// Bond stress-transformation matrix for σ' = a σ aᵀ, Voigt order [11,22,33,23,13,12].
fn bond(a: [[f64; 3]; 3]) -> Mat6 {
    let p = [(1, 2), (2, 0), (0, 1)];
    let mut m = [[0.0; 6]; 6];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = a[i][j] * a[i][j];
        }
        for (k, &(r, s)) in p.iter().enumerate() {
            m[i][3 + k] = 2.0 * a[i][r] * a[i][s];
        }
    }
    for (row, &(i1, i2)) in p.iter().enumerate() {
        for j in 0..3 {
            m[3 + row][j] = a[i1][j] * a[i2][j];
        }
        for (k, &(r, s)) in p.iter().enumerate() {
            m[3 + row][3 + k] = a[i1][r] * a[i2][s] + a[i1][s] * a[i2][r];
        }
    }
    m
}

pub fn mat6_mul(x: &Mat6, y: &Mat6) -> Mat6 {
    let mut r = [[0.0; 6]; 6];
    for i in 0..6 {
        for j in 0..6 {
            r[i][j] = (0..6).map(|k| x[i][k] * y[k][j]).sum();
        }
    }
    r
}

fn transpose6(x: &Mat6) -> Mat6 {
    let mut r = [[0.0; 6]; 6];
    for i in 0..6 {
        for j in 0..6 {
            r[i][j] = x[j][i];
        }
    }
    r
}

/// Gauss-Jordan inverse with partial pivoting; `None` if singular.
pub fn invert6(x: &Mat6) -> Option<Mat6> {
    let mut a = *x;
    let mut inv = [[0.0; 6]; 6];
    for (i, row) in inv.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for col in 0..6 {
        let piv = (col..6).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[piv][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, piv);
        inv.swap(col, piv);
        let d = a[col][col];
        for j in 0..6 {
            a[col][j] /= d;
            inv[col][j] /= d;
        }
        for i in 0..6 {
            if i != col {
                let f = a[i][col];
                if f != 0.0 {
                    for j in 0..6 {
                        a[i][j] -= f * a[col][j];
                        inv[i][j] -= f * inv[col][j];
                    }
                }
            }
        }
    }
    Some(inv)
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;
    use ploceus_geom::v3;

    #[test]
    fn table_is_complete_and_sane() {
        for want in ["PLA", "PETG", "ABS", "ASA", "TPU", "pa12", "pa6", "nylon", "PLA-CF", "petg cf", "PA-CF", "pla+"] {
            assert!(lookup(want).is_some(), "{want}");
        }
        assert_eq!(lookup("nylon").unwrap().name, "Nylon PA12");
        assert_eq!(lookup("PLA").unwrap().name, "PLA");
        assert!(lookup("unobtainium").is_none());
        for m in MATERIALS {
            assert!(m.tensile_z < m.tensile_xy, "{}: z weaker", m.name);
            assert!(m.e_z <= m.e_xy, "{}", m.name);
            assert!(m.elongation_z < m.elongation_xy, "{}", m.name);
            assert!(m.yield_xy <= m.tensile_xy, "{}", m.name);
            assert!(m.poisson > 0.0 && m.poisson < 0.5, "{}", m.name);
            assert!(m.strain_repeated < m.strain_single, "{}", m.name);
            let f = m.fatigue.unwrap();
            assert!(f.b < 0.0 && f.sf > 0.0, "{}", m.name);
            assert!(m.hdt <= m.softening + 1e-9, "{}", m.name);
            // Fatigue strength at 10^6 cycles is a fraction of the tensile strength.
            let r = m.fatigue_strength(1e6) / m.tensile_xy;
            assert!((0.05..0.25).contains(&r), "{}: S(1e6)/UTS = {r}", m.name);
        }
    }

    #[test]
    fn orthotropic_directions() {
        let m = lookup("PLA").unwrap();
        let f = m.printed(v3(0.0, 0.0, 1.0));
        assert!((f.modulus_along(Vec3::X) - m.e_xy).abs() < 1e-9);
        assert!((f.modulus_along(Vec3::Z) - m.e_z).abs() < 1e-9);
        assert!((f.strength_along(Vec3::X) - m.tensile_xy).abs() < 1e-9);
        assert!((f.strength_along(Vec3::Z) - m.tensile_z).abs() < 1e-9);
        assert!((f.elongation_along(Vec3::Z) - m.elongation_z).abs() < 1e-12);
        // Monotone from along to across.
        let mut last = f64::INFINITY;
        for i in 0..=18 {
            let t = (i as f64 * 5.0).to_radians();
            let s = f.strength_along(v3(t.dcos(), 0.0, t.dsin()));
            assert!(s <= last + 1e-9);
            last = s;
        }
        // Printed on its side: up = x, so z is now along the layers.
        let side = m.printed(v3(1.0, 0.0, 0.0));
        assert!((side.strength_along(Vec3::Z) - m.tensile_xy).abs() < 1e-9);
        assert!((side.strength_along(Vec3::X) - m.tensile_z).abs() < 1e-9);
    }

    /// A sheet of birch plywood against bars of it bent on edge: 9.3 GPa along its face plies, 8.4 across
    /// them and 2.0 between the two (Eur. J. Wood Prod. 82 (2024) 341, table 2).
    #[test]
    fn plywood_is_soft_between_its_plies() {
        let m = lookup("plywood").unwrap();
        let up = v3(0.3, -0.5, 0.8).normalized();
        let f = m.printed(up).laid(v3(1.0, 0.2, 0.0));
        let near = |got: f64, want: f64, by: f64| assert!((got / want - 1.0).abs() < by, "{got} for {want}");
        near(f.modulus_along(f.a), 8850.0, 0.06);
        near(f.modulus_along(f.a + f.b), 2000.0, 0.12);
        near(f.shear_modulus(f.a, f.b), 620.0, 1e-9);
        near(f.shear_modulus(up, f.a), 170.0, 1e-9);
        // Pulled at a slant it holds twice what it holds sheared, at most.
        assert!(f.strength_along(f.a + f.b) < 19.0 && f.strength_along(f.b) > 34.9);
        // The same by the whole of its stiffness, any way.
        let s = f.compliance_world();
        for n in [f.a + f.b, v3(0.2, 0.7, -0.4), v3(1.0, 0.0, 0.0)].map(|n| n.normalized()) {
            let e = [n.x * n.x, n.y * n.y, n.z * n.z, n.y * n.z, n.z * n.x, n.x * n.y];
            let c: f64 = (0..6).map(|i| e[i] * (0..6).map(|j| s[i][j] * e[j]).sum::<f64>()).sum();
            near(1.0 / c, f.modulus_along(n), 1e-9);
        }
    }

    #[test]
    fn stiffness_rotation_is_consistent() {
        let m = lookup("PA-CF").unwrap();
        let up = v3(0.3, -0.5, 0.8).normalized();
        let f = m.printed(up);
        let s = f.compliance_world();
        // Uniaxial compliance along any direction n: nᵀ S n in Voigt form equals 1/E(n).
        for n in [up, f.a, f.b, v3(1.0, 0.0, 0.0), v3(0.2, 0.7, -0.4).normalized()] {
            let e = [n.x * n.x, n.y * n.y, n.z * n.z, n.y * n.z, n.z * n.x, n.x * n.y];
            let mut c = 0.0;
            for i in 0..6 {
                for j in 0..6 {
                    c += e[i] * s[i][j] * e[j];
                }
            }
            let want = f.modulus_along(n);
            assert!(((1.0 / c) - want).abs() / want < 1e-9, "{} vs {}", 1.0 / c, want);
        }
        // Symmetric and positive on the diagonal.
        let c = f.stiffness_world();
        for i in 0..6 {
            assert!(c[i][i] > 0.0);
            for j in 0..6 {
                assert!((c[i][j] - c[j][i]).abs() < 1e-6 * c[0][0]);
            }
        }
        // Up = z: world stiffness equals the local one.
        let fz = m.printed(Vec3::Z);
        let (cw, cl) = (fz.stiffness_world(), fz.stiffness_local());
        assert!((cw[2][2] - cl[2][2]).abs() < 1e-6 * cl[2][2]);
        assert!((cw[0][0] - cl[0][0]).abs() < 1e-6 * cl[0][0]);
    }
}

#[cfg(test)]
mod crack_tests {
    use super::*;

    /// How deep a crack starts in, against what is measured: twice the critical distance of the line method.
    #[test]
    fn a_crack_starts_deeper_in_mild_steel_than_in_hard() {
        for m in crate::stock::STOCK.iter().filter(|m| m.class.is_metal()) {
            println!("{:32} {:6.3} {:6.3} {:6.3} mm, bears {:4.0} at 1e6, {:4.0} at 1e7", m.name, m.lasts(false, 1e5), m.lasts(false, 1e6), m.lasts(false, 1e7), m.fatigue_strength(1e6), m.fatigue_strength(1e7));
        }
        // (Measured at 1e5, 1e6, 1e7: FeP04 2.8, 1.4, 0.68 and SAE 1010 1.9, 1.0, 0.56; 304L 3.3, 1.6, 0.74; SAE 1045 0.52,
        // 0.14, 0.14; 42CrMo4 0.087 for good; 2024 0.11, 0.09, 0.07 and 0.2 for good; titanium 0.03.)
        for (n, cycles, from, to) in [
            ("s235", 1e5, 1.5, 2.8), ("s235", 1e6, 0.8, 1.4), ("s235", 1e7, 0.5, 1.0), ("304", 1e6, 0.5, 1.6),
            ("1045", 1e5, 0.3, 0.65), ("1045", 1e6, 0.12, 0.3), ("4140", 1e7, 0.03, 0.09), ("2024", 1e6, 0.08, 0.22), ("ti64", 1e6, 0.02, 0.05),
            ("dx51d", 1e6, 1.0, 1.5), ("a356", 1e6, 1.0, 1.2), ("ductileiron", 1e6, 0.2, 0.2),
        ] {
            let of = lookup(n).unwrap().lasts(false, cycles);
            assert!((from..=to).contains(&of), "{n} at {cycles}: {of}");
        }
    }

    /// Notched bars and sheets pulled to and fro until they broke, against what is allowed here: the best fit of MIL-HDBK-5J,
    /// figures 2.6.9.1.8(b, c), 3.2.3.1.8(g to i), 3.7.6.1.8(c, g, h) and 5.4.1.1.8(b). The stress beside a root of radius r goes as
    /// Creager and Paris have it. The bars were polished, and what is allowed is for a machined face.
    #[test]
    fn notched_metal_bears_about_what_was_measured() {
        // (By name, how many times the stress at the root is that of the section, the radius in mm; and of the measured curve
        // log N = a - b log(S (1 - R)^k - c), in ksi.)
        let bars: [(&str, f64, f64, [f64; 4]); 9] = [
            ("17-4", 3.0, 0.37, [9.10, 2.79, 48.4, 0.67]), ("17-4", 4.0, 0.20, [9.03, 2.91, 26.1, 0.51]),
            ("2024", 2.0, 8.06, [9.2, 3.33, 12.3, 0.68]), ("2024", 4.0, 1.45, [8.3, 3.30, 8.5, 0.66]), ("2024", 5.0, 0.79, [8.9, 3.73, 3.9, 0.56]),
            ("7075", 3.4, 0.25, [9.19, 3.646, 5.36, 0.386]), ("7075", 4.0, 1.45, [10.2, 4.63, 5.3, 0.51]), ("7075", 5.0, 0.79, [7.51, 2.92, 6.7, 0.58]),
            ("ti64", 2.43, 0.64, [24.1, 10.7, 0.0, 0.49]),
        ];
        for (name, kt, r, [a, b, c, k]) in bars {
            let m = lookup(name).unwrap();
            for n in [1e5f64, 1e6] {
                let bore = (10f64.powf((a - n.log10()) / b) + c) / 2f64.powf(k) * 6.894757;
                let d = m.lasts(false, n);
                let u = 1.0 + 2.0 * d / r;
                let mean = kt * r / (2.0 * d) * (u.sqrt() - 1.0 / u.sqrt());
                let of = m.fatigue_strength(n) / mean / bore;
                println!("{name} {kt} {r} at {n}: {of:.2}");
                assert!((0.55..=1.15).contains(&of), "{name}, {kt} at {r} mm, {n} loads: allowed {of} of what it bore");
            }
        }
    }
}
