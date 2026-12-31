//! The materials that are not printed: metals, stock and moulded plastics, wood, composites,
//! rubber, glass and porcelain. Printed plastics are in [`crate::material`], with the type itself.
//!
//! Every number is a typical value for the named grade and temper at room temperature (a structural
//! steel's yield is the least its standard allows), and each row's `sources` say where its numbers
//! come from; `docs/material-sources.md` has the pages themselves, and where they disagree. Not
//! design allowables: a real part of a real batch is checked against its own certificate.
//!
//! **Fatigue.** A published fatigue strength is for a small polished bar. A part is cut, sawn or
//! cast, so a metal's is lowered for a machined face by Shigley's surface factor, `4.51 ·
//! Sut^-0.265`, and the curve runs from there up to 0.9 of the strength at a thousand cycles
//! ([`SnCurve::through`]). Aluminium and magnesium fall faster than that at first, and follow what
//! was measured of them pulled to and fro (MIL-HDBK-5J), and so do stainless 304 and 316, which give
//! long before they break. A steel keeps what it was tested to; the rest lose more for ever. Where
//! only a stronger temper was tested, the row takes the same share of its own strength.
//!
//! **Heat.** Metals, wood and most composites have no heat-deflection temperature: `warm` is the
//! highest they are commonly used at, loaded, for a long time.
//!
//! **Creep.** A plastic's comes from its published stiffness after 1000 hours, with the time
//! exponent and loss of strength the printed plastics share. Wood's comes from Eurocode 5 (`kdef`
//! indoors, over 50 years) and what holds ten years (about 60 % of the strength).
//!
//! **Glass** does not sag, but small cracks grow while it is loaded: over fifty years it holds
//! about a third of what it holds for a minute. Toughened glass keeps the part of its strength that
//! toughening gave it: with 124 of its 165 MPa kept and the rest fading as window glass does, it
//! holds 84 % after fifty years, which the same rule gives with an exponent of 98 (within 2 %
//! between).
//!
//! **Friction** of metals, and of what has no figure in its row, is taken as 0.4: low for dry
//! metal, so a joint that relies on it is judged on the safe side. A plastic's is against steel.
//!
//! **Rubber** has no yield: its `yield_xy` is the stress at 35 % stretch, as far as it is commonly
//! worked, and its stiffness follows from its hardness (Gent). Both are for small stretches.

use crate::material::{Class, CreepLaw, Grain, Made, Material, SnCurve};
use ploceus_geom::math::Math;
use std::sync::LazyLock;

/// A row with nothing in it but what every material of its kind has.
pub fn blank(class: Class) -> Material {
    Material {
        name: "",
        aliases: &[],
        density: f64::NAN,
        e_xy: f64::NAN,
        e_z: f64::NAN,
        poisson: match class {
            Class::Rubber => 0.48,
            Class::Ceramic => 0.22,
            Class::Plastic => 0.38,
            _ => 0.30,
        },
        tensile_xy: f64::NAN,
        tensile_z: f64::NAN,
        yield_xy: f64::NAN,
        elongation_xy: 0.02,
        elongation_z: 0.02,
        glass_transition: f64::INFINITY,
        hdt: f64::INFINITY,
        softening: f64::INFINITY,
        thermal_conductivity: f64::NAN,
        specific_heat: f64::NAN,
        cte: f64::NAN,
        fatigue: None,
        creep: None,
        friction: if class == Class::Rubber { 0.8 } else { 0.4 },
        strain_single: 0.0,
        strain_repeated: 0.0,
        sources: "",
        class,
        made: Made::Machined,
        grain: Grain::Even,
        g_z: None,
        shear_z: None,
        g_plane: None,
        shear_plane: None,
        poisson_z: None,
        warm: (f64::INFINITY, f64::INFINITY),
        semi_crystalline: false,
        wear: None,
        brittle: false,
        prints: false,
        solid: None,
        bend: None,
        neutral: None,
        creeps_cold: false,
        emissivity: None,
    }
}

/// Fill in what follows from the rest of a row: an even material is the same every way, and how
/// far it bends follows from what it takes. `anew`: work the strains out again.
pub fn finish(m: &mut Material, anew: bool) {
    if m.grain == Grain::Even {
        (m.e_z, m.tensile_z, m.elongation_z) = (m.e_xy, m.tensile_xy, m.elongation_xy);
    }
    let (e, y) = if m.grain == Grain::Along { (m.e_z, m.tensile_z) } else { (m.e_xy, m.yield_xy) };
    if m.strain_single == 0.0 || anew {
        // It springs back: the strain it yields at.
        m.strain_single = y / e;
    }
    if m.strain_repeated == 0.0 || anew {
        // What it takes a million times, or half of that strain where nothing says.
        m.strain_repeated = m.fatigue.map_or(0.5 * y, |f| f.at(1e6).min(y)) / e;
    }
}

/// A metal's fatigue from its published strength `at` so many cycles (polished), for a machined
/// face. `keeps`: it loses no more past those cycles.
fn cut(tensile: f64, at: f64, cycles: f64, keeps: bool) -> Option<SnCurve> {
    let face = crate::material::machined(tensile);
    Some(SnCurve::through(tensile, at * face, cycles, keeps.then_some(cycles)))
}

pub static STOCK: LazyLock<Vec<Material>> = LazyLock::new(|| {
    let mut v = rows();
    v.iter_mut().for_each(|m| finish(m, false));
    v
});

/// What an aluminium bears pulled to and fro along its length, of what the data sheets give it at 5e8 loads. That is
/// for a bar bent as it turns, and with a line from there up to its strength 6061 had 5 to 20% more than the 55 bars
/// of MIL-HDBK-5J that were pulled; with this it has what they had. For the alloys that book has no curve of.
const PULLED: f64 = 0.75;

/// A metal's fatigue as measured on smooth bars and sheets pulled to and fro: `at` so many cycles (polished), and as
/// one over `n` of the cycles. For a machined face. `keeps`: it loses no more past those cycles.
fn pulled(tensile: f64, at: f64, cycles: f64, n: f64, keeps: bool) -> Option<SnCurve> {
    let face = crate::material::machined(tensile);
    Some(SnCurve { sf: at * face * (2.0 * cycles).dpowf(1.0 / n), b: -1.0 / n, knee: keeps.then_some(cycles), peak: false })
}

/// A plastic's fatigue: as published, with nothing off for a machined face.
fn flexed(tensile: f64, at: f64, cycles: f64) -> Option<SnCurve> {
    Some(SnCurve::through(tensile, at, cycles, None))
}

/// Creep from the stiffness left after 1000 hours.
fn sags(e: f64, after: f64, tensile: f64) -> Option<CreepLaw> {
    Some(CreepLaw { a: (e / after - 1.0) / 1000f64.dpowf(0.25), n: 0.25, sigma_n: 0.4 * tensile, rupture_k: 0.07, cracks: None })
}

/// Wood's creep: `kdef` more over fifty years, and 60 % of its strength for ten.
fn settles(kdef: f64, strong: f64) -> Option<CreepLaw> {
    Some(CreepLaw { a: kdef / 438_000f64.dpowf(0.25), n: 0.25, sigma_n: strong, rupture_k: 0.0576, cracks: None })
}

/// Glass does not creep, but a load left on it breaks it in time ([`CreepLaw::cracks`]).
fn cracks(n: f64, sure: f64) -> Option<CreepLaw> {
    Some(CreepLaw { a: 0.0, n: 1.0, sigma_n: f64::INFINITY, rupture_k: 0.0, cracks: Some((n, sure)) })
}

#[rustfmt::skip]
fn rows() -> Vec<Material> {
    vec![
        // Aluminium
        Material {
            name: "Aluminium 6061-T6",
            aliases: &["aluminium", "aluminum", "al", "alu", "al6061", "6061", "6061t6", "aluminium6061", "aluminum6061"],
            density: 2.7, e_xy: 68900.0, poisson: 0.33, yield_xy: 276.0, tensile_xy: 310.0, elongation_xy: 0.12,
            thermal_conductivity: 167.0, specific_heat: 896.0, cte: 23.6e-6, fatigue: pulled(310.0, 138.0, 1e6, 9.84, false), warm: (80.0, 80.0), bend: Some(2.5),
            sources: "ASM; fatigue MIL-HDBK-5J, figure 3.6.2.2.8; bend United Aluminum (3.2 mm sheet); 80 °C: Eurocode 9 takes a tenth off aluminium by 100 °C (Metals 2017, 7, 126)",
            ..blank(Class::Aluminium)
        },
        Material {
            name: "Aluminium 6063-T5",
            aliases: &["al6063", "6063", "6063t5", "aluminium6063", "aluminum6063"],
            density: 2.7, e_xy: 68900.0, poisson: 0.33, yield_xy: 145.0, tensile_xy: 186.0, elongation_xy: 0.12,
            thermal_conductivity: 209.0, specific_heat: 900.0, cte: 23.4e-6, fatigue: cut(186.0, PULLED * 69.0, 5e8, false), warm: (80.0, 80.0),
            sources: "ASM; 80 °C: Eurocode 9 takes a tenth off aluminium by 100 °C (Metals 2017, 7, 126)",
            ..blank(Class::Aluminium)
        },
        Material {
            name: "Aluminium 6082-T6",
            aliases: &["al6082", "6082", "6082t6", "aluminium6082", "aluminum6082"],
            density: 2.71, e_xy: 70000.0, poisson: 0.33, yield_xy: 305.0, tensile_xy: 331.0, elongation_xy: 0.08,
            thermal_conductivity: 172.0, specific_heat: 897.0, cte: 23.1e-6, fatigue: cut(331.0, PULLED * 103.0, 1e9, false), warm: (80.0, 80.0), bend: Some(3.5),
            sources: "strength the mean of some 6,000 extrusions (Appl. Sci. 2021, 11, 4485; the standard asks for 250 and 290, and plates hold about 265); the rest Hydro; fatigue Metals 2025, 15(2), 127; bend EN 485-2; 80 °C: Eurocode 9 takes a tenth off aluminium by 100 °C (Metals 2017, 7, 126)",
            ..blank(Class::Aluminium)
        },
        Material {
            name: "Aluminium 3003-H14",
            aliases: &["al3003", "3003", "3003h14", "aluminium3003", "aluminum3003"],
            density: 2.73, e_xy: 68900.0, poisson: 0.33, yield_xy: 145.0, tensile_xy: 150.0, elongation_xy: 0.08,
            thermal_conductivity: 159.0, specific_heat: 893.0, cte: 23.2e-6, fatigue: cut(150.0, PULLED * 62.1, 5e8, false), warm: (80.0, 80.0), bend: Some(1.0),
            made: Made::Sheet,
            sources: "Clinton Aluminum (typical values of the Aluminum Association); bend Atlas Steels; 80 °C: Eurocode 9 takes a tenth off aluminium by 100 °C (Metals 2017, 7, 126)",
            ..blank(Class::Aluminium)
        },
        Material {
            name: "Aluminium 5052-H32",
            aliases: &["al5052", "5052", "5052h32", "aluminium5052", "aluminum5052"],
            density: 2.68, e_xy: 70300.0, poisson: 0.33, yield_xy: 193.0, tensile_xy: 228.0, elongation_xy: 0.12,
            thermal_conductivity: 138.0, specific_heat: 880.0, cte: 23.8e-6, fatigue: cut(228.0, PULLED * 117.0, 5e8, false), warm: (80.0, 80.0), bend: Some(1.5),
            made: Made::Sheet,
            sources: "ASM; bend United Aluminum (3.2 mm sheet); 80 °C: Eurocode 9 takes a tenth off aluminium by 100 °C (Metals 2017, 7, 126)",
            ..blank(Class::Aluminium)
        },
        Material {
            name: "Aluminium 7075-T6",
            aliases: &["al7075", "7075", "7075t6", "aluminium7075", "aluminum7075"],
            density: 2.81, e_xy: 71700.0, poisson: 0.33, yield_xy: 503.0, tensile_xy: 572.0, elongation_xy: 0.11,
            thermal_conductivity: 130.0, specific_heat: 960.0, cte: 23.6e-6, fatigue: pulled(572.0, 213.0, 1e6, 9.6, false), warm: (80.0, 80.0), bend: Some(6.0),
            sources: "ASM; fatigue MIL-HDBK-5J, figure 3.7.6.1.8(a); bend United Aluminum (3.2 mm sheet); 80 °C: Eurocode 9 takes a tenth off aluminium by 100 °C (Metals 2017, 7, 126)",
            ..blank(Class::Aluminium)
        },
        Material {
            name: "Aluminium 2024-T3",
            aliases: &["al2024", "2024", "2024t3", "aluminium2024", "aluminum2024"],
            density: 2.78, e_xy: 73100.0, poisson: 0.33, yield_xy: 345.0, tensile_xy: 483.0, elongation_xy: 0.18,
            thermal_conductivity: 121.0, specific_heat: 875.0, cte: 23.2e-6, fatigue: pulled(483.0, 164.0, 1e6, 7.2, false), warm: (80.0, 80.0), bend: Some(5.0),
            sources: "ASM; fatigue MIL-HDBK-5J, figure 3.2.3.1.8(e); bend United Aluminum (3.2 mm sheet); 80 °C: Eurocode 9 takes a tenth off aluminium by 100 °C (Metals 2017, 7, 126)",
            ..blank(Class::Aluminium)
        },
        Material {
            name: "Aluminium A356-T6 (cast)",
            aliases: &["a356", "al356", "a356t6", "356", "castaluminium", "castaluminum"],
            density: 2.67, e_xy: 72400.0, poisson: 0.33, yield_xy: 165.0, tensile_xy: 234.0, elongation_xy: 0.035,
            thermal_conductivity: 152.0, specific_heat: 963.0, cte: 21.5e-6, fatigue: pulled(234.0, 78.0, 1e6, 8.0, false), warm: (100.0, 100.0), made: Made::Cast,
            sources: "MatWeb (sand cast); conductivity MIL-HDBK-5J; expansion Xometry; fatigue the weakest of the castings pulled to and fro by Schaefer, Odegard and Bai; 100 °C Rio Tinto, foundry alloys",
            ..blank(Class::Aluminium)
        },
        Material {
            name: "Aluminium A380 (die cast)",
            aliases: &["a380", "al380", "380", "diecastaluminium", "diecastaluminum"],
            density: 2.71, e_xy: 71000.0, poisson: 0.33, yield_xy: 159.0, tensile_xy: 324.0, elongation_xy: 0.035,
            thermal_conductivity: 96.0, specific_heat: 963.0, cte: 21.8e-6, fatigue: cut(324.0, PULLED * 138.0, 5e8, false), warm: (100.0, 100.0), made: Made::Cast,
            sources: "Dynacast and NADCA; stretch and 100 °C Rio Tinto, foundry alloys; conductivity Chicago White Metal; stiffness Xometry; fatigue OSTI 751030; Poisson as aluminium's",
            ..blank(Class::Aluminium)
        },
        // Steel
        Material {
            name: "Steel S235",
            aliases: &["steel", "s235", "s235jr", "a36", "mildsteel", "carbonsteel", "structuralsteel"],
            density: 7.85, e_xy: 210000.0, poisson: 0.3, yield_xy: 235.0, tensile_xy: 420.0, elongation_xy: 0.26,
            thermal_conductivity: 54.0, specific_heat: 461.0, cte: 11.1e-6, fatigue: cut(420.0, 160.0, 1e7, true), warm: (150.0, 150.0), bend: Some(1.5),
            sources: "thyssenkrupp S235J (EN 10025-2; its least yield); strength the mean of 6,055 tests, J. Constr. Steel Res. 60 (2004) 795; fatigue Materials 2023, 16(2), 884, by its share of the strength; bend AISI RP98-1 (A36 plate); 150 °C: MIL-HDBK-5J 2.2, long exposure above that embrittles carbon steel",
            ..blank(Class::Steel)
        },
        Material {
            name: "Steel S355",
            aliases: &["s355", "s355jr", "a572"],
            density: 7.85, e_xy: 210000.0, poisson: 0.3, yield_xy: 355.0, tensile_xy: 565.0, elongation_xy: 0.22,
            thermal_conductivity: 54.0, specific_heat: 461.0, cte: 11.5e-6, fatigue: cut(565.0, 240.0, 2e7, true), warm: (150.0, 150.0), bend: Some(1.7),
            sources: "thyssenkrupp S355J (EN 10025-2; its least yield); strength the mean of 1,089 tests, J. Constr. Steel Res. 60 (2004) 795; fatigue Strain 61 (2025) e70003; bend EN 10025-2 via Kalmar; 150 °C: MIL-HDBK-5J 2.2, long exposure above that embrittles carbon steel",
            ..blank(Class::Steel)
        },
        Material {
            name: "Steel 1018 (cold drawn)",
            aliases: &["1018", "aisi1018", "c15", "lowcarbonsteel"],
            density: 7.87, e_xy: 200000.0, poisson: 0.29, yield_xy: 370.0, tensile_xy: 440.0, elongation_xy: 0.15,
            thermal_conductivity: 51.9, specific_heat: 486.0, cte: 12e-6, fatigue: cut(440.0, 185.0, 1e7, true), warm: (150.0, 150.0), bend: Some(1.5),
            sources: "MatWeb; expansion Abrams; fatigue of C15E+C, Materials 2023, 16(2), 884, by its share of the strength; bend AISI RP98-1 (A36 plate); 150 °C: MIL-HDBK-5J 2.2, long exposure above that embrittles carbon steel",
            ..blank(Class::Steel)
        },
        Material {
            name: "Steel 1045 (cold drawn)",
            aliases: &["1045", "aisi1045", "c45", "mediumcarbonsteel"],
            density: 7.85, e_xy: 200000.0, poisson: 0.29, yield_xy: 510.0, tensile_xy: 627.0, elongation_xy: 0.08,
            thermal_conductivity: 44.9, specific_heat: 486.0, cte: 12.5e-6, fatigue: cut(627.0, 286.0, 1e7, true), warm: (150.0, 150.0),
            sources: "voestalpine and Alro; thermal Abrams; Poisson AZoM; fatigue UPB Sci. Bull., by its share of the strength; 150 °C: MIL-HDBK-5J 2.2, long exposure above that embrittles carbon steel",
            ..blank(Class::Steel)
        },
        Material {
            name: "Steel 4140 (pre-hardened)",
            aliases: &["4140", "aisi4140", "42crmo4", "chromoly", "alloysteel"],
            density: 7.85, e_xy: 210000.0, poisson: 0.29, yield_xy: 850.0, tensile_xy: 1000.0, elongation_xy: 0.12,
            thermal_conductivity: 42.6, specific_heat: 470.0, cte: 11.6e-6, fatigue: pulled(1000.0, 542.0, 9.3e5, 27.0, true), warm: (150.0, 150.0),
            sources: "hardened and tempered, 269 to 331 HB: the middle of voestalpine's 930 to 1080 MPa, yield by what was measured at that strength (0.83 to 0.89 of it; voestalpine promises 740); thermal Swiss Steel 42CrMoS4; fatigue the mean of the same steel (SCM440) tempered at 600 °C and pulled to and fro, NRIM Special Report 93-02, by its share of the strength; 150 °C MIL-HDBK-5J Fig 2.3.1.1.1",
            ..blank(Class::Steel)
        },
        Material {
            name: "Spring steel 1095",
            aliases: &["springsteel", "1095", "c100s", "bluespringsteel", "ck101"],
            density: 7.85, e_xy: 210000.0, poisson: 0.29, yield_xy: 1450.0, tensile_xy: 1600.0, elongation_xy: 0.05,
            thermal_conductivity: 49.0, specific_heat: 461.0, cte: 10.4e-6, fatigue: cut(1600.0, 700.0, 1e6, true), warm: (120.0, 120.0), made: Made::Cut,
            sources: "Alleima 20C strip over 1 mm; stiffness Matthey Ck75; stretch taken as 0.05; fatigue Shigley (700 MPa for a steel over 1400 MPa); 120 °C Coiling Technologies",
            ..blank(Class::Steel)
        },
        Material {
            name: "Tool steel O1 (60 HRC)",
            aliases: &["o1", "toolsteel", "toolsteelo1", "o1toolsteel", "1.2510", "silversteel", "drillrod"],
            density: 7.8, e_xy: 190000.0, poisson: 0.29, yield_xy: 1900.0, tensile_xy: 1900.0, elongation_xy: 0.01,
            thermal_conductivity: 32.0, specific_heat: 460.0, cte: 11.7e-6, fatigue: cut(1900.0, 470.0, 1e7, false), warm: (200.0, 200.0), brittle: true,
            sources: "Uddeholm Arne, hardened to 60 HRC; 200 °C its temper; nobody publishes how hard it can be pulled or how it tires, so both are taken as D2's across the bar, which has coarser carbides. Squeezed it takes 2150 MPa",
            ..blank(Class::Steel)
        },
        Material {
            name: "Tool steel A2 (60 HRC)",
            aliases: &["toolsteela2", "a2toolsteel", "a2steel", "1.2363"],
            density: 7.75, e_xy: 190000.0, poisson: 0.29, yield_xy: 1900.0, tensile_xy: 1900.0, elongation_xy: 0.01,
            thermal_conductivity: 26.0, specific_heat: 460.0, cte: 11.6e-6, fatigue: cut(1900.0, 470.0, 1e7, false), warm: (200.0, 200.0), brittle: true,
            sources: "Uddeholm Rigor, hardened to 60 HRC; 200 °C its temper; nobody publishes how hard it can be pulled or how it tires, so both are taken as D2's across the bar, which has coarser carbides. Squeezed it takes 2150 MPa",
            ..blank(Class::Steel)
        },
        Material {
            name: "Tool steel D2 (60 HRC)",
            aliases: &["d2", "toolsteeld2", "d2toolsteel", "1.2379"],
            density: 7.7, e_xy: 210000.0, poisson: 0.29, yield_xy: 1900.0, tensile_xy: 1900.0, elongation_xy: 0.009,
            thermal_conductivity: 20.0, specific_heat: 460.0, cte: 12.3e-6, fatigue: cut(1900.0, 470.0, 1e7, false), warm: (225.0, 225.0), brittle: true,
            sources: "Uddeholm Sverker 21, hardened to 60 HRC; strength in bending and fatigue Sohar 2008, across the bar, the weaker way (at 58 HRC it takes 3600 MPa along it); 225 °C its temper. Squeezed it takes 2150 MPa",
            ..blank(Class::Steel)
        },
        Material {
            name: "Galvanised steel DX51D",
            aliases: &["galvanisedsteel", "galvanizedsteel", "galvanised", "galvanized", "dx51d", "galv", "galvanisedsheet"],
            density: 7.85, e_xy: 210000.0, poisson: 0.3, yield_xy: 140.0, tensile_xy: 270.0, elongation_xy: 0.22,
            thermal_conductivity: 54.0, specific_heat: 461.0, cte: 11.1e-6, fatigue: cut(270.0, 103.0, 1e7, true), warm: (200.0, 200.0), bend: Some(1.0),
            made: Made::Sheet,
            sources: "ArcelorMittal E20 (EN 10346, least strength); none guarantees its yield, taken as DX52D's least, a softer grade (thyssenkrupp); thermal, fatigue share and bend as S235; 200 °C American Galvanizers Association",
            ..blank(Class::Steel)
        },
        // Stainless steel
        Material {
            name: "Stainless 304",
            aliases: &["stainless", "stainlesssteel", "ss", "ss304", "304", "304l", "stainless304", "inox", "a2", "1.4301"],
            density: 8.0, e_xy: 193000.0, poisson: 0.29, yield_xy: 215.0, tensile_xy: 505.0, elongation_xy: 0.7,
            thermal_conductivity: 16.2, specific_heat: 500.0, cte: 17e-6, fatigue: pulled(505.0, 172.0, 1e7, 24.0, true), warm: (425.0, 425.0), bend: Some(0.5),
            sources: "ASM (annealed); expansion ASM and Cleveland-Cliffs; fatigue NASA TN D-7532, a bar of 572 MPa, brought down to this strength; bend Aperam; 425 °C thyssenkrupp. Its yield is a quarter less at 100 °C",
            ..blank(Class::Stainless)
        },
        Material {
            name: "Stainless 316",
            aliases: &["ss316", "316", "316l", "stainless316", "a4", "marinestainless", "1.4401"],
            density: 8.0, e_xy: 193000.0, poisson: 0.3, yield_xy: 290.0, tensile_xy: 580.0, elongation_xy: 0.5,
            thermal_conductivity: 16.3, specific_heat: 500.0, cte: 16e-6, fatigue: pulled(580.0, 184.0, 1e7, 14.0, true), warm: (425.0, 425.0), bend: Some(0.5),
            sources: "ASTM A240 and ASM (annealed); fatigue Materials Transactions 47 (2006) 409, pulled and pushed, 1e7, and at fewer loads Jacquelin, Hourlier and Pineau; bend Aperam; 425 °C as 304. Its yield is a fifth less at 100 °C",
            ..blank(Class::Stainless)
        },
        Material {
            name: "Stainless 17-4 PH (H900)",
            aliases: &["174ph", "17-4", "174", "stainless174", "630", "ss630"],
            density: 7.8, e_xy: 197000.0, poisson: 0.272, yield_xy: 1275.0, tensile_xy: 1379.0, elongation_xy: 0.09,
            thermal_conductivity: 17.8, specific_heat: 460.0, cte: 10.8e-6, fatigue: cut(1379.0, 655.0, 1e7, true), warm: (100.0, 100.0),
            sources: "Cleveland-Cliffs; conductivity ATI; fatigue Boeing 1968 via Waterloo; 100 °C MIL-HDBK-5J Fig 2.6.9.1.2 (the mill says 316 °C, a quarter weaker)",
            ..blank(Class::Stainless)
        },
        Material {
            name: "Stainless 430",
            aliases: &["ss430", "430", "stainless430", "ferriticstainless"],
            density: 7.7, e_xy: 200000.0, poisson: 0.29, yield_xy: 310.0, tensile_xy: 483.0, elongation_xy: 0.28,
            thermal_conductivity: 23.9, specific_heat: 460.0, cte: 10.4e-6, fatigue: pulled(483.0, 293.0, 3.3e6, 55.0, true), warm: (340.0, 340.0), bend: Some(0.5),
            sources: "Cleveland-Cliffs (annealed); conductivity ATI; fatigue the mean of nine batches pulled to and fro, NRIM Special Report 93-02, by its share of the strength; bend Aperam; 340 °C Austral Wright",
            ..blank(Class::Stainless)
        },
        // Other metals
        Material {
            name: "Brass C360",
            aliases: &["brass", "c360", "c36000", "freecuttingbrass", "360"],
            density: 8.49, e_xy: 97000.0, poisson: 0.31, yield_xy: 310.0, tensile_xy: 386.0, elongation_xy: 0.2,
            thermal_conductivity: 115.0, specific_heat: 380.0, cte: 20.5e-6, fatigue: cut(386.0, 138.0, 1e8, false), warm: (66.0, 66.0),
            sources: "National Bronze and Protolabs (half hard; a bar over 25 mm yields at 170 MPa); fatigue the copper trade's 1e8-cycle figure; 66 °C the US rule for ships' pipework, 46 CFR 56.60-2, the only limit found",
            ..blank(Class::Metal)
        },
        Material {
            name: "Phosphor bronze C510",
            aliases: &["phosphorbronze", "c510", "c51000", "springbronze"],
            density: 8.85, e_xy: 117000.0, poisson: 0.34, yield_xy: 372.0, tensile_xy: 455.0, elongation_xy: 0.24,
            thermal_conductivity: 82.0, specific_heat: 377.0, cte: 17.8e-6, fatigue: cut(455.0, 150.0, 1e7, false), warm: (120.0, 120.0), bend: Some(0.0),
            sources: "Wieland B15 and National Bronze (half hard); fatigue Wieland (a third of the strength at 1e7); 120 °C and bend Wieland",
            ..blank(Class::Metal)
        },
        Material {
            name: "Bearing bronze C932",
            aliases: &["bronze", "bearingbronze", "c932", "c93200", "sae660", "gunmetal"],
            density: 8.93, e_xy: 100000.0, poisson: 0.34, yield_xy: 125.0, tensile_xy: 240.0, elongation_xy: 0.2,
            thermal_conductivity: 59.0, specific_heat: 377.0, cte: 18e-6, fatigue: cut(240.0, 110.0, 1e8, false), warm: (232.0, 232.0), friction: 0.4,
            sources: "AZoM and Concast (cast bar); fatigue AZoM, rotating beam; 232 °C McMaster-Carr",
            ..blank(Class::Metal)
        },
        Material {
            name: "Copper C110",
            aliases: &["copper", "cu", "c110", "c11000", "etpcopper"],
            density: 8.91, e_xy: 117000.0, poisson: 0.34, yield_xy: 248.0, tensile_xy: 290.0, elongation_xy: 0.14,
            thermal_conductivity: 391.0, specific_heat: 385.0, cte: 17e-6, fatigue: cut(290.0, 97.0, 1e7, false), warm: (105.0, 105.0), bend: Some(0.5),
            sources: "National Bronze and Aurubis (half hard); fatigue Metals 14 (2024) 464, a third of its strength; bend Aurubis, across the worse way; 105 °C for 20 years, Copper for Busbars",
            ..blank(Class::Metal)
        },
        Material {
            name: "Titanium grade 2",
            aliases: &["titaniumgrade2", "tigrade2", "cptitanium", "ti2", "purtitanium", "puretitanium"],
            density: 4.51, e_xy: 105000.0, poisson: 0.34, yield_xy: 345.0, tensile_xy: 485.0, elongation_xy: 0.28,
            thermal_conductivity: 21.8, specific_heat: 520.0, cte: 8.6e-6, fatigue: cut(485.0, 232.0, 1e7, false), warm: (425.0, 425.0), bend: Some(2.5),
            sources: "TIMET Timetal 50A (annealed); 425 °C and bend TIMET",
            ..blank(Class::Metal)
        },
        Material {
            name: "Titanium Ti-6Al-4V",
            aliases: &["titanium", "ti", "ti64", "ti6al4v", "titaniumgrade5", "tigrade5", "grade5titanium"],
            density: 4.42, e_xy: 107000.0, poisson: 0.31, yield_xy: 910.0, tensile_xy: 990.0, elongation_xy: 0.12,
            thermal_conductivity: 6.6, specific_heat: 580.0, cte: 9e-6, fatigue: cut(990.0, 500.0, 1e7, false), warm: (350.0, 350.0), bend: Some(4.5),
            sources: "annealed: the mean of six published figures for bar and plate, 860 to 966 MPa (the standard asks for 828 and 895); the rest TIMET Timetal 6-4; fatigue TIMET Fig. 29; 350 °C and bend TIMET",
            ..blank(Class::Metal)
        },
        Material {
            name: "Grey cast iron",
            aliases: &["castiron", "iron", "greyiron", "grayiron", "gjl200", "graycastiron", "class30"],
            density: 7.2, e_xy: 100000.0, poisson: 0.26, yield_xy: 207.0, tensile_xy: 207.0, elongation_xy: 0.005,
            thermal_conductivity: 50.0, specific_heat: 460.0, cte: 10.5e-6, fatigue: Some(SnCurve::through(207.0, 50.0, 1e7, None)), warm: (230.0, 230.0), brittle: true,
            made: Made::Cast,
            sources: "class 30, EN-GJL-200: Total Materia, AZoM, Matmatch; stiffness and fatigue Kemptener Eisengiesserei (pulled and pushed; bent it takes 90 MPa; cycles not given, taken as 1e7); 230 °C ASTM A278. It takes over three times as much squeezed as pulled",
            ..blank(Class::Metal)
        },
        Material {
            name: "Ductile iron",
            aliases: &["ductileiron", "nodulariron", "sgiron", "gjs450", "654512", "65-45-12", "sphericalgraphiteiron"],
            density: 7.1, e_xy: 169000.0, poisson: 0.275, yield_xy: 310.0, tensile_xy: 450.0, elongation_xy: 0.1,
            thermal_conductivity: 36.2, specific_heat: 461.0, cte: 11.5e-6, fatigue: cut(450.0, 210.0, 1e7, true), warm: (232.0, 232.0), made: Made::Cast,
            sources: "EN-GJS-450-10, EN 1563 (least strength, walls to 30 mm; fatigue in rotating bending, cycles not given, taken as 1e7); specific heat and expansion Penticton Foundry; 232 °C ASTM A395",
            ..blank(Class::Metal)
        },
        Material {
            name: "Magnesium AZ31B-H24",
            aliases: &["magnesium", "az31", "az31b", "mg"],
            density: 1.77, e_xy: 45000.0, poisson: 0.35, yield_xy: 180.0, tensile_xy: 270.0, elongation_xy: 0.05,
            thermal_conductivity: 96.0, specific_heat: 990.0, cte: 26e-6, fatigue: pulled(270.0, 74.0, 1e6, 7.35, false), warm: (100.0, 100.0), bend: Some(8.0),
            sources: "AZoM and Smiths; fatigue MIL-HDBK-5J, figure 4.2.1.4.8(a), of the forged alloy; bend The Fabricator (cold; 2 when hot; a softer sheet took 5 in a test); 100 °C is taken: it softens for good at 160 °C",
            ..blank(Class::Metal)
        },
        Material {
            name: "Zinc Zamak 3",
            aliases: &["zamak", "zamak3", "zinc", "zn", "diecastzinc"],
            density: 6.6, e_xy: 85500.0, poisson: 0.27, yield_xy: 221.0, tensile_xy: 283.0, elongation_xy: 0.1,
            thermal_conductivity: 113.0, specific_heat: 419.0, cte: 27.4e-6, fatigue: cut(283.0, 48.0, 5e8, false), warm: (95.0, 95.0), made: Made::Cast,
            creeps_cold: true,
            sources: "Lakeside Casting and the zinc association; fatigue rotating bend; 95 °C zinc.org, for a short time only. It creeps: over ten years it bears about 20 MPa at 25 °C and 2 MPa at 95 °C",
            ..blank(Class::Metal)
        },
        // Plastics, moulded or as stock
        Material {
            name: "Acetal (POM)",
            aliases: &["pom", "acetal", "delrin", "pomc", "pomh"],
            density: 1.41, e_xy: 2850.0, poisson: 0.35, yield_xy: 64.0, tensile_xy: 64.0, elongation_xy: 0.3,
            hdt: 160.0, softening: 160.0, warm: (160.0, 104.0), thermal_conductivity: 0.31, specific_heat: 1470.0, cte: 110e-6,
            glass_transition: -60.0, semi_crystalline: true, friction: 0.3, fatigue: flexed(64.0, 20.0, 1e7), creep: sags(2850.0, 1300.0, 64.0),
            sources: "copolymer, Celanese Hostaform C 9021; friction Bayer",
            ..blank(Class::Plastic)
        },
        Material {
            name: "Nylon 66",
            aliases: &["pa66", "nylon66", "zytel", "polyamide66"],
            density: 1.14, e_xy: 1400.0, poisson: 0.43, yield_xy: 55.0, tensile_xy: 55.0, elongation_xy: 0.5,
            hdt: 190.0, softening: 190.0, warm: (190.0, 70.0), thermal_conductivity: 0.24, specific_heat: 1680.0, cte: 105e-6,
            glass_transition: 40.0, semi_crystalline: true, friction: 0.35, fatigue: flexed(55.0, 22.0, 1e6), creep: sags(1400.0, 600.0, 55.0), strain_single: 0.06,
            strain_repeated: 0.03,
            sources: "at 50 % humidity, DuPont Zytel 101L; heat dry; fatigue DuPont Zytel guide; creep BASF Ultramid Fig. 20; strains DuPont; friction Bayer",
            ..blank(Class::Plastic)
        },
        Material {
            name: "Nylon 66 GF30",
            aliases: &["pa66gf30", "nylon66gf30", "glassfillednylon", "gf30", "pa66gf"],
            density: 1.36, e_xy: 6600.0, poisson: 0.35, yield_xy: 120.0, tensile_xy: 120.0, elongation_xy: 0.074,
            hdt: 260.0, softening: 260.0, warm: (260.0, 240.0), thermal_conductivity: 0.39, specific_heat: 1200.0, cte: 88e-6,
            glass_transition: 70.0, semi_crystalline: true, friction: 0.35, fatigue: flexed(120.0, 46.0, 1e6), strain_single: 0.015, strain_repeated: 0.01,
            made: Made::Moulded, brittle: true,
            sources: "30 % glass, at 50 % humidity, BASF Ultramid A3EG6; heat dry; thermal Ensinger; expansion across the flow; fatigue and strains DuPont guide; friction as nylon 66. Along the flow of the melt: less across it",
            ..blank(Class::Plastic)
        },
        Material {
            name: "Polycarbonate",
            aliases: &["pc", "polycarbonate", "lexan", "makrolon"],
            density: 1.2, e_xy: 2400.0, poisson: 0.37, yield_xy: 66.0, tensile_xy: 70.0, elongation_xy: 1.3,
            hdt: 137.0, softening: 137.0, warm: (137.0, 125.0), thermal_conductivity: 0.2, specific_heat: 1200.0, cte: 65e-6,
            glass_transition: 145.0, friction: 0.5, creep: sags(2400.0, 1900.0, 70.0), fatigue: flexed(70.0, 6.9, 2.5e6), strain_single: 0.04, strain_repeated: 0.024, prints: true,
            sources: "Covestro Makrolon 2805; fatigue GE Lexan 121R (it is low); friction Bayer; strains Bayer",
            ..blank(Class::Plastic)
        },
        Material {
            name: "PC/ABS",
            aliases: &["pcabs", "pc-abs", "bayblend", "cycoloy"],
            density: 1.13, e_xy: 2350.0, poisson: 0.38, yield_xy: 54.0, tensile_xy: 54.0, elongation_xy: 0.5,
            hdt: 122.0, softening: 122.0, warm: (122.0, 102.0), thermal_conductivity: 0.2, specific_heat: 1400.0, cte: 82e-6,
            glass_transition: 125.0, friction: 0.55, strain_single: 0.025, strain_repeated: 0.015, made: Made::Moulded,
            sources: "Covestro Bayblend T65 XF; Poisson and specific heat Materials 2024, 17(8), 1728; conductivity as polycarbonate; strains Bayer; friction as ABS; glass transition of Cycoloy, Materials 2018, 11(10), 1818",
            ..blank(Class::Plastic)
        },
        Material {
            name: "ABS (moulded)",
            aliases: &["mouldedabs", "moldedabs", "absmoulded", "absmolded"],
            density: 1.04, e_xy: 2300.0, poisson: 0.35, yield_xy: 45.0, tensile_xy: 45.0, elongation_xy: 0.1,
            hdt: 99.0, softening: 99.0, warm: (99.0, 94.0), thermal_conductivity: 0.17, specific_heat: 1500.0, cte: 95e-6,
            glass_transition: 105.0, friction: 0.55, creep: sags(2300.0, 1500.0, 45.0), strain_single: 0.018, strain_repeated: 0.011, made: Made::Moulded,
            sources: "INEOS Terluran GP-22; specific heat FAA AR-05/14; creep ELIX P2H-AT; friction Bayer; strains Bayer's rule for a glassy plastic",
            ..blank(Class::Plastic)
        },
        Material {
            name: "Polypropylene",
            aliases: &["pp", "polypropylene", "polyprop"],
            density: 0.905, e_xy: 1500.0, poisson: 0.42, yield_xy: 34.0, tensile_xy: 35.5, elongation_xy: 4.0,
            hdt: 85.0, softening: 85.0, warm: (85.0, 60.0), thermal_conductivity: 0.2, specific_heat: 1700.0, cte: 90e-6,
            glass_transition: -10.0, semi_crystalline: true, friction: 0.28, creep: sags(1500.0, 400.0, 35.5), made: Made::Moulded, prints: true,
            sources: "homopolymer, Borealis HF136MO; thermal INEOS; creep PP-DWST sheet, at 4 MPa; friction Bayer",
            ..blank(Class::Plastic)
        },
        Material {
            name: "HDPE",
            aliases: &["hdpe", "pe", "polyethylene", "pehd"],
            density: 0.95, e_xy: 1100.0, poisson: 0.46, yield_xy: 23.0, tensile_xy: 23.0, elongation_xy: 3.0,
            hdt: 75.0, softening: 75.0, warm: (75.0, 43.0), thermal_conductivity: 0.38, specific_heat: 1900.0, cte: 180e-6,
            glass_transition: -100.0, semi_crystalline: true, friction: 0.25, creep: sags(1100.0, 360.0, 23.0),
            sources: "SIMONA and Roechling sheet; creep LyondellBasell Hostalen CRP 100, at 2 MPa; friction Bayer",
            ..blank(Class::Plastic)
        },
        Material {
            name: "PVC (rigid)",
            aliases: &["pvc", "upvc", "pvcu", "rigidpvc"],
            density: 1.44, e_xy: 3000.0, poisson: 0.41, yield_xy: 55.0, tensile_xy: 55.0, elongation_xy: 0.2,
            hdt: 72.0, softening: 72.0, warm: (72.0, 60.0), thermal_conductivity: 0.16, specific_heat: 1000.0, cte: 75e-6,
            glass_transition: 70.0, friction: 0.6, creep: sags(3000.0, 2090.0, 55.0),
            sources: "sheet, Roechling Trovidur; heat held Gehr, 60 °C SIMONA and Roechling; Poisson Spears; specific heat Wavin; creep Uponor (a third of its stiffness after 50 years); glass transition Direct Plastics; friction Gehr",
            ..blank(Class::Plastic)
        },
        Material {
            name: "UHMW polyethylene",
            aliases: &["uhmw", "uhmwpe", "pe1000", "peuhmw", "tivar"],
            density: 0.93, e_xy: 720.0, poisson: 0.46, yield_xy: 17.0, tensile_xy: 40.0, elongation_xy: 3.0,
            hdt: 65.0, softening: 65.0, warm: (65.0, 42.0), thermal_conductivity: 0.41, specific_heat: 1840.0, cte: 200e-6,
            glass_transition: -150.0, semi_crystalline: true, friction: 0.15, creep: sags(720.0, 230.0, 17.0),
            sources: "Celanese GUR 4120; strength at break and friction Mitsubishi TIVAR 1000; Poisson Polymers 2020; it carries load to 42 °C and lasts at 80 °C without",
            ..blank(Class::Plastic)
        },
        Material {
            name: "XPS foam board",
            aliases: &["xps", "styrofoam", "extrudedpolystyrene", "foamboard", "rigidfoam"],
            density: 0.0325, e_xy: 9.65, poisson: 0.32, yield_xy: 0.276, tensile_xy: 0.345, elongation_xy: 0.036,
            hdt: 74.0, softening: 74.0, warm: (74.0, 74.0), thermal_conductivity: 0.029, specific_heat: 1400.0, cte: 63e-6,
            glass_transition: 100.0, brittle: true, made: Made::Cut,
            sources: "DuPont Styrofoam Highload 40 (least strength, squeezed); strength in bending the Scoreboard grade's, which is weaker; density the billet's; specific heat as polystyrene; Poisson as polyethylene foam",
            ..blank(Class::Plastic)
        },
        Material {
            name: "Acrylic (PMMA)",
            aliases: &["acrylic", "pmma", "perspex", "plexiglass", "plexiglas", "lucite"],
            density: 1.19, e_xy: 3300.0, poisson: 0.37, yield_xy: 80.0, tensile_xy: 80.0, elongation_xy: 0.055,
            hdt: 105.0, softening: 105.0, warm: (105.0, 95.0), thermal_conductivity: 0.19, specific_heat: 1470.0, cte: 70e-6,
            glass_transition: 105.0, friction: 0.5, fatigue: flexed(80.0, 12.0, 1e5), brittle: true, made: Made::Cut,
            sources: "cast sheet, Roehm Plexiglas GS; heat Professional Plastics; fatigue Buildings 2025, 15(20), 3677 (21 MPa pulled and let go, turned into a push and pull); friction Bayer",
            ..blank(Class::Plastic)
        },
        Material {
            name: "PTFE",
            aliases: &["ptfe", "teflon"],
            density: 2.16, e_xy: 500.0, poisson: 0.46, yield_xy: 9.0, tensile_xy: 31.0, elongation_xy: 4.0,
            hdt: 73.0, softening: 73.0, warm: (73.0, 45.0), thermal_conductivity: 0.25, specific_heat: 1400.0, cte: 124e-6,
            semi_crystalline: true, friction: 0.08, creep: sags(500.0, 170.0, 31.0),
            sources: "DuPont Teflon PTFE handbook; Poisson Professional Plastics. It creeps a great deal",
            ..blank(Class::Plastic)
        },
        Material {
            name: "PEEK",
            aliases: &["peek", "victrex"],
            density: 1.3, e_xy: 4000.0, poisson: 0.4, yield_xy: 98.0, tensile_xy: 98.0, elongation_xy: 0.45,
            hdt: 260.0, softening: 260.0, warm: (260.0, 152.0), thermal_conductivity: 0.29, specific_heat: 1100.0, cte: 55e-6,
            glass_transition: 143.0, semi_crystalline: true, friction: 0.3, fatigue: flexed(98.0, 39.6, 1e7), creep: sags(4000.0, 3200.0, 98.0),
            sources: "Victrex 450G; heat held Ensinger; fatigue Victrex guide (amplitude, pulled 5 times a second)",
            ..blank(Class::Plastic)
        },
        Material {
            name: "HIPS",
            aliases: &["hips", "polystyrene", "ps"],
            density: 1.05, e_xy: 1700.0, poisson: 0.41, yield_xy: 19.0, tensile_xy: 19.0, elongation_xy: 0.35,
            hdt: 93.0, softening: 93.0, warm: (93.0, 83.0), thermal_conductivity: 0.16, specific_heat: 1400.0, cte: 80e-6,
            glass_transition: 92.0, friction: 0.45, made: Made::Moulded, prints: true,
            sources: "sheet, 3A Composites; heat Styron 498; specific heat FAA AR-05/14; glass transition Materials 2024, 17(10), 2384; Poisson is taken; friction Bayer",
            ..blank(Class::Plastic)
        },
        Material {
            name: "Photopolymer resin",
            aliases: &["resin", "sla", "photopolymer", "standardresin"],
            density: 1.21, e_xy: 2750.0, poisson: 0.37, yield_xy: 60.0, tensile_xy: 60.0, elongation_xy: 0.08,
            hdt: 74.0, softening: 74.0, warm: (74.0, 59.0), thermal_conductivity: 0.54, specific_heat: 1800.0, cte: 114e-6,
            glass_transition: 96.0, made: Made::Printed, prints: true, brittle: true,
            sources: "Formlabs Clear V5, cured 15 min at 60 °C; Poisson taken as acrylic's",
            ..blank(Class::Plastic)
        },
        // Wood
        Material {
            name: "Oak",
            aliases: &["oak", "whiteoak", "hardwood"],
            density: 0.76, e_z: 13530.0, e_xy: 1330.0, tensile_z: 105.0, tensile_xy: 5.5, yield_xy: 5.5,
            elongation_z: 0.0078, elongation_xy: 0.0041, g_z: Some(1058.0), shear_z: Some(13.8), poisson_z: Some(0.4), thermal_conductivity: 0.19,
            specific_heat: 1620.0, cte: 36e-6, fatigue: flexed(5.5, 1.65, 3e7), creep: settles(0.6, 105.0), warm: (66.0, 66.0), grain: Grain::Along,
            brittle: true,
            sources: "white oak, clear and straight, 12 % damp: Wood Handbook FPL-GTR-282 and FPL-GTR-190; strength along the grain is in bending; expansion across the grain",
            ..blank(Class::Wood)
        },
        Material {
            name: "Pine",
            aliases: &["pine", "wood", "softwood", "ponderosapine", "lumber", "timber"],
            density: 0.45, e_z: 9790.0, e_xy: 900.0, tensile_z: 65.0, tensile_xy: 2.9, yield_xy: 2.9,
            elongation_z: 0.0066, elongation_xy: 0.0032, g_z: Some(1130.0), shear_z: Some(7.8), poisson_z: Some(0.37), thermal_conductivity: 0.12,
            specific_heat: 1620.0, cte: 27e-6, fatigue: flexed(2.9, 0.87, 3e7), creep: settles(0.6, 65.0), warm: (66.0, 66.0), grain: Grain::Along,
            brittle: true,
            sources: "ponderosa pine, clear and straight, 12 % damp: Wood Handbook FPL-GTR-282 and FPL-GTR-190; strength along the grain is in bending; expansion across the grain",
            ..blank(Class::Wood)
        },
        Material {
            name: "Maple",
            aliases: &["maple", "hardmaple", "sugarmaple"],
            density: 0.71, e_z: 13860.0, e_xy: 1167.0, tensile_z: 109.0, tensile_xy: 5.5, yield_xy: 5.5,
            elongation_z: 0.0079, elongation_xy: 0.0047, g_z: Some(1096.0), shear_z: Some(16.1), poisson_z: Some(0.45), thermal_conductivity: 0.18,
            specific_heat: 1620.0, cte: 35e-6, fatigue: flexed(5.5, 1.65, 3e7), creep: settles(0.6, 109.0), warm: (66.0, 66.0), grain: Grain::Along,
            brittle: true,
            sources: "sugar maple (strength across the grain not listed: taken as oak's), clear and straight, 12 % damp: Wood Handbook FPL-GTR-282 and FPL-GTR-190; strength along the grain is in bending; expansion across the grain",
            ..blank(Class::Wood)
        },
        Material {
            name: "Walnut",
            aliases: &["walnut", "blackwalnut"],
            density: 0.62, e_z: 12760.0, e_xy: 894.0, tensile_z: 101.0, tensile_xy: 4.8, yield_xy: 4.8,
            elongation_z: 0.0079, elongation_xy: 0.0054, g_z: Some(853.0), shear_z: Some(9.4), poisson_z: Some(0.56), thermal_conductivity: 0.15,
            specific_heat: 1620.0, cte: 32e-6, fatigue: flexed(4.8, 1.44, 3e7), creep: settles(0.6, 101.0), warm: (66.0, 66.0), grain: Grain::Along,
            brittle: true,
            sources: "black walnut (conductivity by the handbook's formula), clear and straight, 12 % damp: Wood Handbook FPL-GTR-282 and FPL-GTR-190; strength along the grain is in bending; expansion across the grain",
            ..blank(Class::Wood)
        },
        Material {
            name: "Cherry",
            aliases: &["cherry", "blackcherry"],
            density: 0.56, e_z: 11330.0, e_xy: 1341.0, tensile_z: 85.0, tensile_xy: 3.9, yield_xy: 3.9,
            elongation_z: 0.0075, elongation_xy: 0.0029, g_z: Some(1257.0), shear_z: Some(11.7), poisson_z: Some(0.41), thermal_conductivity: 0.15,
            specific_heat: 1620.0, cte: 30e-6, fatigue: flexed(3.9, 1.17, 3e7), creep: settles(0.6, 85.0), warm: (66.0, 66.0), grain: Grain::Along,
            brittle: true,
            sources: "black cherry, clear and straight, 12 % damp: Wood Handbook FPL-GTR-282 and FPL-GTR-190; strength along the grain is in bending; expansion across the grain",
            ..blank(Class::Wood)
        },
        Material {
            name: "Beech",
            aliases: &["beech", "americanbeech"],
            density: 0.72, e_z: 13090.0, e_xy: 1102.0, tensile_z: 103.0, tensile_xy: 7.0, yield_xy: 7.0,
            elongation_z: 0.0079, elongation_xy: 0.0064, g_z: Some(1035.0), shear_z: Some(13.9), poisson_z: Some(0.45), thermal_conductivity: 0.18,
            specific_heat: 1620.0, cte: 35e-6, fatigue: flexed(7.0, 2.1, 3e7), creep: settles(0.6, 103.0), warm: (66.0, 66.0), grain: Grain::Along,
            brittle: true,
            sources: "American beech (stiffness across the grain and in shear not listed: by maple's share), clear and straight, 12 % damp: Wood Handbook FPL-GTR-282 and FPL-GTR-190; strength along the grain is in bending; expansion across the grain",
            ..blank(Class::Wood)
        },
        Material {
            name: "Douglas fir",
            aliases: &["douglasfir", "fir", "oregonpine", "df"],
            density: 0.54, e_z: 14740.0, e_xy: 781.0, tensile_z: 85.0, tensile_xy: 2.3, yield_xy: 2.3,
            elongation_z: 0.0058, elongation_xy: 0.0029, g_z: Some(951.0), shear_z: Some(7.8), poisson_z: Some(0.37), thermal_conductivity: 0.14,
            specific_heat: 1620.0, cte: 30e-6, fatigue: flexed(2.3, 0.69, 3e7), creep: settles(0.6, 85.0), warm: (66.0, 66.0), grain: Grain::Along,
            brittle: true,
            sources: "coast Douglas-fir, clear and straight, 12 % damp: Wood Handbook FPL-GTR-282 and FPL-GTR-190; strength along the grain is in bending; expansion across the grain",
            ..blank(Class::Wood)
        },
        Material {
            name: "Birch plywood",
            aliases: &["plywood", "ply", "birchplywood", "birchply"],
            density: 0.68, e_xy: 8750.0, e_z: 890.0, tensile_xy: 35.0, yield_xy: 35.0, tensile_z: 6.3,
            elongation_xy: 0.004, elongation_z: 0.0071, g_z: Some(170.0), shear_z: Some(2.22), g_plane: Some(620.0), shear_plane: Some(9.5), poisson: 0.043, poisson_z: Some(0.0305), thermal_conductivity: 0.147, specific_heat: 1620.0,
            cte: 5e-6, fatigue: flexed(35.0, 10.5, 3e7), creep: settles(0.8, 35.0), warm: (100.0, 100.0), grain: Grain::Sheet, made: Made::Cut,
            brittle: true,
            sources: "12 mm, Handbook of Finnish Plywood (least strengths, the weaker way of the sheet; stiffness and strength in shear within it are the mean and the least); as measured on boards, it is a quarter as stiff at 45° to its plies (Eur. J. Wood Prod. 82 (2024) 341); Poisson by its plies' (yellow birch, Wood Handbook), laid crosswise; through the thickness, yellow birch in the Wood Handbook; heat held and fatigue as solid wood; expansion as wood along its grain",
            ..blank(Class::Wood)
        },
        Material {
            name: "MDF",
            aliases: &["mdf", "fibreboard", "fiberboard"],
            density: 0.74, e_xy: 3670.0, e_z: 59.9, tensile_xy: 33.0, yield_xy: 33.0, tensile_z: 1.07,
            elongation_xy: 0.009, elongation_z: 0.0179, poisson: 0.25, poisson_z: Some(0.0086), g_z: Some(135.7), thermal_conductivity: 0.125,
            specific_heat: 1200.0, cte: 13.7e-6, fatigue: flexed(33.0, 9.9, 1e6), creep: settles(2.25, 33.0), warm: (66.0, 66.0), grain: Grain::Sheet,
            made: Made::Cut, brittle: true,
            sources: "mean of boards of eight mills, strength in bending: Wood Handbook FPL-GTR-190, table 12-6; stiffness through the thickness, Laval University; specific heat Oak Ridge (OSTI 6059532); expansion MTX, a treated board; fatigue Bao and Eckelman; 66 °C as solid wood",
            ..blank(Class::Wood)
        },
        // Composites
        Material {
            name: "Carbon fibre sheet",
            aliases: &["carbonfibre", "carbonfiber", "cfrp", "carbon", "carbonfibersheet", "carbonfibresheet"],
            density: 1.41, e_xy: 39000.0, e_z: 10000.0, tensile_xy: 503.0, yield_xy: 503.0, tensile_z: 43.0,
            elongation_xy: 0.013, elongation_z: 0.0043, poisson: 0.32, shear_z: Some(43.2), thermal_conductivity: 0.77, specific_heat: 1030.0,
            cte: 2.1e-6, fatigue: flexed(503.0, 102.0, 1e7), warm: (80.0, 80.0), glass_transition: 80.0, grain: Grain::Sheet, made: Made::Cut,
            brittle: true,
            sources: "woven, laid evenly every way: Easy Composites infused sheet, 2 mm; Poisson and shear (hot and damp) NCAMP AS4/8552; through the thickness Hexcel and ASTM STP1002; heat Hind, uOttawa; expansion Goodfellow; fatigue of T800S sheet with a hole",
            ..blank(Class::Composite)
        },
        Material {
            name: "Glass epoxy G10/FR4",
            aliases: &["g10", "fr4", "g10fr4", "garolite", "glassepoxy", "fibreglass", "fiberglass", "glassfibre"],
            density: 1.85, e_xy: 21000.0, e_z: 10000.0, tensile_xy: 241.0, yield_xy: 241.0, tensile_z: 30.0,
            elongation_xy: 0.0115, elongation_z: 0.003, poisson: 0.15, shear_z: Some(30.0), thermal_conductivity: 0.3, specific_heat: 977.0,
            cte: 14e-6, fatigue: flexed(241.0, 53.0, 1e6), warm: (130.0, 130.0), grain: Grain::Sheet, made: Made::Cut, brittle: true,
            sources: "Acculam (crosswise, the weaker way) and Gund; stiffness, Poisson and 130 °C Isola FR406; conductivity Wikipedia FR-4; specific heat NIST; fatigue of EPGC 203, Polymers 2026, 18(14), 1690, by its share of the strength; shear EN 60893; through the thickness, strength taken as its shear and stiffness as carbon sheet",
            ..blank(Class::Composite)
        },
        // Rubber
        Material {
            name: "Silicone rubber 50A",
            aliases: &["silicone", "siliconerubber", "vmq", "silicone50a"],
            density: 1.15, e_xy: 2.46, tensile_xy: 8.0, yield_xy: 0.86, elongation_xy: 3.7, thermal_conductivity: 0.24,
            specific_heat: 1400.0, cte: 180e-6, strain_single: 0.4, strain_repeated: 0.15, warm: (200.0, 200.0), made: Made::Moulded,
            sources: "TYM and Viking; stiffness from its hardness; 200 °C Prepol; specific heat between FAA's 1590 and two lower; expansion Parker; stretch as rubber springs and bridge bearings are held to (40 % and 15 %)",
            ..blank(Class::Rubber)
        },
        Material {
            name: "Nitrile rubber 70A",
            aliases: &["nitrile", "nbr", "buna", "bunan", "nitrilerubber", "rubber"],
            density: 1.24, e_xy: 5.52, tensile_xy: 14.3, yield_xy: 1.93, elongation_xy: 3.45, thermal_conductivity: 0.24,
            specific_heat: 1330.0, cte: 112e-6, strain_single: 0.4, strain_repeated: 0.15, warm: (115.0, 115.0), made: Made::Moulded,
            friction: 1.1,
            sources: "Freudenberg NB702717; stiffness from its hardness; specific heat FAA AR-05/14; 115 °C Martin's Rubber; expansion Parker; friction MNRubber; stretch as rubber springs and bridge bearings are held to (40 % and 15 %)",
            ..blank(Class::Rubber)
        },
        Material {
            name: "EPDM rubber 70A",
            aliases: &["epdm", "epdmrubber"],
            density: 1.13, e_xy: 5.52, tensile_xy: 11.5, yield_xy: 1.93, elongation_xy: 3.8, thermal_conductivity: 0.26,
            specific_heat: 2000.0, cte: 160e-6, strain_single: 0.4, strain_repeated: 0.15, warm: (121.0, 121.0), made: Made::Moulded,
            friction: 0.57,
            sources: "Freudenberg EP704808; stiffness from its hardness; conductivity between two that disagree; specific heat FAA AR-05/14; 121 °C Parker; expansion Parker; friction MNRubber; stretch as rubber springs and bridge bearings are held to (40 % and 15 %)",
            ..blank(Class::Rubber)
        },
        Material {
            name: "Natural rubber 60A",
            aliases: &["naturalrubber", "nr", "latex", "gumrubber"],
            density: 1.12, e_xy: 3.6, tensile_xy: 20.0, yield_xy: 1.26, elongation_xy: 5.0, thermal_conductivity: 0.26,
            specific_heat: 1540.0, cte: 160e-6, strain_single: 0.4, strain_repeated: 0.15, warm: (85.0, 85.0), made: Made::Moulded,
            sources: "Angst+Pfister NR 60; stiffness from its hardness (the University of Texas lists 3.4 to 4.5 MPa); heat Matsuzaka 2008, with carbon black; expansion as EPDM; stretch as rubber springs and bridge bearings are held to (40 % and 15 %)",
            ..blank(Class::Rubber)
        },
        Material {
            name: "Polyurethane 90A",
            aliases: &["polyurethane", "pu", "pur", "urethane", "pu90a", "castpolyurethane"],
            density: 1.11, e_xy: 35.2, tensile_xy: 31.1, yield_xy: 3.5, elongation_xy: 4.5, thermal_conductivity: 0.133,
            specific_heat: 1540.0, cte: 171e-6, strain_single: 0.25, strain_repeated: 0.1, warm: (93.0, 70.0), made: Made::Moulded,
            friction: 0.6,
            sources: "cast, Gallagher GC 1090; its strength here is the stress at half as long again; stretch Gallagher's design guide; specific heat as natural rubber",
            ..blank(Class::Rubber)
        },
        Material {
            name: "Polyethylene foam",
            aliases: &["pefoam", "polyethylenefoam", "foam", "plastazote", "xlpe", "ld45"],
            density: 0.045, e_xy: 1.0, poisson: 0.35, tensile_xy: 0.537, yield_xy: 0.091, elongation_xy: 1.55, thermal_conductivity: 0.041,
            specific_heat: 1900.0, cte: 180e-6, strain_single: 0.25, strain_repeated: 0.1, warm: (100.0, 100.0), made: Made::Cut,
            sources: "Zotefoams Plastazote LD45; its strength here is what squeezes it by a quarter; Poisson between Brandel and Lakes and Applied Sciences 2021; specific heat and expansion as solid polyethylene; repeated stretch is taken; at 100 °C it shrinks 5 % in a day",
            ..blank(Class::Rubber)
        },
        // Glass and ceramic: the strength is in bending.
        Material {
            name: "Glass",
            aliases: &["glass", "floatglass", "sodalime", "sodalimeglass"],
            density: 2.5, e_xy: 70000.0, tensile_xy: 41.0, yield_xy: 41.0, elongation_xy: 0.00059, thermal_conductivity: 0.94,
            specific_heat: 720.0, cte: 9e-6, creep: cracks(16.0, 19.0 / 41.0), warm: (110.0, 110.0), made: Made::Cut, brittle: true,
            sources: "annealed float glass: Pilkington ATS-129 (mean strength over a minute; 8 in 1000 break at 19 MPa); stiffness, expansion and specific heat EN 572-1 by AGC Planibel; 110 °C Continental Trade; load left on, Bedon and Amadio 2017",
            ..blank(Class::Ceramic)
        },
        Material {
            name: "Toughened glass",
            aliases: &["toughenedglass", "temperedglass", "tempered", "toughened", "safetyglass"],
            density: 2.5, e_xy: 72000.0, tensile_xy: 165.0, yield_xy: 165.0, elongation_xy: 0.0023, thermal_conductivity: 0.94,
            specific_heat: 880.0, cte: 8.3e-6, creep: cracks(98.0, 77.0 / 165.0), warm: (250.0, 250.0), made: Made::Cut, brittle: true,
            sources: "Pilkington ATS-129 (mean strength over a minute; 8 in 1000 break at 77 MPa), the face, not an edge; load left on, prEN 16612: only the part of its strength that annealed glass has fades; 250 °C Pilkington. Cut and drill it before it is toughened",
            ..blank(Class::Ceramic)
        },
        Material {
            name: "Borosilicate glass",
            aliases: &["borosilicate", "borosilicateglass", "pyrex", "borofloat", "duran"],
            density: 2.23, e_xy: 64000.0, poisson: 0.2, tensile_xy: 25.0, yield_xy: 25.0, elongation_xy: 0.00039, thermal_conductivity: 1.2,
            specific_heat: 830.0, cte: 3.25e-6, creep: cracks(16.0, 1.0), warm: (450.0, 450.0), made: Made::Cut, brittle: true,
            sources: "SCHOTT Borofloat 33: strength with a scratched face, as it is in use (new, 150 MPa); load left on as window glass; 450 °C if it is no more than 90 °C hotter in one place than another",
            ..blank(Class::Ceramic)
        },
        Material {
            name: "Alumina 96%",
            aliases: &["alumina", "al2o3", "aluminiumoxide", "aluminumoxide", "alumina96"],
            density: 3.72, e_xy: 303000.0, poisson: 0.21, tensile_xy: 221.0, yield_xy: 221.0, elongation_xy: 0.00073, thermal_conductivity: 24.0,
            specific_heat: 780.0, cte: 7.2e-6, creep: cracks(41.0, 1.0), warm: (1700.0, 1700.0), made: Made::Moulded, brittle: true,
            sources: "CoorsTek AD-96 (pulled, which is less than the 358 MPa it takes bent); conductivity, specific heat and expansion Kyocera A476; load left on, NASA TM-2000-210206, in water; 1700 °C without load",
            ..blank(Class::Ceramic)
        },
        Material {
            name: "Porcelain",
            aliases: &["porcelain", "ceramic"],
            density: 2.4, e_xy: 60000.0, tensile_xy: 40.0, yield_xy: 40.0, elongation_xy: 0.00067, thermal_conductivity: 1.4,
            specific_heat: 825.0, cte: 5.3e-6, warm: (1000.0, 1000.0), made: Made::Moulded, brittle: true,
            sources: "quartz porcelain, EN 60672-3 by the German ceramics association (least strength, unglazed); density, heat and 1000 °C glazed Morgan Haldenwanger C 110; Poisson as glass",
            ..blank(Class::Ceramic)
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row says enough for the checks to use it, and its numbers hang together.
    #[test]
    fn every_row_is_whole() {
        for m in STOCK.iter() {
            let n = m.name;
            assert!(m.density > 0.02 && m.density < 10.0, "{n}");
            for x in [m.e_xy, m.e_z, m.tensile_xy, m.tensile_z, m.yield_xy, m.thermal_conductivity, m.specific_heat, m.cte, m.elongation_xy, m.elongation_z, m.strain_single, m.strain_repeated] {
                assert!(x.is_finite() && x > 0.0, "{n}: {x} in {m:?}");
            }
            assert!(m.yield_xy <= m.tensile_xy, "{n} yields after it breaks");
            assert!(m.strain_repeated <= m.strain_single, "{n}");
            assert!(m.warm.1.is_finite() && m.warm.1 <= m.warm.0, "{n}: how warm it may get");
            assert!(!m.sources.is_empty() && !m.aliases.is_empty(), "{n}");
            assert!(m.class != Class::Plastic || m.hdt.is_finite(), "{n}");
            if let Some(f) = m.fatigue {
                assert!(f.b < 0.0 && f.at(1e3) <= m.tensile_xy && f.at(1e7) < 0.65 * m.tensile_xy, "{n}: {f:?}");
            }
            // Stiff every way it can be pushed.
            assert!(crate::material::invert6(&m.printed(ploceus_geom::Vec3::Z).compliance_local()).is_some_and(|c| (0..6).all(|i| c[i][i] > 0.0)), "{n}");
        }
    }

    /// No two rows answer to one name.
    #[test]
    fn names_are_not_shared() {
        let all: Vec<_> = crate::material::all().collect();
        for m in &all {
            for a in std::iter::once(&m.name).chain(m.aliases) {
                assert_eq!(crate::material::lookup(a).map(|x| x.name), Some(m.name), "`{a}`");
            }
        }
    }

    /// Aluminium and magnesium bear no more than smooth bars did (MIL-HDBK-5J, half of which broke), nor than the
    /// sheets of NACA TN 2389. 2024 had up to 43% more.
    #[test]
    fn light_metals_bear_no_more_than_was_measured() {
        const KSI: f64 = 6.894757;
        // log N = a - b log(S - c), S the highest stress times 2^m to and fro, in ksi.
        for (name, a, b, c, m) in [("al6061", 20.68, 9.84, 0.0, 0.63), ("al2024", 11.1, 3.97, 15.8, 0.56), ("al7075", 18.22, 7.77, 10.15, 0.62), ("Magnesium AZ31B-H24", 7.13, 2.20, 12.9, 0.56)] {
            let metal = crate::material::lookup(name).unwrap_or_else(|| panic!("{name}"));
            for n in [1e4, 1e5, 1e6, 1e7] {
                let bore = (c + 10f64.powf((a - f64::log10(n)) / b)) / 2f64.powf(m) * KSI;
                let has = metal.fatigue_strength(n);
                assert!((0.65..1.0).contains(&(has / bore)), "{name} at {n}: {has} of {bore}");
            }
        }
        for (name, ksi) in [("al2024", [50.0, 34.0, 24.0, 22.0]), ("al7075", [53.0, 35.0, 32.0, 30.0])] {
            for (n, x) in [1e4, 1e5, 1e6, 1e7].into_iter().zip(ksi) {
                let has = crate::material::lookup(name).unwrap().fatigue_strength(n);
                assert!(has < 1.0 * x * KSI, "{name} at {n}: {has} of {}", x * KSI);
            }
        }
    }

    /// Nor do annealed stainless and cast aluminium bear more than bars of them did, however weak the metal of the bar.
    /// 304 had up to 39% more: it was given the fatigue of a stronger bar, on a line up to a strength it reaches only
    /// after it has given a long way.
    #[test]
    fn soft_stainless_and_castings_bear_no_more_than_was_measured() {
        for (name, bore) in [
            // NASA TN D-7532, and Colin, Fatemi and Taheri 2011.
            ("304", &[(4230.0, 290.0), (13125.0, 300.0), (23441.0, 274.0), (44610.0, 245.0), (994880.0, 215.0)][..]),
            ("316", &[(2600.0, 433.0), (4980.0, 370.0), (19350.0, 288.0)]),
            ("Aluminium A356-T6 (cast)", &[(35500.0, 126.0), (57000.0, 140.0), (155630.0, 99.0), (386700.0, 100.0), (996600.0, 80.0)]),
        ] {
            let metal = crate::material::lookup(name).unwrap_or_else(|| panic!("{name}"));
            for &(n, x) in bore {
                let has = metal.fatigue_strength(n);
                assert!((0.6..1.01).contains(&(has / x)), "{name} at {n}: {has} of {x}");
            }
        }
    }
}
