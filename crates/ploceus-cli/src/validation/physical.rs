//! Physical test coupons: designs under `corpus/physical/` that are printed and tested by
//! hand (fits at several clearances and nozzles, snaps, living hinges, hooks under load,
//! overhangs and bridges), the digest's predictions for each recorded in
//! `corpus/physical/predictions.tsv`, and a comparison of logged results against them.
//!
//!     ploceus physical predict [--root dir] [--write]   build the coupons, list (and save) predictions
//!     ploceus physical check [--root dir]               the saved predictions still match the build
//!     ploceus physical compare <results.tsv> [--root dir] [--tol 0.3] [--strict]
//!
//! A prediction is one of:
//! - `check …`: a `check` line's measured value and pass or fail (the number after " is ").
//! - `fit part.feature`: a hole cut with `fit: press|snug|slide|loose`: the class is the
//!   outcome (does the peg press in, slide, rattle) and the cut size the value.
//! - `print part`: whether the part needs support lying as it prints (`support` / `no support`).
//! - `W07xx part`: a printing warning on the part (an overhang, bridge, island): `warned`.
//! - `fact CODE part`: a snap, hinge or structural note, recorded as text, not compared.
//!
//! A `// test: …` comment on the line above a check or feature says how to test it; it is
//! copied into the predictions file. See corpus/physical/README.md for the procedure.

use ploceus_geom::math::Math;
use super::flag;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub const DIR: &str = "corpus/physical";
pub const PREDICTIONS: &str = "corpus/physical/predictions.tsv";

#[derive(Clone, Debug, PartialEq)]
pub struct Prediction {
    pub coupon: String,
    pub id: String,
    /// The number predicted, with its unit (`5.33 mm`), or empty.
    pub value: String,
    /// The outcome word: pass, fail, slide, support, no support, warned; `-` for facts.
    pub outcome: String,
    /// How to test it (from the coupon's `// test:` comment), or empty.
    pub test: String,
    /// What the digest said, on one line.
    pub said: String,
}

fn clean(s: &str) -> String {
    super::outcome::one_line(s)
}

/// The number and unit after " is " in a check's detail: `5.33 mm`.
pub fn measured(detail: &str) -> Option<(f64, String)> {
    let after = detail.split(" is ").nth(1)?;
    lead_number(after)
}

/// A number at the start of `s` and the unit word after it (`0.8 mm`, `12 N`, `0.013`).
pub fn lead_number(s: &str) -> Option<(f64, String)> {
    let s = s.trim_start();
    let num: String = s.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | ',')).collect();
    let v: f64 = num.replace(',', "").trim_end_matches(['e', '.']).parse().ok()?;
    let rest = s[num.len()..].trim_start();
    let unit: String = rest.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '%' | '²' | '³' | '*' | '/' | '°')).collect();
    let unit = if unit.chars().next().is_some_and(|c| c.is_alphabetic() || c == '%' || c == '°') && unit.len() <= 6 { unit } else { String::new() };
    Some((v, unit))
}

/// The `// test: …` comment directly above the first line `hit` accepts.
fn test_above(src: &str, hit: impl Fn(&str) -> bool) -> String {
    let lines: Vec<&str> = src.lines().collect();
    let Some(i) = lines.iter().position(|l| hit(l)) else { return String::new() };
    // The comment block right above, from its `// test:` line down.
    let mut k = i;
    while k > 0 && lines[k - 1].trim().starts_with("//") {
        k -= 1;
    }
    let block = &lines[k..i];
    let Some(start) = block.iter().rposition(|l| l.trim().starts_with("// test:")) else { return String::new() };
    block[start..].iter().map(|l| l.trim().trim_start_matches("// test:").trim_start_matches('/').trim()).collect::<Vec<_>>().join(" ")
}

const FIT_CLASSES: [&str; 4] = ["press", "snug", "slide", "loose"];

/// The predictions of one coupon (its file text and its build).
pub fn predict_one(coupon: &str, src: &str, m: &ploceus_eval::Model) -> Vec<Prediction> {
    let mut out = Vec::new();
    for c in m.checks.iter().filter(|c| c.look.is_none()) {
        let value = measured(&c.detail).map(|(v, u)| if u.is_empty() { format!("{}", sig(v)) } else { format!("{} {u}", sig(v)) }).unwrap_or_default();
        let outcome = match c.pass {
            Some(true) => "pass",
            Some(false) => "fail",
            None => "-",
        };
        let text = c.text.clone();
        out.push(Prediction { coupon: coupon.into(), id: format!("check {text}"), value, outcome: outcome.into(), test: test_above(src, |l| l.trim_start().starts_with("check ") && l.contains(text.as_str())), said: clean(&c.detail) });
    }
    for p in &m.parts {
        for f in &p.features {
            let Some(class) = FIT_CLASSES.iter().find(|k| f.summary.contains(&format!("fit {k}")) || f.summary.contains(&format!("fit: {k}"))) else { continue };
            // The size the hole is cut at, when the line says it ("cut at d8.36").
            let value = f.summary.split(" cut ").nth(1).and_then(|s| s.split('d').nth(1)).and_then(lead_number).map(|(v, _)| format!("{} mm", sig(v))).unwrap_or_default();
            let name = f.name.clone();
            out.push(Prediction {
                coupon: coupon.into(),
                id: format!("fit {}.{}", p.name, f.name),
                value,
                outcome: class.to_string(),
                test: test_above(src, |l| l.trim_start().starts_with(&format!("{name} ")) || l.trim_start().starts_with(&format!("{name}="))),
                said: clean(&f.summary),
            });
        }
    }
    for f in ploceus_eval::finding::findings(m, src, coupon) {
        let part = f.at.part.clone().unwrap_or_default();
        match f.code {
            "N0604" if !part.is_empty() => {
                let outcome = if f.message.contains("needs no support") { "no support" } else { "support" };
                out.push(Prediction { coupon: coupon.into(), id: format!("print {part}"), value: String::new(), outcome: outcome.into(), test: test_above(src, |l| l.trim_start().starts_with(&format!("part {part} ")) || l.trim_start().starts_with(&format!("part {part}{{"))), said: clean(&f.message) });
            }
            c if c.starts_with("W075") => {
                let id = format!("{c} {}", f.at.path());
                if !out.iter().any(|p: &Prediction| p.id == id) {
                    out.push(Prediction { coupon: coupon.into(), id, value: String::new(), outcome: "warned".into(), test: String::new(), said: clean(&f.message) });
                }
            }
            "N0307" | "N0652" | "N0653" | "N0600" => {
                let id = format!("fact {} {}", f.code, if part.is_empty() { f.at.path() } else { part });
                if !out.iter().any(|p: &Prediction| p.id == id) {
                    out.push(Prediction { coupon: coupon.into(), id, value: String::new(), outcome: "-".into(), test: String::new(), said: clean(&f.message) });
                }
            }
            _ => {}
        }
    }
    out
}

/// Three significant figures.
fn sig(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let p = 10f64.powi(2 - v.abs().dlog10().floor() as i32);
    (v * p).round() / p
}

pub fn coupons(root: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root.join(DIR)).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "weave")).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Build every coupon and list its predictions; `Err` names a coupon that does not build.
pub fn predict_all(root: &Path) -> Result<Vec<Prediction>, String> {
    let mut all = Vec::new();
    for path in coupons(root) {
        let src = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let m = ploceus_eval::evaluate_in(&src, path.parent());
        if m.errors() > 0 {
            let file = format!("{name}.weave");
            let first = m.diags.iter().find(|d| d.severity == ploceus_lang::Severity::Error).map(|d| m.render(d, &src, &file)).unwrap_or_default();
            return Err(format!("coupon {name} does not build:\n{first}"));
        }
        all.extend(predict_one(&name, &src, &m));
    }
    Ok(all)
}

pub fn format(ps: &[Prediction]) -> String {
    let mut s = String::from(
        "# What the digest predicts for each physical test coupon (`ploceus physical predict --write`).\n\
         # Print the coupons, test each line as its `test` column says, log what you saw in a results\n\
         # file (see corpus/physical/README.md) and run `ploceus physical compare <results.tsv>`.\n\
         # coupon\tid\tvalue\toutcome\ttest\tdigest said\n",
    );
    for p in ps {
        let _ = writeln!(s, "{}\t{}\t{}\t{}\t{}\t{}", p.coupon, p.id, p.value, p.outcome, p.test, p.said);
    }
    s
}

pub fn parse(text: &str) -> Vec<Prediction> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 4).then(|| Prediction {
                coupon: f[0].into(),
                id: f[1].into(),
                value: f[2].into(),
                outcome: f[3].into(),
                test: f.get(4).copied().unwrap_or("").into(),
                said: f.get(5).copied().unwrap_or("").into(),
            })
        })
        .collect()
}

/// One logged physical result.
#[derive(Clone, Debug, PartialEq)]
pub struct Logged {
    pub date: String,
    pub coupon: String,
    pub id: String,
    pub observed: String,
    pub note: String,
}

/// `date  coupon  id  observed  note` (tab separated, `#` comments).
pub fn parse_results(text: &str) -> Vec<Logged> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').map(str::trim).collect();
            (f.len() >= 4).then(|| Logged { date: f[0].into(), coupon: f[1].into(), id: f[2].into(), observed: f[3].into(), note: f.get(4).copied().unwrap_or("").into() })
        })
        .collect()
}

/// `v` (in `from`) in the unit `to`, for the units predictions use; an empty `from` is taken
/// as already in `to`. `None` when the two cannot be converted.
pub fn in_unit(v: f64, from: &str, to: &str) -> Option<f64> {
    if from.is_empty() || from == to {
        return Some(v);
    }
    // (dimension, factor to the dimension's base unit).
    let of = |u: &str| -> Option<(&'static str, f64)> {
        Some(match u {
            "mm" => ("length", 1.0),
            "cm" => ("length", 10.0),
            "m" => ("length", 1000.0),
            "um" | "µm" => ("length", 1e-3),
            "in" | "inch" | "inches" => ("length", 25.4),
            "N" => ("force", 1.0),
            "kN" => ("force", 1000.0),
            "kgf" => ("force", 9.806_65),
            "MPa" => ("stress", 1.0),
            "kPa" => ("stress", 1e-3),
            "Pa" => ("stress", 1e-6),
            "deg" | "°" => ("angle", 1.0),
            "%" => ("ratio", 0.01),
            "" => ("ratio", 1.0),
            "g" => ("mass", 1.0),
            "kg" => ("mass", 1000.0),
            _ => return None,
        })
    };
    let ((da, fa), (db, fb)) = (of(from)?, of(to)?);
    (da == db).then(|| v * fa / fb)
}

/// Lines of a results log that are not results (fewer than four tab-separated fields), by
/// line number: reported, never silently dropped.
pub fn malformed_results(text: &str) -> Vec<usize> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#') && l.split('\t').count() < 4)
        .map(|(i, _)| i + 1)
        .collect()
}

/// An observed word in the words predictions use.
fn word(s: &str) -> String {
    let w = s.trim().to_lowercase();
    match w.as_str() {
        "pass" | "passed" | "held" | "ok" | "yes" | "survived" | "worked" => "pass".into(),
        "fail" | "failed" | "broke" | "cracked" | "snapped" | "bent" | "no" => "fail".into(),
        "clean" | "none" | "no support" | "printed clean" => "no support".into(),
        "sagged" | "drooped" | "needed support" | "support" | "spaghetti" => "support".into(),
        "warned" | "poor" | "rough" => "warned".into(),
        "tight" | "pressed" => "press".into(),
        "rattles" | "rattle" | "sloppy" => "loose".into(),
        _ => w,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Agreement {
    Agree(String),
    Disagree(String),
    /// No prediction with that coupon and id, or nothing to compare it with.
    Unknown(String),
}

/// A logged result against its prediction. Numbers agree within `tol` (relative); words
/// agree when they mean the same outcome.
pub fn compare_one(p: Option<&Prediction>, l: &Logged, tol: f64) -> Agreement {
    let Some(p) = p else { return Agreement::Unknown(format!("no prediction `{}` for coupon {}", l.id, l.coupon)) };
    if let (Some((obs, obs_unit)), Some((pred, unit))) = (lead_number(&l.observed), lead_number(&p.value)) {
        // The observed number in the prediction's unit (`0.61 cm` against `5.3 mm`); a unit
        // that cannot be turned into it is not compared rather than compared wrongly.
        let Some(obs) = in_unit(obs, &obs_unit, &unit) else {
            return Agreement::Unknown(format!("observed `{}` is not in a unit comparable with the prediction's `{}`: log it in {}", l.observed, p.value, if unit.is_empty() { "no unit (a plain number)".to_string() } else { unit.clone() }));
        };
        let err = (obs - pred).abs() / pred.abs().max(1e-9);
        let what = format!("observed {obs} {unit}, predicted {pred} {unit} ({:+.0}%)", 100.0 * (obs - pred) / pred.abs().max(1e-9));
        return if err <= tol { Agreement::Agree(what) } else { Agreement::Disagree(what) };
    }
    if p.outcome == "-" {
        return Agreement::Unknown(format!("`{}` is a fact recorded as text, not compared", p.id));
    }
    let (o, w) = (word(&l.observed), word(&p.outcome));
    let what = format!("observed {o}, predicted {w}");
    if o == w { Agreement::Agree(what) } else { Agreement::Disagree(what) }
}

pub fn run(args: &[String]) -> ExitCode {
    let root = PathBuf::from(flag(args, "--root").unwrap_or("."));
    match args.first().map(String::as_str) {
        Some("predict") => match predict_all(&root) {
            Ok(ps) => {
                let text = format(&ps);
                if args.iter().any(|a| a == "--write") {
                    if let Err(e) = std::fs::write(root.join(PREDICTIONS), &text) {
                        eprintln!("cannot write {PREDICTIONS}: {e}");
                        return ExitCode::FAILURE;
                    }
                    println!("{} predictions from {} coupons written to {PREDICTIONS}", ps.len(), coupons(&root).len());
                } else {
                    print!("{text}");
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        Some("check") => {
            let saved = parse(&std::fs::read_to_string(root.join(PREDICTIONS)).unwrap_or_default());
            let now = match predict_all(&root) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let diffs = differences(&saved, &now);
            if diffs.is_empty() {
                println!("{} predictions from {} coupons match {PREDICTIONS}", now.len(), coupons(&root).len());
                ExitCode::SUCCESS
            } else {
                for d in &diffs {
                    println!("{d}");
                }
                println!("{} predictions changed: if the change is meant, re-record with `ploceus physical predict --write` (results already logged were against the old ones)", diffs.len());
                ExitCode::FAILURE
            }
        }
        Some("compare") => {
            let Some(file) = args.get(1).filter(|a| !a.starts_with("--")) else {
                eprintln!("usage: ploceus physical compare <results.tsv> [--root dir] [--tol 0.3] [--strict]");
                return ExitCode::from(2);
            };
            let tol: f64 = flag(args, "--tol").and_then(|s| s.parse().ok()).unwrap_or(0.3);
            let preds = parse(&std::fs::read_to_string(root.join(PREDICTIONS)).unwrap_or_default());
            let (logged, malformed) = match std::fs::read_to_string(file) {
                Ok(t) => (parse_results(&t), malformed_results(&t)),
                Err(e) => {
                    eprintln!("cannot read {file}: {e}");
                    return ExitCode::from(2);
                }
            };
            let (text, mut bad) = report(&preds, &logged, tol);
            for n in &malformed {
                println!("unreadable {file}:{n}: a result line needs four tab-separated fields: date, coupon, id, observed (then an optional note)");
            }
            bad += malformed.len();
            print!("{text}");
            if bad > 0 && args.iter().any(|a| a == "--strict") { ExitCode::FAILURE } else { ExitCode::SUCCESS }
        }
        _ => {
            eprintln!("usage: ploceus physical predict [--write] | check | compare <results.tsv> [--tol 0.3] [--strict]   [--root dir]");
            ExitCode::from(2)
        }
    }
}

/// Lines that differ between saved and new predictions (numbers within 2% are the same).
pub fn differences(saved: &[Prediction], now: &[Prediction]) -> Vec<String> {
    let mut out = Vec::new();
    for n in now {
        match saved.iter().find(|s| s.coupon == n.coupon && s.id == n.id) {
            None => out.push(format!("new      {} `{}`: {} {}", n.coupon, n.id, n.value, n.outcome)),
            Some(s) => {
                let same_value = match (lead_number(&s.value), lead_number(&n.value)) {
                    (Some((a, _)), Some((b, _))) => (a - b).abs() <= 0.02 * a.abs().max(b.abs()) + 1e-9,
                    _ => s.value == n.value,
                };
                if !same_value || s.outcome != n.outcome {
                    out.push(format!("changed  {} `{}`: was {} {}, now {} {}", n.coupon, n.id, s.value, s.outcome, n.value, n.outcome));
                }
            }
        }
    }
    for s in saved {
        if !now.iter().any(|n| n.coupon == s.coupon && n.id == s.id) {
            out.push(format!("gone     {} `{}`", s.coupon, s.id));
        }
    }
    out
}

/// The comparison as text, and how many results disagree or match no prediction.
pub fn report(preds: &[Prediction], logged: &[Logged], tol: f64) -> (String, usize) {
    let mut o = String::new();
    let (mut agree, mut disagree, mut unknown) = (0, 0, 0);
    for l in logged {
        let p = preds.iter().find(|p| p.coupon == l.coupon && p.id == l.id);
        match compare_one(p, l, tol) {
            Agreement::Agree(w) => {
                agree += 1;
                let _ = writeln!(o, "agree     {} `{}`: {w}", l.coupon, l.id);
            }
            Agreement::Disagree(w) => {
                disagree += 1;
                let _ = writeln!(o, "DISAGREE  {} `{}`: {w}{}", l.coupon, l.id, if l.note.is_empty() { String::new() } else { format!(" ({})", l.note) });
            }
            Agreement::Unknown(w) => {
                unknown += 1;
                let _ = writeln!(o, "unknown   {} `{}`: {w}", l.coupon, l.id);
            }
        }
    }
    let testable = preds.iter().filter(|p| p.outcome != "-").count();
    let tested = preds.iter().filter(|p| p.outcome != "-" && logged.iter().any(|l| l.coupon == p.coupon && l.id == p.id)).count();
    let _ = writeln!(o, "{} results: {agree} agree, {disagree} disagree, {unknown} unknown; {tested} of {testable} testable predictions logged (numbers agree within {:.0}%)", logged.len(), tol * 100.0);
    (o, disagree + unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_words_compare() {
        let p = Prediction { coupon: "hook".into(), id: "check deflection(hook) <= 8 mm".into(), value: "5.33 mm".into(), outcome: "pass".into(), test: String::new(), said: String::new() };
        let l = |obs: &str| Logged { date: "d".into(), coupon: "hook".into(), id: p.id.clone(), observed: obs.into(), note: String::new() };
        assert!(matches!(compare_one(Some(&p), &l("6.1 mm"), 0.3), Agreement::Agree(_)));
        assert!(matches!(compare_one(Some(&p), &l("9"), 0.3), Agreement::Disagree(_)));
        assert!(matches!(compare_one(Some(&p), &l("held"), 0.3), Agreement::Agree(_)));
        assert!(matches!(compare_one(Some(&p), &l("cracked"), 0.3), Agreement::Disagree(_)));
        assert!(matches!(compare_one(None, &l("held"), 0.3), Agreement::Unknown(_)));
        // Another unit for the same quantity is converted; one that is not comparable is not compared.
        assert!(matches!(compare_one(Some(&p), &l("0.61 cm"), 0.3), Agreement::Agree(_)));
        assert!(matches!(compare_one(Some(&p), &l("0.061 cm"), 0.3), Agreement::Disagree(_)));
        assert!(matches!(compare_one(Some(&p), &l("0.21 in"), 0.3), Agreement::Agree(_)));
        assert!(matches!(compare_one(Some(&p), &l("6 N"), 0.3), Agreement::Unknown(_)));
        let strain = Prediction { value: "0.018".into(), ..p.clone() };
        assert!(matches!(compare_one(Some(&strain), &l("1.9%"), 0.3), Agreement::Agree(_)));
        assert_eq!(malformed_results("# c\nd\tc\tid\tobs\nbad line\n\nx\ty\n"), vec![3, 5]);
        let fit = Prediction { id: "fit plate.slide".into(), value: String::new(), outcome: "slide".into(), ..p.clone() };
        assert!(matches!(compare_one(Some(&fit), &l("slide"), 0.3), Agreement::Agree(_)));
        assert!(matches!(compare_one(Some(&fit), &l("rattles"), 0.3), Agreement::Disagree(_)));
    }

    #[test]
    fn values_read() {
        assert_eq!(measured("deflection is 5.33 mm at the tip (limit 8 mm)"), Some((5.33, "mm".into())));
        assert_eq!(lead_number("1,250 N"), Some((1250.0, "N".into())));
        assert_eq!(lead_number("0.013 (limit 0.02)"), Some((0.013, String::new())));
        assert_eq!(sig(5.33333), 5.33);
        assert_eq!(sig(1234.5), 1230.0);
    }

    #[test]
    fn test_comments_are_found() {
        let src = "part a material PLA {\n  b = box(1, 1, h: 1)\n}\n// test: hang 2 kg from the tip\n// for a minute\ncheck width(a) >= 1\n";
        assert_eq!(test_above(src, |l| l.starts_with("check width")), "hang 2 kg from the tip for a minute");
    }
}
