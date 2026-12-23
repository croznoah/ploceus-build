//! What a build's checks say, in plain words: every check and warning sorted into a few
//! questions (is it strong enough, will it print …), each with one answer and one status.
use super::*;
use ploceus_eval::loads::LoadKind;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Status {
    Fail,
    Warning,
    Pass,
    NotTested,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Fail => "Fail",
            Status::Warning => "Warning",
            Status::Pass => "Pass",
            Status::NotTested => "Not tested",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Group {
    Strength,
    Heat,
    Printability,
    Size,
    Fit,
    Stability,
    Water,
    Motion,
    Other,
}

impl Group {
    /// In the order the list shows them, before the ones that need attention move up.
    pub const ALL: [Group; 9] =
        [Group::Strength, Group::Heat, Group::Printability, Group::Size, Group::Fit, Group::Stability, Group::Water, Group::Motion, Group::Other];

    pub fn name(self) -> &'static str {
        match self {
            Group::Strength => "Strength",
            Group::Heat => "Heat",
            Group::Printability => "Printability",
            Group::Size => "Size and weight",
            Group::Fit => "Fit and assembly",
            Group::Stability => "Stability",
            Group::Water => "Water",
            Group::Motion => "Motion",
            Group::Other => "Other checks",
        }
    }

    /// Listed only when the design has something in it.
    fn extra(self) -> bool {
        matches!(self, Group::Fit | Group::Other)
    }

    /// What the group tests, for its page.
    pub fn about(self) -> &'static str {
        match self {
            Group::Strength => "This checks whether a part holds its load without breaking or bending too far.",
            Group::Heat => "This checks whether a part gets hot enough to soften, or runs hot with electronics inside.",
            Group::Printability => "This checks whether each part fits the bed and prints without support.",
            Group::Size => "This checks weight and size against the limits you set.",
            Group::Fit => "This checks gaps, screws and plugs, and whether the parts go together.",
            Group::Stability => "This checks whether a part tips over, slides or comes loose. A part fixed to a wall may not need it.",
            Group::Water => "This checks whether a part holds water or drains.",
            Group::Motion => "This checks hinges, slides and other moving parts for collisions.",
            Group::Other => "Checks this design defines for itself.",
        }
    }

    /// What the page's button asks for in chat: its label and the request.
    pub fn ask(self) -> (&'static str, &'static str) {
        match self {
            Group::Strength => ("Ask for a strength check", "Work out the likely loads and supports, then add strength checks"),
            Group::Heat => ("Add a heat check", "Find the heat sources and the hottest place this will be used, then add heat checks"),
            Group::Printability => ("Add a printability check", "Add checks that every part prints well"),
            Group::Size => ("Set limits", "Add checks for the largest size and weight this should have"),
            Group::Fit => ("Add a fit check", "Add checks for the gaps and the way the parts go together"),
            Group::Stability => ("Add a stability check", "Check whether this can tip over, slide or come loose"),
            Group::Water => ("Add a water check", "Check whether this holds water or drains"),
            Group::Motion => ("Add a motion check", "Check the moving parts for collisions over their whole range"),
            Group::Other => ("Ask about these checks", "Explain these checks"),
        }
    }
}

/// Which question each check answers. Every measure in `ploceus_eval::codes` is here (a test
/// holds it to that); one that is not goes under Other, so no check is ever hidden.
const MEASURES: &[(Group, &[&str])] = &[
    (
        Group::Strength,
        &[
            "deflection", "stress", "safety_factor", "buckling", "fatigue", "creep", "snap_strain", "hinge_strain", "pullout", "strip_torque", "bearing",
            "survives_drop",
        ],
    ),
    (Group::Heat, &["temperature", "keeps_shape", "air_rise", "airflow", "thermal_fit"]),
    (Group::Printability, &["printable", "fits_bed", "min_wall", "overhang_area", "single_solid"]),
    (Group::Size, &["mass", "printed_mass", "filament", "volume", "width", "depth", "height", "top", "bottom"]),
    (Group::Fit, &["gap", "clearance", "seated", "latched", "plugs_in", "assembles", "assembly_order", "installs_over", "stackup", "stackup_rss"]),
    (Group::Stability, &["tip_angle", "stays_upright", "stays_put", "lands", "moves"]),
    (Group::Water, &["water_held", "water_left", "drain_time"]),
    (Group::Motion, &["cycle", "holds_at", "drive_torque", "drive_time", "wear", "meshes"]),
    (Group::Other, &["looks", "visible"]),
];

fn known(name: &str) -> Option<Group> {
    MEASURES.iter().find(|(_, names)| names.contains(&name)).map(|(g, _)| *g)
}

/// The measure a check reads: the first call in it that is one (`min(gap(a, b), 2)` → `gap`).
fn measure(text: &str) -> Option<&str> {
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if c == '(' && !text[start..i].is_empty() && !matches!(&text[start..i], "min" | "max" | "abs" | "round_down" | "round_up" | "sqrt") {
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
        516 | 530 | 536 | 598 | 600 | 602 | 620 | 621 | 630 | 653 | 683 | 750..=758 => Group::Printability,
        670 => Group::Size,
        540..=544 | 548 | 552 | 556 => Group::Stability,
        520..=522 | 525 | 527..=529 | 531 | 532 | 545 | 546 | 549 | 554 | 558 | 577 | 581..=584 | 685 | 686 | 730 | 731 => Group::Fit,
        570 | 710 | 711 | 720..=722 => Group::Motion,
        _ => return None,
    })
}

pub struct Answer {
    pub group: Group,
    pub status: Status,
    /// The one answer, on top of the group's page.
    pub title: String,
    /// The same in the list, saying what the headline does not.
    pub line: String,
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
    let mut groups: Vec<Answer> = Group::ALL.iter().map(|&g| answer(g, b, reads)).filter(|a| !a.group.extra() || !a.checks.is_empty() || !a.warnings.is_empty()).collect();
    // What fails comes first; the rest keep their places.
    groups.sort_by_key(|a| a.status != Status::Fail);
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
    } else if count(Status::Pass) > 0 {
        "Everything tested so far passes".into()
    } else {
        "Nothing is tested yet".into()
    };
    let mut said: Vec<String> = Vec::new();
    for (status, one, many) in [
        (Status::Fail, "fails", "fail"),
        (Status::Pass, "passes", "pass"),
        (Status::Warning, "has a warning", "have warnings"),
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

fn answer(group: Group, b: &Build, reads: &[Read]) -> Answer {
    let checks: Vec<usize> = (0..b.checks.len()).filter(|&i| group_of(&b.checks[i].text) == group).collect();
    let warnings: Vec<usize> = (0..b.diags.len()).filter(|&i| !b.diags[i].error && warned(&b.diags[i].code) == Some(group)).collect();
    let mut status = if checks.iter().any(|&i| b.checks[i].pass == Some(false)) {
        Status::Fail
    } else if !warnings.is_empty() {
        Status::Warning
    } else if checks.iter().any(|&i| b.checks[i].pass == Some(true)) {
        Status::Pass
    } else {
        Status::NotTested
    };
    let failed = checks.iter().copied().find(|&i| b.checks[i].pass == Some(false));
    let said = |n: usize| {
        let mut s: Vec<String> = checks.iter().filter(|&&i| b.checks[i].pass != Some(false)).take(n).map(|&i| sentence(&b.checks[i], &reads[i])).collect();
        for x in s.iter_mut().skip(1) {
            *x = lower(x);
        }
        s.join(", ")
    };
    // What the build finds without being asked.
    let (mut title, mut line) = match group {
        Group::Strength => strength(b, &mut status, !checks.is_empty()),
        Group::Printability => printing(b, &mut status),
        Group::Size => (String::new(), if checks.is_empty() { size(b) } else { String::new() }),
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
        title = first_line(&b.diags[warnings[0]].message);
    }
    if line.is_empty() {
        line = if !checks.is_empty() {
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
                _ => "No checks yet",
            }
            .into()
        };
    }
    if title.is_empty() {
        title = match status {
            Status::NotTested if group == Group::Size => "No size or weight limits yet".into(),
            Status::NotTested if !checks.is_empty() => format!("{}: not measured yet", group.name()),
            Status::NotTested => format!("{} is not tested", group.name()),
            _ if group == Group::Size => "Within the limits".into(),
            _ => said(1),
        };
    }
    Answer { group, status, title, line, checks, warnings }
}

fn first_line(s: &str) -> String {
    let s = s.replace('`', "");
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
fn bend(x: f64) -> String {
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
    let written = super::source::load_ranges(&l.text).map(|(v, _)| l.text[v].trim().to_string()).filter(|s| s.starts_with(|c: char| c.is_ascii_digit() || c == '.'));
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
    let loads: Vec<_> = c.loads.iter().filter(|l| l.part == part).collect();
    match loads.as_slice() {
        [] if c.gravity.is_some() => "its own weight".into(),
        [] => "its load".into(),
        [l] => match l.kind {
            LoadKind::Force => amount(l),
            LoadKind::Pressure => format!("{} of pressure", amount(l)),
            LoadKind::Torque => format!("{} of twist", amount(l)),
        },
        many => format!("its {} loads", many.len()),
    }
}

/// Below this, a margin is worth a warning: prints vary, and loads are guesses.
const THIN_MARGIN: f64 = 2.;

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
    let found = if worst.1.safety < 1. {
        Status::Fail
    } else if worst.1.safety < THIN_MARGIN {
        Status::Warning
    } else {
        Status::Pass
    };
    *status = found.min(*status);
    // The headline is the first load; one that is too weak or close to it goes before.
    let shown = if found == Status::Pass { solved[0].0 } else { worst.0 };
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
        _ => "as modelled",
    }
}

/// How one part lies, in the words of Properties › Printer.
pub fn lies(p: &ploceus_eval::printing::PartPrint) -> &'static str {
    match p.how {
        ploceus_eval::printing::How::Modelled => "as modelled",
        ploceus_eval::printing::How::Auto => "side picked for you",
        ploceus_eval::printing::How::Written => side_words(&p.side),
    }
}

/// "PETG, 15% infill, as modelled".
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
        materials.push(&b.machine.material);
    }
    let side = match sides.as_slice() {
        [] => "as modelled",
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

fn size(b: &Build) -> String {
    let made: Vec<_> = b.parts.iter().filter(|p| !p.reference).collect();
    let grams: f64 = b.prints.iter().filter_map(|p| p.estimate.as_ref()).map(|e| e.solid).sum();
    match made.as_slice() {
        [] => String::new(),
        [p] => {
            let d = p.hi - p.lo;
            format!("{} g solid, {} × {} × {} mm", figures(grams), figures(d.x as f64), figures(d.y as f64), figures(d.z as f64))
        }
        many => format!("{} g solid, in {} parts", figures(grams), many.len()),
    }
}

// ---------------------------------------------------------------- one check

/// "70.664 g" → (70.664, "g"), with units written one way (`degC` → `°C`).
fn quantity(s: &str) -> Option<(f64, String)> {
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

fn shown((n, unit): &(f64, String)) -> String {
    match unit.as_str() {
        "" => figures(*n),
        "°" => format!("{}°", figures(*n)),
        u => format!("{} {u}", figures(*n)),
    }
}

/// The comparison a check makes: whether it wants less, and the right-hand side.
fn limit(text: &str) -> Option<(bool, &str)> {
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
        "volume" => ["Holds or fills", "", "Too much volume", "Too little volume"],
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
        "creep" => ["Sags", "over time", "Sags too far", "Sags too little"],
        "stress" => ["Stress of", "", "Too much stress", "Too little stress"],
        "safety_factor" => ["Margin of", "", "Margin too big", "Margin too small"],
        "buckling" => ["Buckles at", "times the load", "Buckles too late", "Buckles too soon"],
        "fatigue" => ["Fatigue margin of", "", "Fatigue margin too big", "Wears out too soon"],
        "snap_strain" => ["Snap bends to", "strain", "Snap bends too far", "Snap bends too little"],
        "hinge_strain" => ["Hinge bends to", "strain", "Hinge bends too far", "Hinge bends too little"],
        "pullout" => ["Screws pull out at", "", "Screws hold too well", "Screws pull out too soon"],
        "strip_torque" => ["Threads strip at", "", "Threads hold too well", "Threads strip too soon"],
        "bearing" => ["Bolt margin of", "", "Bolt margin too big", "Bolt margin too small"],
        "temperature" => ["Reaches", "", "Too hot", "Too cold"],
        "air_rise" => ["Air inside warms by", "", "Air gets too warm", "Air stays too cool"],
        "airflow" => ["Air moves at", "", "Too much airflow", "Too little airflow"],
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
        "cycle" => ["Moves through its whole range", "Jams or hits something"],
        "holds_at" => ["Stays where you leave it", "Does not stay where you leave it"],
        "meshes" => ["The gears mesh", "The gears do not mesh"],
        "looks" => ["Looks right", "Does not look right"],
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
        return format!("{name}: not measured yet");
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
        return if pass { format!("{} holds", c.text) } else { format!("{} does not hold", c.text) };
    };
    if let Some([yes, no]) = verdict(name) {
        return if pass { yes } else { no }.into();
    }
    let (Some([before, after, ..]), Some(value)) = (words(name), r.value.as_deref()) else {
        return format!("{} {}", runs::pretty(name), if pass { "passes" } else { "fails" });
    };
    let v = quantity(value);
    let mut s = [before, &v.as_ref().map(shown).unwrap_or_else(|| value.into()), after].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    if let Some((less, right)) = limit(&c.text) {
        match quantity(right) {
            Some(mut q) => {
                // A bare limit is in the value's own unit.
                if q.1.is_empty()
                    && let Some(v) = &v
                {
                    q.1 = v.1.clone();
                }
                s.push_str(&match (less, pass) {
                    (true, true) if known(name) == Some(Group::Size) => format!(" of {}", shown(&q)),
                    (true, true) => format!(" (limit {})", shown(&q)),
                    (true, false) => format!(", over the {} limit", shown(&q)),
                    (false, true) => format!(" (needs {})", shown(&q)),
                    (false, false) => format!(", under the {} it needs", shown(&q)),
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

/// A failed check as a headline: "Too heavy by 10.7 g".
pub fn failure(c: &Check, r: &Read) -> String {
    let too = measure(&c.text).and_then(words).zip(limit(&c.text)).map(|([_, _, over, under], (less, right))| (if less { over } else { under }, right));
    let Some((too, right)) = too else { return sentence(c, r) };
    match (r.value.as_deref().and_then(quantity), quantity(right)) {
        (Some(v), Some(q)) if (q.1.is_empty() || q.1 == v.1) && v.0 != q.0 => format!("{too} by {}", shown(&((v.0 - q.0).abs(), v.1))),
        _ => too.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(src: &str) -> Build {
        crate::real::build(src, std::path::Path::new("design.weave"))
    }
    fn summed(b: &Build) -> Summary {
        let reads: Vec<_> = b.checks.iter().map(|c| read(c, b)).collect();
        summary(b, &reads)
    }
    const BRACKET: &str = include_str!("../../../examples/loaded_bracket.weave");

    #[test]
    fn every_check_the_language_has_is_in_a_group() {
        let mut n = 0;
        for (code, what) in ploceus_eval::codes::CODES.iter().filter(|(c, _)| c.starts_with('C') && !matches!(*c, "C0001" | "C0999")) {
            let name = what.split(':').next().unwrap();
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
    fn the_bracket_reads_as_one_answer_and_seven_rows() {
        let b = built(BRACKET);
        let s = summed(&b);
        assert_eq!(s.title, "Holds 2 kg with a 29× margin");
        let rows: Vec<_> = s.groups.iter().map(|a| (a.group.name(), a.line.as_str(), a.status.word())).collect();
        assert_eq!(
            rows,
            [
                ("Strength", "29× margin with 2 kg, 7.8× with 150 N", "Pass"),
                ("Heat", "Stays firm at 50 °C, with 15 °C to spare", "Pass"),
                ("Printability", "Fits the bed, needs 1,800 mm² of support", "Warning"),
                ("Size and weight", "Weighs 47.8 g of 60 g, 50 mm wide of 100 mm", "Pass"),
                ("Stability", "Nothing says how it could tip", "Not tested"),
                ("Water", "No check for leaks or draining", "Not tested"),
                ("Motion", "No moving parts", "Not tested"),
            ]
        );
        assert_eq!(s.sub, "3 checks pass, 1 has a warning, 3 are not tested");
        assert_eq!(s.get(Group::Printability).unwrap().title, "Needs support under the arm");
        assert_eq!(print_line(&b), "PETG, 15% infill, as modelled");
        let every: usize = s.groups.iter().map(|a| a.checks.len()).sum();
        assert_eq!(every, b.checks.len(), "every check is on some page");
    }

    #[test]
    fn a_failure_leads() {
        let b = built(&BRACKET.replace("param reach = 60", "param reach = 110"));
        let s = summed(&b);
        assert_eq!(s.title, "Too heavy by 10.7 g");
        assert_eq!((s.groups[0].group, s.groups[0].line.as_str()), (Group::Size, "Weighs 70.7 g, over the 60 g limit"));
        assert!(s.sub.starts_with("1 check fails, 2 pass"), "{}", s.sub);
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

    #[test]
    fn numbers_and_places_read_plainly() {
        assert_eq!([times(28.6), times(7.77), times(1.0), times(f64::INFINITY)], ["29×", "7.8×", "1×", "over 1,000×"]);
        assert_eq!([figures(1800.), figures(0.1589), figures(47.804), figures(78700.4)], ["1,800", "0.159", "47.8", "78,700"]);
        assert_eq!(place("bracket.lip.top", "bracket"), "Top of the lip");
        assert_eq!(place("bracket.arm.side(+z)", "bracket"), "Top of the arm");
        assert_eq!(place("hook.tip", "hook"), "The tip");
        let b = Build::crashed(String::new());
        let c = Check { text: "stress(hook) <= hook.material.yield / 2".into(), pass: Some(true), detail: "stress(hook) is 14.9 MPa at (2.5, 5, 13) in case main".into() };
        assert_eq!(sentence(&c, &read(&c, &b)), "Stress of 14.9 MPa, within its limit");
    }
}
