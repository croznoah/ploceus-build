//! `corpus/manifest.tsv`: one line per corpus design.
//!
//!     name  path  source  params  expect  budget_ms  note
//!
//! - `path`: the design file, from the repository root (a multi-file design: its assembly
//!   file, the others beside it).
//! - `source`: where it came from (an agent run, an example, written for the corpus).
//! - `params`: its top-level params with a literal range, `name=default:lo..hi` joined by
//!   `,` (`-`: none); what `ploceus sweep-all` varies.
//! - `expect`: one of four outcomes (see [`super::corpus::Expected`]): `valid` (must
//!   succeed), `refuse:E0514` (must refuse: the request is wrong or would break the solid
//!   model), `unsupported:E0904` (valid geometry not built yet), `defect:invalid` (a wrong
//!   result or an internal failure, with its status and codes; see
//!   [`super::outcome::Status`]).
//! - `budget_ms`: the most its build may take (one thread, cold, in-process build time).
//! - `note`: free text (why a known failure is known).

use ploceus_lang::ast::{ExprKind, Item};

pub const FILE: &str = "corpus/manifest.tsv";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub source: String,
    pub params: String,
    pub expect: String,
    pub budget_ms: f64,
    pub note: String,
}

pub fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 6 {
                return None;
            }
            Some(Entry {
                name: f[0].trim().into(),
                path: f[1].trim().into(),
                source: f[2].trim().into(),
                params: f[3].trim().into(),
                expect: f[4].trim().into(),
                budget_ms: f[5].trim().parse().ok()?,
                note: f.get(6).map_or(String::new(), |s| s.trim().to_string()),
            })
        })
        .collect()
}

pub fn format(entries: &[Entry]) -> String {
    let mut s = String::from(
        "# The Ploceus corpus: real parametric designs, each built by `ploceus corpus` (see corpus/README.md).\n\
         # expect: valid (must succeed), refuse:E0514 (must refuse), unsupported:E0904 (valid geometry not built yet) or defect:invalid (known defect).\n\
         # budget_ms: cold one-thread build time it must stay within. params: name=default:lo..hi.\n\
         # name\tpath\tsource\tparams\texpect\tbudget_ms\tnote\n",
    );
    for e in entries {
        s += &format!("{}\t{}\t{}\t{}\t{}\t{:.0}\t{}\n", e.name, e.path, e.source, if e.params.is_empty() { "-" } else { &e.params }, e.expect, e.budget_ms, e.note);
    }
    s
}

/// A top-level param with a literal range in the default's unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranged {
    pub name: String,
    pub value: f64,
    pub lo: f64,
    pub hi: f64,
}

/// The design's top-level params that declare a literal range (`param w = 50 in 40..80`).
pub fn ranged(src: &str) -> Vec<Ranged> {
    let (file, errors) = ploceus_lang::parser::parse(src);
    if !errors.is_empty() {
        return Vec::new();
    }
    file.items
        .into_iter()
        .filter_map(|i| match i {
            Item::Param(p) => {
                let (a, b) = p.range?;
                match (p.value.kind, a.kind, b.kind) {
                    (ExprKind::Num { value, unit }, ExprKind::Num { value: lo, unit: u }, ExprKind::Num { value: hi, unit: w }) if (u.is_none() || u == unit) && (w.is_none() || w == unit) && lo < hi => {
                        Some(Ranged { name: p.name.name, value, lo, hi })
                    }
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

pub fn params_field(rs: &[Ranged]) -> String {
    if rs.is_empty() {
        return "-".into();
    }
    rs.iter().map(|r| format!("{}={}:{}..{}", r.name, r.value, r.lo, r.hi)).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranged_params_are_found() {
        let src = "design t\nparam w = 50 in 40..80 \"width\"\nparam t = 4\nparam a = 30 deg in 10..60\npart p material PLA {\n  b = box(w, 10, h: t)\n}\n";
        let r = ranged(src);
        assert_eq!(r.len(), 2, "{r:?}");
        assert_eq!(r[0], Ranged { name: "w".into(), value: 50.0, lo: 40.0, hi: 80.0 });
        assert_eq!(params_field(&r), "w=50:40..80,a=30:10..60");
    }

    #[test]
    fn manifest_reads_back() {
        let e = Entry { name: "x".into(), path: "corpus/new/x.weave".into(), source: "written".into(), params: "w=50:40..80".into(), expect: "valid".into(), budget_ms: 1000.0, note: String::new() };
        assert_eq!(parse(&format(std::slice::from_ref(&e))), vec![e]);
    }
}
