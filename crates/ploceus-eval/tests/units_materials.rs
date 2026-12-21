//! Units on every quantity the simulations need, dimensional analysis on products and
//! quotients, and material properties as quantities (TODO 5.5).

use ploceus_eval::{Model, digest, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

/// Every `check` line of `src` passes.
fn all_pass(src: &str) -> Model {
    let m = evaluate(src);
    for c in &m.checks {
        assert_eq!(c.pass, Some(true), "{} ({})\n{}", c.text, c.detail, rendered(&m, src));
    }
    m
}

#[test]
fn products_and_quotients_carry_their_units() {
    all_pass(
        "require 20 N / 4 mm2 == 5 MPa\n\
         require 1 MPa == 1000000 Pa\n\
         require 2 GPa == 2000 MPa\n\
         require 2 kg * 9.80665 m/s2 == 19.6133 N\n\
         require 10 N * 30 mm == 300 N*mm\n\
         require 2 N*m == 2000 N*mm\n\
         require 3 J / 1 s == 3 W\n\
         require 1.24 g/cm3 * 1000 mm3 == 1.24 g\n\
         require 1240 kg/m3 == 1.24 g/cm3\n\
         require 1 m/s * 2 s == 2000 mm\n\
         require 60 rpm == 6.283185307 rad/s\n\
         require 50 N / 5 N/mm == 10 mm\n\
         require 2 h == 120 min\n\
         require 1 day == 24 h\n\
         require 1 year == 365.25 day\n\
         require 2 kN == 2000 N\n\
         require 1 W * 1 h == 3600 J\n",
    );
}

#[test]
fn bare_numbers_read_in_the_printed_unit() {
    // A bare number beside a quantity takes the unit the digest prints for that kind.
    all_pass(
        "require 250 g == 250\n\
         require 0.2 MPa == 0.2\n\
         require 60 degC == 60\n\
         require 30 rpm == 30\n\
         require 40 W == 40\n\
         require 1.27 g/cm3 == 1.27\n",
    );
}

#[test]
fn temperatures_and_differences() {
    all_pass(
        "require 60 degC - 20 degC == 40 K\n\
         require 20 degC + 5 K == 25 degC\n\
         require 20 degC + 5 == 25 degC\n\
         require 0.000068 / 1 K * 100 mm * 40 K == 0.272 mm\n",
    );
    let src = "let a = 20 degC + 30 degC\nlet b = 300 K < 60 degC\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("two temperatures cannot be added"), "{r}");
    assert!(r.contains("cannot use `<` on a difference of temperatures (K) and a temperature (degC): one is a point on the scale, the other a difference"), "{r}");
}

#[test]
fn wrong_kinds_are_located_errors() {
    let src = "let a = 5 MPa + 3 N\nlet b = sqrt(5 mm)\nlet c = sin(3 N)\nlet d = 5 kg + 10 N\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("cannot use `+` on a pressure or stress (Pa, kPa, MPa, GPa) and a force"), "{r}");
    assert!(r.contains("the square root of a length is not a quantity"), "{r}");
    assert!(r.contains("`sin` takes an angle, got a force"), "{r}");
    // A mass beside a force is its weight, as before.
    let line4 = src.find("let d").unwrap() as u32;
    assert!(m.diags.iter().all(|d| d.span.start < line4), "{r}");
    assert_eq!(m.errors(), 3, "{r}");
}

#[test]
fn a_mass_is_its_weight_beside_a_force() {
    all_pass("require 5 kg > 49 N\nrequire 5 kg < 49.1 N\nrequire 500 g < 5 N\n");
}

#[test]
fn materials_have_properties_with_units() {
    all_pass(
        "require material(PETG).yield == 45 MPa\n\
         require material(PETG).E == 2 GPa\n\
         require material(PLA).density == 1.24 g/cm3\n\
         require material(ABS).softening == 95 degC\n\
         require material(PLA).softening - 10 K >= 40 degC\n\
         require material(steel).E / material(PLA).E > 50\n\
         require material(PLA).expansion * 100 mm * 30 K == 0.204 mm\n\
         require material.yield == 50 MPa\n",
    );
    // A part's own material, and the printer's for one that names none.
    all_pass(
        "printer { material: ABS }\n\
         part a material PETG {\n  b = box(10, 10, h: 10)\n}\n\
         part c {\n  b = box(10, 10, h: 10) at {x: 30, y: 0, z: 0}\n}\n\
         check a.material.yield == 45 MPa\n\
         check c.material.yield == 40 MPa\n\
         check material.yield == 40 MPa\n",
    );
    let src = "let a = material(PETG).yeild\nlet b = material(unobtanium)\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("no `.yeild`") && r.contains("`.yield`"), "{r}");
    let m2 = evaluate("let a = material(PETG).yeld\n");
    assert!(rendered(&m2, "let a = material(PETG).yeld\n").contains("did you mean `.yield`?"));
    assert!(r.contains("no properties for the material `unobtanium`"), "{r}");
}

#[test]
fn mass_measures_the_solid_in_its_material() {
    // A 10 mm PLA cube is 1.24 g; PETG 1.27 g; the printer's material for a part with none.
    let m = all_pass("part cube material PLA {\n  b = box(10, 10, h: 10)\n}\ncheck mass(cube) == 1.24 g\ncheck mass(cube) < 2\n");
    assert!(m.checks[0].detail.contains("1.24 g (PLA, solid as modelled)"), "{:?}", m.checks[0]);
    all_pass("printer { material: PETG }\npart cube {\n  b = box(10, 10, h: 10)\n}\ncheck mass(cube) == 1.27 g\n");
    let m = all_pass("part cube {\n  b = box(10, 10, h: 10)\n}\ncheck mass(cube) == 1.24 g\n");
    assert!(m.checks[0].detail.contains("PLA assumed"), "{:?}", m.checks[0]);
    // A mass compared with a length says what to compare it with.
    let m = evaluate("part cube {\n  b = box(10, 10, h: 10)\n}\ncheck mass(cube) <= 5 mm\n");
    assert!(m.checks[0].detail.contains("compare it with a mass (g, kg)"), "{:?}", m.checks[0]);
}

#[test]
fn quantities_print_in_their_units() {
    let src = "param p = 0.2 MPa\nparam t = 2 N*m\nparam w = 300 g\nparam hot = 60 degC\npart a {\n  b = box(10, 10, h: 10)\n}\n";
    let m = evaluate(src);
    let shown: Vec<String> = m.params.iter().map(|p| format!("{} {}", p.name, p.value)).collect();
    assert_eq!(shown, ["p 0.2 MPa", "t 2 N·m", "w 300 g", "hot 60 °C"], "{shown:?}");
    let d = digest(&m, src, "t.weave");
    assert_eq!(m.errors(), 0, "{d}");
}

#[test]
fn a_unit_after_a_name_is_still_division() {
    // `20 mm / h` (spaces) divides by `h`; `20 mm/s` is a speed.
    all_pass("param h = 4\nrequire 20 mm / h == 5 mm\nrequire 20 mm/s * 2 s == 40 mm\n");
}
