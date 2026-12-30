//! Which checks and lines are the simulations' to answer: they wait until every part, load and joint is
//! read.

use crate::CheckReport;
use ploceus_lang::ast::{Arg, BinOp, Expr, ExprKind};

/// Load-line kinds read here instead of by `loads`.
pub const LINES: &[&str] = &["heat", "ambient", "fan", "contact"];

pub fn is_sim_line(kind: &str) -> bool {
    LINES.contains(&kind)
}

/// The simulated checks and measures, with their stable codes.
pub const CHECKS: &[(&str, &str)] = &[
    ("temperature", "C0400"),
    ("keeps_shape", "C0401"),
    ("air_rise", "C0402"),
    ("airflow", "C0403"),
    ("drain_time", "C0404"),
    ("water_left", "C0405"),
    ("thermal_fit", "C0406"),
    ("stays_upright", "C0410"),
    ("stays_put", "C0411"),
    ("survives_drop", "C0412"),
    ("drive_torque", "C0420"),
    ("cycle", "C0421"),
    ("holds_at", "C0422"),
    ("one_way", "C0424"),
    ("sequence", "C0426"),
    ("drive_time", "C0423"),
    ("wear", "C0425"),
    ("heating_time", "C0407"),
    ("cooling_time", "C0408"),
    ("heat_stress", "C0430"),
    ("heat_deflection", "C0431"),
    ("heat_safety", "C0432"),
    ("natural_frequency", "C0433"),
    ("resonance_gap", "C0434"),
    ("flex", "C0435"),
    ("flex_strain", "C0436"),
    ("flex_force", "C0437"),
    ("assembly_stress", "C0438"),
    ("assembly_safety", "C0439"),
    ("joint_gap", "C0440"),
    ("spare_material", "C0441"),
    ("shake_distance", "C0442"),
    ("shake_stress", "C0443"),
    ("shake_safety", "C0444"),
    ("weld_safety", "C0445"),
    ("weld_fatigue", "C0446"),
];

/// The code of a simulated check (`finding::check_code` falls back to this).
pub fn check_code(name: &str) -> Option<&'static str> {
    CHECKS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// The detail a deferred check carries until `run` answers it.
pub const DEFERRED: &str = "(simulated after the build)";

/// The call a check makes: `name(args)`, alone or compared with a value.
pub fn call_of(e: &Expr) -> Option<(&str, &[Arg], Option<(BinOp, &Expr)>)> {
    let (call, cmp) = match &e.kind {
        ExprKind::Binary { op, lhs, rhs } => (lhs.as_ref(), Some((*op, rhs.as_ref()))),
        _ => (e, None),
    };
    match &call.kind {
        ExprKind::Call { callee, args } => match &callee.kind {
            ExprKind::Name(n) => Some((n.as_str(), args.as_slice(), cmp)),
            _ => None,
        },
        _ => None,
    }
}

pub fn named<'a>(args: &'a [Arg], name: &str) -> Option<&'a Expr> {
    args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == name)).map(|a| &a.value)
}

/// A `check` this module answers: a simulated measure, or `tip_angle`/`water_held` in a pose
/// or under a load case.
pub fn defer(text: &str, e: &Expr) -> Option<CheckReport> {
    let (name, args, _) = call_of(e)?;
    let ours = check_code(name).is_some()
        || (matches!(name, "tip_angle" | "water_held") && (named(args, "pose").is_some() || named(args, "case").is_some()))
        || (POSED.contains(&name) && named(args, "pose").is_some());
    // A named argument the measure does not take is an error, not deferred.
    if ours && (matches!(name, "tip_angle" | "water_held") || POSED.contains(&name)) && let Err(why) = crate::checks::check_measure_args(name, args) {
        return Some(CheckReport { text: text.to_string(), pass: None, detail: why, look: None });
    }
    ours.then(|| CheckReport { text: text.to_string(), pass: None, detail: DEFERRED.into(), look: None })
}

/// The measures that take a `pose:` (`top(platform.deck, pose: "arm=max")`): read with the
/// parts moved by their joints, closed loops solved.
pub const POSED: &[&str] = &["top", "bottom", "width", "depth", "height", "gap", "clearance"];

/// The measures of [`is_sim_check`].
pub const MEASURES: &[&str] = &["deflection", "stress", "safety_factor", "buckling", "fatigue", "creep", "snap_strain", "hinge_strain", "pullout", "strip_torque", "bearing"];

/// Whether a check line is one of these measures (it waits for the loads).
pub fn is_sim_check(e: &Expr) -> bool {
    let call = match &e.kind {
        ExprKind::Binary { lhs, .. } => &lhs.kind,
        k => k,
    };
    matches!(call, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if MEASURES.contains(&n.as_str())))
}
