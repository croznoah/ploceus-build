//! FEA in the build (TODO 7.S3): the part's exact tessellation, a tetrahedral mesh, quadratic
//! elements, the load case's supports, forces, pressures and weight, solved on finer and finer
//! meshes until what the part is judged by settles.
//! Results are kept by a hash of everything the solve reads (the mesh, the loads, the material,
//! the options and the points asked about): in this process, and on disk (`~/.cache/ploceus/sim`,
//! or `PLOCEUS_SIM_CACHE`; `off` turns it off), so an unchanged part under unchanged loads is
//! never solved twice. The answer depends on the part and the loads, never on how busy the machine
//! is, how long it takes, or what limit it is held against. One that cannot run says why.

use super::{Answer, Probe, SimMat, UNSETTLED, g, unsure};
use crate::loads::{LoadCase, LoadKind};
use ploceus_geom::math::Math;
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::{Body, MeshParams};
use ploceus_sim::material::Grain;
use ploceus_sim::fea::{Elastic, FeaOptions, FeaProblem, Load, Support};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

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
    /// That is a round's or a hole's own, not the spike of a sharp edge or a clamp.
    pub spot: bool,
    /// It is what goes sideways through a spot the part is held at, over all of that.
    pub as_a_whole: bool,
    /// What counts of the stress after many loads, when that was asked.
    pub lasts: Option<(f64, Vec3, Vec3)>,
    pub layer_tension: Option<(f64, Vec3)>,
    /// Of one that is weaker some ways: the stress where it is nearest what it holds, where, and which way it
    /// pulls there. (Not always the peak: a little less, across the layers, breaks a print sooner.)
    pub weakest: Option<(f64, Vec3, Vec3)>,
    /// Of a material with a grain or plies: the most along that way, across it, and sliding along
    /// it, off the spikes, and where.
    pub ways: Option<[(f64, Vec3); 3]>,
    pub tets: usize,
    pub ms: f64,
    pub converged: bool,
    /// How much the last finer mesh changed what it is judged by, and how far it moves (`None`: no
    /// finer mesh was solved).
    pub changed: (Option<f64>, Option<f64>),
    /// The same of what repeated loads are judged by, and whether that settled.
    pub lasts_changed: Option<(f64, bool)>,
    pub notes: Vec<String>,
    /// Displacement at each point asked about.
    pub probes: Vec<(Vec3, Vec3)>,
    /// First buckling factor, when asked.
    pub buckling: Option<f64>,
    /// The same of the buckling factor.
    pub buckling_changed: Option<f64>,
    /// It is only the least it can be, or from a mesh nothing finer was tried against.
    pub buckling_least: bool,
    /// How much further it bends at half of what buckles it, and the stress that adds (see
    /// `BucklingResult::leans`).
    pub leans: ploceus_sim::buckling::Leans,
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
        // (Enough for what it was solved for is not enough for much more.)
        if self.buckling_least && self.buckling.is_some_and(|b| b / k < ENOUGH) {
            return None;
        }
        // (What was seen to stand under so much was not looked at under more.)
        if k > 1.0 && self.notes.iter().any(|n| n == STANDS) {
            return None;
        }
        // (Nor is what is roughly known where that far off it matters little.)
        if k > 1.0 && !self.buckling_least && self.buckling_changed == Some(LEAST_OFF) {
            return None;
        }
        Some(FeaOut {
            max_disp: self.max_disp * k,
            vm: self.vm * k,
            sharp_peak: self.sharp_peak.map(|(x, p)| (x * k, p)),
            lasts: self.lasts.map(|(x, p, way)| (x * k, p, way)),
            layer_tension: self.layer_tension.map(|(x, p)| (x * k, p)),
            weakest: self.weakest.map(|(x, p, way)| (x * k, p, way)),
            ways: self.ways.map(|w| w.map(|(x, p)| (x * k, p))),
            probes: self.probes.into_iter().map(|(p, d)| (p, d * k)).collect(),
            buckling: self.buckling.map(|b| b / k),
            leans: self.leans,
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

/// So many times what is on it, or what it holds by its stress alone, or more, and buckling has no say
/// in how far a part bends or how strong it is: how many times exactly is not looked for.
pub(crate) const ENOUGH: f64 = 20.0;
/// What is less stiff than this, MPa, is taken as rubber where it goes far.
pub(crate) const SOFT: f64 = 200.0;
/// How much something soft is squeezed where it takes its loads when it buckles, by the linear sum, from which on that is followed as it
/// squeezes. (What only bends is not, and goes where it bends to: the linear sum tells how near it is to folding. A post of
/// rubber 45 wide and 120 high comes to 2.9%: 301 N by the linear sum, and 344 followed.)
const SQUEEZED: f64 = 0.03;
/// What the answer says of a part so followed: that it went aside, or that it still stood as far as it was followed.
const FOLLOWED: &str = "buckling: it is soft and much squeezed by then, so it was followed as it is squeezed, as rubber";
const STANDS: &str = "buckling: followed as it is squeezed, as rubber, it still stands at so many times these loads; more was not looked at";
/// How many times as long buckling is looked for where the first look does not clear a part of it.
const LONGER: usize = 5;

pub(crate) const NOT_CACHED: &str = "not in the cache";

/// Elements the first mesh of a part aims for. (The next ones are finer where it matters.)
const START_TETS: usize = 15_000;
/// A sheet that takes more than this as a solid is meshed one element through.
const SHEET_TETS: usize = 100_000;
/// The most a first mesh may have: a surface that asks for more is faceted coarser.
const FIRST_TETS: usize = 300_000;

static MEMO: LazyLock<Mutex<HashMap<u128, FeaOut>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// What gave no result, ahead of the build or in it, for good, and what to say. It would again, for every
/// check that asks.
static OUT: Mutex<Vec<Refused>> = Mutex::new(Vec::new());

struct Refused {
    key: u128,
    /// What is said names the part, and two parts of one shape have one key.
    part: String,
    why: String,
}

/// What is known to be said of a run on `part`, if it gives no result.
fn refused(key: u128, part: &str) -> Option<String> {
    OUT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|o| o.key == key && o.part == part).map(|o| o.why.clone())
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
    begin();
}

/// Held by every test that calls [`set_cache_dir`] or [`clear_memo`]: the integration tests share one
/// process, so they take turns here.
pub fn test_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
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
#[derive(Clone)]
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

/// What is asked of a run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Effort {
    /// Also how many times these loads buckle it, exactly where that is under so many.
    pub enough: Option<f64>,
    /// And that for its own sake; else no closer than it takes to say what the loads do to it.
    pub exactly: bool,
    /// Also what counts of its stress after so many loads.
    pub cycles: Option<f64>,
    /// Answer from the cache only (never solve now).
    pub cache_only: bool,
}

/// Why a run gave no result: a message for the digest, or a first mesh past what one may have with
/// this surface, so a coarser surface may be tried.
enum Failed {
    Msg(String),
    /// The first mesh's estimated tetrahedra, and the faces whose small facets need the small
    /// elements; and whether it is thin all over instead.
    TooBig(usize, (Vec<String>, bool)),
    /// Not of one thickness all over after all ([`one_layer`]).
    NoLayer,
}

/// Solve part `pm` under `case`, or say why it cannot be solved.
pub(crate) fn run(pm: &crate::PartModel, body: &Body, case: &LoadCase, mat: &SimMat, probes: &[Vec3], eff: Effort) -> Result<FeaOut, String> {
    run_or_coarser(pm, body, case, mat, probes, eff, None)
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
    /// It counts by the highest stress of each load, not by how far that swings.
    pub peak: bool,
    /// The load goes as far back the other way, not just off.
    pub reversed: bool,
}

/// `None` for a material with no such data.
pub fn endurance(model: &crate::Model, part: &str, case: &str, cycles: f64, reversed: bool) -> Option<Endurance> {
    let pm = model.parts.iter().find(|p| p.name == part)?;
    let m = material(model, pm).ok()?.in_room(model.loads.iter().find(|c| c.name == case).and_then(|c| c.room.as_ref()));
    m.m.fatigue.is_some().then(|| Endurance { swing: ploceus_sim::fatigue::allowed_amplitude(&m.m, cycles, 0.0), breaks: m.m.tensile_xy, peak: m.m.fatigue.is_some_and(|f| f.peak), reversed })
}

impl Endurance {
    /// How much of it a spot stressed to `stress` MPa uses, where the material is `holds` as
    /// strong as along its layers: one over what `fatigue(part)` says of that spot.
    pub fn used(&self, stress: f64, holds: f64) -> f64 {
        let (swing, mean) = if self.reversed || self.peak { (stress, 0.0) } else { (stress / 2.0, stress / 2.0) };
        swing / (self.swing * holds) + mean / (self.breaks * holds)
    }
}

/// The stress each node of a solve counts with where the load comes and goes, MPa: what `fatigue(part)` goes by, and
/// beside a held edge or in a groove more than the von Mises stress.
pub fn tires(r: &ploceus_sim::fea::FeaResult) -> Vec<f32> {
    r.stress.iter().map(|s| ploceus_sim::fea::tires(s) as f32).collect()
}

/// How strong the material is the way each node of a solve is most stressed, of its strength along
/// the layers.
pub fn holds(model: &crate::Model, part: &str, r: &ploceus_sim::fea::FeaResult) -> Option<Vec<f32>> {
    let pm = model.parts.iter().find(|p| p.name == part)?;
    let m = material(model, pm).ok()?;
    Some(ploceus_kernel::par::each(64, r.stress.len(), |i| (m.takes(&r.stress[i], r.von_mises[i]) / m.m.yield_xy) as f32))
}

/// A solve whole, as the app shows it: the summary caches omit nodal values.
struct Whole {
    r: ploceus_sim::fea::FeaResult,
    out: FeaOut,
}

/// Those the checks made, where they are asked for ([`keep_whole`]).
static WHOLE: crate::kept::Kept<Whole> = crate::kept::Kept::large(48, |w| w.r.bytes());
static KEEPS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From now on what the checks of this process solve is kept whole, for [`field`]: for an app that
/// shows it afterwards. (A command has no use for it, and it is large.)
pub fn keep_whole() {
    KEEPS.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn keeps() -> bool {
    KEEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// One case for interactive inspection: as a check solved it where that was kept, else solved here.
/// (The build caches are left as they are.)
pub fn field(model: &crate::Model, part: &str, case: &str) -> Result<ploceus_sim::fea::FeaResult, String> {
    let pm = model.parts.iter().find(|p| p.name == part).ok_or("Part unavailable")?;
    let body = pm.body.as_ref().ok_or("Part did not build")?;
    let case = model.loads.iter().find(|c| c.name == case).ok_or("Load case unavailable")?;
    let mat = material(model, pm)?.in_room(case.room.as_ref());
    let mut result = None;
    let out = run_or_coarser(pm, body, case, &mat, &[], Effort { enough: None, exactly: false, cycles: None, cache_only: false }, Some(&mut result))?;
    let mut field = result.ok_or("Missing nodal results")?;
    field.notes = out.notes;
    if let Some(n) = super::mat::inside_note(pm, &mat) {
        field.notes.push(format!("Taken as printed with {n}."));
    }
    field.notes.push(format!("{} {}.", mat.name, mat.lies));
    field.notes.extend(mat.warmed.as_ref().map(|w| format!("{}.", w.1)));
    Ok(field)
}

/// How a part is meshed first.
#[derive(Clone, Copy)]
struct Start {
    /// Small rounds four facets to a quarter turn, or two. (Curved onto the exact faces, either way.)
    fine_facets: bool,
    /// The elements to aim for, of [`START_TETS`].
    of: f64,
    /// The most an element may be across, in thicknesses of the wall it is in.
    walls: f64,
    most: usize,
    /// One element through, this thick.
    layer: Option<f64>,
}

fn run_or_coarser(pm: &crate::PartModel, body: &Body, case: &LoadCase, mat: &SimMat, probes: &[Vec3], eff: Effort, mut field: Option<&mut Option<ploceus_sim::fea::FeaResult>>) -> Result<FeaOut, String> {
    let _doing = ploceus_kernel::times::doing(|| format!("strength of `{}` in load case {}", pm.name, case.name));
    let _running = (!eff.cache_only).then(|| crate::running::start(&pm.name, "safety_factor", &case.name));
    let mut start = Start { fine_facets: true, of: 1.0, walls: 1.0, most: FIRST_TETS, layer: None };
    if let Some(t) = one_layer(body, SHEET_TETS) {
        match run_with(pm, body, case, mat, probes, eff, Start { fine_facets: false, layer: Some(t), ..start }, field.as_deref_mut()) {
            Ok(o) => return Ok(o),
            Err(Failed::Msg(m)) if m != NOT_CACHED => return Err(m),
            Err(_) => {}
        }
    }
    // A part whose small rounds are faceted finely (a 0.8 mm fillet in 0.16 mm strips) may need more
    // elements to start with than there is room for: facet the curved faces coarser instead, let
    // elements be wider than thin walls are thick, and aim for fewer. The meshes after it are finer
    // where the stress needs them, and whether that settles is looked at all the same.
    let mut said = None;
    for _ in 0..5 {
        match run_with(pm, body, case, mat, probes, eff, start, field.as_deref_mut()) {
            Ok(o) => return Ok(o),
            Err(Failed::Msg(m)) => return Err(m),
            Err(Failed::NoLayer) => return Err("FEA could not run".into()),
            Err(Failed::TooBig(n, faces)) => {
                // (The small facets set the count, not the start: no use going on.)
                let stuck = said.as_ref().is_some_and(|(was, _): &(usize, _)| n as f64 > 0.9 * *was as f64 && start.of < 1.0);
                said = Some((n, faces));
                if stuck || start.of <= 1.0 / 8.0 {
                    break;
                }
                start = Start { fine_facets: false, walls: 2.0, most: ploceus_sim::fea::MOST_TETS / 2, of: if start.fine_facets { 1.0 } else { 0.5 * start.of }, layer: None };
            }
        }
    }
    let (n, (faces, thin)) = said.expect("it was too big");
    let why = match faces.len() {
        0 => String::new(),
        _ if thin => ": its walls are thin for its size".into(),
        _ => format!(": the small facets of {} need elements about as small all along them", faces.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(" and ")),
    };
    Err(format!(
        "FEA would need about {} tetrahedra for `{}` to start with, more than the {} there is room for{why}; {}",
        crate::digest::thousands(n as f64),
        pm.name,
        crate::digest::thousands((ploceus_sim::fea::MOST_TETS / 2) as f64),
        plainer_with(pm, case, &faces)
    ))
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
    /// Of all that, the loads as their pattern.
    h: Hash,
    /// The power of two they are ([`pattern`]).
    load: f64,
}

/// What every solve has to have got right before anything passes by it: the part as large as it is,
/// all that pushes on it in this case on it and nothing else, the equations solved, and (`alone`: not
/// held by other parts) what holds it pushing back as hard. `volume`: the part's own, mm3.
pub(crate) fn sound(part: &str, case: &LoadCase, r: &ploceus_sim::fea::FeaResult, volume: f64, alone: bool) -> Result<(), String> {
    let no = |why: String| Err(format!("not proven: the solve of `{part}` in case {} is not sound, as {why}; this is a fault of the solver, not of the design", case.name));
    let meshed = r.mesh.volume();
    if (meshed - volume).abs() > 0.02 * volume {
        return no(format!("its mesh has {} mm³ of the part's {}", g(meshed), g(volume)));
    }
    // How it is pushed as a whole, and turned about its middle.
    let (lo, hi) = r.mesh.nodes.iter().fold((v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(v3(p[0], p[1], p[2])), hi.max(v3(p[0], p[1], p[2]))));
    let mid = (lo + hi) * 0.5;
    let (mut turn, mut twist) = (Vec3::ZERO, 0.0);
    let (mut all, mut size, mut slack) = (Vec3::ZERO, 0.0, 0.0);
    for l in case.loads.iter().filter(|l| l.part == part) {
        match (l.kind, &l.faces) {
            (LoadKind::Force, _) => {
                all += l.resultant();
                size += l.magnitude.abs();
                turn += (l.faces.as_ref().filter(|_| l.spread).map_or(l.point, |f| f.centroid) - mid).cross(l.resultant());
            }
            (LoadKind::Torque, _) => {
                turn += l.direction * l.magnitude;
                twist += l.magnitude.abs();
            }
            (LoadKind::Pressure, Some(f)) => {
                all += l.resultant();
                // (A round face's facets look a little other ways than it does.)
                size += f.area * l.magnitude.abs();
                turn += f.triangles.iter().zip(&f.areas).zip(&f.normals).fold(Vec3::ZERO, |t, ((c, a), n)| t + ((c[0] + c[1] + c[2]) * (1.0 / 3.0) - mid).cross(*n * (-a * l.magnitude)));
                slack += 0.02 * f.area * l.magnitude.abs();
            }
            (LoadKind::Pressure, None) => {}
        }
    }
    if let Some((_, mass, at, _)) = case.gravity.as_ref().and_then(|gv| gv.parts.iter().find(|p| p.0 == part)) {
        let by = case.gravity.as_ref().map_or(Vec3::ZERO, |gv| gv.accel) * *mass;
        all += by;
        turn += (*at - mid).cross(by);
        size += by.length();
        slack += 0.02 * by.length();
    }
    let on = r.applied_total;
    let off = (v3(on[0], on[1], on[2]) - all).length();
    if off > 0.01 * size + slack + 1e-9 {
        return no(format!("{} N push on it there and {} N in the design", g(v3(on[0], on[1], on[2]).length()), g(all.length())));
    }
    // (Where on a face it presses, a pin in its hole, is known less well than how hard.)
    let on = v3(r.applied_turn[0], r.applied_turn[1], r.applied_turn[2]) - mid.cross(v3(on[0], on[1], on[2]));
    if (on - turn).length() > 0.02 * twist + 0.03 * size * (hi - lo).length() + 1e-9 {
        return no(format!("it is turned there by {} N·mm and by {} in the design", g(on.length()), g(turn.length())));
    }
    if alone && let Some(why) = r.unsound() {
        return no(why);
    }
    Ok(())
}

/// How finely a round face is given that presses on another part's: thirty-five flats all round. (With
/// nine or so, a pin rode on the corners of its hole, on other ones on every mesh, and what the hole took
/// at its worst spot went up and down by a tenth to a half. By the angle: as good at any size.)
const ROUND: f64 = 0.18;

/// A part's faces in triangles for the solvers, for elements of about `h0`. `meets`: the faces that press
/// on another part's round ones.
fn faceted(body: &Body, inside: MeshParams, volume: f64, h0: f64, meets: &[bool]) -> ploceus_kernel::Mesh {
    let within = |tol: f64| ploceus_kernel::tessellate_for_contact(body, &inside, &MeshParams { chord_tol: tol, max_angle: 1.6 }, h0, meets, &MeshParams { chord_tol: tol.min(inside.chord_tol), max_angle: ROUND.min(inside.max_angle) });
    let most = inside.chord_tol.max(0.35);
    let mut mesh = within(most);
    // (A thin tube given as ten flats is off the round by a sixth of its wall: elements finer than that
    // folded as they were bent onto it, all of them stayed flat, and a tenth of the tube was gone. What
    // loses next to nothing stays as it is.)
    if (mesh.volume() - volume).abs() > 0.005 * volume {
        let area: f64 = mesh.triangles.iter().map(|t| { let [a, b, c] = t.map(|i| mesh.positions[i as usize]); 0.5 * (b - a).cross(c - a).length() }).sum();
        let least = (0.05 * 2.0 * volume / area.max(1e-9)).max(0.02);
        if least < 0.8 * most {
            mesh = within(least);
        }
    }
    // (Coarse facets leave out a little of a round part. More than that is no mesh of this part.)
    if (mesh.volume() - volume).abs() > 0.1 * volume { ploceus_kernel::tessellate(body, &MeshParams { chord_tol: 0.1, max_angle: 0.4 }) } else { mesh }
}

/// `merge`: the sides of facets merged away, as a share of `h0` (0: only the next to nothing ones).
fn given(pm: &crate::PartModel, body: &Body, case: &LoadCase, mut mesh: ploceus_kernel::Mesh, h0: f64, merge: f64) -> Result<Given, String> {
    // The ends of the stretches held or pushed on (`within`) become edges of the mesh.
    let patches = case.supports.iter().filter(|s| s.part == pm.name).map(|s| &s.faces).chain(case.loads.iter().filter(|l| l.part == pm.name).filter_map(|l| l.faces.as_ref()));
    for f in patches {
        f.cut(&mut mesh);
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
        let mid = |i: usize| {
            let [a, b, c] = mesh.triangles[i].map(|k| mesh.positions[k as usize]);
            (a + b + c) * (1.0 / 3.0)
        };
        let on: std::collections::HashSet<usize> = f.face_of.iter().copied().collect();
        mesh.tri_face.iter().enumerate().filter(|(i, g)| on.contains(&g.ix()) && f.has(g.ix(), mid(*i))).map(|(i, _)| i as u32).collect()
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
            (LoadKind::Force, of) => {
                h.bytes(b"point");
                h.v(l.point);
                h.v(l.direction * (l.magnitude / load));
                // (The middle of a face may be in the air: then it goes on what of that face is round it, and on nothing else.)
                let over = of.as_ref().filter(|f| (f.nearest(l.point) - l.point).length() > 1e-3).map(&tris_of).unwrap_or_default();
                for t in &over {
                    h.bytes(&t.to_le_bytes());
                }
                loads.push(Load::Point { name: l.what.clone(), point: p3(l.point), force: p3(l.direction * l.magnitude), radius: None, over });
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
            // (Never solved without it: that would be another case.)
            (LoadKind::Pressure, None) => return Err(format!("`{}` names no faces to press on", l.text)),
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
    Ok(Given { mesh, vertices, triangles, supports, loads, h, load })
}

/// A part's material as the solvers take it.
fn elastic(mat: &SimMat) -> Elastic {
    let m = &mat.m;
    let density = m.density * 1000.0;
    if m.grain != Grain::Even {
        let e = Elastic::transversely_isotropic(m.e_xy, m.poisson, m.e_z, m.nu_z(), m.g_z(), [mat.up.x, mat.up.y, mat.up.z], density);
        match (m.g_plane, mat.plies) {
            (Some(g), Some(way)) => e.laid(g, [way.x, way.y, way.z]),
            _ => e,
        }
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
}

impl Setting {
    /// Its triangles on those faces.
    pub fn tris_of(&self, f: &crate::loads::FacePatch) -> Vec<u32> {
        let p = &self.problem;
        let mid = |i: usize| {
            let [a, b, c] = p.triangles[i].map(|k| { let v = p.vertices[k as usize]; v3(v[0], v[1], v[2]) });
            (a + b + c) * (1.0 / 3.0)
        };
        let on: std::collections::HashSet<usize> = f.face_of.iter().copied().collect();
        self.face_of.iter().enumerate().filter(|(i, g)| on.contains(&(**g as usize)) && f.has(**g as usize, mid(*i))).map(|(i, _)| i as u32).collect()
    }
}

/// Of the ways a material with a grain or plies is stressed, the one nearest what it holds: how many
/// times over it holds, where, and what to say of it.
pub(crate) fn weakest_way(mat: &SimMat, ways: &[(f64, Vec3); 3]) -> (f64, Vec3, String) {
    let said = if mat.m.grain == Grain::Along { ["along the grain", "across the grain", "splitting along the grain"] } else { ["pulling its plies apart", "along the sheet", "its plies sliding over each other"] };
    let ((x, at), (h, said)) = ways.iter().zip(mat.holds_of().into_iter().zip(said)).min_by(|a, b| (a.1.0 / a.0.0.max(1e-12)).total_cmp(&(b.1.0 / b.0.0.max(1e-12)))).expect("three ways");
    let sheared = if said == "along the sheet" { mat.m.shear_plane.map(|s| format!(" (shear within it counted {} times, as it holds {} MPa of that)", g(mat.m.yield_xy / s), g(s))) } else { None };
    (if *x > 0.0 { h / x } else { f64::INFINITY }, *at, format!("{said}{}: {} MPa, and {} holds {} MPa that way", sheared.unwrap_or_default(), g(*x), mat.m.name, g(h)))
}

/// How deep the material that breaks is, in words.
fn depth_text(mat: &SimMat) -> String {
    mat.m.carries(mat.printed).map_or("the wall".into(), |d| format!("{} mm of {}, or the wall where that is thinner", g(d), mat.m.name))
}

/// What a material takes, for telling which figure of a solve decides ([`FeaOptions::takes`]).
fn takes_of(mat: &SimMat) -> [f64; 5] {
    let [a, b, c] = mat.holds_of();
    [mat.m.yield_xy, if mat.printed && mat.parts_across() { mat.m.tensile_z } else { f64::INFINITY }, a, b, c]
}

/// How much of its best a print holds where it is stressed so ([`FeaOptions::weak`]).
fn weak_of(mat: &SimMat) -> Option<ploceus_sim::fea::WeakRef> {
    let m = mat.clone();
    (mat.m.grain == Grain::Layers).then(|| ploceus_sim::fea::WeakRef(std::sync::Arc::new(move |s: &[f64; 6]| m.yield_along(principal_dir(s)) / m.m.yield_xy)))
}

/// Where a print is nearest what it holds: the stress there, where, and which way it pulls.
pub(crate) fn weakest(mat: &SimMat, r: &ploceus_sim::fea::FeaResult) -> Option<(f64, Vec3, Vec3)> {
    let (p, s) = r.weakest?;
    let dir = principal_dir(&s);
    Some((p.value * mat.yield_along(dir) / mat.m.yield_xy, v3(p.at[0], p.at[1], p.at[2]), dir))
}

/// By how much of themselves its stress and how far it moves may still be off, from what the last finer mesh
/// changed of them.
pub(crate) fn may_be_off(converged: bool, changed: (Option<f64>, Option<f64>)) -> (Option<f64>, Option<f64>) {
    if converged { changed } else { (changed.0.map(unsure), changed.1.map(|c| if c <= 0.03 { 3.0 * c } else { unsure(c) })) }
}

/// By how much of itself a strength may still be off where two spots take turns at deciding it, mesh by mesh: what it comes
/// to with ten times the highest stress that any spot of the part shows, spikes too, in the way the material is weakest.
/// (The stress at a sharp corner or a held rim goes with the root of how small the elements are, or slower: ten times is
/// a mesh a hundred times as fine. So what holds even that holds, whichever spot it is.)
fn at_worst(mat: &SimMat, o: &FeaOut, safety: f64) -> f64 {
    let highest = [o.sharp_peak.map(|p| p.0), Some(o.vm), o.layer_tension.map(|t| t.0), o.ways.map(|w| w.iter().fold(0.0, |a: f64, x| a.max(x.0)))].into_iter().flatten().fold(0.0, f64::max);
    let holds = takes_of(mat).into_iter().chain(mat.printed.then_some(mat.m.tensile_z)).filter(|x| *x > 0.0).fold(f64::INFINITY, f64::min);
    let least = holds / (10.0 * highest);
    if safety.is_finite() && least.is_finite() && least > 0.0 { (safety / least - 1.0).max(0.5) } else { UNSETTLED }
}

/// A part under one load case, set up for a study.
///
/// `plain`: small rounds are one flat facet a quarter turn and elements may be twice as wide as a
/// wall is thick, for what is a matter of the whole part (how it rings) and not of the stress in it.
/// A round would otherwise take ten times the elements of all the rest.
/// `meets`: its faces that press on another part's round ones.
pub(crate) fn setting(pm: &crate::PartModel, case: &LoadCase, mat: &SimMat, tets: usize, plain: bool, meets: &[bool]) -> Result<Setting, String> {
    let body = pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?;
    let volume = ploceus_kernel::mass::mass_props(body).volume.abs();
    let h0 = ploceus_sim::fea::auto_size(volume, tets);
    let inside = if plain { MeshParams { chord_tol: 0.35, max_angle: 1.05 } } else { MeshParams { chord_tol: 0.1, max_angle: 0.55 } };
    // (A tube or a sheet of a frame, in one layer of elements: a tenth of what it takes as a solid.)
    let sheet = if plain { one_layer(body, START_TETS) } else { None };
    let mesh = match sheet {
        Some(_) => ploceus_kernel::tessellate(body, &MeshParams { chord_tol: 0.4, max_angle: 0.8 }),
        None => faceted(body, inside, volume, h0, meets),
    };
    let Given { mesh, vertices, triangles, supports, loads, mut h, load } = given(pm, body, case, mesh, h0, 0.0)?;
    // (What they find does not grow with the loads: twice the loads is another run.)
    h.f(load);
    let material = elastic(mat);
    // (What it takes is not in the solve, but in what is said of it.)
    h.bytes(format!("{material:?} {tets} {plain} {mat:?}").as_bytes());
    let face_of: Vec<u32> = mesh.tri_face.iter().map(|f| f.0).collect();
    let surface = ploceus_sim::fea::SurfaceRef(std::sync::Arc::new(Faces {
        tri_face: face_of.clone(),
        surfaces: body.faces.iter().enumerate().map(|(i, _)| body.surface_of(ploceus_kernel::topo::FaceId(i as u32)).clone()).collect(),
    }));
    if sheet.is_some() {
        h.bytes(b"one layer");
    }
    let options = FeaOptions {
        budget: super::within(),
        initial_tets: tets,
        adaptive: false,
        max_tets: ploceus_sim::fea::MOST_TETS / 2,
        takes: Some(takes_of(mat)),
        carries: mat.m.carries(mat.printed),
        carries_across: mat.m.carries_across(mat.printed),
        surface: Some(surface),
        walls: if plain { 2.0 } else { 1.0 },
        grade: if plain { 1.0 } else { 0.3 },
        size: sheet.map(|t| ploceus_sim::layer::size_for(volume, t, tets)),
        weak: weak_of(mat),
        layer: sheet.map(|t| ploceus_sim::layer::Layer { side: skin(body, &mesh), t }),
        ..FeaOptions::default()
    };
    Ok(Setting { problem: FeaProblem { vertices, triangles, material, supports, loads, options }, key: (h.0, h.1), face_of })
}

/// Whether a piece of a part that is joined to nothing is not held either, by the triangles of its surface and what holds
/// it: said at once. (Where it is a hair away from the rest, the elements between the two are without end.)
pub(crate) fn all_held(pm: &crate::PartModel, vertices: &[[f64; 3]], triangles: &[[u32; 3]], face_of: &[u32], supports: &[Support]) -> Result<(), String> {
    let mut up: Vec<u32> = Vec::new();
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    // (By place: a corner is given once for each face.)
    let mut at: HashMap<[u64; 3], u32> = HashMap::new();
    let ids: Vec<u32> = vertices
        .iter()
        .map(|p| {
            *at.entry(p.map(|x| (x + 0.0).to_bits())).or_insert_with(|| {
                up.push(up.len() as u32);
                up.len() as u32 - 1
            })
        })
        .collect();
    for t in triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2])] {
            let (a, b) = (root(&mut up, ids[a as usize]), root(&mut up, ids[b as usize]));
            up[a.max(b) as usize] = a.min(b);
        }
    }
    // Of each piece: what it encloses (a hollow less than nothing), whether it is held, and its first triangle.
    let mut of: std::collections::BTreeMap<u32, (f64, bool, usize)> = std::collections::BTreeMap::new();
    let mut piece = Vec::with_capacity(triangles.len());
    for (i, t) in triangles.iter().enumerate() {
        let r = root(&mut up, ids[t[0] as usize]);
        let [a, b, c] = t.map(|k| { let p = vertices[k as usize]; ploceus_geom::v3(p[0], p[1], p[2]) });
        of.entry(r).or_insert((0.0, false, i)).0 += a.dot(b.cross(c));
        piece.push(r);
    }
    if of.len() < 2 {
        return Ok(());
    }
    supports.iter().flat_map(|s| &s.triangles).for_each(|&t| of.get_mut(&piece[t as usize]).unwrap().1 = true);
    if !of.values().any(|p| p.1) {
        return Ok(());
    }
    let Some((_, _, i)) = of.values().find(|p| p.0 > 0.0 && !p.1) else { return Ok(()) };
    let named = pm.body.as_ref().and_then(|b| b.faces.get(face_of[*i] as usize)).map_or(String::new(), |f| format!("`{}` of ", f.tag.feature));
    Err(format!("{named}`{}` is joined to nothing (W0511) and nothing holds it, so what the loads do to it cannot be worked out: let it overlap the rest a little, or hold it too", pm.name))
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
/// takes more than `most` elements as a solid.
fn one_layer(body: &Body, most: usize) -> Option<f64> {
    let mesh = ploceus_kernel::tessellate(body, &MeshParams { chord_tol: 0.2, max_angle: 0.4 });
    let volume = mesh.volume().abs();
    let area = face_areas(body, &mesh);
    let on = skin_faces(body, &area);
    let one: f64 = area.iter().zip(&on).filter(|x| *x.1).map(|x| x.0).sum();
    // Two skins and little else.
    let about = volume / one.max(1e-9);
    if 2.0 * one < 0.7 * area.iter().sum::<f64>() || ploceus_sim::layer::as_solid(volume, about) <= most {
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
fn run_with(pm: &crate::PartModel, body: &Body, case: &LoadCase, mat: &SimMat, probes: &[Vec3], eff: Effort, start: Start, mut field: Option<&mut Option<ploceus_sim::fea::FeaResult>>) -> Result<FeaOut, Failed> {
    // Curved faces in near-equilateral triangles (inside rounds and holes four to a quarter turn), no
    // longer than the first mesh's elements: a small round then sets small elements only near it, not
    // in strips all along it. The elements are curved onto the exact faces, so the facets' own chord
    // error is not the model's; convex rounds (outward only, no stress raisers) take one.
    let Start { fine_facets, layer, .. } = start;
    let initial_tets = (START_TETS as f64 * start.of) as usize;
    let volume = ploceus_kernel::mass::mass_props(body).volume.abs();
    let h0 = match layer {
        Some(t) => ploceus_sim::layer::size_for(volume, t, 5_000),
        None => ploceus_sim::fea::auto_size(volume, initial_tets),
    };
    let mesh = match layer {
        // (Facets as long as a bend: its elements may be too, it does not curve that way.)
        Some(_) => ploceus_kernel::tessellate(body, &MeshParams { chord_tol: 0.3, max_angle: 0.55 }),
        None => faceted(body, if fine_facets { MeshParams { chord_tol: 0.02, max_angle: 0.4 } } else { MeshParams { chord_tol: 0.2, max_angle: 0.8 } }, volume, h0, &[]),
    };
    let Given { mesh, vertices, triangles, supports, loads, mut h, load } = given(pm, body, case, mesh, h0, 0.0).map_err(Failed::Msg)?;
    let face_of: Vec<u32> = mesh.tri_face.iter().map(|f| f.0).collect();
    all_held(pm, &vertices, &triangles, &face_of, &supports).map_err(Failed::Msg)?;
    if supports.iter().all(|s| s.kind == ploceus_sim::fea::SupportKind::Pushes) && !stands(pm, case)? {
        return Err(Failed::Msg(format!("nothing holds `{}` in case {}{}", pm.name, case.name, if supports.is_empty() { "" } else { ": `rests` only pushes back, and the loads do not press it on there, so add what holds it: `fixed` on its screw holes or seats; or, where weight and friction hold it, the load that presses it down, in this case too" })));
    }
    if loads.is_empty() {
        return Err(Failed::Msg(format!("nothing loads `{}` in case {}", pm.name, case.name)));
    }
    let material = elastic(mat);
    h.bytes(format!("{material:?}").as_bytes());
    let grain = mat.clone();
    let options = FeaOptions {
        budget: super::within(),
        initial_tets,
        size: layer.map(|_| h0),
        layer: layer.map(|t| ploceus_sim::layer::Layer { side: skin(body, &mesh), t }),
        first_max_tets: Some(start.most),
        walls: start.walls,
        parts: matches!(mat.m.grain, Grain::Along | Grain::Sheet).then(|| ploceus_sim::fea::PartsRef(std::sync::Arc::new(move |s: &[f64; 6]| grain.parts_of(s)))),
        weak: weak_of(mat),
        takes: Some(takes_of(mat)),
        carries: mat.m.carries(mat.printed),
        carries_across: mat.m.carries_across(mat.printed),
        lasts: eff.cycles.map(|n| mat.m.lasts(mat.printed, n)),
        ..FeaOptions::default()
    };
    h.bytes(b"by depth 3");
    for d in [options.carries, options.carries_across, options.lasts] {
        h.f(d.unwrap_or(-1.0));
    }
    // The solve itself, whatever else is asked of it.
    let mut own = h.clone();
    own.bytes(format!("whole 1 {} {} {} {} {fine_facets} {} {}", options.initial_tets, options.max_refinements, options.peak_tolerance, options.max_tets, start.walls, start.most).as_bytes());
    own.f(layer.unwrap_or(-1.0));
    let mut whole = crate::kept::Key::new(0x7768_6f6c);
    whole.word(own.0);
    whole.word(own.1);
    h.bytes(format!("settled 2 {} {} {} {} {} {fine_facets}", options.initial_tets, options.max_refinements, options.peak_tolerance, options.max_tets, eff.enough.is_some()).as_bytes());
    if let Some(t) = layer {
        h.bytes(b"one layer 3");
        h.f(t);
    }
    if let Some(e) = eff.enough {
        h.bytes(if eff.exactly { b"buckling 8" } else { b"buckles 8" });
        h.f(e);
    }
    if start.walls != 1.0 {
        h.bytes(b"walls");
        h.f(start.walls);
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
            return o.at_load(load);
        }
        let o = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| decode(&t))?;
        MEMO.lock().unwrap_or_else(|e| e.into_inner()).insert(key, o.clone());
        o.at_load(load)
    };
    if eff.cache_only {
        return known().ok_or_else(|| Failed::Msg(NOT_CACHED.into()));
    }
    let kept = field.is_none();
    if let Some(slot) = field.as_deref_mut()
        && let Some(w) = WHOLE.has(&whole)
        && let Some(out) = w.out.clone().at_load(load)
    {
        *slot = Some(if w.out.load == load { w.r.clone() } else { w.r.times(load / w.out.load) });
        return Ok(out);
    }
    // Whether it would give none again.
    let for_good = std::cell::Cell::new(true);
    let work = || -> Result<FeaOut, Failed> {
        let mut problem = FeaProblem { vertices, triangles, material, supports, loads, options };
        // Quadratic elements curved onto the part's exact faces.
        problem.options.surface = Some(ploceus_sim::fea::SurfaceRef(std::sync::Arc::new(Faces {
            tri_face: mesh.tri_face.iter().map(|f| f.0).collect(),
            surfaces: body.faces.iter().enumerate().map(|(i, _)| body.surface_of(ploceus_kernel::topo::FaceId(i as u32)).clone()).collect(),
        })));
        let t0 = std::time::Instant::now();
        let r = ploceus_sim::fea::solve(&problem);
        let r = r.map_err(|e| {
            use ploceus_sim::fea::FeaError;
            use ploceus_sim::tetmesh::MeshError;
            match &e {
                FeaError::EmptySet { .. } | FeaError::Mesh(MeshError::NotConforming { .. } | MeshError::TooManyElements { .. }) if layer.is_some() => return Failed::NoLayer,
                FeaError::Mesh(MeshError::TooManyElements { estimated, .. }) => {
                    let h0 = ploceus_sim::fea::auto_size(ploceus_sim::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs(), problem.options.initial_tets);
                    return Failed::TooBig(*estimated, fine_faces(pm, body, &mesh, h0));
                }
                FeaError::OutOfTime { .. } | FeaError::Mesh(MeshError::Budget { .. }) => {
                    for_good.set(false);
                    return Failed::Msg(format!("FEA of `{}` was stopped{}", pm.name, super::short_of_processor()));
                }
                FeaError::Mesh(MeshError::Hair { wide, at }) => {
                    let p = v3(at[0], at[1], at[2]);
                    let face = face_at(pm, body, &mesh, *at).map(|f| format!(" at `{f}`")).unwrap_or_default();
                    return Failed::Msg(format!(
                        "FEA of `{}` has no answer: a strip of its surface is only {wide:.1e} mm wide{face}, near {}, and no mesh fits that. Two faces nearly line up or graze each other there: make them meet exactly, or move one 0.05 mm",
                        pm.name,
                        super::fmt_pt(p)
                    ));
                }
                _ => {}
            }
            Failed::Msg(format!("FEA could not run: {e}"))
        })?;
        sound(&pm.name, case, &r, volume, true).map_err(Failed::Msg)?;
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
                "FEA of `{}` has no usable result: its mesh came out with an element squeezed flat{face} (faces that meet at a very shallow angle, or nearly touch); move or blend one of them a little",
                pm.name
            )));
        }
        // A peak under a point load is its own case: not an edge to round, a load to spread.
        let mut load_note = None;
        if let Some(name) = &r.peak_under_point_load {
            let l = case.loads.iter().find(|l| l.part == pm.name && &l.what == name && !l.spread);
            let spread = l.and_then(|l| spread_line(pm, body, &mesh, &problem, l));
            load_note = Some(format!(
                "the peak is under the point load at {}: FEA spreads a point load over a patch {} in radius (set by the part's size), so the stress there ({} MPa) is set by that patch, not by the part; to judge the stress where the load bears, spread it over the face or pad it rests on{}",
                super::fmt_pt(l.map(|l| l.point).unwrap_or(vm_at)),
                r.point_load_radius.map(|r| format!("{} mm", g((r * 10.0).round() / 10.0))).unwrap_or_else(|| "about one element".into()),
                g(r.max_von_mises.value),
                spread.unwrap_or_default()
            ));
        }
        // The way it pulls there, for its strength.
        let vm_dir = principal_dir(&r.of.0);
        let disp_at = pv(r.max_displacement.at);
        let disp_dir = r.displacement_at([disp_at.x, disp_at.y, disp_at.z]).map(pv).and_then(|d| d.try_normalized()).unwrap_or(Vec3::ZERO);
        // A point not in the material (a face's middle over a slot or a gap) has no displacement of
        // its own: NaN, so the check answers with the peak and says why, never 0.
        let probes_out = probes.iter().map(|p| (*p, r.displacement_at([p.x, p.y, p.z]).map(pv).unwrap_or(v3(f64::NAN, f64::NAN, f64::NAN)))).collect();
        let mut notes: Vec<String> = r.notes.iter().filter(|n| !n.contains("is under the point load") && !n.contains("the peak von Mises stress")).cloned().collect();
        notes.extend(load_note);
        let ways = r.ways.map(|w| w.map(|p| (p.value, pv(p.at))));
        let mut out = FeaOut {
            ways,
            weakest: weakest(mat, &r),
            max_disp: r.max_displacement.value,
            disp_at,
            disp_dir,
            vm,
            vm_at,
            vm_dir,
            sharp_peak: sharp,
            spot: !r.singular_peak && r.carried_to.is_some_and(|_| r.max_von_mises.value > 1.15 * vm),
            as_a_whole: r.by_its_patch,
            lasts: r.lasts.map(|p| (p.value, pv(p.at), principal_dir(&r.of.1))),
            layer_tension: r.max_layer_tension.filter(|_| mat.parts_across()).map(|p| (p.value, pv(p.at))),
            tets: r.stats.tets,
            ms: 0.0,
            converged: r.converged,
            changed: (r.peak_change, r.movement_change),
            lasts_changed: r.lasts_change,
            notes,
            probes: probes_out,
            buckling: None,
            buckling_changed: None,
            buckling_least: false,
            leans: Default::default(),
            load,
        };
        if let Some(slot) = field {
            *slot = Some(r);
            return Ok(out);
        }
        let squeeze = if mat.m.e_xy < SOFT { r.squeeze() } else { 0.0 };
        if keeps() {
            WHOLE.get(whole, || Whole { r: r.lean(), out: out.clone() }, |_| true);
        }
        let mut settled = true;
        if let Some(enough) = eff.enough {
            let own = answer(&out, mat).safety;
            let alone = (!eff.exactly).then_some(own);
            let clear = Some(ENOUGH * own).filter(|c| c.is_finite());
            // (What is left over of a way it buckles to a thousandth leaves the factor right to a millionth.)
            let opts = ploceus_sim::buckling::BucklingOptions { budget: Some(super::within()), enough: Some(enough), alone, clear, tolerance: 3e-3, ..Default::default() };
            let mut found = ploceus_sim::buckling::buckling(&problem, &opts);
            // (Of what is pulled the search ends with the least it may be, and where that does not clear it of buckling it says
            // nothing: a strap that cannot buckle was "not proven" for it. Looked for longer, it does.)
            if found.as_ref().is_ok_and(|b| b.converged && b.at_least && b.factors.first().is_some_and(|f| unclear(own, *f) > 0.0)) {
                let longer = ploceus_sim::buckling::BucklingOptions { max_steps: LONGER * opts.max_steps, ..opts.clone() };
                found = ploceus_sim::buckling::buckling(&problem, &longer).ok().filter(|b| b.converged).map_or(found, Ok);
            }
            match found {
                // An eigen solve cut short overestimates the factor (the unsafe side): only a
                // converged one answers.
                Ok(b) if b.converged => {
                    out.buckling = b.factors.first().copied().or(Some(f64::INFINITY));
                    out.buckling_changed = b.change.or(b.will_do.then_some(LEAST_OFF)).or(b.factors.is_empty().then_some(0.0));
                    out.buckling_least = b.at_least || b.change.is_none() && !b.will_do && b.factors.first().is_some_and(|f| *f >= enough.max(clear.unwrap_or(0.0)));
                    out.leans = b.leans;
                    out.notes.extend(b.notes);
                    // (Something soft is another shape by the time it buckles, once it is squeezed this much.)
                    let soft = mat.m.e_xy < SOFT && layer.is_none() && !out.buckling_least && !problem.loads.iter().any(|l| matches!(l, ploceus_sim::fea::Load::Warmth(_)));
                    // (Twice what its stress allows, buckling takes little off that; asked for on its own, as far as it is asked.)
                    let most = if eff.exactly { enough.max(2.0 * own) } else { 2.0 * own };
                    if soft && std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                        eprintln!("  soft: squeezed by {:.4} when it buckles", out.buckling.unwrap_or(0.0) * squeeze);
                    }
                    if let Some(b) = out.buckling.filter(|b| soft && *b < most && own.is_finite() && b * squeeze > SQUEEZED) {
                        let law = ploceus_sim::nonlinear::Law::Rubber { e: mat.m.e_xy, nu: mat.m.poisson.min(0.48) };
                        match ploceus_sim::nonlinear::goes_aside(&problem, law, most, super::within()) {
                            Ok(a) => {
                                // (Where it could not be followed as far as it buckles by the linear sum, that sum is no answer: it was
                                // up to 1.8 times what an arch of rubber stands before it snaps through. So far it stands, at least.)
                                out.buckling_least = !a.seen && a.times < b;
                                (out.buckling, out.buckling_changed) = (Some(a.times), Some(a.change));
                                out.notes.push(if a.times >= most { STANDS } else { FOLLOWED }.into());
                            }
                            Err(e) => {
                                settled = false;
                                out.notes.push(format!("how it buckles once it is squeezed could not be followed: {e}"));
                            }
                        }
                    }
                }
                Ok(b) => {
                    settled = false;
                    out.notes.push(format!("FEA buckling did not converge (Lanczos stopped after {} steps), so it gives no factor", b.lanczos_steps));
                }
                Err(e) => {
                    settled = false;
                    out.notes.push(format!("buckling could not run: {e}"));
                }
            }
        }
        out.ms = t0.elapsed().as_secs_f64() * 1e3;
        // (A buckling answer that was stopped is not kept.)
        if !settled {
            return Ok(out);
        }
        if ploceus_kernel::par::is_spare() {
        }
        MEMO.lock().unwrap_or_else(|e| e.into_inner()).insert(key, out.clone());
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
    let failed = || refused(key, &pm.name).map(|why| Err(Failed::Msg(why)));
    let work = || {
        let r = work();
        if let (Err(Failed::Msg(why)), true) = (&r, for_good.get()) {
            OUT.lock().unwrap_or_else(|e| e.into_inner()).push(Refused { key, part: pm.name.clone(), why: why.clone() });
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
    fn square(&self, face: u32, p: [f64; 3]) -> Option<[f64; 3]> {
        let s = self.surfaces.get(face as usize)?;
        let uv = s.project(v3(p[0], p[1], p[2]));
        let n = s.normal(uv.x, uv.y);
        Some([n.x, n.y, n.z])
    }
    fn smooth(&self, a: u32, b: u32, p: [f64; 3]) -> bool {
        let way = |f: u32| self.square(f, p).map(|n| v3(n[0], n[1], n[2]));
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

/// How a saved answer begins. Only the same program reads it: another build may solve it, or judge what
/// it solved, otherwise.
fn head() -> String {
    format!("ploceus-fea {:016x}", crate::kept::program())
}

fn encode(o: &FeaOut) -> String {
    let v = |p: Vec3| format!("{} {} {}", p.x, p.y, p.z);
    let mut s = head() + "\n";
    s += &format!("disp {} {} {}\n", o.max_disp, v(o.disp_at), v(o.disp_dir));
    s += &format!("vm {} {} {}\n", o.vm, v(o.vm_at), v(o.vm_dir));
    if let Some((x, p)) = o.sharp_peak {
        s += &format!("{} {x} {}\n", if o.spot { "spot" } else { "sharp" }, v(p));
    }
    if let Some((x, p, way)) = o.lasts {
        s += &format!("lasts {x} {} {}\n", v(p), v(way));
    }
    if let Some((by, sure)) = o.lasts_changed {
        s += &format!("lasted {by} {sure}\n");
    }
    if let Some((x, p)) = o.layer_tension {
        s += &format!("layer {x} {}\n", v(p));
    }
    if let Some((x, p, way)) = o.weakest {
        s += &format!("weakest {x} {} {}\n", v(p), v(way));
    }
    if let Some(w) = o.ways {
        s += &format!("ways {}\n", w.map(|(x, p)| format!("{x} {}", v(p))).join(" "));
    }
    s += &format!("run {} {} {}\n", o.tets, o.ms, o.converged);
    let said = |x: Option<f64>| x.map_or("-".to_string(), |x| x.to_string());
    s += &format!("changed {} {} {}\n", said(o.changed.0), said(o.changed.1), said(o.buckling_changed));
    s += &format!("load {}\n", o.load);
    if let Some(b) = o.buckling {
        s += &format!("buckling {b} {} {} {} {}\n", o.buckling_least as u8, o.leans.bends, o.leans.strains, o.leans.most);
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
    if lines.next()? != head() {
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
            "sharp" | "spot" => (o.sharp_peak, o.spot) = (Some((f(0)?, p(1)?)), k == "spot"),
            "lasts" => o.lasts = Some((f(0)?, p(1)?, p(4)?)),
            "lasted" => o.lasts_changed = Some((f(0)?, *w.get(1)? == "true")),
            "weakest" => o.weakest = Some((f(0)?, p(1)?, p(4)?)),
            "layer" => o.layer_tension = Some((f(0)?, p(1)?)),
            "ways" => o.ways = Some([(f(0)?, p(1)?), (f(4)?, p(5)?), (f(8)?, p(9)?)]),
            "run" => {
                o.tets = w.first()?.parse().ok()?;
                o.ms = f(1)?;
                o.converged = *w.get(2)? == "true";
                seen += 1;
            }
            "changed" => (o.changed, o.buckling_changed) = ((f(0), f(1)), f(2)),
            "load" => o.load = f(0)?,
            "buckling" => (o.buckling, o.buckling_least, o.leans) = (Some(f(0)?), f(1)? > 0.0, ploceus_sim::buckling::Leans { bends: f(2)?, strains: f(3)?, most: f(4)? }),
            "probe" => o.probes.push((p(0)?, p(3)?)),
            _ => {}
        }
    }
    (seen == 3).then_some(o)
}

/// By how much of itself that may be off, where the strength may be by `a` and the buckling factor by
/// `by`: what it comes to where both are that much less. (A strength far above what buckles it may be
/// off by a lot, and it still buckles when it does.)
pub(crate) fn nearing_off(leans: &ploceus_sim::buckling::Leans, safety: f64, b: f64, a: f64, by: f64) -> f64 {
    // (What buckles at a tenth of what its stress allows does so with three times the stress as well: how
    // much that is need not be known.)
    const THRICE: f64 = 2.0;
    let a = if a.is_finite() || safety < 10.0 * b { a } else { THRICE };
    if !a.is_finite() || !by.is_finite() {
        return UNSETTLED;
    }
    (leans.nearing(safety, b) / leans.nearing(safety / (1.0 + a), b / (1.0 + by)) - 1.0).max(0.0)
}

/// By how much less may hold what is only known to buckle at `b` times its loads or more, where that is
/// not clear of the `safety` it has by its stress: as it would where all that bends it bends it that way.
pub(crate) fn unclear(safety: f64, b: f64) -> f64 {
    if b >= 0.5 * ENOUGH * safety || !(safety > 0.0) {
        return 0.0;
    }
    safety / ploceus_sim::buckling::Leans { bends: 1.0, strains: 1.0, most: 1.0 }.nearing(safety, b) - 1.0
}

pub(crate) use ploceus_sim::buckling::ROUGH as LEAST_OFF;

/// The FEA result as an answer for the checks and the digest.
pub(crate) fn answer(o: &FeaOut, mat: &SimMat) -> Answer {
    let (vm, at, dir) = o.weakest.unwrap_or((o.vm, o.vm_at, o.vm_dir));
    let yld = mat.yield_along(dir);
    let mut safety = if vm > 0.0 { yld / vm } else { f64::INFINITY };
    let mut why = if (at - o.vm_at).length() < 0.5 && (vm / o.vm - 1.0).abs() < 0.01 {
        format!("against {} yield {} MPa in the peak's direction", mat.m.name, g(yld))
    } else {
        format!("against {} yield {} MPa the way it pulls at {}, where it is nearest that, at {} MPa", mat.m.name, g(yld), super::fmt_pt(at), g(vm))
    };
    if o.as_a_whole {
        why += crate::studies::AS_A_WHOLE;
    }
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
        (safety, _, why) = weakest_way(mat, &ways);
    }
    // It holds no more than what buckles it.
    // (How far it moves settles long before its stress does.)
    let alone = safety;
    let mut off = may_be_off(o.converged, o.changed);
    off.0 = off.0.map(|a| if a.is_finite() { a } else { at_worst(mat, o, safety) });
    let leans = o.leans;
    let buckling_off = if o.buckling_least { Some(LEAST_OFF) } else { o.buckling_changed };
    if let Some(b) = o.buckling.filter(|b| b.is_finite()) {
        let s = leans.nearing(safety, b);
        if s < 0.98 * safety {
            why = if o.notes.iter().any(|n| n == STANDS) {
                format!("it still stands at {} times these loads, but the squeeze bends it more than they do at first: {} times alone, {why}", g(b), g(safety))
            } else if s > 0.98 * b {
                format!("it buckles at {} times these loads, before anything in it gives way: stress alone would allow {} times, {why}", g(b), g(safety))
            } else {
                format!("it buckles at {} times these loads and bends more on the way there; stress alone would allow {} times, {why}", g(b), g(safety))
            };
            off.0 = off.0.zip(buckling_off).map(|(a, by)| nearing_off(&leans, safety, b, a, by));
            safety = s;
        }
        if o.buckling_least {
            off.0 = off.0.map(|a| a + unclear(safety, b));
        }
    }
    // (What repeated loads are judged by may have settled where a sharp corner beside it never does: its own doubt, unless
    // how near it is to buckling has a say.)
    let lasts_off = o.lasts_changed.filter(|_| safety == alone && !o.buckling_least).map(|(by, sure)| if sure { by } else { unsure(by) }).filter(|x| x.is_finite());
    let mut notes = o.notes.clone();
    if let Some((x, p)) = o.sharp_peak {
        notes.push(if o.spot {
            format!("the highest spot takes {} MPa, at {}; judged by what the depth that breaks carries there ({})", g(x), super::fmt_pt(p), depth_text(mat))
        } else {
            format!("FEA's own peak, {} MPa at {}, is a spike at a sharp inside corner or a clamp's rim, with no finite value; judged by what the section there carries", g(x), super::fmt_pt(p))
        });
    }
    Answer {
        // (Neither how long it took nor whether it was kept from before: the same answer reads the same.)
        tier: format!("FEA: {} quadratic tets", crate::digest::thousands(o.tets as f64)),
        off,
        buckling_off,
        leans,
        fea: true,
        max_defl: o.max_disp,
        defl_at: o.disp_at,
        defl_dir: o.disp_dir,
        stress: o.vm,
        lasts: o.lasts,
        lasts_off,
        stress_at: o.vm_at,
        stress_dir: o.vm_dir,
        layer_tension: o.layer_tension,
        weakest: o.weakest,
        safety,
        safety_why: why,
        assumptions: vec!["linear elastic, small deflection, quadratic tetrahedra curved onto the exact faces; held faces fully fixed; each part on its own".into()],
        notes,
        probe: Probe::Points(o.probes.clone()),
        buckling: o.buckling.map(|b| (b, if o.notes.iter().any(|n| n == ploceus_sim::buckling::PULLS) { "at least: the loads pull far more than they press".into() } else if o.notes.iter().any(|n| n == STANDS) { "at least: it still stands there, followed as it is squeezed".into() } else if o.notes.iter().any(|n| n == FOLLOWED) { "followed as it is squeezed, as rubber (FEA)".into() } else if o.buckling_least { "roughly: far more than asked, so not looked at closer".into() } else { "linear eigenvalue buckling (FEA)".into() })),
        corners: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long thin tube was given to the solvers as ten flats, a sixth of its wall off the round.
    #[test]
    fn a_thin_tube_is_given_as_round_as_its_wall_needs() {
        let m = crate::evaluate("part a material steel { r = tube(od: 8.8, id: 6.2, h: 416) }\n");
        let body = m.parts[0].body.as_ref().unwrap();
        let volume = ploceus_kernel::mass::mass_props(body).volume.abs();
        let mesh = faceted(body, MeshParams { chord_tol: 0.2, max_angle: 0.8 }, volume, 3.0, &[]);
        // (Bent onto the round it is all there; until then flats leave out a little.)
        let round = |t: &&[u32; 3]| t.iter().any(|&i| (mesh.positions[i as usize].z - mesh.positions[t[0] as usize].z).abs() > 1e-6);
        let outer = mesh.triangles.iter().filter(round).map(|t| { let c = t.iter().fold(ploceus_geom::Vec3::ZERO, |a, &i| a + mesh.positions[i as usize]) * (1.0 / 3.0); (c.x * c.x + c.y * c.y).sqrt() }).filter(|r| *r > 3.7).fold(f64::MAX, f64::min);
        assert!(4.4 - outer < 0.11 * 1.3, "{} in from the round", 4.4 - outer);
    }

    /// A saved run that says a balanced load is astronomically out of balance is not used.
    #[test]
    fn a_saved_false_imbalance_is_solved_again() {
        let saved = |off: &str| format!("{}\ndisp 1 0 0 0 0 0 1\nvm 1 0 0 0 0 0 1\nrun 10 1 true\nnote warning: reactions do not balance the loads ({off}% off)\n", head());
        assert!(decode(&saved(&format!("8131{}.00", "0".repeat(296)))).is_none());
        assert_eq!(decode(&saved("2.50")).unwrap().notes.len(), 1);
    }

    /// A run that gives nothing answers for the next check of that part, not of its twin (which has
    /// the same key).
    #[test]
    fn a_refusal_is_for_its_own_part() {
        let key = 0x7e57_0000_1111_2222_3333_4444_5555_6666;
        OUT.lock().unwrap().push(Refused { key, part: "one".into(), why: "FEA of `one` could not run".into() });
        assert_eq!(refused(key, "one").as_deref(), Some("FEA of `one` could not run"));
        assert!(refused(key, "two").is_none());
        OUT.lock().unwrap().retain(|o| o.key != key);
    }

    /// What was solved is held against the design: a load that got lost on the way, a twist too (which
    /// adds nothing to the push), a mesh of something else and forces out of balance are each told.
    #[test]
    fn a_solve_of_something_else_is_no_answer() {
        let m = crate::evaluate("part shaft material steel { s = cylinder(d: 20, h: 60) at {x: 80, y: 30, z: 0} }\nfixed shaft.s.bottom\ntorque 60 N*m on shaft.s.top around +z\nload 100 N on shaft.s.top height 40 mm toward +x\ngravity\n");
        let case = &m.loads[0];
        let r = field(&m, "shaft", &case.name).unwrap();
        let volume = m.parts[0].mass_props().unwrap().volume;
        let said = |case: &LoadCase, volume: f64, r: &ploceus_sim::fea::FeaResult| sound("shaft", case, r, volume, true).err().unwrap_or_default();
        assert_eq!(said(case, volume, &r), "");
        assert!(said(case, 1.1 * volume, &r).contains("mm³ of the part's"));
        for (lost, why) in [(LoadKind::Force, "push on it there"), (LoadKind::Torque, "turned there")] {
            let mut other = case.clone();
            other.loads.retain(|l| l.kind != lost);
            assert!(said(&other, volume, &r).contains(why), "{lost:?}: {}", said(&other, volume, &r));
        }
        let mut held = r.clone();
        held.reactions[0].force[0] += 0.01 * held.applied_size;
        assert!(said(case, volume, &held).contains("pushes back with"));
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
            spot: true,
            as_a_whole: false,
            lasts: Some((30.0, v3(1.0, 0.0, 1.0), Vec3::Z)),
            layer_tension: None,
            weakest: Some((12.0, Vec3::Y, Vec3::Z)),
            ways: Some([(1.0, Vec3::X), (2.0, Vec3::Y), (0.5, Vec3::Z)]),
            tets: 4000,
            ms: 300.0,
            converged: true,
            changed: (Some(0.01), None),
            lasts_changed: Some((0.003, true)),
            notes: vec!["a note".into()],
            probes: vec![(v3(5.0, 0.0, 0.0), v3(0.0, 0.0, -0.1))],
            buckling: Some(3.5),
            buckling_changed: Some(0.02),
            buckling_least: false,
            leans: ploceus_sim::buckling::Leans { bends: 0.5, strains: 0.25, most: 0.375 },
            load: 64.0,
        };
        let d = decode(&encode(&o)).unwrap();
        assert_eq!(d.tets, 4000);
        assert_eq!(d.vm, 12.5);
        assert_eq!((d.ways, d.weakest), (o.ways, o.weakest));
        assert_eq!((d.changed, d.lasts_changed, d.buckling_changed), (o.changed, o.lasts_changed, o.buckling_changed));
        assert_eq!(d.probes, o.probes);
        assert_eq!((d.sharp_peak, d.spot, d.lasts), (o.sharp_peak, o.spot, o.lasts));
        assert_eq!((d.buckling, d.leans), (Some(3.5), o.leans));
        assert_eq!(d.notes, o.notes);
        // Twice the loads: twice the stress, half the way to buckling, at the same place.
        let twice = d.clone().at_load(128.0).unwrap();
        assert_eq!((twice.max_disp, twice.vm, twice.vm_at, twice.buckling), (0.5, 25.0, o.vm_at, Some(1.75)));
        assert_eq!(twice.probes[0].1, v3(0.0, 0.0, -0.2));
        // (A note with a stress in it would no longer be true: solved again.)
        assert!(FeaOut { notes: vec!["40 MPa there".into()], ..d.clone() }.at_load(128.0).is_none());
        // What was enough for these loads is not for twice as much.
        let far = FeaOut { buckling: Some(30.0), buckling_least: true, ..d };
        assert!(far.clone().at_load(128.0).is_none() && far.at_load(32.0).is_some());
        assert!(decode(&format!("{}\nvm 1 2 3\n", head())).is_none());
    }
}
