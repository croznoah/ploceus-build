//! Whether a part that is not printed can be made the way it says: machined, bent from sheet, cut
//! out of sheet, moulded or cast. What the shop would send it back for: a sharp corner no round
//! cutter leaves, a face no tool reaches, a bend tighter than the metal takes, a wall that will not
//! come out of its mould.
//!
//! Read off the part's own faces and edges, and rays and balls against its mesh. The limits are the
//! usual ones shops publish ([`rules`]), not any one shop's.

mod cutter;
mod flat;
mod mould;
pub mod pattern;
pub mod rules;
mod shape;

use crate::reads::{Fp, body_key};
use crate::material::{Class, Made, Of};
use crate::{Ev, Model, PartModel};
use ploceus_geom::Vec3;
use ploceus_lang::ast::{File, Item};
use ploceus_lang::diag::Diag;
use ploceus_lang::units::trim;

/// Something about a part that its way of making cannot do, or does badly.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub code: &'static str,
    /// In a few words, for a card: "Sharp inside corners".
    pub title: &'static str,
    /// What is wrong, how much of it, and against what.
    pub says: String,
    pub fix: String,
    /// The worst spot, and more of them.
    pub at: Vec3,
    pub more: Vec<Vec3>,
}

/// A part looked over for how it is made.
#[derive(Clone, Debug)]
pub struct Making {
    pub part: String,
    pub made: Made,
    pub material: &'static str,
    pub found: Vec<Finding>,
    /// What was looked at and is as it should be, in a few words each.
    pub good: Vec<String>,
    /// What it takes, for the digest: "2 setups", "2 mm sheet, 3 bends", "opens along z".
    pub takes: String,
    /// The directions a cutter comes from to reach all of it, the most useful first.
    pub setups: Vec<Vec3>,
    /// Laid flat, to be cut out (sheet, bent or not), or why it cannot be.
    pub flat: Option<Result<pattern::Flat, String>>,
}

/// Look `pm` over; `None` for a printed part, one bought in, or one that did not build.
pub fn of(pm: &PartModel) -> Option<Making> {
    let o = crate::material::of(pm)?;
    if pm.given || pm.fixed || o.made == Made::Printed {
        return None;
    }
    let b = pm.body.as_ref()?;
    let key = || Fp::new("making").key(body_key(b)).debug(&o).debug(&marks(pm)).end();
    let (found, good, takes, setups, flat) = crate::cache::memo(key, || look(pm, b, &o));
    Some(Making { part: pm.name.clone(), made: o.made, material: o.row.name, found, good, takes, setups, flat })
}

type Seen = (Vec<Finding>, Vec<String>, String, Vec<Vec3>, Option<Result<pattern::Flat, String>>);

/// Faces of a part that are judged for what they are, not as its walls and corners.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    pub feature: String,
    /// Inside a component, what the names of its faces begin with ("grip." of `knob.grip.flank`);
    /// `None`: every face of the feature.
    inner: Option<String>,
    kind: Marked,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Marked {
    /// Not judged: threads, which a tap or die cuts, and lettering, which is engraved.
    Skip,
    /// Relief on a face: a knurl is rolled or cut in one go, and none of them is a wall.
    Texture,
}

impl Mark {
    /// Whether it is of a face of `feature` whose name begins `at` (with its dot, or nothing).
    fn of(&self, feature: &str, at: &str) -> bool {
        self.feature == feature && self.inner.as_deref().is_none_or(|p| if p.is_empty() { at.is_empty() } else { at.starts_with(p) })
    }
}

fn marks(pm: &PartModel) -> Vec<Mark> {
    let own = |feature: &str, kind| Mark { feature: feature.to_string(), inner: None, kind };
    let textured = |s: &str| crate::texture::NAMES.iter().any(|n| s.strip_prefix(n).is_some_and(|r| r.starts_with(' ')));
    let lines = pm.features.iter().filter_map(|f| match &f.summary {
        s if s.starts_with("text \"") => Some(own(&f.name, Marked::Skip)),
        s if textured(s) => Some(own(&f.name, Marked::Texture)),
        _ => None,
    });
    pm.threads.iter().map(|t| own(&t.feature, Marked::Skip)).chain(lines).chain(pm.marks.iter().cloned()).collect()
}

/// The marks of a component, by the names its faces have where it is used: those of its `first`
/// feature are plain, the others begin with their own feature's.
pub(crate) fn inside(pm: &PartModel, first: &str) -> Vec<Mark> {
    let named = |m: Mark| {
        let rest = m.inner.unwrap_or_default();
        Mark { inner: Some(if m.feature == first { rest } else { format!("{}.{rest}", m.feature) }), feature: String::new(), kind: m.kind }
    };
    marks(pm).into_iter().map(named).collect()
}

fn look(pm: &PartModel, b: &ploceus_kernel::Body, o: &Of) -> Seen {
    let mut r = Report::default();
    let s = shape::Shape::new(b, &marks(pm));
    match o.made {
        Made::Machined => cutter::look(&s, o.row, &mut r),
        Made::Sheet => flat::bent(&s, o.row, &mut r),
        Made::Cut => flat::cut(&s, o.row, &mut r),
        Made::Moulded | Made::Cast if matches!(o.row.class, Class::Wood) || o.row.name.contains("foam") => {
            r.takes = "nothing".into();
            r.add("W0771", "Not a material that flows", &[], format!("{} cannot be melted and poured into a mould", o.row.name), "a material that can, or `made: machined` or `made: cut`".into());
        }
        Made::Moulded | Made::Cast => mould::look(&s, o.row, o.made, &mut r),
        Made::Printed => {}
    }
    let taps: Vec<(Vec3, Vec3, String)> = pm.threads.iter().filter(|t| t.internal).map(|t| (t.origin, t.dir, format!("tap `{}` {}", t.feature, t.size))).collect();
    let flat = match o.made {
        Made::Sheet => Some(pattern::bent(&s, o.row, &taps)),
        Made::Cut => flat::lies(&s, o.row).map(|(a, t, _)| pattern::cut(&s, a, t, &taps)),
        _ => None,
    };
    match &flat {
        Some(Err(stop)) if !stop.laps.is_empty() => r.add(
            "W0774",
            "Laps over itself laid flat",
            &stop.laps,
            stop.why.clone(),
            "all of a folded part is cut from one flat sheet, so no two pieces of it may need the same place on it".into(),
        ),
        Some(Err(stop)) => r.takes += &format!("{}no flat pattern: {}", if r.takes.is_empty() { "" } else { ", " }, stop.why),
        _ => {}
    }
    // (Not where the way its grain runs is said: the pattern lies along that.)
    let flat = flat.map(|f| f.map(|f| if pm.grain.is_none() { f.squared() } else { f }).map_err(|e| e.why));
    if let Some(Ok(f)) = &flat {
        if o.made == Made::Sheet {
            r.takes = format!("{} mm sheet, {}", mm(f.t), if f.folds.is_empty() { "no bends".into() } else { plural(f.folds.len(), "bend") });
        }
        r.takes += &format!(", {} × {} mm flat", mm(f.size.x.max(f.size.y)), mm(f.size.x.min(f.size.y)));
    }
    (r.found, r.good, r.takes, r.setups, flat)
}

#[derive(Default)]
struct Report {
    found: Vec<Finding>,
    good: Vec<String>,
    takes: String,
    setups: Vec<Vec3>,
}

impl Report {
    /// Several spots with one thing wrong, the worst first.
    fn add(&mut self, code: &'static str, title: &'static str, spots: &[Vec3], says: String, fix: String) {
        let at = spots.first().copied().unwrap_or(Vec3::ZERO);
        self.found.push(Finding { code, title, says, fix, at, more: spots.iter().skip(1).take(24).copied().collect() });
    }
    fn ok(&mut self, what: impl Into<String>) {
        self.good.push(what.into());
    }
}

/// `2.35`, `12.4`: a length for a sentence.
fn mm(x: f64) -> String {
    trim(if x < 10.0 { (x * 100.0).round() / 100.0 } else { (x * 10.0).round() / 10.0 })
}

/// A radius or size to suggest: rounded up to half a millimetre (a tenth, under one).
fn up(x: f64) -> f64 {
    if x < 1.0 { (x * 10.0 - 1e-6).ceil() / 10.0 } else { (x * 2.0 - 1e-6).ceil() / 2.0 }
}

/// As a sentence has it: "bent from sheet".
pub fn how(m: Made) -> &'static str {
    match m {
        Made::Printed => "printed",
        Made::Machined => "machined",
        Made::Sheet => "bent from sheet",
        Made::Cut => "cut from sheet",
        Made::Moulded => "moulded",
        Made::Cast => "cast",
    }
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// The thinnest walls under `least`, thinnest first: how thick and where. (A tooth is not a wall,
/// nor is the ridge of a knurl; what is left between one and a hole is.)
fn thin(s: &shape::Shape, least: f64, not: &dyn Fn(ploceus_kernel::FaceId) -> bool) -> Vec<(f64, Vec3, String)> {
    let all = if s.kinds.iter().all(|k| *k == shape::Of::Body) { crate::checks::walls(s.b, &[], &[], least) } else { crate::checks::walls_from(s.b, &[], least, &|f| s.body(f)) };
    let mut w: Vec<(f64, Vec3, String)> = all
        .into_iter()
        // (A sliver of a wall at a corner is not a wall.)
        .filter(|w| w.thick < least - 1e-3 && w.area > 1.0 && !s.skipped(w.faces.1) && !not(w.faces.0) && !not(w.faces.1))
        .map(|w| (w.thick, w.at, s.label(w.faces.0)))
        .collect();
    w.sort_by(|a, b| a.0.total_cmp(&b.0));
    w
}

/// With what its own lines ask that its way of making does not hold.
fn exact(ev: &Ev, pm: &PartModel, m: Option<Making>) -> Option<Making> {
    let mut m = m?;
    m.found.extend(crate::precision::too_fine(ev, pm));
    Some(m)
}

/// Notes and warnings for every part that is not printed.
pub(crate) fn finish(ev: &mut Ev, file: &File, model: &mut Model) {
    let looked = ploceus_kernel::par::map(&ev.parts.iter().collect::<Vec<_>>(), |pm| exact(ev, pm, of(pm)));
    let span_of = |name: &str| file.items.iter().find_map(|it| if let Item::Part(q) = it && q.name.name == name { Some(q.name.span) } else { None }).unwrap_or_default();
    for m in looked.into_iter().flatten() {
        // (A part with a feature missing is judged once it is whole.)
        if ev.parts.iter().any(|p| p.name == m.part && !p.failed.is_empty()) {
            continue;
        }
        // Warnings on a part that says how it is made; for one that leaves it open, only a note.
        let says = ev.parts.iter().any(|p| p.name == m.part && p.made.is_some());
        // (A tolerance is asked for, however the part came to be made.)
        for f in m.found.iter().filter(|f| says || f.code == "W0773") {
            ev.diags.push(Diag::warning(f.code, format!("`{}` ({}, {}): {}", m.part, m.material, how(m.made), f.says), span_of(&m.part)).path(m.part.clone()).fix(f.fix.clone()));
        }
        let mut good = if m.good.is_empty() { String::new() } else { format!("; {}", m.good.join(", ")) };
        if !says && !m.found.is_empty() {
            good += &format!("; to look at: {} (`made: {}` on the part makes these warnings)", m.found.iter().map(|f| f.says.as_str()).collect::<Vec<_>>().join("; "), m.made.word());
        }
        model.notes.push(crate::Note::new("N0760", format!("making: `{}`, {}, of {}: {}{good}", m.part, how(m.made), m.material, m.takes)));
        model.makings.push(m);
    }
}

/// `check makeable(a, b)`: each part can be made the way it is (a printed one: it prints without
/// support and fits the bed).
pub(crate) fn check(ev: &Ev, parts: &[&PartModel]) -> (bool, String) {
    let (mut bad, mut good) = (Vec::new(), Vec::new());
    for pm in parts {
        if crate::material::is_printed(pm) {
            let (ok, why) = crate::printing::check_printable(&[pm], &crate::printing::loads());
            if ok { good.push(why) } else { bad.push(why) }
            continue;
        }
        let pieces = pm.topology().map_or(1, |t| t.solids);
        if pieces > 1 && of(pm).is_some() {
            bad.push(format!("`{}` is in {pieces} separate pieces: each is a part of its own, to be made by itself", pm.name));
            continue;
        }
        if crate::infill::has_core(pm) && let Some(m) = of(pm) {
            bad.push(format!("`{}`, {}: the core inside it can only be printed", pm.name, how(m.made)));
            continue;
        }
        match exact(ev, pm, of(pm)) {
            // Bent from one sheet means it can be laid flat to be cut out first.
            Some(Making { made: Made::Sheet, flat: Some(Err(why)), found, .. }) if found.is_empty() => bad.push(format!("`{}` cannot be cut from one flat sheet as it is: {why}", pm.name)),
            Some(m) if m.found.is_empty() => good.push(format!("`{}` can be {}: {}", pm.name, how(m.made), m.takes)),
            // (All of it weighed and kept: `accept W0768 roof "second step at the bench"`.)
            Some(m) if m.found.iter().all(|f| ev.accepts.iter().any(|(c, p)| c == f.code && *p == pm.name)) => {
                let codes: std::collections::BTreeSet<&str> = m.found.iter().map(|f| f.code).collect();
                good.push(format!("`{}` can be {}, but for what is accepted ({})", pm.name, how(m.made), codes.into_iter().collect::<Vec<_>>().join(", ")));
            }
            Some(m) => bad.push(format!("`{}`, {}: {}", pm.name, how(m.made), m.found.iter().map(|f| f.says.as_str()).collect::<Vec<_>>().join("; "))),
            None if pm.body.is_none() => bad.push(format!("`{}` did not build", pm.name)),
            None => bad.push(format!("`{}` is not looked over: it is {}, so taken as there already (take that word off the part to have it judged)", pm.name, if pm.fixed { "`fixed`" } else if pm.bought { "`bought`" } else { "a `reference`" })),
        }
    }
    if bad.is_empty() { (true, good.join(", ")) } else { (false, bad.join("; ")) }
}

/// The size of what a part out of sheet is cut from, laid flat.
pub(crate) fn laid(pm: &PartModel) -> Result<ploceus_geom::Vec2, String> {
    match of(pm).and_then(|m| m.flat) {
        Some(Ok(f)) => Ok(f.size),
        Some(Err(why)) => Err(format!("`{}` has no flat pattern: {why}", pm.name)),
        None => Err(format!("a flat pattern is for a part out of sheet, and `{}` is not one: say `made: sheet` (bent) or `made: cut` on it", pm.name)),
    }
}

/// `setups(part)`: how many ways up a machined part is held.
pub(crate) fn setups(pm: &PartModel) -> Result<f64, String> {
    match of(pm) {
        Some(m) if m.made == Made::Machined => Ok(m.setups.len() as f64),
        _ => Err(format!("`setups` is for a machined part, and `{}` is not one: say `made: machined` on it", pm.name)),
    }
}
