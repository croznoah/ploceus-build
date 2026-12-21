//! Every build of a corpus or sweep run, one line each, kept for the dashboard
//! (`ploceus dashboard`) and failure clustering (`ploceus cluster`): what the design was expected
//! to come to and what it came to, with its codes, warnings and whether its fix was tried.
//!
//!     runner  name  path  sample  expect  status  codes  warnings  fix  ms  detail
//!
//! `ploceus corpus` and `ploceus sweep-all` write it to `target/validation/<runner>-<scope>.tsv`
//! under the root (or `--results <file>`).

use super::outcome::{Outcome, Status, one_line};
use super::signature;
use std::path::{Path, PathBuf};

pub const HEADER: &str = "# ploceus build results v1: runner\tname\tpath\tsample\texpect\tstatus\tcodes\twarnings\tfix\tms\tdetail";

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// `corpus` or `sweep`.
    pub runner: String,
    pub name: String,
    pub path: String,
    /// The params a sweep set (`w=40 wall=2.4`), `-` for the design as written.
    pub sample: String,
    /// What the manifest records (`valid`, `refuse:E0514`, ...).
    pub expect: String,
    pub outcome: Outcome,
}

fn dash(s: &str) -> String {
    let t = one_line(s);
    if t.trim().is_empty() { "-".into() } else { t }
}

impl Row {
    pub fn line(&self) -> String {
        let o = &self.outcome;
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.1}\t{}",
            self.runner,
            self.name,
            self.path,
            dash(&self.sample),
            dash(&self.expect),
            o.status.word(),
            dash(&o.codes.join(",")),
            dash(&o.warnings.join(",")),
            dash(&o.fix),
            o.ms,
            dash(&o.detail)
        )
    }

    pub fn parse(l: &str) -> Option<Row> {
        if l.starts_with('#') || l.trim().is_empty() {
            return None;
        }
        let f: Vec<&str> = l.splitn(11, '\t').collect();
        if f.len() < 11 {
            return None;
        }
        let list = |s: &str| if s == "-" { Vec::new() } else { s.split(',').map(str::to_string).collect() };
        Some(Row {
            runner: f[0].into(),
            name: f[1].into(),
            path: f[2].into(),
            sample: f[3].into(),
            expect: f[4].into(),
            outcome: Outcome {
                status: Status::parse(f[5])?,
                ms: f[9].parse().ok()?,
                codes: list(f[6]),
                unmet: 0,
                detail: if f[10] == "-" { String::new() } else { f[10].into() },
                warnings: list(f[7]),
                fix: f[8].into(),
            },
        })
    }

    /// A failure record of this row (for `ploceus cluster`), its operation read from the design
    /// under `root`; `None` for a valid build.
    pub fn record(&self, root: &Path) -> Option<signature::Record> {
        if self.outcome.status == Status::Valid {
            return None;
        }
        let src = std::fs::read_to_string(root.join(&self.path)).ok();
        let id = if self.sample == "-" { self.name.clone() } else { format!("{} [{}]", self.name, self.sample) };
        let repro = if self.sample == "-" {
            format!("ploceus explain {}", self.path)
        } else {
            format!("ploceus classify {} {}", self.path, self.sample.split(' ').map(|s| format!("--set {s}")).collect::<Vec<_>>().join(" "))
        };
        let status = if self.outcome.status == Status::Refused { "refused" } else { self.outcome.status.word() };
        Some(signature::design_record(&self.runner, &id, status, &self.outcome.codes, &self.outcome.detail, src.as_deref(), &repro))
    }
}

pub fn parse_all(text: &str) -> Vec<Row> {
    text.lines().filter_map(Row::parse).collect()
}

/// Where a run writes its rows: `--results <file>`, else `target/validation/<runner>-<scope>.tsv`
/// (`<runner>-only.tsv` for a run cut down with `--only`, so it never stands for a whole run).
pub fn path_for(root: &Path, args: &[String], runner: &str, scope: &str) -> PathBuf {
    let scope = if super::flag(args, "--only").is_some() { "only" } else { scope };
    super::flag(args, "--results").map_or_else(|| root.join("target/validation").join(format!("{runner}-{scope}.tsv")), PathBuf::from)
}

pub fn write(path: &Path, rows: &[Row]) -> std::io::Result<()> {
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d)?;
    }
    let mut s = format!("{HEADER}\n");
    for r in rows {
        s.push_str(&r.line());
        s.push('\n');
    }
    std::fs::write(path, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_reads_back() {
        let r = Row {
            runner: "sweep".into(),
            name: "new/hook".into(),
            path: "corpus/new/hook.weave".into(),
            sample: "w=40 t=2".into(),
            expect: "valid".into(),
            outcome: Outcome { codes: vec!["E0520".into()], warnings: vec!["W0524".into()], fix: "builds".into(), ms: 12.0, ..Outcome::new(Status::Refused, "E0520 hook.r: too big; fix: r = fillet x 1 (tried: it builds)") },
        };
        assert_eq!(Row::parse(&r.line()), Some(r.clone()));
        let rec = r.record(Path::new("/nonexistent")).unwrap();
        assert_eq!((rec.source.as_str(), rec.status.as_str(), rec.class.as_str()), ("sweep", "refused", "E0520"));
        assert!(rec.repro.contains("--set w=40 --set t=2"), "{}", rec.repro);
    }
}
