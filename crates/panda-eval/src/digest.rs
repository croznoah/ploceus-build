//! The digest: what the agent reads after every build instead of rendering and measuring
//! images. One line per part and feature, then checks, then located problems with fixes.

use crate::{Model, Status};
use panda_lang::Severity;
use panda_lang::units::trim;

pub fn digest(m: &Model, src: &str, file: &str) -> String {
    let mut o = String::new();
    let errors = m.errors();
    let warnings = m.diags.len() - errors;
    match &m.design {
        Some((n, Some(t))) => o += &format!("{n}: {t}\n"),
        Some((n, None)) => o += &format!("{n}\n"),
        None => {}
    }
    o += &format!(
        "built in {:.0} ms, {} part{}, {} error{}, {} warning{}\n",
        m.elapsed_ms,
        m.parts.len(),
        plural(m.parts.len()),
        errors,
        plural(errors),
        warnings,
        plural(warnings)
    );
    for p in &m.parts {
        let mut tags = Vec::new();
        if p.reference {
            tags.push("reference".to_string());
        }
        if let Some(mat) = &p.material {
            tags.push(mat.clone());
        }
        let tags = if tags.is_empty() { String::new() } else { format!(" ({})", tags.join(", ")) };
        let shape = match &p.body {
            Some(b) => {
                let (lo, hi) = b.bounds().unwrap_or_default();
                let d = hi - lo;
                let mp = panda_kernel::mass_props(b);
                format!(
                    "{} x {} x {} mm, {} mm³, {} faces{}",
                    trim(d.x),
                    trim(d.y),
                    trim(d.z),
                    thousands(mp.volume),
                    b.faces.len(),
                    if b.shells.len() == 1 { String::new() } else { format!(", {} separate solids", b.shells.len()) }
                )
            }
            None => "nothing built".into(),
        };
        o += &format!("\npart {}{tags}: {shape}\n", p.name);
        let w = p.features.iter().map(|f| f.name.len()).max().unwrap_or(0);
        let sw = p.features.iter().map(|f| f.summary.len()).max().unwrap_or(0).min(48);
        for f in &p.features {
            let state = match &f.status {
                Status::Ok => f.volume.map(|v| format!("{} mm³", thousands(v))).unwrap_or_default(),
                Status::Failed => "FAILED (see problems)".into(),
                Status::Skipped(dep) => format!("skipped: uses `{dep}`, which failed"),
                Status::Unsupported => "not built yet (see problems)".into(),
            };
            o += &format!("  {:w$}  {:sw$}  {state}\n", f.name, f.summary);
        }
    }
    if !m.checks.is_empty() {
        o += "\nchecks\n";
        for c in &m.checks {
            let mark = match c.pass {
                Some(true) => "pass",
                Some(false) => "FAIL",
                None => "skip",
            };
            let detail = if c.detail.is_empty() { String::new() } else { format!("  ({})", c.detail) };
            o += &format!("  {mark}  {}{detail}\n", c.text);
        }
    }
    for n in &m.notes {
        o += &format!("note: {n}\n");
    }
    if !m.diags.is_empty() {
        o += "\nproblems\n";
        for d in m.diags.iter().filter(|d| d.severity == Severity::Error).chain(m.diags.iter().filter(|d| d.severity == Severity::Warning)) {
            o += &d.render(src, file);
        }
    }
    o
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// 12345.678 -> "12,345.7"
pub fn thousands(v: f64) -> String {
    let neg = v < 0.0;
    let r = (v.abs() * 10.0).round() / 10.0;
    let int = r.trunc() as u64;
    let frac = ((r - r.trunc()) * 10.0).round() as u64;
    let s = int.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if frac > 0 && int < 100_000 {
        out += &format!(".{frac}");
    }
    if neg { format!("-{out}") } else { out }
}
