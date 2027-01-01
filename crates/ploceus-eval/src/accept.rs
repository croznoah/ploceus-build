//! `accept W0752 platform.track "pin slides here; print with supports"`: a warning the designer
//! weighed and keeps, with the reason.
//!
//! Applied once the build is done: each warning an `accept` line matches (its code, and its part
//! or `part.feature` when the line names one) leaves the problems and the warning count, and is
//! listed as a note marked accepted with the reason (`N0590`): never hidden, only not counted. An
//! `accept` that matches nothing this build reports is itself a warning (`W0591`), so a stale one
//! cannot linger after its warning is gone. Errors are never accepted (`W0592`): the feature was
//! not built.

use crate::{Model, Note};
use ploceus_lang::ast::Item;
use ploceus_lang::diag::suggest;
use ploceus_lang::{Diag, Severity};

/// A warning taken out of the count by an `accept` line.
#[derive(Clone, Debug, PartialEq)]
pub struct Accepted {
    pub diag: Diag,
    pub reason: String,
}

/// Does an `accept` line's path (`platform` or `platform.track`) name a warning? Its path is
/// the part or `part.feature` written, or within it; or the warning is on that part and names
/// that feature in its message (`` `track.side(-z)` ``).
fn covers(want: Option<&str>, d: &Diag) -> bool {
    let Some(w) = want else { return true };
    let Some(g) = d.path.as_deref() else {
        // A warning about several parts (W0520) sits at none of them: it is named by any, or by
        // the feature it names.
        // (`accept W0520 screw.shank`, where it says only which two parts they are.)
        let of = w.split('.').next().unwrap_or(w);
        // (`accept W0533 band.root1`, said of `root1`.)
        let feat = w.split_once('.').map(|(_, f)| format!("`{f}`"));
        return d.message.lines().next().is_some_and(|l| l.contains(&format!("`{w}`")) || of != w && d.code == "W0520" && l.contains(&format!("`{of}`")) || d.code != "W0520" && feat.is_some_and(|f| l.starts_with(&f)));
    };
    // (`ruler.num`: every `num[i]` of a loop, `num1` to `num16`.)
    if g == w || g.strip_prefix(w).is_some_and(|r| r.starts_with('.') || w.contains('.') && r.chars().all(|c| c.is_ascii_digit())) {
        return true;
    }
    let Some((part, feat)) = w.split_once('.') else { return false };
    g == part
        && [format!("`{feat}"), format!("`{w}")].iter().any(|f| d.message.match_indices(f.as_str()).any(|(i, m)| d.message[i + m.len()..].starts_with(['`', '.', '[', '('])))
}

/// The parts a W0570 says are run into, each once.
pub(crate) fn ran_into(msg: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, m) in msg.match_indices("runs into `") {
        if let Some(name) = msg[i + m.len()..].split('`').next().map(|n| n.split(" (").next().unwrap_or(n).to_string())
            && !out.contains(&name)
        {
            out.push(name);
        }
    }
    out
}

/// What a W0570 says of runs into other things than the soft part (each run begins with what
/// moves, or `also`), as a warning of its own: how a pad hits the frame is not for the spring
/// beside it to excuse.
fn hard_runs(d: &Diag, named: &str, within: &str) -> Option<(Diag, Diag)> {
    let msg = d.message.split(" (").last().filter(|t| t.ends_with(" collisions over its range, each listed)")).map_or(d.message.as_str(), |t| d.message[..d.message.len() - t.len() - 2].trim_end());
    if d.code != "W0570" || msg.starts_with(named) {
        return None;
    }
    let mover = msg.split('`').nth(1)?;
    let mut runs: Vec<String> = Vec::new();
    for (i, r) in msg.split("; also ").enumerate() {
        runs.push(match r {
            r if i == 0 => r.to_string(),
            r if r.starts_with("runs into `") => format!("`{mover}` {r}"),
            r => r.to_string(),
        });
    }
    let (soft, hard): (Vec<String>, Vec<String>) = runs.into_iter().partition(|r| r.contains(named) || r.contains(within));
    if soft.is_empty() || hard.is_empty() {
        return None;
    }
    let with = |v: Vec<String>| Diag { message: v.join("; "), ..d.clone() };
    Some((with(soft), with(hard)))
}

/// Whether a reason names a part, as a word of its own.
fn reason_names(reason: &str, part: &str) -> bool {
    reason.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == part)
}

/// `part tube reference soft { … }`.
pub(crate) fn is_soft(it: &Item) -> bool {
    matches!(it, Item::Part(p) if p.modifiers.iter().any(|(k, _)| k.name == "soft"))
}

/// The design's parts marked `soft`: what they are pushed into, they give way to.
pub(crate) fn soft_parts(file: &ploceus_lang::ast::File) -> Vec<&str> {
    file.items.iter().filter(|i| is_soft(i)).filter_map(|i| if let Item::Part(p) = i { Some(p.name.name.as_str()) } else { None }).collect()
}

/// Apply the `accept` lines of `items` (the design's and the files it includes) to `model`.
/// `stale`: say when an `accept` matches nothing (not in a variant's build, where a warning the
/// design has may rightly be absent).
pub fn apply<'a>(items: impl IntoIterator<Item = &'a Item>, model: &mut Model, stale: bool) {
    let mut new = Vec::new();
    for it in items {
        // `part tube reference soft`: what presses into it squeezes it, which is what it is for.
        if is_soft(it)
            && let Item::Part(p) = it
        {
            let named = format!("`{}`", p.name.name);
            let within = format!("`{}.", p.name.name);
            for d in std::mem::take(&mut model.diags) {
                if matches!(d.code, "W0520" | "W0570") && (d.message.contains(&named) || d.message.contains(&within)) {
                    let d = match hard_runs(&d, &named, &within) {
                        Some((soft, hard)) => {
                            model.diags.push(hard);
                            soft
                        }
                        None => d,
                    };
                    model.notes.push(Note::new("N0593", format!("{named} is soft and gives way: {}", d.message.lines().next().unwrap_or(""))));
                    model.accepted.push(Accepted { diag: d, reason: format!("{named} is soft") });
                } else {
                    model.diags.push(d);
                }
            }
        }
        let Item::Accept { code, path, reason, .. } = it else { continue };
        // `w0752` is `W0752`: the digest writes codes in capitals.
        let upper = code.name.to_ascii_uppercase();
        let c = upper.as_str();
        let line = format!("accept {c}{}", path.as_ref().map(|p| format!(" {}", p.name)).unwrap_or_default());
        if !c.starts_with('W') {
            let what = match c.chars().next() {
                Some('E') => "an error means the feature was not built, so it cannot be accepted; fix the error (its own fix line says how)",
                Some('N') | Some('C') => "notes and checks are not counted as problems, so there is nothing to accept",
                _ => "only a warning (a `W` code, as in `warning[W0752]`) can be accepted",
            };
            new.push(Diag::warning("W0592", format!("`{line}`: {what}"), code.span).fix("remove this `accept` line"));
            continue;
        }
        let want = path.as_ref().map(|p| p.name.as_str());
        // One reason does not cover running into two different parts: a click bump accepted
        // must not hide the collision that a later change brings.
        if c == "W0570"
            && let Some(w) = want
            && let Some(others) = model.diags.iter().filter(|d| d.code == c && covers(want, d)).map(|d| ran_into(&d.message)).find(|o| o.len() > 1)
            && !others.iter().any(|o| o == w)
        {
            let of = w.split('.').next().unwrap_or(w);
            let asked: Vec<String> = others.iter().filter(|o| reason_names(reason, o)).cloned().collect();
            if asked.len() < others.len() {
                new.push(
                    Diag::warning("W0593", format!("`{line}` would accept `{of}` running into {}, for one reason", others.iter().map(|o| format!("`{o}`")).collect::<Vec<_>>().join(" and ")), code.span)
                        .fix(format!("fix the ones that are not meant, or name every one of them in the reason: `{line} \"clicks over {}\"`", others.join(", "))),
                );
                continue;
            }
        }
        let (hit, keep): (Vec<Diag>, Vec<Diag>) =
            std::mem::take(&mut model.diags).into_iter().partition(|d| d.severity == Severity::Warning && d.code == c && covers(want, d));
        model.diags = keep;
        // (Parts that are alike are warned of once, under the first: a line for each of them is fine.)
        let alike = |g: &str| want.is_some_and(|w| {
            let base = |s: &str| s.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
            w != base(w) && g != base(g) && base(w) == base(g)
        });
        let before = model.accepted.iter().any(|a| a.diag.code == c && (covers(want, &a.diag) || a.diag.path.as_deref().is_some_and(alike) || a.diag.path.is_none() && a.diag.message.split('`').skip(1).step_by(2).take(2).any(alike)));
        if hit.is_empty() && !before {
            // A build with errors is partial: the warning may be behind the error.
            if !stale || model.errors() > 0 {
                continue;
            }
            let d = unmatched(model, c, &line, code.span, path.as_ref());
            // A real code this build does not report: the warning is gone, which is no problem
            // of the design's.
            let elsewhere = path.is_some() && model.diags.iter().map(|d| d.code).chain(model.accepted.iter().map(|a| a.diag.code)).any(|x| x == c);
            if !elsewhere && crate::codes::CODES.iter().any(|x| x.0 == c) {
                model.notes.push(Note::new("N0591", format!("`{line}` is no longer needed: this build has no such warning")));
            } else {
                new.push(d);
            }
            continue;
        }
        for d in hit {
            let at = d.path.as_deref().map(|p| format!(" `{p}`")).unwrap_or_default();
            let first = d.message.lines().next().unwrap_or("");
            model.notes.push(Note::new("N0590", format!("accepted {}{at} (\"{reason}\"): {first}", d.code)));
            model.accepted.push(Accepted { diag: d, reason: reason.clone() });
        }
    }
    model.diags.extend(new);
    // A joint that runs into nothing but what is soft has no W0570 to look at any more.
    let Model { notes, diags, accepted, .. } = model;
    for n in notes.iter_mut().filter(|n| n.code == "N0300" && n.text.ends_with(": see W0570")) {
        let Some(part) = n.text.strip_prefix("motion: `").and_then(|t| t.split('`').next()) else { continue };
        let of = |d: &Diag| d.code == "W0570" && d.path.as_deref() == Some(part);
        if !diags.iter().any(of) && accepted.iter().any(|a| of(&a.diag) && a.reason.ends_with(" is soft")) {
            n.text = format!("{}: runs into nothing but what is soft (N0593)", n.text.trim_end_matches(": see W0570"));
        }
    }
}

/// The warning for an `accept` line that matches no warning of this build, saying what it
/// could have meant.
fn unmatched(model: &Model, code: &str, line: &str, code_span: ploceus_lang::Span, path: Option<&ploceus_lang::ast::Ident>) -> Diag {
    // The warnings reported, and those an earlier `accept` line took.
    let warns: Vec<&Diag> = model.diags.iter().filter(|d| d.severity == Severity::Warning).chain(model.accepted.iter().map(|a| &a.diag)).collect();
    let listed = || {
        let mut l: Vec<String> = warns.iter().map(|d| format!("{}{}", d.code, d.path.as_deref().map(|p| format!(" {p}")).unwrap_or_default())).collect();
        l.sort();
        l.dedup();
        if l.is_empty() { "this build reports no warnings".to_string() } else { format!("the warnings this build reports: {}", l.join(", ")) }
    };
    let mut same: Vec<&str> = warns.iter().filter(|d| d.code == code).filter_map(|d| d.path.as_deref()).collect();
    same.sort();
    same.dedup();
    let msg = format!("`{line}` matches no warning this build reports, so it accepts nothing");
    if let (Some(p), false) = (path, same.is_empty()) {
        // The code is reported, at another part or feature.
        let d = Diag::warning("W0591", format!("{msg}: {code} is reported at {}", same.join(", ")), p.span);
        return match suggest(&p.name, same.iter().copied()) {
            Some(s) => d.fix(format!("did you mean `{s}`?")),
            None => d.fix(format!("name where the warning is (one of: {}), or remove this line", same.join(", "))),
        };
    }
    let codes: Vec<&str> = warns.iter().map(|d| d.code).collect();
    let d = Diag::warning("W0591", format!("{msg} ({})", listed()), code_span);
    match suggest(code, codes.iter().copied()) {
        Some(s) if s != code => d.fix(format!("did you mean `{s}`?")),
        _ => d.fix("remove this line: the warning it accepted is gone (or name a warning the build reports now)"),
    }
}
