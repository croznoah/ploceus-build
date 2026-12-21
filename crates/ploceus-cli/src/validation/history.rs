//! Refusal rate next to failure rate, over time: robustness must never come from refusing
//! more. The corpus runner, the parameter sweep and the kernel fuzz each print refused%
//! beside failed%, and with `--record` append a line to `corpus/history.tsv`:
//!
//!     date  commit  runner  scope  total  valid  refused  failed  timeout  refused%  failed%
//!
//! A test per runner (on a fixed, CI-sized sample: scope `sample`) fails when refused% or
//! failed% rose more than [`MARGIN_PCT`] points over the latest line recorded for the same
//! runner and scope.
//!
//! Standard library only: the kernel's fuzz test includes this file by path.

#![allow(dead_code)]

use std::path::Path;

/// How far refused% (and failed%) may rise over the baseline, in percentage points.
pub const MARGIN_PCT: f64 = 2.0;

pub const FILE: &str = "corpus/history.tsv";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub total: usize,
    pub valid: usize,
    pub refused: usize,
    pub failed: usize,
    pub timeout: usize,
}

impl Tally {
    fn pct(&self, k: usize) -> f64 {
        if self.total == 0 { 0.0 } else { 100.0 * k as f64 / self.total as f64 }
    }
    pub fn valid_pct(&self) -> f64 {
        self.pct(self.valid)
    }
    pub fn refused_pct(&self) -> f64 {
        self.pct(self.refused)
    }
    pub fn failed_pct(&self) -> f64 {
        self.pct(self.failed)
    }
    pub fn timeout_pct(&self) -> f64 {
        self.pct(self.timeout)
    }
    /// `valid 98.2%  refused 1.5%  failed 0.3%  timeout 0.0%` with the counts.
    pub fn summary(&self) -> String {
        format!(
            "{} runs: valid {} ({:.2}%), refused {} ({:.2}%), failed {} ({:.2}%), timeout {} ({:.2}%)",
            self.total,
            self.valid,
            self.valid_pct(),
            self.refused,
            self.refused_pct(),
            self.failed,
            self.failed_pct(),
            self.timeout,
            self.timeout_pct()
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub date: String,
    pub commit: String,
    pub runner: String,
    pub scope: String,
    pub tally: Tally,
}

pub fn header() -> String {
    "# Refusal and failure rates over time (`ploceus corpus --record`, `ploceus sweep-all --record`,\n\
     # `fuzz_nightly --history`). A test per runner fails when refused% or failed% on its CI sample\n\
     # rises more than 2 points over the latest line for the same runner and scope.\n\
     # date\tcommit\trunner\tscope\ttotal\tvalid\trefused\tfailed\ttimeout\trefused%\tfailed%\n"
        .to_string()
}

pub fn format_line(r: &Record) -> String {
    let t = &r.tally;
    format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.2}\t{:.2}\n", r.date, r.commit, r.runner, r.scope, t.total, t.valid, t.refused, t.failed, t.timeout, t.refused_pct(), t.failed_pct())
}

pub fn parse(text: &str) -> Vec<Record> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').map(str::trim).collect();
            if f.len() < 9 {
                return None;
            }
            let n = |i: usize| f[i].parse::<usize>().ok();
            Some(Record { date: f[0].into(), commit: f[1].into(), runner: f[2].into(), scope: f[3].into(), tally: Tally { total: n(4)?, valid: n(5)?, refused: n(6)?, failed: n(7)?, timeout: n(8)? } })
        })
        .collect()
}

/// The latest line for `runner` and `scope`.
pub fn baseline<'a>(records: &'a [Record], runner: &str, scope: &str) -> Option<&'a Record> {
    records.iter().rev().find(|r| r.runner == runner && r.scope == scope)
}

/// `Ok(summary)` when `now` is within the margin of `base`, else `Err(what rose)`.
pub fn judge(base: &Tally, now: &Tally) -> Result<String, String> {
    let mut bad = Vec::new();
    if now.refused_pct() > base.refused_pct() + MARGIN_PCT {
        bad.push(format!("refused% rose from {:.2}% to {:.2}% (more than {MARGIN_PCT} points)", base.refused_pct(), now.refused_pct()));
    }
    if now.failed_pct() > base.failed_pct() + MARGIN_PCT {
        bad.push(format!("failed% rose from {:.2}% to {:.2}% (more than {MARGIN_PCT} points)", base.failed_pct(), now.failed_pct()));
    }
    let line = format!("now {}; baseline refused {:.2}%, failed {:.2}%", now.summary(), base.refused_pct(), base.failed_pct());
    if bad.is_empty() { Ok(line) } else { Err(format!("{}: {line}", bad.join("; "))) }
}

/// Appends a line, writing the header first into a new file.
pub fn append(path: &Path, r: &Record) -> std::io::Result<()> {
    use std::io::Write;
    let fresh = !path.exists();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    if fresh {
        f.write_all(header().as_bytes())?;
    }
    f.write_all(format_line(r).as_bytes())
}

/// Today as YYYY-MM-DD (UTC).
pub fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The commit checked out at `root` (short hash, `+` when the tree has changes), or `-`.
pub fn commit(root: &Path) -> String {
    let git = |args: &[&str]| std::process::Command::new("git").args(args).current_dir(root).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    match git(&["rev-parse", "--short", "HEAD"]) {
        Some(h) => {
            let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
            if dirty { format!("{h}+") } else { h }
        }
        None => "-".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_read_back_and_the_margin_holds() {
        let t = Tally { total: 200, valid: 190, refused: 8, failed: 1, timeout: 1 };
        let r = Record { date: "2026-12-20".into(), commit: "abc".into(), runner: "corpus".into(), scope: "sample".into(), tally: t };
        let text = header() + &format_line(&r);
        let back = parse(&text);
        assert_eq!(back, vec![r.clone()]);
        assert_eq!(baseline(&back, "corpus", "sample"), Some(&r));
        assert!(baseline(&back, "corpus", "full").is_none());
        // 4% refused: one more refusal (4.5%) is within 2 points, 13 more (10.5%) is not.
        assert!(judge(&t, &Tally { refused: 9, valid: 189, ..t }).is_ok());
        let e = judge(&t, &Tally { refused: 21, valid: 177, ..t }).unwrap_err();
        assert!(e.contains("refused% rose from 4.00% to 10.50%"), "{e}");
        // Robustness bought by refusing: failures down, refusals up, still caught.
        assert!(judge(&t, &Tally { refused: 14, failed: 0, valid: 185, ..t }).is_err());
    }

    #[test]
    fn today_is_a_date() {
        let d = today();
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"), "{d}");
    }
}
