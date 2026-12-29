//! General (rolling-ball) fillets and chamfers on edges outside the exact cases: spline faces,
//! cones, spheres, section curves, varying sizes. Volumes against closed forms where there
//! is one (Pappus over a cross-section bounded by lines and arcs; the straight-edge law
//! (1 - pi/4) r^2 L; a closed convex outline's (1 - pi/4) r^2 P - 2 pi r^3 (5/6 - pi/4)), and
//! elsewhere the ball itself: every point of the blend has a centre at distance r from both
//! faces, and the volume settles as the fit tightens.

use ploceus_geom::{Curve, Frame, Surface, Vec2, Vec3, v2, v3};
use ploceus_kernel::*;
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
    let d = |e: &ploceus_kernel::topo::Edge| {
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
    let p = Profile { outer: ploceus_kernel::profile::spline_loop(&pts, "side").unwrap(), holes: vec![] };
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
    let out = blend_sized(&b, &[e], BlendKind::Fillet, Size::range(1.0, 3.0), "round").unwrap();
    valid(&out);
    close(vol(&out), 24000.0 - (1.0 - PI / 4.0) * 40.0 * 13.0 / 3.0, 1e-9);
}

/// The same radius from 1 to 3 as a size that follows position along x: on one straight edge
/// between flat faces the ball's centre is square to its edge point, so it is the same blend.
#[test]
fn fillet_box_edge_radius_following_x() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let e = edge_at(&b, v3(0.0, -15.0, 20.0));
    let out = blend_sized(&b, &[e], BlendKind::Fillet, Size::along(1.0, 3.0, Vec3::X), "round").unwrap();
    valid(&out);
    close(vol(&out), 24000.0 - (1.0 - PI / 4.0) * 40.0 * 13.0 / 3.0, 1e-9);
}

/// A box's top outline from 1 at its lowest x to 4 at its highest: the short sides are 1 and 4
/// all along, and each corner is the mitre of two equal rounds (the ball touching all three
/// faces there).
#[test]
fn fillet_box_outline_radius_following_x() {
    let b = block("box", Vec3::ZERO, 60.0, 40.0, 20.0);
    let top: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).iter().any(|&f| b.faces[f.ix()].tag.to_string() == "box.top")).collect();
    let out = blend_sized(&b, &top, BlendKind::Fillet, Size::along(1.0, 4.0, Vec3::X), "round").unwrap();
    valid(&out);
    // The short sides' flat faces run up to where the rounds there start.
    let side = |n: &str| (0..out.faces.len() as u32).map(FaceId).find(|&f| out.faces[f.ix()].tag.to_string() == n).unwrap();
    close(ploceus_kernel::mass::face_area(&out, side("box.side(+x)")), 40.0 * 16.0, 1e-9);
    close(ploceus_kernel::mass::face_area(&out, side("box.side(-x)")), 40.0 * 19.0, 1e-9);
}

/// A setback from 1 to 2: a cut of section s^2 / 2, integral L (1 + 2 + 4) / 6.
#[test]
fn chamfer_box_edge_varying_size() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let e = edge_at(&b, v3(0.0, -15.0, 20.0));
    let out = blend_sized(&b, &[e], BlendKind::Chamfer, Size::range(1.0, 2.0), "bevel").unwrap();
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

/// Rounding an outline whose corners are tighter than the fillet: the round's two sides meet in
/// a crease there. At depth z the section is the outline moved in by the round's d(z), whose
/// corners have radius 2 - d until they are sharp.
#[test]
fn fillet_round_a_corner_tighter_than_itself_meets_in_a_crease() {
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
    let out = blend(&r, &top, BlendKind::Fillet, 5.0, "top").unwrap();
    let c = check(&out);
    assert!(c.is_valid(), "{:?}", c.problems);
    let area = |d: f64| (40.0 - 2.0 * d) * (30.0 - 2.0 * d) - (4.0 - std::f64::consts::PI) * (2.0 - d).max(0.0).powi(2);
    // Over the round's angle, so the integrand is smooth but for the kink at d = 2.
    let n = 200_000;
    let mut want = 15.0 * area(0.0);
    for k in 0..n {
        let a = (k as f64 + 0.5) / n as f64 * std::f64::consts::FRAC_PI_2;
        want += area(5.0 - 5.0 * a.cos()) * 5.0 * a.cos() * std::f64::consts::FRAC_PI_2 / n as f64;
    }
    let got = mass_props(&out).volume;
    assert!((got - want).abs() < 1e-3, "{got} for {want}");
}

// --- Across the lines between a loft's or sweep's side faces ------------------------------

/// Every ball of the blend touches the part as it was: its centre is r from the nearest
/// faces (at least two, or the line between two) and no face comes nearer. For blends across
/// several faces, where no two surfaces describe them all.
fn balls_touch(before: &Body, after: &Body, feature: &str, r: f64, tol: f64) {
    balls_touch_but(before, after, feature, r, tol, &[])
}

/// As `balls_touch`, leaving out faces of `before` tagged `skip` (the end caps of an earlier
/// blend this one steps down from, and its blend: the ball at the step reaches past them).
fn balls_touch_but(before: &Body, after: &Body, feature: &str, r: f64, tol: f64, skip: &[&str]) {
    let faces: Vec<(Surface, ploceus_kernel::uvpoly::FacePoly)> = (0..before.faces.len() as u32)
        .filter(|&f| !skip.contains(&before.faces[f as usize].tag.to_string().as_str()))
        .map(|f| {
            let s = before.surface_of(FaceId(f)).clone();
            let p = ploceus_kernel::uvpoly::FacePoly::new(&ploceus_kernel::uvpoly::face_loops(before, FaceId(f)), &s);
            (s, p)
        })
        .collect();
    // Distances to the faces whose nearest point lies on the face.
    let near = |c: Vec3| -> Vec<f64> {
        faces
            .iter()
            .filter_map(|(s, p)| {
                let uv = s.project(c);
                let x = s.eval(uv.x, uv.y);
                ploceus_kernel::uvpoly::point_on_face(s, p, x, 1e-6).then(|| x.distance(c))
            })
            .collect()
    };
    let mut n = 0;
    for f in 0..after.faces.len() {
        if after.faces[f].tag.to_string() != format!("{feature}.face") {
            continue;
        }
        let Surface::Spline(sp) = after.surface_of(FaceId(f as u32)) else { continue };
        let s = Surface::Spline(sp.clone());
        let (u0, u1) = sp.domain_u();
        for i in 0..=20 {
            let u = u0 + (u1 - u0) * i as f64 / 20.0;
            let (p, nn) = (s.eval(u, 0.5), s.normal(u, 0.5));
            let (ds, c) = [p + nn * r, p - nn * r]
                .into_iter()
                .map(|c| (near(c), c))
                .min_by(|a, b| {
                    let off = |d: &Vec<f64>| d.iter().map(|x| (x - r).abs()).fold(f64::INFINITY, f64::min);
                    off(&a.0).total_cmp(&off(&b.0))
                })
                .unwrap();
            let closest = ds.iter().copied().fold(f64::INFINITY, f64::min);
            let touching = ds.iter().filter(|&&d| (d - r).abs() < tol).count();
            assert!(closest > r - tol, "ball at {c:?} cuts into the part: a face {closest} from its centre");
            assert!(touching >= 2, "ball at {c:?} touches {touching} faces: {ds:?}");
            n += 1;
        }
    }
    assert!(n > 0, "no fitted blend faces");
}

fn edges_on(b: &Body, face: &str) -> Vec<EdgeId> {
    (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).iter().any(|f| b.faces[f.ix()].tag.to_string() == face) && !edge_is_smooth(b, e)).collect()
}

/// A ruled loft between rounded rectangles of different corner radii: the lines between
/// the flat sides and the corners lean, so the ball rolling round the bottom outline crosses
/// each one before or after the outline's vertex there.
#[test]
fn fillet_round_the_outlines_of_a_ruled_loft() {
    let f = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    let b = loft(&[(Profile::rounded_rect(110.0, 80.0, 12.0), f(0.0)), (Profile::rounded_rect(100.0, 70.0, 34.0), f(25.0))], false, &SweepNames::new("dish")).unwrap();
    let mut es = edges_on(&b, "dish.bottom");
    es.extend(edges_on(&b, "dish.top"));
    assert_eq!(es.len(), 16);
    let out = blend(&b, &es, BlendKind::Fillet, 1.0, "soft").unwrap();
    valid(&out);
    balls_touch(&b, &out, "soft", 1.0, 1e-6);
    // Along the straight sides (lean 1 in 5, so 90 +- 11.3 degrees between side and bottom
    // or top) the cross-section removed is r^2 (cot(a/2) - (pi - a)/2): at least that much
    // goes, over the outlines' straight lengths.
    let lean = (5.0f64 / 25.0).atan();
    let per = |a: f64| 1.0 / (a / 2.0).tan() - (PI - a) / 2.0;
    let straight = 2.0 * (86.0 + 56.0) * per(PI / 2.0 - lean) + 2.0 * (32.0 + 2.0) * per(PI / 2.0 + lean);
    let cut = vol(&b) - vol(&out);
    eprintln!("ruled loft: cut {cut}, straight parts {straight}");
    assert!(cut > straight && cut < 2.0 * straight);
}

/// Part of an outline rounded first (a 1..4 taper along the long top sides of a ruled loft,
/// ending where the leaning lines to the corners start), then the rest at 1 mm: the ball
/// at the rest's ends touches the long sides across those lines, so the rest ends on the
/// taper's own end sections. At the 1 mm ends the two meet smoothly, the taper's end caps
/// gone; at the 4 mm ends a step stays.
#[test]
fn fillet_the_rest_of_an_outline_after_part_of_it() {
    let f = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    let b = loft(&[(Profile::rounded_rect(110.0, 80.0, 14.0), f(0.0)), (Profile::rounded_rect(104.0, 74.0, 36.0), f(25.0))], false, &SweepNames::new("dish")).unwrap();
    let tag = |b: &Body, fc: FaceId| b.faces[fc.ix()].tag.to_string();
    let long: Vec<EdgeId> = (0..b.edges.len() as u32)
        .map(EdgeId)
        .filter(|&e| {
            let ts: Vec<String> = b.edge_faces(e).iter().map(|&fc| tag(&b, fc)).collect();
            ts.contains(&"dish.top".to_string()) && ts.iter().any(|t| t == "dish.side(-y)" || t == "dish.side(+y)")
        })
        .collect();
    assert_eq!(long.len(), 2);
    let mid = blend_sized(&b, &long, BlendKind::Fillet, Size::range(1.0, 4.0), "taper").unwrap();
    valid(&mid);
    let caps = |b: &Body| -> Vec<Vec3> {
        (0..b.faces.len() as u32).map(FaceId).filter(|&fc| matches!(tag(b, fc).as_str(), "taper.start" | "taper.end")).map(|fc| {
            let pts: Vec<Vec3> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).contains(&fc)).map(|e| b.edges[e.ix()].curve.eval(b.edges[e.ix()].t0)).collect();
            pts.iter().fold(Vec3::ZERO, |a, &p| a + p) * (1.0 / pts.len() as f64)
        }).collect()
    };
    assert_eq!(caps(&mid).len(), 4);
    let rest = edges_on(&mid, "dish.top");
    let out = blend(&mid, &rest, BlendKind::Fillet, 1.0, "rest").unwrap();
    valid(&out);
    // (At the 4 mm ends the ball at the step reaches past it into the taper.)
    balls_touch_but(&mid, &out, "rest", 1.0, 1e-6, &["taper.start", "taper.end", "taper.face"]);
    // The 1 mm ends (toward -x) meet with nothing left of the taper's caps; the 4 mm ones keep
    // a step.
    let left = caps(&out);
    assert_eq!(left.len(), 2, "caps left at {left:?}");
    assert!(left.iter().all(|p| p.x > 15.0), "caps left at {left:?}");
    // Where they meet the blends share the section; the taper's size grows at 3 mm in 32
    // along the sides, the rest's not at all, so they turn by no more than that slope.
    let mut met = 0;
    for e in 0..out.edges.len() as u32 {
        let fs = out.edge_faces(EdgeId(e));
        let ts: Vec<String> = fs.iter().map(|&fc| tag(&out, fc)).collect();
        if !(ts.contains(&"taper.face".to_string()) && ts.contains(&"rest.face".to_string())) {
            continue;
        }
        let ed = &out.edges[e as usize];
        for i in 1..4 {
            let p = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * i as f64 / 4.0);
            let n: Vec<Vec3> = fs.iter().map(|&fc| {
                let s = out.surface_of(fc);
                let uv = s.project(p);
                s.normal(uv.x, uv.y) * if out.faces[fc.ix()].sense { 1.0 } else { -1.0 }
            }).collect();
            let crease = n[0].dot(n[1]).clamp(-1.0, 1.0).acos();
            assert!(crease < (3.0f64 / 32.0).atan(), "crease {crease} at {p:?}");
            assert!(p.x < -15.0, "the blends meet at {p:?}");
        }
        met += 1;
    }
    assert!(met >= 2, "{met}");
}

/// A ruled loft from a rounded square to a circle: the same, round the bottom.
#[test]
fn fillet_round_the_foot_of_a_loft_to_a_circle() {
    let f = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    let b = loft(&[(Profile::rounded_rect(40.0, 40.0, 4.0), f(0.0)), (Profile::circle(15.0, "side"), f(25.0))], false, &SweepNames::new("foot")).unwrap();
    let es = edges_on(&b, "foot.bottom");
    assert_eq!(es.len(), 8);
    let out = blend(&b, &es, BlendKind::Fillet, 2.0, "r").unwrap();
    valid(&out);
    balls_touch(&b, &out, "r", 2.0, 1e-6);
}

/// The root of a swept handle (a rounded rectangle along a bent path) on a cylinder: the
/// lines between the handle's flat sides and its rounded corners meet the cylinder at a
/// slant.
#[test]
fn fillet_round_the_root_of_a_swept_handle() {
    let body = disk("body", Vec3::ZERO, 40.0, 95.0);
    let path = Path::polyline(&[v3(0.0, 38.0, 20.0), v3(0.0, 65.0, 20.0), v3(0.0, 65.0, 80.0), v3(0.0, 38.0, 80.0)], &[0.0, 12.0, 12.0, 0.0], v3(1.0, 0.0, 0.0)).unwrap();
    let handle = sweep(&Profile::rounded_rect(12.0, 8.0, 3.0), &path, &SweepNames::new("handle")).unwrap();
    let b = boolean(&body, &handle, BoolOp::Union).unwrap();
    let es: Vec<EdgeId> = (0..b.edges.len() as u32)
        .map(EdgeId)
        .filter(|&e| {
            let tags: Vec<String> = b.edge_faces(e).iter().map(|f| b.faces[f.ix()].tag.to_string()).collect();
            tags.iter().any(|t| t == "body.side") && tags.iter().any(|t| t.starts_with("handle."))
        })
        .collect();
    assert_eq!(es.len(), 16);
    let out = blend(&b, &es, BlendKind::Fillet, 3.0, "root").unwrap();
    valid(&out);
    assert!(vol(&out) > vol(&b), "a root fillet adds material");
    balls_touch(&b, &out, "root", 3.0, 1e-6);
}

/// A size that follows position round a whole closed outline: the soap dish's top rim from 1
/// at its lowest x to 4 at its highest (`fillet dish.top.edges 1..4 along x`). Every ball of
/// the blend has the size the law gives at its centre, touches the top and the side faces at
/// that distance and cuts into nothing; the balls at the ends of the rim are 1 and 4 mm, so
/// the rim's size is set by where it is, not by which edge it follows (and where the ball
/// crosses the leaning lines between the side faces, the two segments agree on it).
#[test]
fn fillet_size_following_position_rounds_a_whole_outline() {
    let f = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    let b = loft(&[(Profile::rounded_rect(110.0, 80.0, 14.0), f(0.0)), (Profile::rounded_rect(104.0, 74.0, 36.0), f(25.0))], false, &SweepNames::new("dish")).unwrap();
    let rim = edges_on(&b, "dish.top");
    assert_eq!(rim.len(), 8);
    let out = blend_sized(&b, &rim, BlendKind::Fillet, Size::along(1.0, 4.0, Vec3::X), "rim").unwrap();
    valid(&out);
    // The balls at the rim's ends: on the short sides' middles (x = -52 and 52), touching
    // the top (normal +z) and the side, which leans in 3 mm over the 25 mm height.
    let n_side = v3(25.0, 0.0, 3.0).normalized();
    let centre_x = |x: f64, s: f64| {
        let (n1, n2) = (Vec3::Z, v3(n_side.x * x.signum(), 0.0, n_side.z));
        (v3(x, 0.0, 25.0) - (n1 + n2) * (s / (1.0 + n1.dot(n2)))).x
    };
    let (x0, x1) = (centre_x(-52.0, 1.0), centre_x(52.0, 4.0));
    let law = |c: Vec3| 1.0 + 3.0 * ((c.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
    let sizes = balls_follow(&b, &out, "rim", law, 1e-6);
    let (lo, hi) = sizes.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), &r| (a.min(r), z.max(r)));
    assert!((lo - 1.0).abs() < 1e-6 && (hi - 4.0).abs() < 1e-6, "sizes from {lo} to {hi}");
    // The same law the other way round is the same rim.
    let back = blend_sized(&b, &rim, BlendKind::Fillet, Size::along(4.0, 1.0, -Vec3::X), "rim").unwrap();
    close(vol(&back), vol(&out), 1e-9);
}

/// As `balls_touch_but`, for a size that follows position: each sampled point p of the blend
/// lies on a ball whose size is `law` at its centre, touching two faces of `before` at that
/// distance and no face nearer. (With the size changing along the edge the blend's normal at
/// p leans off the centre, so the centre is solved for: the same distance `law(c)` from the
/// two faces and from p.) The sizes found.
fn balls_follow(before: &Body, after: &Body, feature: &str, law: impl Fn(Vec3) -> f64, tol: f64) -> Vec<f64> {
    let faces: Vec<(Surface, ploceus_kernel::uvpoly::FacePoly)> = (0..before.faces.len() as u32)
        .map(|f| {
            let s = before.surface_of(FaceId(f)).clone();
            let p = ploceus_kernel::uvpoly::FacePoly::new(&ploceus_kernel::uvpoly::face_loops(before, FaceId(f)), &s);
            (s, p)
        })
        .collect();
    let dist = |k: usize, c: Vec3| {
        let s = &faces[k].0;
        let uv = s.project(c);
        s.eval(uv.x, uv.y).distance(c)
    };
    // Distances to the faces whose nearest point lies on the face, by face.
    let near = |c: Vec3| -> Vec<(usize, f64)> {
        (0..faces.len())
            .filter_map(|k| {
                let (s, p) = &faces[k];
                let uv = s.project(c);
                let x = s.eval(uv.x, uv.y);
                ploceus_kernel::uvpoly::point_on_face(s, p, x, 1e-6).then(|| (k, x.distance(c)))
            })
            .collect()
    };
    let mut sizes = Vec::new();
    for f in 0..after.faces.len() {
        if after.faces[f].tag.to_string() != format!("{feature}.face") {
            continue;
        }
        let Surface::Spline(sp) = after.surface_of(FaceId(f as u32)) else { continue };
        let s = Surface::Spline(sp.clone());
        let ((u0, u1), (v0, v1)) = (sp.domain_u(), sp.domain_v());
        for i in 0..=12 {
            for v in [0.25, 0.75] {
                let u = u0 + (u1 - u0) * i as f64 / 12.0;
                let p = s.eval(u, v0 + (v1 - v0) * v);
                let nn = s.normal(u, v0 + (v1 - v0) * v);
                // A first centre along the normal (either way), then the two faces it is
                // nearest to the size from.
                let mut best: Option<(f64, Vec3, usize, usize)> = None;
                for sign in [1.0, -1.0] {
                    let mut r = 2.0;
                    for _ in 0..100 {
                        r = law(p + nn * (sign * r));
                    }
                    let c = p + nn * (sign * r);
                    let mut ds = near(c);
                    ds.sort_by(|a, b| (a.1 - r).abs().total_cmp(&(b.1 - r).abs()));
                    if ds.len() >= 2 {
                        let off = (ds[1].1 - r).abs();
                        if best.is_none_or(|b| off < b.0) {
                            best = Some((off, c, ds[0].0, ds[1].0));
                        }
                    }
                }
                let (_, mut c, a, b) = best.expect("a ball near two faces");
                // Newton on c: law(c) from face a, from face b and from p.
                // (The face beside b across a line where they meet smoothly may take over.)
                let other = |c: Vec3| near(c).into_iter().filter(|x| x.0 != a).map(|x| x.1).fold(f64::INFINITY, f64::min).min(dist(b, c));
                let g = |c: Vec3| [dist(a, c) - law(c), other(c) - law(c), c.distance(p) - law(c)];
                for _ in 0..200 {
                    let g0 = g(c);
                    if g0.iter().all(|x| x.abs() < 1e-12) {
                        break;
                    }
                    let h = 1e-6;
                    let cols: Vec<[f64; 3]> = [Vec3::X, Vec3::Y, Vec3::Z]
                        .iter()
                        .map(|&e| {
                            let gp = g(c + e * h);
                            [(gp[0] - g0[0]) / h, (gp[1] - g0[1]) / h, (gp[2] - g0[2]) / h]
                        })
                        .collect();
                    // Rows of J (one per equation); the least step: d = -J^T (J J^T + e)^-1 g.
                    let rows = [v3(cols[0][0], cols[1][0], cols[2][0]), v3(cols[0][1], cols[1][1], cols[2][1]), v3(cols[0][2], cols[1][2], cols[2][2])];
                    let m = |a: usize, b: usize| rows[a].dot(rows[b]) + if a == b { 1e-14 } else { 0.0 };
                    let (m0, m1, m2) = (v3(m(0, 0), m(0, 1), m(0, 2)), v3(m(1, 0), m(1, 1), m(1, 2)), v3(m(2, 0), m(2, 1), m(2, 2)));
                    let det = m0.dot(m1.cross(m2));
                    let rhs = v3(-g0[0], -g0[1], -g0[2]);
                    let tri = |r0: Vec3, r1: Vec3, r2: Vec3| r0.dot(r1.cross(r2));
                    let y = v3(
                        tri(v3(rhs.x, m0.y, m0.z), v3(rhs.y, m1.y, m1.z), v3(rhs.z, m2.y, m2.z)),
                        tri(v3(m0.x, rhs.x, m0.z), v3(m1.x, rhs.y, m1.z), v3(m2.x, rhs.z, m2.z)),
                        tri(v3(m0.x, m0.y, rhs.x), v3(m1.x, m1.y, rhs.y), v3(m2.x, m2.y, rhs.z)),
                    ) * (1.0 / det);
                    let d = rows[0] * y.x + rows[1] * y.y + rows[2] * y.z;
                    // Damped: steps that make it worse are halved.
                    let norm = |g: [f64; 3]| g.iter().map(|x| x * x).sum::<f64>();
                    let mut step = d * (0.1 / d.length().max(0.1));
                    for _ in 0..40 {
                        if norm(g(c + step)) < norm(g0) {
                            break;
                        }
                        step = step * 0.5;
                    }
                    c = c + step;
                }
                let r = law(c);
                let gc = g(c);
                assert!(gc.iter().all(|x| x.abs() < tol), "no ball of the law's size through {p:?}: off by {gc:?}");
                let closest = near(c).iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
                assert!(closest > r - tol, "ball of {r} at {c:?} cuts into the part: a face {closest} from its centre");
                sizes.push(r);
            }
        }
    }
    assert!(!sizes.is_empty(), "no fitted blend faces");
    sizes
}

// --- Sharp corners of a loft's outline ------------------------------------------------------

/// A loft from a circle to a square: its top outline turns sharp corners where two curved
/// (ruled) sides meet in a crease. Rounding the outline (not the creases) runs each round
/// on past its corner; the rounds meet in a mitre, their intersection, and each ball still
/// touches the top and its side. The square at the bottom instead gives the mirror image.
#[test]
fn fillet_outline_of_a_loft_with_sharp_corners() {
    use ploceus_kernel::sweep::SweepNames;
    let r = 2.0;
    let mut removed = Vec::new();
    for top in [true, false] {
        let (a, z) = (Profile::circle(15.0, "side"), Profile::rect(40.0, 40.0));
        let secs = if top { vec![(a, Frame::WORLD), (z, Frame::WORLD.offset(v3(0.0, 0.0, 25.0)))] } else { vec![(z, Frame::WORLD), (a, Frame::WORLD.offset(v3(0.0, 0.0, 25.0)))] };
        let b = loft(&secs, false, &SweepNames::new("body")).unwrap();
        let h = if top { 25.0 } else { 0.0 };
        let rim: Vec<EdgeId> = (0..b.edges.len() as u32)
            .map(EdgeId)
            .filter(|&e| {
                let ed = &b.edges[e.ix()];
                [ed.t0, ed.t1].iter().all(|&t| (ed.curve.eval(t).z - h).abs() < 1e-9)
            })
            .collect();
        assert_eq!(rim.len(), 4);
        let out = blend(&b, &rim, BlendKind::Fillet, r, "r").unwrap();
        valid(&out);
        removed.push(vol(&b) - vol(&out));
        // Every point of the rounds has its ball's centre r in from it, r from the flat end
        // and r from the side it rolls on (the side it meets along an edge; near the mitre
        // the ball passes through the next side, outside the part).
        let side_of = |f: FaceId| -> Surface {
            let g = (0..out.edges.len() as u32)
                .map(EdgeId)
                .filter(|&e| out.edge_faces(e).contains(&f))
                .flat_map(|e| out.edge_faces(e))
                .find(|g| out.faces[g.ix()].tag.role.starts_with("side"))
                .expect("a side beside the round");
            out.surface_of(g).clone()
        };
        let dist = |s: &Surface, p: Vec3| {
            let uv = s.project(p);
            s.eval(uv.x, uv.y).distance(p)
        };
        let m = tessellate(&out, &MeshParams::default());
        let mut n = 0;
        let mut worst: f64 = 0.0;
        for (t, tri) in m.triangles.iter().enumerate() {
            let f = m.tri_face[t];
            if out.faces[f.ix()].tag.to_string() != "r.face" {
                continue;
            }
            let s = out.surface_of(f);
            for &k in tri {
                let p = m.positions[k as usize];
                let uv = s.project(p);
                let nn = s.normal(uv.x, uv.y) * if out.faces[f.ix()].sense { 1.0 } else { -1.0 };
                let c = p - nn * r;
                let side = dist(&side_of(f), c);
                let e = ((c.z - h).abs() - r).abs().max((side - r).abs());
                // On the mitre the ball's contact runs just past the crease, onto the side's
                // smooth continuation, which `project` (clamped to the side) cannot see.
                if (p.x.abs() - p.y.abs()).abs() < 0.5 {
                    assert!(e < 5e-3, "ball at the mitre off by {e:e} at {p:?}");
                } else {
                    worst = worst.max(e);
                }
                n += 1;
            }
        }
        assert!(n > 100);
        assert!(worst < 1e-5, "ball off by {worst:e}");
        // The corner itself is gone.
        let corner = v3(20.0, -20.0, h);
        assert!((0..out.vertices.len()).all(|v| out.vertices[v].point.distance(corner) > 0.1));
    }
    // Mirror images.
    close(removed[0], removed[1], 1e-6);
}

/// A hipped roof, its corners rounded more at the foot than at the flat on top, so the seams
/// between its flat sides and its corners lean away from the top's outline: a chamfer round
/// the top crosses each of them past the outline's own corner.
#[test]
fn a_chamfer_crosses_seams_that_lean() {
    let at = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    for (foot, top) in [(8.0, 2.0), (2.0, 7.0)] {
        let b = loft(&[(Profile::rounded_rect(40.0, 40.0, foot), at(0.0)), (Profile::rounded_rect(16.0, 16.0, top), at(12.0))], false, &SweepNames::new("roof")).unwrap();
        let flat = |b: &Body| (0..b.faces.len() as u32).map(FaceId).find(|&f| b.faces[f.ix()].tag.to_string() == "roof.top").unwrap();
        let edges = b.edges_of_face(flat(&b));
        for size in [0.4, 1.0] {
            let out = blend(&b, &edges, BlendKind::Chamfer, size, "soft").unwrap();
            valid(&out);
            // The flat is the outline moved in by the size, all round.
            let (w, r) = (16.0 - 2.0 * size, top - size);
            close(ploceus_kernel::mass::face_area(&out, flat(&out)), w * w - (4.0 - PI) * r * r, 1e-6);
            // The sides fall at 45 degrees; the corners less, the more they are rounded on top.
            let around = 4.0 * (16.0 - 2.0 * top) + TAU * top;
            let taken = (vol(&b) - vol(&out)) / (0.5 * size * size * 0.5f64.sqrt() * around);
            assert!((0.8..1.03).contains(&taken), "{taken} of the triangle carried round");
        }
    }
}

/// Two overlapping discs, and what they share (a lens), each standing on a wider one so that the
/// side walls lean, splines: outlines of two arcs whose corners turn in, or stick out. Rounded or
/// bevelled, the blends along the two arcs go on past the corners to meet.
#[test]
fn curved_edges_blend_on_past_a_sharp_corner() {
    let (r, half) = (10.0, 6.0);
    let outline = |k: f64, lens: bool| {
        // Discs of radius r k about (-half k, 0) and (half k, 0), corners at (0, +-h).
        let (r, c) = (r * k, half * k);
        let a = (c / r).acos();
        let arc = |x: f64, a0: f64, sweep: f64, role: &str| Seg::Arc { c: v2(x, 0.0), r, a0, sweep, role: role.into() };
        let segs = if lens { vec![arc(-c, -a, 2.0 * a, "one"), arc(c, PI - a, 2.0 * a, "two")] } else { vec![arc(c, -(PI - a), 2.0 * (PI - a), "one"), arc(-c, a, 2.0 * (PI - a), "two")] };
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    };
    // What two discs of radius r about points 2 half apart share.
    let shared = |r: f64| 2.0 * r * r * (half / r).acos() - 2.0 * half * (r * r - half * half).sqrt();
    let at = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    for lens in [true, false] {
        let b = loft(&[(outline(1.4, lens), at(0.0)), (outline(1.15, lens), at(4.0)), (outline(1.0, lens), at(8.0))], false, &SweepNames::new("plug")).unwrap();
        let flat = |b: &Body| (0..b.faces.len() as u32).map(FaceId).find(|&f| b.faces[f.ix()].tag.to_string() == "plug.top").unwrap();
        let edges = b.edges_of_face(flat(&b));
        for (kind, size) in [(BlendKind::Chamfer, 0.4), (BlendKind::Chamfer, 1.0), (BlendKind::Fillet, 0.6)] {
            let out = blend(&b, &edges, kind, size, "soft").unwrap();
            valid(&out);
            let taken = vol(&b) - vol(&out);
            assert!(taken > 0.0 && taken < size * size * 60.0, "{taken}");
            // A bevel moves the outline in by its size: two smaller discs.
            if kind == BlendKind::Chamfer {
                let r = r - size;
                let want = if lens { shared(r) } else { 2.0 * PI * r * r - shared(r) };
                close(ploceus_kernel::mass::face_area(&out, flat(&out)), want, 1e-6);
            }
        }
    }
}

/// Half a disc whose round wall leans in as it goes up (a spline), rounded along the curved edges
/// where that wall meets the flat one: the round starts across the edge's end, a hair past it.
/// Then the same standing on a plate, flush with its side: rounded along its foot (an inside
/// edge) with the outside edges that start at the foot's ends, the plate's or its own.
#[test]
fn a_leaning_half_disc_rounds_along_its_curved_edges() {
    let half = |r: f64| {
        let segs = vec![Seg::Arc { c: v2(0.0, 0.0), r, a0: 0.0, sweep: PI, role: "round".into() }, Seg::Line { a: v2(-r, 0.0), b: v2(r, 0.0), role: "flush".into() }];
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    };
    let at = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    let d = loft(&[(half(10.0), at(0.0)), (half(8.5), at(4.0)), (half(8.0), at(8.0))], true, &SweepNames::new("half")).unwrap();
    // What a square edge loses, or a square corner gains, along each mm.
    let square = |s: f64| (1.0 - PI / 4.0) * s * s;
    let pick = |b: &Body, f: &dyn Fn([Vec3; 3]) -> bool| -> Vec<EdgeId> {
        (0..b.edges.len() as u32)
            .map(EdgeId)
            .filter(|e| {
                let ed = &b.edges[e.ix()];
                f([ed.t0, (ed.t0 + ed.t1) / 2.0, ed.t1].map(|t| ed.curve.eval(t)))
            })
            .collect()
    };
    let up = |p: [Vec3; 3]| p.iter().all(|p| p.y.abs() < 1e-6) && p[1].z > 1.0 && p[1].z < 7.0;
    let foot = |p: [Vec3; 3]| p.iter().all(|p| p.z.abs() < 1e-9) && p[1].length() < 12.0 && p[1].y > 1.0;
    let edges = pick(&d, &up);
    assert_eq!(edges.len(), 2);
    let ed = &d.edges[edges[0].ix()];
    let up_length = 2.0 * ed.curve.length(ed.t0, ed.t1);
    for size in [0.25, 0.5, 1.0] {
        let out = blend(&d, &edges, BlendKind::Fillet, size, "soft").unwrap();
        valid(&out);
        let lost = (vol(&d) - vol(&out)) / (up_length * square(size));
        // (A bit more the bigger the round, as the wall is round too.)
        assert!((0.0..0.22 * size).contains(&(lost - 1.0)), "{lost} at {size}");
    }
    let plate = extrude(&Frame::WORLD.offset(v3(0.0, 15.0, -5.0)), &Profile::rect(50.0, 30.0), 5.0, &ExtrudeNames::new("plate")).unwrap();
    let b = boolean(&plate, &d, BoolOp::Union).unwrap();
    let wall = b.surface_of((0..b.faces.len() as u32).map(FaceId).find(|&f| b.faces[f.ix()].tag.to_string() == "half.round").unwrap());
    let uv = wall.project(v3(0.0, 10.0, 0.0));
    let turn = wall.normal(uv.x, uv.y).z.abs().acos();
    let gain = |s: f64| PI * 10.0 * ((turn / 2.0).tan() - turn / 2.0) * s * s;
    let beside = pick(&b, &|p| foot(p) || p.iter().all(|p| p.y.abs() < 1e-9 && p.z.abs() < 1e-9));
    let above = pick(&b, &|p| foot(p) || up(p));
    assert_eq!((beside.len(), above.len()), (3, 3));
    for (edges, length, size) in [(&beside, 30.0, 0.25), (&beside, 30.0, 1.0), (&above, up_length, 0.25)] {
        let out = blend(&b, edges, BlendKind::Fillet, size, "soft").unwrap();
        valid(&out);
        // (The foot gains more the bigger the round: it lies outside the foot, and the wall
        // stands steeper higher up. The edges above lose a bit more than square ones, as before.)
        let lost = length * square(size) * if length == 30.0 { 1.0 } else { 1.0 + 0.18 * size };
        let more = (vol(&out) - vol(&b) + lost) / gain(size) - 1.0;
        assert!((-0.03..0.2 * size.max(0.3)).contains(&more), "{more} more at {size}");
    }
}

/// An inside edge whose end is made by two faces: the base stops square to it, the arm beside
/// it on a slant. The round stops at both.
#[test]
fn a_round_stops_at_both_the_square_face_and_the_slanted_one() {
    // (Drawn in y and z, pulled along x.)
    let along_x = Frame { origin: v3(-10.0, 0.0, 0.0), x: v3(0.0, 1.0, 0.0), y: v3(0.0, 0.0, 1.0), z: v3(1.0, 0.0, 0.0) };
    let pts = [(-20.0, -20.0), (8.0, -20.0), (20.0, 0.0), (20.0, 10.0), (-20.0, 10.0)];
    let segs = (0..5).map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % 5].0, pts[(i + 1) % 5].1), role: format!("s{i}") }).collect();
    let arm = extrude(&along_x, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, 10.0, &ExtrudeNames::new("arm")).unwrap();
    let b = boolean(&arm, &block("base", v3(10.0, 0.0, 0.0), 20.0, 40.0, 10.0), BoolOp::Union).unwrap();
    let e = edge_at(&b, v3(0.0, 0.0, 0.0));
    for r in [1.0, 4.0] {
        let out = blend(&b, &[e], BlendKind::Fillet, r, "web").unwrap();
        valid(&out);
        // The fill's section, and how far below the base its middle is: there the slant has
        // come in by 0.6 of that.
        let area = (1.0 - PI / 4.0) * r * r;
        let deep = r - r * r * r / 6.0 / area;
        close(vol(&out) - vol(&b), area * (40.0 - 0.6 * deep), 1e-6);
    }
}

/// A bar's top edges, running into a wall that leans and bends (a spline): their rounds stop
/// on the wall.
#[test]
fn a_round_stops_at_a_free_form_wall() {
    let half = |r: f64| {
        let segs = vec![Seg::Arc { c: v2(0.0, 0.0), r, a0: 0.0, sweep: PI, role: "round".into() }, Seg::Line { a: v2(-r, 0.0), b: v2(r, 0.0), role: "flush".into() }];
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    };
    let at = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    let d = loft(&[(half(10.0), at(0.0)), (half(8.5), at(4.0)), (half(8.0), at(8.0))], true, &SweepNames::new("half")).unwrap();
    let b = boolean(&d, &block("bar", v3(3.0, 12.5, 2.0), 4.0, 15.0, 4.0), BoolOp::Union).unwrap();
    let edges = [1.0, 5.0].map(|x| edge_at(&b, v3(x, 15.0, 6.0)));
    let length: f64 = edges.iter().map(|e| { let ed = &b.edges[e.ix()]; ed.curve.length(ed.t0, ed.t1) }).sum();
    for r in [0.5, 1.0] {
        let out = blend(&b, &edges, BlendKind::Fillet, r, "soft").unwrap();
        valid(&out);
        close(vol(&b) - vol(&out), (1.0 - PI / 4.0) * r * r * length, 0.02);
    }
}


/// A plate with a rounded top edge over a round-cornered block, flush at the front: the overhang
/// at the corner tapers to nothing where the corner's round begins. A chamfer along it runs out
/// there on the corner's own surface; the flat front beside the end is not in its way.
#[test]
fn a_chamfer_runs_out_where_an_overhang_does() {
    let post = extrude(&Frame::WORLD, &Profile::rounded_rect(20.0, 20.0, 4.0), 10.0, &ExtrudeNames::new("post")).unwrap();
    let along_x = Frame { origin: v3(-10.0, 0.0, 10.0), x: v3(0.0, 1.0, 0.0), y: v3(0.0, 0.0, 1.0), z: v3(1.0, 0.0, 0.0) };
    let segs = vec![
        Seg::Line { a: v2(-10.0, 0.0), b: v2(10.0, 0.0), role: "under".into() },
        Seg::Arc { c: v2(9.0, 0.0), r: 1.0, a0: 0.0, sweep: PI / 2.0, role: "round".into() },
        Seg::Line { a: v2(9.0, 1.0), b: v2(-10.0, 1.0), role: "top".into() },
        Seg::Line { a: v2(-10.0, 1.0), b: v2(-10.0, 0.0), role: "back".into() },
    ];
    let plate = extrude(&along_x, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, 20.0, &ExtrudeNames::new("plate")).unwrap();
    let b = boolean(&post, &plate, BoolOp::Union).unwrap();
    let e = edge_at(&b, v3(8.0, 10.0, 10.0));
    for s in [0.3, 0.5] {
        let out = blend(&b, &[e], BlendKind::Chamfer, s, "soft").unwrap();
        valid(&out);
        // At depth u behind the front: how high the bevel is there (under the round nearest it),
        // and how much of the edge has an overhang that deep.
        let a = 2.0 * (s / 2.0f64).asin();
        let (n, near, up) = (20_000, 1.0 - a.cos(), a.sin());
        let want: f64 = (0..n).map(|i| {
            let u = s * (i as f64 + 0.5) / n as f64;
            let high = if u > near { up * (s - u) / (s - near) } else { (1.0 - (1.0 - u) * (1.0 - u)).sqrt() };
            high * (4.0 - (16.0 - (4.0 - u) * (4.0 - u)).sqrt()) * s / n as f64
        }).sum();
        close(vol(&b) - vol(&out), want, 1e-4);
    }
}

/// A block set over a round that grows along its edge, its top level with the flat face the
/// round runs out of: the round ends on that plane, tangent, and crosses nothing there.
#[test]
fn a_flush_block_over_a_growing_round() {
    let a = block("base", v3(0.0, 0.0, 0.0), 20.0, 20.0, 10.0);
    let a = blend_sized(&a, &[edge_at(&a, v3(10.0, 0.0, 10.0))], BlendKind::Fillet, Size::range(2.0, 4.0), "soft").unwrap();
    // (Placed a little differently each time, for the check's samples to fall close to the
    // round's edge.)
    for i in 0..8 {
        let b = block("pad", v3(7.0 + 0.01 * i as f64, 0.0, 5.0), 12.0, 12.0, 5.0);
        let (u, n) = (boolean(&a, &b, BoolOp::Union).unwrap(), boolean(&a, &b, BoolOp::Intersect).unwrap());
        valid(&u);
        close(vol(&u) + vol(&n), vol(&a) + vol(&b), 1e-7);
    }
}

/// A hole drilled into a free-form body across its seam, and its rim bevelled. The rim is one
/// curve in the hole's wall and in the bevel's tool, which must not seem to cross itself; and at
/// the seam the tool's side on the wall runs all but along the hole's axis.
#[test]
fn a_rim_across_a_free_form_seam_is_bevelled() {
    let at = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    let p = |r: f64| Profile::circle(r, "side");
    let body = loft(&[(p(20.0), at(0.0)), (p(24.0), at(15.0)), (p(19.0), at(30.0)), (p(9.0), at(38.0))], true, &SweepNames::new("body")).unwrap();
    for (tilt, r) in [(0.0f64, 4.0), (0.25, 4.3), (0.6, 3.0)] {
        let (s, c) = (tilt.sin(), tilt.cos());
        let f = Frame { origin: v3(8.0, 0.0, 15.0), x: v3(0.0, 1.0, 0.0), y: v3(-s, 0.0, c), z: v3(c, 0.0, s) };
        let b = boolean(&body, &extrude(&f, &Profile::circle(r, "side"), 40.0, &ExtrudeNames::new("hole")).unwrap(), BoolOp::Subtract).unwrap();
        let rim = between(&b, "body.side", "hole.side");
        let length: f64 = rim.iter().map(|e| { let ed = &b.edges[e.ix()]; ed.curve.length(ed.t0, ed.t1) }).sum();
        for size in [0.3, 0.8] {
            let out = blend(&b, &rim, BlendKind::Chamfer, size, "mouth").unwrap_or_else(|e| panic!("tilt {tilt} size {size}, {} edges: {}", rim.len(), e.message));
            valid(&out);
            close(vol(&b) - vol(&out), 0.5 * size * size * length, 0.1);
        }
    }
}

/// A hole drilled into an egg (a ball stretched, so its side is three fitted patches) beside the
/// line between two of the patches, 0.3 from it: the rim's bevel or round, wider than that, has
/// its outer line run over the line onto the next patch and come back, in the middle of the
/// rim. Each size takes off material by its square, on one smooth line with the size that does
/// not reach the patches' line.
#[test]
fn a_rim_beside_a_smooth_edge_is_blended_across_it() {
    struct Stretch;
    impl ploceus_kernel::deform::Warp for Stretch {
        fn map(&self, _zone: usize, p: Vec3) -> Vec3 {
            v3(p.x * 1.2, p.y * 0.9, p.z * 1.4)
        }
    }
    let half = Profile { outer: ProfileLoop { segs: vec![Seg::Arc { c: v2(0.0, 0.0), r: 20.0, a0: -PI / 2.0, sweep: PI, role: "side".into() }, Seg::Line { a: v2(0.0, 20.0), b: v2(0.0, -20.0), role: "axis".into() }] }, holes: vec![] };
    let ball = revolve(&Frame::WORLD, &half, TAU, &RevolveNames::new("body")).unwrap();
    let (egg, _) = ploceus_kernel::deform::deform(&ball, &Stretch, ploceus_kernel::deform::FIT_TOL).unwrap();
    // The patches meet on y = 0 where x > 0; the hole is to either side of it.
    for side in [1.0, -1.0] {
        let f = Frame { origin: v3(8.0, side * 4.3, 5.0), x: v3(0.0, 1.0, 0.0), y: v3(0.0, 0.0, 1.0), z: v3(1.0, 0.0, 0.0) };
        let b = boolean(&egg, &extrude(&f, &Profile::circle(4.0, "side"), 40.0, &ExtrudeNames::new("hole")).unwrap(), BoolOp::Subtract).unwrap();
        let rim = between(&b, "body.side", "hole.side");
        assert_eq!(rim.len(), 1, "the hole is cut by the line between the patches");
        for kind in [BlendKind::Chamfer, BlendKind::Fillet] {
            let per: Vec<f64> = [0.2, 0.5, 0.8, 1.2]
                .iter()
                .map(|&size| {
                    let out = blend(&b, &rim, kind, size, "mouth").unwrap_or_else(|e| panic!("side {side} {kind:?} {size}: {}", e.message));
                    valid(&out);
                    none_left(&b, &rim, &out);
                    (vol(&b) - vol(&out)) / (size * size)
                })
                .collect();
            close(per[1], per[0] + 0.3 * (per[3] - per[0]), 0.01);
            close(per[2], per[0] + 0.6 * (per[3] - per[0]), 0.01);
        }
    }
}

/// A plate on a free-form body, its flat face in the plane of the body's seam and covering part
/// of it: the two meet along the seam itself, in one piece.
#[test]
fn a_plate_in_the_plane_of_a_free_form_seam() {
    let at = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    for (radii, middle, h) in [
        ([27.0, 32.0, 28.0, 16.0, 4.5], 96.0, 60.0),
        ([27.3, 31.1, 24.7, 17.9, 6.1], 85.0, 60.0),
        ([20.0, 33.0, 21.0, 25.0, 9.0], 110.7, 37.0),
        ([11.3, 17.7, 26.1, 14.9, 12.3], 110.7, 83.0),
    ] {
        let rings: Vec<_> = radii.iter().zip([13.0, 41.0, 75.0, 105.0, 125.0]).map(|(&r, z)| (Profile::circle(r, "side"), at(z))).collect();
        let body = loft(&rings, true, &SweepNames::new("body")).unwrap();
        // Drawn in (x, z), reaching 6 to the -y side of the seam's plane.
        let f = Frame { origin: v3(0.0, 0.0, middle), x: v3(1.0, 0.0, 0.0), y: v3(0.0, 0.0, 1.0), z: v3(0.0, -1.0, 0.0) };
        let plate = extrude(&f, &Profile::rect(90.0, h), 6.0, &ExtrudeNames::new("plate")).unwrap();
        let [sum, both] = [BoolOp::Union, BoolOp::Intersect].map(|op| boolean(&body, &plate, op).unwrap_or_else(|e| panic!("{radii:?} {op:?}: {}", e.message)));
        valid(&sum);
        valid(&both);
        close(vol(&sum) + vol(&both), vol(&body) + vol(&plate), 1e-6);
    }
}

/// A scallop cut into a disc's side by a cylinder whose side is in two halves, parting a
/// millimetre from one of the two upright edges the cut leaves: a round along that edge is
/// wider than the strip between, so its ball touches the cylinder's other half, past the
/// parting, all the way up. The two halves are one face to the ball: both edges round alike,
/// each by the closed form's area.
#[test]
fn a_round_wider_than_a_strip_rolls_on_past_the_seam() {
    let (big, small, d, h, r) = (40.0f64, 10.0f64, 44.0f64, 10.0, 3.0f64);
    // Half the scallop's width seen from the small cylinder's axis (the disc is toward -x).
    let half = ((d * d + small * small - big * big) / (2.0 * d * small)).acos();
    let part = PI - half + 1.0 / small;
    let arc = |a0: f64| Seg::Arc { c: v2(0.0, 0.0), r: small, a0, sweep: PI, role: "side".into() };
    let outline = Profile { outer: ProfileLoop { segs: vec![arc(part), arc(part + PI)] }, holes: vec![] };
    let deck = disk("deck", Vec3::ZERO, big, h);
    let grip = extrude(&Frame::WORLD.offset(v3(d, 0.0, 0.0)), &outline, h, &ExtrudeNames::new("grip")).unwrap();
    let b = boolean(&deck, &grip, BoolOp::Subtract).unwrap();
    let pieces = b.faces.iter().filter(|f| f.tag.to_string() == "grip.side").count();
    assert_eq!(pieces, 2, "the parting does not cut the scallop in two");
    assert_eq!(between(&b, "grip.side", "grip.side").len(), 1);
    let es = between(&b, "deck.side", "grip.side");
    assert_eq!(es.len(), 2);
    let out = blend(&b, &es, BlendKind::Fillet, r, "soft").unwrap();
    valid(&out);
    // In plan: the corner, the ball's centre, and where it touches each circle.
    let on = |r1: f64, r2: f64| {
        let x = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
        v2(x, (r1 * r1 - x * x).sqrt())
    };
    let (p, c) = (on(big, small), on(big - r, small + r));
    let (t1, t2) = (c * (big / (big - r)), v2(d, 0.0) + (c - v2(d, 0.0)) * (small / (small + r)));
    let seg = |rad: f64, a: Vec2, z: Vec2| {
        let th = 2.0 * ((a - z).length() / (2.0 * rad)).asin();
        0.5 * rad * rad * (th - th.sin())
    };
    let tri = 0.5 * ((t1.x - p.x) * (t2.y - p.y) - (t1.y - p.y) * (t2.x - p.x)).abs();
    let area = tri + seg(big, p, t1) - seg(small, t2, p) - seg(r, t1, t2);
    close(vol(&b) - vol(&out), 2.0 * h * area, 1e-6);
}

/// No picked edge is left in `out`, sharp from end to end.
fn none_left(b: &Body, es: &[EdgeId], out: &Body) {
    for &e in es {
        let ed = &b.edges[e.ix()];
        let p = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
        let near = |x: &ploceus_kernel::topo::Edge| x.curve.eval(x.curve.project(p).clamp(x.t0, x.t1)).distance(p);
        assert!(out.edges.iter().all(|x| near(x) > 1e-3), "the edge at {p:?} is still there");
    }
}

/// A grip with a round-ended notch in each side (recorded from a design): the notch's rim is
/// one chain that comes back beside itself. The mitre at one end is no reason to cut off its
/// other side (six edges stayed sharp, and nothing said so).
#[test]
fn a_mitre_at_a_notchs_mouth_leaves_its_other_side_alone() {
    // (0.15 to 0.6 mm; where the mitre's cut ended in the tool it left a step at the largest.)
    recorded("notched_grip.case", &[0.6, 1.0, 1.6, 2.16, 2.4], 0.03);
}

/// An arm flush with a block's side, its end round: the arm's rims meet the block's upright
/// edges, which end at box corners below and above. Every picked edge is rounded (the arm's
/// were lost between two passes, and nothing said so).
#[test]
fn an_arms_rims_are_rounded_with_the_block_it_leaves() {
    let at = |p| Frame::WORLD.offset(p);
    let crown = extrude(&at(v3(0.0, 0.0, 0.0)), &Profile::rect(40.0, 12.0), 30.0, &ExtrudeNames::new("crown")).unwrap();
    let arm = extrude(&at(v3(17.0, 15.0, 7.0)), &Profile::rect(6.0, 34.0), 16.0, &ExtrudeNames::new("arm")).unwrap();
    let f = Frame { origin: v3(14.0, 32.0, 15.0), x: v3(0.0, 1.0, 0.0), y: v3(0.0, 0.0, 1.0), z: v3(1.0, 0.0, 0.0) };
    let boss = extrude(&f, &Profile::circle(8.0, "side"), 6.0, &ExtrudeNames::new("boss")).unwrap();
    let b = boolean(&boolean(&crown, &arm, BoolOp::Union).unwrap(), &boss, BoolOp::Union).unwrap();
    let es: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| edge_is_sharp_outside(&b, e)).collect();
    let mut per = vec![];
    for r in [0.4, 1.5] {
        let out = blend(&b, &es, BlendKind::Fillet, r, "soft").unwrap();
        valid(&out);
        none_left(&b, &es, &out);
        per.push((vol(&b) - vol(&out)) / (r * r));
    }
    close(per[0], per[1], 0.03);
}

/// A blend recorded from a design: it builds at each share of its size, leaves no picked edge,
/// and takes off material by the size squared, to within `rel` of what the smallest does.
fn recorded(name: &str, shares: &[f64], rel: f64) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name);
    let (_, fx) = lab::load(&path).unwrap();
    let capture::Call::Blend { edges, kind, size, .. } = &fx.call else { panic!("not a blend") };
    let b = &fx.operands[0];
    let mut per = vec![];
    for k in shares {
        let r = size.start * k;
        let out = blend(b, edges, *kind, r, "soft").unwrap_or_else(|e| panic!("{name} at {r}: {e}"));
        valid(&out);
        none_left(b, edges, &out);
        per.push((vol(b) - vol(&out)) / (r * r));
    }
    for v in &per {
        close(*v, per[0], rel);
    }
}

/// A bevel round a foot whose end leans, where its curved edge comes to a corner no other
/// picked edge comes to: it runs on out through the face there.
#[test]
fn a_bevel_leaves_the_part_through_a_leaning_end() {
    recorded("leaning_foot.case", &[0.25, 0.5, 1.0], 0.05);
}

/// A round whose flat end leaves a corner along the same curve as its side does, to the fourth
/// order: which lies on which side is not told by a curvature that is all round-off.
#[test]
fn a_round_that_ends_along_a_curve_it_all_but_shares() {
    recorded("tip_on_a_cylinder.case", &[0.25, 0.5, 1.0], 0.1);
}

/// A ledge beside a block whose upright corners are rounded, both flush at the sides: the
/// ledge's top narrows to nothing beside each corner. Its rim and the wall's foot round at
/// any size: whether the inside round stops short is looked for back along the edge, which
/// bends, and the rim's straight round and its corner's only touch, though a wall ends one.
#[test]
fn a_ledge_rounds_beside_a_rounded_corner_at_any_size() {
    recorded("ledge_by_a_round.case", &[0.2, 0.5, 0.7, 0.9, 1.0], 0.1);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/ledge_by_a_round.case");
    let (_, fx) = lab::load(&path).unwrap();
    let capture::Call::Blend { edges, kind, .. } = &fx.call else { panic!("not a blend") };
    let b = &fx.operands[0];
    let rim: Vec<EdgeId> = edges.iter().copied().filter(|&e| ploceus_kernel::blend::edge_is_sharp_outside(b, e)).collect();
    assert_eq!(rim.len(), 5);
    for r in [0.12, 0.48, 0.599, 0.6, 0.601] {
        let out = blend(b, &rim, *kind, r, "soft").unwrap_or_else(|e| panic!("{r}: {e}"));
        valid(&out);
        close((vol(b) - vol(&out)) / (r * r), 26.1, 0.02);
    }
}

/// A square tail out of a ball: at its corners the rounds in the creases beside it meet along the
/// tail's own upright edge alone, until what both do past the corner is in too. And the same where
/// the rounds take off (the outline of a grip).
#[test]
fn rounds_that_meet_along_a_corners_edge_alone_are_joined_past_it_first() {
    recorded("tail_on_a_ball.case", &[0.25, 0.5, 0.9, 1.0], 0.05);
    recorded("grip_outline.case", &[0.25, 0.5, 0.9, 1.0], 0.1);
}

/// Troughs cut in a slope: at the mouth's corners the trough's side and its end wall lean
/// differently, so the plane halving the corner left a step. Carried on past it, the two rounds cut
/// each other where they meet.
#[test]
fn rounds_beside_walls_that_lean_differently_meet_past_the_corner() {
    recorded("trough_mouth.case", &[0.25, 0.5, 0.8, 1.0], 0.05);
}

/// A crease that leaves another round's edge tangent to it runs within the tolerance of it for a
/// stretch: that is no edge lying in the face, and no zero thickness.
#[test]
fn a_crease_that_leaves_an_edge_tangent_to_it_is_no_zero_thickness() {
    recorded("crease_along_an_edge.case", &[0.25, 0.5, 0.75, 1.0], 0.02);
}
