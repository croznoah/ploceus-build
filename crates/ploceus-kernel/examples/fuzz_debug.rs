//! Diagnoses one fuzz case in detail: for each operation, the B-rep check's problems, and
//! for a mesh that is not watertight the open triangle edges with their faces (tag and
//! surface kind) and the B-rep edges nearest them.
//!
//!     cargo run --release -p ploceus-kernel --example fuzz_debug -- --seed 0xd1ce --case loft:74 [--op union] [--swap] [--turn]

#[path = "../tests/support/fuzzgen.rs"]
mod fuzzgen;

use fuzzgen::*;
use ploceus_geom::{Surface, Vec3};
use ploceus_kernel::{BoolOp, MeshParams, check, feature_boolean, tessellate};

fn parse_seed(s: &str) -> Option<u64> {
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

fn kind(s: &Surface) -> &'static str {
    match s {
        Surface::Plane { .. } => "plane",
        Surface::Cylinder { .. } => "cylinder",
        Surface::Cone { .. } => "cone",
        Surface::Sphere { .. } => "sphere",
        Surface::Torus { .. } => "torus",
        Surface::Spline(_) => "spline",
    }
}

/// Cases from the regression lists that are not made from a (family, seed, index).
fn named(name: &str) -> Option<(Shape, Shape)> {
    use Shape::*;
    let v = |x, y, z| Vec3 { x, y, z };
    let loft = |at: Vec3, h: f64, o0: (u8, f64, f64), o1: (u8, f64, f64)| Loft { at, h, outlines: [o0, o1, (0, 0.0, 0.0)], n: 2, smooth: false };
    Some(match name {
        "768" => (Cyl { at: v(2.5, -5.0, 0.0), r: 5.0, h: 15.0 }, loft(v(2.5, -7.5, 5.0), 10.0, (2, 15.0, 20.0), (0, 5.0, 20.0))),
        "1354" => (Rounded { at: v(10.0, 10.0, 0.0), w: 20.0, d: 25.0, h: 15.0, r: 2.5 }, loft(v(2.5, 7.5, 0.0), 5.0, (2, 30.0, 5.0), (0, 20.0, 30.0))),
        "1354m" => (Rounded { at: v(10.0, 10.0, 0.0), w: 20.0, d: 25.0, h: 15.0, r: 2.5 }, loft(v(2.51, 7.5, 0.0), 5.0, (2, 30.0, 5.0), (0, 20.0, 30.0))),
        "2074" => (Rounded { at: v(-2.5, 2.5, -5.0), w: 15.0, d: 30.0, h: 20.0, r: 2.5 }, loft(v(2.5, 0.0, -5.0), 15.0, (2, 25.0, 10.0), (0, 10.0, 25.0))),
        "2104" => (Slot { at: v(-2.5, -2.5, 0.0), l: 20.0, w: 5.0, h: 20.0 }, loft(v(5.0, -7.5, -5.0), 10.0, (0, 15.0, 15.0), (2, 15.0, 30.0))),
        "2264" => (Rounded { at: v(-2.5, -7.5, 0.0), w: 10.0, d: 20.0, h: 20.0, r: 2.5 }, loft(v(-5.0, -2.5, 10.0), 10.0, (2, 10.0, 15.0), (1, 10.0, 10.0))),
        "2355" => (Slot { at: v(0.0, -2.5, 2.5), l: 30.0, w: 10.0, h: 20.0 }, loft(v(10.0, -5.0, 0.0), 15.0, (2, 15.0, 20.0), (1, 5.0, 15.0))),
        "2797" => (Rounded { at: v(-5.0, -2.5, 5.0), w: 15.0, d: 25.0, h: 10.0, r: 5.0 }, loft(v(-2.5, -5.0, 5.0), 15.0, (1, 20.0, 20.0), (2, 20.0, 20.0))),
        "3711" => (Lying { at: v(5.0, 7.5, 5.0), r: 5.0, l: 25.0, along_y: false }, loft(v(2.5, 2.5, -5.0), 15.0, (0, 30.0, 10.0), (2, 30.0, 25.0))),
        "3892" => (Lying { at: v(0.0, 0.0, 7.5), r: 7.5, l: 15.0, along_y: false }, loft(v(5.0, 7.5, -5.0), 15.0, (2, 25.0, 25.0), (1, 25.0, 5.0))),
        "539" => (
            Loft { at: v(-9.77550854627902, -1.7575369800298957, 14.021871883589947), h: 5.0, outlines: [(1, 20.0, 10.0), (2, 5.0, 30.0), (2, 20.0, 25.0)], n: 3, smooth: true },
            Loft { at: v(-6.422980147042443, 0.4039117128302807, 8.549415790401063), h: 10.0, outlines: [(2, 30.0, 30.0), (1, 25.0, 5.0), (1, 5.0, 10.0)], n: 3, smooth: true },
        ),
        _ => return None,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let seed = get("--seed").and_then(|s| parse_seed(&s)).unwrap_or(0);
    let spec = get("--case").expect("--case family:index");
    let (f, i) = spec.split_once(':').unwrap();
    let c = if f == "named" {
        let (sa, sb) = named(i).expect("a named case");
        let (a, b) = (sa.body("a").expect("a builds"), sb.body("b").expect("b builds"));
        Case { family: Family::Pairs, seed: 0, index: 0, a, b, twin: None, what: format!("{sa:?} with {sb:?}") }
    } else {
        make_case(Family::parse(f).unwrap(), seed, i.parse().unwrap()).expect("operands build")
    };
    let mut c = c;
    // `--swap`: the operands the other way round; `--turn`: both turned about a tilted axis
    // (as `fuzz_symmetry --rotate` runs them).
    if args.iter().any(|a| a == "--turn") {
        let z = Vec3 { x: 0.3, y: -0.2, z: 1.0 }.normalized();
        let f = ploceus_geom::Frame::new(Vec3 { x: 0.37, y: -1.21, z: 0.83 }, z, Vec3::X);
        (c.a, c.b) = (c.a.placed(&f), c.b.placed(&f));
    }
    if args.iter().any(|a| a == "--swap") {
        std::mem::swap(&mut c.a, &mut c.b);
    }
    println!("{}", c.what);
    if args.iter().any(|a| a == "--dump") {
        for (name, body) in [("a", &c.a), ("b", &c.b)] {
            for (k, fc) in body.faces.iter().enumerate() {
                let s = &body.surfaces[fc.surface.0 as usize];
                print!("{name} face {k} {} {}", fc.tag, kind(s));
                if let Surface::Spline(sp) = s {
                    let (u0, u1) = sp.domain_u();
                    let (v0, v1) = sp.domain_v();
                    print!(" du {} dv {} nu {} nv {} rational {} u {u0}..{u1} v {v0}..{v1}", sp.du, sp.dv, sp.nu, sp.nv, !sp.weights.is_empty());
                    for (u, v) in [(u0, v0), (u1, v0), (u0, v1), (u1, v1)] {
                        print!(" S({u:.2},{v:.2})={:.4?}", sp.eval(u, v));
                    }
                }
                println!();
            }
        }
    }
    let ops: Vec<BoolOp> = match get("--op").as_deref() {
        Some("union") => vec![BoolOp::Union],
        Some("intersect") => vec![BoolOp::Intersect],
        Some("subtract") => vec![BoolOp::Subtract],
        _ => vec![BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract],
    };
    for op in ops {
        let t = std::time::Instant::now();
        let r = if args.iter().any(|a| a == "--plain") { ploceus_kernel::boolean(&c.a, &c.b, op) } else { feature_boolean(&c.a, &c.b, op) };
        println!("== {op:?} ({:?})", t.elapsed());
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                println!("  error: {e}");
                continue;
            }
        };
        println!("  {} faces, {} edges", r.faces.len(), r.edges.len());
        for (k, fc) in r.faces.iter().enumerate() {
            println!("  face {k} {} {} loops={}", fc.tag, kind(&r.surfaces[fc.surface.0 as usize]), fc.loops.len());
        }
        let rep = check(&r);
        for p in rep.problems.iter().take(12) {
            println!("  check: {p}");
        }
        let m = tessellate(&r, &MeshParams::default());
        let open = m.open_edges();
        println!("  mesh: {} tris, {} open edges, volume {:.6} vs exact {:.6}", m.triangles.len(), open.len(), m.volume(), ploceus_kernel::mass_props(&r).volume);
        for (a, b, f) in open.iter().take(20) {
            let mid = (*a + *b) * 0.5;
            let near = r
                .edges
                .iter()
                .enumerate()
                .map(|(k, e)| {
                    let ts = e.curve.sample_params(e.t0, e.t1, 1e-4, 0.1);
                    let d = ts.iter().map(|&t| e.curve.eval(t).distance(mid)).fold(f64::INFINITY, f64::min);
                    (k, d)
                })
                .min_by(|x, y| x.1.total_cmp(&y.1));
            println!(
                "    open {a:.5?} -> {b:.5?} len {:.2e} face {} {} {}; nearest edge {near:?}",
                a.distance(*b),
                f.0,
                r.faces[f.ix()].tag,
                kind(r.surface_of(*f)),
            );
        }
        if let Some((a, _, _)) = open.first() {
            for (k, e) in r.edges.iter().enumerate() {
                let ts = e.curve.sample_params(e.t0, e.t1, MeshParams::default().chord_tol, MeshParams::default().max_angle);
                let d = ts.iter().map(|&t| e.curve.eval(t).distance(*a)).fold(f64::INFINITY, f64::min);
                if d < 0.05 {
                    let faces: Vec<String> = r.coedges.iter().filter(|c| c.edge.ix() == k).map(|c| format!("{}{}", r.loops[c.loop_.ix()].face.0, if c.forward { "+" } else { "-" })).collect();
                    println!("    edge {k} d={d:.2e} {:?}..{:?} faces {faces:?} t {:.6}..{:.6}", r.vertices[e.start.ix()].point, r.vertices[e.end.ix()].point, e.t0, e.t1);
                    for t in ts {
                        let q = e.curve.eval(t);
                        if q.distance(*a) < 2e-3 {
                            println!("      sample t={t:.8} {q:.6?}");
                        }
                    }
                }
            }
        }
        let _ = Vec3::ZERO;
    }
}
