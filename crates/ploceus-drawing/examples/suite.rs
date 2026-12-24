//! How long a design takes from its text to its answers, its sheets and its flat patterns: from
//! cold, and after a one-line edit in the same process, as the app rebuilds it.
//!
//!     cargo run --release -p ploceus-drawing --example suite -- [--per N] [--dump DIR] [--budget N] [--no-draw] [--phases] [--patient] F.weave...
//!
//! One line for each design: ms of the build and of the drawings, cold, then of each edit (a
//! number made 2% larger, on lines spread over the file). `--dump DIR`: everything they say and
//! draw, and every body at full precision, as files to compare two versions by. `--budget N`:
//! simulations may take N times as long, so that what is solved does not hang on the machine.
//! `--patient`: with the finer strength runs of `ploceus build`, which the app leaves out.

use std::path::Path;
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

struct Run {
    build: f64,
    draw: f64,
}

fn run(src: &str, dir: Option<&Path>, draw: bool, dump: Option<&Path>) -> Run {
    let t = Instant::now();
    let mut m = ploceus_eval::evaluate_in(src, dir);
    let build = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let mut files: Vec<(String, String)> = Vec::new();
    if draw {
        for p in ploceus_drawing::sheets(&m, &ploceus_drawing::drawn(&m), ploceus_drawing::Sheet::A4, "2026-01-01") {
            files.push((format!("{}{}.svg", p.part.name, p.kind.suffix()), ploceus_drawing::to_svg(&p.doc)));
        }
        for k in &m.makings {
            if let Some(Ok(f)) = &k.flat {
                files.push((format!("{}.dxf", k.part), ploceus_drawing::to_dxf(f, false)));
            }
        }
    }
    let draw = t.elapsed().as_secs_f64() * 1e3;
    if let Some(d) = dump {
        std::fs::create_dir_all(d).expect("makes the folder");
        m.elapsed_ms = 0.0;
        let mut said = ploceus_eval::digest(&m, "", "");
        for c in &m.checks {
            said += &format!("\nCHECK {:?} {} :: {}", c.pass, c.text, c.detail);
        }
        for g in &m.diags {
            said += &format!("\nDIAG {} {:?}", g.code, g);
        }
        files.push(("said.txt".into(), said));
        for p in &m.parts {
            if let Some(b) = &p.body {
                files.push((format!("{}.brep", p.name), format!("{:?} {:?}\n{}", p.mass_props(), p.topology(), ploceus_kernel::dump::save(b))));
            }
        }
        for (name, text) in files {
            std::fs::write(d.join(name.replace('/', "_")), text).expect("writes");
        }
    }
    Run { build, draw }
}

fn main() {
    let (mut per, mut draw, mut phases, mut dump, mut files) = (1usize, true, false, None, Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--per" => per = args.next().and_then(|n| n.parse().ok()).expect("--per N"),
            "--budget" => ploceus_eval::sim::set_test_budget_scale(args.next().and_then(|n| n.parse().ok()).expect("--budget N")),
            "--dump" => dump = Some(std::path::PathBuf::from(args.next().expect("--dump DIR"))),
            "--no-draw" => draw = false,
            "--patient" => ploceus_eval::sim::set_patient(true),
            "--phases" => phases = true,
            _ => files.push(a),
        }
    }
    let said = |rows: Vec<(String, f64)>| {
        if phases {
            let mut rows = rows;
            rows.sort_by(|a, b| b.1.total_cmp(&a.1));
            rows.iter().take(25).for_each(|(n, ms)| println!("    {ms:9.1}  {n}"));
        }
    };
    for f in &files {
        let src = std::fs::read_to_string(f).expect("reads the design");
        let dir = Path::new(f).parent().map(|d| d.to_path_buf());
        let to = |k: usize| dump.as_ref().map(|d| d.join(f.replace(['/', '.'], "_")).join(k.to_string()));
        let cold = run(&src, dir.as_deref(), draw, to(0).as_deref());
        let mut line = format!("{f}\t{:.1}\t{:.1}", cold.build, cold.draw);
        let mut rows = vec![(0, ploceus_kernel::times::take())];
        let can: Vec<(usize, String)> = (0..src.lines().count()).filter_map(|k| edited(&src, k).map(|s| (k + 1, s))).collect();
        let step = (can.len() as f64 / per as f64).max(1.0);
        for i in 0..per.min(can.len()) {
            let (k, s) = &can[(i as f64 * step) as usize];
            let r = run(s, dir.as_deref(), draw, to(*k).as_deref());
            line += &format!("\t{k}:{:.1}:{:.1}", r.build, r.draw);
            rows.push((*k, ploceus_kernel::times::take()));
        }
        println!("{line}");
        for (k, r) in rows {
            if phases {
                println!("  line {k}");
            }
            said(r);
        }
    }
}
