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

use ploceus_eval::evaluate;
use ploceus_kernel::{Body, MeshParams};
use ploceus_sim::fea::*;
use std::sync::{Arc, Mutex};
use std::time::Duration;

static ONE: Mutex<()> = Mutex::new(());

/// These are held against sums of solid parts.
fn solid(src: &str) -> ploceus_eval::Model {
    evaluate(&format!("{src}\nprinter {{ infill: 100 }}\n"))
}

fn one() -> std::sync::MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    ploceus_eval::sim::fea::set_cache_dir(None);
    ploceus_eval::sim::fea::clear_memo();
    g
}

/// The B-rep faces behind a tessellation, as the build gives them to FEA.
struct Faces {
    tri_face: Vec<u32>,
    surfaces: Vec<ploceus_geom::Surface>,
}

impl SurfaceSnap for Faces {
    fn face_of(&self, tri: u32) -> u32 {
        self.tri_face[tri as usize]
    }
    fn project(&self, face: u32, p: [f64; 3]) -> Option<[f64; 3]> {
        let s = &self.surfaces[face as usize];
        let uv = s.project(ploceus_geom::v3(p[0], p[1], p[2]));
        let q = s.eval(uv.x, uv.y);
        Some([q.x, q.y, q.z])
    }
}

fn body(src: &str) -> Body {
    let m = solid(src);
    assert_eq!(m.errors(), 0, "{src}");
    m.parts[0].body.clone().expect("a body")
}

/// Solve `body` fixed on its faces at x = `x0`, loaded with `force` on its faces at x = `x1`, on
/// a fixed element size (no refinement): curved onto the exact faces, or straight on the facets.
fn solve_bar(b: &Body, x0: f64, x1: f64, force: [f64; 3], size: f64, curved: bool) -> FeaResult {
    let mesh = ploceus_kernel::tessellate_for_analysis(b, &MeshParams { chord_tol: 0.02, max_angle: 0.4 }, &MeshParams { chord_tol: 0.35, max_angle: 1.6 }, size);
    assert!(mesh.is_watertight());
    let vertices: Vec<[f64; 3]> = mesh.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
    let at_x = |x: f64| -> Vec<u32> { (0..mesh.triangles.len() as u32).filter(|&t| mesh.triangles[t as usize].iter().all(|&k| (vertices[k as usize][0] - x).abs() < 1e-6)).collect() };
    let surface = curved.then(|| {
        SurfaceRef(Arc::new(Faces {
            tri_face: mesh.tri_face.iter().map(|f| f.0).collect(),
            surfaces: (0..b.faces.len()).map(|i| b.surface_of(ploceus_kernel::FaceId(i as u32)).clone()).collect(),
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

/// The design that was refused: every edge rounded 1 mm.
const ALL_ROUND: &str = r#"design barf "bar test"
part bar material PLA {
  b = box(80, 12, h: 6) at {x: 0, y: 0, z: 0}
  r = fillet b.edges 1
}
fixed bar.b.side(-x)
load 20 N on bar.b.side(+x) toward -z
check deflection(bar, at: {x: 0, y: 0, z: 3}) <= 5 mm
check safety_factor(bar) >= 1
"#;

fn check<'a>(m: &'a ploceus_eval::Model, start: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check {start}"))
}

#[test]
fn fine_fea_answers_on_a_bar_with_every_edge_rounded() {
    let _g = one();
    let m = solid(ALL_ROUND);
    assert_eq!(m.errors(), 0);
    // 20 s of FEA and what cannot be stopped mid-step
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
    // It breaks at the hold, where the roundings leave 5.5 mm of the 6: 1.75 by hand. (Read along the bar and
    // not across it, a quarter of its length beside the hold was left out, and it came to 2.7.)
    let s = check(&m, "safety_factor(bar");
    let v: f64 = s.detail.split(" is ").nth(1).unwrap().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap();
    assert!((1.4..1.9).contains(&v), "{}", s.detail);
}

/// An L bracket an agent would write: a 3 mm inside round, two holes, everything else rounded
/// 0.8 mm. Its first fine mesh was estimated at 42k tetrahedra and came out at 118k: the solve
/// stopped at the budget with a residual of 2.4 and that was reported as the answer.
const BRACKET: &str = r#"design lb "L bracket, rounded"
part br material PETG {
  base = box(60, 30, h: 4) at {x: 0, y: 0, z: 0}
  wall = add box(4, 30, h: 40) at {x: -28, y: 0, z: 4}
  inner = fillet edges(base.top, wall.side(+x)) 3
  holes = cut cylinder(d: 5, h: 10) at {x: 10, y: -8, z: -2}, {x: 10, y: 8, z: -2}
  soft = fillet outside 0.8
}
fixed br.base.side(-x)
load 30 N on br.base.side(+x) toward -z
// (`fine: true` asked for more than the build gave once; it is still taken.)
check safety_factor(br, fine: true) >= 2
check deflection(br, at: {x: 30, y: 0, z: 2}) <= 3 mm
"#;

#[test]
fn an_l_bracket_rounded_all_round_answers_from_a_converged_solve() {
    let _g = one();
    let m = solid(BRACKET);
    assert_eq!(m.errors(), 0);
    for start in ["deflection(br", "safety_factor(br"] {
        let c = check(&m, start);
        assert!(c.pass.is_some() && c.detail.contains("FEA:"), "{}", c.detail);
        assert!(!c.detail.contains("did not run") && !c.detail.contains("before converging"), "{}", c.detail);
    }
    // the base is a cantilever 56 mm out from the wall: P L^3 / 3 E I = 30 x 56^3 / (3 x 2000 x
    // 160) = 5.49 mm, a little more with the rounds and holes, a little less with the root round
    let d = check(&m, "deflection(br");
    let v: f64 = d.detail.split(" is ").nth(1).unwrap().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap();
    assert!((5.0..6.3).contains(&v), "{}", d.detail);
}

const PLATE_ROUNDED: &str = r#"design pl "mount plate with holes, rounded"
part plate material PLA {
  p = box(70, 50, h: 5) at {x: 0, y: 0, z: 0}
  holes = cut cylinder(d: 4, h: 10) at {x: -28, y: -18, z: -2}, {x: 28, y: -18, z: -2}, {x: -28, y: 18, z: -2}, {x: 28, y: 18, z: -2}
  mid = cut cylinder(d: 16, h: 10) at {x: 0, y: 0, z: -2}
  rim = fillet edges(p.top, mid) 1
  soft = fillet outside 0.6
}
"#;

#[test]
fn small_rounds_set_small_elements_near_them_not_through_the_part() {
    // A 5 mm plate rounded 0.6 mm all round, its facets at the build's coarse steps and the
    // fine first mesh's size: the small size the rounds set reached a coarse grid cell (1.2 mm)
    // into the plate and graded up from there, 90k tetrahedra; the size grid now follows the
    // facets, about 50k. The estimate from the points placed is within a few percent of it.
    let b = body(PLATE_ROUNDED);
    let vol = ploceus_kernel::mass::mass_props(&b).volume.abs();
    let h0 = auto_size(vol, 15_000);
    let mesh = ploceus_kernel::tessellate_for_analysis(&b, &MeshParams { chord_tol: 0.2, max_angle: 0.8 }, &MeshParams { chord_tol: 0.35, max_angle: 1.6 }, h0);
    let v: Vec<[f64; 3]> = mesh.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &v {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let longest = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
    let size = ploceus_sim::tetmesh::SizeGrid::uniform(lo, hi, h0, ((longest / (h0 * 0.5)).ceil() as usize).clamp(4, 96));
    let opts = ploceus_sim::tetmesh::TetMeshOptions::default();
    let tm = ploceus_sim::tetmesh::tetrahedralize(&v, &mesh.triangles, &size, &opts).expect("meshes");
    eprintln!("{} tets", tm.tets.len());
    assert!(tm.tets.len() < 65_000, "{} tets", tm.tets.len());
    assert!((tm.stats.volume - tm.stats.surface_volume).abs() < 1e-6 * vol);
}

/// A hub pressed on a shaft, the rims of its bore rounded 0.5 mm: they were cut as finely as the bore that presses, into 13,700
/// triangles each, and the stress beside them was another on every mesh.
#[test]
fn a_rounded_rim_beside_what_presses_is_cut_no_finer_than_a_round() {
    let b = body("part hub material steel {\n  h = cylinder(d: 32, h: 20) at {x: 0, y: 0, z: 15}\n  bore = cut cylinder(d: 20, h: 22) at {x: 0, y: 0, z: 14}\n  lead = fillet edges(bore.side, h) 0.5\n}");
    let (inside, convex) = (MeshParams { chord_tol: 0.1, max_angle: 0.55 }, MeshParams { chord_tol: 0.35, max_angle: 1.6 });
    let count = |meets: &[bool]| {
        let m = ploceus_kernel::tessellate_for_contact(&b, &inside, &convex, 2.7, meets, &MeshParams { chord_tol: 0.1, max_angle: 0.18 });
        assert!(m.is_watertight());
        let of = |role: &str| m.tri_face.iter().filter(|f| b.faces[f.ix()].tag.to_string() == role).count();
        (of("lead.face"), of("bore.side"))
    };
    let all: Vec<bool> = b.faces.iter().map(|f| matches!(f.tag.to_string().as_str(), "lead.face" | "bore.side")).collect();
    let (rims, bore) = count(&all);
    assert!(rims < 8_000, "{rims} triangles on the rims, {bore} on the bore");
    // (The bore itself as finely as what presses is.)
    assert!(bore > 2 * count(&[]).1 / 3, "{bore} on the bore, {} where nothing presses", count(&[]).1);

    // (But a narrow nose beside a rounder flank is what presses: that keeps its steps.)
    let b = body("part cam material steel { c = cylinder(d: 40, h: 10) at {x: 0, y: 0, z: 0}\n  flat = cut box(50, 20, h: 12) at {x: 0, y: 15, z: -1}\n  nose = fillet edges(flat, c.side) 1 }");
    let nose = |meets: &[bool]| {
        let m = ploceus_kernel::tessellate_for_contact(&b, &inside, &convex, 2.7, meets, &MeshParams { chord_tol: 0.1, max_angle: 0.18 });
        m.tri_face.iter().filter(|f| b.faces[f.ix()].tag.to_string() == "nose.face").count()
    };
    let round: Vec<bool> = (0..b.faces.len()).map(|i| !matches!(b.surface_of(ploceus_kernel::FaceId(i as u32)), ploceus_geom::Surface::Plane { .. })).collect();
    assert!(nose(&round) > 1_000, "{} triangles on the nose", nose(&round));
}
