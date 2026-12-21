//! Parsing units on simulation quantities, `printer`, `variant`, load lines and load cases.

use ploceus_lang::ast::*;
use ploceus_lang::check;
use ploceus_lang::lexer::{Tok, lex};

fn errors(src: &str) -> Vec<String> {
    check(src).1.iter().map(|d| d.render(src, "t.weave")).collect()
}

fn units(src: &str) -> Vec<String> {
    lex(src).unwrap().into_iter().filter_map(|t| if let Tok::Num(_, Some(u)) = t.tok { Some(u) } else { None }).collect()
}

#[test]
fn compound_units_are_one_unit() {
    assert_eq!(units("2 N*mm 3 N*m 1.2 g/cm3 9.81 m/s2 5 N/mm 30 rpm 20 degC 5 K 0.2 MPa 3 kPa 40 W 2 h 1 day 1 year"), [
        "N*mm", "N*m", "g/cm3", "m/s2", "N/mm", "rpm", "degC", "K", "MPa", "kPa", "W", "h", "day", "year"
    ]);
    // A space before `/`, or a name that is not a unit, is division.
    assert_eq!(units("20 mm / h"), ["mm"]);
    assert_eq!(units("20 mm/wall"), ["mm"]);
    // A bare number after a number is not a unit; nor is a screw size.
    assert_eq!(units("5 1"), Vec::<String>::new());
    assert!(errors("let a = 2 N*m\nlet b = 1.24 g/cm3 * 1000 mm3\nlet c = 20 degC\n").is_empty());
}

#[test]
fn printer_and_variant_blocks() {
    let src = "param width = 40\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }\nvariant small {\n  width: 30\n}\nvariant big { width: 60 }\n";
    let (file, d) = check(src);
    assert!(d.is_empty(), "{:?}", errors(src));
    let blocks: Vec<(String, Option<String>, Vec<String>)> = file
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Settings { kind, name, fields, .. } => Some((kind.name.clone(), name.as_ref().map(|n| n.name.clone()), fields.iter().map(|(k, _)| k.name.clone()).collect())),
            _ => None,
        })
        .collect();
    assert_eq!(blocks, [
        ("printer".into(), None, vec!["nozzle".into(), "layer".into(), "bed".into(), "material".into()]),
        ("variant".into(), Some("small".into()), vec!["width".into()]),
        ("variant".into(), Some("big".into()), vec!["width".into()]),
    ]);
    // Mistakes are located and the rest still parses.
    let e = errors("printer { nozzle 0.4 }\nvariant { width: 3 }\npart p {\n  b = box(1, 1, h: 1)\n}\n");
    assert!(e.iter().any(|x| x.contains("`:` after the name")), "{e:?}");
    assert!(e.iter().any(|x| x.contains("a variant name")), "{e:?}");
}

#[test]
fn load_lines_and_cases() {
    let src = "part hook {\n  tip = box(5, 5, h: 5)\n}\nload 20 N at hook.tip toward -z\npressure 0.2 MPa on hook.tip.top\ntorque 2 N*m on hook.tip.top around +z\nfixed hook.tip.bottom, hook.tip.side(-x)\ngravity\ngravity toward -y\nloadcase drop {\n  load 100 N on hook.tip.top \"a drop\"\n  fixed hook.tip.bottom\n}\n";
    let (file, d) = check(src);
    assert!(d.is_empty(), "{:?}", errors(src));
    let mut kinds = Vec::new();
    for i in &file.items {
        if let Item::Loads { case, lines, .. } = i {
            for l in lines {
                let cl: Vec<&str> = l.clauses.iter().map(|c| c.kw.name.as_str()).collect();
                kinds.push(format!("{}{} {} [{}]", case.as_ref().map(|c| format!("{}:", c.name)).unwrap_or_default(), l.kind.name, l.value.is_some(), cl.join(",")));
            }
        }
    }
    assert_eq!(kinds, [
        "load true [at,toward]",
        "pressure true [on]",
        "torque true [on,around]",
        "fixed false [on]",
        "gravity false []",
        "gravity false [toward]",
        "drop:load true [on]",
        "drop:fixed false [on]",
    ]);
    // `fixed a, b` holds both.
    let Item::Loads { lines, .. } = &file.items[4] else { panic!() };
    assert!(matches!(&lines[0].clauses[0].value.as_ref().unwrap().kind, ExprKind::List(v) if v.len() == 2));
    // Unknown words and names are located, with a fix.
    let e = errors("part hook {\n  tip = box(5, 5, h: 5)\n}\nload 20 N at hook.tip twoard -z\nloadcase a {\n  check x\n}\n");
    assert!(e.iter().any(|x| x.contains("`twoard` does not go in a load line") && x.contains("did you mean `toward`?")), "{e:?}");
    assert!(e.iter().any(|x| x.contains("a load case holds load lines")), "{e:?}");
    let e = errors("part hook {\n  tip = box(5, 5, h: 5)\n}\nload 5 N at hokk.tip toward -z\n");
    assert!(e.iter().any(|x| x.contains("unknown name `hokk`") && x.contains("did you mean `hook`?")), "{e:?}");
}
