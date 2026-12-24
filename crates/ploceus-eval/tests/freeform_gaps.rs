//! Revolved splines, lofts between outlines that do not match side for side, drafts on
//! sharp, spline and `along` shapes, and features placed on spheres and tori, against
//! closed forms.

use ploceus_eval::{Model, evaluate};
use ploceus_geom::{Vec3, v2, v3};
use std::f64::consts::{PI, TAU};

fn body<'a>(m: &'a Model, part: &str) -> &'a ploceus_kernel::Body {
    m.parts.iter().find(|p| p.name == part).expect("part").body.as_ref().expect("body")
}
fn volume(m: &Model, part: &str) -> f64 {
    ploceus_kernel::mass_props(body(m, part)).volume
}
fn centroid(m: &Model, part: &str) -> Vec3 {
    ploceus_kernel::mass_props(body(m, part)).centroid
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1.0), "{a} != {b} (rel {:.1e})", (a - b).abs() / b.abs().max(1.0));
}
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    for p in &m.parts {
        if let Some(b) = &p.body {
            assert!(ploceus_kernel::check(b).problems.is_empty(), "{}: {:?}", p.name, ploceus_kernel::check(b).problems);
        }
    }
    m
}
fn kinds(m: &Model, part: &str) -> Vec<&'static str> {
    let b = body(m, part);
    let mut k: Vec<&str> = b.faces.iter().map(|f| b.surfaces[f.surface.ix()].kind()).collect();
    k.sort();
    k
}
fn fails_with(src: &str, want: &str) {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(m.errors() > 0 && r.contains(want), "wanted {want:?}:\n{r}");
}

/// Pappus: a revolved outline's volume is the turn times its centroid's distance from the
/// axis times its area, both read off the same outline extruded 1 mm.
fn pappus(outline: &str, angle: f64) {
    let turn = if angle == 360.0 { String::new() } else { format!(", angle: {angle}") };
    let src = format!("part flat material PLA {{\n  body = {}, h: 1)\n}}\npart turned material PLA {{\n  body = revolve({outline}{turn}) at {{x: 200}}\n}}\n", &outline[..outline.len() - 1]);
    let m = clean(&src);
    let (a, xbar) = (volume(&m, "flat"), centroid(&m, "flat").x);
    close(volume(&m, "turned"), angle.to_radians() * xbar * a, 1e-9);
}

#[test]
fn revolved_spline_outlines() {
    let ring = "spline([10, 0], [20, -3], [24, 6], [15, 12])";
    let vase = "polygon([0, 0], [20, 0], spline([28, 25], [16, 50]), [12, 70], [0, 70])";
    let mixed = "polygon([5, 0], [20, 0], spline([24, 10]), [15, 20], [10, 25, 3], [5, 25])";
    for o in [ring, vase, mixed] {
        pappus(o, 360.0);
        pappus(o, 120.0);
    }
    // Lines and arcs keep their analytic faces next to the smooth run.
    let m = clean(&format!("part p material PLA {{\n  body = revolve({mixed})\n}}\n"));
    let k = kinds(&m, "p");
    for want in ["plane", "cone", "torus", "cylinder", "spline surface"] {
        assert!(k.contains(&want), "{want} in {k:?}");
    }
    // Closed forms: a revolved line is a frustum, a revolved arc centred on the axis a sphere.
    let m = clean("part f material PLA {\n  body = revolve(polygon([0, 0], [10, 0], [6, 20], [0, 20]))\n}\npart s material PLA {\n  body = revolve(polygon([0, 0], [10, 0], [10, 10, 10], [0, 10]), angle: 90)\n}\n");
    close(volume(&m, "f"), PI * 20.0 / 3.0 * (100.0 + 60.0 + 36.0), 1e-12);
    close(volume(&m, "s"), 0.25 * 2.0 / 3.0 * PI * 1000.0, 1e-12);
    assert!(kinds(&m, "s").contains(&"sphere"));
    // Smooth runs in a polygon name their faces after the point they start from.
    let m = clean("part p material PLA {\n  body = polygon([0, 0], [40, 0], [40, 10], spline([20, 25]), [0, 10], h: 5)\n  hole = cut cylinder(d: 4) on body.top at {x: 20, y: 12} through\n  tab = add box(4, 2, h: 1) on body.side(2)\n}\n");
    let b = body(&m, "p");
    assert!(b.faces.iter().any(|f| f.tag.role == "side(3)" && b.surfaces[f.surface.ix()].kind() == "spline surface"));
    fails_with("part p material PLA {\n  body = revolve(polygon([0, 0], [20, 0], spline([15, 20]), [0, 30]))\n}\n", "touches the axis");
    fails_with("part p material PLA {\n  body = polygon([0, 0], [40, 0, 3], spline([30, 20]), [0, 10], h: 5)\n}\n", "next to a smooth run");
    fails_with("part p material PLA {\n  body = spline([0, 0], [10, 5])\n}\n", "smooth run inside a polygon");
}

/// The area of a polygon given by its corners.
fn area(p: &[(f64, f64)]) -> f64 {
    0.5 * (0..p.len()).map(|i| p[i].0 * p[(i + 1) % p.len()].1 - p[(i + 1) % p.len()].0 * p[i].1).sum::<f64>()
}

#[test]
fn lofts_between_different_outlines() {
    // A square to a hexagon (corners on 0, 60, …): each square corner pairs with the
    // hexagon corner 15 degrees away; the hexagon's corners at 0 and 180 split the square's
    // sides there. Straight bands, so the prismatoid formula holds with that middle.
    let m = clean("part p material PLA {\n  body = loft(rect(40, 40), hex(af: 30), h: 30)\n}\n");
    let rc = 30.0 / 3f64.sqrt();
    let hexv: Vec<(f64, f64)> = (0..6).map(|k| (rc * (k as f64 * PI / 3.0).cos(), rc * (k as f64 * PI / 3.0).sin())).collect();
    let sq = [(20.0, 0.0), (20.0, 20.0), (-20.0, 20.0), (-20.0, 0.0), (-20.0, -20.0), (20.0, -20.0)];
    let mid: Vec<(f64, f64)> = sq.iter().zip(&hexv).map(|(a, b)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)).collect();
    close(volume(&m, "p"), 30.0 / 6.0 * (1600.0 + 4.0 * area(&mid) + area(&hexv)), 1e-10);
    // The bands between the parallel top and bottom sides are planes; one face per band.
    let k = kinds(&m, "p");
    assert_eq!(k.iter().filter(|&&x| x == "plane").count(), 4, "{k:?}");
    assert_eq!(k.len(), 8, "{k:?}");

    // Five sides to seven, ruled: every band is ruled between matched points, so a
    // cross-section's area is quadratic in height: the lower half's volume follows from the
    // whole and the end areas.
    let pent = "polygon([20, 0], [6.18, 19.02], [-16.18, 11.76], [-16.18, -11.76], [6.18, -19.02])";
    let hept = "polygon([15, 0], [9.35, 11.73], [-3.34, 14.62], [-13.51, 6.51], [-13.51, -6.51], [-3.34, -14.62], [9.35, -11.73])";
    let src = format!("part a material PLA {{\n  body = loft({pent}, {hept}, h: 25)\n}}\npart b material PLA {{\n  body = loft({pent}, {hept}, h: 25)\n  top = cut box(100, 100, depth: 12.5) on body.top\n}}\n");
    let m = clean(&src);
    let a0 = area(&[(20.0, 0.0), (6.18, 19.02), (-16.18, 11.76), (-16.18, -11.76), (6.18, -19.02)]);
    let a1 = area(&[(15.0, 0.0), (9.35, 11.73), (-3.34, 14.62), (-13.51, 6.51), (-13.51, -6.51), (-3.34, -14.62), (9.35, -11.73)]);
    let (h, v) = (25.0, volume(&m, "a"));
    // A(z) = a0 + b z + c z^2: from v and a1.
    let (bb, cc) = {
        // v = a0 h + b h^2 / 2 + c h^3 / 3, a1 = a0 + b h + c h^2.
        let c = (v - a0 * h - (a1 - a0) * h / 2.0) / (h * h * h / 3.0 - h * h * h / 2.0);
        ((a1 - a0 - c * h * h) / h, c)
    };
    close(volume(&m, "b"), a0 * h / 2.0 + bb * h * h / 8.0 + cc * h * h * h / 24.0, 1e-9);
    assert!(body(&m, "a").faces.len() >= 9, "{}", body(&m, "a").faces.len());

    // Three outlines, smooth: one face per side run, from the bottom to the top.
    let m = clean("part p material PLA {\n  body = loft(rect(40, 30, r: 5), hex(af: 30), circle(d: 20), h: 40)\n  pin = add cylinder(d: 4, h: 4) on body.top\n}\n");
    let b = body(&m, "p");
    let sides = b.faces.iter().filter(|f| f.tag.feature == "body" && f.tag.role != "top" && f.tag.role != "bottom").count();
    assert_eq!(sides, 10, "{:?}", kinds(&m, "p"));
    // Ruled through the three: a face per band.
    let m = clean("part p material PLA {\n  body = loft(rect(40, 30, r: 5), hex(af: 30), circle(d: 20), h: 40, ruled: true)\n  hole = cut cylinder(d: 6, depth: 10) on body.top at {x: 3}\n}\n");
    let b = body(&m, "p");
    assert_eq!(b.faces.iter().filter(|f| f.tag.feature == "body" && f.tag.role != "top" && f.tag.role != "bottom").count(), 20);

    fails_with("part p material PLA {\n  body = loft(polygon([0, 0], [30, 0], [30, 30], [20, 30], [20, 10], [10, 10], [10, 30], [0, 30]), hex(af: 20), h: 20)\n}\n", "not star-shaped");
    fails_with("part p material PLA {\n  body = loft(polygon([0, 0], [30, 0], [30, 10], [10, 10], [10, 30], [0, 30]), circle(d: 10), h: 20)\n}\n", "not star-shaped");
}

/// The volume of a draft by Simpson's rule over the height, given the outline's area at
/// each inset.
fn drafted(area: impl Fn(f64) -> f64, h: f64, taper: f64) -> f64 {
    let n = 4000;
    (0..=n).map(|i| (if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }) * area(h * i as f64 / n as f64 * taper)).sum::<f64>() * h / n as f64 / 3.0
}

#[test]
fn drafts_on_sharp_spline_and_along_shapes() {
    // A straight side meeting a quarter circle at a sharp corner: its area inset by d is a
    // rectangle plus a disc's slice.
    let t3 = 3f64.to_radians().tan();
    let m = clean("part p material PLA {\n  body = polygon([0, 0], [20, 0], [20, 10, 10], [0, 10], h: 12) draft 3\n  pin = add cylinder(d: 2, h: 2) on body.top at {x: 5, y: 5}\n}\n");
    let a = |d: f64| {
        let r = 10.0 - d;
        (10.0 - d) * (10.0 - 2.0 * d) + PI * r * r / 4.0 - d / 2.0 * (r * r - d * d).sqrt() - r * r / 2.0 * (d / r).asin()
    };
    close(volume(&m, "p"), drafted(a, 12.0, t3) + PI * 2.0, 1e-9);
    assert!(kinds(&m, "p").iter().all(|&k| k == "plane" || k == "cone" || k == "cylinder"), "{:?}", kinds(&m, "p"));

    // A closed spline: its area inset by d is A - L d + pi d^2.
    let pts = [v2(0.0, 0.0), v2(15.0, -2.0), v2(20.0, 8.0), v2(12.0, 16.0), v2(2.0, 12.0)];
    let lp = ploceus_kernel::profile::spline_loop(&pts, "side").unwrap();
    let ploceus_kernel::Seg::Spline { curve, .. } = &lp.segs[0] else { unreachable!() };
    // Its length by Simpson's rule, finely.
    let n = 200_000;
    let l = (0..=n).map(|i| (if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }) * curve.deriv(TAU * i as f64 / n as f64).length()).sum::<f64>() * TAU / n as f64 / 3.0;
    let a0 = lp.signed_area().abs();
    let (h, t) = (8.0, 4f64.to_radians().tan());
    let src = "part p material PLA {\n  base = box(60, 60, h: 10)\n  blob = add spline([0, 0], [15, -2], [20, 8], [12, 16], [2, 12], h: 8) on base.top draft 4\n}\npart q material PLA {\n  base = box(60, 60, h: 10)\n  well = cut spline([0, 0], [15, -2], [20, 8], [12, 16], [2, 12], depth: 8) on base.top draft 4\n}\n";
    let m = clean(src);
    let want = a0 * h - l * t * h * h / 2.0 + PI * t * t * h * h * h / 3.0;
    // The surface is within 1e-9 mm of the exact one; the volume integral over fitted
    // surfaces is good to about 1e-7.
    close(volume(&m, "p") - 36000.0, want, 5e-7);
    close(36000.0 - volume(&m, "q"), want, 5e-7);
    // A polygon with a smooth run takes a draft too.
    let m = clean("part p material PLA {\n  body = polygon([0, 0], [30, 0], [30, 10], spline([15, 18]), [0, 10], h: 10) draft 5\n  pin = add cylinder(d: 3, h: 3) on body.top at {x: 15, y: 8}\n}\n");
    let plain = clean("part p material PLA {\n  body = polygon([0, 0], [30, 0], [30, 10], spline([15, 18]), [0, 10], h: 10)\n}\n");
    assert!(volume(&m, "p") < volume(&plain, "p"));

    // Placed `along` a direction: the same solid as on a face, narrowing toward its far end.
    let tri = "polygon([-10, 0], [10, 0], [0, 15], h: 20)";
    let src = format!("part a material PLA {{\n  body = {tri} draft 3\n}}\npart b material PLA {{\n  body = {tri} at {{x: 50}} along +x draft 3\n}}\npart c material PLA {{\n  body = {tri} at {{y: 100}} along -y draft 3\n}}\n");
    let m = clean(&src);
    for p in ["b", "c"] {
        close(volume(&m, p), volume(&m, "a"), 1e-12);
        let b = body(&m, p);
        let area_of = |role: &str| {
            let f = b.faces.iter().position(|f| f.tag.role == role).unwrap();
            ploceus_kernel::face_place(b, ploceus_kernel::FaceId(f as u32)).unwrap().area
        };
        assert!(area_of("top") < area_of("bottom"), "{p}: the far end is the narrow one");
    }
    let m = clean("part f material PLA {\n  base = box(40, 40, h: 30)\n  slot = cut polygon([-5, 0], [5, 0], [0, 8], depth: 15) at {x: 20, y: 0, z: 10} along -x draft 4\n}\n");
    let t4 = 4f64.to_radians().tan();
    let tri_area = |d: f64| {
        // The triangle's sides moved in by d: similar, its inradius r shrunk by d.
        let r = 80.0 / (10.0 + 2.0 * 89f64.sqrt());
        40.0 * ((r - d) / r).powi(2)
    };
    close(48000.0 - volume(&m, "f"), drafted(tri_area, 15.0, t4), 1e-9);
}

#[test]
fn features_on_spheres_and_tori() {
    // A hole normal to a ball at latitude 30, longitude 45: it removes a cylinder of its
    // depth below the tangent plane, less what the sphere falls away from that plane.
    let (big, r, depth) = (20.0, 1.5, 8.0);
    let removed = PI * r * r * (depth - big) + TAU / 3.0 * (big * big * big - (big * big - r * r).powf(1.5));
    let src = "part a material PLA {\n  ball = sphere(d: 40)\n}\npart b material PLA {\n  ball = sphere(d: 40)\n  hole = cut hole(d: 3, depth: 8) on ball.side at {angle: 45, lat: 30}\n}\n";
    let m = clean(src);
    close(volume(&m, "a") - volume(&m, "b"), removed, 1e-9);
    // On the line from the centre through that latitude and longitude.
    let (va, vb) = (volume(&m, "a"), volume(&m, "b"));
    let c = (centroid(&m, "a") * va - centroid(&m, "b") * vb) * (1.0 / (va - vb));
    let centre = v3(0.0, 0.0, 20.0);
    let (lat, lon) = (30f64.to_radians(), 45f64.to_radians());
    let dir = v3(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin());
    assert!((c - centre).cross(dir).length() < 1e-6, "{:?}", c);
    // `around` with a latitude, a point given by coordinates, and the top by default.
    let m = clean("part p material PLA {\n  ball = sphere(d: 40)\n  top = cut hole(d: 4, depth: 6) on ball.side\n  ring = cut hole(d: 2, depth: 3) on ball.side at around(6, lat: -20)\n  stud = add cylinder(d: 6, h: 5) on ball.side at {x: 20, y: 0, z: 20}\n  knob = add cylinder(d: 4, h: 2) on stud.top\n}\n");
    let ext = |name: &str| m.parts[0].features.iter().find(|f| f.name == name).unwrap().extent.unwrap();
    let (lo, hi) = ext("top");
    assert!((lo.x + hi.x).abs() < 1e-6 && (hi.z - 40.0).abs() < 0.2, "{lo:?} {hi:?}");
    let (lo, _) = ext("knob");
    assert!((lo.x - 25.0).abs() < 1e-6, "stud stands out along +x: {lo:?}");
    // A dome's top is its middle.
    let m = clean("part p material PLA {\n  base = cylinder(d: 30, h: 10)\n  top = add dome(d: 30) on base.top\n  pin = cut hole(d: 3, depth: 5) on top.side\n}\n");
    let (lo, hi) = m.parts[0].features.iter().find(|f| f.name == "pin").unwrap().extent.unwrap();
    assert!((lo.x + hi.x).abs() < 1e-6 && (lo.y + hi.y).abs() < 1e-6, "{lo:?} {hi:?}");

    // A torus: `tube` goes round its tube; the peg's middle stays in the meridian plane.
    let ring = "body = revolve(polygon([13, -6, 6], [25, -6, 6], [25, 6, 6], [13, 6, 6]))";
    let src = format!("part a material PLA {{\n  {ring}\n}}\npart b material PLA {{\n  {ring}\n  peg = add cylinder(d: 4, h: 6) on body.round(2) at {{angle: 90, tube: -30}}\n  holes = cut hole(d: 2, depth: 3) on body.round(3) at around(4)\n}}\n");
    let m = clean(&src);
    let pb = &m.parts[1];
    let (lo, hi) = pb.features.iter().find(|f| f.name == "peg").unwrap().extent.unwrap();
    assert!((lo.x + hi.x).abs() < 1e-6, "{lo:?} {hi:?}");
    let tip = v3(0.0, 19.0, 0.0) + v3(0.0, (-30f64).to_radians().cos(), (-30f64).to_radians().sin()) * 12.0;
    assert!((hi.y - tip.y - 2.0 * 0.5).abs() < 1.0 && lo.z < tip.z, "{lo:?} {hi:?} {tip:?}");
    fails_with(&format!("part p material PLA {{\n  {ring}\n  peg = add cylinder(d: 4, h: 6) on body.round(2) at {{angle: 90, tube: 45}}\n}}\n"), "off the face");
    fails_with("part p material PLA {\n  ball = sphere(d: 40)\n  h = cut hole(d: 3, depth: 4) on ball.side at {angle: 10, tube: 30}\n}\n", "`tube` is not used on a sphere");
    fails_with("part p material PLA {\n  base = box(10, 10, h: 5)\n  h = cut hole(d: 3, depth: 4) on base.top at {lat: 30}\n}\n", "this face is flat");
}
