//! 9.1 remainder: every note carries the code it was given where the build found it (there is
//! no way to make one without a code, `ploceus_eval::Note::new`), so none falls back to the
//! retired catch-all N0999. This sweeps every example and design and checks that each note's
//! code is registered, live, and of the family its text is about.

use ploceus_eval::{codes, evaluate_in};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn designs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root().join("examples")];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                // Part files of a split design are built through the design that includes them.
                if p.file_name().is_some_and(|n| n != "parts") {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "weave") && p.file_name().is_some_and(|n| n != "params.weave") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// The label a code's meaning starts with (`drops` of "drops: a part let go …").
fn label(meaning: &str) -> &str {
    meaning.split([':', ' ']).next().unwrap_or("")
}

#[test]
fn every_note_in_every_design_has_its_own_live_code() {
    let all = designs();
    assert!(all.len() >= 20, "found only {} designs", all.len());
    let mut seen = std::collections::BTreeSet::new();
    for path in &all {
        let src = std::fs::read_to_string(path).unwrap();
        let m = evaluate_in(&src, path.parent());
        for n in &m.notes {
            let meaning = codes::meaning(n.code).unwrap_or_else(|| panic!("{}: note code {} is not registered: {n}", path.display(), n.code));
            assert!(!meaning.starts_with("retired"), "{}: note uses the retired code {}: {n}", path.display(), n.code);
            assert!(n.code.starts_with('N'), "{}: {} is not a note code", path.display(), n.code);
            // The code is of the family the note is about: its text starts with the word its
            // code's meaning starts with (`heat (case hot): …` is a `heat` note).
            let l = label(meaning);
            assert!(n.text.starts_with(l), "{}: note given {} ({meaning}) but reads: {n}", path.display(), n.code);
            seen.insert(n.code);
        }
        // The digest shows each note with its own code.
        let d = ploceus_eval::digest(&m, &src, "x.weave");
        for n in &m.notes {
            let first = n.text.lines().next().unwrap_or("");
            // (What it says of a second part just like the first is named with the first's.)
            let part = first.split('`').nth(1).and_then(|p| p.split('.').next()).unwrap_or("");
            let named = d.lines().filter(|l| l.starts_with(&format!("note[{}]", n.code))).filter_map(|l| l.split_once("(the same for ")).any(|(_, same)| same.contains(&format!("`{part}`")));
            assert!(d.contains(&format!("note[{}] {first}", n.code)) || named, "{}: {n}", path.display());
        }
    }
    assert!(seen.len() >= 8, "the designs should cover many kinds of note, saw {seen:?}");
}
