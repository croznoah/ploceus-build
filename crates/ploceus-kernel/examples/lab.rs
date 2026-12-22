//! The kernel lab: replays every recorded kernel operation (`ploceus_kernel::lab`) and says what a
//! kernel change fixed, broke, changed or slowed, in seconds. Use it through `scripts/lab`.
//!
//!     lab <cases-dir> --out now.tsv [--base base.tsv] [--only TEXT]... [--failing] [--quick] [--no-mesh | --remesh] [--slowest]
//!                     [--laws] [--cap SECS] [--jobs N] [--show N]
//!
//! Each case comes to one of: `valid` (built, topology valid, mesh closed and not crossing
//! itself; or two bodies that rightly do not overlap), `mesh:<why>` (built, but its mesh is broken), `invalid` (built, body invalid),
//! `refused:<signature>`, `timeout`, `panic`. `--only` keeps cases whose id, design, call or base
//! outcome contains TEXT; `--failing` keeps those that are not `valid` in the base.
//! A result identical to the base's keeps the base's mesh verdict; after a change to the mesher
//! itself pass `--remesh`. `--laws` checks each boolean's volumes against its other two operations'
//! (`wrong-volume:` where they do not add up) instead of meshing. `--quick` leaves out cases the base took over 150 ms on.
//! Exit 1 when a case got worse or a valid result changed shape against the base.

use ploceus_kernel::snapshot::Replay;
use ploceus_kernel::{MeshParams, budget, lab, mass, mesh, validate};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
struct Row {
    id: String,
    outcome: String,
    volume: f64,
    area: f64,
    faces: usize,
    /// The operation itself, without loading, checking or meshing (ms).
    ms: f64,
    /// Of the whole result, so an unchanged result keeps its base's mesh verdict (0: none).
    body: u64,
    design: String,
    call: String,
}

impl Row {
    fn line(&self) -> String {
        format!("{}\t{}\t{:?}\t{:?}\t{}\t{:.3}\t{:x}\t{}\t{}", self.id, self.outcome, self.volume, self.area, self.faces, self.ms, self.body, self.design, self.call)
    }
    fn parse(l: &str) -> Option<Row> {
        let f: Vec<&str> = l.split('\t').collect();
        let [id, outcome, volume, area, faces, ms, body, design, call] = f[..] else { return None };
        Some(Row { id: id.into(), outcome: outcome.into(), volume: volume.parse().ok()?, area: area.parse().ok()?, faces: faces.parse().ok()?, ms: ms.parse().ok()?, body: u64::from_str_radix(body, 16).ok()?, design: design.into(), call: call.into() })
    }
    /// How bad the outcome is: a wrong or missing answer is worse than a refusal.
    fn rank(&self) -> u8 {
        match self.outcome.split(':').next().unwrap_or("") {
            "valid" => 0,
            "refused" => 1,
            "mesh" => 2,
            _ => 3,
        }
    }
    fn short(&self) -> String {
        let call: String = self.call.chars().take(60).collect();
        format!("{}  {}  {call}", self.id, self.design.rsplit("corpus/").next().unwrap_or(&self.design))
    }
}

/// Whose meshes are checked: nobody's, only results that differ from the base, or everybody's.
#[derive(Clone, Copy, PartialEq)]
enum Meshes {
    No,
    Changed,
    All,
    /// None: each boolean's volumes are checked against its other two operations' instead.
    Laws,
}

/// Booleans with none, one or both of their volume laws checked.
static LAWS: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];

/// The volume law a boolean's operands break, if one is: what the union and the overlap hold is
/// what the two bodies hold, and a cut takes away exactly the overlap. (An operation refused
/// leaves its law unchecked.) Catches a result that is closed, valid and wrong.
fn broken_law(fx: &ploceus_kernel::snapshot::Fixture) -> Option<String> {
    use ploceus_kernel::{BoolOp, boolean, capture::Call};
    let (Call::Boolean { .. } | Call::FeatureBoolean { .. }) = &fx.call else { return None };
    let [a, b] = &fx.operands[..] else { return None };
    let v = |op| match boolean(a, b, op) {
        Ok(r) => Some(mass::mass_props(&r).volume),
        Err(e) if e.fault.signature().ends_with("/empty[]") => Some(0.0),
        Err(_) => None,
    };
    let (va, vb) = (mass::mass_props(a).volume, mass::mass_props(b).volume);
    let (u, s, i) = (v(BoolOp::Union), v(BoolOp::Subtract), v(BoolOp::Intersect));
    let slack = 1e-3 + 1e-5 * (va + vb);
    let off = |x: Option<f64>, want: f64| x.filter(|x| (x - want).abs() > slack);
    LAWS[usize::from(i.is_some() && u.is_some()) + usize::from(i.is_some() && s.is_some())].fetch_add(1, Ordering::Relaxed);
    let i = i?;
    if off(u.map(|u| u + i), va + vb).is_some() || off(s.map(|s| s + i), va).is_some() {
        return Some(format!("wrong-volume:A={va:.4},B={vb:.4},union={u:.4?},cut={s:.4?},overlap={i:.4}").replace(' ', ""));
    }
    None
}

fn run(path: &std::path::Path, meshes: Meshes, base: &HashMap<String, Row>, cap: Duration) -> Result<Row, String> {
    let (design, fx) = lab::load(path)?;
    let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_string();
    let mut row = Row { id, outcome: String::new(), volume: 0.0, area: 0.0, faces: 0, ms: 0.0, body: 0, design, call: fx.call.to_line().replace('\t', " ") };
    let t = Instant::now();
    let (r, stop) = budget::within(cap, || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fx.replay())));
    row.ms = t.elapsed().as_secs_f64() * 1e3;
    row.outcome = match r {
        Err(_) => "panic".into(),
        Ok(_) if stop.is_some() => "timeout".into(),
        // Two bodies that do not overlap: the right answer, not a refusal.
        Ok(Replay::Failed(e)) if e.fault.signature().ends_with("/empty[]") => "valid".into(),
        Ok(Replay::Failed(e)) => format!("refused:{}", e.fault.signature()),
        Ok(Replay::Built(b, ok)) => {
            let m = mass::mass_props(&b);
            (row.volume, row.area, row.faces) = (m.volume, m.area, b.faces.len());
            row.body = lab::hash(&ploceus_kernel::dump::save(&b));
            let known = base.get(&row.id).filter(|k| meshes == Meshes::Changed && k.body == row.body && matches!(k.rank(), 0 | 2));
            // rest_of_outline answers yes or no: its body is its operand.
            if !ok {
                "invalid".into()
            } else if meshes == Meshes::Laws {
                broken_law(&fx).unwrap_or_else(|| "valid".into())
            } else if let Some(k) = known {
                k.outcome.clone()
            } else if meshes != Meshes::No && !matches!(fx.call, ploceus_kernel::capture::Call::RestOfOutline { .. }) {
                let exact = (row.volume, row.area);
                let m = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let tol = 0.02;
                    let m = mesh::tessellate_clean(&b, &MeshParams { chord_tol: tol, max_angle: 0.3 });
                    // Triangles lie within the tolerance of the surface (twice it where it curves both
                    // ways), so the volume does too.
                    let off = (m.volume() - exact.0).abs();
                    let far = off > 2.0 * tol * exact.1 + 1e-6 * exact.0.abs();
                    validate::validate_mesh(&m, Some(&b)).problems.into_iter().find(|p| p.kind.breaks_solid()).map(|p| p.kind.name().to_string()).or_else(|| far.then(|| format!("volume off {off:.3} of {:.3}", exact.0)))
                }));
                match m {
                    Ok(None) => "valid".into(),
                    Ok(Some(why)) => format!("mesh:{}", why.replace(' ', "-")),
                    Err(_) => "mesh:panic".into(),
                }
            } else {
                "valid".into()
            }
        }
    };
    Ok(row)
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1));
    let has = |n: &str| args.iter().any(|a| a == n);
    let Some(dir) = args.first().filter(|a| !a.starts_with("--")).map(PathBuf::from) else {
        eprintln!("usage: lab <cases-dir> --out FILE [--base FILE] [--only TEXT]... [--failing] [--quick] [--no-mesh | --remesh] [--slowest] [--cap SECS] [--jobs N] [--show N]");
        return ExitCode::from(2);
    };
    let base: HashMap<String, Row> = match value("--base") {
        Some(p) => match std::fs::read_to_string(p) {
            Ok(t) => t.lines().filter_map(Row::parse).map(|r| (r.id.clone(), r)).collect(),
            Err(e) => {
                eprintln!("{p}: {e}");
                return ExitCode::from(2);
            }
        },
        None => HashMap::new(),
    };
    let only: Vec<&String> = args.iter().enumerate().filter(|(i, _)| *i > 0 && args[i - 1] == "--only").map(|(_, a)| a).collect();
    let mut cases: Vec<PathBuf> = match std::fs::read_dir(&dir) {
        Ok(d) => d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "case")).collect(),
        Err(e) => {
            eprintln!("{}: {e}", dir.display());
            return ExitCode::from(2);
        }
    };
    cases.retain(|p| {
        let id = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let b = base.get(id);
        (!has("--quick") || b.is_none_or(|b| b.ms <= 150.0)) && (!has("--failing") || b.is_none_or(|b| b.rank() > 0)) && (only.is_empty() || only.iter().any(|t| id.contains(*t) || b.is_some_and(|b| b.line().contains(*t))))
    });
    // The slowest first, so one long case does not run alone at the end.
    let cost = |p: &PathBuf| p.file_stem().and_then(|s| s.to_str()).and_then(|id| base.get(id)).map_or(1e9, |b| b.ms);
    cases.sort_by(|a, b| cost(b).total_cmp(&cost(a)).then_with(|| a.cmp(b)));

    let meshes = if has("--no-mesh") { Meshes::No } else if has("--laws") { Meshes::Laws } else if has("--remesh") { Meshes::All } else { Meshes::Changed };
    let cap = Duration::from_secs_f64(value("--cap").and_then(|s| s.parse().ok()).unwrap_or(20.0));
    let jobs = value("--jobs").and_then(|s| s.parse().ok()).unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()));
    let show: usize = value("--show").and_then(|s| s.parse().ok()).unwrap_or(15);
    std::panic::set_hook(Box::new(|_| {}));
    let (next, rows) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let t = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| {
                while let Some(p) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match run(p, meshes, &base, cap) {
                        Ok(r) => rows.lock().unwrap().push(r),
                        Err(e) => eprintln!("unreadable case: {e}"),
                    }
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    if let Some(out) = value("--out") {
        let text: String = rows.iter().map(|r| r.line() + "\n").collect();
        if let Err(e) = std::fs::write(out, text) {
            eprintln!("{out}: {e}");
            return ExitCode::from(2);
        }
    }

    let (mut fixed, mut worse, mut shape, mut other, mut slow) = (vec![], vec![], vec![], vec![], vec![]);
    let (mut ms_was, mut ms_now) = (0.0, 0.0);
    for r in &rows {
        let Some(b) = base.get(&r.id) else { continue };
        ms_was += b.ms;
        ms_now += r.ms;
        if r.outcome != b.outcome {
            let l = format!("{}\n      {} -> {}", r.short(), b.outcome, r.outcome);
            match r.rank().cmp(&b.rank()) {
                std::cmp::Ordering::Less => fixed.push(l),
                std::cmp::Ordering::Greater => worse.push(l),
                std::cmp::Ordering::Equal => other.push(l),
            }
        } else if r.rank() == 0 && !(same(r.volume, b.volume) && same(r.area, b.area)) {
            shape.push(format!("{}\n      volume {:.6} -> {:.6}, area {:.6} -> {:.6}, faces {} -> {}", r.short(), b.volume, r.volume, b.area, r.area, b.faces, r.faces));
        }
        if r.ms > 1.5 * b.ms && r.ms - b.ms > 30.0 {
            slow.push((r.ms - b.ms, format!("{}  {:.0} -> {:.0} ms", r.short(), b.ms, r.ms)));
        }
    }
    slow.sort_by(|a, b| b.0.total_cmp(&a.0));
    let slow: Vec<String> = slow.into_iter().map(|s| s.1).collect();
    for (name, list) in [("WORSE", &worse), ("SHAPE CHANGED (still valid)", &shape), ("fixed", &fixed), ("fails differently", &other), ("slower (one noisy run: rerun with --only)", &slow)] {
        if !list.is_empty() {
            println!("{name}: {}", list.len());
            list.iter().take(show).for_each(|l| println!("  {l}"));
            if list.len() > show {
                println!("  ... {} more (--show N)", list.len() - show);
            }
        }
    }
    if base.is_empty() || has("--failing") || !only.is_empty() {
        let mut by: HashMap<&str, Vec<&Row>> = HashMap::new();
        rows.iter().filter(|r| r.rank() > 0).for_each(|r| by.entry(&r.outcome).or_default().push(r));
        let mut by: Vec<_> = by.into_iter().collect();
        by.sort_by_key(|(k, v)| (std::cmp::Reverse(v.len()), *k));
        println!("not valid now:");
        by.iter().take(show.max(30)).for_each(|(k, v)| println!("  {:4}  {k}  e.g. {}", v.len(), v[0].short()));
    }
    if has("--slowest") {
        let mut v: Vec<&Row> = rows.iter().collect();
        v.sort_by(|a, b| b.ms.total_cmp(&a.ms));
        println!("slowest:");
        v.iter().take(show).for_each(|r| println!("  {:7.0} ms  {}  {}", r.ms, r.outcome, r.short()));
    }
    let ok = rows.iter().filter(|r| r.rank() == 0).count();
    if meshes == Meshes::Laws {
        let n = |k: usize| LAWS[k].load(Ordering::Relaxed);
        println!("laws: {} booleans with both volume laws checked, {} with one, {} with none (the overlap, or both others, refused)", n(2), n(1), n(0));
    }
    println!(
        "lab: {} cases, {ok} valid, {} not; against base: {} fixed, {} worse, {} changed shape, {} fail differently; kernel time {:.1} -> {:.1} s; {:.1} s",
        rows.len(),
        rows.len() - ok,
        fixed.len(),
        worse.len(),
        shape.len(),
        other.len(),
        ms_was / 1e3,
        ms_now / 1e3,
        t.elapsed().as_secs_f64()
    );
    if worse.is_empty() && shape.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
