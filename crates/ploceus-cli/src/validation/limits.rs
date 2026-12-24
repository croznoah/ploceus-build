//! `ploceus limits`: per corpus design, the fillet radius, chamfer size or shell thickness where
//! each such line starts refusing, and whether that limit is geometric (the material runs out:
//! correct) or a kernel limit (something the kernel does not build yet, or gets wrong).
//!
//!     ploceus limits [--root dir] [--only text] [--sample] [--jobs n] [--max-lines 4] [--steps 7]
//!                  [--grow 32] [--out limits.tsv]
//!
//! For each `name = fillet|chamfer <edges> <size>` and `name = shell <faces> <thickness>` line
//! of a design the manifest expects to build (at most `--max-lines` per design), the size on
//! that line alone is replaced by a number: doubled from its value until the build refuses
//! (at most `--grow` times the value), then bisected between the last size that built and the
//! first that refused, `--steps` times. One build above the limit (1.5 x) checks the refusal
//! holds there too.
//!
//! Each limit is classed by the refusal at it:
//!
//! - `geometric`: the refusal says the material runs out (a face only so wide, a corner
//!   tighter than the round, walls that would meet, no ball that touches both faces). When
//!   it names the largest size that fits, that number is checked against the limit found: a
//!   stated largest size that itself refuses is `inconsistent` (the fix line would not build).
//! - `kernel`: a refusal for something not built yet (E0904, "is not built"), an invalid
//!   solid (E0598), an unexplained refusal, a crash or a timeout: the kernel stops before the
//!   geometry does.
//! - `none`: still building at `--grow` times the value.
//! - `non-monotonic`: refused at the limit but built again at 1.5 x: the kernel's limit is
//!   not where the material runs out.
//!
//! Exit status 1 when any limit is `inconsistent` or a build failed (invalid, unexplained,
//! crashed).

use super::manifest;
use super::outcome::{Outcome, Status};
use super::{flag, pool};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

/// One size to bisect: the design, the line (0-based), the kind and the value on it.
#[derive(Clone, Debug)]
pub struct Target {
    pub design: PathBuf,
    pub line: usize,
    pub feature: String,
    pub kind: &'static str,
    pub value: f64,
}

/// The fillet, chamfer and shell lines of `src` whose size is a number or a param (or
/// `let`) with a plain value: (line, feature, kind, value).
pub fn targets(src: &str) -> Vec<(usize, String, &'static str, f64)> {
    let mut vals: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    for l in src.lines() {
        let t = l.trim();
        let rest = t.strip_prefix("param ").or_else(|| t.strip_prefix("let "));
        if let Some(r) = rest
            && let Some((n, v)) = r.split_once('=')
            && let Some(v) = v.split_whitespace().next().and_then(|v| v.trim_end_matches("mm").parse::<f64>().ok())
        {
            vals.insert(n.trim().to_string(), v);
        }
    }
    let mut out = Vec::new();
    for (i, l) in src.lines().enumerate() {
        let code = l.split("//").next().unwrap_or("").trim();
        let Some((name, rhs)) = code.split_once('=') else { continue };
        let name = name.trim();
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let rhs = rhs.trim();
        let kind = if rhs.starts_with("fillet ") {
            "fillet"
        } else if rhs.starts_with("chamfer ") {
            "chamfer"
        } else if rhs.starts_with("shell ") {
            "shell"
        } else {
            continue;
        };
        let Some(last) = rhs.split_whitespace().last() else { continue };
        let last = last.trim_end_matches("mm");
        let v = last.parse::<f64>().ok().or_else(|| vals.get(last).copied());
        if let Some(v) = v.filter(|v| *v > 0.0) {
            out.push((i, name.to_string(), kind, v));
        }
    }
    out
}

/// `src` with the size at the end of line `line` replaced by `v`.
pub fn with_size(src: &str, line: usize, v: f64) -> String {
    let mut out = String::new();
    for (i, l) in src.lines().enumerate() {
        if i == line {
            let (code, comment) = match l.find("//") {
                Some(k) => (&l[..k], &l[k..]),
                None => (l, ""),
            };
            let code = code.trim_end();
            let cut = code.rfind(char::is_whitespace).map_or(code.len(), |k| k + 1);
            let _ = writeln!(out, "{}{} {comment}", &code[..cut], fmt(v));
        } else {
            out.push_str(l);
            out.push('\n');
        }
    }
    out
}

fn fmt(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The class of a limit from the refusal at it (see the module docs), and the largest size
/// the refusal says fits, if it names one.
pub fn class_of(o: &Outcome) -> (&'static str, Option<f64>) {
    let d = o.detail.as_str();
    let stated = ["largest fillet that fits there is just under ", "largest chamfer that fits there is just under ", "make the walls thinner than "]
        .iter()
        .find_map(|p| d.find(p).map(|k| &d[k + p.len()..]))
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.trim_end_matches(['.', ',', ';']).parse::<f64>().ok());
    let class = match o.status {
        Status::Refused => {
            // The kernel's own limits: not built yet, its tolerance (faces too close to tell
            // apart), a boolean or check that failed inside the blend.
            let kernel = o.codes.iter().any(|c| c == "E0904" || c == "E0597" || c == "E0598" || c == "E0662")
                || ["not built", "nearly touch", "too close to tell", "invalid body", "Euler", "kernel", "cannot settle", "which shell does not", "could not"].iter().any(|k| d.contains(k));
            // The material running out: a face only so wide, a corner tighter than the round,
            // walls meeting, a wall eaten through, a point where the solid would pinch.
            let geometric = ["does not fit", "tighter than", "would meet", "as thick as the part", "no ball of that size", "eats", "would vanish", "zero thickness", "pinch", "thinner than"].iter().any(|k| d.contains(k))
                || d.contains("only ") && d.contains(" wide");
            if kernel {
                "kernel"
            } else if geometric {
                "geometric"
            } else {
                "other refusal"
            }
        }
        Status::Timeout => "kernel",
        Status::Valid => "none",
        _ => "kernel",
    };
    (class, stated)
}

/// What bisecting one target came to.
#[derive(Clone, Debug)]
pub struct Limit {
    pub target: Target,
    /// The largest size that built, the first that refused (None: none refused).
    pub ok: f64,
    pub refused: Option<(f64, Outcome)>,
    pub class: &'static str,
    pub stated: Option<f64>,
    pub note: String,
    pub builds: usize,
    pub failed: Vec<String>,
}

fn bisect(exe: &Path, t: &Target, src: &str, steps: usize, grow: f64, cap: Duration, n: usize) -> Limit {
    let dir = t.design.parent().unwrap_or(Path::new("."));
    let mut builds = 0;
    let mut failed = Vec::new();
    let mut build = |v: f64| -> Outcome {
        builds += 1;
        let tmp = dir.join(format!(".ploceus-reduce-limits-{}-{n}-{builds}.tmp", std::process::id()));
        let _ = std::fs::write(&tmp, with_size(src, t.line, v));
        let (o, _) = pool::build(exe, &tmp, &[], true, cap);
        let _ = std::fs::remove_file(&tmp);
        if o.status.is_failure() {
            failed.push(format!("{} {} at {}: {}: {}", t.design.display(), t.feature, fmt(v), o.status.word(), o.detail));
        }
        o
    };
    let first = build(t.value);
    if first.status != Status::Valid {
        return Limit { target: t.clone(), ok: 0.0, refused: Some((t.value, first.clone())), class: "skipped", stated: None, note: format!("does not build at its own value: {}", first.status.word()), builds, failed };
    }
    let (mut ok, mut bad) = (t.value, None::<(f64, Outcome)>);
    let mut v = t.value;
    while v < t.value * grow {
        v *= 2.0;
        let o = build(v);
        if o.status == Status::Valid {
            ok = v;
        } else {
            bad = Some((v, o));
            break;
        }
    }
    let Some((mut hi, mut at)) = bad else {
        return Limit { target: t.clone(), ok, refused: None, class: "none", stated: None, note: format!("builds at {} x its value", grow), builds, failed };
    };
    for _ in 0..steps {
        let mid = 0.5 * (ok + hi);
        let o = build(mid);
        if o.status == Status::Valid {
            ok = mid;
        } else {
            hi = mid;
            at = o;
        }
    }
    let (mut class, stated) = class_of(&at);
    let mut note = String::new();
    // Above the limit the refusal must hold.
    let above = build(hi * 1.5);
    if above.status == Status::Valid {
        class = "non-monotonic";
        let _ = write!(note, "builds again at {}", fmt(hi * 1.5));
    }
    // A stated largest size must itself build (within the bisection's precision).
    if class == "geometric"
        && let Some(s) = stated
        && s < ok * 0.98
        && s > 0.0
    {
        // A smaller stated size than one that built is only a conservative fix line.
        let _ = write!(note, "stated {} (conservative: {} built)", fmt(s), fmt(ok));
    } else if class == "geometric"
        && let Some(s) = stated
        && s > hi * 1.02
    {
        let o = build(s * 0.999);
        if o.status != Status::Valid {
            class = "inconsistent";
            let _ = write!(note, "the fix names {} but {} refuses", fmt(s), fmt(s * 0.999));
        }
    }
    Limit { target: t.clone(), ok, refused: Some((hi, at)), class, stated, note, builds, failed }
}

pub fn run(args: &[String]) -> ExitCode {
    let root = PathBuf::from(flag(args, "--root").unwrap_or("."));
    let has = |a: &str| args.iter().any(|x| x == a);
    let max_lines: usize = flag(args, "--max-lines").and_then(|s| s.parse().ok()).unwrap_or(4);
    let steps: usize = flag(args, "--steps").and_then(|s| s.parse().ok()).unwrap_or(7);
    let grow: f64 = flag(args, "--grow").and_then(|s| s.parse().ok()).unwrap_or(32.0);
    let cap = Duration::from_secs_f64(flag(args, "--cap").and_then(crate::reduce::parse_secs).unwrap_or(60.0));
    let entries = manifest::parse(&std::fs::read_to_string(root.join(manifest::FILE)).unwrap_or_default());
    let sample = super::sample_names(&root, false);
    let mut targets: Vec<(Target, String)> = Vec::new();
    for e in &entries {
        if e.expect != "valid" || (has("--sample") && !sample.contains(&e.name)) || flag(args, "--only").is_some_and(|o| !e.path.contains(o) && !e.name.contains(o)) {
            continue;
        }
        let path = root.join(&e.path);
        let Ok(src) = std::fs::read_to_string(&path) else { continue };
        for (line, feature, kind, value) in targets_of(&src).into_iter().take(max_lines) {
            targets.push((Target { design: path.clone(), line, feature, kind, value }, src.clone()));
        }
    }
    let exe = pool::exe();
    let jobs = pool::jobs(args);
    eprintln!("ploceus limits: {} fillet, chamfer and shell lines, {jobs} at a time", targets.len());
    let idx: Vec<usize> = (0..targets.len()).collect();
    let limits: Vec<Limit> = pool::map(&idx, jobs, |&k| bisect(&exe, &targets[k].0, &targets[k].1, steps, grow, cap, k), |n, _, l| {
        if !has("--quiet") {
            eprintln!("  [{n}/{}] {} {}: {} {}", targets.len(), l.target.design.display(), l.target.feature, l.class, l.refused.as_ref().map_or(String::new(), |r| fmt(r.0)));
        }
    });
    let mut tsv = String::from("design\tfeature\tkind\tvalue\tbuilt_to\tlimit\tratio\tclass\tstated\tcode\trefusal\tnote\n");
    let mut by: std::collections::BTreeMap<(&str, &str), usize> = Default::default();
    let mut bad = Vec::new();
    for l in &limits {
        *by.entry((l.target.kind, l.class)).or_default() += 1;
        let (lim, code, why) = match &l.refused {
            Some((v, o)) => (fmt(*v), o.codes.join(","), o.detail.clone()),
            None => ("-".into(), String::new(), String::new()),
        };
        let ratio = l.refused.as_ref().map_or("-".into(), |r| format!("{:.2}", r.0 / l.target.value));
        let stated = l.stated.map_or("-".into(), fmt);
        let _ = writeln!(tsv, "{}\t{}\t{}\t{}\t{}\t{lim}\t{ratio}\t{}\t{stated}\t{code}\t{}\t{}", l.target.design.display(), l.target.feature, l.target.kind, fmt(l.target.value), fmt(l.ok), l.class, super::outcome::one_line(&why), l.note);
        if l.class == "inconsistent" {
            bad.push(format!("{} {}: {}", l.target.design.display(), l.target.feature, l.note));
        }
        bad.extend(l.failed.iter().cloned());
    }
    let out = PathBuf::from(flag(args, "--out").unwrap_or("target/limits.tsv"));
    if let Some(d) = out.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&out, &tsv);
    println!("ploceus limits: {} lines, {} builds; per line in {}", limits.len(), limits.iter().map(|l| l.builds).sum::<usize>(), out.display());
    for ((k, c), n) in &by {
        println!("  {k:8} {c:14} {n:5}");
    }
    // The kernel limits, most useful first: the smallest ratio over the line's own value.
    let mut kernel: Vec<&Limit> = limits.iter().filter(|l| matches!(l.class, "kernel" | "non-monotonic" | "other refusal")).collect();
    kernel.sort_by(|a, b| {
        let r = |l: &Limit| l.refused.as_ref().map_or(f64::MAX, |r| r.0 / l.target.value);
        r(a).partial_cmp(&r(b)).unwrap()
    });
    if !kernel.is_empty() {
        println!("kernel limits (refusing first relative to the size written):");
    }
    for l in kernel.iter().take(30) {
        let (v, o) = l.refused.as_ref().unwrap();
        println!("  {} {} ({} {}): refuses at {} ({:.2} x), built to {}: {} {}", l.target.design.display(), l.target.feature, l.target.kind, fmt(l.target.value), fmt(*v), v / l.target.value, fmt(l.ok), o.codes.join(","), o.detail.chars().take(160).collect::<String>());
    }
    for b in &bad {
        println!("FAIL {b}");
    }
    if bad.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn targets_of(src: &str) -> Vec<(usize, String, &'static str, f64)> {
    targets(src)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_sizes_and_replaces_one() {
        let src = "design t\nparam r = 2 in 1..4\npart a material PLA {\n  b = box(20, 20, h: 10)\n  f = fillet b.top.edges r   // round\n  c = chamfer b.bottom.edges 0.5\n  w = shell b.top 1.2\n  s = fillet outside 1\n}\n";
        let t = targets(src);
        let names: Vec<(&str, &str, f64)> = t.iter().map(|(_, n, k, v)| (n.as_str(), *k, *v)).collect();
        assert_eq!(names, vec![("f", "fillet", 2.0), ("c", "chamfer", 0.5), ("w", "shell", 1.2), ("s", "fillet", 1.0)]);
        let s2 = with_size(src, t[0].0, 3.25);
        assert!(s2.contains("  f = fillet b.top.edges 3.25 // round"), "{s2}");
        assert!(s2.contains("param r = 2 in 1..4"));
    }

    #[test]
    fn classes_by_refusal() {
        let mut o = Outcome::new(Status::Refused, "E0520 p.f: a fillet of 6 mm does not fit on the edge between a and b: a is only 5 mm wide there; fix: the largest fillet that fits there is just under 5 mm");
        o.codes = vec!["E0520".into()];
        assert_eq!(class_of(&o), ("geometric", Some(5.0)));
        let mut k = Outcome::new(Status::Refused, "E0904 p.f: a fillet along an outline ... is not built yet");
        k.codes = vec!["E0904".into()];
        assert_eq!(class_of(&k).0, "kernel");
    }
}
