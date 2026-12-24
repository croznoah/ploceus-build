//! Steady heat conduction through parts in place: where they get hot around motors, LEDs,
//! regulators and boards, inside enclosures or out in the open.
//!
//! The parts are voxelised on one grid (cell size picked from how thin the parts are,
//! capped by a cell budget) and solved as a finite-volume network: conduction between
//! neighbouring cells (harmonic mean of the two conductivities), convection plus linearised
//! radiation from outside faces to the room, and each sealed pocket of air inside an
//! enclosure lumped into one air node that walls warm by convection and vents cool. The
//! system is symmetric positive definite and solved with conjugate gradients preconditioned
//! by an aggregation multigrid V-cycle, inside a time budget.
//!
//! Units: geometry in mm, conductivity W/(m·K), film coefficients W/(m²·K), power W,
//! temperatures °C. Results come back as numbers with where they peak, and as digest lines.

use crate::infill::{Core, infill_conductivity};
use crate::regions::Regions;
use crate::solidmesh::{SolidMesh, fmt_point, solid_intervals};
use ploceus_geom::{Vec3, v3};
use crate::cells::Cells;
use std::time::{Duration, Instant};

/// Stefan-Boltzmann constant, W/(m²·K⁴).
pub const SIGMA: f64 = 5.670_374e-8;

/// One part in place: its closed mesh, its conductivity and how well it radiates.
#[derive(Clone, Debug)]
pub struct ThermalPart {
    pub name: String,
    pub mesh: SolidMesh,
    /// Thermal conductivity, W/(m·K). PLA ≈ 0.13, PETG ≈ 0.2, aluminium ≈ 167.
    pub k: f64,
    /// Emissivity for radiation to the room (0 to leave radiation out). Plastics ≈ 0.9.
    pub emissivity: f64,
    /// Its infill, if it is printed with one inside solid walls.
    pub core: Option<Core>,
    /// What it takes to warm it, J/(m³·K): its density times its specific heat. (Only for how
    /// temperatures change over time.)
    pub holds: f64,
}

impl ThermalPart {
    pub fn new(name: &str, mesh: SolidMesh, k: f64) -> Self {
        ThermalPart { name: name.to_string(), mesh, k, emissivity: 0.9, core: None, holds: 2.2e6 }
    }
}

/// Where a source or boundary applies. For a source, `Whole` means the whole part; for a
/// boundary, every outside face.
#[derive(Clone, Copy, Debug)]
pub enum Region {
    Whole,
    Box { lo: Vec3, hi: Vec3 },
    Sphere { center: Vec3, radius: f64 },
}

impl Region {
    pub fn contains(&self, p: Vec3) -> bool {
        match *self {
            Region::Whole => true,
            Region::Box { lo, hi } => p.x >= lo.x && p.y >= lo.y && p.z >= lo.z && p.x <= hi.x && p.y <= hi.y && p.z <= hi.z,
            Region::Sphere { center, radius } => p.distance(center) <= radius,
        }
    }
}

/// Heat put into a part (a motor's losses, an LED, a regulator on a board), spread evenly
/// through the part's cells inside `region`.
#[derive(Clone, Debug)]
pub struct HeatSource {
    pub name: String,
    pub part: usize,
    pub watts: f64,
    pub region: Region,
}

/// What happens at outside faces in a region, instead of the room's film coefficient.
#[derive(Clone, Copy, Debug)]
pub enum Boundary {
    /// Held at a temperature (a heated bed under the part, a heatsink, a hot mug).
    Fixed { region: Region, temp_c: f64 },
    /// No heat crosses (a face against foam, or a symmetry plane).
    Insulated { region: Region },
    /// Its own film coefficient and air temperature (a fan blowing on one side).
    Film { region: Region, h: f64, air_c: f64 },
}

#[derive(Clone, Debug)]
pub struct ThermalSetup {
    pub parts: Vec<ThermalPart>,
    pub sources: Vec<HeatSource>,
    /// Room (and radiation surroundings) temperature, °C.
    pub ambient_c: f64,
    /// Film coefficient from outside faces to the room, W/(m²·K). Still air ≈ 5–10, a fan ≈ 25–100.
    pub h_outside: f64,
    /// Film coefficient from walls to the air sealed inside an enclosure, W/(m²·K).
    pub h_inside: f64,
    /// Air exchange of each enclosed pocket with the room, W/K (= mass flow × cp; from
    /// `airflow` for a vented box). 0 for a sealed box.
    pub vent_w_per_k: f64,
    /// Face overrides, applied in order: the last that contains a face's centre wins.
    pub boundaries: Vec<Boundary>,
}

impl ThermalSetup {
    pub fn new(parts: Vec<ThermalPart>, ambient_c: f64) -> Self {
        ThermalSetup { parts, sources: Vec::new(), ambient_c, h_outside: 8.0, h_inside: 4.0, vent_w_per_k: 0.0, boundaries: Vec::new() }
    }
}

#[derive(Clone, Debug)]
pub struct ThermalOptions {
    /// Cell size in mm; `None` picks it from the parts' thickness and the cell budget.
    pub cell: Option<f64>,
    /// Most grid cells (solid and air) the solve may use.
    pub max_cells: usize,
    /// Wall-clock budget for the solve. It decides only whether there is an answer (past it the
    /// solve is refused with [`ThermalError::OutOfTime`]), never which: the grid and the
    /// solver's stopping point are set by sizes and residuals.
    pub budget: Duration,
    /// Relative residual the solve stops at.
    pub tol: f64,
}

impl Default for ThermalOptions {
    fn default() -> Self {
        ThermalOptions { cell: None, max_cells: 400_000, budget: Duration::from_millis(1500), tol: 1e-7 }
    }
}

#[derive(Clone, Debug)]
pub struct PartTemp {
    pub name: String,
    pub max_c: f64,
    pub at: Vec3,
    pub mean_c: f64,
    pub cells: usize,
}

#[derive(Clone, Debug)]
pub struct CavityAir {
    pub temp_c: f64,
    /// Air volume, mm³.
    pub volume: f64,
    /// Its middle (the centroid of its air).
    pub at: Vec3,
}

#[derive(Clone, Debug)]
pub struct ThermalResult {
    pub max_c: f64,
    pub at: Vec3,
    /// Index of the hottest part.
    pub hottest: usize,
    pub parts: Vec<PartTemp>,
    pub cavities: Vec<CavityAir>,
    pub watts_in: f64,
    /// Heat leaving to the room air, films and vents, W.
    pub watts_out: f64,
    /// Net heat flowing into fixed-temperature faces, W (negative where a fixed face, like a
    /// heated bed, feeds heat in). `watts_in = watts_out + watts_to_fixed` when solved.
    pub watts_to_fixed: f64,
    pub cell: f64,
    pub cells: usize,
    pub iterations: usize,
    pub residual: f64,
    pub converged: bool,
    pub elapsed: Duration,
    /// Assumptions and limits worth telling the reader.
    pub notes: Vec<String>,
    pub ambient_c: f64,
    /// Temperature at every solid cell (centre, owner part, °C), for pictures and probes.
    pub field: Vec<(Vec3, u16, f64)>,
}

impl ThermalResult {
    /// Temperature at a point (nearest solid cell within two cells), if it is in a part.
    pub fn temp_at(&self, p: Vec3) -> Option<f64> {
        self.field.iter().map(|&(c, _, t)| (c.distance(p), t)).filter(|&(d, _)| d <= 2.0 * self.cell).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, t)| t)
    }

    /// Lines for the digest.
    pub fn facts(&self) -> Vec<String> {
        let mut out = Vec::new();
        out.push(format!(
            "heat: {:.2} W into {} part(s) in a {:.0} °C room; hottest {:.1} °C in `{}` at {} mm",
            self.watts_in,
            self.parts.len(),
            self.ambient_c,
            self.max_c,
            self.parts[self.hottest].name,
            fmt_point(self.at)
        ));
        for p in &self.parts {
            out.push(format!("  `{}`: max {:.1} °C at {} mm, mean {:.1} °C", p.name, p.max_c, fmt_point(p.at), p.mean_c));
        }
        for (i, c) in self.cavities.iter().enumerate() {
            out.push(format!("  enclosed air {} ({:.0} ml around {} mm): {:.1} °C", i + 1, c.volume / 1000.0, fmt_point(c.at), c.temp_c));
        }
        out.push(format!(
            "  solved on {} cells of {:.2} mm in {} ms ({} iterations{}); {:.2} W to the room{}",
            self.cells,
            self.cell,
            self.elapsed.as_millis(),
            self.iterations,
            if self.converged { String::new() } else { format!(", did NOT converge (residual {:.1e}): temperatures may read low", self.residual) },
            self.watts_out,
            if self.watts_to_fixed.abs() > 1e-9 { format!(", {:.2} W into held-temperature faces", self.watts_to_fixed) } else { String::new() }
        ));
        out.extend(self.notes.iter().map(|n| format!("  note: {n}")));
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ThermalError {
    NoParts,
    /// A source's region holds none of its part's cells.
    SourceMissesPart { source: String, part: String },
    /// Heat goes in where nothing takes it out (no film, no fixed face, no vent).
    NowhereToGo { part: String },
    BadPart { part: String, why: String },
    /// The solve did not reach its tolerance within its wall-clock budget: no answer rather
    /// than temperatures that depend on machine load.
    OutOfTime { budget: Duration },
}

impl std::fmt::Display for ThermalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThermalError::NoParts => write!(f, "no parts to heat"),
            ThermalError::SourceMissesPart { source, part } => write!(f, "heat source `{source}` lies outside `{part}`: move its region onto the part (or make it `Whole`)"),
            ThermalError::NowhereToGo { part } => write!(f, "heat put into `{part}` has nowhere to go: it touches no room air, fixed face or vent; give it a film coefficient (h_outside > 0) or a fixed face"),
            ThermalError::BadPart { part, why } => write!(f, "`{part}`: {why}"),
            ThermalError::OutOfTime { budget } => write!(f, "did not finish within its budget ({} ms); a solve that cannot finish gives no temperatures rather than different ones, so build again when the machine is less busy", budget.as_millis()),
        }
    }
}

const EMPTY: u16 = u16::MAX;

/// How warm everything gets over time ([`over_time`]).
#[derive(Clone, Debug)]
pub struct Warming {
    /// Where it ends up with the heat on: its `field` lists the cells `frames` are of.
    pub steady: ThermalResult,
    /// The moments worked out, s, the first 0.
    pub times: Vec<f64>,
    /// At each, every cell's temperature.
    pub frames: Vec<Vec<f32>>,
    /// At each, the hottest cell of each part.
    pub hottest: Vec<Vec<usize>>,
    /// It has as good as stopped changing by the last.
    pub settled: bool,
}

impl Warming {
    /// The frames before and after a moment, and how far between them it is.
    pub fn between(&self, t: f64) -> (usize, usize, f64) {
        let b = self.times.partition_point(|&x| x < t).min(self.times.len() - 1);
        let a = b.saturating_sub(1);
        let d = self.times[b] - self.times[a];
        (a, b, if d > 0.0 { ((t - self.times[a]) / d).clamp(0.0, 1.0) } else { 1.0 })
    }
    /// Every cell's temperature at a moment.
    pub fn at(&self, t: f64) -> Vec<f32> {
        let (a, b, f) = self.between(t);
        self.frames[a].iter().zip(&self.frames[b]).map(|(x, y)| x + f as f32 * (y - x)).collect()
    }
    /// The hottest a part is at the `k`th moment.
    pub fn max(&self, part: usize, k: usize) -> f64 {
        self.hottest[k].get(part).and_then(|&u| self.frames[k].get(u)).map_or(self.steady.ambient_c, |&t| t.into())
    }
    /// The hottest a part is at a moment.
    pub fn max_at(&self, part: usize, t: f64) -> f64 {
        let (a, b, f) = self.between(t);
        (1.0 - f) * self.max(part, a) + f * self.max(part, b)
    }
    /// When a part's hottest place first gets to a temperature, going up or (`falls`) down.
    pub fn when(&self, part: usize, temp: f64, falls: bool) -> Option<f64> {
        let past = |x: f64| if falls { x <= temp } else { x >= temp };
        let k = (0..self.times.len()).find(|&k| past(self.max(part, k)))?;
        if k == 0 {
            return Some(0.0);
        }
        let (a, b) = (self.max(part, k - 1), self.max(part, k));
        Some(self.times[k - 1] + (temp - a) / (b - a) * (self.times[k] - self.times[k - 1]))
    }
}

/// What [`over_time`] follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Course {
    /// All of it at room temperature, and the heat goes on.
    Warms,
    /// As warm as it gets, and the heat goes off.
    Cools,
}

/// Solve steady conduction for the setup.
pub fn solve(setup: &ThermalSetup, opts: &ThermalOptions) -> Result<ThermalResult, ThermalError> {
    run(setup, opts, None).map(|r| r.0)
}

/// How temperatures change from when the heat goes on, or off, until they as good as stop. Steps
/// grow with time; each is two implicit ones (Alexander's SDIRK of order two: no step is too long
/// for it, and none rings).
pub fn over_time(setup: &ThermalSetup, opts: &ThermalOptions, course: Course) -> Result<Warming, ThermalError> {
    run(setup, opts, Some(course)).map(|r| r.1.expect("asked for"))
}

fn run(setup: &ThermalSetup, opts: &ThermalOptions, course: Option<Course>) -> Result<(ThermalResult, Option<Warming>), ThermalError> {
    let t0 = Instant::now();
    if setup.parts.is_empty() {
        return Err(ThermalError::NoParts);
    }
    let mut notes = Vec::new();
    // Grid size: a quarter of the thinnest part's thickness (2V/A is a slab's thickness),
    // grown until the grid fits the cell budget.
    let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    let mut thick = Vec::new();
    for p in &setup.parts {
        let Some((a, b)) = p.mesh.bounds() else { return Err(ThermalError::BadPart { part: p.name.clone(), why: "has no triangles".into() }) };
        let (vol, area) = (p.mesh.volume(), p.mesh.area());
        if vol <= 0.0 || !(p.k > 0.0) {
            return Err(ThermalError::BadPart { part: p.name.clone(), why: if vol <= 0.0 { "mesh encloses no volume (open or inside out)".into() } else { "conductivity must be above 0".into() } });
        }
        thick.push(2.0 * vol / area);
        lo = lo.min(a);
        hi = hi.max(b);
    }
    let ext = hi - lo;
    let grid_cells = |c: f64| ((ext.x / c).ceil() + 2.0) * ((ext.y / c).ceil() + 2.0) * ((ext.z / c).ceil() + 2.0);
    let thinnest = thick.iter().cloned().fold(f64::INFINITY, f64::min);
    let cell = match opts.cell {
        Some(c) => c,
        None => {
            let mut c = (thinnest / 4.0).max(0.1);
            while grid_cells(c) > opts.max_cells as f64 {
                c *= 1.06;
            }
            c
        }
    };
    let thin: Vec<String> = setup.parts.iter().zip(&thick).filter(|(_, t)| **t < 2.0 * cell).map(|(p, t)| format!("`{}` (~{:.1} mm)", p.name, t)).collect();
    if !thin.is_empty() {
        notes.push(format!("{} get under 2 cells across at {:.2} mm cells: temperatures through their thickness are averaged (peaks may read low); raise max_cells for detail", thin.join(", "), cell));
    }
    let lo = lo - v3(cell, cell, cell);
    let n = [(ext.x / cell).ceil() as usize + 2, (ext.y / cell).ceil() as usize + 2, (ext.z / cell).ceil() as usize + 2];
    let [nx, ny, nz] = n;
    let idx = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
    let centre = |i: usize, j: usize, k: usize| lo + v3((i as f64 + 0.5) * cell, (j as f64 + 0.5) * cell, (k as f64 + 0.5) * cell);

    // Which part owns each cell (the first part listed wins where parts overlap). Cells whose
    // centre is inside are solid. A wall thinner than a cell that no centre falls in still
    // gets the cell its middle is in, found by lines along all three axes, so thin enclosure
    // walls stay sealed; such a cell conducts by the share of it the wall fills (`fill`).
    let mut owner = vec![EMPTY; nx * ny * nz];
    let mut fill = vec![1.0f64; nx * ny * nz];
    let mut thickened = vec![false; setup.parts.len()];
    // How far each cell of a part with infill is from its surface, along each axis.
    let mut deep = vec![[f32::INFINITY; 3]; if setup.parts.iter().any(|p| p.core.is_some()) { owner.len() } else { 0 }];
    for (pi, p) in setup.parts.iter().enumerate() {
        // Axis 2 (z) with columns over (x, y), then axis 0 (x) over (y, z), then axis 1 (y)
        // over (z, x): cyclic turns of the mesh, so it stays outward-facing.
        for axis in [2usize, 0, 1] {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            let comp = |v: Vec3, i: usize| [v.x, v.y, v.z][i];
            let turned = SolidMesh::new(p.mesh.positions.iter().map(|&q| v3(comp(q, a), comp(q, b), comp(q, axis))).collect(), p.mesh.triangles.clone());
            let (na, nb, nh) = (n[a], n[b], n[axis]);
            let cols = turned.column_crossings(comp(lo, a) + 0.5 * cell, comp(lo, b) + 0.5 * cell, cell, na, nb);
            let lo_h = comp(lo, axis);
            for jb in 0..nb {
                for ia in 0..na {
                    for (za, zb) in solid_intervals(&cols[jb * na + ia]) {
                        let at = |h: usize| {
                            let mut g = [0usize; 3];
                            g[a] = ia;
                            g[b] = jb;
                            g[axis] = h;
                            idx(g[0], g[1], g[2])
                        };
                        let k0 = ((za - lo_h) / cell - 0.5).ceil().max(0.0);
                        let k1 = ((zb - lo_h) / cell - 0.5).floor();
                        if k1 >= k0 {
                            if axis == 2 {
                                for k in k0 as usize..=(k1 as usize).min(nh - 1) {
                                    let c = at(k);
                                    if owner[c] == EMPTY {
                                        owner[c] = pi as u16;
                                        fill[c] = 1.0;
                                    }
                                }
                            }
                            if p.core.is_some() {
                                for k in k0 as usize..=(k1 as usize).min(nh - 1) {
                                    let c = at(k);
                                    if owner[c] == pi as u16 {
                                        let h = lo_h + (k as f64 + 0.5) * cell;
                                        deep[c][axis] = (h - za).min(zb - h) as f32;
                                    }
                                }
                            }
                            continue;
                        }
                        // No centre inside: the interval is thinner than a cell here.
                        let k = (((za + zb) / 2.0 - lo_h) / cell).floor();
                        if k < 0.0 || k as usize >= nh || zb - za <= 1e-9 {
                            continue;
                        }
                        let c = at(k as usize);
                        if owner[c] == EMPTY {
                            owner[c] = pi as u16;
                            fill[c] = ((zb - za) / cell).clamp(0.05, 1.0);
                            thickened[pi] = true;
                        } else if owner[c] == pi as u16 && fill[c] < 1.0 {
                            fill[c] = fill[c].max(((zb - za) / cell).clamp(0.05, 1.0));
                        }
                    }
                }
            }
        }
    }
    // How much of a cell's room is plastic, to warm.
    let mut full = if course.is_some() { fill.clone() } else { Vec::new() };
    // Infill conducts less than the walls round it: a cell by the share of it each is.
    for (c, d) in deep.iter().enumerate() {
        let Some((core, k)) = setup.parts.get(owner[c] as usize).and_then(|p| Some((p.core?, p.k))) else { continue };
        if d.iter().any(|d| d.is_infinite()) {
            continue;
        }
        // The nearest face, taken as flat: it lies `1 / |n|` away, looking along `n`.
        let n = d.map(|d| 1.0 / f64::from(d).max(1e-6));
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let wall = core.wall(n.map(|x| x / l));
        let solid = ((wall - 1.0 / l) / cell + 0.5).clamp(0.0, 1.0);
        fill[c] *= solid + (1.0 - solid) * infill_conductivity(core.fill, k) / k;
        if let Some(f) = full.get_mut(c) {
            *f *= solid + (1.0 - solid) * core.fill;
        }
    }
    let thick_names: Vec<String> = setup.parts.iter().zip(&thickened).filter(|(_, t)| **t).map(|(p, _)| format!("`{}`", p.name)).collect();
    if !thick_names.is_empty() {
        notes.push(format!(
            "{} have walls thinner than a {:.2} mm cell: kept as one cell (so enclosures stay sealed) conducting by the share they fill",
            thick_names.join(", "),
            cell
        ));
    }
    for (pi, p) in setup.parts.iter().enumerate() {
        if !owner.iter().any(|&o| o == pi as u16) {
            notes.push(format!("`{}` is thinner than a {:.2} mm cell everywhere (or hidden inside an earlier part) and was left out", p.name, cell));
        }
    }

    // Air: flood from the grid's boundary is the room; what it cannot reach is sealed
    // inside an enclosure, one air node per pocket.
    let regions = Regions::new(n, |c| owner[c] == EMPTY);
    let air = regions.cells(owner.len());
    // Per pocket: its cells, and twice the sum of their places along each axis.
    let mut pockets = vec![(0u64, [0u64; 3]); regions.count];
    for (&(from, to), &of) in regions.runs.iter().zip(&regions.of) {
        if of != Regions::ROOM {
            let (count, sum) = &mut pockets[of as usize];
            let (long, c) = ((to - from) as u64, from as usize);
            *count += long;
            let i = (c % nx) as u64;
            sum[0] += long * (2 * i + long - 1);
            sum[1] += 2 * long * ((c / nx) % ny) as u64;
            sum[2] += 2 * long * (c / (nx * ny)) as u64;
        }
    }
    let mut cavities: Vec<CavityAir> = pockets
        .iter()
        .map(|&(count, sum)| {
            let [x, y, z] = sum.map(|s| (s as f64 / (2 * count) as f64 + 0.5) * cell);
            CavityAir { temp_c: setup.ambient_c, volume: count as f64 * cell.powi(3), at: lo + v3(x, y, z) }
        })
        .collect();

    // Unknowns: solid cells, then one per air pocket.
    let mut unknown = vec![u32::MAX; nx * ny * nz];
    let mut cells_of: Vec<usize> = Vec::new();
    for c in 0..owner.len() {
        if owner[c] != EMPTY {
            unknown[c] = cells_of.len() as u32;
            cells_of.push(c);
        }
    }
    let n_solid = cells_of.len();
    let n_unk = n_solid + cavities.len();
    let at_of = |u: usize| {
        let c = cells_of[u];
        centre(c % nx, (c / nx) % ny, c / (nx * ny))
    };

    // Heat sources, spread over their cells.
    let mut q = vec![0.0; n_unk];
    let mut watts_in = 0.0;
    for s in &setup.sources {
        let hit: Vec<usize> = (0..n_solid).filter(|&u| owner[cells_of[u]] as usize == s.part && s.region.contains(at_of(u))).collect();
        if hit.is_empty() {
            let part = setup.parts.get(s.part).map_or("?".to_string(), |p| p.name.clone());
            return Err(ThermalError::SourceMissesPart { source: s.name.clone(), part });
        }
        for &u in &hit {
            q[u] += s.watts / hit.len() as f64;
        }
        watts_in += s.watts;
    }

    // Conductances. Lengths in metres from here.
    let dx = cell * 1e-3;
    let area = dx * dx;
    let k_of = |u: usize| setup.parts[owner[cells_of[u]] as usize].k * fill[cells_of[u]];
    // Outside faces: (unknown, face centre, half-cell resistance per area, emissivity).
    struct Face {
        u: u32,
        r_half: f64,
        kind: FaceKind,
        eps: f64,
    }
    enum FaceKind {
        Room,
        Fixed(f64),
        Film(f64, f64),
        Cavity(u32),
    }
    // Per cell, the cells beside it (itself where there is none) and what passes to each.
    let mut beside = vec![([0u32; 6], [0.0f64; 6]); n_solid];
    // (Solid cells never touch the grid's edge.)
    let ways = [-1, 1, -(nx as isize), nx as isize, -((nx * ny) as isize), (nx * ny) as isize];
    const SOME: usize = 4096;
    let faces: Vec<Face> = {
        let to: Vec<std::sync::Mutex<&mut [([u32; 6], [f64; 6])]>> = beside.chunks_mut(SOME).map(std::sync::Mutex::new).collect();
        let found = crate::pool::map(to.len(), |piece| {
            let mut faces: Vec<Face> = Vec::new();
            let mut to = to[piece].lock().unwrap_or_else(|e| e.into_inner());
            for (u, to) in (piece * SOME..).zip(to.iter_mut()) {
                *to = ([u as u32; 6], [0.0; 6]);
                let c = cells_of[u];
                let ku = k_of(u);
                for (dir, by) in ways.into_iter().enumerate() {
                    let d = c.wrapping_add_signed(by);
                    if owner[d] != EMPTY {
                        let v = unknown[d] as usize;
                        // (The same from both sides, to the last bit.)
                        let (p, q) = if v > u { (ku, k_of(v)) } else { (k_of(v), ku) };
                        (to.0[dir], to.1[dir]) = (v as u32, area / (dx / (2.0 * p) + dx / (2.0 * q)));
                        continue;
                    }
                    let off = || [v3(-0.5, 0.0, 0.0), v3(0.5, 0.0, 0.0), v3(0.0, -0.5, 0.0), v3(0.0, 0.5, 0.0), v3(0.0, 0.0, -0.5), v3(0.0, 0.0, 0.5)][dir] * cell;
                    let eps = setup.parts[owner[c] as usize].emissivity;
                    let r_half = dx / (2.0 * ku);
                    if air[d] != Regions::ROOM {
                        faces.push(Face { u: u as u32, r_half, kind: FaceKind::Cavity(air[d]), eps });
                        continue;
                    }
                    let mut kind = FaceKind::Room;
                    let fc = if setup.boundaries.is_empty() { Vec3::ZERO } else { at_of(u) + off() };
                    for b in &setup.boundaries {
                        match *b {
                            Boundary::Fixed { region, temp_c } if region.contains(fc) => kind = FaceKind::Fixed(temp_c),
                            Boundary::Insulated { region } if region.contains(fc) => kind = FaceKind::Film(0.0, setup.ambient_c),
                            Boundary::Film { region, h, air_c } if region.contains(fc) => kind = FaceKind::Film(h, air_c),
                            _ => {}
                        }
                    }
                    if matches!(kind, FaceKind::Film(h, _) if h == 0.0) {
                        continue;
                    }
                    faces.push(Face { u: u as u32, r_half, kind, eps });
                }
            }
            faces
        });
        found.into_iter().flatten().collect()
    };

    // Every connected group of unknowns needs a way out for its heat.
    {
        // The first of a group stands for it.
        let mut up: Vec<u32> = (0..n_unk as u32).collect();
        fn root(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        let cavity = |f: &Face| if let FaceKind::Cavity(m) = f.kind { Some((f.u, n_solid as u32 + m)) } else { None };
        let cells = beside.iter().enumerate().flat_map(|(u, b)| b.0.iter().map(move |&v| (u as u32, v)).filter(|e| e.1 > e.0));
        for (a, b) in cells.chain(faces.iter().filter_map(cavity)) {
            let (p, q) = (root(&mut up, a), root(&mut up, b));
            up[p.max(q) as usize] = p.min(q);
        }
        let mut sink = vec![false; n_unk];
        for f in &faces {
            match f.kind {
                FaceKind::Cavity(_) => {}
                FaceKind::Room => sink[root(&mut up, f.u) as usize] |= setup.h_outside > 0.0 || f.eps > 0.0,
                _ => sink[root(&mut up, f.u) as usize] = true,
            }
        }
        if setup.vent_w_per_k > 0.0 {
            for m in 0..cavities.len() {
                sink[root(&mut up, (n_solid + m) as u32) as usize] = true;
            }
        }
        let shut = (0..n_unk).filter(|&u| q[u] != 0.0).map(|u| root(&mut up, u as u32) as usize).filter(|&g| !sink[g]).min();
        if let Some(g) = shut {
            let g = if g < n_solid { g } else { 0 };
            return Err(ThermalError::NowhereToGo { part: setup.parts[owner[cells_of[g]] as usize].name.clone() });
        }
    }

    // Radiation is linearised about the current surface temperature and re-solved until
    // the surface temperatures settle (three passes are plenty for printed parts).
    let ta_k = setup.ambient_c + 273.15;
    let any_rad = faces.iter().any(|f| f.eps > 0.0 && matches!(f.kind, FaceKind::Room));
    let mut t = vec![setup.ambient_c; n_unk];
    let mut iterations = 0;
    let mut residual = 0.0;
    let mut converged = true;
    let passes = if any_rad { 4 } else { 1 };
    let mut sinks_out: Vec<(u32, f64, f64, bool)> = Vec::new(); // (unknown, conductance, sink temp, fixed)
    // What passes between two unknowns is the same at every pass; only the ways out change.
    let inside = |f: &Face| match f.kind {
        FaceKind::Cavity(m) if setup.h_inside > 0.0 => Some((f.u, m, area / (f.r_half + 1.0 / setup.h_inside))),
        _ => None,
    };
    let mut a = Cells::new(&unknown_coords(&cells_of, nx, ny), cavities.len(), &beside, &faces.iter().filter_map(inside).collect::<Vec<_>>());
    let between = a.between();
    let pockets = cavities.len();
    // The ways out for a surface as warm as `t`: (unknown, conductance, where to, fixed).
    let ways_out = |t: &[f64], sinks_out: &mut Vec<(u32, f64, f64, bool)>| {
        sinks_out.clear();
        for f in &faces {
            let u = f.u as usize;
            match f.kind {
                FaceKind::Room => {
                    let ts = t[u] + 273.15;
                    let hr = if f.eps > 0.0 { f.eps * SIGMA * (ts * ts + ta_k * ta_k) * (ts + ta_k) } else { 0.0 };
                    let h = setup.h_outside + hr;
                    if h > 0.0 {
                        sinks_out.push((f.u, area / (f.r_half + 1.0 / h), setup.ambient_c, false));
                    }
                }
                FaceKind::Fixed(tf) => sinks_out.push((f.u, area / f.r_half, tf, true)),
                FaceKind::Film(h, ta) => sinks_out.push((f.u, area / (f.r_half + 1.0 / h), ta, false)),
                FaceKind::Cavity(_) => {}
            }
        }
        if setup.vent_w_per_k > 0.0 {
            for m in 0..pockets {
                sinks_out.push(((n_solid + m) as u32, setup.vent_w_per_k, setup.ambient_c, false));
            }
        }
    };
    for pass in 0..passes {
        let mut diag = vec![0.0; n_unk];
        let mut rhs = q.clone();
        ways_out(&t, &mut sinks_out);
        for &(u, g, ts, _) in &sinks_out {
            diag[u as usize] += g;
            rhs[u as usize] += g * ts;
        }
        diag.iter_mut().zip(&between).for_each(|(d, b)| *d += b);
        // An isolated, unheated group (a part touching nothing, h = 0): tie it loosely to
        // the room so the system stays definite.
        for u in 0..n_unk {
            if diag[u] == 0.0 {
                diag[u] = 1e-12;
                rhs[u] = 1e-12 * setup.ambient_c;
            }
        }
        a.set(&diag);
        let r = a.solve(&rhs, &mut t, false, opts.tol, t0 + opts.budget);
        if r.timed_out {
            return Err(ThermalError::OutOfTime { budget: opts.budget });
        }
        iterations += r.iterations;
        (residual, converged) = (r.residual, r.converged);
        if !converged {
            notes.push(format!("the solve did not converge on pass {} of {} (residual {residual:.1e} after {} iterations)", pass + 1, passes, r.iterations));
            break;
        }
    }
    let flow = |fixed: bool| -> f64 { sinks_out.iter().filter(|s| s.3 == fixed).map(|&(u, g, ts, _)| g * (t[u as usize] - ts)).sum() };
    let (watts_out, watts_to_fixed) = (flow(false), flow(true));
    let scale = watts_in.abs().max(watts_out.abs()).max(watts_to_fixed.abs());
    if scale > 0.0 && (watts_out + watts_to_fixed - watts_in).abs() > 0.02 * scale {
        notes.push(format!("heat balance is off by {:.0}%: the solve did not settle", 100.0 * (watts_out + watts_to_fixed - watts_in).abs() / scale));
    }
    for (m, c) in cavities.iter_mut().enumerate() {
        c.temp_c = t[n_solid + m];
    }

    // Peaks per part.
    let mut parts: Vec<PartTemp> = setup.parts.iter().map(|p| PartTemp { name: p.name.clone(), max_c: f64::NEG_INFINITY, at: Vec3::ZERO, mean_c: 0.0, cells: 0 }).collect();
    let mut field = Vec::with_capacity(n_solid);
    for u in 0..n_solid {
        let o = owner[cells_of[u]] as usize;
        let p = at_of(u);
        let pt = &mut parts[o];
        if t[u] > pt.max_c {
            pt.max_c = t[u];
            pt.at = p;
        }
        pt.mean_c += t[u];
        pt.cells += 1;
        field.push((p, o as u16, t[u]));
    }
    for p in &mut parts {
        if p.cells > 0 {
            p.mean_c /= p.cells as f64;
        } else {
            p.max_c = setup.ambient_c;
            p.mean_c = setup.ambient_c;
        }
    }
    let hottest = (0..parts.len()).max_by(|&a, &b| parts[a].max_c.total_cmp(&parts[b].max_c)).unwrap_or(0);
    if !setup.sources.is_empty() && cavities.is_empty() && setup.vent_w_per_k > 0.0 {
        notes.push("vent_w_per_k is set but no sealed air pocket was found: the enclosure is open to the room (the vent is the opening)".into());
    }
    let warming = match course {
        None => None,
        Some(course) => {
            // Per unknown, J/K.
            let volume = dx.powi(3);
            const AIR: f64 = 1.19 * 1006.0;
            let holds: Vec<f64> = (0..n_solid).map(|u| volume * full[cells_of[u]] * setup.parts[owner[cells_of[u]] as usize].holds).chain(cavities.iter().map(|c| c.volume * 1e-9 * AIR)).collect();
            let hot = t.clone();
            let (mut now, q) = match course {
                Course::Warms => (vec![setup.ambient_c; n_unk], q),
                Course::Cools => (hot.clone(), vec![0.0; n_unk]),
            };
            let span = hot.iter().map(|t| (t - setup.ambient_c).abs()).fold(1e-6, f64::max);
            // About how long all of it takes, as one lump.
            let scale = holds.iter().sum::<f64>() / sinks_out.iter().map(|s| s.1).sum::<f64>().max(1e-12);
            let gamma = 1.0 - std::f64::consts::FRAC_1_SQRT_2;
            let peaks = |t: &[f64]| {
                let mut top: Vec<usize> = vec![usize::MAX; setup.parts.len()];
                for u in 0..n_solid {
                    let k = &mut top[owner[cells_of[u]] as usize];
                    if *k == usize::MAX || t[u] > t[*k] {
                        *k = u;
                    }
                }
                top
            };
            let frame = |t: &[f64]| t[..n_solid].iter().map(|&t| t as f32).collect::<Vec<f32>>();
            let (mut times, mut frames, mut tops) = (vec![0.0], vec![frame(&now)], vec![peaks(&now)]);
            let (mut time, mut step, mut settled) = (0.0f64, scale / 1024.0, false);
            let mut rate = vec![0.0; n_unk];
            let mut ways: Vec<(u32, f64, f64, bool)> = Vec::new();
            for k in 0..240 {
                // Twice as long every six, up to an eighth of the whole.
                if k > 0 && k % 6 == 0 && 2.0 * step <= (scale / 8.0).max(time / 12.0) {
                    step *= 2.0;
                }
                let before = now.clone();
                let mut base = now.clone();
                for stage in 0..2 {
                    // Radiation as of where this stage is headed.
                    let ahead = gamma * step * (1 - stage) as f64;
                    let guess: Vec<f64> = now.iter().zip(&rate).map(|(t, r)| t + ahead * r).collect();
                    ways_out(&guess, &mut ways);
                    let mut diag: Vec<f64> = holds.iter().zip(&between).map(|(c, b)| c / (gamma * step) + b).collect();
                    let mut rhs: Vec<f64> = holds.iter().zip(&base).zip(&q).map(|((c, t), q)| c / (gamma * step) * t + q).collect();
                    for &(u, g, to, held) in &ways {
                        // (With the heat off nothing is held warm, and the air round it is the room's.)
                        if course == Course::Cools && held {
                            continue;
                        }
                        diag[u as usize] += g;
                        rhs[u as usize] += g * if course == Course::Cools { setup.ambient_c } else { to };
                    }
                    a.set(&diag);
                    now = guess;
                    let r = a.solve(&rhs, &mut now, true, opts.tol.max(1e-7), t0 + opts.budget);
                    if r.timed_out || !r.converged {
                        return Err(ThermalError::OutOfTime { budget: opts.budget });
                    }
                    if stage == 0 {
                        base = before.iter().zip(&now).map(|(a, b)| a + (1.0 - gamma) / gamma * (b - a)).collect();
                    }
                }
                time += step;
                rate = now.iter().zip(&before).map(|(b, a)| (b - a) / step).collect();
                times.push(time);
                frames.push(frame(&now));
                tops.push(peaks(&now));
                // What is left to go is about how fast it still changes times how long it takes.
                if time > 2.0 * scale && rate.iter().map(|r| r.abs()).fold(0.0, f64::max) * scale.max(time / 6.0) < 0.004 * span {
                    settled = true;
                    break;
                }
            }
            Some((times, frames, tops, settled))
        }
    };
    let steady = ThermalResult {
        max_c: parts[hottest].max_c,
        at: parts[hottest].at,
        hottest,
        parts,
        cavities,
        watts_in,
        watts_out,
        watts_to_fixed,
        cell,
        cells: n_unk,
        iterations,
        residual,
        converged,
        elapsed: t0.elapsed(),
        notes,
        ambient_c: setup.ambient_c,
        field,
    };
    let warming = warming.map(|(times, frames, hottest, settled)| Warming { steady: steady.clone(), times, frames, hottest, settled });
    Ok((steady, warming))
}

fn unknown_coords(cells_of: &[usize], nx: usize, ny: usize) -> Vec<[u32; 3]> {
    cells_of.iter().map(|&c| [(c % nx) as u32, ((c / nx) % ny) as u32, (c / (nx * ny)) as u32]).collect()
}
