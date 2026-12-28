//! `ploceus import gripper.step bolts.stl [-o folder]` (or a folder, or a design that has files
//! imported already): CAD files as a design, a part for each of
//! their solids, and what the files leave out (materials, solids that cannot be read, what may
//! move). With `-o` the design is written there, with a copy of each file.

use ploceus_eval::incoming::{Incoming, side_by_side, title_of};
use ploceus_kernel::read::{Asked, Format};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: ploceus import <file, folder or design.weave> ... [-o <folder>] [--scale 25.4] [--h 3]";

pub fn run(args: &[String]) -> ExitCode {
    let (mut files, mut out, mut scale, mut h): (Vec<PathBuf>, Option<PathBuf>, _, _) = (vec![], None, None, None);
    let mut it = args.iter();
    let fail = |m: String| { eprintln!("{m}"); ExitCode::from(2) };
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--out" => match it.next() { Some(f) => out = Some(f.into()), None => return fail(USAGE.into()) },
            "--scale" | "--h" => {
                let Some(x) = it.next().and_then(|x| x.parse::<f64>().ok()).filter(|x| *x > 0.0) else { return fail(format!("{a} takes a number above 0\n{USAGE}")) };
                *(if a == "--h" { &mut h } else { &mut scale }) = Some(x);
            }
            f if f.starts_with('-') => return fail(format!("ploceus import has no option {f}\n{USAGE}")),
            f => files.push(f.into()),
        }
    }
    if files.is_empty() {
        return fail(USAGE.into());
    }
    // What is not there is said, and the rest read: one name in five is no reason to say nothing.
    let (files, missing) = found(&files);
    for m in &missing {
        eprintln!("{m}");
    }
    if files.is_empty() || (out.is_some() && !missing.is_empty()) {
        return ExitCode::from(2);
    }
    let mut all = Incoming::default();
    for (path, shown) in files.iter().zip(side_by_side(&files)) {
        let Some(kind) = Format::of(&shown) else {
            return fail(match ploceus_eval::import::closed(&shown) {
                Some((program, how)) => format!("{shown} is {program}'s own kind of file: export it as STEP there ({how})"),
                None => format!("{shown} is not a kind of file Ploceus imports"),
            });
        };
        let asked = Asked { unit: scale.filter(|_| kind.unitless()), thick: h.filter(|_| kind.is_flat()) };
        if let Err(e) = all.add(path, &shown, asked) {
            eprintln!("{shown}: {}", e.message);
            if let Some(f) = e.fix {
                eprintln!("  fix: {f}");
            }
            return ExitCode::from(1);
        }
    }
    print!("{}", all.brief());
    if let Some(folder) = out {
        match all.save(&folder, &files, &title_of(&files[0].to_string_lossy())) {
            Ok(to) => println!("wrote {}", to.display()),
            Err(e) => return fail(format!("could not write the design: {e}")),
        }
    }
    ExitCode::SUCCESS
}

/// The files asked for: each by its name, a pattern or its folder, whatever the case of its ending
/// (`*.step` is `ARM.STEP` too), none twice; and what was asked for that is not there.
fn found(asked: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
    let (mut files, mut missing): (Vec<PathBuf>, Vec<String>) = Default::default();
    for path in asked {
        let these = if path.is_dir() {
            let inside = listed(path);
            let designs: Vec<PathBuf> = inside.iter().filter(|f| ends(f, "weave")).flat_map(|f| imported_by(f)).collect();
            // (Those a design has: beside them may be what was exported from it.)
            if designs.is_empty() { inside.into_iter().filter(|f| Format::of(&f.to_string_lossy()).is_some()).collect() } else { designs }
        } else if ends(path, "weave") {
            imported_by(path)
        } else if path.is_file() {
            vec![path.clone()]
        } else {
            let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            listed(folder).into_iter().filter(|f| f.file_name().is_some_and(|n| like(&name, &n.to_string_lossy().to_lowercase()))).collect()
        };
        if these.is_empty() {
            missing.push(if path.is_dir() || ends(path, "weave") && path.is_file() { format!("{}: no CAD files there", path.display()) } else { format!("{}: no such file", path.display()) });
        }
        for f in these {
            let same = |g: &PathBuf| *g == f || matches!((g.canonicalize(), f.canonicalize()), (Ok(a), Ok(b)) if a == b);
            if !f.is_file() {
                missing.push(format!("{}: no such file", f.display()));
            } else if !files.iter().any(same) {
                files.push(f);
            }
        }
    }
    (files, missing)
}

fn ends(path: &Path, with: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(with))
}

/// The files of a folder, by name.
fn listed(folder: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    all.sort();
    // (`./arm.step` is called `arm.step`.)
    all.into_iter().map(|p| p.strip_prefix(".").map(Path::to_path_buf).unwrap_or(p)).collect()
}

/// The files a design imports, in its order.
fn imported_by(design: &Path) -> Vec<PathBuf> {
    let folder = design.parent().unwrap_or(Path::new(""));
    let Ok(text) = std::fs::read_to_string(design) else { return Vec::new() };
    let mut files: Vec<PathBuf> = Vec::new();
    for line in text.lines().map(|l| l.split("//").next().unwrap_or("")) {
        for name in line.split("import(").skip(1).filter_map(|r| r.trim_start().strip_prefix('"')?.split('"').next()) {
            let f = folder.join(name);
            if !files.contains(&f) {
                files.push(f);
            }
        }
    }
    files
}

/// Whether a name fits a pattern with `*` in it.
fn like(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((start, rest)) => name.strip_prefix(start).is_some_and(|n| (0..=n.len()).filter(|&k| n.is_char_boundary(k)).any(|k| like(rest, &n[k..]))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_found_by_folder_pattern_and_design_whatever_their_case() {
        let dir = std::env::temp_dir().join(format!("ploceus-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["ARM.STEP", "base.step", "notes.txt", "exported.stl"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let of = |asked: &[&str]| {
            let (files, missing) = found(&asked.iter().map(|a| dir.join(a)).collect::<Vec<_>>());
            (files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>(), missing.len())
        };
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(of(&["*.step"]), (s(&["ARM.STEP", "base.step"]), 0));
        assert_eq!(of(&["*.STEP", "*.step"]), (s(&["ARM.STEP", "base.step"]), 0));
        assert_eq!(of(&["nothere.step", "base.step", "*.iges"]), (s(&["base.step"]), 2));
        assert_eq!(of(&[""]), (s(&["ARM.STEP", "base.step", "exported.stl"]), 0));
        // A design says which are its own, and their order.
        std::fs::write(dir.join("design.weave"), "part b { body = import(\"base.step\") }\n// import(\"old.step\")\npart a { body = import(\"ARM.STEP\", solid: 2) }\npart c { body = import(\"ARM.STEP\") }\n").unwrap();
        for a in ["design.weave", ""] {
            assert_eq!(of(&[a]), (s(&["base.step", "ARM.STEP"]), 0));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
