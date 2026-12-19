//! General (rolling-ball) fillets and chamfers on edges outside the exact cases: spline faces,
//! cones, spheres, section curves, varying sizes. Volumes against closed forms where there
//! is one (Pappus over a cross-section bounded by lines and arcs; the straight-edge law
//! (1 - pi/4) r^2 L; a closed convex outline's (1 - pi/4) r^2 P - 2 pi r^3 (5/6 - pi/4)), and
//! elsewhere the ball itself: every point of the blend has a centre at distance r from both
//! faces, and the volume settles as the fit tightens.

use panda_geom::{Curve, Frame, Surface, Vec2, Vec3, v2, v3};
use panda_kernel::*;
use std::f64::consts::{PI, TAU};

fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams::default());
    assert!(m.is_watertight(), "mesh not watertight");
    let (mv, ev) = (m.volume(), mass_props(b).volume);
    assert!((mv - ev).abs() < 0.01 * ev, "mesh volume {mv} vs exact {ev}");
}
fn vol(b: &Body) -> f64 {
    mass_props(b).volume
}
fn close(a: f64, b: f64, rel: f64) {
    eprintln!("closed form {b}: off by {:.2e} ({:.1e} relative)", a - b, (a - b) / b.abs().max(1.0));
    assert!((a - b).abs() <= rel * b.abs().max(1.0), "{a} != {b} (off by {:e})", a - b);
}
fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}
fn disk(name: &str, at: Vec3, r: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::circle(r, "side"), h, &ExtrudeNames::new(name)).unwrap()
}
fn revolved(name: &str, pts: &[(f64, f64)]) -> Body {
    let n = pts.len();
    let segs = (0..n).map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % n].0, pts[(i + 1) % n].1), role: format!("s{i}") }).collect();
    revolve(&Frame::WORLD, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, TAU, &RevolveNames::new(name)).unwrap()
}
/// The edge passing through `p`.
/// The kinds of surface the blend's own faces lie on.
fn blend_kinds(b: &Body, feature: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = (0..b.faces.len())
        .filter(|&f| b.faces[f].tag.to_string() == format!("{feature}.face"))
        .map(|f| b.surface_of(FaceId(f as u32)).kind())
        .collect();
    out.dedup();
    out
}

fn edge_at(b: &Body, p: Vec3) -> EdgeId {
    let d = |e: &panda_kernel::topo::Edge| {
        let t = e.curve.project(p).clamp(e.t0.min(e.t1), e.t0.max(e.t1));
        e.curve.eval(t).distance(p)
    };
    let i = (0..b.edges.len()).min_by(|&i, &j| d(&b.edges[i]).total_cmp(&d(&b.edges[j]))).unwrap();
    assert!(d(&b.edges[i]) < 1e-6, "no edge through {p:?}");
    EdgeId(i as u32)
}
fn between(body: &Body, a: &str, b: &str) -> Vec<EdgeId> {
    (0..body.edges.len())
        .map(|i| EdgeId(i as u32))
        .filter(|&e| {
            let fs: Vec<String> = body.edge_faces(e).iter().map(|f| body.faces[f.ix()].tag.to_string()).collect();
            fs.len() == 2 && ((fs[0] == a && fs[1] == b) || (fs[0] == b && fs[1] == a))
        })
        .collect()
}

// --- Cross-sections bounded by lines and circular arcs, revolved about z (Pappus) ---------

enum Piece {
    Line(Vec2, Vec2),
    /// Centre, radius, from angle, to angle.
    Arc(Vec2, f64, f64, f64),
}

/// Volume swept by the region the pieces bound (in order, as (radius, height)) turning once
/// about the axis: pi * |closed integral of rho^2 dz|.
fn swept(pieces: &[Piece]) -> f64 {
    // Gauss-Legendre, 5 points, on 64 sub-intervals: exact to round-off for these integrands.
    let x = [0.0, -0.538_469_310_105_683_1, 0.538_469_310_105_683_1, -0.906_179_845_938_664, 0.906_179_845_938_664];
    let w = [0.568_888_888_888_888_9, 0.478_628_670_499_366_5, 0.478_628_670_499_366_5, 0.236_926_885_056_189_1, 0.236_926_885_056_189_1];
    let mut acc = 0.0;
    for p in pieces {
        let f = |s: f64| -> f64 {
            match *p {
                Piece::Line(a, b) => {
                    let q = a + (b - a) * s;
                    q.x * q.x * (b.y - a.y)
                }
                Piece::Arc(c, r, a0, a1) => {
                    let t = a0 + (a1 - a0) * s;
                    let rho = c.x + r * t.cos();
                    rho * rho * r * t.cos() * (a1 - a0)
                }
            }
        };
        let n = 64;
        for k in 0..n {
            let (lo, hi) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
            for (xi, wi) in x.iter().zip(w) {
                acc += wi * f(lo + (hi - lo) * (xi + 1.0) / 2.0) * (hi - lo) / 2.0;
            }
        }
    }
    PI * acc.abs()
}

/// The region a fillet of radius r cuts off (or fills) at the corner `o` between two straight
/// sides running along `d1` and `d2` (in the meridian plane).
fn fillet_corner(o: Vec2, d1: Vec2, d2: Vec2, r: f64) -> Vec<Piece> {
    let (d1, d2) = (d1 / d1.length(), d2 / d2.length());
    let theta = d1.dot(d2).clamp(-1.0, 1.0).acos();
    let bis = (d1 + d2) / (d1 + d2).length();
    let c = o + bis * (r / (theta / 2.0).sin());
    let t1 = o + d1 * (r / (theta / 2.0).tan());
    let t2 = o + d2 * (r / (theta / 2.0).tan());
    let a1 = (t1.y - c.y).atan2(t1.x - c.x);
    let mut a2 = (t2.y - c.y).atan2(t2.x - c.x);
    while a2 - a1 > PI {
        a2 -= TAU;
    }
    while a2 - a1 < -PI {
        a2 += TAU;
    }
    vec![Piece::Line(o, t1), Piece::Arc(c, r, a1, a2), Piece::Line(t2, o)]
}

fn chamfer_corner(o: Vec2, d1: Vec2, d2: Vec2, s: f64) -> Vec<Piece> {
    let (p1, p2) = (o + d1 / d1.length() * s, o + d2 / d2.length() * s);
    vec![Piece::Line(o, p1), Piece::Line(p1, p2), Piece::Line(p2, o)]
}

/// Every blend face of `feature`: at sampled points, a ball of radius r (centre along the
/// normal) touches both supports, and its contact curves lie on them.
fn ball_rolls(b: &Body, feature: &str, s1: &Surface, s2: &Surface, r: f64, tol: f64) {
    let dist = |s: &Surface, p: Vec3| {
        let uv = s.project(p);
        s.eval(uv.x, uv.y).distance(p)
    };
    let mut n = 0;
    for f in 0..b.faces.len() {
        if b.faces[f].tag.to_string() != format!("{feature}.face") {
            continue;
        }
        let Surface::Spline(sp) = b.surface_of(FaceId(f as u32)) else { panic!("blend face is not a spline") };
        let (u0, u1) = sp.domain_u();
        for i in 0..=40 {
            let u = u0 + (u1 - u0) * i as f64 / 40.0;
            let s = Surface::Spline(sp.clone());
            let p = s.eval(u, 0.5);
            let nn = s.normal(u, 0.5);
            let off = [p + nn * r, p - nn * r]
                .into_iter()
                .map(|c| (dist(s1, c) - r).abs().max((dist(s2, c) - r).abs()))
                .fold(f64::INFINITY, f64::min);
            assert!(off < tol, "ball at u {u}: off by {off:e}");
            let (a, z) = (s.eval(u, 0.0), s.eval(u, 1.0));
            let on = dist(s1, a).min(dist(s2, a)).max(dist(s1, z).min(dist(s2, z)));
            assert!(on < tol, "contact point off its face by {on:e}");
            n += 1;
        }
    }
    assert!(n > 0, "no blend faces");
}

// --- Spline faces ---------------------------------------------------------------------------

#[test]
fn fillet_box_edge_in_spline_form() {
    let b = as_splines(&block("box", Vec3::ZERO, 40.0, 30.0, 20.0), true);
    let e = edge_at(&b, v3(0.0, -15.0, 20.0));
    let r = blend(&b, &[e], BlendKind::Fillet, 3.0, "round").unwrap();
    valid(&r);
    close(vol(&r), 24000.0 - (1.0 - PI / 4.0) * 9.0 * 40.0, 1e-9);
}

#[test]
fn chamfer_box_edge_in_spline_form() {
    let b = as_splines(&block("box", Vec3::ZERO, 40.0, 30.0, 20.0), true);
    let e = edge_at(&b, v3(20.0, 0.0, 20.0));
    let r = blend(&b, &[e], BlendKind::Chamfer, 2.0, "bevel").unwrap();
    valid(&r);
    close(vol(&r), 24000.0 - 2.0 * 30.0, 1e-9);
}

#[test]
fn fillet_cylinder_rim_in_spline_form() {
    let b = as_splines(&disk("post", Vec3::ZERO, 10.0, 20.0), true);
    let e = edge_at(&b, v3(10.0 * 1f64.cos(), 10.0 * 1f64.sin(), 20.0));
    let r = blend(&b, &[e], BlendKind::Fillet, 2.0, "round").unwrap();
    valid(&r);
    let cut = swept(&fillet_corner(v2(10.0, 20.0), v2(-1.0, 0.0), v2(0.0, -1.0), 2.0));
    close(vol(&r), PI * 100.0 * 20.0 - cut, 1e-8);
}

/// A closed convex outline: the corner region (1 - pi/4) r^2 swept round it, its centroid
/// r (5/6 - pi/4) / (1 - pi/4) inside, along a path P - 2 pi x shorter (total turning 2 pi).
#[test]
fn fillet_top_of_spline_prism() {
    let pts: Vec<Vec2> = (0..8).map(|i| {
        let a = TAU * i as f64 / 8.0;
        v2(20.0 * a.cos(), 12.0 * a.sin())
    }).collect();
    let p = Profile { outer: panda_kernel::profile::spline_loop(&pts, "side").unwrap(), holes: vec![] };
    let b = extrude(&Frame::WORLD, &p, 10.0, &ExtrudeNames::new("pebble")).unwrap();
    let es = between(&b, "pebble.top", "pebble.side");
    assert!(!es.is_empty());
    let perim: f64 = es.iter().map(|&e| b.edges[e.ix()].curve.length(b.edges[e.ix()].t0, b.edges[e.ix()].t1)).sum();
    let r = 1.0;
    let out = blend(&b, &es, BlendKind::Fillet, r, "round").unwrap();
    valid(&out);
    let removed = (1.0 - PI / 4.0) * r * r * perim - TAU * r.powi(3) * (5.0 / 6.0 - PI / 4.0);
    close(vol(&out), vol(&b) - removed, 1e-8);
    let (top, side) = (b.surface_of(b.edge_faces(es[0])[0]).clone(), b.surface_of(b.edge_faces(es[0])[1]).clone());
    ball_rolls(&out, "round", &top, &side, r, 1e-6);
}

// --- Cones and spheres ----------------------------------------------------------------------

fn frustum() -> Body {
    // r 10 at the bottom to r 6 at the top over 8.
    revolved("cone", &[(0.0, 0.0), (10.0, 0.0), (6.0, 8.0), (0.0, 8.0)])
}

#[test]
fn fillet_cone_top_rim() {
    let b = frustum();
    let e = edge_at(&b, v3(6.0, 0.0, 8.0));
    let r = blend(&b, &[e], BlendKind::Fillet, 1.5, "round").unwrap();
    valid(&r);
    // The ball runs round a circle: the blend is an exact torus.
    assert_eq!(blend_kinds(&r, "round"), ["torus"]);
    let cut = swept(&fillet_corner(v2(6.0, 8.0), v2(-1.0, 0.0), v2(4.0, -8.0), 1.5));
    close(vol(&r), vol(&b) - cut, 1e-12);
}

#[test]
fn fillet_cone_bottom_rim() {
    let b = frustum();
    let e = edge_at(&b, v3(10.0, 0.0, 0.0));
    let r = blend(&b, &[e], BlendKind::Fillet, 1.0, "round").unwrap();
    valid(&r);
    assert_eq!(blend_kinds(&r, "round"), ["torus"]);
    let cut = swept(&fillet_corner(v2(10.0, 0.0), v2(-1.0, 0.0), v2(-4.0, 8.0), 1.0));
    close(vol(&r), vol(&b) - cut, 1e-12);
}

#[test]
fn chamfer_cone_top_rim() {
    let b = frustum();
    let e = edge_at(&b, v3(6.0, 0.0, 8.0));
    let r = blend(&b, &[e], BlendKind::Chamfer, 1.0, "bevel").unwrap();
    valid(&r);
    assert_eq!(blend_kinds(&r, "bevel"), ["cone"]);
    let cut = swept(&chamfer_corner(v2(6.0, 8.0), v2(-1.0, 0.0), v2(4.0, -8.0), 1.0));
    close(vol(&r), vol(&b) - cut, 1e-12);
}

/// A cone standing on a plate: the fillet at its foot fills the corner.
#[test]
fn fillet_cone_foot_on_plate() {
    let plate = block("plate", v3(0.0, 0.0, -5.0), 40.0, 40.0, 5.0);
    let b = boolean(&plate, &frustum(), BoolOp::Union).unwrap();
    let e = edge_at(&b, v3(10.0, 0.0, 0.0));
    let r = blend(&b, &[e], BlendKind::Fillet, 2.0, "root").unwrap();
    valid(&r);
    assert_eq!(blend_kinds(&r, "root"), ["torus"]);
    let fill = swept(&fillet_corner(v2(10.0, 0.0), v2(1.0, 0.0), v2(-4.0, 8.0), 2.0));
    close(vol(&r), vol(&b) + fill, 1e-12);
}

/// A dome (a sphere of radius 10 cut 4 below its centre): the rim between the flat and the
/// sphere. The ball touches the flat at height r and the sphere from inside.
#[test]
fn fillet_dome_rim() {
    let (big, h) = (10.0f64, 4.0f64);
    let rho = (big * big - h * h).sqrt();
    let a0 = h.atan2(rho);
    let segs = vec![
        Seg::Line { a: v2(0.0, 0.0), b: v2(rho, 0.0), role: "base".into() },
        Seg::Arc { c: v2(0.0, -h), r: big, a0, sweep: PI / 2.0 - a0, role: "dome".into() },
        Seg::Line { a: v2(0.0, big - h), b: v2(0.0, 0.0), role: "axis".into() },
    ];
    let b = revolve(&Frame::WORLD, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, TAU, &RevolveNames::new("cap")).unwrap();
    let es = between(&b, "cap.base", "cap.dome");
    let r = 1.5;
    let out = blend(&b, &es, BlendKind::Fillet, r, "round").unwrap();
    valid(&out);
    let sc = v2(0.0, -h);
    let c = v2(((big - r).powi(2) - (r + h).powi(2)).sqrt(), r);
    let t1 = v2(c.x, 0.0);
    let t2 = sc + (c - sc) * (big / (big - r));
    let at = |p: Vec2, o: Vec2| (p.y - o.y).atan2(p.x - o.x);
    let cut = swept(&[
        Piece::Line(v2(rho, 0.0), t1),
        Piece::Arc(c, r, at(t1, c), at(t2, c)),
        Piece::Arc(sc, big, at(t2, sc), at(v2(rho, 0.0), sc)),
    ]);
    assert_eq!(blend_kinds(&out, "round"), ["torus"]);
    close(vol(&out), vol(&b) - cut, 1e-12);
}

// --- Varying size ----------------------------------------------------------------------------

/// Radius from 1 to 3 along a 40 mm edge: integral of (1 - pi/4) r^2 = (1 - pi/4) L (1 + 3 + 9) / 3.
#[test]
fn fillet_box_edge_varying_radius() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let e = edge_at(&b, v3(0.0, -15.0, 20.0));
    let out = blend_sized(&b, &[e], BlendKind::Fillet, Size { start: 1.0, end: 3.0 }, "round").unwrap();
    valid(&out);
    close(vol(&out), 24000.0 - (1.0 - PI / 4.0) * 40.0 * 13.0 / 3.0, 1e-9);
}

/// A setback from 1 to 2: a cut of section s^2 / 2, integral L (1 + 2 + 4) / 6.
#[test]
fn chamfer_box_edge_varying_size() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let e = edge_at(&b, v3(0.0, -15.0, 20.0));
    let out = blend_sized(&b, &[e], BlendKind::Chamfer, Size { start: 1.0, end: 2.0 }, "bevel").unwrap();
    valid(&out);
    close(vol(&out), 24000.0 - 40.0 * 7.0 / 6.0, 1e-9);
}

// --- No closed form: the ball, and convergence ---------------------------------------------

/// A round post leaning 30 degrees out of a plate: the edge where they meet is a section
/// curve (an ellipse on the plate).
#[test]
fn fillet_foot_of_leaning_post() {
    let plate = block("plate", v3(0.0, 0.0, -5.0), 60.0, 60.0, 5.0);
    let lean = Frame::new(v3(0.0, 0.0, -3.0), v3(0.0, (PI / 6.0).sin(), (PI / 6.0).cos()), v3(1.0, 0.0, 0.0));
    let post = extrude(&lean, &Profile::circle(4.0, "side"), 20.0, &ExtrudeNames::new("post")).unwrap();
    let b = boolean(&plate, &post, BoolOp::Union).unwrap();
    let es = between(&b, "plate.top", "post.side");
    assert!(!es.is_empty());
    let r = 1.5;
    let fits = [2e-6, 5e-7, rollball::FIT, 5e-8];
    let vols: Vec<f64> = fits
        .iter()
        .map(|&t| {
            let out = rollball::with_fit(t, || blend(&b, &es, BlendKind::Fillet, r, "root").unwrap());
            valid(&out);
            vol(&out)
        })
        .collect();
    assert!(vols[3] > vol(&b), "the foot fillet adds material");
    // Settles: the volume moves by no more than (blend area) x (change in fit).
    let area = 2.0 * PI * 4.0 * 1.5 * 1.5;
    for (w, f) in vols.windows(2).zip(fits.windows(2)) {
        assert!((w[1] - w[0]).abs() < area * f[0], "{vols:?}");
    }
    eprintln!("leaning post: volumes {vols:?} at fits {fits:?}");
    let out = blend(&b, &es, BlendKind::Fillet, r, "root").unwrap();
    let (top, side) = (Surface::Plane { frame: Frame::WORLD }, b.surface_of(b.edge_faces(es[0]).into_iter().find(|&f| b.faces[f.ix()].tag.to_string() == "post.side").unwrap()).clone());
    ball_rolls(&out, "root", &top, &side, r, 1e-6);
}

/// A pipe tee: a branch of radius 5 on a main of radius 10. The fillet runs round the saddle.
#[test]
fn fillet_pipe_tee_saddle() {
    let main = extrude(&Frame::new(v3(-30.0, 0.0, 0.0), v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0)), &Profile::circle(10.0, "side"), 60.0, &ExtrudeNames::new("main")).unwrap();
    let branch = disk("branch", Vec3::ZERO, 5.0, 20.0);
    let b = boolean(&main, &branch, BoolOp::Union).unwrap();
    let es = between(&b, "main.side", "branch.side");
    assert!(!es.is_empty());
    let r = 2.0;
    let out = blend(&b, &es, BlendKind::Fillet, r, "weld").unwrap();
    valid(&out);
    assert!(vol(&out) > vol(&b));
    let m = Surface::Cylinder { frame: Frame::new(Vec3::ZERO, v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0)), radius: 10.0 };
    let br = Surface::Cylinder { frame: Frame::WORLD, radius: 5.0 };
    ball_rolls(&out, "weld", &m, &br, r, 1e-6);
}

/// The exact cases keep their exact surfaces.
#[test]
fn exact_cases_stay_exact() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let e = edge_at(&b, v3(0.0, -15.0, 20.0));
    let r = blend(&b, &[e], BlendKind::Fillet, 3.0, "round").unwrap();
    let f = (0..r.faces.len()).find(|&f| r.faces[f].tag.to_string() == "round.face").unwrap();
    assert!(matches!(r.surface_of(FaceId(f as u32)), Surface::Cylinder { .. }));
    let _ = Curve::line_through(Vec3::ZERO, v3(1.0, 0.0, 0.0));
}

// --- Edges running into earlier blends ---------------------------------------------------------

/// A box with its top outline rounded (r 3, mitred at the corners), then one upright edge
/// rounded (r 1): the upright round runs on up through the mitre and cuts its way out of the
/// two top rounds. Removed: (1 - pi/4) 17 below them, and above, at each height, the part of
/// the corner's square-cornered cross-section (set in by w = sqrt(9 - (z - 17)^2) - 2 from
/// the upright round's axis) that lies outside the round.
#[test]
fn upright_fillet_runs_through_the_mitre_of_a_rounded_top() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let top: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| {
        let ed = &b.edges[e.ix()];
        ed.curve.eval(0.5 * (ed.t0 + ed.t1)).z > 19.0
    }).collect();
    let rounded = blend(&b, &top, BlendKind::Fillet, 3.0, "top").unwrap();
    let e = edge_at(&rounded, v3(20.0, -15.0, 8.0));
    let out = blend(&rounded, &[e], BlendKind::Fillet, 1.0, "upright").unwrap();
    valid(&out);
    // The square [0, s]^2 outside the unit circle: s^2 minus the circle's part of it.
    let outside = |s: f64| {
        if s <= std::f64::consts::FRAC_1_SQRT_2 {
            return 0.0;
        }
        let s = s.min(1.0);
        let u0 = (1.0 - s * s).sqrt();
        let f = |u: f64| 0.5 * (u * (1.0 - u * u).sqrt() + u.asin());
        s * s - (s * u0 + f(s) - f(u0))
    };
    let s_at = |z: f64| (9.0 - (z - 17.0) * (z - 17.0)).max(0.0).sqrt() - 2.0;
    // The integrand is zero once s < 1/sqrt(2); Simpson up to there.
    let z1 = 17.0 + (9.0 - (2.0 + std::f64::consts::FRAC_1_SQRT_2).powi(2)).sqrt();
    let n = 20000;
    let h = (z1 - 17.0) / n as f64;
    let mut above = 0.0;
    for i in 0..=n {
        let w = if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 };
        above += w * outside(s_at(17.0 + h * i as f64));
    }
    above *= h / 3.0;
    let cut = (1.0 - PI / 4.0) * 17.0 + above;
    // Measured below z = 19 (the notch ends near 18.3): the rounded box's own volume carries
    // the boolean's tolerance along the lines where its rounds meet the top tangentially
    // (some 1e-4 mm^3), the same in both, which cutting both the same way leaves out.
    let low = block("low", v3(0.0, 0.0, -1.0), 100.0, 100.0, 20.0);
    let below = |x: &Body| vol(&boolean(x, &low, BoolOp::Intersect).unwrap());
    close(below(&rounded) - below(&out), cut, 1e-6);
    assert!((vol(&rounded) - vol(&out) - cut).abs() < 1e-3);
}

/// Rounding the inside of a corner tighter than the fillet: refused, saying so.
#[test]
fn fillet_round_a_corner_tighter_than_itself_is_refused_plainly() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let ups: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| {
        let ed = &b.edges[e.ix()];
        ed.curve.deriv(ed.t0).normalized().z.abs() > 0.99
    }).collect();
    let r = blend(&b, &ups, BlendKind::Fillet, 2.0, "vert").unwrap();
    let top: Vec<EdgeId> = (0..r.edges.len() as u32).map(EdgeId).filter(|&e| {
        let ed = &r.edges[e.ix()];
        ed.curve.eval(0.5 * (ed.t0 + ed.t1)).z > 19.99 && ed.curve.eval(ed.t0).z > 19.99
    }).collect();
    let err = blend(&r, &top, BlendKind::Fillet, 5.0, "top").unwrap_err();
    assert!(err.message.contains("corner of radius 2 mm"), "{}", err.message);
}
