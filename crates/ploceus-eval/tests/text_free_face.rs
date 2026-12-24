//! Text on free-form faces (a revolved spline's side, a loft's side): projected onto the face
//! (`Wrap::Project`), its floor (or top) the face moved in (or out) along its normal, joined
//! straight to the face where it lies inside it and by a boolean where it does not.

use ploceus_eval::{Model, digest, evaluate};

fn ok(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    m
}
fn delta(m: &Model, feat: &str) -> f64 {
    let fs = &m.parts[0].features;
    let i = fs.iter().position(|f| f.name == feat).unwrap();
    fs[i].volume.unwrap() - fs[i - 1].volume.unwrap()
}
fn summary<'a>(m: &'a Model, feat: &str) -> &'a str {
    &m.parts[0].features.iter().find(|f| f.name == feat).unwrap().summary
}
fn valid(m: &Model) {
    for p in &m.parts {
        let b = p.body.as_ref().unwrap();
        let r = ploceus_kernel::check(b);
        assert!(r.is_valid(), "{}: {:?}", p.name, r.problems);
    }
}

const VASE: &str = "part vase material PLA {\n  body = revolve(polygon([0, 0], [30, 0], spline([36, 30], [26, 60]), [30, 90], [0, 90]))\n  label = LINE\n}\n";

/// The same lettering cut into a flat face: its volume, for comparing.
fn flat_volume(text: &str, size: f64, depth: f64) -> f64 {
    let src = format!("part p material PLA {{\n  body = box(80, 80, h: 10)\n  label = cut text(\"{text}\", size: {size}, depth: {depth}) on body.top\n}}\n");
    -delta(&ok(&src), "label")
}

#[test]
fn text_is_engraved_and_embossed_on_a_revolved_spline_side() {
    let flat = flat_volume("PLOCEUS", 8.0, 0.6);
    for (line, sign) in [("cut text(\"PLOCEUS\", size: 8, depth: 0.6) on body.side(2) at {angle: 90, z: 40}", -1.0), ("add text(\"PLOCEUS\", size: 8, h: 0.6) on body.side(2) at {angle: 200, z: 50}", 1.0)] {
        let src = VASE.replace("LINE", line);
        let t = std::time::Instant::now();
        let m = ok(&src);
        let ms = t.elapsed().as_millis();
        assert!(m.diags.iter().all(|d| d.code != "E0921"), "{}", digest(&m, &src, "t.weave"));
        valid(&m);
        let line = summary(&m, "label").to_string();
        assert!(line.contains("wrapped round the revolved free-form face"), "{line}");
        assert!(!line.contains("also opens through"), "{line}");
        // On a face curved round about 33 mm, 0.6 deep: the same as flat to within a few
        // percent (lengths are kept out from the point to second order; the floor's area
        // shrinks by depth/R inside, the top's grows outside). Where the side bends gently
        // (z 40) to within 2%; higher, where its curve turns, to within 8%.
        let got = sign * delta(&m, "label");
        let tol = if sign < 0.0 { 0.02 } else { 0.08 };
        assert!((got - flat).abs() < tol * flat, "{line}: {got} against {flat} flat");
        // Joined straight to the face (no general boolean): quick.
        assert!(ms < 2500, "{ms} ms");
    }
}

#[test]
fn the_engraving_floor_is_the_face_moved_in() {
    let src = VASE.replace("LINE", "cut text(\"OK\", size: 10, depth: 0.8) on body.side(2) at {angle: 90, z: 45}");
    let m = ok(&src);
    valid(&m);
    let b = m.parts[0].body.as_ref().unwrap();
    let side = (0..b.faces.len()).find(|&i| b.faces[i].tag.feature == "body" && matches!(b.surfaces[b.faces[i].surface.ix()], ploceus_geom::Surface::Spline(_))).unwrap();
    let surf = b.surfaces[b.faces[side].surface.ix()].clone();
    let mesh = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.005, max_angle: 0.2 });
    let mut n = 0;
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let face = &b.faces[f.ix()];
        if face.tag.feature != "label" || face.tag.role != "floor" {
            continue;
        }
        for &i in t {
            let p = mesh.positions[i as usize];
            let uv = surf.project(p);
            let d = surf.eval(uv.x, uv.y).distance(p);
            assert!((d - 0.8).abs() < 0.01, "floor point {p:?} is {d} mm from the face");
            n += 1;
        }
    }
    assert!(n > 10);
}

#[test]
fn text_on_a_loft_side_and_at_the_default_spot() {
    let src = "part l material PLA {\n  body = loft(rect(40, 30), circle(d: 30), h: 40)\n  label = add text(\"HI\", size: 8, h: 0.6) on body.side(-y)\n}\n";
    let m = ok(src);
    valid(&m);
    assert!(delta(&m, "label") > 0.0);
    // With no spot given, the label goes half way up at angle 0 (on a revolved face's seam:
    // joined by a boolean there).
    let src = VASE.replace("LINE", "cut text(\"PLOCEUS\", size: 8, depth: 0.6) on body.side(2)");
    let m = ok(&src);
    valid(&m);
    let flat = flat_volume("PLOCEUS", 8.0, 0.6);
    assert!((-delta(&m, "label") - flat).abs() < 0.05 * flat);
}

#[test]
fn text_on_free_form_faces_fuzz() {
    // Sizes, depths and spots an agent writes: each one valid, or refused with E0663 only
    // where it cannot follow the face (too deep for its bend, or folding).
    let mut built = 0;
    for (k, &(size, depth, angle, z)) in [(5.0, 0.4, 30.0, 20.0), (6.0, 0.6, 120.0, 35.0), (10.0, 1.0, 250.0, 55.0), (4.0, 0.5, 300.0, 70.0), (7.0, 0.8, 160.0, 45.0)].iter().enumerate() {
        let mode = if k % 2 == 0 { format!("cut text(\"Ab3\", size: {size}, depth: {depth})") } else { format!("add text(\"Ab3\", size: {size}, h: {depth})") };
        let src = VASE.replace("LINE", &format!("{mode} on body.side(2) at {{angle: {angle}, z: {z}}}"));
        let m = evaluate(&src);
        if m.errors() == 0 {
            valid(&m);
            built += 1;
        } else {
            assert!(m.diags.iter().all(|d| d.code == "E0663"), "{}", digest(&m, &src, "t.weave"));
        }
    }
    assert_eq!(built, 5);
}
