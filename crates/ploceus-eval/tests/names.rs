//! `ploceus check`: what is wrong with the words of a design is told without building it, and
//! nothing is said against one that builds.

use ploceus_eval::check_in;

fn told(src: &str) -> Vec<String> {
    check_in(src, None).0.iter().map(|d| format!("{}: {}", d.code, d.message)).collect()
}

#[test]
fn a_name_nothing_has_is_told_before_the_build() {
    for (line, name) in [
        ("part a { b = bx(10, 10, h: 5) }", "bx"),
        ("part a { b = box(10, 10, h: 5)\n  c = cut hoel(d: 3) on b.top }", "hoel"),
        ("let n = roundup(2.5)\npart a { b = box(n, 10, h: 5) }", "roundup"),
        ("part a { b = box(max(sqroot(4), 3), 10, h: 5) }", "sqroot"),
        ("part a { b = box(10, 10, h: 5) }\ncheck min_z(a) >= 3", "min_z"),
        ("part a { b = box(10, 10, h: 5) }\ncheck no_overlap(a)", "no_overlap"),
    ] {
        let said = told(line);
        assert!(said.len() == 1 && said[0].starts_with("E0316") && said[0].contains(&format!("`{name}`")), "{line}: {said:?}");
    }
    // A measure where a size goes; a near miss gets its name.
    assert!(told("part a { b = box(10, 10, h: 5) }\nlet h = height(a)")[0].contains("is a measure"));
    let (d, _) = check_in("part a { b = bx(10, 10, h: 5) }", None);
    assert_eq!(d[0].fix.as_deref(), Some("did you mean `box`?"));
}

#[test]
fn nothing_is_said_of_designs_that_build() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut seen = 0;
    for dir in ["../../examples", "tests/fixtures", "tests/fixtures/checked"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap() {
            let p = e.unwrap().path();
            // (The two are wrong on purpose.)
            if p.extension().is_none_or(|x| x != "weave") || p.file_stem().is_some_and(|n| n.to_string_lossy().starts_with("fail")) {
                continue;
            }
            let (d, _) = check_in(&std::fs::read_to_string(&p).unwrap(), p.parent());
            let wrong: Vec<_> = d.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).map(|d| &d.message).collect();
            assert!(wrong.is_empty(), "{}: {wrong:?}", p.display());
            seen += 1;
        }
    }
    assert!(seen > 80, "{seen}");
}
