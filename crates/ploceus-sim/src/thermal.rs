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
}

impl ThermalPart {
    pub fn new(name: &str, mesh: SolidMesh, k: f64) -> Self {
        ThermalPart { name: name.to_string(), mesh, k, emissivity: 0.9 }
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

/// Solve steady conduction for the setup.
pub fn solve(setup: &ThermalSetup, opts: &ThermalOptions) -> Result<ThermalResult, ThermalError> {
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
    const ROOM: u32 = u32::MAX - 1;
    const UNSET: u32 = u32::MAX;
    let mut air = vec![UNSET; nx * ny * nz];
    let neighbours = |c: usize| -> [Option<usize>; 6] {
        let (i, j, k) = (c % nx, (c / nx) % ny, c / (nx * ny));
        [
            (i > 0).then(|| c - 1),
            (i + 1 < nx).then(|| c + 1),
            (j > 0).then(|| c - nx),
            (j + 1 < ny).then(|| c + nx),
            (k > 0).then(|| c - nx * ny),
            (k + 1 < nz).then(|| c + nx * ny),
        ]
    };
    let mut stack = Vec::new();
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                if i == 0 || j == 0 || k == 0 || i == nx - 1 || j == ny - 1 || k == nz - 1 {
                    let c = idx(i, j, k);
                    if owner[c] == EMPTY && air[c] == UNSET {
                        air[c] = ROOM;
                        stack.push(c);
                    }
                }
            }
        }
    }
    while let Some(c) = stack.pop() {
        for d in neighbours(c).into_iter().flatten() {
            if owner[d] == EMPTY && air[d] == UNSET {
                air[d] = ROOM;
                stack.push(d);
            }
        }
    }
    let mut cavities: Vec<CavityAir> = Vec::new();
    for c in 0..owner.len() {
        if owner[c] == EMPTY && air[c] == UNSET {
            let id = cavities.len() as u32;
            let mut count = 0usize;
            let mut sum = Vec3::ZERO;
            air[c] = id;
            stack.push(c);
            while let Some(a) = stack.pop() {
                count += 1;
                sum += centre(a % nx, (a / nx) % ny, a / (nx * ny));
                for d in neighbours(a).into_iter().flatten() {
                    if owner[d] == EMPTY && air[d] == UNSET {
                        air[d] = id;
                        stack.push(d);
                    }
                }
            }
            cavities.push(CavityAir { temp_c: setup.ambient_c, volume: count as f64 * cell.powi(3), at: sum / count as f64 });
        }
    }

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
    let mut faces: Vec<Face> = Vec::new();
    for u in 0..n_solid {
        let c = cells_of[u];
        let p = at_of(u);
        let ku = k_of(u);
        for (dir, d) in neighbours(c).into_iter().enumerate() {
            let d = d.expect("solid cells never touch the grid's edge");
            if owner[d] != EMPTY {
                let v = unknown[d] as usize;
                if v > u {
                    let g = area / (dx / (2.0 * ku) + dx / (2.0 * k_of(v)));
                    edges.push((u as u32, v as u32, g));
                }
                continue;
            }
            let off = [v3(-0.5, 0.0, 0.0), v3(0.5, 0.0, 0.0), v3(0.0, -0.5, 0.0), v3(0.0, 0.5, 0.0), v3(0.0, 0.0, -0.5), v3(0.0, 0.0, 0.5)][dir] * cell;
            let fc = p + off;
            let eps = setup.parts[owner[c] as usize].emissivity;
            let r_half = dx / (2.0 * ku);
            if air[d] != ROOM {
                faces.push(Face { u: u as u32, r_half, kind: FaceKind::Cavity(air[d]), eps });
                continue;
            }
            let mut kind = FaceKind::Room;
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

    // Every connected group of unknowns needs a way out for its heat.
    {
        let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n_unk];
        for &(a, b, _) in &edges {
            adj[a as usize].push(b);
            adj[b as usize].push(a);
        }
        let mut sink = vec![false; n_unk];
        for f in &faces {
            match f.kind {
                FaceKind::Cavity(m) => {
                    adj[f.u as usize].push(n_solid as u32 + m);
                    adj[n_solid + m as usize].push(f.u);
                }
                FaceKind::Room => sink[f.u as usize] |= setup.h_outside > 0.0 || f.eps > 0.0,
                _ => sink[f.u as usize] = true,
            }
        }
        if setup.vent_w_per_k > 0.0 {
            for m in 0..cavities.len() {
                sink[n_solid + m] = true;
            }
        }
        let mut seen = vec![false; n_unk];
        for s in 0..n_unk {
            if seen[s] {
                continue;
            }
            let mut group = vec![s];
            seen[s] = true;
            let mut i = 0;
            while i < group.len() {
                for &b in &adj[group[i]] {
                    if !seen[b as usize] {
                        seen[b as usize] = true;
                        group.push(b as usize);
                    }
                }
                i += 1;
            }
            if !group.iter().any(|&g| sink[g]) && group.iter().any(|&g| q[g] != 0.0) {
                let g = group.iter().find(|&&g| g < n_solid).copied().unwrap_or(0);
                return Err(ThermalError::NowhereToGo { part: setup.parts[owner[cells_of[g]] as usize].name.clone() });
            }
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
    for pass in 0..passes {
        let mut diag = vec![0.0; n_unk];
        let mut rhs = q.clone();
        let mut off: Vec<(u32, u32, f64)> = edges.clone();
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
                FaceKind::Cavity(m) => {
                    if setup.h_inside > 0.0 {
                        off.push((f.u, n_solid as u32 + m, area / (f.r_half + 1.0 / setup.h_inside)));
                    }
                }
            }
        }
        if setup.vent_w_per_k > 0.0 {
            for m in 0..cavities.len() {
                sinks_out.push(((n_solid + m) as u32, setup.vent_w_per_k, setup.ambient_c, false));
            }
        }
        for &(u, g, ts, _) in &sinks_out {
            diag[u as usize] += g;
            rhs[u as usize] += g * ts;
        }
        for &(a, b, g) in &off {
            diag[a as usize] += g;
            diag[b as usize] += g;
        }
        // An isolated, unheated group (a part touching nothing, h = 0): tie it loosely to
        // the room so the system stays definite.
        for u in 0..n_unk {
            if diag[u] == 0.0 {
                diag[u] = 1e-12;
                rhs[u] = 1e-12 * setup.ambient_c;
            }
        }
        let a = Csr::from_edges(n_unk, &diag, &off);
        let left = opts.budget.saturating_sub(t0.elapsed());
        let mg = Multigrid::build(&a, &cells_of, &unknown_coords(&cells_of, nx, ny), n_solid);
        let (it, res, ok, timed_out) = pcg(&a, &mg, &rhs, &mut t, opts.tol, left);
        if timed_out {
            return Err(ThermalError::OutOfTime { budget: opts.budget });
        }
        iterations += it;
        residual = res;
        converged = ok;
        if !ok {
            notes.push(format!("the solve did not converge on pass {} of {} (residual {res:.1e} after {it} iterations)", pass + 1, passes));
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
    Ok(ThermalResult {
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
    })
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

    /// Symmetric Gauss-Seidel sweep (forward then backward) on `A x = b`.
    fn sgs(&self, b: &[f64], x: &mut [f64]) {
        let n = self.n();
        let row = |i: usize, x: &[f64]| {
            let mut s = b[i];
            for e in self.ptr[i]..self.ptr[i + 1] {
                s -= self.val[e] * x[self.col[e] as usize];
            }
            s / self.diag[i]
        };
        for i in 0..n {
            x[i] = row(i, x);
        }
        for i in (0..n).rev() {
            x[i] = row(i, x);
        }
    }

    /// Galerkin coarse matrix `Pᵀ A P` for piecewise-constant aggregation `agg`.
    fn coarsen(&self, agg: &[u32], nc: usize) -> Csr {
        let mut diag = vec![0.0; nc];
        let mut rows: Vec<Vec<(u32, f64)>> = vec![Vec::new(); nc];
        for i in 0..self.n() {
            let ai = agg[i] as usize;
            diag[ai] += self.diag[i];
            for e in self.ptr[i]..self.ptr[i + 1] {
                let aj = agg[self.col[e] as usize];
                if aj as usize == ai {
                    diag[ai] += self.val[e];
                } else {
                    rows[ai].push((aj, self.val[e]));
                }
            }
        }
        let mut ptr = vec![0usize; nc + 1];
        let mut col = Vec::new();
        let mut val = Vec::new();
        for (i, r) in rows.iter_mut().enumerate() {
            r.sort_unstable_by_key(|e| e.0);
            let mut k = 0;
            while k < r.len() {
                let c = r[k].0;
                let mut s = 0.0;
                while k < r.len() && r[k].0 == c {
                    s += r[k].1;
                    k += 1;
                }
                col.push(c);
                val.push(s);
            }
            ptr[i + 1] = col.len();
        }
        Csr { diag, ptr, col, val }
    }
}

/// Aggregation multigrid: cells merged 2×2×2 per level by their grid coordinates (air
/// nodes stay their own aggregate), Galerkin coarse matrices, symmetric Gauss-Seidel
/// smoothing, and a dense Cholesky solve at the bottom.
pub(crate) struct Multigrid {
    levels: Vec<Csr>,
    aggs: Vec<Vec<u32>>,
    bottom: Option<Vec<f64>>, // Cholesky factor of the coarsest matrix (row-major lower)
}

impl Multigrid {
    pub fn build(a: &Csr, _cells: &[usize], coords: &[[u32; 3]], n_solid: usize) -> Multigrid {
        let mut levels = vec![a.clone()];
        let mut aggs = Vec::new();
        let mut coords: Vec<Option<[u32; 3]>> = (0..a.n()).map(|i| (i < n_solid).then(|| coords[i])).collect();
        while levels.last().unwrap().n() > 600 && levels.len() < 16 {
            let fine = levels.last().unwrap();
            let mut map = std::collections::HashMap::new();
            let mut agg = vec![0u32; fine.n()];
            let mut next_coords = Vec::new();
            for i in 0..fine.n() {
                let key = match coords[i] {
                    Some(c) => (0u8, c[0] / 2, c[1] / 2, c[2] / 2),
                    None => (1u8, i as u32, 0, 0),
                };
                let len = map.len() as u32;
                let id = *map.entry(key).or_insert_with(|| {
                    next_coords.push(coords[i].map(|c| [c[0] / 2, c[1] / 2, c[2] / 2]));
                    len
                });
                agg[i] = id;
            }
            let nc = map.len();
            if nc as f64 > 0.8 * fine.n() as f64 {
                break;
            }
            let coarse = fine.coarsen(&agg, nc);
            levels.push(coarse);
            aggs.push(agg);
            coords = next_coords;
        }
        let last = levels.last().unwrap();
        let bottom = (last.n() <= 1500).then(|| cholesky(last));
        Multigrid { levels, aggs, bottom }
    }

    fn vcycle(&self, l: usize, b: &[f64], x: &mut [f64]) {
        let a = &self.levels[l];
        if l + 1 == self.levels.len() {
            match &self.bottom {
                Some(f) => chol_solve(f, a.n(), b, x),
                None => {
                    x.iter_mut().for_each(|v| *v = 0.0);
                    for _ in 0..30 {
                        a.sgs(b, x);
                    }
                }
            }
            return;
        }
        x.iter_mut().for_each(|v| *v = 0.0);
        a.sgs(b, x);
        let mut r = vec![0.0; a.n()];
        a.mul(x, &mut r);
        for i in 0..r.len() {
            r[i] = b[i] - r[i];
        }
        let agg = &self.aggs[l];
        let nc = self.levels[l + 1].n();
        let mut rc = vec![0.0; nc];
        for i in 0..r.len() {
            rc[agg[i] as usize] += r[i];
        }
        let mut xc = vec![0.0; nc];
        self.vcycle(l + 1, &rc, &mut xc);
        for i in 0..x.len() {
            x[i] += xc[agg[i] as usize];
        }
        // The pre-smoother (forward then backward) is self-adjoint, so the post-smoother is the
        // same sweep: that keeps the whole cycle symmetric, as conjugate gradients needs.
        a.sgs(b, x);
    }

    pub fn apply(&self, r: &[f64], z: &mut [f64]) {
        self.vcycle(0, r, z);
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
    let mut z = vec![0.0; n];
    m.apply(&r, &mut z);
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    let mut ap = vec![0.0; n];
    let mut res = dot(&r, &r).sqrt() / bn;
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
        m.apply(&r, &mut z);
        let rz2 = dot(&r, &z);
        let beta = rz2 / rz;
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
        let mg = Multigrid::build(&a, &[], &coords, n);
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
