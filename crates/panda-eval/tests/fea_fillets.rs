//! Fine FEA on parts with small rounds (TODO limitation "fea-fillets"): an 80 x 12 x 6 bar with
//! every edge rounded 1 mm was refused, because the 0.16 mm wide facet strips of its rounds set
//! the element size all along them (an estimated 120k-290k tetrahedra). The analysis
//! tessellation now meshes curved faces in near-equilateral triangles, the quadratic elements
//! are curved onto the exact faces, and the solver starts with a p-multigrid level.
//!
//! Checked against closed forms: a bar rounded along its length bends as its rounded section's
//! second moment says (stress at mid-span against M c / I, and the change of tip deflection from
//! the square bar against the ratio of the two I's), and a plate with a hole in tension peaks at
//! Heywood's finite-width concentration.

use panda_eval::evaluate;
use panda_kernel::{Body, MeshParams};
use panda_sim::fea::*;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static ONE: Mutex<()> = Mutex::new(());

fn one() -> std::sync::MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    panda_eval::sim::fea::set_cache_dir(None);
    panda_eval::sim::fea::clear_memo();
    g
}

/// The B-rep faces behind a tessellation, as the build gives them to FEA.
struct Faces {
    tri_face: Vec<u32>,
    surfaces: Vec<panda_geom::Surface>,
}

impl SurfaceSnap for Faces {
    fn face_of(&self, tri: u32) -> u32 {
        self.tri_face[tri as usize]
    }
    fn project(&self, face: u32, p: [f64; 3]) -> Option<[f64; 3]> {
        let s = &self.surfaces[face as usize];
        let uv = s.project(panda_geom::v3(p[0], p[1], p[2]));
        let q = s.eval(uv.x, uv.y);
        Some([q.x, q.y, q.z])
    }
}

fn body(src: &str) -> Body {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{src}");
    m.parts[0].body.clone().expect("a body")
}

/// Solve `body` fixed on its faces at x = `x0`, loaded with `force` on its faces at x = `x1`, on
/// a fixed element size (no refinement): curved onto the exact faces, or straight on the facets.
fn solve_bar(b: &Body, x0: f64, x1: f64, force: [f64; 3], size: f64, curved: bool) -> FeaResult {
    let mesh = panda_kernel::tessellate_for_analysis(b, &MeshParams { chord_tol: 0.02, max_angle: 0.4 }, &MeshParams { chord_tol: 0.35, max_angle: 1.6 }, size);
    assert!(mesh.is_watertight());
    let vertices: Vec<[f64; 3]> = mesh.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
    let at_x = |x: f64| -> Vec<u32> { (0..mesh.triangles.len() as u32).filter(|&t| mesh.triangles[t as usize].iter().all(|&k| (vertices[k as usize][0] - x).abs() < 1e-6)).collect() };
    let surface = curved.then(|| {
        SurfaceRef(Arc::new(Faces {
            tri_face: mesh.tri_face.iter().map(|f| f.0).collect(),
            surfaces: (0..b.faces.len()).map(|i| b.surface_of(panda_kernel::FaceId(i as u32)).clone()).collect(),
        }) as Arc<dyn SurfaceSnap>)
    });
    let problem = FeaProblem {
        vertices: vertices.clone(),
        triangles: mesh.triangles.clone(),
        material: Elastic::isotropic(2000.0, 0.3, 1240.0),
        supports: vec![Support::fixed("root", at_x(x0))],
        loads: vec![Load::force("tip", at_x(x1), force)],
        options: FeaOptions { budget: Duration::from_secs(120), size: Some(size), adaptive: false, surface, ..FeaOptions::default() },
    };
    solve(&problem).expect("solves")
}

/// Second moment about the mid-plane of a 12 x 6 section with its four corners rounded `r`.
fn rounded_section_i(r: f64) -> f64 {
    // each corner loses the spandrel between its square and its quarter circle
    let n = 2000;
    let mut lost = 0.0;
    let d = r / n as f64;
    for i in 0..n {
        for j in 0..n {
            let (u, v) = ((i as f64 + 0.5) * d, (j as f64 + 0.5) * d); // from the corner
            if (u - r).powi(2) + (v - r).powi(2) > r * r {
                lost += (3.0 - v).powi(2) * d * d;
            }
        }
    }
    12.0 * 216.0 / 12.0 - 4.0 * lost
}

const ROUNDED: &str = r#"design rb "a bar rounded along its length"
part bar material PLA {
  b = box(80, 12, h: 6) at {x: 0, y: 0, z: 0}
  r1 = fillet edges(b.top, b.side(-y)) 1
  r2 = fillet edges(b.top, b.side(+y)) 1
  r3 = fillet edges(b.bottom, b.side(-y)) 1
  r4 = fillet edges(b.bottom, b.side(+y)) 1
}
"#;

const SQUARE: &str = r#"design sb "the same bar square"
part bar material PLA {
  b = box(80, 12, h: 6) at {x: 0, y: 0, z: 0}
}
"#;

#[test]
fn a_bar_rounded_along_its_length_bends_as_its_section_says() {
    let _g = one();
    let (rounded, square) = (body(ROUNDED), body(SQUARE));
    let f = [0.0, 0.0, -20.0];
    let h = 1.2;
    let rc = solve_bar(&rounded, -40.0, 40.0, f, h, true);
    let rs = solve_bar(&rounded, -40.0, 40.0, f, h, false);
    let sq = solve_bar(&square, -40.0, 40.0, f, h, false);
    assert!(rc.stats.curved_tets > 0, "{:?}", rc.stats);
    let i_r = rounded_section_i(1.0);
    // bending stress on the top face at mid-span: M c / I, M = 20 N x 40 mm
    let exact = 20.0 * 40.0 * 3.0 / i_r;
    let sxx = |r: &FeaResult| r.stress_at([0.0, 0.0, 6.0 - 1e-6]).expect("inside")[0];
    let (curved, straight) = (sxx(&rc), sxx(&rs));
    eprintln!("mid-span top stress: curved {curved:.4}, straight {straight:.4}, M c / I {exact:.4} MPa (I {i_r:.3} mm^4)");
    assert!((curved - exact).abs() / exact < 0.02, "curved {curved} against {exact}");
    // tip deflection: rounding the corners lowers I by 3.2%; the square bar's own FEA takes out
    // the clamp and shear terms
    let tip = |r: &FeaResult| -r.displacement_at([40.0 - 1e-6, 0.0, 3.0]).expect("inside")[2];
    let ratio = |r: &FeaResult| tip(r) / tip(&sq);
    let want = 216.0 / i_r;
    eprintln!("tip deflection over the square bar's: curved {:.4}, straight {:.4}, I ratio {want:.4}", ratio(&rc), ratio(&rs));
    assert!((ratio(&rc) - want).abs() < 0.008, "curved {} against {want}", ratio(&rc));
    // the straight elements (the rounds as chamfers) are farther off on both counts
    assert!((ratio(&rs) - want).abs() > (ratio(&rc) - want).abs(), "straight {} curved {} want {want}", ratio(&rs), ratio(&rc));
    assert!((straight - exact).abs() > (curved - exact).abs(), "straight {straight} curved {curved} want {exact}");
}

const PLATE: &str = r#"design ph "a plate with a hole, pulled"
part plate material PLA {
  p = box(80, 40, h: 4) at {x: 40, y: 20, z: 0}
  hole = cut cylinder(d: 12, h: 10) at {x: 40, y: 20, z: -3}
}
"#;

#[test]
fn a_plate_with_a_hole_peaks_at_heywoods_concentration() {
    let _g = one();
    let b = body(PLATE);
    let r = solve_bar(&b, 0.0, 80.0, [400.0, 0.0, 0.0], 1.5, true);
    assert!(r.stats.curved_tets > 0, "{:?}", r.stats);
    // Heywood: Kt = 2 + (1 - d / W)^3 on the net section, d / W = 0.3
    let net = 400.0 / ((40.0 - 12.0) * 4.0);
    let exact = (2.0 + 0.7f64.powi(3)) * net;
    let at = r.stress_at([40.0, 26.0 + 1e-6, 2.0]).expect("inside");
    let s = at[0];
    eprintln!("hole edge stress {s:.3} MPa against Heywood's {exact:.3} MPa (von Mises {:.3})", von_mises(&at));
    assert!((s - exact).abs() / exact < 0.06, "{s} against {exact}");
}

/// The design that was refused: every edge rounded 1 mm, `fine: true`.
const ALL_ROUND: &str = r#"design barf "bar test"
part bar material PLA {
  b = box(80, 12, h: 6) at {x: 0, y: 0, z: 0}
  r = fillet b.edges 1
}
fixed bar.b.side(-x)
load 20 N on bar.b.side(+x) toward -z
check deflection(bar, at: {x: 0, y: 0, z: 3}, fine: true) <= 5 mm
check safety_factor(bar, fine: true) >= 1
"#;

fn check<'a>(m: &'a panda_eval::Model, start: &str) -> &'a panda_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check {start}"))
}

#[test]
fn fine_fea_answers_on_a_bar_with_every_edge_rounded() {
    let _g = one();
    let t0 = Instant::now();
    let m = evaluate(ALL_ROUND);
    let took = t0.elapsed();
    assert_eq!(m.errors(), 0);
    // 20 s of FEA and what cannot be stopped mid-step
    assert!(took < Duration::from_secs(30), "took {took:?}");
    for start in ["deflection(bar", "safety_factor(bar"] {
        let c = check(&m, start);
        assert!(c.pass.is_some() && c.detail.contains("FEA:"), "{}", c.detail);
        assert!(!c.detail.contains("did not run") && !c.detail.contains("would need about"), "{}", c.detail);
    }
    // mid-span deflection of a cantilever loaded at its tip, 5/16 of the tip's: about 1.7 mm
    // on PLA (E 3000 along the layers), more with the rounded root's smaller held face
    let d = check(&m, "deflection(bar");
    let v: f64 = d.detail.split(" is ").nth(1).unwrap().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap();
    assert!((1.5..2.6).contains(&v), "{}", d.detail);
}
