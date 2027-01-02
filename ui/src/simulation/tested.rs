//! What each check found, part by part: the numbers the list counts, the cards of a check's page and
//! the rows of a part's.
use super::answers::{self, Answer, Case, Group, Status, figures, lower, shown, times};
use super::*;

/// How one thing did, in the order they are shown.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum How {
    Fails,
    ToFix,
    /// Solved, and too near its limit (or too rough an answer) to say that it holds.
    Unproven,
    /// Its simulation was not run yet (or is now).
    Unsolved,
    /// It passes, with next to nothing to spare.
    Close,
    Passes,
    /// What was asked could not be: something it needs is missing.
    Untested,
    /// Known, with nothing to hold it against.
    Plain,
}

impl How {
    /// Something to do about it.
    pub fn trouble(self) -> bool {
        matches!(self, How::Fails | How::ToFix)
    }
}

/// A figure against its limit, as a length.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bar {
    pub has: f64,
    pub need: Option<f64>,
    /// It is to be less than that.
    pub less: bool,
    /// What the whole length stands for.
    pub scale: f64,
    /// How many times over it holds, which counts for less the further it is past its limit.
    pub ratio: bool,
}

impl Bar {
    pub fn against(has: f64, need: f64, less: bool, ratio: bool) -> Bar {
        Bar { has, need: Some(need), less, scale: if ratio { need * 4. } else { has.max(need) * 1.18 }, ratio }
    }
    /// How many times over it holds.
    pub fn spare(&self) -> f64 {
        self.need.map_or(f64::INFINITY, |n| if self.less { n / self.has.max(1e-12) } else { self.has / n.max(1e-12) })
    }
}

/// What a click on a row picks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    None,
    Check(usize),
    /// A load case, as an index into `Frame::choices`.
    Load(usize),
    /// A heat case, as an index into the build's heat maps.
    Heat(usize),
    /// A place on the model, as an index into the part's own ([`answers::overhangs`], [`answers::findings`]).
    Spot(usize),
    /// The place of a warning, as an index into the build's.
    Fault(usize),
    /// A movement: what it runs into, as an index into the build's collisions, or that it is free.
    Moves(Option<usize>),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub value: String,
    pub how: How,
    pub bar: Option<Bar>,
    /// Under it: what it is held to.
    pub words: String,
    /// The same, short, for a card: "needs 1.5×".
    pub brief: String,
    /// All the build says of it.
    pub more: String,
    /// The same in plain words, for the row that is picked.
    pub says: String,
    pub pick: Pick,
}

impl Row {
    pub fn plain(name: &str, value: String, how: How) -> Row {
        Row { name: name.into(), value, how, bar: None, words: String::new(), brief: String::new(), more: String::new(), says: String::new(), pick: Pick::None }
    }
    /// Whether it or what else its card says of it fails. (What only comes near has nothing to fix.)
    pub fn fails(&self) -> bool {
        self.how == How::Fails || !self.says.is_empty() && self.says != NEARLY
    }
    /// Its card has no room for all the check says. (Of one that could not run, the agent is told.)
    fn quiet(&mut self) {
        if self.how != How::Untested {
            self.more.clear();
        }
    }
    pub fn under(self, words: String) -> Row {
        Row { words, ..self }
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub title: String,
    pub rows: Vec<Row>,
}

/// One part, as one check found it.
#[derive(Clone, Debug)]
pub struct Tested {
    /// "" for the whole design.
    pub part: &'static str,
    pub how: How,
    pub value: String,
    pub words: String,
    pub bar: Option<Bar>,
    pub blocks: Vec<Block>,
}

impl Tested {
    pub fn name(&self) -> String {
        title(self.part)
    }
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.blocks.iter().flat_map(|b| &b.rows)
    }

    /// How many of what was asked of it did how.
    pub fn counts(&self) -> Vec<(How, usize)> {
        count(&self.rows().map(|r| r.how).collect::<Vec<_>>())
    }

    /// What its one measure comes to, where its row does not say so.
    pub fn says(&self) -> &str {
        match self.rows().collect::<Vec<_>>()[..] {
            [one] if self.how == How::Plain => &one.says,
            _ => "",
        }
    }
}

/// How many there are of each, in the order of a check's bar.
pub(super) fn count(all: &[How]) -> Vec<(How, usize)> {
    let of = [How::Fails, How::ToFix, How::Unproven, How::Unsolved, How::Close, How::Passes, How::Untested];
    of.into_iter().map(|h| (h, all.iter().filter(|x| **x == h).count())).filter(|x| x.1 > 0).collect()
}

/// What a part is called on its page.
pub fn title(part: &str) -> String {
    if part.is_empty() { "Whole design".into() } else { runs::pretty(part) }
}

pub struct Found {
    pub group: Group,
    pub parts: Vec<Tested>,
    /// The one thing to say of it in the list.
    pub line: String,
    /// What all of it measures, where that is what the check is for.
    pub note: String,
    /// Nothing in the design asks for it.
    pub untested: bool,
    /// Why it cannot be made of this design, or nothing where it can.
    pub lacks: &'static str,
}

impl Found {
    pub fn part(&self, name: &str) -> Option<&Tested> {
        self.parts.iter().find(|p| p.part == name)
    }

    /// The page it opens on: with one part there is nothing to pick from.
    pub fn page(&self) -> Page {
        if let [one] = self.parts.as_slice() { Page::Part(self.group, one.part) } else { Page::Group(self.group) }
    }

    /// How the one that did worst did.
    pub fn how(&self) -> How {
        self.parts.iter().map(|p| p.how).min().unwrap_or(How::Plain)
    }

    /// How many of its parts did how (of one part: how many of what was asked of it).
    pub fn counts(&self) -> Vec<(How, usize)> {
        match self.parts.as_slice() {
            [one] => one.counts(),
            many => count(&many.iter().map(|p| p.how).collect::<Vec<_>>()),
        }
    }
}

/// Every check in the list, as it did. `cases`: how each of `Frame::choices` holds.
pub fn all(b: &Build, reads: &[Read], summary: &answers::Summary, cases: &[Case]) -> Vec<Found> {
    let none = SIMULATIONS.iter().filter(|g| summary.get(**g).is_none()).map(|&group| Found { group, parts: vec![], line: String::new(), note: String::new(), untested: true, lacks: lacks(b, group) });
    summary.groups.iter().map(|a| found(b, reads, a, cases)).chain(none).collect()
}

/// The simulations, listed for every design in the same order.
pub const SIMULATIONS: [Group; 12] = [Group::Strength, Group::Fatigue, Group::Vibration, Group::Heat, Group::HeatStress, Group::Together, Group::Welds, Group::Flexing, Group::Spare, Group::Motion, Group::Stability, Group::Water];

/// What a design is without that a simulation needs. (While it is still being built, or does not
/// build, that is not known.)
fn lacks(b: &Build, g: Group) -> &'static str {
    let loaded = b.analysis.as_ref().is_some_and(|m| m.loads.iter().any(|c| !c.supports.is_empty() && (!c.loads.is_empty() || c.gravity.is_some())));
    let held = b.analysis.as_ref().is_some_and(|m| m.loads.iter().any(|c| !c.supports.is_empty()));
    match g {
        _ if b.partial || b.errors > 0 => "",
        Group::Motion => "No part here moves.",
        // (How hot it gets can be asked of any part that is held, with no heat in the design.)
        Group::Vibration | Group::HeatStress if !held => "No part here is held in place.",
        Group::Welds => "No weld here carries a load.",
        Group::Fatigue | Group::Together | Group::Flexing | Group::Spare if !loaded => "Nothing here carries a load.",
        Group::Together => "No part under load touches another.",
        Group::Flexing => "No part under load bends far enough.",
        Group::Spare => "The parts under load are too close to their limit.",
        _ => "",
    }
}

/// What a check asks of one of its parts, as if it were all it asks.
pub fn of_part(b: &Build, reads: &[Read], a: &Answer, part: &str) -> Answer {
    let checks: Vec<usize> = a.checks.iter().copied().filter(|&i| parts_of(b, &b.checks[i], &reads[i]).contains(&part)).collect();
    let warnings: Vec<usize> = a.warnings.iter().copied().filter(|&i| about(b, &b.diags[i]) == part).collect();
    let any = |f: fn(&Check) -> bool| checks.iter().any(|&i| f(&b.checks[i]));
    let status = if any(|c| c.pass == Some(false)) {
        Status::Fail
    } else if warnings.iter().any(|&i| !answers::suggests(&b.diags[i])) {
        Status::Warning
    } else if any(|c| c.pass.is_none()) {
        Status::Error
    } else if any(|c| c.pass == Some(true)) {
        Status::Pass
    } else {
        Status::NotTested
    };
    Answer { checks, warnings, status, ..a.clone() }
}

/// The parts a part's page is about: that one, with those it fits or meets (none: all of them).
pub fn beside(b: &Build, a: &Answer, part: &'static str) -> Vec<&'static str> {
    if part.is_empty() || b.parts.len() < 2 || matches!(a.group, Group::Together) {
        return vec![];
    }
    let mut out = vec![part];
    if a.group == Group::Welds {
        let to = b.analysis.iter().flat_map(|m| &m.welds).filter_map(|w| if w.names.0 == part { Some(&w.names.1) } else if w.names.1 == part { Some(&w.names.0) } else { None });
        for p in to.filter_map(|n| b.part(n)) {
            if !out.contains(&p.name) {
                out.push(p.name);
            }
        }
    }
    if matches!(a.group, Group::Fit | Group::Motion) {
        let named = a.checks.iter().flat_map(|&i| arguments(&b.checks[i].text)).filter(|x| !x.contains(':')).map(|x| x.split('.').next().unwrap_or(x));
        let input = Some(part).filter(|_| a.group == Group::Motion).and_then(|p| crate::moving::input_of(b, p));
        let met = b.collisions.iter().filter(|c| input.is_some_and(|i| i.part == c.joint)).flat_map(|c| {
            let (other, moving) = crate::assembly::who_hits(&c.other);
            [Some(other), moving]
        });
        // (All that goes with it as well.)
        let with = input.into_iter().flat_map(|i| std::iter::once(&i.part).chain(&i.moves)).flat_map(|n| b.joints.iter().filter(move |j| j.part == *n).flat_map(|j| std::iter::once(&j.part).chain(&j.carries))).map(String::as_str);
        let met = met.chain(with.map(Some));
        for p in named.chain(met.flatten()).filter_map(|n| b.part(n)) {
            if !out.contains(&p.name) {
                out.push(p.name);
            }
        }
    }
    out
}

/// Rows of a check, by the part they are of, in the order they were first named.
#[derive(Default)]
struct By(Vec<(&'static str, Vec<Block>)>);

impl By {
    fn blocks(&mut self, part: &'static str) -> &mut Vec<Block> {
        let i = self.0.iter().position(|p| p.0 == part).unwrap_or_else(|| {
            self.0.push((part, vec![]));
            self.0.len() - 1
        });
        &mut self.0[i].1
    }
    fn add(&mut self, part: &'static str, title: &str, row: Row) {
        let blocks = self.blocks(part);
        match blocks.iter_mut().find(|b| b.title == title) {
            Some(b) => b.rows.push(row),
            None => blocks.push(Block { title: title.into(), rows: vec![row] }),
        }
    }
}

fn found(b: &Build, reads: &[Read], a: &Answer, cases: &[Case]) -> Found {
    let g = a.group;
    let mut by = By::default();
    // The checks that a row of another kind has said already.
    let mut said: Vec<usize> = vec![];
    match g {
        Group::Strength => strength(b, reads, a, cases, &mut by, &mut said),
        Group::Heat => heat(b, reads, a, &mut by, &mut said),
        Group::Fatigue => repeats(b, reads, a, cases, &mut by, &mut said),
        Group::Vibration => vibration(b, reads, a, &mut by, &mut said),
        Group::HeatStress => hot(b, reads, a, cases, &mut by, &mut said),
        Group::Together => together(b, reads, a, &mut by, &mut said),
        Group::Welds => welds(b, reads, a, &mut by, &mut said),
        Group::Flexing => flexing(b, reads, a, &mut by, &mut said),
        Group::Spare => spares(b, reads, a, &mut by, &mut said),
        Group::Printability => printing(b, a, &mut by),
        Group::Making => making(b, &mut by),
        Group::Motion => motion(b, a, &mut by, &mut said),
        _ => {}
    }
    checked(b, reads, a, &said, &mut by);
    if g == Group::Motion {
        moves(b, &mut by);
    }
    if g == Group::Stability {
        stands(b, &mut by);
    }
    if g == Group::Water {
        waters(b, &mut by);
    }
    for &i in &a.warnings {
        let d = &b.diags[i];
        // (Those are listed by the place they are at.)
        let placed = match g {
            Group::Printability => d.code == "W0751",
            Group::Making => answers::of_making(&d.code),
            Group::Motion => d.code == "W0570" && !b.collisions.is_empty(),
            _ => false,
        };
        if let Some((part, words)) = flexing::says(b, d) {
            // (Where a check of the part fails, that is what there is to fix.)
            if !by.blocks(part).iter().flat_map(|x| &x.rows).any(|r| r.how == How::Fails) && !by.blocks(part).iter().any(|x| x.title == TO_FIX) {
                by.add(part, TO_FIX, Row { brief: words.clone(), ..Row::plain("Cracks", String::new(), How::ToFix).under(words) });
            }
        } else if let Some(s) = Some(g).filter(|g| *g == Group::Strength).and_then(|_| strained::of(b, d, |p| by.0.iter().any(|x| x.0 == p && x.1.iter().any(|x| x.title == LOADS)))) {
            by.add(s.part, LOADS, s.card);
            by.add(s.part, TO_FIX, s.fix);
        } else if g == Group::Stability && d.code == "W0541" {
            // (A check that lets it go says so itself, and that it does.)
            let part = about(b, d);
            let known = by.blocks(part).iter().flat_map(|x| &x.rows).any(|r| r.value == LOOSE);
            if !known {
                let far = d.message.split_once("it turns ").and_then(|x| x.1.split_once(" deg")).map(|x| format!("Turns {}° by its own weight", x.0));
                by.add(part, STANDS, Row { pick: Pick::Moves(None), ..Row::plain("On its own", LOOSE.into(), How::ToFix) }.under(far.unwrap_or_else(|| "By its own weight".into())));
            }
            let pick = if faults::find(b, i).is_some() { Pick::Fault(i) } else { Pick::None };
            by.add(part, TO_FIX, Row { pick, more: d.message.clone(), ..Row::plain("Hook it on", String::new(), How::Plain) }.under("A peg needs a lip or hook at its end, a shelf holes as deep as its pins. Or screw it on.".into()));
        } else if !placed {
            let weld = welds::says(b, d);
            let words = weld.as_ref().map(|w| w.words.clone()).or_else(|| faults::says(d)).or_else(|| strained::unheld(d)).unwrap_or_else(|| d.fix.as_deref().map(panel::todo).unwrap_or_default());
            let pick = if faults::find(b, i).is_some() { Pick::Fault(i) } else { Pick::None };
            let (title, how) = if answers::suggests(d) { (SUGGESTION, How::Plain) } else { (TO_FIX, How::ToFix) };
            by.add(about(b, d), title, Row { name: weld.map_or_else(|| named(b, d), |w| w.named(Some(w.parts.1))), value: String::new(), how, bar: None, brief: String::new(), words, more: d.message.clone(), says: String::new(), pick });
        }
    }
    // (What there is to fix comes first: how it could be better waits until that is done.)
    for (_, blocks) in &mut by.0 {
        if blocks.iter().any(|b| b.title == TO_FIX) {
            blocks.retain(|b| b.title != SUGGESTION);
        }
    }
    if g == Group::Size {
        weights(b, &mut by);
    }
    let nothing = by.0.is_empty();
    // Not asked for, but its page can work it out for these.
    if nothing {
        for x in super::study::offers(b, g) {
            if !by.0.iter().any(|p| p.0 == x.part) {
                by.blocks(x.part);
            }
        }
    }
    let mut parts: Vec<Tested> = by.0.into_iter().map(|(part, blocks)| one(part, blocks)).collect();
    // (Those of a kind in the order they came: the heaviest first, or as the design has them.)
    parts.sort_by_key(|p| (p.how == How::Untested, p.how));
    let line = match g {
        _ if parts.first().is_some_and(|p| p.how == How::Unsolved) => Some(unanswered(&parts)),
        Group::Strength => weakest(&parts, cases),
        // (The design's own: of several, the one nearest to its limit.)
        Group::Other if parts.iter().all(|p| p.how >= How::Close) => {
            let rows = || parts.iter().flat_map(Tested::rows);
            let near = rows().filter(|r| r.bar.is_some_and(|b| b.need.is_some())).min_by(|x, y| x.bar.unwrap().spare().total_cmp(&y.bar.unwrap().spare()));
            near.filter(|_| rows().count() > 1).map(|r| format!("Closest to its limit: {}, {}", lower(&r.name), r.value))
        }
        Group::Motion if !b.collisions.is_empty() => {
            // (What hits it is named, unless that is the part itself.)
            parts.iter().find_map(|p| {
                let hit = p.rows().find(|r| r.how.trouble() && r.value.to_lowercase().contains("hits the"))?;
                Some(if hit.value.starts_with("Hits") { format!("{} {}", p.name(), lower(&hit.value)) } else { hit.value.clone() })
            })
        }
        _ => None,
    }
    .or_else(|| if SIMULATIONS.contains(&g) { worst(b, reads, &parts) } else { None });
    // (Of several, it says which.)
    let line = line.or_else(|| {
        let r = parts.iter().filter(|_| parts.len() > 1 && a.status == Status::Error).find_map(|p| Some((p, p.rows().find(|r| r.how == How::Untested)?)))?;
        Some(format!("{}: {}", r.0.name(), lower(&r.1.words)))
    });
    let note = if g == Group::Size { answers::whole_size(b) } else { String::new() };
    Found { group: g, parts, line: line.unwrap_or_else(|| a.short.clone()), note, untested: nothing, lacks: "" }
}

/// A part from its rows: what its card says is what is wrong with it, or what comes closest.
fn one(part: &'static str, mut blocks: Vec<Block>) -> Tested {
    for b in &mut blocks {
        b.rows.sort_by_key(|r| r.how);
    }
    // (What to do about it comes under what its loads do to it.)
    let loaded = blocks.iter().any(|b| matches!(b.title.as_str(), LOADS | SHAKES | STANDS | WATER));
    blocks.sort_by_key(|b| (loaded && matches!(b.title.as_str(), TO_FIX | SUGGESTION), b.rows.iter().map(|r| r.how).min()));
    let rows: Vec<&Row> = blocks.iter().flat_map(|b| &b.rows).collect();
    let spare = |r: &Row| r.bar.map_or(f64::INFINITY, |b| b.spare());
    let Some(worst) = rows.iter().min_by(|x, y| x.how.cmp(&y.how).then(spare(x).total_cmp(&spare(y)))) else {
        return Tested { part, how: How::Plain, value: String::new(), words: String::new(), bar: None, blocks };
    };
    let fix: Vec<&&Row> = rows.iter().filter(|r| r.how == How::ToFix).collect();
    let (value, mut words) = if worst.how == How::Untested {
        // (Why it was not says more than what was asked.)
        (worst.value.clone(), worst.words.clone())
    } else if worst.how == How::ToFix && fix.len() > 1 {
        let mut names: Vec<String> = vec![];
        for r in &fix {
            let name = if matches!(r.pick, Pick::Moves(_)) { &r.value } else { &r.name };
            if !names.iter().any(|x| x.eq_ignore_ascii_case(name)) {
                names.push(if names.is_empty() { name.clone() } else { lower(name) });
            }
        }
        (format!("{} problems", fix.len()), names.join(", "))
    } else if let Pick::Moves(_) = worst.pick {
        // (What it runs into says it all, with where; one that is free says how it goes.)
        (worst.value.clone(), if worst.how == How::Passes { worst.name.clone() } else { worst.words.clone() })
    } else if worst.value == COMES_OFF {
        (worst.value.clone(), "Nothing holds it in place".into())
    } else if worst.how == How::Plain && !worst.says.is_empty() {
        (worst.value.clone(), worst.says.clone())
    } else if worst.value.is_empty() {
        (worst.name.clone(), panel::todo(&worst.brief))
    } else {
        (worst.value.clone(), [worst.name.as_str(), &whole_figures(&worst.brief)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "))
    };
    // (What was tested says how it did, but not that this was all.)
    if matches!(worst.how, How::Close | How::Passes)
        && let Some(r) = rows.iter().find(|r| r.how == How::Untested)
    {
        words = [words, format!("{} not tested", lower(&r.name))].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
    }
    Tested { part, how: worst.how, value, words, bar: worst.bar, blocks }
}

/// "needs 1.5×", "may be 85 °C": with no break before a figure or its unit.
pub(super) fn whole_figures(s: &str) -> String {
    let all: Vec<char> = s.chars().collect();
    let digit = |i: usize| all.get(i).is_some_and(char::is_ascii_digit);
    (0..all.len()).map(|i| if all[i] == ' ' && (digit(i + 1) || i > 0 && digit(i - 1)) { '\u{a0}' } else { all[i] }).collect()
}

/// What the list says of any other simulation: what is wrong with the part that did worst, or which
/// comes nearest to its limit.
fn worst(b: &Build, reads: &[Read], parts: &[Tested]) -> Option<String> {
    let p = parts.first()?;
    let named = parts.len() > 1 && !p.part.is_empty();
    match p.how {
        How::Fails => {
            // (The one its card shows.)
            let spare = |r: &Row| r.bar.map_or(0., |b| b.spare());
            let of = |r: &&Row| if let Pick::Check(i) = r.pick { b.checks[i].pass == Some(false) } else { false };
            let row = p.rows().filter(|r| r.how == How::Fails).filter(of).min_by(|x, y| spare(x).total_cmp(&spare(y)))?;
            let Pick::Check(i) = row.pick else { return None };
            let said = if row.value == COMES_OFF { "comes off".into() } else { answers::wrong(&b.checks[i], &reads[i], p.part)? };
            Some(match (said.strip_prefix("'s "), named) {
                (Some(of), true) => format!("{}'s {of}", p.name()),
                (Some(of), false) => format!("Its {of}"),
                (None, true) => format!("{} {said}", p.name()),
                (None, false) => format!("It {said}"),
            })
        }
        How::Close | How::Passes => nearest(parts),
        _ => None,
    }
}

/// Of what holds, the one that comes nearest to its limit.
fn nearest(parts: &[Tested]) -> Option<String> {
    let near = parts.iter().filter(|p| p.bar.is_some_and(|b| b.need.is_some())).min_by(|x, y| x.bar.unwrap().spare().total_cmp(&y.bar.unwrap().spare()))?;
    Some(match (parts.len(), near.how) {
        (1, How::Close) => format!("Only just within its limit: {}", near.value),
        (1, _) => format!("Within its limit: {}", near.value),
        _ => format!("Closest to its limit: {}, {}", lower(&near.name()), near.value),
    })
}

/// "for the push load", "when fully loaded": the load a part is too weak for.
pub(super) fn when(load: &str) -> String {
    match () {
        _ if load.ends_with("loaded") => format!("when {load}"),
        _ if load.contains("load") => format!("for the {load}"),
        _ => format!("for the {load} load"),
    }
}

/// What the list says of strength: the part that is too weak, or the one nearest to it.
fn weakest(parts: &[Tested], cases: &[Case]) -> Option<String> {
    let several = parts.len() > 1;
    let load = |p: &Tested, how: How| p.rows().find_map(|r| if let Pick::Load(i) = r.pick { cases.get(i).filter(|_| r.how == how) } else { None }).map(|c| lower(&answers::case_name(&c.case)));
    let worst = parts.first()?;
    match worst.how {
        How::Fails => match load(worst, How::Fails) {
            Some(load) => {
                Some(format!("{} is too weak {}", if several { worst.name() } else { "It".into() }, when(&load)))
            }
            None if several => Some(format!("{}: {}, {}", worst.name(), lower(&worst.value), lower(&worst.words))),
            None => None,
        },
        How::ToFix => {
            let r = worst.rows().find(|r| r.how == How::ToFix)?;
            let name = worst.name();
            if worst.blocks.iter().any(|x| x.title == LOADS && x.rows.iter().any(|r| r.how == How::ToFix)) {
                return Some(strained::line(several.then_some(&name), r));
            }
            if !several {
                return Some(if r.value.is_empty() { r.name.clone() } else { r.value.clone() });
            }
            Some(match &r.value {
                // (Named as on its page, without the part: "Held only by its weld".)
                v if v.is_empty() && (r.name.starts_with("Held only by") || r.name.starts_with("Not held")) => format!("{} is {}", worst.name(), lower(&r.name)),
                v => format!("{}: {}", worst.name(), lower(if v.is_empty() { &r.name } else { v })),
            })
        }
        // (Of a part on its own: "Holds 43 times its load".)
        How::Passes if !several && worst.value.ends_with('×') => Some(format!("Holds {} times its load", worst.value.trim_end_matches('×'))),
        How::Close | How::Passes => nearest(parts),
        _ => None,
    }
}

/// A warning on the page of the part it is about: "Lamp arm has a sharp inside corner" says there
/// "Sharp inside corner".
fn of_itself(warning: &str, part: &str) -> String {
    let Some(rest) = warning.strip_prefix(&title(part)).and_then(|r| r.strip_prefix(' ')) else { return warning.into() };
    let rest = ["has a ", "is "].iter().find_map(|w| rest.strip_prefix(w)).unwrap_or(rest);
    let mut c = rest.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// What a warning is called on its part's page.
pub(super) fn named(b: &Build, d: &crate::real::Diag) -> String {
    of_itself(&answers::warning(d), about(b, d))
}

/// Which parts have no answer yet.
fn unanswered(parts: &[Tested]) -> String {
    let names: Vec<String> = parts.iter().filter(|p| p.how == How::Unsolved).map(|p| p.name()).collect();
    match names.as_slice() {
        _ if parts.len() < 2 => "Not solved yet".into(),
        [one] => format!("{one} is not solved yet"),
        [one, two] => format!("{one} and {} not solved yet", lower(two)),
        [one, rest @ ..] => format!("{one} and {} more not solved yet", rest.len()),
        [] => String::new(),
    }
}

/// The part a warning is about: the first its words name.
pub(super) fn about(b: &Build, d: &crate::real::Diag) -> &'static str {
    if let Some(w) = welds::says(b, d) {
        return w.parts.0;
    }
    if let Some(w) = flexing::says(b, d) {
        return w.0;
    }
    // (Two that snap together: the one that has to bend.)
    if d.code == "W0585"
        && let Some(p) = d.message.split('`').nth(5).and_then(|n| b.part(n))
    {
        return p.name;
    }
    let named = d.message.split('`').skip(1).step_by(2).chain(d.message.split([':', ' ']).take(1));
    named.filter_map(|n| b.part(n.split('.').next()?.trim())).map(|p| p.name).next().unwrap_or_else(|| whole(b))
}

/// What is about no part by name: the one there is, or all of them.
fn whole(b: &Build) -> &'static str {
    let mut ours = b.parts.iter().filter(|p| p.made_here());
    match (ours.next(), ours.next()) {
        (Some(p), None) => p.name,
        _ => "",
    }
}

/// The arguments of the call a check measures with.
pub(super) fn arguments(text: &str) -> Vec<&str> {
    let Some(from) = answers::measure(text).and_then(|m| text.find(&format!("{m}(")).map(|i| i + m.len() + 1)) else { return vec![] };
    let (mut depth, mut start, mut out) = (0, from, vec![]);
    for (i, c) in text[from..].char_indices().map(|(i, c)| (from + i, c)) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' if depth == 0 => {
                out.push(text[start..i].trim());
                return out;
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(text[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out
}

pub(super) fn argument<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    arguments(text).into_iter().find_map(|a| a.strip_prefix(key)?.trim_start().strip_prefix(':')).map(str::trim)
}

/// The parts a check is about: the one it measured, or each that it asks the same of.
pub fn parts_of(b: &Build, c: &Check, r: &Read) -> Vec<&'static str> {
    if let Some(p) = r.value.as_deref().and_then(|v| v.split('`').nth(1)).and_then(|n| b.part(n)) {
        return vec![p.name];
    }
    let mut of: Vec<&'static str> = vec![];
    for a in arguments(&c.text).into_iter().filter(|a| !a.contains(':')) {
        if let Some(p) = b.part(a.split('.').next().unwrap_or(a).trim())
            && !of.contains(&p.name)
        {
            of.push(p.name);
        }
    }
    let each = matches!(answers::measure(&c.text), Some("single_solid" | "fits_bed" | "printable" | "min_wall" | "makeable" | "overhang_area" | "meshes"));
    if !each {
        of.truncate(1);
    }
    // (One that fails says of which.)
    if c.pass == Some(false) {
        let named: Vec<_> = of.iter().copied().filter(|p| c.detail.contains(&format!("`{p}`"))).collect();
        if !named.is_empty() && each && answers::measure(&c.text) != Some("meshes") {
            of = named;
        }
    }
    if of.is_empty() { vec![whole(b)] } else { of }
}

/// What a check was asked under: "With 1 kg", "Parked car".
fn given(text: &str) -> Option<String> {
    let said = |v: &str| answers::quantity(v).map(|q| shown(&q)).unwrap_or_else(|| v.replace('_', " "));
    if let Some(c) = argument(text, "case") {
        return Some(answers::case_name(c));
    }
    [("load", "With"), ("slope", "On a slope of"), ("push", "Pushed with"), ("from", "From"), ("after", "After"), ("for", "After"), ("to", "To")].into_iter().find_map(|(key, word)| Some(format!("{word} {}", said(argument(text, key)?))))
}

/// A margin in few digits, unless those would say that it is the limit when it is not.
pub(super) fn margin(v: f64, need: Option<f64>) -> String {
    if need.is_some_and(|n| v != n && times(v) == times(n)) { format!("{}×", figures(v)) } else { times(v) }
}

/// A margin asked for, as it was asked: 3.25× is not 3.3×.
fn asked(n: f64) -> String {
    if (n * 10. - (n * 10.).round()).abs() > 1e-6 { format!("{}×", figures(n)) } else { times(n) }
}

pub fn against(has: f64, need: f64, pass: bool) -> How {
    if !pass {
        How::Fails
    } else if need != 0. && (has - need).abs() < 0.02 * need.abs() {
        How::Close
    } else {
        How::Passes
    }
}

/// One check of the design as a row.
fn row(b: &Build, c: &Check, r: &Read, i: usize) -> Row {
    let name = answers::measure(&c.text);
    let label = name.map_or_else(|| answers::name(c, r), answers::label);
    let mut row = Row { name: label, value: String::new(), how: How::Plain, bar: None, words: String::new(), brief: String::new(), more: c.detail.clone(), says: String::new(), pick: Pick::Check(i) };
    let Some(pass) = c.pass else {
        (row.value, row.how) = if c.waits {
            ("Not solved".into(), How::Unsolved)
        } else if answers::unproven(c) {
            row.words = answers::why_not(b, c);
            (if answers::estimate(c) { "Estimate" } else { "Not proven" }.into(), How::Unproven)
        } else if c.detail.trim().is_empty() {
            ("Not measured".into(), How::Plain)
        } else {
            row.words = answers::why_not(b, c);
            ("Not tested".into(), How::Untested)
        };
        return row;
    };
    row.how = if pass { How::Passes } else { How::Fails };
    if let Some([what, yes, no]) = name.and_then(answers::brief_verdict) {
        row.value = if pass { yes } else { no }.into();
        row.name = what.into();
        row.words = given(&c.text).map(|g| g.strip_prefix("Pushed with ").filter(|_| what == "Pushed").map_or(g.clone(), |n| format!("With {n}"))).unwrap_or_default();
        row.brief = lower(&row.words);
        return row;
    }
    let bound = |less: bool| if less { ("At most", "may be") } else { ("At least", "needs") };
    if let Some(x) = answers::reading(c, r) {
        let ratio = answers::ratio(x.name) && x.value.1.is_empty();
        let say = |v: &(f64, String)| if ratio { asked(v.0) } else { shown(v) };
        row.value = if ratio { margin(x.value.0, Some(x.limit.0)) } else { shown(&x.value) };
        row.how = against(x.value.0, x.limit.0, pass);
        row.bar = (x.limit.0 > 0.).then(|| Bar::against(x.value.0, x.limit.0, x.less, ratio));
        let (at, needs) = bound(x.less);
        (row.words, row.brief) = (format!("{at} {}", say(&x.limit)), format!("{needs} {}", say(&x.limit)));
    } else {
        // (A limit that is worked out, or a value of the design's own.)
        let own = answers::limit(&c.text).and_then(|(less, right)| Some((less, answers::quantity(right)?)));
        row.value = r.value.as_deref().and_then(|v| answers::quantity(answers::bare(v))).map(|q| shown(&q)).unwrap_or_else(|| if pass { "Passes" } else { "Fails" }.into());
        let never = c.detail.contains(" is never");
        if never {
            row.value = "Never".into();
        }
        if r.value.as_deref().is_some_and(|v| v.starts_with("inf")) {
            row.value = answers::sentence(c, r);
        }
        if let (Some((less, need)), Some(has)) = (own.clone(), r.value.as_deref().and_then(answers::quantity)) {
            let (at, needs) = bound(less);
            row.how = against(has.0, need.0, pass);
            row.bar = (need.0 > 0. && has.0 >= 0.).then(|| Bar::against(has.0, need.0, less, false));
            (row.words, row.brief) = (format!("{at} {}", shown(&need)), format!("{needs} {}", shown(&need)));
        } else if let Some((less, need)) = own.filter(|_| never) {
            let (at, needs) = bound(less);
            (row.words, row.brief) = (format!("{at} {}", shown(&need)), format!("{needs} {}", shown(&need)));
        } else if let Some((less, _)) = answers::limit(&c.text) {
            row.words = match (less, pass) {
                (_, true) => "Within its limit",
                (true, false) => "Over its limit",
                (false, false) => "Under what it needs",
            }
            .into();
            row.brief = lower(&row.words);
        }
    }
    if name == Some("moves") && !pass && c.detail.contains("comes loose") {
        row.value = LOOSE.into();
        row.bar = Some(Bar { has: 1., need: None, less: true, scale: 1., ratio: false });
    }
    row
}

/// The design's own checks. Several that measure the same go under what that is, each by what
/// it was asked under.
fn checked(b: &Build, reads: &[Read], a: &Answer, said: &[usize], by: &mut By) {
    let mut of: Vec<(&'static str, usize)> = vec![];
    for &i in a.checks.iter().filter(|i| !said.contains(i)) {
        of.extend(parts_of(b, &b.checks[i], &reads[i]).into_iter().map(|p| (p, i)));
    }
    for &(part, i) in &of {
        let c = &b.checks[i];
        let mut row = row(b, c, &reads[i], i);
        let kind = answers::measure(&c.text);
        let same = |&&(p, j): &&(&'static str, usize)| p == part && kind.is_some() && answers::measure(&b.checks[j].text) == kind;
        let given = given(&c.text);
        let mut title = String::new();
        if let Some(gear) = answers::pair(&c.text) {
            // (Which gear is which part's is by the order they are named in.)
            let mine = arguments(&c.text).first().is_some_and(|x| x.split('.').next() == Some(part));
            row.name = format!("With {}", lower(&gear[mine as usize]));
        } else if of.iter().filter(same).count() > 1 {
            title = std::mem::replace(&mut row.name, given.unwrap_or_else(|| match kind {
                Some("moves") => "Nothing on it".into(),
                _ if c.text.contains('.') => answers::subject(c, &reads[i]).split(" of ").next().unwrap_or_default().to_string(),
                _ if a.group == Group::Heat => "Normal use".into(),
                _ => "Main load".into(),
            }));
            // (It is the row's name now.)
            if answers::brief_verdict(kind.unwrap_or_default()).is_some() {
                (row.words, row.brief) = Default::default();
            }
        } else if row.how == How::Untested
            && let Some(g) = given
        {
            row.name = g;
        } else if let Some(g) = given.filter(|_| row.bar.is_some()) {
            row.words = format!("{}, {}", row.words, lower(&g));
        }
        by.add(part, &title, row);
    }
}

// ---------------------------------------------------------------- what the build finds by itself

/// What pushes, as short as a load's card has room for: "0.5 N·m" of "0.5 N·m of twist".
fn short(amount: &str) -> String {
    let s = amount.trim_end_matches(" of twist").trim_end_matches(" of pressure");
    if s.eq_ignore_ascii_case("own weight") || s.eq_ignore_ascii_case("its own weight") { "Weight".into() } else { s.into() }
}

fn strength(b: &Build, reads: &[Read], a: &Answer, cases: &[Case], by: &mut By, said: &mut Vec<usize>) {
    let mut order: Vec<usize> = (0..cases.len()).collect();
    order.sort_by(|&x, &y| cases[x].safety.unwrap_or(f64::INFINITY).total_cmp(&cases[y].safety.unwrap_or(f64::INFINITY)));
    for i in order {
        let c = &cases[i];
        let Some(part) = b.part(&c.part).map(|p| p.name) else { continue };
        let need = c.need.unwrap_or(1.);
        let open = answers::of_safety(b, part, &c.case, answers::unproven);
        let how = match c.safety {
            Some(f) if f < need => How::Fails,
            None if c.status == Status::Fail => How::Fails,
            // (What a formula says meanwhile proves nothing.)
            _ if answers::of_safety(b, part, &c.case, |c| c.waits).is_some() => How::Unsolved,
            _ if open.is_some() => How::Unproven,
            Some(_) if c.status == Status::Measured => How::Plain,
            // (With no margin asked for, a thin one is worth a look.)
            Some(_) if c.need.is_none() && c.status == Status::Warning => How::Close,
            Some(f) => against(f, need, true),
            None if c.status == Status::Pass => How::Passes,
            // (With no check there is nothing that has yet to answer.)
            None => How::Plain,
        };
        let safety = c.safety.filter(|_| !matches!(how, How::Unsolved | How::Unproven));
        let value = match (safety, how) {
            (_, How::Unproven) => "Not proven".into(),
            (Some(f), _) => margin(f, Some(need)),
            (None, How::Passes) => "Passes".into(),
            (None, How::Fails) => "Fails".into(),
            (None, How::Plain) => "No check".into(),
            _ => "Not solved".into(),
        };
        let (words, brief) = match c.need {
            _ if how == How::Unproven => (open.map(|c| answers::why_not(b, c)).unwrap_or_default(), String::new()),
            None if how == How::Plain && safety.is_none() => Default::default(),
            Some(n) => (format!("At least {}", asked(n)), format!("needs {}", asked(n))),
            None => ("Breaks under 1×".into(), String::new()),
        };
        let row = Row { name: answers::case_name(&c.case), value, how, bar: safety.filter(|f| f.is_finite()).map(|f| Bar::against(f, need, false, true)), words, brief, more: short(&c.amount), says: { let x = bends(b, reads, c); bent(x.has.or(c.moved).map_or(if x.fails { How::Fails } else { How::Plain }, |mm| x.how(mm))) }, pick: Pick::Load(i) };
        by.add(part, LOADS, row);
    }
    // (Each load has said what those come to. One of a load that is not on the part has a row.)
    said.extend(a.checks.iter().copied().filter(|&i| {
        let t = &b.checks[i].text;
        t.starts_with("safety_factor(") && answers::plain(t) && cases.iter().any(|c| arguments(t).first() == Some(&c.part.as_str()) && argument(t, "case").is_none_or(|n| n == c.case))
    }));
}

/// What a design's vibration checks ask of a part, each a card of its page; and how far it may move
/// as it shakes, where the card of that shaking is of its strength.
pub const SHAKES: &str = "Shakes";
pub const SHAKEN_BEND: &str = "Deflection";

/// "1,500 rpm", "2,000–4,000 rpm": a speed as the design has it.
fn speed(at: &str) -> String {
    let say = |v: &str| answers::quantity(v).map_or_else(|| v.replace('_', " "), |q| shown(&q));
    let Some((from, to)) = at.split_once("..") else { return say(at) };
    let (from, to) = (say(from), say(to));
    let unit = to.rsplit_once(' ').map_or("", |x| x.1);
    format!("{}–{to}", from.strip_suffix(unit).map_or(from.as_str(), str::trim_end))
}

/// What a vibration check holds a part against, as its card is called.
fn shaken(text: &str) -> String {
    let at = argument(text, "at").map(speed);
    match (answers::measure(text), argument(text, "by"), at) {
        (Some("natural_frequency"), ..) => "Starts to shake".into(),
        (Some("resonance_gap"), _, Some(at)) => format!("Avoid {at}"),
        (_, _, Some(at)) => format!("Shaken at {at}"),
        (_, Some("truck"), _) => "Truck ride".into(),
        (_, Some("air_ride"), _) => "Air-sprung truck ride".into(),
        (_, Some("launch"), _) => "Rocket launch".into(),
        _ => "Shaken".into(),
    }
}

/// The checks that measure the same shaking (`shake_`) or the same heat (`heat_`) of the same part.
fn alike(kind: &str, a: &str, b: &str) -> bool {
    let of = |t: &str| {
        let mut all: Vec<String> = arguments(t).into_iter().filter(|x| !x.starts_with("fine")).map(|x| x.replace(' ', "")).collect();
        all.sort();
        all
    };
    let is = |t: &str| answers::measure(t).is_some_and(|m| m.starts_with(kind));
    is(a) && is(b) && of(a) == of(b)
}

/// The check that limits how far a part moves in the shaking that check `i` is of (or is that one).
pub fn shaken_bend(b: &Build, i: usize) -> Option<usize> {
    let of = |j: &usize| answers::measure(&b.checks[*j].text) == Some("shake_distance") && alike("shake_", &b.checks[i].text, &b.checks[*j].text);
    (0..b.checks.len()).find(of)
}

/// The same for how far a part bends as hot as check `i` has it.
pub fn hot_bend(b: &Build, i: usize) -> Option<usize> {
    let of = |j: &usize| answers::measure(&b.checks[*j].text) == Some("heat_deflection") && alike("heat_", &b.checks[i].text, &b.checks[*j].text);
    (0..b.checks.len()).find(of)
}

/// What a part is held against with the others it lies on, each a card of its page.
pub const JOINED: &str = "With the parts together";
const COMES_OFF: &str = "Comes off";

/// The two parts a check wants to stay on each other.
pub fn apart(b: &Build, c: &Check) -> Option<(&'static str, &'static str)> {
    let all = arguments(&c.text);
    let part = |i: usize| all.get(i).and_then(|a: &&str| b.part(a)).map(|p| p.name);
    (answers::measure(&c.text) == Some("joint_gap")).then(|| part(0).zip(part(1))).flatten()
}

fn together(b: &Build, reads: &[Read], a: &Answer, by: &mut By, said: &mut Vec<usize>) {
    for &i in &a.checks {
        let c = &b.checks[i];
        let named = answers::measure(&c.text).filter(|m| c.text.starts_with(&format!("{m}(")));
        let (Some(kind), &[part]) = (named, &parts_of(b, c, &reads[i])[..]) else { continue };
        said.push(i);
        let mut row = row(b, c, &reads[i], i);
        row.name = match (kind, apart(b, c)) {
            (_, Some((_, to))) => format!("Gap to {}", lower(&title(to))),
            ("assembly_safety", _) => "Strength".into(),
            _ => "Stress".into(),
        };
        row.quiet();
        if row.how == How::Fails && c.detail.contains(&format!("`{part}` comes loose")) || c.detail.contains("is unbounded") && c.detail.contains(" comes loose") {
            (row.value, row.bar) = (COMES_OFF.into(), None);
        } else if c.detail.contains("is unbounded") {
            // (One that breaks or strips holds nothing shut.)
            (row.value, row.bar) = ("Screw gives way".into(), None);
        } else if kind == "joint_gap" && reads[i].value.as_deref().and_then(answers::quantity).is_some_and(|q| q.0 < 0.0005) {
            row.value = "Closed".into();
        }
        if row.bar.is_none()
            && c.pass == Some(false)
            && let Some((less, Some(q))) = answers::limit(&c.text).map(|(less, right)| (less, answers::quantity(right)))
        {
            row.words = format!("{} {}", if less { "At most" } else { "At least" }, if kind == "assembly_safety" { asked(q.0) } else { shown(&q) });
        }
        let of = study::of_check(b, i);
        if row.how != How::Untested
            && let Some(of) = &of
        {
            row.more = pushed_on(b, of);
        }
        let case = argument(&c.text, "case").or_else(|| Some(of.as_ref()?.case.as_str()).filter(|c| *c != "main")).map(|c| lower(&answers::case_name(c)));
        let glue = argument(&c.text, "glued").filter(|g| *g != "false").map(|_| "glued".to_string());
        let tight = argument(&c.text, "tight").and_then(answers::quantity).map(|q| format!("screws at {}", shown(&q)));
        if row.how != How::Untested {
            row.words = [row.words.clone()].into_iter().chain(glue).chain(tight).chain(case).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ");
        }
        by.add(part, JOINED, row);
    }
}

/// All that pushes on a part solved with others: what is on the part itself, or without any, on them.
pub(super) fn pushed_on(b: &Build, of: &study::Asked) -> String {
    let all: Vec<_> = b.analysis.iter().flat_map(|m| &m.loads).filter(|c| c.name == of.case).flat_map(|c| &c.loads).filter(|l| !l.of_height).collect();
    let own: Vec<_> = all.iter().copied().filter(|l| l.part == of.part).collect();
    answers::total(if own.is_empty() { &all } else { &own }).unwrap_or_default()
}

/// What the welds of a part are held against, each a card of its page.
pub const WELDED: &str = "Welds";

fn welds(b: &Build, reads: &[Read], a: &Answer, by: &mut By, said: &mut Vec<usize>) {
    for &i in &a.checks {
        let c = &b.checks[i];
        let named = answers::measure(&c.text).filter(|m| c.text.starts_with(&format!("{m}(")));
        let (Some(kind), &[part]) = (named, &parts_of(b, c, &reads[i])[..]) else { continue };
        said.push(i);
        let mut row = row(b, c, &reads[i], i);
        row.name = match argument(&c.text, "cycles").and_then(answers::quantity) {
            Some(n) if kind == "weld_fatigue" => fatigue::times(n.0),
            _ if kind == "weld_fatigue" => "Repeated loads".into(),
            _ => "Strength".into(),
        };
        row.quiet();
        if row.how == How::Untested {
            if c.detail.contains("is not welded to anything") {
                row.words = "It is not welded to anything".into();
            }
        } else {
            let of = study::of_check(b, i);
            let mut much = of.as_ref().map(|of| pushed_on(b, of));
            // (Beside how many times it is there is no room for it.)
            if kind != "weld_fatigue" {
                row.more = much.take().unwrap_or_default();
            }
            let case = argument(&c.text, "case").or_else(|| Some(of.as_ref()?.case.as_str()).filter(|c| *c != "main")).map(|c| lower(&answers::case_name(c)));
            row.words = [row.words.clone()].into_iter().chain(case).chain(much).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ");
        }
        by.add(part, WELDED, row);
    }
}

/// What a part that bends a long way is held against, each a card of its page.
pub const FLEXES: &str = "Bent";

fn flexing(b: &Build, reads: &[Read], a: &Answer, by: &mut By, said: &mut Vec<usize>) {
    for &i in &a.checks {
        let c = &b.checks[i];
        let named = answers::measure(&c.text).filter(|m| c.text.starts_with(&format!("{m}(")));
        let (Some(kind), &[part]) = (named, &parts_of(b, c, &reads[i])[..]) else { continue };
        said.push(i);
        let mut row = row(b, c, &reads[i], i);
        row.name = match kind {
            "flex_strain" => "Stretch",
            "flex_force" => "Push force",
            _ => "Deflection",
        }
        .into();
        row.quiet();
        if row.how == How::Untested {
            if c.detail.contains("say how far") {
                row.words = "The design does not say how far it is pushed".into();
            }
            by.add(part, FLEXES, row);
            continue;
        }
        if reads[i].value.as_deref().is_some_and(|v| v.starts_with("inf")) || c.detail.contains("is unbounded") {
            (row.value, row.bar) = ("Folds over".into(), None);
            if let Some((less, Some(q))) = answers::limit(&c.text).map(|(less, right)| (less, answers::quantity(right))) {
                let q = if kind == "flex_strain" && q.1.is_empty() { (100. * q.0, "%".into()) } else { q };
                (row.words, row.brief) = (format!("{} {}", if less { "At most" } else { "At least" }, shown(&q)), format!("{} {}", if less { "may be" } else { "needs" }, shown(&q)));
            }
        } else if kind == "flex_strain"
            && let Some(x) = c.detail.split_once(" (").and_then(|x| x.1.split_once("% at ")).and_then(|x| x.0.parse::<f64>().ok())
        {
            // (The figure itself is to a tenth of a percent: too few to tell it from its limit.)
            row.value = format!("{}%", figures(x));
            if let Some(b) = &mut row.bar {
                *b = Bar::against(x, b.need.unwrap_or(x), b.less, false);
            }
        }
        let of = study::of_check(b, i);
        if let Some(of) = &of {
            row.more = pushed_to(b, of);
        }
        let case = argument(&c.text, "case").or_else(|| Some(of.as_ref()?.case.as_str()).filter(|c| *c != "main")).map(|c| lower(&answers::case_name(c)));
        row.words = [row.words.clone()].into_iter().chain(case).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ");
        by.add(part, FLEXES, row);
    }
}

/// How much of a part its loads do not need, each a card of its page.
pub const SPARES: &str = "Not needed";

fn spares(b: &Build, reads: &[Read], a: &Answer, by: &mut By, said: &mut Vec<usize>) {
    for &i in &a.checks {
        let c = &b.checks[i];
        let &[part] = &parts_of(b, c, &reads[i])[..] else { continue };
        said.push(i);
        let mut row = row(b, c, &reads[i], i);
        row.name = "Not needed".into();
        row.quiet();
        let asks = study::of_check(b, i).map(|x| x.ask);
        if let (Some(Ask::Spares { want, cases, .. }), true) = (asks, row.bar.is_some()) {
            // (How much is asked to stay is why it is as much as it is.)
            row.brief = lower(&row.words).replace("at most", "max");
            row.words = format!("{}, keeping a safety factor of {}", row.words, asked(want.safety));
            let one = |name: &String| b.analysis.iter().flat_map(|m| &m.loads).filter(|x| x.name == *name).flat_map(|x| &x.loads).filter(|l| l.part == part && !l.of_height).collect::<Vec<_>>();
            row.more = match &cases[..] {
                [name] => answers::total(&one(name)).unwrap_or_default(),
                all => format!("{} loads", all.len()),
            };
        }
        by.add(part, SPARES, row);
    }
}

/// How far a part is pushed, where the design says that; or how hard.
fn pushed_to(b: &Build, of: &study::Asked) -> String {
    let all: Vec<_> = b.analysis.iter().flat_map(|m| &m.loads).filter(|c| c.name == of.case).flat_map(|c| &c.loads).filter(|l| l.part == of.part && !l.of_height).collect();
    match all.as_slice() {
        [l] if l.moved.is_some() => format!("{} mm", figures(l.moved.unwrap_or_default())),
        _ => answers::total(&all).unwrap_or_default(),
    }
}

/// How hot a part is to carry its load, each a card of its page; and how far it may bend then,
/// where the card of that heat is of its strength.
pub const HOTS: &str = "As hot as it gets";
pub const HOT_BEND: &str = "Deflection";

fn hot(b: &Build, reads: &[Read], a: &Answer, cases: &[Case], by: &mut By, said: &mut Vec<usize>) {
    for &i in &a.checks {
        let c = &b.checks[i];
        let named = answers::measure(&c.text).filter(|m| c.text.starts_with(&format!("{m}(")));
        let (Some(kind), &[part]) = (named.filter(|m| matches!(*m, "heat_safety" | "heat_stress" | "heat_deflection")), &parts_of(b, c, &reads[i])[..]) else { continue };
        said.push(i);
        let mut row = row(b, c, &reads[i], i);
        let other = |j: &usize| *j != i && answers::measure(&b.checks[*j].text) != Some("heat_deflection") && alike("heat_", &c.text, &b.checks[*j].text);
        if kind == "heat_deflection" && a.checks.iter().any(|j| other(j)) {
            row.name = "Deflection".into();
            by.add(part, HOT_BEND, row);
            continue;
        }
        let case = argument(&c.text, "case").map(answers::case_name);
        let at = argument(&c.text, "at").and_then(answers::quantity);
        // (One that names no load case was judged by the worst of them.)
        let worst = c.detail.split_once(" in case ").and_then(|x| x.1.split_once(", the worst of ")).map(|x| x.0).filter(|c| *c != "main").map(answers::case_name);
        let mut after: Vec<String>;
        (row.name, after) = match (&at, case.or(worst.filter(|_| at.is_some()))) {
            (Some(q), case) => (format!("At {}", shown(q)).replace('-', "−"), case.map(|c| lower(&c)).into_iter().collect()),
            (None, case) => (case.unwrap_or("Normal use".into()), vec![]),
        };
        row.quiet();
        // (The load it carries, on its card as strength has it.)
        let of = study::of_check(b, i).and_then(|s| cases.iter().find(|c| c.part == part && c.case == s.case));
        let much = of.map(|c| short(&c.amount)).filter(|m| !m.is_empty());
        // (Or how hot its own heat makes it, where nothing says so.)
        let gets = c.detail.split_once(", up to ").and_then(|x| x.1.split_once(" °C")).filter(|_| at.is_none()).map(|x| format!("{} °C", x.0));
        if row.how != How::Untested {
            row.more = match gets {
                Some(gets) => {
                    after.extend(much);
                    gets
                }
                None => much.unwrap_or_default(),
            };
        }
        if row.bar.is_some() && !after.is_empty() {
            row.words = [row.words.clone()].into_iter().chain(after).collect::<Vec<_>>().join(", ");
        }
        if let Some(j) = hot_bend(b, i).filter(|j| *j != i) {
            row.says = bent(self::row(b, &b.checks[j], &reads[j], j).how);
        }
        by.add(part, HOTS, row);
    }
}

fn vibration(b: &Build, reads: &[Read], a: &Answer, by: &mut By, said: &mut Vec<usize>) {
    for &i in &a.checks {
        let c = &b.checks[i];
        // (One that compares or adds up several is a row, as any other.)
        let named = answers::measure(&c.text).filter(|m| c.text.starts_with(&format!("{m}(")));
        let (Some(kind), &[part]) = (named.filter(|m| *m == "natural_frequency" || *m == "resonance_gap" || m.starts_with("shake_")), &parts_of(b, c, &reads[i])[..]) else { continue };
        said.push(i);
        let mut row = row(b, c, &reads[i], i);
        let other = |j: &usize| *j != i && answers::measure(&b.checks[*j].text) != Some("shake_distance") && alike("shake_", &c.text, &b.checks[*j].text);
        if kind == "shake_distance" && a.checks.iter().any(|j| other(j)) {
            row.name = "Deflection".into();
            by.add(part, SHAKEN_BEND, row);
            continue;
        }
        row.name = shaken(&c.text);
        row.quiet();
        if row.bar.is_some() {
            if kind == "resonance_gap" {
                row.value += " away";
                row.words += " away";
            }
            if let Some(case) = argument(&c.text, "case") {
                row.words = format!("{}, {}", row.words, lower(&answers::case_name(case)));
            }
            // (Shaken as fast but another way: what is not the same is said.)
            if a.checks.iter().any(|&j| j != i && answers::measure(&b.checks[j].text) == Some(kind) && shaken(&b.checks[j].text) == row.name && kind.starts_with("shake_")) {
                let how: Vec<String> = ["by", "along", "lasts"].iter().filter_map(|k| Some(format!("{} {}", if *k == "lasts" { "for" } else { k }, speed(argument(&c.text, k)?)))).collect();
                row.words = [row.words.clone()].into_iter().chain(how).collect::<Vec<_>>().join(", ");
            }
        }
        if let Some(j) = shaken_bend(b, i).filter(|j| *j != i) {
            row.says = bent(self::row(b, &b.checks[j], &reads[j], j).how);
        }
        by.add(part, SHAKES, row);
    }
}

/// What a card says of how far its load bends the part, where its own figure does not: its page is
/// not to look all right where the list says it is not.
pub const NEARLY: &str = "Bends nearly too far";

fn bent(how: How) -> String {
    match how {
        How::Fails => "Bends too far".into(),
        How::Close => NEARLY.into(),
        _ => String::new(),
    }
}

/// How far a part bends in one load case, as the design's checks have it.
#[derive(Debug, PartialEq)]
pub struct Bends {
    /// What a check measured in this case (mm), and the most any allows in it.
    pub has: Option<f64>,
    pub most: Option<f64>,
    pub fails: bool,
}

impl Bends {
    pub fn how(&self, mm: f64) -> How {
        self.most.map_or(How::Plain, |most| against(mm, most, !self.fails && mm <= most))
    }
}

/// Whether a check only limits how far a part bends in this case. One that has no answer, or is of
/// one point, has a row of its own.
fn limits_bend(c: &Check, of: &Case) -> bool {
    c.pass.is_some() && c.text.starts_with("deflection(") && answers::plain(&c.text) && answers::limit(&c.text).is_some_and(|l| l.0) && arguments(&c.text).first() == Some(&of.part.as_str()) && argument(&c.text, "case").is_none_or(|n| n == of.case)
}

/// Whether the row under a part's loads says what this check does.
pub fn said_by_load(c: &Check, cases: &[Case]) -> bool {
    cases.iter().any(|of| limits_bend(c, of))
}

pub fn bends(b: &Build, reads: &[Read], of: &Case) -> Bends {
    let asks: Vec<usize> = (0..b.checks.len()).filter(|&i| limits_bend(&b.checks[i], of)).collect();
    // (One that names no case measured the one it is worst in.)
    let here = |i: &&usize| {
        let c = &b.checks[**i];
        let worst = c.detail.split_once(" in case ").map(|x| x.1.split(|x: char| !(x.is_alphanumeric() || x == '_')).next().unwrap_or_default());
        argument(&c.text, "case").or(worst).is_none_or(|n| n == of.case)
    };
    let most = asks.iter().filter_map(|&i| Some(answers::quantity(answers::limit(&b.checks[i].text)?.1)?.0)).reduce(f64::min);
    let has = asks.iter().filter(here).find_map(|&i| Some(answers::reading(&b.checks[i], &reads[i])?.value.0));
    let failed = |i: &&usize| b.checks[**i].pass == Some(false);
    let fails = asks.iter().filter(here).any(|i| failed(&i)) || asks.iter().any(|i| failed(&i)) && of.moved.zip(most).is_some_and(|(m, most)| m > most);
    Bends { has, most, fails }
}

/// The rows of what the build found wrong by itself, that no check of the design asked about.
pub const TO_FIX: &str = "The fix";
/// What it found that only could be better.
pub const SUGGESTION: &str = "Suggestion";
/// The heading over a part's loads.
pub const LOADS: &str = "Safety factor for each load";

/// The heading over how often a part's loads are to come and go.
pub const REPEATS: &str = "Loads that come and go";

/// How long a part is to last, each a card of its page: by how often that is, or by its load where
/// two are of as many times.
fn repeats(b: &Build, reads: &[Read], a: &Answer, cases: &[Case], by: &mut By, said: &mut Vec<usize>) {
    let often = |i: usize| {
        let c = &b.checks[i];
        let asked = argument(&c.text, "cycles").and_then(answers::quantity).map(|q| q.0);
        asked.or_else(|| Some(answers::cycles(c.detail.split_once(" for ")?.1)?.0)).map(fatigue::times)
    };
    let all: Vec<(usize, &'static str)> = a.checks.iter().filter(|&&i| b.checks[i].text.starts_with("fatigue(")).filter_map(|&i| Some((i, *parts_of(b, &b.checks[i], &reads[i]).first()?))).collect();
    for &(i, part) in &all {
        let c = &b.checks[i];
        said.push(i);
        let mut row = row(b, c, &reads[i], i);
        // (The load it is of, on its card as strength has it.)
        let of = answers::lasts(b, i, &reads[i]).and_then(|l| cases.iter().find(|c| c.part == part && c.case == l.case));
        let much = of.map(|c| short(&c.amount));
        row.quiet();
        let ways = argument(&c.text, "reversed") == Some("true");
        let load = argument(&c.text, "case").map(answers::case_name);
        let alike = all.iter().any(|&(j, p)| j != i && p == part && often(j) == often(i) && argument(&b.checks[j].text, "case") != argument(&c.text, "case"));
        let mut after = vec![];
        match (often(i), load) {
            (Some(n), Some(load)) if alike => {
                row.name = load;
                row.more = much.unwrap_or_default();
                after.push(n);
            }
            (Some(n), load) => {
                row.name = n;
                // (Beside so long a name there is no room for it.)
                after.extend(load.map(|l| lower(&l)).into_iter().chain(much));
            }
            (None, load) => row.name = load.unwrap_or("Repeated loads".into()),
        }
        if ways {
            after.push("both ways".into());
        }
        if !row.words.is_empty() && row.how != How::Untested {
            row.words = [row.words.clone()].into_iter().chain(after).collect::<Vec<_>>().join(", ");
        }
        if c.detail.contains("it breaks the first time") {
            row.value = "Breaks at once".into();
        }
        by.add(part, REPEATS, row);
    }
}

/// The heading over what a part's heat is held against.
pub const HEATS: &str = "Heat for each case";

/// How hot each part gets, against what the design asks of it: a card for each thing tested. One that
/// is not asked about has how warm it is in each case.
fn heat(b: &Build, reads: &[Read], a: &Answer, by: &mut By, said: &mut Vec<usize>) {
    let measure = |i: usize| answers::measure(&b.checks[i].text).filter(|m| b.checks[i].text.starts_with(&format!("{m}(")));
    let case = |i: usize| argument(&b.checks[i].text, "case");
    for &i in &a.checks {
        let c = &b.checks[i];
        let (Some(kind), &[part]) = (measure(i).filter(|m| matches!(*m, "temperature" | "keeps_shape" | "heating_time" | "cooling_time" | "air_rise" | "airflow")), &parts_of(b, c, &reads[i])[..]) else { continue };
        said.push(i);
        let mut row = row(b, c, &reads[i], i);
        row.quiet();
        let normal = case(i).map_or("Normal use".into(), answers::case_name);
        let to = |word: &str, key: &str| Some(format!("{word} {}", shown(&answers::quantity(argument(&c.text, key)?)?)));
        row.name = match kind {
            "temperature" => to("After", "after").unwrap_or_else(|| normal.clone()),
            "heating_time" => to("Heats to", "to").unwrap_or(row.name),
            "cooling_time" => to("Cools to", "to").unwrap_or(row.name),
            "air_rise" => "Air inside".into(),
            "airflow" => "Airflow".into(),
            _ => match argument(&c.text, "in") {
                Some(place) => heat::place_name(place),
                // (Beside a limit of its own in the same case, that is what this one is about.)
                None if a.checks.iter().any(|&j| measure(j) == Some("temperature") && case(j) == case(i) && parts_of(b, &b.checks[j], &reads[j]) == [part]) => "Keeps its shape".into(),
                None => normal.clone(),
            },
        };
        if kind == "keeps_shape"
            && let (Some(pass), Some((has, soft, most))) = (c.pass, heat::softens(b, i))
        {
            let need = shown(&(most, "°C".into()));
            row.value = shown(&(has, "°C".into()));
            row.how = against(has, most, pass);
            row.bar = Some(Bar::against(has, most, true, false));
            (row.words, row.brief) = (format!("At most {need}"), format!("softens at {}", shown(&(soft, "°C".into()))));
        }
        if row.value == answers::sentence(c, &reads[i]) {
            row.value = "Never".into();
        }
        if kind == "air_rise" && row.bar.is_some() {
            // (Over the air around it: not how hot it is.)
            row.value = format!("+{}", row.value);
            row.words = row.words.replacen("At most ", "At most +", 1).replacen("At least ", "At least +", 1);
        }
        if row.name != normal && !row.words.is_empty()
            && let Some(case) = case(i)
        {
            row.words = format!("{}, {}", row.words, lower(&answers::case_name(case)));
        }
        by.add(part, HEATS, row);
    }
    let Some(m) = b.analysis.as_deref() else { return };
    let asked: Vec<&'static str> = by.0.iter().map(|p| p.0).collect();
    for (k, map) in m.heat.iter().enumerate() {
        for (&at, of) in map.parts.iter().zip(&map.result.parts) {
            let Some(p) = m.parts.get(at).and_then(|p| b.part(&p.name)).filter(|p| !asked.contains(&p.name)) else { continue };
            let name = if map.case == "main" { "Normal use".into() } else { answers::case_name(&map.case) };
            by.add(p.name, HEATS, Row { pick: Pick::Heat(k), ..Row::plain(&name, shown(&(of.max_c, "°C".into())), How::Plain) }.under("No limit set".into()));
        }
    }
}

fn printing(b: &Build, a: &Answer, by: &mut By) {
    for p in &b.prints {
        let Some(part) = b.part(&p.part).map(|p| p.name) else { continue };
        let warned = a.warnings.iter().any(|&i| b.diags[i].code == "W0751" && about(b, &b.diags[i]) == part);
        let how = if warned { How::ToFix } else { How::Plain };
        let places = answers::overhangs(b, Some(part));
        for (i, s) in places.into_iter().enumerate() {
            by.add(part, "Needs support", Row { name: format!("Under the {}", lower(&s.name)), value: s.value, how, bar: None, words: String::new(), brief: String::new(), more: String::new(), says: String::new(), pick: Pick::Spot(i) });
        }
        let asked = a.checks.iter().any(|&i| b.checks[i].text.starts_with("printable(") && arguments(&b.checks[i].text).contains(&part));
        if p.analysis.support <= 0.5 && !asked {
            by.add(part, "", Row::plain("Support", "None".into(), How::Passes));
        }
    }
}

fn making(b: &Build, by: &mut By) {
    for m in &b.makings {
        let Some(part) = b.part(&m.part).map(|p| p.name) else { continue };
        for (i, (_, f)) in answers::findings(b, part).into_iter().enumerate() {
            let words = panel::todo(f.fix.split(": `draft").next().unwrap_or_default());
            by.add(part, TO_FIX, Row { name: f.title.into(), value: String::new(), how: How::ToFix, bar: None, brief: lower(&words), words, more: String::new(), says: format!("{}. {}", panel::spoken(&f.says).trim_end_matches('.'), panel::spoken(f.fix.split(": `draft").next().unwrap_or_default())), pick: Pick::Spot(i) });
        }
        if m.found.is_empty() {
            by.add(part, "", Row { name: crate::model_view::menu::made_title(m.made).into(), value: "Nothing in the way".into(), how: How::Passes, bar: None, words: String::new(), brief: String::new(), more: m.good.join(", "), says: String::new(), pick: Pick::None });
        }
    }
}

/// How something moves, each thing asked or found of it a card of its page.
pub const MOVES: &str = "Movement";

/// What the design says of one thing moved: "Turns 90°".
fn goes(j: &ploceus_eval::motion::Joint) -> String {
    use ploceus_eval::motion::JointKind;
    let far = (j.range.1 - j.range.0).abs();
    match j.kind {
        _ if j.endless => "Turns all the way".into(),
        JointKind::Slide if far < 1e-6 => "Slides".into(),
        _ if far < 1e-6 => "Turns".into(),
        JointKind::Slide => format!("Slides {} mm", figures(far)),
        _ => format!("Turns {}°", figures(far)),
    }
}

/// A place in a movement: "−32.5°".
pub(super) fn turned(v: f64, slides: bool) -> String {
    let v = (v * 10.).round() / 10. + 0.;
    format!("{}{}", figures(v), if slides { " mm" } else { "°" }).replace('-', "−")
}

/// Each thing that is moved by hand, with what it and all that goes with it runs into.
fn motion(b: &Build, a: &Answer, by: &mut By, said: &mut Vec<usize>) {
    use ploceus_eval::motion::JointKind;
    for i in &b.inputs {
        let (Some(part), Some(j)) = (b.part(&i.part).map(|p| p.name), b.joints.iter().find(|j| j.part == i.part)) else { continue };
        let slides = j.kind == JointKind::Slide;
        let own: Vec<usize> = (0..b.collisions.len()).filter(|&k| b.collisions[k].joint == j.part).collect();
        let cycle = a.checks.iter().copied().find(|&i| b.checks[i].text.starts_with("cycle(") && arguments(&b.checks[i].text).first() == Some(&part));
        // (One the design says is meant, or that is not in the way in the order things are moved,
        // is no trouble: the build does not warn of it.)
        let warned = own.is_empty() || b.diags.iter().any(|d| matches!(d.code.as_str(), "W0570" | "W0720") && own.iter().any(|&k| [Some(part), crate::assembly::who_hits(&b.collisions[k].other).1].into_iter().flatten().any(|n| d.message.contains(&format!("`{n}`")))));
        let prefix = format!("motion: `{part}` ");
        let ordered = b.notes.iter().any(|n| n.starts_with(&prefix) && n.contains("in the order of the `sequence`"));
        let failed = cycle.filter(|&i| b.checks[i].pass == Some(false));
        let how = if failed.is_some() { How::Fails } else if warned { How::ToFix } else { How::Plain };
        // (A check of its movement says the same: what it hits, or that it hits nothing.)
        said.extend(cycle.filter(|&i| b.checks[i].pass.is_some()));
        let name = if ordered { "Moved on its own".into() } else { goes(j) };
        let card = |value: String, how: How, words: String, pick: Option<usize>| Row { pick: Pick::Moves(pick), brief: words.clone(), ..Row::plain(&name, value, how).under(words) };
        if ordered && let Some(&k) = a.checks.iter().find(|&&i| b.checks[i].text.starts_with("sequence(")) {
            said.push(k);
            by.add(part, MOVES, Row { pick: Pick::Check(k), ..Row::plain("Moved in order", "Hits nothing".into(), How::Passes).under("In the steps the design gives".into()) });
        }
        // Everything it meets has one card, over however many stretches of its way.
        let mut done: Vec<&str> = vec![];
        for &k in &own {
            let c = &b.collisions[k];
            if done.contains(&c.other.as_str()) {
                continue;
            }
            done.push(&c.other);
            let (other, moving) = crate::assembly::who_hits(&c.other);
            let other = other.replace('_', " ");
            let other = other.trim();
            let hits = moving.filter(|m| *m != part).map_or(format!("Hits the {other}"), |m| format!("{} hits the {other}", runs::pretty(m)));
            let all: Vec<(f64, f64)> = own.iter().map(|&k| &b.collisions[k]).filter(|x| x.other == c.other).map(|x| (x.from.min(x.to), x.from.max(x.to))).collect();
            let (lo, hi) = crate::moving::range(i);
            let words = if how == How::Plain && !ordered { "The design says it may".into() } else { stretches(&all, (lo as f64, hi as f64), crate::moving::rest(i) as f64, i.endless, slides) };
            by.add(part, MOVES, card(hits, how, words, Some(k)));
        }
        if own.is_empty() {
            let with = b.parts.iter().filter(|p| p.name != part && crate::moving::input_of(b, p.name).is_some_and(|x| x.part == i.part)).count();
            let with = if with == 0 { String::new() } else { format!("With {with} other part{}", if with == 1 { "" } else { "s" }) };
            match failed.map(|k| jammed(&b.checks[k].detail)) {
                Some(Some(at)) => by.add(part, MOVES, card(format!("Jams at {at}"), How::Fails, String::new(), None)),
                Some(None) => by.add(part, MOVES, card("Hits something".into(), How::Fails, String::new(), None)),
                None => by.add(part, MOVES, card("Hits nothing".into(), How::Passes, with, None)),
            }
        }
    }
    // An order that is not all of anyone's range: with what is moved in the step that hits, or first.
    for &k in a.checks.iter().filter(|&&k| b.checks[k].text.starts_with("sequence(")) {
        let c = &b.checks[k];
        let Some(pass) = c.pass.filter(|_| !said.contains(&k)) else { continue };
        let first = if pass { c.text.split('"').nth(1).and_then(|s| s.split('=').next()) } else { c.detail.split('`').nth(1) };
        let Some(part) = first.and_then(|p| crate::moving::input_of(b, p.trim())).and_then(|i| b.part(&i.part)).map(|p| p.name) else { continue };
        said.push(k);
        let (value, how) = if pass { ("Hits nothing", How::Passes) } else { ("Hits something", How::Fails) };
        by.add(part, MOVES, Row { pick: Pick::Check(k), ..Row::plain("Moved in order", value.into(), how).under("In the steps the design gives".into()) });
    }
}

/// What is asked of how a part stands, each a card of its page.
pub const STANDS: &str = "Stands";
pub const WATER: &str = "Water";
pub(super) const LOOSE: &str = "Comes loose";

fn stands(b: &Build, by: &mut By) {
    use super::stability::{End, Try};
    for (_, blocks) in &mut by.0 {
        let mut rows = vec![];
        for x in std::mem::take(blocks) {
            for mut r in x.rows {
                let Pick::Check(i) = r.pick else { continue };
                let c = &b.checks[i];
                if !matches!(r.how, How::Untested | How::Unsolved | How::Plain) {
                    stood(&mut r, c, Try::of(b, c).map(|t| (t.end, t.tips as f64, t.slides as f64)));
                    r.quiet();
                    // (How hard it is pushed, beside that it is.)
                    if let Some(q) = answers::argument_of(&c.text, &["push", "load"]) {
                        r.more = shown(&q);
                        r.brief = [format!("with {}", r.more), r.brief].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
                    }
                }
                rows.push(r);
            }
        }
        if !rows.is_empty() {
            blocks.push(Block { title: STANDS.into(), rows });
        }
    }

    /// A card in the words of what it is: what is done to it, and how it takes that.
    fn stood(r: &mut Row, c: &Check, tried: Option<(End, f64, f64)>) {
        let deg = |v: f64| shown(&((v * 10.).round() / 10., "°".into()));
        let side = argument(&c.text, "toward").map(|w| match w {
            "+x" => " right",
            "-x" => " left",
            "+y" => " back",
            "-y" => " forward",
            "-z" => " down",
            "+z" => " up",
            _ => "",
        });
        let high = argument(&c.text, "at").and_then(answers::quantity).filter(|q| q.1 == "mm").map(|q| format!(", {} up", shown(&q))).unwrap_or_default();
        let end = tried.map(|t| t.0);
        match answers::measure(&c.text).unwrap_or_default() {
            "stays_upright" => {
                r.name = format!("Pushed{}{high}", side.unwrap_or_default());
                (r.words, r.brief) = Default::default();
                let n = |v: f64| shown(&(v, "N".into()));
                match (end, tried) {
                    (Some(End::Slides), Some((_, _, slides))) => (r.value, r.words) = ("Only slides".into(), format!("Slides from {}", n(slides))),
                    (_, Some((_, tips, _))) if tips > 0. && tips.is_finite() => {
                        r.words = format!("Tips from {}", n(tips));
                        if let Some(q) = argument(&c.text, "push").and_then(answers::quantity).filter(|q| q.1 == "N") {
                            r.bar = Some(Bar::against(q.0, tips, true, false));
                            if r.how != How::Fails {
                                r.how = against(q.0, tips, true);
                            }
                        }
                    }
                    (_, Some(_)) => {
                        r.words = "Any push is enough".into();
                        if end == Some(End::Rolls) {
                            r.value = "Rolls away".into();
                        }
                    }
                    _ => {}
                }
            }
            "stays_put" => {
                let slope = argument(&c.text, "slope").and_then(answers::quantity);
                r.name = slope.as_ref().map_or("On a slope".into(), |q| format!("On a {} slope", shown(q)));
                (r.words, r.brief) = Default::default();
                r.value = match end {
                    Some(End::Tips) => "Tips over",
                    Some(End::Rolls) => "Rolls away",
                    Some(End::Slides) => "Slides away",
                    _ => "Stays put",
                }
                .into();
                // (What rolls does on any.)
                if let (Some(q), Some((end, tips, slides))) = (slope, tried)
                    && end != End::Rolls
                {
                    let first = tips.min(slides);
                    r.words = if first > 0. { format!("{} from {}", if tips <= slides { "Tips" } else { "Slides" }, deg(first)) } else { "On any slope".into() };
                    r.bar = (first > 0.).then(|| Bar::against(q.0, first, true, false));
                    if r.how != How::Fails {
                        r.how = against(q.0, first, true);
                    }
                }
            }
            "tip_angle" => {
                r.name = argument(&c.text, "case").map_or("Tilted".into(), |n| format!("Tilted, {}", lower(&answers::case_name(n))));
                r.name.extend(posed(&c.text).map(|p| format!(", {p}")));
                let has = c.detail.split_once(" is ").and_then(|x| x.1.split(' ').next()?.parse::<f64>().ok());
                r.value = match has {
                    Some(v) if v < 0. && c.detail.contains("lift it off") => "Lifts off".into(),
                    Some(v) if v < 0. => "Falls over by itself".into(),
                    Some(0.) if c.detail.contains("it rolls") => "Rolls".into(),
                    Some(v) => format!("Tips past {}", deg(v)),
                    None => return,
                };
                if has.is_some_and(|v| v < 0.) {
                    r.bar = None;
                }
            }
            "lands" => {
                r.name = "Let go".into();
                (r.words, r.brief) = Default::default();
                let to = argument(&c.text, "in").or_else(|| argument(&c.text, "on")).map(|p| lower(&title(p.split('.').next().unwrap_or(p)))).unwrap_or_default();
                if r.how == How::Passes && !to.is_empty() {
                    r.value = format!("Lands {} the {to}", if argument(&c.text, "in").is_some() { "in" } else { "on" });
                } else if c.detail.contains("falls clear") {
                    r.value = format!("Misses the {to}");
                }
            }
            "moves" => {
                let pushed = argument(&c.text, "load").is_some();
                r.name = if pushed { format!("Pushed{}{high}", side.unwrap_or(" down")) } else { "On its own".into() };
                if r.value != LOOSE {
                    r.value = format!("Moves {}", r.value);
                } else {
                    // (How far is no matter then.)
                    r.bar = None;
                    (r.words, r.brief) = ("Nothing holds it there".into(), String::new());
                }
            }
            _ => {}
        }
    }
}

/// Each thing asked of the water on a part as a card, in the words of what it is.
fn waters(b: &Build, by: &mut By) {
    for (_, blocks) in &mut by.0 {
        let mut rows = vec![];
        for x in std::mem::take(blocks) {
            for mut r in x.rows {
                let Pick::Check(i) = r.pick else { continue };
                let c = &b.checks[i];
                if !matches!(r.how, How::Untested | How::Unsolved | How::Plain) {
                    wet(&mut r, c);
                    r.quiet();
                }
                rows.push(r);
            }
        }
        if !rows.is_empty() {
            blocks.push(Block { title: WATER.into(), rows });
        }
    }

    fn wet(r: &mut Row, c: &Check) {
        let none = r.value.starts_with("0 ");
        let (name, value) = match answers::measure(&c.text).unwrap_or_default() {
            "water_held" => ("Filled up", if none { "Holds nothing".into() } else { format!("Holds {}", r.value) }),
            "water_left" => ("Once drained", if none { "Nothing stays".into() } else { format!("{} stays", r.value) }),
            "drain_time" => ("Draining", if r.value == "Never" { "Never empties".into() } else if none { "Runs right off".into() } else { format!("Takes {}", r.value) }),
            _ => return,
        };
        (r.name, r.value) = (name.into(), value);
        if none {
            r.bar = None;
        }
        r.name.extend(posed(&c.text).map(|p| format!(", {p}")));
    }
}

/// How a check's joints are put: "arm at 90".
fn posed(text: &str) -> Option<String> {
    let at: Vec<String> = argument(text, "pose")?.trim_matches('"').split(',').filter_map(|x| x.split_once('=')).map(|(j, v)| format!("{} at {}", lower(&title(j.trim())), v.trim())).collect();
    Some(at.join(", "))
}

/// Where a movement stops short of what was asked: "120°".
pub(super) fn jammed(detail: &str) -> Option<String> {
    let (_, rest) = detail.split_once("can only go from ")?;
    let (went, asked) = rest.split_once(" of the ")?;
    let ((from, to), (first, _)) = (went.split_once(" to ")?, asked.split_once(" to ")?);
    // (The end it does get to is not where it locks.)
    let at = if from == first { to } else { from };
    Some(at.trim().replace('-', "−"))
}

/// Over what of its way it is in something: "From −32.5° on", going from where it is built.
pub(super) fn stretches(all: &[(f64, f64)], (lo, hi): (f64, f64), rest: f64, endless: bool, slides: bool) -> String {
    let at = |v: f64| turned(v, slides);
    let one = |&(a, b): &(f64, f64)| {
        // (What turns round and round has no end to be at.)
        let (low, high) = (a <= lo + 1e-3 && !endless, b >= hi - 1e-3 && !endless);
        let whole = a <= lo + 1e-3 && b >= hi - 1e-3;
        match () {
            _ if whole => "All the way".to_string(),
            _ if b - a < 0.05 => format!("At {}", at(a)),
            _ if a <= rest + 1e-3 && rest <= b + 1e-3 && !endless => if b - rest > rest - a { format!("From the start to {}", at(b)) } else { format!("From the start to {}", at(a)) },
            _ if high && a > rest => format!("From {} on", at(a)),
            _ if low && b < rest => format!("From {} on", at(b)),
            _ if b < rest => format!("From {} to {}", at(b), at(a)),
            _ => format!("From {} to {}", at(a), at(b)),
        }
    };
    match all {
        [x] => one(x),
        [x, y] => format!("{}, and {}", one(x), lower(&one(y))),
        _ => format!("At {} places in its range", all.len()),
    }
}

/// All that was asked of a movement in one box of cards, each by a name of its own.
fn moves(b: &Build, by: &mut By) {
    for (part, blocks) in &mut by.0 {
        let slides = b.joints.iter().any(|j| j.part == *part && j.kind == ploceus_eval::motion::JointKind::Slide);
        let mut rows = vec![];
        for x in std::mem::take(blocks) {
            for mut r in x.rows {
                let i = if let Pick::Check(i) = r.pick { Some(i) } else { None };
                let text = i.map_or("", |i| b.checks[i].text.as_str());
                if x.title != MOVES && !x.title.is_empty() {
                    r.name = format!("{}, {}", x.title, lower(&r.name));
                }
                if let Some(i) = i {
                    match answers::measure(text).or_else(|| text.split('(').next()).unwrap_or_default() {
                        "holds_at" => {
                            let at = b.checks[i].detail.strip_prefix("at ").and_then(|d| d.split(' ').next()).unwrap_or_default();
                            let v = at.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<f64>();
                            r.name = v.map_or("Let go".into(), |v| format!("Let go at {}", turned(v, slides)));
                            (r.words, r.brief) = Default::default();
                        }
                        "drive_torque" if slides => r.name = r.name.replace("Turns with", "Moves with"),
                        "sequence" if r.how == How::Fails => {
                            // "in step 2 (`rack` to 10 mm) `rack` runs into `seat` with …"
                            let d = &b.checks[i].detail;
                            let step = d.strip_prefix("in step ").and_then(|d| d.split(' ').next());
                            let two: Option<(&str, &str)> = d.split_once(") `").and_then(|(_, d)| Some((d.split('`').next()?, d.split_once(" runs into `")?.1.split('`').next()?)));
                            if let (Some(n), Some((x, y))) = (step, two) {
                                (r.name, r.value) = (format!("Step {n} of its order"), format!("{} hits the {}", runs::pretty(x), y.replace('_', " ").trim()));
                                (r.words, r.brief) = Default::default();
                            }
                        }
                        _ => {}
                    }
                }
                r.quiet();
                rows.push(r);
            }
        }
        if !rows.is_empty() {
            blocks.push(Block { title: MOVES.into(), rows });
        }
    }
}

fn weights(b: &Build, by: &mut By) {
    let mut made: Vec<(&'static str, f64)> = b.parts.iter().filter(|p| !p.reference).filter_map(|p| Some((p.name, answers::grams(b, p)?))).collect();
    made.sort_by(|x, y| y.1.total_cmp(&x.1));
    let (total, most) = (made.iter().map(|m| m.1).sum::<f64>(), made.first().map_or(0., |m| m.1));
    let plain = |name: &str, value: String| Row::plain(name, value, How::Plain);
    let alone = made.len() == 1;
    for (part, g) in made {
        let mut row = plain("Weight", answers::weight(g));
        if !alone {
            let share = (100. * g / total).round();
            row.says = if share < 1. { "Under 1% of the weight".into() } else { format!("{share}% of the weight") };
            row.bar = Some(Bar { has: g, need: None, less: true, scale: most, ratio: false });
        }
        // (What a check weighs is said by that.)
        if !by.blocks(part).iter().flat_map(|b| &b.rows).any(|r| r.name.starts_with("Weight")) {
            by.add(part, "", row);
        }
    }
    if alone || b.parts.iter().filter(|p| !p.reference).count() == 1 {
        let part = whole(b);
        by.add(part, "", plain("Size", answers::whole(&b.parts.iter().filter(|p| !p.reference).collect::<Vec<_>>())));
        let h = answers::heft(b);
        if h.metres > 0. {
            by.add(part, "", plain("Filament", format!("{} m", figures(h.metres))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(src: &str) -> (Build, Vec<Found>) {
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        let reads: Vec<Read> = b.checks.iter().map(|c| read(c, &b)).collect();
        let s = answers::summary(&b, &reads);
        let all = all(&b, &reads, &s, &answers::cases(&b));
        (b, all)
    }
    fn of(all: &[Found], g: Group) -> &Found {
        all.iter().find(|f| f.group == g).unwrap()
    }

    /// Two arms that hold a load each, one of them far too thin.
    const ARMS: &str = "design arms \"d\"
part thick material pla { b = box(60, 20, h: 12) }
part thin material pla { b = box(60, 20, h: 1.2) at {x: 0, y: 60} }
load 30 N at thick.b.side(+x) toward -z
fixed thick.b.side(-x)
load 30 N at thin.b.side(+x) toward -z
fixed thin.b.side(-x)
check safety_factor(thick) >= 2
check safety_factor(thin) >= 2
check min_wall(thick) >= 1 mm
";

    #[test]
    fn a_check_counts_its_parts_with_the_worst_first() {
        let (b, all) = found(ARMS);
        assert!(b.diags.iter().all(|d| !d.error), "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let f = of(&all, Group::Strength);
        assert_eq!(f.counts(), [(How::Fails, 1), (How::Passes, 1)]);
        assert_eq!(f.parts.iter().map(|p| p.part).collect::<Vec<_>>(), ["thin", "thick"]);
        assert_eq!((f.page(), f.how()), (Page::Group(Group::Strength), How::Fails));
        assert!(f.line.starts_with("Thin is too weak for the"), "{}", f.line);
        let bar = f.parts[0].bar.unwrap();
        assert!(bar.has < bar.need.unwrap() && bar.need == Some(2.));
        assert_eq!((f.parts[0].how, f.parts[1].how), (How::Fails, How::Passes));
    }

    #[test]
    fn a_vibration_check_is_a_card_of_what_shakes_it() {
        const POST: &str = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart post {\n  base = box(40, 20, h: 5)\n  arm = add box(5, 14, h: 50) on base.top at {x: -12}\n}\nfixed post.base.bottom\nload 30 g on post.arm.top\n";
        let checks = "check natural_frequency(post) >= 5000 Hz\ncheck resonance_gap(post, at: 1500 rpm) >= 0.2\ncheck shake_safety(post, at: 1000 rpm..1500 rpm, by: 0.2 mm) >= 1.5\ncheck shake_distance(post, by: 0.2 mm, at: 1000 rpm..1500 rpm) <= 0.0001 mm\ncheck shake_distance(post, by: truck) <= 90 mm\n";
        let (b, all) = found(&format!("{POST}{checks}"));
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let p = &of(&all, Group::Vibration).parts[0];
        let block = |t: &str| p.blocks.iter().find(|b| b.title == t).unwrap_or_else(|| panic!("no {t}"));
        let card = |n: &str| block(SHAKES).rows.iter().find(|r| r.name == n).unwrap_or_else(|| panic!("no {n} in {:?}", block(SHAKES).rows));
        assert_eq!(block(SHAKES).rows.len(), 4);
        assert_eq!((card("Starts to shake").how, card("Starts to shake").words.as_str()), (How::Fails, "At least 5,000 Hz"));
        let avoid = card("Avoid 1,500 rpm");
        assert!(avoid.value.ends_with("% away") && avoid.words == "At least 20% away" && avoid.brief == "needs 20%", "{avoid:?}");
        // How far it moves in a shaking is said by the card of that, and has one where it is all that is asked.
        assert_eq!(card("Shaken at 1,000–1,500 rpm").says, "Bends too far");
        assert_eq!((block(SHAKEN_BEND).rows.len(), block(SHAKEN_BEND).rows[0].how), (1, How::Fails));
        assert!(card("Truck ride").value.ends_with(" mm") && card("Truck ride").says.is_empty());
        assert!(block(SHAKES).rows.iter().all(|r| r.more.is_empty()));
        assert_eq!(shaken_bend(&b, 2), Some(3));
        assert_eq!(shaken_bend(&b, 1), None);
    }

    #[test]
    fn how_it_stands_is_told_by_what_is_done_to_it() {
        let src = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart sign { s = box(60, 14, h: 110) }\npart ball { s = sphere(d: 40) at {x: 90, y: 0, z: 20} }\npart slab { s = box(60, 60, h: 10) at {x: 200, y: 0, z: 0} }\npart shelf { s = box(60, 40, h: 6) at {x: 0, y: 140, z: 40} }\npart leg { l = box(10, 40, h: 40) at {x: -20, y: 140, z: 0} }\ncheck stays_upright(sign, push: 0.5 N)\ncheck tip_angle(sign) >= 15 deg\ncheck stays_put(ball, slope: 5 deg)\ncheck stays_upright(ball, push: 0.1 N)\ncheck stays_put(slab, slope: 25 deg)\ncheck stays_upright(slab, push: 0.5 N, toward: -x, at: 4 mm)\ncheck moves(shelf) <= 1 mm\n";
        let (b, all) = found(src);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let f = of(&all, Group::Stability);
        let said = |part: &str| {
            let p = f.parts.iter().find(|p| p.part == part).unwrap();
            assert_eq!(p.blocks[0].title, STANDS);
            p.blocks[0].rows.iter().map(|r| [&r.name, &r.more, &r.value, &r.words].map(String::as_str).join("|")).collect::<Vec<_>>()
        };
        assert_eq!(said("sign"), ["Pushed|0.5 N|Tips over|Tips from 0.07 N", "Tilted||Tips past 7.3°|At least 15°"]);
        assert_eq!(said("ball"), ["On a 5° slope||Rolls away|", "Pushed|0.1 N|Rolls away|Any push is enough"]);
        assert_eq!(said("slab"), ["On a 25° slope||Slides away|Slides from 16.7°", "Pushed left, 4 mm up|0.5 N|Only slides|Slides from 0.13 N"]);
        assert_eq!(said("shelf"), ["On its own||Comes loose|Nothing holds it there"]);
        // (The build warns of the same: that is what to do about it, not another card.)
        let shelf = f.parts.iter().find(|p| p.part == "shelf").unwrap();
        assert_eq!((shelf.value.as_str(), shelf.words.as_str(), shelf.blocks.last().unwrap().rows[0].name.as_str()), ("Comes loose", "On its own", "Hook it on"));
        let sign = f.parts.iter().find(|p| p.part == "sign").unwrap();
        assert_eq!((sign.value.as_str(), sign.words.replace('\u{a0}', " ").as_str()), ("Tips over", "Pushed, with 0.5 N"));
    }

    #[test]
    fn the_list_says_in_words_what_is_wrong() {
        let part = |name: &str, text: &str, value: &str| {
            let c = crate::real::Check { text: text.into(), pass: Some(false), detail: String::new(), waits: false, with: vec![] };
            let r = Read { part: None, value: Some(value.into()), load: None, at: None, why: String::new() };
            answers::wrong(&c, &r, name).unwrap_or_default()
        };
        assert_eq!(part("arm", "joint_gap(arm, base) <= 0.05 mm", "1.69 mm"), "lifts 1.69 mm off the base");
        assert_eq!(part("base", "joint_gap(arm, base) <= 0.05 mm", "1.69 mm"), "lifts 1.69 mm off the arm");
        assert_eq!(part("hook", "heat_safety(hook, at: 55 degC) >= 2", "0.79"), "is too weak at 55 °C");
        assert_eq!(part("latch", "flex_force(latch) <= 15 N", "18.2 N"), "is too hard to push");
        assert_eq!(part("sign", "tip_angle(sign) >= 15 deg", "7.3 deg"), "tips too easily");
        assert_eq!(part("arm", "weld_safety(arm) >= 1.5", "1.01"), "'s weld is too weak");
        assert_eq!(part("tray", "drain_time(tray) <= 10 s", "never"), "never drains");
        // (There is one line for it, about 42 letters long, and the part's name comes first.)
        for (g, names) in answers::MEASURES.iter().filter(|(g, _)| SIMULATIONS.contains(g) && *g != Group::Strength) {
            for (m, op) in names.iter().flat_map(|m| ["<= 1", ">= 1"].map(|op| (m, op))) {
                let said = part("part_a", &format!("{m}(part_a, part_b) {op}"), "2");
                assert!(said.chars().count() <= 34, "{g:?} {m} {op}: {said}");
            }
        }
    }

    #[test]
    fn parts_together_are_told_by_what_each_is_held_against() {
        let src = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart pot { body = box(50, 40, h: 20) }\npart lid { plate = box(50, 40, h: 5) at {x: 0, y: 0, z: 20} }\nloadcase pulled {\n  fixed pot.body.bottom\n  load 10 N on lid.plate.bottom toward +z\n}\ncheck assembly_safety(lid) >= 2\ncheck joint_gap(lid, pot) <= 0.1 mm\ncheck joint_gap(lid, pot, glued: true) <= 0.1 mm\ncheck assembly_stress(lid, glued: true) <= 20 MPa\ncheck assembly_safety(pot) >= 2\n";
        let (b, all) = found(src);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let f = of(&all, Group::Together);
        let lid = f.parts.iter().find(|p| p.part == "lid").unwrap();
        let said: Vec<_> = lid.blocks[0].rows.iter().map(|r| (r.name.as_str(), r.value.as_str(), r.words.as_str(), r.more.as_str())).collect();
        assert!(said.contains(&("Strength", "Comes off", "At least 2×, pulled", "10 N")), "{said:?}");
        assert!(said.contains(&("Gap to pot", "Comes off", "At most 0.1 mm, pulled", "10 N")), "{said:?}");
        assert!(said.contains(&("Gap to pot", "Closed", "At most 0.1 mm, glued, pulled", "10 N")), "{said:?}");
        assert!(said.iter().any(|r| r.0 == "Stress" && r.1.ends_with(" MPa") && r.2 == "At most 20 MPa, glued, pulled"), "{said:?}");
        // (A few kPa are as good as nothing of 20 MPa.)
        assert!(lid.blocks[0].rows.iter().find(|r| r.name == "Stress").unwrap().bar.is_some_and(|b| b.has < 0.01), "{said:?}");
        assert_eq!((lid.value.as_str(), lid.words.as_str()), ("Comes off", "Nothing holds it in place"));
        // (Its load never gets to what it sits on.)
        let pot = f.parts.iter().find(|p| p.part == "pot").unwrap();
        assert_eq!((pot.how, pot.words.as_str()), (How::Untested, "The lid comes off, so its load never gets here"));
    }

    #[test]
    fn a_hot_check_is_a_card_of_how_hot_it_is() {
        const ARM: &str = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG, infill: 100 }\npart arm {\n  plate = box(32, 6, h: 60)\n  bar = add box(14, 8, h: 80) on plate.side(+y) at {x: 0, z: 40}\n}\nfixed arm.plate.side(-y)\nload 10 N on arm.bar.top toward -z\n";
        let checks = "check heat_safety(arm, at: 55 degC) >= 2\ncheck heat_deflection(arm, at: 55 degC) <= 0.5 mm\ncheck heat_deflection(arm, at: 40 degC) <= 90 mm\ncheck heat_safety(arm, at: -20 degC) >= 2\ncheck heat_safety(arm) >= 2\n";
        let (b, all) = found(&format!("{ARM}{checks}"));
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let p = &of(&all, Group::HeatStress).parts[0];
        let block = |t: &str| p.blocks.iter().find(|b| b.title == t).unwrap_or_else(|| panic!("no {t}"));
        let card = |n: &str| block(HOTS).rows.iter().find(|r| r.name == n).unwrap_or_else(|| panic!("no {n} in {:?}", block(HOTS).rows));
        assert_eq!(block(HOTS).rows.len(), 4);
        // How far it bends as hot is said by the card of that, and has one where it is all that is asked.
        let hot = card("At 55 °C");
        assert_eq!((hot.how, hot.says.as_str(), hot.words.as_str(), hot.more.as_str()), (How::Passes, "Bends too far", "At least 2×", "10 N"));
        assert_eq!((block(HOT_BEND).rows.len(), block(HOT_BEND).rows[0].how), (1, How::Fails));
        assert!(card("At 40 °C").value.ends_with(" mm") && card("At 40 °C").says.is_empty());
        assert!(card("At −20 °C").how == How::Passes);
        // Of several load cases it has the number of the worst.
        let two = "loadcase resting {\n  fixed arm.plate.side(-y)\n  load 2 N on arm.bar.top toward -z\n}\nloadcase pulled {\n  fixed arm.plate.side(-y)\n  load 20 N on arm.bar.top toward -z\n}\ncheck heat_safety(arm, at: 55 degC) >= 2\ncheck shake_distance(arm, at: 1500 rpm, by: 0.2 mm) <= 90 mm\n";
        let (_, both) = found(&format!("{}{two}", ARM.split("fixed").next().unwrap()));
        let row = &of(&both, Group::HeatStress).parts[0].blocks[0].rows[0];
        assert!(row.bar.is_some() && row.words == "At least 2×, pulled" && row.more == "20 N", "{row:?}");
        assert!(of(&both, Group::Vibration).parts[0].blocks[0].rows[0].bar.is_some());
        // (Nothing warms it: that one could not be tested.)
        assert_eq!(card("Normal use").how, How::Untested);
        assert_eq!((hot_bend(&b, 0), hot_bend(&b, 1), hot_bend(&b, 3)), (Some(1), Some(1), None));
    }

    #[test]
    fn what_could_not_run_comes_last_and_is_never_dropped() {
        let more = "part peg material pla { b = box(20, 20, h: 12) at {x: 0, y: 120} }\nfixed peg.b.bottom\nloadcase storm {\n  load 5 N at thin.b.side(+x) toward -z\n}\n";
        let (_, all) = found(&format!("{ARMS}{more}check safety_factor(peg, case: storm) >= 2\ncheck safety_factor(thick, case: storm) >= 2\n"));
        let f = of(&all, Group::Strength);
        assert_eq!(f.parts.iter().map(|p| (p.part, p.how)).collect::<Vec<_>>(), [("thin", How::Fails), ("thick", How::Passes), ("peg", How::Untested)]);
        assert_eq!((f.parts[2].value.as_str(), f.parts[2].words.as_str()), ("Not tested", "Nothing pushes on it in the storm load"));
        // (One of its loads passed: the other still says that it did not run.)
        assert!(f.parts[1].words.ends_with("storm not tested") && f.parts[1].rows().any(|r| r.how == How::Untested), "{}", f.parts[1].words);
    }

    #[test]
    fn the_list_keeps_its_order_whatever_fails() {
        let of = |src: &str| {
            let all = found(src).1;
            (all.iter().map(|f| f.group).collect::<Vec<_>>(), self::tests::of(&all, Group::Strength).how())
        };
        let (bad, good) = (of(ARMS), of(&ARMS.replace("safety_factor(thin) >= 2", "safety_factor(thin) >= 0.01")));
        assert_eq!((bad.1, good.1), (How::Fails, How::Passes));
        assert_eq!(bad.0, good.0);
    }

    #[test]
    fn a_check_of_one_part_opens_on_it_and_counts_what_was_asked() {
        let (_, all) = found(include_str!("../../../examples/cantilever_hook.weave"));
        let f = of(&all, Group::Strength);
        assert_eq!(f.page(), Page::Part(Group::Strength, "hook"));
        assert!(f.counts().iter().map(|c| c.1).sum::<usize>() > 1);
        // The design's checks of it are said once, by its loads.
        assert_eq!(f.parts[0].rows().filter(|r| r.name.starts_with("Safety factor")).count(), 0);
    }

    #[test]
    fn how_far_a_part_bends_is_told_of_the_load_picked() {
        let src = |limits: &str| {
            format!(
                "design d \"d\"\npart arm material pla {{ b = box(60, 20, h: 6) }}\nfixed arm.b.side(-x)\nloadcase daily {{\n  load 10 N on arm.b.side(+x) toward -z\n}}\nloadcase pulled {{\n  load 30 N on arm.b.side(+x) toward -z\n}}\n{limits}"
            )
        };
        let told = |limits: &str| {
            let (b, all) = found(&src(limits));
            assert!(b.diags.iter().all(|d| !d.error), "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
            let reads: Vec<Read> = b.checks.iter().map(|c| read(c, &b)).collect();
            let cases = answers::cases(&b);
            let of = |n: &str| bends(&b, &reads, cases.iter().find(|c| c.case == n).unwrap());
            let marked = self::tests::of(&all, Group::Strength).parts[0].rows().filter(|r| !r.says.is_empty()).map(|r| r.name.clone()).collect::<Vec<_>>();
            (of("daily"), of("pulled"), marked, b.checks.iter().map(|c| said_by_load(c, &cases)).collect::<Vec<_>>())
        };
        // A limit on one load leaves the other with none.
        let (daily, pulled, marked, said) = told("check deflection(arm, case: daily) <= 50 mm\n");
        assert!(daily.has.is_some_and(|m| m > 0.) && daily.most == Some(50.) && daily.how(1.) == How::Passes, "{daily:?}");
        assert_eq!((pulled.has, pulled.most, pulled.how(1.)), (None, None, How::Plain));
        assert_eq!((marked, said), (vec![], vec![true]));
        // One that fails is marked on its own load, whichever is picked.
        let (daily, _, marked, _) = told("check deflection(arm, case: daily) <= 0.001 mm\n");
        assert!(daily.fails && daily.how(daily.has.unwrap()) == How::Fails);
        assert_eq!(marked, ["Daily"]);
        // One for every load is of them all; one at a point is not the part's.
        let (daily, pulled, ..) = told("check deflection(arm) <= 50 mm\n");
        assert_eq!((daily.most, pulled.most), (Some(50.), Some(50.)));
        assert!(pulled.has.is_some() && daily.has.is_none(), "{daily:?} {pulled:?}");
        assert_eq!(told("check deflection(arm, at: arm.b.top) <= 50 mm\n").3, [false]);
    }

    #[test]
    fn heat_is_told_by_part_with_the_case_that_softens_it() {
        let (_, all) = found(include_str!("../../../examples/vented_enclosure.weave"));
        let p = of(&all, Group::Heat).part("case").unwrap();
        let hot = p.rows().find(|r| r.name == "Parked").unwrap();
        assert_eq!((p.how, hot.how), (How::Fails, How::Fails));
        assert!(hot.bar.is_some_and(|b| b.less && b.has > b.need.unwrap()) && hot.words == "At most 70 °C" && hot.brief == "softens at 80 °C", "{hot:?}");
        // What was asked of its air is a card each, and the cases no check is of are not.
        let names: Vec<&str> = p.rows().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Parked", "Air inside", "Airflow", "Air inside"]);
    }

    #[test]
    fn a_part_has_only_what_is_asked_of_it() {
        let (b, _) = found(ARMS);
        let reads: Vec<Read> = b.checks.iter().map(|c| read(c, &b)).collect();
        let s = answers::summary(&b, &reads);
        let a = s.get(Group::Strength).unwrap();
        assert_eq!((a.status, a.checks.len()), (Status::Fail, 2));
        let thick = of_part(&b, &reads, a, "thick");
        assert_eq!((thick.status, thick.checks.len()), (Status::Pass, 1));
    }

    #[test]
    fn what_was_not_asked_for_keeps_its_place_and_counts_nothing() {
        let (_, all) = found("design d \"d\"\npart a material pla { p = box(20, 30, h: 5) }");
        let f = of(&all, Group::Strength);
        assert!(f.untested && f.counts().is_empty());
        let size = of(&all, Group::Size);
        assert!(!size.untested && size.counts().is_empty() && size.note.contains("20 × 30 × 5 mm"), "{}", size.note);
    }

    #[test]
    fn every_simulation_is_listed_and_one_that_cannot_be_made_says_why() {
        let (mut b, all) = found("design d \"d\"\npart a material pla { p = box(20, 30, h: 5) }");
        assert!(SIMULATIONS.iter().all(|g| all.iter().filter(|f| f.group == *g).count() == 1));
        let why = |g| of(&all, g).lacks;
        assert_eq!((why(Group::Strength), why(Group::Water)), ("", ""));
        assert_eq!((why(Group::Motion), why(Group::Fatigue)), ("No part here moves.", "Nothing here carries a load."));
        // With a load on it a part can wear out: that was only not asked.
        let (_, all) = found(ARMS);
        assert!(of(&all, Group::Fatigue).untested && of(&all, Group::Fatigue).lacks.is_empty());
        assert!(of(&all, Group::HeatStress).untested && of(&all, Group::HeatStress).lacks.is_empty());
        b.partial = true;
        assert_eq!(lacks(&b, Group::Motion), "");
    }

    #[test]
    fn a_page_says_things_once_and_as_asked() {
        assert_eq!(of_itself("Lamp arm has a sharp inside corner", "lamp_arm"), "Sharp inside corner");
        assert_eq!(of_itself("Arm needs support", "arm"), "Needs support");
        assert_eq!(of_itself("Text too small to print", "arm"), "Text too small to print");
        assert_eq!((asked(3.25), asked(1.5), asked(2.)), ("3.25×".into(), "1.5×".into(), "2×".into()));
    }

    #[test]
    fn a_collision_names_what_runs_into_what() {
        use crate::assembly::who_hits;
        assert_eq!(who_hits("damper_rod (moving against damper_body)"), ("damper_rod", Some("damper_body")));
        assert_eq!(who_hits("frame"), ("frame", None));
    }

    #[test]
    fn figures_are_not_broken_from_their_units() {
        assert_eq!(whole_figures("may be 85 °C"), "may be\u{a0}85\u{a0}°C");
    }
}
