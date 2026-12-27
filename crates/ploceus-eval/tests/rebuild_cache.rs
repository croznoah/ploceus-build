//! The rebuild cache gives the same results as building from scratch.
//!
//! `cargo test --release -p ploceus-eval --test rebuild_cache -- --ignored` runs it over every design in
//! `examples/` and `agent-eval/runs/`.

use std::path::{Path, PathBuf};

fn digest(src: &str, path: &Path) -> String {
    // (Built, not simulated: every design is built a dozen times here.)
    let m = ploceus_eval::asked::with(ploceus_eval::asked::Run::known(), || ploceus_eval::evaluate_in(src, path.parent()));
    let d = ploceus_eval::digest(&m, src, "design.weave");
    // The time the build took differs from run to run, and nothing else.
    d.lines().map(|l| l.strip_prefix("built in ").and_then(|l| l.split_once(" ms")).map_or(l, |x| x.1)).collect::<Vec<_>>().join("\n")
}

/// The design with one comment line added: after it (only the checks are built again), at the
/// end of its last part, and after the last part's first feature line.
fn edits(src: &str) -> Vec<String> {
    let mut out = vec![format!("{src}\n// changed\n")];
    if let Some(start) = src.rfind("\npart ")
        && let Some(close) = src[start..].find("\n}").map(|i| start + i)
    {
        out.push(format!("{}\n  // changed{}", &src[..close], &src[close..]));
        // After the part's first line inside: its first feature comes from the cache, the
        // rest is built again.
        if let Some(a) = src[start + 1..close].find('\n').map(|i| start + 1 + i)
            && let Some(b) = src[a + 1..close].find('\n').map(|i| a + 1 + i)
        {
            out.push(format!("{}\n  // changed{}", &src[..b], &src[b..]));
        }
    }
    out
}

/// The tests set `PLOCEUS_NO_CACHE`, so they take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The first line the cached build has otherwise.
fn differs(fresh: &str, cached: &str) -> Option<String> {
    let (mut a, mut b) = (fresh.lines(), cached.lines());
    loop {
        match (a.next(), b.next()) {
            (None, None) => return None,
            (x, y) if x != y => return Some(format!("fresh {x:?}, cached {y:?}")),
            _ => {}
        }
    }
}

fn same_as_fresh(files: &[PathBuf]) -> Vec<String> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut bad = Vec::new();
    for f in files {
        let Ok(src) = std::fs::read_to_string(f) else { continue };
        for s in std::iter::once(src.clone()).chain(edits(&src)) {
            // SAFETY: the tests in this file take turns (`TURN`) and read no other variables.
            unsafe { std::env::set_var("PLOCEUS_NO_CACHE", "1") };
            let fresh = digest(&s, f);
            unsafe { std::env::remove_var("PLOCEUS_NO_CACHE") };
            let warm = digest(&s, f);
            let again = digest(&s, f);
            if let Some(d) = differs(&fresh, &warm).or_else(|| differs(&fresh, &again)) {
                bad.push(format!("{}: {d}", f.display()));
                break;
            }
        }
        // The cached build of the unchanged design after the edits.
        let first = digest(&src, f);
        unsafe { std::env::set_var("PLOCEUS_NO_CACHE", "1") };
        let fresh = digest(&src, f);
        unsafe { std::env::remove_var("PLOCEUS_NO_CACHE") };
        if let Some(d) = differs(&fresh, &first) {
            bad.push(format!("{}: unchanged again: {d}", f.display()));
        }
    }
    bad
}

/// Only every nth design, from the kth: `PLOCEUS_SHARE=k/n` (k from 1), to go through them all on many
/// machines at once. Without a `/` it is part of a design's name, to go through just those.
fn share(files: &mut Vec<PathBuf>) {
    let Ok(s) = std::env::var("PLOCEUS_SHARE") else { return };
    if !s.contains('/') {
        return files.retain(|f| f.to_string_lossy().contains(&s));
    }
    let (k, n) = s.split_once('/').and_then(|(k, n)| Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?))).filter(|(k, n)| (1..=*n).contains(k)).expect("PLOCEUS_SHARE is k/n");
    let mut i = 0;
    files.retain(|_| {
        i += 1;
        (i - 1) % n == k - 1
    });
}

fn corpus(dirs: &[&str]) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = dirs.iter().map(|d| root.join(d)).collect();
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "weave") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn main_thread() {
    let files: Vec<PathBuf> = corpus(&["examples"]).into_iter().take(12).collect();
    assert!(!files.is_empty());
    let bad = same_as_fresh(&files);
    assert!(bad.is_empty(), "cached builds differ from fresh ones: {bad:?}");
}

#[test]
#[ignore]
fn whole_corpus() {
    let mut files = corpus(&["examples", "agent-eval/runs"]);
    share(&mut files);
    let bad = same_as_fresh(&files);
    assert!(bad.is_empty(), "{} of {} differ: {bad:?}", bad.len(), files.len());
}

// ---------------------------------------------------------------------------------------
// Designs in several files: an assembly that includes part files.

/// A copy of an example folder to edit.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

fn edit(path: &Path, old: &str, new: &str) {
    let s = std::fs::read_to_string(path).unwrap();
    assert!(s.contains(old), "{} has no {old:?}", path.display());
    std::fs::write(path, s.replacen(old, new, 1)).unwrap();
}

/// Build the assembly warm (with the cache) and fresh; they must agree. The parts the warm
/// build built (the rest came from the cache).
fn warm_and_fresh(main: &Path) -> Vec<String> {
    let src = std::fs::read_to_string(main).unwrap();
    let warm = digest(&src, main);
    let built = ploceus_eval::last_built();
    unsafe { std::env::set_var("PLOCEUS_NO_CACHE", "1") };
    let fresh = digest(&src, main);
    unsafe { std::env::remove_var("PLOCEUS_NO_CACHE") };
    assert_eq!(warm, fresh, "the cached build of {} differs from a fresh one", main.display());
    built
}

#[test]
fn several_files() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let work = std::env::temp_dir().join(format!("ploceus-rebuild-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    copy_dir(&root.join("pcb_enclosure"), &work.join("enc"));
    copy_dir(&root.join("gear_pair"), &work.join("gears"));
    let enc = work.join("enc/design.weave");
    let all = |want: &[&str], got: Vec<String>, what: &str| {
        let mut got = got;
        got.sort();
        let mut want: Vec<String> = want.iter().map(|s| s.to_string()).collect();
        want.sort();
        assert_eq!(got, want, "parts built after {what}");
    };
    let first = warm_and_fresh(&enc);
    let every = ["pcb", "plug", "box", "nuts_front", "nuts_back", "lid"];
    assert!(first.len() == every.len() || first.is_empty(), "{first:?}");
    // Nothing changed: the whole design comes from the cache.
    all(&[], warm_and_fresh(&enc), "no change");
    // Pictures and exports written beside the design are not something it reads.
    for f in ["look.png", "lid.stl", "enclosure.3mf"] {
        std::fs::write(work.join("enc").join(f), f).unwrap();
    }
    all(&[], warm_and_fresh(&enc), "writing pictures and exports beside it");
    // The lid's file: only the lid.
    edit(&work.join("enc/parts/lid.weave"), "chamfer edges(plate.top, plate) 0.8", "chamfer edges(plate.top, plate) 0.7");
    all(&["lid"], warm_and_fresh(&enc), "editing parts/lid.weave");
    // A param of the lid's own, in its file: only the lid.
    edit(&work.join("enc/parts/lid.weave"), "param lid_t     = 3.6", "param lid_t     = 3.8");
    all(&["lid"], warm_and_fresh(&enc), "editing lid_t in parts/lid.weave");
    // The board's file: the plug sits on its connector, the box is built round it, the nuts
    // sit in the box, and the lid closes the box.
    edit(&work.join("enc/parts/pcb.weave"), "h: 3.2", "h: 3.3");
    all(&every, warm_and_fresh(&enc), "editing parts/pcb.weave");
    // The assembly's own lines below the includes: no part.
    edit(&enc, "check gap(pcb, lid) >= 1.5", "check gap(pcb, lid) >= 1.4");
    all(&[], warm_and_fresh(&enc), "editing a check in the assembly");
    // One the box's walls are made from: the box, the nuts placed on its faces, and the lid
    // that fits it. Not the board.
    edit(&work.join("enc/params.weave"), "param wall       = 2.4", "param wall       = 2.6");
    all(&["box", "nuts_front", "nuts_back", "lid"], warm_and_fresh(&enc), "editing wall in params.weave");
    // The board's size: everything.
    edit(&work.join("enc/params.weave"), "param pcb_l      = 70", "param pcb_l      = 72");
    all(&every, warm_and_fresh(&enc), "editing pcb_l in params.weave");
    // A comment: nothing.
    edit(&work.join("enc/params.weave"), "param vent_w ", "// vent width\nparam vent_w ");
    all(&[], warm_and_fresh(&enc), "a comment in params.weave");
    // A part file built on its own reuses nothing it should not: same as fresh.
    warm_and_fresh(&work.join("enc/parts/lid.weave"));
    warm_and_fresh(&work.join("enc/parts/box.weave"));

    // One file included twice with different values, one of them placed.
    let gears = work.join("gears/design.weave");
    warm_and_fresh(&gears);
    all(&[], warm_and_fresh(&gears), "no change");
    edit(&gears, "param z_small = 20", "param z_small = 21");
    all(&["pinion", "wheel"], warm_and_fresh(&gears), "changing the teeth both gears get");
    edit(&gears, "spin 180 / z_large", "spin 360 / z_large");
    // Moved, not built again.
    all(&[], warm_and_fresh(&gears), "turning the wheel");
    edit(&work.join("gears/parts/gear.weave"), "cut hole(d: bore)", "cut hole(d: bore + 0.2)");
    all(&["pinion", "wheel"], warm_and_fresh(&gears), "editing the gear file");
    let _ = std::fs::remove_dir_all(&work);
}

/// What a step made is used again only while everything it read is the same: a file it reads by
/// way of a component in another file, and (its problems) where its own lines stand.
#[test]
fn what_a_step_read() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let work = std::env::temp_dir().join(format!("ploceus-steps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(work.join("fonts")).unwrap();
    let main = work.join("tag.weave");
    std::fs::write(work.join("badge.weave"), "component badge(t: 1) {\n  word = text(\"AB\", size: 10, h: t, font: \"fonts/f.ttf\")\n}\n").unwrap();
    let design = "design tag \"a tag\"\nuse \"badge.weave\"\n\npart tag material PLA {\n  base = plate(40, 20, t: 3)\n  mark = add badge(t: 1) on base.top\n}\n\npart foot material PLA {\n  base = plate(10, 10, t: 3) at {x: 60}\n  thin = add block(0.3, 5, h: 6) on base.top\n}\n";
    std::fs::write(&main, design).unwrap();
    // No font there: the badge fails. Then it is there, and it builds; then it is gone again.
    let built = |src: &str| ploceus_eval::evaluate_in(src, Some(&work));
    let failed = |m: &ploceus_eval::Model| m.diags.iter().any(|d| d.code == "E0563");
    assert!(failed(&built(design)));
    let font = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ploceus-cli/assets/fonts/Figtree-400.ttf");
    std::fs::copy(&font, work.join("fonts/f.ttf")).unwrap();
    assert!(!failed(&built(design)), "the font is there now");
    std::fs::remove_file(work.join("fonts/f.ttf")).unwrap();
    assert!(failed(&built(design)), "the font is gone");
    // Lines put in above: every problem is told at its line.
    std::fs::write(&main, design.replacen("part tag", "// one\n// two\npart tag", 1)).unwrap();
    assert!(!warm_and_fresh(&main).contains(&"foot".to_string()), "nothing the foot reads changed");
    let _ = std::fs::remove_dir_all(&work);
}
