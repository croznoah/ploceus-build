//! Contacts in shapes and sizes the fuzz grid does not make: balls, cones of rods, rods on
//! rims, blocks on edges and corners, tori, from 0.1 mm to 500 mm; contacts inside one solid
//! (pockets meeting on a line, a ring closed at a corner) and booleans on bodies that already
//! hold a contact; near-coincident versions within and past the resolution. Every operation
//! builds valid (watertight mesh), with the volume identities (each was refused as zero
//! thickness or nearly touching before contacts were kept as touching shells; concentric
//! balls within the resolution once broke the identities).
#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::Shape::*;
use fuzzgen::*;
use ploceus_geom::{Vec3, v3};

#[test]
fn contacts_in_many_shapes_build_both_ways() {
    let v = |x, y, z| v3(x, y, z);
    let cases: Vec<(&str, fuzzgen::Shape, fuzzgen::Shape)> = vec![
        ("ball on block", Block { at: v(0.0, 0.0, 0.0), w: 20.0, d: 20.0, h: 5.0 }, Ball { at: v(1.3, 0.7, 9.0), r: 4.0 }),
        ("ball on ball", Ball { at: v(0.0, 0.0, 0.0), r: 3.0 }, Ball { at: v(3.0, 4.0, 0.0), r: 2.0 }),
        ("ball on ball diag", Ball { at: v(0.1, 0.2, 0.3), r: 3.0 }, Ball { at: v(0.1 + 4.0, 0.2 + 4.0, 0.3 + 2.0), r: 3.0 }),
        ("ball in corner edge", Block { at: v(0.0, 0.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }, Ball { at: v(5.0 + 3.0, 0.0, 5.0), r: 3.0 }),
        ("ball on block edge", Block { at: v(0.0, 0.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }, Ball { at: v(5.0 + 2.0, 0.0, 10.0 + 2.0), r: 8f64.sqrt() }),
        ("ball on block corner", Block { at: v(0.0, 0.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }, Ball { at: v(7.0, 7.0, 12.0), r: 12f64.sqrt() }),
        ("cyl side by side", Cyl { at: v(0.0, 0.0, 0.0), r: 5.0, h: 10.0 }, Cyl { at: v(8.0, 0.0, 2.0), r: 3.0, h: 10.0 }),
        ("cyl side by side diag", Cyl { at: v(0.0, 0.0, 0.0), r: 4.0, h: 10.0 }, Cyl { at: v(3.0, 4.0, 0.0), r: 1.0, h: 6.0 }),
        ("crossed rods", Lying { at: v(0.0, 0.0, 5.0), r: 2.0, l: 20.0, along_y: false }, Lying { at: v(0.0, 0.0, 9.0), r: 2.0, l: 20.0, along_y: true }),
        ("crossed rods unequal", Lying { at: v(0.0, 0.0, 5.0), r: 3.0, l: 20.0, along_y: false }, Lying { at: v(1.0, 0.0, 6.5 + 3.0), r: 1.5, l: 20.0, along_y: true }),
        ("rod on block", Block { at: v(0.0, 0.0, 0.0), w: 20.0, d: 10.0, h: 5.0 }, Lying { at: v(0.0, 1.0, 7.5), r: 2.5, l: 30.0, along_y: false }),
        ("rod on block short", Block { at: v(0.0, 0.0, 0.0), w: 20.0, d: 10.0, h: 5.0 }, Lying { at: v(3.0, 1.0, 7.5), r: 2.5, l: 6.0, along_y: false }),
        ("rod on cyl top", Cyl { at: v(0.0, 0.0, 0.0), r: 6.0, h: 5.0 }, Lying { at: v(0.0, 1.0, 7.0), r: 2.0, l: 30.0, along_y: true }),
        ("rod against cyl side", Cyl { at: v(0.0, 0.0, 0.0), r: 6.0, h: 10.0 }, Lying { at: v(8.0, 0.0, 5.0), r: 2.0, l: 30.0, along_y: true }),
        ("block edge partial", Block { at: v(0.0, 0.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }, Block { at: v(10.0, 10.0, 5.0), w: 10.0, d: 10.0, h: 10.0 }),
        ("block edge offset sizes", Block { at: v(0.0, 0.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }, Block { at: v(6.5, 7.0, 2.0), w: 3.0, d: 4.0, h: 3.0 }),
        ("block edge in face", Block { at: v(0.0, 0.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }, Block { at: v(7.5, 7.5, 10.0), w: 5.0, d: 5.0, h: 5.0 }),
        ("block corner on face", Block { at: v(0.0, 0.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }, Block { at: v(9.0, 9.0, 10.0), w: 8.0, d: 8.0, h: 3.0 }),
        ("block on cyl rim", Cyl { at: v(0.0, 0.0, 0.0), r: 5.0, h: 5.0 }, Block { at: v(5.0 + 2.5, 0.0, 0.0), w: 5.0, d: 3.0, h: 5.0 }),
        ("cyl on cyl rim", Cyl { at: v(0.0, 0.0, 0.0), r: 5.0, h: 5.0 }, Cyl { at: v(0.0, 8.0, 5.0), r: 3.0, h: 5.0 }),
        ("torus on block", Block { at: v(0.0, 0.0, 0.0), w: 30.0, d: 30.0, h: 5.0 }, Torus { at: v(0.3, 0.1, 7.0), major: 8.0, minor: 2.0, tilt: Vec3::Z }),
        ("ball in torus", Torus { at: v(0.0, 0.0, 0.0), major: 8.0, minor: 2.0, tilt: Vec3::Z }, Ball { at: v(0.0, 0.0, 0.0), r: 6.0 }),
        ("slot on slot edge", Slot { at: v(0.0, 0.0, 0.0), l: 20.0, w: 6.0, h: 5.0 }, Slot { at: v(0.0, 6.0, 5.0), l: 20.0, w: 6.0, h: 5.0 }),
        ("rounded on block edge", Block { at: v(0.0, 0.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }, Rounded { at: v(10.0, 0.0, 10.0), w: 10.0, d: 10.0, h: 4.0, r: 2.0 }),
        ("small blocks 0.1", Block { at: v(0.0, 0.0, 0.0), w: 0.1, d: 0.1, h: 0.1 }, Block { at: v(0.1, 0.1, 0.0), w: 0.1, d: 0.1, h: 0.1 }),
        ("big blocks 500", Block { at: v(0.0, 0.0, 0.0), w: 500.0, d: 500.0, h: 100.0 }, Block { at: v(500.0, 500.0, 0.0), w: 300.0, d: 300.0, h: 100.0 }),
    ];
    let mut out = Vec::new();
    for (name, sa, sb) in cases {
        let (Some(a), Some(b)) = (sa.body("a"), sb.body("b")) else { out.push(format!("{name}: no body")); continue };
        let r = std::panic::catch_unwind(|| check_case(&Case { family: Family::Pairs, seed: 0, index: 0, a: a.clone(), b: b.clone(), twin: None, what: name.into() }));
        let rev = std::panic::catch_unwind(|| check_case(&Case { family: Family::Pairs, seed: 0, index: 0, a: b, b: a, twin: None, what: name.into() }));
        if !matches!((&r, &rev), (Ok(Outcome::Ok), Ok(Outcome::Ok))) {
            out.push(format!("{name}: {:?} | reversed {:?}", r.map_err(|_| "PANIC"), rev.map_err(|_| "PANIC")));
        }
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

fn blk(lo: Vec3, hi: Vec3) -> ploceus_kernel::Body {
    let d = hi - lo;
    Block { at: v3(lo.x + d.x / 2.0, lo.y + d.y / 2.0, lo.z), w: d.x, d: d.y, h: d.z }.body("x").unwrap()
}

/// Valid, its mesh sound (watertight, edges paired), the volume `want`, `shells` solids and
/// `contacts` contacts found.
fn chk(b: &ploceus_kernel::Body, want: f64, shells: usize, contacts: usize, what: &str) -> String {
    let v = ploceus_kernel::mass_props(b).volume;
    let m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams::default());
    let vm = ploceus_kernel::validate_mesh(&m, Some(b));
    let (n, k) = (b.shells.len(), ploceus_kernel::contacts(b).len());
    if valid(b).is_ok() && vm.is_valid() && (v - want).abs() < 1e-6 * want && n == shells && k == contacts {
        return String::new();
    }
    format!("{what}: valid {:?} mesh {:?} vol {v:.6} want {want:.6} shells {n} want {shells} contacts {k} want {contacts}", valid(b), vm.problems.iter().take(2).collect::<Vec<_>>())
}

#[test]
fn contacts_inside_one_solid_and_booleans_across_them() {
    use ploceus_kernel::{BoolOp::*, boolean};
    let mut out = Vec::new();
    // Two pockets meeting on a corner line: one shell touching itself.
    let base = blk(v3(-20.0, -20.0, 0.0), v3(20.0, 20.0, 20.0));
    let s1 = boolean(&base, &blk(v3(0.0, 0.0, 10.0), v3(10.0, 10.0, 21.0)), Subtract).unwrap();
    match boolean(&s1, &blk(v3(-10.0, -10.0, 10.0), v3(0.0, 0.0, 21.0)), Subtract) {
        Ok(s2) => out.push(chk(&s2, 32000.0 - 2000.0, 1, 1, "pockets on a corner line")),
        Err(e) => out.push(format!("pockets: {e}")),
    }
    // Four pockets in checker: a cross-shaped self-contact.
    let mut b = base.clone();
    for (x, y) in [(0.0, 0.0), (-10.0, -10.0), (-10.0, 0.0)] {
        b = boolean(&b, &blk(v3(x, y, 10.0), v3(x + 10.0, y + 10.0, 21.0)), Subtract).unwrap();
    }
    out.push(chk(&b, 32000.0 - 3000.0, 1, 0, "three pockets"));
    // U whose arm is closed by a block touching only along an edge (one shell touching itself).
    let u = boolean(&blk(v3(0.0, 0.0, 0.0), v3(30.0, 10.0, 10.0)), &blk(v3(0.0, 10.0, 0.0), v3(10.0, 30.0, 10.0)), Union).unwrap();
    let u = boolean(&u, &blk(v3(20.0, 10.0, 0.0), v3(30.0, 20.0, 10.0)), Union).unwrap();
    match boolean(&u, &blk(v3(10.0, 20.0, 0.0), v3(20.0, 30.0, 10.0)), Union) {
        Ok(r) => out.push(chk(&r, 7000.0, 1, 1, "ring closed at a corner")),
        Err(e) => out.push(format!("ring: {e}")),
    }
    // A cube cut into a checker of 8 octants: corner contact of six.
    let c = blk(v3(-10.0, -10.0, -10.0), v3(10.0, 10.0, 10.0));
    let mut c2 = c.clone();
    let mut ok = true;
    for (x, y, z) in [(0.0, 0.0, 0.0), (-10.0, -10.0, 0.0), (-10.0, 0.0, -10.0), (0.0, -10.0, -10.0)] {
        match boolean(&c2, &blk(v3(x, y, z) - v3(0.0, 0.0, 0.0), v3(x + 10.0, y + 10.0, z + 10.0)), Subtract) {
            Ok(r) => c2 = r,
            Err(e) => { out.push(format!("octants: {e}")); ok = false; break }
        }
    }
    if ok { out.push(chk(&c2, 4000.0, 4, 7, "octant checker")); }
    // Union of the touching result with more: does a later boolean on a body with twin edges work?
    let a = blk(v3(0.0, 0.0, 0.0), v3(10.0, 10.0, 10.0));
    let t = boolean(&a, &blk(v3(10.0, 10.0, 0.0), v3(20.0, 20.0, 10.0)), Union).unwrap();
    match boolean(&t, &blk(v3(5.0, 5.0, 2.0), v3(15.0, 15.0, 8.0)), Union) {
        Ok(r) => out.push(chk(&r, 2000.0 + 600.0 - 2.0 * 25.0 * 6.0, 1, 2, "bridge over the contact")),
        Err(e) => out.push(format!("bridge: {e}")),
    }
    match boolean(&t, &blk(v3(5.0, 5.0, 2.0), v3(15.0, 15.0, 8.0)), Subtract) {
        Ok(r) => out.push(chk(&r, 2000.0 - 2.0 * 25.0 * 6.0, 2, 2, "cut over the contact")),
        Err(e) => out.push(format!("cut over: {e}")),
    }
    match boolean(&t, &blk(v3(5.0, 5.0, 2.0), v3(15.0, 15.0, 8.0)), Intersect) {
        Ok(r) => out.push(chk(&r, 2.0 * 25.0 * 6.0, 2, 1, "intersect over the contact")),
        Err(e) => out.push(format!("int over: {e}")),
    }
    // A third block touching both along the same line.
    match boolean(&t, &blk(v3(10.0, 0.0, 0.0), v3(20.0, 10.0, 10.0)), Union) {
        Ok(r) => out.push(chk(&r, 3000.0, 1, 0, "third block fills")),
        Err(e) => out.push(format!("third: {e}")),
    }
    match boolean(&t, &blk(v3(10.0, 10.0, 10.0), v3(20.0, 20.0, 20.0)), Union) {
        Ok(r) => out.push(chk(&r, 3000.0, 2, 1, "stacked on second")),
        Err(e) => out.push(format!("stacked: {e}")),
    }
    // Mirror image along the same edge from above.
    match boolean(&t, &blk(v3(0.0, 0.0, 10.0), v3(10.0, 10.0, 20.0)), Union) {
        Ok(r) => out.push(chk(&r, 3000.0, 2, 1, "stacked on first")),
        Err(e) => out.push(format!("stacked1: {e}")),
    }
    out.retain(|x| !x.is_empty());
    assert!(out.is_empty(), "{}", out.join("\n"));
}

#[test]
fn near_contacts_within_and_past_the_resolution_build() {
    let v = |x, y, z| v3(x, y, z);
    let mut out = Vec::new();
    for d in [1.5e-6, 3e-6, 7e-6, 1e-5, 1.2e-5, 2e-5, 5e-5] {
        for s in [1.0, -1.0] {
            let cases: Vec<(&str, fuzzgen::Shape, fuzzgen::Shape)> = vec![
                ("coax r", Cyl { at: v(0.0, 0.0, 0.0), r: 5.0, h: 10.0 }, Cyl { at: v(0.0, 0.0, 2.0), r: 5.0 + s * d, h: 10.0 }),
                ("coax small r", Cyl { at: v(0.0, 0.0, 0.0), r: 0.4, h: 10.0 }, Cyl { at: v(0.0, 0.0, 2.0), r: 0.4 + s * d, h: 10.0 }),
                ("axis offset", Cyl { at: v(0.0, 0.0, 0.0), r: 5.0, h: 10.0 }, Cyl { at: v(s * d, 0.0, 2.0), r: 5.0, h: 10.0 }),
                ("ball r", Ball { at: v(0.0, 0.0, 0.0), r: 5.0 }, Ball { at: v(0.0, 0.0, 0.0), r: 5.0 + s * d }),
                ("ball offset", Ball { at: v(0.0, 0.0, 0.0), r: 5.0 }, Ball { at: v(0.0, 0.0, s * d), r: 5.0 }),
                ("ball near touch", Ball { at: v(0.0, 0.0, 0.0), r: 5.0 }, Ball { at: v(0.0, 0.0, 10.0 + s * d), r: 5.0 }),
                ("block corner near", Block { at: v(0.0, 0.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }, Block { at: v(10.0 + s * d, 10.0, 0.0), w: 10.0, d: 10.0, h: 10.0 }),
                ("rod near block", Block { at: v(0.0, 0.0, 0.0), w: 20.0, d: 10.0, h: 5.0 }, Lying { at: v(0.0, 1.0, 7.5 + s * d), r: 2.5, l: 30.0, along_y: false }),
                ("cyls near side", Cyl { at: v(0.0, 0.0, 0.0), r: 5.0, h: 10.0 }, Cyl { at: v(8.0 + s * d, 0.0, 2.0), r: 3.0, h: 10.0 }),
            ];
            for (name, sa, sb) in cases {
                let (Some(a), Some(b)) = (sa.body("a"), sb.body("b")) else { out.push(format!("{name}: no body")); continue };
                let r = std::panic::catch_unwind(|| check_case(&Case { family: Family::Pairs, seed: 0, index: 0, a: a.clone(), b: b.clone(), twin: None, what: name.into() }));
                let got = format!("{r:?}");
                if !got.contains("Ok(Ok)") {
                    out.push(format!("{name} {:e}: {got}", s * d));
                }
            }
        }
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

