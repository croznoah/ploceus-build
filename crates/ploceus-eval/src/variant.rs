//! Configurations: `variant small { width: 40, wall: 1.6 }`. Each variant is the design with
//! those params changed; every build builds and checks all of them with the design (each on
//! its own thread, parts that do not read a changed param straight from the rebuild cache),
//! and the digest gives each one's sizes, check results and the problems the design itself
//! does not have, so a change that breaks only the small size is seen at once.

use crate::files::{Overrides, Plan};
use crate::value::Value;
use crate::{CheckReport, Ev, Fail, Model};
use ploceus_lang::Severity;
use ploceus_lang::ast::{File, Item};
use ploceus_lang::diag::{Diag, Span, locate, suggest};
use ploceus_lang::units::trim;

/// What one variant built to.
#[derive(Clone, Debug)]
pub struct VariantReport {
    pub name: String,
    /// The params it sets, with their values as the digest prints them.
    pub given: Vec<(String, String)>,
    /// Each part: its name, its size (x, y, z mm) and volume (mm³), if it built.
    pub parts: Vec<(String, Option<[f64; 3]>, Option<f64>)>,
    pub checks: Vec<CheckReport>,
    /// Every problem of the variant's build (spans in the design's own text).
    pub diags: Vec<Diag>,
    pub elapsed_ms: f64,
    /// The `variant` line.
    pub span: Span,
}

impl VariantReport {
    pub fn errors(&self) -> usize {
        self.diags.iter().filter(|d| d.severity == Severity::Error).count()
    }
    /// Errors of its build that the design's own does not have.
    pub fn own_errors(&self, design: &Model) -> usize {
        self.diags.iter().filter(|d| d.severity == Severity::Error && !design.diags.iter().any(|x| x.code == d.code && x.message == d.message)).count()
    }
    /// Checks that ran and failed.
    pub fn failed(&self) -> impl Iterator<Item = &CheckReport> {
        self.checks.iter().filter(|c| c.pass == Some(false))
    }
}

/// A variant to build: its name and the values of its params.
#[derive(Clone, Debug)]
pub(crate) struct Given {
    pub name: String,
    pub values: Vec<(String, Value, Span)>,
    pub span: Span,
}

impl Given {
    /// What sets this build apart from the design's, for the cache.
    pub fn key(&self) -> String {
        format!("variant {} {:?}", self.name, self.values.iter().map(|(n, v, _)| (n, format!("{v:?}"))).collect::<Vec<_>>())
    }
    pub fn overrides(&self) -> Overrides {
        self.values.iter().map(|(n, v, s)| (n.clone(), v.clone(), *s, false)).collect()
    }
}

/// The design's `variant` blocks, their values worked out with the design's own (`variant big
/// { width: width * 2 }` reads the design's width).
pub(crate) fn read(ev: &mut Ev, file: &File) -> Vec<Given> {
    let mut out: Vec<Given> = Vec::new();
    for it in &file.items {
        let Item::Settings { kind, name: Some(name), fields, span } = it else { continue };
        if kind.name != "variant" {
            continue;
        }
        if out.iter().any(|g| g.name == name.name) {
            ev.diags.push(Diag::error("E0631", format!("variant `{}` is defined twice", name.name), name.span).fix("rename one of them"));
            continue;
        }
        let mut values = Vec::new();
        for (k, e) in fields {
            match ev.eval(e, None, true) {
                Ok(v) => values.push((k.name.clone(), v, e.span)),
                Err(Fail::D(d)) => ev.diags.push(d),
                Err(Fail::Cascade(_)) => {}
            }
        }
        out.push(Given { name: name.name.clone(), values, span: *span });
    }
    out
}

/// E0630: names a variant sets that are not params of the design (or the files it uses).
pub(crate) fn unused(given: &Overrides, file: &File, plan: &Plan) -> Vec<Diag> {
    let mut params: Vec<String> = Vec::new();
    let mut lets: Vec<String> = Vec::new();
    let mut collect = |f: &File| {
        for it in &f.items {
            match it {
                Item::Param(p) => params.push(p.name.name.clone()),
                Item::Let { name, .. } => lets.push(name.name.clone()),
                _ => {}
            }
        }
    };
    collect(file);
    for f in plan.used.values() {
        collect(f);
    }
    let mut out = Vec::new();
    for (n, _, span, _) in given {
        if params.contains(n) {
            continue;
        }
        // The name is the text before the value: point at the value, the line says which.
        let d = if lets.contains(n) {
            Diag::error("E0630", format!("a variant sets params, and `{n}` is worked out (`let`)"), *span).fix(format!("make `{n}` a `param`, or set the params it is worked out from"))
        } else {
            let d = Diag::error("E0630", format!("the design has no param `{n}` for a variant to set"), *span);
            match suggest(n, params.iter().map(String::as_str)) {
                Some(s) => d.fix(format!("did you mean `{s}`?")),
                None if params.is_empty() => d.fix(format!("declare it first: `param {n} = …`")),
                None => d.fix(format!("its params are: {}", params.join(", "))),
            }
        };
        out.push(d);
    }
    out
}

/// W0559: params of the design's own file that nothing in it names again: a slider that does nothing.
/// (By the words of the file, so one that is only written out in a text, `"{w} mm"`, is used.)
pub(crate) fn idle(file: &File, src: &str) -> Vec<Diag> {
    if !file.items.iter().any(|i| matches!(i, Item::Part(_))) {
        return Vec::new();
    }
    let code: String = src.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n");
    let mut times: std::collections::HashMap<&str, usize> = Default::default();
    code.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).for_each(|w| *times.entry(w).or_default() += 1);
    let of = |it: &Item| if let Item::Param(p) = it && times.get(p.name.name.as_str()).is_none_or(|n| *n < 2) { Some((p.name.name.clone(), p.name.span)) } else { None };
    file.items.iter().filter_map(of).map(|(n, span)| Diag::warning("W0559", format!("nothing uses the param `{n}`: moving it changes nothing"), span).path(n.clone()).fix(format!("write `{n}` where its size is meant, or take the line out"))).collect()
}

/// Build every variant, each on its own thread.
pub(crate) fn build_all(src: &str, dir: Option<&std::path::Path>, todo: &[Given], _design: &Model) -> Vec<VariantReport> {
    let built: Vec<Option<Model>> = std::thread::scope(|sc| {
        let handles: Vec<_> = todo
            .iter()
            .map(|g| std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(sc, {
                let run = crate::asked::now();
                move || crate::asked::with(run, || crate::build(src, dir, Some(g)))
            }))
            .collect();
        handles.into_iter().map(|h| h.ok().and_then(|h| h.join().ok())).collect()
    });
    todo.iter()
        .zip(built)
        .map(|(g, m)| {
            let given = g.values.iter().map(|(n, v, _)| (n.clone(), v.show())).collect();
            match m {
                Some(m) => VariantReport {
                    name: g.name.clone(),
                    given,
                    parts: m
                        .parts
                        .iter()
                        .map(|p| {
                            let size = p.body.as_ref().and_then(|b| b.bounds()).map(|(lo, hi)| [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z]);
                            (p.name.clone(), size, p.mass_props().map(|mp| mp.volume))
                        })
                        .collect(),
                    checks: m.checks,
                    diags: m.diags,
                    elapsed_ms: m.elapsed_ms,
                    span: g.span,
                },
                None => VariantReport {
                    name: g.name.clone(),
                    given,
                    parts: Vec::new(),
                    checks: Vec::new(),
                    diags: vec![Diag::error("E0632", format!("variant `{}` could not be built (the build stopped)", g.name), g.span).fix("build it as the design to see why: copy its values into the params")],
                    elapsed_ms: 0.0,
                    span: g.span,
                },
            }
        })
        .collect()
}

/// Under the digest's first line: the variants that fail a check or do not build cleanly,
/// so a design whose own checks pass is not read as done while one of its sizes fails.
pub(crate) fn headline(m: &Model) -> String {
    let bad: Vec<String> = m
        .variants
        .iter()
        .filter_map(|v| {
            let failed = v.failed().count();
            let errs = v.own_errors(m);
            let mut why = Vec::new();
            if failed > 0 {
                why.push(format!("{failed} check{} FAILED", if failed == 1 { "" } else { "s" }));
            }
            if errs > 0 {
                why.push(format!("{errs} error{} of its own", if errs == 1 { "" } else { "s" }));
            }
            (!why.is_empty()).then(|| format!("`{}` {}", v.name, why.join(", ")))
        })
        .collect();
    if bad.is_empty() {
        return String::new();
    }
    format!("variants: {} (see variants below)\n", bad.join("; "))
}

/// The digest's `variants` block: one line per variant, then its failed checks and the
/// problems the design itself does not have.
pub(crate) fn digest_lines(m: &Model, src: &str) -> String {
    if m.variants.is_empty() {
        return String::new();
    }
    let mut o = format!("\nvariants ({} built and checked with the design)\n", m.variants.len());
    for v in &m.variants {
        let given: Vec<String> = v.given.iter().map(|(n, x)| format!("{n} {x}")).collect();
        let sizes: Vec<String> = v
            .parts
            .iter()
            .map(|(n, s, _)| match s {
                Some(s) => format!("{n} {} x {} x {} mm", trim1(s[0]), trim1(s[1]), trim1(s[2])),
                None => format!("{n} not built"),
            })
            .collect();
        let measured = v.checks.iter().filter(|c| c.look.is_none()).count();
        let failed = v.failed().count();
        let unrun = v.checks.iter().filter(|c| c.look.is_none() && c.pass.is_none()).count();
        let mut verdict = if measured == 0 {
            "no checks".to_string()
        } else if failed > 0 {
            format!("{failed} of {measured} check{} FAILED", if measured == 1 { "" } else { "s" })
        } else {
            format!("{} check{} pass", measured - unrun, if measured - unrun == 1 { "" } else { "s" })
        };
        if unrun > 0 {
            verdict += &format!(", {unrun} not run");
        }
        // Problems the design does not have (same code and message).
        let new: Vec<&Diag> = v.diags.iter().filter(|d| !m.diags.iter().any(|x| x.code == d.code && x.message == d.message)).collect();
        let errs = new.iter().filter(|d| d.severity == Severity::Error).count();
        // Errors in the variant's own line are the design's problems (listed with them).
        let own = m.diags.iter().filter(|d| d.path.as_deref() == Some(&format!("variant {}", v.name))).count();
        let probs = if own > 0 {
            format!("{own} error{} in its values (see problems)", if own == 1 { "" } else { "s" })
        } else if new.is_empty() {
            "no problems the design does not have".to_string()
        } else {
            format!("{} problem{} the design does not have ({errs} error{})", new.len(), if new.len() == 1 { "" } else { "s" }, if errs == 1 { "" } else { "s" })
        };
        let line = locate(src, v.span.start as usize).0;
        o += &format!("  {} (line {line}: {}): {}; {verdict}; {probs}\n", v.name, given.join(", "), sizes.join(", "));
        for c in v.failed() {
            let detail = if c.detail.is_empty() { String::new() } else { format!("  ({})", c.detail) };
            o += &format!("    FAIL  {}{detail}  [{}]\n", c.text, crate::finding::check_code(&c.text));
        }
        for d in new.iter().take(6) {
            let kind = if d.severity == Severity::Error { "error" } else { "warning" };
            let (ln, _, _) = locate(src, d.span.start as usize);
            let fix = d.fix.as_deref().map(|f| format!("; fix: {f}")).unwrap_or_default();
            o += &format!("    {kind}[{}] line {ln}: {}{fix}\n", d.code, d.message);
        }
        if new.len() > 6 {
            o += &format!("    and {} more: build the variant's values as the design to see them all\n", new.len() - 6);
        }
    }
    o
}

fn trim1(x: f64) -> String {
    trim((x * 10.0).round() / 10.0)
}
