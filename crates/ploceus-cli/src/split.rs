//! `ploceus split design.weave`: a design written in one file becomes the same design in
//! several files: one file per part under `parts/`, the definitions two or more files read in
//! `params.weave`, and `design.weave` the assembly that includes them. Nothing about the
//! parts changes: the split design is built and compared, part by part, with the original
//! before any file is written.
//!
//! Where each line goes:
//! - a part goes to `parts/<name>.weave`, with the parts it names included bare (parts that
//!   name each other stay in one file);
//! - a param, let, component or sketch read by one file only goes to that file; one read by
//!   two or more goes to `params.weave`;
//! - a `check` or `require` that reads one part only (or one part file's params only) goes to
//!   that part's file; the assembly, hardware and checks across parts stay in `design.weave`.

use ploceus_lang::ast::{File, Item};
use ploceus_lang::lexer::{Tok, lex};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use std::path::Path;

/// Where an item goes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
enum Dest {
    Design,
    Params,
    /// A part file, by its group.
    Group(usize),
}

pub fn run(path: &str, write: bool, o: &mut String) -> Result<(), String> {
    let p = Path::new(path);
    let dir = p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let src = std::fs::read_to_string(p).map_err(|e| format!("cannot read {path}: {e}"))?;
    let (file, diags) = ploceus_lang::check(&src);
    if let Some(d) = diags.iter().find(|d| d.severity == ploceus_lang::Severity::Error) {
        return Err(format!("{path} has errors ({} {}): fix them before splitting", d.code, d.message));
    }
    if file.items.iter().any(|i| matches!(i, Item::Include { .. })) {
        return Err(format!("{path} includes other files already: split works on a design in one file"));
    }
    let plan = plan(&src, &file)?;
    // Build the original and the split design and compare their parts.
    let before = parts_of(&src, Some(dir));
    let tmp = std::env::temp_dir().join(format!("ploceus-split-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    for (rel, text) in &plan {
        let f = tmp.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&f, text).map_err(|e| e.to_string())?;
    }
    // Libraries the design uses, so the copy builds where it stands.
    for item in &file.items {
        if let Item::Use { path: u, .. } = item {
            let from = dir.join(u);
            let to = tmp.join(u);
            let _ = std::fs::create_dir_all(to.parent().unwrap());
            let _ = std::fs::copy(&from, &to);
        }
    }
    let main = tmp.join("design.weave");
    let split_src = std::fs::read_to_string(&main).unwrap();
    let after = parts_of(&split_src, Some(&tmp));
    let _ = std::fs::remove_dir_all(&tmp);
    let before = before.map_err(|e| format!("{path} does not build, so it was not split:\n{e}"))?;
    let after = match after {
        Ok(a) => a,
        Err(e) => return Err(format!("the split design does not build, so nothing was written:\n{e}")),
    };
    if before != after {
        let mut why = String::new();
        for (a, b) in before.iter().zip(&after) {
            if a != b {
                let _ = writeln!(why, "  before: {a}\n  after:  {b}");
            }
        }
        return Err(format!("the split design's parts differ from the original, so nothing was written:\n{why}"));
    }
    let name = p.file_name().unwrap().to_string_lossy().into_owned();
    for (rel, text) in &plan {
        let rel = if rel == "design.weave" { name.clone() } else { rel.clone() };
        if write {
            let f = dir.join(&rel);
            std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::write(&f, text).map_err(|e| format!("cannot write {rel}: {e}"))?;
            let _ = writeln!(o, "wrote {rel} ({} lines)", text.lines().count());
        } else {
            let _ = writeln!(o, "== {rel}\n{text}");
        }
    }
    let _ = writeln!(o, "{} parts, built before and after the split: the same sizes and volumes", before.len());
    Ok(())
}

/// Each part's digest header without the file it comes from: its size, place and volume.
fn parts_of(src: &str, dir: Option<&Path>) -> Result<Vec<String>, String> {
    let m = ploceus_eval::evaluate_in(src, dir);
    let d = ploceus_eval::digest(&m, src, "design.weave");
    if m.errors() > 0 {
        return Err(d);
    }
    let mut v: Vec<String> = d
        .lines()
        .filter(|l| l.starts_with("part "))
        .map(|l| {
            // `part box (from parts/box.weave, PLA):` reads `part box (PLA):`
            let Some(a) = l.find(" (from ") else { return l.to_string() };
            let rest = &l[a + 7..];
            let cut = rest.find(", ").filter(|&c| c < rest.find(')').unwrap_or(usize::MAX));
            match cut {
                Some(c) => format!("{} ({}", &l[..a], &rest[c + 2..]),
                None => format!("{}{}", &l[..a], &rest[rest.find(')').map_or(0, |e| e + 1)..]),
            }
        })
        .collect();
    v.sort();
    Ok(v)
}

/// The names an item reads: identifiers in its text, without member names (`box.top`'s
/// `top`) and argument names (`h:`).
fn reads(text: &str) -> BTreeSet<String> {
    let Ok(toks) = lex(text) else { return BTreeSet::new() };
    let mut out = BTreeSet::new();
    for (i, t) in toks.iter().enumerate() {
        let Tok::Ident(n) = &t.tok else { continue };
        let after_dot = i > 0 && toks[i - 1].tok == Tok::Sym(".");
        let named_arg = toks.get(i + 1).is_some_and(|n| n.tok == Tok::Sym(":"));
        if !after_dot && !named_arg {
            out.insert(n.clone());
        }
    }
    out
}

fn defined(item: &Item) -> Option<&str> {
    match item {
        Item::Param(p) => Some(&p.name.name),
        Item::Let { name, .. } | Item::Sketch { name, .. } => Some(&name.name),
        Item::Component(c) => Some(&c.name.name),
        _ => None,
    }
}

/// The files of the split design: (path, text), `design.weave` last.
fn plan(src: &str, file: &File) -> Result<Vec<(String, String)>, String> {
    let items = &file.items;
    // Each item's text: from the end of the line before it (its comments come with it) to
    // the end of its last line.
    let mut texts = Vec::new();
    let mut prev_end = 0usize;
    for it in items {
        let s = it.span();
        let mut end = s.end as usize;
        while end < src.len() && src.as_bytes()[end] != b'\n' {
            end += 1;
        }
        let start = prev_end.min(s.start as usize);
        let t = src[start..end].trim_start_matches('\n').to_string();
        texts.push(t);
        prev_end = (end + 1).min(src.len());
    }
    let tail = src[prev_end.min(src.len())..].trim().to_string();
    let read: Vec<BTreeSet<String>> = items.iter().zip(&texts).map(|(it, t)| {
        // A design line names the design and a use line a file: neither reads anything.
        if matches!(it, Item::Design { .. } | Item::Use { .. }) {
            return BTreeSet::new();
        }
        let mut r = reads(t);
        if let Some(n) = defined(it) {
            r.remove(n);
        }
        if let Item::Part(p) = it {
            r.remove(&p.name.name);
        }
        r
    }).collect();
    let defs: HashMap<&str, usize> = items.iter().enumerate().filter_map(|(i, it)| defined(it).map(|n| (n, i))).collect();
    let parts: Vec<usize> = items.iter().enumerate().filter(|(_, it)| matches!(it, Item::Part(_))).map(|(i, _)| i).collect();
    let part_of: HashMap<&str, usize> = parts.iter().enumerate().map(|(k, &i)| {
        let Item::Part(p) = &items[i] else { unreachable!() };
        (p.name.name.as_str(), k)
    }).collect();
    if parts.len() < 2 {
        return Err("the design has fewer than two parts: there is nothing to split".into());
    }
    // The parts an item names, directly or through the definitions it reads.
    let mut names_parts: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); items.len()];
    for i in 0..items.len() {
        let mut stack = vec![i];
        let mut seen = BTreeSet::new();
        while let Some(j) = stack.pop() {
            if !seen.insert(j) {
                continue;
            }
            for n in &read[j] {
                if let Some(&k) = part_of.get(n.as_str()) {
                    names_parts[i].insert(k);
                }
                if let Some(&d) = defs.get(n.as_str()) {
                    stack.push(d);
                }
            }
        }
    }
    // Groups: parts that name each other, directly or not, share a file.
    let n = parts.len();
    let mut reach = vec![vec![false; n]; n];
    for (k, &i) in parts.iter().enumerate() {
        for &q in &names_parts[i] {
            reach[k][q] = true;
        }
    }
    for m in 0..n {
        for a in 0..n {
            if reach[a][m] {
                for b in 0..n {
                    if reach[m][b] {
                        reach[a][b] = true;
                    }
                }
            }
        }
    }
    let mut group = vec![usize::MAX; n];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for a in 0..n {
        if group[a] != usize::MAX {
            continue;
        }
        let g = groups.len();
        let mut members = vec![a];
        group[a] = g;
        for b in a + 1..n {
            if reach[a][b] && reach[b][a] {
                group[b] = g;
                members.push(b);
            }
        }
        groups.push(members);
    }
    // A reference part (the board, the nuts) that names one other group only, and is named by
    // no other group, stays with the part it stands for: in the file of the part it names.
    for k in 0..n {
        let Item::Part(p) = &items[parts[k]] else { continue };
        if groups[group[k]].len() != 1 || !p.modifiers.iter().any(|(m, _)| m.name == "reference") {
            continue;
        }
        let targets: BTreeSet<usize> = names_parts[parts[k]].iter().map(|&q| group[q]).filter(|&g| g != group[k]).collect();
        let named_by: BTreeSet<usize> = (0..n).filter(|&q| q != k && names_parts[parts[q]].contains(&k)).map(|q| group[q]).collect();
        if targets.len() == 1 && named_by.iter().all(|g| targets.contains(g)) {
            let to = *targets.iter().next().unwrap();
            let from = group[k];
            groups[from].clear();
            groups[to].push(k);
            group[k] = to;
        }
    }
    // Drop emptied groups, keeping the order of the parts.
    let mut keep: Vec<Vec<usize>> = groups.into_iter().filter(|g| !g.is_empty()).collect();
    for g in &mut keep {
        g.sort();
    }
    keep.sort_by_key(|g| g[0]);
    for (gi, g) in keep.iter().enumerate() {
        for &k in g {
            group[k] = gi;
        }
    }
    let groups = keep;
    // Where each item goes, definitions settled last.
    let mut dest: Vec<Option<Dest>> = vec![None; items.len()];
    for (k, &i) in parts.iter().enumerate() {
        dest[i] = Some(Dest::Group(group[k]));
    }
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Design { .. } | Item::Assembly { .. } | Item::Hardware { .. } | Item::Weld { .. } | Item::Use { .. } => dest[i] = Some(Dest::Design),
            Item::Check { .. } | Item::Precise { .. } => {
                let gs: BTreeSet<usize> = names_parts[i].iter().map(|&k| group[k]).collect();
                dest[i] = Some(if gs.len() == 1 { Dest::Group(*gs.iter().next().unwrap()) } else { Dest::Design });
            }
            _ => {}
        }
    }
    // Definitions: placed by who reads them; a definition read by a definition in
    // params.weave goes there too. `require` lines follow the params they read.
    let def_items: Vec<usize> = (0..items.len()).filter(|&i| defined(&items[i]).is_some()).collect();
    // A `require` goes with the params it reads when they all end up in one part's file;
    // otherwise it stays in the assembly, and then it reads those params from there too.
    let mut held: BTreeSet<usize> = BTreeSet::new();
    for _ in 0..50 {
        loop {
            let mut changed = false;
            for &d in def_items.iter().rev() {
                let name = defined(&items[d]).unwrap();
                let users: BTreeSet<Dest> = (0..items.len())
                    .filter(|&j| j != d && read[j].contains(name))
                    .filter_map(|j| match &items[j] {
                        Item::Require { .. } if !held.contains(&j) => None,
                        _ => dest[j],
                    })
                    .collect();
                let place = if users.len() == 1 { *users.iter().next().unwrap() } else { Dest::Params };
                if dest[d] != Some(place) {
                    dest[d] = Some(place);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut more = false;
        for (i, it) in items.iter().enumerate() {
            if let Item::Require { .. } = it {
                let ds: BTreeSet<Dest> = read[i].iter().filter_map(|n| defs.get(n.as_str()).and_then(|&d| dest[d])).collect();
                let place = match ds.iter().next() {
                    Some(&Dest::Group(g)) if ds.len() == 1 && !held.contains(&i) => Dest::Group(g),
                    _ => Dest::Design,
                };
                dest[i] = Some(place);
                if place == Dest::Design && ds.iter().any(|d| matches!(d, Dest::Group(_))) && held.insert(i) {
                    more = true;
                }
            }
        }
        if !more {
            break;
        }
    }
    for &d in &def_items {
        if dest[d] == Some(Dest::Params) && !names_parts[d].is_empty() {
            return Err(format!("`{}` reads a part and is read by several files: move it into the part that needs it, then split", defined(&items[d]).unwrap()));
        }
    }
    let part_name = |k: usize| match &items[parts[k]] {
        Item::Part(p) => p.name.name.clone(),
        _ => unreachable!(),
    };
    let group_file = |g: usize| format!("{}.weave", part_name(groups[g][0]));
    let uses: Vec<&String> = items.iter().filter_map(|it| if let Item::Use { path, .. } = it { Some(path) } else { None }).collect();
    let design_name = items.iter().find_map(|it| if let Item::Design { name, .. } = it { Some(name.name.clone()) } else { None }).unwrap_or_else(|| "design".into());
    let has_params = dest.contains(&Some(Dest::Params));

    let mut files = Vec::new();
    if has_params {
        let mut t = format!("// Shared by two or more files of {design_name} (`use \"params.weave\"`).\n");
        for u in &uses {
            let _ = writeln!(t, "use \"{u}\"");
        }
        for (i, tx) in texts.iter().enumerate() {
            if dest[i] == Some(Dest::Params) {
                let _ = writeln!(t, "{tx}");
            }
        }
        files.push(("params.weave".to_string(), t));
    }
    for (g, members) in groups.iter().enumerate() {
        let names: Vec<String> = members.iter().map(|&k| part_name(k)).collect();
        let mut t = format!("design {} \"{} (from {design_name})\"\n", names[0], names.join(", "));
        for u in &uses {
            let _ = writeln!(t, "use \"../{u}\"");
        }
        let needs_params = (0..items.len()).any(|i| dest[i] == Some(Dest::Group(g)) && read[i].iter().any(|nm| defs.get(nm.as_str()).is_some_and(|&d| dest[d] == Some(Dest::Params))));
        if has_params && needs_params {
            t.push_str("use \"../params.weave\"\n");
        }
        // The other groups it names, each included bare (inside the assembly: the same parts).
        let named: BTreeSet<usize> = (0..items.len())
            .filter(|&i| dest[i] == Some(Dest::Group(g)))
            .flat_map(|i| names_parts[i].iter().map(|&k| group[k]))
            .filter(|&h| h != g)
            .collect();
        for h in named {
            let _ = writeln!(t, "include \"{}\"", group_file(h));
        }
        t.push('\n');
        for (i, tx) in texts.iter().enumerate() {
            if dest[i] == Some(Dest::Group(g)) {
                spaced(&mut t, &items[i]);
                let _ = writeln!(t, "{tx}");
            }
        }
        files.push((format!("parts/{}", group_file(g)), t));
    }
    // The assembly: its design and use lines, the includes, then everything else it keeps.
    let mut t = String::new();
    let head = |it: &Item| matches!(it, Item::Design { .. } | Item::Use { .. });
    for (i, tx) in texts.iter().enumerate() {
        if dest[i] == Some(Dest::Design) && head(&items[i]) {
            let _ = writeln!(t, "{tx}");
        }
    }
    if has_params {
        t.push_str("use \"params.weave\"\n");
    }
    t.push('\n');
    for g in 0..groups.len() {
        let _ = writeln!(t, "include \"parts/{}\"", group_file(g));
    }
    for (i, tx) in texts.iter().enumerate() {
        if dest[i] == Some(Dest::Design) && !head(&items[i]) {
            spaced(&mut t, &items[i]);
            let _ = writeln!(t, "{tx}");
        }
    }
    if !tail.is_empty() {
        let _ = writeln!(t, "{tail}");
    }
    files.push(("design.weave".to_string(), t));
    Ok(files)
}

/// A blank line before a block (a part, component, sketch or assembly) unless there is one.
fn spaced(t: &mut String, item: &Item) {
    let block = matches!(item, Item::Part(_) | Item::Component(_) | Item::Sketch { .. } | Item::Assembly { .. });
    if block && !t.ends_with("\n\n") && !t.is_empty() {
        t.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::run;

    fn folder(name: &str, src: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ploceus-split-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("design.weave"), src).unwrap();
        d
    }

    /// The PCB enclosure splits like the hand-made split: params, the board (with its plug),
    /// the box (with its nuts), the lid; and the split design builds the same parts.
    #[test]
    fn splits_the_enclosure_like_the_hand_split() {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/pcb_enclosure.weave")).unwrap();
        let d = folder("enc", &src);
        let mut o = String::new();
        run(d.join("design.weave").to_str().unwrap(), true, &mut o).unwrap();
        assert!(o.contains("6 parts, built before and after the split"), "{o}");
        let mut files: Vec<String> = std::fs::read_dir(d.join("parts")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        files.sort();
        assert_eq!(files, ["box.weave", "lid.weave", "pcb.weave"]);
        let lid = std::fs::read_to_string(d.join("parts/lid.weave")).unwrap();
        assert!(lid.contains("include \"box.weave\"") && lid.contains("param lid_t") && lid.contains("require fit"), "{lid}");
        let params = std::fs::read_to_string(d.join("params.weave")).unwrap();
        assert!(params.contains("param wall") && !params.contains("lid_t"), "{params}");
        let main = std::fs::read_to_string(d.join("design.weave")).unwrap();
        assert!(main.contains("include \"parts/lid.weave\"") && main.contains("assembly {") && !main.contains("part box"), "{main}");
        // Splitting it again is refused: it is in several files already.
        assert!(run(d.join("design.weave").to_str().unwrap(), true, &mut String::new()).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A `require` on a param that only one part reads goes with that part, and the param with it.
    #[test]
    fn a_require_follows_its_param() {
        let src = "design t\nparam w = 20 in 10..40\nparam t = 2 in 1..4\npart a material PLA { body = box(w, w, h: 5) }\npart b material PLA { body = plate(10, 10, t: t) on a.body.top }\nrequire t >= 1.5\n";
        let d = folder("req", src);
        run(d.join("design.weave").to_str().unwrap(), true, &mut String::new()).unwrap();
        let b = std::fs::read_to_string(d.join("parts/b.weave")).unwrap();
        assert!(b.contains("param t") && b.contains("require t >= 1.5") && b.contains("include \"a.weave\""), "{b}");
        assert!(!d.join("params.weave").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
