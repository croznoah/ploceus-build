//! What a build's checks say, in plain words: every check and warning sorted into a few
//! questions (is it strong enough, will it print …), each with one answer and one status.
use super::*;
use ploceus_eval::loads::LoadKind;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Status {
    Fail,
    /// A check could not be worked out (the material has no data for it, …).
    Error,
    Warning,
    Pass,
    /// Known, with nothing in the design to hold it against.
    Measured,
    NotTested,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Fail => "Failed",
            Status::Error => "Error",
            Status::Warning => "Warning",
            Status::Pass => "Passed",
            Status::Measured => "Measured",
            Status::NotTested => "Not tested",
        }
    }

    /// Something to do about it.
    pub fn trouble(self) -> bool {
        matches!(self, Status::Fail | Status::Error | Status::Warning)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Group {
    Strength,
    Printability,
    /// How a part that is not printed is made.
    Making,
    Fatigue,
    Fit,
    Size,
    Heat,
    HeatStress,
    Together,
    Welds,
    Flexing,
    Vibration,
    Spare,
    Stability,
    Water,
    Motion,
    Other,
}

impl Group {
    /// All of them (the list has an order of its own).
    pub const ALL: [Group; 17] = [
        Group::Strength,
        Group::Printability,
        Group::Making,
        Group::Fatigue,
        Group::Fit,
        Group::Size,
        Group::Heat,
        Group::HeatStress,
        Group::Together,
        Group::Welds,
        Group::Flexing,
        Group::Vibration,
        Group::Spare,
        Group::Stability,
        Group::Water,
        Group::Motion,
        Group::Other,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Group::Strength => "Strength",
            Group::Fatigue => "Fatigue",
            Group::Heat => "Heat",
            Group::Printability => "Printability",
            Group::Making => "How it’s made",
            Group::Size => "Size & weight",
            Group::Fit => "Fit & clearance",
            Group::Vibration => "Vibration",
            Group::HeatStress => "Heat stress",
            Group::Together => "Parts together",
            Group::Welds => "Welds",
            Group::Flexing => "Flexing",
            Group::Spare => "Material to spare",
            Group::Stability => "Stability",
            Group::Water => "Water",
            Group::Motion => "Motion",
            Group::Other => "Other checks",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Group::Strength => icons::STRENGTH,
            Group::Printability => icons::PRINTER_3D,
            Group::Making => icons::WRENCH,
            Group::Fatigue => icons::FATIGUE,
            Group::Fit => icons::CLEARANCE,
            Group::Size => icons::WEIGHT,
            Group::Heat => icons::THERMOMETER,
            Group::Vibration => icons::VIBRATION,
            Group::HeatStress => icons::FLAME,
            Group::Together => icons::COMBINE,
            Group::Welds => icons::WELD,
            Group::Flexing => icons::FLEX,
            Group::Spare => icons::FEATHER,
            Group::Stability => icons::SCALE,
            Group::Water => icons::DROPLET,
            Group::Motion => icons::MOVE3D,
            Group::Other => icons::LIST_CHECKS,
        }
    }

    /// Listed only when the design has something in it.
    fn extra(self) -> bool {
        matches!(self, Group::Fatigue | Group::Fit | Group::Other | Group::Making) || self.studied()
    }

    /// What it comes to when all of it holds and there are figures to show for it.
    fn held(self) -> Option<&'static str> {
        Some(match self {
            Group::Fatigue => "Lasts long enough",
            Group::Fit => "The parts fit",
            Group::Heat => "Stays cool enough",
            Group::HeatStress => "Strong enough when hot",
            Group::Together => "The joints hold",
            Group::Welds => "The welds hold",
            Group::Flexing => "Bends as it should",
            Group::Vibration => "Takes the shaking",
            Group::Stability => "Stable enough",
            Group::Water => "Holds and drains as it should",
            Group::Motion => "Moves as it should",
            _ => return None,
        })
    }

    /// What the group tests, for its page.
    pub fn about(self) -> &'static str {
        match self {
            Group::Strength => "This checks whether a part holds its load without breaking or bending too far.",
            Group::Fatigue => "This checks whether a part lasts when its load comes and goes many times.",
            Group::Heat => "This checks whether a part gets hot enough to soften, or runs hot with electronics inside.",
            Group::Printability => "This checks whether each part fits the bed and prints without support.",
            Group::Making => "This checks whether a shop can make each part: cutters reach it, bends do not crack, molds open.",
            Group::Size => "This checks weight and size against the limits you set.",
            Group::Fit => "This checks gaps, screws and plugs, and whether the parts go together.",
            Group::Vibration => "This finds the speeds a part shakes hardest at, and how far a motor, fan or rough ride shakes it.",
            Group::HeatStress => "This checks what heat does to a part that is held: it grows, presses against what holds it, and gets weaker.",
            Group::Together => "This checks the parts as they sit on each other: whether each is strong enough, and whether they lift apart.",
            Group::Welds => "This checks what goes through each weld against what the weld, and the metal beside it, can take.",
            Group::Flexing => "This follows a part that bends a long way, like a snap arm, a clip or a soft bumper.",
            Group::Spare => "This looks for material the loads do not need.",
            Group::Stability => "This checks whether a part tips over, slides or comes loose. A part fixed to a wall may not need it.",
            Group::Water => "This checks whether a part holds water or drains.",
            Group::Motion => "This checks hinges, slides and other moving parts for collisions.",
            Group::Other => "Checks this design defines for itself.",
        }
    }

    /// What the page's button asks for in chat: its label and the request.
    pub fn ask(self) -> (&'static str, &'static str) {
        match self {
            Group::Strength => ("Ask for a check", "Work out the likely loads and supports, then add strength checks"),
            Group::Fatigue => ("Ask about fatigue", "Work out how many times this will be loaded, then check that it lasts"),
            Group::Heat => ("Add a heat check", "Find the heat sources and the hottest place this will be used, then add heat checks"),
            Group::Printability => ("Add a printability check", "Add checks that every part prints well"),
            Group::Making => ("Make it easier to make", "Change the design so each part can be made the way it says, and add a check for it"),
            Group::Size => ("Set limits", "Add checks for the largest size and weight this should have"),
            Group::Fit => ("Add a fit check", "Add checks for the gaps and the way the parts go together"),
            Group::Vibration => ("Add a vibration check", "Find out what shakes this (a motor, a fan, a bumpy ride), how fast and how far, then check that no part shakes hardest near that speed and that it takes the shaking"),
            Group::HeatStress => ("Add a hot strength check", "Check that each part is still strong enough, and bends little enough, as hot as it gets"),
            Group::Together => ("Add a joint check", "Check that the parts hold together under load: how strong each is, and how far the joints open"),
            Group::Welds => ("Add a weld check", "Check that every weld is strong enough for its load, and that it lasts if the load comes and goes"),
            Group::Flexing => ("Add a flex check", "Check that what bends here goes far enough without cracking, and how hard it is to push"),
            Group::Spare => ("Ask about a lighter one", "Find where this carries next to nothing, and make it lighter with the strength it needs"),
            Group::Stability => ("Add a stability check", "Check whether this can tip over, slide or come loose"),
            Group::Water => ("Add a water check", "Check whether this holds water or drains"),
            Group::Motion => ("Add a motion check", "Check the moving parts for collisions over their whole range"),
            Group::Other => ("Ask about these checks", "Explain these checks"),
        }
    }
}

/// Which question each check answers. Every measure in `ploceus_eval::codes` is here (a test
/// holds it to that); one that is not goes under Other, so no check is ever hidden.
pub const MEASURES: &[(Group, &[&str])] = &[
    (
        Group::Strength,
        &[
            "deflection", "stress", "safety_factor", "buckling", "creep", "snap_strain", "hinge_strain", "pullout", "strip_torque", "bearing", "gear_safety",
            "survives_drop",
        ],
    ),
    (Group::Fatigue, &["fatigue"]),
    (Group::Heat, &["temperature", "keeps_shape", "air_rise", "airflow", "thermal_fit", "heating_time", "cooling_time"]),
    (Group::HeatStress, &["heat_stress", "heat_deflection", "heat_safety"]),
    (Group::Together, &["assembly_stress", "assembly_safety", "joint_gap"]),
    (Group::Welds, &["weld_safety", "weld_fatigue"]),
    (Group::Flexing, &["flex", "flex_strain", "flex_force"]),
    (Group::Vibration, &["natural_frequency", "resonance_gap", "shake_distance", "shake_stress", "shake_safety"]),
    (Group::Spare, &["spare_material"]),
    (Group::Printability, &["printable", "fits_bed", "min_wall", "overhang_area", "single_solid"]),
    (Group::Making, &["makeable", "setups", "flat_length", "flat_width"]),
    (Group::Size, &["mass", "printed_mass", "filament", "volume", "width", "depth", "height", "top", "bottom"]),
    (Group::Fit, &["gap", "clearance", "seated", "latched", "plugs_in", "assembles", "assembly_order", "installs_over", "stackup", "stackup_rss"]),
    (Group::Stability, &["tip_angle", "stays_upright", "stays_put", "lands", "moves"]),
    (Group::Water, &["water_held", "water_left", "drain_time"]),
    (Group::Motion, &["cycle", "sequence", "holds_at", "one_way", "drive_torque", "drive_time", "wear", "meshes"]),
    (Group::Other, &["visible"]),
];

fn known(name: &str) -> Option<Group> {
    MEASURES.iter().find(|(_, names)| names.contains(&name)).map(|(g, _)| *g)
}

/// The measure a check reads: the first call in it that is one (`min(gap(a, b), 2)` → `gap`).
pub fn measure(text: &str) -> Option<&str> {
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if c == '(' && !text[start..i].is_empty() && !matches!(&text[start..i], "min" | "max" | "abs" | "round_down" | "round_up" | "sqrt" | "pow" | "if") {
            return Some(&text[start..i]);
        }
        if !(c.is_ascii_alphanumeric() || c == '_') {
            start = i + c.len_utf8();
        }
    }
    None
}

pub fn group_of(text: &str) -> Group {
    if let Some(m) = measure(text) {
        return known(m).unwrap_or(Group::Other);
    }
    // (What a design works its own clearances out as.)
    let left = text.split(['<', '>']).next().unwrap_or_default().trim();
    if text.contains(['<', '>']) && ["clear", "clearance", "gap", "fit", "play"].contains(&left.rsplit(['_', '.']).next().unwrap_or_default()) {
        return Group::Fit;
    }
    // A comparison of values (`material.softening - 15 K >= 50 degC`, `wall >= 1.6`).
    if text.contains(".softening") || text.contains("degC") {
        Group::Heat
    } else if text.contains(".yield") || text.contains("MPa") {
        Group::Strength
    } else {
        Group::Other
    }
}

/// The question a warning belongs to (`None`: about the drawing itself, shown in Model).
fn warned(code: &str) -> Option<Group> {
    let n: u32 = code.strip_prefix('W')?.parse().ok()?;
    Some(match n {
        640 | 644 | 740 | 585 | 586 | 680..=682 => Group::Strength,
        516 | 530 | 536 | 598 | 600 | 602 | 620 | 621 | 630 | 646 | 653 | 683 | 750..=758 => Group::Printability,
        645 => Group::Welds,
        649 => Group::Flexing,
        760..=773 => Group::Making,
        670 => Group::Size,
        540..=544 | 548 | 552 | 556 => Group::Stability,
        520..=522 | 525 | 527..=529 | 531 | 532 | 545 | 546 | 549 | 554 | 558 | 577 | 581..=584 | 685 | 686 | 730 | 731 => Group::Fit,
        570 | 710 | 711 | 720..=722 => Group::Motion,
        _ => return None,
    })
}

/// Where a design none of whose parts are printed shows what else is asked under printing (how thin a
/// wall is, whether it is one piece): with how it is made.
fn home(b: &Build, g: Group) -> Group {
    if g == Group::Printability && b.prints.is_empty() && !b.makings.is_empty() { Group::Making } else { g }
}

/// Whether a warning is one the making of a part gives: its page shows those by the part.
pub fn of_making(code: &str) -> bool {
    warned(code) == Some(Group::Making)
}

#[derive(Clone)]
pub struct Answer {
    pub group: Group,
    pub status: Status,
    /// The one answer, on top of the group's page.
    pub title: String,
    /// The same in a line, saying what the headline does not.
    pub line: String,
    /// The one number or place that matters most, for the list.
    pub short: String,
    /// Indices into `Build::checks` and `Build::diags`.
    pub checks: Vec<usize>,
    pub warnings: Vec<usize>,
}

pub struct Summary {
    pub title: String,
    pub sub: String,
    pub groups: Vec<Answer>,
}

impl Summary {
    pub fn get(&self, g: Group) -> Option<&Answer> {
        self.groups.iter().find(|a| a.group == g)
    }
}

pub fn summary(b: &Build, reads: &[Read]) -> Summary {
    let groups: Vec<Answer> = Group::ALL.iter().map(|&g| answer(g, b, reads)).filter(|a| !a.group.extra() || !a.checks.is_empty() || !a.warnings.is_empty() || a.group == Group::Making && !b.makings.is_empty() || a.group.studied() && !super::study::offers(b, a.group).is_empty())
        // (What has no moving parts has no motion to test.)
        .filter(|a| a.group != Group::Motion || !b.joints.is_empty() || !a.checks.is_empty() || !a.warnings.is_empty())
        // (Nothing here is printed, or nothing says it is.)
        .filter(|a| a.group != Group::Printability || (!b.prints.is_empty() || b.makings.is_empty()) && (b.parts.is_empty() || b.parts.iter().any(|p| !p.ours || p.of.is_some())))
        .collect();
    let strength = groups.iter().find(|a| a.group == Group::Strength);
    let count = |s: Status| groups.iter().filter(|a| a.status == s).count();
    let title = if b.errors > 0 {
        "The design does not build".into()
    } else if let Some(a) = groups.iter().find(|a| a.status == Status::Fail) {
        a.title.clone()
    } else if let Some(a) = strength.filter(|a| a.status != Status::NotTested) {
        a.title.clone()
    } else if let Some(a) = groups.iter().find(|a| a.status == Status::Warning) {
        a.title.clone()
    } else if count(Status::Pass) > 0 || b.checks.iter().any(|c| c.pass == Some(true)) {
        "Everything tested so far passes".into()
    } else {
        "Nothing is tested yet".into()
    };
    let mut said: Vec<String> = Vec::new();
    for (status, one, many) in [
        (Status::Fail, "fails", "fail"),
        (Status::Error, "could not run", "could not run"),
        (Status::Pass, "passes", "pass"),
        (Status::Warning, "has a warning", "have warnings"),
        (Status::Measured, "is measured", "are measured"),
        (Status::NotTested, "is not tested", "are not tested"),
    ] {
        let n = count(status);
        if n > 0 {
            let noun = if !said.is_empty() {
                ""
            } else if n == 1 {
                " check"
            } else {
                " checks"
            };
            said.push(format!("{n}{noun} {}", if n == 1 { one } else { many }));
        }
    }
    Summary { title, sub: said.join(", "), groups }
}

/// A value of the design's own that holds, and that a measure says as well: the same figure against
/// the same limit ("Top clear is 2.6" beside a gap of 2.6 mm). It is said once, by the measure.
fn again(b: &Build, reads: &[Read], i: usize) -> bool {
    let of = |k: usize| {
        let (less, right) = limit(&b.checks[k].text)?;
        Some((less, quantity(right)?.0, quantity(reads[k].value.as_deref()?)?.0))
    };
    let own = |k: usize| measure(&b.checks[k].text).is_none();
    if b.checks[i].pass != Some(true) || !own(i) {
        return false;
    }
    let Some(x) = of(i) else { return false };
    let near = |a: f64, b: f64| (a - b).abs() <= 0.005 * a.abs().max(b.abs());
    (0..b.checks.len()).filter(|&k| !own(k) && b.checks[k].pass == Some(true)).filter_map(of).any(|y| x.0 == y.0 && near(x.1, y.1) && near(x.2, y.2))
}

fn answer(group: Group, b: &Build, reads: &[Read]) -> Answer {
    let checks: Vec<usize> = (0..b.checks.len()).filter(|&i| home(b, group_of(&b.checks[i].text)) == group && !again(b, reads, i)).collect();
    let warnings: Vec<usize> = (0..b.diags.len()).filter(|&i| !b.diags[i].error && warned(&b.diags[i].code).map(|g| home(b, g)) == Some(group)).collect();
    let mut status = if checks.iter().any(|&i| b.checks[i].pass == Some(false)) {
        Status::Fail
    } else if checks.iter().any(|&i| unanswered(&b.checks[i])) {
        Status::Error
    } else if warnings.iter().any(|&i| !suggests(&b.diags[i])) {
        Status::Warning
    } else if checks.iter().any(|&i| b.checks[i].pass == Some(true)) && !checks.iter().any(|&i| b.checks[i].waits) {
        Status::Pass
    } else {
        // (What holds of some of its checks says nothing of the ones not run.)
        Status::NotTested
    };
    let waiting = checks.iter().filter(|&&i| b.checks[i].waits).count();
    let failed = checks.iter().copied().find(|&i| b.checks[i].pass == Some(false));
    let holding: Vec<usize> = checks.iter().copied().filter(|&i| b.checks[i].pass != Some(false) && !b.checks[i].waits).collect();
    let mut lines: Vec<String> = vec![];
    for l in told(b, reads, &holding, false) {
        if !lines.contains(&l.text) {
            lines.push(l.text);
        }
    }
    let said = |n: usize| lines.iter().take(n).enumerate().map(|(i, x)| if i == 0 { x.clone() } else { lower(x) }).collect::<Vec<_>>().join(", ");
    // What the build finds without being asked.
    let (mut title, mut line) = match group {
        Group::Strength => strength(b, &mut status, !checks.is_empty()),
        // (It prints, but not as it should: that is what to say of it.)
        Group::Printability => match printing(b, &mut status) {
            (_, line) if !warnings.is_empty() && failed.is_none() && b.prints.iter().all(|p| p.analysis.support <= 0.5) => (warning(&b.diags[warnings[0]]), line),
            said => said,
        },
        // (What a shop would not stop at, but is wrong with it all the same.)
        Group::Making => match warnings.iter().find(|&&i| !of_making(&b.diags[i].code)) {
            Some(&i) if unmade(b).is_empty() => (warning(&b.diags[i]), making(b, &mut status).1),
            _ => making(b, &mut status),
        },
        Group::Size => {
            if status == Status::NotTested && checks.is_empty() && !size(b).is_empty() {
                status = Status::Measured;
            }
            (String::new(), if checks.is_empty() { size(b) } else { String::new() })
        }
        Group::Motion if !b.joints.is_empty() && checks.is_empty() => {
            if status == Status::NotTested && b.errors == 0 {
                status = Status::Pass;
                ("Moves without hitting anything".into(), "Moves without hitting anything".into())
            } else {
                Default::default()
            }
        }
        _ => Default::default(),
    };
    if let Some(i) = failed {
        title = failure(&b.checks[i], &reads[i]);
        line = sentence(&b.checks[i], &reads[i]);
    } else if title.is_empty() && !warnings.is_empty() {
        title = warning(&b.diags[warnings[0]]);
    }
    if line.is_empty() {
        line = if waiting > 0 {
            not_run(waiting, checks.len())
        } else if !checks.is_empty() {
            said(2)
        } else if !warnings.is_empty() {
            title.clone()
        } else {
            match group {
                Group::Strength => "No loads to test it with",
                Group::Heat => "Nothing says how hot it gets",
                Group::Stability => "Nothing says how it could tip",
                Group::Water => "No check for leaks or draining",
                Group::Motion => "No moving parts",
                Group::Vibration => "No check of what shakes it",
                Group::HeatStress => "No check of its strength when hot",
                Group::Together => "Joints not checked",
                Group::Welds => "Welds not checked",
                Group::Flexing => "Bending not checked",
                Group::Spare => "Not looked for yet",
                _ => "No checks yet",
            }
            .into()
        };
    }
    if title.is_empty() {
        title = match status {
            Status::Measured | Status::NotTested if group == Group::Size => {
                let made: Vec<_> = b.parts.iter().filter(|p| !p.reference).collect();
                if made.is_empty() { "No size or weight limits yet".into() } else { whole(&made) }
            }
            Status::Error => checks.iter().find(|&&i| unanswered(&b.checks[i])).map(|&i| why_not(b, &b.checks[i])).unwrap_or_default(),
            Status::NotTested if waiting > 0 => not_run(waiting, checks.len()),
            Status::NotTested if !checks.is_empty() => format!("{}: not measured yet", group.name()),
            Status::NotTested => format!("{} is not tested", group.name()),
            _ if group == Group::Size => "Within the limits".into(),
            // (The figures under it have the numbers.)
            _ => match group.held() {
                Some(held) if holding.iter().any(|&i| reading(&b.checks[i], &reads[i]).is_some()) => held.into(),
                _ if lines.len() <= 2 => said(2),
                _ => format!("All {} checks passed", checks.len()),
            },
        };
    }
    let short = short(group, status, &title, &checks, &warnings, failed, b, reads).unwrap_or_else(|| line.clone());
    Answer { group, status, title, line, short, checks, warnings }
}

/// A check that could not be worked out, with the reason in its detail.
fn unanswered(c: &Check) -> bool {
    c.pass.is_none() && !c.waits && !c.detail.trim().is_empty()
}

/// Begins what is said of a check whose answer is too near its limit, or too rough, to go by.
const UNPROVEN: &str = "not proven: ";

/// Whether both builds of a design say the same of a group, and have the same to show it with.
pub fn same(a: &Build, b: &Build, g: Group) -> bool {
    let of = |b: &Build| b.checks.iter().filter(|c| home(b, group_of(&c.text)) == g).map(|c| (c.text.clone(), c.pass, c.detail.clone())).collect::<Vec<_>>();
    let shown = |b: &Build| b.analysis.as_ref().map(|m| (m.heat.len(), m.studied.iter().filter(|s| home(b, group_of(&s.check)) == g).count()));
    of(a) == of(b) && shown(a) == shown(b)
}

/// It was solved, and that does not settle whether it holds.
pub fn unproven(c: &Check) -> bool {
    c.pass.is_none() && c.detail.starts_with(UNPROVEN)
}

/// It is of a kind that is only estimated, whatever it says.
pub fn estimate(c: &Check) -> bool {
    unproven(c) && c.detail.starts_with("not proven: only an estimate")
}

/// The check of a part's safety factor in a load case that is `so`.
pub fn of_safety<'a>(b: &'a Build, part: &str, case: &str, so: fn(&Check) -> bool) -> Option<&'a Check> {
    b.checks.iter().filter(|c| so(c) && c.text.starts_with("safety_factor(")).find(|c| {
        let args = super::tested::arguments(&c.text);
        let of = super::tested::argument(&c.text, "case").or_else(|| c.detail.split_once(" in case ")?.1.split(|x: char| !(x.is_alphanumeric() || x == '_')).next());
        args.first() == Some(&part) && of.is_none_or(|n| n == case)
    })
}

/// How many of so many checks are simulated and were not solved.
fn not_run(n: usize, all: usize) -> String {
    match (n, all) {
        (1, 1) => "Not solved yet".into(),
        (n, all) if n == all => format!("{n} checks not solved yet"),
        (n, all) => format!("{n} of {all} checks not solved yet"),
    }
}

/// Why a check has no answer, in a few words.
pub fn why_not(b: &Build, c: &Check) -> String {
    if c.waits {
        return "Not solved yet".into();
    }
    if let Some(why) = c.detail.strip_prefix(UNPROVEN) {
        if estimate(c) {
            return "It keeps its limit, by an estimate only".into();
        }
        if why.contains("give it a little more room") {
            return "Too close to its limit to be sure".into();
        }
        if why.starts_with("its mesh could not be made any finer") {
            return "It could not be solved finely enough to be sure".into();
        }
        return first_line(why);
    }
    if let Some(case) = c.detail.strip_prefix("load case `").filter(|d| d.contains("does not both load and hold")).and_then(|d| d.split('`').next()) {
        let part = c.detail.rsplit('`').nth(1).unwrap_or_default();
        let of = b.analysis.as_ref().and_then(|m| m.loads.iter().find(|c| c.name == case));
        let pushed = of.is_some_and(|c| c.gravity.is_some() || c.loads.iter().any(|l| l.part == part));
        let held = of.is_some_and(|c| c.supports.iter().any(|s| s.part == part));
        let name = lower(&case_name(case));
        let name = if name.contains("load") { name } else { format!("{name} load") };
        return match (pushed, held) {
            (false, true) => format!("Nothing pushes on it in the {name}"),
            (true, false) => "Nothing holds it in place".into(),
            _ => format!("Nothing pushes on it or holds it in the {name}"),
        };
    }
    if let Some((has, wants)) = c.detail.split_once(" has a safety factor of ").and_then(|x| x.1.split_once(" as it is, under the ")) {
        let of = |s: &str| s.split(' ').next().and_then(|x| x.parse().ok()).map_or_else(String::new, times);
        return format!("Its safety factor is {}, already under the {} it is to keep, so there is nothing to take away", of(has), of(wants));
    }
    match c.detail.split_once("no fatigue data for ").map(|(_, m)| m.split(": ").next().unwrap_or(m).trim()) {
        Some(m) => format!("There is no fatigue data for {}", lower(m)),
        _ if c.detail.starts_with("nothing holds any of") => "Nothing holds them in place".into(),
        _ if c.detail.starts_with("nothing holds") => "Nothing holds it in place".into(),
        _ if c.detail.contains("is not welded to anything") => "It is not welded to anything".into(),
        _ if c.detail.contains(" comes off: nothing ends up holding it") => match c.detail.split('`').nth(1) {
            Some(p) => format!("The {} comes off, so its load never gets here", lower(&runs::pretty(p))),
            None => first_line(&c.detail),
        },
        _ if c.detail.contains("touches no other part") => "It touches no other part".into(),
        _ if c.detail.contains("more than the") && c.detail.contains("there is room for") => "It is too large and thin to solve as it is".into(),
        None => first_line(&c.detail),
    }
}

/// The list's line for a group: the number or the place that decides it.
fn short(g: Group, status: Status, title: &str, checks: &[usize], warnings: &[usize], failed: Option<usize>, b: &Build, reads: &[Read]) -> Option<String> {
    if status == Status::Error {
        return checks.iter().find(|&&i| unanswered(&b.checks[i])).map(|&i| why_not(b, &b.checks[i]));
    }
    // (What a check measured is fine: what is not goes in its place.)
    let warned = || warnings.first().filter(|_| status == Status::Warning && failed.is_none()).map(|&i| warning(&b.diags[i]));
    match g {
        Group::Strength => {
            let cases = cases(b);
            let worst = cases.iter().filter(|c| c.safety.is_some()).min_by(|x, y| x.status.cmp(&y.status).then(x.safety.unwrap().total_cmp(&y.safety.unwrap())))?;
            // (A check of something else that fails says more than a margin that is fine.)
            let bends = worst.moved.zip(worst.most).is_some_and(|(m, most)| m > most);
            if let Some(i) = failed.filter(|_| worst.status != Status::Fail || !bends && worst.safety.unwrap() >= worst.need.unwrap_or(1.)) {
                return Some(failure(&b.checks[i], &reads[i]));
            }
            Some(match (worst.moved, worst.most) {
                (Some(m), Some(most)) if m > most && worst.need.is_none_or(|n| worst.safety.unwrap() >= n) => format!("{} · bends {} mm", worst.name, bend(m)),
                _ => format!("{} · {} safety factor", worst.name, times(worst.safety.unwrap())),
            })
        }
        Group::Printability if failed.is_none() && !b.prints.is_empty() => {
            if b.diags.iter().any(|d| matches!(d.code.as_str(), "W0620" | "W0630")) {
                return Some("Too big for the bed".into());
            }
            let places = overhangs(b, None);
            // (Of several parts, which: each place, with its part, is too long for the line.)
            let mut of: Vec<(&str, f64)> = b.prints.iter().filter(|p| p.analysis.support > 0.5 && p.analysis.issues.iter().any(|i| i.area > 0.)).map(|p| (p.part.as_str(), p.analysis.support)).collect();
            of.sort_by(|x, y| y.1.total_cmp(&x.1));
            if let Some((most, _)) = of.first().filter(|_| b.prints.len() > 1) {
                let most = runs::pretty(most);
                return Some(if of.len() > 1 { format!("{most} and {} more need support", of.len() - 1) } else { format!("{most} needs support") });
            }
            Some(match places.first() {
                Some(p) if places.len() > 1 => format!("Support under the {} + {} more", lower(&p.name), places.len() - 1),
                Some(p) => format!("Support under the {}", lower(&p.name)),
                None => warned().unwrap_or("Fits the bed, no support".into()),
            })
        }
        Group::Making if failed.is_none() => Some(making(b, &mut status.clone()).1),
        Group::Size if failed.is_none() => {
            let made: Vec<_> = b.parts.iter().filter(|p| !p.reference).collect();
            let grams = heft(b).grams;
            match made.as_slice() {
                [] => None,
                // (Of no material there is no weight.)
                many if grams <= 0. => Some(whole(many)),
                [p] => Some(format!("{} g · {} mm tall", figures(grams), figures((p.hi.z - p.lo.z) as f64))),
                many => Some(format!("{} g · {} parts", figures(grams), many.len())),
            }
        }
        // The measured value beside its limit.
        Group::Fatigue | Group::Heat | Group::Fit | Group::Stability | Group::Water | Group::HeatStress | Group::Together | Group::Welds | Group::Flexing | Group::Vibration | Group::Spare => {
            if let Some(w) = warned() {
                return Some(w);
            }
            // (Of heat that is only known to be all right, the first half says it.)
            if let [i] = checks
                && let Some((hot, _)) = softening(&b.checks[*i].text).filter(|_| failed.is_none())
            {
                return Some(format!("Stays firm at {hot}"));
            }
            let i = failed.or_else(|| checks.iter().copied().find(|&i| reading(&b.checks[i], &reads[i]).is_some()))?;
            let Reading { name, value: v, limit: q, less } = reading(&b.checks[i], &reads[i])?;
            let bound = if less { "limit" } else { "needed" };
            if ratio(name) && g != Group::Fatigue && v.1.is_empty() {
                return Some(format!("{} safety factor, {} {bound}", times(v.0), times(q.0)));
            }
            if g == Group::Fatigue {
                return Some(format!("{} fatigue factor, {} {bound}", times(v.0), times(q.0)));
            }
            // (With what it is of, where that is short.)
            let [before, after] = words(name).map(|w| [w[0], w[1]]).filter(|w| w[0].len() + w[1].len() <= 10).unwrap_or_default();
            let said = [before, &shown(&v), after].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
            Some(format!("{said} · {} {bound}", shown(&q)))
        }
        // (How many mesh is on the page: "Gears mesh, moves freely".)
        Group::Motion => warned().or_else(|| {
            let (_, rest) = title.split_once(" gear pairs mesh").filter(|(n, rest)| n.len() < 3 && !rest.is_empty())?;
            Some(format!("Gears mesh{rest}"))
        }),
        // (One of several fits here; all of them are on the page.)
        Group::Other if failed.is_none() => told(b, reads, checks, false).into_iter().next().map(|l| l.text),
        _ => None,
    }
}

/// A place on the model that a page lists: what it is called, its reading and where it is.
#[derive(Clone, Debug)]
pub struct Spot {
    pub name: String,
    pub value: String,
    /// Where the reading falls on the colour scale, 0..1.
    pub share: f32,
    pub at: Vec3,
    /// Outward from the surface there.
    pub normal: Vec3,
    /// The node of the colours it is on, to go with it as that moves.
    pub node: Option<usize>,
    /// The parts it is shut in by.
    pub hides: Vec<&'static str>,
}

impl Spot {
}

/// Where the solve found what the colours show to peak, each named by the feature it is on (`like` it, with
/// where it is, when two are on the same one). `None` for the part: an earlier version's shape.
pub fn stressed(part: Option<&crate::real::Part>, f: &field::Field, m: field::Metric) -> Vec<Spot> {
    let (low, top) = f.scale(m);
    let found = f.places_of(m);
    let mut names: Vec<String> = found
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let face = part.and_then(|part| nearest_face(part, p.at).map(|n| &part.faces[n as usize]));
            match face {
                Some(face) if !face.feature.is_empty() => runs::pretty(&face.feature),
                _ => format!("Place {}", i + 1),
            }
        })
        .collect();
    for i in 0..names.len() {
        let same: Vec<usize> = (0..names.len()).filter(|&j| names[j] == names[i]).collect();
        if same.len() > 1 {
            tell_apart(&mut names, &same, &found.iter().map(|p| p.at).collect::<Vec<_>>());
        }
    }
    let spot = |(p, name): (&field::Peak, String)| Spot { name, value: m.say(p.value as f64), share: (p.value - low) / (top - low).max(f32::EPSILON), at: p.at, normal: p.normal, node: Some(p.node), hides: vec![] };
    found.iter().zip(names).map(spot).collect()
}

/// The hottest place of each part in a heat solve, the hottest part first. (`only`: of that part.)
pub fn heated(f: &field::Field, only: Option<&str>) -> Vec<Spot> {
    let (low, top) = f.scale(field::Metric::Temperature);
    f.places()
        .iter()
        .zip(&f.parts)
        .filter(|(_, of)| only.is_none_or(|n| n == of.name))
        .take(4)
        .map(|(p, of)| Spot {
            name: runs::pretty(of.name),
            value: field::Metric::Temperature.say(p.value as f64),
            share: (p.value - low) / (top - low).max(f32::EPSILON),
            at: p.at,
            normal: p.normal,
            node: None,
            hides: of.hides.clone(),
        })
        .collect()
}

/// Whether a check asks for how something warms or cools over time.
pub fn over_time(text: &str) -> Option<ploceus_eval::studies::Course> {
    use ploceus_eval::studies::Course;
    match measure(text)? {
        "cooling_time" => Some(Course::Cools),
        "heating_time" => Some(Course::Warms),
        "temperature" if text.contains("after:") => Some(Course::Warms),
        _ => None,
    }
}

/// The case whose heat the page shows: the one a check fails in, or the first one checked.
pub fn hot_case(b: &Build, heat: &[ploceus_eval::physics::HeatMap], a: &Answer, picked: Option<usize>) -> Option<String> {
    let of = |&i: &usize| {
        let said = b.checks[i].text.split_once("case:").map_or("main", |(_, r)| r.trim().split([',', ')']).next().unwrap_or_default().trim());
        heat.iter().find(|m| m.case == said)
    };
    let bad = a.checks.iter().filter(|&&i| b.checks[i].pass == Some(false));
    picked.iter().filter(|i| a.checks.contains(i)).chain(bad).chain(&a.checks).find_map(of).or(heat.first()).map(|m| m.case.clone())
}

/// A number of times as a check has it, and what is after it: "14.3 thousand cycles, …".
pub fn cycles(said: &str) -> Option<(f64, &str)> {
    let (n, rest) = said.split_once(" cycles")?;
    let mut words = n.split(' ');
    let n: f64 = words.next()?.parse().ok()?;
    let times = match words.next() {
        Some("million") => 1e6,
        Some("thousand") => 1e3,
        _ => 1.,
    };
    Some((n * times, rest))
}

/// What a fatigue check asks, as the colours on its page show it.
pub fn lasts(b: &Build, i: usize, read: &Read) -> Option<field::Lasting> {
    let c = b.checks.get(i).filter(|c| measure(&c.text) == Some("fatigue") && (c.pass.is_some() || estimate(c)))?;
    // "… for 10 thousand cycles fully reversed (…) in case main …"
    let (cycles, how) = cycles(c.detail.split_once(" for ")?.1)?;
    let how = how.trim_start();
    let case = how.split_once(" in case ")?.1.split([' ', ',', ';', ')', ':']).next()?;
    let part = read.part?;
    // Where that is: "the step's corner near (25, 3.6, 36.5) takes …", or where the load stresses it most.
    let corner = c.detail.split_once("the step's corner near (").and_then(|x| {
        let mut n = x.1.split(')').next()?.split(", ").map(|v| v.parse::<f32>());
        Some(Vec3::new(n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?))
    });
    let at = corner.or_else(|| strength_of(b, part, case).map(|a| Vec3::new(a.stress_at.x as f32, a.stress_at.y as f32, a.stress_at.z as f32)));
    Some(field::Lasting { part, case: case.into(), cycles, reversed: how.starts_with("fully reversed"), says: 100. / read.value.as_ref()?.parse::<f64>().ok()?, at: at.filter(|a| a.is_finite()) })
}

/// "Upper screws", "Lower screws": names for places on one feature, by the way they are apart.
fn tell_apart(names: &mut [String], same: &[usize], at: &[Vec3]) {
    let (lo, hi) = same.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &i| (lo.min(at[i]), hi.max(at[i])));
    let axis = (0..3).max_by(|a, b| (hi - lo)[*a].total_cmp(&(hi - lo)[*b])).unwrap();
    let words = [["Left", "Middle", "Right"], ["Front", "Middle", "Back"], ["Lower", "Middle", "Upper"]][axis];
    let mut order = same.to_vec();
    order.sort_by(|a, b| at[*a][axis].total_cmp(&at[*b][axis]));
    let last = order.len() - 1;
    for (k, i) in order.into_iter().enumerate() {
        let word = if k == 0 { words[0] } else if k == last { words[2] } else { words[1] };
        names[i] = if last > 2 && k > 0 && k < last { format!("{word} {} {k}", lower(&names[i])) } else { format!("{word} {}", lower(&names[i])) };
    }
}

/// The feature of a part at a point, in words.
pub fn feature_at(part: &crate::real::Part, at: Vec3) -> Option<String> {
    let face = &part.faces[nearest_face(part, at)? as usize];
    (!face.feature.is_empty()).then(|| runs::pretty(&face.feature))
}

/// The point of a part's surface nearest to another, and the way out of it there.
pub fn on_surface(part: &crate::real::Part, p: Vec3) -> Option<(Vec3, Vec3)> {
    let near = part.tris.iter().map(|t| (nearest_on(*t, p), t)).min_by(|a, b| a.0.distance_squared(p).total_cmp(&b.0.distance_squared(p)))?;
    Some((near.0, (near.1[1] - near.1[0]).cross(near.1[2] - near.1[0]).normalize_or(Vec3::Z)))
}

/// The face of a part nearest to a point.
pub(super) fn nearest_face(part: &crate::real::Part, at: Vec3) -> Option<u32> {
    let near = part.tris.iter().zip(&part.tri_face).map(|(t, f)| (nearest_on(*t, at).distance_squared(at), *f));
    near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// The point of a triangle nearest to `p` (Ericson, Real-Time Collision Detection, 5.1.5).
fn nearest_on([a, b, c]: [Vec3; 3], p: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0. && d2 <= 0. {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0. && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0. && d1 >= 0. && d3 <= 0. {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0. && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0. && d2 >= 0. && d6 <= 0. {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0. && d4 - d3 >= 0. && d5 - d6 >= 0. {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let sum = va + vb + vc;
    if sum.abs() < 1e-12 { a } else { a + ab * (vb / sum) + ac * (vc / sum) }
}

/// What it measured is how many times over something holds.
pub fn ratio(name: &str) -> bool {
    matches!(name, "fatigue" | "safety_factor" | "buckling" | "bearing" | "heat_safety" | "assembly_safety" | "shake_safety" | "weld_safety" | "weld_fatigue")
}

/// What a check measured and what it is held against, in the same unit.
pub struct Reading<'a> {
    pub name: &'a str,
    pub value: (f64, String),
    pub limit: (f64, String),
    pub less: bool,
}

pub fn reading<'a>(c: &'a Check, r: &Read) -> Option<Reading<'a>> {
    let name = measure(&c.text)?;
    let mut value = quantity(bare(r.value.as_deref()?))?;
    let (less, right) = limit(&c.text)?;
    let mut limit = quantity(right)?;
    alike(name, &mut value, &mut limit);
    Some(Reading { name, value, limit, less })
}

/// What it measured, without where or in what: "1.6 mm in `box`" is 1.6 mm.
pub fn bare(v: &str) -> &str {
    v.find(" in `").or(v.find(" from ")).or(v.find(" each way")).map_or(v, |i| v[..i].trim())
}

/// A bare limit is in the value's own unit, a value in the limit's; and a share of a whole is said
/// in percent.
fn alike(name: &str, value: &mut (f64, String), limit: &mut (f64, String)) {
    if limit.1.is_empty() {
        limit.1 = value.1.clone();
    }
    // (What kind of unit it is, and how much of it.)
    let size = |u: &str| Some(match u {
        "s" => (0, 1.),
        "min" => (0, 60.),
        "h" => (0, 3600.),
        "mm³" => (1, 1.),
        "cm³" | "ml" => (1, 1e3),
        "l" | "L" => (1, 1e6),
        "Pa" => (2, 1.),
        "kPa" => (2, 1e3),
        "MPa" => (2, 1e6),
        "GPa" => (2, 1e9),
        _ => return None,
    });
    if let (Some((of, a)), Some((to, b))) = (size(&value.1), size(&limit.1))
        && of == to
        && value.1 != limit.1
    {
        *value = (value.0 * a / b, limit.1.clone());
    }
    if share(name) {
        for x in [value, limit].into_iter().filter(|x| x.1.is_empty()) {
            *x = ((x.0 * 1e6).round() / 1e4, "%".into());
        }
    }
}

/// It is a share of a whole, written as 0.2 in the design and said as 20%.
fn share(name: &str) -> bool {
    matches!(name, "resonance_gap" | "flex_strain" | "spare_material")
}

/// What a check's figure is of: "Thinnest wall".
pub fn label(name: &str) -> String {
    match name {
        "fatigue" => "Fatigue factor",
        "natural_frequency" => "Starts to shake",
        "resonance_gap" => "Away from the speed to avoid",
        "shake_distance" => "Deflection, shaken",
        "shake_stress" => "Stress, shaken",
        "shake_safety" => "Safety factor, shaken",
        "heat_stress" => "Stress, hot",
        "heat_deflection" => "Bends, hot",
        "heat_safety" => "Safety factor, hot",
        "flex" => "Moves",
        "flex_strain" => "Stretched",
        "flex_force" => "Force it takes",
        "assembly_stress" => "Stress",
        "assembly_safety" => "Strength",
        "joint_gap" => "Gap",
        "weld_safety" => "Safety factor, welds",
        "gear_safety" => "Safety factor, gear teeth",
        "weld_fatigue" => "Fatigue factor, welds",
        "spare_material" => "Not needed",
        "mass" => "Weight, solid",
        "printed_mass" => "Weight, printed",
        "min_wall" => "Thinnest wall",
        "tip_angle" => "Tips past",
        "drain_time" => "Drains in",
        "heating_time" => "Heats up in",
        "cooling_time" => "Cools down in",
        "air_rise" => "Air warms by",
        "drive_torque" => "Turns with",
        "drive_time" => "Moves in",
        "overhang_area" => "Needs support",
        "stackup" | "stackup_rss" => "Stacked gap",
        "flat_length" => "Length, laid flat",
        "flat_width" => "Width, laid flat",
        n => return runs::pretty(n),
    }
    .into()
}

/// Where parts need support, the most first: one entry for each feature that hangs over nothing.
/// (`only`: of that part.)
pub fn overhangs(b: &Build, only: Option<&str>) -> Vec<Spot> {
    let several = b.prints.len() > 1 && only.is_none();
    let mut out: Vec<(f64, Spot)> = Vec::new();
    for p in b.prints.iter().filter(|p| p.analysis.support > 0.5 && only.is_none_or(|n| n == p.part)) {
        for i in p.analysis.issues.iter().filter(|i| i.area > 0.) {
            let feature = runs::pretty(i.face.split(['.', '[']).next().unwrap_or_default());
            let name = if several { format!("{feature} of {}", p.part.replace('_', " ")) } else { feature };
            let mid = (i.lo + i.hi) * 0.5;
            let at = Vec3::new(mid.x as f32, mid.y as f32, i.lo.z as f32);
            match out.iter_mut().find(|(_, s)| s.name == name) {
                Some((area, s)) => {
                    if i.area > *area {
                        s.at = at;
                    }
                    *area += i.area;
                }
                None => out.push((i.area, Spot { name, value: String::new(), share: 0., at, normal: -Vec3::Z, node: None, hides: vec![] })),
            }
        }
    }
    out.sort_by(|x, y| y.0.total_cmp(&x.0));
    out.into_iter()
        .map(|(area, mut s)| {
            s.share = 0.72;
            s.value = format!("{} mm²", figures(if area >= 10. { area.round() } else { area }));
            s
        })
        .collect()
}

fn first_line(s: &str) -> String {
    // (What is in backquotes is a name of the design's: as a person would write it.)
    let s: String = s.split('`').enumerate().map(|(i, x)| if i % 2 == 1 { x.replace('_', " ") } else { x.into() }).collect();
    let end = s.find([':', ';', '(']).unwrap_or(s.len());
    let mut s = s[..end].trim().to_string();
    if let Some(c) = s.get_mut(..1) {
        c.make_ascii_uppercase();
    }
    s
}

pub fn lower(s: &str) -> String {
    let mut s = s.to_string();
    // "PETG …" keeps its capitals.
    if s.chars().nth(1).is_none_or(|c| !c.is_uppercase())
        && let Some(c) = s.get_mut(..1)
    {
        c.make_ascii_lowercase();
    }
    s
}

// ---------------------------------------------------------------- strength

/// "29×": two figures below ten, whole numbers above.
pub fn times(x: f64) -> String {
    if !x.is_finite() || x >= 1000. {
        "over 1,000×".into()
    } else if x >= 9.95 {
        format!("{x:.0}×")
    } else {
        format!("{}×", trim((x * 10.).round() / 10.))
    }
}

/// How far it bends, to two figures: the shape and the print vary more than that.
pub fn bend(x: f64) -> String {
    if x > 0. && x < 10. {
        let k = 10f64.powi(1 - x.log10().floor() as i32);
        figures((x * k).round() / k)
    } else {
        figures(x)
    }
}

/// A number to three figures, thousands grouped.
pub fn figures(x: f64) -> String {
    if x == 0. || !x.is_finite() {
        return trim(x);
    }
    let places = (2 - x.abs().log10().floor() as i32).clamp(0, 6) as usize;
    let s = format!("{x:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    let (whole, rest) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}{}", rest.map(|r| format!(".{r}")).unwrap_or_default())
}

/// The part of a load line that says how much: "2 kg" (else what it came to).
pub fn amount(l: &ploceus_eval::loads::Load) -> String {
    let written = super::source::amount(&l.text).map(|s| s.replace('*', "·")).filter(|s| s.starts_with(|c: char| c.is_ascii_digit() || c == '.'));
    written.unwrap_or_else(|| {
        format!(
            "{} {}",
            figures(l.magnitude),
            match l.kind {
                LoadKind::Force => "N",
                LoadKind::Pressure => "MPa",
                LoadKind::Torque => "N·mm",
            }
        )
    })
}

/// What pushes on `part` in a load case: "2 kg", "0.5 MPa of pressure", "its own weight".
pub fn pushes(b: &Build, case: &str, part: &str) -> String {
    let Some(c) = b.analysis.as_ref().and_then(|m| m.loads.iter().find(|c| c.name == case)) else { return "its load".into() };
    let loads: Vec<_> = c.loads.iter().filter(|l| l.part == part && !l.of_height).collect();
    match loads.as_slice() {
        [] if c.gravity.is_some() => "its own weight".into(),
        [] => "its load".into(),
        [l] => match l.kind {
            LoadKind::Force => amount(l),
            LoadKind::Pressure => format!("{} of pressure", amount(l)),
            LoadKind::Torque => format!("{} of twist", amount(l)),
        },
        many => total(many).unwrap_or_else(|| format!("its {} loads", many.len())),
    }
}

/// What several forces that push the same way come to, in the unit they are written in.
pub fn total(loads: &[&ploceus_eval::loads::Load]) -> Option<String> {
    let way = |l: &ploceus_eval::loads::Load| l.direction * l.magnitude.signum();
    let first = way(loads.first()?);
    if loads.iter().any(|l| l.kind != LoadKind::Force || l.moved.is_some() || way(l).dot(first) < 0.999) {
        return None;
    }
    let written: Option<Vec<(f64, String)>> = loads.iter().map(|l| quantity(&amount(l))).collect();
    Some(match written {
        Some(all) if all.iter().all(|x| x.1 == all[0].1) => format!("{} {}", figures(all.iter().map(|x| x.0).sum()), all[0].1),
        _ => format!("{} N", figures(loads.iter().map(|l| l.magnitude.abs()).sum())),
    })
}

/// How much pushes on the feature at a place, where the part carries more than one load: "100 N".
/// (A load over more than that feature is not of the place.)
pub fn pushed(b: &Build, case: &str, part: &crate::real::Part, at: Vec3) -> Option<String> {
    let c = b.analysis.as_ref()?.loads.iter().find(|c| c.name == case)?;
    let all: Vec<_> = c.loads.iter().filter(|l| l.part == part.name && !l.of_height).collect();
    if all.len() < 2 {
        return None;
    }
    let of = |face: u32| part.faces.get(face as usize).map(|f| (f.feature.as_str(), f.instance)).filter(|f| !f.0.is_empty());
    // (In the corner where an arm meets its plate it is of either.)
    let far = |t: &[Vec3; 3]| nearest_on(*t, at).distance(at);
    let nearest = part.tris.iter().map(far).reduce(f32::min)?;
    let here: std::collections::HashSet<_> = part.tris.iter().zip(&part.tri_face).filter(|(t, _)| far(t) < nearest + 0.05).filter_map(|(_, f)| of(*f)).collect();
    let on = |l: &ploceus_eval::loads::Load| match &l.faces {
        Some(f) => {
            let mut all = f.face_of.iter().map(|&x| of(x as u32));
            let first = all.next().flatten();
            first.is_some_and(|x| here.contains(&x)) && all.all(|x| x == first)
        }
        None => nearest_face(part, Vec3::new(l.point.x as f32, l.point.y as f32, l.point.z as f32)).and_then(of).is_some_and(|x| here.contains(&x)),
    };
    match all.into_iter().filter(|l| on(l)).collect::<Vec<_>>().as_slice() {
        [] => None,
        [l] => Some(amount(l)),
        many => Some(total(many).unwrap_or_else(|| format!("{} loads", many.len()))),
    }
}

/// Whether a warning only says how a part could be stronger: a sharp inside corner. (Whether it
/// holds is for its loads to say, and rounding the corner may not be what one that fails needs.)
pub fn suggests(d: &crate::real::Diag) -> bool {
    matches!(d.code.as_str(), "W0644" | "W0645")
}

/// Below this, a margin is worth a warning: prints vary, and loads are guesses. (A design that
/// says what margin it needs is held to that instead.)
const THIN_MARGIN: f64 = 2.;

/// One part in one load case: what it carries, how it holds, and what the design asks of it.
#[derive(Clone, Debug)]
pub struct Case {
    pub part: String,
    pub case: String,
    /// "Heavy pull", with the part where the design has several under load.
    pub name: String,
    /// "220 N".
    pub amount: String,
    pub status: Status,
    /// Yield over stress, and the least the design allows.
    pub safety: Option<f64>,
    pub need: Option<f64>,
    /// How far it bends at most (mm), and the most the design allows.
    pub moved: Option<f64>,
    pub most: Option<f64>,
}

/// The answer a part's safety factor in a load case is of.
pub fn strength_of<'a>(b: &'a Build, part: &str, case: &str) -> Option<&'a ploceus_eval::sim::StrengthAnswer> {
    b.strength.iter().find(|s| s.part == part && s.case == case)?.answer.as_ref()
}

/// Every load case of the build, in the order of `Build::strength`.
pub fn cases(b: &Build) -> Vec<Case> {
    let several = b.strength.iter().any(|s| s.part != b.strength[0].part);
    b.strength.iter().map(|s| case(b, &s.part, &s.case, several)).collect()
}

/// One part in one load case. `several`: other parts carry loads too, so it says which.
pub fn case(b: &Build, part: &str, case: &str, several: bool) -> Case {
    let name = case_name(case);
    let (need, most) = (asked(b, "safety_factor", part, case), asked(b, "deflection", part, case));
    // (A formula is no answer to a check that is to be solved, nor to one that a solve left open.)
    // (One that is only estimated says nothing of its strength.)
    fn unsure(c: &Check) -> bool {
        unproven(c) && !estimate(c)
    }
    let open = |c: &Check| c.waits || unsure(c);
    let a = b.strength.iter().find(|s| s.part == part && s.case == case).and_then(|s| s.answer.as_ref()).filter(|a| a.fea || !about(b, part, case, open));
    // (A shape with no quick answer has the check's own.)
    let own = if a.is_none() { answered(b, part, case) } else { None };
    let (safety, moved) = (a.map(|a| a.safety).or(own.and_then(|o| o.1)), a.map(|a| a.deflection));
    let status = match safety {
        None => own.map_or(Status::NotTested, |o| if o.0 { Status::Pass } else { Status::Fail }),
        _ if fails(b, part, case) => Status::Fail,
        Some(f) if f < need.unwrap_or(1.) || moved.zip(most).is_some_and(|(m, most)| m > most) => Status::Fail,
        _ if about(b, part, case, unsure) => Status::NotTested,
        Some(f) if need.is_none() && f < THIN_MARGIN => Status::Warning,
        // (By a formula alone it is an estimate: nothing is proven to hold.)
        Some(_) if !a.is_some_and(|a| a.fea) => Status::Measured,
        Some(_) => Status::Pass,
    };
    Case {
        part: part.into(),
        case: case.into(),
        name: if several { format!("{name} · {}", runs::pretty(part)) } else { name },
        amount: match pushes(b, case, part) {
            p if p.starts_with(|c: char| c.is_ascii_digit() || c == '.') => p,
            p => runs::pretty(p.strip_prefix("its ").unwrap_or(&p)),
        },
        status,
        safety,
        need,
        moved,
        most,
    }
}

/// What the design's own check of a part's safety factor found in a load case: whether it passes,
/// and the figure, which is of the case it did worst in.
fn answered(b: &Build, part: &str, case: &str) -> Option<(bool, Option<f64>)> {
    b.checks.iter().filter(|c| c.text.starts_with("safety_factor(")).find_map(|c| {
        let args = c.text.strip_prefix("safety_factor(")?;
        let args: Vec<_> = args[..args.find(')')?].split(',').map(str::trim).collect();
        let asks = args.iter().find_map(|a| a.strip_prefix("case:")).map(str::trim);
        if args.first() != Some(&part) || asks.is_some_and(|n| n != case) {
            return None;
        }
        let pass = c.pass?;
        let worst = asks.or_else(|| Some(c.detail.split_once(" in case ")?.1.split(|x: char| !(x.is_alphanumeric() || x == '_')).next()?));
        let here = worst.is_none_or(|n| n == case);
        // (One that fails says nothing of the loads it is better at.)
        (pass || here).then(|| (pass, c.detail.split_once(" is ").and_then(|(_, r)| r.split([' ', ',', ';', '(']).next()?.parse().ok()).filter(|_| here)))
    })
}

pub fn case_name(case: &str) -> String {
    if case == "main" { "Main load".into() } else { runs::pretty(case) }
}

/// Whether a check of the design's on this part's strength fails in this load case, however its
/// limit is written.
fn fails(b: &Build, part: &str, case: &str) -> bool {
    about(b, part, case, |c| c.pass == Some(false))
}

/// Whether there is a check on this part's strength in this load case that is `so`.
fn about(b: &Build, part: &str, case: &str, so: fn(&Check) -> bool) -> bool {
    b.checks.iter().filter(|c| so(c)).any(|c| {
        let text = c.text.trim();
        let Some((name, args)) = text.split_once('(') else { return false };
        if group_of(text) != Group::Strength || name.contains(char::is_whitespace) {
            return false;
        }
        let first = args.split([',', ')']).next().unwrap_or_default().trim();
        let word = |s: &str| s.trim_start().split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or_default().to_string();
        // The case it asks about, else the one it did worst in.
        let of = args.split_once("case:").or_else(|| c.detail.split_once(" in case ")).or_else(|| c.detail.split_once("[case ")).map(|x| word(x.1));
        first == part && of.is_none_or(|n| n == case)
    })
}

/// A check whose limit the load cases show by themselves (see [`asked`]).
pub fn plain(text: &str) -> bool {
    (text.starts_with("safety_factor(") || text.starts_with("deflection(")) && !text.contains("at:") && limit(text).and_then(|l| quantity(l.1)).is_some_and(|q| matches!(q.1.as_str(), "" | "mm"))
}

/// The limit the design's checks set on `measure` of a part in a load case: the strictest one
/// written as a number. (One at a point, `at:`, is not about the part's largest.)
fn asked(b: &Build, name: &str, part: &str, case: &str) -> Option<f64> {
    let limits = b.checks.iter().filter_map(|c| {
        let args = c.text.trim().strip_prefix(name)?.strip_prefix('(')?;
        let args = args[..args.find(')')?].split(',').map(str::trim).collect::<Vec<_>>();
        let of = |key: &str| args.iter().find_map(|a| a.strip_prefix(key)).map(str::trim);
        if args.first() != Some(&part) || of("at:").is_some() || of("case:").is_some_and(|c| c != case) {
            return None;
        }
        let (less, right) = limit(&c.text)?;
        let (v, unit) = quantity(right)?;
        (matches!(unit.as_str(), "" | "mm")).then_some((less, v))
    });
    limits.fold(None, |best, (less, v)| Some(best.map_or(v, |b: f64| if less { b.min(v) } else { b.max(v) })))
}

/// The answer for one part in one load case: title, and how far it bends.
pub fn holds(b: &Build, s: &ploceus_eval::sim::Strength) -> (String, String) {
    let load = pushes(b, &s.case, &s.part);
    match &s.answer {
        None => (format!("Not solved yet for {load}"), "No quick model fits this shape. The 3D solve shows where it is stressed; a strength check gives it a margin.".into()),
        Some(a) => (
            if a.safety < 1. {
                format!("Too weak for {load}")
            } else if a.safety < THIN_MARGIN {
                format!("Holds {load}, but with only a {} margin", times(a.safety))
            } else {
                format!("Holds {load} with a {} margin", times(a.safety))
            },
            if a.safety < 1. {
                format!("It would need {} the strength. It bends {} mm.", times(1. / a.safety), bend(a.deflection))
            } else {
                format!("It bends {} mm at most.", bend(a.deflection))
            },
        ),
    }
}

fn strength(b: &Build, status: &mut Status, checked: bool) -> (String, String) {
    let Some(first) = b.strength.first() else { return Default::default() };
    let solved: Vec<_> = b.strength.iter().filter_map(|s| s.answer.as_ref().map(|a| (s, a))).collect();
    let Some(worst) = solved.iter().min_by(|x, y| x.1.safety.total_cmp(&y.1.safety)) else {
        return if checked { Default::default() } else { (holds(b, first).0, "Open it to run the 3D solve".into()) };
    };
    // (What was not run may yet fail: the page says that, and not what the rest holds.)
    if *status == Status::NotTested && b.checks.iter().any(|c| c.waits && group_of(&c.text) == Group::Strength) && !cases(b).iter().any(|c| c.status.trouble()) {
        return Default::default();
    }
    let found = cases(b).iter().map(|c| c.status).filter(|s| *s != Status::NotTested).min().unwrap_or(Status::NotTested);
    *status = found.min(*status);
    // The headline is the first load; one that is too weak or close to it goes before.
    let shown = if matches!(found, Status::Pass | Status::Measured) { solved[0].0 } else { worst.0 };
    let several = b.strength.iter().any(|s| s.part != first.part);
    let name = |s: &ploceus_eval::sim::Strength| {
        let load = pushes(b, &s.case, &s.part);
        if several { format!("{load} on {}", runs::pretty(&s.part).to_lowercase()) } else { load }
    };
    let line = if let [(s, a)] = solved.as_slice() {
        format!("Bends {} mm under {}", bend(a.deflection), name(s))
    } else {
        let mut said: Vec<String> = solved.iter().take(2).map(|(s, a)| format!("{} with {}", times(a.safety), name(s))).collect();
        said[0] = said[0].replacen("×", "× margin", 1);
        if solved.len() > 2 {
            said.push(format!("{} more", solved.len() - 2));
        }
        said.join(", ")
    };
    (holds(b, shown).0, line)
}

// ---------------------------------------------------------------- printing, size

/// "Top of the lip" for `bracket.lip.top`; the sides are named as the view cube names them.
pub fn place(path: &str, part: &str) -> String {
    let rest = path.strip_prefix(part).and_then(|r| r.strip_prefix('.')).unwrap_or(path);
    let (feature, role) = rest.split_once('.').unwrap_or((rest, ""));
    let feature = feature.replace('_', " ");
    let of = match role.split('[').next().unwrap_or_default() {
        "" => return format!("The {feature}"),
        "top" | "side(+z)" => "Top",
        "bottom" | "side(-z)" => "Bottom",
        "side(+x)" => "Right side",
        "side(-x)" => "Left side",
        "side(-y)" => "Front",
        "side(+y)" => "Back",
        "side" => "Side",
        "floor" => "Floor",
        "tip" => "Tip",
        "bore" | "wall" => "Inside",
        other => return format!("{feature}, {other}"),
    };
    format!("{of} of the {feature}")
}

pub fn side_words(side: &str) -> &'static str {
    match side {
        "+x" => "on its right side",
        "-x" => "on its left side",
        "+y" => "on its back",
        "-y" => "on its front",
        "+z" => "upside down",
        _ => "as modeled",
    }
}

/// How one part lies on the bed, in words.
pub fn lies(p: &ploceus_eval::printing::PartPrint) -> &'static str {
    match p.how {
        ploceus_eval::printing::How::Modelled => "as modeled",
        ploceus_eval::printing::How::Auto => "side picked for you",
        ploceus_eval::printing::How::Written => side_words(&p.side),
    }
}

/// "PETG, 20% infill, as modeled".
pub fn print_line(b: &Build) -> String {
    let mut materials: Vec<&str> = Vec::new();
    let mut sides: Vec<&str> = Vec::new();
    for p in &b.prints {
        if !materials.contains(&p.material.as_str()) {
            materials.push(&p.material);
        }
        if !sides.contains(&lies(p)) {
            sides.push(lies(p));
        }
    }
    if materials.is_empty() {
        materials.extend(b.machine.material.as_deref());
    }
    let side = match sides.as_slice() {
        [] => "as modeled",
        [one] => one,
        _ => "each part on its own side",
    };
    format!("{}, {}% infill, {side}", materials.join(" and "), trim(b.machine.infill * 100.))
}

fn printing(b: &Build, status: &mut Status) -> (String, String) {
    if b.prints.is_empty() {
        return Default::default();
    }
    if *status == Status::NotTested {
        *status = Status::Pass;
    }
    let big = b.diags.iter().any(|d| matches!(d.code.as_str(), "W0620" | "W0630"));
    let fits = if big { "Too big for the bed" } else { "Fits the bed" };
    let mut need: Vec<_> = b.prints.iter().filter(|p| p.analysis.support > 0.5).collect();
    need.sort_by(|x, y| y.analysis.support.total_cmp(&x.analysis.support));
    // (It prints, at a cost: no pass, and nothing wrong.)
    if !need.is_empty() && !big && *status == Status::Pass {
        *status = Status::Measured;
    }
    let Some(most) = need.first() else {
        return (if big { fits.into() } else { "Prints without support".into() }, format!("{fits}, needs no support"));
    };
    let total: f64 = need.iter().map(|p| p.analysis.support).sum();
    let title = if big {
        fits.into()
    } else if need.len() > 1 {
        format!("{} parts need support", need.len())
    } else if let Some(i) = most.analysis.issues.first() {
        format!("Needs support under the {}", i.face.split('.').next().unwrap_or_default().replace('_', " "))
    } else {
        "Needs support".into()
    };
    (title, format!("{fits}, needs {} mm² of support", figures(total)))
}

/// Something a shop would send back.
pub struct Unmade<'a> {
    pub making: &'a ploceus_eval::making::Making,
    pub finding: &'a ploceus_eval::making::Finding,
    /// How many parts that are alike it is so of, this one with them.
    pub parts: usize,
    /// How often it was found on those.
    pub times: usize,
}

/// What a shop would send back, one problem after another, once for parts that are alike.
pub fn unmade(b: &Build) -> Vec<Unmade<'_>> {
    const SHOWN: usize = 8;
    let mut kinds: Vec<Vec<Unmade>> = vec![];
    for making in &b.makings {
        let stem = ploceus_eval::guide::stem(&making.part);
        for finding in &making.found {
            let new = Unmade { making, finding, parts: 1, times: 1 };
            let Some(kind) = kinds.iter_mut().find(|k| k[0].finding.title == finding.title) else {
                kinds.push(vec![new]);
                continue;
            };
            // (Two of a kind on one part are two places.)
            match kind.iter_mut().find(|u| u.making.part != making.part && ploceus_eval::guide::stem(&u.making.part) == stem) {
                Some(u) => {
                    // (Its findings come part by part.)
                    let first = making.found.iter().find(|f| f.title == finding.title).is_some_and(|f| std::ptr::eq(f, finding));
                    (u.parts, u.times) = (u.parts + first as usize, u.times + 1);
                }
                None => kind.push(new),
            }
        }
    }
    kinds.into_iter().flatten().take(SHOWN).collect()
}

/// What a shop would send one part back for.
pub fn findings<'a>(b: &'a Build, part: &str) -> Vec<(&'a ploceus_eval::making::Making, &'a ploceus_eval::making::Finding)> {
    b.makings.iter().filter(|m| m.part == part).flat_map(|m| m.found.iter().map(move |f| (m, f))).collect()
}

/// The same as places on the model, each with the part's faces it is about.
pub fn unmade_spots(b: &Build, part: &str) -> (Vec<Spot>, Vec<Lit>) {
    findings(b, part).into_iter().filter_map(|(m, f)| unmade_spot(b, m, f)).unzip()
}

/// Where one of them is.
pub fn unmade_spot(b: &Build, m: &ploceus_eval::making::Making, f: &ploceus_eval::making::Finding) -> Option<(Spot, Lit)> {
    let part = b.part(&m.part)?;
    let v = |p: &ploceus_geom::Vec3| Vec3::new(p.x as f32, p.y as f32, p.z as f32);
    let at = v(&f.at);
    let (normal, first) = facing(part, at, &f.says)?;
    let mut faces = vec![first];
    for (_, x) in f.more.iter().filter_map(|p| facing(part, v(p), &f.says)) {
        if !faces.contains(&x) {
            faces.push(x);
        }
    }
    let value = if b.makings.len() > 1 { runs::pretty(&m.part) } else { String::new() };
    Some((Spot { name: f.title.into(), value, share: 0.72, at, normal, node: None, hides: vec![] }, (part.name, faces)))
}

/// Faces of a part that are lit.
pub type Lit = (&'static str, Vec<u32>);

/// The part's face nearest to `at`, one that is `named` before another as near, and outward from
/// it there.
fn facing(part: &crate::real::Part, at: Vec3, named: &str) -> Option<(Vec3, u32)> {
    let other: Vec<f32> = part.faces.iter().map(|f| if named.contains(&format!("`{}.{}", f.feature, f.role)) { 0. } else { 0.15 }).collect();
    let near = part.tris.iter().zip(&part.tri_face).map(|(t, f)| (nearest_on(*t, at).distance(at) + other[*f as usize], t, *f));
    near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, t, f)| ((t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero(), f))
}

fn making(b: &Build, status: &mut Status) -> (String, String) {
    let found = unmade(b);
    let Some(first) = found.first().map(|u| u.finding) else {
        if b.makings.is_empty() {
            return Default::default();
        }
        if *status == Status::NotTested {
            *status = Status::Pass;
        }
        let one = |m: &ploceus_eval::making::Making| crate::model_view::menu::made_title(m.made);
        let how = one(&b.makings[0]);
        let line = if b.makings.iter().all(|m| one(m) == how) { format!("{how}, nothing in the way") } else { "Nothing in the way".into() };
        return (if b.makings.len() > 1 { "The parts can be made".into() } else { "It can be made".into() }, line);
    };
    // (Asked for or not, a shop would stop at it.)
    if matches!(status, Status::NotTested | Status::Pass) {
        *status = Status::Warning;
    }
    let all = b.makings.iter().map(|m| m.found.len()).sum::<usize>();
    let said = if all > 1 { format!("{} + {} more", first.title, all - 1) } else { first.title.into() };
    (if all > 1 { format!("{all} things to change") } else { first.title.into() }, said)
}

/// The room these take together: "150 × 180 × 90 mm".
pub fn whole(parts: &[&crate::real::Part]) -> String {
    let (lo, hi) = parts.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p.lo), hi.max(p.hi)));
    let d = hi - lo;
    format!("{} × {} × {} mm", figures(d.x as f64), figures(d.y as f64), figures(d.z as f64))
}

/// What the design weighs.
pub struct Heft {
    /// As printed, where all of it is; else as if it were solid.
    pub grams: f64,
    pub printed: bool,
    /// Of filament.
    pub metres: f64,
}

pub fn heft(b: &Build) -> Heft {
    let of = |name: &str| b.prints.iter().find(|p| p.part == name).and_then(|p| p.estimate.as_ref());
    // (What is bought weighs what it does, however the rest is made.)
    let bought = b.parts.iter().filter(|p| p.bought).filter_map(crate::real::Part::grams).fold(0.0, |a, g| a + g);
    let solid = b.grams();
    let printed = b.parts.iter().filter(|p| p.made_here() && p.grams().is_some()).map(|p| Some(of(p.name)?.printed)).sum::<Option<f64>>().filter(|g| *g > 0.);
    Heft { grams: printed.map_or(solid, |g| g + bought), printed: printed.is_some(), metres: b.prints.iter().filter_map(|p| Some(p.estimate.as_ref()?.length)).sum() }
}

/// What one part weighs, as it is made.
pub fn grams(b: &Build, p: &crate::real::Part) -> Option<f64> {
    let solid = p.grams()?;
    Some(b.prints.iter().find(|x| x.part == p.name).and_then(|x| x.estimate.as_ref()).map_or(solid, |e| e.printed))
}

/// What it all weighs and the room it takes: "59.6 kg, 789 × 1,070 × 548 mm".
pub fn whole_size(b: &Build) -> String {
    let made: Vec<_> = b.parts.iter().filter(|p| !p.reference).collect();
    match (made.is_empty(), heft(b).grams) {
        (true, _) => String::new(),
        (_, g) if g > 0. => format!("{}, {}", weight(g), whole(&made)),
        _ => whole(&made),
    }
}

/// Figures by name, in rows.
pub type Measures = Vec<Vec<(&'static str, String)>>;

/// What a size each way is called.
pub const SIDES: [&str; 3] = ["Width", "Depth", "Height"];

/// How far these go each way.
pub fn sides(parts: &[&crate::real::Part]) -> Vec<(&'static str, String)> {
    let (lo, hi) = parts.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p.lo), hi.max(p.hi)));
    SIDES.into_iter().zip((hi - lo).to_array()).map(|(n, d)| (n, format!("{} mm", figures(d as f64)))).collect()
}

fn volume(mm3: f64) -> (&'static str, String) {
    ("Volume", if mm3 < 1000. { format!("{} mm³", figures(mm3)) } else { format!("{} cm³", figures(mm3 / 1000.)) })
}

/// What it all weighs and is made with, and the room it takes.
pub fn measures(b: &Build) -> Measures {
    let made: Vec<_> = b.parts.iter().filter(|p| !p.reference).collect();
    if made.is_empty() {
        return vec![];
    }
    let h = heft(b);
    let mut all = vec![];
    if h.grams > 0. {
        all.push(("Weight", weight(h.grams)));
    }
    if h.printed && h.metres > 0. {
        all.push(("Filament", format!("{} m", figures(h.metres))));
    } else {
        all.push(volume(made.iter().filter(|p| p.made_here()).map(|p| p.volume).sum()));
    }
    vec![all, sides(&made)]
}

/// The same of one part of several, with how much of the weight it is.
pub fn measures_of(b: &Build, part: &crate::real::Part) -> Measures {
    let mut out = vec![];
    if let Some(g) = grams(b, part) {
        let total: f64 = b.parts.iter().filter(|p| !p.reference).filter_map(|p| grams(b, p)).sum();
        let share = if total > 0. { 100. * g / total } else { 0. };
        out.push(vec![("Weight", weight(g)), ("Share of total", if share < 1. { "Under 1%".into() } else { format!("{share:.0}%") })]);
    }
    out.push(sides(&[part]));
    let length = b.prints.iter().find(|p| p.part == part.name).and_then(|p| p.estimate.as_ref()).map(|e| e.length).filter(|l| *l > 0.);
    out.push(length.map(|l| ("Filament", format!("{} m", figures(l)))).into_iter().chain([volume(part.volume)]).collect());
    out
}

/// A weight, in the unit that suits it.
pub fn weight(g: f64) -> String {
    if g >= 1000. { format!("{} kg", figures(g / 1000.)) } else { format!("{} g", figures(g)) }
}

fn size(b: &Build) -> String {
    let made: Vec<_> = b.parts.iter().filter(|p| !p.reference).collect();
    let h = heft(b);
    let how = if h.printed { "printed" } else { "solid" };
    match made.as_slice() {
        [] => String::new(),
        many if h.grams <= 0. => whole(many),
        [p] => format!("{} g {how}, {}", figures(h.grams), whole(&[p])),
        many => format!("{} g {how}, in {} parts", figures(h.grams), many.len()),
    }
}

// ---------------------------------------------------------------- one check

/// "70.664 g" → (70.664, "g"), with units written one way (`degC` → `°C`).
pub fn quantity(s: &str) -> Option<(f64, String)> {
    let s = s.trim().trim_end_matches('.');
    let end = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | ',' | '+'))).unwrap_or(s.len());
    let n = s[..end].replace(',', "").parse().ok()?;
    let unit = s[end..].trim();
    let unit = match unit {
        "degC" => "°C",
        "deg" | "°" => "°",
        "K" => "°C",
        other => other,
    };
    let unit = if unit.contains(['·', '*']) { unit.replace('*', "·") } else { unit.replace("m3", "m³").replace("mm2", "mm²").replace("mm3", "mm³") };
    // A limit with arithmetic in it is not a number.
    (!unit.contains([' ', '/', '-', '+', '(']) || unit == "m³/h").then_some((n, unit))
}

/// The first of those a check is given, as a quantity.
pub fn argument_of(text: &str, keys: &[&str]) -> Option<(f64, String)> {
    keys.iter().find_map(|k| super::tested::argument(text, k)).and_then(quantity)
}

pub fn shown((n, unit): &(f64, String)) -> String {
    match unit.as_str() {
        "" => figures(*n),
        "°" => format!("{}°", figures(*n)),
        "%" | "×" => format!("{}{unit}", figures(*n)),
        u => format!("{} {u}", figures(*n)),
    }
}

/// The comparison a check makes: whether it wants less, and the right-hand side.
pub fn limit(text: &str) -> Option<(bool, &str)> {
    let mut depth = 0i32;
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '<' | '>' if depth == 0 => return Some((c == '<', text[i + 1..].trim_start_matches('=').trim())),
            _ => {}
        }
    }
    None
}

/// How a measured value reads: before the number, after it, and what too much and too
/// little of it is called.
fn words(name: &str) -> Option<[&'static str; 4]> {
    Some(match name {
        "mass" => ["Weighs", "", "Too heavy", "Too light"],
        "printed_mass" => ["Prints at", "", "Too heavy", "Too light"],
        "filament" => ["Takes", "of filament", "Too much filament", "Too little filament"],
        "volume" => ["Volume of", "", "Too much volume", "Too little volume"],
        "width" => ["", "wide", "Too wide", "Too narrow"],
        "depth" => ["", "deep", "Too deep", "Too shallow"],
        "height" => ["", "tall", "Too tall", "Too short"],
        "top" => ["Top at", "", "Top too high", "Top too low"],
        "bottom" => ["Bottom at", "", "Bottom too high", "Bottom too low"],
        "min_wall" => ["Thinnest wall is", "", "Walls too thick", "Walls too thin"],
        "overhang_area" => ["", "needs support", "Too much support", "Too little support"],
        "gap" => ["Gap of", "", "Gap too big", "Gap too small"],
        "clearance" => ["Clearance of", "", "Too much clearance", "Too little clearance"],
        "stackup" | "stackup_rss" => ["Stacked gap of", "", "Stacked gap too big", "Stacked gap too small"],
        "deflection" => ["Bends", "", "Bends too far", "Bends too little"],
        "setups" => ["Takes", "setups", "Takes too many setups", "Takes too few setups"],
        "flat_length" => ["Laid flat", "long", "Too long laid flat", "Too short laid flat"],
        "flat_width" => ["Laid flat", "wide", "Too wide laid flat", "Too narrow laid flat"],
        "creep" => ["Sags", "over time", "Sags too far", "Sags too little"],
        "stress" => ["Stress of", "", "Too much stress", "Too little stress"],
        "safety_factor" => ["Safety factor of", "", "Safety factor too big", "Safety factor too small"],
        "buckling" => ["Buckles at", "the load", "Buckles too late", "Buckles too soon"],
        "fatigue" => ["Fatigue margin of", "", "Fatigue margin too big", "Wears out too soon"],
        "snap_strain" => ["Snap bends to", "strain", "Snap bends too far", "Snap bends too little"],
        "hinge_strain" => ["Hinge bends to", "strain", "Hinge bends too far", "Hinge bends too little"],
        "pullout" => ["Screws pull out at", "", "Screws hold too well", "Screws pull out too soon"],
        "strip_torque" => ["Threads strip at", "", "Threads hold too well", "Threads strip too soon"],
        "bearing" => ["Bolt margin of", "", "Bolt margin too big", "Bolt margin too small"],
        "temperature" => ["Reaches", "", "Too hot", "Too cold"],
        "air_rise" => ["Air inside warms by", "", "Air gets too warm", "Air stays too cool"],
        "airflow" => ["Air moves at", "", "Too much airflow", "Too little airflow"],
        "heating_time" => ["Takes", "to heat up", "Heats up too slowly", "Heats up too fast"],
        "cooling_time" => ["Takes", "to cool down", "Cools down too slowly", "Cools down too fast"],
        "natural_frequency" => ["Starts to shake at", "", "Starts to shake at too high a speed", "Starts to shake at too low a speed"],
        "resonance_gap" => ["", "away from the speed to avoid", "Shakes too far from the speed to avoid", "Shakes too close to the speed to avoid"],
        "shake_distance" => ["Shaken", "each way", "Shakes too far", "Shakes too little"],
        "shake_stress" => ["Shaking puts", "of stress in it", "Too much stress as it shakes", "Too little stress as it shakes"],
        "shake_safety" => ["Margin of", "as it shakes", "Margin too big as it shakes", "Too weak for the shaking"],
        "heat_stress" => ["Heat puts", "of stress in it", "Too much stress when hot", "Too little stress when hot"],
        "heat_deflection" => ["Heat bends it", "", "Heat bends it too far", "Heat bends it too little"],
        "heat_safety" => ["Margin of", "when hot", "Margin too big when hot", "Too weak when hot"],
        "flex" => ["Moves", "", "Bends too far", "Bends too little"],
        "flex_strain" => ["Stretched", "where it bends most", "Stretched too far", "Stretched too little"],
        "flex_force" => ["Takes", "to push", "Too hard to push", "Too easy to push"],
        "assembly_stress" => ["Stress of", "with the parts together", "Too much stress with the parts together", "Too little stress with the parts together"],
        "assembly_safety" => ["Margin of", "with the parts together", "Margin too big with the parts together", "Too weak with the parts together"],
        "weld_safety" => ["Weld margin of", "", "Weld margin too big", "Weld too weak"],
        "gear_safety" => ["Tooth margin of", "", "Tooth margin too big", "Teeth too weak"],
        "weld_fatigue" => ["Weld fatigue margin of", "", "Weld fatigue margin too big", "Weld cracks too soon"],
        "joint_gap" => ["Lifts", "off the part it sits on", "Gap between them too wide", "Gap between them too small"],
        "spare_material" => ["", "of it is not needed", "Uses more material than it needs", "Too little material to spare"],
        "tip_angle" => ["Tips past", "", "Tips too late", "Tips too easily"],
        "moves" => ["Moves", "", "Moves too far", "Moves too little"],
        "water_held" => ["Keeps", "of water", "Keeps too much water", "Keeps too little water"],
        "water_left" => ["Leaves", "of water", "Leaves too much water", "Leaves too little water"],
        "drain_time" => ["Drains in", "", "Drains too slowly", "Drains too fast"],
        "drive_torque" => ["Turns with", "", "Too hard to turn", "Turns too easily"],
        "drive_time" => ["Moves in", "", "Too slow", "Too fast"],
        "wear" => ["Wears", "", "Wears too fast", "Wears too little"],
        "visible" => ["Shows", "of the face", "Shows too much", "Shows too little"],
        _ => return None,
    })
}

/// A yes-or-no check, when it passes and when it does not.
fn verdict(name: &str) -> Option<[&'static str; 2]> {
    Some(match name {
        "single_solid" => ["Each part is one piece", "A part is in separate pieces"],
        "fits_bed" => ["Fits the bed", "Too big for the bed"],
        "printable" => ["Prints without support", "Does not print cleanly"],
        "makeable" => ["Can be made this way", "Cannot be made this way"],
        "plugs_in" => ["The plug fits", "The plug does not fit"],
        "assembles" => ["Goes together", "Does not go together"],
        "assembly_order" => ["Goes together in that order", "Does not go together in that order"],
        "installs_over" => ["Goes on over it", "Does not go on over it"],
        "seated" => ["Sits where it should", "Does not sit where it should"],
        "latched" => ["The snap catches", "The snap does not catch"],
        "thermal_fit" => ["Still fits hot and cold", "Does not fit hot and cold"],
        "keeps_shape" => ["Keeps its shape in the heat", "Softens in the heat"],
        "survives_drop" => ["Survives the drop", "Breaks when dropped"],
        "stays_upright" => ["Stays upright when pushed", "Tips over when pushed"],
        "stays_put" => ["Stays put on a slope", "Slides or tips on a slope"],
        "lands" => ["Lands where it should", "Does not land where it should"],
        "cycle" => ["Moves freely", "Jams or hits something"],
        "sequence" => ["Goes through its steps without a collision", "Something is in the way in one of its steps"],
        "one_way" => ["Turns one way and holds the other", "Does not hold one way only"],
        "holds_at" => ["Stays where you leave it", "Does not stay where you leave it"],
        "meshes" => ["The gears mesh", "The gears do not mesh"],
        _ => return None,
    })
}

/// The same as a row: what it is of, and what it says when it passes and when it does not.
pub fn brief_verdict(name: &str) -> Option<[&'static str; 3]> {
    Some(match name {
        "single_solid" => ["Body", "One piece", "Separate pieces"],
        "fits_bed" => ["Printer bed", "Fits", "Too big"],
        "printable" => ["Support", "None", "Does not print cleanly"],
        "makeable" => ["Making it", "Can be made", "Cannot be made"],
        "plugs_in" => ["Plug", "Fits", "Does not fit"],
        "assembles" => ["Assembly", "Goes together", "Does not go together"],
        "assembly_order" => ["Assembly order", "Works", "Does not work"],
        "installs_over" => ["Putting it on", "Goes on", "Does not go on"],
        "seated" => ["Seat", "Sits right", "Does not sit right"],
        "latched" => ["Snap", "Catches", "Does not catch"],
        "thermal_fit" => ["Hot and cold", "Still fits", "Does not fit"],
        "keeps_shape" => ["Heat", "Keeps its shape", "Softens"],
        "survives_drop" => ["Dropped", "Survives", "Breaks"],
        "stays_upright" => ["Pushed", "Stays upright", "Tips over"],
        "stays_put" => ["Standing", "Stays put", "Slides or tips"],
        "lands" => ["Falling", "Lands right", "Gets stuck"],
        "cycle" => ["Movement", "Moves freely", "Jams or hits"],
        "sequence" => ["Its steps", "Nothing in the way", "Something in the way"],
        "one_way" => ["One way only", "Holds", "Does not hold"],
        "holds_at" => ["Let go", "Stays there", "Does not stay"],
        "meshes" => ["Gears", "Mesh", "Do not mesh"],
        _ => return None,
    })
}

/// `material.softening - 15 K >= 50 degC`: the temperature and the room above it.
fn softening(text: &str) -> Option<(String, Option<String>)> {
    if !text.contains(".softening") {
        return None;
    }
    let (less, right) = limit(text)?;
    let hot = quantity(right).filter(|_| !less)?;
    let spare = text.split_once(".softening")?.1.trim().strip_prefix('-').and_then(|r| quantity(r.split(['>', '<']).next()?));
    Some((shown(&(hot.0, "°C".into())), spare.map(|s| shown(&(s.0, "°C".into())))))
}

/// One check as a sentence: what it measured, and against what.
pub fn sentence(c: &Check, r: &Read) -> String {
    let Some(pass) = c.pass else {
        let name = measure(&c.text).map(runs::pretty).unwrap_or_else(|| c.text.clone());
        return if unanswered(c) { format!("{name}: {}", lower(&r.why)) } else { format!("{name}: not measured yet") };
    };
    let Some(name) = measure(&c.text) else {
        if let Some((hot, spare)) = softening(&c.text) {
            return match spare {
                Some(s) if pass => format!("Stays firm at {hot}, with {s} to spare"),
                Some(s) => format!("Softens less than {s} above {hot}"),
                None if pass => format!("Stays firm at {hot}"),
                None => format!("Softens below {hot}"),
            };
        }
        // (Two values of the design's own: "Wall is 2 (needs 1.6)".)
        if let (Some((less, right)), Some(v)) = (limit(&c.text), r.value.as_deref().and_then(quantity))
            && let Some(q) = quantity(right)
            && let Some(name) = c.text.split(['<', '>']).next().map(str::trim).filter(|n| n.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.')))
        {
            return format!("{} is {}{}", runs::pretty(&name.replace('.', " ")), shown(&v), against(less, pass, &q));
        }
        return if pass { format!("{} holds", c.text) } else { format!("{} does not hold", c.text) };
    };
    if name == "meshes"
        && let Some([a, b]) = pair(&c.text)
    {
        return format!("{a} {} {}", if pass { "meshes with" } else { "does not mesh with" }, lower(&b));
    }
    if let Some([yes, no]) = verdict(name) {
        return if pass { yes } else { no }.into();
    }
    let (Some([before, after, ..]), Some(value)) = (words(name), r.value.as_deref()) else {
        return format!("{} {}", runs::pretty(name), if pass { "passes" } else { "fails" });
    };
    // (What has no figure: it gave way, or came off.)
    if value.starts_with("inf") {
        return match name {
            "heating_time" => "Never gets that hot",
            "cooling_time" => "Never cools that far",
            "flex" | "flex_strain" | "flex_force" => "Gives way before all of its load is on",
            _ => "Comes apart",
        }
        .into();
    }
    let mut v = quantity(bare(value));
    let mut q = limit(&c.text).and_then(|l| quantity(l.1));
    match (&mut v, &mut q) {
        (Some(v), Some(q)) => alike(name, v, q),
        (Some(v), None) => alike(name, v, &mut (0., String::new())),
        _ => {}
    }
    // (When it is that hot, and how hot or cool it is to get.)
    let told = match name {
        "temperature" => argument(&c.text, "after").map(|q| format!("after {q}")),
        "heating_time" => argument(&c.text, "to").map(|q| format!("to reach {q}")),
        "cooling_time" => argument(&c.text, "to").map(|q| format!("to cool to {q}")),
        _ => None,
    };
    let after = told.as_deref().unwrap_or(after);
    let mut s = [before, &v.as_ref().map(|v| if ratio(name) && v.1.is_empty() { factor(v.0) } else { shown(v) }).unwrap_or_else(|| value.into()), after].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    if let Some((less, _)) = limit(&c.text) {
        match q {
            Some(q) => {
                s.push_str(&match (less, pass) {
                    (true, true) if known(name) == Some(Group::Size) => format!(" of {}", shown(&q)),
                    _ if ratio(name) && q.1.is_empty() => against(less, pass, &(q.0, "×".into())),
                    _ => against(less, pass, &q),
                });
            }
            None => s.push_str(match (less, pass) {
                (_, true) => ", within its limit",
                (true, false) => ", over its limit",
                (false, false) => ", under what it needs",
            }),
        }
    }
    s
}

/// What a check is of, for a line that says how it went after it: "Fits the bed", "Mass of arm".
pub fn name(c: &Check, r: &Read) -> String {
    match measure(&c.text) {
        Some(n) if verdict(n).is_some() || n == "meshes" => sentence(c, r),
        Some(n) => {
            let n = runs::pretty(n);
            if c.text.contains('(') { format!("{n} of {}", lower(&subject(c, r))) } else { n }
        }
        None => runs::pretty(&c.text.split(['<', '>']).next().unwrap_or(&c.text).trim().replace('.', " ")),
    }
}

/// What a value is held against, after it.
fn against(less: bool, pass: bool, q: &(f64, String)) -> String {
    let q = shown(q);
    match (less, pass) {
        (true, true) => format!(" (limit {q})"),
        (true, false) => format!(", over the {q} limit"),
        (false, true) => format!(" (needs {q})"),
        (false, false) => format!(", under the {q} it needs"),
    }
}

/// How many times over: "3.35×". (As it is, beside a limit that rounding could put it past.)
fn factor(x: f64) -> String {
    format!("{}×", figures(x))
}

/// The two gears a check is about, by their parts, or by their features on one part.
pub fn pair(text: &str) -> Option<[String; 2]> {
    let args = text.trim().strip_prefix("meshes(")?;
    let mut of = args[..args.find(')')?].split(',').map(str::trim);
    let (a, b) = (of.next()?, of.next()?);
    let part = |p: &str| p.split('.').next().unwrap_or(p).to_string();
    let name = |p: &str| if part(a) == part(b) { p.split('.').nth(1).unwrap_or(p).to_string() } else { part(p) };
    Some([runs::pretty(&name(a)), runs::pretty(&name(b))])
}

/// Checks that say one thing between them.
pub struct Line {
    pub text: String,
    /// More than one: the same asked of several things.
    pub checks: Vec<usize>,
}

/// What these checks say, a line each: ones that hold and ask the same of several things have one
/// between them. `apart`: each has its own page to pick.
pub fn told(b: &Build, reads: &[Read], checks: &[usize], apart: bool) -> Vec<Line> {
    // (Two readings are two answers, however alike.)
    let kind = |i: usize| measure(&b.checks[i].text).filter(|n| !apart && b.checks[i].pass == Some(true) && verdict(n).is_some());
    let mut out: Vec<Line> = vec![];
    for &i in checks {
        match out.iter_mut().find(|l| kind(i).is_some() && kind(l.checks[0]) == kind(i)) {
            Some(l) => l.checks.push(i),
            None => out.push(Line { text: sentence(&b.checks[i], &reads[i]), checks: vec![i] }),
        }
    }
    for l in out.iter_mut().filter(|l| l.checks.len() > 1) {
        let n = l.checks.len();
        l.text = match kind(l.checks[0]) {
            Some("meshes") => format!("{n} gear pairs mesh"),
            Some("plugs_in") => format!("{n} plugs fit"),
            _ => l.text.clone(),
        };
    }
    out
}

/// What a check is about, among others that ask the same: "Rear axle", "Usb in of board".
pub fn subject(c: &Check, r: &Read) -> String {
    if let Some([a, b]) = pair(&c.text) {
        return format!("{a} with {}", lower(&b));
    }
    let Some(first) = c.text.split_once('(').and_then(|(_, r)| r.split([',', ')']).next()).map(str::trim) else { return c.text.clone() };
    // (Of several, the one it was measured in.)
    if let Some((_, of)) = r.value.as_deref().and_then(|v| v.split_once(" in `")) {
        return runs::pretty(of.trim_end_matches('`'));
    }
    match first.split_once('.') {
        Some((part, f)) => format!("{} of {}", runs::pretty(&f.replace('.', " ")), part.replace('_', " ")),
        None => runs::pretty(first),
    }
}

/// A warning of the build in a few words. (All it says is written for the agent.)
pub fn warning(d: &crate::real::Diag) -> String {
    let of = d.message.split('`').nth(1).unwrap_or_default();
    let of = runs::pretty(&of.replace(['.', '_'], " "));
    let says = match d.code.as_str() {
        "W0740" if d.message.contains("nothing holds it") => "is not held in place",
        "W0740" if d.message.contains("and welded to") => "is held only by its weld",
        "W0740" if d.message.contains("and screwed to") => "is held only by its screws",
        "W0740" if d.message.contains("moves on a joint") => "is held only by its joint",
        "W0540" => "gets stuck on its way",
        "W0541" => "comes loose",
        "W0516" => "may snap off",
        "W0530" => "has a wall too thin to print well",
        "W0536" => "is barely joined on",
        "W0598" => "has a sliver too small to print",
        "W0644" => "has a sharp inside corner",
        "W0750" => "starts in mid-air",
        "W0751" => "needs support",
        "W0752" => "bridges too far",
        "W0753" => "has a round hole that will sag",
        "W0754" => "may come off the bed",
        "W0755" => "may bind at the bottom",
        "W0756" => "may bind at a hole",
        // (It names the check, not the part.)
        "W0649" => {
            let part = of.split_once('(').map_or("", |x| x.1.split([',', ')']).next().unwrap_or_default());
            return format!("{} cracks before it bends that far", runs::pretty(part));
        }
        "W0600" => return "Text too small to print".into(),
        "W0602" => return "Text too shallow to show".into(),
        "W0621" => return "Layers too thick for the nozzle".into(),
        _ => return first_line(&d.message).replace('_', " "),
    };
    if of.is_empty() { first_line(&d.message) } else { format!("{of} {says}") }
}

/// What a check's call says `key` is: `to: 50 degC` as "50 °C".
fn argument(text: &str, key: &str) -> Option<String> {
    let (_, r) = text.split_once(&format!(", {key}: "))?;
    let r = r[..r.find([',', ')']).unwrap_or(r.len())].trim();
    Some(quantity(r).as_ref().map(shown).unwrap_or_else(|| r.into()))
}

/// What is wrong with a part, after its name: "is too weak at 55 °C", "lifts 1.69 mm off the base".
/// (`'s` first where it is of something the part has. Short: the list has one line for it.)
pub fn wrong(c: &Check, r: &Read, part: &str) -> Option<String> {
    let name = measure(&c.text)?;
    let value = r.value.as_deref().unwrap_or_default();
    let never = value.starts_with("inf") || value.starts_with("never");
    let said = match (name, limit(&c.text).map(|l| l.0)) {
        ("cycle", _) => "jams or hits something",
        ("stays_upright", _) => "tips over when pushed",
        ("stays_put", _) => "slides or tips on a slope",
        ("holds_at", _) => "does not stay where you leave it",
        ("keeps_shape", _) => "softens in the heat",
        ("one_way", _) => "does not hold one way only",
        ("joint_gap" | "assembly_safety" | "assembly_stress", _) if never => "comes off",
        ("flex" | "flex_strain" | "flex_force", _) if never => "gives way before it bends that far",
        ("drain_time", _) if never => "never drains",
        ("heating_time", _) if never => "never gets that hot",
        ("cooling_time", _) if never => "never cools that far",
        ("joint_gap", Some(true)) => {
            let gap = reading(c, r)?.value;
            let from = c.text.split_once("joint_gap(")?.1.split([',', ')']).take(2).map(|x| x.trim().split('.').next().unwrap_or_default()).find(|x| *x != part)?;
            return Some(format!("lifts {} off the {}", shown(&gap), lower(&runs::pretty(from))));
        }
        ("temperature", Some(less)) => return Some(format!("{}: {}", if less { "gets too hot" } else { "stays too cold" }, shown(&reading(c, r)?.value))),
        ("heat_safety" | "heat_stress" | "heat_deflection", _) => {
            let how = match name {
                "heat_safety" => "is too weak",
                "heat_stress" => "is stressed too much",
                _ => "bends too far",
            };
            return Some(argument(&c.text, "at").map_or_else(|| format!("{how} when hot"), |at| format!("{how} at {at}")));
        }
        ("assembly_safety", _) if c.detail.contains(" screw `") => "'s screws are too weak",
        ("assembly_safety" | "safety_factor", _) => "is too weak",
        ("assembly_stress" | "stress", _) => "is stressed too much",
        ("shake_stress", _) => "is stressed too much as it shakes",
        ("weld_safety", _) => "'s weld is too weak",
        ("weld_fatigue", _) => "'s weld cracks too soon",
        ("natural_frequency", Some(less)) => if less { "shakes at too high a speed" } else { "shakes at too low a speed" },
        ("resonance_gap", Some(less)) => if less { "shakes far from the speed to avoid" } else { "shakes near the speed to avoid" },
        ("flex_strain", Some(true)) => "bends too far",
        ("spare_material", Some(true)) => "uses too much material",
        ("air_rise", Some(true)) => "'s air gets too warm",
        ("airflow", Some(false)) => "gets too little air",
        (_, less) => {
            let [_, _, over, under] = words(name)?;
            let said = if less? { over } else { under };
            // ("Too hard to push" is what it is, "Tips too easily" what it does.)
            return Some(match said {
                s if s.starts_with("Too much ") || s.starts_with("Too little ") => format!("has {}", lower(s)),
                s if s.starts_with("Too ") => format!("is {}", lower(s)),
                s => lower(s),
            });
        }
    };
    Some(said.into())
}

/// A failed check as a headline: "Too heavy by 10.7 g".
pub fn failure(c: &Check, r: &Read) -> String {
    let too = measure(&c.text).and_then(words).zip(limit(&c.text)).map(|([_, _, over, under], (less, right))| (if less { over } else { under }, right));
    let Some((too, right)) = too else { return sentence(c, r) };
    let (mut v, mut q) = (r.value.as_deref().map(bare).and_then(quantity), quantity(right));
    if let (Some(name), Some(v), Some(q)) = (measure(&c.text), &mut v, &mut q) {
        if share(name) || matches!(name, "heat_safety" | "assembly_safety" | "weld_safety" | "weld_fatigue") {
            return too.into();
        }
        alike(name, v, q);
    }
    if r.value.as_deref().is_some_and(|v| v.starts_with("inf")) {
        return sentence(c, r);
    }
    match (v, q) {
        // (How far a factor is short says little: "too soon by 1".)
        _ if c.text.starts_with("fatigue(") => too.into(),
        (Some(v), Some(q)) if (q.1.is_empty() || q.1 == v.1) && v.0 != q.0 => format!("{too} by {}", shown(&((v.0 - q.0).abs(), v.1))),
        _ => too.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(src: &str) -> Build {
        crate::real::test(src, std::path::Path::new("design.weave"), &[])
    }
    fn summed(b: &Build) -> Summary {
        let reads: Vec<_> = b.checks.iter().map(|c| read(c, b)).collect();
        summary(b, &reads)
    }
    #[test]
    fn a_design_of_no_material_has_a_size_and_no_weight() {
        let b = built("design d \"d\"\npart a { p = box(20, 30, h: 5) }\npart b { p = box(20, 40, h: 5) }");
        assert_eq!((b.parts.len(), b.grams().to_string()), (2, "0".into()));
        let s = summed(&b);
        let said = &s.get(Group::Size).unwrap().short;
        assert_eq!(said, "20 × 40 × 5 mm");
    }

    #[test]
    fn a_gap_that_is_measured_is_said_once() {
        let gap = |own: &str| {
            let b = built(&format!("design d \"d\"\nlet top_clear = 2.6\n{own}\npart a material pla {{ p = box(20, 30, h: 5) }}\npart b material pla {{ p = box(20, 30, h: 5) at {{x: 0, y: 0, z: 7.6}} }}\ncheck gap(a, b) >= 1.5\n"));
            assert!(b.diags.iter().all(|d| !d.error), "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
            let said = summed(&b).get(Group::Fit).unwrap().checks.len();
            (b.checks.len(), said)
        };
        // The same figure against the same limit, and one with a limit of its own.
        assert_eq!(gap("require top_clear >= 1.5"), (2, 1));
        assert_eq!(gap("require top_clear >= 1"), (2, 2));
    }

    const BRACKET: &str = include_str!("../../../examples/loaded_bracket.weave");

    #[test]
    fn every_check_the_language_has_is_in_a_group() {
        let mut n = 0;
        for (code, what) in ploceus_eval::codes::CODES.iter().filter(|(c, _)| c.starts_with('C') && !matches!(*c, "C0001" | "C0999")) {
            let name = what.split(':').next().unwrap();
            // (Not among the checks the app shows: nothing measures it.)
            if name == "looks" {
                continue;
            }
            assert!(known(name).is_some(), "{code} `{name}` has no group");
            assert!(words(name).is_some() != verdict(name).is_some(), "`{name}` needs a sentence, of one kind");
            n += 1;
        }
        assert!(n > 40, "{n}");
        // One nobody has grouped is still listed.
        assert_eq!(group_of("something_new(a) <= 2"), Group::Other);
        assert_eq!(group_of("min(gap(a, b), 2) >= 1"), Group::Fit);
        assert_eq!(group_of("material.softening - 15 K >= 50 degC"), Group::Heat);
    }

    #[test]
    fn the_bracket_reads_as_one_answer_and_a_row_each() {
        let b = built(BRACKET);
        let s = summed(&b);
        assert_eq!(s.title, "Holds 2 kg with a 29× margin");
        let rows: Vec<_> = s.groups.iter().map(|a| (a.group.name(), a.line.as_str(), a.status.word())).collect();
        assert_eq!(
            rows,
            [
                ("Strength", "29× margin with 2 kg, 7.8× with 150 N", "Measured"),
                ("Printability", "Fits the bed, needs 1,800 mm² of support", "Warning"),
                ("Size & weight", "Weighs 47.8 g of 60 g, 50 mm wide of 100 mm", "Passed"),
                ("Heat", "Stays firm at 50 °C, with 15 °C to spare", "Passed"),
                ("Vibration", "No check of what shakes it", "Not tested"),
                ("Material to spare", "Not looked for yet", "Not tested"),
                ("Stability", "Nothing says how it could tip", "Not tested"),
                ("Water", "No check for leaks or draining", "Not tested"),
            ]
        );
        assert_eq!(s.sub, "2 checks pass, 1 has a warning, 1 is measured, 4 are not tested");
        assert_eq!(s.get(Group::Strength).unwrap().short, "Lean · 7.8× safety factor");
        assert_eq!(s.get(Group::Size).unwrap().short, "47.8 g · 61 mm tall");
        assert_eq!(s.get(Group::Printability).unwrap().title, "Needs support under the arm");
        assert_eq!(print_line(&b), "PETG, 100% infill, as modeled");
        let every: usize = s.groups.iter().map(|a| a.checks.len()).sum();
        assert_eq!(every, b.checks.len(), "every check is on some page");
    }

    #[test]
    fn a_design_with_nothing_printed_has_no_printability() {
        let b = built("part plate material al6061 made: machined {\n  body = box(60, 40, h: 5)\n}\ncheck min_wall(plate) >= 2\ncheck single_solid(plate)\n");
        let s = summed(&b);
        assert!(s.get(Group::Printability).is_none());
        assert_eq!(s.get(Group::Making).unwrap().checks.len(), 2, "what was asked is still shown");
        // One printed part is enough for it.
        let b = built("part plate material al6061 made: machined {\n  body = box(60, 40, h: 5)\n}\npart foot material PETG {\n  pad = box(20, 20, h: 5) at {x: 80, y: 0, z: 0}\n}\ncheck min_wall(foot) >= 2\n");
        assert_eq!(summed(&b).get(Group::Printability).unwrap().checks.len(), 1);
    }

    #[test]
    fn checks_that_ask_the_same_of_several_things_are_one_line() {
        let b = built(include_str!("../../../examples/walking_unicorn.weave"));
        let reads: Vec<_> = b.checks.iter().map(|c| read(c, &b)).collect();
        let s = summary(&b, &reads);
        let a = s.get(Group::Motion).unwrap();
        assert_eq!(a.title, "4 gear pairs mesh, moves freely");
        assert_eq!(a.short, "Gears mesh, moves freely");
        let lines = told(&b, &reads, &a.checks, false);
        assert_eq!(lines.iter().map(|l| l.checks.len()).collect::<Vec<_>>(), [4, 1]);
        assert_eq!(subject(&b.checks[lines[0].checks[0]], &reads[lines[0].checks[0]]), "Axle gear rear with mid gear");
        assert_eq!(told(&b, &reads, &a.checks, true).len(), 5, "each has a line where each has a page");
        // One that fails says which, and is not lost among those that hold.
        let mut b = b;
        b.checks[a.checks[1]].pass = Some(false);
        let lines: Vec<_> = told(&b, &reads, &a.checks, false).into_iter().map(|l| l.text).collect();
        assert_eq!(lines, ["3 gear pairs mesh", "Mid gear does not mesh with axle gear front", "Moves freely"]);
        // How it is to look is not one: nothing measures it.
        assert!(b.checks.iter().all(|c| measure(&c.text) != Some("looks")));
        // Its parts add up to what it weighs.
        let all: f64 = b.parts.iter().filter(|p| !p.reference).filter_map(|p| grams(&b, p)).sum();
        assert!((all / heft(&b).grams - 1.).abs() < 0.01, "{all}");
    }

    #[test]
    fn what_to_change_is_said_once_for_parts_that_are_alike() {
        let b = built(
            "part cap_left material abs made: moulded {\n  b = box(20, 20, h: 10)\n}\npart cap_right material abs made: moulded {\n  b = box(20, 20, h: 10) at {x: 40, y: 0}\n}\n",
        );
        let all: usize = b.makings.iter().map(|m| m.found.len()).sum();
        let found = unmade(&b);
        assert!(all > 1 && found.len() * 2 == all, "{all} found, {} said", found.len());
        assert!(found.iter().all(|u| u.parts == 2 && u.times == 2));
    }

    #[test]
    fn a_load_it_takes_but_bends_too_far_under_is_not_called_weak() {
        let b = built(include_str!("../../../examples/optimize_hook.weave"));
        let hook = &cases(&b)[0];
        assert_eq!((hook.status, hook.safety.unwrap() > hook.need.unwrap()), (Status::Fail, true));
        assert_eq!(summed(&b).get(Group::Strength).unwrap().title, "Bends too far by 0.43 mm");
    }

    #[test]
    fn checks_say_their_values_with_units_that_match() {
        let of = |text: &str, detail: &str| {
            let c = Check { text: text.into(), pass: Some(true), detail: detail.into(), waits: false, with: vec![] };
            sentence(&c, &read(&c, &Build::crashed(String::new())))
        };
        assert_eq!(of("wall >= 1.6", "wall is 2"), "Wall is 2 (needs 1.6)");
        assert_eq!(of("volume(mug.cavity) >= 350 ml", "volume(mug.cavity) is 370507 mm³ (370.5 ml)"), "Volume of 371 ml (needs 350 ml)");
        assert_eq!(of("min_wall(box, lid) >= 1.6", "min_wall(box, lid) is 1.6 mm in `box` (thinnest of 2 parts)"), "Thinnest wall is 1.6 mm (needs 1.6 mm)");
        assert_eq!(of("safety_factor(hook) >= 2", "safety_factor(hook) is 3.35 (against PLA yield 50 MPa along the beam) in case main"), "Safety factor of 3.35× (needs 2×)");
    }

    #[test]
    fn a_failure_is_the_headline_and_keeps_its_place() {
        let b = built(&BRACKET.replace("param reach = 60", "param reach = 110"));
        let s = summed(&b);
        assert_eq!(s.title, "Too heavy by 10.7 g");
        assert_eq!(s.get(Group::Size).unwrap().line, "Weighs 70.7 g, over the 60 g limit");
        assert_eq!(s.groups[0].group, Group::Strength);
        assert!(s.sub.starts_with("1 check fails, 1 passes"), "{}", s.sub);
    }

    #[test]
    fn a_load_it_cannot_hold_fails_without_a_check() {
        let b = built(&BRACKET.replace("load 150 N", "load 2000 N"));
        let s = summed(&b);
        let a = s.get(Group::Strength).unwrap();
        assert_eq!((a.status, a.title.as_str()), (Status::Fail, "Too weak for 2000 N"));
        let b = built(&BRACKET.replace("load 150 N", "load 900 N"));
        let a = summed(&b);
        assert_eq!(a.get(Group::Strength).unwrap().status, Status::Warning);
        assert_eq!(a.title, "Holds 900 N, but with only a 1.3× margin");
    }

    const HOOK: &str = "design hook \"Hook\"
part hook material PLA {
  plate = box(4, 30, h: 30)
  arm = add box(10, 4, h: 80) on plate.side(+x) at {z: 15}
}
fixed hook.plate.side(-x)
loadcase coat { load 3 N at hook.arm.top toward -z }
loadcase heavy_pull { load 12 N at hook.arm.top toward -z }
";

    #[test]
    fn each_load_case_is_held_to_what_the_design_asks() {
        let of = |checks: &str| {
            let b = built(&format!("{HOOK}{checks}"));
            assert_eq!(b.errors, 0, "{}", b.digest);
            cases(&b).into_iter().map(|c| (c.name, c.amount, c.need, c.most, c.status)).collect::<Vec<_>>()
        };
        let free = of("");
        assert_eq!((free[0].0.as_str(), free[0].1.as_str(), free[0].4), ("Coat", "3 N", Status::Measured));
        assert_eq!((free[1].0.as_str(), free[1].1.as_str()), ("Heavy pull", "12 N"));
        // Several are added up where they push the same way.
        let many = |second: &str| cases(&built(&format!("{HOOK}loadcase both {{\n  load 3 N at hook.arm.top toward -z\n  {second}\n}}\n"))).pop().unwrap().amount;
        assert_eq!((many("load 12 N at hook.plate.top toward -z"), many("load 12 N at hook.plate.top toward +y")), ("15 N".into(), "2 loads".into()));
        // The same margins, held to what the design writes.
        let strict = of("check safety_factor(hook, case: coat) >= 50\ncheck deflection(hook) <= 100 mm\ncheck deflection(hook, at: hook.arm.top) <= 90 mm\n");
        assert_eq!((strict[0].2, strict[0].3, strict[0].4), (Some(50.), Some(100.), Status::Fail));
        assert_eq!((strict[1].2, strict[1].3), (None, Some(100.)));
        // One that fails fails its case, though its limit is no plain number for the whole part.
        assert!(free.iter().all(|c| c.4 != Status::Fail));
        for line in ["check deflection(hook, at: hook.arm.top) <= 0.001 mm\n", "check deflection(hook) <= 0.0001 cm\n", "param most = 0.001 mm\ncheck deflection(hook) <= most\n"] {
            assert!(of(line).iter().any(|c| c.4 == Status::Fail), "{line}");
        }
    }

    #[test]
    fn what_is_not_solved_or_not_proven_is_never_said_to_hold() {
        let src = "part arm material PETG {\n  p = box(60, 20, h: 8)\n}\nfixed arm.p.side(-x)\nload 10 N on arm.p.side(+x) toward -z\ncheck safety_factor(arm) >= 1.5\n";
        let mut b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        let says = |b: &Build| {
            let reads: Vec<_> = b.checks.iter().map(|c| read(c, b)).collect();
            let s = summary(b, &reads);
            let found = super::super::tested::all(b, &reads, &s, &cases(b));
            let f = found.iter().find(|f| f.group == Group::Strength).unwrap();
            (f.counts(), f.parts[0].value.clone(), s.get(Group::Strength).unwrap().status)
        };
        use super::super::tested::How;
        assert_eq!(says(&b), (vec![(How::Passes, 1)], says(&b).1, Status::Pass));
        (b.checks[0].pass, b.checks[0].waits, b.checks[0].detail) = (None, true, "not run".into());
        assert_eq!((says(&b).0, says(&b).1.as_str(), says(&b).2), (vec![(How::Unsolved, 1)], "Not solved", Status::NotTested));
        (b.checks[0].waits, b.checks[0].detail) = (false, "not proven: it keeps the limit by less than it may be off by (3%), so give it a little more room. It is 1.52 in case main".into());
        assert_eq!((says(&b).0, says(&b).1.as_str(), says(&b).2), (vec![(How::Unproven, 1)], "Not proven", Status::Error));
        assert_eq!(why_not(&b, &b.checks[0]), "Too close to its limit to be sure");
    }

    #[test]
    fn a_check_that_could_not_run_says_what_is_missing() {
        let why = |b: &Build| b.checks.iter().filter(|c| c.pass.is_none()).map(|c| why_not(b, c)).collect::<Vec<_>>();
        let two = "part peg material PLA { a = box(10, 10, h: 30) at {x: 60, y: 0, z: 0} }\npart nut material PLA { a = box(10, 10, h: 30) at {x: 90, y: 0, z: 0} }\n";
        let load = "loadcase daily {\n  load 5 N on nut.a.top toward -z\n}\n";
        let ask = "check safety_factor(peg, case: daily) >= 2\n";
        assert_eq!(why(&built(&format!("{two}fixed peg.a.bottom\n{load}{ask}"))), ["Nothing pushes on it in the daily load"]);
        assert_eq!(why(&built(&format!("{two}{}{}", load.replace("nut", "peg"), ask))), ["Nothing holds it in place"]);
        assert_eq!(why(&built(&format!("{two}check natural_frequency(peg) >= 50 Hz\n"))), ["Nothing holds it in place"]);
    }

    #[test]
    fn a_check_with_no_data_is_an_error_that_says_why() {
        let b = built(&format!("{}check fatigue(hook, cycles: 10000) >= 1\n", HOOK.replace("part hook material PLA {", "part hook material glass {")));
        let s = summed(&b);
        let a = s.get(Group::Fatigue).unwrap();
        assert_eq!((a.status, a.short.as_str()), (Status::Error, "There is no fatigue data for glass"));
        // With data it says how it does.
        let s = summed(&built(&format!("{HOOK}check fatigue(hook, cycles: 10000) >= 1\n")));
        let a = s.get(Group::Fatigue).unwrap();
        assert!(a.short.contains("× fatigue factor, 1× needed"), "{}", a.short);
        assert!(summed(&built(HOOK)).get(Group::Fatigue).is_none(), "no row without a fatigue check");
        assert_eq!(s.get(Group::Size).unwrap().status, Status::Measured);
    }

    #[test]
    fn numbers_and_places_read_plainly() {
        assert_eq!([times(28.6), times(7.77), times(1.0), times(f64::INFINITY)], ["29×", "7.8×", "1×", "over 1,000×"]);
        assert_eq!([figures(1800.), figures(0.1589), figures(47.804), figures(78700.4)], ["1,800", "0.159", "47.8", "78,700"]);
        assert_eq!(place("bracket.lip.top", "bracket"), "Top of the lip");
        assert_eq!(place("bracket.arm.side(+z)", "bracket"), "Top of the arm");
        assert_eq!(place("hook.tip", "hook"), "The tip");
        let b = Build::crashed(String::new());
        let c = Check { text: "stress(hook) <= hook.material.yield / 2".into(), pass: Some(true), detail: "stress(hook) is 14.9 MPa at (2.5, 5, 13) in case main".into(), waits: false, with: vec![] };
        assert_eq!(sentence(&c, &read(&c, &b)), "Stress of 14.9 MPa, within its limit");
    }

    #[test]
    fn what_was_not_run_is_not_said_to_hold() {
        let src = "part bar material PETG { b = box(80, 14, h: 12) }\nfixed bar.b.side(-x)\nload 5 N on bar.b.side(+x) toward -z\ncheck safety_factor(bar) >= 2\ncheck deflection(bar) <= 9 mm\n";
        let path = std::path::Path::new("not_run.weave");
        // (A formula has an answer, and it is not told as one of the checks.)
        let wide = 80.0 + (std::process::id() % 1000) as f64 * 0.001;
        let src = src.replace("box(80", &format!("box({wide}"));
        let b = crate::real::build(&src, path);
        let a = summed(&b);
        let a = a.get(Group::Strength).unwrap();
        assert_eq!((a.status, a.title.as_str(), cases(&b)[0].status), (Status::NotTested, "2 checks not solved yet", Status::NotTested));
        // One of the two run is not enough.
        let b = crate::real::test(&src, path, &["safety_factor(bar) >= 2".into()]);
        let a = summed(&b);
        assert_eq!((a.get(Group::Strength).unwrap().status, a.get(Group::Strength).unwrap().title.as_str()), (Status::NotTested, "1 of 2 checks not solved yet"));
        let b = crate::real::test(&src, path, &[]);
        assert_eq!((summed(&b).get(Group::Strength).unwrap().status, cases(&b)[0].status), (Status::Pass, Status::Pass));
        // With no check of it, a formula's word is an estimate.
        let b = crate::real::test(src.split("check").next().unwrap(), path, &[]);
        assert_eq!(cases(&b)[0].status, Status::Measured);
    }

    #[test]
    fn the_fatigue_colours_agree_with_the_check() {
        for reversed in [false, true] {
            let ask = if reversed { ", reversed: true" } else { "" };
            // (Solid: the colours are of a coarser solve, which reads a hollow print's skin about a sixth low.)
            let b = built(&format!(
                "printer {{ infill: 100 }}\npart arm material PLA {{\n  plate = box(8, 60, h: 60)\n  bar = add cylinder(d: 14, h: 60) on plate.side(+x)\n  root = fillet bar.bottom.edges 6\n}}\nfixed arm.plate.side(-x)\nload 60 N on arm.bar.top toward -z\ncheck fatigue(arm, cycles: 20000{ask}) >= 1\n"
            ));
            let reads: Vec<_> = b.checks.iter().map(|c| read(c, &b)).collect();
            let l = lasts(&b, 0, &reads[0]).expect(&b.checks[0].detail);
            assert_eq!((l.part, l.case.as_str(), l.cycles, l.reversed), ("arm", "main", 20000., reversed));
            let m = b.analysis.as_ref().unwrap();
            let mut f = field::Field::solve(m, "arm", "main").unwrap();
            f.wear(m, b.part("arm").unwrap(), &l);
            let top = f.most_used() as f64;
            let factor: f64 = reads[0].value.as_ref().unwrap().parse().unwrap();
            assert!((top * factor / 100. - 1.).abs() < 0.1, "{top}% and a factor of {factor}: {}", b.checks[0].detail);
            // (The worst place has what the check says, exactly.)
            assert!((f.places_of(field::Metric::Wear)[0].value as f64 * factor - 100.).abs() < 1e-3);
            assert!(!stressed(b.part("arm"), &f, field::Metric::Wear).is_empty());
        }
    }

    #[test]
    fn the_heat_colours_are_the_builds_own_temperatures() {
        let b = built(include_str!("../../../examples/fan_case.weave"));
        let reads: Vec<_> = b.checks.iter().map(|c| read(c, &b)).collect();
        let heat = &b.analysis.as_ref().unwrap().heat;
        let case = hot_case(&b, heat, summary(&b, &reads).get(Group::Heat).unwrap(), None).unwrap();
        let map = heat.iter().find(|m| m.case == case).unwrap();
        let f = field::Field::heat(&b, map).unwrap();
        let hottest = map.result.parts.iter().map(|p| p.max_c).fold(f64::MIN, f64::max);
        let (lo, hi) = f.scale(field::Metric::Temperature);
        assert!((hi as f64 - hottest).abs() < 0.01 && lo as f64 >= map.ambient - 0.5, "{lo} to {hi}, {hottest} at most, {} round it", map.ambient);
        let spots = heated(&f, None);
        assert!(spots.len() <= 4 && spots[0].share == 1. && spots.windows(2).all(|w| w[0].share >= w[1].share));
        // The chip is inside: the case round it is seen through, what is bought is not.
        assert_eq!((f.parts[0].name, f.parts[0].hides.contains(&"case"), f.parts[0].hides.contains(&"sink")), ("board", true, false));
        assert!(f.parts.iter().find(|p| p.name == "case").unwrap().hides.is_empty());
        // Heat goes out from the board's chip: that is the hottest part, by name.
        let at = map.result.parts.iter().position(|p| p.max_c == hottest).unwrap();
        assert_eq!(spots[0].name, runs::pretty(&b.analysis.as_ref().unwrap().parts[map.parts[at]].name));
    }
}
