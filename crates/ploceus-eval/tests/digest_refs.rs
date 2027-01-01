//! One finding shape with stable codes, the digest's size budget, stable face names through
//! splits and merges, and recovery when an edit breaks later features.

use ploceus_eval::finding::{Level, findings};
use ploceus_eval::{DigestOpts, Model, Status, codes, digest, digest_with, evaluate, evaluate_in, json_with};
use std::time::Duration;

fn shown(m: &Model, src: &str) -> String {
    digest(m, src, "t.weave")
}

fn status<'a>(m: &'a Model, part: &str, feat: &str) -> &'a Status {
    &m.parts.iter().find(|p| p.name == part).unwrap().features.iter().find(|f| f.name == feat).unwrap().status
}

fn extent(m: &Model, part: &str, feat: &str) -> (ploceus_geom::Vec3, ploceus_geom::Vec3) {
    m.parts.iter().find(|p| p.name == part).unwrap().features.iter().find(|f| f.name == feat).unwrap().extent.unwrap()
}

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// ---------------------------------------------------------------- 9.1: one shape, stable codes

/// Every code written anywhere in the source is in the registry, so `ploceus docs codes` and the
/// digest's codes never drift apart, and no registered code is listed twice.
#[test]
fn every_code_in_the_source_is_registered() {
    let mut missing = Vec::new();
    let mut stack = vec![root().join("crates")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "target" && n != "tests") {
                    stack.push(p);
                }
                continue;
            }
            if p.extension().is_none_or(|x| x != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            let b = text.as_bytes();
            for i in 0..b.len().saturating_sub(6) {
                if b[i] == b'"' && (b[i + 1] == b'E' || b[i + 1] == b'W') && b[i + 2..i + 6].iter().all(u8::is_ascii_digit) && b[i + 6] == b'"' {
                    let code = &text[i + 1..i + 6];
                    if codes::meaning(code).is_none() && !missing.iter().any(|(c, _): &(String, String)| c == code) {
                        missing.push((code.to_string(), p.display().to_string()));
                    }
                }
            }
        }
    }
    assert!(missing.is_empty(), "add these to crates/ploceus-eval/src/codes.rs (code, one-line meaning): {missing:?}");
    let mut seen = std::collections::HashSet::new();
    for (c, m) in codes::CODES {
        assert!(seen.insert(*c), "{c} is listed twice");
        assert!(c.len() == 5 && "EWCN".contains(&c[..1]) && c[1..].bytes().all(|b| b.is_ascii_digit()), "{c}");
        assert!(!m.is_empty());
    }
    let listing = codes::listing();
    assert!(listing.contains("E0514") && listing.contains("W0530") && listing.contains("C0201") && listing.contains("N0200"), "{listing}");
}

/// Codes that agents learned keep their numbers.
#[test]
fn old_codes_keep_their_numbers() {
    for c in ["E0101", "E0206", "E0514", "E0515", "E0520", "W0513", "W0520", "W0530", "W0549"] {
        assert!(codes::meaning(c).is_some(), "{c}");
    }
}

/// Every result of a real design is a finding with a registered code, and every note and check
/// in the examples has a code of its own (none falls through to the catch-all).
#[test]
fn examples_report_every_result_as_a_coded_finding() {
    for f in ["examples/pcb_enclosure.weave", "examples/sensor_box.weave", "examples/pegboard_hook.weave", "examples/wall_shelf.weave", "examples/dice_tower.weave", "examples/rib_bracket.weave"] {
        let path = root().join(f);
        let src = std::fs::read_to_string(&path).unwrap();
        let m = evaluate_in(&src, path.parent());
        let fs = findings(&m, &src, "x.weave");
        assert_eq!(fs.len(), m.diags.len() + m.checks.len() + m.notes.len(), "{f}");
        for x in &fs {
            assert!(codes::meaning(x.code).is_some(), "{f}: {} has no meaning", x.code);
            assert!(!x.code.ends_with("999"), "{f}: uncoded result: {}", x.message);
        }
        // A note is about the first part it names, and only a part (`reference` is not one).
        for x in fs.iter().filter(|x| x.level == Level::Note) {
            if let Some(p) = &x.at.part {
                assert!(m.parts.iter().any(|q| &q.name == p), "{f}: {p}");
            }
            if x.code == "N0100" {
                assert_eq!(x.at.part, None, "{f}");
            }
        }
        if f.contains("pcb_enclosure") {
            assert!(fs.iter().any(|x| x.code == "N0200" && x.at.part.as_deref() == Some("pcb")), "{f}");
        }
        // The digest shows each note and check with its code.
        let d = shown(&m, &src);
        for n in &m.notes {
            assert!(d.contains(&format!("note[{}] {n}", n.code)), "{f}: {n}");
        }
        for c in &m.checks {
            assert!(d.contains(&format!("[{}]", ploceus_eval::finding::check_code(&c.text))), "{f}");
        }
    }
}

/// A refusal keeps everything as a finding: code, part and feature, file, line and column,
/// message and fix; a warning that names a point gives it as coordinates.
#[test]
fn a_refusal_is_located_in_the_finding() {
    let src = "part box material PLA {\n  body = box(40, 30, 10)\n  peg = add cylinder(d: 4, h: 5) on body.sid\n}\n";
    let m = evaluate(src);
    let fs = findings(&m, src, "t.weave");
    let e = fs.iter().find(|f| f.level == Level::Error).expect("an error");
    assert_eq!(e.code, "E0514");
    assert_eq!(e.at.part.as_deref(), Some("box"));
    assert_eq!(e.at.feature.as_deref(), Some("peg"));
    assert_eq!((e.at.file.as_deref(), e.at.line, e.at.col), (Some("t.weave"), Some(3), Some(37)));
    assert!(e.fix.as_deref().is_some_and(|f| f.contains("side")), "{e:?}");
    assert!(e.head().starts_with("error[E0514] box.peg: "), "{}", e.head());
    let j = json_with(&m, src, "t.weave");
    assert!(j.contains("\"findings\":[{\"code\":\"E0514\",\"level\":\"error\",\"part\":\"box\",\"feature\":\"peg\""), "{j}");
    assert!(j.contains("\"line\":3,\"col\":37"), "{j}");
    // Points in messages become coordinates.
    assert_eq!(ploceus_eval::finding::point_in("thin near (32.1, -35.5, 30.2) here"), Some([32.1, -35.5, 30.2]));
}

/// A failed check is a FAIL finding with the check's code and the part it names.
#[test]
fn checks_are_findings_with_codes() {
    let src = "part box material PLA {\n  body = box(40, 30, 10)\n}\ncheck height(box) <= 5\ncheck single_solid(box)\ncheck 1 > 2\n";
    let m = evaluate(src);
    let fs = findings(&m, src, "t.weave");
    let codes: Vec<(&str, Level)> = fs.iter().filter(|f| f.level != Level::Note).map(|f| (f.code, f.level)).collect();
    assert_eq!(codes, vec![("C0206", Level::Fail), ("C0101", Level::Pass), ("C0001", Level::Fail)]);
    assert_eq!(fs[0].at.part.as_deref(), Some("box"));
    let d = shown(&m, src);
    assert!(d.contains("  FAIL  height(box) <= 5  (height(box) is 10 mm)  [C0206]"), "{d}");
}

// ---------------------------------------------------------------- 9.2: the digest's budget

#[test]
fn a_digest_within_budget_only_shortens_its_notes() {
    let path = root().join("examples/sensor_box.weave");
    let src = std::fs::read_to_string(&path).unwrap();
    let m = evaluate_in(&src, path.parent());
    let full = digest(&m, &src, "s.weave");
    let short = digest_with(&m, &src, "s.weave", &DigestOpts::default());
    let rest = |d: &str| d.lines().filter(|l| !l.starts_with("note[") && !l.starts_with("  pass")).map(String::from).collect::<Vec<_>>();
    assert_eq!(rest(&short), rest(&full));
    assert!(short.len() <= full.len());
    assert_eq!(digest_with(&m, &src, "s.weave", &DigestOpts { budget: 0, detail: vec![] }), full);
}

#[test]
fn a_long_digest_is_summarised_and_detail_brings_parts_back() {
    let path = root().join("examples/pcb_enclosure.weave");
    let src = std::fs::read_to_string(&path).unwrap();
    let m = evaluate_in(&src, path.parent());
    let full = digest(&m, &src, "p.weave");
    let budget = 4500;
    let short = digest_with(&m, &src, "p.weave", &DigestOpts { budget, detail: vec![] });
    assert!(short.chars().count() <= budget + 300, "{} chars:\n{short}", short.chars().count());
    // Never shortened: the first lines, each part's size line, the checks, the problems' heads.
    for l in full.lines() {
        let keep = l.starts_with("built in") || l.starts_with("part ") || l.starts_with("  pass") || l.starts_with("  FAIL") || l.starts_with("warning[") || l.starts_with("error[");
        if keep {
            assert!(short.contains(l), "lost {l:?}\n{short}");
        }
    }
    assert!(short.contains("summarised: the full digest is") && short.contains("--detail"), "{short}");
    assert!(short.contains("--detail box lists them") || short.contains("--detail lid lists them"), "{short}");
    // Asking for a part gives its whole feature table back; asking for all gives the digest.
    let detail = digest_with(&m, &src, "p.weave", &DigestOpts { budget, detail: vec!["box.vents".into()] });
    let table: Vec<&str> = full.lines().skip_while(|l| !l.starts_with("part box")).take_while(|l| !l.is_empty()).collect();
    assert!(table.len() > 5);
    for l in &table {
        assert!(detail.contains(l), "{l}\n{detail}");
    }
    assert_eq!(digest_with(&m, &src, "p.weave", &DigestOpts { budget, detail: vec!["all".into()] }), full);
    // A note shortened says how to ask for it by its code, and that brings it back whole.
    let cut = short.lines().find(|l| l.starts_with("note[") && l.contains("[more: --detail ")).expect("a shortened note");
    let code = cut.split("[more: --detail ").nth(1).unwrap().trim_end_matches(']');
    let back = digest_with(&m, &src, "p.weave", &DigestOpts { budget, detail: vec![code.to_string()] });
    let whole = full.lines().find(|l| l.starts_with(&cut[..cut.find(" … [more").unwrap()])).unwrap();
    assert!(back.contains(whole), "{code}\n{back}");
}

/// What is wrong is never summarised away: a part with a failed feature keeps that line, and
/// the error keeps its source line and fix, however small the budget.
#[test]
fn problems_survive_any_budget() {
    let mut src = String::new();
    for i in 0..12 {
        src += &format!("part p{i} material PLA {{\n  body = box(20, 20, 5)\n  a = cut hole(d: 3) on body.top through\n  b = cut hole(d: 2) on body.top at {{x: 5}} through\n  c = cut hole(d: 2) on body.top at {{x: -5}} through\n}}\n");
    }
    src += "part bad material PLA {\n  body = box(20, 20, 5)\n  peg = add cylinder(d: 4, h: 5) on body.sid\n  more = cut hole(d: 1) on peg.top through\n}\n";
    let m = evaluate(&src);
    let short = digest_with(&m, &src, "t.weave", &DigestOpts { budget: 600, detail: vec![] });
    assert!(short.contains("error[E0514] bad.peg"), "{short}");
    assert!(short.contains("   = idea:"), "{short}");
    assert!(short.contains("peg = add cylinder(d: 4, h: 5) on body.sid"), "{short}");
    assert!(short.lines().any(|l| l.contains("more") && l.contains("skipped")), "{short}");
}

// ---------------------------------------------------------------- 5.1: stable face names

const SPLIT: &str = "part plate material PLA {\n  body = box(60, 30, 8)\n  slot = cut box(10, 40, 4) on body.top\n  boss = add cylinder(d: 6, h: 5) on body.top\n}\n";

/// A face split in two by a later cut: used alone (no `at`), the name would put the feature in
/// the gap, so the build refuses with the pieces' names and extents.
#[test]
fn a_split_face_used_alone_names_its_pieces() {
    let m = evaluate(SPLIT);
    let d = shown(&m, SPLIT);
    let e = m.diags.iter().find(|d| d.code == "E0545").unwrap_or_else(|| panic!("{d}"));
    assert!(e.message.contains("`body.top` was split by `slot` into 2 pieces"), "{d}");
    assert!(e.message.contains("`body.top.piece(-x)` (x -30..-5") && e.message.contains("`body.top.piece(+x)` (x 5..30"), "{d}");
    assert_eq!(*status(&m, "plate", "boss"), Status::Failed);
    // The finding names the face.
    let fs = findings(&m, SPLIT, "t.weave");
    assert_eq!(fs[0].at.face.as_deref(), Some("body.top"));
}

/// The fix line builds, and each piece is where it should be: a feature on a piece stands in
/// the middle of that piece (x 5..30 → 17.5; x -30..-5 → -17.5).
#[test]
fn picking_a_piece_builds_where_it_says() {
    let m = evaluate(SPLIT);
    let fix = m.diags[0].fix.clone().unwrap();
    let written = fix.split('`').nth(1).unwrap().to_string();
    assert_eq!(written, "on body.top.piece(-x)");
    for (pick, cx) in [("piece(-x)", -17.5), ("piece(+x)", 17.5), ("piece(1)", -17.5), ("piece(2)", 17.5)] {
        let src = SPLIT.replace("boss = add cylinder(d: 6, h: 5) on body.top", &format!("boss = add cylinder(d: 6, h: 5) on body.top.{pick}"));
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{pick}: {}", shown(&m, &src));
        let (lo, hi) = extent(&m, "plate", "boss");
        assert!(((lo.x + hi.x) / 2.0 - cx).abs() < 1e-6, "{pick}: {lo:?} {hi:?}");
        assert!((lo.z - 8.0).abs() < 1e-6 && (hi.z - 13.0).abs() < 1e-6);
    }
    let bad = SPLIT.replace("on body.top\n}", "on body.top.piece(5)\n}");
    let m = evaluate(&bad);
    let e = m.diags.iter().find(|d| d.code == "E0545").expect("no such piece");
    assert!(e.message.contains("has 2 pieces, and none is `5`"), "{}", e.message);
    assert!(e.fix.as_deref().unwrap().contains("`body.top.piece(-x)`, `body.top.piece(+x)`"), "{:?}", e.fix);
}

/// The name keeps working wherever a point says which piece is meant, and when the middle of
/// the face is still on material.
#[test]
fn a_split_face_with_a_point_keeps_its_name() {
    let src = SPLIT.replace("on body.top\n}", "on body.top at {x: 20}\n}");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, &src));
    let (lo, hi) = extent(&m, "plate", "boss");
    assert!(((lo.x + hi.x) / 2.0 - 20.0).abs() < 1e-6);
    // An off-centre slot leaves the middle on the bigger piece: no refusal.
    let src = SPLIT.replace("slot = cut box(10, 40, 4) on body.top", "slot = cut box(6, 40, 4) on body.top at {x: 15}");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, &src));
}

/// Merged faces keep both names: a block added flush beside another makes one top face, and
/// features still go on either name.
#[test]
fn a_merged_face_keeps_both_names() {
    let src = "part p material PLA {\n  body = box(20, 20, 10)\n  wing = add box(20, 10, 20) on body.side(+x)\n  a = cut hole(d: 3) on body.top through\n  b = cut hole(d: 3) on wing.side(+z) through\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    // One face on top, answering to both names; each hole went through its own half.
    let b = m.parts[0].body.as_ref().unwrap();
    let tops: Vec<usize> = (0..b.faces.len())
        .filter(|&i| ploceus_kernel::face_place(b, ploceus_kernel::FaceId(i as u32)).is_some_and(|fp| fp.frame.z.z > 0.999 && (fp.frame.origin.z - 10.0).abs() < 1e-9))
        .collect();
    assert_eq!(tops.len(), 1, "the two tops merged");
    let f = &b.faces[tops[0]];
    let names: Vec<String> = std::iter::once(&f.tag).chain(&f.merged).map(|t| format!("{}.{}", t.feature, t.role)).collect();
    assert!(names.contains(&"body.top".to_string()) && names.contains(&"wing.side(+z)".to_string()), "{names:?}");
    let (a, w) = (extent(&m, "p", "a"), extent(&m, "p", "b"));
    assert!(((a.0.x + a.1.x) / 2.0).abs() < 1e-6 && ((w.0.x + w.1.x) / 2.0 - 20.0).abs() < 1e-6, "{a:?} {w:?}");
}

/// A face covered by a later feature is gone: the refusal names the face now over its middle,
/// and that fix builds.
#[test]
fn a_covered_face_points_to_what_covers_it() {
    let src = "part stand material PLA {\n  body = box(40, 30, 8)\n  riser = add box(40, 30, 6) on body.top\n  peg = add cylinder(d: 6, h: 5) on body.top\n}\n";
    let m = evaluate(src);
    let e = m.diags.iter().find(|d| d.code == "E0515").expect("gone");
    let fix = e.fix.clone().unwrap();
    assert!(fix.contains("`riser.top` (6 mm further out): write `on riser.top`"), "{fix}");
    let fixed = src.replace("h: 5) on body.top", "h: 5) on riser.top");
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", shown(&m, &fixed));
}

// ---------------------------------------------------------------- 5.3: recovery

/// A failure reports what it took with it, in one line under the error, and everything not
/// downstream is built.
#[test]
fn an_error_reports_its_downstream_chain() {
    let src = "part box material PLA {\n  body = box(40, 30, 10)\n  nuts = cut box(4, 4, 3) on body.side(+q)\n  more = cut hole(d: 2) on nuts.floor through\n  deeper = cut hole(d: 1) on more.floor\n  post = add cylinder(d: 6, h: 5) on body.top\n}\npart lid material PLA {\n  plate = plate(40, 30, t: 2) on box.nuts.floor\n}\ncheck gap(lid, box) >= 1\n";
    let m = evaluate(src);
    let d = shown(&m, src);
    assert_eq!(*status(&m, "box", "post"), Status::Ok);
    assert!(matches!(status(&m, "box", "deeper"), Status::Skipped(_)));
    let ch = ploceus_eval::chains(&m);
    let c = ch.iter().find(|c| c.failed == "box.nuts").expect("chain");
    let names: Vec<&str> = c.skipped.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(names, vec!["box.more", "box.deeper", "lid.plate"], "{d}");
    assert!(d.contains("   = downstream: skipped `box.more`, `box.deeper` (uses `box.more`), `lid.plate`; 1 check not run (`gap(lid, box) >= 1`)"), "{d}");
}

/// When a part's first feature fails, what cuts or rounds it is skipped (downstream), not
/// reported as a second, misleading error.
#[test]
fn a_failed_body_skips_what_works_on_it() {
    let src = "part box material PLA {\n  body = box(40, 30, sz: 10)\n  soft = fillet outside 1\n  rim = chamfer body.top.edges 0.5\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 1, "{}", shown(&m, src));
    assert!(matches!(status(&m, "box", "soft"), Status::Skipped(d) if d == "body"));
    assert!(!m.diags.iter().any(|d| d.code == "E0531"));
}

const GOOD: &str = "param w = 40\nparam r = 3\npart box material PLA {\n  body = box(w, 30, 10)\n  soft = fillet body.top.edges r\n  hole = cut hole(d: 4) on body.top through\n}\n";

/// A number that broke the build: the smallest change back is the value nearest the new one
/// that builds (to 0.1), found by building; one step further fails.
#[test]
fn recovery_finds_the_nearest_number_that_builds() {
    assert_eq!(evaluate(GOOD).errors(), 0);
    let bad = GOOD.replace("param r = 3", "param r = 12");
    let m = evaluate(&bad);
    assert!(m.errors() > 0);
    let note = ploceus_eval::recover(&m, &bad, None, GOOD, Duration::from_secs(20)).expect("a recovery");
    assert!(note.starts_with("recovery: `box.soft` broke when `r` went from 3 to 12; r = "), "{note}");
    let v: f64 = note.split("r = ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(v > 3.0 && v < 12.0, "{note}");
    assert_eq!(evaluate(&GOOD.replace("param r = 3", &format!("param r = {v}"))).errors(), 0, "{v} should build");
    let past = ((v + 0.1) * 10.0).round() / 10.0;
    assert!(evaluate(&GOOD.replace("param r = 3", &format!("param r = {past}"))).errors() > 0, "{past} should not build");
    assert_eq!(ploceus_finding_code(&note), "N0501");
}

fn ploceus_finding_code(note: &ploceus_eval::Note) -> &'static str {
    note.code
}

/// An edited line that broke a later feature: the recovery names the edit, its old and new
/// text, and the feature it broke.
#[test]
fn recovery_names_the_edit_that_broke_a_later_feature() {
    let good = "part box material PLA {\n  body = box(40, 30, 10)\n  cavity = cut pocket(inset: 2, depth: 6) on body.top\n  post = add cylinder(d: 5, h: 3) on cavity.floor\n}\n";
    assert_eq!(evaluate(good).errors(), 0, "{}", shown(&evaluate(good), good));
    let bad = good.replace("depth: 6) on body.top", "depth: 6) on body.top through");
    let m = evaluate(&bad);
    assert!(m.errors() > 0, "{}", shown(&m, &bad));
    let note = ploceus_eval::recover(&m, &bad, None, good, Duration::from_secs(20)).expect("a recovery");
    assert!(note.starts_with("recovery: `box.post` broke with your edit to `box.cavity` (line 3)"), "{note}");
    assert!(note.contains("To keep the edit, keep it and change `box.post` to suit it"), "{note}");
    assert!(note.contains("it built as `cavity = cut pocket(inset: 2, depth: 6) on body.top`"), "{note}");
    // Nothing changed, or it builds: nothing to say.
    assert!(ploceus_eval::recover(&evaluate(good), good, None, good, Duration::from_secs(1)).is_none());
}

/// Never wrong: across slots of many widths and places, a feature placed on the split top
/// either stands on material, or the build refuses and its fix builds with the feature on
/// material.
#[test]
fn split_faces_sweep_never_lands_in_the_gap() {
    for w in [2.0, 6.0, 10.0, 20.0] {
        for off in [-20.0, -10.0, -3.0, 0.0, 3.0, 10.0, 20.0] {
            let src = format!("part plate material PLA {{\n  body = box(60, 30, 8)\n  slot = cut box({w}, 40, 4) on body.top at {{x: {off}}}\n  boss = add cylinder(d: 2, h: 5) on body.top\n}}\n");
            let m = evaluate(&src);
            let (src, m) = match m.diags.iter().find(|d| d.code == "E0545") {
                Some(d) => {
                    let fix = d.fix.as_deref().unwrap().split('`').nth(1).unwrap().to_string();
                    let fixed = src.replace("h: 5) on body.top", &format!("h: 5) {fix}"));
                    let m = evaluate(&fixed);
                    (fixed, m)
                }
                None => (src.clone(), m),
            };
            assert_eq!(m.errors(), 0, "w {w} off {off}: {}", shown(&m, &src));
            let (lo, hi) = extent(&m, "plate", "boss");
            let cx = (lo.x + hi.x) / 2.0;
            assert!((cx - off).abs() >= w / 2.0 - 1e-9, "w {w} off {off}: the boss at x {cx} stands in the slot");
            assert!((lo.z - 8.0).abs() < 1e-9, "w {w} off {off}: on the top");
        }
    }
}

/// A round face split by a groove: used alone, the middle of the side is in the groove, so the
/// build refuses and names the pieces; a spot on a piece builds there.
#[test]
fn a_split_round_face_is_refused_and_a_spot_picks_a_piece() {
    let src = "part shaft material PLA {\n  body = cylinder(d: 20, h: 30)\n  groove = cut tube(od: 30, id: 16, h: 4) at {x: 0, y: 0, z: 13}\n  pin = cut hole(d: 3, depth: 4) on body.side\n}\n";
    let m = evaluate(src);
    let e = m.diags.iter().find(|d| d.code == "E0545").unwrap_or_else(|| panic!("{}", shown(&m, src)));
    assert!(e.message.contains("`body.side` was split into 2 pieces, [x -10..10, y -10..10, z 0..13] and [x -10..10, y -10..10, z 17..30]"), "{}", e.message);
    let fixed = src.replace("on body.side\n", "on body.side at {angle: 90, z: 5}\n");
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", shown(&m, &fixed));
    let (lo, hi) = extent(&m, "shaft", "pin");
    assert!(((lo.z + hi.z) / 2.0 - 5.0).abs() < 1e-6 && hi.y > 9.9, "{lo:?} {hi:?}");
}

// ---------------------------------------------------------------- verifier's unseen cases

/// A number whose sign changed: undoing it puts the whole old value back (`-3` → `3`, not
/// `-3` again), so the recovery finds the value and does not wrongly say nothing undoes it.
#[test]
fn recovery_undoes_a_negative_number_whole() {
    let good = "param r = 3\npart box material PLA {\n  body = box(40, 30, 10)\n  soft = fillet body.top.edges r\n}\n";
    let bad = good.replace("r = 3", "r = -3");
    let m = evaluate(&bad);
    assert!(m.errors() > 0);
    let note = ploceus_eval::recover(&m, &bad, None, good, Duration::from_secs(20)).expect("a recovery");
    assert!(note.contains("broke when `r` went from 3 to -3"), "{note}");
    // And the other way: a negative value that built, made positive.
    let good = "param dx = -10\npart p material PLA {\n  body = box(40, 30, 10)\n  peg = add cylinder(d: 4, h: 5) on body.top at {x: dx}\n  soft = fillet peg.top.edges 1\n}\n";
    assert_eq!(evaluate(good).errors(), 0, "{}", shown(&evaluate(good), good));
    let bad = good.replace("dx = -10", "dx = 10");
    let m = evaluate(&bad);
    if m.errors() > 0 {
        let note = ploceus_eval::recover(&m, &bad, None, good, Duration::from_secs(20)).unwrap();
        assert!(!note.contains("undoing any one alone"), "{note}");
    }
}

/// A param pushed outside its declared range: the nearest value that builds is the end of the
/// range, said at once, and it builds. No claim is made about values never built.
#[test]
fn recovery_stays_inside_a_params_range() {
    let good = "param r = 2 in 1..4\npart box material PLA {\n  body = box(40, 30, 10)\n  soft = fillet body.top.edges r\n}\n";
    let bad = good.replace("r = 2 in", "r = 9 in");
    let m = evaluate(&bad);
    assert!(m.errors() > 0);
    let note = ploceus_eval::recover(&m, &bad, None, good, Duration::from_secs(20)).expect("a recovery");
    assert!(note.contains("went from 2 to 9, outside its range 1..4; r = 4 builds (the nearest to 9 that does; it was 2)"), "{note}");
    assert_eq!(evaluate(&good.replace("r = 2 in", "r = 4 in")).errors(), 0);
    let bad = good.replace("param r = 2 in 1..4", "param r = 30");
    let note = ploceus_eval::recover(&evaluate(&bad), &bad, None, &good.replace(" in 1..4", ""), Duration::from_secs(20)).unwrap();
    assert!(!note.contains("or less") && note.contains(" builds (the nearest to 30 that does, to 0.1)"), "{note}");
}

/// A direction that does not single out one piece (`+y` on pieces side by side along x) is
/// refused with the pieces' names, not answered with an arbitrary piece; a three-way split
/// names the middle piece by number, and each name lands on its piece.
#[test]
fn a_piece_direction_must_pick_one_piece() {
    let src = "part plate material PLA {\n  body = box(60, 30, 8)\n  s1 = cut box(6, 40, 4) on body.top at {x: -12}\n  s2 = cut box(6, 40, 4) on body.top at {x: 2}\n  boss = add cylinder(d: 2, h: 5) on body.top\n}\n";
    let m = evaluate(src);
    let e = m.diags.iter().find(|d| d.code == "E0545").unwrap_or_else(|| panic!("{}", shown(&m, src)));
    assert!(e.message.contains("into 3 pieces") && e.message.contains("`body.top.piece(2)` (x -9..-1"), "{}", e.message);
    for (pick, cx) in [("+x", 17.5), ("-x", -22.5), ("2", -5.0), ("1", -22.5), ("3", 17.5)] {
        let s = src.replace("h: 5) on body.top", &format!("h: 5) on body.top.piece({pick})"));
        let m = evaluate(&s);
        assert_eq!(m.errors(), 0, "{pick}: {}", shown(&m, &s));
        let (lo, hi) = extent(&m, "plate", "boss");
        assert!(((lo.x + hi.x) / 2.0 - cx).abs() < 1e-6, "{pick}: {lo:?} {hi:?}");
    }
    for pick in ["+y", "-y", "+z"] {
        let s = src.replace("h: 5) on body.top", &format!("h: 5) on body.top.piece({pick})"));
        let m = evaluate(&s);
        let e = m.diags.iter().find(|d| d.code == "E0545").unwrap_or_else(|| panic!("{pick}: {}", shown(&m, &s)));
        assert!(e.message.contains(&format!("as far toward {pick}")), "{}", e.message);
        assert!(e.fix.as_deref().unwrap().contains("`body.top.piece(2)`"), "{:?}", e.fix);
    }
}

/// Edges of a piece are refused in words the agent can read, and the fix builds.
#[test]
fn edges_of_a_piece_are_refused_with_a_fix_that_builds() {
    let src = "part plate material PLA {\n  body = box(60, 30, 8)\n  slot = cut box(10, 40, 4) on body.top\n  r = fillet body.top.piece(+x).edges 1\n}\n";
    let m = evaluate(src);
    let e = m.diags.iter().find(|d| d.code == "E0545").unwrap_or_else(|| panic!("{}", shown(&m, src)));
    assert!(e.message.starts_with("`body.top.piece(…)` picks where a feature stands"), "{}", e.message);
    let fix = e.fix.as_deref().unwrap().split('`').nth(1).unwrap().to_string();
    let fixed = src.replace("body.top.piece(+x).edges", &fix);
    assert_eq!(evaluate(&fixed).errors(), 0, "{}", shown(&evaluate(&fixed), &fixed));
}
