//! 5.7: fix lines that fit the design. Every code fix the digest offers as `(tried: it builds)`
//! is applied to the design and built here again: it must parse, refuse nothing new and clear
//! the problem it was offered for. Every other piece of code for this design in a fix line
//! carries what happened when it was tried. Swept over every example and test design, as they
//! are and broken on purpose (a fillet too large, a face name misspelt).

use ploceus_eval::fixes::{self, BUILDS};
use ploceus_eval::{Model, asked, evaluate_in};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn designs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root().join("examples"), root().join("agent-eval/fixtures")];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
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

/// Plenty of time, so every candidate is tried and the outcome does not depend on the machine.
const BUDGET: Duration = Duration::from_secs(120);

/// Check every fix of a built and verified model; the number of tried fixes that build.
fn check_fixes(name: &str, src: &str, dir: Option<&Path>, m: &Model) -> usize {
    let mut ok = 0;
    for d in &m.diags {
        let Some(fix) = &d.fix else { continue };
        assert!(fixes::unmarked(d, src).is_empty(), "{name}: {} offers code that was not tried: {fix}", d.code);
        for code in fixes::offered(fix) {
            let applied = fixes::apply_offered(m, d, src, &code).unwrap_or_else(|| panic!("{name}: {}: cannot apply its fix `{code}`", d.code));
            let (_, pd) = ploceus_lang::parser::parse(&applied);
            assert!(pd.is_empty(), "{name}: {}: `{code}` does not parse: {:?}", d.code, pd.first().map(|x| &x.message));
            // (As the kernel tries it: that it builds, not what its simulated checks come to.)
            let trial = asked::with(asked::Run::known(), || evaluate_in(&applied, dir));
            assert_eq!(fixes::outcome(m, d, &trial), fixes::Outcome::Builds, "{name}: {} `{code}` was offered as building but does not:\n{}", d.code, trial.diags.iter().map(|x| format!("{} {}", x.code, x.message)).collect::<Vec<_>>().join("\n"));
            ok += 1;
        }
    }
    ok
}

fn built(src: &str, dir: Option<&Path>) -> Model {
    let mut m = evaluate_in(src, dir);
    fixes::verify(&mut m, src, dir, BUDGET);
    m
}

#[test]
fn every_offered_fix_in_every_design_builds() {
    let mut tried = 0;
    let all = designs();
    assert!(all.len() >= 20);
    for p in &all {
        let src = std::fs::read_to_string(p).unwrap();
        let m = built(&src, p.parent());
        tried += check_fixes(&p.display().to_string(), &src, p.parent(), &m);
    }
    assert!(tried >= 2, "the designs as they are should offer some tried fixes, got {tried}");
}

/// The size of each fillet or chamfer line made six times larger, one at a time; and each face
/// name `.top` misspelt `.topp` once. Small designs only (each is built many times).
fn broken(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let (file, _) = ploceus_lang::parser::parse(src);
    for it in &file.items {
        let ploceus_lang::ast::Item::Part(p) = it else { continue };
        for f in &p.features {
            if let ploceus_lang::ast::FeatureOp::Dress { size, .. } = &f.op
                && let ploceus_lang::ast::ExprKind::Num { value, .. } = &size.kind
            {
                let s = format!("{}{}{}", &src[..size.span.start as usize], ploceus_lang::units::trim(value * 6.0), &src[size.span.end as usize..]);
                out.push((format!("{}.{} x6", p.name.name, f.name.name), s));
            }
        }
    }
    if let Some(i) = src.find(".top ") {
        out.push(("`.top` misspelt".into(), format!("{}.topp {}", &src[..i], &src[i + 5..])));
    }
    out
}

#[test]
fn fixes_for_designs_broken_on_purpose_build() {
    let mut tried = 0;
    let mut sized = 0;
    let mut named = 0;
    for p in designs() {
        let src = std::fs::read_to_string(&p).unwrap();
        if src.len() > 2500 {
            continue;
        }
        let base = evaluate_in(&src, p.parent());
        if base.elapsed_ms > 1500.0 {
            continue;
        }
        for (what, bad) in broken(&src) {
            let m = built(&bad, p.parent());
            let name = format!("{} ({what})", p.display());
            tried += check_fixes(&name, &bad, p.parent(), &m);
            for d in m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error) {
                let fix = d.fix.as_deref().unwrap_or("");
                if fix.starts_with('`') && fix.contains(BUILDS) {
                    sized += 1;
                }
                if fix.contains("did you mean") && fix.contains(BUILDS) {
                    named += 1;
                }
            }
        }
    }
    assert!(sized >= 3, "a too-large fillet should get a smaller size that builds in several designs, got {sized}");
    assert!(named >= 3, "a misspelt face should get a name that builds in several designs, got {named}");
    assert!(tried >= sized + named);
}

/// A fix that cannot work is not offered as one: here the only code in the fix is a feature
/// line that does not build, so it is marked as tried and failing.
#[test]
fn a_fix_that_does_not_build_says_so() {
    let src = "part p material PLA {\n  body = box(20, 20, h: 10)\n  hole = cut hole(d: 3) on body.top through\n}\n";
    let mut m = evaluate_in(src, None);
    assert_eq!(m.errors(), 0);
    // A made-up warning offering a line that does not build (a fillet far too large).
    m.diags.push(ploceus_lang::Diag::warning("W0524", "test", m.diags.first().map_or(ploceus_lang::Span::default(), |d| d.span)).path("p").fix("round it: `soft = fillet body.top.edges 40` as the part's last line"));
    fixes::verify(&mut m, src, None, BUDGET);
    let fix = m.diags.last().unwrap().fix.clone().unwrap();
    assert!(fix.contains(&format!("`soft = fillet body.top.edges 40`{}", fixes::DOES_NOT)), "{fix}");
    assert!(fixes::offered(&fix).is_empty(), "{fix}");
}

/// A right fix that lets its line get further, to a refusal that was hidden behind it, is not
/// "does not build": `wal` put right as `wall`, then `body.topp` is refused on the same line.
/// The agent is told the fix clears this and what to fix next, not to adapt a correct name.
#[test]
fn a_right_fix_that_uncovers_the_next_problem_says_so() {
    let src = "param wall = 2\npart cup material PLA {\n  body = cylinder(d: 50, h: 60)\n  inner = shell body.topp wal\n}\n";
    let m = built(src, None);
    let d = m.diags.iter().find(|d| d.message.contains("`wal`")).unwrap_or_else(|| panic!("{:?}", m.diags));
    let fix = d.fix.clone().unwrap();
    assert!(fix.contains(&format!("`wall`{}", fixes::REVEALS_START)) && fix.contains("topp"), "{fix}");
    assert!(!fix.contains(fixes::DOES_NOT), "{fix}");
    // Both fixes together build.
    let both = src.replace(" wal\n", " wall\n").replace("topp", "top");
    assert_eq!(evaluate_in(&both, None).errors(), 0);
    // A fix whose trial is refused on another line stays "does not build".
    let other = "param wall = 2\npart cup material PLA {\n  body = cylinder(d: 50, h: 60)\n  inner = shell body.top wal\n  lip = add cylinder(d: 4, h: 2) on inner.topp\n}\n";
    let m = built(other, None);
    if let Some(d) = m.diags.iter().find(|d| d.message.contains("`wal`")) {
        assert!(!d.fix.as_deref().unwrap_or("").contains(fixes::REVEALS_START), "{:?}", d.fix);
    }
}

/// A pick that names an earlier round (`[ledge, vert]`) takes in the inside edge at the foot of
/// the corner it rounded, and is refused there: the fix picks the wall too, at the size asked
/// for, and says what that adds.
#[test]
fn a_pick_that_catches_the_foot_of_a_rounded_corner_is_given_the_wall_too() {
    let src = "part p material PLA {\n  body = box(60, 40, h: 60)\n  ledge = add box(60, 30, h: 20) at {y: -35}\n  vert = fillet body.edges(along: z) 3\n  top = fillet edges(ledge.top, [ledge, vert]) 1.2\n}\n";
    let mut m = built(src, None);
    fixes::verify(&mut m, src, None, std::time::Duration::from_secs(120));
    let fix = m.diags.iter().find(|d| d.code == "E0520").and_then(|d| d.fix.clone()).unwrap_or_else(|| panic!("{:?}", m.diags));
    assert!(fix.starts_with("`top = fillet edges(ledge.top, [ledge, vert, body]) 1.2` (tried: it builds)"), "{fix}");
}
