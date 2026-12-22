//! W0599 across the agent-eval run designs (agent-eval/runs): every design made for a request
//! about looks either states its look (`check looks(…)`) or is warned, and functional designs
//! are not. Parse-only, so it reads all of them quickly.

use std::path::{Path, PathBuf};

/// Tasks whose prompt asks for a look ("cute", "shaped like a cat", "a gift", "sculptural",
/// "doesn't look like everyone else's", "a cool pattern", "fun").
const LOOK_TASKS: &[&str] = &[
    "n-vibe-cat-stand", "n-vibe-succulent", "n-vibe-coffee", "n-vibe-headphone", "n-vibe-rocket", "n-vibe-feeder", "n-vibe-bookend", "n-vibe-lamp",
    "form-lamp", "form-vase", "form-planter", "form-bookend", "form-bird",
];

fn designs() -> Vec<(String, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agent-eval/runs");
    let mut out = Vec::new();
    for run in std::fs::read_dir(&root).unwrap().flatten() {
        let Ok(files) = std::fs::read_dir(run.path()) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().is_some_and(|x| x == "weave") {
                let task = p.file_stem().unwrap().to_string_lossy().split('.').next().unwrap().to_string();
                out.push((task, p));
            }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

fn states_look(file: &ploceus_lang::ast::File, src: &str) -> bool {
    file.items.iter().any(|i| matches!(i, ploceus_lang::ast::Item::Check { .. })) && src.contains("looks(")
}

#[test]
fn look_requests_in_the_runs_are_stated_or_warned_and_functional_designs_are_not() {
    let (mut look, mut caught, mut stated, mut missed) = (0, 0, 0, Vec::new());
    let (mut func, mut flagged) = (0, Vec::new());
    for (task, p) in designs() {
        let src = std::fs::read_to_string(&p).unwrap();
        let (file, _) = ploceus_lang::parser::parse(&src);
        let asked = ploceus_eval::looks::asked(&src, &file);
        if LOOK_TASKS.contains(&task.as_str()) {
            look += 1;
            if states_look(&file, &src) {
                stated += 1;
            } else if asked.is_some() {
                caught += 1;
            } else {
                missed.push(p.display().to_string());
            }
        } else if !task.contains("vibe") && !task.starts_with("form-") && !task.starts_with('t') {
            func += 1;
            if asked.is_some() && !states_look(&file, &src) {
                flagged.push(format!("{}: {}", p.display().to_string().replace('\\', "/"), asked.unwrap().1.chars().take(120).collect::<String>()));
            }
        }
    }
    eprintln!("look requests: {look} designs, {stated} state a look, {caught} warned, {} missed", missed.len());
    for m in &missed {
        eprintln!("  missed {m}");
    }
    eprintln!("functional: {func} designs, {} warned", flagged.len());
    for f in &flagged {
        eprintln!("  warned {f}");
    }
    assert!(look >= 27, "{look}");
    // Before (adjectives only): 4 of the 20 that state no look were warned. Restated
    // requirements ("cat look: ears, eyes", "reads as a rocket", "distinctive") and figures
    // (ears, eyes, nose, tail) now leave none.
    assert!(missed.is_empty(), "look requests neither stated nor warned: {missed:?}");
    // The functional designs warned name a look in their own requirements ("soft rounded look",
    // "reads as a single slab", "read as a shadow seam"): nothing else.
    let allowed = ["n-junk-phone-edit", "kettle", "cellar"];
    assert!(flagged.iter().all(|f| allowed.iter().any(|a| f.contains(&format!("/{a}.weave")))), "{flagged:#?}");
    assert!(flagged.len() <= 5, "{flagged:#?}");
}
