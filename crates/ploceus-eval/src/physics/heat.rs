//! Heat: the `heat`, `ambient` and `fan` lines, the voxel conduction solve (cached by the
//! geometry and lines it reads, inside its budget), `temperature(part)` and
//! `keeps_shape(part, in: car)` against the material's glass transition and heat deflection.

use super::{Answer, Climate, Cx, FanLine, Held, Res, Source, named, pt, r1};
use crate::value::Value;
use ploceus_geom::Vec3;
use ploceus_lang::ast::{ExprKind, LoadLine};
use ploceus_lang::units::{Dim, ZERO_C, trim};
use ploceus_lang::Diag;
use ploceus_sim::softening::{self, Load};
use ploceus_sim::thermal::{self, Boundary, FaceSource, HeatSource, Named, Region, ThermalOptions, ThermalPart, ThermalResult, ThermalSetup};

/// Fans by frame size: free-air flow (m³/h) and shut-off pressure (Pa), typical 5 V / 12 V
/// axial fans from makers' datasheets (Sunon, Noctua, Delta, GDStime).
pub(crate) const FANS: &[(f64, f64, f64)] = &[
    (25.0, 2.0, 15.0),
    (30.0, 5.1, 20.0),
    (40.0, 10.2, 25.0),
    (50.0, 17.0, 30.0),
    (60.0, 30.0, 35.0),
    (70.0, 42.0, 35.0),
    (80.0, 60.0, 30.0),
    (92.0, 75.0, 35.0),
    (120.0, 120.0, 40.0),
    (140.0, 160.0, 40.0),
];

/// A fan's curve (flow m³/h, pressure Pa): straight from shut-off to free air through a knee.
pub(crate) fn fan_curve(size: f64) -> Vec<(f64, f64)> {
    let &(_, q, p) = FANS.iter().min_by(|a, b| (a.0 - size).abs().total_cmp(&(b.0 - size).abs())).expect("fans");
    vec![(0.0, p), (0.5 * q, 0.65 * p), (0.85 * q, 0.25 * p), (q, 0.0)]
}

fn err(msg: impl Into<String>, span: ploceus_lang::Span, fix: impl Into<String>) -> Diag {
    Diag::error("E0670", msg, span).fix(fix)
}

/// Read one `heat`, `ambient`, `contact` or `fan` line into the case's climate.
pub(crate) fn read_line(cx: &Cx, l: &LoadLine, c: &mut Climate) -> Result<(), Diag> {
    let kind = l.kind.name.as_str();
    let clause = |k: &str| l.clauses.iter().find(|x| x.kw.name == k).and_then(|x| x.value.as_ref());
    let allowed: &[&str] = match kind {
        "ambient" => &[],
        "heat" => &["in", "on", "at", "within"],
        "contact" => &["between"],
        _ => &["on", "toward"],
    };
    if let Some(x) = l.clauses.iter().find(|x| !allowed.contains(&x.kw.name.as_str())) {
        let takes = if allowed.is_empty() { "nothing after the temperature".to_string() } else { allowed.iter().map(|a| format!("`{a}`")).collect::<Vec<_>>().join(", ") };
        return Err(err(format!("`{kind}` does not take `{}`", x.kw.name), x.kw.span, format!("`{kind}` takes {takes}")));
    }
    let value = l.value.as_ref().expect("the parser gives these lines a value");
    let text = {
        let mut t = format!("{kind} {}", crate::expr::render(value));
        for x in &l.clauses {
            if let Some(v) = &x.value {
                t += &format!(" {} {}", x.kw.name, crate::loads::said_of(v));
            }
        }
        t
    };
    match kind {
        "ambient" => {
            // (A name of the design's own, `ambient room`, is worked out below, whatever it is called.)
            if let ExprKind::Name(n) = &value.kind
                && !matches!(cx.eval(value), Ok(Value::Num(..)))
            {
                let env = softening::environment(n).ok_or_else(|| {
                    let keys: Vec<&str> = softening::ENVIRONMENTS.iter().map(|e| e.key).collect();
                    let mut d = Diag::error("E0671", format!("`{n}` is not an environment Ploceus knows"), value.span);
                    d = match ploceus_lang::diag::suggest(n, keys.iter().copied()) {
                        Some(s) => d.fix(format!("did you mean `ambient {s}`?")),
                        None => d.fix(format!("give a temperature (`ambient 40 degC`) or one of: {}", keys.join(", "))),
                    };
                    d
                })?;
                c.ambient = Some((env.temp_c, format!("{} ({} °C)", env.what, trim(env.temp_c))));
                return Ok(());
            }
            let t = cx.num(value, Dim::TEMPERATURE, "ambient").map_err(|m| err(m, value.span, "e.g. `ambient 35 degC`, or a preset: `ambient car`"))?;
            c.ambient = Some((t - ZERO_C, format!("in a {} °C room", trim(t - ZERO_C))));
            Ok(())
        }
        // `contact paste between chip, sink`, `contact 0.3 K/W between relay, sink`.
        "contact" => {
            let eg = "`contact paste between chip, sink` (or `pad`, `glue`, `dry`), or what its data sheet says: `contact 0.3 K/W between relay, sink`";
            let joint = match &value.kind {
                ExprKind::Name(n) if let Some(k) = KNOWN_CONTACTS.iter().find(|k| k.0 == n) => thermal::Joint::Each(k.1),
                _ => match cx.eval(value) {
                    Ok(Value::Num(x, Some(d))) if d == Dim::HEAT_JOINT && x > 0.0 => thermal::Joint::Whole(x * 1000.0),
                    Ok(v) => return Err(err(format!("`contact` takes what is between two parts, got {}", v.describe()), value.span, eg)),
                    Err(m) => return Err(err(m, value.span, eg)),
                },
            };
            let two = match clause("between").map(|e| &e.kind) {
                Some(ExprKind::List(v)) if v.len() == 2 => v,
                _ => return Err(err("`contact` is between two parts", l.kind.span, eg)),
            };
            let part = |e: &ploceus_lang::ast::Expr| cx.part_arg(e).map_err(|m| err(m, e.span, eg));
            let (a, b) = (part(&two[0])?, part(&two[1])?);
            if a == b {
                return Err(err("`contact` is between two parts, this is one", two[1].span, eg));
            }
            c.contacts.push((a, b, joint, text));
            Ok(())
        }
        "heat" => {
            let v = cx.eval(value).map_err(|m| err(m, value.span, "e.g. `heat 2 W in board`"))?;
            let (watts, held) = match v {
                Value::Num(x, Some(d)) if d == Dim::POWER => (Some(x / 1000.0), None),
                Value::Num(x, Some(d)) if d == Dim::TEMPERATURE => (None, Some(x - ZERO_C)),
                Value::Num(x, None) => (Some(x), None),
                other => return Err(err(format!("`heat` takes a power (W) given off, or a temperature (degC) a face is held at, got {}", other.describe()), value.span, "e.g. `heat 2 W in board` or `heat 60 degC on stand.base.bottom`")),
            };
            let target = match (clause("in"), clause("on"), clause("at")) {
                (Some(e), None, None) | (None, Some(e), None) | (None, None, Some(e)) => e,
                (None, None, None) => return Err(err("where does the heat go?", l.kind.span, "`heat 2 W in board` (the whole part), `on board.chip.top` (near faces) or `at {x: 0, y: 0, z: 5}`")),
                _ => return Err(err("`heat` goes `in` a part, `on` faces or `at` a point: one of them", l.kind.span, "keep one")),
            };
            let in_part = clause("in").is_some();
            // (Faces of several parts are held each by a line of their own.)
            if let ExprKind::List(v) = &target.kind && held.is_some() && v.len() > 1 && let Err(m) = cx.spot(target) {
                let each: Vec<String> = v.iter().map(|x| format!("`heat {} on {}`", crate::expr::render(value), crate::expr::render(x))).collect();
                return Err(err(m, target.span, format!("one line for each: {}", each.join(", "))));
            }
            let mut spot = cx.spot(target).map_err(|m| err(m, target.span, "name a part (`in board`), faces (`on board.chip.top`) or a point on a part"))?;
            // The faces it goes in by, each lot with the stretch of it that is meant. (None: the whole part, or a point.)
            let whole = std::mem::take(&mut spot.tris);
            let mut on: Vec<super::OfFace> = if whole.is_empty() { Vec::new() } else { vec![(whole, Default::default())] };
            on.append(&mut spot.stretches);
            // `heat 10 W on plate.top within x -5..5`: that stretch of the faces alone.
            if let Some(w) = clause("within") {
                if clause("on").is_none() || on.is_empty() {
                    return Err(err("`within` is of the faces the heat goes `on`", w.span, "`heat 10 W on plate.top within x -5..5`"));
                }
                let within = crate::loads::stretch_of(w, &|e| cx.eval(e).map_err(|m| vec![err(m, e.span, "e.g. `within x -5..5`")])).map_err(|mut d| d.remove(0))?;
                on.iter_mut().for_each(|o| o.1.axes.extend(&within));
                on.retain(|(tris, within)| !crate::loads::of_stretch(tris, within).is_empty());
                if on.is_empty() {
                    let (lo, hi) = (crate::checks::pt(spot.lo), crate::checks::pt(spot.hi));
                    return Err(err(format!("nothing of `{}` is within {}", crate::expr::render(target), crate::loads::said_of(w)), w.span, format!("it runs from {lo} to {hi}")));
                }
            }
            if let Some(t) = held {
                if on.is_empty() || in_part {
                    return Err(err("a held temperature is on faces", target.span, format!("`heat {} degC on <faces>`: the faces that touch the hot thing", trim(t))));
                }
                c.held.extend(on.into_iter().map(|(on, within)| Held { part: spot.part, on, within, temp_c: t, text: text.clone() }));
                return Ok(());
            }
            let w = watts.expect("a power");
            // (`heat 0 W`: switched off.)
            if w == 0.0 {
                return Ok(());
            }
            if !(w > 0.0) {
                return Err(err("a heat source gives off heat: its power is not below 0 W", value.span, "e.g. `heat 2 W in board`"));
            }
            if in_part || on.is_empty() {
                let region = if in_part { Region::Whole } else { spot.region(1.5) };
                c.sources.push(Source { part: spot.part, watts: w, region, on: Vec::new(), within: Default::default(), text });
                return Ok(());
            }
            // (Evenly over all of them.)
            let lots: Vec<_> = on.into_iter().map(|o| (super::Spot::from_tris(spot.part, crate::loads::of_stretch(&o.0, &o.1)), o)).collect();
            let all: f64 = lots.iter().map(|l| l.0.area()).sum();
            for (of, (on, within)) in lots {
                c.sources.push(Source { part: spot.part, watts: w * of.area() / all, region: of.region(1.5), on, within, text: text.clone() });
            }
            Ok(())
        }
        _ => {
            let size = cx.num(value, Dim::LENGTH, "fan").map_err(|m| Diag::error("E0672", m, value.span).fix("e.g. `fan 40 mm on box.grille toward -x`"))?;
            let near = FANS.iter().map(|f| f.0).min_by(|a, b| (a - size).abs().total_cmp(&(b - size).abs())).unwrap_or(40.0);
            if (near - size).abs() > 3.0 {
                return Err(Diag::error("E0672", format!("there is no {} mm fan", trim(size)), value.span).fix(format!("fans come in {} mm", FANS.iter().map(|f| trim(f.0)).collect::<Vec<_>>().join(", "))));
            }
            let Some(on) = clause("on") else {
                return Err(Diag::error("E0672", "which opening is the fan in?", l.kind.span).fix("`fan 40 mm on box.grille toward -x` (the faces of the opening or the grille it covers)"));
            };
            let spot = cx.spot(on).map_err(|m| Diag::error("E0672", m, on.span).fix("name the faces the fan sits on"))?;
            let normal = if spot.normal.length() > 0.5 { spot.normal } else { Vec3::ZERO };
            // (Never guessed: blowing in and drawing out cool what is inside differently.)
            let Some(e) = clause("toward") else {
                let into = if normal.length() > 0.5 { crate::part::nearest_axis(-normal) } else { "-z".into() };
                return Err(Diag::error("E0672", "which way does the fan blow?", l.kind.span).fix(format!("after the opening, `toward {into}`{}", if normal.length() > 0.5 { format!(" to blow in, `toward {}` to draw the air out", crate::part::nearest_axis(normal)) } else { ": the way the air goes through it".into() })));
            };
            let toward = match cx.eval(e) {
                Ok(Value::Dir(s)) => dir(&s),
                _ => None,
            }
            .ok_or_else(|| Diag::error("E0672", "`toward` takes a direction like +x", e.span).fix("the way the fan blows: `toward -x`"))?;
            if normal.length() > 0.5 && normal.dot(toward).abs() < 0.5 {
                return Err(Diag::error("E0672", "a fan blows through its opening, not along the face it is in", e.span).fix(format!("`toward {}` to blow in, `toward {}` to draw the air out", crate::part::nearest_axis(-normal), crate::part::nearest_axis(normal))));
            }
            c.fans.push(FanLine { size_mm: near, at: spot.point, toward, text, lo: spot.lo, hi: spot.hi, normal });
            Ok(())
        }
    }
}

pub(crate) fn dir(s: &str) -> Option<Vec3> {
    let mut acc = Vec3::ZERO;
    let mut sign = 1.0;
    for ch in s.chars() {
        match ch {
            '+' => sign = 1.0,
            '-' => sign = -1.0,
            'x' => acc += Vec3::X * sign,
            'y' => acc += Vec3::Y * sign,
            'z' => acc += Vec3::Z * sign,
            _ => return None,
        }
    }
    (acc.length() > 0.0).then(|| acc.normalized())
}

/// How hot each part gets in one case, for a picture of it.
#[derive(Clone, Debug)]
pub struct HeatMap {
    /// The load case (`main` outside any).
    pub case: String,
    /// The design's parts the solve took, by index: what each cell's owner stands for.
    pub parts: Vec<usize>,
    /// The room, °C.
    pub ambient: f64,
    pub result: std::sync::Arc<ThermalResult>,
    /// What was solved, to follow it over time.
    pub setup: std::sync::Arc<ThermalSetup>,
}

/// The heat map of every case with heat in it (solved already, for its facts).
pub(crate) fn maps(cx: &Cx) -> Vec<HeatMap> {
    let hot = cx.climates.iter().filter(|(_, c)| c.refused.is_none() && !(c.sources.is_empty() && c.held.is_empty()));
    hot.filter_map(|(case, c)| {
        let run = run(cx, case, c);
        let h = run.as_ref().as_ref().ok()?;
        Some(HeatMap { case: case.clone(), parts: h.parts.clone(), ambient: h.ambient.0, result: h.r.clone(), setup: h.setup.clone() })
    })
    .collect()
}

/// One case's heat solve, and what it read.
pub(crate) struct HeatRun {
    pub r: std::sync::Arc<ThermalResult>,
    /// By how much its temperatures may be off, °C, for the size of its cells.
    off: f64,
    /// The same of each solved part, where thin round walls add to it.
    round: Vec<f64>,
    /// Whether that is known: smaller cells move them no more.
    pub sure: bool,
    pub setup: std::sync::Arc<ThermalSetup>,
    /// Each solved part's index in the design.
    pub parts: Vec<usize>,
    pub assumed: Vec<String>,
    pub ambient: (f64, String),
}

impl HeatRun {
    /// By how much the temperatures of a design part may be off, °C.
    fn off(&self, i: usize) -> f64 {
        self.parts.iter().position(|&p| p == i).map_or(self.off, |k| self.off.max(self.round[k]))
    }

    /// The same for a verdict: any amount where smaller cells still move them.
    fn may(&self, i: usize) -> f64 {
        if self.sure { self.off(i) } else { f64::INFINITY }
    }

    /// Nothing is said by temperatures that are not known yet.
    fn known(&self) -> Res<()> {
        if self.sure { Ok(()) } else { Err("not proven: a finer grid still changes its temperature, so it is not known yet".into()) }
    }

    /// Hottest temperature of a design part, and where (`None`: not in the solve).
    pub fn part(&self, i: usize) -> Option<(f64, Vec3, f64)> {
        let k = self.parts.iter().position(|&p| p == i)?;
        let p = &self.r.parts[k];
        Some((p.max_c, p.at, p.mean_c))
    }

    /// The coldest of a part, and where.
    pub fn coldest(&self, i: usize) -> Option<(f64, Vec3)> {
        let p = &self.r.parts[self.parts.iter().position(|&p| p == i)?];
        Some((p.min_c, p.cold_at))
    }

    /// How it was solved, and how far off that may be of a design part.
    pub fn tier(&self, i: usize) -> String {
        self.solved(self.off(i))
    }

    /// The same of all of them: the most that any may be off by.
    pub fn tier_of_all(&self) -> String {
        self.solved(self.round.iter().copied().fold(self.off, f64::max))
    }

    fn solved(&self, off: f64) -> String {
        format!(
            "tier: steady conduction on {} cells of {} mm (good to {} °C){}{}{}",
            self.r.cells,
            trim((self.r.cell * 100.0).round() / 100.0),
            r1(off.max(0.1)),
            if self.r.converged { String::new() } else { ", did not converge: may read low".into() },
            self.r.still.map_or(String::new(), |s| {
                // (Told apart where the gaps matter.)
                let gaps = s.gaps.filter(|g| g.2 > 0.25).map_or(String::new(), |(h, wide, _)| format!(", {} between walls {} mm apart", r1(h), r1(wide)));
                let across = if self.r.glow > 0.01 * self.r.watts_out.abs() { format!("; {} W pass from part to part by radiation alone (warm air rising from one onto another is not counted)", r1(self.r.glow)) } else { String::new() };
                format!("; still air and radiation take {} W/m²K off its surfaces{gaps}{across}", r1(s.all))
            }),
            if self.assumed.is_empty() { String::new() } else { format!("; assumes {}", self.assumed.join(", ")) }
        )
    }
}

pub(crate) fn hash_setup(s: &ThermalSetup, opts: &ThermalOptions) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let f = |h: &mut std::collections::hash_map::DefaultHasher, x: f64| x.to_bits().hash(h);
    for p in &s.parts {
        p.name.hash(&mut h);
        f(&mut h, p.k);
        f(&mut h, p.holds);
        f(&mut h, p.emissivity);
        format!("{:?}", p.core).hash(&mut h);
        for q in &p.mesh.positions {
            f(&mut h, q.x);
            f(&mut h, q.y);
            f(&mut h, q.z);
        }
        p.mesh.triangles.hash(&mut h);
    }
    format!("{:?}{:?}{:?}{:?}", s.sources, s.face_sources, s.boundaries, (s.ambient_c, s.h_outside, s.still, s.contact, &s.joints, s.h_inside, s.vent_w_per_k)).hash(&mut h);
    format!("{:?}", (opts.cell, opts.max_cells, opts.tol)).hash(&mut h);
    h.finish()
}

/// How much heat a part's material takes to warm, J/(m3 K).
fn holds_of(p: &crate::PartModel) -> Res<f64> {
    let m = super::made_of(p)?.0;
    let by_weight = m.holds_heat().ok_or_else(|| super::lacks(m, "specific_heat", "896 J/kg/K"))?;
    Ok(m.density * 1000.0 * by_weight)
}

/// Faces of a part as the solver takes them; without its mesh, of one that is not solved for.
fn faces_of(mesh: Option<&ploceus_sim::solidmesh::SolidMesh>, tris: &[[Vec3; 3]], within: &ploceus_geom::Within) -> std::sync::Arc<Named> {
    let bits = |t: &[Vec3; 3]| t.map(|p| [p.x, p.y, p.z].map(f64::to_bits));
    let own = mesh.map(|m| {
        let all: std::collections::HashSet<_> = tris.iter().map(bits).collect();
        m.triangles.iter().map(|t| all.contains(&bits(&t.map(|i| m.positions[i as usize])))).collect()
    });
    std::sync::Arc::new(Named { own, tris: tris.to_vec(), within: within.clone() })
}

/// How many cells heat is solved on at most, the first time and each time finer.
const CELLS: [usize; 4] = [60_000, 150_000, 400_000, 1_000_000];
/// The temperatures have settled when a finer grid moves none by more than this, of how much warmer
/// or colder than the room the parts get, nor by a third of a degree.
const SETTLED: f64 = 0.03;
/// Where even the finest grid moves them by more, but by no more than this, the answer stands with three
/// times that move as what it may be off by: what is off falls at least as fast as the cells get
/// smaller, 1.4 times each, so at most two and a half times the last move is left. (The thin skins of
/// a sparse print take more cells than there is room for.)
const NEARLY: f64 = 0.10;
/// And no sooner than there are this many cells to the thinnest wall. (A round wall is steps of cells, that carry less
/// along it than it does: a ring of 6 mm was 1.7 °C too cool at its far end with three and with five cells to it, that
/// agreed by luck, 0.6 with nine and 0.3 with thirteen.)
const ACROSS: f64 = 7.8;

/// A setup's heat solve on a grid fine enough that a finer one says the same: the solve, how it was
/// asked for, and by how much its temperatures may still be off, °C.
#[derive(Clone)]
pub(crate) struct Settled {
    pub r: std::sync::Arc<ThermalResult>,
    pub opts: ThermalOptions,
    pub off: f64,
    /// By how much those of each part may be, for the thin round walls it gets its heat through.
    pub round: Vec<f64>,
    /// A finer grid moves them no more.
    pub sure: bool,
}

pub(crate) fn settled(setup: &ThermalSetup) -> Res<Settled> {
    static HEAT: crate::kept::Kept<Res<Settled>> = crate::kept::Kept::new(64);
    let mut k = crate::kept::Key::new(7);
    k.word(hash_setup(setup, &ThermalOptions::default()));
    let make = || {
        let mut before: Option<Settled> = None;
        // (Two grids have agreed.)
        let mut agreed = false;
        // How far the last grid moved them, and how much warmer or colder than the room they get.
        let mut moved = (f64::INFINITY, 0.0);
        let thinnest = thermal::thinnest(setup);
        let walls = thermal::thinnest_round(setup);
        let joined = thermal::joined(setup);
        let round = walls.iter().flatten().copied().fold(f64::INFINITY, f64::min);
        for max_cells in CELLS {
            let mut opts = ThermalOptions { max_cells, budget: crate::sim::within(), ..ThermalOptions::default() };
            // (Cells already four to the thinnest wall do not get smaller by themselves.)
            opts.cell = before.as_ref().and_then(|b| b.opts.cell).map(|c| c / 1.4);
            let mut r = thermal::solve(setup, &opts);
            if let (Ok(now), Some(b)) = (&r, &before)
                && now.cells == b.r.cells
            {
                opts.cell = Some(b.r.cell / 1.4);
                r = thermal::solve(setup, &opts);
            }
            let r = match (r, before.take()) {
                (Ok(r), b) => {
                    let most = r.parts.iter().flat_map(|p| [p.max_c, p.min_c]).map(|t| (t - r.ambient_c).abs()).fold(0.0, f64::max);
                    // (Not known from one grid alone: all of it.)
                    let off = b.map_or(most, |b| r.parts.iter().zip(&b.r.parts).flat_map(|(n, o)| [n.max_c - o.max_c, n.min_c - o.min_c]).map(f64::abs).fold(0.0, f64::max));
                    let done = off <= (SETTLED * most).max(0.33);
                    moved = (off, most);
                    // (Two grids may agree by luck, and both be out by what cells of any size are: a thin round wall
                    // made of their steps carries a little more or less than it does. Up to 1.6%, against CalculiX.)
                    // (With fewer cells to a round wall than that is known of, what is off falls no faster than the cells
                    // get smaller: two and a half times what the last step made of it, or for all of it a quarter over how many
                    // cells there are. Half rings of 1.5 mm with four cells were 5% too cool at the far end.)
                    // (And once two grids agreed, what one made finer for its round walls moves is part of that: the shell of a
                    // box with round edges has no room for so many cells, and was "not proven" at 14 °C to spare.)
                    // (Of the parts it is joined to alone: a rod near a plate, with air between them, is no wall on its way.)
                    let warm = |k: usize| (r.parts[k].max_c - r.ambient_c).abs().max((r.parts[k].min_c - r.ambient_c).abs());
                    let steps: Vec<f64> = joined.iter().map(|all| {
                        let across = all.iter().filter_map(|&k| walls[k]).fold(f64::INFINITY, f64::min) / r.cell;
                        let most = all.iter().map(|&k| warm(k)).fold(0.0, f64::max);
                        if across < ACROSS { (off / (1.4 - 1.0)).max(0.25 * most / across).min(most) } else { 0.0 }
                    }).collect();
                    let sure = done || agreed && round < ACROSS * r.cell;
                    // (Heat that went nowhere is warmth not known.)
                    let lost = r.unbalanced;
                    before = Some(Settled { r: std::sync::Arc::new(r), opts, off: off.max(lost.max(0.02) * most), round: steps, sure });
                    agreed |= done;
                    // (One thinner than two cells has planes of its own at its faces.)
                    let cell = before.as_ref().map_or(0.0, |b| b.r.cell);
                    done && (thinnest >= ACROSS * cell || thinnest < 2.0 * cell) && round >= ACROSS * cell
                }
                // (No room for a finer one: the one before, and by how much it still moved.)
                (Err(_), Some(b)) => {
                    before = Some(Settled { off: 3.0 * b.off, round: b.round.iter().map(|x| 3.0 * x).collect(), ..b });
                    true
                }
                (Err(e), None) => return Err(format!("the heat solve refused: {e}")),
            };
            if r {
                break;
            }
        }
        let mut last = before.expect("solved at least once");
        if !last.sure && moved.0 <= NEARLY * moved.1 {
            last.off = last.off.max(3.0 * moved.0);
            last.sure = true;
        }
        Ok(last)
    };
    (*HEAT.get(k, make, |r| r.is_ok())).clone()
}

/// The heat solve of a case (made once per build, kept between builds by what it reads).
pub(crate) fn run(cx: &Cx, case: &str, c: &Climate) -> std::rc::Rc<Res<HeatRun>> {
    if let Some(r) = cx.heat_runs.borrow().get(case) {
        return r.clone();
    }
    let r = std::rc::Rc::new(solve(cx, case, c));
    cx.heat_runs.borrow_mut().insert(case.to_string(), r.clone());
    r
}

/// What stands in heat's way between two flat faces pressed on each other without paste, m² K/W.
const DRY: f64 = 1e-4;

/// What two parts are joined with, and how much of heat's way it is, m² K/W.
const KNOWN_CONTACTS: &[(&str, f64)] = &[
    // (0.1 mm of 3 W/m/K, and the last of the air.)
    ("paste", 4e-5),
    // (1 mm of a soft pad of 3 W/m/K.)
    ("pad", 3.5e-4),
    // (0.1 mm of epoxy.)
    ("glue", 4e-4),
    ("dry", DRY),
];

/// How well a surface of it radiates, clean and unpainted, against a black one.
fn radiates(m: &crate::material::Material) -> f64 {
    use ploceus_sim::material::Class;
    if let Some(e) = m.emissivity {
        return e;
    }
    match m.class {
        Class::Aluminium | Class::Metal => 0.1,
        Class::Stainless => 0.2,
        Class::Steel => 0.3,
        _ => 0.9,
    }
}

fn solve(cx: &Cx, case: &str, c: &Climate) -> Res<HeatRun> {
    let mut parts = Vec::new();
    let mut index = Vec::new();
    let mut assumed = Vec::new();
    let mut ref_assumed = Vec::new();
    let mut bare = Vec::new();
    // How the printed parts are filled, and which are so.
    let mut insides = Vec::new();
    for (i, p) in cx.ev.parts.iter().enumerate() {
        if p.body.is_none() || p.fixed {
            continue;
        }
        let Some(m) = cx.mesh(i) else { continue };
        let mut core = None;
        let mut emissivity = 0.9;
        // (What it holds, J/(m3 K); a circuit board's when not said.)
        let mut holds = 2.0e6;
        let k = if p.given && p.material.is_none() {
            ref_assumed.push(format!("`{}`", p.name));
            0.3
        } else {
            let (tm, guessed) = super::thermal_material(cx, i)?;
            if guessed {
                assumed.push(format!("`{}` is PLA", p.name));
            }
            if !p.given {
                core = crate::printing::core_of(p);
                if core.is_some() {
                    let n = crate::sim::mat::Inside::of(&crate::printer::current().for_part(p));
                    let how = format!("{} walls and {}% infill", trim(n.walls), trim((n.infill * 1000.0).round() / 10.0));
                    match insides.iter_mut().find(|x: &&mut (String, Vec<String>)| x.0 == how) {
                        Some(x) => x.1.push(format!("`{}`", p.name)),
                        None => insides.push((how, vec![format!("`{}`", p.name)])),
                    }
                }
            }
            holds = holds_of(p)?;
            emissivity = radiates(super::made_of(p)?.0);
            if emissivity < 0.5 && super::made_of(p)?.0.emissivity.is_none() {
                bare.push(format!("`{}`", p.name));
            }
            tm.k
        };
        parts.push(ThermalPart { core, holds, emissivity, ..ThermalPart::new(&p.name, super::solid_mesh(&m), k) });
        index.push(i);
    }
    if !ref_assumed.is_empty() {
        assumed.push(format!("{} like a circuit board without its copper (0.3 W/m/K): a `material` on it says better (`aluminium`, or one of your own: a board with copper planes has `conductivity: 10 W/m/K` or more)", ref_assumed.join(", ")));
    }
    let alike = insides.len() == 1;
    assumed.extend(insides.into_iter().map(|(how, of)| if alike { format!("printed parts conduct through {how}") } else { format!("{} printed with {how}", of.join(", ")) }));
    let (amb_c, amb_what) = c.ambient.clone().unwrap_or((25.0, "in a 25 °C room (no `ambient` line)".into()));
    let mut setup = ThermalSetup::new(parts, amb_c);
    setup.still = true;
    setup.contact = DRY;
    for (a, b, joint, text) in &c.contacts {
        let at = |p: usize| index.iter().position(|&i| i == p).ok_or_else(|| format!("`{text}`: `{}` is not in the heat solve (a fixed part)", cx.ev.parts[p].name));
        setup.joints.push((at(*a)?, at(*b)?, *joint));
    }
    if setup.parts.len() > 1 {
        let but = if c.contacts.is_empty() { "" } else { " but for the `contact` lines" };
        assumed.push(format!("parts that touch lie dry on each other{but} (1 cm² of joint: 1 °C per watt; `contact paste between a, b`: 0.4)"));
    }
    if setup.parts.len() > 1 && cx.ev.parts.iter().any(|p| !p.screws.is_empty()) {
        assumed.push("screws carry no heat across".into());
    }
    if !bare.is_empty() {
        assumed.push(format!("bare metal, which radiates next to nothing (painted or anodised it runs cooler: `material black from al6061 {{ finish: anodised }}`): {}", bare.join(", ")));
    }
    for s in &c.sources {
        let part = index.iter().position(|&i| i == s.part).ok_or_else(|| format!("`{}` puts heat into `{}`, which is not in the heat solve (a fixed part)", s.text, cx.ev.parts[s.part].name))?;
        if s.on.is_empty() {
            setup.sources.push(HeatSource { name: s.text.clone(), part, watts: s.watts, region: s.region });
        } else {
            let on = faces_of(Some(&setup.parts[part].mesh), &s.on, &s.within);
            setup.face_sources.push(FaceSource { name: s.text.clone(), part, watts: s.watts, on });
        }
    }
    for h in &c.held {
        // (What is fixed is not solved for: then it warms what lies on it.)
        let part = index.iter().position(|&i| i == h.part);
        let on = faces_of(part.map(|p| &setup.parts[p].mesh), &h.on, &h.within);
        setup.boundaries.push(Boundary::Held { part, on, temp_c: h.temp_c });
    }
    // Vented enclosures: inside faces see the air the airflow network gives (all the heat in
    // the air: a conservative bound); a fan stirs it.
    // (What is held by that air is off by as much as the air may be.)
    let mut ailost = 0.0f64;
    if let Ok(air) = super::air::run(cx, case, c).as_ref() {
        if let Some(w) = &air.unsaid {
            return Err(w.clone());
        }
        for e in &air.enclosures {
            if let Some(t) = e.air_c {
                ailost = ailost.max(air.off * (t - air.ambient_c).abs());
                let region = Region::Box { lo: e.lo, hi: e.hi };
                let (speed, way, streams) = super::air::past(e);
                setup.boundaries.push(if e.fans > 0 { Boundary::Blown { region, air_c: t, speed, way, streams } } else { Boundary::Still { region, air_c: t } });
                let how = if e.fans > 0 { format!(", blown past what is inside at {} m/s", trim((speed * 100.0).round() / 100.0)) } else { String::new() };
                let line = format!("air inside `{}` at {} °C from the airflow network{how}", cx.ev.parts[e.part].name, r1(t));
                if !assumed.contains(&line) {
                    assumed.push(line);
                }
            }
        }
    }
    let Settled { r, off, round, sure, .. } = settled(&setup)?;
    Ok(HeatRun { r, off: off + ailost, round: round.iter().map(|x| x + ailost).collect(), sure, setup: std::sync::Arc::new(setup), parts: index, assumed, ambient: (amb_c, amb_what) })
}

/// `temperature(part)`: its hottest point in the case's heat solve; `least`: its coldest, for a
/// check that all of it stays above something.
pub(crate) fn temperature(cx: &Cx, args: &[ploceus_lang::ast::Arg], least: bool) -> Res<Answer> {
    let first = super::sole(if least { "coldest" } else { "temperature" }, args)?.ok_or("`temperature` needs a part: `temperature(box)`")?;
    let i = cx.part_arg(first)?;
    let (case, c) = cx.climate(args)?;
    if c.sources.is_empty() && c.held.is_empty() {
        let amb = c.ambient_c();
        return Ok(Answer::Measure(amb + ZERO_C, Dim::TEMPERATURE, format!(" (nothing heats it: no `heat` line{}, so it sits at the room's {} °C; add `heat 2 W in board` for what gets warm)", if case == "main" { String::new() } else { format!(" in case {case}") }, trim(amb))));
    }
    let run = run(cx, &case, &c);
    let h = run.as_ref().as_ref().map_err(|e| e.clone())?;
    if let Some(e) = named(args, "after") {
        let after = cx.num(e, Dim::TIME, "after")?;
        let k = h.parts.iter().position(|&p| p == i).ok_or_else(|| format!("`{}` is not in the heat solve", cx.ev.parts[i].name))?;
        let w = crate::studies::over_time(&h.setup, thermal::Course::Warms)?;
        let (t, end) = if least { (w.min_at(k, after), w.steady.parts[k].min_c) } else { (w.max_at(k, after), w.steady.parts[k].max_c) };
        return Ok(Answer::Near(
            t + ZERO_C,
            Dim::TEMPERATURE,
            format!(" {}{} after {} goes on ({} °C in the end), {} [{}]", if least { "at its coldest " } else { "" }, long(after), heat_list(&c), r1(end), h.ambient.1, over(&w, h)),
            h.may(i),
        ));
    }
    let (t, at, mean) = h.part(i).ok_or_else(|| format!("`{}` is not in the heat solve", cx.ev.parts[i].name))?;
    let (t, at, of) = match h.coldest(i).filter(|_| least) {
        Some((cold, place)) => (cold, place, format!("its coldest, for a lower limit; mean {} °C, hottest {} °C", r1(mean), r1(t))),
        None => (t, at, format!("mean {} °C", r1(mean))),
    };
    Ok(Answer::Near(
        t + ZERO_C,
        Dim::TEMPERATURE,
        format!(" at {} ({of}) with {}, {}{} [{}]", pt(at), heat_list(&c), h.ambient.1, if case == "main" { String::new() } else { format!(", case {case}") }, h.tier(i)),
        h.may(i),
    ))
}

pub(crate) fn heat_list(c: &Climate) -> String {
    let mut v: Vec<String> = c.sources.iter().map(|s| format!("`{}`", s.text)).collect();
    v.extend(c.held.iter().map(|h| format!("`{}`", h.text)));
    // (One line can be on several lots of faces.)
    v.dedup();
    v.join(", ")
}

/// A time, said.
pub(crate) fn long(s: f64) -> String {
    match s {
        s if s < 90.0 => format!("{} s", trim(s.round())),
        s if s < 5400.0 => format!("{} min", r1(s / 60.0)),
        s if s < 172_800.0 => format!("{} h", r1(s / 3600.0)),
        _ => format!("{} days", r1(s / 86_400.0)),
    }
}

fn over(w: &thermal::Warming, h: &HeatRun) -> String {
    format!(
        "tier: conduction followed over {} moments on {} cells of {} mm, all of it at the room's temperature first{}",
        w.times.len(),
        w.steady.cells,
        trim((w.steady.cell * 100.0).round() / 100.0),
        if h.assumed.is_empty() { String::new() } else { format!("; assumes {}", h.assumed.join(", ")) }
    )
}

/// `heating_time(part, to: 60 degC)`: how long until its hottest place is that hot, from when the
/// heat goes on; `cooling_time(part, to: 40 degC)`: until all of it is that cool, from when it
/// goes off.
pub(crate) fn how_long(cx: &Cx, name: &str, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    super::studies::only(name, args, &["to", "case"])?;
    let cools = name == "cooling_time";
    let first = super::sole(name, args)?.ok_or_else(|| format!("`{name}` needs a part: `{name}(board, to: 60 degC)`"))?;
    let i = cx.part_arg(first)?;
    let part = &cx.ev.parts[i].name;
    let to = match named(args, "to") {
        Some(e) => cx.num(e, Dim::TEMPERATURE, "to")? - ZERO_C,
        None => return Err(format!("to what temperature? `{name}({part}, to: {} degC)`", if cools { 40 } else { 60 })),
    };
    let (case, c) = cx.climate(args)?;
    if c.sources.is_empty() && c.held.is_empty() {
        return Err(format!("nothing heats `{part}`: say what does, `heat 2 W in <part>` or `heat 60 degC on {part}.<feature>.<face>`"));
    }
    let run = run(cx, &case, &c);
    let h = run.as_ref().as_ref().map_err(|e| e.clone())?;
    let k = h.parts.iter().position(|&p| p == i).ok_or_else(|| format!("`{part}` is not in the heat solve"))?;
    let w = crate::studies::over_time(&h.setup, if cools { thermal::Course::Cools } else { thermal::Course::Warms })?;
    let end = w.steady.parts[k].max_c;
    let t = w.when(k, to, cools);
    let how = match (t, cools) {
        (Some(_), false) => format!(" to reach {} °C ({} °C in the end)", trim(to), r1(end)),
        (Some(_), true) => format!(" to cool to {} °C (from {} °C)", trim(to), r1(end)),
        (None, false) => format!(": it gets no warmer than {} °C", r1(end)),
        (None, true) => format!(": the room is at {} °C", r1(h.ambient.0)),
    };
    // (As far off as the times to the temperatures it may as well be at are.)
    let off = match t {
        _ if !h.sure => f64::INFINITY,
        Some(t) => [to - h.off(i), to + h.off(i)].map(|to| w.when(k, to, cools).map_or(f64::INFINITY, |x| (x - t).abs())).into_iter().fold(0.0, f64::max),
        None => [to - h.off(i), to + h.off(i)].iter().any(|&to| w.when(k, to, cools).is_some()).then_some(f64::INFINITY).unwrap_or(0.0),
    };
    Ok(Answer::Near(t.unwrap_or(f64::INFINITY), Dim::TIME, format!("{how}, with {} {}, {} [{}]", heat_list(&c), if cools { "gone off" } else { "going on" }, h.ambient.1, over(&w, h)), off))
}

/// `keeps_shape(part, in: car, load: light, margin: 10)`: its hottest temperature (an
/// environment preset plus its own heat, or the heat solve) against the glass transition or
/// heat-deflection temperature for how it is loaded.
///
/// With heat only in load cases and none named, each is looked at and the worst is the answer.
pub(crate) fn keeps_shape(cx: &Cx, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    let (case, c) = cx.climate(args)?;
    let hot: Vec<&(String, Climate)> = cx.climates.iter().filter(|(_, k)| k.refused.is_none() && !(k.sources.is_empty() && k.held.is_empty())).collect();
    if named(args, "case").is_some() || !(c.sources.is_empty() && c.held.is_empty()) || hot.is_empty() {
        return shape_in(cx, args, &case, &c).map(|a| a.0);
    }
    let mut worst: Option<(Answer, f64, &str)> = None;
    for (n, k) in hot {
        let (a, t) = shape_in(cx, args, n, k)?;
        if worst.as_ref().is_none_or(|w| t > w.1) {
            worst = Some((a, t, n));
        }
    }
    let (a, _, n) = worst.expect("a case with heat");
    Ok(match a {
        Answer::Verdict(pass, s) => Answer::Verdict(pass, format!("{s} (load case `{n}`, the hottest)")),
        a => a,
    })
}

/// `keeps_shape` in one case, and how hot the part gets there.
fn shape_in(cx: &Cx, args: &[ploceus_lang::ast::Arg], case: &str, c: &Climate) -> Res<(Answer, f64)> {
    let first = super::sole("keeps_shape", args)?.ok_or("`keeps_shape` needs a part: `keeps_shape(holder, in: car)`")?;
    let i = cx.part_arg(first)?;
    let name = cx.ev.parts[i].name.clone();
    let (m, guessed) = super::thermal_material(cx, i)?;
    let margin = match named(args, "margin") {
        Some(e) => cx.num(e, Dim::TEMP_DELTA, "margin")?,
        None => 10.0,
    };
    let loaded = cx.model.loads.iter().any(|lc| lc.loads.iter().any(|l| l.part == name));
    let load = match named(args, "load") {
        None => if loaded { Load::Light } else { Load::None },
        Some(e) => match &e.kind {
            ExprKind::Name(n) if n == "none" => Load::None,
            ExprKind::Name(n) if n == "light" => Load::Light,
            ExprKind::Name(n) if n == "heavy" => Load::Heavy,
            _ => Load::Stress(cx.num(e, Dim::PRESSURE, "load").map_err(|_| "`load:` is none, light (a clip, a cup holder), heavy (a bracket carrying a motor) or a stress in MPa".to_string())?),
        },
    };
    // Its own heat: how far the heat solve puts it above the room.
    let mut tier = "tier: reduced (heat-deflection table)".to_string();
    let rise = if c.sources.is_empty() && c.held.is_empty() {
        0.0
    } else {
        let run = run(cx, case, c);
        let h = run.as_ref().as_ref().map_err(|e| e.clone())?;
        let (t, _, _) = h.part(i).ok_or_else(|| format!("`{name}` is not in the heat solve"))?;
        h.known()?;
        tier = format!("{tier}; own heat from the {}", h.tier(i).trim_start_matches("tier: "));
        // (With what the grid may be off by on top: this is a yes or no.)
        t - h.ambient.0 + h.off(i)
    };
    let chk = match named(args, "in") {
        Some(e) => {
            let key = match &e.kind {
                ExprKind::Name(n) | ExprKind::Str(n) => n.clone(),
                _ => return Err("`in:` takes an environment: car, car_dashboard, sunny_window, outdoor_sun, heated_bed, hot_drink, dishwasher, …".into()),
            };
            let env = softening::environment(&key).ok_or_else(|| {
                let keys: Vec<&str> = softening::ENVIRONMENTS.iter().map(|e| e.key).collect();
                match ploceus_lang::diag::suggest(&key, keys.iter().copied()) {
                    Some(s) => format!("`{key}` is not an environment Ploceus knows: did you mean `{s}`?"),
                    None => format!("`{key}` is not an environment Ploceus knows: {}", keys.join(", ")),
                }
            })?;
            if c.held.is_empty() {
                // Only heat sources: their rise above the room carries over to the environment.
                softening::check_in(&name, &m, env, rise.max(0.0), load, margin)
            } else {
                // A held face is a temperature, not a rise: solve again with the environment as
                // the room, so a hot mug at 85 °C stays 85 °C in a 60 °C room.
                let mut there = c.clone();
                there.ambient = Some((env.temp_c, env.what.to_string()));
                let run = run(cx, &format!("{case} in {key}"), &there);
                let h = run.as_ref().as_ref().map_err(|e| e.clone())?;
                let (t, _, _) = h.part(i).ok_or_else(|| format!("`{name}` is not in the heat solve"))?;
                h.known()?;
                tier = format!("tier: reduced (heat-deflection table); temperature from the {} with the room at {} °C", h.tier(i).trim_start_matches("tier: "), trim(env.temp_c));
                softening::check(&name, &m, t + h.off(i), &format!("{} with {}", env.what, heat_list(c)), load, margin)
            }
        }
        None => {
            let amb = c.ambient.clone().unwrap_or((25.0, "in a 25 °C room".into()));
            let where_ = if rise > 0.05 { format!("with its own heat, {}", amb.1) } else { amb.1.clone() };
            softening::check(&name, &m, amb.0 + rise, &where_, load, margin)
        }
    };
    let pass = chk.verdict == softening::Verdict::Pass;
    let assumed = if guessed { format!("; assumes `{name}` is PLA (no material given)") } else { String::new() };
    Ok((Answer::Verdict(pass, format!("{} [{tier}{assumed}]", chk.message)), chk.temp_c))
}

/// The `heat:` facts: each case's solve, once there is heat.
pub(crate) fn facts(cx: &Cx) -> Vec<String> {
    let mut out = Vec::new();
    for (case, c) in &cx.climates {
        if c.sources.is_empty() && c.held.is_empty() {
            continue;
        }
        let run = run(cx, case, c);
        let label = if case == "main" { String::new() } else { format!(" (case {case})") };
        match run.as_ref() {
            Err(e) => out.push(format!("heat{label}: not solved: {e}")),
            Ok(h) => {
                let hot = h.r.parts.get(h.r.hottest).map_or("?".to_string(), |p| p.name.clone());
                let given = if c.sources.is_empty() { heat_list(c) } else { format!("{} W", trim((h.r.watts_in * 100.0).round() / 100.0)) };
                let mut s = format!(
                    "heat{label}: {given}, {}; hottest {} °C in `{hot}` at {}",
                    h.ambient.1,
                    r1(h.r.max_c),
                    pt(h.r.at)
                );
                let each: Vec<String> = h.r.parts.iter().filter(|p| p.max_c > h.ambient.0 + 0.5).map(|p| format!("`{}` up to {} °C", p.name, r1(p.max_c))).collect();
                if !each.is_empty() {
                    s += &format!(" ({})", each.join(", "));
                }
                // (Spaces a drop would fill, between parts that touch, say nothing.)
                for a in h.r.cavities.iter().filter(|a| a.volume >= 500.0) {
                    s += &format!("; sealed air {} ml at {} °C", trim((a.volume / 1000.0).round()), r1(a.temp_c));
                }
                // Each made part against its material's softening point, unloaded.
                for (k, &i) in h.parts.iter().enumerate() {
                    let p = &cx.ev.parts[i];
                    if p.given {
                        continue;
                    }
                    let Ok((m, _)) = super::thermal_material(cx, i) else { continue };
                    if let Some((lim, what)) = softening::softening_limit(&m, Load::None) {
                        let t = h.r.parts[k].max_c;
                        if t > lim - 10.0 {
                            let near = if t > lim { "past" } else { "within 10 °C of" };
                            s += &format!("; `{}` reaches {} °C, {near} its {what} ({} °C): `check keeps_shape({})`", p.name, r1(t), trim(lim), p.name);
                        }
                    }
                }
                s += &format!(" [{}]", h.tier_of_all());
                out.push(s);
                out.extend(h.r.notes.iter().map(|n| format!("heat{label}: note: {n}")));
            }
        }
    }
    out
}
