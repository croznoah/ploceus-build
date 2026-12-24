//! Read-only parameter exploration: `ploceus sweep` and `ploceus optimize`. Only parsed parameter
//! value spans are substituted; the design file is never written.
//!
//! Constraints are `check`s: the design's own (`--require checks`) and any given on the command
//! line (`--require "deflection(hook) <= 1 mm"`), which are added to the design as `check`
//! lines, so every measure works, the simulations included (structural, heat, airflow, …).
//!
//! `optimize` screens a grid of samples on the reduced simulation models only (milliseconds a
//! sample; FEA answers only from its cache), then builds the lightest candidates with the full
//! tiered rule (FEA when a reduced answer is within 30% of its limit, within the build's budget,
//! cached by the geometry and loads it reads) until one passes. Around that one it bisects each
//! parameter towards its lighter neighbour that failed, the same two stages each step. All of it
//! runs within a time budget (`--time 30s`), and says what it did not get to. It reports the
//! chosen values, every constraint with its value and the tier that answered, and which
//! constraints are active: they stop the design getting lighter.

use ploceus_lang::ast::{ExprKind, Item, Param};
use std::time::{Duration, Instant};
use std::{fmt::Write, path::Path};

pub fn valid(m: &ploceus_eval::Model) -> bool {
    m.diags.is_empty()
        && m.parts.iter().any(|p| !p.reference && p.body.is_some())
        && m.checks.iter().all(|c| c.look.is_some() || c.pass == Some(true))
}

fn parameter(src: &str, name: &str) -> Result<Param, String> {
    let (file, errors) = ploceus_lang::parser::parse(src);
    if !errors.is_empty() {
        return Err("fix syntax before varying parameters".into());
    }
    file.items
        .into_iter()
        .find_map(|i| match i {
            Item::Param(p) if p.name.name == name => Some(p),
            _ => None,
        })
        .ok_or_else(|| format!("no top-level param {name}"))
}

fn number(s: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("expected finite number, got {s}"))
}
fn set(src: &str, name: &str, v: f64) -> Result<String, String> {
    let p = parameter(src, name)?;
    let ExprKind::Num { unit, .. } = p.value.kind else {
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
        let (name, val) = args
            .get(i + 1)
            .and_then(|s| s.split_once('='))
            .ok_or_else(|| format!("{a} needs name=value"))?;
        text = set(&text, name, number(val)?)?;
    }
    Ok(text)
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
    if let (false, ExprKind::Num { unit, .. }) = (p.choices.is_empty(), &p.value.kind) {
        let mut values: Vec<f64> = p.choices.iter().filter_map(|c| if let ExprKind::Num { value, unit: u } = &c.kind { (u == unit).then_some(*value) } else { None }).collect();
        if values.len() == p.choices.len() {
            values.sort_by(f64::total_cmp);
            // (Only the values listed: no size between two of them is tried.)
            return Ok(Axis { name: s.into(), range: (values[0], values[values.len() - 1]), fixed: true, values });
        }
    }
    if let (Some((a, b)), ExprKind::Num { value, unit }) = (p.range, p.value.kind)
        && let (ExprKind::Num { value: lo, unit: u }, ExprKind::Num { value: hi, unit: w }) = (a.kind, b.kind)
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
    deadline: Instant,
    built: usize,
    /// Every sample built (screened or full).
    all_built: Vec<Sample>,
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
        // Samples are compared: each answered by the same tier or not at all.
        ploceus_eval::sim::set_first_mesh_answers(false);
        let m = ploceus_eval::evaluate_in(&text, self.dir);
        ploceus_eval::sim::set_first_mesh_answers(true);
        ploceus_eval::sim::set_reduced_only(false);
        self.built += 1;
        let s = self.sample(values, &m, full);
        self.all_built.push(s.clone());
        Ok(s)
    }

    fn sample(&self, values: &[f64], m: &ploceus_eval::Model, full: bool) -> Sample {
        let objective = match self.objective {
            Objective::Volume => m.parts.iter().filter(|p| !p.reference).filter_map(|p| p.mass_props()).map(|m| m.volume).sum(),
            Objective::Mass => {
                let printed: Vec<f64> = m.prints.iter().filter_map(|p| p.estimate.as_ref().map(|e| e.printed)).collect();
                if printed.is_empty() { f64::NAN } else { printed.iter().sum() }
            }
        };
        let cons = m
            .checks
            .iter()
            .filter(|c| c.look.is_none())
            .filter(|c| self.own_checks || self.added.iter().any(|a| norm(a) == norm(&c.text)))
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
        Sample { values: values.to_vec(), objective, errors: m.errors(), new_warnings, cons, full }
    }

    fn label(&self, values: &[f64]) -> String {
        self.axes.iter().zip(values).map(|(a, v)| format!("{}={}", a.name, fmt(*v))).collect::<Vec<_>>().join(" ")
    }

    fn out_of_time(&self) -> bool {
        Instant::now() >= self.deadline
    }
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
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

pub fn run(src: &str, args: &[String], out: &mut String) -> Result<(), String> {
    let optimize = args[0] == "optimize";
    let dir = Path::new(&args[1]).parent();
    let mut axes: Vec<Axis> = vec![];
    let mut own_checks = false;
    let mut added: Vec<String> = vec![];
    let mut objective = Objective::Volume;
    let mut budget = Duration::from_secs(30);
    let mut allow_warnings = false;
    let mut i = 2;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--allow-warnings" {
            allow_warnings = true;
            i += 1;
            continue;
        }
        let Some(value) = args.get(i + 1) else { return Err(format!("{key} needs a value")) };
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
                let v = value.trim().trim_end_matches('s').trim();
                let secs = number(v)?;
                if !(0.5..=600.0).contains(&secs) {
                    return Err("--time is 0.5 to 600 seconds (--time 30s)".into());
                }
                budget = Duration::from_secs_f64(secs);
            }
            "--set" => {}
            _ => {
                return Err("use --param name=start:end:step, or optimize --vary name,... --minimize volume|mass [--require checks] [--require \"deflection(part) <= 1 mm\"] [--time 30s] [--allow-warnings]".into());
            }
        }
        i += 2;
    }
    if axes.is_empty() {
        return Err("specify at least one parameter".into());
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
    let base = ploceus_eval::evaluate_in(src, dir);
    if base.errors() > 0 {
        return Err(format!("the design has {} error(s) as written: fix them before varying it (`ploceus build`)", base.errors()));
    }
    let mut base_warnings: Vec<String> = base.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Warning).map(|d| d.code.to_string()).collect();
    base_warnings.sort();
    base_warnings.dedup();
    if own_checks && !base.checks.iter().any(|c| c.look.is_none()) && added.is_empty() {
        return Err("--require checks needs a measurable check in the design, or give one: --require \"deflection(part) <= 1 mm\"".into());
    }
    let append: Vec<String> = added.iter().filter(|a| !base.checks.iter().any(|c| norm(&c.text) == norm(a))).cloned().collect();
    let mut r = Run { src, dir, axes, objective, added, append, own_checks, base_warnings, allow_warnings, deadline: t0 + budget, built: 0, all_built: Vec::new() };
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
        let line = format!("{}{}", if optimize { "screen " } else { "" }, row(&r, &s));
        ploceus_eval::progress::said(&line);
        let _ = writeln!(out, "{line}");
        samples.push(s);
    }
    if skipped > 0 {
        let _ = writeln!(out, "budget: {skipped} of {count} grid samples not built (the {} s budget ran out); give more with --time", budget.as_secs_f64());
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
        let why = if r.out_of_time() { " within the time budget" } else { "" };
        return Err(format!("no candidate in this grid passes{why}: widen the ranges, ease a constraint, or give more --time"));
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
            let _ = writeln!(out, "  unanswered lighter: {t} at {at}: {why}; so it may go lighter there: add `fine: true` to that check to let FEA answer past the build's budget");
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
                "  mesh-sensitive: {} is {} ({:.0}% spare) here but {} ({:.0}% over) at the lighter {}: a jump that size from a small change is the simulation, not the design. A sharp inside corner concentrates stress that grows as the mesh refines: round it (`fillet`), or add `fine: true` to the check, before trusting this optimum",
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
