//! A plane or cylinder tangent to a ruled loft along a whole ruling (the fuzz.rs loft cases):
//! the touching line is found in closed form (`ruling.rs`), so these build. Union and
//! intersection give valid solids obeying the volume identity; a cut whose cavity meets the
//! outer wall along the ruling may be refused as zero thickness, which is what it is.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::Shape::*;
use fuzzgen::*;
use panda_geom::Vec3;
use panda_kernel::BoolOp;

#[test]
fn shapes_touching_a_loft_along_a_ruling_build() {
    let v = |x, y, z| Vec3 { x, y, z };
    let loft = |at: Vec3, h: f64, o0: (u8, f64, f64), o1: (u8, f64, f64)| Loft { at, h, outlines: [o0, o1, (0, 0.0, 0.0)], n: 2, smooth: false };
    // (name, a, b, whether the cut may be refused as zero thickness)
    let cases = [
        ("loft 768", Cyl { at: v(2.5, -5.0, 0.0), r: 5.0, h: 15.0 }, loft(v(2.5, -7.5, 5.0), 10.0, (2, 15.0, 20.0), (0, 5.0, 20.0)), false),
        ("loft 1354", Rounded { at: v(10.0, 10.0, 0.0), w: 20.0, d: 25.0, h: 15.0, r: 2.5 }, loft(v(2.5, 7.5, 0.0), 5.0, (2, 30.0, 5.0), (0, 20.0, 30.0)), true),
        ("loft 2074", Rounded { at: v(-2.5, 2.5, -5.0), w: 15.0, d: 30.0, h: 20.0, r: 2.5 }, loft(v(2.5, 0.0, -5.0), 15.0, (2, 25.0, 10.0), (0, 10.0, 25.0)), true),
        ("loft 2104", Slot { at: v(-2.5, -2.5, 0.0), l: 20.0, w: 5.0, h: 20.0 }, loft(v(5.0, -7.5, -5.0), 10.0, (0, 15.0, 15.0), (2, 15.0, 30.0)), false),
        ("loft 2264", Rounded { at: v(-2.5, -7.5, 0.0), w: 10.0, d: 20.0, h: 20.0, r: 2.5 }, loft(v(-5.0, -2.5, 10.0), 10.0, (2, 10.0, 15.0), (1, 10.0, 10.0)), false),
        ("loft 2355", Slot { at: v(0.0, -2.5, 2.5), l: 30.0, w: 10.0, h: 20.0 }, loft(v(10.0, -5.0, 0.0), 15.0, (2, 15.0, 20.0), (1, 5.0, 15.0)), true),
        ("loft 2797", Rounded { at: v(-5.0, -2.5, 5.0), w: 15.0, d: 25.0, h: 10.0, r: 5.0 }, loft(v(-2.5, -5.0, 5.0), 15.0, (1, 20.0, 20.0), (2, 20.0, 20.0)), true),
    ];
    let mut failures = Vec::new();
    for (name, sa, sb, cut_may_refuse) in cases {
        let (a, b) = (sa.body("a").unwrap(), sb.body("b").unwrap());
        let (va, vb) = (panda_kernel::mass_props(&a).volume, panda_kernel::mass_props(&b).volume);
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

#[test]
fn a_loft_circle_touching_a_rounded_corner_leaves_no_sliver_edge() {
    // The loft's outline circle touches the block's corner arc where that starts (both
    // tangent to the block's side there): the meeting found by distance alone sat 2.7e-5 mm
    // along the arc, leaving an edge that short.
    let v = |x, y, z| Vec3 { x, y, z };
    for x in [2.5, 2.51] {
        let a = Rounded { at: v(10.0, 10.0, 0.0), w: 20.0, d: 25.0, h: 15.0, r: 2.5 }.body("a").unwrap();
        let b = Loft { at: v(x, 7.5, 0.0), h: 5.0, outlines: [(2, 30.0, 5.0), (0, 20.0, 30.0), (0, 0.0, 0.0)], n: 2, smooth: false }.body("b").unwrap();
        let u = panda_kernel::boolean(&a, &b, BoolOp::Union).unwrap();
        assert!(panda_kernel::check(&u).is_valid(), "{x}");
        for e in &u.edges {
            if e.start != e.end {
                let len = e.curve.eval(e.t0).distance(e.curve.eval(e.t1));
                assert!(len > 1e-3, "x = {x}: an edge {len:e} mm long at {:?}", e.curve.eval(e.t0));
            }
        }
    }
}
