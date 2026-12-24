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
    /// Still air of this temperature: what it takes goes by how the surface lies in it and what is
    /// across from it ([`crate::still`]).
    Still { region: Region, air_c: f64 },
}

#[derive(Clone, Debug)]
pub struct ThermalSetup {
    pub parts: Vec<ThermalPart>,
    pub sources: Vec<HeatSource>,
    /// Room (and radiation surroundings) temperature, °C.
    pub ambient_c: f64,
    /// Film coefficient from outside faces to the room, W/(m²·K). Still air ≈ 5–10, a fan ≈ 25–100.
    pub h_outside: f64,
    /// The room's air is still and goes by how each surface lies in it, instead of `h_outside`.
    pub still: bool,
    /// What stands in heat's way where two parts lie on each other, m² K/W: 0 for one piece.
    pub contact: f64,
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
        ThermalSetup { parts, sources: Vec::new(), ambient_c, h_outside: 8.0, still: false, contact: 0.0, h_inside: 4.0, vent_w_per_k: 0.0, boundaries: Vec::new() }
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
    /// What surfaces in still air lose to it and by radiating, W/(m² K) over all of them.
    pub still: Option<StillAir>,
    /// What passes from part to part through the air by radiation, W.
    pub glow: f64,
    /// Temperature at every solid cell (centre, owner part, °C), for pictures and probes.
    pub field: Vec<(Vec3, u16, f64)>,
}

/// How much still air took.
#[derive(Clone, Copy, Debug)]
pub struct StillAir {
    /// W/(m² K), with what is radiated, over all surfaces that lie in it.
    pub all: f64,
    /// The same of those with another wall near across from them, how far off that is in the
    /// middle of them (mm), and how much of all the surface they are.
    pub gaps: Option<(f64, f64, f64)>,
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
    let mut edges: Vec<(u32, u32, f64)> = Vec::new();
    // Outside faces: (unknown, face centre, half-cell resistance per area, emissivity).
    struct Face {
        u: u32,
        /// Its air cell, and where it looks.
        at: (usize, usize),
        r_half: f64,
        kind: FaceKind,
        eps: f64,
    }
    enum FaceKind {
        Room,
        Fixed(f64),
        Film(f64, f64),
        /// In still air of this temperature.
        Still(f64, crate::still::Spot, f64),
        Cavity(u32),
    }
    let mut faces: Vec<Face> = Vec::new();
    let whose = |c: usize| (owner[c] != EMPTY).then_some(owner[c]);
    let air_cells = crate::still::Cells { n, cell, whose: &whose };
    // (Solid cells never touch the grid's edge.)
    let beside = [-1, 1, -(nx as isize), nx as isize, -((nx * ny) as isize), (nx * ny) as isize];
    for u in 0..n_solid {
        let c = cells_of[u];
        let ku = k_of(u);
        for (dir, by) in beside.into_iter().enumerate() {
            let d = c.wrapping_add_signed(by);
            if owner[d] != EMPTY {
                let v = unknown[d] as usize;
                if v > u {
                    let joint = if owner[d] == owner[c] { 0.0 } else { setup.contact };
                    let g = area / (dx / (2.0 * ku) + joint + dx / (2.0 * k_of(v)));
                    edges.push((u as u32, v as u32, g));
                }
                continue;
            }
            let off = || [v3(-0.5, 0.0, 0.0), v3(0.5, 0.0, 0.0), v3(0.0, -0.5, 0.0), v3(0.0, 0.5, 0.0), v3(0.0, 0.0, -0.5), v3(0.0, 0.0, 0.5)][dir] * cell;
            let eps = setup.parts[owner[c] as usize].emissivity;
            let r_half = dx / (2.0 * ku);
            if air[d] != Regions::ROOM {
                faces.push(Face { u: u as u32, at: (d, dir), r_half, kind: FaceKind::Cavity(air[d]), eps });
                continue;
            }
            let still = |air_c: f64| {
                let (spot, open) = air_cells.look(d, dir);
                FaceKind::Still(air_c, spot, open)
            };
            let mut kind = FaceKind::Room;
            let mut rests = setup.still.then_some(setup.ambient_c);
            let fc = if setup.boundaries.is_empty() { Vec3::ZERO } else { at_of(u) + off() };
            for b in &setup.boundaries {
                match *b {
                    Boundary::Fixed { region, temp_c } if region.contains(fc) => (kind, rests) = (FaceKind::Fixed(temp_c), None),
                    Boundary::Insulated { region } if region.contains(fc) => (kind, rests) = (FaceKind::Film(0.0, setup.ambient_c), None),
                    Boundary::Film { region, h, air_c } if region.contains(fc) => (kind, rests) = (FaceKind::Film(h, air_c), None),
                    Boundary::Still { region, air_c } if region.contains(fc) => rests = Some(air_c),
                    _ => {}
                }
            }
            if let Some(air_c) = rests {
                kind = still(air_c);
            }
            if matches!(kind, FaceKind::Film(h, _) if h == 0.0) {
                continue;
            }
            faces.push(Face { u: u as u32, at: (d, dir), r_half, kind, eps });
        }
    }

    // What parts radiate at each other, by pairs of faces, and how warm each surface is for that.
    let glow = (setup.still && setup.parts.len() > 1 && faces.iter().any(|f| f.eps > 0.0)).then(|| {
        let mut side = vec![u32::MAX; 6 * n_solid];
        for (i, f) in faces.iter().enumerate() {
            if !matches!(f.kind, FaceKind::Cavity(_)) {
                side[6 * f.u as usize + f.at.1] = i as u32;
            }
        }
        let looks: Vec<(usize, usize)> = faces.iter().map(|f| f.at).collect();
        // (The same parts in another room, or with other heat in them, see the same of each other.)
        static SEEN: std::sync::Mutex<Vec<([u64; 2], std::sync::Arc<crate::glow::Glow>)>> = std::sync::Mutex::new(Vec::new());
        let mut key = [0xcbf2_9ce4_8422_2325u64, 0x9e37_79b9_7f4a_7c15];
        let mut add = |x: u64| {
            key[0] = (key[0] ^ x).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(29);
            key[1] = (key[1].rotate_left(23) ^ x).wrapping_mul(0xff51_afd7_ed55_8ccd);
        };
        n.iter().for_each(|&k| add(k as u64));
        cells_of.iter().for_each(|&c| add((c as u64) << 16 | u64::from(owner[c as usize])));
        looks.iter().for_each(|&(d, dir)| add((d as u64) << 3 | dir as u64));
        side.iter().enumerate().filter(|(_, f)| **f != u32::MAX).for_each(|(i, _)| add(i as u64));
        let seen = || SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let known = seen().iter().find(|(k, _)| *k == key).map(|(_, g)| g.clone());
        known.unwrap_or_else(|| {
            let g = std::sync::Arc::new(crate::glow::Glow::between(&air_cells, &looks, &|cell, dir| Some(side[6 * unknown[cell] as usize + dir]).filter(|&f| f != u32::MAX)));
            let mut all = seen();
            if all.len() >= 4 {
                all.remove(0);
            }
            all.push((key, g.clone()));
            g
        })
    });
    let glow = glow.filter(|g| !g.pairs.is_empty());
    // (Between two greys that see little but each other.)
    let greys = |a: &Face, b: &Face| if a.eps > 0.0 && b.eps > 0.0 { 1.0 / (1.0 / a.eps + 1.0 / b.eps - 1.0) } else { 0.0 };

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
        for (a, b) in edges.iter().map(|e| (e.0, e.1)).chain(faces.iter().filter_map(cavity)) {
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
    let any_rad = faces.iter().any(|f| f.eps > 0.0 && matches!(f.kind, FaceKind::Room)) || faces.iter().any(|f| matches!(f.kind, FaceKind::Still(..)));
    let mut t = vec![setup.ambient_c; n_unk];
    let mut iterations = 0;
    let mut residual = 0.0;
    let mut converged = true;
    let passes = if glow.is_some() { 24 } else if any_rad { 4 } else { 1 };
    let mut sinks_out: Vec<(u32, f64, f64, bool)> = Vec::new(); // (unknown, conductance, sink temp, fixed)
    // What passes between two unknowns is the same at every pass; only the ways out change.
    if setup.h_inside > 0.0 {
        for f in &faces {
            if let FaceKind::Cavity(m) = f.kind {
                edges.push((f.u, n_solid as u32 + m, area / (f.r_half + 1.0 / setup.h_inside)));
            }
        }
    }
    let mut between = vec![0.0; n_unk];
    for &(a, b, g) in &edges {
        between[a as usize] += g;
        between[b as usize] += g;
    }
    let mut a = Csr::from_edges(n_unk, &between, &edges);
    // Preconditioned by the first pass's matrix all along: the others are close to it.
    let mut mg: Option<Multigrid> = None;
    let pockets = cavities.len();
    let mut skin: Vec<f64> = if glow.is_some() { faces.iter().map(|f| if let FaceKind::Fixed(tf) = f.kind { tf } else { setup.ambient_c }).collect() } else { Vec::new() };
    // The ways out for a surface as warm as `t`: (unknown, conductance, where to, fixed). `off`:
    // the heat is off, nothing is held warm and the air round it is the room's.
    let ways_out = |t: &[f64], skin: &mut Vec<f64>, off: bool, sinks_out: &mut Vec<(u32, f64, f64, bool)>| {
        sinks_out.clear();
        if let Some(g) = &glow {
            // Each surface loses to the air, to what it sees of the room, and to the others it sees.
            let mut to = vec![(0.0, 0.0); faces.len()];
            for &(a, b, share) in &g.pairs {
                let (fa, fb) = (&faces[a as usize], &faces[b as usize]);
                let (ta, tb) = (skin[a as usize] + 273.15, skin[b as usize] + 273.15);
                let h = share * greys(fa, fb) * SIGMA * (ta * ta + tb * tb) * (ta + tb);
                to[a as usize].0 += h;
                to[a as usize].1 += h * skin[b as usize];
                to[b as usize].0 += h;
                to[b as usize].1 += h * skin[a as usize];
            }
            for (i, f) in faces.iter().enumerate() {
                let u = f.u as usize;
                let (mut h, mut ht) = to[i];
                let sees = |open: f64| (open - g.others[i]).max(0.0);
                let ts = skin[i] + 273.15;
                let room = |share: f64, air: f64| share * f.eps * SIGMA * (ts * ts + (air + 273.15).powi(2)) * (ts + air + 273.15);
                match f.kind {
                    FaceKind::Cavity(_) => continue,
                    FaceKind::Fixed(tf) => {
                        skin[i] = if off { t[u] } else { tf };
                        sinks_out.push((f.u, area / f.r_half, tf, true));
                        continue;
                    }
                    FaceKind::Room => (h, ht) = (h + setup.h_outside, ht + setup.h_outside * setup.ambient_c),
                    FaceKind::Still(air, spot, open) => {
                        let air = if off { setup.ambient_c } else { air };
                        let out = spot.film(skin[i] - air) + room(sees(open), air);
                        (h, ht) = (h + out, ht + out * air);
                    }
                    FaceKind::Film(film, air) => {
                        let air = if off { setup.ambient_c } else { air };
                        (h, ht) = (h + film, ht + film * air);
                    }
                }
                if h > 0.0 {
                    sinks_out.push((f.u, area / (f.r_half + 1.0 / h), ht / h, false));
                    skin[i] = (t[u] / f.r_half + ht) / (1.0 / f.r_half + h);
                }
            }
        }
        for f in if glow.is_some() { &[][..] } else { &faces[..] } {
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
                FaceKind::Still(air, spot, open) => {
                    let (ts, ta) = (t[u] + 273.15, air + 273.15);
                    let h = spot.film(t[u] - air) + open * f.eps * SIGMA * (ts * ts + ta * ta) * (ts + ta);
                    sinks_out.push((f.u, area / (f.r_half + 1.0 / h), air, false));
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
    // With surfaces that warm each other, each pass goes on from where the last two lead (Anderson,
    // one step back): what they came to, and how far each went.
    let mut back: Option<(Vec<f64>, Vec<f64>)> = None;
    let mut far = f64::INFINITY;
    for pass in 0..passes {
        let mut diag = vec![0.0; n_unk];
        let mut rhs = q.clone();
        // (Surfaces settle a little first: how warm they are goes by each other.)
        for _ in 0..if glow.is_some() { 3 } else { 1 } {
            ways_out(&t, &mut skin, false, &mut sinks_out);
        }
        let was = if glow.is_some() { t.clone() } else { Vec::new() };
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
        a.diag = diag;
        let left = opts.budget.saturating_sub(t0.elapsed());
        let mg = mg.get_or_insert_with(|| Multigrid::build(&a, &unknown_coords(&cells_of, nx, ny), n_solid));
        let (it, res, ok, timed_out) = pcg(&a, mg, &rhs, &mut t, if glow.is_some() && far > 1.0 { opts.tol.max(1e-5) } else { opts.tol }, left);
        if timed_out {
            return Err(ThermalError::OutOfTime { budget: opts.budget });
        }
        iterations += it;
        residual = res;
        converged = ok;
        if glow.is_some() && ok {
            let went: Vec<f64> = t.iter().zip(&was).map(|(a, b)| a - b).collect();
            let loose = far > 1.0;
            far = went.iter().fold(0.0, |m: f64, d| m.max(d.abs()));
            if far < 0.03 && !loose {
                break;
            }
            if pass + 1 < passes {
                let came = t.clone();
                if let Some((came0, went0)) = &back {
                    let (mut num, mut den) = (0.0, 0.0);
                    for (f, f0) in went.iter().zip(went0) {
                        num += f * (f - f0);
                        den += (f - f0) * (f - f0);
                    }
                    let by = if den > 0.0 { (num / den).clamp(-1.0, 0.5) } else { 0.0 };
                    t.iter_mut().zip(came0).for_each(|(g, g0)| *g -= by * (*g - g0));
                }
                back = Some((came, went));
            }
        }
        if !ok {
            notes.push(format!("the solve did not converge on pass {} of {} (residual {res:.1e} after {it} iterations)", pass + 1, passes));
            break;
        }
    }
    let flow = |fixed: bool| -> f64 { sinks_out.iter().filter(|s| s.3 == fixed).map(|&(u, g, ts, _)| g * (t[u as usize] - ts)).sum() };
    // What goes from surface to surface: all of it, and what of it comes from held faces.
    let (mut passed, mut from_held) = (0.0, 0.0);
    for &(i, j, share) in glow.iter().flat_map(|g| &g.pairs) {
        let (fa, fb) = (&faces[i as usize], &faces[j as usize]);
        let (ta, tb) = (skin[i as usize] + 273.15, skin[j as usize] + 273.15);
        let w = area * share * greys(fa, fb) * SIGMA * (ta.powi(4) - tb.powi(4));
        passed += w.abs();
        match (matches!(fa.kind, FaceKind::Fixed(_)), matches!(fb.kind, FaceKind::Fixed(_))) {
            (true, false) => from_held += w,
            (false, true) => from_held -= w,
            _ => {}
        }
    }
    let (watts_out, watts_to_fixed) = (flow(false) + from_held, flow(true) - from_held);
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
            let mut made: Option<(f64, Multigrid)> = None;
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
                    ways_out(&guess, &mut skin, course == Course::Cools, &mut ways);
                    let mut diag: Vec<f64> = holds.iter().zip(&between).map(|(c, b)| c / (gamma * step) + b).collect();
                    let mut rhs: Vec<f64> = holds.iter().zip(&base).zip(&q).map(|((c, t), q)| c / (gamma * step) * t + q).collect();
                    for &(u, g, to, held) in &ways {
                        // (With the heat off nothing is held warm, and the air round it is the room's.)
                        if course == Course::Cools && held {
                            continue;
                        }
                        diag[u as usize] += g;
                        rhs[u as usize] += g * if course == Course::Cools && glow.is_none() { setup.ambient_c } else { to };
                    }
                    a.diag = diag;
                    if made.as_ref().is_none_or(|m| m.0 != step) {
                        made = Some((step, Multigrid::build(&a, &unknown_coords(&cells_of, nx, ny), n_solid)));
                    }
                    let mg = &made.as_ref().expect("just made").1;
                    now = guess;
                    let left = opts.budget.saturating_sub(t0.elapsed());
                    let (_, _, ok, timed_out) = pcg(&a, mg, &rhs, &mut now, opts.tol.max(1e-7), left);
                    if timed_out || !ok {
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
    let still = {
        // (By area: every face is as large.)
        let (mut all, mut near, mut wide) = ((0.0, 0usize), 0.0, Vec::new());
        for f in &faces {
            if let FaceKind::Still(air, spot, open) = f.kind {
                let (ts, ta) = (t[f.u as usize] + 273.15, air + 273.15);
                let h = spot.film(ts - ta) + open * f.eps * SIGMA * (ts * ts + ta * ta) * (ts + ta);
                all = (all.0 + h, all.1 + 1);
                if let crate::still::Spot::Gap { wide: w, .. } = spot {
                    near += h;
                    wide.push(w);
                }
            }
        }
        wide.sort_by(f64::total_cmp);
        (all.1 > 0).then(|| StillAir { all: all.0 / all.1 as f64, gaps: wide.get(wide.len() / 2).map(|w| (near / wide.len() as f64, *w, wide.len() as f64 / all.1 as f64)) })
    };
    let steady = ThermalResult {
        still,
        glow: passed,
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

// ---------------------------------------------------------------------------------------
// Sparse symmetric matrix, multigrid preconditioner, conjugate gradients.

/// Symmetric matrix in compressed rows; the diagonal is kept apart.
#[derive(Clone, Debug)]
pub(crate) struct Csr {
    pub diag: Vec<f64>,
    pub ptr: Vec<usize>,
    pub col: Vec<u32>,
    /// Off-diagonal entries (negative conductances).
    pub val: Vec<f64>,
}

impl Csr {
    /// From the diagonal and conductances `g` between pairs: entries `-g` off the diagonal.
    /// The diagonal must already include each pair's `g`.
    pub fn from_edges(n: usize, diag: &[f64], edges: &[(u32, u32, f64)]) -> Csr {
        let mut count = vec![0usize; n + 1];
        for &(a, b, _) in edges {
            count[a as usize + 1] += 1;
            count[b as usize + 1] += 1;
        }
        for i in 0..n {
            count[i + 1] += count[i];
        }
        let ptr = count.clone();
        let mut fill = count;
        let mut col = vec![0u32; ptr[n]];
        let mut val = vec![0.0; ptr[n]];
        for &(a, b, g) in edges {
            let (a, b) = (a as usize, b as usize);
            col[fill[a]] = b as u32;
            val[fill[a]] = -g;
            fill[a] += 1;
            col[fill[b]] = a as u32;
            val[fill[b]] = -g;
            fill[b] += 1;
        }
        Csr { diag: diag.to_vec(), ptr, col, val }
    }

    pub fn n(&self) -> usize {
        self.diag.len()
    }

    pub fn mul(&self, x: &[f64], y: &mut [f64]) {
        for i in 0..self.n() {
            let mut s = self.diag[i] * x[i];
            for e in self.ptr[i]..self.ptr[i + 1] {
                s += self.val[e] * x[self.col[e] as usize];
            }
            y[i] = s;
        }
    }

    /// Galerkin coarse matrix `Pᵀ A P` for piecewise-constant aggregation `agg`.
    fn coarsen(&self, agg: &[u32], nc: usize) -> Csr {
        // The unknowns of each aggregate, in order.
        let mut from = vec![0u32; nc + 1];
        agg.iter().for_each(|&g| from[g as usize + 1] += 1);
        for g in 0..nc {
            from[g + 1] += from[g];
        }
        let mut fill = from.clone();
        let mut of = vec![0u32; agg.len()];
        for (i, &g) in agg.iter().enumerate() {
            of[fill[g as usize] as usize] = i as u32;
            fill[g as usize] += 1;
        }
        let mut diag = vec![0.0; nc];
        let mut ptr = vec![0usize; nc + 1];
        let (mut col, mut val) = (Vec::with_capacity(6 * nc), Vec::with_capacity(6 * nc));
        // Where each column of the row being made is.
        let mut at = vec![usize::MAX; nc];
        for g in 0..nc {
            let start = col.len();
            for &i in &of[from[g] as usize..from[g + 1] as usize] {
                let i = i as usize;
                diag[g] += self.diag[i];
                for e in self.ptr[i]..self.ptr[i + 1] {
                    let h = agg[self.col[e] as usize] as usize;
                    if h == g {
                        diag[g] += self.val[e];
                    } else if at[h] != usize::MAX && at[h] >= start {
                        val[at[h]] += self.val[e];
                    } else {
                        at[h] = col.len();
                        col.push(h as u32);
                        val.push(self.val[e]);
                    }
                }
            }
            ptr[g + 1] = col.len();
        }
        Csr { diag, ptr, col, val }
    }
}

/// Aggregation multigrid: cells merged 2×2×2 per level by their grid coordinates (air
/// nodes stay their own aggregate), Galerkin coarse matrices, a Gauss-Seidel sweep forwards on
/// the way down and backwards on the way up, and a dense Cholesky solve at the bottom.
pub(crate) struct Multigrid {
    levels: Vec<Sweep>,
    aggs: Vec<Vec<u32>>,
    /// The coarsest matrix, and its Cholesky factor (row-major lower) unless it is too big for
    /// one (thousands of air pockets).
    last: Sweep,
    bottom: Option<Vec<f64>>,
}

/// A level's matrix for its sweeps: each row's entries before the diagonal, then those behind.
struct Sweep {
    ptr: Vec<[u32; 2]>,
    end: u32,
    to: Vec<(u32, f32)>,
    inverse: Vec<f32>,
}

impl Sweep {
    fn new(a: &Csr) -> Sweep {
        let mut out = Sweep { ptr: Vec::with_capacity(a.n()), end: 0, to: Vec::with_capacity(a.col.len()), inverse: a.diag.iter().map(|d| (1.0 / d) as f32).collect() };
        for i in 0..a.n() {
            let from = out.to.len() as u32;
            let row = || (a.ptr[i]..a.ptr[i + 1]).map(|e| (a.col[e], a.val[e] as f32));
            out.to.extend(row().filter(|e| (e.0 as usize) < i));
            out.ptr.push([from, out.to.len() as u32]);
            out.to.extend(row().filter(|e| e.0 as usize > i));
        }
        out.end = out.to.len() as u32;
        out
    }
    fn n(&self) -> usize {
        self.inverse.len()
    }
    /// Entries `from..to` times `x`.
    #[inline(always)]
    fn times(&self, from: u32, to: u32, x: &[f32]) -> f32 {
        self.to[from as usize..to as usize].iter().map(|&(c, v)| v * x[c as usize]).sum()
    }
    fn stop(&self, i: usize) -> u32 {
        self.ptr.get(i + 1).map_or(self.end, |p| p[0])
    }
    /// The sweep forwards from nothing, and what it leaves.
    fn down(&self, b: &[f32], x: &mut [f32], left: &mut [f32]) {
        for i in 0..self.n() {
            let [from, mid] = self.ptr[i];
            x[i] = (b[i] - self.times(from, mid, x)) * self.inverse[i];
        }
        for (i, left) in left.iter_mut().enumerate() {
            *left = -self.times(self.ptr[i][1], self.stop(i), x);
        }
    }
    fn up(&self, b: &[f32], x: &mut [f32]) {
        (0..self.n()).rev().for_each(|i| self.step(i, b, x));
    }
    #[inline(always)]
    fn step(&self, i: usize, b: &[f32], x: &mut [f32]) {
        x[i] = (b[i] - self.times(self.ptr[i][0], self.stop(i), x)) * self.inverse[i];
    }
}

impl Multigrid {
    pub fn build(a: &Csr, coords: &[[u32; 3]], n_solid: usize) -> Multigrid {
        const NONE: u32 = u32::MAX;
        let (mut levels, mut aggs) = (Vec::new(), Vec::new());
        let mut last = a.clone();
        let mut coords = coords[..n_solid].to_vec();
        while last.n() > 200 {
            // (The cells come first, then the air nodes.)
            let n = coords.iter().fold([0; 3], |n, c| std::array::from_fn(|k| c[k].max(n[k]))).map(|c| c as usize / 2 + 1);
            let mut at = vec![NONE; if coords.is_empty() { 0 } else { n[0] * n[1] * n[2] }];
            let mut next = Vec::new();
            let mut agg: Vec<u32> = coords
                .iter()
                .map(|c| {
                    let c = c.map(|c| c / 2);
                    let at = &mut at[(c[2] as usize * n[1] + c[1] as usize) * n[0] + c[0] as usize];
                    if *at == NONE {
                        *at = next.len() as u32;
                        next.push(c);
                    }
                    *at
                })
                .collect();
            agg.extend((0..last.n() - coords.len()).map(|k| (next.len() + k) as u32));
            let nc = next.len() + last.n() - coords.len();
            if nc as f64 > 0.8 * last.n() as f64 {
                break;
            }
            let coarse = last.coarsen(&agg, nc);
            levels.push(Sweep::new(&last));
            aggs.push(agg);
            (last, coords) = (coarse, next);
        }
        Multigrid { levels, aggs, bottom: (last.n() <= 1500).then(|| cholesky(&last)), last: Sweep::new(&last) }
    }

    fn vcycle(&self, l: usize, room: &mut [[Vec<f32>; 3]]) {
        let Some(a) = self.levels.get(l) else {
            let [b, x, _] = &mut room[0];
            let Some(bottom) = &self.bottom else {
                x.fill(0.0);
                for _ in 0..30 {
                    (0..b.len()).for_each(|i| self.last.step(i, b, x));
                    self.last.up(b, x);
                }
                return;
            };
            let b: Vec<f64> = b.iter().map(|&v| v as f64).collect();
            let mut y = vec![0.0; b.len()];
            chol_solve(bottom, b.len(), &b, &mut y);
            x.iter_mut().zip(&y).for_each(|(x, y)| *x = *y as f32);
            return;
        };
        let ([[b, x, left]], next) = room.split_at_mut(1) else { return };
        a.down(b, x, left);
        next[0][0].fill(0.0);
        for (&g, r) in self.aggs[l].iter().zip(&*left) {
            next[0][0][g as usize] += r;
        }
        self.vcycle(l + 1, next);
        for (&g, x) in self.aggs[l].iter().zip(&mut *x) {
            *x += next[0][1][g as usize];
        }
        // Backwards what the way down did forwards: that keeps the whole cycle symmetric, as
        // conjugate gradients needs.
        a.up(b, x);
    }

    fn room(&self) -> Vec<[Vec<f32>; 3]> {
        self.levels.iter().map(|l| l.n()).chain([self.last.n()]).map(|n| std::array::from_fn(|_| vec![0.0; n])).collect()
    }

    /// `z`: a cycle on `r`, which is about `size` long.
    fn apply(&self, r: &[f64], size: f64, z: &mut [f64], room: &mut [[Vec<f32>; 3]]) {
        room[0][0].iter_mut().zip(r).for_each(|(b, r)| *b = (r / size) as f32);
        self.vcycle(0, room);
        z.iter_mut().zip(&room[0][1]).for_each(|(z, x)| *z = *x as f64 * size);
    }
}

fn cholesky(a: &Csr) -> Vec<f64> {
    let n = a.n();
    let mut m = vec![0.0; n * n];
    for i in 0..n {
        m[i * n + i] = a.diag[i];
        for e in a.ptr[i]..a.ptr[i + 1] {
            m[i * n + a.col[e] as usize] = a.val[e];
        }
    }
    for j in 0..n {
        let mut d = m[j * n + j];
        for k in 0..j {
            d -= m[j * n + k] * m[j * n + k];
        }
        let d = d.max(1e-300).sqrt();
        m[j * n + j] = d;
        for i in j + 1..n {
            let mut s = m[i * n + j];
            for k in 0..j {
                s -= m[i * n + k] * m[j * n + k];
            }
            m[i * n + j] = s / d;
        }
    }
    m
}

fn chol_solve(l: &[f64], n: usize, b: &[f64], x: &mut [f64]) {
    let mut y = b.to_vec();
    for i in 0..n {
        let mut s = y[i];
        for k in 0..i {
            s -= l[i * n + k] * y[k];
        }
        y[i] = s / l[i * n + i];
    }
    for i in (0..n).rev() {
        let mut s = y[i];
        for k in i + 1..n {
            s -= l[k * n + i] * y[k];
        }
        y[i] = s / l[i * n + i];
    }
    x.copy_from_slice(&y);
}

/// Preconditioned conjugate gradients from the guess in `x`. Returns (iterations, relative
/// residual, converged, stopped by `budget`).
fn pcg(a: &Csr, m: &Multigrid, b: &[f64], x: &mut [f64], tol: f64, budget: Duration) -> (usize, f64, bool, bool) {
    let n = a.n();
    let t0 = Instant::now();
    let dot = |u: &[f64], v: &[f64]| u.iter().zip(v).map(|(a, b)| a * b).sum::<f64>();
    let bn = dot(b, b).sqrt().max(1e-300);
    let mut r = vec![0.0; n];
    a.mul(x, &mut r);
    for i in 0..n {
        r[i] = b[i] - r[i];
    }
    let mut res = dot(&r, &r).sqrt() / bn;
    if res <= tol {
        return (0, res, true, false);
    }
    let mut z = vec![0.0; n];
    let mut room = m.room();
    m.apply(&r, res * bn, &mut z, &mut room);
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    let mut ap = vec![0.0; n];
    // The residual before: against its change, for a cycle symmetric only to its precision.
    let mut was = r.clone();
    for it in 0..2000 {
        if res <= tol {
            return (it, res, true, false);
        }
        if t0.elapsed() > budget {
            return (it, res, false, true);
        }
        a.mul(&p, &mut ap);
        let pap = dot(&p, &ap);
        if pap <= 0.0 {
            return (it, res, res <= tol * 100.0, false);
        }
        let alpha = rz / pap;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
        }
        res = dot(&r, &r).sqrt() / bn;
        if res <= tol {
            return (it + 1, res, true, false);
        }
        m.apply(&r, res * bn, &mut z, &mut room);
        let rz2 = dot(&r, &z);
        let beta = (rz2 - dot(&was, &z)) / rz;
        was.copy_from_slice(&r);
        rz = rz2;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
    }
    (2000, res, res <= tol, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multigrid_pcg_solves_a_poisson_problem() {
        // 1D chain with both ends tied: tridiagonal; compare with a direct solve.
        let n = 2000;
        let mut diag = vec![0.0; n];
        let mut edges = Vec::new();
        for i in 0..n - 1 {
            edges.push((i as u32, i as u32 + 1, 1.0));
            diag[i] += 1.0;
            diag[i + 1] += 1.0;
        }
        diag[0] += 1.0;
        diag[n - 1] += 1.0;
        let a = Csr::from_edges(n, &diag, &edges);
        let coords: Vec<[u32; 3]> = (0..n as u32).map(|i| [i, 0, 0]).collect();
        let mg = Multigrid::build(&a, &coords, n);
        let b = vec![1.0; n];
        let mut x = vec![0.0; n];
        let (_, res, ok, _) = pcg(&a, &mg, &b, &mut x, 1e-10, Duration::from_secs(5));
        assert!(ok, "residual {res}");
        // Exact: x_i = (i+1)(n-i)/2 for this chain with unit loads and ties.
        for i in [0, n / 3, n / 2, n - 1] {
            let exact = (i as f64 + 1.0) * (n - i) as f64 / 2.0;
            assert!((x[i] - exact).abs() < 1e-5 * exact, "{i}: {} vs {exact}", x[i]);
        }
    }
}
