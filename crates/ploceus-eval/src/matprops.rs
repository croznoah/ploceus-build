//! Material properties as quantities with units, for checks and simulations:
//! `material(PETG).yield`, `box.material.softening`, or plain `material.E` (the printer's
//! material). Values are typical datasheet figures for printed parts (strength and stiffness
//! along the layers, dry), and for the bulk metals; a simulation that needs more (strength
//! across layers, S-N curves, creep) keeps its own table.

use crate::value::Value;
use ploceus_lang::units::{Dim, ZERO_C};

/// Typical properties, in plain units: g/cm³, GPa, MPa, °C, 1e-6/K, W/(m·K), J/(kg·K).
#[derive(Clone, Copy)]
pub struct Props {
    /// The material's plain name, as `material::MATERIALS` has it.
    pub name: &'static str,
    pub density: f64,
    /// Young's modulus, GPa.
    pub e: f64,
    /// Yield (or, for plastics that do not yield, tensile) strength, MPa.
    pub yield_mpa: f64,
    pub poisson: f64,
    /// Where it starts to soften under load: heat deflection temperature at 0.45 MPa, °C
    /// (`None` for metals, which do not soften in a printed part's range).
    pub softening: Option<f64>,
    /// Glass transition, °C.
    pub glass: Option<f64>,
    /// Linear thermal expansion, 1e-6/K.
    pub expansion: f64,
    /// Thermal conductivity, W/(m·K).
    pub conductivity: f64,
    /// Specific heat, J/(kg·K).
    pub specific_heat: f64,
}

/// Materials with no row in the printed-material table: their typical properties here.
const OTHERS: &[Props] = &[
    Props { name: "HIPS", density: 1.04, e: 1.9, yield_mpa: 26.0, poisson: 0.35, softening: Some(85.0), glass: Some(100.0), expansion: 80.0, conductivity: 0.17, specific_heat: 1400.0 },
    Props { name: "Polycarbonate", density: 1.20, e: 2.3, yield_mpa: 60.0, poisson: 0.37, softening: Some(135.0), glass: Some(147.0), expansion: 68.0, conductivity: 0.20, specific_heat: 1200.0 },
    Props { name: "Polypropylene", density: 0.90, e: 1.3, yield_mpa: 30.0, poisson: 0.42, softening: Some(90.0), glass: None, expansion: 100.0, conductivity: 0.22, specific_heat: 1900.0 },
    Props { name: "Aluminium 6061", density: 2.70, e: 69.0, yield_mpa: 276.0, poisson: 0.33, softening: None, glass: None, expansion: 23.6, conductivity: 167.0, specific_heat: 896.0 },
    Props { name: "Steel", density: 7.85, e: 200.0, yield_mpa: 250.0, poisson: 0.29, softening: None, glass: None, expansion: 12.0, conductivity: 50.0, specific_heat: 490.0 },
    Props { name: "Stainless 304", density: 8.00, e: 193.0, yield_mpa: 215.0, poisson: 0.29, softening: None, glass: None, expansion: 17.3, conductivity: 16.2, specific_heat: 500.0 },
    Props { name: "Brass", density: 8.50, e: 100.0, yield_mpa: 200.0, poisson: 0.34, softening: None, glass: None, expansion: 20.0, conductivity: 120.0, specific_heat: 380.0 },
];

/// Every material with properties: the printed-material table's rows (`ploceus_sim::material`,
/// the one table: E and yield along the layers, softening = its heat deflection temperature),
/// then the others.
pub static PROPS: std::sync::LazyLock<Vec<Props>> = std::sync::LazyLock::new(|| {
    let mut v: Vec<Props> = ploceus_sim::material::MATERIALS
        .iter()
        .map(|m| Props {
            name: m.name,
            density: m.density,
            e: m.e_xy / 1000.0,
            yield_mpa: m.yield_xy,
            poisson: m.poisson,
            softening: Some(m.hdt),
            glass: Some(m.glass_transition),
            expansion: m.cte * 1e6,
            conductivity: m.thermal_conductivity,
            specific_heat: m.specific_heat,
        })
        .collect();
    v.extend(OTHERS.iter().map(|p| Props { ..*p }));
    v
});

/// The properties a material name stands for (any spelling `material::lookup` knows).
pub fn props(name: &str) -> Option<&'static Props> {
    let m = crate::material::lookup(name)?;
    PROPS.iter().find(|p| p.name == m.name)
}

/// The names a material value has, for fix lines.
pub const FIELDS: &[&str] = &["density", "E", "yield", "poisson", "softening", "glass_transition", "expansion", "conductivity", "specific_heat", "name"];

/// A material as a value: a record of its properties in internal units.
pub fn value(p: &Props) -> Value {
    let num = |v: f64, d: Dim| Value::Num(v, Some(d));
    let mut fields = vec![
        ("name".to_string(), Value::Str(p.name.to_string())),
        ("density".into(), num(p.density * 1e-9, Dim::DENSITY)),
        ("E".into(), num(p.e * 1000.0, Dim::PRESSURE)),
        ("yield".into(), num(p.yield_mpa, Dim::PRESSURE)),
        ("poisson".into(), num(p.poisson, Dim::NONE)),
        ("expansion".into(), num(p.expansion * 1e-6, Dim::PER_KELVIN)),
        // W/(m·K) = N/(s·K); J/(kg·K) = 1e6 mm²/(s²·K).
        ("conductivity".into(), num(p.conductivity, Dim::CONDUCTIVITY)),
        ("specific_heat".into(), num(p.specific_heat * 1e6, Dim::SPECIFIC_HEAT)),
    ];
    if let Some(t) = p.softening {
        fields.push(("softening".into(), num(t + ZERO_C, Dim::TEMPERATURE)));
    }
    if let Some(t) = p.glass {
        fields.push(("glass_transition".into(), num(t + ZERO_C, Dim::TEMPERATURE)));
    }
    Value::Record(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_material_with_props_is_a_known_material() {
        for p in PROPS.iter() {
            assert_eq!(crate::material::lookup(p.name).map(|m| m.name), Some(p.name));
            // The density agrees with the mass table.
            assert_eq!(crate::material::lookup(p.name).unwrap().density, p.density, "{}", p.name);
        }
        assert_eq!(props("petg").unwrap().name, "PETG");
        assert!(props("unobtainium").is_none());
    }
}

fn err(msg: String, fix: String, span: ploceus_lang::diag::Span) -> crate::Fail {
    crate::Fail::D(ploceus_lang::diag::Diag::error("E0314", msg, span).fix(fix))
}

/// `material(PETG)`.
pub(crate) fn named(name: &str, span: ploceus_lang::diag::Span) -> Result<Value, crate::Fail> {
    match props(name) {
        Some(p) => Ok(value(p)),
        None => {
            let known: Vec<&str> = PROPS.iter().map(|p| p.name).collect();
            let fix = match ploceus_lang::diag::suggest(name, known.iter().copied()) {
                Some(s) => format!("did you mean `{s}`?"),
                None => format!("Ploceus has the properties of {}", known.join(", ")),
            };
            Err(err(format!("Ploceus has no properties for the material `{name}`"), fix, span))
        }
    }
}

/// The material a part is made of: its own, else the printer's (`printer { material: … }`,
/// PLA when none is given).
pub(crate) fn part_material(p: &crate::PartModel, span: ploceus_lang::diag::Span) -> Result<Value, crate::Fail> {
    match &p.material {
        Some(m) => named(m, span),
        None => design_material(span),
    }
}

/// The design's material: the printer's.
pub(crate) fn design_material(span: ploceus_lang::diag::Span) -> Result<Value, crate::Fail> {
    named(&crate::printer::current().material, span)
}

/// Mass of a finished part in internal units (t), its material's name, and whether the
/// material was assumed (the part names none and the design gives no printer material).
pub(crate) fn mass(p: &crate::PartModel) -> Option<(f64, String, bool)> {
    let volume = p.mass_props()?.volume;
    let pr = crate::printer::current();
    let (name, assumed) = match &p.material {
        Some(m) => (m.clone(), false),
        None => (pr.material.clone(), !pr.given.contains(&"material")),
    };
    let m = crate::material::lookup(&name)?;
    Some((volume * m.density * 1e-9, m.name.to_string(), assumed))
}
