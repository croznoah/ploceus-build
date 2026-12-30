//! The digest: what the agent reads after every build instead of rendering and measuring
//! images. One line per part and feature, then checks, then located problems with fixes.

use crate::{Model, Status};
use ploceus_lang::Severity;
use ploceus_lang::units::trim;

pub fn digest(m: &Model, src: &str, file: &str) -> String {
    let mut o = String::new();
    let errors = m.errors();
    let warnings = m.diags.len() - errors;
    match &m.design {
        Some((n, Some(t))) => o += &format!("{n}: {t}\n"),
        Some((n, None)) => o += &format!("{n}\n"),
        None => {}
    }
    let mut counts = format!("{} error{}, {} warning{}", errors, plural(errors), warnings, plural(warnings));
    o += &format!(
        "built in {:.0} ms, {} part{}, {counts}{}\n",
        m.elapsed_ms,
        m.parts.len(),
        plural(m.parts.len()),
        // (What a `soft` part is pressed is listed with them, but nobody accepted it.)
        match m.accepted.iter().filter(|a| !a.reason.ends_with(" is soft")).count() {
            0 => String::new(),
            n => format!(" ({n} accepted)"),
        }
    );
    // Whether the design does what its checks ask, in the line read first.
    let failed = m.checks.iter().filter(|c| c.pass == Some(false)).count();
    let looks = m.checks.iter().filter(|c| c.look.is_some()).count();
    let waits = m.checks.iter().filter(|c| c.waits()).count();
    let guessed = m.checks.iter().filter(|c| crate::estimates::kept(c)).count();
    let unrun = m.checks.iter().filter(|c| c.pass.is_none()).count() - looks - waits - guessed;
    let measured = m.checks.len() - looks;
    if measured > 0 || looks > 0 {
        o.pop();
        if failed > 0 {
            o += &format!("; {failed} of {measured} check{} FAILED", plural(measured));
            counts += &format!("; {failed} of {measured} check{} FAILED", plural(measured));
        } else if measured > unrun + waits + guessed {
            let n = measured - unrun - waits - guessed;
            o += &format!("; {n} check{} pass", plural(n));
            counts += &format!("; {n} check{} pass", plural(n));
        }
        if guessed > 0 {
            o += &format!("; {guessed} only estimated");
            counts += &format!("; {guessed} only estimated");
        }
        if unrun > 0 {
            o += &format!("; {unrun} without an answer");
            counts += &format!("; {unrun} check{} WITHOUT AN ANSWER (`skip` under `checks` says why)", plural(unrun));
        }
        if waits > 0 {
            o += &format!("; {waits} simulated, not run");
            counts += &format!("; {waits} simulated check{} NOT RUN (`ploceus test {file}` runs {}, `ploceus test {file} <check or part>` some)", plural(waits), if waits == 1 { "it" } else { "them" });
        }
        if looks > 0 {
            o += &format!("; {looks} look{} to judge in the picture", plural(looks));
        }
        o.push('\n');
    }
    // A size of the design that does not work is not lost under one that does.
    let bad: Vec<String> = m.variants.iter().filter_map(|v| {
        let errors = v.diags.iter().filter(|d| d.severity == Severity::Error && !m.diags.iter().any(|x| x.code == d.code && x.message == d.message)).count();
        let failed = v.failed().filter(|c| !m.checks.iter().any(|x| x.text == c.text && x.pass == Some(false))).count();
        let said: Vec<String> = [(errors, "error"), (failed, "failed check")].iter().filter(|x| x.0 > 0).map(|(n, w)| format!("{n} {w}{}", plural(*n))).collect();
        (!said.is_empty()).then(|| format!("variant `{}` {}", v.name, said.join(" and ")))
    }).collect();
    if !bad.is_empty() {
        counts += &format!("; {}", bad.join(", "));
    }
    o += &crate::variant::headline(m);
    if errors > 0 {
        o += &format!("partial: what failed, and what was built from it, is missing below, so the sizes, checks and warnings describe part of the design. Fix the error{} first\n", plural(errors));
    }
    // Which problems, in the first lines (a build cut short by `head` still names them).
    if !m.diags.is_empty() {
        let mut seen: Vec<String> = Vec::new();
        for d in problems(m) {
            let s = format!("{} {}", d.code, about(d)).trim_end().to_string();
            if !seen.contains(&s) {
                seen.push(s);
            }
        }
        let more = if seen.len() > 6 { format!(" and {} more", seen.len() - 6) } else { String::new() };
        seen.truncate(6);
        o += &format!("problems: {}{more} (each with its fix under `problems` at the end)\n", seen.join(", "));
    }
    // The features of each part so far, without where they are: a part just like an earlier one
    // (twelve cells, eight blades) is said in one line.
    let mut said: std::collections::HashMap<String, &str> = std::collections::HashMap::new();
    let mut alike: Vec<(&str, &str)> = Vec::new();
    for (i, p) in m.parts.iter().enumerate() {
        let mut tags = Vec::new();
        if let Some(f) = m.part_file(i) {
            tags.push(format!("from {f}"));
        }
        if p.given {
            tags.push(if p.bought { "bought" } else { "reference" }.to_string());
        }
        if let Some(mat) = &p.material {
            tags.push(mat.clone());
            // (How it is made, where it is not printed or the design says so.)
            if let Some(o) = p.of.filter(|o| !p.given && (p.made.is_some() || o.made != crate::material::Made::Printed)) {
                tags.push(o.made.word().to_string());
            }
        }
        let tags = if tags.is_empty() { String::new() } else { format!(" ({})", tags.join(", ")) };
        let shape = match &p.body {
            Some(b) => {
                let (lo, hi) = b.bounds().unwrap_or_default();
                let d = hi - lo;
                let &(mp, topo) = p.measured().expect("the part has a body");
                let mut what = Vec::new();
                if topo.solids != 1 {
                    what.push(format!("{} SEPARATE SOLIDS (not joined)", topo.solids));
                }
                if topo.voids > 0 {
                    let r = |x: f64| trim((x * 10.0).round() / 10.0);
                    let at: Vec<String> = ploceus_kernel::hollows(b).iter().take(3).map(|(a, c)| format!("{} x {} x {} mm round ({}, {}, {})", r(c.x - a.x), r(c.y - a.y), r(c.z - a.z), r((a.x + c.x) / 2.0), r((a.y + c.y) / 2.0), r((a.z + c.z) / 2.0))).collect();
                    let more = if topo.voids > at.len() { ", …" } else { "" };
                    what.push(format!("{} sealed hollow{} ({}{more})", topo.voids, if topo.voids == 1 { "" } else { "s" }, at.join(", ")));
                }
                if let Some((ml, deep)) = p.water {
                    what.push(format!("keeps {} ml of water standing after a rinse ({} mm deep)", trim((ml * 10.0).round() / 10.0), trim((deep * 10.0).round() / 10.0)));
                }
                if let Some(s) = &p.settles {
                    what.push(s.clone());
                }
                if topo.through_holes > 0 {
                    what.push(format!("{} hole{} or loop{} through", topo.through_holes, if topo.through_holes == 1 { "" } else { "s" }, if topo.through_holes == 1 { "" } else { "s" }));
                }
                format!(
                    "{} x {} x {} mm (x {}..{}, y {}..{}, z {}..{}), {} mm³, {} faces{}",
                    trim(d.x),
                    trim(d.y),
                    trim(d.z),
                    trim(lo.x),
                    trim(hi.x),
                    trim(lo.y),
                    trim(hi.y),
                    trim(lo.z),
                    trim(hi.z),
                    thousands(mp.volume),
                    b.faces.len(),
                    if what.is_empty() { String::new() } else { format!(", {}", what.join(", ")) }
                )
            }
            None => "nothing built".into(),
        };
        let head = o.len();
        o += &format!("\npart {}{tags}: {shape}\n", p.name);
        let mut like = format!("{tags}|{}|{:?}", p.body.as_ref().map_or(0, |b| b.faces.len()), p.color);
        let w = p.features.iter().map(|f| f.name.len()).max().unwrap_or(0);
        let sw = p.features.iter().map(|f| f.summary.len()).max().unwrap_or(0).min(48);
        // Each feature's own change of volume (the part's total is on its header line).
        let mut prev = 0.0;
        for f in &p.features {
            let state = match &f.status {
                Status::Ok => f
                    .volume
                    .map(|v| {
                        let dv = v - prev;
                        prev = v;
                        if dv.abs() < 0.05 { "±0 mm³".to_string() } else { format!("{}{} mm³", if dv > 0.0 { "+" } else { "−" }, thousands(dv.abs())) }
                    })
                    .unwrap_or_default(),
                Status::Failed => "FAILED (see problems)".into(),
                Status::Skipped(dep) => format!("skipped: uses `{dep}`, which failed"),
                Status::Unsupported => "not built yet (see problems)".into(),
            };
            let at = f.extent.filter(|(lo, hi)| (0..3).all(|i| hi[i] >= lo[i] - 1e-9)).map(|(lo, hi)| {
                let r = |v: f64| trim((v * 100.0).round() / 100.0);
                format!("  [x {}..{}, y {}..{}, z {}..{}]", r(lo.x), r(hi.x), r(lo.y), r(hi.y), r(lo.z), r(hi.z))
            });
            let sw2 = sw.max(f.summary.len());
            let vw = 14;
            o += &format!("  {:w$}  {:sw2$}  {state:>vw$}{}\n", f.name, f.summary, at.unwrap_or_default());
            like += &format!("\n{}|{}|{state}", f.name, f.summary);
        }
        let whole = p.features.iter().all(|f| matches!(f.status, Status::Ok));
        match (said.get(&like), p.body.as_ref().and_then(|b| b.bounds())) {
            (Some(first), Some((lo, hi))) if whole && !p.features.is_empty() => {
                alike.push((&p.name, first));
                o.truncate(head);
                let r = |v: f64| trim((v * 100.0).round() / 100.0);
                let settles = p.settles.as_ref().map_or(String::new(), |s| format!(", {s}"));
                o += &format!("\npart {}{tags}: the same as `{first}`, at x {}..{}, y {}..{}, z {}..{}{settles}\n", p.name, r(lo.x), r(hi.x), r(lo.y), r(hi.y), r(lo.z), r(hi.z));
            }
            _ => {
                said.insert(like, &p.name);
            }
        }
    }
    if !m.checks.is_empty() {
        o += "\nchecks\n";
        for c in &m.checks {
            let mark = match c.pass {
                _ if c.look.is_some() => "look",
                Some(true) => "pass",
                Some(false) => "FAIL",
                None if c.waits() => "wait",
                None if crate::estimates::kept(c) => "est.",
                None => "skip",
            };
            let detail = if c.detail.is_empty() { String::new() } else { format!("  ({})", c.detail) };
            o += &format!("  {mark}  {}{detail}  [{}]\n", c.text, crate::finding::check_code(&c.text));
        }
    }
    // (What a note says of one part, said once for the parts just like it.)
    let mut notes: Vec<(String, Vec<&str>)> = Vec::new();
    for n in &m.notes {
        let line = format!("note[{}] {n}", n.code);
        let twin = alike.iter().find_map(|(p, first)| {
            let as_first = line.replace(&format!("`{p}`"), &format!("`{first}`")).replace(&format!("`{p}."), &format!("`{first}."));
            (as_first != line).then(|| notes.iter().position(|(l, _)| *l == as_first)).flatten().map(|k| (k, *p))
        });
        match twin {
            Some((k, p)) => notes[k].1.push(p),
            None => notes.push((line, Vec::new())),
        }
    }
    for (line, same) in notes {
        let same: Vec<String> = same.iter().map(|p| format!("`{p}`")).collect();
        o += &line;
        if !same.is_empty() {
            o += &format!(" (the same for {})", same.join(", "));
        }
        o.push('\n');
    }
    o += &crate::loads::digest_lines(m);
    o += &crate::welds::digest_lines(m);
    o += &crate::glues::digest_lines(m);
    o += &crate::precision::digest_lines(m);
    o += &crate::variant::digest_lines(m, src);
    if !m.diags.is_empty() {
        o += "\nproblems\n";
        for d in problems(m) {
            o += &m.render(d, src, file);
            o += &crate::recover::downstream_line(m, d);
            o += &crate::recover::upstream_line(m, d);
        }
    }
    o += &end_line(m, &counts);
    o
}

/// What `ploceus test` says: the checks asked for (`words`; all, where there are none), and what of the
/// design's problems came with solving them. `before`: the same design with nothing solved.
pub fn tested(m: &Model, before: &Model, words: &[String], src: &str, file: &str) -> String {
    let named = |c: &&crate::CheckReport| c.look.is_none() && (words.is_empty() || words.iter().any(|w| crate::asked::names(w, &c.text)));
    let asked: Vec<&crate::CheckReport> = m.checks.iter().filter(named).collect();
    let mut o = String::new();
    for w in words.iter().filter(|w| !m.checks.iter().any(|c| crate::asked::names(w, &c.text))) {
        let all: Vec<String> = m.checks.iter().map(|c| format!("`{}`", c.text)).collect();
        o += &format!("no check is named by `{w}`: name a check or the start of it (`safety_factor`, `safety_factor(arm)`) or a part; the design's are {}\n", if all.is_empty() { "none".into() } else { all.join(", ") });
    }
    let line = |c: &crate::CheckReport, of: &str| {
        let mark = match c.pass {
            Some(true) => "pass",
            Some(false) => "FAIL",
            None if c.waits() => "wait",
            None if crate::estimates::kept(c) => "est.",
            None => "skip",
        };
        let detail = if c.detail.is_empty() { String::new() } else { format!("  ({})", c.detail) };
        format!("{mark}  {}{of}{detail}  [{}]\n", c.text, crate::finding::check_code(&c.text))
    };
    for c in &asked {
        o += &line(c, "");
    }
    // The same checks of its variants: solved with the design's, and as much a part of what is asked. Those that hold
    // are only counted.
    let (mut fails, mut opens, mut holds) = (0, 0, 0);
    for v in &m.variants {
        for c in v.checks.iter().filter(named) {
            match c.pass {
                Some(true) => holds += 1,
                Some(false) => fails += 1,
                None if crate::estimates::kept(c) => continue,
                None => opens += 1,
            }
            if c.pass != Some(true) {
                o += &line(c, &format!(" of variant `{}`", v.name));
            }
        }
        let own = v.own_errors(m);
        if own > 0 {
            opens += 1;
            o += &format!("skip  variant `{}` has {own} error{} the design has not (`ploceus build {file}` tells them)\n", v.name, plural(own));
        }
    }
    // (One check by itself is being looked into: with what it was solved.)
    if !words.is_empty() && asked.iter().any(|c| c.detail.contains(" tet")) {
        o += &crate::loads::digest_lines(m).replacen("\nloads (solved on every build by the reduced models: the `structural:` notes; checks run FEA)", "solved with", 1);
    }
    let new: Vec<&ploceus_lang::Diag> = problems(m).filter(|d| !before.diags.iter().any(|b| b.code == d.code && b.message == d.message)).collect();
    for d in &new {
        o += &m.render(d, src, file);
    }
    let count = |p: Option<bool>| asked.iter().filter(|c| c.pass == p && !c.waits()).count();
    let waits = m.checks.iter().filter(|c| c.waits()).count();
    let guessed = asked.iter().filter(|c| crate::estimates::kept(c)).count();
    let (fail, open) = (count(Some(false)) + fails, count(None) - guessed + opens);
    o += &format!("end: {} pass, {fail} FAIL, {open} without an answer", count(Some(true)) + holds);
    if !m.variants.is_empty() {
        o += &format!(", with its {} variant{}", m.variants.len(), plural(m.variants.len()));
    }
    if guessed > 0 {
        o += &format!(", {guessed} only estimated");
    }
    if waits > 0 {
        o += &format!("; {waits} other simulated check{} not run (`ploceus test {file}` runs all)", plural(waits));
    } else if fail + open == 0 && m.checks.iter().all(|c| c.pass == Some(true) || c.look.is_some()) {
        o += if m.variants.is_empty() { "; every check of the design passes as it is now" } else { "; every check of the design and its variants passes as it is now" };
    }
    o.push('\n');
    o
}

/// Errors first, then warnings.
fn problems(m: &Model) -> impl Iterator<Item = &ploceus_lang::Diag> {
    m.diags.iter().filter(|d| d.severity == Severity::Error).chain(m.diags.iter().filter(|d| d.severity == Severity::Warning))
}

/// What a problem is about, short: its feature path, else the first name in its message.
fn about(d: &ploceus_lang::Diag) -> String {
    d.path.clone().or_else(|| d.message.split('`').nth(1).filter(|s| s.len() <= 40 && !s.contains(' ')).map(str::to_string)).unwrap_or_default()
}

/// The last line: the counts again and the first problem with its fix (a build cut short by
/// `tail` still says what to do first).
fn end_line(m: &Model, counts: &str) -> String {
    let first = match problems(m).next() {
        Some(d) => {
            let level = if d.severity == Severity::Error { "error" } else { "warning" };
            let path = about(d);
            let msg: String = if path.is_empty() { d.message.chars().take(140).map(|c| if c == '\n' { ' ' } else { c }).collect() } else { path };
            let fix = d.fix.as_ref().map_or(String::new(), |f| {
                // One line, so `tail -1` shows all of it.
                let short: String = f.chars().take(160).map(|c| if c == '\n' { ' ' } else { c }).collect();
                format!("; fix: {short}{}", if short.len() < f.len() { "…" } else { "" })
            });
            format!("; first {level}[{}] {msg}{fix}; all of them, with fixes, under `problems` above", d.code)
        }
        None => match m.checks.iter().find(|c| c.pass == Some(false)) {
            Some(c) => format!("; first FAIL {} (under `checks` above)", c.text),
            None => String::new(),
        },
    };
    format!("end: {counts}{first}\n")
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// 12345.678 -> "12,345.7"
pub fn thousands(v: f64) -> String {
    let neg = v < 0.0;
    let r = (v.abs() * 10.0).round() / 10.0;
    let int = r.trunc() as u64;
    let frac = ((r - r.trunc()) * 10.0).round() as u64;
    let s = int.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if frac > 0 && int < 100_000 {
        out += &format!(".{frac}");
    }
    if neg { format!("-{out}") } else { out }
}

/// The build as JSON, for tools and tests: parts with exact sizes and volumes, feature status,
/// checks and diagnostics. The digest is for reading; this is for comparing.
pub fn json(m: &Model) -> String {
    fn s(t: &str) -> String {
        let mut o = String::from("\"");
        for c in t.chars() {
            match c {
                '"' => o += "\\\"",
                '\\' => o += "\\\\",
                '\n' => o += "\\n",
                c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
                c => o.push(c),
            }
        }
        o + "\""
    }
    fn n(x: f64) -> String {
        if x.is_finite() { format!("{}", (x * 1e6).round() / 1e6) } else { "null".into() }
    }
    let errors = m.errors();
    let parts: Vec<String> = m
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let geo = match &p.body {
                Some(b) => {
                    let (lo, hi) = b.bounds().unwrap_or_default();
                    let &(mp, topo) = p.measured().expect("the part has a body");
                    format!(
                        "\"lo\":[{},{},{}],\"hi\":[{},{},{}],\"size\":[{},{},{}],\"volume\":{},\"area\":{},\"faces\":{},\"solids\":{},\"voids\":{},\"through_holes\":{}",
                        n(lo.x), n(lo.y), n(lo.z), n(hi.x), n(hi.y), n(hi.z),
                        n(hi.x - lo.x), n(hi.y - lo.y), n(hi.z - lo.z),
                        n(mp.volume), n(mp.area), b.faces.len(), topo.solids, topo.voids, topo.through_holes
                    )
                }
                None => "\"volume\":null".into(),
            };
            let feats: Vec<String> = p
                .features
                .iter()
                .map(|f| {
                    let st = match &f.status {
                        Status::Ok => "ok".to_string(),
                        Status::Failed => "failed".into(),
                        Status::Skipped(_) => "skipped".into(),
                        Status::Unsupported => "unsupported".into(),
                    };
                    format!("{{\"name\":{},\"status\":{},\"summary\":{}}}", s(&f.name), s(&st), s(&f.summary))
                })
                .collect();
            let from = m.part_file(i).map(|f| format!(",\"file\":{}", s(f))).unwrap_or_default();
            format!(
                "{{\"name\":{}{from},\"reference\":{},\"bought\":{},\"material\":{},\"made\":{},{},\"features\":[{}]}}",
                s(&p.name),
                p.outside(),
                p.bought,
                p.material.as_deref().map_or("null".into(), s),
                crate::material::of(p).filter(|_| !p.given).map_or("null".into(), |o| s(o.made.word())),
                geo,
                feats.join(",")
            )
        })
        .collect();
    let checks: Vec<String> = m
        .checks
        .iter()
        .map(|c| format!("{{\"text\":{},\"pass\":{}{}}}", s(&c.text), c.pass.map_or("null".into(), |b| b.to_string()), if c.waits() { ",\"waits\":true" } else if crate::estimates::kept(c) { ",\"estimate\":true" } else { "" }))
        .collect();
    let diags: Vec<String> = m
        .diags
        .iter()
        .map(|d| {
            let kernel = match (&d.kernel, &d.signature) {
                (Some(k), Some(g)) => format!(",\"kernel\":{},\"signature\":{}", s(k), s(g)),
                _ => String::new(),
            };
            format!(
                "{{\"severity\":{},\"code\":{},\"message\":{}{kernel}}}",
                s(if d.severity == Severity::Error { "error" } else { "warning" }),
                s(d.code),
                s(&d.message)
            )
        })
        .collect();
    // Warnings an `accept` line took out of the count, with the reasons given.
    let accepted: Vec<String> = m
        .accepted
        .iter()
        .map(|a| format!("{{\"code\":{},\"path\":{},\"message\":{},\"reason\":{}}}", s(a.diag.code), a.diag.path.as_deref().map_or("null".into(), s), s(&a.diag.message), s(&a.reason)))
        .collect();
    format!(
        "{{\"errors\":{},\"warnings\":{},\"parts\":[{}],\"checks\":[{}],\"diags\":[{}],\"accepted\":[{}]}}\n",
        errors,
        m.diags.len() - errors,
        parts.join(","),
        checks.join(","),
        diags.join(","),
        accepted.join(",")
    )
}

/// [`json`] with every result in the one finding shape as well (`"findings"`: code, level,
/// part, feature, face, file, line, col, at, message, fix), located in `src` (the design's file,
/// called `file`).
pub fn json_with(m: &Model, src: &str, file: &str) -> String {
    let base = json(m);
    let body = base.trim_end().strip_suffix('}').unwrap_or(&base);
    format!("{body},\"findings\":{}}}\n", crate::finding::json(&crate::finding::findings(m, src, file)))
}
