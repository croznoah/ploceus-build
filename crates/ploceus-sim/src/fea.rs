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
//! stress settles, `max_refinements` are done, or the next mesh would take the elements of all
//! the meshes solved past `work_tets`.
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
use crate::multigrid::{Element, Elements, System, upper_index, worth};
use crate::sparse::{self, BlockCsr, CgOptions};
use crate::tetmesh::{self, HashMap, MeshError, P3, SizeGrid, TetMesh, TetMeshOptions, add, cross, dist, dot3, norm, scale, sub, unit};
use std::time::{Duration, Instant};

/// Tetrahedra meshed and solved per second (all meshes of a run together), measured on an
/// 8-core laptop with nothing else running, with room to spare: what [`FeaOptions::work_tets`]
/// is sized by for a budget (the default, 2 s of it, matches the default budget).
pub const TETS_PER_S: f64 = 8_000.0;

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
    TransverselyIsotropic { e_plane: f64, nu_plane: f64, e_axis: f64, nu_axis_plane: f64, g_axis: f64, axis: P3 },
}

impl Elastic {
    pub fn isotropic(e: f64, nu: f64, density: f64) -> Elastic {
        Elastic { kind: ElasticKind::Isotropic { e, nu }, density, core: None }
    }

    pub fn transversely_isotropic(e_plane: f64, nu_plane: f64, e_axis: f64, nu_axis_plane: f64, g_axis: f64, axis: P3, density: f64) -> Elastic {
        Elastic { kind: ElasticKind::TransverselyIsotropic { e_plane, nu_plane, e_axis, nu_axis_plane, g_axis, axis }, density, core: None }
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
            ElasticKind::TransverselyIsotropic { e_plane, nu_plane, e_axis, nu_axis_plane, g_axis, axis } => {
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
            ElasticKind::TransverselyIsotropic { e_plane, nu_plane, e_axis, nu_axis_plane, g_axis, axis } => {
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
                s[5][5] = 2.0 * (1.0 + nu_plane) / e_plane;
                let dl = invert6(&s).expect("material compliance not invertible");
                rotate_stiffness(&dl, axis)
            }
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

/// Rotate a stiffness given in a frame whose third axis is `axis` into world axes.
fn rotate_stiffness(dl: &[[f64; 6]; 6], axis: P3) -> [[f64; 6]; 6] {
    let e3 = unit(axis);
    let helper = if e3[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let e1 = unit(cross(helper, e3));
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
    /// (default: about one element), so it does not make a singular spike.
    Point { name: String, point: P3, force: P3, radius: Option<f64> },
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
        Load::Point { name: name.into(), point, force, radius: None }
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
    /// or `work_tets` stops it).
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
    /// The refinement's allowance of work, in tetrahedra: no refinement is started whose
    /// estimated element count, added to those of every mesh solved so far, passes this. A
    /// count, not a time, so the schedule is the same on a busy machine (see [`TETS_PER_S`]
    /// for sizing it to a budget).
    pub work_tets: usize,
    /// Refuse a first mesh above this many tetrahedra (what can be meshed and solved inside
    /// the budget), before spending any of it: the caller can then try a coarser surface.
    pub first_max_tets: Option<usize>,
    /// The most an element may be across, in thicknesses of the wall it is in ([`TetMeshOptions::walls`]).
    pub walls: f64,
    /// How much larger elements may be for each mm further from small ones ([`TetMeshOptions::grade`]).
    pub grade: f64,
    /// When a refined mesh runs out of time, answer with the first mesh (its result says so in
    /// [`FeaResult::first_mesh_only`]) instead of refusing. The first mesh is fixed by the
    /// geometry and the options, so that answer is the same on any machine: time decides only
    /// whether the refined answer is there. Off: refused with [`FeaError::OutOfTime`].
    pub first_mesh_on_timeout: bool,
    /// What it only stands on holds it sideways all the same (as for how it rings).
    pub grips: bool,
    /// The exact surface the input triangles approximate: boundary nodes (corners and
    /// mid-sides) are moved onto it, so quadratic elements there are curved and follow it
    /// (a round faceted coarsely is still round). None: straight-sided elements on the
    /// triangles.
    pub surface: Option<SurfaceRef>,
    /// The part is this thick all over: meshed one element through ([`crate::layer`]).
    pub layer: Option<crate::layer::Layer>,
}

/// The exact surface behind an input triangulation (the kernel's B-rep faces).
pub trait SurfaceSnap: Send + Sync {
    /// The face input triangle `tri` lies on.
    fn face_of(&self, tri: u32) -> u32;
    /// The point of face `face`'s surface nearest `p`, if found.
    fn project(&self, face: u32, p: P3) -> Option<P3>;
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
            budget: Duration::from_secs(2),
            size: None,
            initial_tets: 6000,
            adaptive: true,
            max_refinements: 4,
            peak_tolerance: 0.03,
            threads: 0,
            // (A hundredth of this moves no figure of a report; the mesh is good to a few parts in a hundred.)
            solver_tolerance: 1e-6,
            max_tets: 400_000,
            work_tets: (2.0 * TETS_PER_S) as usize,
            first_max_tets: None,
            walls: 1.0,
            grade: 0.3,
            first_mesh_on_timeout: false,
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
    pub(crate) fn scale_of(&self, e: usize) -> f64 {
        self.scale.get(e).copied().unwrap_or(1.0)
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
/// round, down to staying where they were. Returns (elements curved, boundary elements held
/// short of the surface so they do not fold).
pub(crate) fn curve_to_surface(mesh: &mut QuadMesh, snap: &dyn SurfaceSnap) -> (usize, usize) {
    let t0 = Instant::now();
    let r = curve_to_surface_inner(mesh, snap);
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        eprintln!("  curved {} elements, {} held short, {:?}", r.0, r.1, t0.elapsed());
    }
    r
}

fn curve_to_surface_inner(mesh: &mut QuadMesh, snap: &dyn SurfaceSnap) -> (usize, usize) {
    let n = mesh.nodes.len();
    let orig = mesh.nodes.clone();
    // faces at each boundary node
    let mut faces: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut on_bnd = vec![false; n];
    let mut bnd_len = vec![f64::INFINITY; n];
    for f in &mesh.boundary {
        let fid = snap.face_of(f.source_tri);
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
    let corner_to: Vec<Option<P3>> = crate::pool::runs(n, 256, |i| if on_bnd[i] && is_corner[i] { onto(orig[i], &faces[i], bnd_len[i]) } else { None });
    // How far each node goes toward its target: elements that would fold halve it for their
    // nodes, round by round, down to nothing.
    let mut alpha = vec![1.0f64; n];
    let ne = mesh.tets.len();
    let toward = |p: P3, q: P3, a: f64| if a >= 1.0 { q } else if a <= 0.0 { p } else { add(p, scale(sub(q, p), a)) };
    let mut mid_to: Vec<Option<P3>> = vec![None; n];
    // nodes whose place on the surface differs from their straight one
    let mut want: Vec<bool> = (0..n).map(|i| corner_to[i].is_some_and(|q| q != orig[i])).collect();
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
            due.then(|| onto(m, &faces[i], bnd_len[i]))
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
            let mut lo = f64::INFINITY;
            let mut hi = 0.0f64;
            for l in GAUSS4.iter().chain([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]].iter()) {
                let (_, d) = iso_gradients(&x, *l);
                lo = lo.min(d);
                hi = hi.max(d);
            }
            !(lo > 0.1 * hi)
        });
        let bad: Vec<usize> = (0..ne).filter(|&e| folds[e]).collect();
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
    mesh.curved = mesh.tets.iter().map(|t| t.iter().any(|&v| mesh.nodes[v as usize] != orig[v as usize])).collect();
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
    equations: std::sync::OnceLock<std::sync::Arc<System>>,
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

/// An element this stiff for its size (10,000 times one with equal sides) is flat, and the solver's
/// preconditioner takes in only as much of it as makes it 25 times: see [`Element::share`]. (The
/// merely thin ones are better taken in whole.)
const FLAT: f64 = 2000.0;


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
    // How stiff it is for its size: 0.2 with equal sides, more the flatter it is.
    let long = TET10_EDGES.iter().map(|&(a, b)| dist(at[a], at[b])).fold(0.0, f64::max);
    let stiff = vol * g.iter().map(|&g| dot3(g, g)).fold(0.0, f64::max) / long;
    let share = if stiff > FLAT { 5.0 / stiff } else { 1.0 };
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
        return Element { quadratic, linear, curved: true, share };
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
    Element { quadratic, linear, curved: false, share }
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
    let TetMeshOptions { max_tets, max_rounds, deadline: _, strict_cap, walls, grade } = opts;
    key.nums([walls, grade]);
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
    static KIN: std::sync::Mutex<Vec<([u64; 2], std::sync::Arc<crate::multigrid::Kin>)>> = std::sync::Mutex::new(Vec::new());
    /// Some 10 MB each.
    const KEPT: usize = 4;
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
        all.push((key.0, Default::default()));
    }
    all[all.len() - 1].1.clone()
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
pub(crate) fn build_model(problem: &FeaProblem, size: &SizeGrid, mesh_deadline: Option<Instant>, max_tets: usize, strict_cap: bool) -> Result<(Model, std::sync::Arc<TetMesh>), FeaError> {
    if problem.supports.is_empty() {
        return Err(FeaError::NoSupports);
    }
    if problem.loads.is_empty() {
        return Err(FeaError::NoLoads);
    }
    build_model_of(problem, size, mesh_deadline, max_tets, strict_cap, false)
}

/// `one_of_many`: other parts may be all that holds it or pushes it.
pub(crate) fn build_model_of(problem: &FeaProblem, size: &SizeGrid, mesh_deadline: Option<Instant>, max_tets: usize, strict_cap: bool, one_of_many: bool) -> Result<(Model, std::sync::Arc<TetMesh>), FeaError> {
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
    let lin = mesh_of(problem, size, &TetMeshOptions { max_tets, deadline: mesh_deadline, strict_cap, walls: problem.options.walls, grade: problem.options.grade, ..Default::default() })?;
    let mut mesh = QuadMesh::from_linear(&lin);
    let curved = match &problem.options.surface {
        Some(sf) => curve_to_surface(&mut mesh, sf.0.as_ref()),
        None => (0, 0),
    };
    mesh.printed = problem.material.core.as_ref().and_then(|c| printed_of(&mesh, c));
    let n = mesh.nodes.len();
    let d = problem.material.stiffness();
    let threads = problem.options.threads;
    if let Some(w) = problem.loads.iter().find_map(|l| if let Load::Warmth(w) = l { Some(w) } else { None }) {
        let warm: Vec<f64> = crate::pool::runs(n, 512, |i| (w.at)(mesh.nodes[i]));
        mesh.grown = warm.iter().map(|t| w.growth * (t - w.from)).collect();
        // (An element as soft as its nodes are on average.)
        mesh.scale = mesh.tets.iter().map(|t| t.iter().map(|&v| (w.stiff)(warm[v as usize])).sum::<f64>().max(1e-3) / 10.0).collect();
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
    let grip = if !stands { 0.0 } else if one_of_many { GRIP } else { grip_of(problem, &mesh, &tri_support) };
    for face in &mesh.boundary {
        let (_, nrm, _) = face_area_normal(face, &mesh.nodes);
        for &si in &tri_support[face.source_tri as usize] {
            support_faces[si] += 1;
            if problem.supports[si].kind == SupportKind::Pushes {
                // A uniform pressure on a quadratic face is carried by its middles alone, a
                // third of it each.
                let k = PUSH_STIFFNESS * problem.material.stiffness()[2][2] * face_area_normal(face, &mesh.nodes).0 / 3.0;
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
    let free = if stands || one_of_many { Vec::new() } else { free_rigid_motions(&mesh.nodes, &proj) };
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
            Load::Point { point, force, radius, .. } => {
                // spread over boundary faces near the point
                let mut best = (f64::INFINITY, 0usize);
                let mut faces: Vec<(usize, f64, f64)> = Vec::new(); // (face, area, distance)
                let mut edge_sum = 0.0;
                for (fi, face) in mesh.boundary.iter().enumerate() {
                    let (a, _, cen) = face_area_normal(face, &mesh.nodes);
                    let d = dist(cen, *point);
                    if d < best.0 {
                        best = (d, fi);
                    }
                    faces.push((fi, a, d));
                    edge_sum += a.sqrt();
                }
                let h_local = {
                    let face = &mesh.boundary[best.1];
                    let (a, _, _) = face_area_normal(face, &mesh.nodes);
                    (2.0 * a).sqrt().max(edge_sum / faces.len().max(1) as f64 * 0.5)
                };
                let r = radius.unwrap_or(1.5 * h_local).max(best.0 + 1e-12);
                // only the faces joined to the nearest one within the patch: a patch wider than a
                // thin prong must not reach across a slot onto the next one
                let near: Vec<(usize, f64)> = faces.iter().filter(|x| x.2 <= r).map(|x| (x.0, x.1)).collect();
                let mut by_node: HashMap<u32, Vec<usize>> = HashMap::default();
                for (k, &(fi, _)) in near.iter().enumerate() {
                    for &v in &mesh.boundary[fi].v[..3] {
                        by_node.entry(v).or_default().push(k);
                    }
                }
                let mut joined = vec![false; near.len()];
                let mut stack: Vec<usize> = near.iter().position(|x| x.0 == best.1).into_iter().collect();
                for &k in &stack {
                    joined[k] = true;
                }
                while let Some(k) = stack.pop() {
                    for &v in &mesh.boundary[near[k].0].v[..3] {
                        for &j in &by_node[&v] {
                            if !joined[j] {
                                joined[j] = true;
                                stack.push(j);
                            }
                        }
                    }
                }
                let chosen: Vec<(usize, f64)> = near.iter().zip(&joined).filter(|x| *x.1).map(|x| *x.0).collect();
                let area: f64 = chosen.iter().map(|x| x.1).sum();
                let t = scale(*force, 1.0 / area);
                for (fi, _) in chosen {
                    add_traction(&mut f, &mesh.boundary[fi], &mesh.nodes, t);
                }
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
                    let p = mesh.corner_points(e);
                    let vol = tetmesh::tet_volume(p[0], p[1], p[2], p[3]) * mesh.printed.as_ref().map_or(1.0, |p| p.weight(e));
                    let t = &mesh.tets[e];
                    for a in 0..10 {
                        let w = if a < 4 { -vol / 20.0 } else { vol / 5.0 };
                        for dd in 0..3 {
                            f[3 * t[a] as usize + dd] += w * b[dd];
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
    pub max_displacement: Peak,
    pub max_von_mises: Peak,
    /// When the peak sits on a sharp inside edge or under a point load (singular points), the
    /// peak elsewhere; the number to compare with a strength. None when the peak is at neither.
    /// The principal and layer-tension peaks are then taken over the same nodes.
    pub max_von_mises_away_from_sharp_edges: Option<Peak>,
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
    pub reactions: Vec<Reaction>,
    /// Sum of all applied loads (N).
    pub applied_total: P3,
    /// Their sizes added up (N): more than the size of their sum where some cancel out.
    pub applied_size: f64,
    /// Estimated relative error of the stress field (energy-like, 0..1).
    pub error_estimate: f64,
    /// Relative change of the peak von Mises stress in the last refinement, if any.
    pub peak_change: Option<f64>,
    /// The solve converged and (if adaptive) the peak settled within tolerance.
    pub converged: bool,
    /// Refinement stopped at the run's allowance of work (`work_tets`) before the peak settled.
    pub budget_exhausted: bool,
    /// The peak keeps rising under refinement (likely a sharp inside corner).
    pub singular_peak: bool,
    /// The figures are the first mesh's: its refinement ran out of time (what it was doing),
    /// with [`FeaOptions::first_mesh_on_timeout`]. `error_estimate` says how far off it may be.
    pub first_mesh_only: Option<String>,
    pub notes: Vec<String>,
    pub stats: FeaStats,
    /// Per-element raw stress at the 4 Gauss points (used by buckling and refinement).
    pub(crate) elem_stress: Vec<[[f64; 6]; 4]>,
}

fn fmt_p(p: P3) -> String {
    format!("({:.1}, {:.1}, {:.1})", p[0], p[1], p[2])
}

impl FeaResult {
    /// By how much the reactions fail to balance the loads, as a share of the loads' sizes (their
    /// sum may be nothing: the two forces of a twist, the pressure in a closed vessel).
    pub fn imbalance(&self) -> f64 {
        let rsum = self.reactions.iter().fold([0.0; 3], |a, r| add(a, r.force));
        norm(add(rsum, self.applied_total)) / self.applied_size.max(1e-300)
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
                let c = mesh.corner_points(e as usize);
                let w = tetmesh::tet_volume(c[0], c[1], c[2], c[3]);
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

/// How large the elements at each node are (the largest there, as a regular one's side).
fn widths(mesh: &QuadMesh) -> Vec<f64> {
    let mut own = vec![0.0f64; mesh.nodes.len()];
    for (e, t) in mesh.tets.iter().enumerate() {
        let c = mesh.corner_points(e);
        let l = (6.0 * std::f64::consts::SQRT_2 * crate::tetmesh::tet_volume(c[0], c[1], c[2], c[3]).abs()).dcbrt();
        t.iter().for_each(|&v| own[v as usize] = own[v as usize].max(l));
    }
    own
}

/// The most of each of `parts` of the stress (what a material with a grain or plies is judged by,
/// each way on its own), without the spikes at sharp inside edges and at a rigid clamp's rim: they
/// grow with the mesh. As for the peak, what counts there is what the walls carry ([`across`]).
pub fn most_of_parts(problem: &FeaProblem, r: &FeaResult, parts: &dyn Fn(&[f64; 6]) -> [f64; 3]) -> [Peak; 3] {
    let mesh = &r.mesh;
    let surface = problem.options.surface.as_ref().map(|s| s.0.as_ref());
    let sharp = SharpEdges::find(&problem.vertices, &problem.triangles, surface);
    let own = widths(mesh);
    let all: Vec<[f64; 3]> = r.stress.iter().map(parts).collect();
    let corners = |t: u32| problem.triangles[t as usize].map(|i| problem.vertices[i as usize]);
    let held: Vec<u32> = problem.supports.iter().filter(|s| s.kind == SupportKind::Fixed).flat_map(|s| s.triangles.iter().copied()).collect();
    let boxes: Vec<(P3, P3, u32)> = held.iter().map(|&t| { let (lo, hi) = bbox(&corners(t)); (lo, hi, t) }).collect();
    // (Those whose box is further off than the nearest so far are not looked at.)
    let off = |p: P3| boxes.iter().fold(f64::INFINITY, |best, (lo, hi, t)| {
        let far = |x: usize| (lo[x] - p[x]).max(p[x] - hi[x]).max(0.0);
        if far(0) * far(0) + far(1) * far(1) + far(2) * far(2) >= best * best {
            return best;
        }
        let [a, b, c] = corners(*t);
        best.min(dist(p, tetmesh::closest_on_tri(p, a, b, c)))
    });
    let on_held = |p: P3, h: f64| off(p) < 0.1 * h;
    let wall = |w: &(P3, P3), h: f64| through(problem, w.0, w.1, h).map_or(0.0, |(a, b)| 0.25 * (b - a));
    std::array::from_fn(|k| {
        let mut order: Vec<usize> = (0..all.len()).filter(|&i| all[i][k].is_finite()).collect();
        order.sort_unstable_by(|&a, &b| all[b][k].total_cmp(&all[a][k]).then(a.cmp(&b)));
        let Some(&top) = order.first() else { return Peak { value: 0.0, at: [0.0; 3] } };
        let raw = Peak { value: all[top][k], at: mesh.nodes[top] };
        let mut lines: Vec<(P3, (P3, P3))> = Vec::new();
        let (mut at, mut tried, mut rim): (Vec<P3>, Vec<P3>, f64) = (Vec::new(), Vec::new(), 0.0);
        let mut away = None;
        for i in order {
            let (p, h) = (mesh.nodes[i], own[i]);
            let edge = sharp.nearest(p);
            let at_edge = edge.is_some_and(|e| e.0 < 2.0 * h) || sharp.reaches(problem, p);
            let d = off(p);
            let at_clamp = d < (2.0 * h).max(rim);
            if !at_edge && !at_clamp {
                away = Some(Peak { value: all[i][k], at: p });
                break;
            }
            if at.len() < 10 && at.iter().all(|q| dist(p, *q) > 2.0 * h) {
                if edge.is_some_and(|e| e.0 < 0.5 * h) {
                    at.push(p);
                    lines.extend(sharp.walls(p, h, &|p| on_held(p, h)).into_iter().map(|w| (p, w)));
                } else if d < 0.5 * h && tried.len() < 100 && tried.iter().all(|q| dist(p, *q) > h) {
                    tried.push(p);
                    let Some(w) = rim_wall(problem, &held, p, h) else { continue };
                    at.push(p);
                    rim = rim.max(wall(&w, h));
                    if !sharp.runs_along(p, w.1, 2.0 * h) {
                        lines.push((p, w));
                    }
                }
            }
        }
        let only: Vec<(P3, P3)> = lines.iter().map(|l| l.1).collect();
        let h = lines.iter().filter_map(|l| mesh.nodes.iter().position(|p| *p == l.0)).map(|i| own[i]).fold(0.0, f64::max);
        let carried = lines.iter().zip(across(mesh, &r.stress, problem, &only, h)).filter_map(|(l, s)| Some(Peak { value: parts(&s?)[k], at: l.0 }));
        match away.into_iter().chain(carried).max_by(|a, b| a.value.total_cmp(&b.value)) {
            Some(w) if raw.value > 1.15 * w.value => w,
            _ => raw,
        }
    })
}

/// The most of a value given per node, off sharp inside edges (within an element of one it has no
/// finite value: an element as they are there, as a thin leg's root would else be left out whole)
/// and off what `skip` says.
pub fn peak_off_edges(problem: &FeaProblem, mesh: &QuadMesh, of: &[f64], skip: &dyn Fn(usize) -> bool) -> Peak {
    let volume = crate::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs();
    let h = problem.options.size.unwrap_or_else(|| auto_size(volume, problem.options.initial_tets));
    let sharp = SharpEdges::find(&problem.vertices, &problem.triangles, problem.options.surface.as_ref().map(|s| s.0.as_ref()));
    let mut order: Vec<usize> = (0..of.len()).filter(|&i| !skip(i)).collect();
    order.sort_unstable_by(|&a, &b| of[b].total_cmp(&of[a]));
    let own = widths(mesh);
    let i = order.iter().copied().find(|&i| !sharp.near(mesh.nodes[i], own[i].min(h))).or(order.first().copied()).unwrap_or(0);
    Peak { value: of[i], at: mesh.nodes[i] }
}

/// Which nodes are off sharp inside edges and the rims of what holds the part: at those the stress
/// has no finite value.
pub(crate) fn off_edges(model: &Model, problem: &FeaProblem, size: &SizeGrid) -> Vec<bool> {
    let sharp = SharpEdges::find(&problem.vertices, &problem.triangles, problem.options.surface.as_ref().map(|s| s.0.as_ref()));
    let clamps = near_clamps(model, problem);
    crate::pool::runs(model.mesh.nodes.len(), 512, |i| !clamps[i] && !sharp.near(model.mesh.nodes[i], size.at(model.mesh.nodes[i])))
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

fn reactions(model: &Model, problem: &FeaProblem, u: &[f64]) -> Vec<Reaction> {
    let f_full = &model.f_full;
    let mut out: Vec<Reaction> = problem.supports.iter().map(|s| Reaction { support: s.name.clone(), force: [0.0; 3] }).collect();
    let pushed = pushed(model, u);
    for v in 0..model.mesh.nodes.len() {
        if model.node_support[v] == usize::MAX {
            continue;
        }
        let mut r = pushed[v];
        for a in 0..3 {
            r[a] -= f_full[3 * v + a];
        }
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
    out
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

/// Sharp inside (re-entrant) edges of the input surface: where two faces meet at a concave
/// angle of more than 25 degrees. Stress at such an edge is singular in linear elasticity.
pub(crate) struct SharpEdges {
    segs: Vec<(P3, P3)>,
    /// The outward normals of the two faces each one is between.
    normals: Vec<(P3, P3)>,
    /// The middle of each and half its length, to pass by those far off.
    mids: Vec<(P3, f64)>,
    /// How far the spike at each reaches, once asked.
    reach: Vec<std::sync::OnceLock<f64>>,
    /// The creases between the facets of a surface hollow that way (a hole's wall, an inside round),
    /// and how near one a point of it is.
    hollow: Vec<(P3, P3, f64)>,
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
        let (mut segs, mut normals, mut hollow) = (Vec::new(), Vec::new(), Vec::new());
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
                if dot3(n1, sub(far(f2), pa)) > 0.0 {
                    hollow.push((pa, pb, 0.6 * seg_dist(far(f1), pa, pb).max(seg_dist(far(f2), pa, pb))));
                }
            }
            if one == Some(true) {
                continue;
            }
            if dot3(n1, n2) > 25f64.to_radians().dcos() {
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
            }
        }
        let mids = segs.iter().map(|&(a, b)| (scale(add(a, b), 0.5), 0.5 * dist(a, b))).collect();
        let reach = segs.iter().map(|_| std::sync::OnceLock::new()).collect();
        SharpEdges { segs, normals, mids, reach, hollow }
    }

    /// The edge nearest `p`, and how far off it is.
    fn nearest(&self, p: P3) -> Option<(f64, usize)> {
        self.mids.iter().enumerate().fold(None, |best: Option<(f64, usize)>, (s, &(mid, half))| {
            let far = best.map_or(f64::INFINITY, |b| b.0) + half;
            let to = sub(p, mid);
            if dot3(to, to) >= far * far {
                return best;
            }
            let d = seg_dist(p, self.segs[s].0, self.segs[s].1);
            if best.is_none_or(|b| d < b.0) { Some((d, s)) } else { best }
        })
    }

    /// Whether what the nearest edge does to the stress reaches `p`: as far as a quarter of the
    /// thinner of the walls that meet there, however small the elements. A hole's wall or an inside
    /// round there has a peak of its own, which counts.
    fn reaches(&self, problem: &FeaProblem, p: P3) -> bool {
        let Some((d, s)) = self.nearest(p) else { return false };
        let reach = *self.reach[s].get_or_init(|| {
            let (n1, n2) = self.normals[s];
            [(n2, n1), (n1, n2)].into_iter().map(|(along, into)| through(problem, add(self.mids[s].0, scale(along, 1e-3)), scale(into, -1.0), 0.01).map_or(0.0, |(a, b)| 0.25 * (b - a))).fold(f64::INFINITY, f64::min)
        });
        d < reach && !self.hollow.iter().any(|&(a, b, w)| seg_dist(p, a, b) < w)
    }

    pub(crate) fn near(&self, p: P3, r: f64) -> bool {
        self.segs.iter().any(|&(a, b)| seg_dist(p, a, b) < r)
    }

    /// Whether a line from `p` runs along such an edge beside it: all of it is in the edge's spike
    /// then, and what it carries grows with the mesh as the spike does.
    fn runs_along(&self, p: P3, d: P3, h: f64) -> bool {
        self.segs.iter().any(|&(a, b)| dot3(unit(sub(b, a)), d).abs() > 0.7 && seg_dist(p, a, b) < h)
    }

    /// Whether the stress at a node is such an edge's: within an element of it, as they are
    /// there (`own`, where `h` was asked). The rim of a loaded hole two of them from a pocket's
    /// corner has a peak of its own. (A sliver is no measure of that.)
    fn spike(&self, p: P3, own: f64, h: f64) -> bool {
        self.near(p, own.clamp(0.1 * h, h))
    }

    /// The two walls that meet at the edge nearest `p`, as lines through each to judge the
    /// stress at the edge by (see [`across`]).
    ///
    /// Beside a face held rigidly (`held`) the line goes right at the edge: inside the clamp the
    /// load has begun to go into the support already.
    fn walls(&self, p: P3, h: f64, held: &dyn Fn(P3) -> bool) -> Vec<(P3, P3)> {
        let near = (0..self.segs.len()).min_by(|&i, &j| seg_dist(p, self.segs[i].0, self.segs[i].1).total_cmp(&seg_dist(p, self.segs[j].0, self.segs[j].1)));
        let Some(k) = near else { return Vec::new() };
        let (n1, n2) = self.normals[k];
        // Else a quarter element clear of it, on the face of the wall the line goes through.
        [(n2, n1), (n1, n2)]
            .into_iter()
            .map(|(along, through)| {
                let clear = add(p, scale(along, 0.25 * h));
                (if held(clear) { add(p, scale(along, 0.01 * h)) } else { clear }, scale(through, -1.0))
            })
            .collect()
    }

}

/// Where point loads act and how far their stress spike reaches: a point load is spread over
/// boundary faces within its patch radius (`solve` sets it to about one element of the first
/// mesh), so the stress there is set by that patch, out to about one local element past it.
fn point_load_zones(problem: &FeaProblem) -> Vec<(String, P3, Option<f64>)> {
    problem
        .loads
        .iter()
        .filter_map(|l| match l {
            Load::Point { name, point, radius, .. } => Some((name.clone(), *point, *radius)),
            _ => None,
        })
        .collect()
}

/// The point load whose spike zone holds `p`, on the mesh of size field `size`.
fn in_point_load_zone<'a>(zones: &'a [(String, P3, Option<f64>)], size: &SizeGrid, p: P3) -> Option<&'a str> {
    zones.iter().find(|(_, c, r)| dist(p, *c) < r.unwrap_or(0.0).max(1.5 * size.at(*c)) + 1.5 * size.at(*c)).map(|z| z.0.as_str())
}

/// How far along `d` from `o`, on a face or up to half an element `h` off it, the part is gone
/// into and come out of.
fn through(problem: &FeaProblem, o: P3, d: P3, h: f64) -> Option<(f64, f64)> {
    let mut hits: Vec<f64> = problem
        .triangles
        .iter()
        .filter_map(|t| {
            let [a, b, c] = t.map(|i| problem.vertices[i as usize]);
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
            (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9).then(|| dot3(e2, r) / det)
        })
        .filter(|&t| t > -0.5 * h)
        .collect();
    hits.sort_by(f64::total_cmp);
    hits.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let first = *hits.first()?;
    // The start lies on the face it goes in by, or a little inside it.
    let (from, to) = if first < 0.5 * h && hits.len() > 1 { (first, hits[1]) } else { (0.0, first) };
    (to - from > 1e-6).then_some((from, to))
}

/// The stress at the start of each line, as the wall it goes through carries it: the recovered
/// stress along the line from one face to the other, replaced by its mean and its bending part
/// (stress linearisation, as pressure vessel codes judge a corner). A sharp inside corner and
/// the rim of a rigid clamp have no finite linear stress of their own, but what the section
/// there carries is finite, does not depend on the mesh, and is what breaks a peg at its root.
/// `None` where the line does not go through the part.
fn across(mesh: &QuadMesh, stress: &[[f64; 6]], problem: &FeaProblem, lines: &[(P3, P3)], h: f64) -> Vec<Option<[f64; 6]>> {
    const N: usize = 24;
    // Where each line goes in and comes out.
    let spans: Vec<Option<(f64, f64)>> = lines.iter().map(|&(o, d)| through(problem, o, d, h)).collect();
    let at = |k: usize, i: usize| {
        let (a, b) = spans[k].unwrap();
        add(lines[k].0, scale(lines[k].1, a + (b - a) * (i as f64 + 0.5) / N as f64))
    };
    let boxes: Vec<Option<(P3, P3)>> = (0..lines.len()).map(|k| spans[k].map(|_| bbox(&[at(k, 0), at(k, N - 1)]))).collect();
    let mut got: Vec<Vec<Option<[f64; 6]>>> = vec![vec![None; N]; lines.len()];
    for (e, t) in mesh.tets.iter().enumerate() {
        let p = mesh.corner_points(e);
        let (lo, hi) = bbox(&p);
        for k in 0..lines.len() {
            let Some((a, b)) = boxes[k] else { continue };
            if (0..3).any(|x| lo[x] > b[x] + 1e-9 || hi[x] < a[x] - 1e-9) {
                continue;
            }
            let (e1, e2, e3) = (sub(p[1], p[0]), sub(p[2], p[0]), sub(p[3], p[0]));
            let det = dot3(e1, cross(e2, e3));
            if det.abs() < 1e-300 {
                continue;
            }
            for i in (0..N).filter(|&i| got[k][i].is_none()).collect::<Vec<_>>() {
                let w = sub(at(k, i), p[0]);
                let l1 = dot3(w, cross(e2, e3)) / det;
                let l2 = dot3(e1, cross(w, e3)) / det;
                let l3 = dot3(e1, cross(e2, w)) / det;
                let l = [1.0 - l1 - l2 - l3, l1, l2, l3];
                if l.iter().all(|&x| x >= -1e-6) {
                    let mut s = [0.0; 6];
                    for (c, x) in s.iter_mut().enumerate() {
                        *x = (0..4).map(|j| l[j] * stress[t[j] as usize][c]).sum();
                    }
                    got[k][i] = Some(s);
                }
            }
        }
    }
    got.into_iter()
        .map(|row| {
            // (A point just outside the elements' straight edges takes its neighbour's.)
            if row.iter().flatten().count() * 2 < N {
                return None;
            }
            let near = |i: usize| (0..N).filter(|&j| row[j].is_some()).min_by_key(|&j| j.abs_diff(i)).and_then(|j| row[j]).unwrap();
            let mut out = [0.0; 6];
            for i in 0..N {
                let (s, x) = (near(i), (i as f64 + 0.5) / N as f64);
                for c in 0..6 {
                    out[c] += s[c] * (1.0 + 6.0 * (0.5 - x)) / N as f64;
                }
            }
            Some(out)
        })
        .collect()
}

/// The worst of [`across`] over the sharp edges the stress is highest at, and the most the
/// layers are pulled apart there.
fn worst_across(mesh: &QuadMesh, stress: &[[f64; 6]], vm: &[f64], problem: &FeaProblem, size: &SizeGrid, axis: Option<P3>, sharp: &SharpEdges, skip: &dyn Fn(P3) -> bool) -> (Option<Peak>, Option<Peak>) {
    let mut hot: Vec<usize> = (0..mesh.nodes.len()).filter(|&i| sharp.near(mesh.nodes[i], 0.5 * size.at(mesh.nodes[i])) && !skip(mesh.nodes[i])).collect();
    hot.sort_by(|&a, &b| vm[b].total_cmp(&vm[a]).then(a.cmp(&b)));
    let mut at: Vec<P3> = Vec::new();
    for i in hot {
        let p = mesh.nodes[i];
        if at.iter().all(|q| dist(p, *q) > 2.0 * size.at(p)) {
            at.push(p);
            if at.len() == 10 {
                break;
            }
        }
    }
    let held = |p: P3| {
        let r = 0.1 * size.at(p);
        problem.supports.iter().filter(|s| matches!(s.kind, SupportKind::Fixed)).flat_map(|s| &s.triangles).any(|&t| {
            let [a, b, c] = problem.triangles[t as usize].map(|i| problem.vertices[i as usize]);
            dist(p, tetmesh::closest_on_tri(p, a, b, c)) < r
        })
    };
    let lines: Vec<(P3, (P3, P3))> = at.iter().flat_map(|&p| sharp.walls(p, size.at(p), &held).into_iter().map(move |w| (p, w))).collect();
    worst_of(mesh, stress, problem, size, axis, &lines)
}

fn worst_of(mesh: &QuadMesh, stress: &[[f64; 6]], problem: &FeaProblem, size: &SizeGrid, axis: Option<P3>, lines: &[(P3, (P3, P3))]) -> (Option<Peak>, Option<Peak>) {
    let Some(h) = lines.iter().map(|(p, _)| size.at(*p)).reduce(f64::max) else { return (None, None) };
    let only: Vec<(P3, P3)> = lines.iter().map(|l| l.1).collect();
    let (mut best, mut pull): (Option<Peak>, Option<Peak>) = (None, None);
    for ((p, _), s) in lines.iter().zip(across(mesh, stress, problem, &only, h)) {
        let Some(s) = s else { continue };
        let v = von_mises(&s);
        if best.is_none_or(|b| v > b.value) {
            best = Some(Peak { value: v, at: *p });
        }
        if let Some(a) = axis {
            let sn = [s[0] * a[0] + s[5] * a[1] + s[4] * a[2], s[5] * a[0] + s[1] * a[1] + s[3] * a[2], s[4] * a[0] + s[3] * a[1] + s[2] * a[2]];
            let v = dot3(sn, a);
            if pull.is_none_or(|b| v > b.value) {
                pull = Some(Peak { value: v, at: *p });
            }
        }
    }
    (best, pull)
}

/// The line through the wall beside a rigid clamp's rim at `p`: just past the held face, from
/// the free face it meets there.
fn rim_wall(problem: &FeaProblem, held: &[u32], p: P3, h: f64) -> Option<(P3, P3)> {
    let nrm = |t: &[u32; 3]| unit(cross(sub(problem.vertices[t[1] as usize], problem.vertices[t[0] as usize]), sub(problem.vertices[t[2] as usize], problem.vertices[t[0] as usize])));
    let mut is_held = vec![false; problem.triangles.len()];
    held.iter().for_each(|&t| is_held[t as usize] = true);
    let nearest = |on: bool| {
        problem
            .triangles
            .iter()
            .enumerate()
            .filter(|(i, _)| is_held[*i] == on)
            .map(|(_, t)| (dist(p, tetmesh::closest_on_tri(p, problem.vertices[t[0] as usize], problem.vertices[t[1] as usize], problem.vertices[t[2] as usize])), t))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let ((_, clamp), (far, free)) = (nearest(true)?, nearest(false)?);
    if far > 0.5 * h {
        return None;
    }
    Some((sub(p, scale(nrm(clamp), 0.5 * h)), scale(nrm(free), -1.0)))
}

/// Whether each node is held by a rigid clamp.
fn clamped<'a>(model: &'a Model, problem: &'a FeaProblem) -> impl Fn(usize) -> bool + 'a {
    |i| {
        let s = model.node_support[i];
        s != usize::MAX && matches!(problem.supports.get(s).map(|s| &s.kind), Some(SupportKind::Fixed))
    }
}

/// The rigid clamp a node is held by, or a hair outside of: the spike at a clamp's rim is as
/// often at the first node past it, where the held stretch ends between two nodes.
fn clamp_at(model: &Model, problem: &FeaProblem, node: usize, h: f64) -> Option<usize> {
    if clamped(model, problem)(node) {
        return Some(model.node_support[node]);
    }
    let p = model.mesh.nodes[node];
    let corner = |i: u32| problem.vertices[i as usize];
    let off = |s: &Support| s.triangles.iter().map(|t| {
        let [a, b, c] = problem.triangles[*t as usize].map(corner);
        dist(p, tetmesh::closest_on_tri(p, a, b, c))
    }).fold(f64::INFINITY, f64::min);
    let (k, d) = problem.supports.iter().enumerate().filter(|(_, s)| s.kind == SupportKind::Fixed).map(|(k, s)| (k, off(s))).min_by(|a, b| a.1.total_cmp(&b.1))?;
    // (Small elements put it further off than that: what the rim does reaches a part of the wall.)
    (d <= 0.2 * h || rim_reach(problem, k, p, h.max(2.0 * d)).is_some_and(|r| d < r)).then_some(k)
}

/// The nodes within two layers of elements of a rigid clamp.
fn near_clamps(model: &Model, problem: &FeaProblem) -> Vec<bool> {
    let mut near: Vec<bool> = (0..model.mesh.nodes.len()).map(clamped(model, problem)).collect();
    for _ in 0..2 {
        let mut next = near.clone();
        for t in &model.mesh.tets {
            if t.iter().any(|&v| near[v as usize]) {
                for &v in t {
                    next[v as usize] = true;
                }
            }
        }
        near = next;
    }
    near
}

/// How far a rigid clamp's rim at `p` disturbs the stress round it: a quarter of the wall there.
fn rim_reach(problem: &FeaProblem, clamp: usize, p: P3, h: f64) -> Option<f64> {
    let (from, along) = rim_wall(problem, &problem.supports[clamp].triangles, p, h)?;
    through(problem, from, along, h).map(|(a, b)| 0.25 * (b - a))
}

/// Of the nodes, also those nearer a rigid clamp than a quarter of the wall at its rim `p`: elements
/// made small there step past the rim, not past what the clamp does to the stress round it.
fn beside_clamps(near: &mut [bool], model: &Model, problem: &FeaProblem, clamp: usize, p: P3, h: f64) {
    let Some(reach) = rim_reach(problem, clamp, p, h) else { return };
    let corner = |i: u32| problem.vertices[i as usize];
    let held: Vec<([P3; 3], P3, P3)> = problem.supports.iter().filter(|s| s.kind == SupportKind::Fixed).flat_map(|s| &s.triangles).map(|&t| {
        let c = problem.triangles[t as usize].map(corner);
        let (lo, hi) = bbox(&c);
        (c, lo.map(|x| x - reach), hi.map(|x| x + reach))
    }).collect();
    let Some(all) = held.iter().map(|h| (h.1, h.2)).reduce(|a, b| (std::array::from_fn(|k| a.0[k].min(b.0[k])), std::array::from_fn(|k| a.1[k].max(b.1[k])))) else { return };
    let within = |q: &P3, lo: &P3, hi: &P3| (0..3).all(|k| q[k] >= lo[k] && q[k] <= hi[k]);
    let more = crate::pool::runs(near.len(), 256, |i| {
        let q = model.mesh.nodes[i];
        !near[i] && within(&q, &all.0, &all.1) && held.iter().any(|(c, lo, hi)| within(&q, lo, hi) && dist(q, tetmesh::closest_on_tri(q, c[0], c[1], c[2])) < reach)
    });
    near.iter_mut().zip(more).for_each(|(n, m)| *n |= m);
}

/// The peaks over the nodes `keep` leaves (those at sharp edges are out): where the highest left is at
/// a rigid clamp, that has a spike of its own, and the nodes its rim reaches go too. Then also what
/// the wall at each such rim carries, and the most it pulls the layers apart.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn off_clamps_too(model: &Model, problem: &FeaProblem, u: &[f64], stress: &[[f64; 6]], size: &SizeGrid, axis: Option<P3>, sharp: &SharpEdges, keep: &mut [bool]) -> ((Peak, Peak, Peak, Peak, Option<Peak>, Vec<f64>), (Option<Peak>, Option<Peak>)) {
    let mesh = &model.mesh;
    let mut got = peaks(mesh, u, stress, axis, Some(keep));
    let mut rims: (Option<Peak>, Option<Peak>) = (None, None);
    // (One clamp may be left after another.)
    for _ in 0..3 {
        let (p, h) = (got.1.at, size.at(got.1.at));
        let Some(clamp) = mesh.nodes.iter().position(|q| *q == p).and_then(|node| clamp_at(model, problem, node, h)) else { break };
        let mut near = near_clamps(model, problem);
        beside_clamps(&mut near, model, problem, clamp, p, h);
        let less: Vec<bool> = keep.iter().zip(&near).map(|(k, n)| *k && !n).collect();
        if !less.iter().any(|&k| k) {
            break;
        }
        let next = peaks(mesh, u, stress, axis, Some(&less));
        if got.1.value <= 1.15 * next.1.value {
            break;
        }
        let line = rim_wall(problem, &problem.supports[clamp].triangles, p, h).filter(|w| !sharp.runs_along(p, w.1, 2.0 * h)).map(|w| (p, w));
        let (bend, pull) = worst_of(mesh, stress, problem, size, axis, line.as_slice());
        let most = |a: Option<Peak>, b: Option<Peak>| a.into_iter().chain(b).max_by(|a, b| a.value.total_cmp(&b.value));
        rims = (most(rims.0, bend), most(rims.1, pull));
        keep.copy_from_slice(&less);
        got = next;
    }
    (got, rims)
}

/// [`clamp_rim_peak`] for what pulls the layers apart along `axis`: where `lt` is on a rigid
/// clamp's face, the most away from every clamp or that the wall beside the rim carries. `corners`:
/// whether a node is at a sharp inside edge, or beside one, and what the walls that meet at those
/// carry (None where they are left out already): a spike there is no more the layers' than a rim's is.
#[allow(clippy::too_many_arguments)]
fn layers_off_the_rim(model: &Model, problem: &FeaProblem, stress: &[[f64; 6]], size: &SizeGrid, axis: P3, lt: Peak, keep: &dyn Fn(P3) -> bool, corners: Option<(&dyn Fn(usize) -> bool, &dyn Fn(usize) -> bool, &dyn Fn() -> Option<Peak>)>) -> Peak {
    let mesh = &model.mesh;
    let Some(node) = mesh.nodes.iter().position(|&p| p == lt.at) else { return lt };
    let clamp = clamp_at(model, problem, node, size.at(lt.at));
    if clamp.is_none() && !corners.is_some_and(|c| c.0(node)) {
        return lt;
    }
    let mut near = near_clamps(model, problem);
    if let Some(c) = clamp {
        beside_clamps(&mut near, model, problem, c, lt.at, size.at(lt.at));
    }
    let pull = |s: &[f64; 6]| {
        let a = axis;
        dot3([s[0] * a[0] + s[5] * a[1] + s[4] * a[2], s[5] * a[0] + s[1] * a[1] + s[3] * a[2], s[4] * a[0] + s[3] * a[1] + s[2] * a[2]], a)
    };
    let mut away: Option<Peak> = None;
    for (i, &p) in mesh.nodes.iter().enumerate().filter(|(i, p)| !near[*i] && keep(**p)) {
        let v = pull(&stress[i]);
        if away.is_none_or(|a| v > a.value) && !corners.is_some_and(|c| c.1(i)) {
            away = Some(Peak { value: v, at: p });
        }
    }
    let Some(away) = away.filter(|a| lt.value > 1.15 * a.value) else { return lt };
    let line = clamp.and_then(|c| rim_wall(problem, &problem.supports[c].triangles, lt.at, size.at(lt.at))).map(|w| (lt.at, w));
    let beside = worst_of(mesh, stress, problem, size, Some(axis), line.as_slice()).1;
    let corner = corners.and_then(|c| c.2());
    [beside, corner].into_iter().flatten().filter(|b| b.value < lt.value).fold(away, |a, b| if b.value > a.value { b } else { a })
}

/// When the von Mises peak sits on the rim of a fixed support, the note saying so and the
/// peak two element layers away from fixed faces. A clamp that holds every point of a face
/// rigidly makes a stress spike at its rim that grows with refinement; a real mount (bolts,
/// glue, a bed) spreads it, so the number away from the rim is the one to judge the part by.
fn clamp_rim_peak(model: &Model, problem: &FeaProblem, vm: &[f64], pv: Peak, size: &SizeGrid, at_sharp: bool, beside_sharp: &dyn Fn(usize) -> bool) -> Option<(String, Peak, Vec<u32>)> {
    if at_sharp {
        return None;
    }
    let mesh = &model.mesh;
    let peak_node = mesh.nodes.iter().position(|&p| p == pv.at)?;
    let clamp = clamp_at(model, problem, peak_node, size.at(pv.at))?;
    let mut near = near_clamps(model, problem);
    beside_clamps(&mut near, model, problem, clamp, pv.at, size.at(pv.at));
    let mut away: Option<Peak> = None;
    for (i, &p) in mesh.nodes.iter().enumerate() {
        // (Nor at a sharp inside edge, which has a spike of its own.)
        if !near[i] && away.is_none_or(|a| vm[i] > a.value) && !beside_sharp(i) {
            away = Some(Peak { value: vm[i], at: p });
        }
    }
    let away = away?;
    if pv.value <= 1.15 * away.value {
        return None;
    }
    let held = &problem.supports[clamp];
    Some((held.name.clone(), away, held.triangles.clone()))
}

/// A place that counts for what pulls the layers apart (`lt`) counts for the peak `r` too, though it
/// is as near a clamp as what is left out of that.
fn no_less_than_the_layers(mesh: &QuadMesh, vm: &[f64], r: Peak, lt: Option<Peak>) -> Peak {
    let Some(l) = lt.filter(|l| l.value > r.value) else { return r };
    let at = mesh.nodes.iter().position(|&p| p == l.at).map_or(l.value, |i| vm[i]);
    if at > r.value { Peak { value: at, at: l.at } } else { r }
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

pub(crate) fn solve_on(problem: &FeaProblem, size: &SizeGrid, deadline: Option<Instant>, mesh_deadline: Option<Instant>, max_tets: usize, strict_cap: bool, touching: Option<&[(P3, bool)]>) -> Result<StaticSolve, FeaError> {
    let t0 = Instant::now();
    let (mut model, lin) = build_model(problem, size, mesh_deadline, max_tets, strict_cap)?;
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
            let s = std::sync::Arc::new(displaced(&mut model, problem, touching, deadline));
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
    let corner = |t: u32| problem.triangles[t as usize].map(|v| problem.vertices[v as usize]);
    let (mut push, mut twist) = ([0.0; 3], 0.0);
    for l in &problem.loads {
        match l {
            Load::Force { force, .. } | Load::Point { force, .. } => push = add(push, *force),
            Load::Pressure { triangles, pressure, .. } => {
                for &t in triangles {
                    let [a, b, c] = corner(t);
                    push = add(push, scale(cross(sub(b, a), sub(c, a)), -0.5 * pressure));
                }
            }
            Load::Torque { torque, .. } => twist += dot3(*torque, out).abs(),
            // (g/cm3 times mm3 is mg.)
            Load::Gravity { g } => push = add(push, scale(*g, 9.80665e-6 * problem.material.density * crate::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs())),
            Load::Pull(_) => return GRIP,
            Load::Warmth(_) => {}
        }
    }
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
    let mut r2 = model.system().solve(f, u, &CgOptions { tol, max_iter: 50_000, deadline, threads: 0 }, true);
    r2.iterations += rep.iterations;
    r2
}

fn peaks(mesh: &QuadMesh, u: &[f64], stress: &[[f64; 6]], axis: Option<P3>, keep: Option<&[bool]>) -> (Peak, Peak, Peak, Peak, Option<Peak>, Vec<f64>) {
    let n = mesh.nodes.len();
    let mut vm = Vec::with_capacity(n);
    let mut pd = Peak { value: 0.0, at: mesh.nodes[0] };
    let mut pv = Peak { value: f64::NEG_INFINITY, at: mesh.nodes[0] };
    let mut p1 = Peak { value: f64::NEG_INFINITY, at: mesh.nodes[0] };
    let mut p3 = Peak { value: f64::INFINITY, at: mesh.nodes[0] };
    let mut lt = axis.map(|_| Peak { value: f64::NEG_INFINITY, at: mesh.nodes[0] });
    let kept = |i: usize| keep.is_none_or(|k| k[i]);
    let of = crate::pool::runs(n, 512, |i| if kept(i) { principal(&stress[i]) } else { [0.0; 3] });
    for i in 0..n {
        let d = norm([u[3 * i], u[3 * i + 1], u[3 * i + 2]]);
        if d > pd.value {
            pd = Peak { value: d, at: mesh.nodes[i] };
        }
        let s = &stress[i];
        let v = von_mises(s);
        vm.push(v);
        if !kept(i) {
            continue;
        }
        if v > pv.value {
            pv = Peak { value: v, at: mesh.nodes[i] };
        }
        let pr = of[i];
        if pr[0] > p1.value {
            p1 = Peak { value: pr[0], at: mesh.nodes[i] };
        }
        if pr[2] < p3.value {
            p3 = Peak { value: pr[2], at: mesh.nodes[i] };
        }
        if let (Some(a), Some(l)) = (axis, lt.as_mut()) {
            // n . sigma . n
            let sn = [s[0] * a[0] + s[5] * a[1] + s[4] * a[2], s[5] * a[0] + s[1] * a[1] + s[3] * a[2], s[4] * a[0] + s[3] * a[1] + s[2] * a[2]];
            let val = dot3(sn, a);
            if val > l.value {
                *l = Peak { value: val, at: mesh.nodes[i] };
            }
        }
    }
    (pd, pv, p1, p3, lt, vm)
}

/// A result from one mesh's displacements, judged as [`solve`] judges its first mesh: away from
/// sharp inside edges, point loads and the rims of rigid clamps.
pub(crate) fn result_of(model: &Model, problem: &FeaProblem, size: &SizeGrid, u: &[f64], cg: &sparse::CgReport) -> FeaResult {
    let mesh = &model.mesh;
    let n = mesh.nodes.len();
    let axis = problem.material.axis();
    let displacement: Vec<P3> = u.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let es = element_stresses(mesh, &model.d, &displacement, model.threads);
    let rec = recover(mesh, &es);
    let (pd, pv, mut p1, mut p3, mut lt, vm) = peaks(mesh, u, &rec.stress, axis, None);
    let sharp = SharpEdges::find(&problem.vertices, &problem.triangles, problem.options.surface.as_ref().map(|s| s.0.as_ref()));
    let zones = point_load_zones(problem);
    let under_load = in_point_load_zone(&zones, size, pv.at).map(str::to_string);
    let clear = |p: P3| !sharp.near(p, 2.0 * size.at(p)) && !sharp.reaches(problem, p) && in_point_load_zone(&zones, size, p).is_none();
    let mut away = None;
    let own = widths(mesh);
    let near_sharp = |i: usize| sharp.spike(mesh.nodes[i], own[i], size.at(mesh.nodes[i]));
    let beside_sharp = |i: usize| sharp.spike(mesh.nodes[i], 2.0 * own[i], 2.0 * size.at(mesh.nodes[i])) || sharp.reaches(problem, mesh.nodes[i]);
    if under_load.is_none() && mesh.nodes.iter().position(|p| *p == pv.at).is_some_and(near_sharp) {
        let mut keep: Vec<bool> = crate::pool::runs(n, 512, |i| clear(mesh.nodes[i]));
        if keep.iter().any(|&k| k) {
            let ((_, a, ap1, ap3, alt, _), rims) = off_clamps_too(model, problem, u, &rec.stress, size, axis, &sharp, &mut keep);
            if pv.value > 1.15 * a.value {
                let (bend, pull) = worst_across(mesh, &rec.stress, &vm, problem, size, axis, &sharp, &|p| in_point_load_zone(&zones, size, p).is_some());
                let over = |a: Peak, b: Option<Peak>| b.filter(|b| b.value > a.value).unwrap_or(a);
                away = Some(over(over(a, bend), rims.0));
                (p1, p3) = (ap1, ap3);
                let pull = pull.map(|p| over(p, rims.1)).or(rims.1);
                lt = match (alt, pull) {
                    (Some(a), Some(b)) if b.value > a.value => Some(b),
                    (a, _) => a,
                };
            }
        }
    }
    let at_sharp = away.is_some();
    let rim = clamp_rim_peak(model, problem, &vm, pv, size, at_sharp, &beside_sharp).map(|(_, away, held)| {
        let line = rim_wall(problem, &held, pv.at, size.at(pv.at)).filter(|w| !sharp.runs_along(pv.at, w.1, 2.0 * size.at(pv.at))).map(|w| (pv.at, w));
        let corner = worst_across(mesh, &rec.stress, &vm, problem, size, None, &sharp, &|p| in_point_load_zone(&zones, size, p).is_some()).0;
        [worst_of(mesh, &rec.stress, problem, size, None, line.as_slice()).0, corner].into_iter().flatten().fold(away, |a, b| if b.value > a.value { b } else { a })
    });
    if let (Some(l), Some(a)) = (lt, axis) {
        let walls = || worst_across(mesh, &rec.stress, &vm, problem, size, axis, &sharp, &|p| in_point_load_zone(&zones, size, p).is_some()).1;
        lt = Some(layers_off_the_rim(model, problem, &rec.stress, size, a, l, &|p| !at_sharp || clear(p), (!at_sharp).then_some((&near_sharp, &beside_sharp, &walls))));
    }
    let rim = rim.map(|r| no_less_than_the_layers(mesh, &vm, r, lt));
    FeaResult {
        mesh: mesh.clone(),
        displacement,
        max_displacement: pd,
        max_von_mises: pv,
        max_von_mises_away_from_sharp_edges: away.or(rim),
        point_load_radius: None,
        peak_under_point_load: under_load,
        max_principal: p1,
        min_principal: p3,
        max_layer_tension: lt,
        reactions: reactions(model, problem, u),
        applied_total: model.applied_total,
        applied_size: model.applied_size,
        error_estimate: (rec.total_err / rec.norm2.max(1e-300)).sqrt(),
        peak_change: None,
        converged: cg.converged,
        budget_exhausted: false,
        singular_peak: at_sharp,
        first_mesh_only: None,
        notes: Vec::new(),
        stats: FeaStats { tets: mesh.tets.len(), nodes: n, dofs: 3 * n, cg_iterations: cg.iterations, cg_residual: cg.rel_residual, ..Default::default() },
        stress: rec.stress,
        von_mises: vm,
        elem_stress: es,
    }
}

/// Solve a linear static problem: mesh, assemble, solve, recover stresses, and refine where
/// the estimated error is high, on a schedule fixed by element counts and error estimates.
/// Refused with [`FeaError::OutOfTime`] when that schedule does not finish inside the budget.
/// See the module docs.
pub fn solve(problem: &FeaProblem) -> Result<FeaResult, FeaError> {
    let start = Instant::now();
    let clock = crate::budget::CpuClock::start();
    let opts = &problem.options;
    // The wall-clock limit: the budget and half again, at least a second more (the work
    // allowance is sized to the budget on a quiet machine; the rest is room for a busy one).
    // Passing it refuses the run; it never picks a different answer.
    let deadline = start + opts.budget + (opts.budget / 2).max(Duration::from_secs(1));
    let out_of_time = |stage: &str| FeaError::OutOfTime { stage: stage.to_string(), budget: opts.budget, used: Some(clock.used()) };
    let (lo, hi) = bbox(&problem.vertices);
    let volume = tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs();
    let h0 = opts.size.unwrap_or_else(|| auto_size(volume, opts.initial_tets));
    let longest = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
    let res = ((longest / (h0 * 0.5)).ceil() as usize).clamp(4, 96);
    let mut size = SizeGrid::uniform(lo, hi, h0, res);
    // A point load is spread over a patch about one element of the first mesh across, and that
    // patch stays as the mesh refines: spread over one element of each new mesh, the stress
    // under it grows without limit (refinement chases it, and a small change of the part moved
    // the answer many times over); over a fixed patch it settles.
    let patched;
    let problem = if problem.loads.iter().any(|l| matches!(l, Load::Point { radius: None, .. })) {
        let loads = problem
            .loads
            .iter()
            .map(|l| match l {
                Load::Point { name, point, force, radius: None } => Load::Point { name: name.clone(), point: *point, force: *force, radius: Some(1.5 * h0) },
                l => l.clone(),
            })
            .collect();
        patched = FeaProblem { loads, ..problem.clone() };
        &patched
    } else {
        problem
    };
    let axis = problem.material.axis();

    let mut notes = Vec::new();
    // (tracked peak, where, raw peak)
    let mut history: Vec<(f64, P3, f64)> = Vec::new();
    let mut last_raw_change: Option<f64> = None;
    let sharp = SharpEdges::find(&problem.vertices, &problem.triangles, problem.options.surface.as_ref().map(|s| s.0.as_ref()));
    let load_zones = point_load_zones(problem);
    // Curved onto the exact surface, the elements follow it below the facet size too.
    let curved = if problem.options.surface.is_some() { CurvedFacets::find(&[], &[]) } else { CurvedFacets::find(&problem.vertices, &problem.triangles) };
    let mut best: Option<FeaResult> = None;
    let mut iteration = 0usize;
    let mut last_tets;
    // elements of every mesh solved so far: the work done, against `work_tets`
    let mut work = 0usize;
    let mut clamp_note: Option<String> = None;
    let mut facet_limited = false;
    let mut budget_exhausted = false;
    let mut mesh_total = Duration::ZERO;
    let mut solve_total = Duration::ZERO;
    // The first mesh's complete result, kept to answer with when a refinement runs out of time
    // (`first_mesh_on_timeout`), and what that refinement was doing.
    let mut first_result: Option<(FeaResult, Option<f64>, Option<String>)> = None;
    let mut cut_short: Option<&str> = None;
    let mut touched: Option<Vec<(P3, bool)>> = None;
    loop {
        let first = best.is_none();
        // The first mesh may use 60% of the budget (at least 2 s: a short budget is for the
        // solve, and meshing used to have none), so the solve has time too; a refinement may
        // use what is left. Out of time anywhere: refused.
        let mesh_deadline = if first { start + opts.budget.mul_f64(0.6).max(Duration::from_secs(2)) } else { deadline };
        let (max_tets, strict) = match opts.first_max_tets {
            Some(m) if first => (m.min(opts.max_tets), true),
            _ => (opts.max_tets, false),
        };
        let s = match solve_on(problem, &size, Some(deadline), Some(mesh_deadline), max_tets, strict, touched.as_deref()) {
            Ok(s) => s,
            Err(FeaError::Mesh(MeshError::Budget { .. })) if !first && first_result.is_some() => {
                cut_short = Some("meshing a refined mesh");
                break;
            }
            // the mesher ran out of time: no answer (a refinement cut short is not a result,
            // and falling back to the previous mesh would make the answer depend on load)
            Err(e @ FeaError::Mesh(MeshError::Budget { .. })) => return Err(e),
            Err(e) => {
                if first {
                    return Err(e);
                }
                // a refinement that cannot be meshed (too many elements, not conforming):
                // decided by the geometry, so the previous mesh answers
                notes.push(format!("note: refinement {} failed ({e}); result is from the previous mesh", iteration));
                break;
            }
        };
        touched = Some(s.touched.clone()).filter(|t| !t.is_empty());
        if s.cg.timed_out && !s.cg.converged {
            if !first && first_result.is_some() {
                cut_short = Some("solving a refined mesh");
                break;
            }
            return Err(out_of_time(if first { "solving the first mesh" } else { "solving a refined mesh" }));
        }
        if Instant::now() > deadline {
            if !first && first_result.is_some() {
                cut_short = Some("recovering a refined mesh's stresses");
                break;
            }
            return Err(out_of_time("recovering the stresses"));
        }
        mesh_total += s.mesh_time;
        solve_total += s.solve_time;
        if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
            eprintln!(
                "  solve {iteration}: {} tets ({} curved, {} held short), min dihedral {:.2} deg, {} under 5 deg, mesh {:?}, solve {:?}, {} cg iterations",
                s.model.mesh.tets.len(),
                s.model.curved.0,
                s.model.curved.1,
                s.mesh_stats.min_dihedral_deg,
                s.mesh_stats.poor_tets,
                s.mesh_time,
                s.solve_time,
                s.cg.iterations
            );
        }
        let after = Instant::now();
        let mesh = &s.model.mesh;
        let n = mesh.nodes.len();
        let up: Vec<P3> = (0..n).map(|i| [s.u[3 * i], s.u[3 * i + 1], s.u[3 * i + 2]]).collect();
        let es = element_stresses(mesh, &s.model.d, &up, s.model.threads);
        let mut rec = recover(mesh, &es);
        if mesh.through.is_empty() {
            calm(problem, &size, mesh, &es, &mut rec.stress);
        }
        let (pd, pv, mut p1, mut p3, mut lt, vm) = peaks(mesh, &s.u, &rec.stress, axis, None);
        // A peak on a sharp inside edge has no finite value (it grows as the mesh refines): it
        // is one when it sits within about one element of such an edge and grew in the last
        // refinement. Then the figures to judge strength by are the peaks two elements or more
        // away from every such edge, all taken over the same nodes (so none is set by the mesh). A peak under a
        // point load is not an edge's: it stays the figure (the load is spread over about one
        // element, so it is the stress under that patch), and the note says to spread the load.
        let grew = history.last().is_none_or(|&(_, _, prev)| pv.value > prev);
        let own = widths(mesh);
        let near_sharp = |i: usize| sharp.spike(mesh.nodes[i], own[i], size.at(mesh.nodes[i]));
        let beside_sharp = |i: usize| sharp.spike(mesh.nodes[i], 2.0 * own[i], 2.0 * size.at(mesh.nodes[i])) || sharp.reaches(problem, mesh.nodes[i]);
        let under_load = in_point_load_zone(&load_zones, &size, pv.at).map(str::to_string);
        let mut away = None;
        if under_load.is_none() && grew && mesh.nodes.iter().position(|p| *p == pv.at).is_some_and(near_sharp) {
            // (two elements: the singular field pollutes the first ring of elements past one)
            let mut keep: Vec<bool> = crate::pool::runs(n, 512, |i| {
                let p = mesh.nodes[i];
                !sharp.near(p, 2.0 * size.at(p)) && !sharp.reaches(problem, p) && in_point_load_zone(&load_zones, &size, p).is_none()
            });
            if keep.iter().any(|&k| k) {
                let ((_, a, ap1, ap3, alt, _), rims) = off_clamps_too(&s.model, problem, &s.u, &rec.stress, &size, axis, &sharp, &mut keep);
                if pv.value > 1.15 * a.value {
                    // What the walls that meet at the sharp edges carry counts too: it is often the
                    // most loaded section of all (a peg's root).
                    let (bend, pull) = worst_across(mesh, &rec.stress, &vm, problem, &size, axis, &sharp, &|p| in_point_load_zone(&load_zones, &size, p).is_some());
                    let over = |a: Peak, b: Option<Peak>| b.filter(|b| b.value > a.value).unwrap_or(a);
                away = Some(over(over(a, bend), rims.0));
                    (p1, p3) = (ap1, ap3);
                    let pull = pull.map(|p| over(p, rims.1)).or(rims.1);
                lt = match (alt, pull) {
                        (Some(a), Some(b)) if b.value > a.value => Some(b),
                        (a, _) => a,
                    };
                }
            }
        }
        let at_sharp = away.is_some();
        // a peak on the rim of a fixed face never settles either (rigid-clamp spike): track
        // the peak away from the rim instead
        let rim = clamp_rim_peak(&s.model, problem, &vm, pv, &size, at_sharp, &beside_sharp).map(|(name, away, held)| {
            let line = rim_wall(problem, &held, pv.at, size.at(pv.at)).filter(|w| !sharp.runs_along(pv.at, w.1, 2.0 * size.at(pv.at))).map(|w| (pv.at, w));
            // (And what the walls carry that meet at the corners left out.)
            let bend = worst_of(mesh, &rec.stress, problem, &size, None, line.as_slice()).0;
            let corner = worst_across(mesh, &rec.stress, &vm, problem, &size, None, &sharp, &|p| in_point_load_zone(&load_zones, &size, p).is_some()).0;
            (name, [bend, corner].into_iter().flatten().fold(away, |a, b| if b.value > a.value { b } else { a }))
        });
        if let (Some(l), Some(a)) = (lt, axis) {
            let keep = |p: P3| !at_sharp || (!sharp.near(p, 2.0 * size.at(p)) && !sharp.reaches(problem, p) && in_point_load_zone(&load_zones, &size, p).is_none());
            let walls = || worst_across(mesh, &rec.stress, &vm, problem, &size, axis, &sharp, &|p| in_point_load_zone(&load_zones, &size, p).is_some()).1;
            lt = Some(layers_off_the_rim(&s.model, problem, &rec.stress, &size, a, l, &keep, (!at_sharp).then_some((&near_sharp, &beside_sharp, &walls))));
        }
        let rim = rim.map(|(name, r)| (name, no_less_than_the_layers(mesh, &vm, r, lt)));
        // the peak that should settle: away from sharp inside edges when the overall peak
        // sits on one
        let tracked = if at_sharp {
            away.unwrap()
        } else if let Some((_, a)) = &rim {
            *a
        } else {
            pv
        };
        if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
            eprintln!("    read off in {:?}; {:?} since the start", after.elapsed(), start.elapsed());
        }
        let eta = (rec.total_err / rec.norm2.max(1e-300)).sqrt();
        let complete = s.cg.converged;
        if !complete && !first {
            // a refinement whose solver stopped at its iteration limit (not at a time): the
            // last complete one answers
            notes.push(format!("note: the solver did not converge on refinement {} (residual {:.1e}); reporting the previous mesh", iteration, s.cg.rel_residual));
            break;
        }
        let peak_change = history.last().map(|&(prev, _, _)| (tracked.value - prev).abs() / tracked.value.abs().max(1e-300));
        let raw_change = history.last().map(|&(_, _, prev)| (pv.value - prev) / prev.abs().max(1e-300));
        history.push((tracked.value, tracked.at, pv.value));
        let reactions = reactions(&s.model, problem, &s.u);
        let stats = FeaStats {
            tets: mesh.tets.len(),
            nodes: n,
            dofs: 3 * n,
            cg_iterations: s.cg.iterations,
            cg_residual: s.cg.rel_residual,
            min_dihedral_deg: s.mesh_stats.min_dihedral_deg,
            curved_tets: s.model.curved.0,
            straight_tets: s.model.curved.1,
            refinements: iteration,
            mesh_time: mesh_total,
            solve_time: solve_total,
            total_time: start.elapsed(),
        };
        let result = FeaResult {
            mesh: s.model.mesh.clone(),
            displacement: up,
            stress: rec.stress.clone(),
            von_mises: vm.clone(),
            max_displacement: pd,
            max_von_mises: pv,
            max_von_mises_away_from_sharp_edges: if at_sharp { away } else { rim.as_ref().map(|r| r.1) },
            peak_under_point_load: under_load.clone(),
            point_load_radius: under_load.as_ref().and_then(|n| {
                problem.loads.iter().find_map(|l| match l {
                    Load::Point { name, radius, .. } if name == n => *radius,
                    _ => None,
                })
            }),
            max_principal: p1,
            min_principal: p3,
            max_layer_tension: lt,
            reactions,
            applied_total: s.model.applied_total,
            applied_size: s.model.applied_size,
            error_estimate: eta,
            peak_change,
            converged: false,
            budget_exhausted: false,
            singular_peak: at_sharp,
            first_mesh_only: None,
            notes: Vec::new(),
            stats,
            elem_stress: es.clone(),
        };
        clamp_note = rim.map(|(name, a)| {
            format!(
                "note: the peak von Mises stress {:.3} MPa at {} is on the rim of fixed support '{name}', where a perfectly rigid clamp makes a spike a real mount spreads out; judged by what the wall carries beside it and the peak away from it: {:.3} MPa at {}",
                pv.value,
                fmt_p(pv.at),
                a.value,
                fmt_p(a.at)
            )
        });
        if !complete {
            // the first solve stopped at its iteration limit: partial result
            if !(s.cg.rel_residual < 1e-3) {
                return Err(FeaError::Unbalanced { residual: s.cg.rel_residual });
            }
            notes.push(format!(
                "warning: solver stopped at its iteration limit before converging (residual {:.1e}); displacements and stresses are approximate, use a coarser size",
                s.cg.rel_residual
            ));
            best = Some(result);
            break;
        }
        if first && opts.first_mesh_on_timeout && opts.adaptive {
            first_result = Some((result.clone(), raw_change, clamp_note.clone()));
        }
        best = Some(result);
        last_raw_change = raw_change;
        last_tets = mesh.tets.len();
        work += last_tets;

        // stop?
        if !opts.adaptive {
            break;
        }
        if let Some(c) = peak_change
            && c <= opts.peak_tolerance
        {
            break;
        }
        if iteration >= opts.max_refinements {
            break;
        }
        // refine: mark the elements carrying half of the estimated error (Doerfler), halve
        // their size; elements at sharp inside edges are refined once at most (their error
        // never goes away: the stress there is singular)
        let ne = mesh.tets.len();
        let mut order: Vec<usize> = (0..ne).collect();
        order.sort_by(|&a, &b| rec.elem_err[b].partial_cmp(&rec.elem_err[a]).unwrap());
        let mut new_size = size.clone();
        let mut refined = 0usize;
        let mut acc = 0.0;
        for &e in &order {
            if acc >= 0.5 * rec.total_err {
                break;
            }
            acc += rec.elem_err[e];
            let p = mesh.corner_points(e);
            let c = scale(add(add(p[0], p[1]), add(p[2], p[3])), 0.25);
            let he = (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).map(|(i, j)| dist(p[i], p[j])).sum::<f64>() / 6.0;
            if iteration > 0 && sharp.near(c, 1.5 * he) {
                continue;
            }
            let mut target = he * 0.55;
            if let Some(l) = &opts.layer {
                if size.at(c) <= 1.1 * l.least() {
                    continue;
                }
                target = target.max(l.least());
            }
            if let Some(fs) = curved.facet_size_near(c, 1.5 * he) {
                if he <= 1.2 * fs {
                    continue;
                }
                target = target.max(fs);
            }
            new_size.refine_ball(c, he, target);
            refined += 1;
        }
        // the peak region (away from sharp inside edges) always gets finer; a peak on a sharp
        // inside edge (under a point load's patch, so not set aside above) once at most, as the
        // elements there
        {
            let at = if clamp_note.is_some() { tracked.at } else { away.map(|a| a.at).unwrap_or(pv.at) };
            let hp = size.at(at);
            let least = opts.layer.as_ref().map_or(0.0, |l| l.least());
            let target = (0.6 * hp).max(curved.facet_size_near(at, 1.5 * hp).unwrap_or(0.0)).max(least);
            if iteration > 0 && sharp.near(at, 1.5 * hp) {
                if refined == 0 {
                    break;
                }
            } else if target < hp / 1.2 {
                new_size.refine_ball(at, 1.5 * hp, target);
                refined += 1;
            } else if refined == 0 {
                // every element worth refining already matches the facets of the curved
                // faces around it: a finer mesh would only resolve the tessellation
                facet_limited = opts.layer.is_none();
                break;
            }
        }
        new_size.limit_gradation(0.35);
        curved.floor_size(&size, &mut new_size);
        if refined == 0 && peak_change.is_none() && eta < 0.02 {
            break;
        }
        // the next round's elements, estimated from the size fields: past the allowance of
        // work (a count, so the same on any machine at any load), stop here
        let est_tets = estimate_next(&size, &new_size, last_tets, if opts.layer.is_some() { 2 } else { 3 });
        if work + est_tets > opts.work_tets {
            budget_exhausted = true;
            notes.push(format!(
                "note: stopped refining at {} tets (the next mesh, ~{} tets, would pass the run's allowance of {} tets over all its meshes); peak stress may still change",
                last_tets, est_tets, opts.work_tets
            ));
            break;
        }
        size = new_size;
        iteration += 1;
    }
    // A refinement ran out of time: the first mesh answers, the same on any machine, and says so.
    if let Some(stage) = cut_short {
        let (r, raw, clamp) = first_result.take().expect("kept with first_mesh_on_timeout");
        best = Some(r);
        last_raw_change = raw;
        clamp_note = clamp;
        budget_exhausted = false;
        facet_limited = false;
        notes.retain(|n| !n.contains("refinement"));
        notes.push(format!(
            "note: its refinement did not finish within the budget (stopped {stage}), so these figures are from the first mesh, {} tets, whose estimated error is {:.0}% (the peak stress usually rises as the mesh refines)",
            best.as_ref().map_or(0, |r| r.stats.tets),
            best.as_ref().map_or(0.0, |r| r.error_estimate) * 100.0
        ));
    }
    let mut result = best.expect("at least one solve");
    result.first_mesh_only = cut_short.map(str::to_string);
    // convergence and singularity judgement
    let settled = result.peak_change.is_some_and(|c| c <= opts.peak_tolerance);
    result.converged = result.stats.cg_residual <= opts.solver_tolerance * 1.0001 && (!opts.adaptive || settled || result.error_estimate < 0.02);
    if let Some(name) = &result.peak_under_point_load {
        let r = result.point_load_radius;
        notes.push(format!(
            "note: the peak von Mises stress {:.3} MPa at {} is under the point load '{name}': a point load is spread over a patch {} in radius (about one element of the first mesh), so the stress there is set by that patch, not by the part. To judge the stress where the load bears, spread it over the face or patch it rests on",
            result.max_von_mises.value,
            fmt_p(result.max_von_mises.at),
            r.map(|r| format!("{r:.1} mm")).unwrap_or_else(|| "about one element".into()),
        ));
    }
    if result.singular_peak {
        let away = result.max_von_mises_away_from_sharp_edges.unwrap();
        notes.push(format!(
            "warning: the peak von Mises stress {:.3} MPa at {} is on a sharp inside edge, where stress has no finite value (it grows as the mesh is refined{}). Round that edge with a fillet. Judged by what the walls there carry and the peak away from it: {:.3} MPa at {}",
            result.max_von_mises.value,
            fmt_p(result.max_von_mises.at),
            match last_raw_change {
                Some(c) => format!(": {:+.0}% in the last refinement", c * 100.0),
                None => String::new(),
            },
            away.value,
            fmt_p(away.at)
        ));
    }
    notes.extend(clamp_note);
    if facet_limited {
        notes.push("note: refinement stopped where the mesh reached the facet size of curved faces; for a finer stress result there, tessellate those faces finer".into());
    }
    if opts.adaptive && !settled && !budget_exhausted && !result.singular_peak && result.stats.refinements >= opts.max_refinements {
        notes.push(format!("note: peak stress still changed {:.1}% at the last of {} refinements", result.peak_change.unwrap_or(0.0) * 100.0, opts.max_refinements));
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
    result.budget_exhausted = budget_exhausted;
    result.notes = notes;
    result.stats.total_time = start.elapsed();
    Ok(result)
}

fn estimate_next(old: &SizeGrid, new: &SizeGrid, last_tets: usize, ways: i32) -> usize {
    // ratio of integrated 1/h^3 over the grid (one layer: 1/h^2)
    let s = |g: &SizeGrid| g.vals.iter().map(|h| 1.0 / h.powi(ways)).sum::<f64>();
    (last_tets as f64 * s(new) / s(old).max(1e-300)) as usize
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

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
        let push = |x: f64, y: f64| Load::Point { name: format!("at {x}"), point: [x, 5.0, 28.0], force: [0.0, y, 0.0], radius: Some(3.0) };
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
