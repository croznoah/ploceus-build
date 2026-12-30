//! Heat, air, water, expansion, dynamics and mechanisms wired into the language (TODO 7.T1–T5,
//! 7.M1–M5, 7.P1–P3): the lines parse, the checks are answered after the build by the right
//! tier, and the answers agree with closed forms where there is one.

use ploceus_eval::{Model, digest};

/// The hand sums here are of solid parts: so is a design that says nothing of its printer.
fn evaluate(src: &str) -> Model {
    if src.contains("printer {") { ploceus_eval::evaluate(src) } else { ploceus_eval::evaluate(&format!("{}\nprinter {{ infill: 100 }}\n", src.trim_end())) }
}

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

/// The report of the check whose text starts with `start`.
fn check<'a>(m: &'a Model, start: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check `{start}` in {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}

/// The first number after `key` in `s`.
fn num_after(s: &str, key: &str) -> f64 {
    let at = s.find(key).unwrap_or_else(|| panic!("`{key}` not in {s}")) + key.len();
    let t: String = s[at..].trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == ',').filter(|c| *c != ',').collect();
    t.parse().unwrap_or_else(|_| panic!("no number after `{key}` in {s}"))
}

fn close(a: f64, b: f64, rel: f64, what: &str) {
    assert!((a - b).abs() <= rel * b.abs().max(1e-9), "{what}: {a} vs {b} (±{}%)", rel * 100.0);
}

const G: f64 = 9.80665;

// ---------------------------------------------------------------------------------------------
// The lines.

#[test]
fn heat_ambient_and_fan_lines_are_not_load_cases_and_bad_ones_are_refused() {
    let base = "part box material PETG {\n  b = box(40, 40, h: 20)\n}\n";
    let src = format!("{base}ambient 30 degC\nheat 1 W in box\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    assert!(m.loads.is_empty(), "thermal lines make no structural load case: {:?}", m.loads.iter().map(|c| &c.name).collect::<Vec<_>>());
    assert!(m.notes.iter().any(|n| n.starts_with("heat: 1 W, in a 30 °C room")), "{:?}", m.notes);

    let src = format!("{base}ambient carr\n");
    let m = evaluate(&src);
    let d = m.diags.iter().find(|d| d.code == "E0671").unwrap_or_else(|| panic!("{}", rendered(&m, &src)));
    assert!(d.render(&src, "t.weave").contains("ambient car"), "{:?}", d);

    let src = format!("{base}heat 2 W\n");
    let m = evaluate(&src);
    assert!(m.diags.iter().any(|d| d.code == "E0670"), "{}", rendered(&m, &src));

    let src = format!("{base}fan 35 mm on box.b.side(+x) toward -x\n");
    let m = evaluate(&src);
    assert!(m.diags.iter().any(|d| d.code == "E0672"), "{}", rendered(&m, &src));

    let src = format!("{base}ambient 30 degC\nambient 20 degC\n");
    let m = evaluate(&src);
    assert!(m.diags.iter().any(|d| d.code == "E0670"), "a second top-level ambient: {}", rendered(&m, &src));
}

#[test]
fn ambient_presets_and_named_cases() {
    let base = "part box material PETG {\n  b = box(40, 40, h: 20)\n}\n";
    // No heat: the part is at the room's temperature, exactly.
    let src = format!("{base}ambient car\nloadcase cool {{\n  ambient 15 degC\n}}\ncheck temperature(box) <= 75 degC\ncheck temperature(box, case: cool) <= 16 degC\ncheck keeps_shape(box)\ncheck keeps_shape(box, in: car_dashboard)\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let t = check(&m, "temperature(box) <=");
    assert_eq!(t.pass, Some(true), "{}", t.detail);
    assert!(t.detail.starts_with("temperature is 70 °C"), "{}", t.detail);
    let c = check(&m, "temperature(box, case: cool)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.starts_with("temperature is 15 °C"), "{}", c.detail);
    // PETG softens at 80 °C: 70 °C in a car is just at the 10 °C margin; a dashboard is 90 °C.
    let k = check(&m, "keeps_shape(box)");
    assert_eq!(k.pass, Some(true), "{}", k.detail);
    assert!(k.detail.contains("10 °C below its glass transition (80 °C)"), "{}", k.detail);
    let k = check(&m, "keeps_shape(box, in: car_dashboard)");
    assert_eq!(k.pass, Some(false), "{}", k.detail);
    assert!(m.loads.iter().all(|c| c.name != "cool"), "a case of only thermal lines is not a structural load case");
}

#[test]
fn keeps_shape_knows_the_environment_presets() {
    let src = "part cup material PLA {\n  b = cylinder(d: 60, h: 80)\n  void = shell 2\n}\ncheck keeps_shape(cup, in: hot_drink)\ncheck keeps_shape(cup, in: room)\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let hot = check(&m, "keeps_shape(cup, in: hot_drink)");
    assert_eq!(hot.pass, Some(false), "PLA (Tg 60 °C) under an 85 °C drink: {}", hot.detail);
    assert!(hot.detail.contains("PETG") || hot.detail.contains("PC") || hot.detail.contains("ABS"), "names materials that would do: {}", hot.detail);
    assert_eq!(check(&m, "keeps_shape(cup, in: room)").pass, Some(true));
}

// ---------------------------------------------------------------------------------------------
// Heat.

#[test]
fn heat_in_a_block_rises_about_in_proportion_to_the_power() {
    let src = |w: f64| format!("part blk material PETG {{\n  b = box(40, 40, h: 20)\n}}\nambient 20 degC\nheat {w} W in blk\ncheck temperature(blk) <= 200 degC\n");
    let rise = |w: f64| {
        let s = src(w);
        let m = evaluate(&s);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &s));
        let c = check(&m, "temperature(blk)");
        assert!(c.detail.contains("tier: steady conduction"), "{}", c.detail);
        num_after(&c.detail, "temperature is") - 20.0
    };
    let (a, b) = (rise(0.5), rise(1.0));
    assert!(a > 0.5 && b > a, "{a} {b}");
    // Conduction and films are linear; radiation grows faster than linear, so a little under 2.
    let r = b / a;
    assert!(r > 1.6 && r <= 2.02, "doubling the power: rise x{r}");
    // By hand: its sides lose 1.42 (15 K / 20 mm)^¼ = 7.4 W/m²K to still air, its top 8.2 and its
    // underside 4.1, 6.8 over all of it; and it radiates 5.3.
    let m = evaluate(&src(1.0));
    let film = num_after(&check(&m, "temperature(blk)").detail, "still air and radiation take");
    close(film, 12.1, 0.1, "what its surfaces lose");
    // Its surface is so much warmer than the room, its middle some more.
    let area = 2.0 * (40.0 * 40.0 + 2.0 * 40.0 * 20.0) * 1e-6;
    let skin = 1.0 / (area * film);
    assert!(b > skin && b < 2.0 * skin, "1 W rise {b} K, its surface about {skin}");
}

#[test]
fn fins_close_together_are_cooled_less_than_a_plate_and_bare_metal_hardly_radiates() {
    let sink = |fins: usize, high: f64, material: &str| {
        let s = format!("part sink material {material} {{\n  base = box(60, 60, h: 6)\n  fins = add box(1.6, 60, h: {high}) on base.top at [for i in 0..{fins}: {{x: -29 + i * 58 / ({fins} - 1), y: 0}}]\n}}\nambient 30 degC\nheat 15 W on sink.base.bottom\ncheck temperature(sink) <= 200 degC\n");
        let m = evaluate(&s);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &s));
        let d = check(&m, "temperature(sink)").detail.clone();
        (num_after(&d, "temperature is") - 30.0, num_after(&d, "still air and radiation take"), d)
    };
    // Eight fins 6.7 mm apart, 80 high: the air's flow worked out in full has all of it 34 K over the room at 15 W, and
    // its base, where the heat comes in, is some 4 K more.
    let (rise, film, said) = sink(8, 80.0, "al6063");
    assert!((34.0..42.0).contains(&rise) && (4.0..6.0).contains(&film), "{rise} {film}");
    assert!(said.contains("between walls") && said.contains("bare metal"), "{said}");
    // Twice as many leave the air no room: they take less than twice as much, and each much less.
    let (many, thin, _) = sink(16, 80.0, "al6063");
    assert!(many > 0.75 * rise && thin < 0.65 * film, "{many} {thin}");

}

#[test]
fn a_display_in_its_window_leaves_only_the_slit_round_it() {
    let src = |name: &str| format!("part case material PETG {{\n  body = box(80, 60, h: 40)\n  void = shell 2.5\n  low = cut slot(20, 4) on body.side(-x) at {{z: 8}} through wall\n  high = cut slot(20, 4) on body.side(+x) at {{z: 32}} through wall\n  window = cut box(12, 40, h: 14) at {{x: 0, y: -30, z: 13}}\n}}\npart {name} reference {{\n  b = box(11.6, 6, h: 13.6) at {{x: 0, y: -28, z: 13.2}}\n}}\npart board reference {{\n  pcb = box(50, 30, h: 2) at {{x: 0, y: 8, z: 10}}\n}}\nambient 25 degC\nheat 2 W in board\ncheck air_rise(case) <= 90 K\n");
    let said = |name: &str| {
        let m = evaluate(&src(name));
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src(name)));
        check(&m, "air_rise(case)").detail.clone()
    };
    let (shut, open) = (said("display"), said("grille"));
    let window = |d: &str| d.split("opening ").find(|o| o.contains("case.window")).map_or(0.0, |o| o.split(' ').next().unwrap().parse::<f64>().unwrap());
    // The slit round the display, 12 × 14 less 11.6 × 13.6, against all of the window.
    close(window(&shut), 10.2, 0.4, "the slit");
    close(window(&open), 168.0, 0.1, "the window");
}

#[test]
fn a_vented_enclosure_balances_its_heat_between_openings_and_walls() {
    let src = "part case material PETG {\n  body = box(80, 60, h: 40)\n  void = shell 2.5\n  low = cut slot(20, 4) on body.side(-x) at {z: 8} through wall\n  high = cut slot(20, 4) on body.side(+x) at {z: 32} through wall\n}\npart board reference {\n  pcb = box(50, 40, h: 2) at {x: 0, y: 0, z: 10}\n}\nambient 25 degC\nheat 2 W in board\ncheck air_rise(case) <= 60 K\ncheck airflow(case) >= 0.001 m3/h\ncheck temperature(board) <= 150 degC\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let rise = check(&m, "air_rise(case)");
    assert!(ploceus_eval::estimates::kept(rise), "{}", rise.detail);
    let d = &rise.detail;
    assert_eq!(d.matches("opening").count() >= 2, true, "both slots found as openings: {d}");
    let dt = num_after(d, "air_rise is");
    let q = num_after(d, "inside,") ; // m³/h
    let walls = num_after(d, "; ");
    let ua = num_after(d, "walls (");
    let with_air = num_after(d, "W/K), ");
    // The two ways out add up to the 2 W put in.
    close(walls + with_air, 2.0, 0.02, "heat balance");
    // Through the walls: UA times the rise.
    close(walls, ua * dt, 0.05, "wall loss");
    // With the air: ρ cp Q ΔT, air at the inside temperature.
    let rho = 101325.0 / (287.05 * (25.0 + dt + 273.15));
    let carried = rho * 1005.0 * q / 3600.0 * dt;
    close(with_air, carried, 0.15, "heat carried by the air");
    // The board is hotter than the air round it.
    let t = check(&m, "temperature(board)");
    assert!(num_after(&t.detail, "temperature is") > 25.0 + dt, "{}", t.detail);
    assert!(m.notes.iter().any(|n| n.starts_with("airflow: `case` encloses")), "{:?}", m.notes);
}

/// The air's flow worked out in full (OpenFOAM) has both of two level plates, 8 mm apart, at 40 K over the room with
/// 1.57 W in the lower and 1.07 in the upper; fins 6 mm apart that lie level at 21 with 1.35 W, and hanging down with
/// 2.25. Without a gap between parts, and with one that hardly held the air, they were 28, 13 and 18.
#[test]
fn level_gaps_and_hanging_fins_hold_their_air() {
    let head = "material metal from al6061 { emissivity: 0.02 }\nambient 20 degC\n";
    let rise = |src: &str, part: &str| {
        let m = evaluate(src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
        num_after(&check(&m, &format!("temperature({part})")).detail, "temperature is") - 20.0
    };
    let plates = format!("{head}part one material metal {{ a = box(80, 60, h: 2) at {{x: 0, y: 0, z: 200}} }}\npart two material metal {{ b = box(80, 60, h: 2) at {{x: 0, y: 0, z: 210}} }}\nheat 1.57 W in one\nheat 1.07 W in two\ncheck temperature(one) <= 500 degC\ncheck temperature(two) <= 500 degC\n");
    for part in ["one", "two"] {
        let k = rise(&plates, part);
        assert!((35.0..46.0).contains(&k), "{part}: {k} K");
    }
    let sink = |base: &str, fin: &dyn Fn(f64) -> String, heat: f64| {
        let fins: String = (0..7).map(|i| format!("  fin{i} = add {}\n", fin(8.0 * f64::from(i)))).collect();
        rise(&format!("{head}part sink material metal {{\n  base = {base}\n{fins}}}\nheat {heat} W in sink\ncheck temperature(sink) <= 500 degC\n"), "sink")
    };
    let level = sink("box(60, 4, h: 50) at {x: 0, y: 2, z: 200}", &|s| format!("box(60, 26, h: 2) at {{x: 0, y: 16, z: {}}}", 200.0 + s), 1.35);
    let hanging = sink("box(50, 60, h: 4) at {x: 0, y: 0, z: 200}", &|s| format!("box(2, 60, h: 26) at {{x: {}, y: 0, z: 175}}", s - 24.0), 2.25);
    assert!((18.0..24.0).contains(&level) && (19.0..24.0).contains(&hanging), "level {level} K, hanging {hanging} K");
}

/// A warm block shut in a box cools ever more slowly, for the air in there moves less the less warm it is. Two lumps
/// with what steady runs at 0.12 to 3 W have pass between them take 108 minutes down to 25 degrees; with the air
/// kept as it was with the heat on it was 83.
#[test]
fn a_sealed_box_cools_slower_as_it_cools() {
    let src = "material metal from al6061 { emissivity: 0.02 }\nambient 20 degC\npart case material ABS {\n  shell = box(106, 86, h: 56) at {x: 0, y: 0, z: 0}\n  room = cut box(100, 80, h: 50) at {x: 0, y: 0, z: 3}\n}\npart block material metal { b = box(60, 40, h: 10) at {x: 0, y: 0, z: 18} }\nheat 3 W in block\ncheck cooling_time(block, to: 25 degC) <= 600 min\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let c = check(&m, "cooling_time(block");
    let min = num_after(&c.detail, "cooling_time is");
    assert!((98.0..118.0).contains(&min), "{min}: {}", c.detail);
}

/// Finned sinks in a box a fan blows through, their fins 2 mm apart along its way, at 25 K over the room by the air's
/// flow worked out in full (OpenFOAM, k-omega SST): in the fan's stream with 9.13 W, and under it with 3.9. With one
/// speed for all of the box, and no regard to how little gets in between fins, they were 25 and 13.
#[test]
fn close_fins_take_only_what_a_fan_drives_between_them() {
    let rise = |[l, w, h]: [f64; 3], hole: f64, fan: f64, up: f64, fins: usize, heat: f64| {
        let wide = 3.0 * fins as f64 - 2.0;
        let each: String = (0..fins).map(|i| format!("  f{i} = add box(60, 1, h: 21) at {{x: 0, y: {}, z: {}}}\n", 0.5 - wide / 2.0 + 3.0 * i as f64, up + 4.0)).collect();
        let src = format!(
            "material metal from al6061 {{ emissivity: 0.02 }}\nmaterial wool from al6061 {{ conductivity: 0.001 W/m/K, emissivity: 0.02 }}\nambient 20 degC\npart case material wool {{\n  shell = box({}, {}, h: {}) at {{x: 0, y: 0, z: 0}}\n  room = cut box({l}, {w}, h: {h}) at {{x: 0, y: 0, z: 2}}\n  inlet = cut box(10, {hole}, h: {hole}) at {{x: {}, y: 0, z: {}}}\n  outlet = cut box(10, {}, h: 6) at {{x: {}, y: 0, z: {}}}\n}}\npart sink material metal {{\n  base = box(60, {wide}, h: 3) at {{x: 0, y: 0, z: {}}}\n{each}}}\nheat {heat} W in sink\nfan {fan} mm on case.shell.side(-x) toward +x\ncheck temperature(sink) <= 500 degC\n",
            l + 4.0, w + 4.0, h + 4.0, -l / 2.0 - 2.0, 2.0 + h / 2.0 - hole / 2.0, w - 20.0, l / 2.0 + 2.0, h - 8.0, 2.0 + up
        );
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        num_after(&check(&m, "temperature(sink)").detail, "temperature is") - 20.0
    };
    let within = rise([100.0, 80.0, 50.0], 34.0, 40.0, 15.0, 15, 9.13);
    let under = rise([120.0, 80.0, 80.0], 34.0, 40.0, 4.0, 11, 3.9);
    assert!((25.0..38.0).contains(&within) && (24.0..34.0).contains(&under), "in the stream {within} K, under it {under} K");
}

/// The air in an open tray that is warm all over hardly moves. Its flow through time, worked out in full (OpenFOAM),
/// has three of them at 20 K over the room with 2.64, 1.81 and 6.88 W, and upside down with 2.47, 1.68 and 5.18; as if
/// their insides stood free, 12 to 16.
#[test]
fn the_air_in_an_open_tray_stays_in_it() {
    for (l, w, deep, heat, over) in [(100, 60, 40, 2.64, false), (100, 60, 15, 1.81, false), (194, 120, 40, 6.88, false), (100, 60, 40, 2.47, true), (100, 60, 15, 1.68, true), (194, 120, 40, 5.18, true)] {
        let src = format!("material metal from al6061 {{ emissivity: 0.02 }}\nambient 20 degC\npart tray material metal {{\n  body = box({}, {}, h: {}) at {{x: 0, y: 0, z: 200}}\n  room = cut box({l}, {w}, h: {}) at {{x: 0, y: 0, z: {}}}\n}}\nheat {heat} W in tray\ncheck temperature(tray) <= 500 degC\n", l + 6, w + 6, deep + 3, deep + 1, if over { 199 } else { 203 });
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        let k = num_after(&check(&m, "temperature(tray)").detail, "temperature is") - 20.0;
        assert!((17.5..23.0).contains(&k), "{l} by {w}, {deep} deep, upside down {over}: {k} K");
    }
}

/// Against the air's flow worked out in full (OpenFOAM), each part at 20 °C round it: a plate with level ribs sheds 0.96 of
/// what it does without; a block with 25 square holes through it; a tray with a plate well over it, and with one just over
/// it; a block in an open box as on a bare floor, 97 °C with its walls 30 mm off and 109 with them 10 mm off. They read 36,
/// 33, 38, 38, 272, 333 and 423 °C.
#[test]
fn ribs_holes_and_lids_do_not_cool_more_than_the_air_can_take() {
    let boxes = |l: &[(&str, [f64; 6])]| l.iter().enumerate().map(|(i, (op, b))| format!("  s{i} = {op}box({}, {}, h: {}) at {{x: {}, y: {}, z: {}}}\n", b[0], b[1], b[2], b[3], b[4], b[5])).collect::<String>();
    let mut ribbed = vec![("", [100.0, 6.0, 100.0, 0.0, 0.0, 100.0])];
    let mut holed = vec![("", [60.0, 60.0, 100.0, 0.0, 0.0, 100.0])];
    for i in 0..10 {
        ribbed.extend([-5.0, 5.0].map(|y| ("add ", [100.0, 4.0, 5.0, 0.0, y, 102.5 + 10.0 * f64::from(i)])));
    }
    for i in 0..25 {
        holed.push(("cut ", [8.0, 8.0, 102.0, -24.0 + 12.0 * f64::from(i % 5), -24.0 + 12.0 * f64::from(i / 5), 99.0]));
    }
    let tray = [("", [55.0, 200.0, 43.0, 0.0, 0.0, 200.0]), ("cut ", [49.0, 194.0, 40.0, 0.0, 0.0, 203.0])];
    let lid = |over: f64| vec![("", [75.0, 220.0, 3.0, 0.0, 0.0, 243.0 + over])];
    let open = |wide: f64, deep: f64| vec![("", [wide + 6.0, wide + 6.0, deep + 3.0, 0.0, 0.0, 100.0]), ("cut ", [wide, wide, deep, 0.0, 0.0, 103.0])];
    let block = vec![("", [40.0, 40.0, 20.0, 0.0, 0.0, 103.0])];
    for (what, part, other, heat, least, most) in [
        ("ribs", ribbed, Vec::new(), 6.0, 58.0, 68.0),
        ("holes", holed, Vec::new(), 6.0, 40.0, 47.0),
        ("a lid far over", tray.to_vec(), lid(45.0), 5.0, 41.0, 47.0),
        ("a lid just over", tray.to_vec(), lid(9.0), 5.0, 42.0, 50.0),
        ("in an open box", block.clone(), open(300.0, 100.0), 3.0, 88.0, 105.0),
        ("its walls 30 off", block.clone(), open(100.0, 50.0), 3.0, 88.0, 105.0),
        ("its walls 10 off", block, open(60.0, 50.0), 3.0, 102.0, 120.0),
    ] {
        let more = if other.is_empty() { String::new() } else { format!("part other material wool {{\n{}}}\n", boxes(&other)) };
        let src = format!("material metal from al6061 {{ emissivity: 0.02 }}\nmaterial wool from al6061 {{ conductivity: 0.001 W/m/K, emissivity: 0.02 }}\nambient 20 degC\npart p material metal {{\n{}}}\n{more}heat {heat} W in p\ncheck temperature(p) <= 500 degC\n", boxes(&part));
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        let t = num_after(&check(&m, "temperature(p)").detail, "temperature is");
        assert!((least..most).contains(&t), "{what}: {t} °C");
    }
}

/// How warm a part gets does not hang on whether something far off is in the design too.
#[test]
fn a_part_by_itself_is_as_warm_as_with_a_crumb_far_off() {
    let warm = |more: &str| {
        let src = format!("material metal from al6061 {{ emissivity: 0.02 }}\nambient 20 degC\npart p material metal {{\n  b = box(60, 80, h: 4)\n  f = add box(2, 80, h: 25) on b.top at [for i in 0..10: {{x: -27 + 6 * i, y: 0}}]\n}}\n{more}heat 6 W in p\ncheck temperature(p) <= 500 degC\n");
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        num_after(&check(&m, "temperature(p)").detail, "temperature is")
    };
    let (alone, with) = (warm(""), warm("part crumb material metal { c = box(6, 6, h: 6) at {x: 150, y: 150, z: 0} }\n"));
    assert!((alone - with).abs() < 0.6, "{alone} {with}");
}

/// A 40 mm fan on a hole 17 mm square blows some 2.8 m³/h through it, not the 4 it does through one of its own size.
#[test]
fn a_fan_on_a_small_hole_blows_less() {
    let blows = |hole: f64| {
        let src = format!("part case material PETG {{\n  body = box(164, 124, h: 64)\n  room = cut box(160, 120, h: 60) at {{x: 0, y: 0, z: 2}}\n  inlet = cut box(10, {hole}, h: {hole}) at {{x: -82, y: 0, z: {}}}\n  outlet = cut box(10, 60, h: 6) at {{x: 82, y: 0, z: 50}}\n}}\nambient 20 degC\nfan 40 mm on case.body.side(-x) toward +x\ncheck airflow(case) >= 1 m3/h\n", 32.0 - hole / 2.0);
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        let d = check(&m, "airflow(case)").detail.clone();
        num_after(&d, "airflow is")
    };
    let (wide, small) = (blows(34.0), blows(17.0));
    assert!((3.7..4.3).contains(&wide) && (2.6..3.1).contains(&small), "{wide} {small}");
}

/// By the textbook (Churchill and Chu for a plate with what of its weight goes along it and for a lying rod,
/// Churchill for a ball): 33, 25.5 and 27.7 K over the room. Cooled step by step of the grid they were 19, 18 and 18.
#[test]
fn slanted_and_round_parts_are_cooled_as_wholes() {
    for (shape, heat, least, most) in [
        ("sweep(rect(100, 4), along: path([0, 0, 200], [70.7, 0, 270.7]))", 4.0, 31.0, 37.0),
        ("cylinder(d: 50, h: 150) at {x: 0, y: 0, z: 200} along +x", 4.0, 25.0, 29.0),
        ("sphere(d: 60) at {x: 0, y: 0, z: 200}", 2.0, 27.0, 32.0),
    ] {
        let src = format!("material metal from al6061 {{ emissivity: 0.02 }}\nambient 20 degC\npart p material metal {{ c = {shape} }}\nheat {heat} W in p\ncheck temperature(p) <= 500 degC\n");
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        let c = check(&m, "temperature(p)");
        let rise = num_after(&c.detail, "temperature is") - 20.0;
        assert!((least..most).contains(&rise), "{shape}: {rise} K, {}", c.detail);
    }
}

#[test]
fn a_fan_moves_far_more_air_than_the_stack_effect() {
    let base = "part case material PETG {\n  body = box(80, 80, h: 50)\n  void = shell 2.5\n  grille = cut slot(30, 3) on body.side(-x) at {z: 13}, {z: 19}, {z: 25}, {z: 31}, {z: 37} through wall\n  out = cut slot(30, 6) on body.side(+x) at {z: 40} through wall\n}\npart board reference {\n  pcb = box(50, 40, h: 2) at {x: 0, y: 0, z: 10}\n}\nheat 3 W in board\ncheck airflow(case) >= 1 m3/h\ncheck air_rise(case) <= 10 K\n";
    let still = evaluate(base);
    let fanned_src = format!("{base}fan 40 mm on case.body.side(-x) toward +x\n");
    let fanned = evaluate(&fanned_src);
    assert_eq!(fanned.errors(), 0, "{}", rendered(&fanned, &fanned_src));
    let q0 = num_after(&check(&still, "airflow(case)").detail, "airflow is");
    let q1 = num_after(&check(&fanned, "airflow(case)").detail, "airflow is");
    assert!(q1 > 20.0 * q0, "fan {q1} m³/h vs stack {q0} m³/h");
    // A 40 mm fan moves at most its free-air 10.2 m³/h.
    assert!(q1 > 1.0 && q1 <= 10.2, "{q1}");
    assert!(check(&fanned, "air_rise(case)").pass.is_none() && check(&fanned, "air_rise(case)").detail.contains("only an estimate, so no pass: it keeps the limit"), "{}", check(&fanned, "air_rise(case)").detail);
    assert!(check(&fanned, "airflow(case)").detail.contains("40 mm fan"), "{}", check(&fanned, "airflow(case)").detail);
}

// ---------------------------------------------------------------------------------------------
// Water.

#[test]
fn a_tray_drains_through_its_hole_about_as_torricelli_says() {
    // Tray on feet so the hole drains away: basin 74 x 54, 12 deep, an 8 mm hole in the middle.
    let src = "part tray material PETG {\n  base = box(80, 60, h: 15) at {x: 0, y: 0, z: 5}\n  dish = cut pocket(inset: 3, depth: 12) on base.top\n  drain = cut hole(d: 8) on dish.floor at {x: 0, y: 0} through\n  feet = add box(4, 4, h: 5) on base.bottom at corners(70, 50)\n}\ncheck drain_time(tray) <= 30 s\ncheck water_left(tray) <= 20 ml\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let c = check(&m, "drain_time(tray)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    let t = num_after(&c.detail, "drain_time is");
    // Torricelli against the capillary head h = 4σ/(ρ g d) that holds water over the hole:
    // A dz/dt = −cd a √(2 g (z − h)), so t = A / (cd a) √(2 (H − h) / g).
    let a_basin = 74.0 * 54.0 - std::f64::consts::PI * 16.0;
    let a_hole = std::f64::consts::PI * 16.0;
    let held = 4.0 * 0.0728 / (1000.0 * G * 0.008) * 1000.0;
    let exact = a_basin / (0.61 * a_hole) * (2.0 * (12.0 - held) / (G * 1000.0)).sqrt();
    close(t, exact, 0.15, "drain time");
    assert!(c.detail.contains("on `tray.dish.floor`"), "the basin is named by its face: {}", c.detail);
    // Sitting flat on the counter the same hole has nowhere to drain.
    let flat = src.replace(" at {x: 0, y: 0, z: 5}", "").replace("  feet = add box(4, 4, h: 5) on base.bottom at corners(70, 50)\n", "");
    let m = evaluate(&flat);
    let c = check(&m, "drain_time(tray)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.starts_with("drain_time is never"), "{}", c.detail);
    assert!(c.detail.contains("raise the part on feet"), "{}", c.detail);
}

// ---------------------------------------------------------------------------------------------
// Expansion.

#[test]
fn a_steel_axle_in_a_pla_bore_binds_when_the_clearance_is_less_than_the_shrinkage() {
    let src = |bore: f64| format!("part axle material steel {{\n  a = cylinder(d: 8, h: 40)\n}}\npart wheel material PLA {{\n  w = cylinder(d: 30, h: 10) at {{x: 0, y: 0, z: 15}}\n  bore = cut hole(d: {bore}) on w.top through\n}}\ncheck thermal_fit(axle, wheel, -20 degC..60 degC)\n");
    let ok = evaluate(&src(8.1));
    let c = check(&ok, "thermal_fit");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("axle.a.side in wheel.bore"), "names the faces: {}", c.detail);
    // (α_PLA − α_steel) · d per °C, the PLA bore shrinking faster when cold.
    let per = num_after(&c.detail, "(+");
    close(per, (68e-6 - 12e-6) * 8.0, 0.25, "clearance change per °C");
    // 0.01 mm of clearance at 20 °C is gone 40 °C colder.
    let tight = evaluate(&src(8.01));
    let c = check(&tight, "thermal_fit");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("BINDS"), "{}", c.detail);
}

// ---------------------------------------------------------------------------------------------
// Standing, pushing, dropping.

const LAMP: &str = "part lamp material PLA {\n  base = cylinder(d: 60, h: 10)\n  pole = add cylinder(d: 10, h: 200) on base.top\n}\n";

#[test]
fn the_push_that_tips_a_lamp_is_its_weight_times_lever_over_height() {
    let src = format!("{LAMP}check stays_upright(lamp, push: 0.05 N)\ncheck stays_upright(lamp, push: 1 N)\ncheck survives_drop(lamp, from: 1 m)\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let soft = check(&m, "stays_upright(lamp, push: 0.05 N)");
    assert_eq!(soft.pass, Some(true), "{}", soft.detail);
    let hard = check(&m, "stays_upright(lamp, push: 1 N)");
    assert_eq!(hard.pass, Some(false), "{}", hard.detail);
    let grams = num_after(&hard.detail, "(");
    let tip = num_after(&hard.detail, "tips at");
    // F = W · r / h with the centre of mass on the axis, r = 30 mm, pushed at the top (210 mm).
    close(tip, grams * 1e-3 * G * 30.0 / 210.0, 0.08, "tip force");
    // The drop: m g h of energy, from the as-modelled landing.
    let d = check(&m, "survives_drop");
    close(num_after(&d.detail, "m/s with"), grams * 1e-3 * G * 1.0, 0.02, "drop energy (J)");
    assert!(d.detail.contains("energy method"), "{}", d.detail);
}

#[test]
fn a_push_near_the_limit_is_confirmed_by_a_run_with_momentum() {
    // A squat block 60 x 60 x 20: tips at W·30/20, slides first at 0.3 W, so a push of 0.32 W
    // slides it (the run says it stays upright).
    let src = "part blk material PLA {\n  b = box(60, 60, h: 20)\n}\ncheck stays_upright(blk, push: 0.25 N, toward: +x)\ncheck stays_upright(blk, push: 50 N, toward: +x, dynamic: true)\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let a = check(&m, "stays_upright(blk, push: 0.25 N");
    assert_eq!(a.pass, Some(true), "{}", a.detail);
    let b = check(&m, "stays_upright(blk, push: 50 N");
    assert!(b.detail.contains("rigid-body dynamics"), "asked for a run: {}", b.detail);
}

#[test]
fn on_a_slope_steeper_than_its_tip_angle_it_falls_over() {
    // Lamp: centre of mass about 70 mm up over a 30 mm radius: tips past ~23 deg.
    let src = format!("{LAMP}check stays_put(lamp, slope: 10 deg)\ncheck stays_put(lamp, slope: 40 deg)\n");
    let m = evaluate(&src);
    let ok = check(&m, "stays_put(lamp, slope: 10 deg)");
    assert_eq!(ok.pass, Some(true), "{}", ok.detail);
    assert!(ok.detail.contains("rigid-body dynamics"), "{}", ok.detail);
    let steep = check(&m, "stays_put(lamp, slope: 40 deg)");
    assert_eq!(steep.pass, Some(false), "{}", steep.detail);
    assert!(steep.detail.contains("TIPS OVER"), "{}", steep.detail);
}

// ---------------------------------------------------------------------------------------------
// Mechanisms.

/// A 60 x 40 x 4 lid hinged along the back edge of a 20 mm high box, opening upward.
const BOX_LID: &str = "part base material PLA {\n  b = box(60, 40, h: 20)\n}\npart lid material PLA {\n  l = box(60, 40, h: 4) at {x: 0, y: 0, z: 20}\n}\nassembly {\n  lid hinge -x at {x: 0, y: 20, z: 22} range [0, 110]\n}\n";

#[test]
fn a_lid_on_a_hinge_balance_holding_torque_and_drive() {
    let src = format!("{BOX_LID}check holds_at(lid, 60, friction: 5 N*mm)\ncheck holds_at(lid, 30, friction: 0.5 N*mm)\ncheck cycle(lid)\ncheck drive_torque(lid) <= 100 N*mm\ncheck drive_time(lid, motor: 50 N*mm, speed: 30 rpm) <= 3 s\ncheck drive_time(lid, motor: 1 N*mm, speed: 30 rpm) <= 3 s\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    // The lid: 60 x 40 x 4 PLA, centre of mass 20 mm from the hinge line.
    let grams = 60.0 * 40.0 * 4.0 * 1.24e-3;
    let flat = grams * 1e-3 * G * 20.0; // N·mm
    let bal = m.notes.iter().find(|n| n.starts_with("balance: `lid`")).unwrap_or_else(|| panic!("{:?}", m.notes));
    close(num_after(bal, "up to"), flat, 0.03, "gravity torque, lid flat");
    close(num_after(bal, "from the axis, inertia"), grams * (20.0f64.powi(2) + (40.0f64.powi(2) + 4.0f64.powi(2)) / 12.0), 0.05, "inertia about the hinge (g·mm²)");
    let held = check(&m, "holds_at(lid, 60");
    assert_eq!(held.pass, Some(true), "{}", held.detail);
    close(num_after(&held.detail, "with"), flat * 60f64.to_radians().cos(), 0.05, "gravity torque at 60°");
    let falls = check(&m, "holds_at(lid, 30");
    assert_eq!(falls.pass, Some(false), "{}", falls.detail);
    assert!(falls.detail.contains("swings to its stop at 0°"), "{}", falls.detail);
    let cyc = check(&m, "cycle(lid)");
    assert_eq!(cyc.pass, Some(true), "{}", cyc.detail);
    let dt = check(&m, "drive_torque(lid)");
    assert_eq!(dt.pass, Some(true), "{}", dt.detail);
    close(num_after(&dt.detail, "drive_torque is"), flat, 0.05, "input torque to lift the lid");
    let fast = check(&m, "drive_time(lid, motor: 50");
    assert_eq!(fast.pass, Some(true), "{}", fast.detail);
    // 110° at no more than the free speed: at least 110/180 s.
    assert!(num_after(&fast.detail, "drive_time is") >= 110.0 / 180.0 * 0.98, "{}", fast.detail);
    let weak = check(&m, "drive_time(lid, motor: 1 N");
    assert_eq!(weak.pass, Some(false), "a 1 N·mm motor cannot lift a {flat} N·mm lid: {}", weak.detail);
    assert!(weak.detail.starts_with("drive_time is never"), "{}", weak.detail);
}

#[test]
fn a_hinge_that_swings_into_its_box_collides_over_the_cycle() {
    let src = format!("{}check cycle(lid)\n", BOX_LID.replace("hinge -x", "hinge +x"));
    let m = evaluate(&src);
    let c = check(&m, "cycle(lid)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("collision"), "{}", c.detail);
}

#[test]
fn a_wheel_with_its_mass_off_the_axle_is_unbalanced_by_m_times_e() {
    let src = "part frame reference fixed {\n  f = box(10, 10, h: 10) at {x: 0, y: 30, z: 0}\n}\npart wheel material PLA {\n  w = cylinder(d: 40, h: 6) at {x: 3, y: 0, z: 40} along +y\n}\nassembly {\n  wheel hinge +y at {x: 0, y: 0, z: 40} range [0, 360]\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let n = m.notes.iter().find(|n| n.starts_with("balance: `wheel`")).unwrap_or_else(|| panic!("{:?}", m.notes));
    let grams = std::f64::consts::PI * 400.0 * 6.0 * 1.24e-3;
    close(num_after(n, "unbalance"), grams * 3.0, 0.03, "unbalance g·mm");
    assert!(n.contains("it spins"), "{n}");
}

// ---------------------------------------------------------------------------------------------
// Poses, load cases, heavy solids.

#[test]
fn tip_angle_follows_the_pose_and_the_load_case() {
    let src = format!(
        "{BOX_LID}loadcase lean {{\n  load 2 N at base.b.top toward +y\n}}\ncheck tip_angle(base, pose: \"lid=0\") >= 1 deg\ncheck tip_angle(base, pose: \"lid=110\") >= 1 deg\ncheck tip_angle(base, case: lean) >= 1 deg\n"
    );
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let shut = num_after(&check(&m, "tip_angle(base, pose: \"lid=0\")").detail, "tip_angle is");
    let open = num_after(&check(&m, "tip_angle(base, pose: \"lid=110\")").detail, "tip_angle is");
    // Shut, the centre of mass is over the middle: atan(20 / h) for the 40 mm depth.
    let (mb, ml) = (60.0 * 40.0 * 20.0, 60.0 * 40.0 * 4.0);
    let h = (mb * 10.0 + ml * 22.0) / (mb + ml);
    close(shut, (20.0f64 / h).atan().to_degrees(), 0.03, "tip angle, lid shut");
    // Open past upright, the lid hangs behind the hinge: the back edge is closer.
    assert!(open < shut, "open {open} vs shut {shut}");
    let lean = check(&m, "tip_angle(base, case: lean)");
    assert!(lean.detail.contains("under case lean"), "{}", lean.detail);
    assert!(num_after(&lean.detail, "tip_angle is") < shut, "a sideways push makes it easier to tip: {}", lean.detail);
}

#[test]
fn a_heavy_solid_block_is_told_to_hollow_out_unless_its_weight_is_wanted() {
    let solid = "part block material PLA {\n  b = box(100, 100, h: 60)\n}\n";
    let m = evaluate(solid);
    let w = m.diags.iter().find(|d| d.code == "W0670").unwrap_or_else(|| panic!("{}", rendered(&m, solid)));
    assert!(w.render(solid, "t.weave").contains("void = shell 3"), "{}", w.render(solid, "t.weave"));
    // Deeper than 5 mm in a 100 x 100 x 60 block: 90 x 90 x 50 of it, 67.5%.
    let share = num_after(&w.message, "and");
    assert!((share - 67.5).abs() <= 4.0, "core share {share}% vs 67.5%: {}", w.message);
    let hollow = "part block material PLA {\n  b = box(100, 100, h: 60)\n  void = shell 3\n}\n";
    assert!(!evaluate(hollow).diags.iter().any(|d| d.code == "W0670"));
    let wanted = format!("{solid}check mass(block) >= 400 g\n");
    assert!(!evaluate(&wanted).diags.iter().any(|d| d.code == "W0670"));
    let small = "part block material PLA {\n  b = box(30, 30, h: 30)\n}\n";
    assert!(!evaluate(small).diags.iter().any(|d| d.code == "W0670"), "a 33 g block is not worth hollowing");
}

#[test]
fn simulated_results_are_coded_and_the_digest_is_repeatable() {
    let src = format!("{BOX_LID}ambient 30 degC\nheat 1 W in base\ncheck temperature(base) <= 80 degC\ncheck cycle(lid)\n");
    let a = evaluate(&src);
    let b = evaluate(&src);
    let norm = |m: &Model| digest(m, &src, "t.weave").lines().skip(1).collect::<Vec<_>>().join("\n");
    assert_eq!(norm(&a), norm(&b), "the same design gives the same digest");
    let d = digest(&a, &src, "t.weave");
    assert!(d.contains("[C0400]") && d.contains("[C0421]"), "{d}");
    assert!(a.notes.iter().any(|n| n.starts_with("simulations: 2 checks")), "{:?}", a.notes);
    for s in ["temperature", "keeps_shape", "air_rise", "airflow", "drain_time", "water_left", "thermal_fit", "stays_upright", "stays_put", "survives_drop", "cycle", "drive_torque", "holds_at", "one_way", "drive_time", "heating_time", "cooling_time", "heat_stress", "heat_deflection", "heat_safety", "natural_frequency", "resonance_gap", "flex(", "flex_strain", "flex_force", "assembly_stress", "assembly_safety", "joint_gap", "spare_material"] {
        assert!(ploceus_eval::physics::docs().contains(s), "`ploceus docs sim` covers {s}");
    }
}

#[test]
fn the_simulation_examples_answer_every_check_with_a_code() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (name, failing) in [("vented_enclosure", vec!["keeps_shape(case, case: parked)"]), ("soap_dish", vec![]), ("hinged_box", vec![])] {
        let path = root.join(format!("examples/{name}.weave"));
        let src = std::fs::read_to_string(&path).unwrap();
        let m = ploceus_eval::evaluate_in(&src, path.parent());
        assert_eq!(m.errors(), 0, "{name}: {}", rendered(&m, &src));
        assert!(m.diags.is_empty(), "{name}: {}", rendered(&m, &src));
        for c in &m.checks {
            assert!(c.pass.is_some() || ploceus_eval::estimates::kept(c), "{name}: `{}` was not answered: {}", c.text, c.detail);
            assert_eq!(c.pass == Some(false), failing.contains(&c.text.as_str()), "{name}: `{}`: {}", c.text, c.detail);
        }
        let d = digest(&m, &src, &format!("{name}.weave"));
        assert!(!d.contains("C0999") && !d.contains("N0999"), "{name}: every result has its own code:\n{d}");
    }
}

/// The air keeps the limit in the first case and misses it in the second: that is a miss.
#[test]
fn an_estimate_in_one_case_hides_no_miss_in_another() {
    let of = |second: &str| {
        let src = format!("part case material PETG {{\n  body = box(80, 60, h: 40)\n  void = shell 2.5\n  low = cut slot(20, 4) on body.side(-x) at {{z: 8}} through wall\n  high = cut slot(20, 4) on body.side(+x) at {{z: 32}} through wall\n}}\npart board reference {{\n  pcb = box(50, 40, h: 2) at {{x: 0, y: 0, z: 10}}\n}}\nambient 25 degC\nloadcase idle {{ heat 0.5 W in board }}\nloadcase busy {{ heat {second} W in board }}\ncheck air_rise(case) <= 30 K\n");
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        check(&m, "air_rise(case)").clone()
    };
    let (kept, missed) = (of("0.8"), of("8"));
    assert!(ploceus_eval::estimates::kept(&kept), "{}", kept.detail);
    assert!(missed.pass == Some(false) && missed.detail.contains("busy"), "{}", missed.detail);
}

/// A motor turns all of a linkage, and the weight of all of it turns the crank let go. (By the crank and what is mounted
/// on it alone, a steel rocker made no difference.) Against the same worked out from the sizes with scipy: 40 of them
/// agree to what is shown.
#[test]
fn a_linkage_is_run_with_all_that_moves() {
    let src = "part crank material PLA {\n  b = polygon([-3, -3], [3, -3], [3, 33], [-3, 33], h: 4) at {x: 0, y: 0, z: 0} along -y\n}\npart coupler material PLA {\n  b = box(96, 4, h: 6) at {x: 45, y: -7, z: 27}\n}\npart rocker material STUFF {\n  b = box(6, 4, h: 36) at {x: 90, y: -12, z: -3}\n}\nassembly {\n  crank hinge -y at {x: 0, y: 0, z: 0} range [0, 360]\n  coupler hinge -y at {x: 0, y: 0, z: 30} on crank\n  rocker hinge -y at {x: 90, y: 0, z: 0}\n  coupler hinge -y at {x: 90, y: 0, z: 30} on rocker\n}\ncheck drive_time(crank, motor: 60 N*mm, speed: 20 rad/s) <= 0.0001 s\ncheck holds_at(crank, 90, friction: 0.7 N*mm)\n";
    // A parallelogram: crank and rocker turn alike, and the coupler goes round without turning.
    let g = 9.80665;
    let mass = |rho: f64, long: f64| rho * long * 6.0 * 4.0 * 1e-6;
    for (stuff, rho) in [("PLA", 1.24), ("steel", 7.85)] {
        let m = evaluate(&src.replace("STUFF", stuff));
        let (a, b, c) = (mass(1.24, 36.0), mass(1.24, 96.0), mass(rho, 36.0));
        let falls = check(&m, "holds_at(crank, 90");
        let turning = (a * 15.0 + b * 30.0 + c * 15.0) * g;
        assert!((num_after(&falls.detail, "with all that moves with it (") - (a + b + c) * 1e3).abs() < 0.02 * (a + b + c) * 1e3, "{}", falls.detail);
        assert!((num_after(&falls.detail, " g) with") - turning).abs() < 0.03 * turning, "{turning}: {}", falls.detail);
        assert_eq!(falls.pass, Some(turning <= 0.7), "{}", falls.detail);
        // Its equation, stepped through: J q'' = the motor's line + gravity, from upright round once.
        let bar = |m: f64| m * (36.0 * 36.0 + 36.0) / 12.0 + m * 225.0;
        let j = bar(a) + bar(c) + b * 900.0;
        let (mut q, mut v, mut t, h) = (0.0f64, 0.0f64, 0.0, 1e-6);
        while q < std::f64::consts::TAU {
            v += h * 1e3 * (60.0 * (1.0 - v / 20.0) + turning * q.sin()) / j;
            q += h * v;
            t += h;
        }
        let says = num_after(&check(&m, "drive_time(crank").detail, "drive_time is");
        assert!((says / t - 1.0).abs() < 0.01, "{stuff}: {says} s, {t}");
    }
}

/// A joint nothing stops is not said to hit a stop where its first turn ends, though what it drives never comes round
/// (a ratio of 0.37); it comes to rest wherever the weight has it.
#[test]
fn a_joint_without_stops_goes_on_past_its_first_turn() {
    // Two bars hung to one side. From 200 degrees (down and to the left) the arm swings up past 360 and back, and rests
    // where neither turns it: found here by the energy left, stepped through degree by thousandth of a degree.
    let src = "part arm material PLA {\n  b = box(60, 4, h: 6) at {x: 30, y: 0, z: -3}\n}\npart geared material PLA {\n  b = box(60, 4, h: 6) at {x: 30, y: 0, z: 97}\n}\nassembly {\n  arm hinge -y at {x: 0, y: 0, z: 0} continuous\n  geared hinge -y at {x: 0, y: 0, z: 100} follows arm ratio 0.37\n}\ncheck holds_at(arm, 350, friction: 0.05 N*mm)\n";
    let m = evaluate(src);
    let c = check(&m, "holds_at");
    let weight = 1.24 * 60.0 * 4.0 * 6.0 * 1e-6 * G * 1e3 * 30.0 / 1e3;
    let push = |q: f64| -weight * (q.to_radians().cos() + 0.37 * (0.37 * q).to_radians().cos());
    let (mut q, mut way) = (350.0f64, push(350.0).signum());
    for _ in 0..1000 {
        let mut left = 0.0;
        while left >= 0.0 {
            left += (push(q) * way - 0.05) * 1e-3;
            q += way * 1e-3;
        }
        if push(q).abs() <= 0.05 {
            break;
        }
        way = push(q).signum();
    }
    assert!((num_after(&c.detail, "comes to rest at") - q).abs() <= 1.0 && !c.detail.contains("stop"), "{q}: {}", c.detail);
    close(num_after(&c.detail, " g) with"), push(350.0).abs(), 0.03, "gravity");
}

/// A flange that only touches its follower's side is no part of the cam, nor is a wider step beside it on a cam thicker
/// than the follower: how far it lifts is told by what turns under the follower.
#[test]
fn a_cam_is_what_its_follower_rides_on() {
    for (disc, wide) in [("h: 6) at {x: 5, y: 0, z: 0}", "z: 6"), ("h: 10) at {x: 5, y: 0, z: -2}", "z: 8")] {
        let src = format!("part shaft material PLA {{\n  disc = cylinder(d: 30, {disc}\n  flange = add cylinder(d: 60, h: 3) at {{x: 0, y: 0, {wide}}}\n}}\npart lifter material PLA {{\n  rod = box(8, 10, h: 6) at {{x: 0, y: 20, z: 0}}\n}}\nassembly {{\n  shaft hinge +z at {{x: 0, y: 0, z: 0}} range [0, 360]\n  lifter slide +y cam shaft\n}}\ncheck cycle(shaft)\n");
        let m = evaluate(&src);
        let c = check(&m, "cycle");
        assert!(c.detail.contains("`lifter` ranges -5 mm to 5 mm"), "{disc}: {} {}", c.detail, rendered(&m, &src));
    }
}

/// A narrow wall goes over its long side however it is turned: 1.24 g/cm3, 10 x 100 x 60 mm, pushed at the top. (Tried
/// 22.5 degrees apart and measured to the corner that reaches furthest, turned by 11 it held three times as much.)
#[test]
fn a_narrow_wall_tips_as_easily_turned() {
    let tips = 1.24e-6 * 60_000.0 * G * 1e3 / 1e3 * 5.0 / 60.0;
    for turned in [0.0, 11.25, 37.0, 80.0] {
        let src = format!("part wall material PLA {{\n  b = box(10, 100, h: 60) spin {turned} deg\n}}\ncheck stays_upright(wall, push: 0.12 N)\ncheck stays_upright(wall, push: 0.12 N, toward: +x)\ncheck stays_put(wall, slope: 12 deg)\n");
        let m = evaluate(&src);
        let push = check(&m, "stays_upright(wall, push: 0.12 N)");
        assert_eq!(push.pass, Some(false), "turned {turned}: {}", push.detail);
        assert!((num_after(&push.detail, "tips at") - tips).abs() < 0.006, "turned {turned}, {tips} N: {}", push.detail);
        // Straight along x it goes over the same edge, at a slant: as far as the edge is that way (or the short side's).
        let slant = f64::to_radians(turned);
        let far = (5.0 / slant.cos()).min(50.0 / slant.sin().max(1e-9));
        close(num_after(&check(&m, "stays_upright(wall, push: 0.12 N, toward").detail, "centre of mass is"), far, 0.02, "to the edge along x");
        let slope = check(&m, "stays_put(wall, slope: 12 deg)");
        assert!(slope.pass == Some(false) && (num_after(&slope.detail, "tips past") - 9.5).abs() < 0.06, "turned {turned}: {}", slope.detail);
    }
}

/// A linkage's bar that grazes a post by 0.3 mm in passing runs into it, fixed or not, and one that clears it by as much
/// is said to by how much. (A part marked `fixed` was left out, and the rest only looked at every 12 degrees.)
#[test]
fn a_linkage_sees_what_it_grazes() {
    // A parallelogram: the bar goes round without turning, its top at 3 mm over the pins, 33 at most.
    for (fixed, gap) in [("fixed ", -0.3), ("", -0.3), ("fixed ", 0.3), ("", 0.3)] {
        let src = format!("part crank material PLA {{\n  b = box(36, 4, h: 6) at {{x: 15, y: 0, z: -3}}\n}}\npart bar material PLA {{\n  b = box(96, 4, h: 6) at {{x: 75, y: 6, z: -3}}\n}}\npart rocker material PLA {{\n  b = box(36, 4, h: 6) at {{x: 105, y: 0, z: -3}}\n}}\npart post material PLA {fixed}{{\n  b = box(4, 4, h: 10) at {{x: 45, y: 6, z: {}}}\n}}\nassembly {{\n  crank hinge -y at {{x: 0, y: 0, z: 0}} range [0, 360]\n  bar hinge -y at {{x: 30, y: 0, z: 0}} on crank\n  rocker hinge -y at {{x: 90, y: 0, z: 0}}\n  bar hinge -y at {{x: 120, y: 0, z: 0}} on rocker\n}}\ncheck cycle(crank)\n", 33.0 + gap);
        let m = evaluate(&src);
        let c = check(&m, "cycle");
        assert_eq!(c.pass, Some(gap > 0.0), "{fixed}{gap}: {}", c.detail);
        assert_eq!(m.diags.iter().any(|d| d.code == "W0720"), gap < 0.0, "{fixed}{gap}: {}", rendered(&m, &src));
        if gap > 0.0 {
            assert!(c.detail.contains("at 0.3 mm when"), "{fixed}: {}", c.detail);
        }
    }
}

/// A hub printed with its bore lying down is pulled apart between its layers, and a tube grips less than a rod.
#[test]
fn a_press_fit_counts_the_layers_and_the_hole_through_the_shaft() {
    let src = |side: &str, cut: &str| format!("part pin material steel {{\n  b = cylinder(d: 10, h: 30) at {{x: 0, y: 0, z: -5}}\n{cut}}}\npart hub material PLA print: {side} {{\n  b = cylinder(d: 16, h: 20)\n  opening = cut cylinder(d: 9.88, h: 40) at {{x: 0, y: 0, z: -10}}\n}}\ncheck thermal_fit(pin, hub, 19 degC..21 degC)\n");
    let said = |s: String| { let m = evaluate(&s); let c = check(&m, "thermal_fit").clone(); (c.pass, c.detail) };
    let (up, up_said) = said(src("-z", ""));
    let (flat, flat_said) = said(src("-x", ""));
    assert_eq!((up, flat), (Some(true), Some(false)), "{up_said}\n{flat_said}");
    assert!(flat_said.contains("pulls its layers apart"), "{flat_said}");
    let (_, tube) = said(src("-z", "  opening = cut cylinder(d: 9, h: 60) at {x: 0, y: 0, z: -10}\n"));
    let holds = |s: &str| s.split("MPa, holds ").nth(1).and_then(|t| t.split("..").next()).and_then(|t| t.parse::<f64>().ok()).unwrap();
    assert!(holds(&tube) < 0.96 * holds(&up_said), "{tube}\n{up_said}");
}

/// A bar between two walls is found whichever way it lies, and two parts that only touch are not said to have play.
#[test]
fn a_bar_between_walls_is_found_at_any_angle_and_no_play_is_made_up() {
    // 40 mm of PLA in steel grows 40 * (68 - 11.1)e-6 * 25 = 0.057 mm more than its room by 45 degC.
    let src = |room: f64, spin: f64| format!("part bar material PLA {{\n  b = box(40, 12, h: 8) at {{x: 0, y: 0, z: 10}} spin {spin}\n}}\npart frame material steel {{\n  b = box(70, 12, h: 30) spin {spin}\n  opening = cut box({}, 14, h: 40) at {{x: 0, y: 0, z: 10}} spin {spin}\n}}\ncheck thermal_fit(bar, frame, 20 degC..45 degC)\n", 40.0 + room);
    for spin in [0.0, 30.0] {
        for (room, holds) in [(0.05, false), (0.065, true)] {
            let c = check(&evaluate(&src(room, spin)), "thermal_fit").clone();
            assert_eq!(c.pass, Some(holds), "{spin} {room}: {}", c.detail);
            assert!(c.detail.contains("between the walls"), "{}", c.detail);
        }
    }
    let c = check(&evaluate("part bar material PLA {\n  b = box(40, 12, h: 8) at {x: 0, y: 0, z: 10}\n}\npart plate material steel {\n  b = box(70, 12, h: 10)\n}\ncheck thermal_fit(bar, plate, 20 degC..45 degC)\n"), "thermal_fit").clone();
    assert!(c.pass.is_none() && c.detail.contains("not known"), "{:?} {}", c.pass, c.detail);
}

/// Small holes in a big tray: each is as big as it is drawn, whatever the grid the water is worked out on, and equal
/// ones run dry together.
#[test]
fn small_holes_in_a_big_tray_drain_it_as_fast_as_they_are_big() {
    for holes in [&[(31.3, 12.7)][..], &[(-61.3, 8.2), (2.9, -7.7), (70.1, 3.4)]] {
        let cut: String = holes.iter().enumerate().map(|(k, (x, y))| format!("  d{k} = cut cylinder(d: 4, h: 20) at {{x: {x}, y: {y}, z: -5}}\n")).collect();
        let feet: String = [(-1, -1), (1, -1), (-1, 1), (1, 1)].iter().enumerate().map(|(k, (x, y))| format!("  f{k} = add box(4, 4, h: 6) at {{x: {}, y: {}, z: -5}}\n", 90 * x, 60 * y)).collect();
        let src = format!("part tray material PLA {{\n  b = box(226, 166, h: 28)\n  opening = cut box(220, 160, h: 30) at {{x: 0, y: 0, z: 3}}\n{cut}{feet}}}\ncheck drain_time(tray) <= 1000 s\n");
        let m = evaluate(&src);
        let c = check(&m, "drain_time");
        // Torricelli over what surface tension holds back: 4 * 0.072 / (rho g d) = 7.34 mm.
        let exact = 220.0 * 160.0 / (0.61 * holes.len() as f64 * std::f64::consts::PI * 4.0) * (2.0 * (25.0 - 7.34) / 9806.65f64).sqrt();
        let read = |t: &str, unit: &str, s: f64| t.split_once(unit).and_then(|n| n.0.parse::<f64>().ok()).map(|n| n * s);
        let after = c.detail.split(" in ").find_map(|t| read(t, " s,", 1.0).or(read(t, " min,", 60.0))).unwrap_or(0.0);
        close(after, exact, 0.03, &c.detail);
    }
}
