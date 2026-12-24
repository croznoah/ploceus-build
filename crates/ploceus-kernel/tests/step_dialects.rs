//! STEP files in the styles of SolidWorks, Fusion 360, Onshape and FreeCAD, and files that
//! need healing (written by agent-eval/tools/step_dialect_fixtures.py, each around a solid
//! with a closed-form volume): each reads as a valid solid with that volume, or is refused in
//! plain words. Files that need nothing mended report no healing; the others report each
//! repair they needed.

use std::path::Path;
use ploceus_kernel_testmods::timing;

fn read(dir: &Path, n: &str, ext: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(format!("{n}.{ext}"))).ok().map(|s| s.trim().to_string())
}

#[test]
fn dialect_files_read_back() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dialects");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|e| {
        let p = e.ok()?.path();
        (p.extension()? == "step").then(|| p.file_stem().unwrap().to_str().unwrap().to_owned())
    }).collect();
    names.sort();
    assert!(names.len() >= 14, "only {} fixtures in {}", names.len(), dir.display());
    for n in &names {
        let text = read(&dir, n, "step").unwrap();
        let slow = timing::starved();
        let t = std::time::Instant::now();
        let got = ploceus_kernel::step_read::read_step(&text);
        if let Some(word) = read(&dir, n, "refuse") {
            let e = got.err().unwrap_or_else(|| panic!("{n}: read, but should be refused"));
            assert!(e.to_string().contains(&word), "{n}: {e}");
            continue;
        }
        let imp = got.unwrap_or_else(|e| panic!("{n}: {e}"));
        assert!(t.elapsed().as_secs_f64() < timing::scale(2.0, slow), "{n}: {:.2} s to read", t.elapsed().as_secs_f64());
        let want: f64 = read(&dir, n, "vol").unwrap().parse().unwrap();
        let v = ploceus_kernel::mass_props(&imp.body).volume;
        assert!((v - want).abs() <= 1e-6 * want, "{n}: volume {v}, want {want}");
        let r = ploceus_kernel::check::check(&imp.body);
        assert!(r.is_valid(), "{n}: {:?}", r.problems);
        // No edge jumps across a spline face at its very end (where the face narrows to a point,
        // every place along that side is the same one).
        for c in imp.body.coedges.iter().filter(|c| matches!(c.pcurve, ploceus_geom::PCurve::OnSurface { surf: ploceus_geom::Surface::Spline(_), .. })) {
            let e = &imp.body.edges[c.edge.ix()];
            for (t, other) in [(e.t0, e.t1), (e.t1, e.t0)] {
                let (at, near) = (c.pcurve.eval(t), c.pcurve.eval(t + (other - t) * 1e-5));
                assert!(at.distance(near) < 1e-2, "{n}: edge {} jumps from {near:?} to {at:?} at its end", c.edge.0);
            }
        }
        // Its mesh is the same solid: closed, with that volume (a chord's sag aside).
        let m = ploceus_kernel::tessellate(&imp.body, &ploceus_kernel::MeshParams { chord_tol: 2e-4 * want.cbrt(), max_angle: 0.1 });
        let mv: f64 = m.triangles.iter().map(|t| { let [p, q, r] = t.map(|i| m.positions[i as usize]); p.dot(q.cross(r)) / 6.0 }).sum();
        assert!((mv - want).abs() <= 5e-3 * want, "{n}: its mesh has volume {mv}, want {want}");
        let mut sides = std::collections::HashMap::new();
        for t in &m.triangles {
            for k in 0..3 {
                *sides.entry((t[k], t[(k + 1) % 3])).or_insert(0i32) += 1;
            }
        }
        let open = sides.iter().filter(|(e, c)| sides.get(&(e.1, e.0)) != Some(c)).count();
        assert_eq!(open, 0, "{n}: {open} open sides in its mesh");
        let bad: Vec<String> = ploceus_kernel::validate(&imp.body).problems.into_iter().filter(|p| p.kind.breaks_solid()).map(|p| p.message).collect();
        assert!(bad.is_empty(), "{n}: {bad:?}");
        let solids: usize = read(&dir, n, "solids").map_or(1, |s| s.parse().unwrap());
        assert_eq!(imp.solids, solids, "{n}");
        // Each solid by itself: as many, adding up to the whole, with its product's name.
        assert_eq!(imp.parts.len(), solids, "{n}");
        let sum: f64 = imp.parts.iter().map(|p| ploceus_kernel::mass_props(&p.body).volume).sum();
        assert!((sum - want).abs() <= 1e-6 * want, "{n}: parts add up to {sum}, want {want}");
        if let Some(names) = read(&dir, n, "parts") {
            let mut got: Vec<&str> = imp.parts.iter().map(|p| p.name.as_str()).collect();
            let mut want: Vec<&str> = names.split('|').collect();
            got.sort();
            want.sort();
            assert_eq!(got, want, "{n}");
        }
        if let Some(b) = read(&dir, n, "bounds") {
            let b: Vec<f64> = b.split_whitespace().map(|x| x.parse().unwrap()).collect();
            let (lo, hi) = imp.body.bounds().unwrap();
            for (got, want) in [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z].iter().zip(&b) {
                assert!((got - want).abs() < 1e-6, "{n}: bounds {lo:?} {hi:?}, want {b:?}");
            }
        }
        match read(&dir, n, "colour") {
            Some(c) => {
                let c: Vec<f64> = c.split_whitespace().map(|x| x.parse().unwrap()).collect();
                let got = imp.colours.first().copied().flatten().unwrap_or_else(|| panic!("{n}: no colour read"));
                assert!(got.iter().zip(&c).all(|(a, b)| (a - b).abs() < 1e-9), "{n}: colour {got:?}, want {c:?}");
            }
            None => assert!(imp.colours.iter().all(|c| c.is_none()), "{n}: colours {:?}", imp.colours),
        }
        match read(&dir, n, "heal") {
            Some(words) => {
                for w in words.split('|') {
                    assert!(imp.healed.iter().any(|h| h.contains(w)), "{n}: no healing line says \"{w}\": {:?}", imp.healed);
                }
            }
            None => assert!(imp.healed.is_empty(), "{n}: healed {:?}", imp.healed),
        }
    }
}

/// The healing a sloppy file needs, line by line, with the sizes involved.
#[test]
fn healing_is_reported_with_sizes() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dialects");
    let imp = ploceus_kernel::step_read::read_step(&read(&dir, "heal_box", "step").unwrap()).unwrap();
    let all = imp.healed.join("\n");
    assert!(all.contains("2 vertex pairs at the same point joined") && all.contains("2e-4 mm"), "{all}");
    assert!(all.contains("1 edge written twice"), "{all}");
    assert!(all.contains("4e-4 mm off"), "{all}");
    assert!(all.contains("1 face whose orientation disagreed"), "{all}");
    assert!(all.contains("1 face boundary wound against its face"), "{all}");
}

/// A spherical face over a pole is split into pieces that keep the ball exact: the area of
/// the cut ball is the sphere's zone plus the disc.
#[test]
fn split_sphere_keeps_its_area() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dialects");
    let imp = ploceus_kernel::step_read::read_step(&read(&dir, "sphere_cut", "step").unwrap()).unwrap();
    let a = ploceus_kernel::mass_props(&imp.body).area;
    // Zone of a sphere of radius 10 from z = -6 to 10: 2 pi R h, h = 16; the disc of radius 8.
    let want = 2.0 * std::f64::consts::PI * 10.0 * 16.0 + std::f64::consts::PI * 64.0;
    assert!((a - want).abs() < 1e-6 * want, "area {a}, want {want}");
    // Four pieces of sphere and the disc.
    assert_eq!(imp.body.faces.len(), 5);
}

/// Splines of every degree from 8 to 12 (a circle raised in degree, so it stays a circle)
/// read back on the circle after refitting.
#[test]
fn high_degree_circles_stay_round() {
    for deg in 8..=12 {
        let text = high_degree_disc(deg);
        let imp = ploceus_kernel::step_read::read_step(&text).unwrap_or_else(|e| panic!("degree {deg}: {e}"));
        let v = ploceus_kernel::mass_props(&imp.body).volume;
        let want = std::f64::consts::PI * 25.0 * 2.0;
        assert!((v - want).abs() < 1e-7 * want, "degree {deg}: volume {v}, want {want}");
        assert!(imp.healed.iter().any(|h| h.contains("refitted")), "degree {deg}: {:?}", imp.healed);
        for e in &imp.body.edges {
            for k in 0..=16 {
                let p = e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 16.0);
                let rad = (p.x * p.x + p.y * p.y).sqrt();
                assert!(rad < 1e-9 || (rad - 5.0).abs() < 1e-6, "degree {deg}: edge point {p:?} off the circle");
            }
        }
    }
}

/// A disc 2 mm thick of radius 5, its round side one rational B-spline face of degree `deg`
/// (four quarter circles raised in degree, joined), with a closed edge top and bottom.
fn high_degree_disc(deg: usize) -> String {
    // Homogeneous quarter circles raised to `deg`.
    let w = std::f64::consts::FRAC_1_SQRT_2;
    let mut poles: Vec<[f64; 4]> = Vec::new();
    for q in 0..4 {
        let a0 = q as f64 * std::f64::consts::FRAC_PI_2;
        let p = |a: f64, k: f64| [k * a.cos(), k * a.sin()];
        let (p0, p1, p2) = (p(a0, 5.0), p(a0 + std::f64::consts::FRAC_PI_4, 5.0 / w), p(a0 + std::f64::consts::FRAC_PI_2, 5.0));
        let mut h = vec![[p0[0], p0[1], 0.0, 1.0], [p1[0] * w, p1[1] * w, 0.0, w], [p2[0], p2[1], 0.0, 1.0]];
        while h.len() - 1 < deg {
            let n = h.len() - 1;
            let mut o = vec![h[0]];
            for i in 1..=n {
                let a = i as f64 / (n + 1) as f64;
                o.push([0, 1, 2, 3].map(|d| a * h[i - 1][d] + (1.0 - a) * h[i][d]));
            }
            o.push(h[n]);
            h = o;
        }
        if q > 0 {
            h.remove(0);
        }
        poles.extend(h);
    }
    let mut out = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n");
    let mut n = 0;
    let mut add = |s: String| {
        n += 1;
        out.push_str(&format!("#{n}={s};\n"));
        n
    };
    let pt = |add: &mut dyn FnMut(String) -> usize, x: f64, y: f64, z: f64| add(format!("CARTESIAN_POINT('',({x:?},{y:?},{z:?}))"));
    let mults = format!("({},{},{},{},{})", deg + 1, deg, deg, deg, deg + 1);
    let knots = "(0.,0.25,0.5,0.75,1.)";
    let ws: Vec<String> = poles.iter().map(|h| format!("{:?}", h[3])).collect();
    let curve = |add: &mut dyn FnMut(String) -> usize, z: f64| {
        let ids: Vec<String> = poles.iter().map(|h| format!("#{}", pt(add, h[0] / h[3], h[1] / h[3], z))).collect();
        add(format!(
            "(BOUNDED_CURVE()B_SPLINE_CURVE({deg},({}),.UNSPECIFIED.,.T.,.F.)B_SPLINE_CURVE_WITH_KNOTS({mults},{knots},.UNSPECIFIED.)CURVE()GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE(({}))REPRESENTATION_ITEM(''))",
            ids.join(","),
            ws.join(",")
        ))
    };
    let (cb, ct) = (curve(&mut add, 0.0), curve(&mut add, 2.0));
    let rows: Vec<String> = poles.iter().map(|h| {
        let (x, y) = (h[0] / h[3], h[1] / h[3]);
        format!("(#{},#{})", pt(&mut add, x, y, 0.0), pt(&mut add, x, y, 2.0))
    }).collect();
    let wrows: Vec<String> = poles.iter().map(|h| format!("({:?},{:?})", h[3], h[3])).collect();
    let side = add(format!(
        "(BOUNDED_SURFACE()B_SPLINE_SURFACE({deg},1,({}),.UNSPECIFIED.,.T.,.F.,.F.)B_SPLINE_SURFACE_WITH_KNOTS({mults},(2,2),{knots},(0.,1.),.UNSPECIFIED.)GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(({}))REPRESENTATION_ITEM('')SURFACE())",
        rows.join(","),
        wrows.join(",")
    ));
    let v0 = pt(&mut add, 5.0, 0.0, 0.0);
    let v1 = pt(&mut add, 5.0, 0.0, 2.0);
    let (vb, vt) = (add(format!("VERTEX_POINT('',#{v0})")), add(format!("VERTEX_POINT('',#{v1})")));
    let eb = add(format!("EDGE_CURVE('',#{vb},#{vb},#{cb},.T.)"));
    let et = add(format!("EDGE_CURVE('',#{vt},#{vt},#{ct},.T.)"));
    let d = add("DIRECTION('',(0.,0.,1.))".into());
    let vec = add(format!("VECTOR('',#{d},1.)"));
    let seam = add(format!("LINE('',#{v0},#{vec})"));
    let es = add(format!("EDGE_CURVE('',#{vb},#{vt},#{seam},.T.)"));
    let mut oe = |e: usize, f: bool| add(format!("ORIENTED_EDGE('',*,*,#{e},{})", if f { ".T." } else { ".F." }));
    let side_loop = [oe(eb, true), oe(es, true), oe(et, false), oe(es, false)];
    let bot_loop = oe(eb, false);
    let top_loop = oe(et, true);
    let l1 = add(format!("EDGE_LOOP('',(#{},#{},#{},#{}))", side_loop[0], side_loop[1], side_loop[2], side_loop[3]));
    let l2 = add(format!("EDGE_LOOP('',(#{bot_loop}))"));
    let l3 = add(format!("EDGE_LOOP('',(#{top_loop}))"));
    let b1 = add(format!("FACE_OUTER_BOUND('',#{l1},.T.)"));
    let b2 = add(format!("FACE_OUTER_BOUND('',#{l2},.T.)"));
    let b3 = add(format!("FACE_OUTER_BOUND('',#{l3},.T.)"));
    let o0 = pt(&mut add, 0.0, 0.0, 0.0);
    let o2 = pt(&mut add, 0.0, 0.0, 2.0);
    let x = add("DIRECTION('',(1.,0.,0.))".into());
    let a0 = add(format!("AXIS2_PLACEMENT_3D('',#{o0},#{d},#{x})"));
    let a2 = add(format!("AXIS2_PLACEMENT_3D('',#{o2},#{d},#{x})"));
    let (p0, p2) = (add(format!("PLANE('',#{a0})")), add(format!("PLANE('',#{a2})")));
    let f1 = add(format!("ADVANCED_FACE('',(#{b1}),#{side},.T.)"));
    let f2 = add(format!("ADVANCED_FACE('',(#{b2}),#{p0},.F.)"));
    let f3 = add(format!("ADVANCED_FACE('',(#{b3}),#{p2},.T.)"));
    let sh = add(format!("CLOSED_SHELL('',(#{f1},#{f2},#{f3}))"));
    add(format!("MANIFOLD_SOLID_BREP('',#{sh})"));
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    out
}
