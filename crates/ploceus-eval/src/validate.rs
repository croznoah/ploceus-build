//! Every build validates every part it made: closed, manifold, oriented, not inside out, no
//! faces passing through each other, no slivers under tolerance (see
//! `ploceus_kernel::validate`). Each problem is reported at the line of the feature whose faces
//! it is about (the latest such feature in the part), with what to change. Also the refusal
//! for a feature line that ran out of its time budget (hang protection).

use crate::reads::Fp;
use crate::{Ev, Status};
use ploceus_kernel::validate::{Kind, Problem};
use ploceus_lang::ast::{File, Item};
use ploceus_lang::{Diag, Span};

thread_local! {
    /// A line of the build on this thread ran out of time (nothing of it is cached).
    static TIMED_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn timed_out() -> bool {
    TIMED_OUT.with(|t| t.get())
}

/// A line that ran out of time on a worker thread is taken into the build on this one.
pub(crate) fn set_timed_out() {
    TIMED_OUT.with(|t| t.set(true));
}

/// At the start of a build.
pub(crate) fn reset() {
    TIMED_OUT.with(|t| t.set(false));
}

/// E0597: a line that ran out of its time budget, refused as a whole.
pub(crate) fn over_budget(name: &str, stop: &ploceus_kernel::budget::Stop, span: Span) -> Diag {
    TIMED_OUT.with(|t| t.set(true));
    Diag::error(
        "E0597",
        format!(
            "`{name}` stopped after {}, its time budget ({}), while {}: it was not built (the part is as it was before this line)",
            ploceus_kernel::budget::span(stop.elapsed),
            ploceus_kernel::budget::span(stop.limit),
            stop.stage
        ),
        span,
    )
    .fix("give it less to do: fewer edges or copies, a larger size where faces nearly touch, or split it into several lines (PLOCEUS_FEATURE_BUDGET_S raises the budget)")
}

/// Validate every part's finished body and report what is wrong (E0598 errors, W0598 slivers).
pub(crate) fn parts(ev: &mut Ev, file: &File) {
    let t0 = std::time::Instant::now();
    let todo: Vec<usize> = (0..ev.parts.len()).filter(|&i| ev.parts[i].body.is_some()).collect();
    let found = crate::cache::memo_all(&todo, |&i| Fp::new("valid").key(ev.parts.body(i)).end(), |&i| ploceus_kernel::validate(ev.parts[i].body.as_ref().unwrap()));
    if std::env::var_os("PLOCEUS_PROF").is_some() {
        eprintln!("validate {:?}", t0.elapsed());
    }
    let mut diags = Vec::new();
    for (&i, v) in todo.iter().zip(found) {
        if v.is_clean() {
            continue;
        }
        let pm = &ev.parts[i];
        let order: Vec<&str> = pm.features.iter().filter(|f| f.status == Status::Ok).map(|f| f.name.as_str()).collect();
        // The feature a problem is blamed on: the latest line whose faces it is about.
        let blame = |p: &Problem| -> Option<String> { order.iter().rev().find(|n| p.faces.iter().any(|t| t.feature == **n)).map(|n| n.to_string()) };
        // One report per feature and kind, the first problem in words, the rest counted.
        let mut groups: Vec<((Option<String>, Kind), Vec<&Problem>)> = Vec::new();
        // (A hair of an edge between two faces one line made, a round's either side of a corner: no
        // two sizes of the design nearly agree there, and there is nothing in it to change.)
        let own = |p: &Problem| p.kind == Kind::Sliver && p.size.is_some_and(|s| s < 1e-4) && p.message.contains("mm long") && p.faces.iter().all(|t| t.feature == p.faces[0].feature);
        // (So too a strip under a micron wide that a fillet or chamfer left of its own faces, where
        // two of its runs meet, and an edge as short beside one: no size of it takes that away.)
        let blend = |f: &str| pm.features.iter().any(|x| x.name == f && (x.summary.starts_with("fillet") || x.summary.starts_with("chamfer")));
        let hair = |p: &Problem| {
            p.kind == Kind::Sliver
                && if p.message.starts_with("face ") { p.size.is_some_and(|s| s < 1e-3) && blend(&p.faces[0].feature) } else { p.size.is_some_and(|s| s < 1e-4) && p.faces.iter().any(|t| blend(&t.feature)) }
        };
        for p in v.problems.iter().filter(|p| !own(p) && !hair(p)) {
            let key = (blame(p), p.kind);
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, g)) => g.push(p),
                None => groups.push((key, vec![p])),
            }
        }
        for ((feat, kind), ps) in groups {
            let first = ps[0];
            let more = if ps.len() > 1 { format!(" (and {} more like it)", ps.len() - 1) } else { String::new() };
            let (span, path, after) = match &feat {
                Some(f) => (crate::feat_span(file, &pm.name, f), format!("{}.{f}", pm.name), format!(" after `{f}`")),
                None => (crate::feat_span(file, &pm.name, ""), pm.name.clone(), String::new()),
            };
            let who = feat.as_deref().map_or_else(|| format!("`{}`", pm.name), |f| format!("`{f}`"));
            let d = if kind.breaks_solid() {
                Diag::error("E0598", format!("`{}` is not a valid solid{after} ({}): {}{more}", pm.name, kind.name(), first.message), span).fix(assembly_fix(file, ev.base_dir.as_deref(), &pm.name, kind).unwrap_or_else(|| fix(kind, &who)))
            } else {
                Diag::warning("W0598", format!("`{}` has a sliver{after}: {}{more}", pm.name, first.message), span)
                    .fix("two faces nearly line up or graze each other there: give them the same value so they meet exactly, or move one 0.05 mm or more so they clearly cross or clearly miss (the way out too where both have the same value already)")
            };
            diags.push(d.path(path));
        }
    }
    ev.diags.extend(diags);
}

/// Faces crossing in a part that holds a whole STEP assembly: its solids touch and overlap
/// each other, as an assembly's parts do, and want to be parts.
fn assembly_fix(file: &File, dir: Option<&std::path::Path>, part: &str, kind: Kind) -> Option<String> {
    if kind != Kind::SelfIntersection {
        return None;
    }
    let p = file.items.iter().find_map(|i| if let Item::Part(p) = i && p.name.name == part { Some(p) } else { None })?;
    let step = p.features.iter().find_map(|f| crate::import::whole_file(&f.op, dir))?;
    Some(format!("the file's solids are one part here and run into each other: `include \"{step}\"` instead of this part makes each of them a part of its own (or `import(\"{step}\", solid: 1)` takes one)"))
}

fn fix(kind: Kind, who: &str) -> String {
    match kind {
        Kind::SelfIntersection => format!(
            "the shape runs through itself there: make {who} smaller or move it so its faces do not cross (an outline's points must not cross each other; a sweep's path must not cross itself and must bend wider than its outline, and a helix's pitch be larger than the outline it carries)"
        ),
        Kind::InsideOut => format!("{who} came out inside out: where copies of it meet, let them overlap by 0.5 mm or keep them 0.5 mm apart, so that no two of their faces only touch; else change one of its sizes a little and build again"),
        _ => format!(
            "the kernel left the boundary broken at {who}: change a size there a little (1.25 instead of 1.2) so faces do not meet exactly edge to edge, and build again"
        ),
    }
}
