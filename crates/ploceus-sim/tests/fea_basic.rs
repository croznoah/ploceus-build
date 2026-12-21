use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{box_surface, P3};

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

#[test]
fn bar_in_tension_is_exact() {
    // 20 x 4 x 4 bar, x=0 held by slides (x on end, y and z on two sides' lines is avoided:
    // use slide on x=0 plus slide on y=0 and z=0 faces), 800 N on x=20 => sigma = 50 MPa
    let (v, t) = box_surface([0.0; 3], [20.0, 4.0, 4.0]);
    let x0 = tris_where(&v, &t, |p| p[0] == 0.0);
    let y0 = tris_where(&v, &t, |p| p[1] == 0.0);
    let z0 = tris_where(&v, &t, |p| p[2] == 0.0);
    let x1 = tris_where(&v, &t, |p| p[0] == 20.0);
    let e = 2000.0;
    let nu = 0.3;
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(e, nu, 1000.0),
        supports: vec![Support::slide("end", x0), Support::slide("side y", y0), Support::slide("side z", z0)],
        loads: vec![Load::force("pull", x1, [800.0, 0.0, 0.0])],
        options: FeaOptions { size: Some(2.0), adaptive: false, ..Default::default() },
    };
    let r = solve(&problem).unwrap();
    for l in r.summary() {
        eprintln!("{l}");
    }
    let s = r.stress_at([10.0, 2.0, 2.0]).unwrap();
    assert!((s[0] - 50.0).abs() < 1e-4, "{s:?}");
    assert!(s[1].abs() < 1e-4 && s[2].abs() < 1e-4);
    let u = r.displacement_at([20.0, 4.0, 4.0]).unwrap();
    assert!((u[0] - 50.0 / e * 20.0).abs() < 1e-6, "{u:?}");
    assert!((u[1] + nu * 50.0 / e * 4.0).abs() < 1e-6, "{u:?}");
    let rx: f64 = r.reactions.iter().map(|r| r.force[0]).sum();
    assert!((rx + 800.0).abs() < 1e-6, "{:?}", r.reactions);
}
