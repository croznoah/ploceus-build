//! A flat pattern as DXF, for a laser, router or waterjet: millimetres (or inches: `drawing inch`), closed lines, and layers
//! `CUT`, `BEND_UP` and `BEND_DOWN`.
//!
//! The oldest version every cutting shop's software reads (R12): `POLYLINE` with bulges for arcs,
//! `CIRCLE` for round holes, `LINE` for bends. Nothing else is in the file, so nothing else is cut.

use ploceus_eval::making::pattern::{Cut, Flat};
use std::fmt::Write;

pub fn to_dxf(f: &Flat, inches: bool) -> String {
    let mut o = String::new();
    let mut put = |code: i32, v: &str| {
        let _ = writeln!(o, "{code:>3}\n{v}");
    };
    // A length: a ten-thousandth of a millimetre is plenty.
    // (In inches one digit more says as much.)
    let n = |x: f64| {
        let x = if x.abs() < 5e-5 { 0.0 } else { x };
        if inches { format!("{:.6}", x / 25.4) } else { format!("{x:.4}") }
    };
    put(0, "SECTION");
    put(2, "HEADER");
    put(9, "$ACADVER");
    put(1, "AC1009");
    // Inches or millimetres, and which kind of measure.
    put(9, "$INSUNITS");
    put(70, if inches { "1" } else { "4" });
    put(9, "$MEASUREMENT");
    put(70, if inches { "0" } else { "1" });
    for (name, x, y) in [("$EXTMIN", 0.0, 0.0), ("$EXTMAX", f.size.x, f.size.y)] {
        put(9, name);
        put(10, &n(x));
        put(20, &n(y));
    }
    put(0, "ENDSEC");
    put(0, "SECTION");
    put(2, "TABLES");
    put(0, "TABLE");
    put(2, "LTYPE");
    put(70, "2");
    put(0, "LTYPE");
    put(2, "CONTINUOUS");
    put(70, "0");
    put(3, "Solid line");
    put(72, "65");
    put(73, "0");
    put(40, "0.0");
    put(0, "LTYPE");
    put(2, "DASHED");
    put(70, "0");
    put(3, "__ __ __");
    put(72, "65");
    put(73, "2");
    put(40, &n(6.0));
    put(49, &n(4.0));
    put(49, &n(-2.0));
    put(0, "ENDTAB");
    // Only the layers there is something on.
    let has = |up: bool| f.folds.iter().any(|b| b.up == up);
    let layers: Vec<_> = [("CUT", "7", "CONTINUOUS", true), ("BEND_UP", "5", "DASHED", has(true)), ("BEND_DOWN", "1", "DASHED", has(false))].into_iter().filter(|l| l.3).collect();
    put(0, "TABLE");
    put(2, "LAYER");
    put(70, &layers.len().to_string());
    for (name, colour, line, _) in layers {
        put(0, "LAYER");
        put(2, name);
        put(70, "0");
        put(62, colour);
        put(6, line);
    }
    put(0, "ENDTAB");
    put(0, "ENDSEC");
    put(0, "SECTION");
    put(2, "ENTITIES");
    for c in &f.cuts {
        match c {
            Cut::Circle { at, r } => {
                put(0, "CIRCLE");
                put(8, "CUT");
                put(10, &n(at.x));
                put(20, &n(at.y));
                put(40, &n(*r));
            }
            Cut::Path(p) => {
                put(0, "POLYLINE");
                put(8, "CUT");
                put(66, "1");
                put(10, "0.0");
                put(20, "0.0");
                // Closed.
                put(70, "1");
                for (q, bulge) in p {
                    put(0, "VERTEX");
                    put(8, "CUT");
                    put(10, &n(q.x));
                    put(20, &n(q.y));
                    if *bulge != 0.0 {
                        put(42, &format!("{bulge:.8}"));
                    }
                }
                put(0, "SEQEND");
                put(8, "CUT");
            }
        }
    }
    for b in &f.folds {
        put(0, "LINE");
        put(8, if b.up { "BEND_UP" } else { "BEND_DOWN" });
        put(10, &n(b.from.x));
        put(20, &n(b.from.y));
        put(11, &n(b.to.x));
        put(21, &n(b.to.y));
    }
    put(0, "ENDSEC");
    put(0, "EOF");
    o
}
