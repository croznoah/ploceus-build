//! What each check found, part by part: the numbers the list counts, the cards of a check's page and
//! the rows of a part's.
use super::answers::{self, Answer, Case, Group, Status, figures, lower, shown, times};
use super::*;

/// How one thing did, in the order they are shown.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum How {
    Fails,
    ToFix,
    /// The build ran out of time for it (or has it now).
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
}

impl Bar {
    pub fn against(has: f64, need: f64, less: bool, ratio: bool) -> Bar {
        Bar { has, need: Some(need), less, scale: if ratio { need * 4. } else { has.max(need) * 1.18 } }
    }
    /// How many times over it holds.
    fn spare(&self) -> f64 {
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

    /// What its one measure comes to, where its row does not say so.
    pub fn says(&self) -> &str {
        match self.rows().collect::<Vec<_>>()[..] {
            [one] if self.how == How::Plain => &one.says,
            _ => "",
        }
    }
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
        let all: Vec<How> = match self.parts.as_slice() {
            [one] => one.rows().map(|r| r.how).collect(),
            many => many.iter().map(|p| p.how).collect(),
        };
        let of = [How::Fails, How::ToFix, How::Unsolved, How::Close, How::Passes, How::Untested];
        of.into_iter().map(|h| (h, all.iter().filter(|x| **x == h).count())).filter(|x| x.1 > 0).collect()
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
    } else if any(|c| c.pass.is_none() && !c.look) {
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
    if part.is_empty() || b.parts.len() < 2 || matches!(a.group, Group::Together | Group::Welds) {
        return vec![];
    }
    let mut out = vec![part];
    if matches!(a.group, Group::Fit | Group::Motion) {
        let named = a.checks.iter().flat_map(|&i| arguments(&b.checks[i].text)).filter(|x| !x.contains(':')).map(|x| x.split('.').next().unwrap_or(x));
        let met = b.collisions.iter().filter(|c| c.joint == part && a.group == Group::Motion).flat_map(|c| {
            let (other, moving) = crate::assembly::who_hits(&c.other);
            [Some(other), moving]
        });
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
        Group::Printability => printing(b, a, &mut by),
        Group::Making => making(b, &mut by),
        Group::Motion => motion(b, a, &mut by, &mut said),
        _ => {}
    }
    checked(b, reads, a, &said, &mut by);
    for &i in &a.warnings {
        let d = &b.diags[i];
        // (Those are listed by the place they are at.)
        let placed = match g {
            Group::Printability => d.code == "W0751",
            Group::Making => answers::of_making(&d.code),
            Group::Motion => d.code == "W0570" && !b.collisions.is_empty(),
            _ => false,
        };
        if !placed {
            let words = faults::says(d).unwrap_or_else(|| d.fix.as_deref().map(panel::todo).unwrap_or_default());
            let pick = if faults::find(b, i).is_some() { Pick::Fault(i) } else { Pick::None };
            let (title, how) = if answers::suggests(d) { (SUGGESTION, How::Plain) } else { (TO_FIX, How::ToFix) };
            by.add(about(b, d), title, Row { name: named(b, d), value: String::new(), how, bar: None, brief: String::new(), words, more: d.message.clone(), says: String::new(), pick });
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
        Group::Motion if !b.collisions.is_empty() => {
            // (What hits it is named, unless that is the part itself.)
            parts.iter().find_map(|p| {
                let hit = p.rows().find(|r| r.how.trouble() && r.name.to_lowercase().contains("hits the"))?;
                Some(if hit.name.starts_with("Hits") { format!("{} {}", p.name(), lower(&hit.name)) } else { hit.name.clone() })
            })
        }
        _ => None,
    };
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
    let loaded = blocks.iter().any(|b| b.title == LOADS);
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
            if !names.iter().any(|x| x.eq_ignore_ascii_case(&r.name)) {
                names.push(if names.is_empty() { r.name.clone() } else { lower(&r.name) });
            }
        }
        (format!("{} problems", fix.len()), names.join(", "))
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
fn whole_figures(s: &str) -> String {
    let all: Vec<char> = s.chars().collect();
    let digit = |i: usize| all.get(i).is_some_and(char::is_ascii_digit);
    (0..all.len()).map(|i| if all[i] == ' ' && (digit(i + 1) || i > 0 && digit(i - 1)) { '\u{a0}' } else { all[i] }).collect()
}

/// What the list says of strength: the part that is too weak, or the one nearest to it.
fn weakest(parts: &[Tested], cases: &[Case]) -> Option<String> {
    let several = parts.len() > 1;
    let load = |p: &Tested, how: How| p.rows().find_map(|r| if let Pick::Load(i) = r.pick { cases.get(i).filter(|_| r.how == how) } else { None }).map(|c| lower(&answers::case_name(&c.case)));
    let worst = parts.first()?;
    match worst.how {
        How::Fails => match load(worst, How::Fails) {
            Some(load) => Some(format!("{} too weak for the {load}{}", if several { format!("{} is", worst.name()) } else { "It is".into() }, if load.contains("load") { "" } else { " load" })),
            None if several => Some(format!("{}: {}, {}", worst.name(), lower(&worst.value), lower(&worst.words))),
            None => None,
        },
        How::ToFix if several => {
            let r = worst.rows().find(|r| r.how == How::ToFix)?;
            Some(format!("{}: {}", worst.name(), lower(if r.value.is_empty() { &r.name } else { &r.value })))
        }
        How::Close | How::Passes if several => {
            let near = parts.iter().filter(|p| p.bar.is_some()).min_by(|x, y| x.bar.unwrap().spare().total_cmp(&y.bar.unwrap().spare()))?;
            Some(format!("Closest to its limit: {}, {}", lower(&near.name()), near.value))
        }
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
    let names: Vec<String> = parts.iter().filter(|p| p.how == How::Unsolved).map(|p| lower(&p.name())).collect();
    match names.as_slice() {
        _ if parts.len() < 2 => "Not solved yet".into(),
        [one] => format!("The {one} is not solved yet"),
        [one, two] => format!("The {one} and {two} are not solved yet"),
        [one, rest @ ..] => format!("The {one} and {} more are not solved yet", rest.len()),
        [] => String::new(),
    }
}

/// The part a warning is about: the first its words name.
pub(super) fn about(b: &Build, d: &crate::real::Diag) -> &'static str {
    let named = d.message.split('`').skip(1).step_by(2).chain(d.message.split([':', ' ']).take(1));
    named.filter_map(|n| b.part(n.split('.').next()?.trim())).map(|p| p.name).next().unwrap_or_else(|| whole(b))
}

/// What is about no part by name: the one there is, or all of them.
fn whole(b: &Build) -> &'static str {
    let mut ours = b.parts.iter().filter(|p| !p.reference);
    match (ours.next(), ours.next()) {
        (Some(p), None) => p.name,
        _ => "",
    }
}

/// The arguments of the call a check measures with.
fn arguments(text: &str) -> Vec<&str> {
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

fn argument<'a>(text: &'a str, key: &str) -> Option<&'a str> {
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
fn margin(v: f64, need: Option<f64>) -> String {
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
        (row.value, row.how) = if c.look {
            ("For you to judge".into(), How::Plain)
        } else if answers::out_of_time(c) {
            ("Not solved".into(), How::Unsolved)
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
        row.value = "Comes loose".into();
        row.bar = Some(Bar { has: 1., need: None, less: true, scale: 1. });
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
        } else if of.iter().filter(same).count() > 1 && !c.look {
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
        let how = match c.safety {
            Some(f) if f < need => How::Fails,
            // (With no margin asked for, a thin one is worth a look.)
            Some(_) if c.need.is_none() && c.status == Status::Warning => How::Close,
            Some(f) => against(f, need, true),
            None if c.status == Status::Pass => How::Passes,
            None if c.status == Status::Fail => How::Fails,
            // (With no check there is nothing that has yet to answer.)
            None if c.need.is_none() && !a.checks.iter().any(|&i| answers::out_of_time(&b.checks[i])) => How::Plain,
            None => How::Unsolved,
        };
        let value = match (c.safety, how) {
            (Some(f), _) => margin(f, Some(need)),
            (None, How::Passes) => "Passes".into(),
            (None, How::Fails) => "Fails".into(),
            (None, How::Plain) => "No check".into(),
            _ => "Not solved".into(),
        };
        let (words, brief) = match c.need {
            None if how == How::Plain => Default::default(),
            _ if how == How::Unsolved && large(b, part) => ("Too detailed for the quick solve".into(), String::new()),
            Some(n) => (format!("At least {}", asked(n)), format!("needs {}", asked(n))),
            None => ("Breaks under 1×".into(), String::new()),
        };
        let row = Row { name: answers::case_name(&c.case), value, how, bar: c.safety.filter(|f| f.is_finite()).map(|f| Bar::against(f, need, false, true)), words, brief, more: short(&c.amount), says: if bends(b, reads, c).fails { "Bends too far".into() } else { String::new() }, pick: Pick::Load(i) };
        by.add(part, LOADS, row);
    }
    // (Each load has said what those come to. One of a load that is not on the part has a row.)
    said.extend(a.checks.iter().copied().filter(|&i| {
        let t = &b.checks[i].text;
        t.starts_with("safety_factor(") && answers::plain(t) && cases.iter().any(|c| arguments(t).first() == Some(&c.part.as_str()) && argument(t, "case").is_none_or(|n| n == c.case))
    }));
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

/// The quick solve refused a part's check: it says to ask for the finer one.
fn large(b: &Build, part: &str) -> bool {
    b.checks.iter().any(|c| c.pass.is_none() && c.detail.contains("fine: true") && arguments(&c.text).first() == Some(&part))
}

/// The rows of what the build found wrong by itself, that no check of the design asked about.
pub const TO_FIX: &str = "The fix";
/// What it found that only could be better.
pub const SUGGESTION: &str = "Suggestion";
/// The heading over a part's loads.
pub const LOADS: &str = "Safety factor for each load";

fn heat(b: &Build, reads: &[Read], a: &Answer, by: &mut By, said: &mut Vec<usize>) {
    let Some(m) = b.analysis.as_deref() else { return };
    for (k, map) in m.heat.iter().enumerate() {
        for (&at, of) in map.parts.iter().zip(&map.result.parts) {
            let Some(p) = m.parts.get(at).and_then(|p| b.part(&p.name)) else { continue };
            let asks = |name: &str| {
                a.checks.iter().copied().find(|&i| {
                    let t = &b.checks[i].text;
                    b.checks[i].pass.is_some() && t.starts_with(&format!("{name}(")) && arguments(t).first() == Some(&p.name) && argument(t, "case").unwrap_or("main") == map.case && argument(t, "after").is_none()
                })
            };
            let soft = p.of.map(|o| o.row.softening).filter(|_| asks("keeps_shape").is_some());
            let limit = asks("temperature").and_then(|i| Some((i, answers::reading(&b.checks[i], &reads[i]).filter(|r| r.less)?.limit.0)));
            let limit = limit.or_else(|| Some((asks("keeps_shape")?, soft?)));
            let name = if map.case == "main" { "Normal use".into() } else { answers::case_name(&map.case) };
            let value = shown(&(of.max_c, "°C".into()));
            let row = match limit {
                Some((i, need)) => {
                    said.push(i);
                    let c = &b.checks[i];
                    let melts = c.text.starts_with("keeps_shape(");
                    let need_said = shown(&(need, "°C".into()));
                    Row {
                        name,
                        value,
                        how: against(of.max_c, need, c.pass == Some(true)),
                        bar: Some(Bar::against(of.max_c, need, true, false)),
                        words: if melts { format!("Softens at {need_said}") } else { format!("At most {need_said}") },
                        brief: if melts { format!("softens at {need_said}") } else { format!("may be {need_said}") },
                        more: c.detail.clone(),
                        says: String::new(),
                        pick: Pick::Heat(k),
                    }
                }
                None => Row { name, value, how: How::Plain, bar: None, words: "No limit set".into(), brief: String::new(), more: String::new(), says: String::new(), pick: Pick::Heat(k) },
            };
            by.add(p.name, "Hottest", row);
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

fn motion(b: &Build, a: &Answer, by: &mut By, said: &mut Vec<usize>) {
    use ploceus_eval::motion::JointKind;
    let mut done: Vec<&str> = vec![];
    for j in &b.joints {
        let Some(part) = b.part(&j.part).map(|p| p.name).filter(|p| !done.contains(p)) else { continue };
        done.push(part);
        let far = (j.range.1 - j.range.0).abs();
        let name = match j.kind {
            _ if j.endless => "Turns all the way".into(),
            // (One that others drive has no range of its own.)
            JointKind::Slide if far < 1e-6 => "Slides".into(),
            _ if far < 1e-6 => "Turns".into(),
            JointKind::Slide => format!("Slides {} mm", figures(far)),
            _ => format!("Turns {}°", figures(far)),
        };
        let hits: Vec<_> = b.collisions.iter().filter(|c| c.joint == j.part).collect();
        // (A check of its movement says the same: what it hits, or that it hits nothing.)
        let asked = a.checks.iter().copied().find(|&i| b.checks[i].text.starts_with("cycle(") && arguments(&b.checks[i].text).first() == Some(&part) && b.checks[i].pass == Some(hits.is_empty()));
        said.extend(asked);
        let how = if asked.is_some() { How::Fails } else { How::ToFix };
        if hits.is_empty() {
            by.add(part, "", Row::plain(&name, "Hits nothing".into(), How::Passes));
        }
        for c in hits {
            let (other, moving) = crate::assembly::who_hits(&c.other);
            let other = other.replace('_', " ");
            let name = moving.map_or(format!("Hits the {other}"), |m| format!("{} hits the {other}", runs::pretty(m)));
            let unit = if j.kind == JointKind::Slide { " mm" } else { "°" };
            let words = if c.from == c.to { format!("At {}{unit}", figures(c.from)) } else { format!("From {}{unit} to {}{unit}", figures(c.from), figures(c.to)) }.replace('-', "−");
            by.add(part, "", Row { name, value: String::new(), how, bar: None, brief: words.clone(), words, more: String::new(), says: String::new(), pick: Pick::None });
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
            row.bar = Some(Bar { has: g, need: None, less: true, scale: most });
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
        let b = crate::real::build(src, std::path::Path::new("design.weave"));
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
        assert!(hot.bar.is_some_and(|b| b.less && b.has > b.need.unwrap()) && hot.words.starts_with("Softens at"), "{hot:?}");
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
