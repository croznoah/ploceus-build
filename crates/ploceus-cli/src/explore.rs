//! Read-only parameter exploration: `ploceus sweep` and `ploceus optimize`. Only parsed parameter
//! value spans are substituted; the design file is never written.
//!
//! Constraints are `check`s: the design's own (`--require checks`) and any given on the command
//! line (`--require "deflection(hook) <= 1 mm"`), which are added to the design as `check`
//! lines, so every measure works, the simulations included (structural, heat, airflow, …).
//!
//! `optimize` screens a grid of samples on the reduced simulation models only (milliseconds a
//! sample; FEA answers only from its cache), then builds the lightest candidates with the full
//! tiered rule (FEA when a reduced answer is within 30% of its limit,
//! cached by the geometry and loads it reads) until one passes. Around that one it bisects each
//! parameter towards its lighter neighbour that failed, the same two stages each step. All of it
//! takes as long as it needs, or up to a limit that is given (`--time 60s`; then it says what it did
//! not get to). It reports the
//! chosen values, every constraint with its value and the tier that answered, and which
//! constraints are active: they stop the design getting lighter.

use ploceus_lang::ast::{ExprKind, Item, Param};
use std::time::{Duration, Instant};
use std::{fmt::Write, path::Path};

pub fn valid(m: &ploceus_eval::Model) -> bool {
    m.diags.is_empty()
        && m.parts.iter().any(|p| !p.given && p.body.is_some())
        && m.checks.iter().chain(m.variants.iter().flat_map(|v| &v.checks)).all(|c| c.look.is_some() || c.pass == Some(true))
        && m.variants.iter().all(|v| v.own_errors(m) == 0)
}

fn parameter(src: &str, name: &str) -> Result<Param, String> {
    let (file, errors) = ploceus_lang::parser::parse(src);
    if !errors.is_empty() {
        return Err(format!("as written with these sizes it does not read: {}", errors[0].message));
    }
    let mut all: Vec<Param> = file.items.into_iter().filter_map(|i| if let Item::Param(p) = i { Some(p) } else { None }).collect();
    match all.iter().position(|p| p.name.name == name) {
        Some(i) => Ok(all.swap_remove(i)),
        None if src.lines().any(|l| ["include \"", "use \""].iter().any(|w| l.trim_start().starts_with(w))) => Err(format!("no param `{name}` in this file, and those of a file it includes or uses are not set from here: give `--set` to that file itself, or try the other value in a copy of it")),
        None if all.is_empty() => Err(format!("no param `{name}`: the design has none (`param {name} = 3 in 2..6` at its top)")),
        None => Err(format!("no param `{name}`: the design's are {}", all.iter().map(|p| p.name.name.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

/// A number as written, with the unit it has: `40`, `3 mm`, `-8`.
fn literal(e: &ploceus_lang::ast::Expr) -> Option<(f64, Option<String>)> {
    match &e.kind {
        ExprKind::Num { value, unit } => Some((*value, unit.clone())),
        ExprKind::Neg(e) => match &e.kind {
            ExprKind::Num { value, unit } => Some((-value, unit.clone())),
            _ => None,
        },
        _ => None,
    }
}

fn number(s: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("expected finite number, got {s}"))
}
fn set(src: &str, name: &str, v: f64) -> Result<String, String> {
    let p = parameter(src, name)?;
    let Some((_, unit)) = literal(&p.value) else {
        return Err(format!("{name} must have a numeric literal default"));
    };
    let mut text = src.to_owned();
    text.replace_range(
        p.value.span.start as usize..p.value.span.end as usize,
        &format!("{}{}", fmt(v), unit.unwrap_or_default()),
    );
    Ok(text)
}
pub fn overrides(src: &str, args: &[String]) -> Result<String, String> {
    let mut text = src.to_owned();
    for (i, a) in args.iter().enumerate().filter(|(_, a)| a.as_str() == "--set") {
        for one in args.get(i + 1).map_or("", String::as_str).split(',') {
            let (name, val) = one.split_once('=').ok_or_else(|| format!("{a} needs name=value (`{a} width=40,wall=3`)"))?;
            let (name, val) = (name.trim(), val.trim());
            // A text param (`param word = "MILK"`) takes text, in quotes or not.
            let p = parameter(&text, name)?;
            if let ExprKind::Str(_) = p.value.kind {
                let val = val.trim_matches('"').replace('\\', "\\\\").replace('"', "\\\"");
                text.replace_range(p.value.span.start as usize..p.value.span.end as usize, &format!("\"{val}\""));
                continue;
            }
            text = set(&text, name, number(val)?)?;
        }
    }
    Ok(text)
}

/// How long a command may take: `90`, `90s`, `10m`, `1h`.
pub fn time(text: &str) -> Result<Duration, String> {
    let t = text.trim();
    let (n, each) = [("min", 60.0), ("m", 60.0), ("h", 3600.0), ("s", 1.0)].iter().find_map(|(u, k)| Some((t.strip_suffix(u)?, *k))).unwrap_or((t, 1.0));
    match n.trim().parse::<f64>() {
        Ok(v) if (0.5..=86_400.0).contains(&(v * each)) => Ok(Duration::from_secs_f64(v * each)),
        _ => Err(format!("--time is how long it may take, half a second to a day: `--time 90s`, `--time 10m` (not `{text}`)")),
    }
}

/// A number as written back into the design: no float noise (`2.6000000000000005`).
fn fmt(v: f64) -> String {
    let r = (v * 1e6).round() / 1e6;
    let s = format!("{r}");
    if s == "-0" { "0".into() } else { s }
}

/// One parameter to vary: its sampled values, and the range it may take (for refining).
struct Axis {
    name: String,
    values: Vec<f64>,
    range: (f64, f64),
    /// Only these values, none between them (`param belt = 9 in [9, 15]`).
    fixed: bool,
}

fn axis(src: &str, s: &str) -> Result<Axis, String> {
    if let Some((name, spec)) = s.split_once('=') {
        let values = spec.split(':').map(number).collect::<Result<Vec<_>, _>>()?;
        let &[start, end, step] = values.as_slice() else {
            return Err("use name=start:end:step".into());
        };
        let steps = (end - start) / step;
        if !steps.is_finite() || !(0.0..256.0).contains(&steps) {
            return Err("use a nonzero step towards the end, at most 256 samples".into());
        }
        let points: Vec<f64> = (0..=((steps + 1e-10).floor() as usize))
            .map(|i| {
                let v = start + i as f64 * step;
                if (v - end).abs() < 1e-10 { end } else { v }
            })
            .collect();
        // Also check that the name is a parameter with a literal default.
        set(src, name, start)?;
        return Ok(Axis { name: name.into(), range: (start.min(end), start.max(end)), fixed: false, values: points });
    }
    let p = parameter(src, s)?;
    if let (false, Some((_, unit))) = (p.choices.is_empty(), literal(&p.value)) {
        let mut values: Vec<f64> = p.choices.iter().filter_map(literal).filter_map(|(value, u)| (u == unit).then_some(value)).collect();
        if values.len() == p.choices.len() {
            values.sort_by(f64::total_cmp);
            // (Only the values listed: no size between two of them is tried.)
            return Ok(Axis { name: s.into(), range: (values[0], values[values.len() - 1]), fixed: true, values });
        }
    }
    if let (Some((a, b)), Some((value, unit))) = (&p.range, literal(&p.value))
        && let (Some((lo, u)), Some((hi, w))) = (literal(a), literal(b))
        && u == unit
        && w == unit
    {
        // Five evenly spaced values and the default.
        let mut values: Vec<f64> = (0..5).map(|k| lo + (hi - lo) * k as f64 / 4.0).collect();
        values.push(value);
        values.sort_by(f64::total_cmp);
        values.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        return Ok(Axis { name: s.into(), values, range: (lo, hi), fixed: false });
    }
    Err(format!("use {s}=start:end:step or declare a literal range with the default's unit (`param {s} = 3 in 2..6`)"))
}

#[derive(Clone, Copy, PartialEq)]
enum Objective {
    Volume,
    Mass,
}

impl Objective {
    fn unit(self) -> &'static str {
        match self {
            Objective::Volume => "mm³",
            Objective::Mass => "g",
        }
    }
    fn word(self) -> &'static str {
        match self {
            Objective::Volume => "volume",
            Objective::Mass => "mass",
        }
    }
}

/// One constraint's result in one sample.
#[derive(Clone)]
struct Con {
    text: String,
    pass: Option<bool>,
    /// The measured value as the check gives it ("5.3 mm").
    value: Option<String>,
    /// The value and the limit as numbers, when both read as numbers in the same unit.
    margin: Option<f64>,
    /// The simulation tier that answered ("reduced: cantilever beam …", "FEA: …").
    tier: Option<String>,
    /// Not answered by the screen: the reduced models do not fit this part and its FEA is not
    /// cached yet, so only a full build (FEA) can say.
    open: bool,
    /// Why it was not answered, when it was not (the check's own words, shortened).
    why: String,
}

/// One built sample.
#[derive(Clone)]
struct Sample {
    values: Vec<f64>,
    objective: f64,
    errors: usize,
    /// Warnings the design as written does not have.
    new_warnings: Vec<String>,
    cons: Vec<Con>,
    /// Built with the full tiered rule (else screened on the reduced models).
    full: bool,
    /// The first error, or new warning, in its own words.
    said: Option<String>,
}

impl Sample {
    fn ok(&self) -> bool {
        self.errors == 0 && self.new_warnings.is_empty() && self.objective.is_finite() && self.objective > 0.0 && self.cons.iter().all(|c| c.pass == Some(true))
    }
    /// Passes the screen, or is left open by it (only FEA can answer): worth a full build.
    fn may_pass(&self) -> bool {
        self.errors == 0 && self.new_warnings.is_empty() && self.objective.is_finite() && self.objective > 0.0 && self.cons.iter().all(|c| c.pass == Some(true) || c.open)
    }
    fn open(&self) -> bool {
        self.cons.iter().any(|c| c.open)
    }
    /// Constraints the full build could not answer (`skip`: FEA would not fit the budget, …),
    /// with why: not a failure of the design, but not a pass either.
    fn unanswered(&self) -> Vec<(String, String)> {
        self.cons.iter().filter(|c| c.pass.is_none() && !c.open).map(|c| (c.text.clone(), c.why.clone())).collect()
    }
    fn failing(&self) -> Vec<String> {
        let mut out: Vec<String> = self.cons.iter().filter(|c| c.pass != Some(true) && !c.open).map(|c| if c.pass.is_none() { format!("{} (not answered: {})", c.text, c.why) } else { c.text.clone() }).collect();
        if self.errors > 0 {
            out.push(format!("{} build error{}", self.errors, if self.errors == 1 { "" } else { "s" }));
        }
        out.extend(self.new_warnings.iter().map(|w| format!("new warning {w}")));
        out
    }
}

/// "X is 5.3 mm at …" → "5.3 mm"; the number and unit right after the first " is ".
fn measured(detail: &str) -> Option<(f64, String, String)> {
    let i = detail.find(" is ")?;
    let rest = &detail[i + 4..];
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == ',').collect();
    let v: f64 = num.replace(',', "").parse().ok()?;
    let after = &rest[num.len()..];
    let unit: String = after.trim_start().chars().take_while(|c| !c.is_whitespace() && *c != ',' && *c != ')' && *c != '(' && *c != ';').collect();
    let unit = if after.starts_with(' ') && !unit.is_empty() && !unit.starts_with('(') && unit.chars().next().is_some_and(|c| !c.is_ascii_digit()) && unit.len() <= 5 { unit } else { String::new() };
    let shown = if unit.is_empty() { num.clone() } else { format!("{num} {unit}") };
    Some((v, unit, shown))
}

/// The limit of `lhs <= 1 mm` as a number and unit, when it is a literal.
fn limit(text: &str) -> Option<(f64, String, bool)> {
    for (op, less) in [("<=", true), (">=", false), ("<", true), (">", false)] {
        if let Some(i) = text.rfind(op) {
            let rhs = text[i + op.len()..].trim();
            let num: String = rhs.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
            let v: f64 = num.parse().ok()?;
            let unit = rhs[num.len()..].trim().to_string();
            if unit.contains(' ') || unit.contains('(') || unit.contains('.') {
                return None;
            }
            return Some((v, unit, less));
        }
    }
    None
}

fn tier(detail: &str) -> Option<String> {
    let i = detail.rfind(" [")?;
    let t = &detail[i + 2..];
    let end = t.find(';').or_else(|| t.find(']'))?;
    let t = t[..end].trim();
    if !(t.starts_with("reduced") || t.starts_with("FEA") || t.starts_with("fine") || t.contains("model")) {
        return None;
    }
    // Short: up to the second comma ("reduced: cantilever beam 64 mm along +x, section 8 deep × 6 wide").
    Some(t.splitn(3, ", ").take(2).collect::<Vec<_>>().join(", "))
}

struct Run<'a> {
    src: &'a str,
    dir: Option<&'a Path>,
    axes: Vec<Axis>,
    objective: Objective,
    /// Check texts to require besides the design's own (by text).
    added: Vec<String>,
    /// Those of them the design does not have already: added to it as `check` lines.
    append: Vec<String>,
    own_checks: bool,
    base_warnings: Vec<String>,
    allow_warnings: bool,
    deadline: Option<Instant>,
    built: usize,
    /// Every sample built (screened or full).
    all_built: Vec<Sample>,
    /// Which simulated checks a sweep solves. (An optimization goes about them its own way.)
    solve: Option<ploceus_eval::asked::Run>,
    /// Nothing was required: every check with an answer is told, and those that wait for one are not.
    tells: bool,
}

impl Run<'_> {
    fn text(&self, values: &[f64]) -> Result<String, String> {
        let mut text = self.src.to_owned();
        for (a, v) in self.axes.iter().zip(values) {
            text = set(&text, &a.name, *v)?;
        }
        if !self.append.is_empty() {
            text.push_str("\n// ploceus optimize: required on the command line\n");
            for c in &self.append {
                text.push_str(&format!("check {c}\n"));
            }
        }
        Ok(text)
    }

    fn build(&mut self, values: &[f64], full: bool) -> Result<Sample, String> {
        let text = self.text(values)?;
        ploceus_eval::sim::set_reduced_only(!full);
        let build = || ploceus_eval::evaluate_in(&text, self.dir);
        let m = match &self.solve {
            Some(run) => ploceus_eval::asked::with(run.clone(), build),
            None => build(),
        };
        ploceus_eval::sim::set_reduced_only(false);
        self.built += 1;
        let s = self.sample(values, &m, full);
        self.all_built.push(s.clone());
        Ok(s)
    }

    fn sample(&self, values: &[f64], m: &ploceus_eval::Model, full: bool) -> Sample {
        let objective = match self.objective {
            Objective::Volume => m.parts.iter().filter(|p| !p.given).filter_map(|p| p.mass_props()).map(|m| m.volume).sum(),
            Objective::Mass => {
                let printed: Vec<f64> = m.prints.iter().filter_map(|p| p.estimate.as_ref().map(|e| e.printed)).collect();
                if printed.is_empty() { f64::NAN } else { printed.iter().sum() }
            }
        };
        let cons = m
            .checks
            .iter()
            .filter(|c| c.look.is_none())
            .filter(|c| !(self.tells && c.waits()))
            .filter(|c| self.own_checks || self.tells || self.added.iter().any(|a| norm(a) == norm(&c.text)))
            .map(|c| {
                let got = measured(&c.detail);
                let margin = match (&got, limit(&c.text)) {
                    (Some((v, u, _)), Some((l, lu, less))) if (u == &lu || lu.is_empty()) && l != 0.0 => Some(if less { (l - v) / l.abs() } else { (v - l) / l.abs() }),
                    _ => None,
                };
                let open = !full && c.pass != Some(true) && c.detail.contains("FEA runs when this candidate is confirmed");
                let why = if c.pass.is_none() {
                    let d = c.detail.rsplit("; and ").next().unwrap_or(&c.detail);
                    let d = d.split(" (meshing failed").next().unwrap_or(d);
                    let d = d.split("; ask for").next().unwrap_or(d);
                    d.chars().take(160).collect()
                } else {
                    String::new()
                };
                Con { text: c.text.clone(), pass: c.pass, value: got.map(|g| g.2), margin, tier: tier(&c.detail), open, why }
            })
            .collect();
        let new_warnings = if self.allow_warnings {
            vec![]
        } else {
            let mut w: Vec<String> = m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Warning).map(|d| d.code.to_string()).filter(|c| !self.base_warnings.contains(c)).collect();
            w.sort();
            w.dedup();
            w
        };
        let of = |d: &ploceus_lang::Diag| format!("{}[{}] {}{}", if d.severity == ploceus_lang::Severity::Error { "error" } else { "warning" }, d.code, d.path.as_ref().map_or(String::new(), |p| format!("{p}: ")), d.message);
        let said = m.diags.iter().find(|d| d.severity == ploceus_lang::Severity::Error).or_else(|| m.diags.iter().find(|d| new_warnings.contains(&d.code.to_string()))).map(|d| cut(&of(d), 200));
        Sample { values: values.to_vec(), objective, errors: m.errors(), new_warnings, cons, full, said }
    }

    fn label(&self, values: &[f64]) -> String {
        self.axes.iter().zip(values).map(|(a, v)| format!("{}={}", a.name, fmt(*v))).collect::<Vec<_>>().join(" ")
    }

    fn out_of_time(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// At most so many characters of it.
fn cut(s: &str, most: usize) -> String {
    let short: String = s.chars().take(most).collect();
    if short.len() < s.len() { short + " …" } else { short }
}

/// The rows of a sweep: how each size does, and what each check measures there. What is the same at
/// every size is told once.
fn rows(r: &Run, samples: &[Sample]) -> String {
    let told = |c: &Con| match (&c.value, c.pass) {
        (_, None) => format!("? ({})", c.why),
        (Some(v), Some(ok)) => format!("{v}{}", if ok { "" } else { " FAIL" }),
        (None, Some(ok)) => if ok { "holds".into() } else { "FAIL".into() },
    };
    let whole: Vec<&Sample> = samples.iter().filter(|s| s.errors == 0).collect();
    let same: Vec<&Con> = whole.first().filter(|_| whole.len() > 1).map_or(Vec::new(), |f| f.cons.iter().filter(|c| c.pass == Some(true) && whole.iter().all(|s| s.cons.iter().any(|d| d.text == c.text && told(d) == told(c)))).collect());
    // (`min_wall(pot) >= 2` is told as `min_wall(pot)`, with its limit where it fails.)
    let name = |c: &Con| if c.pass == Some(true) { ["<=", ">=", "==", "<", ">"].iter().find_map(|op| c.text.split_once(op)).map_or(c.text.as_str(), |x| x.0.trim()).to_string() } else { c.text.clone() };
    let mut o = String::new();
    for s in samples {
        let obj = if s.objective.is_finite() { format!("  {}: {:.0} {}", r.objective.word(), s.objective, r.objective.unit()) } else { String::new() };
        o += &format!("{} {}{obj}", if s.ok() { "pass" } else { "reject" }, r.label(&s.values));
        // (The checks of a design with parts missing are of another design.)
        let mut each: Vec<String> = s.cons.iter().filter(|c| s.errors == 0 && !same.iter().any(|d| d.text == c.text)).map(|c| format!("  {}: {}", name(c), told(c))).collect();
        // (A measure between two limits is one measure.)
        each.dedup();
        o += &each.concat();
        if let Some(w) = &s.said {
            o += &format!("  {w}");
        }
        o.push('\n');
    }
    if !same.is_empty() {
        o += &format!("the same at every size: {}\n", same.iter().map(|c| format!("{}: {}", name(c), told(c))).collect::<Vec<_>>().join(", "));
    }
    o
}

fn row(r: &Run, s: &Sample) -> String {
    let status = if s.ok() { "pass" } else if s.may_pass() { "open" } else { "reject" };
    let obj = if s.objective.is_finite() { format!("{:.2} {}", s.objective, r.objective.unit()) } else { format!("no {}", r.objective.word()) };
    let cons: Vec<String> = s.cons.iter().map(|c| if c.open { "? FEA at confirm".to_string() } else { format!("{} {}", c.value.clone().unwrap_or_else(|| "?".into()), if c.pass == Some(true) { "ok" } else { "FAIL" }) }).collect();
    let fail = s.failing();
    format!(
        "{status} {} {obj}{}{}",
        r.label(&s.values),
        if cons.is_empty() { String::new() } else { format!(" [{}]", cons.join(", ")) },
        if fail.is_empty() { String::new() } else { format!(" (fails: {})", fail.join("; ")) }
    )
}

/// The round number (1, 2 or 5 times a power of ten) next to `x`, not over it.
fn nice(x: f64) -> f64 {
    let p = 10f64.powf(x.log10().floor());
    [5.0, 2.0, 1.0].into_iter().map(|k| k * p).find(|s| *s <= x * (1.0 + 1e-9)).unwrap_or(p)
}

/// `ploceus sweep design.weave`: every param at each end of its range, the others as written, and
/// what breaks there. Nothing is solved: a simulated check counts only where its answer is known.
fn ends(src: &str, dir: Option<&Path>, budget: Option<Duration>, out: &mut String) -> Result<(), String> {
    let build = |src: &str| ploceus_eval::asked::with(ploceus_eval::asked::Run::known(), || ploceus_eval::evaluate_in(src, dir));
    // What is wrong with it, a line each: errors, failed checks, warnings.
    let wrong = |m: &ploceus_eval::Model| -> Vec<(String, String)> {
        let of = |d: &ploceus_lang::Diag| format!("{}{}", d.path.as_ref().map_or(String::new(), |p| format!("{p}: ")), d.message);
        let has = |s: ploceus_lang::Severity| m.diags.iter().filter(move |d| d.severity == s);
        let errors: Vec<_> = has(ploceus_lang::Severity::Error).map(|d| (d.code.to_string(), format!("error[{}] {}", d.code, of(d)))).collect();
        if !errors.is_empty() {
            // (The checks of a design with parts missing are of another design.)
            return errors;
        }
        let fails = m.checks.iter().filter(|c| c.pass == Some(false)).map(|c| (c.text.clone(), format!("FAIL {} ({})", c.text, c.detail)));
        // (An `accept` with nothing to accept at that size is no fault of the size.)
        fails.chain(has(ploceus_lang::Severity::Warning).filter(|d| d.code != "W0591").map(|d| (d.code.to_string(), format!("warning[{}] {}{}", d.code, cut(&of(d), 260), d.fix.as_ref().filter(|_| d.code == "W0685").map_or(String::new(), |f| format!("\n    fix there: {f}")))))).collect()
    };
    let t0 = Instant::now();
    let limit = budget.unwrap_or(Duration::from_secs(60));
    let base = build(src);
    if base.errors() > 0 {
        return Err(format!("the design has {} error(s) as written: fix them before varying it (`ploceus build`)", base.errors()));
    }
    // Weight nobody needs is advice, and so is a guessed one: a range that reaches it is not wrong there.
    const ADVICE: &[&str] = &["W0670", "W0732"];
    // (That nobody has looked at the pictures yet is no fault of a size.)
    let was: Vec<_> = wrong(&base).into_iter().filter(|w| !ADVICE.contains(&w.0.as_str())).collect();
    if !was.is_empty() {
        let _ = writeln!(out, "already wrong as written, so told of again below only where it gets much worse:");
        for w in was.iter().take(6) {
            let _ = writeln!(out, "  {}", cut(&w.1, 160));
        }
    }
    let known: Vec<String> = was.into_iter().map(|w| w.0).chain(ADVICE.iter().map(|c| c.to_string())).collect();
    // (A check that fails as written and is far worse at an end is news there.)
    let how = |m: &ploceus_eval::Model, text: &str| m.checks.iter().find(|c| c.text == text && c.pass == Some(false)).and_then(ploceus_eval::digest::nearness);
    let worse = |m: &ploceus_eval::Model, text: &str| matches!((how(&base, text), how(m, text)), (Some(was), Some(is)) if is < 0.7 * was);
    // (What was accepted as written is not what is wrong there, where it names another place.)
    let names = |t: &str| -> Vec<String> { t.split('`').skip(1).step_by(2).map(|n| n.chars().filter(|c| !c.is_ascii_digit()).collect()).collect() };
    // What a warning is about: its features, not which of their faces (another size shows another), and
    // for two parts in each other's way the parts.
    let about = |d: &ploceus_lang::Diag| -> std::collections::BTreeSet<String> {
        const FACES: &[&str] = &["side", "round", "corner", "top", "bottom", "face", "start", "end", "bore", "floor", "opening", "edges", "surface", "outside", "inside"];
        names(&d.message)
            .iter()
            .map(|n| {
                let mut parts: Vec<&str> = n.split(['(', '[']).next().unwrap_or(n).split('.').collect();
                if matches!(d.code, "W0570" | "W0577") {
                    parts.truncate(1);
                } else if parts.len() > 1 && parts.last().is_some_and(|l| FACES.contains(l)) {
                    parts.pop();
                }
                parts.join(".")
            })
            .collect()
    };
    let other = |m: &ploceus_eval::Model| -> Vec<String> {
        let told = |a: &ploceus_eval::accept::Accepted| (a.diag.code, a.diag.path.clone());
        m.accepted
            .iter()
            .filter(|a| !a.reason.ends_with(" is soft"))
            .filter(|a| base.accepted.iter().any(|b| told(b) == told(a)) && !base.accepted.iter().any(|b| told(b) == told(a) && about(&a.diag).is_subset(&about(&b.diag))))
            .map(|a| format!("warning[{}], accepted for something else (\"{}\"): {}", a.diag.code, a.reason, a.diag.message))
            .collect()
    };
    // (A warning told of as written is another one where it names another face.)
    let warned = |m: &ploceus_eval::Model, code: &str| -> Vec<String> { m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Warning && d.code == code).flat_map(|d| names(&d.message)).collect() };
    let elsewhere = |m: &ploceus_eval::Model, w: &(String, String)| {
        w.1.starts_with("warning[") && !ADVICE.contains(&w.0.as_str()) && {
            let there = warned(&base, &w.0);
            // (Two parts in each other's way are another two, even where each was in a third one's.)
            let pair = |d: &ploceus_lang::Diag| -> std::collections::BTreeSet<String> { names(&d.message).into_iter().take(2).collect() };
            let met = |d: &ploceus_lang::Diag| d.code != "W0520" || base.diags.iter().any(|b| b.code == d.code && pair(b) == pair(d));
            m.diags.iter().any(|d| d.code == w.0 && w.1.contains(&d.message.chars().take(120).collect::<String>()) && (!met(d) || names(&d.message).iter().any(|n| !there.contains(n))))
        }
    };
    let new = |m: &ploceus_eval::Model| -> Vec<String> { wrong(m).into_iter().filter(|w| !known.contains(&w.0) || worse(m, &w.0) || elsewhere(m, w)).map(|w| w.1).chain(other(m)).collect() };
    let listed = |new: &[String], most: usize| {
        let mut o: String = new.iter().take(most).map(|w| format!("  {}\n", if w.contains("\n    fix") { w.clone() } else { cut(w, 260) })).collect();
        if new.len() > most {
            o += &format!("  and {} more\n", new.len() - most);
        }
        o
    };
    // One param at one end of its range: its value as written, and there.
    struct End {
        name: String,
        written: f64,
        v: f64,
        /// The only values between the two it may have (`step`, `in [a, b]`), from the one written.
        only: Vec<f64>,
    }
    let (mut all, mut open) = (Vec::new(), Vec::new());
    let (file, _) = ploceus_lang::parser::parse(src);
    for p in file.items.iter().filter_map(|i| if let Item::Param(p) = i { Some(p) } else { None }) {
        let name = &p.name.name;
        let Some((value, _)) = literal(&p.value) else { continue };
        let Ok(a) = axis(src, name) else {
            open.push(name.clone());
            continue;
        };
        let mut at = vec![a.values[0], a.values[a.values.len() - 1]];
        at.dedup();
        all.extend(at.into_iter().filter(|v| (v - value).abs() > 1e-9).map(|v| {
            let mut only: Vec<f64> = p.choices.iter().filter_map(|c| literal(c)).map(|c| c.0).filter(|c| (c - value) * (v - value) > 0.0 && (c - value).abs() <= (v - value).abs() + 1e-9).collect();
            only.sort_by(|a, b| (a - value).abs().total_cmp(&(b - value).abs()));
            End { name: name.clone(), written: value, v, only }
        }));
    }
    if all.is_empty() {
        let _ = writeln!(out, "no param has a range to try the ends of: `param width = 40 in 30..60`");
        return Ok(());
    }
    let advice = std::sync::Mutex::new(Vec::new());
    // Params that move nothing (they are only compared with, or drive nothing yet).
    let still = std::sync::Mutex::new(Vec::<String>::new());
    // (And where the corners are: a slot moved along inside a part changes neither its volume nor its box.)
    let corners = |p: &ploceus_eval::PartModel| p.body.as_ref().map(|b| b.vertices.iter().map(|v| [v.point.x, v.point.y, v.point.z].map(|c| (c * 1e3).round() as i64)).collect::<Vec<_>>());
    let shape = |m: &ploceus_eval::Model| -> String { m.parts.iter().map(|p| format!("{} {:?} {:?};", p.name, corners(p), p.features.iter().map(|f| (f.volume.map(|v| (v * 1e3).round()), f.extent.map(|(a, b)| [a.x, a.y, a.z, b.x, b.y, b.z].map(|c| (c * 1e4).round())))).collect::<Vec<_>>())).collect() };
    // What is wrong at one end, how far from the size written it still is right, and how many
    // simulated checks have no answer there. (None: there was no time for it.)
    let look = |e: &End| -> Option<(String, usize, Option<f64>)> {
        if t0.elapsed() > limit {
            return None;
        }
        let at = |v: f64| set(src, &e.name, v).map(|s| build(&s));
        let m = at(e.v).ok()?;
        let (wrongs, unsolved) = (new(&m), ploceus_eval::asked::waiting(&m).len());
        for d in m.diags.iter().filter(|d| ADVICE.contains(&d.code) && !base.diags.iter().any(|b| b.code == d.code && b.path == d.path)) {
            advice.lock().unwrap_or_else(|e| e.into_inner()).push(format!("{} = {}: {}", e.name, fmt(e.v), d.message.split(": ").next().unwrap_or(&d.message)));
        }
        if m.errors() == 0 && shape(&m) == shape(&base) {
            still.lock().unwrap_or_else(|e| e.into_inner()).push(e.name.clone());
        }
        if wrongs.is_empty() {
            return Some((String::new(), unsolved, Some(e.v)));
        }
        let mut o = format!("{} = {}:\n{}", e.name, fmt(e.v), listed(&wrongs, 3));
        // The size nearest that end that is still right, in round steps from the one written.
        let far = (e.v - e.written).abs();
        let step = nice(far / 16.0);
        let (mut good, mut worst) = (0i64, if e.only.is_empty() { (far / step).ceil() as i64 } else { e.only.len() as i64 });
        let size = |n: i64| if n > 0 && let Some(c) = e.only.get(n as usize - 1) { *c } else if e.v > e.written { e.written + n as f64 * step } else { e.written - n as f64 * step };
        while worst - good > 1 && t0.elapsed() <= limit {
            let mid = (good + worst) / 2;
            if at(size(mid)).is_ok_and(|m| new(&m).is_empty()) { good = mid } else { worst = mid }
        }
        o += &match good {
            0 => format!("  as written, {}, it is right; the nearest tried, {}, is not\n", fmt(e.written), fmt(size(worst))),
            _ => format!("  still right at {} = {}\n", e.name, fmt(size(good))),
        };
        Some((o, unsolved, (good > 0).then(|| size(good))))
    };
    // A few at once: a build waits for one thread much of its time, and holds little memory.
    let jobs = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 3);
    let (next, found) = (std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(vec![None; all.len()]));
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| {
                while let Some((k, e)) = Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).and_then(|k| Some((k, all.get(k)?))) {
                    let r = look(e);
                    if let Some((o, ..)) = r.as_ref().filter(|r| !r.0.is_empty()) {
                        ploceus_eval::progress::said(o.trim_end());
                    }
                    found.lock().unwrap_or_else(|e| e.into_inner())[k] = r;
                }
            });
        }
    });
    let found = found.into_inner().unwrap_or_else(|e| e.into_inner());
    let (mut bad, mut unsolved, mut left) = (0, 0, Vec::new());
    for (e, r) in all.iter().zip(&found) {
        match r {
            Some((o, n, _)) => {
                unsolved = unsolved.max(*n);
                bad += usize::from(!o.is_empty());
                out.push_str(o);
            }
            None => left.push(format!("{}={}", e.name, fmt(e.v))),
        }
    }
    let tried = all.len() - left.len();
    let _ = writeln!(
        out,
        "end: {tried} builds, each param at each end of its range with the others as written: {}{}{}{}",
        if tried == 0 {
            "nothing was tried, so nothing is known of them: each build takes long".to_string()
        } else if bad == 0 {
            format!("{}all build, and nothing new is wrong with them", if left.is_empty() { "" } else { "of these " })
        } else {
            // Those that hold on both sides of the size written, ready to copy.
            let mut hold: Vec<String> = Vec::new();
            for (k, e) in all.iter().enumerate() {
                let end = |k: usize| found[k].as_ref().and_then(|r| r.2);
                let wrong = |k: usize| found[k].as_ref().is_some_and(|r| !r.0.is_empty());
                let other = (0..all.len()).find(|&j| j != k && all[j].name == e.name);
                if hold.iter().any(|h| h.starts_with(&format!("`{} in ", e.name))) || !(wrong(k) || other.is_some_and(wrong)) {
                    continue;
                }
                if let (Some(a), Some(b)) = (end(k), other.map_or(Some(e.written), end)) {
                    hold.push(format!("`{} in {}..{}`", e.name, fmt(a.min(b)), fmt(a.max(b))));
                }
            }
            let ready = if hold.is_empty() { String::new() } else { format!(" (each alone holds so: {})", hold.join(", ")) };
            format!("{bad} go wrong, as told above. Where a number is written out that should follow the param, put that right; else narrow those ranges{ready}")
        },
        if open.is_empty() { String::new() } else { format!("; no range to try: {}", open.join(", ")) },
        if left.is_empty() { String::new() } else { format!("; not reached in {} s: {} (`--time 5m`)", limit.as_secs(), left.join(", ")) },
        match unsolved {
            0 => String::new(),
            1 => "; 1 simulated check is not solved at those sizes, so whether it holds there is not known".to_string(),
            n => format!("; {n} simulated checks are not solved at those sizes, so whether they hold there is not known"),
        },
    );
    let mut advice = advice.into_inner().unwrap_or_else(|e| e.into_inner());
    advice.sort();
    if !advice.is_empty() {
        let _ = writeln!(out, "advice, not a failure (these ranges can stay as they are): {}", advice.join("; "));
    }
    let still = still.into_inner().unwrap_or_else(|e| e.into_inner());
    let mut none: Vec<&String> = still.iter().filter(|n| still.iter().filter(|x| x == n).count() == all.iter().filter(|e| e.name == **n).count()).collect();
    none.sort();
    none.dedup();
    if !none.is_empty() {
        let _ = writeln!(out, "no part changes with {}: only loads or checks use {}, or nothing does", none.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", "), if none.len() == 1 { "it" } else { "them" });
    }
    // All of them at once: to know, not a fault. (A range is each param's own, not a promise for every mix.)
    let names: std::collections::BTreeSet<&str> = all.iter().map(|e| e.name.as_str()).collect();
    if names.len() > 1 && left.is_empty() && t0.elapsed() <= limit {
        for (word, less) in [("smallest", true), ("largest", false)] {
            let text = all.iter().filter(|e| (e.v < e.written) == less).try_fold(src.to_string(), |t, e| set(&t, &e.name, e.v))?;
            let wrongs = new(&build(&text));
            // (Which values those were, where there are few enough to read.)
            let used: Vec<String> = all.iter().filter(|e| (e.v < e.written) == less).map(|e| format!("{} = {}", e.name, e.v)).collect();
            if used.is_empty() {
                continue;
            }
            let word = if used.len() > 8 { word.to_string() } else { format!("{word} ({})", used.join(", ")) };
            let _ = match wrongs.first() {
                None => writeln!(out, "for your information, every param at its {word} at once: nothing new is wrong"),
                Some(w) => writeln!(out, "every param at its {word} at once goes wrong, though each alone is right: put it right if those sizes could be asked for together (often a number written out that should follow a param, or ranges too wide to go together): {}{}", cut(w, 600), if wrongs.len() > 1 { format!(", and {} more", wrongs.len() - 1) } else { String::new() }),
            };
        }
    }
    Ok(())
}

/// How the two commands are written.
fn usage(optimize: bool) -> &'static str {
    if optimize {
        "it is `ploceus optimize design.weave --vary arm_t,arm_w --minimize volume|mass [--require checks] [--require \"deflection(arm) <= 1 mm\"] [--time 5m] [--allow-warnings]`"
    } else {
        "it is `ploceus sweep design.weave` (every param at both ends of its range) or `ploceus sweep design.weave --param wall=2:4:0.5 [--require \"safety_factor(arm) >= 2\"] [--set name=value] [--time 5m]`"
    }
}

pub fn run(src: &str, args: &[String], out: &mut String) -> Result<(), String> {
    let optimize = args[0] == "optimize";
    let dir = Path::new(&args[1]).parent();
    let mut axes: Vec<Axis> = vec![];
    let mut own_checks = false;
    let mut added: Vec<String> = vec![];
    let mut objective = Objective::Volume;
    let mut budget: Option<Duration> = None;
    let mut allow_warnings = false;
    let mut i = 2;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--allow-warnings" {
            allow_warnings = true;
            i += 1;
            continue;
        }
        if !key.starts_with("--") {
            return Err(match (parameter(src, key.split('=').next().unwrap_or(key)), optimize) {
                (Err(_), _) => format!("`{key}` is no option; {}", usage(optimize)),
                (Ok(p), true) => format!("`{key}` stands alone: `--vary {}` varies it", p.name.name),
                (Ok(p), false) => format!("`{key}` stands alone: `--param {0}` tries sizes over its range, `--param {0}=20:40:5` those", p.name.name),
            });
        }
        let Some(value) = args.get(i + 1) else { return Err(format!("{key} needs a value; {}", usage(optimize))) };
        match key {
            "--param" | "--vary" if key == "--param" || optimize => {
                for s in value.split(',') {
                    let a = axis(src, s.trim())?;
                    if axes.iter().any(|x| x.name == a.name) {
                        return Err(format!("duplicate axis {}", a.name));
                    }
                    axes.push(a);
                }
            }
            "--require" if value == "checks" => own_checks = true,
            "--require" => {
                let c = value.trim().trim_start_matches("check ").to_string();
                let (_, errs) = ploceus_lang::parser::parse(&format!("check {c}\n"));
                if !errs.is_empty() {
                    return Err(format!("--require \"{c}\" does not read as a check: {}", errs[0].message));
                }
                added.push(c);
            }
            "--minimize" => {
                objective = match value.as_str() {
                    "volume" => Objective::Volume,
                    "mass" => Objective::Mass,
                    _ => return Err("--minimize takes volume or mass".into()),
                }
            }
            "--time" => {
                budget = Some(time(value)?);
            }
            "--set" => {}
            _ => return Err(format!("`ploceus {}` has no option {key}; {}", args[0], usage(optimize))),
        }
        i += 2;
    }
    if axes.is_empty() && !optimize {
        return ends(src, dir, budget, out);
    }
    if axes.is_empty() {
        return Err("say what to vary: `--vary arm_t,arm_w`".into());
    }
    let mut count = 1;
    for a in &axes {
        count *= a.values.len();
        if count > 256 {
            return Err("search grid exceeds 256 samples".into());
        }
    }
    let t0 = Instant::now();
    // The design as written: its warnings are not held against the samples.
    let base = if optimize { ploceus_eval::evaluate_in(src, dir) } else { ploceus_eval::asked::with(ploceus_eval::asked::Run::known(), || ploceus_eval::evaluate_in(src, dir)) };
    if base.errors() > 0 {
        return Err(format!("the design has {} error(s) as written: fix them before varying it (`ploceus build`)", base.errors()));
    }
    if ploceus_eval::asked::off() && ((optimize || own_checks) && !ploceus_eval::asked::waiting(&base).is_empty() || added.iter().any(|a| ploceus_eval::digest::simulated(a))) {
        return Err(ploceus_eval::asked::OFF.to_string());
    }
    let mut base_warnings: Vec<String> = base.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Warning).map(|d| d.code.to_string()).collect();
    base_warnings.sort();
    base_warnings.dedup();
    if own_checks && !base.checks.iter().any(|c| c.look.is_none()) && added.is_empty() {
        return Err("--require checks needs a measurable check in the design, or give one: --require \"deflection(part) <= 1 mm\"".into());
    }
    let append: Vec<String> = added.iter().filter(|a| !base.checks.iter().any(|c| norm(&c.text) == norm(a))).cloned().collect();
    // A sweep solves what is required of it and nothing else.
    let solve = (!optimize).then(|| if own_checks { ploceus_eval::asked::Run::named(&[]) } else if added.is_empty() { ploceus_eval::asked::Run::known() } else { ploceus_eval::asked::Run::named(&added) });
    let tells = !optimize && !own_checks && added.is_empty();
    let waits = ploceus_eval::asked::waiting(&base).first().filter(|_| tells).map(|c| c.text.clone());
    let mut r = Run { src, dir, axes, objective, added, append, own_checks, base_warnings, allow_warnings, deadline: budget.map(|b| t0 + b), built: 0, all_built: Vec::new(), solve, tells };
    let n_axes = r.axes.len();

    // Stage 1: the grid, screened on the reduced models (or built fully for a sweep).
    let mut samples: Vec<Sample> = Vec::new();
    let mut skipped = 0usize;
    for index in 0..count {
        if r.out_of_time() {
            skipped = count - index;
            break;
        }
        let mut k = index;
        let values: Vec<f64> = r
            .axes
            .iter()
            .map(|a| {
                let v = a.values[k % a.values.len()];
                k /= a.values.len();
                v
            })
            .collect();
        let s = r.build(&values, !optimize)?;
        if optimize {
            let line = format!("screen {}", row(&r, &s));
            ploceus_eval::progress::said(&line);
            let _ = writeln!(out, "{line}");
        } else {
            ploceus_eval::progress::said(rows(&r, std::slice::from_ref(&s)).trim_end());
        }
        samples.push(s);
    }
    if !optimize {
        out.push_str(&rows(&r, &samples));
        if let Some(c) = waits {
            let _ = writeln!(out, "no simulated check was solved: `--require \"{c}\"` solves that one at every size");
        }
    }
    if skipped > 0 {
        let _ = writeln!(out, "budget: {skipped} of {count} grid samples not built (the {} s budget ran out); give more with --time", budget.unwrap_or_default().as_secs_f64());
    }
    if !optimize {
        return Ok(());
    }

    // Stage 2: confirm the lightest screened candidates with the full tiered simulations.
    // Those the screen passed are confirmed lightest first. Those it left open (no reduced
    // model fits and their FEA is not cached) each cost an FEA run, so they are searched by
    // bisection over their weight order (heavier passes more often), then the lighter ones
    // above the first that passed are tried while there is time.
    let mut order: Vec<usize> = (0..samples.len()).filter(|&k| samples[k].may_pass()).collect();
    order.sort_by(|a, b| samples[*a].objective.total_cmp(&samples[*b].objective));
    let mut best: Option<Sample> = None;
    let mut confirm_failed: Vec<String> = Vec::new();
    let mut tried: Vec<Option<bool>> = vec![None; order.len()];
    let confirm = |r: &mut Run, j: usize, tried: &mut Vec<Option<bool>>, best: &mut Option<Sample>, failed: &mut Vec<String>| -> Result<bool, String> {
        if let Some(t) = tried[j] {
            return Ok(t);
        }
        let s = r.build(&samples[order[j]].values.clone(), true)?;
        let ok = s.ok();
        tried[j] = Some(ok);
        if ok {
            if best.as_ref().is_none_or(|b| s.objective < b.objective) {
                *best = Some(s);
            }
        } else {
            failed.push(format!(
                "{} ({}; the full build fails {})",
                r.label(&s.values),
                if samples[order[j]].open() { "left open by the screen" } else { "screened as passing" },
                s.failing().join("; ")
            ));
        }
        Ok(ok)
    };
    // The lightest the screen itself passed.
    for j in 0..order.len() {
        if r.out_of_time() {
            break;
        }
        if samples[order[j]].open() {
            continue;
        }
        if confirm(&mut r, j, &mut tried, &mut best, &mut confirm_failed)? {
            break;
        }
    }
    // Open ones lighter than that: bisect for the lightest that passes, then walk down.
    let lighter = order.iter().position(|&k| best.as_ref().is_some_and(|b| samples[k].objective >= b.objective)).unwrap_or(order.len());
    let open_js: Vec<usize> = (0..lighter).filter(|&j| samples[order[j]].open()).collect();
    if !open_js.is_empty() {
        let (mut lo, mut hi) = (0usize, open_js.len());
        // Invariant: every open candidate at or past `hi` is heavier than one known to pass.
        while lo < hi && !r.out_of_time() {
            let mid = (lo + hi) / 2;
            if confirm(&mut r, open_js[mid], &mut tried, &mut best, &mut confirm_failed)? {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        // Feasibility is not always ordered by weight (a thinner web on a deeper arm): try the
        // untried lighter ones, lightest first, while there is time.
        for &j in &open_js {
            if r.out_of_time() {
                break;
            }
            if best.as_ref().is_some_and(|b| samples[order[j]].objective >= b.objective) {
                break;
            }
            confirm(&mut r, j, &mut tried, &mut best, &mut confirm_failed)?;
        }
    }
    let unconfirmed = (0..order.len()).filter(|&j| tried[j].is_none() && best.as_ref().is_none_or(|b| samples[order[j]].objective < b.objective)).count();
    for c in &confirm_failed {
        let _ = writeln!(out, "confirm: {c}");
    }
    let Some(mut best) = best else {
        let (why, more) = if r.out_of_time() { (" within the time given", ", or give more --time") } else { ("", "") };
        return Err(format!("no candidate in this grid passes{why}: widen the ranges or ease a constraint{more}"));
    };

    // Stage 3: refine each parameter by bisection towards its lighter neighbour that failed.
    let mut refined = 0usize;
    for ax in 0..n_axes {
        if r.axes[ax].fixed {
            continue;
        }
        let vals = r.axes[ax].values.clone();
        let here = best.values[ax];
        let pos = vals.iter().position(|v| (*v - here).abs() < 1e-9);
        // Neighbours on the grid, and whichever is lighter (built or screened) but fails.
        let mut neighbours = Vec::new();
        if let Some(p) = pos {
            if p > 0 {
                neighbours.push(vals[p - 1]);
            }
            if p + 1 < vals.len() {
                neighbours.push(vals[p + 1]);
            }
        }
        for nb in neighbours {
            let mut probe = best.values.clone();
            probe[ax] = nb;
            let Some(s) = samples.iter().find(|s| s.values == probe).cloned() else { continue };
            if s.ok() || !(s.objective < best.objective) {
                continue;
            }
            let (mut good, mut bad) = (here, nb);
            for _ in 0..6 {
                if r.out_of_time() || (good - bad).abs() < 1e-3 * (r.axes[ax].range.1 - r.axes[ax].range.0).abs().max(1e-9) {
                    break;
                }
                let mid = (good + bad) * 0.5;
                let mut v = best.values.clone();
                v[ax] = mid;
                let screened = r.build(&v, false)?;
                let s = if screened.may_pass() { r.build(&v, true)? } else { screened };
                refined += 1;
                if s.ok() && s.objective < best.objective {
                    good = mid;
                    best = s;
                } else {
                    bad = mid;
                }
            }
        }
    }

    // The chosen design, and what holds it there.
    let _ = writeln!(
        out,
        "\nbest: {} → {} {:.2} {} ({} builds in {:.1} s; {} refining steps; screened on the reduced models, confirmed with the full tiered simulations)",
        r.label(&best.values),
        r.objective.word(),
        best.objective,
        r.objective.unit(),
        r.built + 1,
        t0.elapsed().as_secs_f64(),
        refined
    );
    // Active: failing at a lighter neighbour one step away along some axis (the constraints
    // that stop it getting lighter), or within 10% of the limit.
    let mut blocking: Vec<(String, String)> = Vec::new();
    // (check, where, why): lighter neighbours the simulations could not answer.
    let mut unknown: Vec<(String, String, String)> = Vec::new();
    for ax in 0..n_axes {
        let step = r.axes[ax].values.windows(2).map(|w| (w[1] - w[0]).abs()).fold(f64::INFINITY, f64::min);
        let step = if step.is_finite() { step / 4.0 } else { (r.axes[ax].range.1 - r.axes[ax].range.0) / 16.0 };
        for dir in [-1.0, 1.0] {
            if r.out_of_time() {
                break;
            }
            let mut v = best.values.clone();
            v[ax] = if r.axes[ax].fixed {
                // The next value listed that way.
                let vals = &r.axes[ax].values;
                let i = vals.iter().position(|x| (x - v[ax]).abs() < 1e-9).unwrap_or(0) as isize + dir as isize;
                usize::try_from(i).ok().and_then(|i| vals.get(i).copied()).unwrap_or(v[ax])
            } else {
                (v[ax] + dir * step).clamp(r.axes[ax].range.0, r.axes[ax].range.1)
            };
            if (v[ax] - best.values[ax]).abs() < 1e-12 {
                continue;
            }
            let s = r.build(&v, true)?;
            if s.objective < best.objective && !s.ok() {
                let at = format!("{}={}", r.axes[ax].name, fmt(v[ax]));
                let unanswered = s.unanswered();
                for (t, why) in &unanswered {
                    unknown.push((t.clone(), at.clone(), why.clone()));
                }
                for f in s.failing() {
                    if !unanswered.iter().any(|(t, _)| f.starts_with(t.as_str()) && f[t.len()..].starts_with(" (not answered")) {
                        blocking.push((f, at.clone()));
                    }
                }
            }
        }
    }
    if best.cons.is_empty() {
        let _ = writeln!(out, "constraints: none measured (only build errors and new warnings limit it): add some with --require checks or --require \"…\"");
    } else {
        let _ = writeln!(out, "constraints:");
    }
    for c in &best.cons {
        let near = c.margin.is_some_and(|m| m <= 0.10);
        let stops: Vec<&String> = blocking.iter().filter(|(f, _)| *f == c.text).map(|(_, at)| at).collect();
        let active = near || !stops.is_empty();
        let _ = writeln!(
            out,
            "  {} {}: {}{}{}{}",
            if active { "ACTIVE" } else { "slack " },
            c.text,
            c.value.clone().unwrap_or_else(|| "passes".into()),
            c.margin.map(|m| format!(", {:.0}% from the limit", m * 100.0)).unwrap_or_default(),
            c.tier.as_ref().map(|t| format!(" [{t}]")).unwrap_or_default(),
            if stops.is_empty() { String::new() } else { format!("; fails at {}", stops.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")) }
        );
    }
    if !unknown.is_empty() {
        let mut seen: Vec<String> = Vec::new();
        for (t, at, why) in &unknown {
            if seen.contains(t) {
                continue;
            }
            seen.push(t.clone());
            let _ = writeln!(out, "  unanswered lighter: {t} at {at}: {why}; so it may go lighter there");
        }
    }
    // A lighter design that fails a constraint the chosen one meets with half again to spare:
    // a jump that size from a small change is the simulation, not the design (stress at a sharp
    // inside corner grows as the mesh refines, so a coarser mesh passes where a finer fails).
    let mut jumps: Vec<String> = Vec::new();
    for c in &best.cons {
        let Some(m) = c.margin.filter(|m| *m >= 0.5) else { continue };
        let worst = r.all_built.iter().filter(|s| s.objective < best.objective).filter_map(|s| {
            let k = s.cons.iter().find(|k| k.text == c.text && k.pass == Some(false))?;
            Some((s, k, k.margin?))
        }).min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((s, k, km)) = worst {
            jumps.push(format!(
                "  mesh-sensitive: {} is {} ({:.0}% spare) here but {} ({:.0}% over) at the lighter {}: a jump that size from a small change is the simulation, not the design. A sharp inside corner concentrates stress that grows as the mesh refines: round it (`fillet`) before trusting this optimum",
                c.text,
                c.value.clone().unwrap_or_default(),
                m * 100.0,
                k.value.clone().unwrap_or_default(),
                -km * 100.0,
                r.label(&s.values)
            ));
        }
    }
    for j in &jumps {
        let _ = writeln!(out, "{j}");
    }
    let others: Vec<String> = blocking.iter().filter(|(f, _)| !best.cons.iter().any(|c| c.text == *f)).map(|(f, at)| format!("{f} at {at}")).collect();
    if !others.is_empty() {
        let _ = writeln!(out, "  also stopping it: {}", others.join("; "));
    }
    let at_edge: Vec<String> = r.axes.iter().zip(&best.values).filter(|(a, v)| (**v - a.range.0).abs() < 1e-9 || (**v - a.range.1).abs() < 1e-9).map(|(a, v)| format!("{}={} is at the end of its range", a.name, fmt(*v))).collect();
    if !at_edge.is_empty() {
        let _ = writeln!(out, "  bounds: {} (widen it to look further)", at_edge.join(", "));
    }
    if unconfirmed > 0 {
        let _ = writeln!(out, "  not confirmed: {unconfirmed} lighter grid candidate{} the screen could not rule out (FEA for each) were not built in the time budget; give more with --time", if unconfirmed == 1 { "" } else { "s" });
    }
    let _ = writeln!(out, "set it: {}", r.axes.iter().zip(&best.values).map(|(a, v)| format!("`param {} = {}`", a.name, fmt(*v))).collect::<Vec<_>>().join(", "));
    if !best.full {
        let _ = writeln!(out, "note: the chosen design was only screened on the reduced models");
    }
    Ok(())
}
