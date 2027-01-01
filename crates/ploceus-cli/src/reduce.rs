//! `ploceus reduce <file.weave> --keep <what> [-o out.weave] [--time 60s] [--jobs n]`: shrink a
//! design to the smallest one that still shows the same problem (delta debugging).
//!
//! `--keep` is what must stay: an error or warning code (`E0520`, with the same message as
//! the first build gives it, its numbers aside, and for a kernel refusal the same failure
//! signature: the stage of the kernel operation that found it, the kind of failure and the
//! kinds of faces and edges involved, so it never swaps one defect for another; `--loose`:
//! any message with that code),
//! `panic` (the build panics at the same place), `invalid` (a part that is not a valid solid or mesh), `timeout`, or
//! a regular expression matched against the build's digest and its first refusal.
//!
//! Every try builds in its own `ploceus classify` process with a time cap, so a panic or a hang
//! is a result and not the end of the run. Passes, repeated until nothing changes or the
//! time is up:
//! 1. blank and comment lines go;
//! 2. statements go, top level first (parts, checks, params, whole blocks), then the lines
//!    inside each block (ddmin over each level);
//! 3. params are inlined (their value written where they are used) and their line dropped;
//! 4. items of lists and arguments go (`at [a, b]` -> `at [a]`, `box(w, d, h: 3, r: 1)`);
//! 5. numbers get simpler: whole, one significant figure, then half (smaller parts).
//!
//! For a kernel refusal it then writes the reproduction into `--emit <dir>` (default
//! `.ploceus-reduce/<design>/`): `repro.weave` (the smallest design), the failing operation's
//! operands (`*.brep`), `call.txt`, `failure.json` (the kernel's structured record) and
//! `regression.rs` (a kernel test replaying it), from `ploceus explain` on the result.

use ploceus_geom::math::Math;
use crate::validation::outcome::{Outcome, Status, one_line};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const USAGE: &str = "usage: ploceus reduce <file.weave> --keep <CODE|panic|invalid|timeout|regex> [--loose] [-o out.weave] [--emit dir] [--time 60s] [--jobs n] [--cap 20s]";

/// What a smaller design must still show.
pub enum Keep {
    /// An error or warning code in the build, with the message the first build gave it (its
    /// numbers left out): the same refusal, not just any with that code. `None` (`--loose`):
    /// any message. With the failure signature the first build gave it, when the kernel
    /// refused (`Fault::signature`: operation, stage, kind, entity kinds): the same defect.
    Code(String, Option<String>, Option<String>),
    /// A panic, at this place (`file.rs:line`) when the first build said where.
    Panic(Option<String>),
    Invalid,
    Timeout,
    Pattern(regex::Regex),
}

impl Keep {
    pub fn parse(s: &str) -> Result<Keep, String> {
        let code = s.len() == 5 && s.starts_with(['E', 'W', 'N']) && s[1..].bytes().all(|b| b.is_ascii_digit());
        Ok(match s {
            _ if code => Keep::Code(s.to_string(), None, None),
            "panic" | "crash" => Keep::Panic(None),
            "invalid" => Keep::Invalid,
            "timeout" => Keep::Timeout,
            _ => Keep::Pattern(regex::Regex::new(s).map_err(|e| format!("--keep {s}: not a code, panic, invalid, timeout or a regular expression: {e}"))?),
        })
    }

    /// Whether one build shows it.
    pub fn holds(&self, r: &Trial) -> bool {
        match self {
            Keep::Code(c, None, _) => r.outcome.codes.iter().any(|x| x == c) || r.digest.contains(&format!("[{c}]")),
            Keep::Code(c, Some(msg), sig) => messages(&r.digest, c).iter().any(|m| m == msg) && sig.as_ref().is_none_or(|s| r.signatures.iter().any(|(rc, _, rs)| rc == c && rs == s)),
            Keep::Panic(at) => r.outcome.status == Status::Crashed && r.panic.is_some() && at.as_ref().is_none_or(|a| r.panic.as_deref() == Some(a.as_str())),
            Keep::Invalid => r.outcome.status == Status::Invalid,
            Keep::Timeout => r.outcome.status == Status::Timeout,
            Keep::Pattern(re) => re.is_match(&r.digest) || re.is_match(&r.outcome.detail),
        }
    }
}

/// The messages the digest gives `code` with their fix lines, numbers left out
/// (`error[E0520] a.b: too big (3 mm)` / `= fix: use 1 mm` -> `too big (# mm) | use # mm`):
/// the same refusal at the same place, not another one with the same code.
pub fn messages(digest: &str, code: &str) -> Vec<String> {
    let tag = format!("[{code}]");
    let lines: Vec<&str> = digest.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some((_, rest)) = l.trim_start().split_once(&tag) else { continue };
        // After the feature path (`a.b:`), when there is one.
        let msg = match rest.trim_start().split_once(": ") {
            Some((path, m)) if !path.contains(' ') => m,
            _ => rest,
        };
        // Its fix: the `= fix:` (or `= idea:`) line under it, before the next problem.
        let fix = lines[i + 1..].iter().take_while(|n| !n.contains("error[") && !n.contains("warning[") && !n.contains("note[")).find_map(|n| ["= fix:", "= idea:", "= tried:"].iter().find_map(|l| n.trim_start().strip_prefix(l))).unwrap_or("");
        out.push(without_numbers(&format!("{} | {}", msg.trim(), fix.trim())));
    }
    out
}

fn without_numbers(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_num = false;
    for c in s.chars() {
        let digit = c.is_ascii_digit() || (in_num && (c == '.' || c == 'e'));
        if digit {
            if !in_num {
                // A minus sign before a number is part of it.
                if out.ends_with('-') {
                    out.pop();
                }
                out.push('#');
            }
            in_num = true;
        } else {
            in_num = false;
            out.push(c);
        }
    }
    out
}

/// One build of a candidate.
#[derive(Clone, Debug)]
pub struct Trial {
    pub outcome: Outcome,
    pub digest: String,
    /// Where it panicked (`crates/x/src/y.rs:12`), from the panic message.
    pub panic: Option<String>,
    pub wall_ms: f64,
    /// Kernel refusals' failure signatures: (code, feature path, signature).
    pub signatures: Vec<(String, String, String)>,
}

/// Builds `text` as if it were the file `beside` (in its folder, so the files it uses are
/// found), in a child `ploceus classify` process stopped after `cap`.
pub fn try_build(exe: &Path, beside: &Path, text: &str, meshes: bool, cap: Duration) -> Trial {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = beside.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".ploceus-reduce-{}-{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    if let Err(e) = std::fs::write(&tmp, text) {
        return Trial { outcome: Outcome::new(Status::Crashed, format!("cannot write {}: {e}", tmp.display())), digest: String::new(), panic: None, wall_ms: 0.0, signatures: Vec::new() };
    }
    let mut cmd = Command::new(exe);
    cmd.arg("classify").arg(&tmp).arg("--digest");
    if !meshes {
        cmd.arg("--no-mesh");
    }
    cmd.env("PLOCEUS_THREADS", "1").env("PLOCEUS_NO_HISTORY", "1").env("PLOCEUS_SIM_CACHE", "off").env_remove("RUST_BACKTRACE");
    // The child stops itself a little after the cap, in case this process is killed first
    // (a shell call that timed out) and cannot stop it.
    cmd.env(crate::validation::outcome::CAP_ENV, format!("{:.1}", cap.as_secs_f64() + 5.0));
    let (status, out, err, wall) = run_capped(cmd, cap);
    let _ = std::fs::remove_file(&tmp);
    let panic = err.lines().find_map(|l| l.split_once("panicked at ").map(|(_, at)| at.trim_end_matches(':').rsplitn(2, ':').nth(1).unwrap_or(at).to_string()));
    let outcome = match (status, Outcome::parse(&out)) {
        (None, _) => {
            let mut o = Outcome::new(Status::Timeout, format!("still building after {:.0} s: stopped", cap.as_secs_f64()));
            o.ms = wall;
            o
        }
        (Some(_), Some(o)) => o,
        (Some(s), None) => {
            let why = err.lines().skip_while(|l| !l.contains("panicked")).take(2).collect::<Vec<_>>().join(" ");
            let why = if why.is_empty() { err.lines().last().unwrap_or("").to_string() } else { why };
            Outcome::new(Status::Crashed, one_line(&format!("exit {s}: {why}")))
        }
    };
    // The digest is everything before the tag line, the signature lines aside.
    let sig_tag = crate::validation::outcome::SIGNATURE_TAG;
    let digest = out.lines().take_while(|l| !l.starts_with(crate::validation::outcome::TAG)).filter(|l| !l.starts_with(sig_tag)).collect::<Vec<_>>().join("\n");
    let signatures = out
        .lines()
        .filter_map(|l| l.strip_prefix(sig_tag)?.strip_prefix('\t'))
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(3, '\t').collect();
            (f.len() == 3).then(|| (f[0].to_string(), f[1].to_string(), f[2].to_string()))
        })
        .collect();
    Trial { outcome, digest, panic, wall_ms: wall, signatures }
}

/// Runs `cmd`, killed after `cap`: its exit status (`None`: killed), stdout, stderr, wall ms.
fn run_capped(mut cmd: Command, cap: Duration) -> (Option<std::process::ExitStatus>, String, String, f64) {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let t0 = Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (None, String::new(), format!("cannot start: {e}"), 0.0),
    };
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let ro = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut so, &mut s);
        s
    });
    let re = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut se, &mut s);
        s
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if t0.elapsed() > cap => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break None,
        }
    };
    let wall = t0.elapsed().as_secs_f64() * 1e3;
    (status, ro.join().unwrap_or_default(), re.join().unwrap_or_default(), wall)
}

/// The search: the current smallest text, and the tries made.
pub struct Reducer<'a> {
    pub lines: Vec<String>,
    test: &'a (dyn Fn(&str) -> bool + Sync),
    seen: Mutex<HashMap<String, bool>>,
    pub tries: AtomicUsize,
    jobs: usize,
    deadline: Instant,
}

impl<'a> Reducer<'a> {
    pub fn new(text: &str, test: &'a (dyn Fn(&str) -> bool + Sync), jobs: usize, deadline: Instant) -> Reducer<'a> {
        Reducer { lines: text.lines().map(str::to_string).collect(), test, seen: Mutex::new(HashMap::new()), tries: AtomicUsize::new(0), jobs: jobs.max(1), deadline }
    }

    pub fn text(&self) -> String {
        join(&self.lines)
    }

    pub fn out_of_time(&self) -> bool {
        Instant::now() >= self.deadline
    }

    fn holds(&self, text: &str) -> bool {
        if let Some(&r) = self.seen.lock().unwrap().get(text) {
            return r;
        }
        if self.out_of_time() {
            return false;
        }
        self.tries.fetch_add(1, Ordering::Relaxed);
        let r = (self.test)(text);
        self.seen.lock().unwrap().insert(text.to_string(), r);
        r
    }

    /// The first of `cands` (in order) that still shows the problem, trying up to `jobs` at once.
    fn first(&self, cands: &[Vec<String>]) -> Option<usize> {
        for chunk_start in (0..cands.len()).step_by(self.jobs) {
            if self.out_of_time() {
                return None;
            }
            let end = (chunk_start + self.jobs).min(cands.len());
            let texts: Vec<String> = cands[chunk_start..end].iter().map(|c| join(c)).collect();
            let ok: Vec<bool> = std::thread::scope(|s| {
                let hs: Vec<_> = texts.iter().map(|t| s.spawn(|| self.holds(t))).collect();
                hs.into_iter().map(|h| h.join().unwrap_or(false)).collect()
            });
            if let Some(k) = ok.iter().position(|&b| b) {
                return Some(chunk_start + k);
            }
        }
        None
    }

    /// Every pass, again and again until a round changes nothing (or the time is up).
    pub fn run(&mut self) {
        self.strip_blank();
        loop {
            let before = self.text();
            self.statements(0, self.lines.len());
            self.inline_params();
            self.list_items();
            self.numbers();
            if self.text() == before || self.out_of_time() {
                break;
            }
        }
    }

    fn strip_blank(&mut self) {
        let kept: Vec<String> = self.lines.iter().map(|l| without_comment(l)).filter(|l| !l.trim().is_empty()).collect();
        if kept.len() < self.lines.len() && self.first(std::slice::from_ref(&kept)).is_some() {
            self.lines = kept;
        }
    }

    /// ddmin over the statements in lines `lo..hi`, then into each block left. Returns the
    /// lines removed.
    fn statements(&mut self, lo: usize, hi: usize) -> usize {
        let start_len = self.lines.len();
        let mut hi = hi;
        let mut n = 2usize;
        loop {
            if self.out_of_time() {
                break;
            }
            let st = statements(&self.lines, lo, hi);
            if st.is_empty() {
                break;
            }
            n = n.min(st.len()).max(1);
            // The statements in n groups; try dropping each group.
            let groups: Vec<Vec<(usize, usize)>> = (0..n).map(|g| st[g * st.len() / n..(g + 1) * st.len() / n].to_vec()).filter(|g: &Vec<_>| !g.is_empty()).collect();
            let cands: Vec<Vec<String>> = groups.iter().map(|g| without(&self.lines, g)).collect();
            match self.first(&cands) {
                Some(k) => {
                    let removed: usize = groups[k].iter().map(|(a, b)| b - a).sum();
                    self.lines = cands[k].clone();
                    hi -= removed;
                    n = (n - 1).max(2);
                }
                None if n < st.len() => n = (2 * n).min(st.len()),
                None => break,
            }
        }
        // Into each block that is left: its inside lines (the first and last are its own).
        let mut i = 0;
        loop {
            let st = statements(&self.lines, lo, hi);
            let Some(&(a, b)) = st.get(i) else { break };
            if b - a >= 3 && opens(&self.lines[a]) && closes(&self.lines[b - 1]) {
                let gone = self.statements(a + 1, b - 1);
                hi -= gone;
            }
            i += 1;
            if self.out_of_time() {
                break;
            }
        }
        start_len - self.lines.len()
    }

    /// `param w = 40 in 30..80 "width"`: its value written where `w` is used, its line gone.
    fn inline_params(&mut self) {
        let mut i = 0;
        while i < self.lines.len() && !self.out_of_time() {
            if let Some((name, value)) = param_line(&self.lines[i]) {
                let value = if simple_number(&value) && !value.contains(' ') { value } else { format!("({value})") };
                let cand: Vec<String> = self.lines.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, l)| replace_name(l, &name, &value)).collect();
                if cand.iter().any(|l| param_line(l).is_some_and(|(n, _)| n == name)) {
                    i += 1;
                    continue;
                }
                if self.first(std::slice::from_ref(&cand)).is_some() {
                    self.lines = cand;
                    continue;
                }
            }
            i += 1;
        }
    }

    /// Each comma-separated item of a bracket on one line, dropped.
    fn list_items(&mut self) {
        let mut i = 0;
        while i < self.lines.len() && !self.out_of_time() {
            let cands: Vec<Vec<String>> = item_removals(&self.lines[i])
                .into_iter()
                .map(|l| {
                    let mut c = self.lines.clone();
                    c[i] = l;
                    c
                })
                .collect();
            match self.first(&cands) {
                Some(k) => self.lines = cands[k].clone(),
                None => i += 1,
            }
        }
    }

    /// Each number simpler: whole, one significant figure, then half. Sums of plain numbers
    /// (`3 - 1 * 1`, what inlining leaves) are worked out first.
    fn numbers(&mut self) {
        let mut i = 0;
        while i < self.lines.len() && !self.out_of_time() {
            if let Some(folded) = fold_arithmetic(&self.lines[i]) {
                let mut c = self.lines.clone();
                c[i] = folded;
                if self.first(std::slice::from_ref(&c)).is_some() {
                    self.lines = c;
                    continue;
                }
            }
            let mut changed = false;
            for (a, b) in number_spans(&self.lines[i]) {
                let line = &self.lines[i];
                let Ok(x) = line[a..b].replace('_', "").parse::<f64>() else { continue };
                let cands: Vec<Vec<String>> = simpler(x)
                    .into_iter()
                    .map(|y| {
                        let mut c = self.lines.clone();
                        c[i] = format!("{}{}{}", &line[..a], fmt_num(y), &line[b..]);
                        c
                    })
                    .collect();
                if let Some(k) = self.first(&cands) {
                    self.lines = cands[k].clone();
                    changed = true;
                    break;
                }
            }
            if !changed {
                i += 1;
            }
        }
    }
}

/// The files a design includes (`include "parts/a.weave" ...`), as written.
fn include_paths(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.trim_start().strip_prefix("include ")).filter_map(|r| r.trim_start().strip_prefix('"')).filter_map(|r| r.split_once('"')).map(|(p, _)| p.to_string()).collect()
}

/// The line without its `// comment`, outside strings.
fn without_comment(line: &str) -> String {
    let mut in_str = false;
    let b = line.as_bytes();
    for i in 0..b.len() {
        if b[i] == b'"' {
            in_str = !in_str;
        } else if !in_str && b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            return line[..i].trim_end().to_string();
        }
    }
    line.to_string()
}

fn join(lines: &[String]) -> String {
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

/// The lines without the ranges.
fn without(lines: &[String], ranges: &[(usize, usize)]) -> Vec<String> {
    lines.iter().enumerate().filter(|(k, _)| !ranges.iter().any(|(a, b)| a <= k && k < b)).map(|(_, l)| l.clone()).collect()
}

/// How much a line opens brackets (positive) or closes them, outside strings and comments.
fn depth_change(line: &str) -> i32 {
    let mut d = 0;
    let mut in_str = false;
    let mut prev = ' ';
    for c in line.chars() {
        if in_str {
            if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
        } else if c == '/' && prev == '/' {
            break;
        } else if matches!(c, '(' | '[' | '{') {
            d += 1;
        } else if matches!(c, ')' | ']' | '}') {
            d -= 1;
        }
        prev = c;
    }
    d
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn opens(line: &str) -> bool {
    line.trim_end().ends_with(['{', '[', '('])
}

fn closes(line: &str) -> bool {
    line.trim_start().starts_with(['}', ']', ')'])
}

/// The statements in lines `lo..hi` at their own level: each from its first line to where its
/// brackets close and the lines indented deeper under it (which continue it) end.
pub fn statements(lines: &[String], lo: usize, hi: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = lo;
    while i < hi {
        let start = i;
        let ind = indent(&lines[i]);
        let mut depth = depth_change(&lines[i]);
        i += 1;
        while i < hi {
            let l = &lines[i];
            if depth > 0 || (!l.trim().is_empty() && indent(l) > ind && !closes(l)) {
                depth += depth_change(l);
                i += 1;
            } else {
                break;
            }
        }
        out.push((start, i));
    }
    out
}

/// `param name = value [in lo..hi] ["text"]` or a top-level `let name = value`: name and value.
fn param_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("param ").or_else(|| line.strip_prefix("let "))?;
    let (name, rest) = rest.split_once('=')?;
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    // The value ends at ` in ` (its range), a string (its description) or a comment.
    let mut end = rest.len();
    for pat in [" in ", "\"", "//"] {
        if let Some(k) = rest.find(pat) {
            end = end.min(k);
        }
    }
    let value = rest[..end].trim();
    (!value.is_empty()).then(|| (name.to_string(), value.to_string()))
}

fn simple_number(s: &str) -> bool {
    let t = s.trim();
    let num_end = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '_')).unwrap_or(t.len());
    num_end > 0 && t[..num_end].replace('_', "").parse::<f64>().is_ok() && t[num_end..].trim().chars().all(|c| c.is_ascii_alphabetic())
}

/// `name` replaced by `value` where it is a whole word, outside strings, and not a key
/// (`name:`) or a member (`.name`).
fn replace_name(line: &str, name: &str, value: &str) -> String {
    let b = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    let mut in_str = false;
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            in_str = !in_str;
        }
        if !in_str && line[i..].starts_with(name) && (i == 0 || (!word(b[i - 1]) && b[i - 1] != b'.')) && b.get(i + name.len()).is_none_or(|&n| !word(n)) {
            let after = line[i + name.len()..].trim_start();
            let key = after.starts_with(':') && !after.starts_with("::");
            if !key {
                out.push_str(value);
                i += name.len();
                continue;
            }
        }
        out.push(c as char);
        i += 1;
    }
    out
}

/// The line with one comma-separated item of one of its brackets left out, each way.
fn item_removals(line: &str) -> Vec<String> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut stack: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut in_str = false;
    for (i, &c) in b.iter().enumerate() {
        if c == b'"' {
            in_str = !in_str;
            continue;
        }
        if in_str {
            continue;
        }
        match c {
            b'(' | b'[' | b'{' => stack.push((i, Vec::new())),
            b',' => {
                if let Some(top) = stack.last_mut() {
                    top.1.push(i);
                }
            }
            b')' | b']' | b'}' => {
                if let Some((open, commas)) = stack.pop() {
                    if commas.is_empty() {
                        continue;
                    }
                    // Items between open, commas, close.
                    let mut bounds = vec![open];
                    bounds.extend(&commas);
                    bounds.push(i);
                    for k in (0..bounds.len() - 1).rev() {
                        let (a, z) = (bounds[k], bounds[k + 1]);
                        // Drop the item and one comma beside it.
                        let s = if k == 0 { format!("{}{}", &line[..a + 1], line[z + 1..].trim_start()) } else { format!("{}{}", &line[..a], &line[z..]) };
                        out.push(s);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Byte ranges of the number literals in a line (not in strings, names or codes such as M4).
fn number_spans(line: &str) -> Vec<(usize, usize)> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            in_str = !in_str;
            i += 1;
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            break;
        }
        let after_word = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || (b[i - 1] == b'.' && (i < 2 || b[i - 2] != b'.')));
        if !in_str && c.is_ascii_digit() && !after_word {
            let a = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_' || (b[i] == b'.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit()))) {
                i += 1;
            }
            // `1..5` is a range: the dot is not part of the number.
            out.push((a, i));
            continue;
        }
        i += 1;
    }
    out
}

/// The line with each run of plain-number arithmetic (`3 - 1 * 1`, `(2 + 2)`) worked out;
/// `None` when there is none.
fn fold_arithmetic(line: &str) -> Option<String> {
    let re = regex::Regex::new(r"(?:\(\s*)?\d+(?:\.\d+)?(?:\s*[-+*/]\s*(?:\(\s*)?\d+(?:\.\d+)?(?:\s*\))?)+(?:\s*\))?").ok()?;
    let mut out = String::new();
    let mut last = 0;
    let mut any = false;
    for m in re.find_iter(line) {
        // A bracket it opens or closes without the other is the line's, not its own.
        let (mut a, mut z) = (m.start(), m.end());
        let opens = line[a..z].matches('(').count() as i64 - line[a..z].matches(')').count() as i64;
        if opens > 0 && line[a..].starts_with('(') {
            a += 1 + line[a + 1..z].len() - line[a + 1..z].trim_start().len();
        } else if opens < 0 && line[..z].ends_with(')') {
            z = a + line[a..z - 1].trim_end().len();
        }
        if a >= z {
            continue;
        }
        // Not part of a name or a range (`a1 + 2`, `1..5`), and its brackets balanced.
        let before = line[..a].chars().next_back();
        let after = line[z..].chars().next();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') || after.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let text = &line[a..z];
        if text.matches('(').count() != text.matches(')').count() {
            continue;
        }
        // Precedence with what is around it: `w / 2 * 3` and `1 + 2 * w` are not `w / 6` and
        // `3 * w`; after a minus only a product folds (`w - 1 + 2` is not `w - 3`).
        let op_before = line[..a].trim_end().chars().next_back();
        let op_after = line[z..].trim_start().chars().next();
        let sum = text.trim_start_matches(['(', ' ']).contains(['+', '-']);
        if matches!(op_before, Some('*' | '/')) || matches!(op_after, Some('*' | '/')) || (op_before == Some('-') && sum) {
            continue;
        }
        let Some(v) = eval_arith(text) else { continue };
        if !v.is_finite() || v < 0.0 {
            continue;
        }
        out.push_str(&line[last..a]);
        out.push_str(&fmt_num((v * 1e6).round() / 1e6));
        last = z;
        any = true;
    }
    out.push_str(&line[last..]);
    any.then_some(out)
}

/// `+ - * /` and brackets over numbers.
fn eval_arith(s: &str) -> Option<f64> {
    fn expr(t: &[u8], i: &mut usize) -> Option<f64> {
        let mut v = term(t, i)?;
        loop {
            skip(t, i);
            match t.get(*i) {
                Some(b'+') => {
                    *i += 1;
                    v += term(t, i)?;
                }
                Some(b'-') => {
                    *i += 1;
                    v -= term(t, i)?;
                }
                _ => return Some(v),
            }
        }
    }
    fn term(t: &[u8], i: &mut usize) -> Option<f64> {
        let mut v = atom(t, i)?;
        loop {
            skip(t, i);
            match t.get(*i) {
                Some(b'*') => {
                    *i += 1;
                    v *= atom(t, i)?;
                }
                Some(b'/') => {
                    *i += 1;
                    v /= atom(t, i)?;
                }
                _ => return Some(v),
            }
        }
    }
    fn atom(t: &[u8], i: &mut usize) -> Option<f64> {
        skip(t, i);
        if t.get(*i) == Some(&b'(') {
            *i += 1;
            let v = expr(t, i)?;
            skip(t, i);
            (t.get(*i) == Some(&b')')).then(|| *i += 1)?;
            return Some(v);
        }
        let a = *i;
        while *i < t.len() && (t[*i].is_ascii_digit() || t[*i] == b'.') {
            *i += 1;
        }
        std::str::from_utf8(&t[a..*i]).ok()?.parse().ok()
    }
    fn skip(t: &[u8], i: &mut usize) {
        while t.get(*i) == Some(&b' ') {
            *i += 1;
        }
    }
    let t = s.as_bytes();
    let mut i = 0;
    let v = expr(t, &mut i)?;
    skip(t, &mut i);
    (i == t.len()).then_some(v)
}

/// Simpler values to try for `x`, simplest first.
fn simpler(x: f64) -> Vec<f64> {
    let mut v: Vec<f64> = Vec::new();
    let mut push = |y: f64| {
        if y != x && y >= 0.0 && !v.contains(&y) {
            v.push(y);
        }
    };
    if x.fract() != 0.0 {
        push(x.round().max(1.0));
    }
    if x >= 10.0 {
        let p = 10f64.powi(x.dlog10().floor() as i32);
        push((x / p).round() * p);
    }
    if x >= 2.0 {
        push((x / 2.0).round());
    }
    v
}

fn fmt_num(y: f64) -> String {
    ploceus_lang::units::trim(y)
}

pub fn parse_secs(s: &str) -> Option<f64> {
    let t = s.trim();
    if let Some(m) = t.strip_suffix("min") {
        return m.parse::<f64>().ok().map(|m| m * 60.0);
    }
    if let Some(m) = t.strip_suffix('m') {
        return m.parse::<f64>().ok().map(|m| m * 60.0);
    }
    t.strip_suffix('s').unwrap_or(t).parse().ok()
}

/// Tries left beside a design by a `ploceus reduce` that was killed (a shell call that timed
/// out): `.ploceus-reduce-<pid>-<n>.tmp` of a process that is gone (read from /proc; where there
/// is none, nothing is removed).
fn remove_stale_tries(dir: &Path) {
    if !Path::new("/proc/self").exists() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix(".ploceus-reduce-").filter(|n| n.ends_with(".tmp")).and_then(|n| n.split('-').next()) else { continue };
        if pid.parse::<u32>().is_ok() && !Path::new("/proc").join(pid).exists() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// A command's arguments: its one file (first or after the options) and its options, checked:
/// an option it does not take, an option without its value, a second file, or no file is an
/// error (said, not ignored).
pub struct Args {
    pub file: String,
    vals: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Args {
    pub fn parse(args: &[String], valued: &[&str], plain: &[&str]) -> Result<Args, String> {
        let (mut file, mut vals, mut flags) = (None, Vec::new(), Vec::new());
        let mut k = 0;
        while k < args.len() {
            let a = args[k].as_str();
            if valued.contains(&a) {
                match args.get(k + 1).filter(|v| !valued.contains(&v.as_str()) && !plain.contains(&v.as_str())) {
                    Some(v) => vals.push((a.to_string(), v.clone())),
                    None => return Err(format!("`{a}` needs a value")),
                }
                k += 2;
                continue;
            }
            if plain.contains(&a) {
                flags.push(a.to_string());
            } else if a.starts_with('-') && a.len() > 1 {
                return Err(format!("`{a}` is not an option here"));
            } else if let Some(f) = &file {
                return Err(format!("one design at a time (`{f}`, then `{a}`)"));
            } else {
                file = Some(a.to_string());
            }
            k += 1;
        }
        Ok(Args { file: file.ok_or("no design file given")?, vals, flags })
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.vals.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    pub fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }
}

/// Writes the reproduction of the reduced design's kernel refusal into `emit`: `repro.weave`,
/// then (from `ploceus explain` on it) the failing operation's operands, `call.txt`,
/// `failure.json` and `regression.rs`, a kernel test that replays it and checks its signature.
fn emit_repro(exe: &Path, beside: &Path, text: &str, emit: &Path, code: &str, feature: &str, sig: &str) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(emit).map_err(|e| format!("{}: {e}", emit.display()))?;
    std::fs::write(emit.join("repro.weave"), text).map_err(|e| e.to_string())?;
    // Explained beside the original, so the files it uses are found.
    let dir = beside.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".ploceus-reduce-{}-repro.tmp", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    let work = emit.join("explain");
    let mut cmd = Command::new(exe);
    cmd.arg("explain").arg(&tmp).arg("--out").arg(&work).arg("--no-render").env("PLOCEUS_NO_HISTORY", "1").env("PLOCEUS_SIM_CACHE", "off");
    if feature != "-" {
        cmd.arg("--feature").arg(feature);
    }
    let (status, out, err, _) = run_capped(cmd, Duration::from_secs(300));
    let _ = std::fs::remove_file(&tmp);
    let fixture = work.join("fixture");
    if status.is_none() || !fixture.join("call.txt").exists() {
        let why = out.lines().chain(err.lines()).rev().find(|l| !l.trim().is_empty()).unwrap_or("").to_string();
        return Err(format!("`ploceus explain` kept no kernel failure for {code} {feature}: {why}"));
    }
    let mut copied = Vec::new();
    for f in std::fs::read_dir(&fixture).map_err(|e| e.to_string())?.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name == "repro.rs" {
            continue;
        }
        std::fs::copy(f.path(), emit.join(&name)).map_err(|e| format!("{name}: {e}"))?;
        copied.push(name);
    }
    copied.sort();
    let _ = std::fs::remove_dir_all(&work);
    let json = std::fs::read_to_string(emit.join("failure.json")).unwrap_or_default();
    let got = ploceus_kernel::Fault::signature_in_json(&json).unwrap_or_default();
    let abs = std::fs::canonicalize(emit).unwrap_or(emit.to_path_buf());
    let name: String = format!("{}_{}", code.to_ascii_lowercase(), feature).chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    // The test reads the fixture where `--promote` puts it (tests/fixtures/<name>, kept in
    // git), not this scratch folder, and expects what the fixture itself replays to.
    let expect = if got.is_empty() { sig } else { got.as_str() };
    let test = format!(
        "// `ploceus reduce`: {code} at {feature}, failure {expect}.\n// Keep it: cargo run --profile iter -p ploceus-kernel --example replay -- {dir} --promote {name}\n// (copies the fixture to crates/ploceus-kernel/tests/fixtures/{name}, which every_fixture_replays_as_expected\n// already replays), then paste this test into crates/ploceus-kernel/tests/fixtures.rs if it needs its own name.\n#[test]\nfn reduced_{name}() {{\n    let fx = ploceus_kernel::snapshot::load(&std::path::Path::new(env!(\"CARGO_MANIFEST_DIR\")).join(\"tests/fixtures/{name}\")).unwrap();\n    match fx.replay() {{\n        ploceus_kernel::snapshot::Replay::Failed(e) => assert_eq!(e.fault.signature(), {expect:?}, \"{{e}}\"),\n        ploceus_kernel::snapshot::Replay::Built(_, ok) => assert!(ok, \"builds, but not a valid solid\"),\n    }}\n}}\n",
        dir = abs.display().to_string()
    );
    std::fs::write(emit.join("regression.rs"), test).map_err(|e| e.to_string())?;
    let mut lines = vec![format!("reproduction: {} (repro.weave, {}, regression.rs)", abs.display(), copied.join(", "))];
    if got != sig {
        lines.push(format!("warning: the kernel operation explain kept fails as {got}, not {sig} (the build's refusal came from another call)"));
    }
    lines.push(format!("  replay: cargo run --profile iter -p ploceus-kernel --example replay -- {}", abs.display()));
    Ok(lines)
}

fn describe(t: &Trial) -> String {
    match t.outcome.status {
        Status::Valid => "valid".into(),
        Status::Crashed => match &t.panic {
            Some(p) => format!("crashed (panicked at {p})"),
            None => format!("crashed: {}", t.outcome.detail.chars().take(160).collect::<String>()),
        },
        _ => format!("{}: {}", crate::validation::corpus::expect_of(&t.outcome), t.outcome.detail.chars().take(160).collect::<String>()),
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let a = match Args::parse(args, &["--keep", "-o", "--out", "--emit", "--time", "--jobs", "--cap"], &["--loose"]) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let flag = |n: &str| a.get(n).map(str::to_string);
    let path = a.file.clone();
    let Some(keep) = flag("--keep") else {
        eprintln!("--keep is needed: what the smaller design must still show (a code like E0520, panic, invalid, timeout, or a regular expression on the digest)\n{USAGE}");
        return ExitCode::from(2);
    };
    let mut keep = match Keep::parse(&keep) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let Some(time) = parse_secs(&flag("--time").unwrap_or_else(|| "60s".into())) else {
        eprintln!("--time takes seconds or minutes: 90s, 5m");
        return ExitCode::from(2);
    };
    let jobs = match flag("--jobs").map(|j| j.parse::<usize>()) {
        None => std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4)),
        Some(Ok(j)) if j > 0 => j,
        Some(_) => {
            eprintln!("--jobs takes a whole number of builds at once, e.g. --jobs 2");
            return ExitCode::from(2);
        }
    };
    let cap_given = match flag("--cap").map(|c| parse_secs(&c)) {
        None => None,
        Some(Some(c)) if c > 0.0 => Some(c),
        Some(_) => {
            eprintln!("--cap takes seconds or minutes per build: 20s, 2m");
            return ExitCode::from(2);
        }
    };
    let src = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let file = PathBuf::from(&path);
    remove_stale_tries(file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")));
    let exe = crate::validation::pool::exe();
    let meshes = matches!(keep, Keep::Invalid);
    let t0 = Instant::now();
    // The design as it is: it must show the problem, and its time sets each try's cap.
    // A hang is the problem itself with `--keep timeout`: the first build gets the per-build
    // cap too (else it would use up all of `--time`).
    let timeout_cap = matches!(keep, Keep::Timeout).then(|| cap_given.unwrap_or(20.0));
    let first = try_build(&exe, &file, &src, meshes, Duration::from_secs_f64(timeout_cap.unwrap_or(time.max(10.0))));
    if let Keep::Panic(at) = &mut keep {
        *at = first.panic.clone();
    }
    // The same refusal: its message as the first build gives it (unless `--loose`).
    if let Keep::Code(c, msg, sig) = &mut keep
        && !a.has("--loose")
    {
        *msg = messages(&first.digest, c).into_iter().next();
        // And the same kernel failure: the first refusal with that code that has a signature.
        *sig = first.signatures.iter().find(|(rc, _, _)| rc == c).map(|x| x.2.clone());
    }
    if !keep.holds(&first) {
        println!("not reproduced: {path} came to {} (--keep wants it to show the problem it is reduced for)", describe(&first));
        return ExitCode::from(2);
    }
    let cap = cap_given.or(timeout_cap).unwrap_or_else(|| (first.wall_ms * 3.0 / 1e3).clamp(5.0, 60.0));
    let deadline = t0 + Duration::from_secs_f64(time);
    let test = |text: &str| keep.holds(&try_build(&exe, &file, text, meshes, Duration::from_secs_f64(cap)));
    let mut r = Reducer::new(&src, &test, jobs, deadline);
    r.run();
    let mut out = r.text();
    let mut tries = r.tries.load(Ordering::Relaxed);
    let mut timed_out = r.out_of_time();
    // Then each file it still includes, in place (a copy beside it, so its own `use` lines
    // resolve), the design pointing at the copy.
    let dir = file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf();
    let mut included: Vec<(String, String, String)> = Vec::new();
    for inc in include_paths(&out) {
        if timed_out {
            break;
        }
        let Ok(inc_src) = std::fs::read_to_string(dir.join(&inc)) else { continue };
        static K: AtomicUsize = AtomicUsize::new(0);
        let main = out.clone();
        let test_inc = |text: &str| {
            let rel = Path::new(&inc).with_file_name(format!(".ploceus-reduce-{}-inc{}.tmp", std::process::id(), K.fetch_add(1, Ordering::Relaxed)));
            let tmp = dir.join(&rel);
            if std::fs::write(&tmp, text).is_err() {
                return false;
            }
            let t = try_build(&exe, &file, &main.replace(&format!("\"{inc}\""), &format!("\"{}\"", rel.display())), meshes, Duration::from_secs_f64(cap));
            let _ = std::fs::remove_file(&tmp);
            keep.holds(&t)
        };
        let mut ri = Reducer::new(&inc_src, &test_inc, jobs, deadline);
        ri.run();
        tries += ri.tries.load(Ordering::Relaxed);
        timed_out = ri.out_of_time();
        let reduced = ri.text();
        if reduced.trim() != inc_src.trim() {
            // Written beside the original, and the design pointed at it.
            let name = Path::new(&inc).with_extension("reduced.weave").display().to_string();
            if std::fs::write(dir.join(&name), &reduced).is_ok() {
                out = out.replace(&format!("\"{inc}\""), &format!("\"{name}\""));
                included.push((inc.clone(), name, reduced));
            }
        }
    }
    let last = try_build(&exe, &file, &out, meshes, Duration::from_secs_f64(cap.max(10.0)));
    let (l0, l1) = (src.lines().filter(|l| !l.trim().is_empty()).count(), out.lines().count());
    let mut o = String::new();
    let _ = writeln!(
        o,
        "reduced {path}: {l0} -> {l1} lines, {} -> {} chars ({:.0}% smaller), {} builds in {:.0} s{}",
        src.len(),
        out.len(),
        100.0 * (1.0 - out.len() as f64 / src.len().max(1) as f64),
        tries + 2,
        t0.elapsed().as_secs_f64(),
        if timed_out { " (stopped at the --time limit: run it again on the output to go further)" } else { "" }
    );
    let _ = writeln!(o, "still: {}", describe(&last));
    if let Keep::Code(c, _, Some(sig)) = &keep {
        let _ = writeln!(o, "same failure: {c} {sig}");
    }
    if !keep.holds(&last) {
        let _ = writeln!(o, "warning: the last build of the result did not show the problem (it is flaky: a wall-clock limit, or load)");
    }
    for (inc, name, _) in &included {
        let _ = writeln!(o, "reduced the included {inc} too: wrote {} (the design includes it now)", dir.join(name).display());
    }
    if out.contains("use \"") {
        let _ = writeln!(o, "note: files brought in by `use` are not reduced");
    }
    if let Some(dest) = flag("-o").or_else(|| flag("--out")) {
        if let Err(e) = std::fs::write(&dest, &out) {
            eprintln!("cannot write {dest}: {e}");
            return ExitCode::FAILURE;
        }
        let _ = writeln!(o, "wrote {dest}");
    }
    // The reproduction of a kernel refusal: design, operands, record, test.
    if let Keep::Code(c, _, Some(sig)) = &keep
        && let Some((code, fpath, _)) = last.signatures.iter().find(|(rc, _, rs)| rc == c && rs == sig)
    {
        let stem = file.file_stem().map_or("design".into(), |s| s.to_string_lossy().into_owned());
        let emit = PathBuf::from(flag("--emit").unwrap_or_else(|| format!(".ploceus-reduce/{stem}")));
        match emit_repro(&exe, &file, &out, &emit, code, fpath, sig) {
            Ok(lines) => {
                for l in lines {
                    let _ = writeln!(o, "{l}");
                }
            }
            Err(e) => {
                let _ = writeln!(o, "reproduction not written: {e}");
            }
        }
    }
    let _ = writeln!(o, "---- smallest design ----");
    o.push_str(&out);
    for (_, name, text) in &included {
        let _ = writeln!(o, "---- {name} ----");
        o.push_str(text);
    }
    print!("{o}");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(str::to_string).collect()
    }

    #[test]
    fn statements_take_blocks_and_continuation_lines_whole() {
        let l = lines("design t\nparam w = 4\npart a material PLA {\n  b = box(w, 2,\n    h: 3)\n  c = fillet b.top.edges 1\n    at {x: 1}\n}\ncheck width(a) > 1");
        assert_eq!(statements(&l, 0, l.len()), vec![(0, 1), (1, 2), (2, 8), (8, 9)]);
        assert_eq!(statements(&l, 3, 7), vec![(3, 5), (5, 7)]);
    }

    #[test]
    fn params_lists_and_numbers() {
        assert_eq!(param_line("param plate_w   = 40 in 30..80 \"wide\""), Some(("plate_w".into(), "40".into())));
        assert_eq!(param_line("param r = w / 2"), Some(("r".into(), "w / 2".into())));
        assert_eq!(param_line("let pitch = mw/1 + 1"), Some(("pitch".into(), "mw/1 + 1".into())));
        assert_eq!(param_line("  let inner = 2"), None);
        assert_eq!(include_paths("design d\ninclude \"parts/a.weave\" (n: 2) as b\nuse \"p.weave\""), vec!["parts/a.weave".to_string()]);
        assert_eq!(without_comment("a = \"x // y\" // note"), "a = \"x // y\"");
        assert_eq!(replace_name("b = box(w, d, h: w) at {w: w}", "w", "40"), "b = box(40, d, h: 40) at {w: 40}");
        assert_eq!(replace_name("x = a.w + w2 + \"w\"", "w", "1"), "x = a.w + w2 + \"w\"");
        let items = item_removals("b = box(1, 2, h: 3)");
        assert!(items.contains(&"b = box(1, 2)".to_string()), "{items:?}");
        assert!(items.contains(&"b = box(2, h: 3)".to_string()), "{items:?}");
        assert_eq!(number_spans("x = M4 hole 2.5 at 10..20 E0520"), vec![(12, 15), (19, 21), (23, 25)]);
        assert_eq!(simpler(37.3), vec![37.0, 40.0, 19.0]);
        assert_eq!(simpler(1.0), Vec::<f64>::new());
        assert_eq!(fold_arithmetic("b = box(3 - 1 * 1, 2 / 4, h: 2) at {x: -3 / 2}").as_deref(), Some("b = box(2, 0.5, h: 2) at {x: -1.5}"));
        assert_eq!(fold_arithmetic("b = box(w - 1 * 2, a1 + 2, h: 2)").as_deref(), Some("b = box(w - 2, a1 + 2, h: 2)"));
        assert_eq!(fold_arithmetic("p in 1..5"), None);
        assert_eq!(fold_arithmetic("x = w - 1 + 2"), None);
        assert_eq!(fold_arithmetic("x = w / 2 * 3 + 1 + 2 * w"), None);
        assert_eq!(fold_arithmetic("x = w + (1 + 2)").as_deref(), Some("x = w + 3"));
    }

    #[test]
    fn ddmin_finds_the_two_lines_that_matter() {
        // A stand-in for a build: the problem shows while lines `b` and `f` are both there.
        let text = "a\nb\nc\nd\ne\nf\ng\nh\n";
        let test = |t: &str| t.lines().any(|l| l == "b") && t.lines().any(|l| l == "f");
        let mut r = Reducer::new(text, &test, 2, Instant::now() + Duration::from_secs(10));
        r.run();
        assert_eq!(r.text(), "b\nf\n");
    }

    #[test]
    fn keep_parses() {
        assert!(matches!(Keep::parse("E0520"), Ok(Keep::Code(_, None, None))));
        let d = "problems\nerror[E0904] stand.col_v: the fillet would leave a step (near (15.00, -11.75, 210.68)): not built\n   = fix: x";
        assert_eq!(messages(d, "E0904"), vec!["the fillet would leave a step (near (#, #, #)): not built | x".to_string()]);
        assert!(messages(d, "E0520").is_empty());
        assert!(matches!(Keep::parse("panic"), Ok(Keep::Panic(None))));
        assert!(matches!(Keep::parse("zero thickness.*edge"), Ok(Keep::Pattern(_))));
        assert!(Keep::parse("(unclosed").is_err());
    }
}
