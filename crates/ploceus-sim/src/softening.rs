//! Will it soften? A part's highest temperature against its material's glass transition and
//! heat-deflection temperatures, with the margin, why, and which printable materials would
//! pass instead. Environments people put prints in (a parked car, near a heated bed, holding a
//! hot drink) are presets, so a check can say "in a car" instead of a number.
//!
//! What a material takes of heat comes from the one material table ([`crate::material`]).

use crate::material::{Class, Material, all};
use ploceus_geom::math::Math;

/// Thermal properties of a material, as thermal checks read them.
#[derive(Clone, Copy, Debug)]
pub struct ThermalMaterial {
    pub name: &'static str,
    /// Conductivity, W/(m·K).
    pub k: f64,
    /// Glass transition, °C (`None` for what has none: metals, wood).
    pub tg_c: Option<f64>,
    /// Heat-deflection temperature at 0.45 MPa and at 1.8 MPa, °C (`None` for what does not
    /// soften like a plastic).
    pub hdt_045_c: Option<f64>,
    pub hdt_18_c: Option<f64>,
    /// The highest it is used at, °C, for what has no heat-deflection temperature.
    pub serves_c: f64,
    /// Linear expansion, 1/K.
    pub cte: f64,
    /// Semi-crystalline (nylon, PP, TPU): stays usable above Tg, so heat deflection governs.
    pub semi_crystalline: bool,
    /// Young's modulus, MPa, and Poisson's ratio (for press fits).
    pub e_mpa: f64,
    pub poisson: f64,
    pub class: Class,
    /// Sold as filament.
    pub prints: bool,
}

/// The thermal side of a material.
pub fn thermal(m: &Material) -> ThermalMaterial {
    let soft = m.softens().is_some();
    ThermalMaterial {
        name: m.name,
        k: m.thermal_conductivity,
        tg_c: Some(m.glass_transition).filter(|t| t.is_finite()),
        hdt_045_c: soft.then_some(m.warm.0),
        hdt_18_c: soft.then_some(m.warm.1),
        serves_c: m.warm.1,
        cte: m.cte,
        semi_crystalline: m.semi_crystalline,
        e_mpa: m.e_xy,
        poisson: m.poisson,
        class: m.class,
        prints: m.prints,
    }
}

/// A material by name, any spelling the table knows (pla+, pa, pa12, aluminum, ...).
pub fn material(name: &str) -> Option<&'static ThermalMaterial> {
    static KNOWN: std::sync::LazyLock<Vec<ThermalMaterial>> = std::sync::LazyLock::new(|| all().map(thermal).collect());
    let m = crate::material::lookup(name)?;
    KNOWN.iter().find(|t| t.name == m.name)
}

/// How hard the hot part is loaded while hot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Load {
    /// Unloaded or only its own weight (a cover, a bezel).
    None,
    /// Light load, about 0.45 MPa (a clip, a cup holder holding a cup).
    Light,
    /// Heavy load, about 1.8 MPa (a bracket carrying a motor).
    Heavy,
    /// A known stress, MPa.
    Stress(f64),
}

/// The temperature the material starts to give way at, for that load, and what it is.
pub fn softening_limit(m: &ThermalMaterial, load: Load) -> Option<(f64, &'static str)> {
    let (Some(h045), Some(h18)) = (m.hdt_045_c, m.hdt_18_c) else { return m.serves_c.is_finite().then_some((m.serves_c, "highest temperature it is used at")) };
    let tg = m.tg_c.unwrap_or(h045);
    let stress = match load {
        Load::None => 0.0,
        Load::Light => 0.45,
        Load::Heavy => 1.8,
        Load::Stress(s) => s.max(0.0),
    };
    if stress <= 0.45 {
        if m.semi_crystalline {
            Some((h045, "heat-deflection temperature at 0.45 MPa"))
        } else if load == Load::None {
            // Printed amorphous parts carry frozen-in stress: they warp near Tg even unloaded.
            Some((tg, "glass transition"))
        } else {
            Some((h045.min(tg), "heat-deflection temperature at 0.45 MPa"))
        }
    } else if stress <= 1.8 {
        let f = (stress - 0.45) / (1.8 - 0.45);
        let t = h045 + f * (h18 - h045);
        Some((if m.semi_crystalline { t } else { t.min(tg) }, "heat-deflection temperature at that stress"))
    } else {
        Some((h18, "heat-deflection temperature at 1.8 MPa (the stress is higher: it gives way sooner)"))
    }
}

/// How stiff `m` still is at `temp_c`, of what it is in a 23 °C room; it is taken to be as much
/// weaker (it yields at about the same strain).
///
/// From its two heat-deflection temperatures, which say how stiff it is there: the test (ISO 75)
/// loads a bar to 1.8 or 0.45 MPa and warms it until its outside is strained 0.2%, so it has 900
/// and 225 MPa left at those two. Between room and the first it is taken to give way slowly at
/// first, and past the second as fast as between the two. A flexible one loses all of it evenly up
/// to its service temperature. (Metals: [`metal_keeps`].)
pub fn keeps(m: &ThermalMaterial, temp_c: f64) -> f64 {
    const ROOM: f64 = 23.0;
    const LEAST: f64 = 1e-3;
    let (Some(h045), Some(h18)) = (m.hdt_045_c, m.hdt_18_c) else { return 1.0 };
    if temp_c <= ROOM {
        return 1.0;
    }
    if m.e_mpa < FLEXIBLE_MPA {
        return (1.0 - (temp_c - ROOM) / (h045 - ROOM)).max(LEAST);
    }
    let (at18, at045) = ((900.0 / m.e_mpa).min(0.95), (225.0 / m.e_mpa).min(0.5));
    if temp_c <= h18 {
        let x = (temp_c - ROOM) / (h18 - ROOM);
        return 1.0 - (1.0 - at18) * x * x;
    }
    let x = (temp_c - h18) / (h045 - h18).max(1.0);
    (at18 * (at045 / at18).dpowf(x)).max(LEAST)
}

/// What metals keep of the stress they give at (0.2% proof) and of their stiffness, by °C: carbon steel and
/// stainless by EN 1993-1-2 (its 0.2% proof factors), wrought aluminium no higher than tests on 6061-T6,
/// 6063-T6 and 6082-T6 held warm for up to two hours (Maljaars, Literature study on aluminium structures
/// exposed to fire, figures 4.21 to 4.23). Past 150 °C it goes on losing for as long as it is warm: not known.
type Keeps = &'static [(f64, f64, f64)];
const MILD: Keeps = &[(20.0, 1.0, 1.0), (100.0, 1.0, 1.0), (200.0, 0.89, 0.9), (300.0, 0.78, 0.8), (400.0, 0.65, 0.7), (500.0, 0.53, 0.6), (600.0, 0.3, 0.31), (700.0, 0.13, 0.13)];
const STAINLESS: Keeps = &[(20.0, 1.0, 1.0), (100.0, 0.82, 0.96), (200.0, 0.68, 0.92), (300.0, 0.64, 0.88), (400.0, 0.6, 0.84), (500.0, 0.54, 0.8), (600.0, 0.49, 0.76), (700.0, 0.4, 0.71)];
const ALUMINIUM: Keeps = &[(20.0, 1.0, 1.0), (100.0, 0.87, 0.95), (150.0, 0.75, 0.91)];

fn metal_table(m: &Material) -> Option<Keeps> {
    let is = |of: &[&str]| of.iter().any(|w| m.name.contains(w));
    if is(&["S235", "S355", "DX51D"]) {
        Some(MILD)
    } else if is(&["Stainless 304", "Stainless 316"]) {
        Some(STAINLESS)
    } else if is(&["6061", "6063", "6082", "3003", "5052"]) {
        Some(ALUMINIUM)
    } else {
        None
    }
}

/// How warm a metal may be and it is still known what it takes, °C.
pub fn metal_known_to(m: &Material) -> f64 {
    metal_table(m).map_or(m.warm.1, |t| t[t.len() - 1].0)
}

/// How strong and how stiff a metal still is at `temp_c`, of what it is in a 20 °C room, or `None` where that
/// is not known: over what it is used at, with no table of its own.
pub fn metal_keeps(m: &Material, temp_c: f64) -> Option<(f64, f64)> {
    if temp_c > metal_known_to(m) {
        return None;
    }
    let Some(t) = metal_table(m) else { return Some((1.0, 1.0)) };
    let Some(k) = t.windows(2).find(|w| temp_c <= w[1].0) else { return Some((1.0, 1.0)) };
    let x = ((temp_c - k[0].0) / (k[1].0 - k[0].0)).max(0.0);
    Some((k[0].1 + x * (k[1].1 - k[0].1), k[0].2 + x * (k[1].2 - k[0].2)))
}

/// Where prints end up getting hot, with a representative temperature for the part.
#[derive(Clone, Copy, Debug)]
pub struct Environment {
    pub key: &'static str,
    pub temp_c: f64,
    pub what: &'static str,
}

pub const ENVIRONMENTS: &[Environment] = &[
    Environment { key: "room", temp_c: 25.0, what: "indoors at room temperature" },
    Environment { key: "sunny_window", temp_c: 50.0, what: "on a sunny windowsill" },
    Environment { key: "outdoor_sun", temp_c: 65.0, what: "outdoors in summer sun (dark surface)" },
    Environment { key: "car", temp_c: 70.0, what: "inside a parked car in summer (60–80 °C cabin)" },
    Environment { key: "car_dashboard", temp_c: 90.0, what: "on a car dashboard in summer sun" },
    Environment { key: "printer_enclosure", temp_c: 45.0, what: "inside a printer enclosure printing ABS" },
    Environment { key: "heated_bed", temp_c: 60.0, what: "touching a heated bed set for PLA (60 °C)" },
    Environment { key: "heated_bed_abs", temp_c: 100.0, what: "touching a heated bed set for ABS (100 °C)" },
    Environment { key: "hot_drink", temp_c: 85.0, what: "holding a freshly poured hot drink" },
    Environment { key: "dishwasher", temp_c: 70.0, what: "in a dishwasher's hot cycle" },
    Environment { key: "boiling_water", temp_c: 100.0, what: "in boiling water" },
    Environment { key: "engine_bay", temp_c: 110.0, what: "in a car's engine bay" },
];

pub fn environment(key: &str) -> Option<&'static Environment> {
    let k = key.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    ENVIRONMENTS.iter().find(|e| e.key == k)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Pass,
    /// Below the limit but inside the asked-for margin.
    Marginal,
    Fail,
}

#[derive(Clone, Debug)]
pub struct SofteningCheck {
    pub verdict: Verdict,
    pub temp_c: f64,
    pub limit_c: f64,
    /// `limit - temp`: negative when over.
    pub margin_c: f64,
    pub required_margin_c: f64,
    /// Printable materials that pass with the required margin, best margin first.
    pub alternatives: Vec<(&'static str, f64)>,
    /// One digest line.
    pub message: String,
}

/// How far over the highest it is used at a metal is weaker rather than lost, °C.
const METAL_ROOM: f64 = 100.0;

/// Below this modulus a material is a flexible (rubbery) one, MPa.
const FLEXIBLE_MPA: f64 = 200.0;

/// Check a part made of `m`, reaching `temp_c` at its hottest (`where_` says why, like "in a
/// parked car" or "at the motor mount"), under `load`, needing `margin_c` below the limit.
pub fn check(part: &str, m: &ThermalMaterial, temp_c: f64, where_: &str, load: Load, margin_c: f64) -> SofteningCheck {
    let Some((limit, what)) = softening_limit(m, load) else {
        return SofteningCheck {
            verdict: Verdict::Pass,
            temp_c,
            limit_c: f64::INFINITY,
            margin_c: f64::INFINITY,
            required_margin_c: margin_c,
            alternatives: Vec::new(),
            message: format!("`{part}` ({}) at {temp_c:.0} °C {where_}: PASS, it does not soften there", m.name),
        };
    };
    let margin = limit - temp_c;
    // (A metal does not give way at the highest it is used at: it is weaker from there on.)
    let weaker = m.class.is_metal() && margin < 0.0 && margin >= -METAL_ROOM;
    let verdict = if margin >= margin_c { Verdict::Pass } else if margin >= 0.0 || weaker { Verdict::Marginal } else { Verdict::Fail };
    let mut alternatives: Vec<(&'static str, f64, bool)> = all()
        .map(thermal)
        // Made the same way: another filament for a printed part, another stock for the rest.
        .filter(|a| a.name != m.name && if m.prints { a.prints } else { (a.class == m.class || a.class.is_metal() && m.class.is_metal()) && !a.prints })
        // (Hardened tool steel is for tools: it cannot be bent, welded or cut the usual way.)
        .filter(|a| !a.name.starts_with("Tool steel"))
        // Only like for like: a rigid part is never told to become a rubber (TPU), nor a
        // flexible one to become rigid.
        .filter(|a| (a.e_mpa < FLEXIBLE_MPA) == (m.e_mpa < FLEXIBLE_MPA))
        .filter_map(|a| softening_limit(&a, load).map(|(l, _)| (a.name, l - temp_c, a.class == Class::Metal && m.class != Class::Metal)))
        .filter(|x| x.1 >= margin_c)
        .collect();
    // The least change first: just enough margin (common metals before bronze, cast iron and titanium).
    alternatives.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.total_cmp(&b.1)));
    let alternatives: Vec<(&'static str, f64)> = alternatives.into_iter().map(|x| (x.0, x.1)).collect();
    let alts = if alternatives.is_empty() {
        format!("No {} in the table has that margin: keep it cooler (vents, a heat shield, move the source){}", if m.prints { "printable material" } else { "material like it" }, if m.class.is_metal() { "" } else { " or use metal" })
    } else {
        format!("Materials with {margin_c:.0} °C margin: {}", alternatives.iter().take(4).map(|(n, mg)| format!("{n} ({mg:.0} °C)")).collect::<Vec<_>>().join(", "))
    };
    let load_word = match load {
        Load::None => "unloaded".to_string(),
        Load::Light => "lightly loaded".to_string(),
        Load::Heavy => "heavily loaded".to_string(),
        Load::Stress(s) => format!("at {s} MPa"),
    };
    let message = match verdict {
        Verdict::Pass => format!("`{part}` ({}, {load_word}) at {temp_c:.0} °C {where_}: PASS, {margin:.0} °C below its {what} ({limit:.0} °C)", m.name),
        Verdict::Marginal if m.class.is_metal() => format!(
            "`{part}` ({}, {load_word}) at {temp_c:.0} °C {where_}: MARGINAL, {}; it is weaker as it gets hotter, so leave room in its strength. {alts}",
            m.name,
            if weaker { format!("{:.0} °C over the highest it is used at in full strength ({limit:.0} °C)", -margin) } else { format!("only {margin:.0} °C under the highest it is used at in full strength ({limit:.0} °C)") }
        ),
        Verdict::Marginal => format!(
            "`{part}` ({}, {load_word}) at {temp_c:.0} °C {where_}: MARGINAL, only {} °C below its {what} ({limit:.0} °C), {margin_c:.0} °C asked; it will creep and may warp over time. {alts}",
            m.name,
            if margin.round() == margin_c.round() { format!("{:.1}", (margin * 10.0).floor() / 10.0) } else { format!("{margin:.0}") }
        ),
        Verdict::Fail => format!(
            "`{part}` ({}, {load_word}) at {temp_c:.0} °C {where_}: FAIL, {:.0} °C over its {what} ({limit:.0} °C); it {}. {alts}",
            m.name,
            -margin,
            if m.hdt_045_c.is_none() { "loses its strength" } else if load == Load::None { "softens and warps out of shape" } else { "softens and sags under its load" }
        ),
    };
    SofteningCheck { verdict, temp_c, limit_c: limit, margin_c: margin, required_margin_c: margin_c, alternatives, message }
}

/// The same check with an environment preset: the part sits at the environment's
/// temperature plus `rise_c` from its own heat (0 for a passive part).
pub fn check_in(part: &str, m: &ThermalMaterial, env: &Environment, rise_c: f64, load: Load, margin_c: f64) -> SofteningCheck {
    let where_ = if rise_c > 0.05 { format!("{} plus {rise_c:.0} °C of its own heat", env.what) } else { env.what.to_string() };
    check(part, m, env.temp_c + rise_c, &where_, load, margin_c)
}

/// Every part of a heat solve against its material (`materials[i]` for part `i`), at its own
/// hottest point.
pub fn check_solved(r: &crate::thermal::ThermalResult, materials: &[&ThermalMaterial], load: Load, margin_c: f64) -> Vec<SofteningCheck> {
    r.parts
        .iter()
        .zip(materials)
        .map(|(p, m)| check(&p.name, m, p.max_c, &format!("at its hottest, {} mm", crate::solidmesh::fmt_point(p.at)), load, margin_c))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pla_in_a_car_fails_and_names_better_materials() {
        let pla = material("pla+").unwrap();
        let c = check_in("phone_mount", pla, environment("car").unwrap(), 0.0, Load::None, 10.0);
        assert_eq!(c.verdict, Verdict::Fail);
        assert_eq!(c.margin_c, -10.0);
        assert!(c.message.contains("FAIL, 10 °C over its glass transition (60 °C)"), "{}", c.message);
        // PETG (just), ASA, ABS and PC pass a parked car with 10 °C to spare; PLA-CF does not.
        let names: Vec<_> = c.alternatives.iter().map(|a| a.0).collect();
        assert!(names.contains(&"ASA") && names.contains(&"ABS") && names.contains(&"Polycarbonate"), "{names:?}");
        assert!(!names.contains(&"PLA-CF") && names[0] == "PETG");
    }

    #[test]
    fn hdt_follows_load_and_semicrystalline_uses_hdt() {
        let petg = material("PETG").unwrap();
        assert_eq!(softening_limit(petg, Load::None).unwrap().0, 80.0);
        assert_eq!(softening_limit(petg, Load::Light).unwrap().0, 70.0);
        assert_eq!(softening_limit(petg, Load::Heavy).unwrap().0, 64.0);
        let mid = softening_limit(petg, Load::Stress(1.125)).unwrap().0;
        assert!((mid - 67.0).abs() < 1e-9);
        // Nylon is past Tg at room temperature and still fine: HDT governs.
        let ny = material("PA12").unwrap();
        assert_eq!(softening_limit(ny, Load::None).unwrap().0, 140.0);
        let c = check("bushing", ny, 85.0, "holding a hot drink", Load::Light, 10.0);
        assert_eq!(c.verdict, Verdict::Pass);
    }

    #[test]
    fn marginal_and_metal() {
        let petg = material("petg").unwrap();
        let c = check_in("cup", petg, environment("dishwasher").unwrap(), 0.0, Load::None, 15.0);
        assert_eq!(c.verdict, Verdict::Marginal);
        assert!(c.message.contains("MARGINAL, only 10 °C"), "{}", c.message);
        let al = material("aluminum").unwrap();
        assert_eq!(check("bracket", al, 60.0, "near the hotend", Load::Heavy, 10.0).verdict, Verdict::Pass);
        // Hotter it is weaker, not soft; and well past that it is lost.
        let c = check("bracket", al, 150.0, "near the hotend", Load::Heavy, 10.0);
        assert_eq!(c.verdict, Verdict::Marginal);
        assert!(c.message.contains("70 °C over the highest") && c.message.contains("Stainless"), "{}", c.message);
        assert_eq!(check("bracket", al, 400.0, "in a fire", Load::Heavy, 10.0).verdict, Verdict::Fail);
    }

    #[test]
    fn it_gives_way_by_its_heat_deflection_temperatures() {
        for m in &all().map(thermal).collect::<Vec<_>>() {
            let at = |t: f64| keeps(m, t);
            assert_eq!(at(20.0), 1.0, "{}", m.name);
            assert!((0..200).all(|t| at(t as f64 + 1.0) <= at(t as f64) + 1e-12), "{}", m.name);
            if let (Some(a), Some(b)) = (m.hdt_18_c, m.hdt_045_c) && m.e_mpa > 1000.0 {
                assert!((at(a) * m.e_mpa - 900.0).abs() < 60.0 && (at(b) * m.e_mpa - 225.0).abs() < 1.0, "{} {} {}", m.name, at(a), at(b));
            }
        }
        assert_eq!(keeps(material("steel").unwrap(), 150.0), 1.0);
        let pla = material("PLA").unwrap();
        assert!(keeps(pla, 40.0) > 0.7 && keeps(pla, 65.0) < 0.01, "{} {}", keeps(pla, 40.0), keeps(pla, 65.0));
    }
}
