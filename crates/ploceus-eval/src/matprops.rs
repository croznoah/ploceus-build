//! Material properties as quantities with units, for checks and simulations:
//! `material(PETG).yield`, `box.material.softening`, or plain `material.E` (the printer's
//! material, or the one all the parts are of). They are those of the one table ([`crate::material`]), as the part is made: a printed
//! plastic's strength and stiffness are along its layers.

use crate::material::{Grain, Material};
use crate::value::Value;
use ploceus_lang::units::{Dim, ZERO_C};

/// The names a material value has, for fix lines.
pub const FIELDS: &[&str] = &["density", "E", "yield", "strength", "fatigue", "poisson", "softening", "service", "glass_transition", "expansion", "conductivity", "specific_heat", "name"];

/// A material as a value: a record of its properties in internal units. What it has none of (a
/// metal's glass transition) is left out.
pub fn value(m: &Material) -> Value {
    let num = |v: f64, d: Dim| Value::Num(v, Some(d));
    // (Wood is given along its grain, as it is sold and used.)
    let (e, y, s) = if m.grain == Grain::Along { (m.e_z, m.tensile_z, m.tensile_z) } else { (m.e_xy, m.yield_xy, m.tensile_xy) };
    let mut fields = vec![
        ("name".to_string(), Value::Str(m.name.to_string())),
        ("density".into(), num(m.density * 1e-9, Dim::DENSITY)),
        ("E".into(), num(e, Dim::PRESSURE)),
        ("yield".into(), num(y, Dim::PRESSURE)),
        ("strength".into(), num(s, Dim::PRESSURE)),
        ("poisson".into(), num(m.poisson, Dim::NONE)),
    ];
    let mut some = |name: &str, v: Option<f64>, d: Dim| {
        if let Some(v) = v.filter(|v| v.is_finite()) {
            fields.push((name.into(), num(v, d)));
        }
    };
    some("fatigue", m.fatigue.map(|f| f.at(1e6) * s / m.tensile_xy), Dim::PRESSURE);
    some("expansion", m.grows(), Dim::PER_KELVIN);
    // W/(m·K) = N/(s·K); J/(kg·K) = 1e6 mm²/(s²·K).
    some("conductivity", m.conducts(), Dim::CONDUCTIVITY);
    some("specific_heat", m.holds_heat().map(|c| c * 1e6), Dim::SPECIFIC_HEAT);
    // (What has no such point, a metal or wood, is as good up to what it is used at: a design
    // changed from a plastic to one keeps its checks.)
    some("softening", Some(m.softens().unwrap_or(m.warm.1) + ZERO_C), Dim::TEMPERATURE);
    some("service", Some(m.warm.1 + ZERO_C), Dim::TEMPERATURE);
    some("glass_transition", Some(m.glass_transition + ZERO_C), Dim::TEMPERATURE);
    Value::Record(fields)
}

/// `material(PETG)`.
pub(crate) fn named(name: &str, span: ploceus_lang::diag::Span) -> Result<Value, crate::Fail> {
    match crate::material::lookup(name) {
        Some(m) => Ok(value(m)),
        None => Err(crate::Fail::D(crate::material::unknown(name, span, "E0314"))),
    }
}

/// The material a part is made of: its own, else the printer's (`printer { material: … }`).
pub(crate) fn part_material(p: &crate::PartModel, span: ploceus_lang::diag::Span) -> Result<Value, crate::Fail> {
    match (&p.material, p.of) {
        (Some(_), Some(o)) => Ok(value(o.row)),
        (Some(m), None) => named(m, span),
        (None, _) => match crate::material::of(p) {
            Some(o) => Ok(value(o.row)),
            None => Err(crate::Fail::D(ploceus_lang::Diag::error("E0314", format!("`{}` has no material", p.name), span).fix(format!("say what it is made of: `part {} material al6061`", p.name)))),
        },
    }
}

/// The design's material: the printer's, else the one all its parts are of.
pub(crate) fn design_material(span: ploceus_lang::diag::Span) -> Result<Value, crate::Fail> {
    let p = crate::printer::current();
    if let Some(m) = &p.material {
        return named(m, span);
    }
    match p.said.as_slice() {
        [] | [None] => Err(crate::Fail::D(
            ploceus_lang::Diag::error("E0314", "no part here has a material", span).fix("say what each part is made of (`part lid material al6061`), or which is meant: `material(PETG).softening`"),
        )),
        [Some((name, made))] => crate::material::settle(name, *made, false).map_or_else(|| named(name, span), |o| Ok(value(o.row))),
        _ => Err(crate::Fail::D(
            ploceus_lang::Diag::error("E0314", "`material` alone does not say which: the parts here are not all of one material", span)
                .fix("say whose, like `lid.material.softening`, or which, like `material(PETG).softening`"),
        )),
    }
}

/// Mass of a finished part in internal units (t), its material's name, and whether the
/// material was assumed (something only referred to that does not say).
pub(crate) fn mass(p: &crate::PartModel) -> Option<(f64, String, bool)> {
    let volume = p.mass_props()?.volume;
    if let Some(g) = p.weighs {
        return crate::material::mass_of(p).map(|(_, name)| (g * 1e-6, name.to_string(), false));
    }
    let o = crate::material::of(p)?;
    Some((volume * o.row.density * 1e-9, o.row.name.to_string(), o.assumed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_material_reads_back_as_a_value() {
        for m in crate::material::all() {
            let Value::Record(f) = value(m) else { panic!() };
            for want in ["density", "E", "yield", "conductivity"] {
                let (_, Value::Num(x, _)) = f.iter().find(|x| x.0 == want).unwrap_or_else(|| panic!("{} has no {want}", m.name)) else { panic!() };
                assert!(*x > 0.0 && x.is_finite(), "{}.{want}", m.name);
            }
            assert!(f.iter().all(|x| FIELDS.contains(&x.0.as_str())));
        }
    }
}
