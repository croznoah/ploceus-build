//! A plane or cylinder tangent to a ruled loft along a whole ruling (the fuzz.rs loft cases):
//! the touching line is found in closed form (`ruling.rs`), so these build. Union,
//! intersection and difference give valid solids obeying the volume identities; a cut whose
//! cavity meets the outer wall along the ruling leaves solids touching there (zero
//! thickness along the line, kept as separate shells). Loft 3711 and 3892 add a section
//! curve touching a cap edge to high order where the ruling ends on it.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::Shape::*;
use fuzzgen::*;
use ploceus_geom::Vec3;
use ploceus_kernel::BoolOp;

#[test]
fn shapes_touching_a_loft_along_a_ruling_build() {
    let v = |x, y, z| Vec3 { x, y, z };
    let loft = |at: Vec3, h: f64, o0: (u8, f64, f64), o1: (u8, f64, f64)| Loft { at, h, outlines: [o0, o1, (0, 0.0, 0.0)], n: 2, smooth: false };
    // (name, a, b, whether the cut may be refused as zero thickness: never now)
    let cases = [
        ("loft 768", Cyl { at: v(2.5, -5.0, 0.0), r: 5.0, h: 15.0 }, loft(v(2.5, -7.5, 5.0), 10.0, (2, 15.0, 20.0), (0, 5.0, 20.0)), false),
        ("loft 1354", Rounded { at: v(10.0, 10.0, 0.0), w: 20.0, d: 25.0, h: 15.0, r: 2.5 }, loft(v(2.5, 7.5, 0.0), 5.0, (2, 30.0, 5.0), (0, 20.0, 30.0)), false),
        ("loft 2074", Rounded { at: v(-2.5, 2.5, -5.0), w: 15.0, d: 30.0, h: 20.0, r: 2.5 }, loft(v(2.5, 0.0, -5.0), 15.0, (2, 25.0, 10.0), (0, 10.0, 25.0)), false),
        ("loft 2104", Slot { at: v(-2.5, -2.5, 0.0), l: 20.0, w: 5.0, h: 20.0 }, loft(v(5.0, -7.5, -5.0), 10.0, (0, 15.0, 15.0), (2, 15.0, 30.0)), false),
        ("loft 2264", Rounded { at: v(-2.5, -7.5, 0.0), w: 10.0, d: 20.0, h: 20.0, r: 2.5 }, loft(v(-5.0, -2.5, 10.0), 10.0, (2, 10.0, 15.0), (1, 10.0, 10.0)), false),
        ("loft 2355", Slot { at: v(0.0, -2.5, 2.5), l: 30.0, w: 10.0, h: 20.0 }, loft(v(10.0, -5.0, 0.0), 15.0, (2, 15.0, 20.0), (1, 5.0, 15.0)), false),
        ("loft 2797", Rounded { at: v(-5.0, -2.5, 5.0), w: 15.0, d: 25.0, h: 10.0, r: 5.0 }, loft(v(-2.5, -5.0, 5.0), 15.0, (1, 20.0, 20.0), (2, 20.0, 20.0)), false),
        ("loft 3711", Lying { at: v(5.0, 7.5, 5.0), r: 5.0, l: 25.0, along_y: false }, loft(v(2.5, 2.5, -5.0), 15.0, (0, 30.0, 10.0), (2, 30.0, 25.0)), false),
        ("loft 3892", Lying { at: v(0.0, 0.0, 7.5), r: 7.5, l: 15.0, along_y: false }, loft(v(5.0, 7.5, -5.0), 15.0, (2, 25.0, 25.0), (1, 25.0, 5.0)), false),
    ];
    let mut failures = Vec::new();
    for (name, sa, sb, cut_may_refuse) in cases {
        let (a, b) = (sa.body("a").unwrap(), sb.body("b").unwrap());
        let (va, vb) = (ploceus_kernel::mass_props(&a).volume, ploceus_kernel::mass_props(&b).volume);
        let mut vols = [0.0; 3];
        for (k, op) in [BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract].into_iter().enumerate() {
            match op_vol(&a, &b, op) {
                Ok(Ok(x)) => vols[k] = x,
                Ok(Err(why)) if op == BoolOp::Subtract && cut_may_refuse && why.contains("zero thickness") => vols[k] = f64::NAN,
                Ok(Err(why)) => failures.push(format!("{name}: refused {why}")),
                Err(e) => failures.push(format!("{name}: {e}")),
            }
        }
        let [u, i, s] = vols;
        if (u + i - va - vb).abs() > 1e-6 * (va + vb) {
            failures.push(format!("{name}: union {u} + intersect {i} != {va} + {vb}"));
        }
        if !s.is_nan() && (s - (va - i)).abs() > 1e-6 * (va + vb) {
            failures.push(format!("{name}: subtract {s} != {va} - {i}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
