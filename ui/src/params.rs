//! The parameters panel docked at the model view's right.
//!
//! The design's own `param` lines, read from the `.weave` source: name, value, unit and the
//! `in lo..hi` range. Changing a value rewrites that literal in the source (the editor's
//! text, saved when it had no other edits) and the design rebuilds, so the file stays the one
//! source of truth the agent also edits. `let` lines and params from used files show as
//! calculated values. "Check ranges" builds the design at each range's ends and middle off
//! the UI thread (what `ploceus sweep` does) and marks which values build clean, which bring
//! new warnings or failing checks, and which fail. Sections fold, search flattens them, and a
//! part filter narrows the list to the values that shape one part. Drag a name to scrub a
//! value; type a number or a sum (56+4).

use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use egui::{Align2, Color32, CursorIcon, Id, Key, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use ploceus_lang::ast::{ExprKind, Item};

use crate::app::App;
use crate::icons;
use crate::theme::{Theme, alpha, mix, mono, sans};
use crate::widgets::{self, cr, galley, galley_elide, galley_lh, put, theme};
use crate::widgets::lerp_color;

// ---------------------------------------------------------------- the design's params

#[derive(Clone, Debug)]
struct Param {
    name: String,
    label: String,
    group: String,
    description: String,
    value: f64,
    min: Option<f64>,
    max: Option<f64>,
    unit: String,
    /// Steps by whole numbers (a unitless count with a whole range).
    integer: bool,
    /// A calculated value (not editable): its expression, and its value as built.
    expr: Option<String>,
    shown: Option<String>,
    /// Where the value's literal is in the source (byte range).
    span: (usize, usize),
}

impl Param {
    fn editable(&self) -> bool {
        self.expr.is_none()
    }
}

/// The identifiers in a piece of source (to see which values a part or expression reads).
fn idents(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut cur = String::new();
    let mut in_str = false;
    for c in text.chars().chain(std::iter::once(' ')) {
        if c == '"' {
            in_str = !in_str;
        }
        if !in_str && (c.is_alphanumeric() || c == '_') {
            cur.push(c);
        } else if !cur.is_empty() {
            if !cur.chars().next().unwrap().is_ascii_digit() {
                out.insert(std::mem::take(&mut cur));
            }
            cur.clear();
        }
    }
    out
}

/// A plain number (maybe negative) with an optional unit.
fn literal(e: &ploceus_lang::ast::Expr) -> Option<(f64, Option<String>)> {
    match &e.kind {
        ExprKind::Num { value, unit } => Some((*value, unit.clone())),
        ExprKind::Neg(inner) => match &inner.kind {
            ExprKind::Num { value, unit } => Some((-value, unit.clone())),
            _ => None,
        },
        _ => None,
    }
}

/// The comment at the end of a source line, after byte `at`.
fn line_comment(src: &str, at: usize) -> Option<String> {
    let rest = &src[at.min(src.len())..];
    let line = rest.split('\n').next().unwrap_or("");
    line.split_once("//").map(|(_, c)| c.trim().to_string()).filter(|c| !c.is_empty())
}

struct Parsed {
    params: Vec<Param>,
    /// Parts some parameter shapes (name, label).
    filter_parts: Vec<(&'static str, &'static str)>,
    shapes: HashMap<String, Vec<&'static str>>,
}

/// The design's `param` and `let` lines, with their values as last built.
fn parse(src: &str, built: Option<&crate::real::Build>) -> Parsed {
    let (file, _) = ploceus_lang::parser::parse(src);
    let slice = |s: ploceus_lang::Span| src.get(s.start as usize..s.end as usize).unwrap_or("").trim().to_string();
    let built_value = |n: &str| built.and_then(|b| b.params.iter().find(|p| p.name == n)).map(|p| p.value.clone());
    let mut params = vec![];
    let mut own = HashSet::new();
    // name -> the identifiers its value reads (lets and calculated params).
    let mut reads: Vec<(String, HashSet<String>)> = vec![];
    let mut parts: Vec<(String, HashSet<String>)> = vec![];
    for item in &file.items {
        match item {
            Item::Param(p) => {
                own.insert(p.name.name.clone());
                let description = [p.doc.clone(), line_comment(src, p.span.end as usize), p.source.clone().map(|s| format!("from {s}"))]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                let mut q = Param {
                    name: p.name.name.clone(),
                    label: p.name.name.clone(),
                    group: "Parameters".into(),
                    description,
                    value: 0.0,
                    min: None,
                    max: None,
                    unit: String::new(),
                    integer: false,
                    expr: None,
                    shown: built_value(&p.name.name),
                    span: (p.value.span.start as usize, p.value.span.end as usize),
                };
                match literal(&p.value) {
                    Some((v, unit)) => {
                        q.value = v;
                        q.unit = unit.clone().unwrap_or_default();
                        // A range of plain numbers in the value's unit (or none).
                        if let Some((a, b)) = &p.range
                            && let (Some((lo, ua)), Some((hi, ub))) = (literal(a), literal(b))
                            && (ua.is_none() || ua == unit)
                            && (ub.is_none() || ub == unit)
                        {
                            q.min = Some(lo.min(hi));
                            q.max = Some(lo.max(hi));
                        }
                        q.integer = unit.is_none() && v.fract() == 0.0 && q.min.is_some_and(|x| x.fract() == 0.0) && q.max.is_some_and(|x| x.fract() == 0.0);
                    }
                    None => {
                        q.expr = Some(slice(p.value.span));
                        reads.push((q.name.clone(), idents(&slice(p.value.span))));
                    }
                }
                params.push(q);
            }
            Item::Let { name, value, .. } => {
                reads.push((name.name.clone(), idents(&slice(value.span))));
                params.push(Param {
                    name: name.name.clone(),
                    label: name.name.clone(),
                    group: "Parameters".into(),
                    description: line_comment(src, value.span.end as usize).unwrap_or_default(),
                    value: 0.0,
                    min: None,
                    max: None,
                    unit: String::new(),
                    integer: false,
                    expr: Some(slice(value.span)),
                    shown: None,
                    span: (0, 0),
                });
            }
            Item::Part(p) => parts.push((p.name.name.clone(), idents(&slice(p.span)))),
            Item::Include { name: Some(n), span, .. } => parts.push((n.name.clone(), idents(&slice(*span)))),
            _ => {}
        }
    }
    // Params the design takes from the files it uses: shown as built, edited there.
    for r in built.map(|b| b.params.as_slice()).unwrap_or_default() {
        if !own.contains(&r.name) {
            params.push(Param {
                name: r.name.clone(),
                label: r.name.clone(),
                group: "From used files".into(),
                description: r.source.clone().map(|s| format!("from {s}")).unwrap_or_default(),
                value: 0.0,
                min: None,
                max: None,
                unit: String::new(),
                integer: false,
                expr: Some(r.value.clone()),
                shown: Some(r.value.clone()),
                span: (0, 0),
            });
        }
    }
    // Which parts each editable value shapes: the parts that read it, directly or
    // through the lets and calculated params that read it.
    let names: HashSet<&str> = built.map(|b| b.parts.iter().map(|p| p.name).collect()).unwrap_or_default();
    let mut shapes: HashMap<String, Vec<&'static str>> = HashMap::new();
    let mut filter_parts = vec![];
    for p in params.iter().filter(|p| p.editable()) {
        let mut hit: HashSet<String> = HashSet::from([p.name.clone()]);
        loop {
            let before = hit.len();
            for (n, r) in &reads {
                if !hit.contains(n) && r.iter().any(|i| hit.contains(i)) {
                    hit.insert(n.clone());
                }
            }
            if hit.len() == before {
                break;
            }
        }
        for (part, r) in &parts {
            if names.contains(part.as_str()) && r.iter().any(|i| hit.contains(i)) {
                let n = crate::real::intern(part);
                shapes.entry(p.name.clone()).or_default().push(n);
                if !filter_parts.iter().any(|(k, _)| *k == n) {
                    filter_parts.push((n, n));
                }
            }
        }
    }
    Parsed { params, filter_parts, shapes }
}

/// `text` with the literal at `span` replaced by `v` in `unit`.
fn with_value(text: &str, span: (usize, usize), v: f64, unit: &str) -> Option<String> {
    let old = text.get(span.0..span.1)?;
    // Keep the literal's own spacing between number and unit (`6 mm` or `6mm`).
    let num = fixed(v, 4);
    let new = if unit.is_empty() {
        num
    } else {
        let gap = old.trim_start_matches(|c: char| c == '-' || c == '.' || c.is_ascii_digit()).len() - unit.len();
        format!("{num}{}{unit}", " ".repeat(gap.min(1)))
    };
    let mut t = text.to_string();
    t.replace_range(span.0..span.1, &new);
    Some(t)
}

// ---------------------------------------------------------------- values

fn round(v: f64, _p: &Param) -> f64 {
    (v * 1e4).round() / 1e4
}

/// JS `String(+Number(v).toFixed(d))`.
fn fixed(v: f64, d: usize) -> String {
    let s = format!("{v:.d$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

fn fmt(v: f64, p: &Param) -> String {
    if p.integer && v.fract() == 0.0 {
        return format!("{}", v);
    }
    let a = v.abs();
    let d = if a >= 1000.0 {
        1
    } else if a >= 100.0 {
        2
    } else {
        4
    };
    fixed(v, d)
}

fn nice_step(x: f64) -> f64 {
    let x = if x == 0.0 { 1.0 } else { x };
    let e = 10f64.powf(x.log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|k| k * e).find(|s| *s >= x).unwrap_or(e)
}

/// A step that suits the number: 0.1 mm for 56 mm, 1 for 340, 0.01 for 0.6.
fn step_of(p: &Param) -> f64 {
    if p.integer {
        return 1.0;
    }
    if let (Some(lo), Some(hi)) = (p.min, p.max) {
        return nice_step((hi - lo) / 100.0);
    }
    let a = if p.value == 0.0 { 1.0 } else { p.value.abs() };
    if a >= 100.0 {
        1.0
    } else if a >= 10.0 {
        0.1
    } else if a >= 1.0 {
        0.05
    } else {
        0.01
    }
}

fn clamp(v: f64, p: &Param) -> f64 {
    v.max(p.min.unwrap_or(f64::NEG_INFINITY)).min(p.max.unwrap_or(f64::INFINITY))
}

/// "56", "56+4", "=2*28", "(80-4)/2", and names of other values: plain arithmetic.
fn evaluate(text: &str, lookup: &dyn Fn(&str) -> Option<f64>) -> f64 {
    let src = text.trim().trim_start_matches('=').replace(',', ".");
    let mut tokens: Vec<String> = vec![];
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let s = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    i = j;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            tokens.push(chars[s..i].iter().collect());
        } else if c.is_alphabetic() || c == '_' {
            let s = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            tokens.push(chars[s..i].iter().collect());
        } else {
            tokens.push(c.to_string());
            i += 1;
        }
    }
    if tokens.is_empty() {
        return f64::NAN;
    }
    struct P<'a> {
        t: &'a [String],
        i: usize,
        lookup: &'a dyn Fn(&str) -> Option<f64>,
    }
    impl P<'_> {
        fn peek(&self) -> Option<&str> {
            self.t.get(self.i).map(|s| s.as_str())
        }
        fn next(&mut self) -> Option<String> {
            let t = self.t.get(self.i).cloned();
            self.i += 1;
            t
        }
        fn factor(&mut self) -> f64 {
            let Some(t) = self.next() else { return f64::NAN };
            match t.as_str() {
                "-" => -self.factor(),
                "+" => self.factor(),
                "(" => {
                    let v = self.sum();
                    if self.next().as_deref() != Some(")") {
                        return f64::NAN;
                    }
                    v
                }
                s => {
                    if let Ok(v) = s.parse::<f64>() {
                        v
                    } else if s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') {
                        (self.lookup)(s).unwrap_or(f64::NAN)
                    } else {
                        f64::NAN
                    }
                }
            }
        }
        fn product(&mut self) -> f64 {
            let mut v = self.factor();
            while matches!(self.peek(), Some("*") | Some("/")) {
                if self.next().as_deref() == Some("*") {
                    v *= self.factor();
                } else {
                    v /= self.factor();
                }
            }
            v
        }
        fn sum(&mut self) -> f64 {
            let mut v = self.product();
            while matches!(self.peek(), Some("+") | Some("-")) {
                if self.next().as_deref() == Some("+") {
                    v += self.product();
                } else {
                    v -= self.product();
                }
            }
            v
        }
    }
    let mut p = P { t: &tokens, i: 0, lookup };
    let v = p.sum();
    if p.i == tokens.len() && v.is_finite() { v } else { f64::NAN }
}

fn num(text: &str) -> f64 {
    evaluate(text, &|_| None)
}

// ---------------------------------------------------------------- range check

/// How the design builds with one value.
#[derive(Clone, Debug, PartialEq)]
enum Verdict {
    /// Builds with no new warnings and no newly failing checks.
    Ok,
    /// Builds, but with a warning or failing check it does not have now.
    Warn(String),
    /// Refused or failed: an error.
    Fail(String),
}

#[derive(Clone, Debug)]
struct Sample {
    value: f64,
    verdict: Verdict,
}

/// What a build says, for comparing with the build at the current values.
fn problems(m: &ploceus_eval::Model) -> (Vec<String>, Vec<String>) {
    let errs = m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).map(|d| format!("{} {}", d.code, d.message)).collect();
    let mut warns: Vec<String> = m.diags.iter().filter(|d| d.severity != ploceus_lang::Severity::Error).map(|d| format!("{} {}", d.code, d.message)).collect();
    warns.extend(m.checks.iter().filter(|c| c.look.is_none() && c.pass == Some(false)).map(|c| format!("check fails: {}", c.text)));
    if !m.parts.iter().any(|p| !p.reference && p.body.is_some()) {
        warns.push("no printed part is built".into());
    }
    (errs, warns)
}

/// The warning's code (and the part it is about), to tell a new warning from one the
/// design already has.
fn warn_key(w: &str) -> &str {
    w.split(':').next().unwrap_or(w)
}

/// A running range check: results come back over `rx`; `cancel` stops it.
struct Sweep {
    rx: mpsc::Receiver<(String, Sample)>,
    cancel: Arc<AtomicBool>,
    total: usize,
    done: usize,
}

/// Build `src` with each value of each parameter, on a thread of its own.
fn start_sweep(ctx: &egui::Context, src: String, dir: Option<std::path::PathBuf>, jobs: Vec<(String, (usize, usize), String, Vec<f64>)>) -> Sweep {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let total = jobs.iter().map(|j| j.3.len()).sum();
    let stop = cancel.clone();
    let c = ctx.clone();
    std::thread::Builder::new()
        .name("ploceus-sweep".into())
        .spawn(move || {
            let build = |text: &str| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ploceus_eval::evaluate_in(text, dir.as_deref()))).ok();
            // What the design reports now: only problems beyond these count against a value.
            let base = build(&src).map(|m| problems(&m).1).unwrap_or_default();
            let base_keys: HashSet<&str> = base.iter().map(|w| warn_key(w)).collect();
            for (name, span, unit, values) in jobs {
                for v in values {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let verdict = match with_value(&src, span, v, &unit).and_then(|t| build(&t)) {
                        None => Verdict::Fail("the evaluator crashed".into()),
                        Some(m) => {
                            let (errs, warns) = problems(&m);
                            if let Some(e) = errs.into_iter().next() {
                                Verdict::Fail(e)
                            } else if let Some(w) = warns.into_iter().find(|w| !base_keys.contains(warn_key(w))) {
                                Verdict::Warn(w)
                            } else {
                                Verdict::Ok
                            }
                        }
                    };
                    if tx.send((name.clone(), Sample { value: v, verdict })).is_err() {
                        return;
                    }
                    c.request_repaint();
                }
            }
        })
        .expect("spawn sweep thread");
    Sweep { rx, cancel, total, done: 0 }
}

// ---------------------------------------------------------------- state

struct Scrub {
    name: String,
    start: f64,
    moved: bool,
}

/// A value change waiting for its rebuild: what changed, and the build count when it did.
struct Busy {
    names: Vec<String>,
    parts: Vec<&'static str>,
    builds_at: u32,
}

#[derive(Default)]
pub struct ParamsState {
    project: Option<u32>,
    /// The source the list was read from.
    src: String,
    /// The build it was read with (its values as built).
    built: Option<u32>,
    params: Vec<Param>,
    /// Printed parts some parameter shapes: (name, label).
    filter_parts: Vec<(&'static str, &'static str)>,
    /// Parameter -> the parts it shapes.
    shapes: HashMap<String, Vec<&'static str>>,
    /// The parts the hovered parameter shapes (`onfocus`): the model view fades
    /// the others. Set as a row is entered, cleared as the pointer leaves the list.
    pub focus: Option<Vec<&'static str>>,
    in_list: bool,
    query: String,
    open: HashSet<String>,
    derived_shown: HashSet<String>,
    /// name -> text being typed or scrubbed
    drafts: HashMap<String, String>,
    busy: Option<Busy>,
    /// The rebuild after the last change landed: show its outcome.
    result: bool,
    undo: Vec<(String, f64, f64)>,
    /// name -> value when the panel first saw it, for edited dots and resets
    edited: HashMap<String, f64>,
    /// The range check running, and what it found per parameter (for the source it ran on).
    sweep: Option<Sweep>,
    samples: HashMap<String, Vec<Sample>>,
    swept_src: Option<String>,
    /// The selected part, or None for the whole assembly.
    pub scope: Option<&'static str>,
    scrub: Option<Scrub>,
    /// The fly-in/out progress last drawn (0 hidden, 1 open).
    vis: f32,
    /// The eased workspace right edge from `workspace()`, and its pass.
    ws: Option<(f32, u64)>,
    /// The last "fails at…" text per parameter, kept while it slides out.
    why_cache: HashMap<String, String>,
    /// Scripted changes and range check (`PLOCEUS_ACT`), applied once the list is read.
    acted: Vec<(String, f64)>,
    acted_check: bool,
}

impl ParamsState {
    /// As if the pointer entered this parameter's row (`PLOCEUS_ACT=focus:<NAME>`).
    /// `PLOCEUS_ACT=param:<name>=<value>` sets a value as typing it would; `ranges` checks them.
    pub fn act(&mut self, arg: &str) {
        match arg.split_once('=') {
            Some((n, v)) => self.acted.push((n.to_string(), num(v))),
            None => self.acted_check = true,
        }
    }

    pub fn hover_param(&mut self, name: &str) {
        self.focus = self.shapes.get(name).filter(|v| !v.is_empty()).cloned();
    }

    /// Read the design's params again: another design, its text changed, or a new build.
    fn load(&mut self, id: u32, src: &str, built: Option<(u32, &crate::real::Build)>) {
        if self.project != Some(id) {
            if let Some(s) = self.sweep.take() {
                s.cancel.store(true, Ordering::Relaxed);
            }
            *self = ParamsState { vis: self.vis, ws: self.ws, acted: std::mem::take(&mut self.acted), acted_check: self.acted_check, ..Default::default() };
            self.project = Some(id);
        }
        let first = self.params.is_empty();
        let p = parse(src, built.map(|b| b.1));
        self.params = p.params;
        self.filter_parts = p.filter_parts;
        self.shapes = p.shapes;
        self.src = src.to_string();
        self.built = built.map(|b| b.0);
        if self.scope.is_some_and(|s| !self.filter_parts.iter().any(|(k, _)| *k == s)) {
            self.scope = None;
        }
        if first && let Some(g) = self.params.first() {
            self.open.insert(g.group.clone());
        }
        for p in self.params.iter().filter(|p| p.editable()) {
            self.edited.entry(p.name.clone()).or_insert(p.value);
        }
        // A range check of other text no longer holds.
        if self.swept_src.as_deref().is_some_and(|s| s != src) {
            if let Some(s) = self.sweep.take() {
                s.cancel.store(true, Ordering::Relaxed);
            }
            self.samples.clear();
            self.swept_src = None;
        }
    }

    /// Drawn: open, or still flying out after `params_open` turned false.
    #[allow(dead_code)]
    pub fn shown(&self) -> bool {
        self.vis > 0.0
    }

    fn by_name(&self, n: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.name == n)
    }

    fn current(&self, p: &Param) -> f64 {
        match self.drafts.get(&p.name).map(|d| d.trim().parse::<f64>()) {
            Some(Ok(v)) => v,
            _ => p.value,
        }
    }

    fn checked(&self, p: &Param) -> Option<&Vec<Sample>> {
        self.samples.get(&p.name)
    }

    /// The range check found a value of this parameter that does not build clean.
    fn has_bad(&self, p: &Param) -> bool {
        self.checked(p).is_some_and(|s| s.iter().any(|x| x.verdict != Verdict::Ok))
    }

    fn in_scope(&self, p: &Param) -> bool {
        match self.scope {
            None => true,
            Some(part) => self.shapes.get(&p.name).is_some_and(|v| v.contains(&part)),
        }
    }

    fn is_edited(&self, p: &Param) -> bool {
        self.edited.get(&p.name).is_some_and(|w| round(*w, p) != round(p.value, p))
    }

    /// Start the range check: each ranged value at its ends and middle.
    fn check_ranges(&mut self, ctx: &egui::Context, dir: Option<std::path::PathBuf>) {
        if let Some(s) = self.sweep.take() {
            s.cancel.store(true, Ordering::Relaxed);
        }
        let jobs: Vec<(String, (usize, usize), String, Vec<f64>)> = self
            .params
            .iter()
            .filter(|p| p.editable())
            .filter_map(|p| {
                let (lo, hi) = (p.min?, p.max?);
                let mid = if p.integer { ((lo + hi) / 2.0).round() } else { round((lo + hi) / 2.0, p) };
                let mut vals = vec![lo, mid, hi];
                vals.dedup();
                Some((p.name.clone(), p.span, p.unit.clone(), vals))
            })
            .collect();
        self.samples.clear();
        if jobs.is_empty() {
            return;
        }
        self.swept_src = Some(self.src.clone());
        self.sweep = Some(start_sweep(ctx, self.src.clone(), dir, jobs));
    }

    /// Write new values into the source and rebuild.
    fn commit(&mut self, app: &mut App, list: Vec<(String, f64)>, record: bool, locked: bool, now: f64) {
        let list: Vec<(String, f64)> = list
            .into_iter()
            .filter(|(n, v)| self.by_name(n).is_some_and(|p| p.editable() && v.is_finite() && round(*v, p) != round(p.value, p)))
            .collect();
        let Some(id) = self.project else { return };
        let Some(doc) = app.docs.get_mut(&id) else { return };
        if list.is_empty() || locked || doc.conflict {
            return;
        }
        let was_dirty = doc.dirty();
        let mut text = doc.text.clone();
        // Later spans first, so earlier ones stay where they are.
        let mut edits: Vec<(&Param, f64)> = list.iter().filter_map(|(n, v)| Some((self.by_name(n)?, *v))).collect();
        edits.sort_by_key(|(p, _)| std::cmp::Reverse(p.span.0));
        for (p, v) in &edits {
            match with_value(&text, p.span, round(*v, p), &p.unit) {
                Some(t) => text = t,
                None => return,
            }
        }
        let mut targets: Vec<&'static str> = vec![];
        for (n, v) in &list {
            let Some(old) = self.by_name(n).map(|p| p.value) else { continue };
            if record {
                if self.undo.len() >= 50 {
                    self.undo.remove(0);
                }
                self.undo.push((n.clone(), old, *v));
            }
            for t in self.shapes.get(n).cloned().unwrap_or_default() {
                if !targets.contains(&t) {
                    targets.push(t);
                }
            }
        }
        for (n, _) in &list {
            self.drafts.remove(n);
        }
        doc.text = text;
        doc.edited(now - 1.0);
        // The file is the source of truth: save it, unless the editor holds other unsaved edits.
        let saved = if was_dirty { Ok(()) } else { doc.save().map_err(|e| format!("Couldn't save {}: {e}", doc.file_name())) };
        let builds_at = doc.builds_done;
        if let Err(e) = saved {
            app.notify(e);
        }
        self.busy = Some(Busy { names: list.iter().map(|(n, _)| n.clone()).collect(), parts: targets, builds_at });
        self.result = false;
    }

    /// Collect the range check's results, and see whether the rebuild landed.
    fn poll(&mut self, doc: Option<&crate::real::Doc>) {
        if let Some(s) = &mut self.sweep {
            loop {
                match s.rx.try_recv() {
                    Ok((name, sample)) => {
                        s.done += 1;
                        self.samples.entry(name).or_default().push(sample);
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.sweep = None;
                        break;
                    }
                }
            }
        }
        if let (Some(b), Some(d)) = (&self.busy, doc)
            && d.builds_done > b.builds_at
            && d.building().is_none()
        {
            self.busy = None;
            self.result = true;
        }
    }

    fn undo_last(&mut self, app: &mut App, locked: bool, now: f64) {
        if let Some((n, from, _)) = self.undo.pop() {
            self.commit(app, vec![(n, from)], false, locked, now);
        }
    }

    fn part_names(&self, list: &[&'static str]) -> String {
        list.iter().map(|n| self.filter_parts.iter().find(|(k, _)| k == n).map(|(_, l)| *l).unwrap_or(n)).collect::<Vec<_>>().join(", ")
    }
}

// ---------------------------------------------------------------- motion
//
// Tweens that follow the old app's timing exactly: CSS transitions (a timing
// function from the current value to the new one) and Svelte transitions
// (`p = from + (to - from) * easing(elapsed / duration)`, both directions).
// A tween not drawn on the previous pass snaps, as a freshly mounted element
// does not transition. Repaints are requested only while one is running.
//
// Testing aids: `PLOCEUS_ANIM_SLOW=10` stretches every duration; with
// `PLOCEUS_ANIM_FREEZE=0.5` every tween started after pass `PLOCEUS_ANIM_FREEZE_AFTER`
// (default 0) holds at that fraction of its run, for mid-animation screenshots.

/// Timing functions used by the old CSS and Svelte.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Ease {
    Linear,
    /// CSS `ease`: cubic-bezier(0.25, 0.1, 0.25, 1), the default of a `transition`.
    Css,
    /// `--ease`: cubic-bezier(0.22, 1, 0.36, 1).
    Var,
    /// svelte/easing `cubicOut`: (t - 1)³ + 1.
    CubicOut,
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at progress `x` (Newton, then bisection).
pub(crate) fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (x1, y1, x2, y2) = (x1 as f64, y1 as f64, x2 as f64, y2 as f64);
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sx = |t: f64| ((ax * t + bx) * t + cx) * t;
    let dx = |t: f64| (3.0 * ax * t + 2.0 * bx) * t + cx;
    let xf = x as f64;
    let mut t = xf;
    let mut solved = false;
    for _ in 0..8 {
        let e = sx(t) - xf;
        if e.abs() < 1e-7 {
            solved = true;
            break;
        }
        let d = dx(t);
        if d.abs() < 1e-6 {
            break;
        }
        t -= e / d;
    }
    if !solved || !(0.0..=1.0).contains(&t) {
        let (mut lo, mut hi) = (0.0, 1.0);
        t = xf;
        for _ in 0..40 {
            let v = sx(t);
            if (v - xf).abs() < 1e-7 {
                break;
            }
            if v < xf {
                lo = t;
            } else {
                hi = t;
            }
            t = (lo + hi) / 2.0;
        }
    }
    (((ay * t + by) * t + cy) * t) as f32
}

pub(crate) fn ease_at(e: Ease, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match e {
        Ease::Linear => t,
        Ease::Css => bezier(0.25, 0.1, 0.25, 1.0, t),
        Ease::Var => bezier(0.22, 1.0, 0.36, 1.0, t),
        Ease::CubicOut => {
            let f = t - 1.0;
            f * f * f + 1.0
        }
    }
}

fn env_f32(key: &str) -> Option<f32> {
    std::env::var(key).ok().and_then(|v| v.parse().ok())
}

pub(crate) fn slow() -> f32 {
    static S: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *S.get_or_init(|| env_f32("PLOCEUS_ANIM_SLOW").unwrap_or(1.0).max(0.01))
}

fn freeze() -> Option<(f32, u64)> {
    static F: std::sync::OnceLock<Option<(f32, u64)>> = std::sync::OnceLock::new();
    *F.get_or_init(|| env_f32("PLOCEUS_ANIM_FREEZE").map(|f| (f.clamp(0.0, 1.0), env_f32("PLOCEUS_ANIM_FREEZE_AFTER").unwrap_or(0.0) as u64)))
}

#[derive(Clone, Copy, Debug)]
struct Tw {
    from: f32,
    to: f32,
    start: f64,
    dur: f32,
    ease: Ease,
    started_pass: u64,
    seen_pass: u64,
}

impl Tw {
    fn progress(&self, now: f64) -> f32 {
        if self.from == self.to {
            return 1.0;
        }
        if let Some((f, after)) = freeze() {
            if self.started_pass >= after {
                return f;
            }
        }
        if self.dur <= 0.0 { 1.0 } else { ((now - self.start) as f32 / self.dur).clamp(0.0, 1.0) }
    }
    fn value(&self, now: f64) -> f32 {
        self.from + (self.to - self.from) * ease_at(self.ease, self.progress(now))
    }
}

/// Tween towards `target`. `mount`: the value a newly drawn element starts from
/// (None: start at the target, no transition, as CSS does on mount).
pub(crate) fn tween_mount(ctx: &egui::Context, id: Id, target: f32, secs: f32, ease: Ease, mount: Option<f32>) -> f32 {
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let fresh = |from: f32| Tw { from, to: target, start: now, dur: secs * slow(), ease, started_pass: pass, seen_pass: pass };
    let mut tw = match ctx.data(|d| d.get_temp::<Tw>(id)) {
        Some(tw) if tw.seen_pass + 1 >= pass => tw,
        _ => fresh(mount.unwrap_or(target)),
    };
    if tw.to != target {
        tw = fresh(tw.value(now));
    }
    tw.seen_pass = pass;
    ctx.data_mut(|d| d.insert_temp(id, tw));
    if tw.progress(now) < 1.0 {
        ctx.request_repaint();
    }
    tw.value(now)
}

pub(crate) fn tween(ctx: &egui::Context, id: Id, target: f32, secs: f32, ease: Ease) -> f32 {
    tween_mount(ctx, id, target, secs, ease, None)
}

/// 0→1 as `on` turns true, 1→0 as it turns false.
pub(crate) fn tween_on(ui: &Ui, id: Id, on: bool, secs: f32, ease: Ease) -> f32 {
    tween(ui.ctx(), id, if on { 1.0 } else { 0.0 }, secs, ease)
}

/// Jump to `v` with no transition (e.g. `.row:active .fill { transition: none }`).
pub(crate) fn snap(ctx: &egui::Context, id: Id, v: f32) {
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(id, Tw { from: v, to: v, start: now, dur: 0.0, ease: Ease::Linear, started_pass: pass, seen_pass: pass }));
}

// ---------------------------------------------------------------- drawing helpers

fn sid(salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::NULL.with(salt)
}

struct Ctx {
    t: Theme,
    /// `--control-bg`: bg-2, or accent-bg in dark mode (the raised panel and bg-2 are nearly identical there).
    control_bg: Color32,
    focus_border: Color32,
}

/// `.icon` (26px, radius 8) header button.
fn icon_btn(ui: &mut Ui, c: &Ctx, center: Pos2, icon: &'static str, size: f32, enabled: bool, id: Id) -> egui::Response {
    let r = Rect::from_center_size(center, vec2(26.0, 26.0));
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    // `button { transition: background-color 150ms, color 150ms, opacity 150ms }`; `:disabled { opacity: .35 }`
    let h = tween_on(ui, id.with("h"), enabled && resp.hovered(), 0.15, Ease::Css);
    let en = tween_on(ui, id.with("en"), enabled, 0.15, Ease::Css);
    let p = ui.painter();
    if h > 0.0 {
        p.rect_filled(r, cr(8.0), alpha(c.control_bg, h * (0.35 + 0.65 * en)));
    }
    let fg = lerp_color(c.t.muted, c.t.text, h);
    icons::paint(p, icon, center, size, alpha(fg, 0.35 + 0.65 * en));
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// Paint the stage's viewer background (`--viewer-bg` on `.model`) over `area`.
fn viewer_bg(p: &egui::Painter, t: &Theme, area: Rect) {
    p.rect_filled(area, 0.0, t.viewer);
}

/// Svelte's `slide` also fades: `opacity: min(t * 20, 1)`.
fn slide_opacity(t: f32) -> f32 {
    (t * 20.0).min(1.0)
}

fn faded(list: Vec<egui::Shadow>, a: f32) -> Vec<egui::Shadow> {
    list.into_iter()
        .map(|mut s| {
            s.color = alpha(s.color, a);
            s
        })
        .collect()
}

// ---------------------------------------------------------------- the panel

/// The model workspace beside the panel and the panel's rect. The workspace
/// eases its right edge over 240ms (`.workspace { transition: right 240ms var(--ease) }`);
/// the panel rect is given while the panel is open or still flying out.
#[allow(dead_code)] // for model_view: see the doc comment
#[allow(dead_code)] // for model_view: see the doc comment
pub fn workspace(app: &mut App, ui: &Ui, rect: Rect) -> (Rect, Option<Rect>) {
    let open = app.editor.model.params_open;
    let pw = (rect.width() * 0.48).min(330.0);
    let k = tween_on(ui, sid("params-ws"), open, 0.24, Ease::Var);
    let mut ws = rect;
    ws.max.x -= (pw + 14.0) * k;
    let st = &mut app.editor.model.params;
    st.ws = Some((ws.right(), ui.ctx().cumulative_pass_nr()));
    let panel = Rect::from_min_max(pos2(rect.right() - pw, rect.top()), rect.max);
    (ws, (open || st.shown()).then_some(panel))
}

/// The panel, filling `rect` (the model view gives it its right side). When
/// `params_open` is false it plays the fly-out, as long as it is still called.
pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let now = ui.input(|i| i.time);
    let ctx = ui.ctx().clone();
    let open = app.editor.model.params_open;
    let mut st = std::mem::take(&mut app.editor.model.params);
    // The design's source (an open file); designs with no file have no params.
    let doc = app.docs.get(&project.id);
    let built = crate::real::get(project.model);
    let rev = match project.model {
        crate::data::ModelKind::File { rev, .. } => rev,
        _ => 0,
    };
    let src = doc.map(|d| d.text.as_str()).unwrap_or("");
    if st.project != Some(project.id) || st.src != src || st.built != built.as_ref().map(|_| rev) {
        st.load(project.id, src, built.as_deref().map(|b| (rev, b)));
    }
    st.poll(doc);
    let dir = doc.and_then(|d| d.path.parent().map(|p| p.to_path_buf()));
    let locked = project.working || doc.is_some_and(|d| d.conflict);
    if !st.params.is_empty() {
        let acted = std::mem::take(&mut st.acted);
        if !acted.is_empty() {
            st.commit(app, acted, true, locked, now);
        }
        if st.acted_check && st.busy.is_none() && app.docs.get(&project.id).is_some_and(|d| d.text == st.src) {
            st.acted_check = false;
            st.check_ranges(&ctx, dir.clone());
        }
    }

    // `transition:fly={{ x: 14, duration: 220, easing: cubicOut }}`, in and out:
    // translateX((1 - t) * 14px) and opacity t.
    let k = tween_mount(&ctx, sid("params-fly"), if open { 1.0 } else { 0.0 }, 0.22, Ease::CubicOut, Some(0.0));
    st.vis = k;
    if k <= 0.0 && !open {
        app.editor.model.params = st;
        return;
    }

    // The model's background shows around the panel (`.model { background: var(--viewer-bg) }`),
    // right of the workspace (which `workspace()` eases).
    let pass = ctx.cumulative_pass_nr();
    let model = ui.max_rect();
    let ws_right = st.ws.filter(|w| w.1 + 1 >= pass).map(|w| w.0).unwrap_or(rect.left() - 14.0);
    let strip = Rect::from_min_max(pos2(ws_right, rect.top()), rect.max);
    if strip.width() > 0.0 {
        viewer_bg(ui.painter(), &t, strip.intersect(model));
    }

    // `.params`: top/right/bottom 14px, `--panel-width` wide.
    let panel = Rect::from_min_max(pos2(rect.left() - 14.0, rect.top() + 14.0), pos2(rect.right() - 14.0, rect.bottom() - 14.0))
        .translate(vec2(14.0 * (1.0 - k), 0.0));
    let c = Ctx { t, control_bg: if t.dark { t.accent_bg } else { t.bg2 }, focus_border: if t.dark { t.muted } else { t.line2 } };

    // `--shadow`; the part spilling over the 3D view goes on a layer above it.
    let sh = faded(t.shadow(), ui.opacity() * k);
    // CSS draws no shadow under the (translucent) box itself: paint it in strips around it.
    let clip = ui.clip_rect();
    let spill = Rect::from_min_max(model.min, pos2(panel.left(), model.bottom())).intersect(clip);
    let over = ctx.layer_painter(LayerId::new(Order::Middle, sid("params-shadow"))).with_clip_rect(spill);
    widgets::shadows(&over, panel, cr(18.0), &sh);
    for strip in [
        Rect::from_min_max(pos2(panel.right(), model.top()), model.max),
        Rect::from_min_max(pos2(panel.left(), model.top()), pos2(panel.right(), panel.top())),
        Rect::from_min_max(pos2(panel.left(), panel.bottom()), pos2(panel.right(), model.bottom())),
    ] {
        widgets::shadows(&ui.painter().with_clip_rect(strip.intersect(clip)), panel, cr(18.0), &sh);
    }

    let mut pui = ui.new_child(egui::UiBuilder::new().max_rect(panel).id_salt("params-panel"));
    pui.set_clip_rect(panel.intersect(ui.clip_rect()));
    pui.set_opacity(k);
    // Swallow clicks and drags on the panel so they don't reach the viewport
    // (nor its grab cursor) while it slides over it.
    pui.interact(panel, sid("params-bg"), Sense::click_and_drag());
    let close = body(app, &mut pui, &mut st, &c, panel, now, locked, dir);
    pui.painter().rect_stroke(panel, cr(18.0), Stroke::new(1.0, t.line), StrokeKind::Inside);

    app.editor.model.params = st;
    if close && open {
        app.editor.model.params_open = false;
    }
}

#[allow(clippy::too_many_arguments)]
fn body(app: &mut App, ui: &mut Ui, st: &mut ParamsState, c: &Ctx, panel: Rect, now: f64, locked: bool, dir: Option<std::path::PathBuf>) -> bool {
    let t = c.t;
    let p = ui.painter().clone();
    // `--raised` (the old panel also blurred what lies under it: the near-uniform viewer background).
    p.rect_filled(panel, cr(18.0), t.raised);
    let mut close = false;

    let l = panel.left() + 1.0;
    let r = panel.right() - 1.0;
    // ---- header: padding 12 10 8 14, 26px tall
    let hy = panel.top() + 1.0 + 12.0 + 13.0;
    icons::paint(&p, icons::SLIDERS_HORIZONTAL, pos2(l + 14.0 + 7.0, hy), 14.0, t.text);
    let title = put(&p, pos2(l + 14.0 + 14.0 + 7.0, hy), Align2::LEFT_CENTER, galley(ui, "Parameters", sans(13.0, 650), t.text));
    let editable_count = st.params.iter().filter(|p| p.editable()).count();
    if editable_count > 0 {
        put(&p, pos2(title.right() + 7.0, hy - 1.0), Align2::LEFT_CENTER, galley(ui, editable_count.to_string(), sans(11.0, 400), t.muted));
    }
    let xc = r - 10.0 - 13.0;
    if icon_btn(ui, c, pos2(xc, hy), icons::X, 14.0, true, sid("params-close")).clicked() {
        close = true;
    }
    let can_undo = !st.undo.is_empty() && !locked && st.busy.is_none();
    if icon_btn(ui, c, pos2(xc - 26.0 - 7.0, hy), icons::UNDO2, 14.0, can_undo, sid("params-undo")).clicked() {
        st.undo_last(app, locked, now);
    }
    let mut y = panel.top() + 1.0 + 12.0 + 26.0 + 8.0;

    // ---- locked: `transition:slide={{ duration: 180, easing: cubicOut }}`, in and out
    let lk = tween_on(ui, sid("params-locked"), locked, 0.18, Ease::CubicOut);
    if lk > 0.0 {
        let h = 27.0;
        let br = Rect::from_min_size(pos2(l + 10.0, y), vec2(r - l - 20.0, h));
        let mut bp = p.with_clip_rect(Rect::from_min_max(br.min, pos2(br.right(), br.top() + h * lk)).intersect(ui.clip_rect()));
        bp.multiply_opacity(slide_opacity(lk));
        bp.rect_filled(br, cr(10.0), c.control_bg);
        icons::paint(&bp, icons::LOCK, pos2(br.left() + 10.0 + 6.0, br.center().y), 12.0, t.muted);
        let why = if app.current().is_some_and(|p| p.working) { "Editing resumes when Ploceus finishes." } else { "The file changed on disk: save or revert in Code." };
        put(&bp, pos2(br.left() + 10.0 + 12.0 + 6.0, br.center().y), Align2::LEFT_CENTER, galley(ui, why, sans(11.5, 400), t.muted));
        y += (h + 6.0) * lk;
    }

    if !st.params.is_empty() {
        // ---- filters: search + part select (`max-width: 46%`, sized to its widest option)
        let fl = l + 12.0;
        let fr = r - 12.0;
        let sel_w = if st.filter_parts.len() > 1 {
            let widest = std::iter::once("All parts")
                .chain(st.filter_parts.iter().map(|(_, l)| *l))
                .map(|s| widgets::text_width(ui, s, sans(12.0, 400)))
                .fold(0.0, f32::max);
            (widest + 33.0).min((fr - fl) * 0.46)
        } else {
            0.0
        };
        let search = Rect::from_min_max(pos2(fl, y), pos2(if sel_w > 0.0 { fr - sel_w - 8.0 } else { fr }, y + 32.0));
        search_box(ui, st, c, search, &mut close);
        if sel_w > 0.0 {
            let sr = Rect::from_min_max(pos2(fr - sel_w, y), pos2(fr, y + 32.0));
            let resp = ui.interact(sr, sid("params-scope"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            p.rect(sr, cr(9.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
            let label = st.scope.and_then(|s| st.filter_parts.iter().find(|(k, _)| *k == s)).map(|(_, l)| *l).unwrap_or("All parts");
            put(&p, pos2(sr.left() + 11.0, sr.center().y), Align2::LEFT_CENTER, galley_elide(ui, label, sans(12.0, 400), t.text, sr.width() - 34.0));
            icons::paint(&p, icons::icon(icons::CHEVRON_DOWN).stroke(2.8), pos2(sr.right() - 10.5, sr.center().y + 0.5), 13.0, t.text);
            if resp.clicked() {
                let mut items = vec![widgets::MenuItem::plain("All parts").checked(st.scope.is_none())];
                for (k, lbl) in &st.filter_parts {
                    items.push(widgets::MenuItem::plain(*lbl).checked(st.scope == Some(*k)));
                }
                app.open_custom_menu(ui.ctx(), "params-scope", items, pos2(sr.right(), sr.bottom() + 4.0), true);
            }
            if let Some(i) = app.take_pick("params-scope") {
                st.scope = if i == 0 { None } else { st.filter_parts.get(i - 1).map(|(k, _)| *k) };
            }
        }
        y += 32.0;

        // ---- range check bar: build each ranged value at its ends and middle
        let ranged = st.params.iter().filter(|p| p.editable() && p.min.is_some() && p.max.is_some()).count();
        let sweeping = st.sweep.as_ref().map(|s| (s.done, s.total));
        let broken = st.params.iter().filter(|p| p.editable() && st.has_bad(p)).count();
        let ranges_checked = st.params.iter().filter(|p| p.editable() && st.checked(p).is_some()).count();
        // `transition:slide={{ duration: 180, easing: cubicOut }}` (margin-top 10 included).
        let rk = tween_on(ui, sid("params-ranges"), ranged > 0, 0.18, Ease::CubicOut);
        if rk > 0.0 {
            let bad = broken > 0 && sweeping.is_none();
            let h = 32.0;
            let br = Rect::from_min_max(pos2(l + 12.0, y + 10.0 * rk), pos2(r - 12.0, y + 10.0 * rk + h));
            let mut p = p.with_clip_rect(Rect::from_min_max(br.min, pos2(br.right(), br.top() + h * rk)).intersect(ui.clip_rect()));
            p.multiply_opacity(slide_opacity(rk));
            // `.ranges.bad`: background and colour over 150ms (`ease`).
            let badk = tween_on(ui, sid("params-ranges-bad"), bad, 0.15, Ease::Css);
            p.rect_filled(br, cr(10.0), lerp_color(c.control_bg, t.warn_bg, badk));
            let fg = lerp_color(t.muted, t.warn, badk);
            let cy = br.center().y;
            let ix = br.left() + 10.0 + 6.0;
            let tx = ix + 6.0 + 6.0;
            let font = sans(11.5, 400);
            // The button: start (or run again) the check.
            let label = if sweeping.is_some() { "Stop" } else if ranges_checked > 0 { "Check again" } else { "Check ranges" };
            let w = widgets::text_width(ui, label, sans(11.0, 600)) + 16.0;
            let rr = Rect::from_min_max(pos2(br.right() - 6.0 - w, cy - 11.0), pos2(br.right() - 6.0, cy + 11.0));
            let enabled = !locked || sweeping.is_some();
            let id = sid("params-rbtn");
            let resp = ui.interact(rr, id, if enabled { Sense::click() } else { Sense::hover() });
            // box-shadow on hover and `:disabled { opacity: .5 }`, both over 150ms.
            let hk = tween_on(ui, id.with("h"), enabled && resp.hovered(), 0.15, Ease::Css);
            let a = 0.5 + 0.5 * tween_on(ui, id.with("en"), enabled, 0.15, Ease::Css);
            if hk > 0.0 {
                widgets::shadows(&p, rr, cr(11.0), &faded(t.shadow_sm(), hk * a));
            }
            p.rect_filled(rr, cr(11.0), alpha(t.surface, a));
            put(&p, rr.center(), Align2::CENTER_CENTER, galley(ui, label, sans(11.0, 600), alpha(t.text, a)));
            if enabled && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                match st.sweep.take() {
                    Some(s) => s.cancel.store(true, Ordering::Relaxed),
                    None => st.check_ranges(ui.ctx(), dir.clone()),
                }
            }
            let tw = rr.left() - 8.0 - tx;
            if let Some((done, total)) = sweeping {
                widgets::spinner(ui, pos2(ix, cy), 12.0, fg);
                put(&p, pos2(tx, cy), Align2::LEFT_CENTER, galley_elide(ui, &format!("Building each range… {done} of {total}"), font, t.text, tw));
            } else if bad {
                icons::paint(&p, icons::TRIANGLE_ALERT, pos2(ix, cy), 12.0, fg);
                let label = format!("{broken} of {ranges_checked} range{} not clean", if ranges_checked == 1 { "" } else { "s" });
                put(&p, pos2(tx, cy), Align2::LEFT_CENTER, galley_elide(ui, &label, font, t.text, tw));
            } else if ranges_checked > 0 {
                icons::paint(&p, icons::SHIELD_CHECK, pos2(ix, cy), 12.0, fg);
                let label = format!("{ranges_checked} range{} build clean", if ranges_checked == 1 { "" } else { "s" });
                put(&p, pos2(tx, cy), Align2::LEFT_CENTER, galley_elide(ui, &label, font, t.text, tw));
            } else {
                icons::paint(&p, icons::SHIELD_CHECK, pos2(ix, cy), 12.0, fg);
                let label = format!("{ranged} value{} with a range", if ranged == 1 { "" } else { "s" });
                put(&p, pos2(tx, cy), Align2::LEFT_CENTER, galley_elide(ui, &label, font, t.muted, tw));
            }
            y = br.top() + h * rk;
        }
    }

    // ---- footer: the rebuild's progress and outcome, `transition:slide={{ duration: 180 }}`
    let latest = st.project.and_then(|id| app.docs.get(&id)).and_then(|d| d.latest.clone());
    let foot_on = st.busy.is_some() || (st.result && latest.is_some());
    let fk = tween_on(ui, sid("params-foot"), foot_on, 0.18, Ease::CubicOut);
    let list_bottom = panel.bottom() - 1.0 - 34.0 * fk;
    if fk > 0.0 {
        let mut fp = p.with_clip_rect(Rect::from_min_max(pos2(l, list_bottom), pos2(r, panel.bottom())).intersect(ui.clip_rect()));
        fp.multiply_opacity(slide_opacity(fk));
        widgets::hline(&fp, l, r, list_bottom + 0.5, t.line);
        let cy = list_bottom + 17.0;
        let ix = l + 12.0 + 6.5;
        let tx = ix + 6.5 + 7.0;
        let font = sans(11.5, 400);
        if let Some(b) = &st.busy {
            widgets::spinner(ui, pos2(ix, cy), 13.0, t.ok);
            let parts = if b.parts.is_empty() { String::new() } else { format!(" {}", st.part_names(&b.parts)) };
            put(&fp, pos2(tx, cy), Align2::LEFT_CENTER, galley_elide(ui, &format!("Rebuilding{parts}…"), font, t.text, r - 12.0 - tx));
        } else if let Some(b) = &latest {
            // What the rebuild reported: errors first, then failing checks.
            let failing: Vec<&crate::real::Check> = b.checks.iter().filter(|c| c.pass == Some(false)).collect();
            let measured = b.checks.iter().filter(|c| c.pass.is_some()).count();
            let bad = b.errors > 0 || !failing.is_empty();
            // `footer.bad` turns the icon's colour over 150ms.
            let bk = tween_on(ui, sid("params-foot-bad"), bad, 0.15, Ease::Css);
            icons::paint(&fp, if bad { icons::CIRCLE_ALERT } else { icons::CIRCLE_CHECK }, pos2(ix, cy), 13.0, lerp_color(t.ok, if b.errors > 0 { t.bad } else { t.warn }, bk));
            let mut msg = format!("Rebuilt in {:.1} s", b.total_ms / 1000.0);
            if let Some(d) = b.diags.iter().find(|d| d.error) {
                msg += &format!(" · {} error{}: {} {}", b.errors, if b.errors == 1 { "" } else { "s" }, d.code, d.message);
            } else if let Some(f) = failing.first() {
                let n = failing.len();
                msg += &format!(" · {n} of {measured} check{} fail: {}", if measured == 1 { "" } else { "s" }, f.text);
            } else if measured > 0 {
                msg += &format!(" · {measured} check{} pass", if measured == 1 { "" } else { "s" });
            }
            if b.errors == 0 && b.warnings > 0 {
                msg += &format!(" · {} warning{}", b.warnings, if b.warnings == 1 { "" } else { "s" });
            }
            let resp = ui.interact(Rect::from_min_max(pos2(l, list_bottom), pos2(r, panel.bottom())), sid("params-foot-tip"), Sense::hover());
            put(&fp, pos2(tx, cy), Align2::LEFT_CENTER, galley_elide(ui, &msg, font, t.text, r - 12.0 - tx));
            resp.on_hover_text(msg);
        }
    }

    // ---- the list
    let list = Rect::from_min_max(pos2(l, y), pos2(r, list_bottom));
    // `.list { onpointerleave: hover(null) }`.
    let inside = ui.rect_contains_pointer(list);
    if st.in_list && !inside {
        st.focus = None;
    }
    st.in_list = inside;
    let mut lui = widgets::child(ui, list, "params-list");
    egui::ScrollArea::vertical().id_salt("params-scroll").auto_shrink([false, false]).show(&mut lui, |ui| {
        list_contents(app, ui, st, c, list, now, locked);
    });

    // Ctrl+Z undoes the last change when no field is being typed in.
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    if !typing && can_undo && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)) {
        st.undo_last(app, locked, now);
    }
    close
}

fn search_box(ui: &mut Ui, st: &mut ParamsState, c: &Ctx, rect: Rect, close: &mut bool) {
    let t = c.t;
    let p = ui.painter().clone();
    let id = sid("params-search");
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    p.rect_filled(rect, cr(10.0), c.control_bg);
    let fk = tween_on(ui, id.with("f"), focused, 0.15, Ease::Css);
    if fk > 0.0 {
        // `.search:focus-within { box-shadow: 0 0 0 1px var(--focus-border) }`, 150ms
        p.rect_stroke(rect.expand(1.0), cr(11.0), Stroke::new(1.0, alpha(c.focus_border, fk)), StrokeKind::Inside);
    }
    icons::paint(&p, icons::SEARCH, pos2(rect.left() + 10.0 + 7.0, rect.center().y), 14.0, t.muted);
    let clear_w = if st.query.is_empty() { 0.0 } else { 12.0 + 7.0 };
    let ir = Rect::from_min_max(pos2(rect.left() + 10.0 + 14.0 + 7.0, rect.top()), pos2(rect.right() - 8.0 - clear_w, rect.bottom()));
    let esc = focused && ui.input(|i| i.key_pressed(Key::Escape));
    let edit = egui::TextEdit::singleline(&mut st.query)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(sans(12.5, 400))
        .text_color(t.text)
        .hint_text(egui::RichText::new("Search").font(sans(12.5, 400)).color(t.muted))
        .align(Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO);
    ui.put(ir, edit);
    if esc {
        if st.query.is_empty() {
            *close = true;
        } else {
            st.query.clear();
        }
    }
    if !st.query.is_empty() {
        let cc = pos2(rect.right() - 8.0 - 6.0, rect.center().y);
        let resp = ui.interact(Rect::from_center_size(cc, vec2(16.0, 16.0)), id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        icons::paint(&p, icons::X, cc, 12.0, t.muted);
        if resp.clicked() {
            st.query.clear();
        }
    }
}

/// Lay out and draw the groups inside the scroll area.
fn list_contents(app: &mut App, ui: &mut Ui, st: &mut ParamsState, c: &Ctx, list: Rect, now: f64, locked: bool) {
    let t = c.t;
    let top = ui.max_rect().top();
    // `.list { padding: 6px 6px 10px }`
    let left = list.left() + 6.0;
    let right = list.right() - 6.0;
    let mut y = top + 6.0;
    let p = ui.painter().clone();

    if st.params.is_empty() {
        let x = left + 12.0;
        y += 18.0;
        let msg = if app.current().is_some_and(|p| p.file.is_none()) {
            "This design has no .weave file yet."
        } else {
            "This design has no param lines. A line such as  param width = 40 in 20..80  in its source shows here, to adjust."
        };
        let g = galley_lh(ui, msg, sans(12.5, 400), t.muted, right - x - 12.0, 17.0, usize::MAX);
        let h = g.size().y;
        put(&p, pos2(x, y), Align2::LEFT_TOP, g);
        ui.allocate_rect(Rect::from_min_max(pos2(left, top), pos2(right, y + h + 18.0)), Sense::hover());
        return;
    }

    let words: Vec<String> = st.query.trim().to_lowercase().split_whitespace().map(String::from).collect();
    let matches = |p: &Param| {
        let hay = format!("{} {} {} {}", p.label, p.name, p.description, p.group).to_lowercase();
        words.iter().all(|w| hay.contains(w.as_str()))
    };
    let visible: Vec<Param> = st.params.iter().filter(|p| st.in_scope(p) && (words.is_empty() || matches(p))).cloned().collect();
    if visible.is_empty() {
        let g = galley(ui, format!("No parameters match “{}”.", st.query), sans(12.5, 400), t.muted);
        put(&p, pos2(left + 12.0, y + 18.0), Align2::LEFT_TOP, g);
        ui.allocate_rect(Rect::from_min_max(pos2(left, top), pos2(right, y + 60.0)), Sense::hover());
        return;
    }
    let mut groups: Vec<(String, Vec<Param>)> = vec![];
    for p in visible {
        match groups.iter_mut().find(|(g, _)| *g == p.group) {
            Some((_, v)) => v.push(p),
            None => groups.push((p.group.clone(), vec![p])),
        }
    }
    let flat = !words.is_empty();
    let ng = groups.len();
    let mut pending: Vec<(String, f64)> = vec![];
    let mut focus_next: Option<String> = None;

    for (gi, (gname, gparams)) in groups.iter().enumerate() {
        if gi > 0 {
            // `.group + .group { border-top: 1px solid var(--line) }`
            widgets::hline(&p, left, right, y + 0.5, t.line);
            y += 1.0;
        }
        let is_open = flat || st.open.contains(gname) || ng == 1;
        let editable: Vec<&Param> = gparams.iter().filter(|p| p.editable()).collect();
        let derived: Vec<&Param> = gparams.iter().filter(|p| !p.editable()).collect();
        let changed = editable.iter().filter(|p| st.is_edited(p)).count();
        // ---- `.ghead`
        if ng > 1 || flat {
            let h = if flat { 24.0 } else { 40.0 };
            let hr = Rect::from_min_max(pos2(left, y), pos2(right, y + h));
            let id = sid(("params-ghead", gname));
            let resp = ui.interact(hr, id, if flat { Sense::hover() } else { Sense::click() });
            // `.ghead:hover:not(:disabled)`: background over 150ms (`ease`).
            let hk = tween_on(ui, id.with("h"), !flat && resp.hovered(), 0.15, Ease::Css);
            if hk > 0.0 {
                p.rect_filled(hr, cr(9.0), alpha(c.control_bg, hk));
            }
            let cy = hr.center().y;
            let mut x = hr.left() + if flat { 8.0 } else { 6.0 };
            if !flat {
                // `.chev { transition: transform 0.18s var(--ease) }`, rotate(90deg) when open.
                let ok = tween_on(ui, id.with("chev"), is_open, 0.18, Ease::Var);
                icons::paint_rotated(&p, icons::CHEVRON_RIGHT, pos2(x + 6.5, cy), 13.0, t.muted, ok * FRAC_PI_2);
                x += 13.0 + 4.0;
            }
            // `.gmeta`: "• 2 changed · 7"
            let meta_font = sans(11.0, 500);
            let mut mx = hr.right() - 10.0;
            let mg = galley(ui, if editable.is_empty() { derived.len() } else { editable.len() }.to_string(), meta_font.clone(), t.muted);
            mx -= mg.size().x;
            put(&p, pos2(mx, cy), Align2::LEFT_CENTER, mg);
            if changed > 0 {
                let cg = galley(ui, format!("{changed} changed · "), meta_font, t.muted);
                mx -= cg.size().x;
                put(&p, pos2(mx, cy), Align2::LEFT_CENTER, cg);
                mx -= 4.0 + 3.0;
                p.circle_filled(pos2(mx, cy), 3.0, t.accent);
                mx -= 3.0;
            }
            let (font, color) = if flat { (sans(11.0, 500), t.muted) } else { (sans(12.0, 600), t.text) };
            put(&p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, gname, font, color, (mx - 4.0 - x).max(10.0)));
            if !flat && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !st.open.remove(gname) {
                st.open.insert(gname.clone());
            }
            y += h;
        }
        // ---- `.rows`: `transition:slide={{ duration: 200, easing: cubicOut }}`, in and out
        // (also when a search opens a folded section).
        let ok = tween_on(ui, sid(("params-gopen", gname)), is_open, 0.2, Ease::CubicOut);
        if ok <= 0.0 {
            continue;
        }
        let rows_top = y;
        let full = rows_height(ui, st, &editable, &derived, gname, flat, right - left);
        let vis = Rect::from_min_max(pos2(list.left(), rows_top), pos2(list.right(), rows_top + full * ok));
        let mut rui = widgets::child(ui, vis, ("params-rows", gname));
        rui.multiply_opacity(slide_opacity(ok));
        let mut ry = rows_top + 2.0;
        for prm in &editable {
            ry = editable_row(&mut rui, st, c, prm, left, right, ry, locked, &mut pending, &mut focus_next);
        }
        if !derived.is_empty() {
            let shown = st.derived_shown.contains(gname) || flat || editable.is_empty();
            // `transition:slide={{ duration: 200, easing: cubicOut }}`
            let dk = tween_on(ui, sid(("params-derived", gname)), shown, 0.2, Ease::CubicOut);
            if dk > 0.0 {
                let dh = derived.len() as f32 * 38.0;
                let dclip = Rect::from_min_max(pos2(list.left(), ry), pos2(list.right(), ry + dh * dk)).intersect(rui.clip_rect());
                let mut dp = rui.painter().with_clip_rect(dclip);
                dp.multiply_opacity(slide_opacity(dk));
                for prm in &derived {
                    if rui.ctx().pointer_hover_pos().is_some_and(|q| dclip.contains(q) && q.y >= ry && q.y < ry + 38.0) {
                        st.focus = st.shapes.get(&prm.name).filter(|v| !v.is_empty()).cloned();
                    }
                    derived_row(&rui, &dp, c, prm, left, right, ry, dclip);
                    ry += 38.0;
                }
                ry -= dh * (1.0 - dk);
            }
            if !flat && !editable.is_empty() {
                // `.more`: "Show 3 calculated values"
                let n = derived.len();
                let label = format!("{} {n} calculated value{}", if shown { "Hide" } else { "Show" }, if n == 1 { "" } else { "s" });
                let g = galley(&rui, &label, sans(11.5, 400), t.muted);
                let mr = Rect::from_min_size(pos2(left + 10.0, ry + 2.0), g.size());
                let resp = rui.interact(mr, sid(("params-more", gname)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let col = lerp_color(t.muted, t.text, tween_on(&rui, sid(("params-more-h", gname)), resp.hovered(), 0.15, Ease::Css));
                put(rui.painter(), mr.min, Align2::LEFT_TOP, galley(&rui, &label, sans(11.5, 400), col));
                if resp.hovered() {
                    rui.painter().hline(mr.x_range(), mr.bottom() - 1.5, Stroke::new(1.0, col));
                }
                if resp.clicked() && !st.derived_shown.remove(gname) {
                    st.derived_shown.insert(gname.clone());
                }
            }
        }
        y = rows_top + full * ok;
    }
    y += 10.0;
    ui.allocate_rect(Rect::from_min_max(pos2(left, top), pos2(right, y)), Sense::hover());

    if !pending.is_empty() {
        st.commit(app, pending, true, locked, now);
    }
    if let Some(n) = focus_next {
        ui.ctx().memory_mut(|m| m.request_focus(sid(("param-field", n))));
    }
}

/// `.safe`: what the range check found, when every value built clean.
fn safe_line(st: &ParamsState, p: &Param) -> Option<String> {
    let samples = st.checked(p)?;
    if st.has_bad(p) || samples.is_empty() {
        return None;
    }
    let vals: Vec<String> = samples.iter().map(|x| fmt(x.value, p)).collect();
    Some(format!("Builds clean at {} {}", vals.join(", "), p.unit).trim_end().to_string())
}

/// `.why`: the first checked value that does not build clean, and what it reports.
fn why_line(st: &ParamsState, p: &Param) -> Option<String> {
    let unit = if p.unit.is_empty() { String::new() } else { format!(" {}", p.unit) };
    if let (Some(lo), Some(hi)) = (p.min, p.max)
        && !(lo..=hi).contains(&p.value)
    {
        return Some(format!("Outside its range {}..{}{unit}: the build refuses it (E0401)", fmt(lo, p), fmt(hi, p)));
    }
    let s = st.checked(p)?.iter().find(|x| x.verdict != Verdict::Ok)?;
    Some(match &s.verdict {
        Verdict::Fail(why) => format!("Fails at {}{unit}: {why}", fmt(s.value, p)),
        Verdict::Warn(why) => format!("At {}{unit}: {why}", fmt(s.value, p)),
        Verdict::Ok => return None,
    })
}

/// The `.why` line's `transition:slide={{ duration: 160 }}` (cubicOut) and its
/// text, kept from the last frame it showed while it slides out.
fn why_slide(ui: &Ui, st: &ParamsState, p: &Param) -> (f32, Option<String>) {
    let now = why_line(st, p);
    let k = tween_on(ui, sid(("param-why", &p.name)), now.is_some(), 0.16, Ease::CubicOut);
    (k, now.or_else(|| st.why_cache.get(&p.name).cloned()))
}

fn rows_height(ui: &Ui, st: &ParamsState, editable: &[&Param], derived: &[&Param], gname: &str, flat: bool, w: f32) -> f32 {
    let mut h = 2.0;
    for p in editable {
        h += 38.0;
        if let Some(s) = safe_line(st, p) {
            h += galley(ui, s, sans(11.5, 400), Color32::WHITE).size().y + 6.0;
        }
        let (wk, why) = why_slide(ui, st, p);
        if let Some(s) = why.filter(|_| wk > 0.0) {
            h += (galley_lh(ui, &s, sans(11.0, 400), Color32::WHITE, w - 20.0, 14.85, 3).size().y + 2.0) * wk;
        }
    }
    if !derived.is_empty() {
        let shown = st.derived_shown.contains(gname) || flat || editable.is_empty();
        let dk = tween_on(ui, sid(("params-derived", gname)), shown, 0.2, Ease::CubicOut);
        h += derived.len() as f32 * 38.0 * dk;
        if !flat && !editable.is_empty() {
            h += 2.0 + galley(ui, "Show", sans(11.5, 400), Color32::WHITE).size().y + 2.0;
        }
    }
    h + 4.0
}

#[allow(clippy::too_many_arguments)]
fn editable_row(
    ui: &mut Ui,
    st: &mut ParamsState,
    c: &Ctx,
    prm: &Param,
    left: f32,
    right: f32,
    y: f32,
    locked: bool,
    pending: &mut Vec<(String, f64)>,
    focus_next: &mut Option<String>,
) -> f32 {
    let t = c.t;
    let p = ui.painter().clone();
    let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 38.0));
    let name = prm.name.clone();
    let rid = sid(("param-row", &name));
    let fid = sid(("param-field", &name));
    let field_focused = ui.ctx().memory(|m| m.has_focus(fid));
    let hovered_row = ui.rect_contains_pointer(row);
    if hovered_row {
        // `onpointerenter={() => hover(p)}`: fade the parts it doesn't shape.
        st.focus = st.shapes.get(&name).filter(|v| !v.is_empty()).cloned();
    }
    // `.row:hover { background: var(--accent-bg) }`, 150ms `ease`
    let hk = tween_on(ui, rid.with("h"), hovered_row, 0.15, Ease::Css);
    if hk > 0.0 {
        p.rect_filled(row, cr(9.0), alpha(t.accent_bg, hk));
    }
    // grid: minmax(0, 1fr) 36% 22px, gap 6, padding 0 4 0 10
    let inner_l = row.left() + 10.0;
    let inner_r = row.right() - 4.0;
    let field_w = (inner_r - inner_l) * 0.36;
    let reset_l = inner_r - 22.0;
    let cy = row.center().y;
    let field = Rect::from_min_max(pos2(reset_l - 6.0 - field_w, cy - 14.5), pos2(reset_l - 6.0, cy + 14.5));
    let name_r = Rect::from_min_max(pos2(inner_l, row.top()), pos2(field.left() - 6.0, row.bottom()));
    let is_edited = st.is_edited(prm);
    let working = st.busy.as_ref().is_some_and(|b| b.names.contains(&name));
    let bad = st.has_bad(prm);
    // The current value is one the range check found not building clean.
    let out = prm.min.is_some_and(|lo| prm.value < lo) || prm.max.is_some_and(|hi| prm.value > hi);
    let limit = out || st.checked(prm).is_some_and(|v| v.iter().any(|x| x.verdict != Verdict::Ok && (x.value - st.current(prm)).abs() < 1e-9));

    // ---- `.name`: drag sideways to scrub, click to type
    let sresp = ui.interact(name_r, rid.with("scrub"), Sense::click_and_drag());
    if !locked {
        if sresp.hovered() || sresp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if sresp.drag_started() {
            st.scrub = Some(Scrub { name: name.clone(), start: prm.value, moved: false });
        }
        if sresp.dragged() {
            if let Some(s) = st.scrub.as_mut().filter(|s| s.name == name) {
                let dx = sresp.total_drag_delta().map(|d| d.x as f64).unwrap_or(0.0);
                if s.moved || dx.abs() >= 3.0 {
                    s.moved = true;
                    let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
                    let step = step_of(prm);
                    let per = if shift { 10.0 } else if alt { 0.1 } else { 1.0 } * step / if prm.integer { 8.0 } else { 4.0 };
                    let v = clamp(s.start + ((dx * per) / step).round() * step, prm);
                    st.drafts.insert(name.clone(), fmt(v, prm));
                }
            }
        }
        if sresp.drag_stopped() {
            if let Some(s) = st.scrub.take() {
                if s.moved {
                    if let Some(v) = st.drafts.get(&name).map(|d| num(d)) {
                        pending.push((name.clone(), v));
                    }
                } else {
                    *focus_next = Some(name.clone());
                }
            }
        }
        if sresp.clicked() {
            *focus_next = Some(name.clone());
        }
        if !prm.description.is_empty() && st.scrub.is_none() {
            sresp.clone().on_hover_text(&prm.description);
        }
    }
    let mut x = inner_l;
    if is_edited {
        p.circle_filled(pos2(x + 3.0, cy), 3.0, t.accent);
        x += 6.0 + 6.0;
    }
    let warn_w = if bad { 11.0 + 6.0 } else { 0.0 };
    let lg = galley_elide(ui, &prm.label, sans(12.5, 400), t.text, (name_r.right() - x - warn_w).max(10.0));
    let lw = lg.size().x;
    put(&p, pos2(x, cy), Align2::LEFT_CENTER, lg);
    if warn_w > 0.0 {
        icons::paint(&p, icons::TRIANGLE_ALERT, pos2(x + lw + 6.0 + 5.5, cy), 11.0, t.warn);
    }

    // ---- `.field`
    let draft = st.drafts.get(&name).cloned();
    let invalid = draft.as_ref().is_some_and(|d| num(d).is_nan());
    // `.field { transition: border-color 0.15s, background 0.15s }` across focus,
    // `.invalid`, `.row.risky` and `.row.working` (which win over focus, as in the CSS).
    let fk = tween_on(ui, fid.with("f"), field_focused, 0.15, Ease::Css);
    let wk = tween_on(ui, fid.with("working"), working, 0.15, Ease::Css);
    let rk = tween_on(ui, fid.with("risky"), limit, 0.15, Ease::Css);
    let ik = tween_on(ui, fid.with("invalid"), invalid, 0.15, Ease::Css);
    let bg = lerp_color(lerp_color(c.control_bg, t.surface, fk), t.bg3, wk);
    let border = lerp_color(lerp_color(alpha(c.focus_border, fk), mix(t.warn, 0.6, Color32::TRANSPARENT), rk), t.warn, ik);
    p.rect(field, cr(8.0), bg, Stroke::new(1.0, border), StrokeKind::Inside);
    let mut fx = field.right() - 1.0 - 8.0;
    if working {
        widgets::spinner(ui, pos2(fx - 6.0, cy), 12.0, t.text);
        fx -= 12.0 + 4.0;
    }
    if !prm.unit.is_empty() {
        let ug = galley(ui, &prm.unit, sans(11.0, 400), t.muted);
        let uw = ug.size().x;
        put(&p, pos2(fx, cy + 0.5), Align2::RIGHT_CENTER, ug);
        fx -= uw + 4.0;
    }
    let ir = Rect::from_min_max(pos2(field.left() + 1.0 + 8.0, field.top() + 1.0), pos2(fx, field.bottom() - 1.0));
    let mut text = draft.unwrap_or_else(|| fmt(prm.value, prm));
    // While typing: Escape drops the draft, arrows step (Shift ×10, Alt ×0.1).
    let (esc, up, down, shift, alt) = if field_focused {
        ui.input_mut(|i| {
            let mut key = |k: Key| {
                [egui::Modifiers::NONE, egui::Modifiers::SHIFT, egui::Modifiers::ALT].iter().any(|m| i.consume_key(*m, k))
            };
            let up = key(Key::ArrowUp);
            let down = key(Key::ArrowDown);
            (i.key_pressed(Key::Escape), up, down, i.modifiers.shift, i.modifiers.alt)
        })
    } else {
        (false, false, false, false, false)
    };
    if up || down {
        let k = if shift { 10.0 } else if alt { 0.1 } else { 1.0 } * step_of(prm) * if up { 1.0 } else { -1.0 };
        let base = num(&text);
        let v = clamp(if base.is_nan() { prm.value } else { base } + k, prm);
        text = fmt(v, prm);
        st.drafts.insert(name.clone(), text.clone());
    }
    let edit = egui::TextEdit::singleline(&mut text)
        .id(fid)
        .frame(egui::Frame::NONE)
        .font(mono(12.0, 400))
        .text_color(if locked { t.muted } else { t.text })
        .align(Align2::RIGHT_CENTER)
        .interactive(!locked)
        .margin(egui::Margin::ZERO);
    let resp = ui.put(ir, edit);
    if resp.gained_focus() {
        // `onfocus: select()`
        if let Some(mut s) = egui::text_edit::TextEditState::load(ui.ctx(), fid) {
            let n = text.chars().count();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
            s.store(ui.ctx(), fid);
        }
    }
    if resp.changed() {
        st.drafts.insert(name.clone(), text.clone());
    }
    if resp.lost_focus() {
        if esc {
            st.drafts.remove(&name);
        } else if let Some(d) = st.drafts.get(&name).cloned() {
            let v = num(&d);
            if v.is_nan() {
                st.drafts.remove(&name);
            } else {
                pending.push((name.clone(), clamp(v, prm)));
            }
        }
    }

    // ---- `.reset`
    if is_edited && !locked {
        let rc = pos2(reset_l + 11.0, cy);
        let rr = Rect::from_center_size(rc, vec2(22.0, 22.0));
        let resp = ui.interact(rr, rid.with("reset"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let h = tween_on(ui, rid.with("reset-h"), resp.hovered(), 0.15, Ease::Css);
        if h > 0.0 {
            p.rect_filled(rr, cr(7.0), alpha(c.control_bg, h));
        }
        // `.reset svg { animation: state-in 160ms var(--ease) }`: from opacity 0, 3px lower.
        let born = tween_mount(ui.ctx(), rid.with("reset-in"), 1.0, 0.16, Ease::Var, Some(0.0));
        icons::paint(&p, icons::ROTATE_CCW, rc + vec2(0.0, 3.0 * (1.0 - born)), 11.0, alpha(lerp_color(t.muted, t.text, h), born));
        if resp.clicked() {
            if let Some(w) = st.edited.get(&name) {
                pending.push((name.clone(), *w));
            }
        }
    }

    // ---- `.track`: on hover/focus, or always once the range check found a limit
    if let (Some(lo), Some(hi)) = (prm.min, prm.max) {
        if hi > lo {
            // `.track { opacity: 0; transition: opacity 0.15s }`, 1 on row hover/focus or `.shown`.
            let shown = st.checked(prm).is_some();
            let tk = tween_on(ui, rid.with("track"), shown || hovered_row || field_focused, 0.15, Ease::Css);
            // `.fill { transition: width 100ms linear }`, none while the row is pressed (scrubbing).
            let target = ((clamp(st.current(prm), prm) - lo) / (hi - lo)) as f32;
            let active = ui.input(|i| i.pointer.primary_down() && i.pointer.press_origin().is_some_and(|o| row.contains(o)));
            if active {
                snap(ui.ctx(), rid.with("fill"), target);
            }
            let f = tween(ui.ctx(), rid.with("fill"), target, 0.1, Ease::Linear);
            if tk > 0.0 {
                let tr = Rect::from_min_max(pos2(row.left() + 10.0, row.bottom() - 4.0), pos2(row.right() - 32.0, row.bottom() - 2.0));
                p.rect_filled(tr, cr(1.0), alpha(t.line, tk));
                if f > 0.0 {
                    let fr = Rect::from_min_max(tr.min, pos2(tr.left() + tr.width() * f, tr.bottom()));
                    p.rect_filled(fr, cr(1.0), alpha(t.muted, tk));
                }
                // The values the range check built: green clean, amber new warnings, red fails.
                for x in st.checked(prm).into_iter().flatten() {
                    let at = ((x.value - lo) / (hi - lo)) as f32;
                    let col = match x.verdict {
                        Verdict::Ok => t.ok,
                        Verdict::Warn(_) => t.warn,
                        Verdict::Fail(_) => t.bad,
                    };
                    p.circle_filled(pos2(tr.left() + tr.width() * at, tr.center().y), 2.5, alpha(col, tk));
                }
            }
        }
    }
    let mut y = row.bottom();
    if let Some(s) = safe_line(st, prm) {
        let g = galley(ui, s, sans(11.5, 400), t.text2);
        let h = g.size().y;
        put(&p, pos2(row.left() + 10.0, y), Align2::LEFT_TOP, g);
        y += h + 6.0;
    }
    let (wk, why) = why_slide(ui, st, prm);
    if let Some(s) = why_line(st, prm) {
        st.why_cache.insert(name.clone(), s);
    }
    if let Some(s) = why.filter(|_| wk > 0.0) {
        let g = galley_lh(ui, &s, sans(11.0, 400), t.warn, right - left - 20.0, 14.85, 3);
        let h = g.size().y + 2.0;
        // Slides with its margins (-2px top, 4px bottom), clipped, fading in its first 5%.
        let mut wp = p.with_clip_rect(Rect::from_min_max(pos2(row.left(), y), pos2(row.right(), y + h * wk)).intersect(ui.clip_rect()));
        wp.multiply_opacity(slide_opacity(wk));
        put(&wp, pos2(row.left() + 10.0, y - 2.0 * wk), Align2::LEFT_TOP, g);
        y += h * wk;
    }
    y
}

/// `.row.derived`: a calculated value, muted, no field background.
#[allow(clippy::too_many_arguments)]
fn derived_row(ui: &Ui, p: &egui::Painter, c: &Ctx, prm: &Param, left: f32, right: f32, y: f32, clip: Rect) {
    let t = c.t;
    let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 38.0));
    let hovered = ui.ctx().pointer_hover_pos().is_some_and(|q| row.contains(q) && clip.contains(q));
    let hk = tween_on(ui, sid(("param-drow", &prm.name)), hovered, 0.15, Ease::Css);
    if hk > 0.0 {
        p.rect_filled(row, cr(9.0), alpha(t.accent_bg, hk));
    }
    let inner_l = row.left() + 10.0;
    let inner_r = row.right() - 4.0;
    let field_w = (inner_r - inner_l) * 0.36;
    let field_r = inner_r - 22.0 - 6.0;
    let cy = row.center().y;
    let mut fx = field_r - 1.0 - 8.0;
    if !prm.unit.is_empty() {
        let ug = galley(ui, &prm.unit, sans(11.0, 400), t.muted);
        let uw = ug.size().x;
        put(p, pos2(fx, cy + 0.5), Align2::RIGHT_CENTER, ug);
        fx -= uw + 4.0;
    }
    // The value as built; a `let` shows its expression (the build does not report lets).
    let shown = prm.shown.clone().or_else(|| prm.expr.clone()).unwrap_or_default();
    let vg = galley_elide(ui, &shown, mono(12.0, 400), t.muted, field_w + 22.0);
    let vw = vg.size().x;
    put(p, pos2(fx, cy), Align2::RIGHT_CENTER, vg);
    let name_w = (fx - vw - 8.0 - inner_l).max(20.0);
    put(p, pos2(inner_l, cy), Align2::LEFT_CENTER, galley_elide(ui, &prm.label, sans(12.5, 400), t.muted, name_w));
}
