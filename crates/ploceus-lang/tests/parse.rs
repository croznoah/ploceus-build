use ploceus_lang::ast::*;
use ploceus_lang::check;

fn errors(src: &str) -> Vec<String> {
    check(src).1.iter().map(|d| d.render(src, "t.weave")).collect()
}

#[test]
fn example_enclosure_parses_and_resolves() {
    let src = include_str!("../../../examples/pcb_enclosure.weave");
    let (file, diags) = check(src);
    let rendered: Vec<String> = diags.iter().map(|d| d.render(src, "pcb_enclosure.weave")).collect();
    assert!(diags.is_empty(), "{}", rendered.join("\n"));
    let parts: Vec<&Part> = file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p) } else { None }).collect();
    assert_eq!(parts.iter().map(|p| p.name.name.as_str()).collect::<Vec<_>>(), ["pcb", "plug", "box", "nuts_front", "nuts_back", "lid"]);
    let bx = parts[2];
    let names: Vec<&str> = bx.features.iter().map(|f| f.name.name.as_str()).collect();
    assert_eq!(names, ["body", "cavity", "bosses", "taps", "screws", "nuts", "load_f", "load_b", "posts", "pilots", "usb", "vents", "foot"]);
    // The vents feature spans several lines and keeps all its clauses.
    let FeatureOp::Shape { mode, clauses, .. } = &bx.features[11].op else { panic!() };
    assert_eq!(*mode, Mode::Cut);
    let kws: Vec<&str> = clauses.iter().map(|c| c.kw.name.as_str()).collect();
    assert_eq!(kws, ["on", "at", "through"]);
    let params = file.items.iter().filter(|i| matches!(i, Item::Param(_))).count();
    assert_eq!(params, 19);
}

#[test]
fn units_bind_to_numbers() {
    let (file, d) = check("let a = 3 mm + 2 inch\nlet b = 30deg\nlet c = 1.5e1 cm3\n");
    assert!(d.is_empty());
    let Item::Let { value, .. } = &file.items[0] else { panic!() };
    let ExprKind::Binary { lhs, rhs, .. } = &value.kind else { panic!() };
    assert_eq!(lhs.kind, ExprKind::Num { value: 3.0, unit: Some("mm".into()) });
    assert_eq!(rhs.kind, ExprKind::Num { value: 2.0, unit: Some("inch".into()) });
}

#[test]
fn spec_words_are_one_argument() {
    let (file, d) = check("part p {\n  a = box(10, 10, h: 5)\n  b = cut hole(M3 countersunk clearance, depth: 4) on a.top\n}\n");
    assert!(d.is_empty(), "{d:?}");
    let Item::Part(p) = &file.items[0] else { panic!() };
    let FeatureOp::Shape { shape, .. } = &p.features[1].op else { panic!() };
    let ExprKind::Call { args, .. } = &shape.kind else { panic!() };
    assert_eq!(args[0].value.kind, ExprKind::Words(vec!["M3".into(), "countersunk".into(), "clearance".into()]));
    assert_eq!(args[1].name.as_ref().unwrap().name, "depth");
}

#[test]
fn unknown_names_suggest_fixes() {
    let e = errors("param wall = 2\npart p {\n  a = box(10, 10, h: wal * 2)\n}\n");
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].contains("unknown name `wal`") && e[0].contains("did you mean `wall`?"), "{}", e[0]);
    assert!(e[0].contains("t.weave:3:"), "{}", e[0]);
}

#[test]
fn first_feature_rules() {
    let e = errors("part p {\n  a = add box(1, 1, h: 1)\n  b = box(2, 2, h: 2)\n}\n");
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(e[0].contains("first feature"));
    assert!(e[1].contains("must say how it changes the body"));
}

#[test]
fn reports_several_syntax_errors_at_once() {
    let src = "part p {\n  a = box(10, 10 h: 5)\n  b = cut hole(d: 3) onn a.top\n}\nparm x = 3\n";
    let e = errors(src);
    assert_eq!(e.len(), 3, "{}", e.join("\n"));
    assert!(e[0].contains("separate arguments with commas"), "{}", e[0]);
    assert!(e[1].contains("did you mean `on`?"), "{}", e[1]);
    assert!(e[2].contains("did you mean `param`?"), "{}", e[2]);
}

#[test]
fn continuation_lines_need_deeper_indent() {
    let src = "part p {\n  a = box(10, 10, h: 5)\n  b = cut hole(d: 3)\n      on a.top\n  c = cut hole(d: 2) on a.top\n}\n";
    let (file, d) = check(src);
    assert!(d.is_empty(), "{d:?}");
    let Item::Part(p) = &file.items[0] else { panic!() };
    assert_eq!(p.features.len(), 3);
}

#[test]
fn at_takes_comma_separated_points() {
    let src = "part p {\n  a = box(10, 10, h: 2)\n  b = cut hole(d: 1) on a.top at {x: -2}, {x: 2} through\n}\n";
    assert!(errors(src).is_empty(), "{:?}", errors(src));
}

#[test]
fn a_stray_bracket_is_one_error_not_a_cascade() {
    // Recovery used to stop at the record's `}` and close the part, so every later line failed.
    let src = "part p {\n  a = box(10, 10, h: 2)\n  b = cut hole(d: 1) on a.top at {x: 1}} through\n  c = cut hole(d: 1) on a.top at {x: -2} through\n  e = add box(1, 1, h: 1) on a.top\n}\n";
    let e = errors(src);
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].contains("`}` has no matching `{`") && e[0].contains(":3:"), "{}", e[0]);
}

#[test]
fn blend_sizes_may_be_ranges() {
    let (file, d) = check("let s = 2\npart p {\n  a = box(10, 10, h: 5)\n  r = fillet a.top.edges 2..s + 3\n  c = chamfer a.bottom.edges 1\n}\n");
    assert!(d.is_empty(), "{d:?}");
    let Item::Part(p) = &file.items[1] else { panic!() };
    let FeatureOp::Dress { size, .. } = &p.features[1].op else { panic!() };
    let ExprKind::Range { lo, hi } = &size.kind else { panic!("{:?}", size.kind) };
    assert_eq!(lo.kind, ExprKind::Num { value: 2.0, unit: None });
    assert!(matches!(hi.kind, ExprKind::Binary { .. }));
    let FeatureOp::Dress { size, .. } = &p.features[2].op else { panic!() };
    assert_eq!(size.kind, ExprKind::Num { value: 1.0, unit: None });
}

#[test]
fn clause_words_can_be_names() {
    // In a part (a feature called `nut`) and in an assembly (a part called `screw`).
    let src = "part screw {\n  nut = box(10, 10, h: 2)\n  b = cut hole(d: 1) on nut.top through\n}\npart lid {\n  a = box(1, 1, h: 1)\n}\nmotion {\n  lid with screw\n  mate screw.nut to lid.a\n}\n";
    assert!(errors(src).is_empty(), "{:?}", errors(src));
    let (file, _) = check(src);
    let Item::Motion { lines, .. } = &file.items[2] else { panic!() };
    let name = |i: usize| lines[i].clauses[0].value.as_ref().map(|v| v.kind.clone());
    assert_eq!(name(0), Some(ExprKind::Name("screw".into())));
    assert!(name(1).is_some());
    // The words still start clauses: `belt` here is not a part.
    let (file, _) = check("part lid {\n  a = box(1, 1, h: 1)\n}\nmotion {\n  lid with belt lid\n}\n");
    let Item::Motion { lines, .. } = &file.items[1] else { panic!() };
    assert_eq!(lines[0].clauses.len(), 2);
}

#[test]
fn a_catalog_is_a_component_with_a_size_table() {
    let src = r#"
catalog ball_bearing(clearance: 0) "Deep groove ball bearing" @"https://maker.example/608" {
  kind:  bearing
  words: ["bearing", "ball bearing"]
  hole:  od + clearance
  depth: width
  fit:   press
  sizes: [bore, od, width, flange]
  "608":     [8, 22, 7, none]
  "608-2RS": [8, 22, 7, none] @"https://maker.example/608-2RS"
  ring = tube(od: od, id: bore, h: width)
}
"#;
    let (file, d) = check(src);
    assert!(d.is_empty(), "{:?}", errors(src));
    let Item::Component(c) = &file.items[0] else { panic!() };
    let cat = c.catalog.as_ref().unwrap();
    assert_eq!((cat.title.as_str(), cat.rows.len(), cat.columns.len(), c.features.len()), ("Deep groove ball bearing", 2, 4, 1));
    assert_eq!(cat.rows[1].size, "608-2RS");
    assert_eq!(cat.rows[1].source.as_deref(), Some("https://maker.example/608-2RS"));
    // A row must fill its columns, and a field must be one the catalogue has.
    assert!(errors(&src.replace("[8, 22, 7, none]\n", "[8, 22]\n")).iter().any(|e| e.contains("E0111")));
    assert!(errors(&src.replace("fit:   press", "fitt:  press")).iter().any(|e| e.contains("E0111") && e.contains("fit")));
}

#[test]
fn hardware_names_things_by_their_sizes() {
    let words = |line: &str| {
        let (file, d) = check(&format!("part p {{\n  a = box(9, 9, h: 9)\n}}\n{line}\n"));
        assert!(d.is_empty(), "{line}: {d:?}");
        let Item::Hardware { words, count, custom, .. } = &file.items[1] else { panic!() };
        (words.join("|"), *count, *custom)
    };
    assert_eq!(words("hardware 608 bearing x2 at p.a"), ("608|bearing".into(), 2, false));
    assert_eq!(words("hardware 608-2RS bearing x1"), ("608-2RS|bearing".into(), 1, false));
    assert_eq!(words("hardware 6x3 magnet x4"), ("6x3|magnet".into(), 4, false));
    assert_eq!(words("hardware M3x5.7 heat-set insert x4"), ("M3x5.7|heat-set|insert".into(), 4, false));
    assert_eq!(words("hardware 1/4-20x1/2in socket head screw x2"), ("1/4-20x1/2in|socket|head|screw".into(), 2, false));
    assert_eq!(words("hardware \"Draw latch\" x2"), ("Draw latch".into(), 2, true));
    assert_eq!(words("hardware M3x14 countersunk x4 at p.a \"lid\""), ("M3x14|countersunk".into(), 4, false));
}

#[test]
fn numbers_lead_a_phrase_only_in_a_hole() {
    let shape = |s: &str| {
        let (file, d) = check(&format!("part p {{\n  a = box(10, 10, h: 5)\n  b = cut {s} on a.top\n}}\n"));
        assert!(d.is_empty(), "{s}: {d:?}");
        let Item::Part(p) = &file.items[0] else { panic!() };
        let FeatureOp::Shape { shape, .. } = &p.features[1].op else { panic!() };
        let ExprKind::Call { args, .. } = &shape.kind else { panic!() };
        args[0].value.kind.clone()
    };
    assert_eq!(shape("hole(608 bearing)"), ExprKind::Words(vec!["608".into(), "bearing".into()]));
    assert_eq!(shape("hole(6x3 magnet)"), ExprKind::Words(vec!["6x3".into(), "magnet".into()]));
    assert_eq!(shape("hole(d: 3 mm)"), ExprKind::Num { value: 3.0, unit: Some("mm".into()) });
}

#[test]
fn specs_are_of_what_is_bought_and_a_slip_in_them_is_one_error() {
    let after = "part z material PETG { b = box(9, 9, h: 9) }\n";
    let one = |line: &str, says: &str| {
        let e = errors(&format!("{line}\n{after}"));
        assert!(e.len() == 1 && e[0].contains(says), "{line}: {e:?}");
    };
    assert!(errors(&format!("part m bought specs {{\n  voltage: 12 V, speed: 300 rpm,\n  \"stall torque\": \"1.2 N m\"\n}} material steel {{ b = box(9, 9, h: 9) }}\n{after}")).is_empty());
    one("part m material PETG specs {voltage: 12 V} { b = box(9, 9, h: 9) }", "`specs` are of something bought");
    one("part m bought specs {voltage: twelve} { b = box(9, 9, h: 9) }", "words in quotes");
    one("part m bought specs {a: 1, A: 2} { b = box(9, 9, h: 9) }", "twice");
    one("part m bought specs { b = box(9, 9, h: 9) }", "braces of its own");
}

#[test]
fn an_assembly_says_what_goes_in_when() {
    use ploceus_lang::ast::Going;
    let parts = "part body { a = box(1, 1, h: 1) }\nfor i in 1..3 { part peg[i] { a = box(1, 1, h: 1) } }\npart wing { a = box(1, 1, h: 1) }\npart slide { a = box(1, 1, h: 1) }\n";
    let src = format!("{parts}assembly {{\n  body\n  peg[2], peg \"From below.\"\n  make wings \"Wings\" {{ slide; wing,\n    lug[4] }}\n  wings\n  check \"Roll a wheel.\"\n}}\nglue wing to slide with thermal tape\nglue wing to body with \"Titebond III\" @\"https://a.example\" 15 MPa\nglue slide to body 10 MPa\n");
    let (file, d) = check(&src);
    assert!(d.is_empty(), "{d:?}");
    let lines = file.items.iter().find_map(|i| if let Item::Assembly { lines, .. } = i { Some(lines) } else { None }).unwrap();
    let names = |l: &Going| if let Going::Step { goes, .. } = l { goes.iter().map(|g| g.name.clone()).collect::<Vec<_>>() } else { panic!("{l:?}") };
    assert_eq!(lines.len(), 5);
    assert_eq!(names(&lines[1]), ["peg2", "peg"]);
    assert!(matches!(&lines[1], Going::Step { notes, .. } if notes == &["From below."]));
    let Going::Make { name, title, lines: made, .. } = &lines[2] else { panic!("{:?}", lines[2]) };
    assert_eq!((name.name.as_str(), title.as_deref(), made.len()), ("wings", Some("Wings"), 2));
    assert_eq!(names(&made[1]), ["wing", "lug[4]"]);
    assert!(matches!(&lines[4], Going::Check { text, .. } if text == "Roll a wheel."));
    let with: Vec<_> = file.items.iter().filter_map(|i| if let Item::Glue { with, takes, .. } = i { Some((with.as_ref().map(|w| (w.name.as_str(), w.quoted, w.source.as_deref())), takes.is_some())) } else { None }).collect();
    assert_eq!(with, [(Some(("thermal tape", false, None)), false), (Some(("Titebond III", true, Some("https://a.example"))), true), (None, true)]);
    // A hyphen needs no quotes, and a strength may follow.
    let (file, d) = check("part a { b = box(9, 9, h: 9) }\npart c { b = box(9, 9, h: 9) at {z: 9} }\nglue a to c with double-sided tape 1 MPa\n");
    assert!(d.is_empty(), "{d:?}");
    assert!(file.items.iter().any(|i| matches!(i, Item::Glue { with: Some(w), takes: Some(_), .. } if w.name == "double-sided tape")), "{:?}", file.items);
    // How parts move is not what goes in when.
    let (_, d) = check(&format!("{parts}assembly {{\n  wing hinge +x at {{y: 2}} range [0, 90]\n  body wing\n}}\n"));
    assert_eq!(d.len(), 2, "{d:?}");
    assert!(d[0].fix.as_ref().unwrap().contains("motion {"), "{d:?}");
    assert!(d[1].fix.as_ref().unwrap().contains("comma"), "{d:?}");
}
