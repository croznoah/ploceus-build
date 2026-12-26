//! FEA in the build (TODO 7.S3): the part's exact tessellation, a tetrahedral mesh, quadratic
//! elements, the load case's supports, forces, pressures and weight, solved within a budget.
//! Results are kept by a hash of everything the solve reads (the mesh, the loads, the material,
//! the options and the points asked about): in this process, and on disk (`~/.cache/ploceus/sim`,
//! or `PLOCEUS_SIM_CACHE`; `off` turns it off), so an unchanged part under unchanged loads is
//! never solved twice. The answer depends on the part, the loads and the effort asked for,
//! never on how busy the machine is: the refinement's schedule is set by element counts (the
//! nominal budgets below, as counts) and error estimates; the wall-clock budget only decides
//! whether a run answers or says it did not finish within it. One that cannot run says why.

use super::{Answer, Probe, SimMat, g};
use crate::loads::{LoadCase, LoadKind};
use ploceus_geom::math::Math;
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::{Body, MeshParams};
use ploceus_sim::material::Grain;
use ploceus_sim::fea::{Elastic, FeaOptions, FeaProblem, Load, Support};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

/// What a solve found, as kept in the cache.
#[derive(Clone, Debug, Default)]
pub(crate) struct FeaOut {
    pub max_disp: f64,
    pub disp_at: Vec3,
    pub disp_dir: Vec3,
    /// Peak von Mises away from sharp inside edges (where the linear stress has no finite value).
    pub vm: f64,
    pub vm_at: Vec3,
    pub vm_dir: Vec3,
    /// The peak at a sharp edge, when it is higher than `vm`.
    pub sharp_peak: Option<(f64, Vec3)>,
    pub layer_tension: Option<(f64, Vec3)>,
    /// Of a material with a grain or plies: the most along that way, across it, and sliding along
    /// it, off the spikes, and where.
    pub ways: Option<[(f64, Vec3); 3]>,
    pub tets: usize,
    pub ms: f64,
    pub converged: bool,
    pub budget_hit: bool,
    pub notes: Vec<String>,
    /// Displacement at each point asked about.
    pub probes: Vec<(Vec3, Vec3)>,
    /// First buckling factor, when asked.
    pub buckling: Option<f64>,
    /// From the cache (this process or disk), not solved now.
    pub cached: bool,
    /// The first mesh's figures, its refinement out of time: what it was doing and the first
    /// mesh's estimated error (never cached: a later build may finish the refinement).
    pub first_mesh: Option<(String, f64)>,
    /// Its first mesh was all its allowance of elements took: nothing says its peak has settled.
    pub one_mesh: bool,
    /// The power of two its loads were (`pattern`): another case with the same pattern of loads
    /// has the same answer, scaled.
    pub load: f64,
}

impl FeaOut {
    /// The answer to the same loads at `load` times their pattern. (By a power of two: to the
    /// last bit what solving it gives.) `None` where a note tells a stress or force of its own.
    fn at_load(self, load: f64) -> Option<FeaOut> {
        let was = if self.load > 0.0 { self.load } else { 1.0 };
        if was == load {
            return Some(self);
        }
        if self.notes.iter().any(|n| [" MPa", " N", " mm"].iter().any(|u| n.contains(u))) {
            return None;
        }
        let k = load / was;
        Some(FeaOut {
            max_disp: self.max_disp * k,
            vm: self.vm * k,
            sharp_peak: self.sharp_peak.map(|(x, p)| (x * k, p)),
            layer_tension: self.layer_tension.map(|(x, p)| (x * k, p)),
            ways: self.ways.map(|w| w.map(|(x, p)| (x * k, p))),
            probes: self.probes.into_iter().map(|(p, d)| (p, d * k)).collect(),
            buckling: self.buckling.map(|b| b / k),
            load,
            ..self
        })
    }
}

/// The power of two at or under the largest push of a case on a part.
fn pattern(pm: &crate::PartModel, case: &LoadCase) -> f64 {
    let most = case.loads.iter().filter(|l| l.part == pm.name).map(|l| l.magnitude.abs()).fold(0.0, f64::max);
    let mut k = 1.0;
    if most.is_finite() && most > 0.0 {
        while k > most {
            k *= 0.5;
        }
        while 2.0 * k <= most {
            k *= 2.0;
        }
    }
    k
}

pub(crate) const NOT_CACHED: &str = "not in the cache";

/// The way to a run that does not fit the build's budget: `fine: true` on the check.
pub(crate) const LONGER: &str = "for a finer run (kept once done), put `fine: true` on the check";

/// The most tetrahedra an FEA run in the build may mesh (about what solves in its 2 s).
const BUILD_MAX_TETS: usize = 15_000;
/// And of a fine run of a sheet one element thick, which solves about five times as fast as a
/// solid of as many: room for a tray with a hundred slots.
const LAYER_MAX_TETS: usize = 120_000;

static MEMO: LazyLock<Mutex<HashMap<u128, FeaOut>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// What was solved ahead of the build and it has not asked for yet: solved now, as the build tells
/// it, not taken from the cache.
static AHEAD: Mutex<Vec<u128>> = Mutex::new(Vec::new());

/// What gave no result, ahead of the build or in it, for want of time though it had the processors
/// for as long as it might take (how long) or for good, and what to say. It would again, for every
/// check that asks.
static OUT: Mutex<Vec<Refused>> = Mutex::new(Vec::new());

struct Refused {
    key: u128,
    /// What is said names the part, and two parts of one shape have one key.
    part: String,
    within: Duration,
    why: String,
}

/// What is known to be said of a run on `part` that may take `budget`, if it gives no result.
/// (A try started coarser has what the first look left of the same time: a little more or less of it
/// from one check to the next, and it is the same run.)
fn refused(key: u128, part: &str, budget: Duration) -> Option<String> {
    OUT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|o| o.key == key && o.part == part && o.within >= budget.mul_f64(0.8)).map(|o| o.why.clone())
}

/// Forget what ran out of time ahead of an earlier build: this one may have more of the machine.
pub(crate) fn begin() {
    OUT.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

static DOING: ploceus_kernel::par::Doing = ploceus_kernel::par::Doing::new();

/// The cache directory chosen by `set_cache_dir` (outer `None`: not chosen, use the default).
static DIR: Mutex<Option<Option<PathBuf>>> = Mutex::new(None);

/// Use `dir` for the on-disk cache in this process (`None`: no disk cache), instead of the
/// default; for tests.
pub fn set_cache_dir(dir: Option<PathBuf>) {
    *DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir);
}

/// Forget the results kept in this process (the disk cache stays); for tests.
pub fn clear_memo() {
    MEMO.lock().unwrap_or_else(|e| e.into_inner()).clear();
    AHEAD.lock().unwrap_or_else(|e| e.into_inner()).clear();
    begin();
}

/// Held by every test that calls [`set_cache_dir`] or [`clear_memo`], or times FEA against the
/// build's budget: the integration tests share one process, so they take turns here. `slow`:
/// how starved of a core the test's thread is (1.0 on a quiet machine), which scales the
/// simulation budgets while the turn is held (see [`super::set_test_budget_scale`]).
pub fn test_turn(slow: f64) -> TestTurn {
    static TURN: Mutex<()> = Mutex::new(());
    let guard = TURN.lock().unwrap_or_else(|e| e.into_inner());
    super::set_test_budget_scale(slow);
    TestTurn { _guard: guard }
}

/// A test's turn (from [`test_turn`]): the budgets go back to the build's when it ends.
pub struct TestTurn {
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl Drop for TestTurn {
    fn drop(&mut self) {
        super::set_test_budget_scale(1.0);
    }
}

pub(crate) fn cache_dir() -> Option<PathBuf> {
    if let Some(d) = DIR.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return d;
    }
    match std::env::var_os("PLOCEUS_SIM_CACHE") {
        Some(v) if v == "off" => None,
        Some(v) => Some(PathBuf::from(v)),
        None => {
            let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
            Some(base.join("ploceus").join("sim"))
        }
    }
}

/// A stable hash (FNV-1a, two seeds): the same on every run, so the disk cache finds it.
struct Hash(u64, u64);
impl Hash {
    fn new() -> Hash {
        Hash(0xcbf29ce484222325, 0x84222325cbf29ce4)
    }
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 = (self.0 ^ x as u64).wrapping_mul(0x100000001b3);
            self.1 = (self.1 ^ x as u64).wrapping_mul(0x1000193_0000_01b3);
        }
    }
    fn f(&mut self, x: f64) {
        // Rounded so that noise below a nanometre does not miss the cache.
        self.bytes(&((x * 1e6).round() as i64).to_le_bytes());
    }
    fn v(&mut self, p: Vec3) {
        self.f(p.x);
        self.f(p.y);
        self.f(p.z);
    }
    fn key(&self) -> u128 {
        ((self.0 as u128) << 64) | self.1 as u128
    }
}

/// How hard to try.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Effort {
    pub budget: Duration,
    /// A fine run nobody asked for (`Sim::patient`): sized for its few seconds, not for 20.
    pub short: bool,
    pub fine: bool,
    pub buckling: bool,
    /// Answer from the cache only (never solve now).
    pub cache_only: bool,
}

/// Tetrahedra per second of budget a fine run's first mesh may have (meshing, assembly, the
/// multigrid setup and the solve of about this many quadratic elements fit the budget, with
/// time left to refine). Taken of the nominal fine budget, never the time left or a test's
/// scaled budget, so the first mesh is the same on any machine.
const FINE_TETS_PER_S: f64 = 10_000.0;

/// The refinement's allowance of work, in tetrahedra over all a run's meshes
/// (`FeaOptions::work_tets`): what meshes and solves in the nominal budget on a quiet machine.
/// The build's runs share its 2 s; a fine run has its 20 s.
fn work_tets(eff: Effort) -> usize {
    let nominal = if eff.short { super::PATIENT_RUN } else if eff.fine { super::FINE_BUDGET } else { Duration::from_secs(2) };
    (nominal.as_secs_f64() * ploceus_sim::fea::TETS_PER_S) as usize
}

/// Why a run gave no result: a message for the digest, or (fine FEA) a first mesh past what
/// solves in the budget with this surface, so a coarser surface may be tried.
enum Failed {
    Msg(String),
    /// The first mesh's estimated tetrahedra, the most that solve in the budget, and the
    /// faces whose small facets need the small elements; and whether it is thin all over instead.
    TooBig(usize, usize, (Vec<String>, bool)),
    /// Not of one thickness all over after all ([`one_layer`]).
    NoLayer,
}

/// Solve part `pm` under `case`, or say why it cannot be solved.
pub(crate) fn run(pm: &crate::PartModel, body: &Body, case: &LoadCase, mat: &SimMat, probes: &[Vec3], eff: Effort) -> Result<FeaOut, String> {
    let t0 = std::time::Instant::now();
    let r = run_fine_or_coarser(pm, body, case, mat, probes, eff, t0, None);
    if eff.fine && !r.as_ref().is_ok_and(|o| o.cached) && !r.as_ref().is_err_and(|e| e == NOT_CACHED) {
        let took = g((t0.elapsed().as_secs_f64() * 10.0).round() / 10.0);
        // Only a run long enough to wonder about (a build that runs out of time says what it was at).
        if t0.elapsed() >= Duration::from_secs(3) { match &r {
            Ok(o) => eprintln!("ploceus: fine FEA of `{}` in case {} took {took} s ({} tetrahedra)", pm.name, case.name, crate::digest::thousands(o.tets as f64)),
            Err(_) => eprintln!("ploceus: fine FEA of `{}` in case {} gave no result ({took} s)", pm.name, case.name),
        } }
    }
    r
}

/// How stiff a part's material is, for showing beside a solve (GPa).
#[derive(Clone, Copy, Debug)]
pub struct Stiffness {
    /// Along the layers, and across them (the same for a material that has none).
    pub along: f64,
    pub across: f64,
    /// Made in layers: weaker between them, which the margin counts.
    pub layered: bool,
}

pub fn stiffness(model: &crate::Model, part: &str) -> Option<Stiffness> {
    let pm = model.parts.iter().find(|p| p.name == part)?;
    let m = material(model, pm).ok()?;
    Some(Stiffness { along: m.m.e_xy / 1000., across: m.m.e_z / 1000., layered: m.printed })
}

/// A part's material as it prints: on the side the build's printing settled on (this runs on the
/// app's own thread, without the build's state); a `fixed` part has none and lies as modelled.
pub(crate) fn material(model: &crate::Model, pm: &crate::PartModel) -> Result<SimMat, String> {
    let (side, how) = model.prints.iter().find(|p| p.part == pm.name).map_or(("-z", crate::printing::How::Modelled), |p| (p.side.as_str(), p.how));
    super::mat::of(pm, &model.printer, side, how)
}

/// What a printed part's material takes of a load that comes and goes `cycles` times.
#[derive(Clone, Copy, Debug)]
pub struct Endurance {
    /// The stress swing either way it takes that often, and the stress that breaks it at once, MPa.
    pub swing: f64,
    pub breaks: f64,
    /// The load goes as far back the other way, not just off.
    pub reversed: bool,
}

/// `None` for a material with no such data.
pub fn endurance(model: &crate::Model, part: &str, cycles: f64, reversed: bool) -> Option<Endurance> {
    let pm = model.parts.iter().find(|p| p.name == part)?;
    let m = material(model, pm).ok()?;
    m.m.fatigue.is_some().then(|| Endurance { swing: ploceus_sim::fatigue::allowed_amplitude(&m.m, cycles, 0.0), breaks: m.m.tensile_xy, reversed })
}

impl Endurance {
    /// How much of it a spot stressed to `stress` MPa uses, where the material is `holds` as
    /// strong as along its layers: one over what `fatigue(part)` says of that spot.
    pub fn used(&self, stress: f64, holds: f64) -> f64 {
        let (swing, mean) = if self.reversed { (stress, 0.0) } else { (stress / 2.0, stress / 2.0) };
        let left = 1.0 - mean / (self.breaks * holds);
        if stress >= self.breaks * holds || left <= 0.0 { f64::INFINITY } else { swing / left / (self.swing * holds) }
    }
}

/// How strong the material is the way each node of a solve is most stressed, of its strength along
/// the layers.
pub fn holds(model: &crate::Model, part: &str, r: &ploceus_sim::fea::FeaResult) -> Option<Vec<f32>> {
    let pm = model.parts.iter().find(|p| p.name == part)?;
    let m = material(model, pm).ok()?;
    Some(ploceus_kernel::par::each(64, r.stress.len(), |i| (m.takes(&r.stress[i], r.von_mises[i]) / m.m.yield_xy) as f32))
}

/// Solve one case for interactive inspection. Summary caches omit nodal values,
/// so this path always runs the solver and leaves the build caches untouched.
pub fn field(model: &crate::Model, part: &str, case: &str, fine: bool) -> Result<ploceus_sim::fea::FeaResult, String> {
    let pm = model.parts.iter().find(|p| p.name == part).ok_or("Part unavailable")?;
    let body = pm.body.as_ref().ok_or("Part did not build")?;
    let case = model.loads.iter().find(|c| c.name == case).ok_or("Load case unavailable")?;
    let mat = material(model, pm)?;
    let budget = if fine { super::FINE_BUDGET } else { super::BUDGET };
    let effort = Effort { budget, short: false, fine, buckling: false, cache_only: false };
    let mut result = None;
    let out = run_fine_or_coarser(pm, body, case, &mat, &[], effort, std::time::Instant::now(), Some(&mut result))?;
    let mut field = result.ok_or("Missing nodal results")?;
    field.notes = out.notes;
    if let Some(n) = super::mat::inside_note(pm, &mat) {
        field.notes.push(format!("Taken as printed with {n}."));
    }
    field.notes.push(format!("{} {}.", mat.name, mat.lies));
    Ok(field)
}

#[allow(clippy::too_many_arguments)]
fn run_fine_or_coarser(pm: &crate::PartModel, body: &Body, case: &LoadCase, mat: &SimMat, probes: &[Vec3], eff: Effort, t0: std::time::Instant, mut field: Option<&mut Option<ploceus_sim::fea::FeaResult>>) -> Result<FeaOut, String> {
    let _doing = ploceus_kernel::times::doing(|| format!("strength of `{}` in load case {}", pm.name, case.name));
    if let Some(t) = one_layer(body) {
        match run_with(pm, body, case, mat, probes, eff, false, 1.0, 1.0, 1.0, 0.0, Some(t), field.as_deref_mut()) {
            Ok(o) => return Ok(o),
            Err(Failed::Msg(m)) if m != NOT_CACHED => return Err(m),
            Err(_) => {}
        }
    }
    match run_with(pm, body, case, mat, probes, eff, eff.fine, 1.0, 1.0, 1.0, 0.0, None, field.as_deref_mut()) {
        Ok(o) => Ok(o),
        Err(Failed::Msg(m)) => Err(m),
        Err(Failed::NoLayer) => Err("FEA could not run".into()),
        // Fine FEA on a part whose small rounds are faceted finely (a 0.8 mm fillet in 0.16 mm
        // strips) needs a first mesh far past what solves in the budget: facet the curved
        // faces as the build's FEA does instead, and say so.
        Err(Failed::TooBig(n, cap, _)) => {
            // The estimate falls with the starting element count (the small facets set a floor
            // on the size that scales with it), more slowly than in proportion: start coarser
            // until it fits (estimating is quick), and let the refinement add elements where
            // the stress needs them. Such a mesh takes longer to recover its many small facets
            // than its count says, so it must fit in 60% of what a plain one may have.
            // Elements here may be twice as wide as the wall they are in is thick: a large thin
            // shell needs very many of one thickness, and bends as well in flatter ones (within
            // about a sixth of a fine mesh's peak on a feeder's body and a shower holder).
            let mut start = 1.0;
            let mut est = n;
            let (mut faces, mut thin) = (Vec::new(), false);
            // Past that, what is left to give up is the detail itself: sides of facets shorter
            // than a tenth of an element (where the lobes of a figure meet, its small dimples).
            // (Far past what solves, a coarse start alone never gets it there: no time spent on it.)
            let mut merge = if n > 4 * cap { 0.1 } else { 0.0 };
            // The last try, for a run that may take its time and has no detail to leave out
            // (`super::lighter` does that): the smallest of these, with as many as a plain mesh
            // may have.
            let mut least = (usize::MAX, 1.0, 0.0);
            let (mut frac, whole) = (0.6, (super::FINE_BUDGET.as_secs_f64() * FINE_TETS_PER_S) as usize);
            for k in 0..6 {
                if frac < 1.0 && (merge == 0.0 || k == 0) {
                    start = (start * 0.5 * cap as f64 / est as f64).max(1.0 / 8.0);
                }
                let left = Effort { budget: eff.budget.saturating_sub(t0.elapsed()), ..eff };
                match run_with(pm, body, case, mat, probes, left, false, start, 2.0, frac, merge, None, field.as_deref_mut()) {
                    Ok(mut o) => {
                        if merge > 0.0 {
                            o.notes.push("the smallest facets, where its curved faces meet, were merged for this run: a peak in such a corner may be higher".into());
                        }
                        o.notes.push(format!(
                            "fine FEA meshed the inside rounds and holes as coarsely as the build does (two elements to a quarter turn, curved onto the exact faces) and started from a coarser mesh: as asked, its first mesh would need about {} tetrahedra, more than the {} it may have",
                            crate::digest::thousands(n as f64),
                            crate::digest::thousands(cap as f64)
                        ));
                        return Ok(o);
                    }
                    Err(Failed::Msg(m)) => return Err(m),
                    Err(Failed::NoLayer) => return Err("FEA could not run".into()),
                    Err(Failed::TooBig(n2, _, f)) => {
                        // the small facets set the count, not the start (each try now
                        // places the mesh's points, seconds): no use going on
                        let stuck = n2 as f64 > 0.9 * est as f64;
                        est = n2;
                        (faces, thin) = f;
                        if frac == 1.0 {
                            break;
                        }
                        if est < least.0 {
                            least = (est, start, merge);
                        }
                        let stuck = stuck || start <= 1.0 / 8.0;
                        if k == 4 || stuck && merge > 0.0 {
                            if eff.short || least.0 > whole || plainer_with(pm, case, &faces).contains("`ignore: [") {
                                break;
                            }
                            (est, start, merge) = least;
                            frac = 1.0;
                        } else if stuck {
                            merge = 0.1;
                        }
                    }
                }
            }
            let why = match faces.len() {
                0 => String::new(),
                _ if thin => ": its walls are thin for its size".into(),
                _ => format!(
                    ": the small facets of {} need elements about as small all along them",
                    faces.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(" and ")
                ),
            };
            Err(format!(
                "FEA would need about {} tetrahedra for `{}` even with its curved faces faceted coarser and a coarse start, more than the {} a fine run may have{why}; {}",
                crate::digest::thousands(est as f64),
                pm.name,
                crate::digest::thousands(if eff.short { 0.6 * whole as f64 } else { whole as f64 }),
                plainer_with(pm, case, &faces)
            ))
        }
    }
}

/// The faces whose facets are narrowest, finer than `h` / 4 (they set the element size
/// around them), as `part.feature.role`, most such facets first; at most two.
fn fine_faces(pm: &crate::PartModel, body: &Body, mesh: &ploceus_kernel::Mesh, h: f64) -> (Vec<String>, bool) {
    // only curved faces (a flat face's long thin triangles are not what costs)
    let mut normal: HashMap<usize, (Vec3, bool)> = HashMap::new();
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let p = t.map(|k| mesh.positions[k as usize]);
        let Some(n) = (p[1] - p[0]).cross(p[2] - p[0]).try_normalized() else { continue };
        let e = normal.entry(f.ix()).or_insert((n, false));
        if e.0.dot(n) < 0.9998 {
            e.1 = true;
        }
    }
    let mut count: HashMap<usize, usize> = HashMap::new();
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        if !normal.get(&f.ix()).is_some_and(|x| x.1) {
            continue;
        }
        let p = t.map(|k| mesh.positions[k as usize]);
        let l = (0..3).map(|k| (p[(k + 1) % 3] - p[k]).length()).fold(0.0, f64::max);
        let width = (p[1] - p[0]).cross(p[2] - p[0]).length() / l.max(1e-300);
        if width < h / 4.0 {
            *count.entry(f.ix()).or_default() += 1;
        }
    }
    // (A few small facets on a part that is thin all over are not what costs.)
    let thin = 3 * count.values().sum::<usize>() < mesh.triangles.len();
    let mut v: Vec<(usize, usize)> = count.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut out: Vec<String> = Vec::new();
    for (f, _) in v {
        if let Some(face) = body.faces.get(f) {
            let name = format!("{}.{}.{}", pm.name, face.tag.feature, face.tag.role);
            if !out.contains(&name) {
                out.push(name);
            }
        }
        if out.len() == 2 {
            break;
        }
    }
    (out, thin)
}

/// The face of `body` nearest `p` on its tessellation, as `part.feature.role`.
fn face_at(pm: &crate::PartModel, body: &Body, mesh: &ploceus_kernel::Mesh, p: [f64; 3]) -> Option<String> {
    let q = v3(p[0], p[1], p[2]);
    let mut best: Option<(f64, usize)> = None;
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let c = t.map(|k| {
            let p = mesh.positions[k as usize];
            [p.x, p.y, p.z]
        });
        let on = ploceus_sim::tetmesh::closest_on_tri(p, c[0], c[1], c[2]);
        let d = (v3(on[0], on[1], on[2]) - q).length();
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, f.ix()));
        }
    }
    let tag = &body.faces.get(best?.1)?.tag;
    Some(format!("{}.{}.{}", pm.name, tag.feature, tag.role))
}

/// The line that spreads point load `l` over the face it rests on, when that face is local to
/// the point: its middle no farther from the point than a fifth of the way to the nearest held
/// face (else the line would move the load, and the bending it makes, a long way: then the
/// note says to model the pad it rests on instead). Keeps the load's direction and the rest of
/// its line.
fn spread_line(pm: &crate::PartModel, body: &Body, mesh: &ploceus_kernel::Mesh, problem: &FeaProblem, l: &crate::loads::Load) -> Option<String> {
    let p = l.point;
    let face = face_at(pm, body, mesh, [p.x, p.y, p.z])?;
    let fi = mesh.tri_face.iter().zip(&mesh.triangles).find_map(|(f, _)| {
        let tag = &body.faces.get(f.ix())?.tag;
        (format!("{}.{}.{}", pm.name, tag.feature, tag.role) == face).then_some(f.ix())
    })?;
    let corners = |t: &[u32; 3]| t.map(|k| mesh.positions[k as usize]);
    let (mut area, mut mid) = (0.0, Vec3::ZERO);
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        if f.ix() == fi {
            let c = corners(t);
            let a = (c[1] - c[0]).cross(c[2] - c[0]).length() / 2.0;
            area += a;
            mid += (c[0] + c[1] + c[2]) * (a / 3.0);
        }
    }
    if area <= 0.0 {
        return None;
    }
    let mid = mid * (1.0 / area);
    let held = problem
        .supports
        .iter()
        .flat_map(|s| s.triangles.iter())
        .map(|&t| {
            let c = problem.triangles[t as usize].map(|k| problem.vertices[k as usize]);
            let q = ploceus_sim::tetmesh::closest_on_tri([p.x, p.y, p.z], c[0], c[1], c[2]);
            (v3(q[0], q[1], q[2]) - p).length()
        })
        .fold(f64::INFINITY, f64::min);
    if (mid - p).length() > 0.2 * held {
        return Some(format!(
            " (spreading it with `on {face}` would move it {} mm, to that face's middle: give the pad it rests on a face of its own and load that)",
            g(((mid - p).length() * 10.0).round() / 10.0)
        ));
    }
    // `load 300 g at {x: 1, y: 2, z: 3} toward -y` -> `load 300 g on <face> toward -y`
    let (head, rest) = l.text.split_once(" at ")?;
    let rest = rest.trim_start();
    let tail = if rest.starts_with('{') { rest.find('}').map(|i| &rest[i + 1..])? } else { rest.find(' ').map(|i| &rest[i..]).unwrap_or("") };
    // (`at {…} on winch toward +x` names the part already: the face says it.)
    let part = face.split('.').next().unwrap_or(&face);
    let tail = tail.trim().strip_prefix("on ").and_then(|t| t.trim_start().strip_prefix(part)).filter(|t| t.is_empty() || t.starts_with(' ')).unwrap_or(tail);
    Some(format!(": `{} on {face}{}`", head.trim(), tail.trim_end()))
}

#[allow(clippy::too_many_arguments)]
/// What to do about features too fine for the mesh: leave them out of the check, unless the
/// loads or supports are on them or the part starts from them. (Nor the hollow of a part: without
/// it the part is another one, far stronger.)
fn plainer_with(pm: &crate::PartModel, case: &LoadCase, faces: &[String]) -> String {
    let used = |f: &str| case.supports.iter().map(|s| (&s.part, &s.faces)).chain(case.loads.iter().filter_map(|l| Some((&l.part, l.faces.as_ref()?)))).any(|(p, x)| *p == pm.name && x.names.iter().any(|n| n.split('.').next().is_some_and(|n| crate::value::split_copy(n).0 == f)));
    let mut out: Vec<&str> = faces.iter().filter_map(|f| f.split('.').nth(1)).filter(|f| pm.features.first().is_none_or(|x| x.name != **f) && !used(f)).collect();
    out.dedup();
    let whole = pm.features.last().and_then(|f| f.volume).unwrap_or(0.0);
    let much = |f: &str| pm.features.iter().position(|x| x.name == f).is_some_and(|k| k > 0 && pm.features[k].volume.zip(pm.features[k - 1].volume).is_some_and(|(a, b)| (a - b).abs() > 0.1 * whole));
    let (large, out): (Vec<&str>, Vec<&str>) = out.into_iter().partition(|f| much(f));
    if let (Some(f), true) = (large.first(), out.is_empty()) {
        return format!("`{f}` is too much of the part to leave out, so its strength is not to be had this way: go by a plain stand-in, a part of its own with the same walls and no curves (a box or tube), loaded alike");
    }
    if out.is_empty() {
        return "a larger radius there (wider facets), or a chamfer, meshes far coarser".into();
    }
    format!("if what they do is not what is being checked, leave them out of it: `ignore: [{}]` in the check's brackets; or give them a larger radius", out.join(", "))
}

/// Whether a part held by nothing but what it `rests` on stands there: the loads press it on, and
/// their line meets the ground within its feet. An error when it would tip over.
fn stands(pm: &crate::PartModel, case: &LoadCase) -> Result<bool, Failed> {
    let feet: Vec<&crate::loads::Support> = case.supports.iter().filter(|s| s.part == pm.name).collect();
    let Some(first) = feet.first() else { return Ok(false) };
    let n = first.faces.normal;
    if n.length() < 0.5 || feet.iter().any(|s| s.faces.normal.dot(n) < 0.99) {
        return Ok(false);
    }
    // Force, and moment about the feet's middle.
    let o = first.faces.centroid;
    let (mut f, mut m) = (Vec3::ZERO, Vec3::ZERO);
    let mut add = |force: Vec3, at: Vec3| {
        f = f + force;
        m = m + (at - o).cross(force);
    };
    for l in case.loads.iter().filter(|l| l.part == pm.name) {
        match (l.kind, &l.faces) {
            (LoadKind::Torque, _) => {}
            (_, Some(p)) if l.spread => add(l.resultant(), p.centroid),
            _ => add(l.resultant(), l.point),
        }
    }
    if let Some(g) = &case.gravity {
        g.parts.iter().filter(|p| p.0 == pm.name).for_each(|p| add(g.accel * p.1, p.2));
    }
    for l in case.loads.iter().filter(|l| l.part == pm.name && l.kind == LoadKind::Torque) {
        m = m + l.direction * l.magnitude;
    }
    let down = f.dot(n);
    if down <= 1e-9 {
        return Ok(false);
    }
    // Where the whole push goes through the ground.
    let at = o + n.cross(m) * (1.0 / down);
    let at = at - n * (at - o).dot(n);
    let side = if n.x.abs() < 0.9 { n.cross(Vec3::X).normalized() } else { n.cross(Vec3::Y).normalized() };
    let up = n.cross(side);
    // Inside the feet's hull: in every direction some foot reaches further.
    let tips = (0..36).any(|k| {
        let a = k as f64 * std::f64::consts::TAU / 36.0;
        let d = side * a.dcos() + up * a.dsin();
        let reach = feet.iter().flat_map(|s| s.faces.triangles.iter().flatten()).map(|p| (*p - o).dot(d)).fold(f64::NEG_INFINITY, f64::max);
        (at - o).dot(d) > reach
    });
    if tips {
        return Err(Failed::Msg(format!("`{}` tips over in case {}: its loads pass outside what it `rests` on, so add what holds it (`fixed` on its screws), or give it a wider foot", pm.name, case.name)));
    }
    Ok(true)
}

/// A part's own mesh with what holds it and pushes on it, as the solvers take them.
struct Given {
    mesh: ploceus_kernel::Mesh,
    vertices: Vec<[f64; 3]>,
    triangles: Vec<[u32; 3]>,
    supports: Vec<Support>,
    loads: Vec<Load>,
    /// What cannot be given to a solver, said.
    skipped: Vec<String>,
    /// Of all that, the loads as their pattern.
    h: Hash,
    /// The power of two they are ([`pattern`]).
    load: f64,
}

/// A part's faces in triangles for the solvers, for elements of about `h0`.
fn faceted(body: &Body, inside: MeshParams, volume: f64, h0: f64) -> ploceus_kernel::Mesh {
    let mesh = ploceus_kernel::tessellate_for_analysis(body, &inside, &MeshParams { chord_tol: inside.chord_tol.max(0.35), max_angle: 1.6 }, h0);
    // (Coarse facets leave out a little of a round part. More than that is no mesh of this part.)
    if (mesh.volume() - volume).abs() > 0.1 * volume { ploceus_kernel::tessellate(body, &MeshParams { chord_tol: 0.1, max_angle: 0.4 }) } else { mesh }
}

/// `merge`: the sides of facets merged away, as a share of `h0` (0: only the next to nothing ones).
fn given(pm: &crate::PartModel, body: &Body, case: &LoadCase, mut mesh: ploceus_kernel::Mesh, h0: f64, merge: f64) -> Given {
    // The ends of the stretches held or pushed on (`within`) become edges of the mesh.
    let patches = case.supports.iter().filter(|s| s.part == pm.name).map(|s| &s.faces).chain(case.loads.iter().filter(|l| l.part == pm.name).filter_map(|l| l.faces.as_ref()));
    for f in patches {
        crate::loads::cut_mesh(&mut mesh, &f.within);
    }
    ploceus_kernel::tidy(&mut mesh, if merge > 0.0 { merge * h0 } else { (0.02 * h0).clamp(0.01, 0.1) }, 1e-3);
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        let mut n: HashMap<usize, usize> = HashMap::new();
        mesh.tri_face.iter().for_each(|f| *n.entry(f.ix()).or_default() += 1);
        let mut n: Vec<_> = n.into_iter().collect();
        n.sort_by_key(|x| (std::cmp::Reverse(x.1), x.0));
        let most: Vec<String> = n.iter().take(8).map(|&(f, k)| format!("{}.{} {k}", body.faces[f].tag.feature, body.faces[f].tag.role)).collect();
        eprintln!("  faces of `{}` at h0 {h0:.2}: {} triangles, {}", pm.name, mesh.triangles.len(), most.join(", "));
    }
    let vertices: Vec<[f64; 3]> = mesh.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
    let triangles = mesh.triangles.clone();
    // The triangles of a patch: those of its faces, in its stretch.
    let tris_of = |f: &crate::loads::FacePatch| -> Vec<u32> {
        let mut faces = f.face_of.clone();
        faces.dedup();
        let mid = |i: usize| {
            let [a, b, c] = mesh.triangles[i].map(|k| mesh.positions[k as usize]);
            (a + b + c) * (1.0 / 3.0)
        };
        mesh.tri_face.iter().enumerate().filter(|(i, g)| faces.contains(&g.ix()) && (f.within.is_empty() || crate::loads::in_stretch(mid(*i), &f.within))).map(|(i, _)| i as u32).collect()
    };
    let mut h = Hash::new();
    // 2: peaks under point loads and within one element of sharp edges are filtered anew.
    // 3: a point load keeps the patch of its first mesh as the mesh refines.
    // 4: the schedule no longer depends on the clock (results kept by 3 may have been cut
    //    short by a busy machine).
    // 7: what pulls the layers apart at a clamp's rim is judged like the peak there.
    // 8: loads are kept by their pattern (`pattern`), the answer scaled to them.
    // 16: wood and sheets are judged each way without what spikes at corners and rims.
    // 9: a force across a bore presses on the half it pushes against, not all round.
    // 17: a solve stops at a residual a hundred times as large.
    h.bytes(b"ploceus fea 17");
    let load = pattern(pm, case);
    for p in &mesh.positions {
        h.v(*p);
    }
    for t in &triangles {
        for i in t {
            h.bytes(&i.to_le_bytes());
        }
    }
    let mut supports = Vec::new();
    for s in case.supports.iter().filter(|s| s.part == pm.name) {
        let tris = tris_of(&s.faces);
        h.bytes(if s.pushes { b"rests 3" as &[u8] } else { b"fixed" });
        for t in &tris {
            h.bytes(&t.to_le_bytes());
        }
        supports.push(if s.pushes { Support::pushes(&s.what, tris) } else { Support::fixed(&s.what, tris) });
    }
    let mut loads = Vec::new();
    let mut skipped = Vec::new();
    for l in case.loads.iter().filter(|l| l.part == pm.name) {
        let p3 = |v: Vec3| [v.x, v.y, v.z];
        match (l.kind, &l.faces) {
            (LoadKind::Force, Some(f)) if l.spread => {
                h.bytes(b"force");
                h.v(l.direction * (l.magnitude / load));
                let tris = tris_of(f);
                for t in &tris {
                    h.bytes(&t.to_le_bytes());
                }
                loads.push(Load::force(&l.what, tris, p3(l.direction * l.magnitude)));
            }
            (LoadKind::Force, _) => {
                h.bytes(b"point");
                h.v(l.point);
                h.v(l.direction * (l.magnitude / load));
                loads.push(Load::point(&l.what, p3(l.point), p3(l.direction * l.magnitude)));
            }
            (LoadKind::Pressure, Some(f)) => {
                h.bytes(b"pressure");
                h.f(l.magnitude / load);
                let tris = tris_of(f);
                for t in &tris {
                    h.bytes(&t.to_le_bytes());
                }
                loads.push(Load::pressure(&l.what, tris, l.magnitude));
            }
            (LoadKind::Pressure, None) => skipped.push(format!("`{}` names no faces to press on", l.text)),
            (LoadKind::Torque, f) => {
                // At a point: over the face that is on.
                let tris = match f {
                    Some(f) => tris_of(f),
                    None => {
                        let off = |i: usize| {
                            let [a, b, c] = mesh.triangles[i].map(|k| mesh.positions[k as usize]);
                            (crate::loads::closest_on_triangle(l.point, a, b, c) - l.point).length()
                        };
                        let on = (0..mesh.triangles.len()).min_by(|&a, &b| off(a).total_cmp(&off(b))).map(|i| mesh.tri_face[i]);
                        (0..mesh.triangles.len()).filter(|&i| Some(mesh.tri_face[i]) == on).map(|i| i as u32).collect()
                    }
                };
                h.bytes(b"torque");
                h.v(l.direction * (l.magnitude / load));
                for t in &tris {
                    h.bytes(&t.to_le_bytes());
                }
                loads.push(Load::Torque { name: l.what.clone(), triangles: tris, torque: p3(l.direction * l.magnitude) });
            }
        }
    }
    if let Some(gv) = &case.gravity
        && gv.parts.iter().any(|p| p.0 == pm.name)
    {
        let a = gv.accel * (1.0 / ploceus_lang::units::G_MM);
        h.bytes(b"gravity");
        h.v(a * (1.0 / load));
        loads.push(Load::gravity([a.x, a.y, a.z]));
    }
    Given { mesh, vertices, triangles, supports, loads, skipped, h, load }
}

/// A part's material as the solvers take it.
fn elastic(mat: &SimMat) -> Elastic {
    let m = &mat.m;
    let density = m.density * 1000.0;
    if m.grain != Grain::Even {
        Elastic::transversely_isotropic(m.e_xy, m.poisson, m.e_z, m.nu_z(), m.g_z(), [mat.up.x, mat.up.y, mat.up.z], density)
    } else {
        Elastic::isotropic(m.e_xy, m.poisson, density)
    }
    .printed(mat.core)
}

/// A part under one load case, set up for the other studies ([`crate::studies`]): nothing says it
/// has to be held or loaded here.
pub(crate) struct Setting {
    pub problem: FeaProblem,
    /// Of everything in it: what is worked out from it is kept by this.
    pub key: (u64, u64),
    /// The body's face of each triangle.
    pub face_of: Vec<u32>,
    pub skipped: Vec<String>,
}

impl Setting {
    /// Its triangles on those faces.
    pub fn tris_of(&self, f: &crate::loads::FacePatch) -> Vec<u32> {
        let p = &self.problem;
        let mid = |i: usize| {
            let [a, b, c] = p.triangles[i].map(|k| { let v = p.vertices[k as usize]; v3(v[0], v[1], v[2]) });
            (a + b + c) * (1.0 / 3.0)
        };
        self.face_of.iter().enumerate().filter(|(i, g)| f.face_of.contains(&(**g as usize)) && (f.within.is_empty() || crate::loads::in_stretch(mid(*i), &f.within))).map(|(i, _)| i as u32).collect()
    }
}

/// A part under one load case, set up for a study.
///
/// `plain`: small rounds are one flat facet a quarter turn and elements may be twice as wide as a
/// wall is thick, for what is a matter of the whole part (how it rings) and not of the stress in it.
/// A round would otherwise take ten times the elements of all the rest.
pub(crate) fn setting(pm: &crate::PartModel, case: &LoadCase, mat: &SimMat, tets: usize, fine: bool, plain: bool, budget: Duration) -> Result<Setting, String> {
    let body = pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?;
    let volume = ploceus_kernel::mass::mass_props(body).volume.abs();
    let h0 = ploceus_sim::fea::auto_size(volume, tets);
    let inside = match (plain, fine) {
        (true, _) => MeshParams { chord_tol: 0.35, max_angle: 1.05 },
        (_, true) => MeshParams { chord_tol: 0.1, max_angle: 0.55 },
        _ => MeshParams { chord_tol: 0.2, max_angle: 0.8 },
    };
    // (A tube or a sheet of a frame, in one layer of elements: a tenth of what it takes as a solid.)
    let sheet = if plain { one_layer(body) } else { None };
    let mesh = match sheet {
        Some(_) => ploceus_kernel::tessellate(body, &MeshParams { chord_tol: 0.4, max_angle: 0.8 }),
        None => faceted(body, inside, volume, h0),
    };
    let Given { mesh, vertices, triangles, supports, loads, skipped, mut h, load } = given(pm, body, case, mesh, h0, 0.0);
    // (What they find does not grow with the loads: twice the loads is another run.)
    h.f(load);
    let material = elastic(mat);
    // (What it takes is not in the solve, but in what is said of it.)
    h.bytes(format!("{material:?} {tets} {fine} {plain} {mat:?}").as_bytes());
    let face_of: Vec<u32> = mesh.tri_face.iter().map(|f| f.0).collect();
    let surface = ploceus_sim::fea::SurfaceRef(std::sync::Arc::new(Faces {
        tri_face: face_of.clone(),
        surfaces: body.faces.iter().enumerate().map(|(i, _)| body.surface_of(ploceus_kernel::topo::FaceId(i as u32)).clone()).collect(),
    }));
    if sheet.is_some() {
        h.bytes(b"one layer");
    }
    let options = FeaOptions {
        budget,
        initial_tets: tets,
        adaptive: false,
        max_tets: if fine { 120_000 } else { 2 * BUILD_MAX_TETS },
        surface: Some(surface),
        walls: if plain { 2.0 } else { 1.0 },
        grade: if plain { 1.0 } else { 0.3 },
        size: sheet.map(|t| ploceus_sim::layer::size_for(volume, t, tets)),
        layer: sheet.map(|t| ploceus_sim::layer::Layer { side: skin(body, &mesh), t }),
        ..FeaOptions::default()
    };
    Ok(Setting { problem: FeaProblem { vertices, triangles, material, supports, loads, options }, key: (h.0, h.1), face_of, skipped })
}

/// The faces that make up the largest skin of a part: smooth from one to the next.
fn skin_faces(body: &Body, area: &[f64]) -> Vec<bool> {
    let mut on = vec![false; area.len()];
    let Some(first) = (0..area.len()).max_by(|&a, &b| area[a].total_cmp(&area[b]).then(b.cmp(&a))) else { return on };
    let mut todo = vec![first];
    on[first] = true;
    while let Some(f) = todo.pop() {
        for e in body.edges_of_face(ploceus_kernel::topo::FaceId(f as u32)) {
            if !ploceus_kernel::edge_is_smooth(body, e) {
                continue;
            }
            for g in body.edge_faces(e) {
                if !std::mem::replace(&mut on[g.ix()], true) {
                    todo.push(g.ix());
                }
            }
        }
    }
    on
}

fn face_areas(body: &Body, mesh: &ploceus_kernel::Mesh) -> Vec<f64> {
    let mut area = vec![0.0; body.faces.len()];
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let [a, b, c] = t.map(|k| mesh.positions[k as usize]);
        area[f.ix()] += 0.5 * (b - a).cross(c - a).length();
    }
    area
}

/// That skin's triangles.
fn skin(body: &Body, mesh: &ploceus_kernel::Mesh) -> Vec<u32> {
    let on = skin_faces(body, &face_areas(body, mesh));
    mesh.tri_face.iter().enumerate().filter(|(_, f)| on[f.ix()]).map(|(i, _)| i as u32).collect()
}

/// How thick a part is that is as thick all over (sheet, bent or flat, or a thin shell), where it
/// is too thin for its size to be meshed as a solid within the build's budget.
fn one_layer(body: &Body) -> Option<f64> {
    let mesh = ploceus_kernel::tessellate(body, &MeshParams { chord_tol: 0.2, max_angle: 0.4 });
    let volume = mesh.volume().abs();
    let area = face_areas(body, &mesh);
    let on = skin_faces(body, &area);
    let one: f64 = area.iter().zip(&on).filter(|x| *x.1).map(|x| x.0).sum();
    // Two skins and little else.
    let about = volume / one.max(1e-9);
    if 2.0 * one < 0.7 * area.iter().sum::<f64>() || ploceus_sim::layer::as_solid(volume, about) <= BUILD_MAX_TETS {
        return None;
    }
    // Under its larger triangles, how far it is to the other side.
    let corners = |t: usize| mesh.triangles[t].map(|k| mesh.positions[k as usize]);
    let size = |t: usize| { let [a, b, c] = corners(t); (b - a).cross(c - a).length() };
    let mut large: Vec<usize> = (0..mesh.triangles.len()).filter(|&t| on[mesh.tri_face[t].ix()]).collect();
    large.sort_by(|&a, &b| size(b).total_cmp(&size(a)).then(a.cmp(&b)));
    let mut deep: Vec<f64> = large
        .iter()
        .take(15)
        .filter_map(|&t| {
            let [a, b, c] = corners(t);
            let n = (b - a).cross(c - a).try_normalized()?;
            let p = a * 0.41 + b * 0.33 + c * 0.26;
            (0..mesh.triangles.len())
                .filter_map(|k| {
                    let [a, b, c] = corners(k);
                    let m = (b - a).cross(c - a);
                    let along = m.dot(n);
                    if k == t || along >= -1e-12 {
                        return None;
                    }
                    let d = (p - a).dot(m) / along;
                    let q = p - n * d;
                    let inside = [(a, b), (b, c), (c, a)].iter().all(|(u, v)| (*v - *u).cross(q - *u).dot(m) >= 0.0);
                    (d > 1e-6 && inside).then_some(d)
                })
                .min_by(f64::total_cmp)
        })
        .collect();
    deep.sort_by(f64::total_cmp);
    let t = *deep.get(deep.len() / 2)?;
    // (A bend has more of it outside than in.)
    ((about / t - 1.0).abs() < 0.12).then_some(t)
}

#[allow(clippy::too_many_arguments)]
fn run_with(pm: &crate::PartModel, body: &Body, case: &LoadCase, mat: &SimMat, probes: &[Vec3], eff: Effort, fine_facets: bool, start: f64, walls: f64, cap_frac: f64, merge: f64, layer: Option<f64>, field: Option<&mut Option<ploceus_sim::fea::FeaResult>>) -> Result<FeaOut, Failed> {
    // Curved faces in near-equilateral triangles (fine: inside rounds and holes four to a
    // quarter turn), no longer than the first mesh's elements: a small round then sets small
    // elements only near it, not in strips all along it. The elements are curved onto the
    // exact faces, so the facets' own chord error is not the model's: the build's coarse run
    // takes inside rounds at two to a quarter turn, and convex rounds (outward only, no
    // stress raisers) take one.
    let initial_tets = ((if eff.fine { 15_000.0 } else { 2_500.0 }) * start) as usize;
    let volume = ploceus_kernel::mass::mass_props(body).volume.abs();
    // (Of a sheet: enough to answer well already.)
    let h0 = match layer {
        Some(t) => ploceus_sim::layer::size_for(volume, t, if eff.fine { 5_000 } else { 3_000 }),
        None => ploceus_sim::fea::auto_size(volume, initial_tets),
    };
    let mesh = match layer {
        // (Facets as long as a bend: its elements may be too, it does not curve that way.)
        Some(_) => ploceus_kernel::tessellate(body, &MeshParams { chord_tol: 0.3, max_angle: 0.55 }),
        None => faceted(body, if eff.fine && fine_facets { MeshParams { chord_tol: 0.02, max_angle: 0.4 } } else { MeshParams { chord_tol: 0.2, max_angle: 0.8 } }, volume, h0),
    };
    let Given { mesh, vertices, triangles, supports, loads, skipped, mut h, load } = given(pm, body, case, mesh, h0, merge);
    if supports.iter().all(|s| s.kind == ploceus_sim::fea::SupportKind::Pushes) && !stands(pm, case)? {
        return Err(Failed::Msg(format!("nothing holds `{}` in case {}{}", pm.name, case.name, if supports.is_empty() { "" } else { ": `rests` only pushes back, and the loads do not press it on there, so add what holds it: `fixed` on its screw holes or seats; or, where weight and friction hold it, the load that presses it down, in this case too" })));
    }
    if loads.is_empty() {
        return Err(Failed::Msg(if skipped.is_empty() {
            format!("nothing loads `{}` in case {}", pm.name, case.name)
        } else {
            skipped.join("; ")
        }));
    }
    let material = elastic(mat);
    h.bytes(format!("{material:?}").as_bytes());
    // A first mesh past this is started coarser (`run_fine_or_coarser`), and then taken as it
    // comes: what only pushes back is solved for several times over, until what it touches is
    // settled, and a run nobody asked for has a quarter of the time.
    let pushes = supports.iter().any(|s| s.kind == ploceus_sim::fea::SupportKind::Pushes);
    let share = if start < 1.0 { 1.0 } else { (if pushes { 0.4 } else { 1.0 }) * (if eff.short { 0.3 } else { 1.0 }) };
    // (One layer of elements has far fewer unknowns to a corner than a solid has; what only pushes
    // back takes several rounds of it.)
    let rate = match layer { Some(_) if !pushes => 4.5 * FINE_TETS_PER_S, Some(_) => 2.0 * FINE_TETS_PER_S, None => FINE_TETS_PER_S };
    // A buckling run shares the budget: the static solve first, the eigenvalues in what is left.
    let options = FeaOptions {
        budget: if eff.buckling { eff.budget.mul_f64(0.4) } else { eff.budget },
        initial_tets,
        adaptive: true,
        max_refinements: if eff.fine { 4 } else if layer.is_some() { 2 } else { 1 },
        // A part so thin for its size that its first mesh is past this cannot be solved inside
        // the build's budget (meshing alone would overrun it): refused, with `fine: true`.
        max_tets: if eff.fine && layer.is_some() { LAYER_MAX_TETS } else if eff.fine { FeaOptions::default().max_tets } else if layer.is_some() { 2 * BUILD_MAX_TETS } else { BUILD_MAX_TETS },
        size: layer.map(|_| h0),
        layer: layer.map(|t| ploceus_sim::layer::Layer { side: skin(body, &mesh), t }),
        work_tets: work_tets(eff),
        first_max_tets: eff.fine.then(|| (cap_frac * share * super::FINE_BUDGET.as_secs_f64() * rate).max(BUILD_MAX_TETS as f64) as usize),
        walls,
        // A refinement out of time answers with the first mesh, labelled (not cached).
        first_mesh_on_timeout: super::first_mesh_answers(),
        ..FeaOptions::default()
    };
    h.bytes(format!("{} {} {} {} {}", options.initial_tets, options.max_refinements, eff.fine, eff.buckling, options.work_tets).as_bytes());
    if let Some(t) = layer {
        h.bytes(b"one layer 2");
        h.f(t);
    }
    if eff.buckling {
        h.bytes(b"buckling 2");
    }
    if walls != 1.0 {
        h.bytes(b"walls");
        h.f(walls);
    }
    if fine_facets != eff.fine {
        h.bytes(b"coarse facets");
    }
    // v2: a probe outside the material is NaN, not 0 (older cached runs said 0 there).
    h.bytes(b"probes v2");
    // elements curved onto the exact faces; the p-multigrid solver
    h.bytes(b"curved 2");
    for p in probes {
        h.bytes(b"probe");
        h.v(*p);
    }
    let key = h.key();
    let file = cache_dir().map(|d| d.join(format!("{key:032x}.fea")));
    let known = || -> Option<FeaOut> {
        if let Some(o) = MEMO.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned() {
            let mut ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
            let new = !ploceus_kernel::par::is_spare() && ahead.iter().position(|k| *k == key).map(|i| ahead.swap_remove(i)).is_some();
            return FeaOut { cached: !new, ..o }.at_load(load);
        }
        let o = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| decode(&t))?;
        MEMO.lock().unwrap_or_else(|e| e.into_inner()).insert(key, o.clone());
        FeaOut { cached: true, ..o }.at_load(load)
    };
    if eff.cache_only {
        return known().ok_or_else(|| Failed::Msg(NOT_CACHED.into()));
    }
    let kept = field.is_none();
    // How long a run without a result must be let to give one (`None`: it may in the same time).
    let stopped = std::cell::Cell::new(Some(Duration::MAX));
    let work = || -> Result<FeaOut, Failed> {
        let mut problem = FeaProblem { vertices, triangles, material, supports, loads, options };
        // Quadratic elements curved onto the part's exact faces.
        problem.options.surface = Some(ploceus_sim::fea::SurfaceRef(std::sync::Arc::new(Faces {
            tri_face: mesh.tri_face.iter().map(|f| f.0).collect(),
            surfaces: body.faces.iter().enumerate().map(|(i, _)| body.surface_of(ploceus_kernel::topo::FaceId(i as u32)).clone()).collect(),
        })));
        let t0 = std::time::Instant::now();
        let clock = ploceus_sim::budget::CpuClock::start();
        let r = ploceus_sim::fea::solve(&problem);
        if matches!(r, Err(ploceus_sim::fea::FeaError::OutOfTime { .. } | ploceus_sim::fea::FeaError::Mesh(ploceus_sim::tetmesh::MeshError::Budget { .. }))) {
            // (Where processor time is limited there is none to try the same again, busy or not.)
            stopped.set((clock.used().busy() == Some(false) || super::processor_limited()).then_some(eff.budget));
        }
        // What to do about a run out of time: a longer run, which is there for the asking.
        let longer = if eff.fine { super::short_of_processor() } else { format!("; {LONGER}") };
        let r = r.map_err(|e| {
            use ploceus_sim::fea::FeaError;
            use ploceus_sim::tetmesh::MeshError;
            match &e {
                FeaError::EmptySet { .. } | FeaError::Mesh(MeshError::NotConforming { .. } | MeshError::TooManyElements { .. }) if layer.is_some() => return Failed::NoLayer,
                FeaError::Mesh(MeshError::TooManyElements { estimated, cap, .. }) if eff.fine => {
                    let h0 = ploceus_sim::fea::auto_size(ploceus_sim::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs(), problem.options.initial_tets);
                    return Failed::TooBig(*estimated, *cap, fine_faces(pm, body, &mesh, h0));
                }
                FeaError::OutOfTime { .. } => {
                    return Failed::Msg(format!("FEA of `{}` {e}{longer}", pm.name));
                }
                // The build's run out of time meshing: the same, with how busy the machine was.
                FeaError::Mesh(MeshError::Budget { .. }) if !eff.fine => {
                    let t = FeaError::OutOfTime { stage: format!("meshing: {e}"), budget: eff.budget, used: Some(clock.used()) };
                    return Failed::Msg(format!("FEA of `{}` {t}{longer}", pm.name));
                }
                // Out of time on the surface: name the face the mesher was stuck on.
                FeaError::Mesh(MeshError::Budget { at, .. }) => {
                    let face = at.and_then(|p| face_at(pm, body, &mesh, p));
                    return Failed::Msg(format!(
                        "FEA of `{}` did not finish within its budget ({} s: {e}){}; {}",
                        pm.name,
                        g(eff.budget.as_secs_f64()),
                        face.as_ref().map(|f| format!(": the mesher was still fitting the facets of `{f}`")).unwrap_or_default(),
                        plainer_with(pm, case, face.as_slice())
                    ));
                }
                _ => {}
            }
            let e = e.to_string();
            Failed::Msg(if !eff.fine && e.contains("tetrahedra") {
                format!("FEA would need more than {} tetrahedra (the part is thin for its size), past what solves in the build's budget; ask for it with `fine: true` on the check ({e})", crate::digest::thousands(BUILD_MAX_TETS as f64))
            } else {
                format!("FEA could not run: {e}")
            })
        })?;
        // The first mesh's solve stopped at its iteration limit (a run out of time is refused by
        // the solver): stopped near its end (residual 1e-2) is close, far from it is not an
        // approximation of anything.
        if r.stats.cg_residual > ploceus_sim::fea::USABLE_RESIDUAL {
            return Err(Failed::Msg(format!(
                "FEA's solver did not converge on the first mesh ({} tetrahedra, residual {:.1e}), so it has no reliable answer{}",
                crate::digest::thousands(r.stats.tets as f64),
                r.stats.cg_residual,
                if eff.fine { "" } else { "; ask for it with `fine: true` on the check" }
            )));
        }
        let pv = |p: [f64; 3]| v3(p[0], p[1], p[2]);
        let (vm, vm_at, sharp) = match r.max_von_mises_away_from_sharp_edges {
            Some(a) if r.singular_peak || a.value < r.max_von_mises.value * 0.999 => (a.value, pv(a.at), Some((r.max_von_mises.value, pv(r.max_von_mises.at)))),
            _ => (r.max_von_mises.value, pv(r.max_von_mises.at), None),
        };
        // A mesh with an element squeezed flat gives no stress at all: that is no result, not a
        // part that breaks.
        if !vm.is_finite() || !r.max_displacement.value.is_finite() {
            let face = face_at(pm, body, &mesh, [vm_at.x, vm_at.y, vm_at.z]).map(|f| format!(" at `{f}`")).unwrap_or_default();
            return Err(Failed::Msg(format!(
                "FEA of `{}` has no usable result: its mesh came out with an element squeezed flat{face} (faces that meet at a very shallow angle, or nearly touch); move or blend one of them a little{}",
                pm.name,
                if eff.fine { "" } else { ", or ask for `fine: true` on the check" }
            )));
        }
        // A peak under a point load is its own case: not an edge to round, a load to spread.
        let mut load_note = None;
        if let Some(name) = &r.peak_under_point_load {
            let l = case.loads.iter().find(|l| l.part == pm.name && &l.what == name && !l.spread);
            let spread = l.and_then(|l| spread_line(pm, body, &mesh, &problem, l));
            load_note = Some(format!(
                "the peak is under the point load at {}: FEA spreads a point load over a patch {} in radius (about one element of its first mesh), so the stress there ({} MPa) is set by that patch, not by the part; to judge the stress where the load bears, spread it over the face or pad it rests on{}",
                super::fmt_pt(l.map(|l| l.point).unwrap_or(vm_at)),
                r.point_load_radius.map(|r| format!("{} mm", g((r * 10.0).round() / 10.0))).unwrap_or_else(|| "about one element".into()),
                g(r.max_von_mises.value),
                spread.unwrap_or_default()
            ));
        }
        // The direction of the largest principal stress near the peak, for its strength.
        let vm_dir = r
            .stress_at([vm_at.x, vm_at.y, vm_at.z])
            .map(|s| principal_dir(&s))
            .unwrap_or(Vec3::X);
        let disp_at = pv(r.max_displacement.at);
        let disp_dir = r.displacement_at([disp_at.x, disp_at.y, disp_at.z]).map(pv).and_then(|d| d.try_normalized()).unwrap_or(Vec3::ZERO);
        // A point not in the material (a face's middle over a slot or a gap) has no displacement of
        // its own: NaN, so the check answers with the peak and says why, never 0.
        let probes_out = probes.iter().map(|p| (*p, r.displacement_at([p.x, p.y, p.z]).map(pv).unwrap_or(v3(f64::NAN, f64::NAN, f64::NAN)))).collect();
        let mut notes: Vec<String> = r.notes.iter().filter(|n| !n.contains("is under the point load") && !n.contains("the peak von Mises stress")).cloned().collect();
        notes.extend(load_note);
        notes.extend(skipped);
        let ways = matches!(mat.m.grain, Grain::Along | Grain::Sheet).then(|| {
            ploceus_sim::fea::most_of_parts(&problem, &r, &|s| mat.parts_of(s)).map(|p| (p.value, pv(p.at)))
        });
        let mut out = FeaOut {
            ways,
            max_disp: r.max_displacement.value,
            disp_at,
            disp_dir,
            vm,
            vm_at,
            vm_dir,
            sharp_peak: sharp,
            layer_tension: r.max_layer_tension.filter(|_| mat.parts_across()).map(|p| (p.value, pv(p.at))),
            tets: r.stats.tets,
            ms: 0.0,
            converged: r.converged,
            budget_hit: r.budget_exhausted,
            notes,
            probes: probes_out,
            buckling: None,
            cached: false,
            first_mesh: r.first_mesh_only.clone().map(|st| (st, r.error_estimate)),
            one_mesh: r.budget_exhausted && r.stats.refinements == 0,
            load,
        };
        if let Some(slot) = field {
            *slot = Some(r);
            return Ok(out);
        }
        let mut settled = true;
        if eff.buckling {
            let left = eff.budget.saturating_sub(t0.elapsed()).max(Duration::from_millis(200));
            let opts = ploceus_sim::buckling::BucklingOptions { budget: Some(left), ..Default::default() };
            match ploceus_sim::buckling::buckling(&problem, &opts) {
                // An eigen solve cut short overestimates the factor (the unsafe side): only a
                // converged one answers.
                Ok(b) if b.converged => {
                    out.buckling = b.factors.first().copied().or(Some(f64::INFINITY));
                    out.notes.extend(b.notes);
                }
                Ok(b) => {
                    settled = false;
                    out.notes.push(format!("FEA buckling did not converge (Lanczos stopped after {} steps), so it gives no factor; ask for it with `fine: true` on the check", b.lanczos_steps));
                }
                Err(e) => {
                    settled = false;
                    out.notes.push(format!("buckling could not run: {e}"));
                }
            }
        }
        out.ms = t0.elapsed().as_secs_f64() * 1e3;
        // The first mesh standing in for a refinement out of time: not kept, so a build with the
        // time to refine gives the refined answer.
        if out.first_mesh.is_some() {
            return Ok(out);
        }
        // Nor a buckling answer that ran out of time ahead of the build, where it shared the cores.
        if ploceus_kernel::par::is_spare() && !settled {
            return Ok(out);
        }
        if ploceus_kernel::par::is_spare() {
            AHEAD.lock().unwrap_or_else(|e| e.into_inner()).push(key);
        }
        MEMO.lock().unwrap_or_else(|e| e.into_inner()).insert(key, out.clone());
        // A run the budget cut short is kept too (it says so): builds stay fast, and `fine: true`
        // asks for the full run.
        if let Some(f) = &file {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(f, encode(&out));
        }
        Ok(out)
    };
    if !kept {
        return work();
    }
    // (Asked for by several checks at once, or begun ahead of the build: solved once.)
    let failed = || refused(key, &pm.name, eff.budget).map(|why| Err(Failed::Msg(why)));
    let work = || {
        let r = work();
        if let (Err(Failed::Msg(why)), Some(within)) = (&r, stopped.get()) {
            OUT.lock().unwrap_or_else(|e| e.into_inner()).push(Refused { key, part: pm.name.clone(), within, why: why.clone() });
        }
        r
    };
    DOING.once(((key >> 64) as u64, key as u64), || known().map(Ok).or_else(failed), work)
}

/// The part's faces behind its FEA tessellation, for curving elements onto them.
struct Faces {
    tri_face: Vec<u32>,
    surfaces: Vec<ploceus_geom::Surface>,
}

impl ploceus_sim::fea::SurfaceSnap for Faces {
    fn face_of(&self, tri: u32) -> u32 {
        self.tri_face.get(tri as usize).copied().unwrap_or(u32::MAX)
    }
    fn project(&self, face: u32, p: [f64; 3]) -> Option<[f64; 3]> {
        let s = self.surfaces.get(face as usize)?;
        let uv = s.project(v3(p[0], p[1], p[2]));
        let q = s.eval(uv.x, uv.y);
        Some([q.x, q.y, q.z])
    }
    fn smooth(&self, a: u32, b: u32, p: [f64; 3]) -> bool {
        let way = |f: u32| {
            let s = self.surfaces.get(f as usize)?;
            let uv = s.project(v3(p[0], p[1], p[2]));
            Some(s.normal(uv.x, uv.y))
        };
        // (Which way round a face's own normal goes is not said.)
        way(a).zip(way(b)).is_some_and(|(a, b)| a.dot(b).abs() > 0.97)
    }
}

pub(crate) fn principal_dir(s: &[f64; 6]) -> Vec3 {
    // Voigt [xx, yy, zz, yz, xz, xy]: power iteration on the stress tensor shifted to make the
    // largest-magnitude principal stress dominant.
    let m = [[s[0], s[5], s[4]], [s[5], s[1], s[3]], [s[4], s[3], s[2]]];
    let mut x = v3(1.0, 0.7, 0.3);
    const STEPS: usize = 60;
    for k in 1..=STEPS {
        let y = v3(m[0][0] * x.x + m[0][1] * x.y + m[0][2] * x.z, m[1][0] * x.x + m[1][1] * x.y + m[1][2] * x.z, m[2][0] * x.x + m[2][1] * x.y + m[2][2] * x.z);
        match y.try_normalized() {
            // (Settled to the last bit, or turning over each time: the rest only does the same.)
            Some(n) if n == x => return n,
            Some(n) if n == -x => return if (STEPS - k) % 2 == 0 { n } else { x },
            Some(n) => x = n,
            None => return Vec3::X,
        }
    }
    x
}

fn encode(o: &FeaOut) -> String {
    let v = |p: Vec3| format!("{} {} {}", p.x, p.y, p.z);
    let mut s = String::from("ploceus-fea 2\n");
    s += &format!("disp {} {} {}\n", o.max_disp, v(o.disp_at), v(o.disp_dir));
    s += &format!("vm {} {} {}\n", o.vm, v(o.vm_at), v(o.vm_dir));
    if let Some((x, p)) = o.sharp_peak {
        s += &format!("sharp {x} {}\n", v(p));
    }
    if let Some((x, p)) = o.layer_tension {
        s += &format!("layer {x} {}\n", v(p));
    }
    if let Some(w) = o.ways {
        s += &format!("ways {}\n", w.map(|(x, p)| format!("{x} {}", v(p))).join(" "));
    }
    s += &format!("run {} {} {} {} {}\n", o.tets, o.ms, o.converged, o.budget_hit, o.one_mesh);
    s += &format!("load {}\n", o.load);
    if let Some(b) = o.buckling {
        s += &format!("buckling {b}\n");
    }
    for (p, d) in &o.probes {
        s += &format!("probe {} {}\n", v(*p), v(*d));
    }
    for n in &o.notes {
        s += &format!("note {}\n", n.replace('\n', " "));
    }
    s
}

fn decode(t: &str) -> Option<FeaOut> {
    let mut lines = t.lines();
    if lines.next()? != "ploceus-fea 2" {
        return None;
    }
    let mut o = FeaOut::default();
    let mut seen = 0;
    for l in lines {
        let (k, rest) = l.split_once(' ')?;
        if k == "note" {
            // Earlier runs told loads that cancel out by their sum, next to nothing: many times
            // off, which no run is. To be solved again.
            let off = rest.strip_prefix("warning: reactions do not balance the loads (").and_then(|t| t.split('%').next()).and_then(|t| t.parse::<f64>().ok());
            if off.is_some_and(|off| off > 1e4) {
                return None;
            }
            o.notes.push(rest.to_string());
            continue;
        }
        let w: Vec<&str> = rest.split(' ').collect();
        let f = |i: usize| w.get(i).and_then(|x| x.parse::<f64>().ok());
        let p = |i: usize| Some(v3(f(i)?, f(i + 1)?, f(i + 2)?));
        match k {
            "disp" => {
                o.max_disp = f(0)?;
                o.disp_at = p(1)?;
                o.disp_dir = p(4)?;
                seen += 1;
            }
            "vm" => {
                o.vm = f(0)?;
                o.vm_at = p(1)?;
                o.vm_dir = p(4)?;
                seen += 1;
            }
            "sharp" => o.sharp_peak = Some((f(0)?, p(1)?)),
            "layer" => o.layer_tension = Some((f(0)?, p(1)?)),
            "ways" => o.ways = Some([(f(0)?, p(1)?), (f(4)?, p(5)?), (f(8)?, p(9)?)]),
            "run" => {
                o.tets = w.first()?.parse().ok()?;
                o.ms = f(1)?;
                o.converged = *w.get(2)? == "true";
                o.budget_hit = *w.get(3)? == "true";
                // (One kept before this was written down: it may have been.)
                o.one_mesh = w.get(4).map_or(o.budget_hit, |x| *x == "true");
                seen += 1;
            }
            "load" => o.load = f(0)?,
            "buckling" => o.buckling = Some(f(0)?),
            "probe" => o.probes.push((p(0)?, p(3)?)),
            _ => {}
        }
    }
    (seen == 3).then_some(o)
}

/// The FEA result as an answer for the checks and the digest.
pub(crate) fn answer(o: &FeaOut, mat: &SimMat) -> Answer {
    let yld = mat.yield_along(o.vm_dir);
    let mut safety = if o.vm > 0.0 { yld / o.vm } else { f64::INFINITY };
    let mut why = format!("against {} yield {} MPa in the peak's direction", mat.m.name, g(yld));
    if let Some((lt, _)) = o.layer_tension
        && lt > 0.0
        && mat.printed
        && mat.parts_across()
        && mat.m.tensile_z / lt < safety
    {
        safety = mat.m.tensile_z / lt;
        why = format!("against the layer bond: {} MPa of tension across the layers, {} holds {} MPa", g(lt), mat.m.name, g(mat.m.tensile_z));
    }
    // Wood and sheets give way whichever is nearest its limit, not where the stress is highest.
    if let Some(ways) = o.ways {
        let said = if mat.m.grain == Grain::Along { ["along the grain", "across the grain", "splitting along the grain"] } else { ["pulling its plies apart", "along the sheet", "its plies sliding over each other"] };
        let ((x, _), (h, said)) = ways.iter().zip(mat.holds_of().into_iter().zip(said)).min_by(|a, b| (a.1.0 / a.0.0.max(1e-12)).total_cmp(&(b.1.0 / b.0.0.max(1e-12)))).expect("three ways");
        safety = if *x > 0.0 { h / x } else { f64::INFINITY };
        why = format!("{said}: {} MPa, and {} holds {} MPa that way", g(*x), mat.m.name, g(h));
    }
    let mut notes = o.notes.clone();
    if let Some((x, p)) = o.sharp_peak {
        notes.push(format!("FEA's own peak, {} MPa at {}, is a spike at a sharp inside corner or a clamp's rim, with no finite value; judged by what the section there carries", g(x), super::fmt_pt(p)));
    }
    if o.budget_hit {
        notes.push("FEA stopped refining at its allowance of elements before the peak settled: these are from its last mesh, coarser than asked".into());
    }
    Answer {
        tier: match &o.first_mesh {
            Some((stage, err)) => format!(
                "FEA: {} quadratic tets, first mesh only, estimated error {}% (its refinement ran out of time {stage})",
                crate::digest::thousands(o.tets as f64),
                g((err * 100.0).round())
            ),
            None => format!(
                "FEA: {} quadratic tets{}",
                crate::digest::thousands(o.tets as f64),
                if o.cached { ", from the cache".to_string() } else { format!(", {} ms", g(o.ms.round())) }
            ),
        },
        first_mesh: o.first_mesh.as_ref().map(|f| f.1),
        one_mesh: o.one_mesh,
        settled: o.converged,
        holed: false,
        fea: true,
        max_defl: o.max_disp,
        defl_at: o.disp_at,
        defl_dir: o.disp_dir,
        stress: o.vm,
        stress_at: o.vm_at,
        stress_dir: o.vm_dir,
        layer_tension: o.layer_tension,
        safety,
        safety_why: why,
        assumptions: vec!["linear elastic, small deflection, quadratic tetrahedra curved onto the exact faces; held faces fully fixed; each part on its own".into()],
        notes,
        probe: Probe::Points(o.probes.clone()),
        buckling: o.buckling.map(|b| (b, if o.notes.iter().any(|n| n == ploceus_sim::buckling::PULLS) { "at least: the loads pull far more than they press".into() } else { "linear eigenvalue buckling (FEA)".into() })),
        corners: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A saved run that says a balanced load is astronomically out of balance is not used.
    #[test]
    fn a_saved_false_imbalance_is_solved_again() {
        let saved = |off: &str| format!("ploceus-fea 2\ndisp 1 0 0 0 0 0 1\nvm 1 0 0 0 0 0 1\nrun 10 1 true false\nnote warning: reactions do not balance the loads ({off}% off)\n");
        assert!(decode(&saved(&format!("8131{}.00", "0".repeat(296)))).is_none());
        assert_eq!(decode(&saved("2.50")).unwrap().notes.len(), 1);
    }

    /// A run out of time answers for the next check of that part, not of its twin (which has the
    /// same key), nor of a check that may take longer.
    #[test]
    fn a_refusal_is_for_its_own_part_and_time() {
        let key = 0x7e57_0000_1111_2222_3333_4444_5555_6666;
        let s = Duration::from_secs;
        OUT.lock().unwrap().push(Refused { key, part: "one".into(), within: s(2), why: "FEA of `one` ran out".into() });
        assert_eq!(refused(key, "one", s(2)).as_deref(), Some("FEA of `one` ran out"));
        assert!(refused(key, "one", s(1)).is_some());
        assert!(refused(key, "one", s(3)).is_none());
        assert!(refused(key, "two", s(2)).is_none());
        OUT.lock().unwrap().retain(|o| o.key != key);
    }

    #[test]
    fn a_direction_that_has_settled_is_where_sixty_steps_end() {
        let all = |s: &[f64; 6]| {
            let m = [v3(s[0], s[5], s[4]), v3(s[5], s[1], s[3]), v3(s[4], s[3], s[2])];
            (0..60).try_fold(v3(1.0, 0.7, 0.3), |x, _| v3(m[0].dot(x), m[1].dot(x), m[2].dot(x)).try_normalized()).unwrap_or(Vec3::X)
        };
        let mut x = 7u64;
        let mut next = || { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 40) as f64 / 8388608.0 - 1.0 };
        for k in 0..3000 {
            let mut s: [f64; 6] = std::array::from_fn(|_| 20.0 * next());
            // (Pulled one way only, pressed alike all round, and nothing at all.)
            if k % 5 == 0 { s[k % 6] *= 100.0 }
            if k % 7 == 0 { s = [s[0], s[0], s[0], 0.0, 0.0, 0.0] }
            if k % 11 == 0 { s = [0.0, 0.0, -s[2].abs(), 0.0, 0.0, 0.0] }
            let (a, b) = (principal_dir(&s), all(&s));
            assert!([a.x - b.x, a.y - b.y, a.z - b.z].iter().all(|d| *d == 0.0), "{s:?}: {a:?} {b:?}");
        }
    }

    #[test]
    fn a_result_survives_the_disk() {
        let o = FeaOut {
            max_disp: 0.25,
            disp_at: v3(1.0, 2.0, 3.0),
            disp_dir: v3(0.0, 0.0, -1.0),
            vm: 12.5,
            vm_at: v3(0.0, 1.0, 0.5),
            vm_dir: Vec3::X,
            sharp_peak: Some((40.0, v3(1.0, 1.0, 1.0))),
            layer_tension: None,
            ways: Some([(1.0, Vec3::X), (2.0, Vec3::Y), (0.5, Vec3::Z)]),
            tets: 4000,
            ms: 300.0,
            converged: true,
            budget_hit: false,
            notes: vec!["a note".into()],
            probes: vec![(v3(5.0, 0.0, 0.0), v3(0.0, 0.0, -0.1))],
            buckling: Some(3.5),
            cached: false,
            first_mesh: None,
            one_mesh: false,
            load: 64.0,
        };
        let d = decode(&encode(&o)).unwrap();
        assert_eq!(d.tets, 4000);
        assert_eq!(d.vm, 12.5);
        assert_eq!(d.ways, o.ways);
        assert_eq!(d.probes, o.probes);
        assert_eq!(d.sharp_peak, o.sharp_peak);
        assert_eq!(d.buckling, Some(3.5));
        assert_eq!(d.notes, o.notes);
        // Twice the loads: twice the stress, half the way to buckling, at the same place.
        let twice = d.clone().at_load(128.0).unwrap();
        assert_eq!((twice.max_disp, twice.vm, twice.vm_at, twice.buckling), (0.5, 25.0, o.vm_at, Some(1.75)));
        assert_eq!(twice.probes[0].1, v3(0.0, 0.0, -0.2));
        // (A note with a stress in it would no longer be true: solved again.)
        assert!(FeaOut { notes: vec!["40 MPa there".into()], ..d }.at_load(128.0).is_none());
        assert!(decode("ploceus-fea 2\nvm 1 2 3\n").is_none());
    }
}
