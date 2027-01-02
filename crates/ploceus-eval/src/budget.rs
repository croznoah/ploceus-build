//! The digest's size budget. A big design's digest (many parts, long notes, many warnings)
//! costs the agent tokens on every build; past the budget the digest is summarised, part by
//! part, and says what it left out and how to ask for it (`--detail <part|part.feature|code|notes|steps|all>`).
//!
//! What is never shortened: the first lines (counts, failed checks, partial builds), each part's
//! size line, the checks, and every error. What is shortened, in this order, until it fits: the
//! feature tables of parts with nothing wrong, long notes, the source excerpts of warnings, the
//! remaining feature tables (lines that failed or were skipped stay), then warnings past the
//! first few (their first line stays). Anything named with `detail` stays whole.
//!
//! It works on the digest's text, block by block, so whatever the digest gains later is kept
//! (unknown lines are never dropped).

use crate::Model;

/// The default budget, in characters (about 2,000 tokens).
pub const DEFAULT_BUDGET: usize = 8000;

#[derive(Clone, Debug)]
pub struct DigestOpts {
    /// Characters the digest may take before it is summarised (0: no limit).
    pub budget: usize,
    /// What to keep whole: part names, `part.feature`, codes (`W0530`), `notes`, or `all`.
    pub detail: Vec<String>,
}

impl Default for DigestOpts {
    fn default() -> Self {
        DigestOpts { budget: DEFAULT_BUDGET, detail: Vec::new() }
    }
}

/// The digest, summarised to fit `opts.budget` (see the module notes).
pub fn digest_with(m: &Model, src: &str, file: &str, opts: &DigestOpts) -> String {
    let text = summarise(&plain(&crate::digest(m, src, file), opts), opts);
    if !opts.detail.iter().any(|d| d == STEPS) {
        return text;
    }
    // (The last line says how the build ended, and stays last.)
    let at = text.rfind("\nend: ").map_or(text.len(), |i| i + 1);
    format!("{}{}{}", &text[..at], steps(m), &text[at..])
}

/// `--detail steps`: how it goes together, as the person building it reads it.
const STEPS: &str = "steps";

fn steps(m: &Model) -> String {
    let g = crate::guide::guide(m, 3000.0);
    if g.stages.is_empty() {
        return "\nsteps\n  none: there is nothing to put together\n".into();
    }
    let mut o = String::from("\nsteps, as the person building it reads them\n");
    let mut within = None;
    for (i, s) in g.stages.iter().enumerate() {
        if s.within != within && let Some(k) = s.within {
            let sub = &g.subs[k];
            o += &format!("  {}, by itself{}:\n", sub.title, if sub.count > 1 { format!(" (make {})", sub.count) } else { String::new() });
        }
        within = s.within;
        let pad = if within.is_some() { "    " } else { "  " };
        o += &format!("{pad}{}. {}\n", i + 1, s.text);
        s.glued.iter().for_each(|x| o += &format!("{pad}   glue: {}\n", x.text));
        s.stuck.iter().for_each(|x| o += &format!("{pad}   {x}\n"));
        s.tries.iter().for_each(|x| o += &format!("{pad}   try: {x}\n"));
    }
    o
}

/// What a note may take, and what a check that passed may say, before it is cut.
const NOTE: usize = 420;
const PASSED: usize = 300;

/// A note without what it says to every design: how the filament was worked out, where each basin of a
/// thing nobody said gets wet is (`wet`: a check asks about its water), why there is no quick estimate.
fn brisk(line: &str, wet: bool) -> String {
    let of = |code: &str| line.strip_prefix("note[").is_some_and(|l| l.starts_with(code));
    let more = |head: &str, code: &str| format!("{head} … [more: --detail {code}]");
    if of("N0602") && let Some((head, _)) = line.rsplit_once(" (") {
        return head.to_string();
    }
    if of("N0702") && !wet && let Some((head, _)) = line.split_once(" (nothing to do") {
        return more(&format!("{head}: fine for a thing that stays dry"), "N0702");
    }
    if of("N0600") && line.contains(", so no fast answer; FEA runs") && let Some((head, _)) = line.split_once(": not ").or_else(|| line.split_once(": it ")) {
        return more(&format!("{head}: no quick estimate for this shape{}", if crate::asked::off() { "" } else { ", `ploceus test` solves it" }), "N0600");
    }
    line.to_string()
}

/// A part that is not made here.
fn given(b: &Block) -> bool {
    ["(bought", "(reference"].iter().any(|w| b.lines[0].contains(w))
}

/// The digest without what is the same for every design (what was checked, the printer nobody
/// named), and with long notes and passed checks cut where their figures end. `--detail` has
/// all of it.
fn plain(text: &str, opts: &DigestOpts) -> String {
    if opts.budget == 0 || opts.detail.iter().any(|d| d == "all" || d == "notes") {
        return text.to_string();
    }
    let mut bs = blocks(text);
    let made = bs.iter().filter(|b| matches!(b.kind, Kind::Part(_)) && !given(b)).count();
    let wet = bs.iter().any(|b| b.kind == Kind::Checks && b.lines.iter().any(|l| l.contains("water") || l.contains("drain")));
    bs.retain(|b| {
        b.kind != Kind::Note || named(b, &opts.detail) || !(b.lines[0].starts_with("note[N0100]") || b.lines[0].starts_with("note[N0103] printer: none given") || b.lines[0].starts_with("note[N0112]") || made < 2 && b.lines[0].starts_with("note[N0102]"))
    });
    for b in &mut bs {
        if named(b, &opts.detail) {
            continue;
        }
        match b.kind {
            Kind::Note => {
                let code: String = b.lines[0].split_once('[').map(|x| x.1.chars().take_while(|c| *c != ']').collect()).unwrap_or_else(|| "notes".into());
                b.lines[0] = cut(&brisk(&b.lines[0], wet), NOTE, &code);
            }
            Kind::Part(_) => alike(&mut b.lines),
            Kind::Checks => {
                for l in b.lines.iter_mut().filter(|l| l.trim_start().starts_with("pass")) {
                    *l = cut(l, PASSED, "all");
                }
            }
            _ => {}
        }
    }
    bs.iter().flat_map(|b| b.lines.iter()).map(|l| format!("{l}\n")).collect()
}

/// Features made in a loop (`tooth[i]`) that differ in place only, four or more in a row: one line,
/// `tooth1..15`, with the room they take together.
fn alike(lines: &mut Vec<String>) {
    // Name, number, what it is and does, and its place: `  tooth3  box 2x2x2 at …  +8 mm³  [x 1..3, y …]`.
    fn read(l: &str) -> Option<(&str, usize, &str, Vec<(f64, f64)>)> {
        let (head, place) = l.strip_suffix(']')?.rsplit_once("  [x ")?;
        let (name, rest) = head.trim_start().split_once(' ')?;
        let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let room = format!("x {place}").split(", ").map(|p| p.split_once(' ')?.1.split_once("..").and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).collect::<Option<Vec<_>>>()?;
        (head.starts_with("  ") && !stem.is_empty() && room.len() == 3).then_some((stem, name[stem.len()..].parse().ok()?, rest.trim(), room))
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some((stem, first, what, mut room)) = read(&lines[i]) else {
            out.push(lines[i].clone());
            i += 1;
            continue;
        };
        let mut n = 1;
        while let Some((s, k, w, r)) = lines.get(i + n).and_then(|l| read(l)) {
            if s != stem || k != first + n || w.split_whitespace().ne(what.split_whitespace()) {
                break;
            }
            for (a, b) in room.iter_mut().zip(r) {
                *a = (a.0.min(b.0), a.1.max(b.1));
            }
            n += 1;
        }
        if n < 4 {
            out.extend(lines[i..i + n].iter().cloned());
        } else {
            let place: Vec<String> = ["x", "y", "z"].iter().zip(&room).map(|(c, r)| format!("{c} {}..{}", r.0, r.1)).collect();
            out.push(format!("  {stem}{first}..{}  {what} each  [{} together]", first + n - 1, place.join(", ")));
        }
        i += n;
    }
    *lines = out;
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Head,
    /// A part: its name.
    Part(String),
    Checks,
    Note,
    ProblemsHead,
    /// A problem: its level (`error`/`warning`), code and path.
    Problem(String, String, String),
    Other,
}

#[derive(Clone, Debug)]
struct Block {
    kind: Kind,
    lines: Vec<String>,
    /// Shortened text, when shortened.
    short: Option<Vec<String>>,
}

impl Block {
    fn text(&self) -> usize {
        self.short.as_ref().unwrap_or(&self.lines).iter().map(|l| l.chars().count() + 1).sum()
    }
}

fn blocks(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut in_head = true;
    let mut in_problems = false;
    for line in text.lines() {
        let l = line.to_string();
        let push = |out: &mut Vec<Block>, kind: Kind| out.push(Block { kind, lines: vec![l.clone()], short: None });
        if in_head && !line.is_empty() && !line.starts_with("part ") {
            push(&mut out, Kind::Head);
            continue;
        }
        in_head = false;
        if line.starts_with("part ") {
            let name: String = line[5..].chars().take_while(|c| !matches!(c, ' ' | ':' | '(')).collect();
            push(&mut out, Kind::Part(name));
        } else if line == "checks" {
            push(&mut out, Kind::Checks);
        } else if line == "problems" {
            in_problems = true;
            push(&mut out, Kind::ProblemsHead);
        } else if line.starts_with("note[") || line.starts_with("note: ") {
            push(&mut out, Kind::Note);
        } else if in_problems && (line.starts_with("error[") || line.starts_with("warning[")) {
            let level = line.split('[').next().unwrap_or("").to_string();
            let code: String = line[level.len() + 1..].chars().take_while(|c| *c != ']').collect();
            let rest = &line[level.len() + code.len() + 2..];
            let path = rest.trim_start().split_once(": ").map(|(p, _)| p).filter(|p| !p.contains(' ')).unwrap_or("").to_string();
            push(&mut out, Kind::Problem(level, code, path));
        } else if line.starts_with(' ') && !out.is_empty() && matches!(out.last().unwrap().kind, Kind::Part(_) | Kind::Checks | Kind::Problem(..) | Kind::Head) {
            out.last_mut().unwrap().lines.push(l);
        } else {
            push(&mut out, Kind::Other);
        }
    }
    out
}

/// Does a `detail` term name this block?
fn named(b: &Block, terms: &[String]) -> bool {
    terms.iter().any(|t| match &b.kind {
        Kind::Part(p) => t == p || t.starts_with(&format!("{p}.")),
        Kind::Problem(_, code, path) => t == code || (!path.is_empty() && (path == t || path.starts_with(&format!("{t}.")) || t.starts_with(&format!("{path}.")))),
        Kind::Note => t == "notes" || b.lines[0].contains(&format!("[{t}]")) || b.lines[0].contains(&format!("`{t}`")) || b.lines[0].contains(&format!("`{t}.")),
        _ => false,
    })
}

/// Parts something is wrong with: an error or warning on them, a failed check naming them, or a
/// feature line that failed or was skipped.
fn troubled(bs: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in bs {
        match &b.kind {
            Kind::Problem(_, _, path) if !path.is_empty() => out.push(path.split('.').next().unwrap_or(path).to_string()),
            Kind::Part(p) if b.lines.iter().any(|l| l.contains("FAILED") || l.contains("skipped:") || l.contains("not built yet")) => out.push(p.clone()),
            Kind::Checks => {
                for l in b.lines.iter().filter(|l| l.trim_start().starts_with("FAIL")) {
                    let args = l.split_once('(').map(|x| x.1).unwrap_or("");
                    out.extend(args.split([',', ')']).map(|a| a.trim().split('.').next().unwrap_or("").to_string()).filter(|a| !a.is_empty()));
                }
            }
            _ => {}
        }
    }
    out
}

fn total(bs: &[Block]) -> usize {
    bs.iter().map(Block::text).sum()
}

/// Cut a line to about `n` characters at a word, ending with a pointer to the rest.
fn cut(line: &str, n: usize, ask: &str) -> String {
    if line.chars().count() <= n + 20 {
        return line.to_string();
    }
    let mut end = line.char_indices().nth(n).map_or(line.len(), |(i, _)| i);
    if let Some(sp) = line[..end].rfind(' ') {
        end = sp;
    }
    // (A check's code stays, so a search for it finds the line.)
    let code = line.trim_end().rsplit_once("  [C").filter(|x| x.1.len() == 5 && x.1.ends_with(']')).map_or(String::new(), |x| format!("  [C{}", x.1));
    format!("{} … [more: --detail {ask}]{code}", &line[..end])
}

/// What a picture needs beside it: the counts, the checks that failed and each problem's first
/// line (an error whole, since what it names is not in the picture). The rest of the digest is
/// `ploceus build`'s to print.
pub fn brief(text: &str) -> String {
    let mut o = String::new();
    for b in blocks(text) {
        let keep: Vec<&String> = match &b.kind {
            Kind::Head => b.lines.iter().filter(|l| !l.starts_with("untested:") && !l.starts_with("problems:")).collect(),
            Kind::Checks => b.lines.iter().filter(|l| l.trim_start().starts_with("FAIL")).collect(),
            Kind::Problem(level, ..) if level == "error" => b.lines.iter().collect(),
            Kind::Problem(..) => b.lines.iter().take(1).collect(),
            _ => Vec::new(),
        };
        for l in keep {
            o += l;
            o.push('\n');
        }
    }
    o
}

/// The digest text summarised to fit `opts.budget`.
pub fn summarise(text: &str, opts: &DigestOpts) -> String {
    if opts.budget == 0 || opts.detail.iter().any(|d| d == "all") {
        return text.to_string();
    }
    // A problem's whole list (`   - …` lines under its fix) only when asked for by its code or path.
    let text = &{
        let mut bs = blocks(text);
        let mut cut = false;
        for b in bs.iter_mut().filter(|b| matches!(b.kind, Kind::Problem(..)) && !named(b, &opts.detail)) {
            let n = b.lines.len();
            b.lines.retain(|l| !l.starts_with("   - "));
            cut |= b.lines.len() < n;
        }
        if cut { bs.iter().flat_map(|b| b.lines.iter().map(|l| format!("{l}\n"))).collect::<String>() } else { text.to_string() }
    };
    let full = text.chars().count();
    // (A little over is not worth a second question.)
    if full <= opts.budget + opts.budget / 10 {
        return text.to_string();
    }
    let terms = &opts.detail;
    let mut bs = blocks(text);
    let bad = troubled(&bs);
    let mut did: Vec<&str> = Vec::new();
    let fits = |bs: &[Block]| total(bs) + 400 <= opts.budget;

    // Feature tables of parts with nothing wrong, the longest first: reference parts (bought
    // things, stand-ins) before the parts being made.
    let collapse = |bs: &mut Vec<Block>, did: &mut Vec<&str>, reference: bool| {
        let mut order: Vec<usize> = (0..bs.len())
            .filter(|&i| matches!(&bs[i].kind, Kind::Part(p) if !bad.contains(p)) && bs[i].short.is_none() && bs[i].lines.len() > 2 && !named(&bs[i], terms) && given(&bs[i]) == reference)
            .collect();
        order.sort_by_key(|&i| std::cmp::Reverse(bs[i].lines.len()));
        for i in order {
            if fits(bs) {
                break;
            }
            let Kind::Part(p) = &bs[i].kind else { continue };
            let n = bs[i].lines.len() - 1;
            bs[i].short = Some(vec![bs[i].lines[0].clone(), format!("  ({n} feature{} built; --detail {p} lists them)", if n == 1 { "" } else { "s" })]);
            if !did.contains(&"feature tables") {
                did.push("feature tables");
            }
        }
    };
    // 1. Reference parts' feature tables.
    collapse(&mut bs, &mut did, true);
    // 2. Long notes, longest first.
    if !fits(&bs) {
        let mut notes: Vec<usize> = (0..bs.len()).filter(|&i| bs[i].kind == Kind::Note && !named(&bs[i], terms) && bs[i].lines[0].len() > 220).collect();
        notes.sort_by_key(|&i| std::cmp::Reverse(bs[i].lines[0].len()));
        for i in notes {
            if fits(&bs) {
                break;
            }
            let code: String = bs[i].lines[0].split_once('[').map(|x| x.1.chars().take_while(|c| *c != ']').collect()).unwrap_or_else(|| "notes".into());
            bs[i].short = Some(vec![cut(&bs[i].lines[0], 160, &code)]);
            if !did.contains(&"long notes") {
                did.push("long notes");
            }
        }
    }
    // 3. Made parts' feature tables (parts with nothing wrong).
    if !fits(&bs) {
        collapse(&mut bs, &mut did, false);
    }
    // 4. The source excerpts of warnings (the line and its caret): the location and fix stay.
    if !fits(&bs) {
        for i in 0..bs.len() {
            if fits(&bs) {
                break;
            }
            let b = &mut bs[i];
            if !matches!(&b.kind, Kind::Problem(l, ..) if l == "warning") || named(b, terms) {
                continue;
            }
            let kept: Vec<String> = b.lines.iter().filter(|l| !l.starts_with("   |")).cloned().collect();
            if kept.len() < b.lines.len() {
                b.short = Some(kept);
                if !did.contains(&"warning excerpts") {
                    did.push("warning excerpts");
                }
            }
        }
    }
    // 5. The rest of the feature tables: lines that failed or were skipped stay.
    if !fits(&bs) {
        for i in 0..bs.len() {
            if fits(&bs) {
                break;
            }
            let Kind::Part(p) = bs[i].kind.clone() else { continue };
            if bs[i].short.is_some() || named(&bs[i], terms) || bs[i].lines.len() < 3 {
                continue;
            }
            let keep: Vec<String> = bs[i].lines[1..].iter().filter(|l| l.contains("FAILED") || l.contains("skipped:") || l.contains("not built yet")).cloned().collect();
            let n = bs[i].lines.len() - 1 - keep.len();
            let mut short = vec![bs[i].lines[0].clone()];
            short.extend(keep);
            short.push(format!("  ({n} more feature{} built; --detail {p} lists them)", if n == 1 { "" } else { "s" }));
            bs[i].short = Some(short);
            if !did.contains(&"feature tables") {
                did.push("feature tables");
            }
        }
    }
    // 6. Warnings past the first eight: their first line.
    if !fits(&bs) {
        let mut k = 0;
        for b in bs.iter_mut().filter(|b| matches!(&b.kind, Kind::Problem(l, ..) if l == "warning")) {
            k += 1;
            if k <= 8 || named(b, terms) {
                continue;
            }
            let Kind::Problem(_, code, path) = &b.kind else { continue };
            let ask = if path.is_empty() { code.clone() } else { path.clone() };
            b.short = Some(vec![cut(&b.lines[0], 180, &ask)]);
            if !did.contains(&"later warnings") {
                did.push("later warnings");
            }
        }
    }
    let mut o = String::new();
    // The `end:` line stays last.
    let end = bs.last().filter(|b| b.lines.len() == 1 && b.lines[0].starts_with("end: ")).map(|b| b.lines[0].clone());
    for b in &bs[..bs.len() - usize::from(end.is_some())] {
        for l in b.short.as_ref().unwrap_or(&b.lines) {
            o += l;
            o.push('\n');
        }
    }
    if !did.is_empty() {
        o += &format!(
            "summarised: the full digest is {} characters, over the budget of {}; shortened: {}. Ask for the rest with --detail <part | part.feature | code | notes | steps | all> (the `build` tool's `detail`)\n",
            full,
            opts.budget,
            did.join(", ")
        );
    }
    if let Some(e) = end {
        o += &e;
        o.push('\n');
    }
    o
}
