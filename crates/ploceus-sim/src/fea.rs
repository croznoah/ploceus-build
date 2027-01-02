//! Linear static finite element analysis on quadratic (10-node) tetrahedra.
//!
//! # API
//!
//! ```text
//! let problem = FeaProblem {
//!     vertices, triangles,               // closed outward triangle surface (kernel tessellation), mm
//!     material: Elastic::isotropic(2300.0, 0.35, 1240.0),   // E MPa, Poisson, density kg/m^3
//!     supports: vec![Support::fixed("base", base_tris)],    // sets of input triangle indices
//!     loads: vec![Load::force("hook", hook_tris, [0.0, 0.0, -20.0]),   // N, spread over the faces
//!                 Load::pressure("tank", inside_tris, 0.2),            // MPa, pushes into the face
//!                 Load::point("tip", [x, y, z], [0.0, 0.0, -5.0]),    // N, over a small patch
//!                 Load::gravity([0.0, 0.0, -1.0])],                    // multiples of g
//!     options: FeaOptions::default(),    // 2 s budget, automatic size, adaptive refinement
//! };
//! let result: FeaResult = solve(&problem)?;   // or FeaError with a fix
//! result.summary()   // agent-readable lines: peaks with locations, reactions, notes
//! ```
//!
//! Units are mm, N, MPa throughout (displacements in mm, stresses in MPa).
//!
//! # Method
//!
//! The surface is meshed with [`crate::tetmesh`] at a size chosen from the volume (about
//! `initial_tets` elements), corner tetrahedra are lifted to 10-node quadratic elements
//! (straight sides), and the stiffness is assembled in parallel into a 3x3-block sparse
//! matrix. Supports are nodal projections (fixed = all directions, slide = the face normal,
//! or chosen directions), so CG solves the constrained system directly. Stresses are
//! recovered by volume-weighted nodal averaging; the difference between the recovered and raw
//! element stresses (Zienkiewicz-Zhu) estimates the error per element. The size field is
//! lowered where that error is high and the part is re-meshed and re-solved, until the peak
//! stress settles, or `max_refinements` are done.
//!
//! The answer is a function of the geometry, loads and options only, never of how busy the
//! machine is: every refinement decision is made from element counts and error estimates.
//! The wall-clock `budget` only decides whether there is an answer: a run that cannot finish
//! its schedule in time is refused ([`FeaError::OutOfTime`]), never cut short to a different
//! result (that once gave a safety factor of 9.6 or 33.5 for one design, by machine load). A peak that keeps rising under
//! refinement is reported as a likely sharp inside corner (singular stress), not as a number
//! to trust.
//!
//! Materials: isotropic, or transversely isotropic about any axis (printed parts: the layer
//! stacking direction is the axis; strength and stiffness across layers differ from along
//! them). For transversely isotropic materials the result also reports the largest tension
//! across layers.

use ploceus_geom::math::Math;
use crate::judge::{Feet, Found, Judge, Kind};
use crate::multigrid::{Element, Elements, System, upper_index, worth};
use crate::sparse::{self, BlockCsr, CgOptions};
use crate::tetmesh::{self, HashMap, MeshError, P3, SizeGrid, TetMesh, TetMeshOptions, add, cross, dist, dot3, norm, scale, sub, unit};
use std::time::{Duration, Instant};

/// Standard gravity, m/s^2.
pub const G0: f64 = 9.80665;

// ---------------------------------------------------------------------------------------
// Material

/// Linear elastic material. Moduli in MPa, density in kg/m^3.
#[derive(Clone, Debug, PartialEq)]
pub struct Elastic {
    pub kind: ElasticKind,
    pub density: f64,
    /// Printed with sparse infill: solid only near its faces ([`crate::infill`]).
    pub core: Option<crate::infill::Core>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ElasticKind {
    Isotropic { e: f64, nu: f64 },
    /// Transversely isotropic: isotropic in the plane normal to `axis` (the layer plane of a
    /// print when `axis` is the build direction).
    /// - `e_plane`, `nu_plane`: Young's modulus and Poisson's ratio within the plane;
    /// - `e_axis`: Young's modulus along the axis;
    /// - `nu_axis_plane`: in-plane contraction from stress along the axis
    ///   (strain_plane = -nu_axis_plane * stress_axis / e_axis);
    /// - `g_axis`: shear modulus in planes containing the axis.
    /// - `sheared`: of plywood, its own shear modulus within the plane, and one of the two ways
    ///   there its plies run.
    TransverselyIsotropic { e_plane: f64, nu_plane: f64, e_axis: f64, nu_axis_plane: f64, g_axis: f64, axis: P3, sheared: Option<(f64, P3)> },
}

impl Elastic {
    pub fn isotropic(e: f64, nu: f64, density: f64) -> Elastic {
        Elastic { kind: ElasticKind::Isotropic { e, nu }, density, core: None }
    }

    pub fn transversely_isotropic(e_plane: f64, nu_plane: f64, e_axis: f64, nu_axis_plane: f64, g_axis: f64, axis: P3, density: f64) -> Elastic {
        Elastic { kind: ElasticKind::TransverselyIsotropic { e_plane, nu_plane, e_axis, nu_axis_plane, g_axis, axis, sheared: None }, density, core: None }
    }

    /// The same, as stiff as `g` sheared within its plane between `way` and square to it.
    pub fn laid(mut self, g: f64, way: P3) -> Elastic {
        if let ElasticKind::TransverselyIsotropic { sheared, .. } = &mut self.kind {
            *sheared = Some((g, way));
        }
        self
    }

    pub fn printed(self, core: Option<crate::infill::Core>) -> Elastic {
        Elastic { core, ..self }
    }

    /// Check the constants describe a stable material; the error says which constant is off.
    pub fn validate(&self) -> Result<(), String> {
        match self.kind {
            ElasticKind::Isotropic { e, nu } => {
                if !(e > 0.0) {
                    return Err(format!("Young's modulus must be positive (got {e} MPa)"));
                }
                if !(nu > -1.0 && nu < 0.5) {
                    return Err(format!("Poisson's ratio must be between -1 and 0.5 (got {nu})"));
                }
            }
            ElasticKind::TransverselyIsotropic { e_plane, nu_plane, e_axis, nu_axis_plane, g_axis, axis, sheared } => {
                if sheared.is_some_and(|s| !(s.0 > 0.0) || norm(cross(axis, s.1)) == 0.0) {
                    return Err("a sheet's shear modulus must be positive, and its plies run in its plane".into());
                }
                if !(e_plane > 0.0 && e_axis > 0.0 && g_axis > 0.0) {
                    return Err("moduli must be positive".into());
                }
                if !(nu_plane.abs() < 1.0) {
                    return Err(format!("in-plane Poisson's ratio must be between -1 and 1 (got {nu_plane})"));
                }
                if norm(axis) == 0.0 {
                    return Err("material axis is zero".into());
                }
                let nu_pa = nu_axis_plane * e_plane / e_axis;
                // positive definiteness of the compliance
                if !(1.0 - nu_plane * nu_plane - 2.0 * nu_axis_plane * nu_pa - 2.0 * nu_plane * nu_axis_plane * nu_pa > 0.0) || !(nu_axis_plane * nu_pa < 1.0) {
                    return Err("Poisson's ratios give an unstable material (compliance not positive definite)".into());
                }
            }
        }
        if !(self.density >= 0.0) {
            return Err("density must not be negative".into());
        }
        Ok(())
    }

    /// 6x6 stiffness (Voigt order xx, yy, zz, yz, xz, xy; engineering shear strains).
    pub fn stiffness(&self) -> [[f64; 6]; 6] {
        match self.kind {
            ElasticKind::Isotropic { e, nu } => {
                let l = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
                let m = e / (2.0 * (1.0 + nu));
                let mut d = [[0.0; 6]; 6];
                for i in 0..3 {
                    for j in 0..3 {
                        d[i][j] = l;
                    }
                    d[i][i] = l + 2.0 * m;
                    d[i + 3][i + 3] = m;
                }
                d
            }
            ElasticKind::TransverselyIsotropic { e_plane, nu_plane, e_axis, nu_axis_plane, g_axis, axis, sheared } => {
                // compliance in the local frame (3 = axis)
                let mut s = [[0.0; 6]; 6];
                s[0][0] = 1.0 / e_plane;
                s[1][1] = 1.0 / e_plane;
                s[2][2] = 1.0 / e_axis;
                s[0][1] = -nu_plane / e_plane;
                s[1][0] = s[0][1];
                s[0][2] = -nu_axis_plane / e_axis;
                s[2][0] = s[0][2];
                s[1][2] = s[0][2];
                s[2][1] = s[0][2];
                s[3][3] = 1.0 / g_axis;
                s[4][4] = 1.0 / g_axis;
                s[5][5] = sheared.map_or(2.0 * (1.0 + nu_plane) / e_plane, |x| 1.0 / x.0);
                let dl = invert6(&s).expect("material compliance not invertible");
                rotate_stiffness(&dl, axis, sheared.map(|x| x.1))
            }
        }
    }

    /// Its Young's modulus along `way`, MPa; of a print, of the two the nearer.
    pub fn stiff_along(&self, way: P3) -> f64 {
        match self.kind {
            ElasticKind::Isotropic { e, .. } => e,
            ElasticKind::TransverselyIsotropic { e_plane, e_axis, axis, .. } => if dot3(unit(axis), way).abs() > 0.7 { e_axis } else { e_plane },
        }
    }

    /// Its Poisson's ratio: how much narrower it gets, of how much longer it is pulled that way.
    pub fn gets_narrower(&self, way: P3) -> f64 {
        match self.kind {
            ElasticKind::Isotropic { nu, .. } => nu,
            ElasticKind::TransverselyIsotropic { nu_plane, nu_axis_plane, axis, .. } => if dot3(unit(axis), way).abs() > 0.7 { nu_axis_plane } else { nu_plane },
        }
    }

    /// The layer axis for transversely isotropic materials.
    pub fn axis(&self) -> Option<P3> {
        match self.kind {
            ElasticKind::TransverselyIsotropic { axis, .. } => Some(unit(axis)),
            _ => None,
        }
    }
}

const VOIGT: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (1, 2), (0, 2), (0, 1)];

fn voigt_index(i: usize, j: usize) -> usize {
    match (i.min(j), i.max(j)) {
        (0, 0) => 0,
        (1, 1) => 1,
        (2, 2) => 2,
        (1, 2) => 3,
        (0, 2) => 4,
        _ => 5,
    }
}

/// Full 4th-order tensor from Voigt stiffness (engineering shear strain convention).
pub(crate) fn tensor_of(d: &[[f64; 6]; 6]) -> [[[[f64; 3]; 3]; 3]; 3] {
    let mut c = [[[[0.0; 3]; 3]; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            for k in 0..3 {
                for l in 0..3 {
                    c[i][j][k][l] = d[voigt_index(i, j)][voigt_index(k, l)];
                }
            }
        }
    }
    c
}

/// Rotate a stiffness given in a frame whose third axis is `axis`, and whose first is `way` where
/// that matters, into world axes.
fn rotate_stiffness(dl: &[[f64; 6]; 6], axis: P3, way: Option<P3>) -> [[f64; 6]; 6] {
    let e3 = unit(axis);
    let helper = if e3[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    // (Of `way`, the part in the plane.)
    let e1 = way.map_or_else(|| unit(cross(helper, e3)), |w| unit(cross(cross(e3, w), e3)));
    let e2 = cross(e3, e1);
    let q = [e1, e2, e3]; // q[a][i] = component i of local axis a
    let c = tensor_of(dl);
    // C'_ijkl = q_ai q_bj q_ck q_dl C_abcd, done one index at a time
    let mut t1 = [[[[0.0; 3]; 3]; 3]; 3];
    for i in 0..3 { for b in 0..3 { for cc in 0..3 { for d in 0..3 {
        t1[i][b][cc][d] = (0..3).map(|a| q[a][i] * c[a][b][cc][d]).sum();
    }}}}
    let mut t2 = [[[[0.0; 3]; 3]; 3]; 3];
    for i in 0..3 { for j in 0..3 { for cc in 0..3 { for d in 0..3 {
        t2[i][j][cc][d] = (0..3).map(|b| q[b][j] * t1[i][b][cc][d]).sum();
    }}}}
    let mut t3 = [[[[0.0; 3]; 3]; 3]; 3];
    for i in 0..3 { for j in 0..3 { for k in 0..3 { for d in 0..3 {
        t3[i][j][k][d] = (0..3).map(|cc| q[cc][k] * t2[i][j][cc][d]).sum();
    }}}}
    let mut out = [[0.0; 6]; 6];
    for (ii, &(i, j)) in VOIGT.iter().enumerate() {
        for (kk, &(k, l)) in VOIGT.iter().enumerate() {
            out[ii][kk] = (0..3).map(|d| q[d][l] * t3[i][j][k][d]).sum();
        }
    }
    out
}

fn invert6(m: &[[f64; 6]; 6]) -> Option<[[f64; 6]; 6]> {
    let mut a = *m;
    let mut inv = [[0.0; 6]; 6];
    for i in 0..6 {
        inv[i][i] = 1.0;
    }
    for col in 0..6 {
        let piv = (col..6).max_by(|&x, &y| a[x][col].abs().partial_cmp(&a[y][col].abs()).unwrap())?;
        if a[piv][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, piv);
        inv.swap(col, piv);
        let p = a[col][col];
        for j in 0..6 {
            a[col][j] /= p;
            inv[col][j] /= p;
        }
        for r in 0..6 {
            if r != col {
                let f = a[r][col];
                if f != 0.0 {
                    for j in 0..6 {
                        a[r][j] -= f * a[col][j];
                        inv[r][j] -= f * inv[col][j];
                    }
                }
            }
        }
    }
    Some(inv)
}

// ---------------------------------------------------------------------------------------
// Problem description

/// How a support holds its faces.
#[derive(Clone, Debug, PartialEq)]
pub enum SupportKind {
    /// No movement at all (glued, clamped, bolted flat).
    Fixed,
    /// Held against the face normal, free to slide along the face (a symmetry plane, a part
    /// resting on a smooth surface that it presses into).
    Slide,
    /// Held along the given world directions only.
    Directions(Vec<P3>),
    /// Lies against something firm and smooth (a bracket on its wall): that pushes back
    /// where the part presses on it, and lets go where the part would pull away. When
    /// nothing else holds the part it stands there, and the face also grips it sideways: the
    /// loads have to press it on (the caller sees to that).
    Pushes,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Support {
    pub name: String,
    /// Indices into `FeaProblem::triangles`.
    pub triangles: Vec<u32>,
    pub kind: SupportKind,
}

impl Support {
    pub fn fixed(name: &str, triangles: Vec<u32>) -> Support {
        Support { name: name.into(), triangles, kind: SupportKind::Fixed }
    }
    pub fn slide(name: &str, triangles: Vec<u32>) -> Support {
        Support { name: name.into(), triangles, kind: SupportKind::Slide }
    }
    pub fn pushes(name: &str, triangles: Vec<u32>) -> Support {
        Support { name: name.into(), triangles, kind: SupportKind::Pushes }
    }
    pub fn directions(name: &str, triangles: Vec<u32>, dirs: Vec<P3>) -> Support {
        Support { name: name.into(), triangles, kind: SupportKind::Directions(dirs) }
    }
}

/// Whether a force meets some of the faces it is spread over head on and leaves others behind it, as
/// a pin in a hole does (each face: its area, and how squarely the force pushes into it, from 1 to
/// -1). So too where only the pushed half of the hole is named: it goes all the way from head on
/// to edge on.
pub fn both_ways(faces: impl Iterator<Item = (f64, f64)>) -> bool {
    let (mut all, mut into, mut behind) = (0.0, 0.0, 0.0);
    let mut round = [0.0; 3];
    for (a, k) in faces {
        round[if k > 0.85 { 0 } else if k > 0.35 { 1 } else { 2 }] += a;
        all += a;
        into += a * k.max(0.0);
        behind += a * (-k).max(0.0);
    }
    into > 0.1 * all && (behind > 0.2 * into || round.iter().all(|a| *a > 0.15 * all))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    /// Total force (N) spread evenly over the faces (as a uniform traction). Across faces that look
    /// both ways along it (a bore, a pin's side), only on those it pushes against, by how squarely
    /// it meets them: what sits in a hole cannot pull on its far side.
    Force { name: String, triangles: Vec<u32>, force: P3 },
    /// Pressure (MPa) pushing into the faces (along minus the outward normal).
    Pressure { name: String, triangles: Vec<u32>, pressure: f64 },
    /// Force (N) at a point on the surface, spread over the surface within `radius` mm
    /// (default: about one element), so it does not make a singular spike. `over`: where the point is in
    /// the air, as the middle of a fork's end is, the triangles of what it pushes on (indices into
    /// `FeaProblem::triangles`): round the hole it is in, or on all of them where they are several pieces.
    Point { name: String, point: P3, force: P3, radius: Option<f64>, over: Vec<u32> },
    /// A twist (N mm, right hand about its direction) over the faces, with no push on the whole:
    /// each bit is pushed sideways to its arm from the faces' middle and as hard as that is long,
    /// as a stiff thing glued there would.
    Torque { name: String, triangles: Vec<u32>, torque: P3 },
    /// Self weight: acceleration in multiples of standard gravity (e.g. [0, 0, -1]).
    Gravity { g: P3 },
    /// The part is warmer or cooler than when it was made and held.
    Warmth(Warmth),
    /// It is moved about, and its own mass pushes back.
    Pull(Pull),
}

/// What pulls on each bit of a part's mass, and on the weights it carries: gravity that is not the
/// same all over, as when the part swings.
#[derive(Clone)]
pub struct Pull {
    /// mm/s2.
    pub at: std::sync::Arc<dyn Fn(P3) -> P3 + Send + Sync>,
    pub carried: Vec<crate::modal::Carried>,
}

impl std::fmt::Debug for Pull {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pull {{ carried: {:?} }}", self.carried)
    }
}

impl PartialEq for Pull {
    fn eq(&self, o: &Pull) -> bool {
        self.carried == o.carried && std::sync::Arc::ptr_eq(&self.at, &o.at)
    }
}

/// How warm a part is, and what that does to it: it grows, and gets softer.
#[derive(Clone)]
pub struct Warmth {
    /// The temperature at a point, degrees C.
    pub at: std::sync::Arc<dyn Fn(P3) -> f64 + Send + Sync>,
    /// The temperature it fits its supports at, unstrained.
    pub from: f64,
    /// How much it grows, 1/K.
    pub growth: f64,
    /// How stiff it is at a temperature, of what its [`Elastic`] says.
    pub stiff: std::sync::Arc<dyn Fn(f64) -> f64 + Send + Sync>,
}

impl std::fmt::Debug for Warmth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Warmth {{ from: {}, growth: {} }}", self.from, self.growth)
    }
}

impl PartialEq for Warmth {
    fn eq(&self, o: &Warmth) -> bool {
        self.from == o.from && self.growth == o.growth && std::sync::Arc::ptr_eq(&self.at, &o.at) && std::sync::Arc::ptr_eq(&self.stiff, &o.stiff)
    }
}

impl Load {
    pub fn force(name: &str, triangles: Vec<u32>, force: P3) -> Load {
        Load::Force { name: name.into(), triangles, force }
    }
    pub fn pressure(name: &str, triangles: Vec<u32>, pressure: f64) -> Load {
        Load::Pressure { name: name.into(), triangles, pressure }
    }
    pub fn point(name: &str, point: P3, force: P3) -> Load {
        Load::Point { name: name.into(), point, force, radius: None, over: Vec::new() }
    }
    pub fn gravity(g: P3) -> Load {
        Load::Gravity { g }
    }
    /// The name the digest uses for this load.
    pub fn name(&self) -> &str {
        match self {
            Load::Force { name, .. } | Load::Pressure { name, .. } | Load::Point { name, .. } | Load::Torque { name, .. } => name,
            Load::Gravity { .. } => "gravity",
            Load::Warmth(_) => "warmth",
            Load::Pull(_) => "swinging",
        }
    }
}

#[derive(Clone, Debug)]
pub struct FeaOptions {
    /// Wall-clock budget for meshing, solving and refinement together. It decides only whether
    /// the run answers: past it by half again, at least 1 s (the first mesh may take 2 s), the run is
    /// refused with [`FeaError::OutOfTime`]. It never changes the answer.
    pub budget: Duration,
    /// Element size in mm. None = chosen from the volume to give about `initial_tets`.
    pub size: Option<f64>,
    pub initial_tets: usize,
    /// Re-mesh where the estimated error is high until the peak settles (or `max_refinements`
    /// stops it).
    pub adaptive: bool,
    pub max_refinements: usize,
    /// Stop refining when the peak von Mises stress changes less than this (relative).
    pub peak_tolerance: f64,
    /// Worker threads (0 = all cores).
    pub threads: usize,
    /// Relative residual for the linear solver.
    pub solver_tolerance: f64,
    /// Refuse above this many tetrahedra.
    pub max_tets: usize,
    /// Refuse a first mesh above this many tetrahedra (what can be meshed and solved inside
    /// the budget), before spending any of it: the caller can then try a coarser surface.
    pub first_max_tets: Option<usize>,
    /// The most an element may be across, in thicknesses of the wall it is in ([`TetMeshOptions::walls`]).
    pub walls: f64,
    /// How much larger elements may be for each mm further from small ones ([`TetMeshOptions::grade`]).
    pub grade: f64,
    /// What it only stands on holds it sideways all the same (as for how it rings).
    pub grips: bool,
    /// The exact surface the input triangles approximate: boundary nodes (corners and
    /// mid-sides) are moved onto it, so quadratic elements there are curved and follow it
    /// (a round faceted coarsely is still round). None: straight-sided elements on the
    /// triangles.
    pub surface: Option<SurfaceRef>,
    /// The part is this thick all over: meshed one element through ([`crate::layer`]).
    pub layer: Option<crate::layer::Layer>,
    /// How the material takes stress each way, when that is to be read too.
    pub parts: Option<PartsRef>,
    /// How much of its best a material that is weaker some ways holds where it is stressed so (1: all of it),
    /// when the place nearest what it holds is to be found too: that need not be where the stress is highest.
    pub weak: Option<WeakRef>,
    /// What the material takes, of von Mises stress, of a pull across its layers, and each way of
    /// `parts`: a figure far from what it takes need not settle as closely as the one that decides.
    pub takes: Option<[f64; 5]>,
    /// How deep the material that breaks at once is, in mm: what a part is judged by is what such a depth
    /// carries, at a round as at a sharp edge ([`crate::judge`]). None: its highest spot, sharp edges apart.
    pub carries: Option<f64>,
    /// The same of the bond between printed layers.
    pub carries_across: Option<f64>,
    /// The same of what breaks after many loads, when that is to be read too.
    pub lasts: Option<f64>,
    /// As small as another solve of the same part ended with ([`FeaResult::sizes`]), for the same mesh.
    pub sizes: Option<std::sync::Arc<SizeGrid>>,
    /// Which area each triangle is of, where that is not to be read off the supports and loads: see [`outlines`].
    pub areas: Option<std::sync::Arc<Vec<u32>>>,
}

/// The exact surface behind an input triangulation (the kernel's B-rep faces).
pub trait SurfaceSnap: Send + Sync {
    /// The face input triangle `tri` lies on.
    fn face_of(&self, tri: u32) -> u32;
    /// The point of face `face`'s surface nearest `p`, if found.
    fn project(&self, face: u32, p: P3) -> Option<P3>;
    /// Square to face `face` at the point of it nearest `p`, out of it or into it: which is not said.
    fn square(&self, _face: u32, _p: P3) -> Option<P3> {
        None
    }
    /// Whether two faces run into each other smoothly at `p`, as a round does into its walls.
    fn smooth(&self, _a: u32, _b: u32, _p: P3) -> bool {
        false
    }
}

/// A shared [`SurfaceSnap`].
#[derive(Clone)]
pub struct SurfaceRef(pub std::sync::Arc<dyn SurfaceSnap>);

impl std::fmt::Debug for SurfaceRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SurfaceRef")
    }
}

impl Default for FeaOptions {
    fn default() -> Self {
        FeaOptions {
            budget: Duration::from_secs(86_400),
            size: None,
            initial_tets: 6000,
            adaptive: true,
            max_refinements: 10,
            peak_tolerance: 0.05,
            threads: 0,
            // (A hundredth of this moves no figure of a report; the mesh is good to a few parts in a hundred.)
            solver_tolerance: 1e-6,
            max_tets: MOST_TETS,
            first_max_tets: None,
            walls: 1.0,
            grade: 0.3,
            parts: None,
            weak: None,
            takes: None,
            carries: None,
            carries_across: None,
            lasts: None,
            sizes: None,
            areas: None,
            grips: false,
            surface: None,
            layer: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FeaProblem {
    pub vertices: Vec<P3>,
    pub triangles: Vec<[u32; 3]>,
    pub material: Elastic,
    pub supports: Vec<Support>,
    pub loads: Vec<Load>,
    pub options: FeaOptions,
}

/// Why a problem could not be solved, each with what to change.
#[derive(Clone, Debug, PartialEq)]
pub enum FeaError {
    Mesh(MeshError),
    Material(String),
    NoSupports,
    NoLoads,
    /// A support or load names no faces (empty set, or indices out of range).
    EmptySet { name: String },
    /// The supports leave rigid motions free; each entry describes one ("slide along x").
    NotHeld { free: Vec<String> },
    /// The run did not finish its schedule within its wall-clock budget (`stage`: what it was
    /// doing; `used`: how much of the processor it got, which says whether the machine was busy
    /// or the run too large for the budget). There is no answer rather than an answer that
    /// depends on machine load.
    OutOfTime { stage: String, budget: Duration, used: Option<crate::budget::CpuUse> },
    /// The solver stopped before the forces balanced (how far off, of what is applied).
    Unbalanced { residual: f64 },
    /// Of several parts solved together, the one it went wrong with (its place among them).
    Of { body: usize, error: Box<FeaError> },
}

impl std::fmt::Display for FeaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FeaError::Mesh(e) => write!(f, "meshing failed: {e}"),
            FeaError::Material(m) => write!(f, "material: {m}"),
            FeaError::Of { error, .. } => write!(f, "{error}"),
            FeaError::NoSupports => write!(f, "nothing holds the part: add a support (fixed or slide) on the faces it is held by"),
            FeaError::Unbalanced { residual } => write!(f, "the solver stopped with the forces out of balance by {residual:.1e} of the loads, so there is no answer: check the loads and how it is held"),
            FeaError::NoLoads => write!(f, "no loads: add a force, pressure, point load or gravity"),
            FeaError::EmptySet { name } => write!(f, "'{name}' names no faces of the part"),
            FeaError::NotHeld { free } => write!(f, "the supports leave the part free to move ({}); add a support that stops it", free.join(", ")),
            FeaError::OutOfTime { stage, budget, used } => {
                write!(f, "did not finish within its budget ({}, stopped {stage}", if *budget < Duration::from_secs(1) { format!("{} ms", budget.as_millis()) } else { format!("{:.1} s", budget.as_secs_f64()) })?;
                // Busy only when it was measured.
                match used.as_ref().map(|u| (u.busy(), u.text())) {
                    Some((Some(true), t)) => write!(f, "; it had {t}: the machine was busy, so it may finish on a quieter build)"),
                    Some((Some(false), t)) => write!(f, "; it had {t}, all it can use: the run is too large for this budget)"),
                    _ => write!(f, ")"),
                }?;
                write!(f, "; a run that cannot finish gives no figure rather than a different one")
            }
        }
    }
}

impl From<MeshError> for FeaError {
    fn from(e: MeshError) -> Self {
        FeaError::Mesh(e)
    }
}

// ---------------------------------------------------------------------------------------
// Quadratic mesh

/// Local edge (corner pair) of each mid-side node 4..9.
pub const TET10_EDGES: [(usize, usize); 6] = [(0, 1), (1, 2), (0, 2), (0, 3), (1, 3), (2, 3)];

/// A quadratic boundary face: corners 0..3 then mid-sides (0,1), (1,2), (2,0).
#[derive(Clone, Copy, Debug)]
pub struct Face6 {
    pub v: [u32; 6],
    pub source_tri: u32,
}

/// 10-node tetrahedral mesh with straight sides.
#[derive(Clone, Debug)]
pub struct QuadMesh {
    pub nodes: Vec<P3>,
    pub tets: Vec<[u32; 10]>,
    pub boundary: Vec<Face6>,
    /// Number of corner nodes (they come first).
    pub corners: usize,
    /// Elements whose nodes were moved onto the exact surface (isoparametric, curved); empty
    /// when none were.
    pub curved: Vec<bool>,
    /// Which of it is wall and which infill, for a part not solid inside.
    pub printed: Option<crate::infill::Printed>,
    /// How stiff each element is, of its material (empty: all as it says).
    pub scale: Vec<f64>,
    /// Each node's free growth from its warmth, a strain (empty: none).
    pub grown: Vec<f64>,
    /// Of one layer of elements ([`crate::layer`]): which way is through it, at each node.
    pub through: Vec<P3>,
}

impl QuadMesh {
    /// What it takes of memory, near enough.
    pub fn bytes(&self) -> usize {
        24 * self.nodes.len() + 42 * self.tets.len() + 32 * self.boundary.len()
    }

    /// mm3.
    pub fn volume(&self) -> f64 {
        (0..self.tets.len()).map(|e| self.shares(e).1).sum()
    }

    pub(crate) fn scale_of(&self, e: usize) -> f64 {
        self.scale.get(e).copied().unwrap_or(1.0)
    }

    /// How stiff an element with the corners `at` is for its size: 0.2 with equal sides, more the flatter
    /// it is.
    fn stiff(at: &[P3; 4]) -> f64 {
        let (g, vol) = bary_gradients(at);
        let long = TET10_EDGES.iter().map(|&(a, b)| dist(at[a], at[b])).fold(0.0, f64::max);
        vol * g.iter().map(|&g| dot3(g, g)).fold(0.0, f64::max) / long
    }

    /// The same of a curved one with the nodes `x`: its corners alone may lie in one plane, or past it.
    fn stiff_round(x: &[P3; 10]) -> f64 {
        let long = TET10_EDGES.iter().map(|&(a, b)| dist(x[a], x[b])).fold(0.0, f64::max);
        // (By each corner, that corner's own shape goes as its height does, times this.)
        let by = 4.0 * GAUSS4[0][0] - 1.0;
        (0..4).map(|i| { let (g, det) = iso_gradients(x, GAUSS4[i]); det / 6.0 * dot3(g[i], g[i]) / (by * by) }).fold(0.0, f64::max) / long
    }

    /// How much softer an element is made for being next to flat ([`QuadMesh::tame`]): 1, not at all.
    pub(crate) fn tamed(&self, e: usize) -> f64 {
        let stiff = match self.round(e) {
            Some(x) => Self::stiff_round(&x),
            None => Self::stiff(&self.corner_points(e)),
        };
        (FLAT / stiff).min(1.0)
    }

    /// Elements so flat that there is next to nothing of them are made no stiffer than [`FLAT`]: as they
    /// are, a few of them keep the solver from getting anywhere. (Of the part that is nothing. What such
    /// an element passes on straight through it still gives hundreds of times less than what is beside it.)
    pub(crate) fn tame(&mut self) {
        let by = crate::pool::runs(self.tets.len(), 2048, |e| self.tamed(e));
        if by.iter().any(|&b| b < 1.0) {
            if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                let mut only = vec![true; self.nodes.len()];
                self.tets.iter().zip(&by).filter(|x| *x.1 >= 1.0).for_each(|(t, _)| t.iter().for_each(|&v| only[v as usize] = false));
                eprintln!("  next to flat: {} of {} elements, the softest {:.1e}; {} nodes on nothing else", by.iter().filter(|b| **b < 1.0).count(), by.len(), by.iter().copied().fold(1.0, f64::min), only.iter().filter(|o| **o).count());
            }
            self.scale = by;
        }
    }

    /// Lift a linear mesh to quadratic and order nodes along a space-filling curve.
    pub fn from_linear(m: &TetMesh) -> QuadMesh {
        let mut nodes = m.points.clone();
        let corners = nodes.len();
        let mut emap: HashMap<(u32, u32), u32> = HashMap::with_capacity_and_hasher(m.tets.len() * 2, Default::default());
        let mut midnode = |a: u32, b: u32, nodes: &mut Vec<P3>| -> u32 {
            let k = (a.min(b), a.max(b));
            *emap.entry(k).or_insert_with(|| {
                nodes.push(tetmesh::mid(nodes[a as usize], nodes[b as usize]));
                (nodes.len() - 1) as u32
            })
        };
        let mut tets = Vec::with_capacity(m.tets.len());
        for t in &m.tets {
            let mut q = [0u32; 10];
            q[..4].copy_from_slice(t);
            for (k, &(a, b)) in TET10_EDGES.iter().enumerate() {
                q[4 + k] = midnode(t[a], t[b], &mut nodes);
            }
            tets.push(q);
        }
        let boundary = m
            .boundary
            .iter()
            .map(|f| {
                let [a, b, c] = f.v;
                Face6 { v: [a, b, c, midnode(a, b, &mut nodes), midnode(b, c, &mut nodes), midnode(c, a, &mut nodes)], source_tri: f.source_tri }
            })
            .collect();
        let mut qm = QuadMesh { nodes, tets, boundary, corners, curved: Vec::new(), printed: None, scale: Vec::new(), grown: Vec::new(), through: Vec::new() };
        if !m.through.is_empty() {
            qm.through = vec![[0.0; 3]; qm.nodes.len()];
            qm.through[..corners].copy_from_slice(&m.through);
            for t in &qm.tets {
                for (k, &(a, b)) in TET10_EDGES.iter().enumerate() {
                    qm.through[t[4 + k] as usize] = unit(add(m.through[t[a] as usize], m.through[t[b] as usize]));
                }
            }
        }
        qm.reorder();
        qm
    }

    /// Renumber nodes in Morton order for cache locality (corners stay first).
    fn reorder(&mut self) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &self.nodes {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let s = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]).max(1e-12);
        let spread = |mut x: u64| {
            x &= 0x1fffff;
            x = (x | x << 32) & 0x1f00000000ffff;
            x = (x | x << 16) & 0x1f0000ff0000ff;
            x = (x | x << 8) & 0x100f00f00f00f00f;
            x = (x | x << 4) & 0x10c30c30c30c30c3;
            x = (x | x << 2) & 0x1249249249249249;
            x
        };
        let code = |p: P3| {
            let q = |k: usize| (((p[k] - lo[k]) / s).clamp(0.0, 1.0) * 2097151.0) as u64;
            spread(q(0)) | spread(q(1)) << 1 | spread(q(2)) << 2
        };
        let mut order: Vec<u32> = (0..self.nodes.len() as u32).collect();
        order.sort_by_cached_key(|&i| code(self.nodes[i as usize]));
        let mut newid = vec![0u32; self.nodes.len()];
        for (n, &o) in order.iter().enumerate() {
            newid[o as usize] = n as u32;
        }
        self.nodes = order.iter().map(|&o| self.nodes[o as usize]).collect();
        if !self.through.is_empty() {
            self.through = order.iter().map(|&o| self.through[o as usize]).collect();
        }
        for t in &mut self.tets {
            for v in t.iter_mut() {
                *v = newid[*v as usize];
            }
        }
        for f in &mut self.boundary {
            for v in f.v.iter_mut() {
                *v = newid[*v as usize];
            }
        }
        // sort elements by their first node too
        self.tets.sort_by_key(|t| t[0]);
        self.corners = usize::MAX; // corners no longer contiguous after reordering
    }

    /// The nodes of element `t` where it is curved.
    pub fn round(&self, t: usize) -> Option<[P3; 10]> {
        (self.curved.get(t) == Some(&true)).then(|| self.tets[t].map(|v| self.nodes[v as usize]))
    }
    /// How much of element `t`'s volume (mm3) goes with each of its nodes, and all of it.
    pub fn shares(&self, t: usize) -> ([f64; 10], f64) {
        match self.round(t) {
            Some(x) => {
                let mut by = [0.0; 10];
                for (l, w) in GAUSS11 {
                    let v = w * iso_gradients(&x, l).1 / 6.0;
                    by.iter_mut().zip(shape_values(l)).for_each(|(b, n)| *b += v * n);
                }
                (by, by.iter().sum())
            }
            None => {
                let p = self.corner_points(t);
                let v = tetmesh::tet_volume(p[0], p[1], p[2], p[3]);
                (std::array::from_fn(|a| if a < 4 { -v / 20.0 } else { v / 5.0 }), v)
            }
        }
    }
    pub fn corner_points(&self, t: usize) -> [P3; 4] {
        let q = &self.tets[t];
        [self.nodes[q[0] as usize], self.nodes[q[1] as usize], self.nodes[q[2] as usize], self.nodes[q[3] as usize]]
    }
}

// ---------------------------------------------------------------------------------------
// Element routines

/// Gradients of the barycentric coordinates and the volume of a linear tet.
pub fn bary_gradients(p: &[P3; 4]) -> ([P3; 4], f64) {
    let a = sub(p[1], p[0]);
    let b = sub(p[2], p[0]);
    let c = sub(p[3], p[0]);
    let det = dot3(a, cross(b, c));
    let inv = 1.0 / det;
    let g1 = scale(cross(b, c), inv);
    let g2 = scale(cross(c, a), inv);
    let g3 = scale(cross(a, b), inv);
    let g0 = scale(add(add(g1, g2), g3), -1.0);
    ([g0, g1, g2, g3], det / 6.0)
}

/// Gradients of the 10 quadratic shape functions at barycentric point `l`.
#[inline]
pub fn shape_gradients(gl: &[P3; 4], l: [f64; 4]) -> [P3; 10] {
    let mut g = [[0.0; 3]; 10];
    for i in 0..4 {
        g[i] = scale(gl[i], 4.0 * l[i] - 1.0);
    }
    for (k, &(i, j)) in TET10_EDGES.iter().enumerate() {
        g[4 + k] = scale(add(scale(gl[j], l[i]), scale(gl[i], l[j])), 4.0);
    }
    g
}

/// Values of the 10 quadratic shape functions at barycentric point `l`.
#[inline]
pub fn shape_values(l: [f64; 4]) -> [f64; 10] {
    let mut n = [0.0; 10];
    for i in 0..4 {
        n[i] = l[i] * (2.0 * l[i] - 1.0);
    }
    for (k, &(i, j)) in TET10_EDGES.iter().enumerate() {
        n[4 + k] = 4.0 * l[i] * l[j];
    }
    n
}

/// 4-point degree-2 rule (exact for the stiffness of straight-sided quadratic tets).
pub const GAUSS4: [[f64; 4]; 4] = {
    let a = 0.585_410_196_624_968_5;
    let b = 0.138_196_601_125_010_5;
    [[a, b, b, b], [b, a, b, b], [b, b, a, b], [b, b, b, a]]
};

/// 11-point degree-4 rule (Keast), weights sum to 1.
pub const GAUSS11: [([f64; 4], f64); 11] = {
    let w0 = -0.013_155_555_555_555_6 * 6.0;
    let w1 = 0.007_622_222_222_222_22 * 6.0;
    let w2 = 0.024_888_888_888_888_9 * 6.0;
    let a1 = 0.071_428_571_428_571_4;
    let b1 = 0.785_714_285_714_285_7;
    let a2 = 0.399_403_576_166_799_2;
    let b2 = 0.100_596_423_833_200_8;
    [
        ([0.25, 0.25, 0.25, 0.25], w0),
        ([b1, a1, a1, a1], w1),
        ([a1, b1, a1, a1], w1),
        ([a1, a1, b1, a1], w1),
        ([a1, a1, a1, b1], w1),
        ([a2, a2, b2, b2], w2),
        ([a2, b2, a2, b2], w2),
        ([a2, b2, b2, a2], w2),
        ([b2, a2, a2, b2], w2),
        ([b2, a2, b2, a2], w2),
        ([b2, b2, a2, a2], w2),
    ]
};

/// Gradients of the 10 quadratic shape functions at barycentric point `l` of the element
/// with nodes `x` (curved: isoparametric), and the Jacobian determinant there (six times the
/// volume a straight element has).
pub fn iso_gradients(x: &[P3; 10], l: [f64; 4]) -> ([P3; 10], f64) {
    // dN/dl_i for each shape function (only two entries are non-zero for a mid-side one)
    let mut dl = [[0.0; 4]; 10];
    for i in 0..4 {
        dl[i][i] = 4.0 * l[i] - 1.0;
    }
    for (k, &(i, j)) in TET10_EDGES.iter().enumerate() {
        dl[4 + k][i] = 4.0 * l[j];
        dl[4 + k][j] = 4.0 * l[i];
    }
    // parametric derivatives: xi_k = l_k (k = 1..3), l_0 = 1 - xi_1 - xi_2 - xi_3
    let dxi: [[f64; 3]; 10] = std::array::from_fn(|a| [dl[a][1] - dl[a][0], dl[a][2] - dl[a][0], dl[a][3] - dl[a][0]]);
    let mut j = [[0.0; 3]; 3]; // j[r][k] = d x_r / d xi_k
    for a in 0..10 {
        for r in 0..3 {
            for k in 0..3 {
                j[r][k] += x[a][r] * dxi[a][k];
            }
        }
    }
    let det = j[0][0] * (j[1][1] * j[2][2] - j[1][2] * j[2][1]) - j[0][1] * (j[1][0] * j[2][2] - j[1][2] * j[2][0]) + j[0][2] * (j[1][0] * j[2][1] - j[1][1] * j[2][0]);
    let inv = 1.0 / det;
    // (J^-1)^T rows: grad = J^-T dxi
    let ji = [
        [(j[1][1] * j[2][2] - j[1][2] * j[2][1]) * inv, (j[0][2] * j[2][1] - j[0][1] * j[2][2]) * inv, (j[0][1] * j[1][2] - j[0][2] * j[1][1]) * inv],
        [(j[1][2] * j[2][0] - j[1][0] * j[2][2]) * inv, (j[0][0] * j[2][2] - j[0][2] * j[2][0]) * inv, (j[0][2] * j[1][0] - j[0][0] * j[1][2]) * inv],
        [(j[1][0] * j[2][1] - j[1][1] * j[2][0]) * inv, (j[0][1] * j[2][0] - j[0][0] * j[2][1]) * inv, (j[0][0] * j[1][1] - j[0][1] * j[1][0]) * inv],
    ]; // ji[k][r] = d xi_k / d x_r
    let g = std::array::from_fn(|a| {
        let d = dxi[a];
        [d[0] * ji[0][0] + d[1] * ji[1][0] + d[2] * ji[2][0], d[0] * ji[0][1] + d[1] * ji[1][1] + d[2] * ji[2][1], d[0] * ji[0][2] + d[1] * ji[1][2] + d[2] * ji[2][2]]
    });
    (g, det)
}

/// Element stiffness of a curved (isoparametric) quadratic tet with nodes `x` as 3x3 blocks,
/// `k[a * 10 + b]`, for constitutive tensor `c`.
pub fn tet10_stiffness_iso(x: &[P3; 10], c: &[[[[f64; 3]; 3]; 3]; 3]) -> Box<[[f64; 9]; 100]> {
    tet10_stiffness_over(x, c, GAUSS4.iter().map(|l| (*l, 0.25)))
}

/// The same summed over points of the element, each with its share of the volume.
fn tet10_stiffness_over(x: &[P3; 10], c: &[[[[f64; 3]; 3]; 3]; 3], points: impl Iterator<Item = ([f64; 4], f64)>) -> Box<[[f64; 9]; 100]> {
    let mut k = Box::new([[0.0; 9]; 100]);
    for (l, share) in points {
        let (g, det) = iso_gradients(x, l);
        let w = det / 6.0 * share;
        let mut cg = [[[[0.0; 3]; 3]; 3]; 10];
        for b in 0..10 {
            let gb = g[b];
            for i in 0..3 {
                for j in 0..3 {
                    for kk in 0..3 {
                        let cc = &c[i][j][kk];
                        cg[b][i][j][kk] = cc[0] * gb[0] + cc[1] * gb[1] + cc[2] * gb[2];
                    }
                }
            }
        }
        for a in 0..10 {
            let ga = g[a];
            for b in a..10 {
                let blk = &mut k[a * 10 + b];
                let m = &cg[b];
                for i in 0..3 {
                    for kk in 0..3 {
                        blk[i * 3 + kk] += w * (ga[0] * m[i][0][kk] + ga[1] * m[i][1][kk] + ga[2] * m[i][2][kk]);
                    }
                }
            }
        }
    }
    for a in 0..10 {
        for b in 0..a {
            let src = k[b * 10 + a];
            k[a * 10 + b] = [src[0], src[3], src[6], src[1], src[4], src[7], src[2], src[5], src[8]];
        }
    }
    k
}

/// The same for many points: their gradients' products are summed first, and the material comes
/// in once.
fn tet10_stiffness_many(x: &[P3; 10], c: &[[[[f64; 3]; 3]; 3]; 3], points: impl Iterator<Item = ([f64; 4], f64)>) -> Box<[[f64; 9]; 100]> {
    // Of gradient `r % 3` of node `r / 3` with `s`'s, for `s / 3 >= r / 3`.
    let mut m = [[0.0f64; 30]; 30];
    for (l, share) in points {
        let (g, det) = iso_gradients(x, l);
        let (g, w) = (g.as_flattened(), det / 6.0 * share);
        for (r, to) in m.iter_mut().enumerate() {
            let f = w * g[r];
            to[r / 3 * 3..].iter_mut().zip(&g[r / 3 * 3..]).for_each(|(t, g)| *t += f * g);
        }
    }
    let mut k = Box::new([[0.0; 9]; 100]);
    for a in 0..10 {
        for b in a..10 {
            let v: [f64; 9] = std::array::from_fn(|t| {
                let (i, n) = (t / 3, t % 3);
                (0..3).map(|j| (0..3).map(|l| c[i][j][n][l] * m[3 * a + j][3 * b + l]).sum::<f64>()).sum()
            });
            k[a * 10 + b] = v;
            if a != b {
                k[b * 10 + a] = [v[0], v[3], v[6], v[1], v[4], v[7], v[2], v[5], v[8]];
            }
        }
    }
    k
}

/// Strain (Voigt, engineering shear) from shape-function gradients and nodal displacements.
pub(crate) fn strain_of(g: &[P3; 10], u: &[P3; 10]) -> [f64; 6] {
    let mut h = [[0.0; 3]; 3];
    for a in 0..10 {
        for i in 0..3 {
            for j in 0..3 {
                h[i][j] += u[a][i] * g[a][j];
            }
        }
    }
    [h[0][0], h[1][1], h[2][2], h[1][2] + h[2][1], h[0][2] + h[2][0], h[0][1] + h[1][0]]
}

/// Move the boundary nodes of `mesh` onto the exact surface: each boundary corner onto the
/// faces it lies on (alternating projections where faces meet), each boundary mid-side node
/// onto its face from the middle of its moved corners, other mid-side nodes to the middle of
/// theirs. Where an element's map would fold or squash (its Jacobian at the corners or the
/// quadrature points under a tenth of its largest), its nodes go half as far, round by
/// round, down to staying where they were. What is inside goes along with the surface about it
/// ([`along_with`]): by a coarse facet the surface is farther off than small elements are wide.
/// `facet`: how wide each input triangle is. Returns (elements curved, boundary elements held
/// short of the surface so they do not fold).
pub(crate) fn curve_to_surface(mesh: &mut QuadMesh, snap: &dyn SurfaceSnap, facet: &dyn Fn(u32) -> f64) -> (usize, usize) {
    let t0 = Instant::now();
    let r = curve_to_surface_inner(mesh, snap, facet);
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        eprintln!("  curved {} elements, {} held short, {:?}", r.0, r.1, t0.elapsed());
    }
    r
}

/// How far the corners inside go when those on the surface go by `by`: evenly from one to the next,
/// so that no element takes much of it. (A Laplace equation on the edges, the shorter the stiffer.)
fn along_with(mesh: &QuadMesh, mut edges: Vec<(u32, u32)>, held: &[bool], by: &mut [P3]) {
    edges.sort_unstable();
    edges.dedup();
    let stiff: Vec<f64> = edges.iter().map(|&(a, b)| { let d = dist(mesh.nodes[a as usize], mesh.nodes[b as usize]); 1.0 / (d * d).max(1e-12) }).collect();
    let n = by.len();
    let mut diagonal = vec![0.0f64; n];
    for (&(a, b), k) in edges.iter().zip(&stiff) {
        diagonal[a as usize] += k;
        diagonal[b as usize] += k;
    }
    let free: Vec<bool> = (0..n).map(|i| !held[i] && diagonal[i] > 0.0).collect();
    let times = |x: &[P3], y: &mut [P3]| {
        y.fill([0.0; 3]);
        for (&(a, b), k) in edges.iter().zip(&stiff) {
            let (a, b) = (a as usize, b as usize);
            let d = scale(sub(x[a], x[b]), *k);
            y[a] = add(y[a], d);
            y[b] = sub(y[b], d);
        }
    };
    let of = |x: &[P3], y: &[P3]| (0..n).filter(|&i| free[i]).map(|i| dot3(x[i], y[i])).sum::<f64>();
    let mut r = vec![[0.0; 3]; n];
    times(by, &mut r);
    r.iter_mut().for_each(|r| *r = scale(*r, -1.0));
    let eased = |r: &[P3]| -> Vec<P3> { (0..n).map(|i| if free[i] { scale(r[i], 1.0 / diagonal[i]) } else { [0.0; 3] }).collect() };
    let mut z = eased(&r);
    let mut p = z.clone();
    let mut rz = of(&r, &z);
    let first = rz;
    let mut q = vec![[0.0; 3]; n];
    for _ in 0..200 {
        // (To a hundredth: it only has to be smooth.)
        if !(rz > 1e-4 * first) {
            break;
        }
        times(&p, &mut q);
        let step = rz / of(&p, &q);
        for i in (0..n).filter(|&i| free[i]) {
            by[i] = add(by[i], scale(p[i], step));
            r[i] = sub(r[i], scale(q[i], step));
        }
        z = eased(&r);
        let now = of(&r, &z);
        let keep = now / rz;
        rz = now;
        p.iter_mut().zip(&z).for_each(|(p, z)| *p = add(*z, scale(*p, keep)));
    }
}

/// How far past flat an element's corner may be, of its size.
const FLAT_CORNER: f64 = 0.1;

/// The point near `p` that is on every one of `faces`: from step to step where the planes that touch them
/// meet, by the shortest way there (Newton's).
fn where_they_meet(snap: &dyn SurfaceSnap, faces: &[u32], p: P3, near: f64) -> Option<P3> {
    let mut q = p;
    // Which way each face looks, as it was seen from the last place off it.
    let mut looks: Vec<Option<P3>> = vec![None; faces.len()];
    for _ in 0..20 {
        let mut most = 0.0f64;
        // The ways the faces look, each less what is in those before it, and how far to go along it.
        let mut along: Vec<(P3, f64)> = Vec::new();
        for (f, n) in faces.iter().zip(&mut looks) {
            let off = sub(snap.project(*f, q)?, q);
            most = most.max(norm(off));
            if norm(off) > near {
                *n = Some(unit(off));
            }
            let Some(n) = *n else { continue };
            let (mut own, mut far) = (n, dot3(n, off));
            for (a, d) in &along {
                let k = dot3(n, *a);
                own = sub(own, scale(*a, k));
                far -= k * d;
            }
            // (One that looks the same way as another says nothing new.)
            let l = norm(own);
            if l > 1e-3 {
                along.push((scale(own, 1.0 / l), far / l));
            }
        }
        if most <= near {
            return Some(q);
        }
        q = along.iter().fold(q, |q, (a, d)| add(q, scale(*a, *d)));
    }
    Some(q)
}

fn curve_to_surface_inner(mesh: &mut QuadMesh, snap: &dyn SurfaceSnap, facet: &dyn Fn(u32) -> f64) -> (usize, usize) {
    let n = mesh.nodes.len();
    let orig = mesh.nodes.clone();
    // faces at each boundary node
    let mut faces: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut on_bnd = vec![false; n];
    let mut bnd_len = vec![f64::INFINITY; n];
    // How far off the surface may be: what is farther is no point of that face.
    let mut wide = vec![0.0f64; n];
    for f in &mesh.boundary {
        let fid = snap.face_of(f.source_tri);
        let own = facet(f.source_tri);
        f.v.iter().for_each(|&v| wide[v as usize] = wide[v as usize].max(own));
        for &v in &f.v {
            on_bnd[v as usize] = true;
            if !faces[v as usize].contains(&fid) {
                faces[v as usize].push(fid);
            }
        }
        for k in 0..3 {
            let (a, b) = (f.v[k] as usize, f.v[(k + 1) % 3] as usize);
            let l = dist(orig[a], orig[b]);
            for x in [a, b, f.v[3 + k] as usize] {
                bnd_len[x] = bnd_len[x].min(l);
            }
        }
    }
    // the mid-side nodes' ends
    let mut ends: Vec<Option<(u32, u32)>> = vec![None; n];
    let mut is_corner = vec![false; n];
    for t in &mesh.tets {
        for &c in &t[..4] {
            is_corner[c as usize] = true;
        }
        for (k, &(a, b)) in TET10_EDGES.iter().enumerate() {
            ends[t[4 + k] as usize] = Some((t[a], t[b]));
        }
    }
    let onto = |p: P3, fs: &[u32], reach: f64| -> Option<P3> {
        // already on every face (an input vertex, a point of a straight edge): as it is
        let mut on = true;
        for &f in fs {
            if dist(snap.project(f, p)?, p) > 1e-9 * (1.0 + reach) {
                on = false;
                break;
            }
        }
        if on {
            return Some(p);
        }
        let mut q = p;
        let rounds = if fs.len() == 1 { 1 } else { 12 };
        for _ in 0..rounds {
            for &f in fs {
                q = snap.project(f, q)?;
            }
        }
        if fs.len() > 1 {
            // (From face to face it closes in slowly where they meet at a slight angle, and a rim of a cone
            // was left on its flat facets between round faces: a dent, with a peak of its own.)
            let tiny = 1e-6 * (1.0 + reach);
            for &f in fs {
                if dist(snap.project(f, q)?, q) > 0.1 * tiny {
                    q = where_they_meet(snap, fs, q, 1e-3 * tiny)?;
                    break;
                }
            }
            // on every face it lies on
            for &f in fs {
                if dist(snap.project(f, q)?, q) > 1e-6 * (1.0 + reach) {
                    return None;
                }
            }
        }
        (dist(q, p) <= 0.5 * reach && q.iter().all(|x| x.is_finite())).then_some(q)
    };
    // corner targets: once
    let mut corner_to: Vec<Option<P3>> = crate::pool::runs(n, 256, |i| if on_bnd[i] && is_corner[i] { onto(orig[i], &faces[i], bnd_len[i].max(wide[i])) } else { None });
    // (Nearer than a twentieth of the elements there, they do as they are.)
    if (0..n).any(|i| corner_to[i].is_some_and(|q| dist(q, orig[i]) > 0.05 * bnd_len[i])) {
        let mut by: Vec<P3> = (0..n).map(|i| corner_to[i].map_or([0.0; 3], |q| sub(q, orig[i]))).collect();
        // On each face first, what lies on it with its edges: where a tube stands on a block its foot went out onto
        // the circle and the block's face stayed as it was. Elements smaller than that folded, one put back folded
        // the next, and in the end all of the part was left on its flat facets, a tube a fourteenth too thin.
        let edges: Vec<(u32, u32)> = mesh.boundary.iter().flat_map(|f| [(0, 1), (1, 2), (2, 0)].map(|(i, j)| (f.v[i].min(f.v[j]), f.v[i].max(f.v[j])))).collect();
        let held: Vec<bool> = (0..n).map(|i| !on_bnd[i] || faces[i].len() > 1).collect();
        let mut slid: Vec<P3> = (0..n).map(|i| if held[i] { by[i] } else { [0.0; 3] }).collect();
        along_with(mesh, edges, &held, &mut slid);
        let slid: Vec<Option<P3>> = crate::pool::runs(n, 256, |i| (is_corner[i] && !held[i] && norm(slid[i]) > 1e-9).then(|| onto(add(orig[i], slid[i]), &faces[i], bnd_len[i].max(wide[i]))).flatten());
        for (i, q) in slid.into_iter().enumerate() {
            if let Some(q) = q {
                corner_to[i] = Some(q);
                by[i] = sub(q, orig[i]);
            }
        }
        let edges = mesh.tets.iter().flat_map(|t| (0..4).flat_map(move |i| (i + 1..4).map(move |j| (t[i].min(t[j]), t[i].max(t[j]))))).collect();
        along_with(mesh, edges, &on_bnd, &mut by);
        for i in (0..n).filter(|&i| is_corner[i] && !on_bnd[i] && norm(by[i]) > 1e-9) {
            corner_to[i] = Some(add(orig[i], by[i]));
        }
    }
    // How far each node goes toward its target: elements that would fold halve it for their
    // nodes, round by round, down to nothing.
    let mut alpha = vec![1.0f64; n];
    let ne = mesh.tets.len();
    let toward = |p: P3, q: P3, a: f64| if a >= 1.0 { q } else if a <= 0.0 { p } else { add(p, scale(sub(q, p), a)) };
    let mut mid_to: Vec<Option<P3>> = vec![None; n];
    // nodes whose place on the surface differs from their straight one
    let mut want: Vec<bool> = (0..n).map(|i| on_bnd[i] && corner_to[i].is_some_and(|q| q != orig[i])).collect();
    for round in 0..40 {
        for i in 0..n {
            mesh.nodes[i] = match corner_to[i] {
                Some(q) if is_corner[i] => toward(orig[i], q, alpha[i]),
                _ => orig[i],
            };
        }
        // (The middles follow from the corners alone.)
        let middle = |i: usize| ends[i].filter(|_| !is_corner[i]).map(|(a, b)| (a, b, tetmesh::mid(mesh.nodes[a as usize], mesh.nodes[b as usize])));
        let anew: Vec<Option<Option<P3>>> = crate::pool::runs(n, 256, |i| {
            let (a, b, m) = middle(i).filter(|_| on_bnd[i] && alpha[i] > 0.0)?;
            let due = round == 0 || mid_to[i].is_none() || mesh.nodes[a as usize] != orig[a as usize] || mesh.nodes[b as usize] != orig[b as usize];
            due.then(|| onto(m, &faces[i], bnd_len[i].max(wide[i])))
        });
        for (i, anew) in anew.into_iter().enumerate() {
            if is_corner[i] {
                continue;
            }
            let Some((a, b)) = ends[i] else { continue };
            let m = tetmesh::mid(mesh.nodes[a as usize], mesh.nodes[b as usize]);
            mesh.nodes[i] = if on_bnd[i] && alpha[i] > 0.0 {
                if let Some(to) = anew {
                    mid_to[i] = to;
                }
                want[i] = mid_to[i].is_some_and(|q| q != m);
                toward(m, mid_to[i].unwrap_or(m), alpha[i])
            } else {
                m
            };
        }
        let folds = crate::pool::runs(ne, 256, |e| {
            let t = &mesh.tets[e];
            if !t.iter().any(|&v| mesh.nodes[v as usize] != orig[v as usize]) {
                return false;
            }
            let x: [P3; 10] = std::array::from_fn(|a| mesh.nodes[t[a] as usize]);
            let at = |ls: &[[f64; 4]]| ls.iter().map(|l| iso_gradients(&x, *l).1).fold((f64::INFINITY, 0.0f64), |s, d| (s.0.min(d), s.1.max(d)));
            let (lo, hi) = at(&GAUSS4);
            // (At a corner, two of its faces that were facets of one round face lie in one plane: it has
            // no depth there, and is none the worse for it. Nothing is worked out at corners.)
            let (corner, _) = at(&[[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);
            !(lo > 0.1 * hi && corner > -FLAT_CORNER * hi)
        });
        let bad: Vec<usize> = (0..ne).filter(|&e| folds[e]).collect();
        if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() && !bad.is_empty() {
            eprintln!("    folds: round {round}, {}", bad.len());
        }
        if bad.is_empty() {
            break;
        }
        for &e in &bad {
            for &v in &mesh.tets[e] {
                let v = v as usize;
                alpha[v] = if round >= 4 { 0.0 } else { alpha[v] * 0.5 };
            }
        }
        if round == 39 {
            // whatever still folds: everything back
            mesh.nodes.copy_from_slice(&orig);
            mesh.curved.clear();
            return (0, ne);
        }
    }
    // (One with its corners elsewhere and its sides straight is as any other.)
    let bent: Vec<bool> = (0..n).map(|i| ends[i].filter(|_| !is_corner[i]).is_some_and(|(a, b)| mesh.nodes[i] != tetmesh::mid(mesh.nodes[a as usize], mesh.nodes[b as usize]))).collect();
    mesh.curved = mesh.tets.iter().map(|t| t[4..].iter().any(|&v| bent[v as usize])).collect();
    let curved = mesh.curved.iter().filter(|&&c| c).count();
    if curved == 0 {
        mesh.curved.clear();
    }
    // boundary elements left short of the surface: some node held back
    let partial = (0..ne).filter(|&e| mesh.tets[e].iter().any(|&v| want[v as usize] && alpha[v as usize] < 1.0)).count();
    (curved, partial)
}

/// Strain (Voigt, engineering shear) at barycentric point `l` from nodal displacements.
pub fn strain_at(gl: &[P3; 4], l: [f64; 4], u: &[P3; 10]) -> [f64; 6] {
    let g = shape_gradients(gl, l);
    let mut h = [[0.0; 3]; 3]; // du_i/dx_j
    for a in 0..10 {
        for i in 0..3 {
            for j in 0..3 {
                h[i][j] += u[a][i] * g[a][j];
            }
        }
    }
    [h[0][0], h[1][1], h[2][2], h[1][2] + h[2][1], h[0][2] + h[2][0], h[0][1] + h[1][0]]
}

pub fn mat6_vec(d: &[[f64; 6]; 6], e: &[f64; 6]) -> [f64; 6] {
    let mut s = [0.0; 6];
    for i in 0..6 {
        s[i] = (0..6).map(|j| d[i][j] * e[j]).sum();
    }
    s
}

pub fn von_mises(s: &[f64; 6]) -> f64 {
    let (a, b, c) = (s[0] - s[1], s[1] - s[2], s[2] - s[0]);
    (0.5 * (a * a + b * b + c * c) + 3.0 * (s[3] * s[3] + s[4] * s[4] + s[5] * s[5])).sqrt()
}

/// What tires a spot stressed to `s` where its load comes and goes. (A crack grows by what pulls across it. At the root
/// of a groove that is far more than von Mises': the metal beside holds it from giving sideways, and 147 MPa over
/// 0.2 mm count as 95 there.)
pub fn tires(s: &[f64; 6]) -> f64 {
    let p = principal(s);
    von_mises(s).max(p[0].abs()).max(p[2].abs())
}

/// Principal stresses (descending) of a Voigt stress.
pub fn principal(s: &[f64; 6]) -> [f64; 3] {
    // As `sym_eigen`, without the vectors.
    let mut a = [[s[0], s[5], s[4]], [s[5], s[1], s[3]], [s[4], s[3], s[2]]];
    for _sweep in 0..60 {
        let off: f64 = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)].iter().map(|&(i, j)| a[i][j] * a[i][j]).sum();
        let diag: f64 = (0..3).map(|i| a[i][i] * a[i][i]).sum();
        if off <= 1e-30 * diag.max(1e-300) {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            let Some((c, s)) = turn_of(a[p][p], a[q][q], a[p][q]) else { continue };
            for r in &mut a {
                (r[p], r[q]) = (c * r[p] - s * r[q], s * r[p] + c * r[q]);
            }
            for k in 0..3 {
                (a[p][k], a[q][k]) = (c * a[p][k] - s * a[q][k], s * a[p][k] + c * a[q][k]);
            }
        }
    }
    let mut vals = [a[0][0], a[1][1], a[2][2]];
    vals.sort_by(|x, y| y.partial_cmp(x).unwrap());
    vals
}

/// The cosine and sine that turn `pq` of a symmetric matrix to nothing; `None` when it is.
fn turn_of(pp: f64, qq: f64, pq: f64) -> Option<(f64, f64)> {
    if pq.abs() < 1e-300 {
        return None;
    }
    let theta = (qq - pp) / (2.0 * pq);
    let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
    let t = if theta == 0.0 { 1.0 } else { t };
    let c = 1.0 / (t * t + 1.0).sqrt();
    Some((c, t * c))
}

/// Symmetric eigen decomposition (cyclic Jacobi) of an n x n row-major matrix. Eigenvalues
/// ascending; `vecs[k]` is the k-th eigenvector.
pub fn sym_eigen(n: usize, m: &[f64]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let mut a = m.to_vec();
    let mut v = vec![0.0; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    for _sweep in 0..60 {
        let off: f64 = (0..n).flat_map(|i| (0..n).filter(move |&j| j != i).map(move |j| (i, j))).map(|(i, j)| a[i * n + j] * a[i * n + j]).sum();
        let diag: f64 = (0..n).map(|i| a[i * n + i] * a[i * n + i]).sum();
        if off <= 1e-30 * diag.max(1e-300) {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let Some((c, s)) = turn_of(a[p * n + p], a[q * n + q], a[p * n + q]) else { continue };
                for k in 0..n {
                    let akp = a[k * n + p];
                    let akq = a[k * n + q];
                    a[k * n + p] = c * akp - s * akq;
                    a[k * n + q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let apk = a[p * n + k];
                    let aqk = a[q * n + k];
                    a[p * n + k] = c * apk - s * aqk;
                    a[q * n + k] = s * apk + c * aqk;
                }
                for k in 0..n {
                    let vkp = v[k * n + p];
                    let vkq = v[k * n + q];
                    v[k * n + p] = c * vkp - s * vkq;
                    v[k * n + q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&x, &y| a[x * n + x].partial_cmp(&a[y * n + y]).unwrap());
    let vals = idx.iter().map(|&k| a[k * n + k]).collect();
    let vecs = idx.iter().map(|&k| (0..n).map(|i| v[i * n + k]).collect()).collect();
    (vals, vecs)
}

// ---------------------------------------------------------------------------------------
// Model: mesh + constraints + assembled system (shared with buckling)

pub(crate) struct Model {
    pub mesh: QuadMesh,
    pub d: [[f64; 6]; 6],
    /// Node projector onto free directions.
    pub proj: Vec<[f64; 9]>,
    /// Support index owning each constrained node (usize::MAX = free).
    pub node_support: Vec<usize>,
    /// Nodes a springy support pushes on ([`SupportKind::Pushes`]), with the spring of each.
    pub springs: Vec<(u32, [f64; 9])>,
    /// Per constrained node: (support, held direction) pairs, for splitting reactions.
    pub node_dirs: Vec<Vec<(usize, P3)>>,
    pub f: Vec<f64>,
    /// The load before projection (reactions need it).
    pub f_full: Vec<f64>,
    /// The equations with the constrained directions held, once somebody asks ([`Self::system`]).
    pub(crate) equations: std::sync::OnceLock<std::sync::Arc<System>>,
    /// How much work a factor of them is worth.
    pub worth: f64,
    pub threads: usize,
    pub applied_total: P3,
    /// The sizes of the loads, added up: what `applied_total` is not where they cancel out.
    pub applied_size: f64,
    /// Elements curved onto the exact surface, and boundary elements held short of it so
    /// they do not fold.
    pub curved: (usize, usize),
}

impl Model {
    /// The equations with the constrained directions held.
    pub fn system(&self) -> &std::sync::Arc<System> {
        self.equations.get_or_init(|| system_of(&self.mesh, &self.d, &self.proj, &self.springs, self.threads, self.worth))
    }
}

/// An element is no stiffer for its size than this, a thousand times one with equal sides: see
/// [`QuadMesh::tame`].
const FLAT: f64 = 200.0;

/// Element `e`'s stiffness, by the upper half of its blocks.
pub(crate) fn stiffness(mesh: &QuadMesh, e: usize, c: &[[[[f64; 3]; 3]; 3]; 3]) -> Element {
    let mut el = stiffness_unscaled(mesh, e, c);
    if let Some(&s) = mesh.scale.get(e) {
        el.quadratic.iter_mut().chain(&mut el.linear).flatten().for_each(|v| *v *= s);
    }
    el
}

fn stiffness_unscaled(mesh: &QuadMesh, e: usize, c: &[[[[f64; 3]; 3]; 3]; 3]) -> Element {
    let at = mesh.corner_points(e);
    let (g, vol) = bary_gradients(&at);
    // On straight sides every block is a sum of these: ten products of the corners' gradients.
    let mut linear = [[0.0; 9]; 10];
    for q in 0..4 {
        // c_ijkl g_l
        let m: [[[f64; 3]; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| std::array::from_fn(|k| {
            let c = &c[i][j][k];
            c[0] * g[q][0] + c[1] * g[q][1] + c[2] * g[q][2]
        })));
        for p in 0..=q {
            let to = &mut linear[upper_index(4, p, q)];
            for i in 0..3 {
                for k in 0..3 {
                    to[3 * i + k] = vol * (g[p][0] * m[i][0][k] + g[p][1] * m[i][1][k] + g[p][2] * m[i][2][k]);
                }
            }
        }
    }
    let mut quadratic = [[0.0; 9]; 55];
    // Wall in part (none of it: `Some(0)`), and how stiff the infill is.
    let sparse = mesh.printed.as_ref().map(|p| (p.walls[e], p.core.stiff)).filter(|p| p.0 != u64::MAX);
    if mesh.curved.get(e) == Some(&true) {
        let x = std::array::from_fn(|a| mesh.nodes[mesh.tets[e][a] as usize]);
        let mut k = tet10_stiffness_iso(&x, c);
        if let Some((walls, stiff)) = sparse {
            k.iter_mut().flatten().for_each(|v| *v *= stiff);
            if walls != 0 {
                let w = tet10_stiffness_many(&x, c, crate::infill::wall_points(walls));
                k.iter_mut().flatten().zip(w.iter().flatten()).for_each(|(v, w)| *v += (1.0 - stiff) * w);
            }
        }
        for a in 0..10 {
            for b in a..10 {
                quadratic[upper_index(10, a, b)] = k[a * 10 + b];
            }
        }
        return Element { quadratic, linear, curved: true };
    }
    // Every ordered pair, the other half turned.
    let of = |p: usize, q: usize| -> [f64; 9] {
        if p <= q {
            return linear[upper_index(4, p, q)];
        }
        let b = &linear[upper_index(4, q, p)];
        [b[0], b[3], b[6], b[1], b[4], b[7], b[2], b[5], b[8]]
    };
    let t: [[[f64; 9]; 4]; 4] = std::array::from_fn(|p| std::array::from_fn(|q| of(p, q)));
    // Shape functions' gradients: (4 L_a - 1) g_a at a corner, 4 (L_p g_q + L_q g_p) on a side; the
    // mean of L_p L_q over a tetrahedron is 1/20, twice that for p = q, and of L_p 1/4. (Weighed by
    // how stiff it is where, in a part with infill: `pair` 16 times that of L_p L_q, `one` 4 times
    // that of L_p, `all` the whole's.)
    let (pair, one, all): ([[f64; 4]; 4], [f64; 4], f64) = match sparse {
        None => (std::array::from_fn(|p| std::array::from_fn(|q| if p == q { 1.6 } else { 0.8 })), [1.0; 4], 1.0),
        Some((walls, stiff)) => {
            let m = crate::infill::moments(walls, stiff);
            let pair: [[f64; 4]; 4] = std::array::from_fn(|p| std::array::from_fn(|q| 16.0 * m[upper_index(4, p.min(q), p.max(q))]));
            let one: [f64; 4] = std::array::from_fn(|p| pair[p].iter().sum::<f64>() / 4.0);
            (pair, one, one.iter().sum::<f64>() / 4.0)
        }
    };
    let corner = |a: usize, p: usize| pair[a][p] - one[p];
    for a in 0..4 {
        for b in a..4 {
            let w = pair[a][b] - one[a] - one[b] + all;
            quadratic[upper_index(10, a, b)] = t[a][b].map(|v| w * v);
        }
        for (k, &(p, q)) in TET10_EDGES.iter().enumerate() {
            let (wq, wp) = (corner(a, p), corner(a, q));
            quadratic[upper_index(10, a, 4 + k)] = std::array::from_fn(|i| wq * t[a][q][i] + wp * t[a][p][i]);
        }
    }
    for (k, &(p, q)) in TET10_EDGES.iter().enumerate() {
        for (l, &(r, s)) in TET10_EDGES.iter().enumerate().skip(k) {
            let w = [pair[p][r], pair[p][s], pair[q][r], pair[q][s]];
            quadratic[upper_index(10, 4 + k, 4 + l)] = std::array::from_fn(|i| w[0] * t[q][s][i] + w[1] * t[q][r][i] + w[2] * t[p][s][i] + w[3] * t[p][r][i]);
        }
    }
    if sparse.is_some() {
        linear.iter_mut().flatten().for_each(|v| *v *= all);
    }
    Element { quadratic, linear, curved: false }
}

fn node_elements(mesh: &QuadMesh) -> (Vec<usize>, Vec<u32>) {
    let n = mesh.nodes.len();
    let mut cnt = vec![0usize; n + 1];
    for t in &mesh.tets {
        for &v in t {
            cnt[v as usize + 1] += 1;
        }
    }
    for i in 0..n {
        cnt[i + 1] += cnt[i];
    }
    let mut fill = cnt.clone();
    let mut list = vec![0u32; cnt[n]];
    for (e, t) in mesh.tets.iter().enumerate() {
        for &v in t {
            list[fill[v as usize]] = e as u32;
            fill[v as usize] += 1;
        }
    }
    (cnt, list)
}

/// Assemble a block matrix from element blocks computed by `elem(e) -> 100 blocks`,
/// in parallel by row ranges.
pub(crate) fn assemble<F>(mesh: &QuadMesh, threads: usize, elem: F) -> BlockCsr
where
    F: Fn(usize) -> Box<[[f64; 9]; 100]> + Sync,
{
    let n = mesh.nodes.len();
    let (ptr, list) = node_elements(mesh);
    // pattern
    let adj: Vec<Vec<u32>> = (0..n)
        .map(|i| {
            let mut v: Vec<u32> = list[ptr[i]..ptr[i + 1]].iter().flat_map(|&e| mesh.tets[e as usize].iter().copied()).collect();
            v.sort_unstable();
            v.dedup();
            v
        })
        .collect();
    let mut k = BlockCsr::from_adjacency(&adj);
    drop(adj);
    let nt = sparse::threads_for(n, threads).max(1);
    // split rows by non-zeros
    let mut bounds = vec![0usize];
    for t in 1..nt {
        let target = k.nnz_blocks() * t / nt;
        let r = k.row_ptr.partition_point(|&x| x < target).min(n);
        bounds.push(r.max(*bounds.last().unwrap()));
    }
    bounds.push(n);
    let row_ptr = k.row_ptr.clone();
    let cols = k.cols.clone();
    let mut rest: &mut [[f64; 9]] = &mut k.vals;
    let mut chunks = Vec::new();
    for t in 0..nt {
        let (r0, r1) = (bounds[t], bounds[t + 1]);
        let len = row_ptr[r1] - row_ptr[r0];
        let (a, b) = rest.split_at_mut(len);
        chunks.push((r0, r1, a));
        rest = b;
    }
    std::thread::scope(|s| {
        for (r0, r1, vals) in chunks {
            let (ptr, list, row_ptr, cols, elem) = (&ptr, &list, &row_ptr, &cols, &elem);
            s.spawn(move || {
                let base = row_ptr[r0];
                let mut elems: Vec<u32> = list[ptr[r0]..ptr[r1]].to_vec();
                elems.sort_unstable();
                elems.dedup();
                for e in elems {
                    let t = &mesh.tets[e as usize];
                    let ke = elem(e as usize);
                    for a in 0..10 {
                        let i = t[a] as usize;
                        if i < r0 || i >= r1 {
                            continue;
                        }
                        let (lo, hi) = (row_ptr[i], row_ptr[i + 1]);
                        for b in 0..10 {
                            let j = t[b];
                            let pos = lo + cols[lo..hi].binary_search(&j).unwrap();
                            let dst = &mut vals[pos - base];
                            let src = &ke[a * 10 + b];
                            for q in 0..9 {
                                dst[q] += src[q];
                            }
                        }
                    }
                }
            });
        }
    });
    k
}

/// Uniform traction on a straight 6-node face: corners get nothing, mid-sides A/3 each.
pub(crate) fn add_traction(f: &mut [f64], face: &Face6, nodes: &[P3], t: P3) {
    let (a, b, c) = (nodes[face.v[0] as usize], nodes[face.v[1] as usize], nodes[face.v[2] as usize]);
    let area = 0.5 * norm(cross(sub(b, a), sub(c, a)));
    for k in 3..6 {
        let n = face.v[k] as usize;
        for d in 0..3 {
            f[3 * n + d] += t[d] * area / 3.0;
        }
    }
}

/// How hard points with these arms and shares are to turn, the other way round: `turn = that * twist`.
pub(crate) fn inertia(of: impl Iterator<Item = (P3, f64)>) -> [f64; 9] {
    let mut m = [0.0; 9];
    for (d, a) in of {
        let dd = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        (0..9).for_each(|t| m[t] += a * (if t % 4 == 0 { dd } else { 0.0 } - d[t / 3] * d[t % 3]));
    }
    // (Points in one line do not say how they turn about it.)
    let least = 1e-9 * m[0].max(m[4]).max(m[8]) + 1e-300;
    (0..3).for_each(|k| m[4 * k] += least);
    sparse::mat3_inv(&m).unwrap_or([0.0; 9])
}

fn scale3(m: &[f64; 9], v: P3) -> P3 {
    std::array::from_fn(|i| m[3 * i] * v[0] + m[3 * i + 1] * v[1] + m[3 * i + 2] * v[2])
}

pub(crate) fn face_area_normal(face: &Face6, nodes: &[P3]) -> (f64, P3, P3) {
    let (a, b, c) = (nodes[face.v[0] as usize], nodes[face.v[1] as usize], nodes[face.v[2] as usize]);
    let cr = cross(sub(b, a), sub(c, a));
    let l = norm(cr);
    (0.5 * l, if l > 0.0 { scale(cr, 1.0 / l) } else { cr }, scale(add(add(a, b), c), 1.0 / 3.0))
}

/// Adds the push of the elements' free growth ([`QuadMesh::grown`]) on their nodes.
fn grow(mesh: &QuadMesh, d: &[[f64; 6]; 6], f: &mut [f64]) {
    // The stress that growth of 1 held back makes.
    let s: [f64; 6] = std::array::from_fn(|i| d[i][0] + d[i][1] + d[i][2]);
    let parts = crate::pool::runs(mesh.tets.len(), 256, |e| {
        let t = &mesh.tets[e];
        let x: [P3; 10] = std::array::from_fn(|a| mesh.nodes[t[a] as usize]);
        let scale = mesh.scale_of(e) * mesh.printed.as_ref().map_or(1.0, |p| p.mean_stiffness(e));
        let mut out = [[0.0; 3]; 10];
        for l in GAUSS4 {
            let (g, det) = iso_gradients(&x, l);
            let w = det / 24.0 * scale * shape_values(l).iter().zip(t).map(|(n, &v)| n * mesh.grown[v as usize]).sum::<f64>();
            for (o, g) in out.iter_mut().zip(&g) {
                o[0] += w * (s[0] * g[0] + s[5] * g[1] + s[4] * g[2]);
                o[1] += w * (s[5] * g[0] + s[1] * g[1] + s[3] * g[2]);
                o[2] += w * (s[4] * g[0] + s[3] * g[1] + s[2] * g[2]);
            }
        }
        out
    });
    for (t, out) in mesh.tets.iter().zip(&parts) {
        for (&v, o) in t.iter().zip(out) {
            (0..3).for_each(|k| f[3 * v as usize + k] += o[k]);
        }
    }
}

/// Rigid motions the constraints leave free, described in words.
pub(crate) fn free_rigid_motions(nodes: &[P3], proj: &[[f64; 9]]) -> Vec<String> {
    let n = nodes.len();
    let mut cen = [0.0; 3];
    for p in nodes {
        cen = add(cen, *p);
    }
    cen = scale(cen, 1.0 / n.max(1) as f64);
    let mut ext = 0.0f64;
    for p in nodes {
        ext = ext.max(dist(*p, cen));
    }
    let ext = ext.max(1e-12);
    // rigid modes at node: translation e_k, rotation about axis e_k through cen (scaled by ext)
    let mut g = vec![0.0; 36];
    for (i, p) in nodes.iter().enumerate() {
        let q = &proj[i];
        if sparse::is_identity(q) {
            continue;
        }
        let r = scale(sub(*p, cen), 1.0 / ext);
        let mut modes = [[0.0; 3]; 6];
        for k in 0..3 {
            modes[k][k] = 1.0;
            let mut ax = [0.0; 3];
            ax[k] = 1.0;
            modes[3 + k] = cross(ax, r);
        }
        // (I - P) applied
        let cm: Vec<P3> = modes
            .iter()
            .map(|m| {
                let pm = [q[0] * m[0] + q[1] * m[1] + q[2] * m[2], q[3] * m[0] + q[4] * m[1] + q[5] * m[2], q[6] * m[0] + q[7] * m[1] + q[8] * m[2]];
                sub(*m, pm)
            })
            .collect();
        for a in 0..6 {
            for b in 0..6 {
                g[a * 6 + b] += dot3(cm[a], cm[b]);
            }
        }
    }
    let (vals, vecs) = sym_eigen(6, &g);
    let top = vals[5].max(1e-300);
    let names = ["slide along x", "slide along y", "slide along z", "spin about x", "spin about y", "spin about z"];
    let mut out = Vec::new();
    for k in 0..6 {
        if vals[k] <= 1e-9 * top || vals[5] <= 0.0 {
            let v = &vecs[k];
            let (mut bi, mut bv) = (0, 0.0);
            for (i, x) in v.iter().enumerate() {
                if x.abs() > bv {
                    bv = x.abs();
                    bi = i;
                }
            }
            if !out.contains(&names[bi].to_string()) {
                out.push(names[bi].to_string());
            }
        }
    }
    if vals[5] <= 0.0 {
        return names.iter().map(|s| s.to_string()).collect();
    }
    out
}

/// A key of all that a mesh or a system is made from.
struct Key([u64; 2]);

impl Key {
    fn new() -> Key {
        Key([0x243f_6a88_85a3_08d3, 0x1319_8a2e_0370_7344])
    }
    fn word(&mut self, x: u64) {
        let mix = |a: u64, k: u64| {
            let m = a as u128 * k as u128;
            (m as u64) ^ (m >> 64) as u64
        };
        self.0 = [
            mix(self.0[0] ^ x, 0x9e37_79b9_7f4a_7c15).wrapping_add(0xa409_3822_299f_31d1),
            mix(self.0[1].rotate_left(29) ^ x, 0xd6e8_feb8_6659_fd93).wrapping_add(0x082e_fa98_ec4e_6c89),
        ];
    }
    fn nums<'a>(&mut self, xs: impl IntoIterator<Item = &'a f64>) {
        xs.into_iter().for_each(|x| self.word(x.to_bits()));
    }
}

/// Meshes made lately, by all they were made from: every load case of a part starts from the same.
/// (Also what could not be meshed.)
#[allow(clippy::type_complexity)]
static MESHES: std::sync::Mutex<Vec<([u64; 2], Result<std::sync::Arc<TetMesh>, MeshError>)>> = std::sync::Mutex::new(Vec::new());

/// Tetrahedra kept in `MESHES` in all (some 30 bytes each).
const MESHES_TETS: usize = 500_000;

/// `tetrahedralize`, or the mesh it gave for the same surface, sizes and caps. The deadline is no
/// part of that: it decides only whether a mesh is finished, never which.
fn mesh_of(problem: &FeaProblem, size: &SizeGrid, opts: &TetMeshOptions) -> Result<std::sync::Arc<TetMesh>, MeshError> {
    let mut key = Key::new();
    key.word(problem.vertices.len() as u64);
    key.nums(problem.vertices.iter().flatten());
    key.word(problem.triangles.len() as u64);
    problem.triangles.iter().flatten().for_each(|&i| key.word(i as u64));
    let SizeGrid { origin, cell, dims, vals } = size;
    key.nums(origin.iter().chain([cell]).chain(vals));
    dims.iter().for_each(|&n| key.word(n as u64));
    if let Some(l) = &problem.options.layer {
        key.nums([&l.t]);
        l.side.iter().for_each(|&t| key.word(t as u64));
    }
    let TetMeshOptions { max_tets, max_rounds, deadline: _, strict_cap, walls, grade, areas } = opts;
    key.nums([walls, grade]);
    areas.iter().for_each(|&a| key.word(a as u64));
    [*max_tets, *max_rounds, *strict_cap as usize].iter().for_each(|&n| key.word(n as u64));

    let kept = || MESHES.lock().unwrap_or_else(|e| e.into_inner());
    crate::pool::once(
        key.0,
        || kept().iter().find(|m| m.0 == key.0).map(|m| m.1.clone()),
        || {
            let made = match &problem.options.layer {
                Some(l) => crate::layer::mesh(&problem.vertices, &problem.triangles, l, size, opts),
                None => tetmesh::tetrahedralize(&problem.vertices, &problem.triangles, size, opts),
            }
            .map(std::sync::Arc::new);
            if !matches!(made, Err(MeshError::Budget { .. })) {
                let mut all = kept();
                all.push((key.0, made.clone()));
                while all.iter().map(|m| m.1.as_ref().map_or(1000, |m| m.tets.len())).sum::<usize>() > MESHES_TETS {
                    drop(all.remove(0));
                }
            }
            made
        },
    )
}

fn meshing(problem: &FeaProblem, deadline: Option<Instant>, max_tets: usize) -> TetMeshOptions {
    TetMeshOptions { max_tets, deadline, strict_cap: true, walls: problem.options.walls, grade: problem.options.grade, areas: areas_of(problem), ..Default::default() }
}

/// What each triangle is of: all that is held or pushed on by the same supports and loads is one area.
/// (Empty: it is all one.)
fn areas_of(problem: &FeaProblem) -> Vec<u32> {
    match &problem.options.areas {
        Some(a) => a.to_vec(),
        None => outlines(&[problem]).to_vec(),
    }
}

/// The areas of all these together, for [`FeaOptions::areas`]: elements end along the rim of what is held or pushed on, so
/// solves of one part under different loads are only of one mesh where each has the rims of all.
pub fn outlines(problems: &[&FeaProblem]) -> std::sync::Arc<Vec<u32>> {
    let Some(first) = problems.first() else { return Default::default() };
    let of = |l: &Load| match l {
        Load::Force { triangles, .. } | Load::Pressure { triangles, .. } | Load::Torque { triangles, .. } => triangles.clone(),
        Load::Point { .. } | Load::Gravity { .. } | Load::Warmth(_) | Load::Pull(_) => Vec::new(),
    };
    let mut on: Vec<Vec<u32>> = vec![Vec::new(); first.triangles.len()];
    for (i, tris) in problems.iter().flat_map(|p| p.supports.iter().map(|s| s.triangles.clone()).chain(p.loads.iter().map(of))).enumerate() {
        // (One that is not there is said where the loads are put on.)
        tris.iter().filter(|t| (**t as usize) < first.triangles.len()).for_each(|&t| on[t as usize].push(i as u32));
    }
    let mut kinds: HashMap<&[u32], u32> = HashMap::default();
    let areas: Vec<u32> = on.iter().map(|o| { let n = kinds.len() as u32; *kinds.entry(o).or_insert(n) }).collect();
    std::sync::Arc::new(if kinds.len() > 1 { areas } else { Vec::new() })
}

/// How many elements a mesh of these sizes has. (It is kept, for solving on it.)
pub(crate) fn tets_of(problem: &FeaProblem, size: &SizeGrid, deadline: Instant) -> Result<usize, FeaError> {
    Ok(mesh_of(problem, size, &meshing(problem, Some(deadline), problem.options.max_tets))?.tets.len())
}

/// [`crate::infill::printed`], kept for the last few: each load case of a part asks for the same.
fn printed_of(mesh: &QuadMesh, core: &crate::infill::Core) -> Option<crate::infill::Printed> {
    #[allow(clippy::type_complexity)]
    static KEPT: std::sync::Mutex<Vec<([u64; 2], Option<crate::infill::Printed>)>> = std::sync::Mutex::new(Vec::new());
    let mut key = Key::new();
    key.word(mesh.tets.len() as u64);
    mesh.tets.iter().for_each(|t| t.chunks_exact(2).for_each(|p| key.word((p[0] as u64) << 32 | p[1] as u64)));
    mesh.boundary.iter().for_each(|f| f.v.chunks_exact(2).for_each(|p| key.word((p[0] as u64) << 32 | p[1] as u64)));
    mesh.curved.iter().for_each(|&c| key.word(c as u64));
    let crate::infill::Core { stiff, fill, up, sides, flats } = core;
    key.nums(mesh.nodes.iter().flatten().chain([stiff, fill, sides, flats]).chain(up));
    let kept = || KEPT.lock().unwrap_or_else(|e| e.into_inner());
    crate::pool::once(
        key.0,
        || kept().iter().find(|k| k.0 == key.0).map(|k| k.1.clone()),
        || {
            let made = crate::infill::printed(mesh, core);
            let mut kept = kept();
            if kept.len() == 4 {
                kept.remove(0);
            }
            kept.push((key.0, made.clone()));
            made
        },
    )
}

/// What the equations of a mesh share however it is held and however stiff it is: load cases are
/// often solved side by side, held in different places, or once warm and once not.
fn kin_of(mesh: &QuadMesh, worth: f64) -> std::sync::Arc<crate::multigrid::Kin> {
    #[allow(clippy::type_complexity)]
    static KIN: std::sync::Mutex<Vec<([u64; 2], usize, std::sync::Arc<crate::multigrid::Kin>)>> = std::sync::Mutex::new(Vec::new());
    const KEPT: usize = 4;
    /// Elements they are of in all, but for the last: some hundreds of bytes each.
    const TETS: usize = 300_000;
    let mut key = Key::new();
    key.word(mesh.tets.len() as u64);
    mesh.tets.iter().for_each(|t| t.chunks_exact(2).for_each(|p| key.word((p[0] as u64) << 32 | p[1] as u64)));
    key.nums(mesh.nodes.iter().flatten());
    key.word(worth.to_bits());
    let mut all = KIN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = all.iter().position(|k| k.0 == key.0) {
        let k = all.remove(i);
        all.push(k);
    } else {
        if all.len() == KEPT {
            all.remove(0);
        }
        all.push((key.0, mesh.tets.len(), Default::default()));
        while all.len() > 1 && all.iter().map(|k| k.1).sum::<usize>() > TETS {
            all.remove(0);
        }
    }
    all[all.len() - 1].2.clone()
}

/// The equations of a mesh held as `proj` says, or those another load case is solving just now:
/// what cases differ in is mostly the load. (Too big to keep once nobody is, but for the last one
/// if it is small: a part's cases are solved one after another.)
pub(crate) fn system_of(mesh: &QuadMesh, d: &[[f64; 6]; 6], proj: &[[f64; 9]], springs: &[(u32, [f64; 9])], threads: usize, worth: f64) -> std::sync::Arc<System> {
    #[allow(clippy::type_complexity)]
    static SYSTEMS: std::sync::Mutex<Vec<([u64; 2], std::sync::Weak<System>)>> = std::sync::Mutex::new(Vec::new());
    let key = system_key(mesh, d, proj, springs, worth);

    static LAST: std::sync::Mutex<Option<std::sync::Arc<System>>> = std::sync::Mutex::new(None);
    /// Some 40 MB.
    const LAST_TETS: usize = 12_000;
    let last = || LAST.lock().unwrap_or_else(|e| e.into_inner());
    let live = || SYSTEMS.lock().unwrap_or_else(|e| e.into_inner());
    crate::pool::once(
        key.0,
        || live().iter().find(|s| s.0 == key.0).and_then(|s| s.1.upgrade()),
        || {
            let made = std::sync::Arc::new(equations_of(mesh, d, proj, springs, threads, worth, &[], false));
            made.prepare();
            let mut all = live();
            all.retain(|s| s.1.strong_count() > 0);
            all.push((key.0, std::sync::Arc::downgrade(&made)));
            if mesh.tets.len() <= LAST_TETS {
                *last() = Some(made.clone());
            }
            made
        },
    )
}

/// All that the equations of a mesh follow from.
fn system_key(mesh: &QuadMesh, d: &[[f64; 6]; 6], proj: &[[f64; 9]], springs: &[(u32, [f64; 9])], worth: f64) -> Key {
    let mut key = Key::new();
    key.word(mesh.tets.len() as u64);
    mesh.tets.iter().for_each(|t| t.chunks_exact(2).for_each(|p| key.word((p[0] as u64) << 32 | p[1] as u64)));
    mesh.curved.iter().for_each(|&c| key.word(c as u64));
    key.nums(mesh.nodes.iter().flatten().chain(d.iter().flatten()).chain(proj.iter().flatten()).chain(springs.iter().flat_map(|s| &s.1)));
    springs.iter().for_each(|s| key.word(s.0 as u64));
    key.word(worth.to_bits());
    key.nums(&mesh.scale);
    key.word(!mesh.through.is_empty() as u64);
    if let Some(p) = &mesh.printed {
        p.walls.iter().for_each(|&w| key.word(w));
        key.word(p.core.stiff.to_bits());
    }
    key
}

/// `last`: nodes left to the end ([`System::seen`]); `changes`: the springs will ([`System::relink`]).
#[allow(clippy::too_many_arguments)]
fn equations_of(mesh: &QuadMesh, d: &[[f64; 6]; 6], proj: &[[f64; 9]], springs: &[(u32, [f64; 9])], threads: usize, worth: f64, last: &[u32], changes: bool) -> System {
    let c = tensor_of(d);
    // Each spring goes with one element of its node.
    let mut sprung: HashMap<u32, Vec<(usize, [f64; 9])>> = HashMap::default();
    if !springs.is_empty() {
        let mut left: HashMap<u32, [f64; 9]> = springs.iter().copied().collect();
        for (e, t) in mesh.tets.iter().enumerate() {
            for (k, v) in t.iter().enumerate().skip(4) {
                if let Some(s) = left.remove(v) {
                    sprung.entry(e as u32).or_default().push((k, s));
                }
            }
        }
    }
    let blocks = |e: usize| {
        let mut el = stiffness(mesh, e, &c);
        for (k, s) in sprung.get(&(e as u32)).into_iter().flatten() {
            // (`curved`: what the corners see of it is worked out from all of it.)
            el.curved = true;
            // (`share`: only so much of a flat element is in the matrix, the rest beside it.)
            let b = &mut el.quadratic[upper_index(10, *k, *k)];
            (0..9).for_each(|t| b[t] += s[t]);
        }
        el
    };
    let kin = last.is_empty().then(|| kin_of(mesh, worth));
    System::new(&Elements { nodes: mesh.nodes.len(), tets: &mesh.tets, blocks: &blocks, free: proj, at: &mesh.nodes, worth, kin: kin.as_deref(), last, changes }, threads)
}

/// (Faces that only push, [`SupportKind::Pushes`], push under all their nodes: [`solve_on`]
/// takes away those that come off.)
pub(crate) fn build_model(problem: &FeaProblem, size: &SizeGrid, mesh_deadline: Option<Instant>, max_tets: usize) -> Result<(Model, std::sync::Arc<TetMesh>), FeaError> {
    if problem.supports.is_empty() {
        return Err(FeaError::NoSupports);
    }
    if problem.loads.is_empty() {
        return Err(FeaError::NoLoads);
    }
    build_model_of(problem, size, mesh_deadline, max_tets, None)
}

/// `one_of_many`: other parts may be all that holds it or pushes it, and how each of its supports grips it: see [`grips_of`].
pub(crate) fn build_model_of(problem: &FeaProblem, size: &SizeGrid, mesh_deadline: Option<Instant>, max_tets: usize, one_of_many: Option<&[f64]>) -> Result<(Model, std::sync::Arc<TetMesh>), FeaError> {
    problem.material.validate().map_err(FeaError::Material)?;
    let ntri = problem.triangles.len();
    for s in &problem.supports {
        if s.triangles.is_empty() || s.triangles.iter().any(|&t| t as usize >= ntri) {
            return Err(FeaError::EmptySet { name: s.name.clone() });
        }
    }
    for l in &problem.loads {
        if let Load::Force { name, triangles, .. } | Load::Pressure { name, triangles, .. } | Load::Torque { name, triangles, .. } = l {
            if triangles.is_empty() || triangles.iter().any(|&t| t as usize >= ntri) {
                return Err(FeaError::EmptySet { name: name.clone() });
            }
        }
    }
    let lin = mesh_of(problem, size, &meshing(problem, mesh_deadline, max_tets))?;
    let mut mesh = QuadMesh::from_linear(&lin);
    let curved = match &problem.options.surface {
        Some(sf) => {
            let facet = |t: u32| { let p = problem.triangles[t as usize].map(|i| problem.vertices[i as usize]); (0..3).map(|k| dist(p[k], p[(k + 1) % 3])).fold(f64::INFINITY, f64::min) };
            curve_to_surface(&mut mesh, sf.0.as_ref(), &facet)
        }
        None => (0, 0),
    };
    mesh.tame();
    mesh.printed = problem.material.core.as_ref().and_then(|c| printed_of(&mesh, c));
    let n = mesh.nodes.len();
    let d = problem.material.stiffness();
    let threads = problem.options.threads;
    if let Some(w) = problem.loads.iter().find_map(|l| if let Load::Warmth(w) = l { Some(w) } else { None }) {
        let warm: Vec<f64> = crate::pool::runs(n, 512, |i| (w.at)(mesh.nodes[i]));
        mesh.grown = warm.iter().map(|t| w.growth * (t - w.from)).collect();
        // (An element as soft as its nodes are on average.)
        mesh.scale = mesh.tets.iter().enumerate().map(|(e, t)| mesh.scale_of(e) * t.iter().map(|&v| (w.stiff)(warm[v as usize])).sum::<f64>().max(1e-3) / 10.0).collect();
    }

    // triangle -> list of support / load ids
    let mut tri_support: Vec<Vec<usize>> = vec![Vec::new(); ntri];
    for (si, s) in problem.supports.iter().enumerate() {
        for &t in &s.triangles {
            tri_support[t as usize].push(si);
        }
    }
    // constraints: accumulate direction outer products per node
    let mut cdir: Vec<[f64; 9]> = vec![[0.0; 9]; n];
    let mut node_support = vec![usize::MAX; n];
    let mut node_dirs: Vec<Vec<(usize, P3)>> = vec![Vec::new(); n];
    let mut support_faces = vec![0usize; problem.supports.len()];
    let mut springs: std::collections::BTreeMap<u32, (usize, [f64; 9])> = Default::default();
    // Held by nothing else, the part stands there: what it presses on also grips it sideways.
    let stands = problem.supports.iter().all(|s| s.kind == SupportKind::Pushes);
    let grip = if !stands || one_of_many.is_some() { 0.0 } else { grip_of(problem, &mesh, &tri_support) };
    for face in &mesh.boundary {
        let (_, nrm, _) = face_area_normal(face, &mesh.nodes);
        for &si in &tri_support[face.source_tri as usize] {
            support_faces[si] += 1;
            if problem.supports[si].kind == SupportKind::Pushes {
                // A uniform pressure on a quadratic face is carried by its middles alone, a
                // third of it each.
                let k = PUSH_STIFFNESS * problem.material.stiffness()[2][2] * face_area_normal(face, &mesh.nodes).0 / 3.0;
                let grip = one_of_many.filter(|_| stands).map_or(grip, |g| g[si]);
                for &v in &face.v[3..] {
                    let on = springs.entry(v).or_insert((si, [0.0; 9]));
                    (0..9).for_each(|t| {
                        let nn = nrm[t / 3] * nrm[t % 3];
                        on.1[t] += k * (nn + grip * (if t % 4 == 0 { 1.0 } else { 0.0 } - nn));
                    });
                }
                continue;
            }
            let dirs: Vec<P3> = match &problem.supports[si].kind {
                SupportKind::Fixed => vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                SupportKind::Slide => vec![nrm],
                SupportKind::Pushes => unreachable!("done above"),
                SupportKind::Directions(ds) => ds.iter().map(|d| unit(*d)).collect(),
            };
            // A sheet held by its rim: by its middle layer in every way, by its skins only along it,
            // so that it can still be as thick as it wants to be (held rigid through its thickness
            // too, it is a fifth too stiff right where it bends the most).
            let rim = problem.supports[si].kind == SupportKind::Fixed && mesh.through.get(face.v[0] as usize).is_some_and(|w| dot3(*w, nrm).abs() < 0.5);
            let middle = |k: usize| k >= 3 && {
                let (a, b) = (face.v[k - 3], face.v[(k - 2) % 3]);
                let e = sub(mesh.nodes[a as usize], mesh.nodes[b as usize]);
                problem.options.layer.as_ref().is_some_and(|l| dot3(e, mesh.through[a as usize]).abs() > 0.5 * l.t)
            };
            for (k, &v) in face.v.iter().enumerate() {
                let v = v as usize;
                let along;
                let dirs = if rim && !middle(k) {
                    let w = mesh.through[v];
                    let a = unit(cross(w, if w[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
                    along = vec![a, cross(w, a)];
                    &along
                } else {
                    &dirs
                };
                if node_support[v] == usize::MAX {
                    node_support[v] = si;
                }
                for dd in dirs {
                    node_dirs[v].push((si, *dd));
                    for a in 0..3 {
                        for b in 0..3 {
                            cdir[v][a * 3 + b] += dd[a] * dd[b];
                        }
                    }
                }
            }
        }
    }
    for (si, &cnt) in support_faces.iter().enumerate() {
        if cnt == 0 {
            return Err(FeaError::EmptySet { name: problem.supports[si].name.clone() });
        }
    }
    let mut proj = vec![[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]; n];
    for v in 0..n {
        if node_support[v] == usize::MAX {
            continue;
        }
        let (vals, vecs) = sym_eigen(3, &cdir[v]);
        let top = vals[2].max(1e-300);
        let mut p = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        for k in 0..3 {
            // directions with a meaningful share of the constraint are held
            if vals[k] > 1e-3 * top {
                let e = &vecs[k];
                for a in 0..3 {
                    for b in 0..3 {
                        p[a * 3 + b] -= e[a] * e[b];
                    }
                }
            }
        }
        // clean tiny values
        for x in p.iter_mut() {
            if x.abs() < 1e-14 {
                *x = 0.0;
            }
        }
        proj[v] = p;
    }
    // (A node something else holds needs no spring.)
    springs.retain(|&v, on| {
        let alone = node_support[v as usize] == usize::MAX;
        if alone {
            node_support[v as usize] = on.0;
        }
        alone
    });
    let springs: Vec<(u32, [f64; 9])> = springs.into_iter().map(|(v, on)| (v, on.1)).collect();
    let free = if stands || one_of_many.is_some() { Vec::new() } else { free_rigid_motions(&mesh.nodes, &proj) };
    if !free.is_empty() {
        return Err(FeaError::NotHeld { free });
    }

    // loads
    let mut f = vec![0.0; 3 * n];
    let mut applied_total = [0.0; 3];
    let mut applied_size = 0.0;
    let mut tri_loads: Vec<Vec<usize>> = vec![Vec::new(); ntri];
    for (li, l) in problem.loads.iter().enumerate() {
        if let Load::Force { triangles, .. } | Load::Pressure { triangles, .. } | Load::Torque { triangles, .. } = l {
            for &t in triangles {
                tri_loads[t as usize].push(li);
            }
        }
    }
    let mut load_area = vec![0.0; problem.loads.len()];
    for face in &mesh.boundary {
        let (a, _, _) = face_area_normal(face, &mesh.nodes);
        for &li in &tri_loads[face.source_tri as usize] {
            load_area[li] += a;
        }
    }
    for (li, l) in problem.loads.iter().enumerate() {
        match l {
            Load::Force { name, force, .. } => {
                if load_area[li] <= 0.0 {
                    return Err(FeaError::EmptySet { name: name.clone() });
                }
                let on: Vec<(&Face6, f64, f64)> = mesh
                    .boundary
                    .iter()
                    .filter(|face| tri_loads[face.source_tri as usize].contains(&li))
                    .map(|face| { let (a, n, _) = face_area_normal(face, &mesh.nodes); (face, a, -dot3(n, *force) / norm(*force).max(1e-300)) })
                    .collect();
                let pushed: f64 = on.iter().map(|x| x.1 * x.2.max(0.0)).sum();
                if both_ways(on.iter().map(|x| (x.1, x.2))) {
                    // Square to the face, as a smooth pin presses; what that leaves over sideways (a bore
                    // open on one side) is taken up by all of it.
                    let k = norm(*force) / on.iter().map(|x| x.1 * x.2.max(0.0).powi(2)).sum::<f64>();
                    let press = |x: &(&Face6, f64, f64)| scale(face_area_normal(x.0, &mesh.nodes).1, -k * x.2);
                    let on: Vec<_> = on.into_iter().filter(|x| x.2 > 0.0).collect();
                    let left = sub(*force, on.iter().fold([0.0; 3], |t, x| add(t, scale(press(x), x.1))));
                    on.iter().for_each(|x| add_traction(&mut f, x.0, &mesh.nodes, add(press(x), scale(left, x.2 / pushed))));
                } else {
                    let t = scale(*force, 1.0 / load_area[li]);
                    on.iter().for_each(|x| add_traction(&mut f, x.0, &mesh.nodes, t));
                }
                applied_total = add(applied_total, *force);
                applied_size += norm(*force);
            }
            Load::Pressure { name, pressure, .. } => {
                if load_area[li] <= 0.0 {
                    return Err(FeaError::EmptySet { name: name.clone() });
                }
                for face in &mesh.boundary {
                    if tri_loads[face.source_tri as usize].contains(&li) {
                        let (a, nrm, _) = face_area_normal(face, &mesh.nodes);
                        let t = scale(nrm, -pressure);
                        add_traction(&mut f, face, &mesh.nodes, t);
                        applied_total = add(applied_total, scale(t, a));
                        applied_size += norm(t) * a;
                    }
                }
            }
            Load::Torque { name, torque, .. } => {
                let on: Vec<(u32, f64)> = mesh.boundary.iter().filter(|face| tri_loads[face.source_tri as usize].contains(&li)).flat_map(|face| { let a = face_area_normal(face, &mesh.nodes).0 / 3.0; [3, 4, 5].map(|k| (face.v[k], a)) }).collect();
                if on.is_empty() || load_area[li] <= 0.0 {
                    return Err(FeaError::EmptySet { name: name.clone() });
                }
                let mid = scale(on.iter().fold([0.0; 3], |s, &(v, a)| add(s, scale(mesh.nodes[v as usize], a))), 1.0 / load_area[li]);
                let turn = scale3(&inertia(on.iter().map(|&(v, a)| (sub(mesh.nodes[v as usize], mid), a))), *torque);
                for (v, a) in on {
                    let push = scale(cross(turn, sub(mesh.nodes[v as usize], mid)), a);
                    (0..3).for_each(|k| f[3 * v as usize + k] += push[k]);
                    applied_size += norm(push);
                }
            }
            Load::Point { point, force, radius, over, .. } => {
                // spread over boundary faces near the point
                // (Of a face whose middle is in the air, over that face alone: what lies nearer under it is not what was named.
                // A push at the tops of four posts went on the plate they stand on, and 183 MPa passed as 3.)
                let named: std::collections::HashSet<u32> = over.iter().copied().collect();
                let mut faces: Vec<(usize, f64, f64)> = Vec::new(); // (face, area, distance)
                for (fi, face) in mesh.boundary.iter().enumerate().filter(|x| named.is_empty() || named.contains(&x.1.source_tri)) {
                    let (a, _, cen) = face_area_normal(face, &mesh.nodes);
                    faces.push((fi, a, dist(cen, *point)));
                }
                if faces.is_empty() {
                    return Err(FeaError::EmptySet { name: l.name().to_string() });
                }
                let mean = faces.iter().map(|x| x.1.sqrt()).sum::<f64>() / faces.len() as f64;
                let mut by_node: HashMap<u32, Vec<usize>> = HashMap::default();
                for (k, &(fi, ..)) in faces.iter().enumerate() {
                    for &v in &mesh.boundary[fi].v[..3] {
                        by_node.entry(v).or_default().push(k);
                    }
                }
                // Those of `faces` that hang together with `k`, through such as `may`.
                let joined = |k: usize, may: &dyn Fn(usize) -> bool, had: &mut Vec<bool>| {
                    let (mut out, mut stack) = (vec![k], vec![k]);
                    had[k] = true;
                    while let Some(k) = stack.pop() {
                        for &v in &mesh.boundary[faces[k].0].v[..3] {
                            for &j in &by_node[&v] {
                                if !had[j] && may(j) {
                                    had[j] = true;
                                    out.push(j);
                                    stack.push(j);
                                }
                            }
                        }
                    }
                    out
                };
                // (In the middle of a hole there is nothing to push on: what goes through it pushes all round
                // its rim, not on the one spot of it that happens to be nearest.)
                let within = |of: &[usize]| -> (usize, f64) {
                    let near = of.iter().copied().min_by(|&a, &b| faces[a].2.total_cmp(&faces[b].2)).expect("one at the least");
                    let h_local = (2.0 * faces[near].1).sqrt().max(mean * 0.5);
                    let r = radius.unwrap_or(1.5 * h_local);
                    (near, r.max(faces[near].2 + 0.5 * r))
                };
                let mut chosen: Vec<(usize, f64)> = Vec::new();
                if named.is_empty() {
                    // only the faces joined to the nearest one within the patch: a patch wider than a
                    // thin prong must not reach across a slot onto the next one
                    let (near, r) = within(&(0..faces.len()).collect::<Vec<_>>());
                    let on = joined(near, &|j| faces[j].2 <= r, &mut vec![false; faces.len()]);
                    chosen.extend(on.into_iter().map(|k| (faces[k].0, faces[k].1)));
                } else {
                    let mut had = vec![false; faces.len()];
                    let mut pieces: Vec<Vec<usize>> = Vec::new();
                    for k in 0..faces.len() {
                        if !had[k] {
                            pieces.push(joined(k, &|_| true, &mut had));
                        }
                    }
                    // Round the hole its middle is in, or on both sides of the groove: as far out as it takes to have some of it all
                    // round. But what is put across several pieces, as the prongs of a fork, or on a U, whose middle is as far from
                    // it as most of it is, rests on all of each, as it does with `on`: a thin one further off has its share. (Which
                    // was nearest hung on the mesh, and the same fork bent 0.6 mm at one prong or 0.17; a U with the push on its web
                    // alone bent a sixth of what it does. All of a beam with a hole beside its middle had half its stress.)
                    let all: Vec<usize> = (0..faces.len()).collect();
                    let (near, r) = within(&all);
                    let at = |r: f64| faces.iter().filter(move |x| x.2 <= r).map(|x| face_area_normal(&mesh.boundary[x.0], &mesh.nodes));
                    let far = faces.iter().map(|x| x.2).fold(0.0, f64::max);
                    let r = if pieces.len() == 1 && all_round(*point, at(r)) {
                        r
                    } else {
                        let mut out: Vec<f64> = faces.iter().map(|x| x.2).filter(|&d| d > faces[near].2).collect();
                        out.sort_by(f64::total_cmp);
                        let k = out.partition_point(|&d| !all_round(*point, at(d)));
                        let round = out.get(k).copied().unwrap_or(far);
                        if far > FAR * round { round + (r - faces[near].2) } else { f64::INFINITY }
                    };
                    chosen.extend(faces.iter().filter(|x| x.2 <= r).map(|x| (x.0, x.1)));
                }
                // (Added up in one order, whichever way they were found.)
                chosen.sort_unstable_by_key(|x| x.0);
                let area: f64 = chosen.iter().map(|x| x.1).sum();
                let t = scale(*force, 1.0 / area);
                let mut own = vec![0.0; f.len()];
                for &(fi, _) in &chosen {
                    add_traction(&mut own, &mesh.boundary[fi], &mesh.nodes, t);
                }
                // The middle of the patch is not quite the point: it turns the part as the force there does.
                let on: Vec<(u32, f64)> = chosen.iter().flat_map(|&(fi, a)| { let v = mesh.boundary[fi].v; [v[3], v[4], v[5]].map(|v| (v, a / 3.0)) }).collect();
                let turned = own.chunks_exact(3).zip(&mesh.nodes).fold([0.0; 3], |s, (f, x)| add(s, cross(sub(*x, *point), [f[0], f[1], f[2]])));
                let mid = scale(on.iter().fold([0.0; 3], |s, &(v, a)| add(s, scale(mesh.nodes[v as usize], a))), 1.0 / area);
                let back = scale3(&inertia(on.iter().map(|&(v, a)| (sub(mesh.nodes[v as usize], mid), a))), scale(turned, -1.0));
                for (v, a) in on {
                    let push = scale(cross(back, sub(mesh.nodes[v as usize], mid)), a);
                    (0..3).for_each(|k| own[3 * v as usize + k] += push[k]);
                }
                f.iter_mut().zip(&own).for_each(|(f, o)| *f += o);
                applied_total = add(applied_total, *force);
                applied_size += norm(*force);
            }
            // What would hold the growth back, let go: it pushes on each node.
            Load::Warmth(_) => {
                let mut own = vec![0.0; f.len()];
                grow(&mesh, &d, &mut own);
                applied_size += own.chunks_exact(3).map(|c| norm([c[0], c[1], c[2]])).sum::<f64>();
                f.iter_mut().zip(&own).for_each(|(f, o)| *f += o);
            }
            Load::Pull(p) => {
                let mass = crate::modal::Mass::new(&mesh, problem.material.density, crate::modal::on_nodes(&mesh, &p.carried));
                let pulls: Vec<f64> = mesh.nodes.iter().flat_map(|&x| (p.at)(x)).collect();
                let mut own = vec![0.0; f.len()];
                mass.mul(&pulls, &mut own);
                // (kg mm/s2 is a thousandth of a newton.)
                own.iter_mut().for_each(|x| *x *= 1e-3);
                let all = own.chunks_exact(3).fold([0.0; 3], |s, c| add(s, [c[0], c[1], c[2]]));
                applied_total = add(applied_total, all);
                applied_size += own.chunks_exact(3).map(|c| norm([c[0], c[1], c[2]])).sum::<f64>();
                f.iter_mut().zip(&own).for_each(|(f, o)| *f += o);
            }
            Load::Gravity { g } => {
                // body force per volume: rho [kg/m^3] * 1e-9 [m^3/mm^3] * g * G0 [m/s^2] = N/mm^3
                let b = scale(*g, problem.material.density * 1e-9 * G0);
                for e in 0..mesh.tets.len() {
                    let part = mesh.printed.as_ref().map_or(1.0, |p| p.weight(e));
                    let (by, vol) = mesh.shares(e);
                    let vol = vol * part;
                    for (v, w) in mesh.tets[e].iter().zip(by) {
                        for dd in 0..3 {
                            f[3 * *v as usize + dd] += part * w * b[dd];
                        }
                    }
                    applied_total = add(applied_total, scale(b, vol));
                    applied_size += norm(b) * vol;
                }
            }
        }
    }

    // stiffness
    let f_full = f.clone();
    // project the load
    for v in 0..n {
        let p = &proj[v];
        if sparse::is_identity(p) {
            continue;
        }
        let x = [f[3 * v], f[3 * v + 1], f[3 * v + 2]];
        for a in 0..3 {
            f[3 * v + a] = p[a * 3] * x[0] + p[a * 3 + 1] * x[1] + p[a * 3 + 2] * x[2];
        }
    }
    let worth = if !mesh.through.is_empty() { worth::LAYER } else if lin.stats.poor_tets > 0 { worth::POOR } else { worth::ONCE };
    Ok((Model { mesh, d, proj, node_support, springs, node_dirs, f, f_full, equations: Default::default(), worth, threads, applied_total, applied_size, curved }, lin))
}

// ---------------------------------------------------------------------------------------
// Results

/// A peak value and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    pub value: f64,
    pub at: P3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub support: String,
    /// Force the support exerts on the part (N).
    pub force: P3,
}

#[derive(Clone, Debug, Default)]
pub struct FeaStats {
    pub tets: usize,
    pub nodes: usize,
    pub dofs: usize,
    pub cg_iterations: usize,
    pub cg_residual: f64,
    pub min_dihedral_deg: f64,
    /// Elements curved onto the exact surface (when `FeaOptions::surface` was given), and
    /// boundary elements held short of it so they do not fold.
    pub curved_tets: usize,
    pub straight_tets: usize,
    pub refinements: usize,
    pub mesh_time: Duration,
    pub solve_time: Duration,
    pub total_time: Duration,
}

#[derive(Clone, Debug)]
pub struct FeaResult {
    pub mesh: QuadMesh,
    /// Displacement per mesh node (mm).
    pub displacement: Vec<P3>,
    /// Recovered (nodal-averaged) stress per node, Voigt order xx, yy, zz, yz, xz, xy (MPa).
    pub stress: Vec<[f64; 6]>,
    pub von_mises: Vec<f64>,
    /// Per node: at the rim of what holds the part, where that has no finite value.
    pub at_rims: Vec<bool>,
    /// Per node: at a sharp inside edge, a joint's edge or a rim of what holds the part. The stress has no
    /// finite value there, so it does not count on its own.
    pub at_spikes: Vec<bool>,
    pub max_displacement: Peak,
    pub max_von_mises: Peak,
    /// When the peak sits on a sharp inside edge or under a point load (singular points), the
    /// peak elsewhere; the number to compare with a strength. None when the peak is at neither.
    /// The principal and layer-tension peaks are then taken over the same nodes.
    pub max_von_mises_away_from_sharp_edges: Option<Peak>,
    /// That is less than the most there is, as pins press on it: what pulls counts there, and how hard it is pressed.
    pub by_its_strips: bool,
    /// Judged by what goes sideways through a flat spot it is held, pressed or glued at, as a whole: that is the stress told, at the middle of it.
    pub by_its_patch: bool,
    /// The point load the peak sits under (its name): the peak is then the stress under the
    /// patch the load was spread over (set by the patch's size, not by the part).
    pub peak_under_point_load: Option<String>,
    /// The radius (mm) of the patch that point load was spread over.
    pub point_load_radius: Option<f64>,
    /// Largest tensile principal stress.
    pub max_principal: Peak,
    /// Most compressive principal stress (negative).
    pub min_principal: Peak,
    /// Transversely isotropic materials: largest tension across layers (normal stress along
    /// the material axis).
    pub max_layer_tension: Option<Peak>,
    /// The most each way of [`FeaOptions::parts`].
    pub ways: Option<[Peak; 3]>,
    /// Where the material is nearest what it holds ([`FeaOptions::weak`]): the stress there as if it held its
    /// best, and what that is a figure of.
    pub weakest: Option<(Peak, [f64; 6])>,
    /// What counts of it after many loads ([`FeaOptions::lasts`]).
    pub lasts: Option<Peak>,
    /// The stresses that what the part is judged by and `lasts` are figures of.
    pub of: ([f64; 6], [f64; 6]),
    /// How deep `max_von_mises_away_from_sharp_edges` was read, where it is no spot of the surface.
    pub carried_to: Option<f64>,
    /// What it is at the edge of a held stretch of a face that goes on past it, where there is one: as much or less.
    pub at_a_stretch: Option<f64>,
    pub reactions: Vec<Reaction>,
    /// Sum of all applied loads (N).
    pub applied_total: P3,
    /// How what pushes on it turns it, about the origin, N·mm.
    pub applied_turn: P3,
    /// Their sizes added up (N): more than the size of their sum where some cancel out.
    pub applied_size: f64,
    /// Estimated relative error of the stress field (energy-like, 0..1).
    pub error_estimate: f64,
    /// Relative change of the peak von Mises stress in the last refinement, if any.
    pub peak_change: Option<f64>,
    /// The same of what repeated loads are judged by alone ([`FeaResult::lasts`]), and whether it settled: it may have
    /// where what one load is judged by goes on moving.
    pub lasts_change: Option<(f64, bool)>,
    /// The same of how far it moves.
    pub movement_change: Option<f64>,
    /// The solve converged and (if adaptive) the peak settled within tolerance.
    pub converged: bool,
    /// How small its elements were asked to be.
    pub sizes: std::sync::Arc<SizeGrid>,
    /// The peak keeps rising under refinement (likely a sharp inside corner).
    pub singular_peak: bool,
    pub notes: Vec<String>,
    pub stats: FeaStats,
    /// Per-element raw stress at the 4 Gauss points (used by buckling and refinement).
    pub(crate) elem_stress: Vec<[[f64; 6]; 4]>,
}

fn fmt_p(p: P3) -> String {
    format!("({:.1}, {:.1}, {:.1})", p[0], p[1], p[2])
}

impl FeaResult {
    /// What it takes of memory, near enough.
    pub fn bytes(&self) -> usize {
        self.mesh.bytes() + 80 * self.stress.len() + 192 * self.elem_stress.len()
    }

    /// Without what only the solve itself needed: what is left is what it is shown with.
    pub fn lean(mut self) -> FeaResult {
        self.elem_stress = Vec::new();
        self
    }

    /// By how much of itself it is squeezed where it takes its loads: how far each bit gives, counted for it where the bit is
    /// pressed and against it where it is pulled, the mean over the part by the work each does. Of a post, or a block pressed on a
    /// strip of its top, what is under the push gives by; of what only bends, next to nothing, as one side is pressed by as much
    /// as the other is pulled.
    pub fn squeeze(&self) -> f64 {
        let (mut sum, mut all) = (0.0, 0.0);
        for t in &self.mesh.tets {
            let x: [P3; 4] = std::array::from_fn(|k| self.mesh.nodes[t[k] as usize]);
            let v = crate::tetmesh::tet_volume(x[0], x[1], x[2], x[3]);
            if !(v.abs() > 0.0) {
                continue;
            }
            let from = |k: usize| sub(x[k], x[0]);
            let faces = [cross(from(2), from(3)), cross(from(3), from(1)), cross(from(1), from(2))].map(|n| n.map(|c| c / (6.0 * v)));
            let u: [P3; 4] = std::array::from_fn(|k| self.displacement[t[k] as usize]);
            let g = |a: usize, b: usize| (0..3).map(|k| (u[k + 1][a] - u[0][a]) * faces[k][b]).sum::<f64>();
            let s: [f64; 6] = std::array::from_fn(|c| (0..4).map(|k| self.stress[t[k] as usize][c]).sum::<f64>() / 4.0);
            let work = s[0] * g(0, 0) + s[1] * g(1, 1) + s[2] * g(2, 2) + s[3] * (g(1, 2) + g(2, 1)) + s[4] * (g(0, 2) + g(2, 0)) + s[5] * (g(0, 1) + g(1, 0));
            let vm = von_mises(&s);
            if !(work > 0.0 && vm > 0.0) {
                continue;
            }
            let pressed = (-(s[0] + s[1] + s[2]) / vm).clamp(-1.0, 1.0);
            sum += v.abs() * work * pressed * work / vm;
            all += v.abs() * work;
        }
        sum / all.max(1e-300)
    }

    /// What the same loads do at `k` times their size.
    pub fn times(&self, k: f64) -> FeaResult {
        let p3 = |v: P3| v.map(|x| x * k);
        let s6 = |s: [f64; 6]| s.map(|x| x * k);
        let peak = |p: Peak| Peak { value: p.value * k, at: p.at };
        FeaResult {
            displacement: self.displacement.iter().map(|d| p3(*d)).collect(),
            stress: self.stress.iter().map(|s| s6(*s)).collect(),
            von_mises: self.von_mises.iter().map(|x| x * k).collect(),
            max_displacement: peak(self.max_displacement),
            max_von_mises: peak(self.max_von_mises),
            max_von_mises_away_from_sharp_edges: self.max_von_mises_away_from_sharp_edges.map(peak),
            by_its_strips: self.by_its_strips,
            by_its_patch: self.by_its_patch,
            max_principal: peak(self.max_principal),
            min_principal: peak(self.min_principal),
            max_layer_tension: self.max_layer_tension.map(peak),
            ways: self.ways.map(|w| w.map(peak)),
            weakest: self.weakest.map(|(p, s)| (peak(p), s6(s))),
            lasts: self.lasts.map(peak),
            of: (s6(self.of.0), s6(self.of.1)),
            reactions: self.reactions.iter().map(|r| Reaction { support: r.support.clone(), force: p3(r.force) }).collect(),
            applied_total: p3(self.applied_total),
            applied_turn: p3(self.applied_turn),
            applied_size: self.applied_size * k,
            elem_stress: self.elem_stress.iter().map(|e| e.map(s6)).collect(),
            ..self.clone()
        }
    }

    /// By how much the reactions fail to balance the loads, as a share of the loads' sizes (their
    /// sum may be nothing: the two forces of a twist, the pressure in a closed vessel).
    pub fn imbalance(&self) -> f64 {
        let rsum = self.reactions.iter().fold([0.0; 3], |a, r| add(a, r.force));
        norm(add(rsum, self.applied_total)) / self.applied_size.max(1e-300)
    }
    /// Why this answers nothing, if it does not: the equations not solved, or not in balance.
    pub fn unsound(&self) -> Option<String> {
        if self.stats.cg_residual > SOLVED_TO {
            return Some(format!("its equations are solved only to {:.1e} of the loads", self.stats.cg_residual));
        }
        let off = self.imbalance();
        (off > BALANCED_TO).then(|| format!("what holds it pushes back with {:.1}% more or less than what pushes on it", 100.0 * off))
    }
    /// Agent-readable lines for the digest.
    pub fn summary(&self) -> Vec<String> {
        let mut out = Vec::new();
        out.push(format!(
            "max von Mises stress {:.3} MPa at {}{}",
            self.max_von_mises.value,
            fmt_p(self.max_von_mises.at),
            match (self.singular_peak, &self.peak_under_point_load) {
                (true, _) => " (on a sharp inside edge: no finite value, see warning)",
                (false, Some(_)) => " (under a point load: set by how it is spread, see note)",
                _ => "",
            }
        ));
        out.push(format!("max displacement {:.4} mm at {}", self.max_displacement.value, fmt_p(self.max_displacement.at)));
        out.push(format!(
            "principal stress: tension {:.3} MPa at {}, compression {:.3} MPa at {}",
            self.max_principal.value,
            fmt_p(self.max_principal.at),
            self.min_principal.value,
            fmt_p(self.min_principal.at)
        ));
        if let Some(lt) = self.max_layer_tension {
            out.push(format!("max tension across layers {:.3} MPa at {}", lt.value, fmt_p(lt.at)));
        }
        for r in &self.reactions {
            out.push(format!("reaction at {}: ({:.3}, {:.3}, {:.3}) N", r.support, r.force[0], r.force[1], r.force[2]));
        }
        out.push(format!(
            "mesh {} quadratic tets ({} nodes), {} refinement(s), estimated stress error {:.1}%{}, {:.0} ms",
            self.stats.tets,
            self.stats.nodes,
            self.stats.refinements,
            self.error_estimate * 100.0,
            match self.peak_change {
                Some(c) => format!(", peak changed {:.1}% in the last refinement", c * 100.0),
                None => String::new(),
            },
            self.stats.total_time.as_secs_f64() * 1000.0
        ));
        out.extend(self.notes.iter().cloned());
        out
    }

    /// Locate the element containing p and its barycentric coordinates.
    fn locate(&self, p: P3) -> Option<(usize, [f64; 4])> {
        let mut best: Option<(usize, [f64; 4], f64)> = None;
        for (e, _) in self.mesh.tets.iter().enumerate() {
            let c = self.mesh.corner_points(e);
            let (gl, _) = bary_gradients(&c);
            let mut l = [0.0; 4];
            for i in 1..4 {
                l[i] = dot3(gl[i], sub(p, c[0]));
            }
            l[0] = 1.0 - l[1] - l[2] - l[3];
            let m = l.iter().copied().fold(f64::INFINITY, f64::min);
            if m >= -1e-9 {
                return Some((e, l));
            }
            if best.as_ref().is_none_or(|b| m > b.2) {
                best = Some((e, l, m));
            }
        }
        best.filter(|b| b.2 > -0.05).map(|b| (b.0, b.1))
    }

    /// Displacement at any point inside the part (quadratic interpolation).
    pub fn displacement_at(&self, p: P3) -> Option<P3> {
        let (e, l) = self.locate(p)?;
        let n = shape_values(l);
        let t = &self.mesh.tets[e];
        let mut u = [0.0; 3];
        for a in 0..10 {
            u = add(u, scale(self.displacement[t[a] as usize], n[a]));
        }
        Some(u)
    }

    /// Recovered stress at any point inside the part (quadratic interpolation of nodal values).
    pub fn stress_at(&self, p: P3) -> Option<[f64; 6]> {
        let (e, l) = self.locate(p)?;
        let n = shape_values(l);
        let t = &self.mesh.tets[e];
        let mut s = [0.0; 6];
        for a in 0..10 {
            for k in 0..6 {
                s[k] += n[a] * self.stress[t[a] as usize][k];
            }
        }
        Some(s)
    }

    /// Raw element stress (not averaged) at a point.
    pub fn element_stress_at(&self, p: P3) -> Option<[f64; 6]> {
        let (e, l) = self.locate(p)?;
        Some(stress_at_bary(&self.elem_stress[e], l))
    }
}

/// Element stresses at the 4 Gauss points, in parallel.
pub(crate) fn element_stresses(mesh: &QuadMesh, d: &[[f64; 6]; 6], u: &[P3], threads: usize) -> Vec<[[f64; 6]; 4]> {
    let ne = mesh.tets.len();
    let mut out = vec![[[0.0; 6]; 4]; ne];
    let nt = sparse::threads_for(ne, threads);
    let chunk = ne.div_ceil(nt.max(1)).max(1);
    std::thread::scope(|s| {
        for (ci, part) in out.chunks_mut(chunk).enumerate() {
            s.spawn(move || {
                for (k, slot) in part.iter_mut().enumerate() {
                    let e = ci * chunk + k;
                    let t = &mesh.tets[e];
                    let ue: [P3; 10] = std::array::from_fn(|a| u[t[a] as usize]);
                    let scale = mesh.scale_of(e);
                    // Nothing presses a sheet from both sides: it is as thick as it wants to be,
                    // also where it is held. (By how a strain through it goes over in stress.)
                    let free = (!mesh.through.is_empty()).then(|| {
                        let w = unit(t[..4].iter().fold([0.0; 3], |s, &v| add(s, mesh.through[v as usize])));
                        let n = [w[0] * w[0], w[1] * w[1], w[2] * w[2], w[1] * w[2], w[0] * w[2], w[0] * w[1]];
                        let to = mat6_vec(d, &std::array::from_fn(|k| if k < 3 { n[k] } else { 2.0 * n[k] }));
                        let out = move |s: &[f64; 6]| (0..6).map(|k| if k < 3 { n[k] * s[k] } else { 2.0 * n[k] * s[k] }).sum::<f64>();
                        let own = out(&to);
                        move |s: &mut [f64; 6]| {
                            let by = out(s) / own;
                            (0..6).for_each(|k| s[k] -= by * to[k]);
                        }
                    });
                    let stress = |l: [f64; 4], mut strain: [f64; 6]| {
                        if !mesh.grown.is_empty() {
                            let free: f64 = shape_values(l).iter().zip(t).map(|(n, &v)| n * mesh.grown[v as usize]).sum();
                            (0..3).for_each(|k| strain[k] -= free);
                        }
                        let mut s = mat6_vec(d, &strain);
                        if scale != 1.0 {
                            s.iter_mut().for_each(|v| *v *= scale);
                        }
                        if let Some(free) = &free {
                            free(&mut s);
                        }
                        s
                    };
                    if mesh.curved.get(e) == Some(&true) {
                        let x: [P3; 10] = std::array::from_fn(|a| mesh.nodes[t[a] as usize]);
                        for (g, l) in GAUSS4.iter().enumerate() {
                            slot[g] = stress(*l, strain_of(&iso_gradients(&x, *l).0, &ue));
                        }
                        continue;
                    }
                    let c = mesh.corner_points(e);
                    let (gl, _) = bary_gradients(&c);
                    for (g, l) in GAUSS4.iter().enumerate() {
                        slot[g] = stress(*l, strain_at(&gl, *l, &ue));
                    }
                }
            });
        }
    });
    out
}

/// Where the mesher filled a nick far smaller than the facets round it (thousandths of a
/// millimetre beside a hole's rim), the stress is of that nick and not of the part: many times
/// too high, and gone on a mesh a hair different. There it is what a patch as wide as a small
/// element carries. (A small round has small facets, and small elements belong there.)
fn calm(problem: &FeaProblem, size: &SizeGrid, mesh: &QuadMesh, es: &[[[f64; 6]; 4]], stress: &mut [[f64; 6]]) {
    const LEAST: f64 = 0.15;
    // (Far smaller than it was asked to mesh there, too: where the peak was meshed finer on
    // purpose, as at a clamp's rim, small elements are right.)
    const ASKED: f64 = 0.2;
    let n = mesh.nodes.len();
    // How small elements at a node may be: by the shortest side of the facets it is on.
    let mut least = vec![f64::INFINITY; n];
    for f in &mesh.boundary {
        let c = problem.triangles[f.source_tri as usize].map(|i| problem.vertices[i as usize]);
        let l = LEAST * (0..3).map(|k| dist(c[k], c[(k + 1) % 3])).fold(f64::INFINITY, f64::min);
        for &v in &f.v {
            least[v as usize] = least[v as usize].min(l).min(ASKED * size.at(mesh.nodes[v as usize]));
        }
    }
    let mut widest = vec![0.0f64; n];
    for (e, t) in mesh.tets.iter().enumerate() {
        let c = mesh.corner_points(e);
        let l = (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).map(|(i, j)| dist(c[i], c[j])).fold(0.0, f64::max);
        for &v in t {
            widest[v as usize] = widest[v as usize].max(l);
        }
    }
    let small = |i: usize| least[i].is_finite() && widest[i] < least[i];
    if !(0..n).any(small) {
        return;
    }
    // (Those inside the part beside them go by the same.)
    let on = least.clone();
    for t in &mesh.tets {
        let l = t.iter().map(|&v| v as usize).filter(|&v| on[v].is_finite() && widest[v] < on[v]).map(|v| on[v]).fold(f64::INFINITY, f64::min);
        for &v in t {
            if on[v as usize] == f64::INFINITY {
                least[v as usize] = least[v as usize].min(l);
            }
        }
    }
    let mut at: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (e, t) in mesh.tets.iter().enumerate() {
        for &v in t {
            at[v as usize].push(e as u32);
        }
    }
    for i in (0..n).filter(|&i| least[i].is_finite() && widest[i] < least[i]) {
        // Elements round it, ring by ring, until they are as much as one that size.
        let enough = least[i].powi(3) / 8.5;
        let (mut had, mut ring, mut vol, mut sum): (std::collections::BTreeSet<u32>, Vec<u32>, f64, [f64; 6]) = (Default::default(), vec![i as u32], 0.0, [0.0; 6]);
        while vol < enough && !ring.is_empty() && had.len() < 4000 {
            let mut new: Vec<u32> = ring.iter().flat_map(|&v| at[v as usize].iter().copied()).filter(|e| !had.contains(e)).collect();
            new.sort_unstable();
            new.dedup();
            ring.clear();
            for e in new {
                had.insert(e);
                let w = mesh.shares(e as usize).1;
                vol += w;
                for g in &es[e as usize] {
                    (0..6).for_each(|k| sum[k] += 0.25 * w * g[k]);
                }
                ring.extend(&mesh.tets[e as usize]);
            }
            ring.sort_unstable();
            ring.dedup();
        }
        if vol > 0.0 {
            stress[i] = sum.map(|x| x / vol);
        }
    }
}

/// How a material with a grain or plies takes a stress: what of it counts each way, on its own.
#[derive(Clone)]
pub struct PartsRef(pub std::sync::Arc<dyn Fn(&[f64; 6]) -> [f64; 3] + Send + Sync>);

impl std::fmt::Debug for PartsRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PartsRef")
    }
}

/// How much of its best a material holds where it is stressed so.
#[derive(Clone)]
pub struct WeakRef(pub std::sync::Arc<dyn Fn(&[f64; 6]) -> f64 + Send + Sync>);

impl std::fmt::Debug for WeakRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WeakRef")
    }
}

/// A spot stressed this much of the peak may be the next mesh's.
pub(crate) const HOT: f64 = 0.8;
/// What moves by less than this share of itself on a finer mesh does not move.
const STILL: f64 = 0.001;

/// What a solve is judged by, all of it read the same way ([`Judge`]).
#[derive(Clone)]
pub(crate) struct Figures {
    pub vm: Found,
    p1: Peak,
    p3: Peak,
    /// Across the layers.
    lt: Option<Found>,
    /// By the stress over what of its best the material holds there ([`FeaOptions::weak`]).
    weak: Option<Found>,
    /// Each way of [`FeaOptions::parts`].
    ways: Option<[Found; 3]>,
    /// By the depth that breaks after many loads ([`FeaOptions::lasts`]).
    last: Option<Found>,
}

impl Figures {
    pub(crate) fn read(judge: &Judge, problem: &FeaProblem, mesh: &QuadMesh, stress: &[[f64; 6]], own: &[[[f64; 6]; 4]]) -> Figures {
        Figures::read_under(judge, problem, mesh, stress, own, &Default::default()).0
    }

    /// The same with the feet of the part, where what `gives` counts for less.
    fn read_under(judge: &Judge, problem: &FeaProblem, mesh: &QuadMesh, stress: &[[f64; 6]], own: &[[[f64; 6]; 4]], gives: &crate::judge::Gives) -> (Figures, Feet) {
        let axis = problem.material.axis();
        let pull = |s: &[f64; 6]| axis.map_or(0.0, |a| across_axis(s, a));
        let (p1, p3) = (|s: &[f64; 6]| principal(s)[0], |s: &[f64; 6]| -principal(s)[2]);
        let parts = problem.options.parts.clone();
        let way = |k: usize| { let p = parts.clone(); move |s: &[f64; 6]| p.as_ref().map_or(0.0, |p| p.0(s)[k]) };
        let (a, b, c) = (way(0), way(1), way(2));
        let depth = problem.options.carries;
        // (What breaks by a depth of it does not give: pulled every way at once, as in a notch, it breaks at
        // that pull, which von Mises stress does not see.)
        let brittle = |s: &[f64; 6]| von_mises(s).max(principal(s)[0]);
        let vm: &(dyn Fn(&[f64; 6]) -> f64 + Sync) = if depth.is_some() { &brittle } else { &von_mises };
        use crate::judge::Of;
        let mut of: Vec<Of> = vec![Of::new(vm, depth), Of::new(&p1, depth), Of::new(&p3, depth)];
        if axis.is_some() {
            of.push(Of { over: axis, ..Of::new(&pull, problem.options.carries_across) });
        }
        if parts.is_some() {
            of.extend([Of::new(&a, depth), Of::new(&b, depth), Of { even: true, ..Of::new(&c, depth) }]);
        }
        let weak = problem.options.weak.clone();
        let nearest = |s: &[f64; 6]| vm(s) / weak.as_ref().map_or(1.0, |w| w.0(s)).max(1e-6);
        if weak.is_some() {
            of.push(Of::new(&nearest, depth));
        }
        let lasts = problem.options.lasts;
        if lasts.is_some() {
            of.push(Of::new(&tires, lasts));
        }
        let (got, feet) = judge.most(mesh, stress, own, &of, gives);
        let mut got = got.into_iter();
        let mut next = || got.next().expect("one for each");
        let (vm, p1, p3) = (next(), next().peak, next().peak);
        let figures = Figures { vm, p1, p3: Peak { value: -p3.value, at: p3.at }, lt: axis.map(|_| next()), ways: parts.is_some().then(|| std::array::from_fn(|_| next())), weak: weak.is_some().then(&mut next), last: lasts.map(|_| next()) };
        (figures, feet)
    }

    /// Counts what goes through each spot the part is held or joined at, as a whole, where that is more than it is judged by, and says whether it is.
    fn no_less_than(&mut self, problem: &FeaProblem, through: &[crate::patches::Sheared]) -> bool {
        let o = &problem.options;
        let mut counts = false;
        for s in through {
            let mut over = |f: &mut Found, value: f64, of: [f64; 6]| {
                if value > f.peak.value {
                    let peak = Peak { value, at: s.at };
                    *f = Found { peak, of, at: None, wall: None, goes_on: None, raw: if f.raw.value > value { f.raw } else { peak }, spike: f.spike };
                    counts = true;
                }
            };
            // (What breaks, breaks by what pulls it as well: see the module.)
            let (of, most) = if o.carries.is_some() { (s.torn, von_mises(&s.torn).max(principal(&s.torn)[0])) } else { (s.stress, s.value) };
            if let (Some(f), Some(a)) = (&mut self.lt, problem.material.axis()) {
                over(f, across_axis(&s.torn, a), s.torn);
            }
            if let (Some(f), Some(p)) = (&mut self.ways, &o.parts) {
                f.iter_mut().zip(p.0(&s.torn)).for_each(|(f, x)| over(f, x, s.torn));
                // (What of it counts all ways alike is no more than that.)
                continue;
            }
            if let (Some(f), Some(w)) = (&mut self.weak, &o.weak) {
                // (Of one that is weaker some ways that is what it is judged by.)
                over(f, most / w.0(&of).max(1e-6), of);
                if most > self.vm.peak.value {
                    self.vm.peak = Peak { value: most, at: s.at };
                    self.vm.of = of;
                }
                continue;
            }
            over(&mut self.vm, most, of);
        }
        counts
    }

    /// What of `takes` each of [`Figures::judged`] goes by.
    fn own(&self, t: &[f64; 5]) -> Vec<f64> {
        std::iter::once(t[0]).chain(self.lt.map(|_| t[1])).chain(self.ways.iter().flat_map(|_| t[2..].iter().copied())).chain(self.weak.map(|_| t[0])).chain(self.last.map(|_| t[0])).collect()
    }

    /// How much of what the material takes is used, by the one nearest it.
    fn used(&self, takes: &[f64; 5]) -> f64 {
        self.judged().iter().zip(self.own(takes)).map(|(f, t)| if t > 0.0 { f.peak.value.abs() / t } else { 0.0 }).fold(0.0, f64::max)
    }

    /// How far each moved from those of the mesh before, of itself, or of what it would be were it as near
    /// what the material `takes` as the one nearest it. (One far under the peak decides nothing.)
    pub fn moved(&self, before: &Figures, least: f64, takes: Option<&[f64; 5]>) -> Vec<f64> {
        let least = least.max(0.02 * self.vm.peak.value.abs());
        let own = takes.map_or(vec![0.0; 7], |t| self.own(t));
        let used = takes.map_or(0.0, |t| self.used(t));
        let of = |i: usize| if i == 0 { 0.0 } else { used * own[i] };
        self.judged().iter().zip(before.judged()).enumerate().map(|(i, (n, o))| (n.peak.value - o.peak.value).abs() / n.peak.value.abs().max(least).max(of(i)).max(1e-300)).collect()
    }

    /// The places stressed nearly as much as each of [`Figures::judged`] is, by a line that sets how fine
    /// a mesh has to be there. (The peak hops along such an edge from one mesh to the next.)
    fn hot(&self, judge: &Judge, feet: &Feet, problem: &FeaProblem, mesh: &QuadMesh, stress: &[[f64; 6]]) -> Vec<Vec<P3>> {
        // (Sheet one element through bends as a whole: what it carries at a rim is read right through it.)
        if problem.options.layer.is_some() {
            return vec![Vec::new(); self.judged().len()];
        }
        let counts = judge.counts(mesh, &stress.iter().map(von_mises).collect::<Vec<_>>());
        let axis = problem.material.axis();
        // (What the wall bends for its foot is no more judged than what lies in a spike.)
        let none = Feet::default();
        let near = |of: &(dyn Fn(&[f64; 6]) -> f64 + Sync), peak: f64, feet: &Feet| -> Vec<P3> {
            (0..stress.len()).filter(|&i| counts[i] && of(&stress[i]) >= HOT * peak).filter(|&i| feet.may_be(mesh.nodes[i], &stress[i], of, HOT * peak)).map(|i| mesh.nodes[i]).filter(|p| judge.fine_enough(*p).is_some()).collect()
        };
        // (One far from what the material takes that way decides nothing, wherever its peak hops.)
        let used = |f: &Found, i: usize| problem.options.takes.map_or(1.0, |t| f.peak.value.abs() / t[i]);
        let mut out = vec![near(&von_mises, self.vm.peak.value, if problem.options.carries.is_none() { feet } else { &none })];
        if let (Some(a), Some(l)) = (axis, self.lt) {
            out.push(if used(&l, 1) > 0.5 * used(&self.vm, 0) { near(&|s| across_axis(s, a), l.peak.value, &none) } else { Vec::new() });
        }
        out.resize(self.judged().len(), Vec::new());
        if let (Some(l), Some(w)) = (self.weak, problem.options.weak.as_ref()) {
            let i = out.len() - 1 - self.last.is_some() as usize;
            out[i] = near(&|s| von_mises(s) / w.0(s).max(1e-6), l.peak.value, &none);
        }
        if let (Some(l), Some(o)) = (self.last, out.last_mut()) {
            *o = near(&von_mises, l.peak.value, &none);
        }
        // (And where it is what a wall carries, that place itself: beside it the stress of a spot may be far less.)
        for (o, f) in out.iter_mut().zip(self.judged()) {
            if f.wall.is_some() && judge.fine_enough(f.peak.at).is_some() {
                o.push(f.peak.at);
            }
        }
        out
    }

    /// The highest stress that counts beside a line that sets how fine a mesh has to be there, where that is nearly the
    /// highest of the part, and such places. (0 and none where all of those lie elsewhere.)
    fn beside_spikes(&self, judge: &Judge, mesh: &QuadMesh, stress: &[[f64; 6]]) -> (f64, Vec<P3>) {
        let vm: Vec<f64> = stress.iter().map(von_mises).collect();
        let counts = judge.counts(mesh, &vm);
        let near = (0..vm.len()).filter(|&i| counts[i] && vm[i] >= HOT * self.vm.peak.value && judge.fine_enough(mesh.nodes[i]).is_some());
        near.fold((0.0, Vec::new()), |(most, mut at), i| {
            at.push(mesh.nodes[i]);
            (vm[i].max(most), at)
        })
    }

    /// Those a part's strength is judged by.
    fn judged(&self) -> Vec<Found> {
        // (Of the ways of a material only the worst matters, but which that is hangs on how much each takes.)
        std::iter::once(self.vm).chain(self.lt).chain(self.ways.into_iter().flatten()).chain(self.weak).chain(self.last).collect()
    }
}

/// What a mesh's solve came to, for making the next one finer: its figures, and how far off each
/// element is thought to be.
pub(crate) struct Read {
    pub figures: Figures,
    /// For each of those judged, the places by a sharp edge or a rim stressed nearly as much.
    hot: Vec<Vec<P3>>,
    /// Where another part only presses on this one, or this one on a part judged there: the places stressed
    /// nearly as much as that part is judged by, each with how small the elements of both have to be.
    pressed: Vec<(P3, f64)>,
    /// The places that count on their own and are stressed nearly as much as the part is judged by.
    pub nearly: Vec<P3>,
    /// And where another presses on it nearly as hard as it does at the most, if the part is judged by that.
    pub hard: Vec<P3>,
    errs: Vec<f64>,
    total: f64,
}

impl Read {
    /// `places` where parts press on each other and one is judged, with how small the elements there have to
    /// be. They go to both parts: what is read at such a face hangs on the elements of the other as much as
    /// on its own.
    pub(crate) fn presses(&mut self, problem: &FeaProblem, places: &[(P3, f64)]) {
        let o = &problem.options;
        if o.layer.is_some() {
            return;
        }
        // (A mean over a depth does not hang on less than a sixth of it, here as beside a spike.)
        let depth = o.carries.map_or(0.0, |d| o.carries_across.into_iter().chain(o.lasts).fold(d, f64::min));
        self.pressed.extend(places.iter().map(|&(p, fine)| (p, fine.max(depth / 6.0))));
    }

    /// How small the elements have to be right where a part is judged, if that is on such a strip or no
    /// further from it than half of what it presses each way: half of what the strip needs. (The bore of a
    /// link pulls hardest just past where its pin lets go. It read 515 MPa there on two meshes that were
    /// fine enough for the strip, and 544 on two with elements a third as large.)
    fn spot(&self, at: P3, h: f64) -> Option<f64> {
        self.pressed.iter().filter(|q| dist(q.0, at) < (1.5 * h).max(4.0 * q.1)).map(|q| 0.5 * q.1).reduce(f64::max)
    }
}

/// The sizes for a finer mesh: the elements that carry half of the estimated error (Doerfler) about
/// half as large, and those at the places the part is judged by, unless what was read there no longer
/// moves. Beside a spike elements get as small as what counts there needs, and no smaller: its error
/// never goes away (`floor`: times that, less once it was not enough). None when nothing is worth it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn finer(problem: &FeaProblem, judge: &Judge, curved: &CurvedFacets, size: &SizeGrid, mesh: &QuadMesh, read: &Read, moved: Option<&[f64]>, floor: &mut f64) -> Option<SizeGrid> {
    // (Many times the elements at once is seldom worth it, in time or in room: the next mesh shows better
    // where they are needed. So less of the error at a time, and always where the part is judged. The
    // whole part once; after that mostly where it is judged.)
    let was = *floor;
    let share = if moved.is_none() { 0.5 } else { 0.2 };
    // (All it is judged by stands still, and only the elements beside a spike are too large still: those alone.)
    if moved.is_some_and(|m| m.iter().all(|m| *m <= problem.options.peak_tolerance)) && coarse(judge, curved, size, read) {
        let new = finer_by(problem, judge, curved, size, mesh, read, moved, floor, 0.0, 0.0);
        if new.is_some() {
            return new;
        }
        *floor = was;
    }
    for (part, step) in [(1.0, 0.25), (1.0, 0.5), (0.85, 0.5), (0.7, 0.5), (0.55, 0.5), (0.4, 0.5), (0.25, 0.5), (0.1, 0.5)] {
        *floor = was;
        let new = finer_by(problem, judge, curved, size, mesh, read, moved, floor, step, part * share)?;
        let grown = (0..mesh.tets.len()).map(|e| {
            let p = mesh.corner_points(e);
            let c = scale(add(add(p[0], p[1]), add(p[2], p[3])), 0.25);
            // (By how large it is, which is often less than it was asked to be.)
            let he = (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).map(|(i, j)| dist(p[i], p[j])).sum::<f64>() / 6.0;
            (he.min(size.at(c)) / new.at(c)).max(1.0).powi(3)
        }).sum::<f64>() / mesh.tets.len().max(1) as f64;
        if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
            eprintln!("    finer: {part} of the error by {step}: {grown:.1} times the elements");
        }
        if grown <= 3.0 {
            return Some(new);
        }
    }
    *floor = was;
    finer_by(problem, judge, curved, size, mesh, read, moved, floor, 0.5, 0.05 * share)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn finer_by(problem: &FeaProblem, judge: &Judge, curved: &CurvedFacets, size: &SizeGrid, mesh: &QuadMesh, read: &Read, moved: Option<&[f64]>, floor: &mut f64, step: f64, share: f64) -> Option<SizeGrid> {
    let opts = &problem.options;
    let least = |p: P3, r: f64, floor: f64| {
        let l = opts.layer.as_ref().map_or(0.0, |l| l.least());
        (floor * judge.fine_enough(p).unwrap_or(0.0).max(l)).max(curved.facet_size_near(p, r).unwrap_or(0.0))
    };
    let mut order: Vec<usize> = (0..mesh.tets.len()).collect();
    order.sort_by(|&a, &b| read.errs[b].total_cmp(&read.errs[a]));
    // (A size is asked for within a cell all round, at the least. With cells of 6 mm, half the first elements of a block
    // of 80, one spot of 0.4 filled all within 6 mm of it, and asked for 64 times the elements.)
    let mut new = size.split(0.25 * size.min_value());
    loop {
        let mut refined = 0usize;
        let mut acc = 0.0;
        for &e in &order {
            if acc >= share * read.total {
                break;
            }
            acc += read.errs[e];
            let p = mesh.corner_points(e);
            let c = scale(add(add(p[0], p[1]), add(p[2], p[3])), 0.25);
            let he = (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).map(|(i, j)| dist(p[i], p[j])).sum::<f64>() / 6.0;
            let least = least(c, 1.5 * he, *floor);
            if he.min(size.at(c)) > 1.1 * least {
                new.refine_ball(c, he, (0.55 * he).max(least));
                refined += 1;
            }
        }
        // (Where parts press on each other, all of it at once too: the peak hops along such a strip as it does
        // along an edge. To a quarter at a time at the most: how wide they press is itself read off this mesh.)
        for &(p, fine) in &read.pressed {
            let h = size.at(p);
            let least = (*floor * fine).max(curved.facet_size_near(p, 0.5 * h).unwrap_or(0.0));
            if h > 1.1 * least {
                new.refine_ball(p, 0.5 * h, (step.max(0.25) * h).max(least));
                refined += 1;
            }
        }
        for (i, f) in read.figures.judged().iter().enumerate() {
            // (At once about as fine as what counts there needs: a few elements, and halved from mesh to mesh
            // it would take five of them to get there.)
            for &p in &read.hot[i] {
                let h = size.at(p);
                let least = least(p, 0.5 * h, *floor);
                if h > 1.1 * least {
                    new.refine_ball(p, 0.5 * h, (step * h).max(least));
                    refined += 1;
                }
            }
            let at = f.peak.at;
            let h = size.at(at);
            let pressed = read.spot(at, h).map_or(0.0, |fine| *floor * fine);
            if h <= 1.1 * pressed || pressed == 0.0 && moved.is_some_and(|m| m[i] <= 0.5 * opts.peak_tolerance) {
                continue;
            }
            // (What a wall carries is read right through it.)
            let round = f.wall.map_or(1.5 * h, |w| w.max(1.5 * h));
            // (Nor much smaller than the other part's across from it, where that presses on it: the skin of a pin
            // read 143 MPa with its own elements a fifth as large as the link's there, and 123 with both alike.)
            let least = if pressed > 0.0 && f.at.is_none() { curved.facet_size_near(at, 1.5 * h).unwrap_or(0.0) } else { least(at, 1.5 * h, *floor) };
            let least = least.max(f.wall.map_or(0.0, |w| *floor * w / 12.0)).max(pressed);
            if h > 1.1 * least {
                new.refine_ball(at, round, (0.55 * h).max(least));
                refined += 1;
            }
        }
        if refined > 0 {
            break;
        }
        if *floor < 0.2 {
            return None;
        }
        *floor *= 0.5;
    }
    new.limit_gradation(0.35);
    curved.floor_size(size, &mut new);
    Some(new)
}

/// Whether the mesh is still coarser than what counts beside a spike needs, at a place the part is
/// judged by: two such meshes may agree and both be wrong.
pub(crate) fn coarse(judge: &Judge, curved: &CurvedFacets, size: &SizeGrid, read: &Read) -> bool {
    (0..read.hot.len().max(read.figures.judged().len())).any(|i| coarse_at(judge, curved, size, read, i))
        || read.pressed.iter().any(|&(p, fine)| {
            let h = size.at(p);
            h > 1.6 * fine.max(curved.facet_size_near(p, 1.5 * h).unwrap_or(0.0))
        })
}

/// What makes a mesh [`coarse`], for whoever looks: which of what it is judged by, where, how large the elements are and what
/// is asked of them.
pub(crate) fn too_coarse(judge: &Judge, curved: &CurvedFacets, size: &SizeGrid, read: &Read) -> Vec<String> {
    let mut out = Vec::new();
    for i in 0..read.hot.len().max(read.figures.judged().len()) {
        for &p in read.hot.get(i).into_iter().flatten() {
            let (h, fine) = (size.at(p), judge.fine_enough(p));
            if h > 1.6 * fine.unwrap_or(0.0).max(curved.facet_size_near(p, 1.5 * h).unwrap_or(0.0)) {
                out.push(format!("hot {i} at {}: {h:.3} for {fine:.3?} by {}", fmt_p(p), judge.by_line(p)));
            }
        }
        if let Some(f) = read.figures.judged().get(i) {
            let h = size.at(f.peak.at);
            out.push(format!("judged {i} at {}: {h:.3} for spot {:.3?}, enough {:.3?}, wall {:.3?}", fmt_p(f.peak.at), read.spot(f.peak.at, h), judge.fine_enough(f.peak.at), f.wall));
        }
    }
    out.extend(read.pressed.iter().map(|&(p, fine)| (p, fine, size.at(p))).filter(|x| x.2 > 1.6 * x.1).map(|(p, fine, h)| format!("pressed at {}: {h:.3} for {fine:.3}", fmt_p(p))));
    out.truncate(12);
    out
}

/// The same for the one of [`Figures::judged`] at `i`.
fn coarse_at(judge: &Judge, curved: &CurvedFacets, size: &SizeGrid, read: &Read, i: usize) -> bool {
    let facets = |p: P3, h: f64| curved.facet_size_near(p, 1.5 * h).unwrap_or(0.0);
    read.hot.get(i).into_iter().flatten().any(|&p| {
        let h = size.at(p);
        h > 1.6 * judge.fine_enough(p).unwrap_or(0.0).max(facets(p, h))
    }) || read.figures.judged().get(i).is_some_and(|f| {
        let h = size.at(f.peak.at);
        // (What is enough beside a spike is so only for what is read beside one.)
        let enough = f.at.and_then(|_| judge.fine_enough(f.peak.at)).unwrap_or(0.0);
        read.spot(f.peak.at, h).is_some_and(|fine| h > 1.2 * fine.max(facets(f.peak.at, h)).max(enough).max(f.wall.map_or(0.0, |w| w / 12.0)))
    })
}

/// Where other parts press on one along strips of its round faces, or screws do with their heads or hold in it, and what the hardest
/// pressed counts as, MPa of what the metal takes.
#[derive(Default)]
pub(crate) struct Strips {
    pub gives: crate::judge::Gives,
    pub counts: Option<Peak>,
    /// Where it is pressed nearly as hard as there ([`HOT`]). None where the push on the whole face counts for more.
    pub hard: Vec<P3>,
}

/// A stress with every press cut down to the size of its pull: the pull and the shear that goes with it. (A pull alone
/// and a shear alone stay as they are; a press from every side leaves nothing.)
pub(crate) fn pull_and_its_shear(s: &[f64; 6]) -> [f64; 6] {
    let (w, v) = sym_eigen(3, &[s[0], s[5], s[4], s[5], s[1], s[3], s[4], s[3], s[2]]);
    let pull = w[2].max(0.0);
    let w: [f64; 3] = std::array::from_fn(|k| w[k].max(-pull));
    let m = |i: usize, j: usize| (0..3).map(|k| w[k] * v[k][i] * v[k][j]).sum::<f64>();
    [m(0, 0), m(1, 1), m(2, 2), m(1, 2), m(0, 2), m(0, 1)]
}

/// The hardest pull of a stress, alone.
pub(crate) fn pull_alone(s: &[f64; 6]) -> [f64; 6] {
    let (w, v) = sym_eigen(3, &[s[0], s[5], s[4], s[5], s[1], s[3], s[4], s[3], s[2]]);
    let m = |i: usize, j: usize| w[2].max(0.0) * v[2][i] * v[2][j];
    [m(0, 0), m(1, 1), m(2, 2), m(1, 2), m(0, 2), m(0, 1)]
}

/// The way a stress pulls or presses hardest.
pub(crate) fn pulled(s: &[f64; 6]) -> P3 {
    let [a, _, c] = principal(s);
    let x = if a.abs() >= c.abs() { a } else { c };
    // (What is left of the tensor without that much is flat along it: any two of its rows cross to it.)
    let r = [[s[0] - x, s[5], s[4]], [s[5], s[1] - x, s[3]], [s[4], s[3], s[2] - x]];
    let n = [cross(r[0], r[1]), cross(r[1], r[2]), cross(r[2], r[0])];
    let best = n.into_iter().max_by(|p, q| dot3(*p, *p).total_cmp(&dot3(*q, *q))).expect("three");
    if dot3(best, best) > 1e-24 * (1.0 + x.abs()).powi(4) { unit(best) } else { [1.0, 0.0, 0.0] }
}

/// How many times as far from a point in the air as it takes to have some of a face all round it that face goes on, for a push there
/// to rest on what is round it alone and not on all of it.
const FAR: f64 = 4.0;

/// Whether a point has flat faces (each its area, which way it looks and its middle) all round it: no half of the plane they are in
/// is without. (Of faces that look many ways: yes.)
fn all_round(point: P3, faces: impl Iterator<Item = (f64, P3, P3)>) -> bool {
    let faces: Vec<_> = faces.collect();
    let n = faces.iter().fold([0.0; 3], |s, f| add(s, scale(f.1, f.0)));
    if norm(n) < 0.99 * faces.iter().map(|f| f.0).sum::<f64>() {
        return true;
    }
    let n = unit(n);
    let u = unit(cross(n, if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let v = cross(n, u);
    let mut way: Vec<f64> = faces.iter().map(|f| sub(f.2, point)).map(|d| dot3(d, v).datan2(dot3(d, u))).collect();
    way.sort_by(f64::total_cmp);
    let (Some(first), Some(last)) = (way.first(), way.last()) else { return true };
    let gap = way.windows(2).map(|w| w[1] - w[0]).fold(first + std::f64::consts::TAU - last, f64::max);
    gap < std::f64::consts::PI
}

/// A point load is spread over a patch of a size set by the part (`volume`), not by the mesh: spread
/// over one element of each new mesh, the stress under it grows without limit. `None`: there is none.
pub(crate) fn patched(problem: &FeaProblem, volume: f64) -> Option<FeaProblem> {
    let wide = 1.5 * auto_size(volume, PATCH_TETS);
    let spread = |l: &Load| match l {
        Load::Point { name, point, force, radius: None, over } => Load::Point { name: name.clone(), point: *point, force: *force, radius: Some(wide), over: over.clone() },
        l => l.clone(),
    };
    problem.loads.iter().any(|l| matches!(l, Load::Point { radius: None, .. })).then(|| FeaProblem { loads: problem.loads.iter().map(spread).collect(), ..problem.clone() })
}

/// Small enough elements under each patch a load is spread over.
pub(crate) fn finer_at_patches(problem: &FeaProblem, size: &mut SizeGrid) {
    for l in &problem.loads {
        if let Load::Point { point, radius: Some(r), .. } = l {
            size.refine_ball(*point, *r, 0.5 * r);
        }
    }
}

/// The highest stress in a part, read off as its strength is: not at spikes no mesh ends, and as deep
/// as its material is judged.
pub(crate) fn hardest(judge: &Judge, problem: &FeaProblem, mesh: &QuadMesh, es: &[[[f64; 6]; 4]]) -> f64 {
    Figures::read(judge, problem, mesh, &recover(mesh, es).stress, es).vm.peak.value
}

/// How much of what its material takes a part has used, where that is most ([`FeaOptions::takes`]).
pub(crate) fn used(judge: &Judge, problem: &FeaProblem, mesh: &QuadMesh, es: &[[[f64; 6]; 4]]) -> Option<f64> {
    let takes = problem.options.takes.as_ref()?;
    Some(Figures::read(judge, problem, mesh, &recover(mesh, es).stress, es).used(takes))
}

/// How hard a stress pulls along `a`.
fn across_axis(s: &[f64; 6], a: P3) -> f64 {
    let sn = [s[0] * a[0] + s[5] * a[1] + s[4] * a[2], s[5] * a[0] + s[1] * a[1] + s[3] * a[2], s[4] * a[0] + s[3] * a[1] + s[2] * a[2]];
    dot3(sn, a)
}

/// The most of a value given per node, where it has a finite one (off sharp inside edges and the rims
/// of what holds the part) and off what `skip` says.
pub fn peak_off_edges(problem: &FeaProblem, mesh: &QuadMesh, of: &[f64], skip: &dyn Fn(usize) -> bool) -> Peak {
    let counts = Judge::new(problem, &[]).counts(mesh, of);
    let most = |keep: &dyn Fn(usize) -> bool| (0..of.len()).filter(|&i| !skip(i) && keep(i)).max_by(|&a, &b| of[a].total_cmp(&of[b]).then(b.cmp(&a)));
    let i = most(&|i| counts[i]).or_else(|| most(&|_| true)).unwrap_or(0);
    Peak { value: of[i], at: mesh.nodes[i] }
}

/// Which nodes are off sharp inside edges and the rims of what holds the part, or have a stress of their own near one in any
/// of these fields (a figure for each node): at the others the stress has no finite value.
pub(crate) fn off_edges(model: &Model, problem: &FeaProblem, fields: &[Vec<f64>]) -> Vec<bool> {
    let judge = Judge::new(problem, &[]);
    let each: Vec<Vec<bool>> = fields.iter().map(|v| judge.counts(&model.mesh, v)).collect();
    (0..model.mesh.nodes.len()).map(|i| each.iter().any(|c| c[i])).collect()
}

/// The energy an element stores moved so (twice over: `u K u`), and its mean von Mises stress.
pub(crate) fn tet10_strain_energy(mesh: &QuadMesh, e: usize, d: &[[f64; 6]; 6], u: &[P3]) -> (f64, f64) {
    let t = &mesh.tets[e];
    let ue: [P3; 10] = std::array::from_fn(|a| u[t[a] as usize]);
    let (gl, vol) = bary_gradients(&mesh.corner_points(e));
    let vol = vol.abs() * mesh.printed.as_ref().map_or(1.0, |p| p.mean_stiffness(e));
    let (mut energy, mut mean) = (0.0, [0.0; 6]);
    for l in &GAUSS4 {
        let strain = strain_at(&gl, *l, &ue);
        let s = mat6_vec(d, &strain);
        energy += 0.25 * vol * (0..6).map(|k| s[k] * strain[k]).sum::<f64>();
        (0..6).for_each(|k| mean[k] += 0.25 * s[k]);
    }
    (energy, von_mises(&mean))
}

/// Linear stress field value at a corner/mid node from the Gauss values.
pub(crate) fn stress_at_bary(gs: &[[f64; 6]; 4], l: [f64; 4]) -> [f64; 6] {
    let (a, b) = (GAUSS4[0][0], GAUSS4[0][1]);
    let sum: [f64; 6] = std::array::from_fn(|k| (0..4).map(|j| gs[j][k]).sum());
    let mut s = [0.0; 6];
    for i in 0..4 {
        for k in 0..6 {
            let corner = (gs[i][k] - b * sum[k]) / (a - b);
            s[k] += l[i] * corner;
        }
    }
    s
}

fn node_bary(a: usize) -> [f64; 4] {
    let mut l = [0.0; 4];
    if a < 4 {
        l[a] = 1.0;
    } else {
        let (i, j) = TET10_EDGES[a - 4];
        l[i] = 0.5;
        l[j] = 0.5;
    }
    l
}

pub(crate) struct Recovered {
    pub(crate) stress: Vec<[f64; 6]>,
    elem_err: Vec<f64>,
    total_err: f64,
    norm2: f64,
}

/// Volume-weighted nodal averaging (ZZ recovery) and the per-element error indicator.
pub(crate) fn recover(mesh: &QuadMesh, es: &[[[f64; 6]; 4]]) -> Recovered {
    let n = mesh.nodes.len();
    let mut acc = vec![[0.0; 6]; n];
    let mut wsum = vec![0.0; n];
    let vols: Vec<f64> = crate::pool::runs(mesh.tets.len(), 1024, |e| {
        let p = mesh.corner_points(e);
        let v = tetmesh::tet_volume(p[0], p[1], p[2], p[3]);
        if v > 0.0 {
            return v;
        }
        // A flat element curved onto the surface: its corners alone may turn it inside out, and
        // weights that cancel make a mean of nothing.
        let x: [P3; 10] = std::array::from_fn(|a| mesh.nodes[mesh.tets[e][a] as usize]);
        (GAUSS4.iter().map(|l| iso_gradients(&x, *l).1).sum::<f64>() / 24.0).max(0.0)
    });
    for (e, t) in mesh.tets.iter().enumerate() {
        for a in 0..10 {
            let s = stress_at_bary(&es[e], node_bary(a));
            let v = t[a] as usize;
            for k in 0..6 {
                acc[v][k] += vols[e] * s[k];
            }
            wsum[v] += vols[e];
        }
    }
    let mut stress: Vec<[f64; 6]> = acc.iter().zip(&wsum).map(|(s, w)| s.map(|x| x / w.max(1e-300))).collect();
    if !mesh.through.is_empty() {
        crate::layer::slopes(mesh, es, &vols, &mut stress);
    }
    let mut elem_err = vec![0.0; mesh.tets.len()];
    let mut total = 0.0;
    let mut norm2 = 0.0;
    let shapes = GAUSS4.map(shape_values);
    let parts = crate::pool::runs(mesh.tets.len(), 256, |e| {
        let t = &mesh.tets[e];
        let (mut err, mut sizes) = (0.0, [0.0; 4]);
        for (g, nv) in shapes.iter().enumerate() {
            let mut srec = [0.0; 6];
            for a in 0..10 {
                for k in 0..6 {
                    srec[k] += nv[a] * stress[t[a] as usize][k];
                }
            }
            let sh = &es[e][g];
            let mut d2 = 0.0;
            let mut s2 = 0.0;
            for k in 0..6 {
                let w = if k < 3 { 1.0 } else { 2.0 };
                d2 += w * (srec[k] - sh[k]).powi(2);
                s2 += w * sh[k] * sh[k];
            }
            err += 0.25 * vols[e] * d2;
            sizes[g] = 0.25 * vols[e] * s2;
        }
        (err, sizes)
    });
    for (e, (err, sizes)) in parts.into_iter().enumerate() {
        sizes.iter().for_each(|s| norm2 += s);
        elem_err[e] = err;
        total += err;
    }
    Recovered { stress, elem_err, total_err: total, norm2 }
}

/// What the elements at each held node push it with.
fn pushed(model: &Model, u: &[f64]) -> Vec<P3> {
    let mut pushed: Vec<P3> = vec![[0.0; 3]; model.mesh.nodes.len()];
    let c = tensor_of(&model.d);
    let held: Vec<usize> = (0..model.mesh.tets.len()).filter(|&e| model.mesh.tets[e].iter().any(|&v| model.node_support[v as usize] != usize::MAX)).collect();
    for (&e, k) in held.iter().zip(crate::pool::runs(held.len(), 32, |k| Box::new(stiffness(&model.mesh, held[k], &c).quadratic))) {
        let t = &model.mesh.tets[e];
        for a in 0..10 {
            for b in a..10 {
                let m = &k[upper_index(10, a, b)];
                let (i, j) = (t[a] as usize, t[b] as usize);
                for r in 0..3 {
                    for q in 0..3 {
                        pushed[i][r] += m[3 * r + q] * u[3 * j + q];
                        if a != b {
                            pushed[j][q] += m[3 * r + q] * u[3 * i + r];
                        }
                    }
                }
            }
        }
    }
    pushed
}

fn reactions(model: &Model, problem: &FeaProblem, pushed: &[P3]) -> Vec<Reaction> {
    let f_full = &model.f_full;
    let mut out: Vec<Reaction> = problem.supports.iter().map(|s| Reaction { support: s.name.clone(), force: [0.0; 3] }).collect();
    for v in 0..model.mesh.nodes.len() {
        if model.node_support[v] == usize::MAX {
            continue;
        }
        let mut r = pushed[v];
        for a in 0..3 {
            r[a] -= f_full[3 * v + a];
        }
        held_by(model, v, r, &mut out);
    }
    out
}

/// What goes through each spot a part is held at, as a whole, as [`crate::patches::sheared`] counts it. `pushed`: what the elements
/// at each held node push it with.
fn sheared_at_holds(model: &Model, problem: &FeaProblem, pushed: &[P3]) -> Vec<crate::patches::Sheared> {
    let mut held = vec![false; problem.triangles.len()];
    for s in problem.supports.iter().filter(|s| matches!(s.kind, SupportKind::Fixed | SupportKind::Directions(_))) {
        s.triangles.iter().for_each(|&t| held[t as usize] = true);
    }
    let mesh = &model.mesh;
    let faces: Vec<&Face6> = mesh.boundary.iter().filter(|f| held.get(f.source_tri as usize) == Some(&true)).collect();
    let mut spots = Vec::new();
    let of = crate::patches::together(faces.len(), |i| &faces[i].v[..3]);
    for (f, &k) in faces.iter().zip(&of) {
        let (a, n, _) = face_area_normal(f, &mesh.nodes);
        spots.extend(f.v[3..].iter().map(|&v| crate::patches::Spot { of: k, at: mesh.nodes[v as usize], n, area: a / 3.0, push: [0.0; 3] }));
    }
    // Where they end: the edges that one of them has to itself.
    let mut edges: std::collections::BTreeMap<[u32; 2], (usize, usize)> = Default::default();
    for (f, &k) in faces.iter().zip(&of) {
        (0..3).map(|i| [f.v[i], f.v[(i + 1) % 3]]).for_each(|[a, b]| edges.entry([a.min(b), a.max(b)]).or_insert((0, k)).0 += 1);
    }
    let rims: Vec<(usize, [P3; 2])> = edges.iter().filter(|e| e.1.0 == 1).map(|(e, k)| (k.1, e.map(|v| mesh.nodes[v as usize]))).collect();
    let mut on: std::collections::BTreeMap<u32, (usize, P3)> = Default::default();
    for (f, &k) in faces.iter().zip(&of) {
        let n = face_area_normal(f, &mesh.nodes).1;
        f.v.iter().for_each(|&v| { on.entry(v).or_insert((k, n)); });
    }
    for (&v, &(k, n)) in &on {
        let i = v as usize;
        let (p, f) = (&model.proj[i], &model.f_full);
        let r: P3 = std::array::from_fn(|a| pushed[i][a] - f[3 * i + a]);
        let free: P3 = std::array::from_fn(|a| (0..3).map(|b| p[3 * a + b] * r[b]).sum());
        spots.push(crate::patches::Spot { of: k, at: mesh.nodes[i], n, area: 0.0, push: sub(r, free) });
    }
    // What loads push with between such a spot and the cut through it from rim to rim goes straight to what holds it.
    for k in of.iter().copied().collect::<std::collections::BTreeSet<_>>() {
        let (own, rim): (Vec<&crate::patches::Spot>, Vec<[P3; 2]>) = (spots.iter().filter(|s| s.of == k).collect(), rims.iter().filter(|r| r.0 == k).map(|r| r.1).collect());
        let Some((n, _, low)) = crate::patches::cut(&own, &rim) else { continue };
        let high = own.iter().map(|s| dot3(s.at, n)).fold(f64::NEG_INFINITY, f64::max);
        let hair = 1e-3 * (high - low);
        if high - low <= 1e-6 * norm(sub(own[0].at, rim.first().map_or(own[0].at, |r| r[0]))).max(1e-3) {
            continue;
        }
        let x = crate::fea::unit(cross(n, if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let y = cross(n, x);
        let inside = |p: P3| {
            let (px, py) = (dot3(p, x), dot3(p, y));
            rim.iter().filter(|[a, b]| {
                let (a, b) = ([dot3(*a, x), dot3(*a, y)], [dot3(*b, x), dot3(*b, y)]);
                (a[1] > py) != (b[1] > py) && px < a[0] + (py - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
            }).count() % 2 == 1
        };
        let more: Vec<crate::patches::Spot> = (0..mesh.nodes.len())
            .filter(|&i| (0..3).any(|a| model.f_full[3 * i + a] != 0.0))
            .filter(|&i| { let h = dot3(mesh.nodes[i], n); h > low + hair && h < high + hair })
            .filter(|&i| on.get(&(i as u32)).map_or_else(|| inside(mesh.nodes[i]), |o| o.0 == k))
            .map(|i| crate::patches::Spot { of: k, at: mesh.nodes[i], n, area: 0.0, push: std::array::from_fn(|a| model.f_full[3 * i + a]) })
            .collect();
        spots.extend(more);
    }
    crate::patches::sheared(&spots, &rims)
}

/// What holds a node of `model` pushes it with `r`: put to the supports it is of. (Another part or a
/// screw may press on what is held, too: what holds it then takes that.)
pub(crate) fn held_by(model: &Model, v: usize, r: P3, out: &mut [Reaction]) {
    if model.node_support[v] != usize::MAX {
        // only the constrained part is a reaction
        let p = &model.proj[v];
        let pr = [p[0] * r[0] + p[1] * r[1] + p[2] * r[2], p[3] * r[0] + p[4] * r[1] + p[5] * r[2], p[6] * r[0] + p[7] * r[1] + p[8] * r[2]];
        let mut rem = if model.springs.binary_search_by_key(&(v as u32), |s| s.0).is_ok() { r } else { sub(r, pr) };
        // split among the supports at this node by the directions each holds; supports that
        // hold fewer directions (slides) take their share first
        let dirs = &model.node_dirs[v];
        let mut sups: Vec<usize> = dirs.iter().map(|d| d.0).collect();
        sups.sort_unstable();
        sups.dedup();
        sups.sort_by_key(|&si| dirs.iter().filter(|d| d.0 == si).count());
        for &si in &sups {
            let mut m = [0.0; 9];
            for (s2, d) in dirs {
                if *s2 == si {
                    for a in 0..3 {
                        for b in 0..3 {
                            m[a * 3 + b] += d[a] * d[b];
                        }
                    }
                }
            }
            let (vals, vecs) = sym_eigen(3, &m);
            let top = vals[2].max(1e-300);
            let mut part = [0.0; 3];
            for k in 0..3 {
                if vals[k] > 1e-3 * top {
                    let e = [vecs[k][0], vecs[k][1], vecs[k][2]];
                    part = add(part, scale(e, dot3(e, rem)));
                }
            }
            out[si].force = add(out[si].force, part);
            rem = sub(rem, part);
        }
        let si = model.node_support[v];
        out[si].force = add(out[si].force, rem);
    }
}

/// Automatic element size for about `n` tets in the given volume.
pub fn auto_size(volume: f64, n: usize) -> f64 {
    (volume * 12.5 / n.max(1) as f64).dcbrt()
}

pub(crate) fn bbox(v: &[P3]) -> (P3, P3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in v {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// A crease between two facets of a surface hollow that way ([`SharpEdges::hollow`]).
#[derive(Clone, Copy)]
pub(crate) struct Hollow {
    a: P3,
    b: P3,
    /// How far over the surface the next crease is.
    wide: f64,
    pub radius: f64,
    /// Out of the part.
    out: P3,
}

impl Hollow {
    /// How far off it a place of the surface it stands for can be.
    pub fn far(&self) -> f64 {
        0.6 * self.wide
    }
    pub fn ends(&self) -> [P3; 2] {
        [self.a, self.b]
    }
    /// Whether `p` is on that surface, not only near it. (The facets of a tube's bore were 4 mm wide and its wall 2: spots of its outside
    /// went for the bore's.)
    pub fn holds(&self, p: P3) -> bool {
        let off = seg_dist(p, self.a, self.b);
        // (A hollow comes round towards who stands in it: beside the crease it is that much further out than right at it.)
        let deep = 0.5 * off * off / self.radius - dot3(sub(p, self.a), self.out);
        off < self.far() && deep < 0.125 * self.wide * self.wide / self.radius + 0.02 * self.radius
    }
}

/// Sharp inside (re-entrant) edges of the input surface: where two faces meet at a concave
/// angle of more than 25 degrees, or of more than 8 where the exact faces are known. Stress at such an
/// edge is singular in linear elasticity. (Elements half as large show a twentieth more of it at 8 degrees,
/// and a tenth at 17: taken for a round's peak, that never settles.)
pub(crate) struct SharpEdges {
    pub segs: Vec<(P3, P3)>,
    /// The outward normals of the two faces each one is between.
    pub normals: Vec<(P3, P3)>,
    /// The exact faces each is between, the lower first, where they are known.
    pub between: Vec<Option<(u32, u32)>>,
    /// The creases between the facets of a surface hollow that way (a hole's wall, an inside round),
    /// how near one a point of it is, and how large a round they stand for by how far they turn there.
    pub hollow: Vec<Hollow>,
}

impl SharpEdges {
    /// `face_of`: the exact face each triangle lies on, when known: a crease between two
    /// facets of one face is not an edge of the part (its elements are curved onto the face).
    pub(crate) fn find(v: &[P3], t: &[[u32; 3]], face_of: Option<&dyn SurfaceSnap>) -> SharpEdges {
        let mut map: HashMap<(u32, u32), Vec<usize>> = HashMap::default();
        for (i, f) in t.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                map.entry((a.min(b), a.max(b))).or_default().push(i);
            }
        }
        let nrm = |f: &[u32; 3]| unit(cross(sub(v[f[1] as usize], v[f[0] as usize]), sub(v[f[2] as usize], v[f[0] as usize])));
        let (mut segs, mut normals, mut between, mut hollow) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut keys: Vec<(u32, u32)> = map.keys().copied().collect();
        keys.sort_unstable();
        for (a, b) in keys {
            let ts = &map[&(a, b)];
            if ts.len() != 2 {
                continue;
            }
            let (f1, f2) = (&t[ts[0]], &t[ts[1]]);
            let (n1, n2) = (nrm(f1), nrm(f2));
            let one = face_of.map(|s| s.face_of(ts[0] as u32) == s.face_of(ts[1] as u32));
            if one != Some(false) && (0.1..0.9999).contains(&dot3(n1, n2)) && (one.is_some() || dot3(n1, n2) > 25f64.to_radians().dcos()) {
                let far = |f: &[u32; 3]| v[*f.iter().find(|&&x| x != a && x != b).unwrap() as usize];
                let (pa, pb) = (v[a as usize], v[b as usize]);
                // (Two facets of a surface that bulges make a dent where their crease runs the wrong way
                // over it. The surface itself says: over a hollow, some line between two of its points is
                // out in the air.)
                let (qa, qb) = (far(f1), far(f2));
                let n = unit(add(n1, n2));
                let exact = (one == Some(true)).then_some(face_of).flatten().and_then(|s| {
                    let face = s.face_of(ts[0] as u32);
                    let mut hollow = false;
                    for (p, q) in [(pa, pb), (qa, qb), (pa, qa), (pb, qa), (pa, qb), (pb, qb)] {
                        let mid = scale(add(p, q), 0.5);
                        hollow |= dot3(n, sub(s.project(face, mid)?, mid)) < -1e-3 * dist(p, q);
                    }
                    Some(hollow)
                });
                if exact.unwrap_or_else(|| dot3(n1, sub(qb, pa)) > 0.0) {
                    let wide = seg_dist(qa, pa, pb).max(seg_dist(qb, pa, pb));
                    // (A chord is twice the radius by the sine of half of how far the next one turns.)
                    hollow.push(Hollow { a: pa, b: pb, wide, radius: wide / dist(n1, n2).max(1e-9), out: n });
                }
            }
            if one == Some(true) {
                continue;
            }
            if dot3(n1, n2) > (if one.is_some() { 8f64 } else { 25.0 }).to_radians().dcos() {
                continue;
            }
            // (A small round one facet wide turns 45 degrees at each side: smooth all the same,
            // and its stress is as real as a finely faceted one's.)
            let mid = scale(add(v[a as usize], v[b as usize]), 0.5);
            if dot3(n1, n2) > -0.1 && face_of.is_some_and(|s| s.smooth(s.face_of(ts[0] as u32), s.face_of(ts[1] as u32), mid)) {
                continue;
            }
            // concave when the far vertex of face 2 is on the outer side of face 1
            let far = *f2.iter().find(|&&x| x != a && x != b).unwrap();
            if dot3(n1, sub(v[far as usize], v[a as usize])) > 0.0 {
                segs.push((v[a as usize], v[b as usize]));
                normals.push((n1, n2));
                between.push(face_of.map(|s| (s.face_of(ts[0] as u32), s.face_of(ts[1] as u32))).map(|(x, y)| (x.min(y), x.max(y))));
            }
        }
        SharpEdges { segs, normals, between, hollow }
    }
}

/// How far along `d` from `o`, on a face or up to half an element `h` off it, the part is gone
/// into and come out of.
pub(crate) fn through(problem: &FeaProblem, o: P3, d: P3, h: f64) -> Option<(f64, f64)> {
    in_and_out((0..problem.triangles.len() as u32).filter_map(|t| met(problem, t, o, d)), h)
}

/// Where the line from `o` along `d` goes through a triangle of the part, and whether into it there.
fn met(problem: &FeaProblem, t: u32, o: P3, d: P3) -> Option<(f64, bool)> {
    let [a, b, c] = problem.triangles[t as usize].map(|i| problem.vertices[i as usize]);
    let (e1, e2) = (sub(b, a), sub(c, a));
    let q = cross(d, e2);
    let det = dot3(e1, q);
    if det.abs() < 1e-12 * norm(e1) * norm(e2) {
        return None;
    }
    let w = sub(o, a);
    let u = dot3(w, q) / det;
    let r = cross(w, e1);
    let v = dot3(d, r) / det;
    (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9).then(|| (dot3(e2, r) / det, det > 0.0))
}

/// `through`, by all the places the line goes through the surface at, in any order.
fn in_and_out(hits: impl Iterator<Item = (f64, bool)>, h: f64) -> Option<(f64, f64)> {
    let mut hits: Vec<(f64, bool)> = hits.filter(|t| t.0 > -0.5 * h).collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The start lies on the face it goes in by, or a little inside it. (Beside a sharp inside corner
    // another face is just behind it, and what lies between the two is no wall but the air there.)
    let from = hits.iter().rev().find(|t| t.1 && t.0 < 0.5 * h).map(|t| t.0);
    let to = hits.iter().find(|t| !t.1 && t.0 > from.unwrap_or(0.0) + 1e-6)?.0;
    let from = from.unwrap_or(0.0);
    (to - from > 1e-6).then_some((from, to))
}

/// The surface of a part in boxes within boxes, for `through` at many places: by every triangle each
/// time, a seat with a rounded rim was read for longer than it was solved.
pub(crate) struct Boxed<'a> {
    problem: &'a FeaProblem,
    /// The triangles, those of each box together.
    order: Vec<u32>,
    boxes: Vec<Boxes>,
}

struct Boxes {
    lo: P3,
    hi: P3,
    /// Its triangles, in `order`.
    of: (u32, u32),
    /// The first of the two boxes it is split into (the other follows it); 0 where it is not.
    within: u32,
}

impl<'a> Boxed<'a> {
    pub(crate) fn new(problem: &'a FeaProblem) -> Boxed<'a> {
        let each: Vec<(P3, P3)> = problem.triangles.iter().map(|t| {
            let (lo, hi) = bbox(&t.map(|i| problem.vertices[i as usize]));
            // (A line along a face, or by its edge, is as good as on it.)
            let by = 1e-6 + 1e-4 * norm(sub(hi, lo));
            (lo.map(|x| x - by), hi.map(|x| x + by))
        }).collect();
        let round = |of: &[u32]| of.iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |b, &t| {
            let e = &each[t as usize];
            (std::array::from_fn(|k| b.0[k].min(e.0[k])), std::array::from_fn(|k| b.1[k].max(e.1[k])))
        });
        let mut order: Vec<u32> = (0..each.len() as u32).collect();
        let (lo, hi) = round(&order);
        let mut boxes = vec![Boxes { lo, hi, of: (0, order.len() as u32), within: 0 }];
        let mut next = 0;
        while next < boxes.len() {
            let (from, to) = (boxes[next].of.0 as usize, boxes[next].of.1 as usize);
            if to - from > 8 {
                let size = sub(boxes[next].hi, boxes[next].lo);
                let k = (1..3).fold(0, |k, x| if size[x] > size[k] { x } else { k });
                let at = |t: u32| each[t as usize].0[k] + each[t as usize].1[k];
                let half = (to - from) / 2;
                order[from..to].select_nth_unstable_by(half, |&a, &b| at(a).total_cmp(&at(b)).then(a.cmp(&b)));
                boxes[next].within = boxes.len() as u32;
                for (a, b) in [(from, from + half), (from + half, to)] {
                    let (lo, hi) = round(&order[a..b]);
                    boxes.push(Boxes { lo, hi, of: (a as u32, b as u32), within: 0 });
                }
            }
            next += 1;
        }
        Boxed { problem, order, boxes }
    }

    /// The same as `through` of the part.
    pub(crate) fn through(&self, o: P3, d: P3, h: f64) -> Option<(f64, f64)> {
        let meets = |b: &Boxes| {
            let (mut from, mut to) = (-0.5 * h - 1e-6, f64::INFINITY);
            for k in 0..3 {
                if d[k] == 0.0 {
                    if o[k] < b.lo[k] || o[k] > b.hi[k] {
                        return false;
                    }
                    continue;
                }
                let (s, e) = ((b.lo[k] - o[k]) / d[k], (b.hi[k] - o[k]) / d[k]);
                from = from.max(s.min(e));
                to = to.min(s.max(e));
            }
            from <= to
        };
        let (mut hits, mut open) = (Vec::new(), vec![0u32]);
        while let Some(i) = open.pop() {
            let b = &self.boxes[i as usize];
            if !meets(b) {
                continue;
            }
            if b.within > 0 {
                open.extend([b.within, b.within + 1]);
            } else {
                hits.extend(self.order[b.of.0 as usize..b.of.1 as usize].iter().filter_map(|&t| met(self.problem, t, o, d)));
            }
        }
        in_and_out(hits.into_iter(), h)
    }

    /// Whether `o` is in the part: what is met first from there along `d` is a way out. (By every triangle each time, which spots a rounded edge's spike reaches took longer to find
    /// than the loads to solve.)
    pub(crate) fn inside(&self, o: P3, d: P3) -> bool {
        self.next(o, d, true) < self.next(o, d, false)
    }

    /// How far from `o` along `d` the part's surface is next come out through (`out`) or gone in by.
    pub(crate) fn next(&self, o: P3, d: P3, out: bool) -> f64 {
        // How far along `d` a box begins, where it is met at all.
        let begins = |b: &Boxes| -> Option<f64> {
            let (mut from, mut to) = (-1e-6f64, f64::INFINITY);
            for k in 0..3 {
                if d[k] == 0.0 {
                    if o[k] < b.lo[k] || o[k] > b.hi[k] {
                        return None;
                    }
                    continue;
                }
                let (s, e) = ((b.lo[k] - o[k]) / d[k], (b.hi[k] - o[k]) / d[k]);
                from = from.max(s.min(e));
                to = to.min(s.max(e));
            }
            (from <= to).then_some(from)
        };
        let (mut least, mut open) = (f64::INFINITY, vec![0u32]);
        while let Some(i) = open.pop() {
            let b = &self.boxes[i as usize];
            if begins(b).is_none_or(|f| f > least) {
                continue;
            }
            if b.within > 0 {
                open.extend([b.within, b.within + 1]);
            } else {
                let of = &self.order[b.of.0 as usize..b.of.1 as usize];
                least = of.iter().filter_map(|&t| met(self.problem, t, o, d)).filter(|m| m.1 != out && m.0 > 0.0).fold(least, |l, m| l.min(m.0));
            }
        }
        least
    }
}

/// Where the way from `o` along `d`, as far as `far`, goes through any of these triangles of the part, and whether out of it.
pub(crate) fn crossings(problem: &FeaProblem, of: &[Ball], o: P3, d: P3, far: f64) -> Vec<(f64, bool)> {
    let mut all: Vec<(f64, bool)> = of
        .iter()
        .filter(|b| {
            let w = sub(b.at, o);
            let along = dot3(w, d);
            dot3(w, w) - along * along <= b.r * b.r
        })
        .filter_map(|&Ball { t, .. }| {
            let [a, b, c] = problem.triangles[t as usize].map(|i| problem.vertices[i as usize]);
            let (e1, e2) = (sub(b, a), sub(c, a));
            let q = cross(d, e2);
            let det = dot3(e1, q);
            if det.abs() < 1e-6 * norm(e1) * norm(e2) {
                return None;
            }
            let w = sub(o, a);
            let u = dot3(w, q) / det;
            let r = cross(w, e1);
            let v = dot3(d, r) / det;
            let at = dot3(e2, r) / det;
            (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 && at > 0.0 && at < far).then_some((at, det < 0.0))
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all
}

/// How far `p` is off the nearest of these triangles of the part.
pub(crate) fn off_surface(problem: &FeaProblem, of: &[Ball], p: P3) -> f64 {
    let mut least = f64::INFINITY;
    for &Ball { t, at, r } in of {
        // (What it is in is further off than one already found.)
        let w = sub(p, at);
        if dot3(w, w) > (least + r) * (least + r) {
            continue;
        }
        let [a, b, c] = problem.triangles[t as usize].map(|i| problem.vertices[i as usize]);
        let n = unit(cross(sub(b, a), sub(c, a)));
        let off = dot3(sub(p, a), n);
        let q = sub(p, scale(n, off));
        let over = [(a, b), (b, c), (c, a)].iter().all(|&(x, y)| dot3(cross(sub(y, x), sub(q, x)), n) >= 0.0);
        least = least.min(if over { off.abs() } else { seg_dist(p, a, b).min(seg_dist(p, b, c)).min(seg_dist(p, c, a)) });
    }
    least
}

/// One of the part's triangles, and a ball it is in, a little larger than it need be.
#[derive(Clone, Copy)]
pub(crate) struct Ball {
    t: u32,
    at: P3,
    r: f64,
}

impl Ball {
    pub fn of(problem: &FeaProblem, t: u32) -> Ball {
        let q = problem.triangles[t as usize].map(|i| problem.vertices[i as usize]);
        let at = scale(add(add(q[0], q[1]), q[2]), 1.0 / 3.0);
        Ball { t, at, r: 1e-6 + 1.001 * q.iter().map(|&p| dist(p, at)).fold(0.0, f64::max) }
    }
}

/// [`Boxed::next`] by every triangle of the part.
#[cfg(test)]
fn next(problem: &FeaProblem, o: P3, d: P3, out: bool) -> f64 {
        problem.triangles.iter().filter_map(|t| {
            let [a, b, c] = t.map(|i| problem.vertices[i as usize]);
            let (e1, e2) = (sub(b, a), sub(c, a));
            let q = cross(d, e2);
            let det = dot3(e1, q);
            if det.abs() < 1e-12 * norm(e1) * norm(e2) || (det < 0.0) != out {
                return None;
            }
            let w = sub(o, a);
            let u = dot3(w, q) / det;
            let r = cross(w, e1);
            let v = dot3(d, r) / det;
            (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9).then(|| dot3(e2, r) / det).filter(|t| *t > 0.0)
        }).fold(f64::INFINITY, f64::min)
}

/// The stress at the start of each line, as the wall it goes through carries it: the recovered
/// stress along the line from one face to the other, replaced by its mean and its bending part
/// (stress linearisation, as pressure vessel codes judge a corner). A sharp inside corner and
/// the rim of a rigid clamp have no finite linear stress of their own, but what the section
/// there carries is finite, does not depend on the mesh, and is what breaks a peg at its root.
/// `None` where the line does not go through the part.
pub(crate) fn across(mesh: &QuadMesh, stress: &Within, problem: &FeaProblem, lines: &[(P3, P3)], off: &[f64]) -> Vec<Option<[f64; 6]>> {
    let all = vec![f64::INFINITY; lines.len()];
    read(mesh, stress, problem, lines, off, &all).into_iter().map(|r| r.map(|r| { let (mean, bend) = r.carries(); std::array::from_fn(|c| mean[c] + bend[c]) })).collect()
}

/// The stress along a line through a wall.
pub(crate) struct Along {
    /// At the middle of each of as many even steps from one face to the other.
    whole: Vec<[f64; 6]>,
    /// The same down to `depth` only.
    pub deep: Vec<[f64; 6]>,
    pub wall: f64,
    pub depth: f64,
}

impl Along {
    pub fn whole(&self) -> &[[f64; 6]] {
        &self.whole
    }

    /// What the wall carries: its mean, and its bending part at the start.
    pub fn carries(&self) -> ([f64; 6], [f64; 6]) {
        let n = self.whole.len() as f64;
        let (mut mean, mut bend) = ([0.0; 6], [0.0; 6]);
        for (i, s) in self.whole.iter().enumerate() {
            let x = (i as f64 + 0.5) / n;
            for c in 0..6 {
                mean[c] += s[c] / n;
                bend[c] += s[c] * 6.0 * (0.5 - x) / n;
            }
        }
        (mean, bend)
    }
}

/// The stress within an element, by how near each of its corners is.
pub(crate) type Within<'a> = dyn Fn(usize, [f64; 4]) -> [f64; 6] + Sync + 'a;

/// The same from what the corners have.
pub(crate) fn evened<'a>(mesh: &'a QuadMesh, stress: &'a [[f64; 6]]) -> impl Fn(usize, [f64; 4]) -> [f64; 6] + Sync + 'a {
    |e, l| std::array::from_fn(|c| (0..4).map(|j| l[j] * stress[mesh.tets[e][j] as usize][c]).sum())
}

/// The stress along each line, from one face to the other, and closer down to the depth `to`.
pub(crate) fn read(mesh: &QuadMesh, stress: &Within, problem: &FeaProblem, lines: &[(P3, P3)], off: &[f64], to: &[f64]) -> Vec<Option<Along>> {
    const N: usize = 24;
    // Where each line goes in and comes out; and the points read, over all of it and over the depth.
    let spans: Vec<Option<(f64, f64)>> = crate::pool::runs(lines.len(), 4, |k| through(problem, lines[k].0, lines[k].1, off[k]));
    let deep = |k: usize| spans[k].map_or(0.0, |(a, b)| (b - a).min(to[k]));
    let many = |k: usize| if spans[k].is_some_and(|(a, b)| to[k] < b - a) { 2 * N } else { N };
    let along = |k: usize, i: usize| {
        let (a, b) = spans[k].unwrap();
        if i < N { (b - a) * (i as f64 + 0.5) / N as f64 } else { deep(k) * ((i - N) as f64 + 0.5) / N as f64 }
    };
    let at = |k: usize, i: usize| add(lines[k].0, scale(lines[k].1, spans[k].unwrap().0 + along(k, i)));
    let boxes: Vec<Option<(P3, P3)>> = (0..lines.len()).map(|k| spans[k].map(|_| bbox(&[at(k, 0), at(k, N - 1), at(k, many(k) - N)]))).collect();
    let within = |lo: &P3, hi: &P3, b: &(P3, P3)| (0..3).all(|x| lo[x] <= b.1[x] + 1e-9 && hi[x] >= b.0[x] - 1e-9);
    let Some(whole) = boxes.iter().flatten().copied().reduce(|a, b| (std::array::from_fn(|x| a.0[x].min(b.0[x])), std::array::from_fn(|x| a.1[x].max(b.1[x])))) else { return lines.iter().map(|_| None).collect() };
    // The points, by which cell of a grid over all of them each is in: an element has few of them near it, and
    // hundreds of lines are asked for at once.
    const CELLS: usize = 16;
    let points: Vec<(u32, u32, P3)> = (0..lines.len()).filter(|&k| spans[k].is_some()).flat_map(|k| (0..many(k)).map(move |i| (k as u32, i as u32))).map(|(k, i)| (k, i, at(k as usize, i as usize))).collect();
    let cell = |x: usize, v: f64| (((v - whole.0[x]) / (whole.1[x] - whole.0[x]).max(1e-9) * CELLS as f64) as usize).min(CELLS - 1);
    let place = |p: &P3| cell(0, p[0]) + CELLS * (cell(1, p[1]) + CELLS * cell(2, p[2]));
    let mut first = vec![0u32; CELLS.pow(3) + 1];
    points.iter().for_each(|p| first[place(&p.2) + 1] += 1);
    (0..CELLS.pow(3)).for_each(|c| first[c + 1] += first[c]);
    let (mut next, mut order) = (first.clone(), vec![0u32; points.len()]);
    for (n, p) in points.iter().enumerate() {
        let c = place(&p.2);
        order[next[c] as usize] = n as u32;
        next[c] += 1;
    }
    // (Each element's finds, taken in the elements' order: the same whoever found them.)
    let found: Vec<Vec<(u32, u32, [f64; 6])>> = crate::pool::runs(mesh.tets.len().div_ceil(4096), 1, |c| {
        let mut out = Vec::new();
        for e in c * 4096..((c + 1) * 4096).min(mesh.tets.len()) {
            let p = mesh.corner_points(e);
            let (lo, hi) = bbox(&p);
            if !within(&lo, &hi, &whole) {
                continue;
            }
            let (e1, e2, e3) = (sub(p[1], p[0]), sub(p[2], p[0]), sub(p[3], p[0]));
            let det = dot3(e1, cross(e2, e3));
            if det.abs() < 1e-300 {
                continue;
            }
            // (A point so little outside an element as counts as in it is this near its box.)
            let room = [1e-5 * (0..3).map(|y| hi[y] - lo[y]).sum::<f64>() + 1e-9; 3];
            let (lo_c, hi_c): ([usize; 3], [usize; 3]) = (std::array::from_fn(|x| cell(x, lo[x] - room[x])), std::array::from_fn(|x| cell(x, hi[x] + room[x])));
            let whole_turn = cross(e2, e3);
            for z in lo_c[2]..=hi_c[2] {
                for y in lo_c[1]..=hi_c[1] {
                    let row = CELLS * (y + CELLS * z);
                    for &n in &order[first[row + lo_c[0]] as usize..first[row + hi_c[0] + 1] as usize] {
                        let (k, i, q) = points[n as usize];
                        if (0..3).any(|x| q[x] < lo[x] - room[x] || q[x] > hi[x] + room[x]) || !boxes[k as usize].is_some_and(|b| within(&lo, &hi, &b)) {
                            continue;
                        }
                        let w = sub(q, p[0]);
                        let l1 = dot3(w, whole_turn) / det;
                        let l2 = dot3(e1, cross(w, e3)) / det;
                        let l3 = dot3(e1, cross(e2, w)) / det;
                        let l = [1.0 - l1 - l2 - l3, l1, l2, l3];
                        if l.iter().all(|&x| x >= -1e-6) {
                            out.push((k, i, stress(e, l)));
                        }
                    }
                }
            }
        }
        out
    });
    let mut got: Vec<Vec<Option<[f64; 6]>>> = vec![vec![None; 2 * N]; lines.len()];
    for (k, i, s) in found.into_iter().flatten() {
        got[k as usize][i as usize].get_or_insert(s);
    }
    got.into_iter()
        .enumerate()
        .map(|(k, row)| {
            // (A point just outside the elements' straight edges takes its neighbour's.)
            let near = |from: usize, i: usize| (from..from + N).filter(|&j| row[j].is_some()).min_by_key(|&j| j.abs_diff(from + i)).and_then(|j| row[j]).unwrap();
            if row[..N].iter().flatten().count() * 2 < N {
                return None;
            }
            let whole: Vec<[f64; 6]> = (0..N).map(|i| near(0, i)).collect();
            let (a, b) = spans[k].unwrap();
            let (deep, depth) = if many(k) > N && row[N..].iter().flatten().count() * 2 >= N { ((0..N).map(|i| near(N, i)).collect(), deep(k)) } else { (whole.clone(), b - a) };
            Some(Along { depth, whole, deep, wall: b - a })
        })
        .collect()
}

/// Edges of the input surface between two facets of a curved surface (they meet at a small
/// angle, under the 25 degree "sharp" limit). The tessellation approximates a smooth surface
/// there, and each such edge is a slight re-entrant or convex crease that the solid model
/// sees. Refining far below the facet size resolves those facet creases, not the real part:
/// on a faceted hole the peak then creeps upward with every refinement (a weak singularity
/// of the facets). Adaptive refinement therefore stops at about the facet size there.
pub(crate) struct CurvedFacets {
    segs: Vec<(P3, P3, f64)>,
    grid: HashMap<(i64, i64, i64), Vec<u32>>,
    cell: f64,
}

impl CurvedFacets {
    /// Those of a problem: none where its elements are curved onto the exact surface, which has no creases.
    pub(crate) fn of(p: &FeaProblem) -> CurvedFacets {
        if p.options.surface.is_some() { CurvedFacets::find(&[], &[]) } else { CurvedFacets::find(&p.vertices, &p.triangles) }
    }

    pub(crate) fn find(v: &[P3], t: &[[u32; 3]]) -> CurvedFacets {
        let mut map: HashMap<(u32, u32), Vec<usize>> = HashMap::default();
        for (i, f) in t.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                map.entry((a.min(b), a.max(b))).or_default().push(i);
            }
        }
        let nrm = |f: &[u32; 3]| unit(cross(sub(v[f[1] as usize], v[f[0] as usize]), sub(v[f[2] as usize], v[f[0] as usize])));
        let (lo_c, hi_c) = (0.5f64.to_radians().dcos(), 25f64.to_radians().dcos());
        let mut keys: Vec<(u32, u32)> = map.keys().copied().collect();
        keys.sort_unstable();
        let mut segs = Vec::new();
        for (a, b) in keys {
            let ts = &map[&(a, b)];
            if ts.len() != 2 {
                continue;
            }
            let c = dot3(nrm(&t[ts[0]]), nrm(&t[ts[1]]));
            if c < lo_c && c >= hi_c {
                let (pa, pb) = (v[a as usize], v[b as usize]);
                segs.push((pa, pb, dist(pa, pb)));
            }
        }
        let cell = if segs.is_empty() { 1.0 } else { (segs.iter().map(|s| s.2).sum::<f64>() / segs.len() as f64 * 2.0).max(1e-9) };
        let mut grid: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::default();
        for (i, &(a, b, _)) in segs.iter().enumerate() {
            let lo = [0, 1, 2].map(|k| (a[k].min(b[k]) / cell).floor() as i64);
            let hi = [0, 1, 2].map(|k| (a[k].max(b[k]) / cell).floor() as i64);
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        grid.entry((x, y, z)).or_default().push(i as u32);
                    }
                }
            }
        }
        CurvedFacets { segs, grid, cell }
    }

    /// Where `new` lowers the size of `old` near curved facets, keep it at the facet size
    /// (or the old size, if that was already finer). The size grid is coarser than the facets,
    /// so refinement balls nearby would otherwise spill onto them.
    pub(crate) fn floor_size(&self, old: &SizeGrid, new: &mut SizeGrid) {
        if self.segs.is_empty() || new.vals.len() != old.vals.len() {
            return;
        }
        let reach = new.cell * 3f64.sqrt();
        for k in 0..new.dims[2] {
            for j in 0..new.dims[1] {
                for i in 0..new.dims[0] {
                    let id = (k * new.dims[1] + j) * new.dims[0] + i;
                    if new.vals[id] >= old.vals[id] {
                        continue;
                    }
                    let p = [new.origin[0] + i as f64 * new.cell, new.origin[1] + j as f64 * new.cell, new.origin[2] + k as f64 * new.cell];
                    if let Some(fs) = self.facet_size_near(p, reach) {
                        new.vals[id] = new.vals[id].max(fs.min(old.vals[id]));
                    }
                }
            }
        }
    }

    /// The shortest curved-facet edge within `r` of `p`, if any.
    pub(crate) fn facet_size_near(&self, p: P3, r: f64) -> Option<f64> {
        if self.segs.is_empty() {
            return None;
        }
        let lo = [0, 1, 2].map(|k| ((p[k] - r) / self.cell).floor() as i64);
        let hi = [0, 1, 2].map(|k| ((p[k] + r) / self.cell).floor() as i64);
        if (0..3).map(|k| (hi[k] - lo[k] + 1) as f64).product::<f64>() > 4096.0 {
            // a huge query (coarse element on a finely faceted surface): scan everything
            return self.segs.iter().filter(|s| seg_dist(p, s.0, s.1) < r).map(|s| s.2).reduce(f64::min);
        }
        let mut best: Option<f64> = None;
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    if let Some(ids) = self.grid.get(&(x, y, z)) {
                        for &i in ids {
                            let (a, b, l) = self.segs[i as usize];
                            if best.is_none_or(|bb| l < bb) && seg_dist(p, a, b) < r {
                                best = Some(l);
                            }
                        }
                    }
                }
            }
        }
        best
    }
}

pub(crate) fn seg_dist(p: P3, a: P3, b: P3) -> f64 {
    let ab = sub(b, a);
    let t = (dot3(sub(p, a), ab) / dot3(ab, ab).max(1e-300)).clamp(0.0, 1.0);
    dist(p, add(a, scale(ab, t)))
}

/// One complete static solve on a given size field.
pub(crate) struct StaticSolve {
    pub model: Model,
    pub u: Vec<f64>,
    /// The nodes of the faces that only push, and whether each still touches.
    pub touched: Vec<(P3, bool)>,
    pub cg: sparse::CgReport,
    pub mesh_stats: tetmesh::MeshStats,
    pub mesh_time: Duration,
    pub solve_time: Duration,
}

/// Where every node goes, and on what it then rests.
struct Displaced {
    u: Vec<f64>,
    touched: Vec<(P3, bool)>,
    springs: Vec<(u32, [f64; 9])>,
    node_support: Vec<usize>,
    cg: sparse::CgReport,
}

/// What was solved lately, by all it follows from.
#[allow(clippy::type_complexity)]
static SOLVED: std::sync::Mutex<Vec<([u64; 2], std::sync::Arc<Displaced>)>> = std::sync::Mutex::new(Vec::new());

/// Numbers kept in `SOLVED` in all (32 MB).
const SOLVED_NUMBERS: usize = 4_000_000;

fn displaced(model: &mut Model, problem: &FeaProblem, touching: Option<&[(P3, bool)]>, deadline: Option<Instant>) -> Displaced {
    let dim = 3 * model.mesh.nodes.len();
    let mut u = vec![0.0; dim];
    let pushes = problem.supports.iter().any(|s| s.kind == SupportKind::Pushes);
    let mut cg = if pushes { sparse::CgReport { iterations: 0, rel_residual: 1.0, converged: false, timed_out: false } } else { solve_system(model, &model.f, &mut u, problem.options.solver_tolerance, deadline) };
    // Faces that only push: springs under the nodes that press on them and none under those
    // that come away, until each is on its side. The mesh is the same one throughout.
    let mut touched = Vec::new();
    if pushes {
        let mut rests = Rests::of(model, problem);
        if !model.mesh.through.is_empty() && rests.0.len() > 1100 {
            rests.gather(model, 900);
        }
        let rests = rests;
        let tol = problem.options.solver_tolerance;
        // Soft springs first: which part of the face is pressed then settles in a few rounds,
        // where against firm ones it comes away a row of elements a round. (Or from what
        // touched in the mesh before this one.)
        let mut firm: &[f64] = if touching.is_some() { &[1.0] } else { &[0.01, 0.1, 1.0] };
        let mut away = touching.map_or_else(|| vec![false; model.mesh.nodes.len()], |t| rests.as_before(model, t));
        // A sheet as its resting points see it, all else worked out: a round is one small solve.
        let few = !model.mesh.through.is_empty() && (1..=1100).contains(&rests.0.len());
        let mut last: Vec<u32> = rests.0.iter().map(|r| r.0).collect();
        last.sort_unstable();
        let bare = few.then(|| equations_of(&model.mesh, &model.d, &model.proj, &[], model.threads, worth::LAYER, &last, true));
        let ending = bare.and_then(|b| b.seen().map(<[f64]>::to_vec).map(|seen| (b, seen)));
        let few = ending.is_some();
        if let Some((mut system, seen)) = ending {
            let springs: HashMap<u32, [f64; 9]> = model.springs.iter().copied().collect();
            let push = system.left_open(&model.f);
            let n = push.len();
            let with = |firm: f64, away: &[bool]| {
                let mut a = seen.clone();
                for (k, &v) in last.iter().enumerate() {
                    if let (false, Some(s)) = (away[v as usize], springs.get(&v)) {
                        (0..9).for_each(|t| a[(3 * k + t % 3) * n + 3 * k + t / 3] += firm * s[t]);
                    }
                }
                a
            };
            let mut best = (f64::INFINITY, away.clone());
            let (mut been, mut one_by_one) = (std::collections::HashSet::new(), false);
            for _ in 0..60 {
                let x = crate::direct::dense(&with(firm[0], &away), &push);
                last.iter().enumerate().for_each(|(k, &v)| u[3 * v as usize..3 * v as usize + 3].copy_from_slice(&x[3 * k..3 * k + 3]));
                let wrong = rests.wrong(&u, &away);
                if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                    eprintln!("contact: {:.3}% of the push on the wrong side, firm {}, {} points", 100.0 * wrong, firm[0], last.len());
                }
                if firm.len() == 1 && wrong < best.0 {
                    best = (wrong, away.clone());
                }
                if firm.len() == 1 && wrong < 2e-3 {
                    break;
                }
                if firm.len() > 1 && wrong < 0.1 {
                    firm = &firm[1..];
                }
                if deadline.is_some_and(|d| Instant::now() > d) {
                    break;
                }
                // (Round in a circle: near enough, or from here on only the worst point at a time.)
                if firm.len() == 1 && !been.insert(away.clone()) {
                    if best.0 < 1e-2 || one_by_one {
                        break;
                    }
                    one_by_one = true;
                    been.clear();
                }
                if one_by_one {
                    let worst = Rests::into(&rests, &u).filter(|&(v, x, _)| away[v as usize] != (x < 0.0)).max_by(|a, b| (a.2 * a.1.abs()).total_cmp(&(b.2 * b.1.abs())));
                    worst.iter().for_each(|w| away[w.0 as usize] = !away[w.0 as usize]);
                } else {
                    away = rests.away(&u, model.mesh.nodes.len());
                }
            }
            away = best.1;
            let seen = with(1.0, &away);
            model.springs.retain(|s| !away[s.0 as usize]);
            rests.0.iter().filter(|r| away[r.0 as usize]).for_each(|r| model.node_support[r.0 as usize] = usize::MAX);
            system.close(&model.springs, &seen);
            model.equations = std::sync::Arc::new(system).into();
            u.fill(0.0);
            cg = solve_system(model, &model.f, &mut u, tol, deadline);
        }
        // Only the springs change from round to round.
        let (firmest, holds) = (model.springs.clone(), model.node_support.clone());
        let mut last = 1.0;
        let mut system = (!few).then(|| std::sync::Arc::new(equations_of(&model.mesh, &model.d, &model.proj, &[], model.threads, model.worth, &[], true)));
        for _ in 0..if few { 0 } else { 40 } {
            model.springs = firmest.iter().filter(|s| !away[s.0 as usize]).map(|&(v, k)| (v, k.map(|x| x * firm[0]))).collect();
            firmest.iter().for_each(|s| model.node_support[s.0 as usize] = if away[s.0 as usize] { usize::MAX } else { holds[s.0 as usize] });
            // (Taken back from where the last round had it.)
            let mut equations = system.take().or_else(|| model.equations.take()).expect("made before, or in the round before");
            std::sync::Arc::get_mut(&mut equations).expect("nobody else has them").relink(&[], &model.springs);
            model.equations = equations.into();
            // Which side each is on shows long before the solve is exact: roughly at first,
            // closer where the answer starts from.
            cg = solve_system(model, &model.f, &mut u, tol.max(if firm.len() > 1 || last > 0.05 { 3e-2 } else { 1e-3 }), deadline);
            let wrong = rests.wrong(&u, &away);
            if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                eprintln!("contact: {:.3}% of the push on the wrong side after {} iterations, firm {}", 100.0 * wrong, cg.iterations, firm[0]);
            }
            cg.timed_out |= deadline.is_some_and(|d| Instant::now() > d);
            if cg.timed_out {
                break;
            }
            // (Rough solves only while much is on the wrong side: it ends on a close one.)
            let rough = last > 0.05;
            last = wrong;
            if firm.len() == 1 && wrong < 2e-3 && !rough {
                cg = solve_system(model, &model.f, &mut u, tol, deadline);
                break;
            }
            if firm.len() > 1 && wrong < 0.1 {
                firm = &firm[1..];
                last = 1.0;
            }
            away = rests.away(&u, model.mesh.nodes.len());
        }
        touched = rests.0.iter().map(|r| (model.mesh.nodes[r.0 as usize], !away[r.0 as usize])).collect();
    }
    Displaced { u, touched, springs: model.springs.clone(), node_support: model.node_support.clone(), cg }
}

pub(crate) fn solve_on(problem: &FeaProblem, size: &SizeGrid, deadline: Option<Instant>, mesh_deadline: Option<Instant>, max_tets: usize, touching: Option<&[(P3, bool)]>) -> Result<StaticSolve, FeaError> {
    let t0 = Instant::now();
    let (mut model, lin) = build_model(problem, size, mesh_deadline, max_tets)?;
    let mesh_time = t0.elapsed();
    let t1 = Instant::now();
    // (The same mesh, held and loaded the same, comes up again where a longer run starts from the mesh a
    // shorter one ended on.)
    let mut key = system_key(&model.mesh, &model.d, &model.proj, &model.springs, model.worth);
    key.nums(model.f.iter().chain([&problem.options.solver_tolerance]));
    key.nums(problem.supports.iter().filter(|s| s.kind == SupportKind::Pushes).flat_map(|s| &s.triangles).map(|&t| t as f64).collect::<Vec<_>>().iter());
    touching.iter().copied().flatten().for_each(|(p, on)| {
        key.nums(p);
        key.word(*on as u64);
    });
    let kept = || SOLVED.lock().unwrap_or_else(|e| e.into_inner());
    let mut fresh = None;
    let done = crate::pool::once(
        key.0,
        || kept().iter().find(|s| s.0 == key.0).map(|s| s.1.clone()),
        || {
            let large = model.mesh.tets.len() > ALONE_TETS;
            let mut work = || std::sync::Arc::new(displaced(&mut model, problem, touching, deadline));
            let s = if large { crate::pool::alone(work) } else { work() };
            if s.cg.converged {
                let mut all = kept();
                all.push((key.0, s.clone()));
                while all.iter().map(|s| s.1.u.len()).sum::<usize>() > SOLVED_NUMBERS {
                    drop(all.remove(0));
                }
            }
            fresh = Some(());
            s
        },
    );
    if fresh.is_none() {
        model.springs = done.springs.clone();
        model.node_support = done.node_support.clone();
    }
    let (u, touched, cg) = (done.u.clone(), done.touched.clone(), done.cg.clone());
    let solve_time = t1.elapsed();
    Ok(StaticSolve { model, u, touched, cg, mesh_stats: lin.stats.clone(), mesh_time, solve_time })
}

/// How stiff what a part rests on is: like this many times its own plastic, a millimetre thick
/// (plaster, wood and paint give about as much). Contact settles in a few rounds with it: which
/// way a point goes says whether it is on or away, over the whole face at once. Against a
/// perfectly hard wall the contact came away one row of elements a round.
const PUSH_STIFFNESS: f64 = 0.1;

/// The most a face a part stands on grips it sideways, beside the push back: as stiff as a glued one.
const GRIP: f64 = 0.3;
/// The least: enough to say where it is, and far too little to keep a beam's feet from spreading.
const LOOSE: f64 = 1e-5;

/// All that pushes on a part, N, and all that turns it by itself, N mm. None where it is moved so far, by a force nobody knows yet.
fn pushes_of(problem: &FeaProblem) -> Option<(P3, P3)> {
    let corner = |t: u32| problem.triangles[t as usize].map(|v| problem.vertices[v as usize]);
    let (mut push, mut turn) = ([0.0; 3], [0.0; 3]);
    for l in &problem.loads {
        match l {
            Load::Force { force, .. } | Load::Point { force, .. } => push = add(push, *force),
            Load::Pressure { triangles, pressure, .. } => {
                for &t in triangles {
                    let [a, b, c] = corner(t);
                    push = add(push, scale(cross(sub(b, a), sub(c, a)), -0.5 * pressure));
                }
            }
            Load::Torque { torque, .. } => turn = add(turn, *torque),
            // (g/cm3 times mm3 is mg.)
            Load::Gravity { g } => push = add(push, scale(*g, 9.80665e-6 * problem.material.density * crate::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs())),
            Load::Pull(_) => return None,
            Load::Warmth(_) => {}
        }
    }
    Some((push, turn))
}

/// The same of parts that are solved together, for each support of each. Where something else holds any of them, what they rest
/// on only pushes: gripped as if glued, the guides beside a ram took nine tenths of what it pressed on a plate with. Where all
/// of it only rests, what the loads press it onto grips it, and nothing else does.
pub(crate) fn grips_of(parts: &[FeaProblem]) -> Vec<Vec<f64>> {
    let every = |k: f64| parts.iter().map(|p| vec![k; p.supports.len()]).collect::<Vec<_>>();
    if parts.iter().flat_map(|p| &p.supports).any(|s| s.kind != SupportKind::Pushes) {
        return every(0.0);
    }
    let Some(all) = parts.iter().map(pushes_of).collect::<Option<Vec<_>>>() else { return every(GRIP) };
    let (push, turn) = all.iter().fold(([0.0; 3], [0.0; 3]), |s, x| (add(s.0, x.0), add(s.1, x.1)));
    let mut feet: Vec<P3> = Vec::new();
    let ways: Vec<Vec<P3>> = parts.iter().map(|p| p.supports.iter().map(|s| {
        let mut out = [0.0; 3];
        for &t in &s.triangles {
            let [a, b, c] = p.triangles[t as usize].map(|v| p.vertices[v as usize]);
            out = add(out, cross(sub(b, a), sub(c, a)));
            feet.extend([a, b, c]);
        }
        if norm(out) > 0.0 { unit(out) } else { out }
    }).collect()).collect();
    let Some(out) = ways.iter().flatten().copied().max_by(|a, b| dot3(push, *a).total_cmp(&dot3(push, *b))) else { return every(0.0) };
    let into = dot3(push, out);
    if into <= 1e-9 {
        // (With nothing on it at all, as where only screws are drawn up, it has to be somewhere.)
        return every(if norm(push) + norm(turn) > 1e-9 { 0.0 } else { GRIP });
    }
    let (lo, hi) = bbox(&feet);
    let along = norm(sub(push, scale(out, into))) + dot3(turn, out).abs() / (0.5 * norm(sub(hi, lo))).max(1.0);
    let grip = (0.1 * along / into).clamp(LOOSE, GRIP);
    ways.iter().map(|w| w.iter().map(|n| if dot3(*n, out) > 0.99 { grip } else { 0.0 }).collect()).collect()
}

/// How stiffly the faces a part stands on grip it sideways. Friction holds it against what pushes
/// it along them, not its feet from sliding apart as it bends: a stiff grip there made a shelf on
/// its ledges three times too stiff. So it goes by how much of what presses it on pushes it along.
fn grip_of(problem: &FeaProblem, mesh: &QuadMesh, tri_support: &[Vec<usize>]) -> f64 {
    let (mut on, mut area) = ([0.0; 3], 0.0);
    let mut feet: Vec<P3> = Vec::new();
    for face in mesh.boundary.iter().filter(|f| !tri_support[f.source_tri as usize].is_empty()) {
        let (a, n, c) = face_area_normal(face, &mesh.nodes);
        on = add(on, scale(n, a));
        area += a;
        feet.push(c);
    }
    if problem.options.grips || norm(on) < 0.5 * area {
        // (Or held between faces that look different ways.)
        return GRIP;
    }
    let out = unit(on);
    let (lo, hi) = bbox(&feet);
    let half = (0.5 * norm(sub(hi, lo))).max(1.0);
    let Some((push, turn)) = pushes_of(problem) else { return GRIP };
    let twist = dot3(turn, out).abs();
    let into = dot3(push, out);
    let along = norm(sub(push, scale(out, into))) + twist / half;
    if into <= 0.0 { GRIP } else { (0.1 * along / into).clamp(LOOSE, GRIP) }
}

/// The nodes of the faces that only push: which way each goes in, and its spring.
pub(crate) struct Rests(pub(crate) Vec<(u32, P3, f64)>);

impl Rests {
    pub(crate) fn of(model: &Model, problem: &FeaProblem) -> Rests {
        let only: std::collections::HashSet<u32> = problem.supports.iter().filter(|s| s.kind == SupportKind::Pushes).flat_map(|s| s.triangles.iter().copied()).collect();
        let mut at: std::collections::BTreeMap<u32, P3> = Default::default();
        for f in model.mesh.boundary.iter().filter(|f| only.contains(&f.source_tri)) {
            let (a, n, _) = face_area_normal(f, &model.mesh.nodes);
            for &v in &f.v[3..] {
                let sum = at.entry(v).or_default();
                *sum = add(*sum, scale(n, a / 3.0));
            }
        }
        let k = PUSH_STIFFNESS * problem.material.stiffness()[2][2];
        // (Those something else holds as well are not its own.)
        let own = |v: u32| {
            let s = model.node_support[v as usize];
            s == usize::MAX || problem.supports[s].kind == SupportKind::Pushes
        };
        Rests(at.into_iter().filter(|x| own(x.0) && norm(x.1) > 0.0).map(|(v, n)| (v, unit(n), k * norm(n))).collect())
    }

    /// Has fewer of them, `most` at the most, each for those around it: a sheet that lies on
    /// something wide does so at more points than it can bend between.
    fn gather(&mut self, model: &mut Model, most: usize) {
        let at = |v: u32| model.mesh.nodes[v as usize];
        let whole: f64 = self.0.iter().map(|r| r.2).sum();
        let (lo, hi) = self.0.iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), r| {
            let p = at(r.0);
            (std::array::from_fn(|k| f64::min(lo[k], p[k])), std::array::from_fn(|k| f64::max(hi[k], p[k])))
        });
        let mut wide = norm(sub(hi, lo)) / (most as f64).sqrt() / 2.0;
        let boxes = loop {
            let mut boxes: std::collections::BTreeMap<[i64; 3], Vec<usize>> = Default::default();
            for (i, r) in self.0.iter().enumerate() {
                let p = at(r.0);
                boxes.entry(std::array::from_fn(|k| ((p[k] - lo[k]) / wide) as i64)).or_default().push(i);
            }
            if boxes.len() <= most || !(whole > 0.0 && wide > 0.0) {
                break boxes;
            }
            wide *= 1.15;
        };
        let mut springs: HashMap<u32, [f64; 9]> = model.springs.iter().copied().collect();
        let mut kept = Vec::new();
        for of in boxes.values() {
            let k: f64 = of.iter().map(|&i| self.0[i].2).sum();
            let mid = scale(of.iter().fold([0.0; 3], |s, &i| add(s, scale(at(self.0[i].0), self.0[i].2))), 1.0 / k);
            let n = unit(of.iter().fold([0.0; 3], |s, &i| add(s, scale(self.0[i].1, self.0[i].2))));
            // (The one nearest the middle of them; of two as near, the first.)
            let far = |i: usize| norm(sub(at(self.0[i].0), mid));
            let one = of.iter().copied().fold(of[0], |a, b| if far(b) < far(a) - 1e-9 { b } else { a });
            let mut sum = [0.0; 9];
            for &i in of {
                let v = self.0[i].0;
                if let Some(s) = springs.remove(&v) {
                    (0..9).for_each(|q| sum[q] += s[q]);
                }
                if i != one {
                    model.node_support[v as usize] = usize::MAX;
                }
            }
            springs.insert(self.0[one].0, sum);
            kept.push((self.0[one].0, n, k));
        }
        kept.sort_unstable_by_key(|r| r.0);
        self.0 = kept;
        let mut springs: Vec<(u32, [f64; 9])> = springs.into_iter().collect();
        springs.sort_unstable_by_key(|s| s.0);
        model.springs = springs;
    }

    /// How far each goes in.
    fn into<'a>(&'a self, u: &'a [f64]) -> impl Iterator<Item = (u32, f64, f64)> + 'a {
        self.0.iter().map(move |&(v, n, k)| (v, dot3([u[3 * v as usize], u[3 * v as usize + 1], u[3 * v as usize + 2]], n), k))
    }

    fn away(&self, u: &[f64], nodes: usize) -> Vec<bool> {
        let mut l = vec![false; nodes];
        self.into(u).for_each(|(v, x, _)| l[v as usize] = x < 0.0);
        l
    }

    /// Each node on or away as the nearest one of another mesh was.
    fn as_before(&self, model: &Model, before: &[(P3, bool)]) -> Vec<bool> {
        let mut l = vec![false; model.mesh.nodes.len()];
        for r in &self.0 {
            let p = model.mesh.nodes[r.0 as usize];
            let near = before.iter().min_by(|a, b| dist(a.0, p).total_cmp(&dist(b.0, p)));
            l[r.0 as usize] = near.is_some_and(|n| !n.1);
        }
        l
    }

    /// How much of the push is on the wrong side in a solve with those `away`: pulling, or
    /// missing where a node goes in with nothing under it, as a share of all of it.
    fn wrong(&self, u: &[f64], away: &[bool]) -> f64 {
        let (mut right, mut wrong) = (0.0, 0.0);
        for (v, x, k) in self.into(u) {
            if away[v as usize] == (x < 0.0) {
                right += k * x.max(0.0);
            } else {
                wrong += k * x.abs();
            }
        }
        if wrong > 0.0 { wrong / (right + wrong) } else { 0.0 }
    }
}

/// Solve K u = f with AMG-preconditioned CG (block-Jacobi CG as a fallback).
/// Past this relative residual a solve stopped short of converging is no approximation of the
/// answer (callers refuse it); below it, with a warning, it is close.
pub const USABLE_RESIDUAL: f64 = 5e-2;

/// How well the equations are solved, and the forces in balance, in a result that answers anything.
const SOLVED_TO: f64 = 1e-3;
const BALANCED_TO: f64 = 5e-3;

/// Which piece of the mesh each node is in (pieces that touch nowhere are apart), and whether each
/// piece is held at all.
fn pieces(model: &Model) -> (Vec<u32>, std::collections::BTreeMap<u32, bool>) {
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    let mut up: Vec<u32> = (0..model.mesh.nodes.len() as u32).collect();
    for t in &model.mesh.tets {
        let mut a = root(&mut up, t[0]);
        for &x in &t[1..4] {
            let b = root(&mut up, x);
            let (low, high) = (a.min(b), a.max(b));
            up[high as usize] = low;
            a = low;
        }
        // (A middle belongs to its edge.)
        t[4..].iter().for_each(|&m| up[m as usize] = a);
    }
    let mut held: std::collections::BTreeMap<u32, bool> = Default::default();
    for i in 0..up.len() {
        let of = root(&mut up, i as u32);
        up[i] = of;
        *held.entry(of).or_default() |= model.node_support[i] != usize::MAX;
    }
    (up, held)
}

/// Whether the part is in pieces and nothing holds one of them: that one rings at no rate at all.
pub(crate) fn loose(model: &Model) -> bool {
    let held = pieces(model).1;
    held.len() > 1 && held.values().any(|held| !held)
}

/// Whether a piece of the mesh that touches no other and that nothing holds has a load on it:
/// nothing can balance that, so there is no answer to look for.
fn adrift(model: &Model, f: &[f64]) -> bool {
    let (of, held) = pieces(model);
    // Of each piece: the sum of its loads and of their sizes.
    let mut loads: std::collections::BTreeMap<u32, (P3, f64)> = Default::default();
    for (of, f) in of.iter().zip(f.chunks_exact(3)) {
        let load = [f[0], f[1], f[2]];
        let to = loads.entry(*of).or_default();
        *to = (add(to.0, load), to.1 + norm(load));
    }
    held.len() > 1 && loads.iter().any(|(of, (sum, size))| !held[of] && norm(*sum) > 1e-6 * size)
}

/// A solve stopped by `deadline` says so (`timed_out`): callers refuse it rather than use it.
pub(crate) fn solve_system(model: &Model, f: &[f64], u: &mut [f64], tol: f64, deadline: Option<Instant>) -> sparse::CgReport {
    if adrift(model, f) {
        u.fill(0.0);
        return sparse::CgReport { iterations: 0, rel_residual: 1.0, converged: false, timed_out: false };
    }
    // (a quarter of the tolerance: the multigrid's last residual is smooth, so it adds up over
    // a held face; this keeps the reactions balancing the loads as closely as before)
    let rep = model.system().solve(f, u, &CgOptions { tol: tol * 0.25, max_iter: 2_000, deadline, threads: 0 }, false);
    if rep.converged || rep.timed_out {
        return rep;
    }
    // Walls thin for the size of the part: hundreds of steps get no nearer, where a factor of the
    // equations is little work for how many they are (a wall is nearly flat).
    let by_factor = equations_of(&model.mesh, &model.d, &model.proj, &model.springs, model.threads, worth::LAST, &[], false);
    let direct = by_factor.direct();
    let mut r2 = if direct { by_factor.solve(f, u, &CgOptions { tol: tol * 0.25, max_iter: 2_000, deadline, threads: 0 }, false) } else { rep.clone() };
    drop(by_factor);
    if !r2.converged && !r2.timed_out {
        // (So much work and no more, by the size of the mesh: on a large one all the steps it might
        // take are hours. What is short of the answer then is not taken for it.)
        let steps = (PLAIN_WORK / model.mesh.nodes.len().max(1)).clamp(2_000, 50_000);
        r2 = model.system().solve(f, u, &CgOptions { tol, max_iter: steps, deadline, threads: 0 }, true);
    }
    r2.iterations += rep.iterations;
    r2
}

/// The most steps of the plainest way there is times the nodes each goes over: some minutes.
const PLAIN_WORK: usize = 1_000_000_000;

/// The furthest any node goes.
fn furthest(mesh: &QuadMesh, u: &[f64]) -> Peak {
    let mut pd = Peak { value: 0.0, at: mesh.nodes[0] };
    for (d, p) in u.chunks_exact(3).zip(&mesh.nodes) {
        let d = norm([d[0], d[1], d[2]]);
        if d > pd.value {
            pd = Peak { value: d, at: *p };
        }
    }
    pd
}

/// A result from one mesh's displacements, judged as [`solve`] judges its own, of a part that others press on.
/// `sheared`: what goes through the spots it is joined to others at, as a whole.
#[allow(clippy::too_many_arguments)]
pub(crate) fn result_under(model: &Model, problem: &FeaProblem, judge: &Judge, size: &SizeGrid, u: &[f64], cg: &sparse::CgReport, strips: &Strips, sheared: &[crate::patches::Sheared]) -> (FeaResult, Read) {
    let mesh = &model.mesh;
    let displacement: Vec<P3> = u.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let es = element_stresses(mesh, &model.d, &displacement, model.threads);
    let mut rec = recover(mesh, &es);
    if mesh.through.is_empty() {
        calm(problem, size, mesh, &es, &mut rec.stress);
    }
    let (mut figures, feet) = Figures::read_under(judge, problem, mesh, &rec.stress, &es, &Default::default());
    // A metal that gives is not used up where the skin under a pin is at yield: it is shut in there and lies the
    // better for it. Under the strip what pulls counts, and how hard the strip is pressed; or the stress as it is,
    // where that is less. (So that more load never counts for less.)
    let (mut judged, mut by_strips, mut hard) = (None, false, Vec::new());
    if problem.options.carries.is_none() && !strips.gives.is_empty() {
        let counted = strips.gives.counted();
        let cut: Vec<[f64; 6]> = crate::pool::runs(mesh.nodes.len(), 256, |i| counted(mesh.nodes[i], &rec.stress[i]));
        let mut vm = Figures::read_under(judge, problem, mesh, &rec.stress, &es, &strips.gives).0.vm;
        let pressed = strips.counts.filter(|c| c.value > vm.peak.value);
        if let Some(counts) = pressed {
            (vm.peak, vm.at, vm.wall) = (counts, None, None);
        }
        // (Where both come to the same, what is under the strip decides nothing either: a pin at 761 MPa where it
        // stands on its block, over 640, was "not proven", for want of elements where the skin of its side is pressed.)
        if vm.peak.value <= figures.vm.peak.value {
            by_strips = !strips.gives.spots.is_empty() && vm.peak.value < figures.vm.peak.value;
            hard = if pressed.is_some() { strips.hard.clone() } else { Vec::new() };
            figures.vm = vm;
            judged = Some(cut);
        }
    }
    let pushed = pushed(model, u);
    let by_patch = figures.no_less_than(problem, &[sheared, &sheared_at_holds(model, problem, &pushed)[..]].concat());
    if by_patch {
        (by_strips, hard) = (false, Vec::new());
    }
    let stress = judged.as_ref().unwrap_or(&rec.stress);
    // (Sheet one element through is read right through it.)
    let nearly = if problem.options.layer.is_some() {
        Vec::new()
    } else {
        let v: Vec<f64> = stress.iter().map(von_mises).collect();
        let on = judge.counts(mesh, &v);
        let least = HOT * figures.vm.peak.value;
        let hot = (0..v.len()).filter(|&i| v[i] >= least && on[i] && (problem.options.carries.is_some() || feet.may_be(mesh.nodes[i], &stress[i], &von_mises, least))).map(|i| mesh.nodes[i]);
        // (And the place it is judged at, which may be between them: a lug read 395 MPa where the edge of its hole
        // leaves off, with no node near it that hot and a coarse pin against it, and 316 with a fine one.)
        hot.chain((judged.is_some() && hard.is_empty()).then_some(figures.vm.peak.at)).collect()
    };
    let read = Read { hot: figures.hot(judge, &feet, problem, mesh, stress), pressed: Vec::new(), nearly, hard, figures, errs: rec.elem_err.clone(), total: rec.total_err };
    let mut result = result(model, problem, &std::sync::Arc::new(size.clone()), judge, &read.figures, displacement, es, rec, cg, u, &pushed);
    (result.by_its_strips, result.by_its_patch) = (by_strips, by_patch);
    (result, read)
}

/// What a solve on one mesh comes to.
#[allow(clippy::too_many_arguments)]
fn result(model: &Model, problem: &FeaProblem, size: &std::sync::Arc<SizeGrid>, judge: &Judge, f: &Figures, displacement: Vec<P3>, es: Vec<[[f64; 6]; 4]>, rec: Recovered, cg: &sparse::CgReport, u: &[f64], pushed: &[P3]) -> FeaResult {
    let mesh = &model.mesh;
    let n = mesh.nodes.len();
    let load = judge.under_load(f.vm.peak.at);
    let (at_rims, at_spikes) = judge.at_spikes(mesh, &rec.stress.iter().map(von_mises).collect::<Vec<_>>());
    FeaResult {
        mesh: mesh.clone(),
        displacement,
        max_displacement: furthest(mesh, u),
        max_von_mises: f.vm.raw,
        max_von_mises_away_from_sharp_edges: (f.vm.raw.value != f.vm.peak.value).then_some(f.vm.peak),
        by_its_strips: false,
        by_its_patch: false,
        point_load_radius: load.as_ref().map(|l| l.1),
        peak_under_point_load: load.map(|l| l.0),
        max_principal: f.p1,
        min_principal: f.p3,
        max_layer_tension: f.lt.map(|l| l.peak),
        ways: f.ways.map(|w| w.map(|w| w.peak)),
        weakest: f.weak.map(|w| (w.peak, w.of)),
        lasts: f.last.map(|l| l.peak),
        of: (f.vm.of, f.last.map_or(f.vm.of, |l| l.of)),
        carried_to: f.vm.wall,
        at_a_stretch: f.vm.goes_on,
        reactions: reactions(model, problem, pushed),
        applied_total: model.applied_total,
        applied_turn: model.mesh.nodes.iter().zip(model.f_full.chunks_exact(3)).fold([0.0; 3], |a, (p, f)| add(a, cross(*p, [f[0], f[1], f[2]]))),
        applied_size: model.applied_size,
        error_estimate: (rec.total_err / rec.norm2.max(1e-300)).sqrt(),
        peak_change: None,
        lasts_change: None,
        movement_change: None,
        converged: cg.converged,
        sizes: size.clone(),
        singular_peak: f.vm.raw.value > 1.15 * f.vm.peak.value && f.vm.spike == Some(Kind::Corner),
        notes: Vec::new(),
        stats: FeaStats { tets: mesh.tets.len(), nodes: n, dofs: 3 * n, cg_iterations: cg.iterations, cg_residual: cg.rel_residual, ..Default::default() },
        von_mises: rec.stress.iter().map(von_mises).collect(),
        at_rims,
        at_spikes,
        stress: rec.stress,
        elem_stress: es,
    }
}

/// The most tetrahedra of any one mesh: what the solver has room for in about 8 GB.
pub const MOST_TETS: usize = 1_200_000;

/// A mesh of more is solved with no other such beside it: it takes a gigabyte or more.
pub(crate) const ALONE_TETS: usize = 100_000;

/// Solve a linear static problem: mesh, assemble, solve, recover stresses, and refine where the
/// estimated error is high and where the part is judged, until what it is judged by no longer moves
/// ([`FeaOptions::peak_tolerance`]). How far it goes hangs on the part and never on the time it takes:
/// a run past its budget is refused ([`FeaError::OutOfTime`]). See the module docs.
pub fn solve(problem: &FeaProblem) -> Result<FeaResult, FeaError> {
    let start = Instant::now();
    let clock = crate::budget::CpuClock::start();
    let opts = &problem.options;
    let deadline = start + opts.budget;
    let out_of_time = |stage: &str| FeaError::OutOfTime { stage: stage.to_string(), budget: opts.budget, used: Some(clock.used()) };
    let (lo, hi) = bbox(&problem.vertices);
    let volume = tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs();
    let h0 = opts.size.unwrap_or_else(|| auto_size(volume, opts.initial_tets));
    let longest = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
    let res = ((longest / (h0 * 0.5)).ceil() as usize).clamp(4, 128);
    let mut size = SizeGrid::uniform(lo, hi, h0, res);
    let patched = patched(problem, volume);
    let problem = patched.as_ref().unwrap_or(problem);
    finer_at_patches(problem, &mut size);
    if let Some(s) = &opts.sizes {
        size = (**s).clone();
    }
    let judge = Judge::new(problem, &[]);
    // Curved onto the exact surface, the elements follow it below the facet size too.
    let curved = if opts.surface.is_some() { CurvedFacets::find(&[], &[]) } else { CurvedFacets::of(problem) };
    let lab = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();

    let mut notes = Vec::new();
    let mut best: Option<(FeaResult, Figures)> = None;
    let mut iteration = 0usize;
    let (mut mesh_total, mut solve_total) = (Duration::ZERO, Duration::ZERO);
    let mut touched: Option<Vec<(P3, bool)>> = None;
    let mut settled = false;
    let mut change = None;
    let mut lasting = None;
    let mut bent = None;
    // How many meshes in a row, each finer beside the spikes, changed nothing at all, there neither; and the sizes of the
    // last one with the highest stress there.
    let (mut still, mut beside) = (0, None::<(SizeGrid, f64)>);
    // How small elements may get where the shape says when they are small enough: smaller once that
    // was not.
    let mut floor = 1.0;
    let mut facet_limited = false;
    // What the sizes asked for now were made from.
    let mut from: Option<(SizeGrid, Read, Option<Vec<f64>>)> = None;
    let written = crate::calculix::begin("static");
    loop {
        let first = best.is_none();
        let max_tets = opts.first_max_tets.filter(|_| first).map_or(opts.max_tets, |m| m.min(opts.max_tets));
        let s = match solve_on(problem, &size, Some(deadline), Some(deadline), max_tets, touched.as_deref()) {
            Ok(s) => s,
            // (A refinement cut short is no result, and the mesh before it would make the answer
            // hang on how busy the machine is.)
            Err(e) if first || matches!(e, FeaError::Mesh(MeshError::Budget { .. } | MeshError::Hair { .. })) => return Err(e),
            // (No room for it: finer only where the part is judged.)
            Err(FeaError::Mesh(MeshError::TooManyElements { .. })) if from.is_some() => {
                let ((was, read, moved), (b, _)) = (from.take().expect("just seen"), best.as_ref().expect("not the first"));
                match finer_by(problem, &judge, &curved, &was, &b.mesh, &read, moved.as_deref(), &mut floor, 0.5, 0.0) {
                    Some(s) => size = s,
                    None => break,
                }
                continue;
            }
            Err(e) => {
                notes.push(format!("note: refinement {iteration} failed ({e}); result is from the previous mesh"));
                break;
            }
        };
        touched = Some(s.touched.clone()).filter(|t| !t.is_empty());
        if s.cg.timed_out && !s.cg.converged || Instant::now() > deadline {
            return Err(out_of_time(if first { "solving the first mesh" } else { "solving a refined mesh" }));
        }
        mesh_total += s.mesh_time;
        solve_total += s.solve_time;
        let mesh = &s.model.mesh;
        let up: Vec<P3> = s.u.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let es = element_stresses(mesh, &s.model.d, &up, s.model.threads);
        crate::calculix::write(written.as_ref(), &s.model, crate::calculix::Asked::Static(&s.u, &es));
        let mut rec = recover(mesh, &es);
        if mesh.through.is_empty() {
            calm(problem, &size, mesh, &es, &mut rec.stress);
        }
        if !s.cg.converged && !first {
            notes.push(format!("note: the solver did not converge on refinement {iteration} (residual {:.1e}); reporting the previous mesh", s.cg.rel_residual));
            break;
        }
        let (mut figures, feet) = Figures::read_under(&judge, problem, mesh, &rec.stress, &es, &Default::default());
        let pushed = pushed(&s.model, &s.u);
        let by_patch = figures.no_less_than(problem, &sheared_at_holds(&s.model, problem, &pushed));
        let read = Read { hot: figures.hot(&judge, &feet, problem, mesh, &rec.stress), pressed: Vec::new(), nearly: Vec::new(), hard: Vec::new(), figures, errs: rec.elem_err.clone(), total: rec.total_err };
        let spiked = (problem.material.axis().is_none() && problem.options.layer.is_none()).then(|| read.figures.beside_spikes(&judge, mesh, &rec.stress));
        let mut now = result(&s.model, problem, &std::sync::Arc::new(size.clone()), &judge, &read.figures, up, es, rec, &s.cg, &s.u, &pushed);
        now.by_its_patch = by_patch;
        let stats = &mut now.stats;
        stats.min_dihedral_deg = s.mesh_stats.min_dihedral_deg;
        (stats.curved_tets, stats.straight_tets) = s.model.curved;
        (stats.refinements, stats.mesh_time, stats.solve_time, stats.total_time) = (iteration, mesh_total, solve_total, start.elapsed());
        if !s.cg.converged {
            // the first solve stopped at its iteration limit: partial result
            if !(s.cg.rel_residual < 1e-3) {
                return Err(FeaError::Unbalanced { residual: s.cg.rel_residual });
            }
            notes.push(format!(
                "warning: solver stopped at its iteration limit before converging (residual {:.1e}); displacements and stresses are approximate, use a coarser size",
                s.cg.rel_residual
            ));
            best = Some((now, read.figures.clone()));
            break;
        }
        // How far each figure moved from the mesh before. (One far under the peak decides nothing.)
        let moved: Option<Vec<f64>> = best.as_ref().map(|(_, b): &(FeaResult, Figures)| read.figures.moved(b, 0.0, opts.takes.as_ref()));
        // (The mesh before, over again: nothing was made finer, and nothing is shown by it.)
        if best.as_ref().is_some_and(|(b, _)| b.mesh.tets == mesh.tets) {
            facet_limited = true;
            break;
        }
        bent = best.as_ref().map(|(b, _)| (b.max_displacement.value - now.max_displacement.value).abs() / now.max_displacement.value.max(1e-300));
        change = moved.as_ref().map(|m| m.iter().copied().fold(0.0, f64::max));
        if lab {
            eprintln!(
                "  step {iteration}: {} tets, judged by {:?}, {:?}, highest {:.4}, moves {:.5}, error {:.3}, {:.1} s",
                mesh.tets.len(),
                read.figures.judged().iter().map(|f| format!("{:.4} at {} ({:?}, wall {:?}, spike {:?})", f.peak.value, fmt_p(f.peak.at), f.at, f.wall, f.spike)).collect::<Vec<_>>(),
                read.figures.vm.at,
                read.figures.vm.raw.value,
                now.max_displacement.value,
                now.error_estimate,
                start.elapsed().as_secs_f64()
            );
        }
        best = Some((now, read.figures.clone()));
        // (A tube twisted is stressed alike from end to end, where it is held too, and no spike stands there. How fine a
        // mesh one would need is no matter then: it said it may be off by half of itself, and moved by a ten-thousandth.)
        if let Some((most, at)) = spiked {
            let calm = !at.is_empty()
                && change.is_some_and(|c| c <= STILL)
                && beside.as_ref().is_some_and(|(was, m)| (m - most).abs() <= STILL * most && at.iter().all(|&p| size.at(p) <= 0.75 * was.at(p)));
            still = if calm { still + 1 } else { 0 };
            beside = Some((size.clone(), most));
        }
        lasting = read.figures.last.and(moved.as_ref()).and_then(|m| m.last()).map(|&c| (c, c <= opts.peak_tolerance && !coarse_at(&judge, &curved, &size, &read, read.figures.judged().len() - 1)));
        settled = change.is_some_and(|c| c <= opts.peak_tolerance)
            && bent.is_some_and(|b| b <= 0.6 * opts.peak_tolerance)
            && (still >= 2 || !coarse(&judge, &curved, &size, &read));
        if !opts.adaptive || settled || iteration >= opts.max_refinements {
            break;
        }
        let Some(new_size) = finer(problem, &judge, &curved, &size, mesh, &read, moved.as_deref(), &mut floor) else {
            // every element worth refining already matches the facets of the curved faces around it:
            // a finer mesh would only resolve the tessellation
            facet_limited = true;
            break;
        };
        from = Some((std::mem::replace(&mut size, new_size), read, moved));
        iteration += 1;
    }
    let (mut result, figures) = best.expect("at least one solve");
    crate::calculix::judge_theirs(problem, &judge, result.applied_total, (figures.vm.peak, result.max_displacement.value));
    // convergence and singularity judgement
    result.peak_change = change;
    result.lasts_change = lasting.map(|(c, sure)| (c, sure && result.stats.cg_residual <= opts.solver_tolerance * 1.0001));
    result.movement_change = bent;
    result.converged = result.stats.cg_residual <= opts.solver_tolerance * 1.0001 && (!opts.adaptive || settled);
    if let Some(name) = &result.peak_under_point_load {
        notes.push(format!(
            "note: the peak von Mises stress {:.3} MPa at {} is under the point load '{name}': a point load is spread over a patch {:.1} mm in radius (set by the part's size), so the stress there is set by that patch; to judge the part under the load, spread it over the face it really presses on",
            figures.vm.peak.value,
            fmt_p(figures.vm.peak.at),
            result.point_load_radius.unwrap_or(0.0),
        ));
    }
    let (raw, by) = (figures.vm.raw, figures.vm.peak);
    if raw.value > 1.15 * by.value {
        match figures.vm.spike {
            Some(Kind::Corner) => notes.push(format!(
                "warning: the peak von Mises stress {:.3} MPa at {} is on a sharp inside edge, where stress has no finite value (it grows as the mesh is refined). Round that edge with a fillet. Judged by what the wall there carries and by the stress past a quarter of its thickness: {:.3} MPa at {}",
                raw.value,
                fmt_p(raw.at),
                by.value,
                fmt_p(by.at)
            )),
            Some(Kind::Rim(s)) => notes.push(format!(
                "note: the peak von Mises stress {:.3} MPa at {} is on the rim of fixed support '{}', where a perfectly rigid clamp makes a spike a real mount spreads out; what the wall carries beside it and the stress past a quarter of its thickness count: the peak away from it: {:.3} MPa at {}",
                raw.value,
                fmt_p(raw.at),
                problem.supports[s].name,
                by.value,
                fmt_p(by.at)
            )),
            _ => {}
        }
    }
    if facet_limited {
        notes.push("note: refinement stopped where the mesh reached the facet size of curved faces; for a finer stress result there, tessellate those faces finer".into());
    }
    if opts.adaptive && !settled {
        notes.push(match change {
            Some(c) => format!("note: the peak stress still changed {:.1}% at the last of {} refinements ({} tets)", c * 100.0, result.stats.refinements, result.stats.tets),
            None => format!("note: the mesh ({} tets) could not be refined, so how near the peak stress is to the true one is not known", result.stats.tets),
        });
    }
    if result.stats.straight_tets > 0 {
        notes.push(format!(
            "note: {} element(s) on curved faces were curved only part of the way onto the exact surface (all the way would fold them); the surface there is between their facets and the true one",
            result.stats.straight_tets
        ));
    }
    if result.stats.min_dihedral_deg < 1.0 && opts.layer.is_none() {
        notes.push(format!("note: mesh has very flat elements (min dihedral {:.2} deg); results are still valid but the solve was slower", result.stats.min_dihedral_deg));
    }
    // equilibrium check: reactions balance loads
    let imbalance = result.imbalance();
    if imbalance > 1e-3 && result.stats.cg_residual <= opts.solver_tolerance * 10.0 {
        notes.push(format!("warning: reactions do not balance the loads ({:.2}% off)", imbalance * 100.0));
    }
    result.notes = notes;
    result.stats.total_time = start.elapsed();
    Ok(result)
}

/// The mesh whose elements a point load's patch is one and a half of across.
const PATCH_TETS: usize = 15_000;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A line goes into and out of a part at the same places looked for in its boxes as by each of its
    /// triangles: from anywhere, along its faces and edges, and through its corners.
    #[test]
    fn the_boxes_of_a_surface_lose_none_of_the_walls() {
        // A tube with waves in its wall, 48 round and 20 along.
        let (n, m) = (48u32, 20u32);
        let mut vertices: Vec<P3> = Vec::new();
        for r in [10.0, 7.0] {
            for j in 0..=m {
                for i in 0..n {
                    let (s, c) = (std::f64::consts::TAU * i as f64 / n as f64).dsin_cos();
                    let r = r + if j % m == 0 { 0.0 } else { 0.4 * (7.0 * s * c + j as f64).dsin() };
                    vertices.push([r * c, r * s, j as f64]);
                }
            }
        }
        let (skin, inner) = (|j: u32, i: u32| j * n + i % n, (m + 1) * n);
        let mut triangles: Vec<[u32; 3]> = Vec::new();
        let mut four = |a: u32, b: u32, c: u32, d: u32| triangles.extend([[a, b, c], [a, c, d]]);
        for i in 0..n {
            for j in 0..m {
                let (a, b, c, d) = (skin(j, i), skin(j, i + 1), skin(j + 1, i + 1), skin(j + 1, i));
                four(a, b, c, d);
                four(inner + a, inner + d, inner + c, inner + b);
            }
            four(skin(0, i), inner + skin(0, i), inner + skin(0, i + 1), skin(0, i + 1));
            four(skin(m, i), skin(m, i + 1), inner + skin(m, i + 1), inner + skin(m, i));
        }
        let tube = FeaProblem { vertices, triangles, material: Elastic::isotropic(70_000.0, 0.3, 2700.0), supports: vec![], loads: vec![], options: Default::default() };
        let boxed = Boxed::new(&tube);
        let (mut seed, mut walls) = (7u64, 0);
        let mut any = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as f64 / (1u64 << 31) as f64 };
        for k in 0..6000 {
            let corner = tube.vertices[(any() * tube.vertices.len() as f64) as usize];
            let o = match k % 3 { 0 => corner, 1 => [24.0 * any() - 12.0, 24.0 * any() - 12.0, 24.0 * any() - 2.0], _ => scale(add(corner, tube.vertices[k % tube.vertices.len()]), 0.5) };
            let d = match k % 5 { 0 => [0.0, 0.0, 1.0], 1 => [-1.0, 0.0, 0.0], 2 => scale(corner, -1.0 / norm(corner)), _ => { let d = [any() - 0.5, any() - 0.5, any() - 0.5]; scale(d, 1.0 / norm(d)) } };
            for out in [true, false] {
                assert_eq!(boxed.next(o, d, out), next(&tube, o, d, out), "next from {o:?} along {d:?}, out {out}");
            }
            for h in [1e-6, 0.2, 3.0] {
                let plain = through(&tube, o, d, h);
                walls += plain.is_some() as usize;
                assert_eq!(boxed.through(o, d, h), plain, "from {o:?} along {d:?}, {h}");
            }
        }
        assert!(walls > 3000, "{walls}");
    }

    /// What pulls and what shears stays as it is; what is pressed from all sides, or one, leaves nothing.
    #[test]
    fn a_press_under_a_pin_counts_only_as_far_as_something_pulls() {
        let vm = |s: [f64; 6]| von_mises(&pull_and_its_shear(&s));
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} and not {b}");
        near(vm([100.0, 0.0, 0.0, 0.0, 0.0, 0.0]), 100.0);
        near(vm([0.0, 0.0, 0.0, 0.0, 0.0, 100.0]), 100.0 * 3f64.sqrt());
        near(vm([-100.0, -100.0, -60.0, 0.0, 0.0, 0.0]), 0.0);
        near(vm([-100.0, 0.0, 0.0, 0.0, 0.0, 0.0]), 0.0);
        // Pulled at 40 and pressed at 300 across: as were it pressed at 40.
        near(vm([40.0, -300.0, 0.0, 0.0, 0.0, 0.0]), 40.0 * 3f64.sqrt());
    }

    /// Two facets of a round rod make a dent where the edge between them runs the wrong way over it. Taken
    /// for a hole's wall, that dent had a corner beside it read closer up: the same part turned by a
    /// right angle was a quarter stronger.
    #[test]
    fn the_outside_of_a_tube_is_not_the_wall_of_its_bore() {
        // A bore of 21 in facets of 4.4 mm, in a wall of 2.
        let turn = 24f64.to_radians();
        let at = |r: f64, a: f64, z: f64| [r * a.dcos(), r * a.dsin(), z];
        let wide = 21.0 * (0.5 * turn).dsin();
        let crease = Hollow { a: at(10.5, 0.0, 0.0), b: at(10.5, 0.0, 5.0), wide, radius: 10.5, out: [-1.0, 0.0, 0.0] };
        for a in [-0.5, -0.2, 0.0, 0.3, 0.5] {
            assert!(crease.holds(at(10.5, a * turn, 2.0)), "{a}");
            assert!(!crease.holds(at(12.5, a * turn, 2.0)) && !crease.holds(at(12.1, a * turn, 2.0)), "{a}");
        }
    }

    #[test]
    fn a_dent_between_the_facets_of_a_rod_is_no_hole() {
        struct Rod(f64);
        impl SurfaceSnap for Rod {
            fn face_of(&self, _: u32) -> u32 {
                0
            }
            fn project(&self, _: u32, p: P3) -> Option<P3> {
                let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
                Some([p[0] * self.0 / r, p[1] * self.0 / r, p[2]])
            }
        }
        let at = |deg: f64, z: f64| [10.0 * deg.to_radians().dcos(), 10.0 * deg.to_radians().dsin(), z];
        let v = [at(-20.0, 0.0), at(20.0, 0.0), at(0.0, -4.0), at(0.0, 4.0)];
        // Out of the rod, with the edge between them round it (which dents) or along it (which bulges).
        let (dent, bulge) = ([[0, 1, 3], [1, 0, 2]], [[2, 1, 3], [3, 0, 2]]);
        let inward = |t: [[u32; 3]; 2]| t.map(|[a, b, c]| [a, c, b]);
        for t in [bulge, dent] {
            assert!(SharpEdges::find(&v, &t, Some(&Rod(10.0))).hollow.is_empty(), "{t:?}");
            assert_eq!(SharpEdges::find(&v, &inward(t), Some(&Rod(10.0))).hollow.len(), 1, "{t:?}");
        }
    }

    /// A flat element whose corners alone turn it inside out has a volume once it is curved: the
    /// stress at the nodes it shares is a mean of its own and its neighbour's.
    #[test]
    fn a_flat_curved_element_does_not_blow_the_stress_up() {
        let element = |corners: [P3; 4], lift: f64| -> [P3; 10] {
            std::array::from_fn(|a| {
                if a < 4 {
                    return corners[a];
                }
                let (i, j) = TET10_EDGES[a - 4];
                let mut m = scale(add(corners[i], corners[j]), 0.5);
                // (Its top's three edges bulge upward.)
                if i == 3 || j == 3 {
                    m[2] += lift;
                }
                m
            })
        };
        let (o, x, y) = ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let good = element([o, x, y, [0.0, 0.0, 0.01]], 0.0);
        let flat = element([o, x, y, [0.0, 0.0, -0.01]], 0.05);
        assert!(tetmesh::tet_volume(flat[0], flat[1], flat[2], flat[3]) < 0.0);
        let mut nodes = good.to_vec();
        // (They share the corner 0 only.)
        nodes.extend(&flat[1..]);
        let second: [u32; 10] = std::array::from_fn(|a| if a == 0 { 0 } else { 9 + a as u32 });
        let mesh = QuadMesh { nodes, tets: vec![std::array::from_fn(|a| a as u32), second], boundary: vec![], corners: 4, curved: vec![false, true], printed: None, scale: vec![], grown: vec![], through: vec![] };
        let of = |s: f64| [[s, 0.0, 0.0, 0.0, 0.0, 0.0]; 4];
        let r = recover(&mesh, &[of(5.0), of(6.0)]).stress;
        assert!((5.0..=6.0).contains(&r[0][0]), "{}", r[0][0]);
        assert!(r[10..].iter().all(|s| (s[0] - 6.0).abs() < 1e-9), "{r:?}");
    }

    /// Where a round wall ends on a flat face, elements far smaller than its facets are off the round follow it
    /// there. They folded, one put back folded the next, and all of the part was left on its flat facets.
    #[test]
    fn small_elements_at_the_foot_of_a_tube_follow_it() {
        const OUT: f64 = 10.0;
        const IN: f64 = 7.0;
        struct Tube(Vec<u32>);
        impl SurfaceSnap for Tube {
            fn face_of(&self, t: u32) -> u32 {
                self.0[t as usize]
            }
            fn project(&self, f: u32, p: P3) -> Option<P3> {
                let r = p[0].dhypot(p[1]);
                let to = |r1: f64| [p[0] * r1 / r, p[1] * r1 / r, p[2]];
                Some(match f {
                    0 => to(IN),
                    1 => to(OUT),
                    f => [p[0], p[1], if f == 2 { 0.0 } else { 6.0 }],
                })
            }
        }
        let (v, t) = tetmesh::ring_sector_surface(IN, OUT, 0.0, std::f64::consts::TAU, 0.0, 6.0, 24);
        let face = |t: &[u32; 3]| {
            let p = t.map(|i| v[i as usize]);
            let same = |k: f64, of: &dyn Fn(P3) -> f64| p.iter().all(|q| (of(*q) - k).abs() < 1e-6);
            if same(0.0, &|q| q[2]) { 2 } else if same(6.0, &|q| q[2]) { 3 } else if same(OUT, &|q| q[0].dhypot(q[1])) { 1 } else { 0 }
        };
        let tube = Tube(t.iter().map(face).collect());
        let (lo, hi) = bbox(&v);
        let mut size = SizeGrid::uniform(lo, hi, 1.5, 60);
        // (Inside, half way between two of its corners: a facet is 0.06 off the round there, into the wall.)
        let foot = scale(add(v[0], v[1]), 0.5);
        assert!(foot[2] == 0.0 && foot[0].dhypot(foot[1]) < IN - 0.05);
        size.refine_ball(foot, 0.3, 0.02);
        size.limit_gradation(0.35);
        let mut mesh = QuadMesh::from_linear(&tetmesh::tetrahedralize(&v, &t, &size, &TetMeshOptions::default()).unwrap());
        let (curved, held) = curve_to_surface(&mut mesh, &tube, &|_| 6.0);
        assert!(curved > 1000 && held == 0, "{curved} curved, {held} held short");
        let volume: f64 = mesh.tets.iter().map(|t| { let x = t.map(|i| mesh.nodes[i as usize]); GAUSS4.iter().map(|l| iso_gradients(&x, *l).1 / 24.0).sum::<f64>() }).sum();
        let whole = std::f64::consts::PI * (OUT * OUT - IN * IN) * 6.0;
        assert!((volume / whole - 1.0).abs() < 1e-3, "{volume} of {whole}");
    }

    #[test]
    fn a_shared_mesh_is_the_mesh_a_fresh_run_makes() {
        let (l, w) = (20.0, 4.0);
        let vertices: Vec<P3> = (0..8).map(|i| [if i & 1 != 0 { l } else { 0.0 }, if i & 2 != 0 { w } else { 0.0 }, if i & 4 != 0 { w } else { 0.0 }]).collect();
        let triangles = vec![[0, 2, 3], [0, 3, 1], [4, 5, 7], [4, 7, 6], [0, 1, 5], [0, 5, 4], [2, 6, 7], [2, 7, 3], [0, 4, 6], [0, 6, 2], [1, 3, 7], [1, 7, 5]];
        let material = Elastic::isotropic(2000.0, 0.35, 1270.0);
        let supports = vec![Support::fixed("wall", vec![8, 9])];
        let case = |f: P3| FeaProblem {
            vertices: vertices.clone(),
            triangles: triangles.clone(),
            material: material.clone(),
            supports: supports.clone(),
            loads: vec![Load::force("tip", vec![10, 11], f)],
            options: FeaOptions { adaptive: false, ..Default::default() },
        };
        let (lo, hi) = bbox(&vertices);
        let size = SizeGrid::uniform(lo, hi, 1.7, 24);
        let opts = TetMeshOptions::default();
        let (down, side) = (case([0.0, 0.0, -5.0]), case([0.0, 3.0, 0.0]));
        let one = mesh_of(&down, &size, &opts).unwrap();
        let two = mesh_of(&side, &size, &TetMeshOptions { deadline: Some(Instant::now() + Duration::from_secs(60)), ..opts.clone() }).unwrap();
        assert!(std::sync::Arc::ptr_eq(&one, &two), "another load case shares the mesh");
        let fresh = tetmesh::tetrahedralize(&vertices, &triangles, &size, &opts).unwrap();
        assert!(one.points == fresh.points && one.tets == fresh.tets, "and it is the one a fresh run makes");
        let finer = mesh_of(&down, &SizeGrid::uniform(lo, hi, 1.2, 24), &opts).unwrap();
        assert!(finer.tets.len() > one.tets.len(), "other sizes make their own");
    }

    /// Element stiffness as 3x3 blocks, `k[a * 10 + b]`, for constitutive tensor `c`.
    fn tet10_stiffness(p: &[P3; 4], c: &[[[[f64; 3]; 3]; 3]; 3]) -> Box<[[f64; 9]; 100]> {
        let (gl, vol) = bary_gradients(p);
        let mut k = Box::new([[0.0; 9]; 100]);
        let w = vol * 0.25;
        for l in GAUSS4.iter() {
            let g = shape_gradients(&gl, *l);
            // cg[b][i][j][k'] = sum_l C_ijkl g_b,l   -> we need A_ab[i][k] = sum_jl g_a,j C_ijkl g_b,l
            let mut cg = [[[[0.0; 3]; 3]; 3]; 10];
            for b in 0..10 {
                let gb = g[b];
                for i in 0..3 {
                    for j in 0..3 {
                        for kk in 0..3 {
                            let cc = &c[i][j][kk];
                            cg[b][i][j][kk] = cc[0] * gb[0] + cc[1] * gb[1] + cc[2] * gb[2];
                        }
                    }
                }
            }
            for a in 0..10 {
                let ga = g[a];
                for b in a..10 {
                    let blk = &mut k[a * 10 + b];
                    let m = &cg[b];
                    for i in 0..3 {
                        for kk in 0..3 {
                            blk[i * 3 + kk] += w * (ga[0] * m[i][0][kk] + ga[1] * m[i][1][kk] + ga[2] * m[i][2][kk]);
                        }
                    }
                }
            }
        }
        for a in 0..10 {
            for b in 0..a {
                let src = k[b * 10 + a];
                k[a * 10 + b] = [src[0], src[3], src[6], src[1], src[4], src[7], src[2], src[5], src[8]];
            }
        }
        k
    }

    /// Summed over many points at once, an element is as stiff as point by point.
    #[test]
    fn many_points_are_as_stiff_as_one_by_one() {
        let (mesh, _, _) = bar();
        let c = tensor_of(&Elastic::transversely_isotropic(2100.0, 0.35, 1500.0, 0.3, 600.0, [0.0, 0.6, 0.8], 1.0).stiffness());
        for e in (0..mesh.tets.len()).filter(|&e| mesh.curved[e]).step_by(17) {
            let x = mesh.tets[e].map(|i| mesh.nodes[i as usize]);
            let walls = 0x9669_1234_8001_ffff_u64.rotate_left(e as u32 % 64);
            let (a, b) = (tet10_stiffness_many(&x, &c, crate::infill::wall_points(walls)), tet10_stiffness_over(&x, &c, crate::infill::wall_points(walls)));
            let most = b.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs()));
            assert!(a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-12 * most));
        }
    }

    /// A bar, curved towards one end; its material's stiffness; and what its nodes are free to do.
    #[allow(clippy::type_complexity)]
    pub(crate) fn bar() -> (QuadMesh, [[[[f64; 3]; 3]; 3]; 3], Vec<[f64; 9]>) {
        let (v, t) = tetmesh::box_surface([0.0; 3], [30.0, 10.0, 6.0]);
        let mesh = tetmesh::tetrahedralize(&v, &t, &SizeGrid::uniform([0.0; 3], [30.0, 10.0, 6.0], 2.5, 12), &TetMeshOptions::default()).unwrap();
        let mut mesh = QuadMesh::from_linear(&mesh);
        // Some elements curved, their middles a little off.
        let mut moved = vec![false; mesh.nodes.len()];
        for t in &mesh.tets {
            for &m in &t[4..] {
                let p = &mut mesh.nodes[m as usize];
                if !std::mem::replace(&mut moved[m as usize], true) && p[0] > 20.0 {
                    p[1] += 0.03 * (p[0] * 1.7).dsin();
                }
            }
        }
        mesh.curved = mesh.tets.iter().map(|t| t[4..].iter().any(|&m| mesh.nodes[m as usize][0] > 20.0)).collect();
        assert!(mesh.curved.contains(&true) && mesh.curved.contains(&false));
        let c = tensor_of(&Elastic::isotropic(2100.0, 0.35, 1.0).stiffness());
        // One end held, and the other free to slide along x and across a slanted plane.
        let free: Vec<[f64; 9]> = mesh.nodes.iter().map(|p| match p[0] {
            x if x < 1e-9 => [0.0; 9],
            x if x > 30.0 - 1e-9 => [1.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.5, 0.5],
            _ => [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        }).collect();
        (mesh, c, free)
    }

    /// The equations of [`bar`].
    pub(crate) fn bent_bar(worth: f64, threads: usize) -> System {
        let (mesh, c, free) = bar();
        System::new(&Elements { nodes: mesh.nodes.len(), tets: &mesh.tets, blocks: &|e| stiffness(&mesh, e, &c), free: &free, at: &mesh.nodes, worth, kin: None, last: &[], changes: false }, threads)
    }

    /// What the equations of one mesh share changes nothing in them, however stiff each is and
    /// however it is held.
    #[test]
    fn equations_that_share_a_mesh_are_as_made_alone() {
        let (mesh, c, free) = bar();
        let n = mesh.nodes.len();
        let load: Vec<f64> = (0..3 * n).map(|i| ((i * 7919) % 13) as f64 - 6.0).collect();
        let other: Vec<[f64; 9]> = free.iter().enumerate().map(|(i, p)| if i % 50 == 0 { [0.0; 9] } else { *p }).collect();
        for worth in [worth::ONCE, 0.0] {
            let kin = crate::multigrid::Kin::default();
            for (k, held) in [(1.0, &free), (3.7, &free), (1.0, &other)] {
                let bits = |kin: Option<&crate::multigrid::Kin>| {
                    let blocks = |e: usize| { let mut s = stiffness(&mesh, e, &c); s.quadratic.iter_mut().flatten().chain(s.linear.iter_mut().flatten()).for_each(|x| *x *= k); s };
                    let system = System::new(&Elements { nodes: n, tets: &mesh.tets, blocks: &blocks, free: held, at: &mesh.nodes, worth, kin, last: &[], changes: false }, 4);
                    let mut x = vec![0.0; 3 * n];
                    assert!(system.solve(&load, &mut x, &CgOptions { tol: 1e-8, threads: 4, ..Default::default() }, false).converged);
                    x.iter().map(|v| v.to_bits()).collect::<Vec<u64>>()
                };
                assert!(bits(Some(&kin)) == bits(None), "{k}");
            }
        }
    }

    /// The equations and their solution against the elements' own stiffness, one after another.
    #[test]
    fn the_system_is_the_sum_of_its_elements() {
        let (mesh, c, free) = bar();
        let n = mesh.nodes.len();
        let held = |x: &[f64]| -> Vec<f64> { (0..n).flat_map(|i| { let p = free[i]; let x = &x[3 * i..3 * i + 3]; (0..3).map(move |r| p[3 * r] * x[0] + p[3 * r + 1] * x[1] + p[3 * r + 2] * x[2]).collect::<Vec<f64>>() }).collect() };
        let sum = |x: &[f64]| -> Vec<f64> {
            let (x, mut y) = (held(x), vec![0.0; 3 * n]);
            for (e, t) in mesh.tets.iter().enumerate() {
                let k = if mesh.curved[e] { tet10_stiffness_iso(&t.map(|i| mesh.nodes[i as usize]), &c) } else { tet10_stiffness(&mesh.corner_points(e), &c) };
                for (a, &i) in t.iter().enumerate() {
                    for (b, &j) in t.iter().enumerate() {
                        for (r, q) in (0..9).map(|k| (k / 3, k % 3)) {
                            y[3 * i as usize + r] += k[10 * a + b][3 * r + q] * x[3 * j as usize + q];
                        }
                    }
                }
            }
            held(&y)
        };
        let far = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max) / b.iter().fold(0.0, |m: f64, b| m.max(b.abs()));
        let load = held(&(0..3 * n).map(|i| ((i * 7919) % 13) as f64 - 6.0).collect::<Vec<f64>>());
        for threads in [1, 4] {
            let system = System::new(&Elements { nodes: n, tets: &mesh.tets, blocks: &|e| stiffness(&mesh, e, &c), free: &free, at: &mesh.nodes, worth: worth::ONCE, kin: None, last: &[], changes: false }, threads);
            let mut y = vec![0.0; 3 * n];
            system.mul(&load, &mut y);
            assert!(far(&held(&y), &sum(&load)) < 1e-12, "{}", far(&held(&y), &sum(&load)));
            let mut u = vec![0.0; 3 * n];
            let done = system.solve(&load, &mut u, &CgOptions { tol: 1e-11, threads, ..Default::default() }, false);
            assert!(done.converged && done.iterations < 100, "{done:?}");
            assert!(far(&sum(&u), &load) < 1e-8, "{}", far(&sum(&u), &load));
        }
    }

    /// A loaded piece that nothing holds has no answer: said at once, not looked for.
    #[test]
    fn a_loose_piece_with_a_load_is_refused() {
        // Two boxes side by side, the first held at its bottom.
        let (mut v, mut t) = tetmesh::box_surface([0.0; 3], [10.0; 3]);
        let (v2, t2) = tetmesh::box_surface([20.0, 0.0, 0.0], [30.0, 10.0, 10.0]);
        let n = v.len() as u32;
        v.extend(v2);
        t.extend(t2.iter().map(|x| x.map(|i| i + n)));
        let at = |lo: f64, hi: f64, z: f64| t.iter().enumerate().filter(|(_, x)| x.iter().all(|&i| v[i as usize][2] == z && (lo..=hi).contains(&v[i as usize][0]))).map(|x| x.0 as u32).collect::<Vec<u32>>();
        let run = |loaded: Vec<u32>| {
            solve(&FeaProblem {
                vertices: v.clone(),
                triangles: t.clone(),
                material: Elastic::isotropic(2100.0, 0.35, 1.0),
                supports: vec![Support { name: "bed".into(), triangles: at(0.0, 10.0, 0.0), kind: SupportKind::Fixed }],
                loads: vec![Load::Force { name: "push".into(), triangles: loaded, force: [0.0, 0.0, -5.0] }],
                options: FeaOptions { adaptive: false, ..Default::default() },
            })
        };
        let (held, loose) = (run(at(0.0, 10.0, 10.0)).expect("held"), run(at(20.0, 30.0, 10.0)));
        assert!(held.stats.cg_residual < 1e-6 && held.max_displacement.value > 0.0);
        assert!(matches!(loose, Err(FeaError::Unbalanced { .. })), "{:?}", loose.map(|r| r.stats));
    }

    /// A square bar twisted at its end turns as the books say, and one turned over bends.
    #[test]
    fn a_torque_over_a_face_twists_and_bends() {
        let (v, t) = tetmesh::box_surface([0.0; 3], [10.0, 10.0, 80.0]);
        let on = |at: f64| t.iter().enumerate().filter(|(_, x)| x.iter().all(|&i| v[i as usize][2] == at)).map(|x| x.0 as u32).collect::<Vec<u32>>();
        let run = |torque: P3| {
            solve(&FeaProblem {
                vertices: v.clone(),
                triangles: t.clone(),
                material: Elastic::isotropic(2100.0, 0.35, 1.0),
                supports: vec![Support { name: "bed".into(), triangles: on(0.0), kind: SupportKind::Fixed }],
                loads: vec![Load::Torque { name: "twist".into(), triangles: on(80.0), torque }],
                options: FeaOptions { adaptive: false, ..Default::default() },
            })
            .unwrap()
        };
        let r = run([0.0, 0.0, 1000.0]);
        assert!(norm(r.applied_total) < 1e-9);
        // By its corner's way round: `T L / (0.1406 a^4 G)` times half its diagonal.
        let turn = 1000.0 * 80.0 / (0.1406 * 1e4 * 2100.0 / 2.7);
        let far = r.max_displacement.value / (turn * 50f64.sqrt());
        assert!((far - 1.0).abs() < 0.03, "{far}");
        // `M L^2 / 2 E I`.
        let far = run([0.0, 1000.0, 0.0]).max_displacement.value / (1000.0 * 6400.0 / (2.0 * 2100.0 * 1e4 / 12.0));
        assert!((far - 1.0).abs() < 0.03, "{far}");
    }

    /// Loads that cancel out are balanced by reactions that do too; ones that are off still show.
    #[test]
    fn a_twist_is_in_balance() {
        let (v, t) = tetmesh::box_surface([0.0; 3], [10.0, 10.0, 30.0]);
        let on = |k: usize, at: f64| t.iter().enumerate().filter(|(_, x)| x.iter().all(|&i| v[i as usize][k] == at)).map(|x| x.0 as u32).collect::<Vec<u32>>();
        let push = |x: f64, y: f64| Load::Point { name: format!("at {x}"), point: [x, 5.0, 28.0], force: [0.0, y, 0.0], radius: Some(3.0), over: Vec::new() };
        let run = |loads: Vec<Load>| {
            solve(&FeaProblem {
                vertices: v.clone(),
                triangles: t.clone(),
                material: Elastic::isotropic(2100.0, 0.35, 1.0),
                supports: vec![Support { name: "bed".into(), triangles: on(2, 0.0), kind: SupportKind::Fixed }],
                loads,
                options: FeaOptions { adaptive: false, ..Default::default() },
            })
            .unwrap()
        };
        let warned = |r: &FeaResult| r.notes.iter().any(|n| n.contains("do not balance"));
        let mut twist = run(vec![push(0.0, -20.0), push(10.0, 20.0)]);
        assert!(norm(twist.applied_total) < 1e-9 && (twist.applied_size - 40.0).abs() < 1e-9);
        assert!(twist.max_displacement.value > 0.0 && twist.imbalance() < 1e-5 && !warned(&twist), "{} {:?}", twist.imbalance(), twist.notes);
        // One load alone is measured by its own size, as ever.
        let one = run(vec![push(10.0, 20.0)]);
        assert!((one.applied_size - norm(one.applied_total)).abs() < 1e-9 && one.imbalance() < 1e-5 && !warned(&one));
        // Reactions 1 N off of 40 N.
        twist.reactions[0].force[1] += 1.0;
        assert!((twist.imbalance() - 0.025).abs() < 1e-4, "{}", twist.imbalance());
    }

    #[test]
    fn principal_stresses_are_the_eigenvalues() {
        let mut seed = 5u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64 * 40.0 - 20.0
        };
        for k in 0..2000 {
            let mut s: [f64; 6] = std::array::from_fn(|_| next());
            if k % 5 == 0 { s[3] = 0.0; s[4] = 0.0 }
            if k % 7 == 0 { s[1] = s[0]; s[5] = 0.0 }
            let (vals, _) = sym_eigen(3, &[s[0], s[5], s[4], s[5], s[1], s[3], s[4], s[3], s[2]]);
            assert_eq!(principal(&s), [vals[2], vals[1], vals[0]]);
        }
    }

    #[test]
    fn element_stiffness_is_symmetric_with_rigid_null_space() {
        let p = [[0.0, 0.0, 0.0], [1.0, 0.1, 0.0], [0.2, 1.1, 0.1], [0.1, 0.3, 0.9]];
        let c = tensor_of(&Elastic::isotropic(1000.0, 0.3, 0.0).stiffness());
        let k = tet10_stiffness(&p, &c);
        // symmetry
        for a in 0..10 {
            for b in 0..10 {
                for i in 0..3 {
                    for j in 0..3 {
                        assert!((k[a * 10 + b][i * 3 + j] - k[b * 10 + a][j * 3 + i]).abs() < 1e-9);
                    }
                }
            }
        }
        // translation and rotation give zero force
        let mut nodes = p.to_vec();
        for &(i, j) in &TET10_EDGES {
            nodes.push(tetmesh::mid(p[i], p[j]));
        }
        for mode in 0..6 {
            let u: Vec<P3> = nodes.iter().map(|x| if mode < 3 { let mut v = [0.0; 3]; v[mode] = 1.0; v } else { let mut ax = [0.0; 3]; ax[mode - 3] = 1.0; cross(ax, *x) }).collect();
            for a in 0..10 {
                let mut f = [0.0; 3];
                for b in 0..10 {
                    for i in 0..3 {
                        for j in 0..3 {
                            f[i] += k[a * 10 + b][i * 3 + j] * u[b][j];
                        }
                    }
                }
                assert!(norm(f) < 1e-9, "mode {mode} node {a}: {f:?}");
            }
        }
    }

    #[test]
    fn transversely_isotropic_reduces_to_isotropic() {
        let e = 2000.0;
        let nu = 0.3;
        let iso = Elastic::isotropic(e, nu, 0.0).stiffness();
        let ti = Elastic::transversely_isotropic(e, nu, e, nu, e / (2.0 * (1.0 + nu)), [0.3, -0.5, 0.8], 0.0).stiffness();
        for i in 0..6 {
            for j in 0..6 {
                assert!((iso[i][j] - ti[i][j]).abs() < 1e-8 * e, "{i}{j}: {} vs {}", iso[i][j], ti[i][j]);
            }
        }
    }

    #[test]
    fn principal_and_von_mises() {
        let s = [100.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert!((von_mises(&s) - 100.0).abs() < 1e-12);
        let s = [0.0, 0.0, 0.0, 0.0, 0.0, 50.0]; // pure shear
        assert!((von_mises(&s) - 50.0 * 3f64.sqrt()).abs() < 1e-9);
        let p = principal(&s);
        assert!((p[0] - 50.0).abs() < 1e-9 && (p[2] + 50.0).abs() < 1e-9 && p[1].abs() < 1e-9);
    }
}
