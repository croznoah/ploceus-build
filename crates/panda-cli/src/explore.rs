//! Read-only parameter exploration. Substitute only parsed parameter value spans.
use panda_lang::ast::{ExprKind, Item, Param};
use std::{fmt::Write, path::Path};

pub fn valid(m: &panda_eval::Model) -> bool {
    m.diags.is_empty()
        && m.parts.iter().any(|p| !p.reference && p.body.is_some())
        && m.checks.iter().all(|c| c.look.is_some() || c.pass == Some(true))
}

fn parameter(src: &str, name: &str) -> Result<Param, String> {
    let (file, errors) = panda_lang::parser::parse(src);
    if !errors.is_empty() {
        return Err("fix syntax before varying parameters".into());
    }
    file.items
        .into_iter()
        .find_map(|i| match i {
            Item::Param(p) if p.name.name == name => Some(p),
            _ => None,
        })
        .ok_or_else(|| format!("no top-level param {name}"))
}

fn number(s: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("expected finite number, got {s}"))
}
fn set(src: &str, name: &str, v: f64) -> Result<String, String> {
    let p = parameter(src, name)?;
    let ExprKind::Num { unit, .. } = p.value.kind else {
        return Err(format!("{name} must have a numeric literal default"));
    };
    let mut text = src.to_owned();
    text.replace_range(
        p.value.span.start as usize..p.value.span.end as usize,
        &format!("{v}{}", unit.unwrap_or_default()),
    );
    Ok(text)
}
pub fn overrides(src: &str, args: &[String]) -> Result<String, String> {
    let mut text = src.to_owned();
    for (i, a) in args.iter().enumerate().filter(|(_, a)| a.as_str() == "--set") {
        let (name, val) = args
            .get(i + 1)
            .and_then(|s| s.split_once('='))
            .ok_or_else(|| format!("{a} needs name=value"))?;
        text = set(&text, name, number(val)?)?;
    }
    Ok(text)
}

fn axis(src: &str, s: &str) -> Result<(String, Vec<f64>), String> {
    if let Some((name, spec)) = s.split_once('=') {
        let values = spec.split(':').map(number).collect::<Result<Vec<_>, _>>()?;
        let &[start, end, step] = values.as_slice() else {
            return Err("use name=start:end:step".into());
        };
        let steps = (end - start) / step;
        if !steps.is_finite() || !(0.0..256.0).contains(&steps) {
            return Err("use a nonzero step towards the end, at most 256 samples".into());
        }
        let points = (0..=((steps + 1e-10).floor() as usize))
            .map(|i| {
                let v = start + i as f64 * step;
                if (v - end).abs() < 1e-10 { end } else { v }
            })
            .collect();
        return Ok((name.into(), points));
    }
    let p = parameter(src, s)?;
    if let (Some((a, b)), ExprKind::Num { value, unit }) = (p.range, p.value.kind)
        && let (ExprKind::Num { value: lo, unit: u }, ExprKind::Num { value: hi, unit: w }) = (a.kind, b.kind)
        && u == unit
        && w == unit
    {
        let mut values = vec![value, lo, (lo + hi) * 0.5, hi];
        values.sort_by(f64::total_cmp);
        values.dedup();
        return Ok((s.into(), values));
    }
    Err(format!("use {s}=start:end:step or declare a literal range with the default's unit"))
}
pub fn run(src: &str, args: &[String], out: &mut String) -> Result<(), String> {
    let optimize = args[0] == "optimize";
    let mut axes = vec![];
    let mut require_checks = false;
    for pair in args[2..].chunks(2) {
        match pair {
            [key, value] if key == "--param" || (optimize && key == "--vary") => {
                for s in value.split(',') {
                    let a = axis(src, s)?;
                    if axes.iter().any(|(n, _)| *n == a.0) {
                        return Err(format!("duplicate axis {}", a.0));
                    }
                    axes.push(a);
                }
            }
            [key, val] if key == "--require" && val == "checks" => require_checks = true,
            [key, val] if (optimize && key == "--minimize" && val == "volume") || key == "--set" => {}
            _ => return Err("use --param name=start:end:step or optimize --vary name,... --minimize volume --require checks".into()),
        }
    }
    if axes.is_empty() {
        return Err("specify at least one parameter".into());
    }
    let mut count = 1;
    for (_, values) in &axes {
        count *= values.len();
        if count > 256 {
            return Err("search grid exceeds 256 samples".into());
        }
    }
    let mut best: Option<(f64, String)> = None;
    for index in 0..count {
        let mut i = index;
        let mut text = src.to_owned();
        let mut label = String::new();
        for (n, vals) in &axes {
            let v = vals[i % vals.len()];
            i /= vals.len();
            text = set(&text, n, v)?;
            let _ = write!(label, " {n}={v}");
        }
        let m = panda_eval::evaluate_in(&text, Path::new(&args[1]).parent());
        if require_checks && !m.checks.iter().any(|c| c.look.is_none()) {
            return Err("--require checks needs a measurable check".into());
        }
        let volume: f64 = m
            .parts
            .iter()
            .filter(|p| !p.reference)
            .filter_map(|p| p.mass_props())
            .map(|m| m.volume)
            .sum();
        let ok = valid(&m) && volume.is_finite() && volume > 0.0;
        let status = if ok { "pass" } else { "reject" };
        let _ = writeln!(
            out,
            "{status}{label} {volume:.2} mm³ ({} diagnostics, {} unmet checks)",
            m.diags.len(),
            m.checks.iter().filter(|c| c.look.is_none() && c.pass != Some(true)).count()
        );
        if ok && best.as_ref().is_none_or(|b| volume < b.0) {
            best = Some((volume, label));
        }
    }
    if optimize {
        let (v, params) = best.ok_or("no feasible candidate in this grid")?;
        let _ = writeln!(
            out,
            "Best sampled volume:{params} {v:.2} mm³. Only declared checks and build diagnostics constrain the search."
        );
    }
    Ok(())
}
