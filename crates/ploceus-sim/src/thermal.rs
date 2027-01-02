//! Steady heat conduction through parts in place: where they get hot around motors, LEDs,
//! regulators and boards, inside enclosures or out in the open.
//!
//! The parts are voxelised on one grid (cell size picked from how thin the parts are,
//! capped by a cell budget; where one is thinner than that, the grid has planes at the parts'
//! flat faces, so that a sheet has cells of its own) and solved as a finite-volume network: conduction between
//! neighbouring cells (harmonic mean of the two conductivities), convection plus linearised
//! radiation from outside faces to the room, and each sealed pocket of air inside an
//! enclosure lumped into one air node that walls warm by convection and vents cool. The
//! system is symmetric positive definite and solved with conjugate gradients preconditioned
//! by an aggregation multigrid V-cycle, inside a time budget.
//!
//! Units: geometry in mm, conductivity W/(m·K), film coefficients W/(m²·K), power W,
//! temperatures °C. Results come back as numbers with where they peak, and as digest lines.

use crate::planes::{Planes, flat_faces};
use crate::infill::{Core, infill_conductivity};
use crate::regions::Regions;
use crate::tetmesh::HashMap;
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

/// Air that comes into a box by an opening: its middle, the axis it goes along (0 x, 1 y, 2 z) and which way,
/// how wide the opening is (as a square of its area), mm, and how fast it comes, m/s.
#[derive(Clone, Copy, Debug)]
pub struct Stream {
    pub at: Vec3,
    pub axis: usize,
    pub up: bool,
    pub wide: f64,
    pub speed: f64,
}

impl Region {
    fn grown(self, by: f64) -> Region {
        let g = v3(by, by, by);
        match self {
            Region::Whole => Region::Whole,
            Region::Box { lo, hi } => Region::Box { lo: lo - g, hi: hi + g },
            Region::Sphere { center, radius } => Region::Sphere { center, radius: radius + by },
        }
    }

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

/// Named faces of a part.
#[derive(Clone, Debug)]
pub struct Named {
    /// Of each triangle of the part's own mesh, whether it is of them. (None: the part is not solved for, and
    /// they are where it touches others.)
    pub own: Option<Vec<bool>>,
    /// Their triangles.
    pub tris: Vec<[Vec3; 3]>,
    /// Only this of them, if not all.
    pub within: ploceus_geom::Within,
}

impl Named {
    /// Whether what is at `p` is of their stretch.
    fn holds(&self, p: Vec3) -> bool {
        self.within.has(p)
    }

    /// Whether they lie within `far` of `p`, or for faces of a part not solved for, within that of it and against
    /// what looks `out` there.
    fn near(&self, p: Vec3, out: Vec3, far: f64) -> bool {
        self.tris.iter().any(|&[a, b, c]| {
            let g = v3(far, far, far);
            let faces = (b - a).cross(c - a).dot(out);
            (if self.own.is_some() { faces > 0.0 } else { faces < 0.0 })
                && Region::Box { lo: a.min(b).min(c) - g, hi: a.max(b).max(c) + g }.contains(p)
                && {
                    let q = crate::tetmesh::closest_on_tri([p.x, p.y, p.z], [a.x, a.y, a.z], [b.x, b.y, b.z], [c.x, c.y, c.z]);
                    v3(q[0], q[1], q[2]).distance(p) <= far
                }
        })
    }
}

/// Heat put into a part by some of its faces, each as much of it as it is of their area.
#[derive(Clone, Debug)]
pub struct FaceSource {
    pub name: String,
    pub part: usize,
    pub watts: f64,
    pub on: std::sync::Arc<Named>,
}

/// What happens at outside faces in a region, instead of the room's film coefficient.
#[derive(Clone, Debug)]
pub enum Boundary {
    /// Held at a temperature (a heated bed under the part, a heatsink, a hot mug).
    Fixed { region: Region, temp_c: f64 },
    /// Faces of one part held at a temperature: the sides of its cells where the surface that ends it is of
    /// them. Without a part, those of any that lie against faces of one that is not solved for.
    Held { part: Option<usize>, on: std::sync::Arc<Named>, temp_c: f64 },
    /// No heat crosses (a face against foam, or a symmetry plane).
    Insulated { region: Region },
    /// Its own film coefficient and air temperature (a fan blowing on one side).
    Film { region: Region, h: f64, air_c: f64 },
    /// Still air of this temperature: what it takes goes by how the surface lies in it and what is
    /// across from it ([`crate::still`]).
    Still { region: Region, air_c: f64 },
    /// The same inside a box that a fan drives its air through, past what is in there at `speed`, m/s, along
    /// `way` (0 x, 1 y, 2 z), and faster in the streams it comes in by.
    Blown { region: Region, air_c: f64, speed: f64, way: usize, streams: Vec<Stream> },
}

/// A part flat and thinner than a cell.
struct Film {
    axis: usize,
    /// m.
    t: f64,
    /// Its middle in each column of cells that way (not a number where it is not), mm.
    mid: Vec<f64>,
}

/// What stands in heat's way between two parts that lie on each other.
#[derive(Clone, Copy, Debug)]
pub enum Joint {
    /// For each square metre, m² K/W.
    Each(f64),
    /// All of it together, K/W.
    Whole(f64),
}

#[derive(Clone, Debug)]
pub struct ThermalSetup {
    pub parts: Vec<ThermalPart>,
    pub sources: Vec<HeatSource>,
    pub face_sources: Vec<FaceSource>,
    /// Room (and radiation surroundings) temperature, °C.
    pub ambient_c: f64,
    /// Film coefficient from outside faces to the room, W/(m²·K). Still air ≈ 5–10, a fan ≈ 25–100.
    pub h_outside: f64,
    /// The room's air is still and goes by how each surface lies in it, instead of `h_outside`.
    pub still: bool,
    /// What stands in heat's way where two parts lie on each other, m² K/W: 0 for one piece.
    pub contact: f64,
    /// Pairs of parts (by index) with something else between them.
    pub joints: Vec<(usize, usize, Joint)>,
    /// Film coefficient from walls to the air sealed inside an enclosure, W/(m²·K). Where the room's air is
    /// [`still`](Self::still), what is in there goes by how each surface lies in it as well, and this is only
    /// where that starts from.
    pub h_inside: f64,
    /// Air exchange of each enclosed pocket with the room, W/K (= mass flow × cp; from
    /// `airflow` for a vented box). 0 for a sealed box.
    pub vent_w_per_k: f64,
    /// Face overrides, applied in order: the last that contains a face's centre wins.
    pub boundaries: Vec<Boundary>,
}

impl ThermalSetup {
    pub fn new(parts: Vec<ThermalPart>, ambient_c: f64) -> Self {
        ThermalSetup { parts, sources: Vec::new(), face_sources: Vec::new(), ambient_c, h_outside: 8.0, still: false, contact: 0.0, joints: Vec::new(), h_inside: 4.0, vent_w_per_k: 0.0, boundaries: Vec::new() }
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
        ThermalOptions { cell: None, max_cells: 400_000, budget: Duration::from_secs(86_400), tol: 1e-7 }
    }
}

#[derive(Clone, Debug)]
pub struct PartTemp {
    pub name: String,
    pub max_c: f64,
    pub at: Vec3,
    /// Its coldest, and where.
    pub min_c: f64,
    pub cold_at: Vec3,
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
    /// How much of the heat is unaccounted for, of all of it: the temperatures may be off by as much of their rise.
    pub unbalanced: f64,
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
    /// None of its part's open faces lie where a temperature is held.
    HeldMissesPart { part: Option<String>, temp_c: f64 },
    /// What goes in and what comes out differ by this share of it.
    Unsettled { off: f64 },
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
            ThermalError::HeldMissesPart { part: None, temp_c } => write!(f, "nothing in the heat solve lies on the faces held at {temp_c:.0} °C (they are of a fixed reference part): hold the faces of the part they warm"),
            ThermalError::HeldMissesPart { part: Some(part), temp_c } => write!(f, "nothing of the faces of `{part}` held at {temp_c:.0} °C is open: another part lies on all of them; hold a face that is open, or the part that lies there"),
            ThermalError::Unsettled { off } => write!(f, "the solve did not settle (what goes in and what comes out differ by {:.0}%), so there are no temperatures to go by", 100.0 * off),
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
    /// How far each part's hottest and coldest are from the room in the end, of how far their cells' middles are.
    pub skin: Vec<(f64, f64)>,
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
        let room = self.steady.ambient_c;
        self.hottest[k].get(part).and_then(|&u| self.frames[k].get(u)).map_or(room, |&t| room + (f64::from(t) - room) * self.skin[part].0)
    }
    /// The hottest a part is at a moment.
    pub fn max_at(&self, part: usize, t: f64) -> f64 {
        let (a, b, f) = self.between(t);
        (1.0 - f) * self.max(part, a) + f * self.max(part, b)
    }
    /// The coldest a part is at a moment.
    pub fn min_at(&self, part: usize, t: f64) -> f64 {
        let (now, of) = (self.at(t), &self.steady.field);
        now.iter().zip(of).filter(|(_, f)| f.1 as usize == part).map(|(t, _)| f64::from(*t)).reduce(f64::min).map_or(self.steady.ambient_c, |t| self.steady.ambient_c + (t - self.steady.ambient_c) * self.skin[part].1)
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

/// Air that hardly moves, W/mK, and what a cubic metre of it takes to warm by a degree, J.
const STILL_AIR: f64 = 0.026;
const AIR: f64 = 1.19 * 1006.0;
/// A gap between two parts this narrow, mm, has air that hardly moves; nearer than the other, they touch.
const NARROW: f64 = 3.0;
const TOUCHES: f64 = 0.05;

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

/// How thick the thinnest part is, mm (2V/A is a slab's thickness).
pub fn thinnest(setup: &ThermalSetup) -> f64 {
    setup.parts.iter().map(|p| 2.0 * p.mesh.volume() / p.mesh.area()).fold(f64::INFINITY, f64::min)
}

/// How thick the thinnest round or slanted wall of each part is, mm: of each such surface, straight in from it to the other side, the middling
/// of up to 65 places on it. Of one that heat is put on or that is held at a temperature, no more than half as wide as it
/// is: a bore's own radius. None without such a surface.
pub fn thinnest_round(setup: &ThermalSetup) -> Vec<Option<f64>> {
    let of = |(pi, p): (usize, &ThermalPart)| {
        let held = setup.boundaries.iter().filter_map(|b| if let Boundary::Held { part, on, .. } = b { (*part == Some(pi)).then_some(on) } else { None });
        let warmed: Vec<&Vec<bool>> = setup.face_sources.iter().filter(|s| s.part == pi).map(|s| &s.on).chain(held).filter_map(|n| n.own.as_ref()).collect();
        let (all, which) = crate::lean::leaning(&p.mesh);
        let tris: Vec<[Vec3; 3]> = p.mesh.triangles.iter().map(|t| t.map(|i| p.mesh.positions[i as usize])).collect();
        // Out of the middle of a triangle and in, to where it comes out.
        let through = |i: usize| {
            let [a, b, c] = tris[i];
            let (o, d) = ((a + b + c) / 3.0, (c - a).cross(b - a).normalized());
            tris.iter().enumerate().filter(|(k, _)| *k != i).filter_map(|(_, &[a, b, c])| {
                let (e, f) = (b - a, c - a);
                let h = d.cross(f);
                let det = e.dot(h);
                // (One it goes out by.)
                if det.abs() < 1e-14 || e.cross(f).dot(d) <= 0.0 { return None }
                let s = o - a;
                let (u, k) = (s.dot(h) / det, s.cross(e));
                let (v, t) = (d.dot(k) / det, f.dot(k) / det);
                (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 && t > 1e-6).then_some(t)
            }).reduce(f64::min)
        };
        (0..all.len()).filter_map(|k| {
            let on: Vec<usize> = (0..tris.len()).filter(|&i| which[i] == Some(k as u16)).collect();
            let mut deep: Vec<f64> = on.iter().step_by(on.len() / 64 + 1).filter_map(|&i| through(i)).collect();
            deep.sort_by(f64::total_cmp);
            let wall = deep.get(deep.len() / 2).copied();
            let wide = on.iter().any(|&i| warmed.iter().any(|w| w[i])).then(|| {
                let (a, b) = on.iter().flat_map(|&i| tris[i]).fold((tris[on[0]][0], tris[on[0]][0]), |(a, b), p| (a.min(p), b.max(p)));
                let mut e = [b.x - a.x, b.y - a.y, b.z - a.z];
                e.sort_by(f64::total_cmp);
                0.5 * e[1]
            });
            wall.into_iter().chain(wide).reduce(f64::min)
        }).reduce(f64::min)
    };
    setup.parts.iter().enumerate().map(of).collect()
}

/// For each part, which parts heat gets to it from without crossing air: those it lies against, by the boxes round them,
/// or is joined to, and those they are, itself too.
pub fn joined(setup: &ThermalSetup) -> Vec<Vec<usize>> {
    let boxes: Vec<_> = setup.parts.iter().map(|p| p.mesh.bounds()).collect();
    let touch = |i: usize, j: usize| {
        let near = matches!((&boxes[i], &boxes[j]), (Some((a, b)), Some((c, d))) if a.x <= d.x + 0.05 && c.x <= b.x + 0.05 && a.y <= d.y + 0.05 && c.y <= b.y + 0.05 && a.z <= d.z + 0.05 && c.z <= b.z + 0.05);
        near || setup.joints.iter().any(|q| (q.0, q.1) == (i, j) || (q.0, q.1) == (j, i))
    };
    (0..boxes.len())
        .map(|i| {
            let mut all = vec![i];
            let mut k = 0;
            while k < all.len() {
                for j in 0..boxes.len() {
                    if !all.contains(&j) && touch(all[k], j) {
                        all.push(j);
                    }
                }
                k += 1;
            }
            all
        })
        .collect()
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
            // (Of what stands far apart most of the grid is air, which costs little: finer, while
            // the parts have no more cells than one that fills its box.)
            let solid = |c: f64| setup.parts.iter().zip(&thick).map(|(p, t)| p.mesh.area() / 2.0 * t.max(c) / c.powi(3)).sum::<f64>();
            let most = opts.max_cells as f64;
            while grid_cells(c) > most && (grid_cells(c) > 6.0 * most || solid(c) > most / 6.0) {
                c *= 1.06;
            }
            c
        }
    };
    // Sheets thinner than such cells: planes at the flat faces, and as many others as there is room for.
    let (mut grid, cell) = if opts.cell.is_none() && thinnest < 2.0 * cell {
        let faces = flat_faces(setup.parts.iter().map(|p| &p.mesh));
        let mut c = cell;
        loop {
            let g = Planes::fitted(&faces, lo, hi, c);
            if g.count() <= 1.5 * (opts.max_cells as f64).max(grid_cells(cell)) || c > 0.5 * ext.x.max(ext.y).max(ext.z) {
                break (g, c);
            }
            c *= 1.06;
        }
    } else {
        let n = [ext.x, ext.y, ext.z].map(|e| (e / cell).ceil() as usize + 2);
        (Planes::even(lo - v3(cell, cell, cell), cell, n), cell)
    };
    let held = setup.boundaries.iter().filter_map(|b| if let Boundary::Held { on, .. } = b { Some(on) } else { None });
    for (k, from, to) in setup.face_sources.iter().map(|s| &s.on).chain(held).flat_map(|on| on.within.ends()) {
        [from, to].into_iter().for_each(|x| grid.split_at(k, x));
    }
    // (How many cells there are across its thinnest way, where it is flat.)
    let has_own = |p: &ThermalPart, t: f64| {
        p.mesh.bounds().is_some_and(|(a, b)| {
            let (a, b) = ([a.x, a.y, a.z], [b.x, b.y, b.z]);
            (0..3).any(|k| b[k] - a[k] < 1.5 * t && [a[k], b[k]].iter().all(|x| grid.at[k].iter().any(|p| (p - x).abs() < 1e-3)))
        })
    };
    let thin: Vec<String> = setup.parts.iter().zip(&thick).filter(|(p, t)| **t < 2.0 * cell && !has_own(p, **t)).map(|(p, t)| format!("`{}` (~{:.1} mm)", p.name, t)).collect();
    if !thin.is_empty() {
        notes.push(format!("{} get under 2 cells across at {:.2} mm cells: temperatures through their thickness are averaged (peaks may read low)", thin.join(", "), cell));
    }
    let lo = v3(grid.at[0][0], grid.at[1][0], grid.at[2][0]);
    let n = grid.n();
    let [nx, ny, nz] = n;
    let mids: [Vec<f64>; 3] = std::array::from_fn(|a| grid.mids(a));
    let idx = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;

    // Which part owns each cell (the first part listed wins where parts overlap). Cells whose
    // centre is inside are solid. A wall thinner than a cell that no centre falls in still
    // gets the cell its middle is in, found by lines along all three axes, so thin enclosure
    // walls stay sealed; such a cell conducts by the share of it the wall fills (`fill`).
    let mut owner = vec![EMPTY; nx * ny * nz];
    let mut fill = vec![1.0f64; nx * ny * nz];
    let mut thickened = vec![false; setup.parts.len()];
    // Parts flat and thinner than a cell (paste, a pad, a sheet): which way each is thin, how much,
    // and the columns of cells that way that it crosses, with the middle of it in each.
    let mut films: Vec<Option<Film>> = setup.parts.iter().zip(&thick).map(|(p, thick)| {
        let (a, b) = p.mesh.bounds()?;
        let e = b - a;
        let (axis, t) = [e.x, e.y, e.z].into_iter().enumerate().min_by(|a, b| a.1.total_cmp(&b.1))?;
        (t < cell && *thick > 0.7 * t).then(|| Film { axis, t: t * 1e-3, mid: vec![f64::NAN; n[(axis + 1) % 3] * n[(axis + 2) % 3]] })
    }).collect();
    // Where a part begins and ends in its first and last cell along each axis, mm.
    let mut ends = vec![[[f32::NAN; 2]; 3]; owner.len()];
    // How squarely the surface that ends it there faces that axis. (A round surface is steps of cells here, with up to
    // half as much again to give the air heat by. It lies between the middles of a cell and of the one beside it: of
    // each side, the share it stands for adds up to the surface itself.)
    let mut faces_way = vec![[[1.0f32; 2]; 3]; owner.len()];
    // The slanted and round surfaces of the parts, and which of them ends a part there, and whether it looks up.
    let mut leans: Vec<crate::lean::Lean> = Vec::new();
    let mut leans_at: Vec<[[u32; 2]; 3]> = Vec::new();
    // Which triangle of its part's mesh ends it there, one more than its number (0: not known).
    let by_name = !setup.face_sources.is_empty() || setup.boundaries.iter().any(|b| matches!(b, Boundary::Held { .. }));
    let mut tri_at = vec![[[0u32; 2]; 3]; if by_name { owner.len() } else { 0 }];
    // How far each cell of a part with infill is from its surface, along each axis.
    let mut deep = vec![[f32::INFINITY; 3]; if setup.parts.iter().any(|p| p.core.is_some()) { owner.len() } else { 0 }];
    for (pi, p) in setup.parts.iter().enumerate() {
        let (own, which) = crate::lean::leaning(&p.mesh);
        if !own.is_empty() && leans_at.is_empty() {
            leans_at = vec![[[0; 2]; 3]; owner.len()];
        }
        let looks_up = |t: u32| {
            let [a, b, c] = p.mesh.triangles[t as usize].map(|i| p.mesh.positions[i as usize]);
            (b - a).cross(c - a).z > 0.0
        };
        // (Twice its number from one, and one more where it looks up; 0: none.)
        let lean = |t: Option<u32>| t.and_then(|t| which[t as usize].map(|k| 2 * (leans.len() as u32 + u32::from(k) + 1) + u32::from(looks_up(t)))).unwrap_or(0);
        // Axis 2 (z) with columns over (x, y), then axis 0 (x) over (y, z), then axis 1 (y)
        // over (z, x): cyclic turns of the mesh, so it stays outward-facing.
        for axis in [2usize, 0, 1] {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            let comp = |v: Vec3, i: usize| [v.x, v.y, v.z][i];
            let turned = SolidMesh::new(p.mesh.positions.iter().map(|&q| v3(comp(q, a), comp(q, b), comp(q, axis))).collect(), p.mesh.triangles.clone());
            let (na, nb) = (n[a], n[b]);
            let cols = turned.crossings_faced(&mids[a], &mids[b]);
            let lo_h = comp(lo, axis);
            for jb in 0..nb {
                for ia in 0..na {
                    let col = &cols[jb * na + ia];
                    let squarely = |z: f64| col.iter().find(|c| c.0 == z).map_or(1.0, |c| c.1 as f32);
                    let leans_there = |z: f64| lean(col.iter().find(|c| c.0 == z).map(|c| c.2));
                    let which_there = |z: f64| col.iter().find(|c| c.0 == z).map_or(0, |c| c.2 + 1);
                    for (za, zb) in solid_intervals(&col.iter().map(|c| c.0).collect::<Vec<_>>()) {
                        if let Some(f) = films[pi].as_mut().filter(|f| f.axis == axis) {
                            f.mid[jb * na + ia] = (za + zb) / 2.0;
                        }
                        let at = |h: usize| {
                            let mut g = [0usize; 3];
                            g[a] = ia;
                            g[b] = jb;
                            g[axis] = h;
                            idx(g[0], g[1], g[2])
                        };
                        let k0 = mids[axis].partition_point(|m| *m < za);
                        let k1 = mids[axis].partition_point(|m| *m <= zb);
                        if k1 > k0 {
                            let k1 = k1 - 1;
                            if axis == 2 {
                                for k in k0..=k1 {
                                    let c = at(k);
                                    if owner[c] == EMPTY {
                                        owner[c] = pi as u16;
                                        fill[c] = 1.0;
                                    }
                                }
                            }
                            for (k, to, end) in [(k0, 0, za), (k1, 1, zb)] {
                                let c = at(k);
                                if owner[c] == pi as u16 {
                                    ends[c][axis][to] = (end - lo_h) as f32;
                                    faces_way[c][axis][to] = squarely(end);
                                    if let Some(l) = leans_at.get_mut(c) {
                                        l[axis][to] = leans_there(end);
                                    }
                                    if let Some(l) = tri_at.get_mut(c) {
                                        l[axis][to] = which_there(end);
                                    }
                                }
                            }
                            if p.core.is_some() {
                                for k in k0..=k1 {
                                    let c = at(k);
                                    if owner[c] == pi as u16 {
                                        let h = mids[axis][k];
                                        deep[c][axis] = (h - za).min(zb - h) as f32;
                                    }
                                }
                            }
                            continue;
                        }
                        // No centre inside: the interval is thinner than a cell here.
                        let Some(k) = grid.find(axis, (za + zb) / 2.0).filter(|_| zb - za > 1e-9) else { continue };
                        let (c, wide) = (at(k), grid.width(axis, k));
                        if owner[c] == EMPTY {
                            owner[c] = pi as u16;
                            fill[c] = ((zb - za) / wide).clamp(0.05, 1.0);
                            thickened[pi] = true;
                        } else if owner[c] == pi as u16 && fill[c] < 1.0 {
                            fill[c] = fill[c].max(((zb - za) / wide).clamp(0.05, 1.0));
                        }
                        if owner[c] == pi as u16 {
                            ends[c][axis] = [(za - lo_h) as f32, (zb - lo_h) as f32];
                            faces_way[c][axis] = [squarely(za), squarely(zb)];
                            if let Some(l) = leans_at.get_mut(c) {
                                l[axis] = [leans_there(za), leans_there(zb)];
                            }
                            if let Some(l) = tri_at.get_mut(c) {
                                l[axis] = [which_there(za), which_there(zb)];
                            }
                        }
                    }
                }
            }
        }
        leans.extend(own);
        // A sheet that slants goes from one cell to the next through the side between them: where
        // neither's middle lines meet it there, both are its own all the same.
        if thick[pi] >= cell {
            continue;
        }
        for axis in 0..3 {
            for cross in [(axis + 1) % 3, (axis + 2) % 3] {
                let along = 3 - axis - cross;
                let comp = |v: Vec3, i: usize| [v.x, v.y, v.z][i];
                // (Turned as above, or mirrored: only where the lines meet it matters.)
                let turned = SolidMesh::new(p.mesh.positions.iter().map(|&q| v3(comp(q, cross), comp(q, along), comp(q, axis))).collect(), p.mesh.triangles.clone());
                // (A hair to either side: a face that lies in the plane goes through nothing.)
                let near = |by: f64| turned.crossings_at(&grid.at[cross][1..n[cross]].iter().map(|x| x + by * cell).collect::<Vec<_>>(), &mids[along]);
                let (this, that) = (near(-1e-4), near(1e-4));
                for (m, (col, other)) in this.iter().zip(&that).enumerate() {
                    let (ip, il) = (m % (n[cross] - 1), m / (n[cross] - 1));
                    let other = solid_intervals(other);
                    let both = solid_intervals(col).into_iter().flat_map(|a| other.iter().map(move |b| (a.0.max(b.0), a.1.min(b.1))));
                    for (za, zb) in both.filter(|(a, b)| b > a) {
                        let Some(k) = grid.find(axis, (za + zb) / 2.0).filter(|_| zb - za > 1e-9) else { continue };
                        // (All whose middles it takes in, or the one it is in.)
                        let (k0, k1) = (mids[axis].partition_point(|m| *m < za), mids[axis].partition_point(|m| *m <= zb));
                        for k in if k1 > k0 { k0..k1 } else { k..k + 1 } {
                            let has = zb.min(grid.at[axis][k + 1]) - za.max(grid.at[axis][k]);
                            for side in [ip, ip + 1] {
                                let mut g = [0usize; 3];
                                (g[cross], g[along], g[axis]) = (side, il, k);
                                let c = idx(g[0], g[1], g[2]);
                                if owner[c] == EMPTY {
                                    owner[c] = pi as u16;
                                    fill[c] = (has / grid.width(axis, k)).clamp(0.05, 1.0);
                                    thickened[pi] = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // How much of a cell's room is plastic, to warm and to make heat.
    let mut full = fill.clone();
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
        let across: f64 = grid.size(c).iter().zip(n).map(|(s, n)| s * (n / l).powi(2)).sum();
        let solid = ((wall - 1.0 / l) / across + 0.5).clamp(0.0, 1.0);
        fill[c] *= solid + (1.0 - solid) * infill_conductivity(core.fill, k) / k;
        full[c] *= solid + (1.0 - solid) * core.fill;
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
            if films[pi].is_some() {
                notes.push(format!("`{}` is thinner than a {:.2} mm cell: counted as what is between the parts on either side of it", p.name, cell));
                continue;
            }
            notes.push(format!("`{}` is thinner than a {:.2} mm cell everywhere (or hidden inside an earlier part) and was left out", p.name, cell));
        }
    }

    // A wall is a whole number of cells here, and seldom one in the part: which way each cell's part
    // is thinnest there, and how thick it is that way over the cells it has.
    let steps = [1, nx, nx * ny];
    let mut slim = vec![(0u8, 1.0f32); owner.len()];
    {
        let mut least = vec![f32::INFINITY; owner.len()];
        for c in 0..ends.len() {
            for (axis, by) in steps.into_iter().enumerate() {
                let from = ends[c][axis][0];
                if owner[c] == EMPTY || from.is_nan() {
                    continue;
                }
                let run = (0..n[axis]).map(|m| c + m * by).take_while(|&d| owner.get(d) == Some(&owner[c]));
                let Some(m) = run.clone().position(|d| !ends[d][axis][1].is_nan()) else { continue };
                let long = ends[c + m * by][axis][1] - from;
                // (One that no cell's middle falls in counts by `fill`.)
                if m == 0 && fill[c] < 1.0 {
                    continue;
                }
                let has: f64 = run.clone().take(m + 1).map(|d| grid.size(d)[axis]).sum();
                for d in run.take(m + 1).filter(|_| long > 0.0) {
                    if long < least[d] {
                        (least[d], slim[d]) = (long, (axis as u8, (long / has as f32).clamp(0.2, 2.0)));
                    }
                }
            }
        }
    }
    full.iter_mut().zip(&slim).for_each(|(f, s)| *f *= f64::from(s.1));

    // A narrow gap between two parts: the air in it hardly moves, so it passes heat across by its
    // own width (and by what the two radiate), however the cells happen to fall. Cells that lie in
    // one are air that conducts (`fill`, W/mK, for a part of 1 W/mK).
    let across = |o: u16, p: u16, gap: f64| {
        let (a, b) = (setup.parts[o as usize].emissivity, setup.parts[p as usize].emissivity);
        let glow = if a > 0.0 && b > 0.0 { 4.0 * SIGMA * (setup.ambient_c + 293.15).powi(3) / (1.0 / a + 1.0 / b - 1.0) } else { 0.0 };
        STILL_AIR + glow * gap * 1e-3
    };
    let mut gaps: Vec<(usize, f64, f64)> = Vec::new();
    for c in (0..ends.len()).filter(|&c| owner[c] != EMPTY) {
        for (axis, by) in steps.into_iter().enumerate() {
            let from = f64::from(ends[c][axis][1]);
            if from.is_nan() || owner.get(c + by) != Some(&EMPTY) {
                continue;
            }
            // (No more cells than a gap that narrow can lie in.)
            let (mut m, mut wide) = (1, grid.size(c + by)[axis]);
            let first = wide;
            while wide - first < NARROW && owner.get(c + (m + 1) * by) == Some(&EMPTY) {
                m += 1;
                wide += grid.size(c + m * by)[axis];
            }
            let d = c + (m + 1) * by;
            let Some(&p) = owner.get(d).filter(|o| **o != owner[c] && **o != EMPTY) else { continue };
            let gap = f64::from(ends[d][axis][0]) - from;
            if gap > 0.0 && gap <= NARROW {
                let k = across(owner[c], p, gap) * wide / gap;
                gaps.extend((1..=m).map(|i| (c + i * by, gap, k)));
            }
        }
    }
    gaps.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    gaps.dedup_by_key(|g| g.0);
    let real = setup.parts.len();
    let aired: ThermalSetup;
    let setup = if gaps.is_empty() {
        setup
    } else {
        for &(c, _, k) in &gaps {
            (owner[c], fill[c], slim[c]) = (real as u16, k, (0, 1.0));
        }
        films.push(None);
        aired = ThermalSetup { parts: setup.parts.iter().cloned().chain([ThermalPart { name: "air".into(), k: 1.0, emissivity: 0.0, core: None, holds: AIR, ..setup.parts[0].clone() }]).collect(), ..setup.clone() };
        &aired
    };

    // Air: flood from the grid's boundary is the room; what it cannot reach is sealed
    // inside an enclosure, one air node per pocket.
    let regions = Regions::new(n, |c| owner[c] == EMPTY);
    let air = regions.cells(owner.len());
    // Per pocket: its volume, and that times its middle.
    let mut pockets = vec![(0.0f64, Vec3::ZERO); regions.count];
    for (&(from, to), &of) in regions.runs.iter().zip(&regions.of) {
        if of != Regions::ROOM {
            let (volume, sum) = &mut pockets[of as usize];
            let [i, j, k] = grid.split(from as usize);
            let (a, b) = (grid.at[0][i], grid.at[0][i + (to - from) as usize]);
            let v = (b - a) * grid.width(1, j) * grid.width(2, k);
            *volume += v;
            *sum = *sum + v3(0.5 * (a + b), mids[1][j], mids[2][k]) * v;
        }
    }
    let mut cavities: Vec<CavityAir> = pockets
        .iter()
        .map(|&(volume, sum)| CavityAir { temp_c: setup.ambient_c, volume, at: sum * (1.0 / volume) })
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
    let at_of = |u: usize| grid.centre(cells_of[u]);
    // Of a cell, mm³.
    let volume = |c: usize| grid.size(c).iter().product::<f64>();

    // Heat sources, spread over their cells.
    let mut q = vec![0.0; n_unk];
    let mut watts_in = 0.0;
    for s in &setup.sources {
        let in_it = |r: Region| -> Vec<usize> { (0..n_solid).filter(|&u| owner[cells_of[u]] as usize == s.part && r.contains(at_of(u))).collect() };
        let mut hit = in_it(s.region);
        if hit.is_empty() {
            // (Smaller than the cells, or between them.)
            hit = in_it(s.region.grown(cell));
        }
        if hit.is_empty() {
            let part = setup.parts.get(s.part).map_or("?".to_string(), |p| p.name.clone());
            return Err(ThermalError::SourceMissesPart { source: s.name.clone(), part });
        }
        let room = |u: usize| full[cells_of[u]] * volume(cells_of[u]);
        let all: f64 = hit.iter().map(|&u| room(u)).sum();
        for &u in &hit {
            q[u] += s.watts * room(u) / all;
        }
        watts_in += s.watts;
    }

    // Conductances. Lengths in metres from here.
    let side = |c: usize, dir: usize| grid.side(c, dir / 2) * 1e-6;
    let k_of = |u: usize| setup.parts[owner[cells_of[u]] as usize].k * fill[cells_of[u]];
    // From a cell's middle to its side, m² K/W: across a film, only half of the film.
    let half = |u: usize, dir: usize| {
        let o = owner[cells_of[u]] as usize;
        match &films[o] {
            Some(f) if f.axis == dir / 2 => f.t / (2.0 * setup.parts[o].k),
            _ => {
                let (axis, by) = slim[cells_of[u]];
                let by = f64::from(by);
                grid.size(cells_of[u])[dir / 2] * 1e-3 * if axis as usize == dir / 2 { by } else { 1.0 / by } / (2.0 * k_of(u))
            }
        }
    };
    // Soft and thin, it lies close on what is beside it.
    let close: Vec<bool> = films.iter().zip(&setup.parts).map(|(f, p)| f.as_ref().is_some_and(|f| f.t <= 0.5e-3 && p.k < 20.0)).collect();
    // How much of each pair with a joint of its own touches.
    let pair = |a: u16, b: u16| setup.joints.iter().rposition(|j| (j.0, j.1) == (a as usize, b as usize) || (j.1, j.0) == (a as usize, b as usize));
    let mut touch = vec![0.0f64; setup.joints.len()];
    if !setup.joints.is_empty() {
        for &c in &cells_of {
            for (axis, by) in steps.into_iter().enumerate() {
                if let Some(o) = owner.get(c + by).filter(|o| **o != EMPTY && **o != owner[c]).and_then(|&o| pair(owner[c], o)) {
                    touch[o] += side(c, 2 * axis);
                }
            }
        }
        for (_, (a, b, _)) in touch.iter().zip(&setup.joints).filter(|(t, _)| **t == 0.0) {
            notes.push(format!("`{}` and `{}` do not touch, so their `contact` carries nothing", setup.parts[*a].name, setup.parts[*b].name));
        }
    }
    // What is between two cells of different parts, m² K/W. (`c` the lower of the two.)
    let between = |c: usize, d: usize, dir: usize| {
        let (o, p) = (owner[c], owner[d]);
        if o as usize == real || p as usize == real {
            return 0.0;
        }
        if let Some(j) = pair(o, p) {
            return match setup.joints[j].2 {
                Joint::Each(r) => r,
                Joint::Whole(r) => r * touch[j],
            };
        }
        if close[o as usize] || close[p as usize] {
            return 0.0;
        }
        let at = grid.split(c);
        let axis = dir / 2;
        // (In one of the two.)
        let there = |f: &Film| f.axis == axis && (grid.at[axis][at[axis]]..=grid.at[axis][at[axis] + 2]).contains(&f.mid[at[(axis + 2) % 3] * n[(axis + 1) % 3] + at[(axis + 1) % 3]]);
        // A film too thin for cells of its own, between them.
        let film = films.iter().enumerate().find(|(i, f)| *i != o as usize && *i != p as usize && f.as_ref().is_some_and(there));
        match film {
            Some((i, Some(f))) => f.t / setup.parts[i].k + if close[i] { 0.0 } else { 2.0 * setup.contact },
            // (Side by side in the grid, and a gap too narrow for a cell between them.)
            _ => match f64::from(ends[d][axis][0]) - f64::from(ends[c][axis][1]) {
                gap if gap > TOUCHES => setup.contact.max(gap * 1e-3 / across(o, p, gap)),
                _ => setup.contact,
            },
        }
    };
    const OUT: [Vec3; 6] = [v3(-1.0, 0.0, 0.0), v3(1.0, 0.0, 0.0), v3(0.0, -1.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, 0.0, -1.0), v3(0.0, 0.0, 1.0)];
    // Whether the side `dir` of cell `c` is of these faces of `part`: by the triangle that ends the part there, or
    // where no line along the axis met one, by what is near.
    let is_of = |c: usize, dir: usize, part: Option<usize>, on: &Named| {
        if part.is_some_and(|p| p != owner[c] as usize) {
            return false;
        }
        // (The grid has planes where a stretch of them ends.)
        if !on.holds(grid.centre(c) + OUT[dir] * (0.5 * grid.size(c)[dir / 2])) {
            return false;
        }
        let (axis, to) = (dir / 2, dir % 2);
        let tri = tri_at[c][axis][to];
        if let (Some(own), true) = (&on.own, tri > 0) {
            return own[tri as usize - 1];
        }
        let (size, at) = (grid.size(c)[axis], grid.centre(c));
        // (Where that side of it is.)
        let end = f64::from(ends[c][axis][to]);
        let by = if end.is_nan() { 0.5 * size } else { ([lo.x, lo.y, lo.z][axis] + end - [at.x, at.y, at.z][axis]).abs() };
        let at = at + OUT[dir] * by;
        on.near(at, OUT[dir], if end.is_nan() { 0.75 * size } else { 0.6 })
    };
    // Heat put on faces goes in at the sides that are of them, and those are warmer than the middles of their
    // cells by what it takes to get there: (unknown, side, by how much, K).
    let mut fed: Vec<(usize, usize, f64)> = Vec::new();
    for s in &setup.face_sources {
        let mut hit: Vec<(usize, usize, f64)> = Vec::new();
        for (u, &c) in cells_of.iter().enumerate().filter(|(_, c)| owner[**c] as usize == s.part) {
            for (dir, by) in [-1, 1, -(nx as isize), nx as isize, -((nx * ny) as isize), (nx * ny) as isize].into_iter().enumerate() {
                if owner[c.wrapping_add_signed(by)] != owner[c] && is_of(c, dir, Some(s.part), &s.on) {
                    hit.push((u, dir, side(c, dir) * f64::from(faces_way[c][dir / 2][dir % 2])));
                }
            }
        }
        let all: f64 = hit.iter().map(|h| h.2).sum();
        if !(all > 0.0) {
            return Err(ThermalError::SourceMissesPart { source: s.name.clone(), part: setup.parts[s.part].name.clone() });
        }
        for (u, dir, area) in hit {
            // (A cell that is mostly outside the part has little to pass it on through, and on a slanted face up to four sides to take it in at:
            // the end of a tube leaning at 45 degrees was 100 °C in three places of it, for 75. It goes to the fullest one beside that.)
            let c = cells_of[u];
            let fuller = (fill[c] < 0.5).then(|| {
                let beside = [-1, 1, -(nx as isize), nx as isize, -((nx * ny) as isize), (nx * ny) as isize].map(|by| c.wrapping_add_signed(by));
                beside.into_iter().filter(|&b| owner.get(b) == Some(&owner[c])).max_by(|&a, &b| fill[a].total_cmp(&fill[b]).then(b.cmp(&a))).filter(|&b| fill[b] > fill[c])
            }).flatten();
            if let Some(b) = fuller {
                let v = unknown[b] as usize;
                q[v] += s.watts * area / all;
                fed.push((v, dir, s.watts / all * f64::from(faces_way[c][dir / 2][dir % 2]) * half(v, dir)));
                continue;
            }
            q[u] += s.watts * area / all;
            // (Straight in from a round or slanted surface to the middle of the cell, not from the step it is here.)
            let (c, axis) = (cells_of[u], dir / 2);
            let squarely = f64::from(faces_way[c][axis][dir % 2]);
            let end = f64::from(ends[c][axis][dir % 2]);
            let in_by = if squarely > 0.999 || end.is_nan() || fill[c] < 1.0 {
                half(u, dir)
            } else {
                ([lo.x, lo.y, lo.z][axis] + end - mids[axis][grid.split(c)[axis]]).abs() * 1e-3 / k_of(u)
            };
            fed.push((u, dir, s.watts / all * squarely * in_by));
        }
        watts_in += s.watts;
    }
    // Outside faces: (unknown, face centre, half-cell resistance per area, emissivity).
    struct Face {
        u: u32,
        /// Its air cell, and where it looks.
        at: (usize, usize),
        r_half: f64,
        kind: FaceKind,
        eps: f64,
        /// m².
        area: f64,
        /// How much of that the surface itself has, for the air on it. (Of what it radiates, the steps it is made of
        /// land on each other what is too much.)
        skin: f64,
    }
    enum FaceKind {
        Room,
        Fixed(f64),
        Film(f64, f64),
        /// In still air of this temperature; where a box is round it, what a fan's air takes there besides.
        Still(f64, crate::still::Spot, f64, Option<(f64, bool)>),
        Cavity(u32, crate::still::Spot),
    }
    let whose = |c: usize| (owner[c] != EMPTY).then_some(owner[c]);
    let air_cells = crate::still::Cells { planes: &grid, cell, whose: &whose };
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
                for (dir, by) in ways.into_iter().enumerate() {
                    let d = c.wrapping_add_signed(by);
                    if owner[d] != EMPTY {
                        let v = unknown[d] as usize;
                        // (The same from both sides, to the last bit.)
                        let (a, b) = (u.min(v), u.max(v));
                        let joint = if owner[d] == owner[c] { 0.0 } else { between(c.min(d), c.max(d), dir) };
                        (to.0[dir], to.1[dir]) = (v as u32, side(c, dir) / (half(a, dir) + joint + half(b, dir)));
                        continue;
                    }
                    // (Air at the rim of a gap.)
                    if owner[c] as usize == real {
                        continue;
                    }
                    let size = grid.size(c);
                    let area = side(c, dir);
                    let skin = f64::from(faces_way[c][dir / 2][dir % 2]);
                    let lean = leans_at.get(c).map_or(0, |l| l[dir / 2][dir % 2]);
                    let lean = (lean > 0).then(|| (leans[lean as usize / 2 - 1], lean % 2 == 1));
                    let eps = setup.parts[owner[c] as usize].emissivity;
                    let r_half = half(u, dir);
                    if air[d] != Regions::ROOM {
                        faces.push(Face { u: u as u32, at: (d, dir), r_half, kind: FaceKind::Cavity(air[d], air_cells.look_within(d, dir, lean)), eps, area, skin });
                        continue;
                    }
                    let still = |(air_c, boxed): (f64, Option<(f64, usize, &[Stream])>)| {
                        let (spot, open) = air_cells.look(d, dir, lean);
                        FaceKind::Still(air_c, if boxed.is_some() { air_cells.look_within(d, dir, lean) } else { spot }, open, boxed.map(|(v, way, streams)| (if v > 0.0 { let (v, way) = air_cells.streamed(d, grid.centre(d), streams).filter(|s| s.0 > v).unwrap_or((v, way)); air_cells.blown(d, dir, v, way, lean.map_or(0.0, |l| l.0.reach)) } else { 0.0 }, way == 2 && streams.iter().any(|s| s.axis == 2 && s.up))))
                    };
                    let mut kind = FaceKind::Room;
                    let mut rests = setup.still.then_some((setup.ambient_c, None));
                    let fc = if setup.boundaries.is_empty() { Vec3::ZERO } else { at_of(u) + OUT[dir] * (0.5 * size[dir / 2]) };
                    for b in &setup.boundaries {
                        match *b {
                            Boundary::Fixed { region, temp_c } if region.contains(fc) => (kind, rests) = (FaceKind::Fixed(temp_c), None),
                            // (Whatever the air round it does.)
                            Boundary::Held { part, ref on, temp_c } if is_of(c, dir, part, on) => {
                                (kind, rests) = (FaceKind::Fixed(temp_c), None);
                                break;
                            }
                            Boundary::Insulated { region } if region.contains(fc) => (kind, rests) = (FaceKind::Film(0.0, setup.ambient_c), None),
                            Boundary::Film { region, h, air_c } if region.contains(fc) => (kind, rests) = (FaceKind::Film(h, air_c), None),
                            Boundary::Still { region, air_c } if region.contains(fc) => rests = Some((air_c, Some((0.0, 0, &[][..])))),
                            Boundary::Blown { region, air_c, speed, way, ref streams } if region.contains(fc) => rests = Some((air_c, Some((speed, way, &streams[..])))),
                            _ => {}
                        }
                    }
                    if let Some(air) = rests {
                        kind = still(air);
                    }
                    if matches!(kind, FaceKind::Film(h, _) if h == 0.0) {
                        continue;
                    }
                    faces.push(Face { u: u as u32, at: (d, dir), r_half, kind, eps, area, skin });
                }
            }
            faces
        });
        found.into_iter().flatten().collect()
    };

    for b in &setup.boundaries {
        if let Boundary::Held { part, temp_c, .. } = *b {
            if !faces.iter().any(|f| part.is_none_or(|p| p == owner[cells_of[f.u as usize]] as usize) && matches!(f.kind, FaceKind::Fixed(t) if t == temp_c)) {
                return Err(ThermalError::HeldMissesPart { part: part.map(|p| setup.parts[p].name.clone()), temp_c });
            }
        }
    }

    // What parts radiate at each other, by pairs of faces, and how warm each surface is for that.
    let glow = ((setup.still || !cavities.is_empty()) && setup.parts.len() > 1 && faces.iter().any(|f| f.eps > 0.0)).then(|| {
        let mut side = vec![u32::MAX; 6 * n_solid];
        for (i, f) in faces.iter().enumerate() {
            side[6 * f.u as usize + f.at.1] = i as u32;
        }
        let looks: Vec<(usize, usize)> = faces.iter().map(|f| f.at).collect();
        // (The same parts in another room, or with other heat in them, see the same of each other.)
        static SEEN: std::sync::Mutex<Vec<([u64; 2], std::sync::Arc<crate::glow::Glow>)>> = std::sync::Mutex::new(Vec::new());
        let mut key = [0xcbf2_9ce4_8422_2325u64, 0x9e37_79b9_7f4a_7c15];
        let mut add = |x: u64| {
            key[0] = (key[0] ^ x).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(29);
            key[1] = (key[1].rotate_left(23) ^ x).wrapping_mul(0xff51_afd7_ed55_8ccd);
        };
        grid.at.iter().for_each(|p| {
            add(p.len() as u64);
            p.iter().for_each(|x| add(x.to_bits()));
        });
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
    // What leaves each surface, its own glow and what it throws back, and what of the others' comes
    // to it (W/m2): a grey enclosure's balance. What a part throws back goes where that part looks,
    // most often out into the room, and to the other only as far as it is seen.
    let beams = std::cell::RefCell::new(vec![(0.0f64, 0.0f64); if glow.is_some() { faces.len() } else { 0 }]);
    let fourth = |c: f64| SIGMA * (c + 273.15).powi(4);
    // What of a face looks at the room, past the others; and what it takes up of what comes to it
    // in the end: what it throws back at its own part comes to it again.
    let to_room = |f: &Face, others: f64| match f.kind {
        FaceKind::Cavity(..) => 0.0,
        FaceKind::Still(_, _, open, _) => (open.min(1.0) - others).max(0.0),
        _ => (f.skin - others).max(0.0),
    };
    // (A slanted or round surface is steps here, each in the way of the next, that have more surface than
    // it has itself: only what is missing from its own is what it sees of its own part.)
    let true_skin = |f: &Face, others: f64| f.skin.max(others + to_room(f, others)).max(1e-3);
    let own_back = |f: &Face, others: f64| (1.0 - (1.0 - f.eps) * (1.0 - (others + to_room(f, others)) / true_skin(f, others)).max(0.0)).max(1e-3);
    let taken = |f: &Face, others: f64| f.eps / own_back(f, others);
    let shine = |g: &crate::glow::Glow, skin: &[f64], off: bool| {
        let mut beams = beams.borrow_mut();
        for _ in 0..200 {
            beams.iter_mut().for_each(|b| b.1 = 0.0);
            for &(a, b, mm2) in &g.pairs {
                let (a, b) = (a as usize, b as usize);
                let (from_a, from_b) = (beams[a].0, beams[b].0);
                beams[a].1 += mm2 * 1e-6 / faces[a].area * from_b;
                beams[b].1 += mm2 * 1e-6 / faces[b].area * from_a;
            }
            let mut far = 0.0f64;
            for (i, (f, beam)) in faces.iter().zip(beams.iter_mut()).enumerate() {
                // (Rays are counted: their shares can come to a little over the whole.)
                let others = g.others[i];
                beam.1 /= others.max(1.0);
                let air = if let (FaceKind::Still(air, ..), false) = (&f.kind, off) { *air } else { setup.ambient_c };
                let new = (f.eps * fourth(skin[i]) + (1.0 - f.eps) * (beam.1 + to_room(f, others) * fourth(air)) / true_skin(f, others)) / own_back(f, others);
                far = far.max((new - beam.0).abs() / new.max(1.0));
                beam.0 = new;
            }
            if far < 1e-4 {
                break;
            }
        }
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
        let cavity = |f: &Face| if let FaceKind::Cavity(m, _) = f.kind { Some((f.u, n_solid as u32 + m)) } else { None };
        let cells = beside.iter().enumerate().flat_map(|(u, b)| b.0.iter().map(move |&v| (u as u32, v)).filter(|e| e.1 > e.0));
        for (a, b) in cells.chain(faces.iter().filter_map(cavity)) {
            let (p, q) = (root(&mut up, a), root(&mut up, b));
            up[p.max(q) as usize] = p.min(q);
        }
        let mut sink = vec![false; n_unk];
        for f in &faces {
            match f.kind {
                FaceKind::Cavity(..) => {}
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
    // the surface temperatures settle, and with them how well the air cools each.
    let ta_k = setup.ambient_c + 273.15;
    let any_rad = faces.iter().any(|f| f.eps > 0.0 && matches!(f.kind, FaceKind::Room)) || faces.iter().any(|f| matches!(f.kind, FaceKind::Still(..)));
    let mut t = vec![setup.ambient_c; n_unk];
    let mut iterations = 0;
    let mut residual = 0.0;
    let mut converged = true;
    let settles = glow.is_some() || any_rad;
    let passes = if settles { 24 } else { 1 };
    let mut sinks_out: Vec<(u32, f64, f64, bool)> = Vec::new(); // (unknown, conductance, sink temp, fixed)
    // What passes between two unknowns is the same at every pass; only the ways out change.
    // (But for the films in air shut in, which go by how warm it all is: all of it again until they settle.)
    let within: Vec<std::cell::Cell<f64>> = vec![std::cell::Cell::new(setup.h_inside); faces.len()];
    let inside = |(f, film): (&Face, &std::cell::Cell<f64>)| match f.kind {
        FaceKind::Cavity(m, _) if film.get() > 0.0 => Some((f.u, m, f.area / (f.r_half + 1.0 / (f.skin * film.get()).max(1e-12)))),
        _ => None,
    };
    let coords = unknown_coords(&cells_of, nx, ny);
    let pockets = cavities.len();
    let tied = || Cells::new(&coords, pockets, &beside, &faces.iter().zip(&within).filter_map(inside).collect::<Vec<_>>());
    let mut a = tied();
    let mut between = a.between();
    let mut skin: Vec<f64> = if glow.is_some() { faces.iter().map(|f| if let FaceKind::Fixed(tf) = f.kind { tf } else { setup.ambient_c }).collect() } else { Vec::new() };
    // The ways out for a surface as warm as `t`: (unknown, conductance, where to, fixed). `off`:
    // the heat is off, nothing is held warm and the air round it is the room's.
    let ways_out = |t: &[f64], skin: &mut Vec<f64>, off: bool, sinks_out: &mut Vec<(u32, f64, f64, bool)>| {
        sinks_out.clear();
        if let Some(g) = &glow {
            // Each surface loses to the air, to what it sees of the room, and to the others it sees.
            shine(g, skin, off);
            let beams = beams.borrow();
            for (i, f) in faces.iter().enumerate() {
                let u = f.u as usize;
                // (As from surroundings all of the warmth that what comes in from the others has.)
                let share = g.others[i].min(1.0);
                let eps = taken(f, g.others[i]);
                let (mut h, mut ht) = (0.0, 0.0);
                if share > 0.0 && f.eps > 0.0 {
                    let (own, to) = (skin[i] + 273.15, (beams[i].1 / share / SIGMA).sqrt().sqrt());
                    h = share * eps * SIGMA * (own * own + to * to) * (own + to);
                    ht = h * (to - 273.15);
                }
                let sees = |open: f64| (open - g.others[i]).max(0.0);
                let ts = skin[i] + 273.15;
                let room = |share: f64, air: f64| share * eps * SIGMA * (ts * ts + (air + 273.15).powi(2)) * (ts + air + 273.15);
                match f.kind {
                    // (What it gives the air shut in with it is in the equations already.)
                    FaceKind::Cavity(m, _) => {
                        let air = t[n_solid + m as usize];
                        if h > 0.0 {
                            sinks_out.push((f.u, f.area / (f.r_half + 1.0 / h), ht / h, false));
                        }
                        let film = f.skin * within[i].get();
                        skin[i] = (t[u] / f.r_half + film * air + ht) / (1.0 / f.r_half + film + h);
                        continue;
                    }
                    FaceKind::Fixed(tf) => {
                        skin[i] = if off { t[u] } else { tf };
                        sinks_out.push((f.u, f.area / f.r_half, tf, true));
                        continue;
                    }
                    FaceKind::Room => {
                        let out = f.skin * setup.h_outside + room(sees(f.skin), setup.ambient_c);
                        (h, ht) = (h + out, ht + out * setup.ambient_c);
                    }
                    FaceKind::Still(air, spot, open, boxed) => {
                        let air = if off { setup.ambient_c } else { air };
                        let out = f.skin * spot.film_in(skin[i] - air, boxed) + room(sees(open), air);
                        (h, ht) = (h + out, ht + out * air);
                    }
                    FaceKind::Film(film, air) => {
                        let air = if off { setup.ambient_c } else { air };
                        (h, ht) = (h + f.skin * film, ht + f.skin * film * air);
                    }
                }
                if h > 0.0 {
                    sinks_out.push((f.u, f.area / (f.r_half + 1.0 / h), ht / h, false));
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
                    let h = f.skin * (setup.h_outside + hr);
                    if h > 0.0 {
                        sinks_out.push((f.u, f.area / (f.r_half + 1.0 / h), setup.ambient_c, false));
                    }
                }
                FaceKind::Still(air, spot, open, boxed) => {
                    let (ts, ta) = (t[u] + 273.15, air + 273.15);
                    let h = f.skin * spot.film_in(t[u] - air, boxed) + open * taken(f, 0.0) * SIGMA * (ts * ts + ta * ta) * (ts + ta);
                    sinks_out.push((f.u, f.area / (f.r_half + 1.0 / h), air, false));
                }
                FaceKind::Fixed(tf) => sinks_out.push((f.u, f.area / f.r_half, tf, true)),
                FaceKind::Film(h, ta) => sinks_out.push((f.u, f.area / (f.r_half + 1.0 / (f.skin * h).max(1e-12)), ta, false)),
                FaceKind::Cavity(..) => {}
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
    let rounds = if setup.still && !cavities.is_empty() { 12 } else { 1 };
    for round in 0..rounds {
        for pass in 0..passes {
            let mut diag = vec![0.0; n_unk];
            let mut rhs = q.clone();
            // (Surfaces settle a little first: how warm they are goes by each other.)
            for _ in 0..if glow.is_some() { 3 } else { 1 } {
                ways_out(&t, &mut skin, false, &mut sinks_out);
            }
            let was = if settles { t.clone() } else { Vec::new() };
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
            let r = a.solve(&rhs, &mut t, false, if settles && far > 1.0 { opts.tol.max(1e-5) } else { opts.tol }, t0 + opts.budget);
            if r.timed_out {
                return Err(ThermalError::OutOfTime { budget: opts.budget });
            }
            iterations += r.iterations;
            (residual, converged) = (r.residual, r.converged);
            if settles && converged {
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
            if !converged {
                notes.push(format!("the solve did not converge on pass {} of {} (residual {residual:.1e} after {} iterations)", pass + 1, passes, r.iterations));
                break;
            }
        }
        if settles && converged && far > 1.0 {
            notes.push(format!("the temperatures had not settled (by up to {far:.0} °C still from one pass to the next): take them as rough"));
        }
        if rounds == 1 || !converged {
            break;
        }
        let mut most = 0.0f64;
        for ((i, f), film) in faces.iter().enumerate().zip(&within) {
            if let FaceKind::Cavity(m, spot) = f.kind {
                let own = if glow.is_some() { skin[i] } else { t[f.u as usize] };
                let new = spot.film_within(own - t[n_solid + m as usize]);
                most = most.max((new / film.get() - 1.0).abs());
                if round + 1 < rounds {
                    film.set((new * film.get()).sqrt());
                }
            }
        }
        if most < 0.02 {
            break;
        }
        if round + 1 == rounds {
            if most > 0.1 {
                notes.push(format!("how the air shut in moves had not settled (by up to {:.0}% still at one face): take the temperatures as rough", 100.0 * most));
            }
            break;
        }
        a = tied();
        between = a.between();
        (back, far) = (None, f64::INFINITY);
    }
    let flow = |fixed: bool| -> f64 { sinks_out.iter().filter(|s| s.3 == fixed).map(|&(u, g, ts, _)| g * (t[u as usize] - ts)).sum() };
    // What parts take up of what comes from others, and what held faces give the others.
    let (mut passed, mut from_held) = (0.0, 0.0);
    if let Some(g) = &glow {
        shine(g, &skin, false);
        let beams = beams.borrow();
        for &(i, j, mm2) in &g.pairs {
            let (i, j) = (i as usize, j as usize);
            let takes = |a: usize, b: usize| taken(&faces[a], g.others[a]) * (beams[b].0 - fourth(skin[a]));
            passed += mm2 * 1e-6 * takes(i, j).max(takes(j, i)).max(0.0);
        }
        from_held = faces.iter().enumerate().filter(|(_, f)| matches!(f.kind, FaceKind::Fixed(_))).map(|(i, f)| f.area * taken(f, g.others[i]) * (g.others[i].min(1.0) * fourth(skin[i]) - beams[i].1)).sum();
    }
    let (watts_out, watts_to_fixed) = (flow(false) + from_held, flow(true) - from_held);
    let scale = watts_in.abs().max(watts_out.abs()).max(watts_to_fixed.abs());
    let off = if scale > 1e-6 { (watts_out + watts_to_fixed - watts_in).abs() / scale } else { 0.0 };
    // (Past this the temperatures are no answer at all, and a check must not pass on them.)
    if off > 0.1 || residual > 1e-3 {
        return Err(ThermalError::Unsettled { off });
    }
    if off > 0.02 {
        notes.push(format!("heat balance is off by {:.0}%: take the temperatures as rough", 100.0 * off));
    }
    for (m, c) in cavities.iter_mut().enumerate() {
        c.temp_c = t[n_solid + m];
    }

    // Peaks per part.
    let mut parts: Vec<PartTemp> = setup.parts[..real].iter().map(|p| PartTemp { name: p.name.clone(), max_c: f64::NEG_INFINITY, at: Vec3::ZERO, min_c: f64::INFINITY, cold_at: Vec3::ZERO, mean_c: 0.0, cells: 0 }).collect();
    let of_parts: Vec<usize> = (0..n_solid).filter(|&u| (owner[cells_of[u]] as usize) < real).collect();
    let mut field = Vec::with_capacity(of_parts.len());
    // How much warmer or colder than its middle a cell is where heat goes in or out by a side of it: at a face that
    // is heated or held, and at another part. (The middle is half a cell short of where a part is at its hottest.)
    let mut at_side = vec![[(0.0f64, 6usize); 2]; n_solid];
    {
        let mut say = |u: usize, dir: usize, by: f64| {
            if by > at_side[u][0].0 { at_side[u][0] = (by, dir) }
            if by < at_side[u][1].0 { at_side[u][1] = (by, dir) }
        };
        // (What the air takes at an open side and where to, W/K and °C: they come in the order of the faces.)
        let mut open: HashMap<(usize, usize), (f64, f64)> = HashMap::default();
        if !fed.is_empty() {
            let mut next = sinks_out.iter().peekable();
            for f in faces.iter().filter(|f| !matches!(f.kind, FaceKind::Cavity(..))) {
                if let Some(s) = next.next_if(|s| s.0 == f.u) {
                    open.insert((f.u as usize, f.at.1), (s.1, s.2));
                }
            }
        }
        for &(u, dir, by) in &fed {
            // (That share of the way back to the middle that the air takes.)
            let air = open.get(&(u, dir)).map_or(0.0, |&(g, to)| {
                let part = (g * half(u, dir) / side(cells_of[u], dir)).min(1.0);
                part * (t[u] + by - to)
            });
            say(u, dir, by - air);
        }
        faces.iter().for_each(|f| if let FaceKind::Fixed(tf) = f.kind { say(f.u as usize, f.at.1, tf - t[f.u as usize]) });
        for &u in &of_parts {
            let (to, g) = &beside[u];
            for dir in 0..6 {
                let v = to[dir] as usize;
                if v != u && owner[cells_of[v]] != owner[cells_of[u]] {
                    say(u, dir, g[dir] * (t[v] - t[u]) * half(u, dir) / side(cells_of[u], dir));
                }
            }
        }
    }
    // Each part's hottest and coldest cell by their middles.
    let mut middles = vec![(f64::NEG_INFINITY, f64::INFINITY); real];
    // Each part's cells, mm³.
    let mut whole = vec![0.0; real];
    // (A sliver that hangs on nothing of its own part is as warm as what it touches: it says
    // nothing of the part, unless all of the part is such cells.)
    let hangs = |u: usize| beside[u].0.iter().any(|&v| v as usize != u && (v as usize) < n_solid && owner[cells_of[v as usize]] == owner[cells_of[u]]);
    let mut held = vec![false; real];
    of_parts.iter().filter(|&&u| hangs(u)).for_each(|&u| held[owner[cells_of[u]] as usize] = true);
    for &u in &of_parts {
        let o = owner[cells_of[u]] as usize;
        let p = at_of(u);
        let pt = &mut parts[o];
        let counts = !held[o] || hangs(u);
        let [hot, cold] = at_side[u].map(|(by, dir)| (t[u] + by, if dir < 6 { p + OUT[dir] * (0.5 * grid.size(cells_of[u])[dir / 2]) } else { p }));
        if counts && hot.0 > pt.max_c {
            (pt.max_c, pt.at) = hot;
        }
        if counts && cold.0 < pt.min_c {
            (pt.min_c, pt.cold_at) = cold;
        }
        middles[o] = (middles[o].0.max(t[u]), middles[o].1.min(t[u]));
        let v = volume(cells_of[u]);
        pt.mean_c += t[u] * v;
        whole[o] += v;
        pt.cells += 1;
        field.push((p, o as u16, t[u]));
    }
    // (A film too thin for cells of its own is as warm as what it lies on.)
    for ((p, f), whole) in parts.iter_mut().zip(&films).zip(&mut whole).filter(|((p, _), _)| p.cells == 0) {
        let Some(f) = f else { continue };
        let (a, b) = ((f.axis + 1) % 3, (f.axis + 2) % 3);
        for (k, &mid) in f.mid.iter().enumerate().filter(|(_, m)| m.is_finite()) {
            let mut g = [0usize; 3];
            (g[a], g[b]) = (k % n[a], k / n[a]);
            let Some(k) = grid.find(f.axis, mid) else { continue };
            g[f.axis] = k;
            let c = idx(g[0], g[1], g[2]);
            let u = unknown[c];
            let Some(&warm) = t.get(u as usize) else { continue };
            if warm > p.max_c {
                (p.max_c, p.at) = (warm, grid.centre(c));
            }
            if warm < p.min_c {
                (p.min_c, p.cold_at) = (warm, grid.centre(c));
            }
            let v = grid.side(c, f.axis);
            p.mean_c += warm * v;
            *whole += v;
            p.cells += 1;
        }
    }
    for (p, whole) in parts.iter_mut().zip(whole) {
        if p.cells > 0 {
            p.mean_c /= whole;
        } else {
            (p.max_c, p.min_c) = (setup.ambient_c, setup.ambient_c);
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
            let holds: Vec<f64> = (0..n_solid).map(|u| volume(cells_of[u]) * 1e-9 * full[cells_of[u]] * setup.parts[owner[cells_of[u]] as usize].holds).chain(cavities.iter().map(|c| c.volume * 1e-9 * AIR)).collect();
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
                let mut top: Vec<usize> = vec![usize::MAX; real];
                for (i, &u) in of_parts.iter().enumerate() {
                    let k = &mut top[owner[cells_of[u]] as usize];
                    if *k == usize::MAX || t[u] > t[of_parts[*k]] {
                        *k = i;
                    }
                }
                top
            };
            let frame = |t: &[f64]| of_parts.iter().map(|&u| t[u] as f32).collect::<Vec<f32>>();
            let (mut times, mut frames, mut tops) = (vec![0.0], vec![frame(&now)], vec![peaks(&now)]);
            let (mut time, mut step, mut settled) = (0.0f64, scale / 1024.0, false);
            let mut rate = vec![0.0; n_unk];
            let mut ways: Vec<(u32, f64, f64, bool)> = Vec::new();
            for k in 0..240 {
                // Twice as long every six, up to an eighth of the whole.
                if k > 0 && k % 6 == 0 && 2.0 * step <= (scale / 8.0).max(time / 12.0) {
                    step *= 2.0;
                }
                // The films in air shut in go by how warm it all is by now.
                let mut moved = false;
                for ((i, f), film) in faces.iter().enumerate().zip(&within) {
                    if let FaceKind::Cavity(m, spot) = f.kind {
                        let own = if glow.is_some() { skin[i] } else { now[f.u as usize] };
                        let new = spot.film_within(own - now[n_solid + m as usize]);
                        if (new / film.get() - 1.0).abs() > 0.03 {
                            film.set(new);
                            moved = true;
                        }
                    }
                }
                if moved {
                    a = tied();
                    between = a.between();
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
    let still = {
        // (By area.)
        let (mut all, mut near, mut wide) = ((0.0, 0.0), (0.0, 0.0), Vec::new());
        for f in &faces {
            if let FaceKind::Still(air, spot, open, boxed) = f.kind {
                let (ts, ta) = (t[f.u as usize] + 273.15, air + 273.15);
                let (on, h) = (f.skin * f.area, f.skin * spot.film_in(ts - ta, boxed) + open * taken(f, 0.0) * SIGMA * (ts * ts + ta * ta) * (ts + ta));
                all = (all.0 + h * f.area, all.1 + on);
                if let crate::still::Spot::Gap { wide: w, .. } | crate::still::Spot::Level { wide: w, .. } = spot {
                    near = (near.0 + h * f.area, near.1 + on);
                    wide.push(w);
                }
            }
        }
        wide.sort_by(f64::total_cmp);
        (all.1 > 0.0).then(|| StillAir { all: all.0 / all.1, gaps: wide.get(wide.len() / 2).map(|w| (near.0 / near.1, *w, near.1 / all.1)) })
    };
    // (Of one that ends about as warm as the room, nothing.)
    let skin = parts.iter().zip(&middles).map(|(p, m)| {
        let of = |to: f64, mid: f64| Some((to - setup.ambient_c) / (mid - setup.ambient_c)).filter(|x| (0.5..2.0).contains(x)).unwrap_or(1.0);
        (of(p.max_c, m.0), of(p.min_c, m.1))
    }).collect();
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
        unbalanced: off,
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
    let warming = warming.map(|(times, frames, hottest, settled)| Warming { skin, steady: steady.clone(), times, frames, hottest, settled });
    Ok((steady, warming))
}

fn unknown_coords(cells_of: &[usize], nx: usize, ny: usize) -> Vec<[u32; 3]> {
    cells_of.iter().map(|&c| [(c % nx) as u32, ((c / nx) % ny) as u32, (c / (nx * ny)) as u32]).collect()
}
