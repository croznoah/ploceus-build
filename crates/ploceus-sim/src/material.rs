//! Printed-material behaviour: the material table every solver reads, and the orthotropic
//! helper that turns a print up-direction into stiffness and strength along any direction.
//!
//! Units: density g/cm³, moduli and strengths MPa (= N/mm²), strains as fractions (0.03 = 3 %),
//! temperatures °C, thermal conductivity W/(m·K), specific heat J/(kg·K), CTE 1/K.
//!
//! "xy" means along the layers (in the layer plane, along the extrusion roads), "z" means across
//! the layers (the print's up direction), where the layer bond is the weak link. Printed parts
//! are modelled as transversely isotropic about the print up-direction.
//!
//! Source classes (each number below is one of these; none is a guaranteed minimum):
//! - [DS] manufacturer datasheet typical values for 3D-printing filament (Prusament, Polymaker,
//!   BASF Forward AM, eSun, Bambu Lab TDS) for specimens printed at 100 % infill, XY and Z.
//! - [HB] polymer handbook / bulk-resin datasheet typical values (thermal properties, Poisson,
//!   friction) where printing does not change the property much.
//! - [LIT] order-of-magnitude fits from published studies on printed specimens (fatigue:
//!   Afrose 2016, Gomez-Gras 2018, Ezeh & Susmel 2018; creep: Findley power-law fits such as
//!   Mohammadizadeh 2019, Waseem 2020). Fatigue strength at 10⁶ cycles comes out at about 30–40 %
//!   of tensile strength; creep modulus at 1000 h at room temperature at 50–70 % of the short-term
//!   modulus (less for nylon and TPU).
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrintedMaterial {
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
    /// Glass transition (°C).
    pub glass_transition: f64,
    /// Heat deflection temperature at 0.45 MPa (°C).
    pub hdt: f64,
    /// Softening (Vicat B / practical) temperature (°C).
    pub softening: f64,
    /// W/(m·K)
    pub thermal_conductivity: f64,
    /// J/(kg·K)
    pub specific_heat: f64,
    /// Linear thermal expansion (1/K), along the layers.
    pub cte: f64,
    pub fatigue: SnCurve,
    pub creep: CreepLaw,
    /// Dry friction coefficient against itself.
    pub friction: f64,
    /// Strain a snap or flexure can take once (assembly only), along the layers.
    pub strain_single: f64,
    /// Strain it can take over and over (snaps that open and close), along the layers.
    pub strain_repeated: f64,
    /// Where the numbers come from, by group.
    pub sources: &'static str,
}

const SRC_STD: &str = "mechanical [DS]; thermal, Poisson, friction [HB]; fatigue and creep [LIT]; snap strains [DG]";

/// The table: the one table of printed materials. `ploceus_eval::material` and `matprops` read
/// their printed materials (densities, `material(PLA).yield`, …) from here, so a check and a
/// simulation see the same numbers. Printed at 100 % infill, room temperature, dry (nylon: conditioned at 50 % RH).
pub const MATERIALS: &[PrintedMaterial] = &[
    PrintedMaterial {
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
        fatigue: SnCurve { sf: 60.0, b: -0.085 },
        creep: CreepLaw { a: 0.08, n: 0.25, sigma_n: 20.0, rupture_k: 0.08 },
        friction: 0.35,
        strain_single: 0.02,
        strain_repeated: 0.012,
        sources: SRC_STD,
    },
    PrintedMaterial {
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
        fatigue: SnCurve { sf: 58.0, b: -0.075 },
        creep: CreepLaw { a: 0.10, n: 0.25, sigma_n: 19.0, rupture_k: 0.08 },
        friction: 0.30,
        strain_single: 0.03,
        strain_repeated: 0.02,
        sources: SRC_STD,
    },
    PrintedMaterial {
        name: "ABS",
        aliases: &["abs"],
        density: 1.04,
        e_xy: 2100.0,
        e_z: 1800.0,
        poisson: 0.35,
        tensile_xy: 40.0,
        tensile_z: 25.0,
        yield_xy: 40.0,
        elongation_xy: 0.06,
        elongation_z: 0.02,
        glass_transition: 105.0,
        hdt: 95.0,
        softening: 100.0,
        thermal_conductivity: 0.17,
        specific_heat: 1400.0,
        cte: 90e-6,
        fatigue: SnCurve { sf: 48.0, b: -0.08 },
        creep: CreepLaw { a: 0.10, n: 0.25, sigma_n: 16.0, rupture_k: 0.08 },
        friction: 0.40,
        strain_single: 0.025,
        strain_repeated: 0.015,
        sources: SRC_STD,
    },
    PrintedMaterial {
        name: "ASA",
        aliases: &["asa"],
        density: 1.07,
        e_xy: 2000.0,
        e_z: 1800.0,
        poisson: 0.35,
        tensile_xy: 42.0,
        tensile_z: 27.0,
        yield_xy: 40.0,
        elongation_xy: 0.08,
        elongation_z: 0.025,
        glass_transition: 100.0,
        hdt: 95.0,
        softening: 98.0,
        thermal_conductivity: 0.17,
        specific_heat: 1300.0,
        cte: 95e-6,
        fatigue: SnCurve { sf: 50.0, b: -0.08 },
        creep: CreepLaw { a: 0.10, n: 0.25, sigma_n: 17.0, rupture_k: 0.08 },
        friction: 0.40,
        strain_single: 0.025,
        strain_repeated: 0.015,
        sources: SRC_STD,
    },
    PrintedMaterial {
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
        fatigue: SnCurve { sf: 25.0, b: -0.08 },
        creep: CreepLaw { a: 0.30, n: 0.20, sigma_n: 4.0, rupture_k: 0.10 },
        friction: 0.60,
        strain_single: 0.50,
        strain_repeated: 0.30,
        sources: SRC_STD,
    },
    PrintedMaterial {
        name: "Nylon PA12",
        aliases: &["pa12", "nylon12", "nylon"],
        density: 1.01,
        e_xy: 1600.0,
        e_z: 1400.0,
        poisson: 0.40,
        tensile_xy: 45.0,
        tensile_z: 35.0,
        yield_xy: 40.0,
        elongation_xy: 0.15,
        elongation_z: 0.05,
        glass_transition: 45.0,
        hdt: 140.0,
        softening: 170.0,
        thermal_conductivity: 0.24,
        specific_heat: 1700.0,
        cte: 100e-6,
        fatigue: SnCurve { sf: 52.0, b: -0.07 },
        creep: CreepLaw { a: 0.15, n: 0.25, sigma_n: 15.0, rupture_k: 0.07 },
        friction: 0.30,
        strain_single: 0.05,
        strain_repeated: 0.03,
        sources: SRC_STD,
    },
    PrintedMaterial {
        name: "Nylon PA6",
        aliases: &["pa6", "pa", "nylon6", "pa66", "nylon66"],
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
        fatigue: SnCurve { sf: 64.0, b: -0.07 },
        creep: CreepLaw { a: 0.18, n: 0.25, sigma_n: 18.0, rupture_k: 0.07 },
        friction: 0.30,
        strain_single: 0.05,
        strain_repeated: 0.03,
        sources: SRC_STD,
    },
    PrintedMaterial {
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
        fatigue: SnCurve { sf: 66.0, b: -0.08 },
        creep: CreepLaw { a: 0.05, n: 0.25, sigma_n: 22.0, rupture_k: 0.07 },
        friction: 0.30,
        strain_single: 0.012,
        strain_repeated: 0.008,
        sources: SRC_STD,
    },
    PrintedMaterial {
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
        fatigue: SnCurve { sf: 60.0, b: -0.075 },
        creep: CreepLaw { a: 0.06, n: 0.25, sigma_n: 20.0, rupture_k: 0.07 },
        friction: 0.30,
        strain_single: 0.015,
        strain_repeated: 0.01,
        sources: SRC_STD,
    },
    PrintedMaterial {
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
        fatigue: SnCurve { sf: 92.0, b: -0.07 },
        creep: CreepLaw { a: 0.08, n: 0.25, sigma_n: 30.0, rupture_k: 0.06 },
        friction: 0.30,
        strain_single: 0.015,
        strain_repeated: 0.01,
        sources: SRC_STD,
    },
];

fn squash(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, ' ' | '-' | '_' | '+')).flat_map(char::to_lowercase).collect()
}

/// Find a material by name or alias (`"PETG"`, `"pa12"`, `"PLA-CF"`, `"nylon"`).
pub fn lookup(name: &str) -> Option<&'static PrintedMaterial> {
    let key = squash(name);
    // `pla+` squashes to `pla`, so check exact names before aliases.
    MATERIALS
        .iter()
        .find(|m| squash(m.name) == key)
        .or_else(|| MATERIALS.iter().find(|m| m.aliases.iter().any(|a| squash(a) == key)))
}

/// All table names, for "did you mean" messages.
pub fn names() -> Vec<&'static str> {
    MATERIALS.iter().map(|m| m.name).collect()
}

impl PrintedMaterial {
    /// Shear modulus in the layer plane (MPa), isotropic relation.
    pub fn g_xy(&self) -> f64 {
        self.e_xy / (2.0 * (1.0 + self.poisson))
    }
    /// Shear modulus across the layers (MPa). Assumption: isotropic relation on the across-layer
    /// modulus, since printed-part shear data is scarce.
    pub fn g_z(&self) -> f64 {
        self.e_z / (2.0 * (1.0 + self.poisson))
    }
    /// Interlayer shear strength S (MPa). Assumption: S = Z·X/√(2X² + Z²) (about Z/√2), the
    /// largest value for which Tsai-Hill strength falls steadily from along to across the
    /// layers; measured printed interlayer shear is 0.6–0.75 of Z [LIT].
    pub fn shear_strength_z(&self) -> f64 {
        let (x, z) = (self.tensile_xy, self.tensile_z);
        z * x / (2.0 * x * x + z * z).sqrt()
    }
    /// Shear strength for thread stripping and pull-out (MPa), from the weaker (across-layer)
    /// tensile strength by von Mises: τ = σ/√3. Conservative for any screw direction.
    pub fn shear_strength(&self) -> f64 {
        self.tensile_z / 3f64.sqrt()
    }
    /// Yield strain along the layers.
    pub fn yield_strain(&self) -> f64 {
        self.yield_xy / self.e_xy
    }
    /// Fatigue strength amplitude (MPa) at `cycles`, fully reversed, along the layers.
    pub fn fatigue_strength(&self, cycles: f64) -> f64 {
        self.fatigue.sf * (2.0 * cycles).dpowf(self.fatigue.b)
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
    pub material: &'m PrintedMaterial,
    pub up: Vec3,
    pub a: Vec3,
    pub b: Vec3,
}

/// 6×6 matrix in Voigt order [11, 22, 33, 23, 13, 12] with engineering shear strains.
pub type Mat6 = [[f64; 6]; 6];

impl<'m> PrintFrame<'m> {
    pub fn new(material: &'m PrintedMaterial, up: Vec3) -> PrintFrame<'m> {
        let up = up.try_normalized().unwrap_or(Vec3::Z);
        let a = up.any_perpendicular();
        let b = up.cross(a);
        PrintFrame { material, up, a, b }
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
        let inv = s2 * s2 / m.e_xy + c2 * c2 / m.e_z + (1.0 / m.g_z() - 2.0 * m.poisson / m.e_xy) * s2 * c2;
        1.0 / inv
    }

    /// Tensile strength for uniaxial stress along `dir` (MPa), Tsai-Hill:
    /// 1/σ² = s⁴/X² + c⁴/Z² + (1/S² − 1/X²) s²c², X along layers, Z across, S interlayer shear.
    pub fn strength_along(&self, dir: Vec3) -> f64 {
        let m = self.material;
        let c2 = self.cos2_up(dir);
        let s2 = 1.0 - c2;
        let (x, z, s) = (m.tensile_xy, m.tensile_z, m.shear_strength_z());
        let inv = s2 * s2 / (x * x) + c2 * c2 / (z * z) + (1.0 / (s * s) - 1.0 / (x * x)) * s2 * c2;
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
        s[0][2] = -nu / e1;
        s[2][0] = -nu / e1;
        s[1][2] = -nu / e1;
        s[2][1] = -nu / e1;
        s[3][3] = 1.0 / m.g_z();
        s[4][4] = 1.0 / m.g_z();
        s[5][5] = 2.0 * (1.0 + nu) / e1;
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
            assert!(m.fatigue.b < 0.0 && m.fatigue.sf > 0.0, "{}", m.name);
            assert!(m.hdt <= m.softening + 1e-9, "{}", m.name);
            // Fatigue strength at 10^6 cycles is a fraction of the tensile strength.
            let r = m.fatigue_strength(1e6) / m.tensile_xy;
            assert!((0.2..0.5).contains(&r), "{}: S(1e6)/UTS = {r}", m.name);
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
