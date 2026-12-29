//! Smooth blends: `fillet … continuity: G2` and `blend a to b r` (G2 unless told G1). A G2
//! blend's cross-section is a quartic that leaves each face bending as that face bends across
//! the blend, so the normal curvature of the blend surface across the blend, at its two
//! boundaries, is the face's own there (0 on a flat face, 1/R on a sphere of radius R); a
//! G1 round's is the ball's, 1/r. Volumes against closed forms; the solids are checked valid.

use ploceus_eval::{Model, evaluate};
use ploceus_geom::{SplineSurface, Surface, Vec3};
use ploceus_kernel::{Body, FaceId};
use std::f64::consts::PI;

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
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
fn body(m: &Model) -> &Body {
    m.parts[0].body.as_ref().expect("body")
}
fn volume(m: &Model) -> f64 {
    ploceus_kernel::mass_props(body(m)).volume
}
fn fails_with(src: &str, code: &str, want: &str) {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(m.errors() > 0 && r.contains(code) && r.contains(want), "wanted {code} {want:?}:\n{r}");
}

/// The blend faces of feature `name` (spline faces).
fn blend_faces<'a>(b: &'a Body, name: &str) -> Vec<&'a SplineSurface> {
    (0..b.faces.len())
        .map(|i| FaceId(i as u32))
        .filter(|&f| b.faces[f.ix()].tag.feature == name)
        .filter_map(|f| match b.surface_of(f) {
            Surface::Spline(sp) => Some(&**sp),
            _ => None,
        })
        .collect()
}

/// Normal curvature across the blend (along v, the cross-section) at (u, v): the
/// magnitude, and the point.
fn across(sp: &SplineSurface, u: f64, v: f64) -> (f64, Vec3) {
    let d = sp.derivs(u, v);
    let (su, sv, svv) = (d[1][0], d[0][1], d[0][2]);
    let n = su.cross(sv).normalized();
    ((svv.dot(n) / sv.dot(sv)).abs(), d[0][0])
}

/// Normal curvature across at both boundaries, at a few stations along the blend.
fn boundary_curvatures(sp: &SplineSurface) -> Vec<(f64, Vec3)> {
    let ((u0, u1), (v0, v1)) = (sp.domain_u(), sp.domain_v());
    let mut out = Vec::new();
    for i in 1..8 {
        let u = u0 + (u1 - u0) * i as f64 / 8.0;
        out.push(across(sp, u, v0));
        out.push(across(sp, u, v1));
    }
    out
}

/// The region a G2 fillet of radius `r` takes off a square corner, in the plane of its
/// section (corner at the origin, faces along -x and -y): its area and its centroid's
/// distance in from each face. The section is the quartic with control points (-r, 0),
/// (-r/2, 0), (0, 0), (0, -r/2), (0, -r); its area is r^2 / 10 (Green's theorem on the
/// quartic, integrated here by Simpson to 1e-12).
fn corner_cut(r: f64) -> (f64, f64) {
    let p = [(-r, 0.0), (-r / 2.0, 0.0), (0.0, 0.0), (0.0, -r / 2.0), (0.0, -r)];
    let b = |t: f64| {
        let u = 1.0 - t;
        let w = [u * u * u * u, 4.0 * t * u * u * u, 6.0 * t * t * u * u, 4.0 * t * t * t * u, t * t * t * t];
        let dw = [-4.0 * u * u * u, 4.0 * u * u * u - 12.0 * t * u * u, 12.0 * t * u * u - 12.0 * t * t * u, 12.0 * t * t * u - 4.0 * t * t * t, 4.0 * t * t * t];
        let (mut x, mut y, mut dx, mut dy) = (0.0, 0.0, 0.0, 0.0);
        for k in 0..5 {
            x += w[k] * p[k].0;
            y += w[k] * p[k].1;
            dx += dw[k] * p[k].0;
            dy += dw[k] * p[k].1;
        }
        (x, y, dx, dy)
    };
    // Closed path: the curve, then straight back through the corner (which adds nothing to
    // these integrals, its segments lying on the axes). Area = 1/2 (x dy - y dx); first
    // moment in x = 1/2 x^2 dy.
    let n = 20000;
    let (mut a, mut mx) = (0.0, 0.0);
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let wt = if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 };
        let (x, y, dx, dy) = b(t);
        a += wt * 0.5 * (x * dy - y * dx);
        mx += wt * 0.5 * x * x * dy;
    }
    let h = 1.0 / (3.0 * n as f64);
    let (a, mx) = ((a * h).abs(), (mx * h).abs());
    assert!((a - r * r / 10.0).abs() < 1e-12 * r * r);
    (a, mx / a)
}

#[test]
fn a_g2_round_on_a_box_edge() {
    for r in [2.0, 5.0] {
        let m = clean(&format!("part p material PLA {{\n  body = box(40, 30, h: 20)\n  r = fillet edges(body.top, body.side(+y)) {r} continuity: G2\n}}\n"));
        let (a, _) = corner_cut(r);
        let want = 40.0 * 30.0 * 20.0 - 40.0 * a;
        assert!((volume(&m) - want).abs() < 1e-6 * want, "r {r}: {} != {want}", volume(&m));
        // Flat faces both sides: no bend across the blend where it meets them.
        let faces = blend_faces(body(&m), "r");
        assert!(!faces.is_empty());
        for sp in faces {
            for (k, p) in boundary_curvatures(sp) {
                assert!(k < 1e-6, "r {r}: curvature {k} at {p:?}");
            }
        }
        // The G1 round, for contrast: the ball's 1/r there.
        let m = clean(&format!("part p material PLA {{\n  body = box(40, 30, h: 20)\n  r = fillet edges(body.top, body.side(+y)) {r} continuity: G1\n}}\n"));
        let want = 40.0 * 30.0 * 20.0 - 40.0 * (1.0 - PI / 4.0) * r * r;
        assert!((volume(&m) - want).abs() < 1e-6 * want);
        assert!(m.parts[0].features[1].summary.starts_with("fillet 2") || m.parts[0].features[1].summary.starts_with("fillet 5"));
    }
}

#[test]
fn a_g2_round_on_a_disc() {
    // Round the top rim of a disc: Pappus, the section's area swept round its centroid.
    let (rad, h, r) = (20.0, 10.0, 3.0);
    let m = clean(&format!("part p material PLA {{\n  disc = cylinder(d: {}, h: {h})\n  r = fillet disc.top.edges {r} continuity: G2\n}}\n", 2.0 * rad));
    let (a, c) = corner_cut(r);
    let want = PI * rad * rad * h - 2.0 * PI * (rad - c) * a;
    assert!((volume(&m) - want).abs() < 1e-6 * want, "{} != {want}", volume(&m));
    // The flat top and the side (straight up and down across the blend): no bend at either.
    for sp in blend_faces(body(&m), "r") {
        for (k, p) in boundary_curvatures(sp) {
            assert!(k < 1e-5, "curvature {k} at {p:?}");
        }
    }
    let s = &m.parts[0].features[1].summary;
    assert!(s.starts_with("fillet G2 3 on"), "{s}");
}

const FIGURE: &str = "  neck = cylinder(d: 14, h: 30)\n  head = add sphere(d: 30) at {x: 0, y: 0, z: 40}\n";

#[test]
fn a_head_blended_into_its_neck() {
    let centre = Vec3 { x: 0.0, y: 0.0, z: 40.0 };
    let bare = clean(&format!("part p material PLA {{\n{FIGURE}}}\n"));
    let mut added = Vec::new();
    for (tier, line) in [("G2", "smooth = blend head to neck 4"), ("G1", "smooth = blend head to neck r: 4 continuity: G1")] {
        let m = clean(&format!("part p material PLA {{\n{FIGURE}  {line}\n}}\n"));
        let s = &m.parts[0].features[2].summary;
        assert!(s.starts_with(&format!("blend {tier} 4 where `head` meets `neck`, on")), "{s}");
        added.push(volume(&m) - volume(&bare));
        let faces = blend_faces(body(&m), "smooth");
        if tier == "G1" {
            // The G1 round on an analytic crease is exact: a torus of tube radius 4.
            let b = body(&m);
            let torus = (0..b.faces.len()).map(|i| FaceId(i as u32)).filter(|&f| b.faces[f.ix()].tag.feature == "smooth").any(|f| matches!(b.surface_of(f), Surface::Torus { minor, .. } if (minor - 4.0).abs() < 1e-9));
            assert!(torus && faces.is_empty());
            continue;
        }
        assert!(!faces.is_empty());
        for sp in faces {
            for (k, p) in boundary_curvatures(sp) {
                // Which face it meets: the head (radius 15 round its centre) or the neck.
                let on_head = (p.distance(centre) - 15.0).abs() < 1e-5;
                let on_neck = ((p.x * p.x + p.y * p.y).sqrt() - 7.0).abs() < 1e-5;
                assert!(on_head != on_neck, "{p:?}");
                let want = match (tier, on_head) {
                    ("G2", true) => 1.0 / 15.0,
                    ("G2", false) => 0.0,
                    _ => 1.0 / 4.0,
                };
                assert!((k - want).abs() < 1e-4, "{tier}: curvature {k} != {want} at {p:?}");
            }
        }
    }
    // Both fill the crease; the G2 blend runs on further into the faces before it bends, so
    // it hugs the crease closer.
    assert!(added[0] > 1.0 && added[1] > added[0], "{added:?}");
}

#[test]
fn blends_that_cannot_be() {
    fails_with(&format!("part p material PLA {{\n{FIGURE}  s = blend head to head 4\n}}\n"), "E0551", "into itself");
    fails_with(&format!("part p material PLA {{\n{FIGURE}  s = blend head to neck 4 continuity: G3\n}}\n"), "E0551", "G1 or G2");
    fails_with("part p material PLA {\n  body = box(20, 20, h: 10)\n  c = chamfer body.top.edges 1 continuity: G2\n}\n", "E0551", "no `continuity`");
    fails_with("part p material PLA {\n  body = box(20, 20, h: 10)\n  far = add box(5, 5, h: 5) at {x: 40}\n  s = blend body to far 2\n}\n", "E0551", "do not meet");
    fails_with("part p material PLA {\n  body = box(20, 20, h: 10)\n  hole = cut cylinder(d: 4, h: 10) continuity: G2\n}\n", "E0551", "fillet or a blend");
    fails_with(&format!("part p material PLA {{\n{FIGURE}  s = blend head neck 4\n}}\n"), "E01", "to");
}

/// A ball on a revolved spline whose crease crosses the smooth edge between the ball's pieces: the
/// blend rolls on over it.
#[test]
fn a_ball_blended_into_a_revolved_spline() {
    let vase = "revolve(polygon([0, 0], [15, 0], spline([22, 20], [18, 45], [10, 60]), [8, 75], [0, 75]))";
    let ball = format!("part p material PLA {{\n  body = {vase}\n  ball = add sphere(d: 16) at {{x: 20, y: 0, z: 40}}\n");
    let bare = volume(&clean(&format!("{ball}}}\n")));
    let added: Vec<f64> = [("G2", 2.0), ("G2", 1.0), ("G1", 2.0)].iter().map(|(c, r)| volume(&clean(&format!("{ball}  s = blend ball to body {r} continuity: {c}\n}}\n"))) - bare).collect();
    // The G2 blend hugs the crease closer; its section grows as the size squared (a little less
    // along so short a crease).
    assert!(added[0] > 1.0 && added[2] > added[0], "{added:?}");
    assert!((3.0..4.0).contains(&(added[0] / added[1])), "{added:?}");
}

#[test]
fn g2_round_a_rounded_outline() {
    // A box's top outline once its upright corners are round: one tangent loop. Straight runs
    // take the section's area per unit length; each quarter corner sweeps it round the
    // corner's axis at the centroid's distance (Pappus).
    let (w, d, h, rc, r) = (60.0, 40.0, 10.0, 5.0, 3.0);
    let m = clean(&format!("part p material PLA {{\n  body = box({w}, {d}, h: {h})\n  v = fillet body.edges(along: z) {rc}\n  r = fillet body.top.edges {r} continuity: G2\n}}\n"));
    let (a, c) = corner_cut(r);
    let base = w * d * h - 4.0 * (1.0 - PI / 4.0) * rc * rc * h;
    let straight = 2.0 * (w - 2.0 * rc) + 2.0 * (d - 2.0 * rc);
    let want = base - straight * a - 2.0 * PI * (rc - c) * a;
    assert!((volume(&m) - want).abs() < 1e-6 * want, "{} != {want}", volume(&m));
}

#[test]
fn g2_rounds_meet_in_a_mitre_at_a_sharp_corner() {
    // The top outline of a sharp box: the G2 rounds of the edges meeting at each corner run
    // on past it and meet in the plane halving the corner (mirror images there), like the
    // G1 rounds. Each edge's prism of section, cut square-on at 45 degrees at both ends, takes
    // its section's area times the length of the line through its centroid between the cuts
    // (Pappus for a mitred outline): the centroid lies c in from both faces, so the line runs
    // 2c short of the edge.
    for (w, d, h, r) in [(60.0, 40.0, 10.0, 3.0), (40.0, 30.0, 20.0, 2.0), (25.0, 25.0, 10.0, 4.5)] {
        let src = format!("part p material PLA {{\n  body = box({w}, {d}, h: {h})\n  r = fillet body.top.edges {r} continuity: G2\n}}\n");
        let m = clean(&src);
        let (a, c) = corner_cut(r);
        let want = w * d * h - a * (2.0 * (w - 2.0 * c) + 2.0 * (d - 2.0 * c));
        assert!((volume(&m) - want).abs() < 1e-6 * want, "{w}x{d} r {r}: {} != {want}", volume(&m));
        // A box with its outline rounded: top, four sides, bottom, four rounds; no slivers.
        let b = body(&m);
        assert_eq!(b.faces.len(), 10, "{w}x{d} r {r}");
        let v = ploceus_kernel::validate(b);
        assert!(v.problems.is_empty(), "{w}x{d} r {r}: {:?}", v.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
        assert!(rendered(&m, &src).is_empty(), "{}", rendered(&m, &src));
        // The flats meet the rounds with no bend.
        for sp in blend_faces(b, "r") {
            for (k, p) in boundary_curvatures(sp) {
                assert!(k < 1e-5, "curvature {k} at {p:?}");
            }
        }
    }
    // The bottom outline the same way.
    let m = clean("part p material PLA {\n  body = box(40, 30, h: 20)\n  r = fillet body.bottom.edges 2 continuity: G2\n}\n");
    let (a, c) = corner_cut(2.0);
    let want = 40.0 * 30.0 * 20.0 - a * (140.0 - 8.0 * c);
    assert!((volume(&m) - want).abs() < 1e-6 * want, "{} != {want}", volume(&m));
}

#[test]
fn g2_where_three_edges_meet_is_refused_with_a_fix_that_builds() {
    // All twelve edges of a box: three G2 rounds meet at each corner (a suitcase corner),
    // which is not built; the refusal names the corner and that the G1 round builds there.
    let src = "part p material PLA {\n  body = box(60, 40, h: 10)\n  r = fillet body.edges 3 continuity: G2\n}\n";
    fails_with(src, "E0904", "three of its edges meet");
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("`continuity: G1` in place of G2 builds here"), "{r}");
    clean(&src.replace("G2", "G1"));
    // A single edge of it (no corner met) builds G2, as above.
    clean("part p material PLA {\n  body = box(60, 40, h: 10)\n  r = fillet edges(body.top, body.side(+x)) 3 continuity: G2\n}\n");
}

#[test]
fn a_spout_blended_into_a_revolved_spline() {
    // A handle or spout standing on a free-form body: the blend runs round the crease with
    // the spline side, at any angle round the body (not only clear of its seam).
    let vase = "revolve(polygon([0, 0], [15, 0], spline([22, 20], [18, 45], [10, 60]), [8, 75], [0, 75]))";
    for at in ["{angle: 130, z: 30}", "{angle: 0, z: 50}", "{angle: 300, z: 40}"] {
        let bare = clean(&format!("part p material PLA {{\n  body = {vase}\n  spout = add cylinder(d: 8, h: 12) on body.side(2) at {at}\n}}\n"));
        let mut added = Vec::new();
        for c in ["G2", "G1"] {
            let m = clean(&format!("part p material PLA {{\n  body = {vase}\n  spout = add cylinder(d: 8, h: 12) on body.side(2) at {at}\n  s = blend spout to body 2 continuity: {c}\n}}\n"));
            let s = &m.parts[0].features[2].summary;
            assert!(s.starts_with(&format!("blend {c} 2 where `spout` meets `body`")), "{s}");
            added.push(volume(&m) - volume(&bare));
        }
        // Both fill the crease; the G2 blend hugs it closer.
        assert!(added[0] > 1.0 && added[1] > added[0], "{at}: {added:?}");
    }
}

/// A ball on a cylinder's side: the crease turns back at its ends. What the blend adds grows
/// with the square of its size.
#[test]
fn a_ball_on_a_cylinder() {
    let with = |s: &str| volume(&clean(&format!("part p material PLA {{\n  body = cylinder(d: 40, h: 70)\n  ball = add sphere(d: 16) at {{x: 18, y: 0, z: 40}}\n{s}}}\n")));
    let bare = with("");
    for c in ["G1", "G2"] {
        let [small, large] = [0.5, 1.0].map(|r| with(&format!("  s = blend ball to body {r} continuity: {c}\n")) - bare);
        assert!(small > 0.3 && (large / small - 4.0).abs() < 0.4, "{c}: {small} and {large}");
    }
}
