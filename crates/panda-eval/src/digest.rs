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
                let topo = panda_kernel::topology(b);
                let mut what = Vec::new();
                if topo.solids != 1 {
                    what.push(format!("{} SEPARATE SOLIDS (not joined)", topo.solids));
                }
                if topo.voids > 0 {
                    what.push(format!("{} sealed hollow{}", topo.voids, if topo.voids == 1 { "" } else { "s" }));
                }
                if topo.through_holes > 0 {
                    what.push(format!("{} hole{} or loop{} through", topo.through_holes, if topo.through_holes == 1 { "" } else { "s" }, if topo.through_holes == 1 { "" } else { "s" }));
                }
                format!(
                    "{} x {} x {} mm (x {}..{}, y {}..{}, z {}..{}), {} mm³, {} faces{}",
                    trim(d.x),
                    trim(d.y),
                    trim(d.z),
                    trim(lo.x),
                    trim(hi.x),
                    trim(lo.y),
                    trim(hi.y),
                    trim(lo.z),
                    trim(hi.z),
                    thousands(mp.volume),
                    b.faces.len(),
                    if what.is_empty() { String::new() } else { format!(", {}", what.join(", ")) }
                )
            }
            None => "nothing built".into(),
        };
        o += &format!("\npart {}{tags}: {shape}\n", p.name);
        let w = p.features.iter().map(|f| f.name.len()).max().unwrap_or(0);
        let sw = p.features.iter().map(|f| f.summary.len()).max().unwrap_or(0).min(48);
        // Each feature's own change of volume (the part's total is on its header line).
        let mut prev = 0.0;
        for f in &p.features {
            let state = match &f.status {
                Status::Ok => f
                    .volume
                    .map(|v| {
                        let dv = v - prev;
                        prev = v;
                        if dv.abs() < 0.05 { "±0 mm³".to_string() } else { format!("{}{} mm³", if dv > 0.0 { "+" } else { "−" }, thousands(dv.abs())) }
                    })
                    .unwrap_or_default(),
                Status::Failed => "FAILED (see problems)".into(),
                Status::Skipped(dep) => format!("skipped: uses `{dep}`, which failed"),
                Status::Unsupported => "not built yet (see problems)".into(),
            };
            let at = f.extent.filter(|(lo, hi)| (0..3).all(|i| hi[i] >= lo[i] - 1e-9)).map(|(lo, hi)| {
                let r = |v: f64| trim((v * 100.0).round() / 100.0);
                format!("  [x {}..{}, y {}..{}, z {}..{}]", r(lo.x), r(hi.x), r(lo.y), r(hi.y), r(lo.z), r(hi.z))
            });
            let sw2 = sw.max(f.summary.len());
            let vw = 14;
            o += &format!("  {:w$}  {:sw2$}  {state:>vw$}{}\n", f.name, f.summary, at.unwrap_or_default());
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

/// The build as JSON, for tools and tests: parts with exact sizes and volumes, feature status,
/// checks and diagnostics. The digest is for reading; this is for comparing.
pub fn json(m: &Model) -> String {
    fn s(t: &str) -> String {
        let mut o = String::from("\"");
        for c in t.chars() {
            match c {
                '"' => o += "\\\"",
                '\\' => o += "\\\\",
                '\n' => o += "\\n",
                c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
                c => o.push(c),
            }
        }
        o + "\""
    }
    fn n(x: f64) -> String {
        if x.is_finite() { format!("{}", (x * 1e6).round() / 1e6) } else { "null".into() }
    }
    let errors = m.errors();
    let parts: Vec<String> = m
        .parts
        .iter()
        .map(|p| {
            let geo = match &p.body {
                Some(b) => {
                    let (lo, hi) = b.bounds().unwrap_or_default();
                    let mp = panda_kernel::mass_props(b);
                    let topo = panda_kernel::topology(b);
                    format!(
                        "\"lo\":[{},{},{}],\"hi\":[{},{},{}],\"size\":[{},{},{}],\"volume\":{},\"area\":{},\"faces\":{},\"solids\":{},\"voids\":{},\"through_holes\":{}",
                        n(lo.x), n(lo.y), n(lo.z), n(hi.x), n(hi.y), n(hi.z),
                        n(hi.x - lo.x), n(hi.y - lo.y), n(hi.z - lo.z),
                        n(mp.volume), n(mp.area), b.faces.len(), topo.solids, topo.voids, topo.through_holes
                    )
                }
                None => "\"volume\":null".into(),
            };
            let feats: Vec<String> = p
                .features
                .iter()
                .map(|f| {
                    let st = match &f.status {
                        Status::Ok => "ok".to_string(),
                        Status::Failed => "failed".into(),
                        Status::Skipped(_) => "skipped".into(),
                        Status::Unsupported => "unsupported".into(),
                    };
                    format!("{{\"name\":{},\"status\":{},\"summary\":{}}}", s(&f.name), s(&st), s(&f.summary))
                })
                .collect();
            format!(
                "{{\"name\":{},\"reference\":{},\"material\":{},{},\"features\":[{}]}}",
                s(&p.name),
                p.reference,
                p.material.as_deref().map_or("null".into(), s),
                geo,
                feats.join(",")
            )
        })
        .collect();
    let checks: Vec<String> = m
        .checks
        .iter()
        .map(|c| format!("{{\"text\":{},\"pass\":{}}}", s(&c.text), c.pass.map_or("null".into(), |b| b.to_string())))
        .collect();
    let diags: Vec<String> = m
        .diags
        .iter()
        .map(|d| {
            format!(
                "{{\"severity\":{},\"code\":{},\"message\":{}}}",
                s(if d.severity == Severity::Error { "error" } else { "warning" }),
                s(d.code),
                s(&d.message)
            )
        })
        .collect();
    format!(
        "{{\"errors\":{},\"warnings\":{},\"parts\":[{}],\"checks\":[{}],\"diags\":[{}]}}\n",
        errors,
        m.diags.len() - errors,
        parts.join(","),
        checks.join(","),
        diags.join(",")
    )
}
