//! How long a rebuild takes after a one-line edit, as the app and `ploceus mcp` do it: the
//! design built once, then one number on one line changed and built again in the same process.
//!
//!     cargo run --release -p ploceus-eval --example edits -- [--per N] [--verify] [--phases] [--snapshot] F.weave...
//!
//! `--per N`: lines edited per design (spread over the file, default 6). `--verify`: each edited
//! design is built again with every result cache cold, and must give the same digest.
//! `--phases` (with `PLOCEUS_TIMES=1`): also the time of each phase, summed over the cold builds
//! and over the mean rebuild of each design.
//! `--snapshot`: also print checksums of the digest and lossless bodies, and full precision
//! properties for comparing two builds of the example with the same Rust toolchain.
//! One line per design: cold ms, then the median and slowest rebuild and the slowest's line.

use std::time::Instant;

/// `src` with the last plain number of line `k` made 2% larger (`None`: the line has none).
fn edited(src: &str, k: usize) -> Option<String> {
    let lines: Vec<&str> = src.lines().collect();
    let code = lines[k].split("//").next().unwrap_or("").split(" #").next().unwrap_or("");
    let t = code.trim_start();
    if t.is_empty() || ["#", "check", "design", "assembly", "printer", "accept", "use", "include", "}"].iter().any(|w| t.starts_with(w)) || code.contains('"') {
        return None;
    }
    let b = code.as_bytes();
    let mut end = b.len();
    while end > 0 {
        while end > 0 && !b[end - 1].is_ascii_digit() {
            end -= 1;
        }
        let mut at = end;
        while at > 0 && (b[at - 1].is_ascii_digit() || b[at - 1] == b'.') {
            at -= 1;
        }
        let word = at > 0 && (b[at - 1].is_ascii_alphanumeric() || b[at - 1] == b'_');
        if at < end && !word && let Ok(x) = code[at..end].parse::<f64>() && x >= 2.0 {
            let mut out = lines.clone();
            let line = format!("{}{}{}", &lines[k][..at], (x * 1.02 * 1e4).round() / 1e4, &lines[k][end..]);
            out[k] = &line;
            return Some(out.join("\n") + "\n");
        }
        end = at;
    }
    None
}

fn scrubbed(m: &ploceus_eval::Model) -> String {
    let mut m = m.clone();
    m.elapsed_ms = 0.0;
    let said = ploceus_eval::digest(&m, "", "");
    // Without the times it prints, and the lengths they change.
    let mut words: Vec<&str> = said.split(' ').collect();
    for i in 1..words.len() {
        if words[i].starts_with("ms") || words[i].starts_with("characters") {
            words[i - 1] = words[i - 1].trim_end_matches(|c: char| c.is_ascii_digit());
        }
    }
    words.join(" ")
}

fn snapshot(file: &str, line: usize, m: &ploceus_eval::Model) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let checksum = |s: &str| {
        let mut h = DefaultHasher::new();
        s.hash(&mut h);
        h.finish()
    };
    println!("digest {file}:{line} {:016x}", checksum(&scrubbed(m)));
    for p in &m.parts {
        if let Some(b) = &p.body {
            println!("body {file}:{line} {} {:016x} {:?} {:?}", p.name, checksum(&ploceus_kernel::dump::save(b)), p.mass_props(), p.topology());
        }
    }
}

fn main() {
    let mut snapshots = false;
    let mut files = Vec::new();
    let (mut per, mut verify, mut phases) = (6usize, false, false);
    let mut spent: std::collections::BTreeMap<String, (f64, f64)> = Default::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--per" => per = args.next().and_then(|n| n.parse().ok()).expect("--per N"),
            "--snapshot" => snapshots = true,
            "--verify" => verify = true,
            "--phases" => phases = true,
            // Simulation budgets this many times as long: what is solved is then the same however
            // fast the machine or the code is.
            "--budget" => ploceus_eval::sim::set_test_budget_scale(args.next().and_then(|n| n.parse().ok()).expect("--budget N")),
            _ => files.push(a),
        }
    }
    let (mut colds, mut all, mut wrong) = (0.0, 0.0, 0);
    for f in &files {
        let src = std::fs::read_to_string(f).expect("reads the design");
        let dir = std::path::Path::new(f).parent().map(|d| d.to_path_buf());
        let build = |s: &str| {
            let t = Instant::now();
            let m = ploceus_eval::evaluate_in(s, dir.as_deref());
            (t.elapsed().as_secs_f64() * 1e3, m)
        };
        let (cold, original) = build(&src);
        if snapshots {
            snapshot(f, 0, &original);
        }
        drop(original);
        let kind = |name: &str| if let Some(p) = name.strip_prefix("phase: ") { p.to_string() } else { format!("({})", name.split(':').next().unwrap_or(name)) };
        for (name, ms) in ploceus_kernel::times::take() {
            spent.entry(kind(&name)).or_default().0 += ms;
        }
        let can: Vec<(usize, String)> = (0..src.lines().count()).filter_map(|k| edited(&src, k).map(|s| (k + 1, s))).collect();
        let step = (can.len() as f64 / per as f64).max(1.0);
        let mut times = Vec::new();
        for i in 0..per.min(can.len()) {
            let (line, s) = &can[(i as f64 * step) as usize];
            let (ms, m) = build(s);
            times.push((ms, *line));
            if snapshots {
                snapshot(f, *line, &m);
            }
            for (name, ms) in ploceus_kernel::times::take() {
                spent.entry(kind(&name)).or_default().1 += ms / per.min(can.len()) as f64;
            }
            if verify {
                let c = ploceus_kernel::pair_cache::cold(|| {
                    ploceus_eval::uncached(|| ploceus_eval::evaluate_in(s, dir.as_deref()))
                });
                ploceus_kernel::times::take();
                if scrubbed(&m) != scrubbed(&c) {
                    wrong += 1;
                    println!("  DIFFERS from a cold build: {f} with line {line} edited");
                }
            }
        }
        colds += cold;
        if times.is_empty() {
            println!("{cold:8.1} cold  (no edits)  {f}");
            continue;
        }
        times.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mid, worst) = (times[times.len() / 2].0, times[times.len() - 1]);
        let mean = times.iter().map(|t| t.0).sum::<f64>() / times.len() as f64;
        all += mean;
        println!("{cold:8.1} cold {mean:8.1} mean {mid:8.1} median {:8.1} worst (line {})  {f}", worst.0, worst.1);
    }
    println!("{colds:8.1} cold {all:8.1} mean rebuild, TOTAL{}", if verify { format!("; {wrong} differ from a cold build") } else { String::new() });
    if phases {
        let mut rows: Vec<_> = spent.into_iter().collect();
        rows.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
        println!("    cold  rebuild  phase (ms; `(feature)` and `(check)` are inside `parts and checks`)");
        for (name, (c, e)) in rows.iter().filter(|r| r.1.0 + r.1.1 > 1.0) {
            println!("{c:8.0} {e:8.0}  {name}");
        }
    }
    if wrong > 0 {
        std::process::exit(1);
    }
}
