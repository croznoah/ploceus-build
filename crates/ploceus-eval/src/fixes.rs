//! Fix lines that fit the design: every code fix the digest offers is tried before it is
//! offered.
//!
//! After a build, each refusal or warning whose fix holds code that can be applied to this
//! design (a feature line, a part's header, a `check`, a "did you mean" name) is applied to a
//! copy of the source and the copy is built. A fillet, chamfer or shell that could not be built
//! also gets repairs of its own: the same line with a smaller size. The trial builds run in
//! parallel (they share the rebuild cache, so parts the fix does not touch are not rebuilt), all of
//! them unless one hangs. Then the fix line says what happened:
//!
//! - `… (tried: it builds)`: applied as written, the problem is gone and nothing new is refused;
//! - `… (tried: as written it does not build here, so adapt it)`: tried, and something new is
//!   refused;
//! - `… (tried: it builds but does not clear this, so adapt it)`: tried, and the problem stays;
//! - `… (tried: it clears this; then … so fix that next)`: right, and the line then gets further
//!   and is refused for something that was hidden behind this problem;
//! - `… (not tried in time, so build it to check)`: a minute was not enough for it;
//! - a fillet or shell refusal starts its fix with the smaller size that builds.
//!
//! Code with placeholders (`<face>`, `…`) is a pattern, not a fix for this design, and is left
//! as it is.

use crate::Model;
use ploceus_lang::Severity;
use ploceus_lang::Span;
use ploceus_lang::ast::{Expr, ExprKind, FeatureOp, File, Item};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What `verify` adds after a code fix that was tried and builds.
pub const BUILDS: &str = " (tried: it builds)";
/// What it adds after one that was tried and does not build.
pub const DOES_NOT: &str = " (tried: as written it does not build here, so adapt it)";
/// What it adds after one that builds but leaves the problem.
pub const NOT_CURED: &str = " (tried: it builds but does not clear this, so adapt it)";
/// What it adds after one that clears the problem but brings another: these around what.
pub const NEW_PROBLEM_START: &str = " (tried: it builds, but then ";
pub const NEW_PROBLEM_END: &str = ", so adapt it)";
/// What it adds after one that clears the problem, where the build then gets further along the
/// same line and refuses something there that could not be seen before: these around what.
pub const REVEALS_START: &str = " (tried: it clears this; then ";
pub const REVEALS_END: &str = ", so fix that next)";
/// A fix ending with this, then `: \`line\``, replaces an earlier feature with that line and
/// drops the refused line: both made in one.
pub const BOTH_LINES: &str = "in place of both lines";
/// What it adds after one the time budget left untried.
pub const NOT_TRIED: &str = " (not tried in time, so build it to check)";

/// The time all trial builds together may take: a minute, which only what hangs needs. What a fix line
/// says is not to hang on how busy the computer is. `PLOCEUS_FIX_BUDGET_MS` sets it instead (0: none are
/// tried).
pub fn default_budget() -> Duration {
    Duration::from_millis(std::env::var("PLOCEUS_FIX_BUDGET_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(60_000))
}

/// One fix to try: a change to the source for one problem.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// Which of the model's diagnostics it is for.
    pub diag: usize,
    /// Where its code is in that diagnostic's fix text (the backticks included), or `None` for
    /// a repair made here (a smaller size).
    pub snippet: Option<(usize, usize)>,
    /// The source with the fix applied.
    pub src: String,
    /// The code as it is shown (for a repair: the new line).
    pub shown: String,
    /// For a smaller-size repair: its size as written, largest first within a diagnostic.
    pub size: Option<String>,
    /// For a repair of another kind made here: what it changes (shown before the line when it
    /// builds, never when it does not).
    pub repair: Option<String>,
}

/// Every candidate fix for the model's problems, in the order they are tried: refusals before
/// warnings, a refused fillet's or shell's own repairs first.
pub fn candidates(model: &Model, src: &str) -> Vec<Candidate> {
    let (file, pdiags) = ploceus_lang::parser::parse(src);
    let parsed = pdiags.is_empty();
    let mut out = Vec::new();
    let mut order: Vec<usize> = (0..model.diags.len()).collect();
    order.sort_by_key(|&i| (model.diags[i].severity != Severity::Error) as u8);
    for i in order {
        let d = &model.diags[i];
        // Problems in other files: their fixes are edits of those files.
        if model.sources.file_of(d.span).is_some() || d.span.end as usize > src.len() {
            continue;
        }
        if parsed && d.severity == Severity::Error {
            out.extend(smaller(i, d, src, &file));
            out.extend(smooth_point(i, d, src, &file));
            out.extend(whole_foot(i, d, src, &file));
        }
        let Some(fix) = &d.fix else { continue };
        for (a, b) in snippets(fix) {
            let code = &fix[a + 1..b - 1];
            if is_pattern(code) {
                continue;
            }
            let before = &fix[..a];
            if let Some(new) = apply_snippet(code, before, d, src, &file, parsed) {
                if new != src {
                    out.push(Candidate { diag: i, snippet: Some((a, b)), src: new, shown: code.to_string(), size: None, repair: None });
                }
            }
        }
    }
    out
}

/// The backticked spans of a text, as byte ranges including the backticks.
pub fn snippets(t: &str) -> Vec<(usize, usize)> {
    let ticks: Vec<usize> = t.match_indices('`').map(|(i, _)| i).collect();
    ticks.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1] + 1)).collect()
}

/// Code with a placeholder in it: a pattern to follow, not a fix for this design.
pub fn is_pattern(code: &str) -> bool {
    code.contains('…') || code.contains("...") || code.contains('<') && code.split('<').skip(1).any(|r| r.chars().next().is_some_and(|c| c.is_ascii_alphabetic())) || code.trim().is_empty()
}

/// The source with one fix's code applied, when the code says where it goes: a corrected name
/// ("did you mean `x`"), a part's header (`part hook print: -y {`), a new `check`, or a feature
/// line (replacing the feature of that name in the part, or added as the part's last line).
pub fn apply_snippet(code: &str, before: &str, d: &ploceus_lang::Diag, src: &str, file: &File, parsed: bool) -> Option<String> {
    let code = code.trim();
    let at = d.span.start as usize..d.span.end as usize;
    // "did you mean `x`?": the misspelt name, put right.
    if before.trim_end().ends_with("did you mean") {
        let was = src.get(at.clone())?;
        if was.contains('\n') || was.is_empty() {
            return None;
        }
        let ident = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        // `feet` has no face `side(3)`: only `feet.side(3)` put right, inside `edges(feet.side(3), feet)`.
        let named = d.message.strip_prefix('`').and_then(|m| m.split_once("` has no face `")).and_then(|(f, r)| r.split_once('`').map(|(r, _)| format!("{f}.{r}")));
        let put = if let Some(n) = named.filter(|n| d.code == "E0514" && was.contains(n.as_str()) && was != n && code.contains('.')) {
            // A list in place of `feet.side(3).edges`: `[feet.round(3).edges, feet.round(4).edges]`.
            let at = was.find(n.as_str()).unwrap_or(0) + n.len();
            let field: String = was[at..].strip_prefix('.').map(|r| r.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect()).unwrap_or_default();
            match code.strip_prefix('[').and_then(|c| c.strip_suffix(']')) {
                Some(list) if !field.is_empty() && list.split(", ").all(|x| x.matches('(').count() == x.matches(')').count() && !x.contains('[')) => {
                    let items: Vec<String> = list.split(", ").map(|x| format!("{x}.{field}")).collect();
                    format!("{}[{}]{}", &was[..at - n.len()], items.join(", "), &was[at + 1 + field.len()..])
                }
                _ => was.replacen(&n, code, 1),
            }
        } else if ident(code) && was.contains('.') && !was.ends_with(')') {
            // Only the last name of `body.topp`.
            let cut = was.rfind('.').unwrap_or(0) + 1;
            format!("{}{code}", &was[..cut])
        } else if src[at.end..].starts_with(':') {
            // "did you mean `t:`?" for the argument name `h` of `h: 3`: its colon is there.
            code.trim_end_matches(':').to_string()
        } else {
            code.to_string()
        };
        return Some(format!("{}{put}{}", &src[..at.start], &src[at.end..]));
    }
    if !parsed {
        return None;
    }
    // "replace this line with `…`" / "delete this line: `…`": the assembly line the problem is on.
    let lead = before.trim_end();
    // "drop `on base`": that clause of the assembly line.
    let drop = lead.ends_with("drop") && code.starts_with("on ");
    if drop || lead.ends_with("replace this line with") || lead.ends_with("delete this line:") {
        let st = file.items.iter().filter_map(|i| if let Item::Assembly { lines, .. } = i { Some(lines) } else { None }).flatten().find(|s| s.span == d.span)?;
        let (s0, e0) = (st.span.start as usize, st.span.end as usize);
        if drop {
            let c = st.clauses.iter().find(|c| c.kw.name == "on" && c.value.as_ref().is_some_and(|v| src.get(v.span.start as usize..v.span.end as usize) == Some(code[3..].trim())))?;
            let (a, b) = (c.kw.span.start as usize, c.value.as_ref()?.span.end as usize);
            let a = a - (src[..a].len() - src[..a].trim_end().len());
            return Some(format!("{}{}", &src[..a], &src[b..]));
        }
        if lead.ends_with("replace this line with") {
            return Some(format!("{}{}{}", &src[..s0], code, &src[e0..]));
        }
        let ls = src[..s0].rfind('\n').map_or(0, |i| i + 1);
        let le = src[e0..].find('\n').map_or(src.len(), |i| e0 + i + 1);
        if !src[ls..s0].trim().is_empty() || !src[e0..le].trim().is_empty() {
            return Some(format!("{}{}", &src[..s0], &src[e0..]));
        }
        return Some(format!("{}{}", &src[..ls], &src[le..]));
    }
    // `hardware M4x25 socket x1 at arm.pivot nut: arm.trap`: the hardware line the problem is on.
    if code.starts_with("hardware ")
        && let Some(sp) = file.items.iter().find_map(|i| if let Item::Hardware { span, .. } = i && *span == d.span { Some(*span) } else { None })
    {
        return Some(format!("{}{}{}", &src[..sp.start as usize], code, &src[sp.end as usize..]));
    }
    let part_named = |n: &str| file.items.iter().find_map(|it| if let Item::Part(p) = it && p.name.name == n { Some(p) } else { None });
    // `part hook print: -y {`: the part's header.
    if let Some(rest) = code.strip_prefix("part ")
        && code.ends_with('{')
    {
        let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let p = part_named(&name)?;
        let text = &src[p.span.start as usize..p.span.end as usize];
        let brace = p.span.start as usize + text.find('{')?;
        return Some(format!("{}{}{}", &src[..p.span.start as usize], code, &src[brace + 1..]));
    }
    // `printer { bed: size(400, 400, 400) }`: its fields put into the design's printer block,
    // or the block added under the `design` line.
    if let Some(inner) = code.strip_prefix("printer {").and_then(|c| c.strip_suffix('}')) {
        let block = file.items.iter().find_map(|i| if let Item::Settings { kind, span, fields, .. } = i && kind.name == "printer" { Some((*span, fields)) } else { None });
        return match block {
            Some((sp, fields)) => {
                // Replace the fields it names, keep the rest.
                let given: Vec<&str> = inner.split(',').filter_map(|f| f.split(':').next()).map(str::trim).collect();
                let keep: Vec<&str> = fields.iter().filter(|(k, _)| !given.contains(&k.name.as_str())).filter_map(|(k, v)| src.get(k.span.start as usize..v.span.end as usize)).collect();
                let all = keep.into_iter().map(str::to_string).chain([inner.trim().to_string()]).collect::<Vec<_>>().join(", ");
                Some(format!("{}printer {{ {all} }}{}", &src[..sp.start as usize], &src[sp.end as usize..]))
            }
            None => {
                let at = file.items.iter().find_map(|i| if let Item::Design { span, .. } = i { Some(span.end as usize) } else { None }).map(|e| src[e..].find('\n').map_or(src.len(), |k| e + k + 1)).unwrap_or(0);
                let nl = if at > 0 && !src[..at].ends_with('\n') { "\n" } else { "" };
                Some(format!("{}{nl}{code}\n{}", &src[..at], &src[at..]))
            }
        };
    }
    // `check width(tray.well) >= 30`: a new check line at the end.
    if code.starts_with("check ") || code.starts_with("require ") {
        if src.lines().any(|l| l.trim() == code) {
            return None;
        }
        let sep = if src.ends_with('\n') { "" } else { "\n" };
        return Some(format!("{src}{sep}{code}\n"));
    }
    // `draft 1.4` for a rib's draft that is too steep: the angle as written (the problem's
    // span) put right.
    if let Some(angle) = code.strip_prefix("draft ")
        && matches!(d.code, "E0657" | "W0653")
        && src.get(at.clone()).is_some_and(|w| !w.is_empty() && !w.contains('\n'))
    {
        return Some(format!("{}{}{}", &src[..at.start], angle.trim(), &src[at.end..]));
    }
    // `name = …`: a feature line of the part the problem is in.
    let id: String = code.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    let rest = code[id.len()..].trim_start();
    if id.is_empty() || !rest.starts_with('=') || rest.starts_with("==") || !id.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let path = d.path.as_deref()?;
    // "in `case`: `plug_room = …`": a line for another part than the problem's own.
    let other = before.trim_end().strip_suffix("`:").and_then(|b| b.rsplit_once("in `")).and_then(|(_, n)| part_named(n));
    let part = match other {
        Some(p) => p,
        None => part_named(path.split('.').next()?)?,
    };
    if let Some(f) = part.features.iter().find(|f| f.name.name == id) {
        // "… in place of both lines: `a = …`": `a`'s line replaced and the refused line, after
        // it, left out.
        if before.trim_end().strip_suffix(':').is_some_and(|b| b.ends_with(BOTH_LINES)) {
            let own = d.path.as_deref()?.split_once('.')?.1;
            let g = part.features.iter().find(|g| g.name.name == own)?;
            if own == id || g.span.start < f.span.end {
                return None;
            }
            let start = src[..g.span.start as usize].rfind('\n').map_or(0, |i| i + 1);
            let end = src[g.span.end as usize..].find('\n').map_or(src.len(), |i| g.span.end as usize + i + 1);
            return Some(format!("{}{}{}{}", &src[..f.span.start as usize], code, &src[f.span.end as usize..start], &src[end..]));
        }
        return Some(format!("{}{}{}", &src[..f.span.start as usize], code, &src[f.span.end as usize..]));
    }
    // A new feature: the part's last line, at its features' indentation.
    let text = &src[part.span.start as usize..part.span.end as usize];
    let close = part.span.start as usize + text.trim_end().len().checked_sub(1)?;
    if src.as_bytes().get(close) != Some(&b'}') {
        return None;
    }
    let last = part.features.last()?;
    let line_start = src[..last.span.start as usize].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = src[line_start..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let end = src[last.span.end as usize..].find('\n').map_or(src.len(), |i| last.span.end as usize + i);
    if end > close {
        return None;
    }
    Some(format!("{}\n{indent}{code}{}", &src[..end], &src[end..]))
}

/// Codes of refusals a smaller size may cure.
const SIZED: &[&str] = &["E0520", "E0904", "E0597", "E0598", "E0700"];

/// A refused fillet, chamfer or shell: the same line at three smaller sizes.
fn smaller(i: usize, d: &ploceus_lang::Diag, src: &str, file: &File) -> Vec<Candidate> {
    if !SIZED.contains(&d.code) {
        return Vec::new();
    }
    let Some((part, feat)) = d.path.as_deref().and_then(|p| p.split_once('.')) else { return Vec::new() };
    let Some(f) = file.items.iter().find_map(|it| match it {
        Item::Part(p) if p.name.name == part => p.features.iter().find(|f| f.name.name == feat),
        _ => None,
    }) else {
        return Vec::new();
    };
    let FeatureOp::Dress { size, .. } = &f.op else { return Vec::new() };
    let sizes: Vec<String> = match &size.kind {
        ExprKind::Num { value, unit } if *value > 0.0 => {
            let unit = unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
            // The largest size the refusal says fits ("just under N mm"), a step below it,
            // before the fixed ladder.
            let most = [d.fix.as_deref().unwrap_or(""), d.message.as_str()]
                .iter()
                .find_map(|t| t.split_once("just under ").and_then(|(_, r)| r.split_once(" mm")).and_then(|(n, _)| n.parse::<f64>().ok()))
                .map(|n| ((n * 20.0).ceil() - 1.0) / 20.0);
            let mut x: Vec<f64> = most.into_iter().chain([0.75, 0.5, 0.3].iter().map(|k| (value * k * 20.0).round() / 20.0)).filter(|x| *x > 0.0 && *x < *value).collect();
            // Largest first: the first that builds is the largest that does.
            x.sort_by(|a, c| c.total_cmp(a));
            let mut v: Vec<String> = x.into_iter().map(|x| format!("{}{unit}", ploceus_lang::units::trim(x))).collect();
            v.dedup();
            v
        }
        ExprKind::Range { .. } => Vec::new(),
        _ if !matches!(&size.kind, ExprKind::Words(_)) && !is_word(size) => ["0.75", "0.5", "0.3"].iter().map(|k| format!("({}) * {k}", &src[size.span.start as usize..size.span.end as usize])).collect(),
        _ => Vec::new(),
    };
    sizes
        .into_iter()
        .map(|s| {
            let line = format!("{}{}{}", &src[f.span.start as usize..size.span.start as usize], s, &src[size.span.end as usize..f.span.end as usize]);
            let new = format!("{}{}{}", &src[..f.span.start as usize], line, &src[f.span.end as usize..]);
            Candidate { diag: i, snippet: None, src: new, shown: line, size: Some(s), repair: None }
        })
        .collect()
}

/// A polygon corner refused a radius because a `spline(…)` run is beside it (E0341): the same
/// line with that point listed inside the run, without its radius, so the outline runs through
/// it smoothly.
fn smooth_point(i: usize, d: &ploceus_lang::Diag, src: &str, file: &File) -> Vec<Candidate> {
    if d.code != "E0341" || !d.message.contains("next to a smooth run") {
        return Vec::new();
    }
    let Some(n) = d.message.split_once("the corner at point ").and_then(|(_, r)| r.split(' ').next()).and_then(|t| t.parse::<usize>().ok()) else { return Vec::new() };
    let Some((part, feat)) = d.path.as_deref().and_then(|p| p.split_once('.')) else { return Vec::new() };
    let Some(f) = file.items.iter().find_map(|it| match it {
        Item::Part(p) if p.name.name == part => p.features.iter().find(|f| f.name.name == feat),
        _ => None,
    }) else {
        return Vec::new();
    };
    let FeatureOp::Shape { shape, .. } = &f.op else { return Vec::new() };
    // The polygon refused: the call the problem points at.
    fn find(e: &Expr, at: Span) -> Option<&Expr> {
        if e.span == at && matches!(&e.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if n == "polygon")) {
            return Some(e);
        }
        match &e.kind {
            ExprKind::Call { callee, args } => find(callee, at).or_else(|| args.iter().find_map(|a| find(&a.value, at))),
            ExprKind::Field { base, .. } | ExprKind::Neg(base) => find(base, at),
            ExprKind::Binary { lhs, rhs, .. } => find(lhs, at).or_else(|| find(rhs, at)),
            ExprKind::List(xs) => xs.iter().find_map(|x| find(x, at)),
            _ => None,
        }
    }
    let Some(call) = find(shape, d.span) else { return Vec::new() };
    let ExprKind::Call { args, .. } = &call.kind else { return Vec::new() };
    let text = |e: &Expr| &src[e.span.start as usize..e.span.end as usize];
    let run = |e: &Expr| matches!(&e.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if n == "spline"));
    let pos: Vec<&Expr> = args.iter().filter(|a| a.name.is_none()).map(|a| &a.value).collect();
    // Point `n`, counting the points of each run, as the outline counts them.
    let mut k = 0;
    let mut at = None;
    for (ix, e) in pos.iter().enumerate() {
        let here = match &e.kind {
            ExprKind::Call { args, .. } if run(e) => args.len(),
            _ => 1,
        };
        if n > k && n <= k + here {
            at = (!run(e)).then_some(ix);
            break;
        }
        k += here;
    }
    let Some(ix) = at else { return Vec::new() };
    let ExprKind::List(xy) = &pos[ix].kind else { return Vec::new() };
    if xy.len() < 2 {
        return Vec::new();
    }
    let point = format!("[{}, {}]", text(&xy[0]), text(&xy[1]));
    let m = pos.len();
    let (prev, next) = ((ix + m - 1) % m, (ix + 1) % m);
    let run_args = |e: &Expr| -> Vec<String> {
        match &e.kind {
            ExprKind::Call { args, .. } => args.iter().map(|a| text(&a.value).to_string()).collect(),
            _ => Vec::new(),
        }
    };
    // Into the run after it (at the run's start), else the run before it (at its end).
    let mut items: Vec<Option<String>> = pos.iter().map(|e| Some(text(e).to_string())).collect();
    if run(pos[next]) {
        let mut a = run_args(pos[next]);
        a.insert(0, point);
        items[next] = Some(format!("spline({})", a.join(", ")));
    } else if run(pos[prev]) {
        let mut a = run_args(pos[prev]);
        a.push(point);
        items[prev] = Some(format!("spline({})", a.join(", ")));
    } else {
        return Vec::new();
    }
    items[ix] = None;
    let named: Vec<String> = args.iter().filter_map(|a| a.name.as_ref().map(|nm| format!("{}: {}", nm.name, text(&a.value)))).collect();
    let all: Vec<String> = items.into_iter().flatten().chain(named).collect();
    let new_call = format!("polygon({})", all.join(", "));
    let (c0, c1) = (call.span.start as usize, call.span.end as usize);
    let line = format!("{}{}{}", &src[f.span.start as usize..c0], new_call, &src[c1..f.span.end as usize]);
    let new = format!("{}{}{}", &src[..f.span.start as usize], line, &src[f.span.end as usize..]);
    vec![Candidate { diag: i, snippet: None, src: new, shown: line, size: None, repair: Some(format!("point {n} listed inside the smooth run beside it, so the outline runs through it smoothly")) }]
}

/// A blend refused where an earlier one left a face narrow at a corner (E0520), whose own pick
/// names that earlier one (`edges(ledge.top, [ledge, vert])`): that takes in the short inside
/// edge at the foot of the corner `vert` rounded, without the wall's foot it runs on into. The
/// same line with the wall picked too, so the foot is rounded whole; or else without `vert`.
fn whole_foot(i: usize, d: &ploceus_lang::Diag, src: &str, file: &File) -> Vec<Candidate> {
    let Some((head, _)) = d.message.split_once("` already cut into ").filter(|_| d.code == "E0520") else { return Vec::new() };
    let Some(earlier) = head.rsplit('`').next() else { return Vec::new() };
    let Some((part, feat)) = d.path.as_deref().and_then(|p| p.split_once('.')) else { return Vec::new() };
    let Some(p) = file.items.iter().find_map(|it| match it {
        Item::Part(p) if p.name.name == part => Some(p),
        _ => None,
    }) else {
        return Vec::new();
    };
    let op = |name: &str| p.features.iter().find(|f| f.name.name == name).and_then(|f| if let FeatureOp::Dress { edges, .. } = &f.op { Some((f, edges)) } else { None });
    let (Some((f, edges)), Some((_, before))) = (op(feat), op(earlier)) else { return Vec::new() };
    /// Every `edges(face, those)` in `e`: the second argument.
    fn picks<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
        match &e.kind {
            ExprKind::Call { callee, args } if matches!(&callee.kind, ExprKind::Name(n) if n == "edges") && args.len() == 2 => out.push(&args[1].value),
            ExprKind::List(xs) => xs.iter().for_each(|x| picks(x, out)),
            _ => {}
        }
    }
    /// The features an expression names.
    fn named<'a>(e: &'a Expr, out: &mut Vec<&'a str>) {
        match &e.kind {
            ExprKind::Name(n) => out.push(n),
            ExprKind::Field { base, .. } => named(base, out),
            ExprKind::Call { callee, args } => {
                named(callee, out);
                args.iter().for_each(|a| named(&a.value, out));
            }
            ExprKind::List(xs) => xs.iter().for_each(|x| named(x, out)),
            _ => {}
        }
    }
    let text = |e: &Expr| &src[e.span.start as usize..e.span.end as usize];
    let mut walls = Vec::new();
    named(before, &mut walls);
    walls.retain(|w| p.features.iter().any(|g| g.name.name == *w && matches!(g.op, FeatureOp::Shape { .. })));
    walls.dedup();
    let mut found = Vec::new();
    picks(edges, &mut found);
    let mut out = Vec::new();
    for those in found {
        let items: Vec<&str> = match &those.kind {
            ExprKind::List(xs) => xs.iter().map(text).collect(),
            _ => vec![text(those)],
        };
        if !items.contains(&earlier) {
            continue;
        }
        let mut with = |list: Vec<&str>, what: String| {
            let line = format!("{}[{}]{}", &src[f.span.start as usize..those.span.start as usize], list.join(", "), &src[those.span.end as usize..f.span.end as usize]);
            let new = format!("{}{line}{}", &src[..f.span.start as usize], &src[f.span.end as usize..]);
            out.push(Candidate { diag: i, snippet: None, src: new, shown: line, size: None, repair: Some(what) });
        };
        for w in walls.iter().filter(|w| !items.contains(*w)) {
            with(items.iter().copied().chain([*w]).collect(), format!("`{earlier}` there also picks the inside edge at the foot of the corner it rounded; with `{w}` the foot of the wall is rounded too, all along"));
        }
        let rest: Vec<&str> = items.iter().copied().filter(|x| *x != earlier).collect();
        if !rest.is_empty() {
            with(rest, format!("`{earlier}` there also picks the inside edge at the foot of the corner it rounded; without it that, and the edges round `{earlier}`'s other corners, stay sharp"));
        }
    }
    out
}

/// `full` and other word sizes.
fn is_word(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Name(n) if n == "full")
}

/// How a trial went.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Builds,
    DoesNot,
    NotCured,
    /// It cures this, but brings a problem that was not there (a check that now fails, a new
    /// kind of warning): what.
    NewProblem(String),
    /// It cures this, and the line then gets further and is refused for something else that
    /// was hidden behind it (`shell body.topp wal`: put `wall` right, then `topp` is
    /// refused): what. The fix is right; the next problem is the next fix.
    Reveals(String),
    NotTried,
}

/// Whether `trial` cures diagnostic `d` of `before`: nothing new is refused, and that problem
/// (its code where it was) is gone, or one fewer of them.
pub fn cures(before: &Model, d: &ploceus_lang::Diag, trial: &Model) -> bool {
    outcome(before, d, trial) == Outcome::Builds
}

/// How a trial build went for diagnostic `d` of `before` (built from `src`), the trial built
/// from `trial_src`: as [`outcome`], but a fix that clears its problem and only lets the same
/// line get further, to a refusal hidden behind it, is [`Outcome::Reveals`], not "does not build".
pub fn outcome_at(before: &Model, d: &ploceus_lang::Diag, src: &str, trial: &Model, trial_src: &str) -> Outcome {
    let o = outcome(before, d, trial);
    if o != Outcome::DoesNot {
        return o;
    }
    let line = |s: &str, at: u32| s.get(..at as usize).map(|p| p.matches('\n').count());
    let Some(here) = line(src, d.span.start) else { return o };
    let is_err = |x: &&ploceus_lang::Diag| x.severity == Severity::Error;
    let known = |x: &ploceus_lang::Diag| before.diags.iter().any(|b| b.severity == Severity::Error && b.code == x.code && b.path == x.path && b.message == x.message);
    let gone = !trial.diags.iter().filter(is_err).any(|x| x.code == d.code && x.path == d.path && x.message == d.message);
    let new: Vec<&ploceus_lang::Diag> = trial.diags.iter().filter(is_err).filter(|x| !known(x)).collect();
    let old = trial.diags.iter().filter(is_err).count() - new.len();
    let before_errs = before.diags.iter().filter(is_err).count();
    // Same-line refusals only, in this file, and every other refusal was there before.
    let same_line = !new.is_empty() && new.iter().all(|x| trial.sources.file_of(x.span).is_none() && line(trial_src, x.span.start) == Some(here) && !(x.code == d.code && x.path == d.path));
    if gone && same_line && old < before_errs {
        let what: Vec<String> = new.iter().map(|x| format!("{} refuses {}", x.code, x.message.split(':').next().unwrap_or(&x.message).trim())).collect();
        return Outcome::Reveals(what.join("; "));
    }
    o
}

/// How a trial build went for diagnostic `d` of `before`.
pub fn outcome(before: &Model, d: &ploceus_lang::Diag, trial: &Model) -> Outcome {
    let same = |m: &Model| m.diags.iter().filter(|x| x.code == d.code && x.path == d.path && x.severity == d.severity).count();
    let errs = |m: &Model| m.diags.iter().filter(|x| x.severity == Severity::Error).count();
    let fewer_errors = if d.severity == Severity::Error { errs(trial) < errs(before) } else { errs(trial) <= errs(before) };
    // No refusal of a kind that was not there before.
    let new_kind = trial.diags.iter().filter(|x| x.severity == Severity::Error).any(|x| !before.diags.iter().any(|b| b.severity == Severity::Error && b.code == x.code && b.path == x.path));
    if !fewer_errors && d.severity == Severity::Error || new_kind || errs(trial) > errs(before) {
        Outcome::DoesNot
    } else if fewer_errors && same(trial) < same(before) {
        // Nothing new goes wrong: no check fails that did not, no new kind of warning.
        let failed = trial.checks.iter().find(|c| c.pass == Some(false) && !before.checks.iter().any(|b| b.text == c.text && b.pass == Some(false)));
        let warned = trial.diags.iter().find(|x| x.severity == Severity::Warning && !before.diags.iter().any(|b| b.code == x.code && b.path == x.path));
        // A refused feature that now builds may bring warnings of its own: still a cure.
        let warned = warned.filter(|_| d.severity != Severity::Error);
        match (failed, warned) {
            (Some(c), _) => Outcome::NewProblem(format!("the check fails here ({})", c.text)),
            (None, Some(w)) => Outcome::NewProblem(format!("{}{} warns", w.code, w.path.as_deref().map_or(String::new(), |p| format!(" on {p}")))),
            (None, None) => Outcome::Builds,
        }
    } else {
        Outcome::NotCured
    }
}

/// Build each candidate (in parallel, until `budget` runs out) and say how each went. Of smaller
/// sizes only the largest that builds is told: those below it are not waited for, and left
/// `NotTried`.
pub fn trial(model: &Model, src: &str, cands: &[Candidate], dir: Option<&Path>, budget: Duration) -> Vec<Outcome> {
    let mut out = vec![Outcome::NotTried; cands.len()];
    if cands.is_empty() {
        return out;
    }
    let t0 = Instant::now();
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4).min(cands.len());
    let queue = std::sync::Arc::new(std::sync::Mutex::new((0..cands.len()).collect::<std::collections::VecDeque<usize>>()));
    let srcs: std::sync::Arc<Vec<String>> = std::sync::Arc::new(cands.iter().map(|c| c.src.clone()).collect());
    let dir: Option<PathBuf> = dir.map(Path::to_path_buf);
    let deadline = t0 + budget;
    let (tx, rx) = mpsc::channel::<(usize, Option<Model>)>();
    // The candidates whose answer nobody will read (`smaller` lists the largest size first).
    let moot: std::sync::Arc<Vec<AtomicBool>> = std::sync::Arc::new(cands.iter().map(|_| AtomicBool::new(false)).collect());
    let mut open: Vec<bool> = vec![true; cands.len()];
    for _ in 0..workers {
        let (queue, srcs, dir, tx, moot) = (queue.clone(), srcs.clone(), dir.clone(), tx.clone(), moot.clone());
        // Detached: a trial still running at the deadline finishes on its own (its parts land
        // in the cache) while the digest goes out without it.
        std::thread::spawn(move || {
            loop {
                if Instant::now() >= deadline {
                    break;
                }
                let Some(k) = queue.lock().ok().and_then(|mut q| q.pop_front()) else { break };
                if moot[k].load(Ordering::Relaxed) {
                    continue;
                }
                let m = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::asked::with(crate::asked::Run::known(), || crate::evaluate_in(&srcs[k], dir.as_deref())))).ok();
                if tx.send((k, m)).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    while open.contains(&true) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(left) {
            Ok((k, _)) if !open[k] => {}
            Ok((k, m)) => {
                open[k] = false;
                let d = &model.diags[cands[k].diag];
                out[k] = match m {
                    Some(m) => outcome_at(model, d, src, &m, &cands[k].src),
                    None => Outcome::DoesNot,
                };
                if cands[k].size.is_some() && out[k] == Outcome::Builds {
                    for j in (k + 1..cands.len()).filter(|&j| cands[j].diag == cands[k].diag && cands[j].size.is_some()) {
                        moot[j].store(true, Ordering::Relaxed);
                        (open[j], out[j]) = (false, Outcome::NotTried);
                    }
                }
            }
            Err(_) => break,
        }
    }
    out
}

/// Try every code fix the model's problems offer, and say in each fix line how it went (see the
/// module notes). The source is `src` (the design's own file), in folder `dir`.
pub fn verify(model: &mut Model, src: &str, dir: Option<&Path>, budget: Duration) {
    if budget.is_zero() {
        return;
    }
    if !model.diags.iter().any(|d| d.fix.is_some() || SIZED.contains(&d.code)) {
        return;
    }
    let cands = candidates(model, src);
    if cands.is_empty() {
        return;
    }
    crate::progress::finished(model);
    let _doing = ploceus_kernel::times::doing(|| "trying out the fixes".into());
    let outcomes = trial(model, src, &cands, dir, budget);
    // Marks to put into each fix text: (position, text), applied from the end.
    let mut marks: Vec<Vec<(usize, String)>> = vec![Vec::new(); model.diags.len()];
    // Smaller sizes: the largest that builds leads the fix.
    let mut sized: Vec<Vec<(String, String, Outcome)>> = vec![Vec::new(); model.diags.len()];
    // Other repairs made here: what each changes, the line, how it went.
    let mut rewrites: Vec<Vec<(String, String, Outcome)>> = vec![Vec::new(); model.diags.len()];
    for (c, o) in cands.iter().zip(&outcomes) {
        match c.snippet {
            Some((_, b)) => marks[c.diag].push((
                b,
                match o {
                    Outcome::Builds => BUILDS.to_string(),
                    Outcome::DoesNot => DOES_NOT.to_string(),
                    Outcome::NotCured => NOT_CURED.to_string(),
                    Outcome::NotTried => NOT_TRIED.to_string(),
                    Outcome::NewProblem(w) => format!("{NEW_PROBLEM_START}{w}{NEW_PROBLEM_END}"),
                    Outcome::Reveals(w) => format!("{REVEALS_START}{w}{REVEALS_END}"),
                },
            )),
            None if c.repair.is_some() => rewrites[c.diag].push((c.repair.clone().unwrap_or_default(), c.shown.clone(), o.clone())),
            None => sized[c.diag].push((c.size.clone().unwrap_or_default(), c.shown.clone(), o.clone())),
        }
    }
    for (i, d) in model.diags.iter_mut().enumerate() {
        let mut fix = d.fix.clone().unwrap_or_default();
        let mut ms = std::mem::take(&mut marks[i]);
        ms.sort_by_key(|m| std::cmp::Reverse(m.0));
        ms.dedup_by_key(|m| m.0);
        // (What made it built it and looked, and says so.)
        if fix.contains("(built and checked") {
            ms.retain(|m| m.1 != NOT_TRIED);
        }
        for (at, m) in ms {
            fix.insert_str(at, &m);
        }
        let s = &sized[i];
        if !s.is_empty() {
            let all: Vec<&str> = s.iter().map(|x| x.0.as_str()).collect();
            if let Some((size, line, _)) = s.iter().find(|x| x.2 == Outcome::Builds) {
                let lead = format!("`{line}`{BUILDS}: the largest of {} that does", all.join(", "));
                // The edges are right and the size is not: said first, or the edges are chosen again.
                if d.code == "E0904" && d.message.contains("not built yet") {
                    d.message = format!("too large for these edges, where {size} builds: {}", d.message);
                }
                // Both blends made in one line, building, keeps the size asked for: it leads.
                let whole = fix.find(BOTH_LINES).is_some_and(|at| offered(&fix[at..]).len() == 1);
                fix = if fix.is_empty() {
                    lead
                } else if let Some((outline, _)) = fix.split_once(crate::part::FOR_ALL) {
                    format!("{outline}. For all of them: {lead}")
                } else if whole {
                    format!("{fix}. Or, smaller: {lead}")
                } else {
                    format!("{lead}. Or: {fix}")
                };
            } else if s.iter().all(|x| x.2 != Outcome::NotTried) {
                let said = format!("smaller sizes tried ({}) do not build either", all.join(", "));
                fix = if fix.is_empty() { said } else { format!("{fix} ({said})") };
            }
        }
        // A repair that builds leads, with what it changes; one that does not is not offered.
        if let Some((what, line, _)) = rewrites[i].iter().find(|x| x.2 == Outcome::Builds) {
            fix = if fix.is_empty() { format!("`{line}`{BUILDS}: {what}") } else { format!("`{line}`{BUILDS}: {what}. Or: {fix}") };
        }
        if !fix.is_empty() {
            d.fix = Some(fix);
        }
    }
}

/// The code fixes a fix line offers as tried and building: each snippet followed by
/// [`BUILDS`]. Used by the tests that check them.
pub fn offered(fix: &str) -> Vec<String> {
    snippets(fix).into_iter().filter(|(_, b)| fix[*b..].starts_with(BUILDS)).map(|(a, b)| fix[a + 1..b - 1].to_string()).collect()
}

/// Every snippet of `d`'s fix that is code this module can apply to `src` and carries no verdict:
/// after `verify`, there is none.
pub fn unmarked(d: &ploceus_lang::Diag, src: &str) -> Vec<String> {
    let Some(fix) = d.fix.as_deref() else { return Vec::new() };
    let (file, pd) = ploceus_lang::parser::parse(src);
    snippets(fix)
        .into_iter()
        .filter(|(a, b)| {
            let code = &fix[a + 1..b - 1];
            !is_pattern(code)
                && ![BUILDS, DOES_NOT, NOT_CURED, NOT_TRIED, NEW_PROBLEM_START, REVEALS_START].iter().any(|m| fix[*b..].starts_with(m))
                // (Tried where the fix was made.)
                && !fix[*b..].contains("(built and checked")
                && apply_snippet(code, &fix[..*a], d, src, &file, pd.is_empty()).is_some_and(|n| n != src)
        })
        .map(|(a, b)| fix[a + 1..b - 1].to_string())
        .collect()
}

/// For a tried fix (in `verify`'s output), the source with it applied; `None` when its code is
/// not one this module knows where to put.
pub fn apply_offered(model: &Model, d: &ploceus_lang::Diag, src: &str, code: &str) -> Option<String> {
    let (file, pd) = ploceus_lang::parser::parse(src);
    let fix = d.fix.as_deref()?;
    let (a, _) = snippets(fix).into_iter().find(|(a, b)| &fix[a + 1..b - 1] == code)?;
    // A repair line made here replaces its own feature.
    if let Some((part, feat)) = d.path.as_deref().and_then(|p| p.split_once('.'))
        && code.starts_with(&format!("{feat} ="))
        && let Some(f) = file.items.iter().find_map(|it| match it {
            Item::Part(p) if p.name.name == part => p.features.iter().find(|f| f.name.name == feat),
            _ => None,
        })
    {
        let _ = model;
        return Some(format!("{}{}{}", &src[..f.span.start as usize], code, &src[f.span.end as usize..]));
    }
    apply_snippet(code, &fix[..a], d, src, &file, pd.is_empty())
}

/// A span's text, for messages.
pub fn text_at(src: &str, s: Span) -> &str {
    src.get(s.start as usize..s.end as usize).unwrap_or("")
}
