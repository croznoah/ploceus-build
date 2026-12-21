//! Offsets and shells of spline faces (lofts, sweeps): fits checked against the true offset
//! and shells against closed forms. Shells whose walls swallow thin parts (ribs, pins, webs,
//! chamfers) against closed forms too.

use ploceus_geom::{Frame, Surface, v3};
use ploceus_kernel::offset::{OFFSET_TOL, offset_spline};
use ploceus_kernel::*;
use std::f64::consts::PI;

fn faces(b: &Body, tag: &str) -> Vec<FaceId> {
    (0..b.faces.len() as u32).map(FaceId).filter(|&f| b.faces[f.ix()].tag.to_string() == tag).collect()
}

fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "{:?}", r.problems);
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1.0)
}

fn at(z: f64) -> Frame {
    Frame::WORLD.offset(v3(0.0, 0.0, z))
}

fn vase() -> Body {
    loft(&[(Profile::circle(25.0, "side"), at(0.0)), (Profile::circle(35.0, "side"), at(60.0)), (Profile::circle(15.0, "side"), at(140.0))], true, &SweepNames::new("vase")).unwrap()
}

fn tube() -> Body {
    let path = Path::polyline(&[v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 40.0), v3(50.0, 0.0, 40.0)], &[0.0, 20.0, 0.0], v3(1.0, 0.0, 0.0)).unwrap();
    sweep(&Profile::circle(10.0, "side"), &path, &SweepNames::new("tube")).unwrap()
}

fn bottle() -> Body {
    loft(&[(Profile::rounded_rect(40.0, 40.0, 8.0), at(0.0)), (Profile::circle(12.0, "side"), at(40.0))], false, &SweepNames::new("bottle")).unwrap()
}

fn spline_of(b: &Body, f: FaceId) -> Option<std::sync::Arc<ploceus_geom::SplineSurface>> {
    match b.surface_of(f) {
        Surface::Spline(sp) => Some(sp.clone()),
        _ => None,
    }
}

/// The largest |distance - wall| from the offset faces of `inner` back to the faces of `b`
/// they follow (same index), over a grid on each spline face's own parameters.
fn worst_wall(b: &Body, inner: &Body, wall: f64) -> (f64, usize) {
    let mut worst: f64 = 0.0;
    let mut n = 0;
    for i in 0..b.faces.len() as u32 {
        let (Some(sp), Some(off)) = (spline_of(b, FaceId(i)), spline_of(inner, FaceId(i))) else { continue };
        let ((ua, ub), (va, vb)) = (sp.domain_u(), sp.domain_v());
        for k in 0..=60 {
            for j in 0..=60 {
                let (u, v) = (ua + (ub - ua) * k as f64 / 60.0, va + (vb - va) * j as f64 / 60.0);
                let q = off.eval(u, v);
                let (pu, pv) = sp.newton_project(q, u, v);
                worst = worst.max((sp.eval(pu, pv).distance(q) - wall).abs());
                n += 1;
            }
        }
    }
    (worst, n)
}

#[test]
fn spline_offset_fit_holds_its_tolerance() {
    let b = vase();
    let sp = b.surfaces.iter().find_map(|s| if let Surface::Spline(sp) = s { Some(sp.clone()) } else { None }).unwrap();
    let off = offset_spline(&sp, -2.0, [1.0, 1.0, 1.0, 1.0], OFFSET_TOL).unwrap();
    // Distance from the fit back to the vase is the wall, everywhere (off the fit's nodes).
    let ((ua, ub), (va, vb)) = (sp.domain_u(), sp.domain_v());
    let mut worst: f64 = 0.0;
    for i in 0..=97 {
        for j in 0..=89 {
            let (u, v) = (ua + (ub - ua) * i as f64 / 97.0, va + (vb - va) * j as f64 / 89.0);
            let q = off.eval(u, v);
            let uv = sp.project(q);
            worst = worst.max((sp.eval(uv.x, uv.y).distance(q) - 2.0).abs());
        }
    }
    assert!(worst < OFFSET_TOL, "{worst:e}");
}

/// A circle swept along a path with a round bend, open at both ends: the walls are a tube
/// of radii 10 and 8.5 along the path (Pappus).
#[test]
fn swept_tube_shells_to_its_closed_form() {
    let b = tube();
    let mut open = faces(&b, "tube.bottom");
    open.extend(faces(&b, "tube.top"));
    let s = shell(&b, 1.5, &open, "walls").unwrap();
    valid(&s);
    let len = 20.0 + PI * 10.0 + 30.0;
    let want = PI * (100.0 - 72.25) * len;
    let got = mass_props(&s).volume;
    assert!(rel(got, want) < 1e-7, "{got} vs {want}");
    // Closed (no open face): the inside is a tube 1.5 shorter at each end.
    let inner = offset_faces(&b, |_| -1.5).unwrap();
    valid(&inner);
    assert!(rel(mass_props(&inner).volume, PI * 72.25 * (len - 3.0)) < 1e-7);
    let (w, n) = worst_wall(&b, &inner, 1.5);
    assert!(w < 2.0 * OFFSET_TOL && n > 1000, "{w:e}");
}

/// Lofts that are really a cylinder and a cone frustum shell like them, with their faces as
/// they are (analytic) and as NURBS forms of them (fitted offsets).
#[test]
fn ruled_lofts_shell_like_cylinders_and_cones() {
    let cyl = loft(&[(Profile::circle(20.0, "side"), at(0.0)), (Profile::circle(20.0, "side"), at(30.0))], false, &SweepNames::new("c")).unwrap();
    let cone = loft(&[(Profile::circle(20.0, "side"), at(0.0)), (Profile::circle(10.0, "side"), at(30.0))], false, &SweepNames::new("k")).unwrap();
    // Inside the cone: the side moved in by 2 along its normal (2 / cos of the half angle
    // across), from the floor at z = 2 up to the open top.
    let shift = 2.0 * (1.0f64 + 1.0 / 9.0).sqrt();
    let r = |z: f64| 20.0 - z / 3.0 - shift;
    let frustum = |h: f64, r1: f64, r2: f64| PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2);
    let cases = [
        (cyl, "c.top", PI * (400.0 * 30.0 - 324.0 * 28.0)),
        (cone, "k.top", frustum(30.0, 20.0, 10.0) - frustum(28.0, r(2.0), r(30.0))),
    ];
    for (b, top, want) in cases {
        for nurbs in [false, true] {
            let b = if nurbs { as_splines(&b, false) } else { b.clone() };
            assert_eq!(nurbs, b.surfaces.iter().any(|s| matches!(s, Surface::Spline(_))));
            let s = shell(&b, 2.0, &faces(&b, top), "w").unwrap();
            valid(&s);
            let got = mass_props(&s).volume;
            assert!(rel(got, want) < 1e-7, "{top} nurbs {nurbs}: {got} vs {want}");
        }
    }
}

/// A loft from a rounded square to a circle (spline sides, sharp ring edges): the walls are
/// 2 mm thick everywhere and the body is valid.
#[test]
fn lofted_bottle_shells_with_even_walls() {
    let b = bottle();
    let open = faces(&b, "bottle.top");
    let inner = offset_faces(&b, |f| if open.contains(&f) { 1.0 } else { -2.0 }).unwrap();
    valid(&inner);
    let (w, n) = worst_wall(&b, &inner, 2.0);
    assert!(w < 2.0 * OFFSET_TOL && n > 1000, "{w:e}");
    let s = shell(&b, 2.0, &open, "walls").unwrap();
    valid(&s);
    let (vb, vs) = (mass_props(&b).volume, mass_props(&s).volume);
    // The walls are about the outside area (less the open top) times their thickness.
    assert!(vs > 0.0 && vs < vb / 2.0, "{vs} of {vb}");
}

/// A vase lofted through three circles (smooth sides): walls even and the body valid.
#[test]
fn lofted_vase_shells_with_even_walls() {
    let b = vase();
    let open = faces(&b, "vase.top");
    let inner = offset_faces(&b, |f| if open.contains(&f) { 1.0 } else { -2.0 }).unwrap();
    valid(&inner);
    let (w, _) = worst_wall(&b, &inner, 2.0);
    assert!(w < 2.0 * OFFSET_TOL, "{w:e}");
    let s = shell(&b, 2.0, &open, "walls").unwrap();
    valid(&s);
}

/// Walls thicker than the side bends refuse, saying where and how much.
#[test]
fn walls_thicker_than_the_bend_refuse() {
    let b = tube();
    let e = shell(&b, 10.5, &faces(&b, "tube.top"), "walls").unwrap_err();
    assert!(e.message.contains("bends at radius"), "{}", e.message);
}

fn block() -> Body {
    extrude(&Frame::WORLD, &Profile::rect(60.0, 40.0), 20.0, &ExtrudeNames::new("body")).unwrap()
}

/// A rib, a drafted rib and a pin thinner than two walls come out solid: the inside is the
/// plain box's.
#[test]
fn thin_ribs_and_pins_come_out_solid() {
    let inside = 57.0 * 37.0 * 18.5;
    let rib = extrude(&at(20.0), &Profile::rect(2.0, 40.0), 10.0, &ExtrudeNames::new("rib")).unwrap();
    let pin = extrude(&at(20.0).offset(v3(10.0, 0.0, 0.0)), &Profile::circle(1.2, "side"), 8.0, &ExtrudeNames::new("pin")).unwrap();
    for extra in [rib, pin] {
        let b = boolean(&block(), &extra, BoolOp::Union).unwrap();
        let s = shell(&b, 1.5, &faces(&b, "body.bottom"), "walls").unwrap();
        valid(&s);
        let want = mass_props(&b).volume - inside;
        assert!(rel(mass_props(&s).volume, want) < 1e-9, "{} vs {want}", mass_props(&s).volume);
    }
    // Drafted 3 degrees: 2.5 wide at its foot.
    let r = extrude_drafted(&at(20.0), &Profile::rect(2.5, 30.0), 10.0, 3f64.to_radians().tan(), 0.0, &ExtrudeNames::new("rib")).unwrap();
    let b = boolean(&block(), &r, BoolOp::Union).unwrap();
    let s = shell(&b, 1.5, &faces(&b, "body.bottom"), "walls").unwrap();
    valid(&s);
    assert!(rel(mass_props(&s).volume, mass_props(&b).volume - inside) < 1e-9);
}

/// Two pockets with a web thinner than two walls between them hollow as one pocket.
#[test]
fn pockets_whose_walls_meet_merge() {
    let mut b = block();
    for x in [-11.0, 11.0] {
        let p = extrude(&at(10.0).offset(v3(x, 0.0, 0.0)), &Profile::rect(20.0, 20.0), 10.0, &ExtrudeNames::new("p")).unwrap();
        b = boolean(&b, &p, BoolOp::Subtract).unwrap();
    }
    let s = shell(&b, 1.5, &faces(&b, "body.bottom"), "walls").unwrap();
    valid(&s);
    let inside = 57.0 * 37.0 * 18.5 - 45.0 * 23.0 * 10.0;
    let want = mass_props(&b).volume - inside;
    assert!(rel(mass_props(&s).volume, want) < 1e-9, "{} vs {want}", mass_props(&s).volume);
}

/// Chamfers narrower than the walls vanish inside: the inside is the plain box's.
#[test]
fn chamfers_narrower_than_the_walls_vanish_inside() {
    let b = block();
    let top: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).iter().any(|f| b.faces[f.ix()].tag.role == "top")).collect();
    let c = blend(&b, &top, BlendKind::Chamfer, 1.0, "c").unwrap();
    let s = shell(&c, 2.0, &faces(&c, "body.bottom"), "walls").unwrap();
    valid(&s);
    let want = mass_props(&c).volume - 56.0 * 36.0 * 18.0;
    assert!(rel(mass_props(&s).volume, want) < 1e-9, "{} vs {want}", mass_props(&s).volume);
}

/// A dome (half a sphere on a flat base), open at the base: the walls are the difference of
/// two half balls, as a sphere and as its NURBS form.
#[test]
fn dome_shells_to_its_closed_form() {
    use ploceus_geom::v2;
    let half = Profile {
        outer: ProfileLoop {
            segs: vec![
                Seg::Arc { c: v2(0.0, 0.0), r: 20.0, a0: 0.0, sweep: PI / 2.0, role: "dome".into() },
                Seg::Line { a: v2(0.0, 20.0), b: v2(0.0, 0.0), role: "axis".into() },
                Seg::Line { a: v2(0.0, 0.0), b: v2(20.0, 0.0), role: "base".into() },
            ],
        },
        holes: vec![],
    };
    let d = revolve(&Frame::WORLD, &half, 2.0 * PI, &RevolveNames::new("d")).unwrap();
    let want = 2.0 / 3.0 * PI * (8000.0 - 5832.0);
    for nurbs in [false, true] {
        let b = if nurbs { as_splines(&d, false) } else { d.clone() };
        let base = faces(&b, "d.base");
        assert_eq!(base.len(), 1);
        let s = shell(&b, 2.0, &base, "w").unwrap();
        valid(&s);
        let got = mass_props(&s).volume;
        assert!(rel(got, want) < 1e-7, "nurbs {nurbs}: {got} vs {want}");
    }
}
