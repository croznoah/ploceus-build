//! Sweeps, lofts and threads against closed forms.

use ploceus_geom::{Frame, v2, v3};
use ploceus_kernel::*;
use std::f64::consts::{PI, TAU};

fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams { chord_tol: 0.01, max_angle: 0.1 });
    assert!(m.is_watertight(), "mesh not watertight");
    let (mv, ev) = (m.volume(), mass_props(b).volume);
    assert!((mv - ev).abs() < 0.01 * ev, "mesh volume {mv} vs exact {ev}");
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let t = std::time::Instant::now();
    let r = f();
    eprintln!("{what}: {:?}", t.elapsed());
    r
}

#[test]
fn circle_along_a_line_is_a_cylinder() {
    let path = Path::polyline(&[v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 30.0)], &[], v3(1.0, 0.0, 0.0)).unwrap();
    let b = timed("sweep", || sweep(&Profile::circle(4.0, "side"), &path, &SweepNames::new("s")).unwrap());
    valid(&b);
    let v = mass_props(&b).volume;
    let want = PI * 16.0 * 30.0;
    eprintln!("cylinder {v} vs {want} rel {:.1e}", rel(v, want));
    assert!(rel(v, want) < 1e-12);
}

#[test]
fn circle_along_an_arc_obeys_pappus() {
    // Radius 3 tube bent round 20 mm through 120 degrees: pi r^2 * R * angle.
    let path = Path::arc(v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 1.0), v3(20.0, 0.0, 0.0), 2.0 * PI / 3.0, v3(0.0, 0.0, 1.0)).unwrap();
    let b = sweep(&Profile::circle(3.0, "side"), &path, &SweepNames::new("s")).unwrap();
    valid(&b);
    let v = mass_props(&b).volume;
    let want = PI * 9.0 * 20.0 * 2.0 * PI / 3.0;
    eprintln!("pappus {v} vs {want} rel {:.1e}", rel(v, want));
    assert!(rel(v, want) < 1e-12);
    // An off-centre outline: area times the path its centroid travels.
    let sq = extrude_profile_square(2.0, v2(1.5, 0.5));
    let b = sweep(&sq, &path, &SweepNames::new("s")).unwrap();
    valid(&b);
    let v = mass_props(&b).volume;
    // The profile's x is the path frame's x: at the start, the frame x is +z (the hint), y = t x x.
    let f = path.frame_at(0.0);
    let cen = f.to_world(v3(1.5, 0.5, 0.0));
    let rc = (cen.x * cen.x + cen.y * cen.y).sqrt();
    let want = 4.0 * rc * 2.0 * PI / 3.0;
    eprintln!("pappus offset {v} vs {want} rel {:.1e}", rel(v, want));
    assert!(rel(v, want) < 1e-12);
}

fn extrude_profile_square(s: f64, c: ploceus_geom::Vec2) -> Profile {
    let h = s / 2.0;
    let pts = [v2(c.x - h, c.y - h), v2(c.x + h, c.y - h), v2(c.x + h, c.y + h), v2(c.x - h, c.y + h)];
    let segs = (0..4).map(|i| Seg::Line { a: pts[i], b: pts[(i + 1) % 4], role: format!("side({})", i + 1) }).collect();
    Profile { outer: ProfileLoop { segs }, holes: vec![] }
}

#[test]
fn rounded_polyline_sweep_is_area_times_length() {
    // A 3D path with rounded corners: a circle's centroid is on the path, so V = A L.
    let pts = [v3(0.0, 0.0, 0.0), v3(40.0, 0.0, 0.0), v3(40.0, 30.0, 0.0), v3(40.0, 30.0, 25.0), v3(10.0, 50.0, 25.0)];
    let radii = [0.0, 8.0, 6.0, 10.0, 0.0];
    let path = Path::polyline(&pts, &radii, v3(0.0, 0.0, 1.0)).unwrap();
    let b = timed("polyline sweep", || sweep(&Profile::circle(2.5, "side"), &path, &SweepNames::new("s")).unwrap());
    valid(&b);
    let v = timed("mass", || mass_props(&b).volume);
    // Length: straight parts minus trims plus arcs.
    let mut len = 0.0;
    let mut trims = vec![0.0; pts.len()];
    for i in 1..pts.len() - 1 {
        let (d1, d2) = ((pts[i] - pts[i - 1]).normalized(), (pts[i + 1] - pts[i]).normalized());
        let th = d1.dot(d2).acos();
        trims[i] = radii[i] * (th / 2.0).tan();
        len += radii[i] * th;
    }
    for i in 0..pts.len() - 1 {
        len += pts[i].distance(pts[i + 1]) - trims[i] - trims[i + 1];
    }
    let want = PI * 6.25 * len;
    eprintln!("polyline {v} vs {want} rel {:.1e} (path length {} vs {len})", rel(v, want), path.length());
    assert!(rel(v, want) < 1e-10);
    // A rounded rectangle along the same path: V = A L too (centroid on the path).
    let rr = Profile::rounded_rect(4.0, 3.0, 1.0);
    let b = sweep(&rr, &path, &SweepNames::new("s")).unwrap();
    valid(&b);
    let v = mass_props(&b).volume;
    let want = rr.area() * len;
    eprintln!("rounded rect {v} vs {want} rel {:.1e}", rel(v, want));
    assert!(rel(v, want) < 1e-10);
}

#[test]
fn helix_sweep_is_area_times_length() {
    let path = timed("helix fit", || Path::helix(&Frame::WORLD, 10.0, 6.0, 3.0, 1.5).unwrap());
    eprintln!("helix: {} control points", path.p.len());
    let b = timed("helix sweep", || sweep(&Profile::circle(1.5, "side"), &path, &SweepNames::new("spring")).unwrap());
    timed("valid", || valid(&b));
    let v = timed("mass", || mass_props(&b).volume);
    let len = 3.0 * (TAU * 10.0f64).hypot(6.0);
    let want = PI * 2.25 * len;
    eprintln!("helix {v} vs {want} rel {:.1e}", rel(v, want));
    assert!(rel(v, want) < 1e-7);
}

#[test]
fn spline_path_sweep_is_area_times_length() {
    let pts = [v3(0.0, 0.0, 0.0), v3(10.0, 5.0, 3.0), v3(25.0, 0.0, 8.0), v3(35.0, 12.0, 10.0)];
    let path = timed("spline fit", || Path::spline(&pts, v3(0.0, 0.0, 1.0), 1.0).unwrap());
    let b = sweep(&Profile::circle(1.0, "side"), &path, &SweepNames::new("s")).unwrap();
    eprintln!("spline path: {} control points", path.p.len());
    valid(&b);
    let v = mass_props(&b).volume;
    let c = ploceus_geom::SplineCurve::interpolate(&pts, false);
    let (a, z) = c.domain();
    let want = PI * c.length(a, z);
    eprintln!("spline path {v} vs {want} rel {:.1e}", rel(v, want));
    assert!(rel(v, want) < 1e-7);
}

#[test]
fn lofts_match_boxes_and_frustums() {
    let f = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    // Equal squares: a box.
    let b = loft(&[(Profile::rect(10.0, 8.0), f(0.0)), (Profile::rect(10.0, 8.0), f(5.0))], false, &SweepNames::new("l")).unwrap();
    valid(&b);
    let v = mass_props(&b).volume;
    assert!(rel(v, 400.0) < 1e-12, "{v}");
    // Circle to circle: a frustum.
    let b = loft(&[(Profile::circle(6.0, "side"), f(0.0)), (Profile::circle(3.0, "side"), f(10.0))], false, &SweepNames::new("l")).unwrap();
    valid(&b);
    let v = mass_props(&b).volume;
    let want = PI * 10.0 / 3.0 * (36.0 + 18.0 + 9.0);
    eprintln!("frustum {v} vs {want}");
    assert!(rel(v, want) < 1e-12);
    // Square to smaller square: a frustum of a pyramid (prismatoid).
    let b = loft(&[(Profile::rect(10.0, 10.0), f(0.0)), (Profile::rect(4.0, 4.0), f(6.0))], false, &SweepNames::new("l")).unwrap();
    valid(&b);
    let v = mass_props(&b).volume;
    let want = 6.0 / 3.0 * (100.0 + 40.0 + 16.0);
    assert!(rel(v, want) < 1e-12, "{v} vs {want}");
    // Square to circle: prismatoid formula h/6 (A0 + 4 Am + A1) holds for ruled lofts whose
    // sections are quadratic in height... check against a fine numeric slice sum instead.
    let b = loft(&[(Profile::rect(10.0, 10.0), f(0.0)), (Profile::circle(4.0, "side"), f(8.0))], false, &SweepNames::new("l")).unwrap();
    valid(&b);
    eprintln!("square to circle {}", mass_props(&b).volume);
    // Three sections, smooth.
    let b = loft(&[(Profile::circle(6.0, "side"), f(0.0)), (Profile::circle(3.0, "side"), f(10.0)), (Profile::circle(5.0, "side"), f(20.0))], true, &SweepNames::new("l")).unwrap();
    valid(&b);
    eprintln!("smooth {}", mass_props(&b).volume);
}

#[test]
fn thread_volume_matches_screw_pappus() {
    let (d, p, len) = (8.0, 1.25, 12.0);
    let b = timed("thread", || ploceus_kernel::sweep::thread(&Frame::WORLD, d, p, (0.0, len), (p / 2.0, len - p / 2.0), 1e-7, "t").unwrap());
    timed("valid", || valid(&b));
    let v = timed("mass", || mass_props(&b).volume);
    // Core + ridge outside the core: the ridge's part beyond r_min, swept by a screw motion,
    // has volume A * rbar * angle (Pappus holds for screw motions).
    let h = 0.866_025_403_784_438_6 * p;
    let r_min = ploceus_kernel::sweep::thread_minor(d, p) / 2.0;
    let r_maj = d / 2.0;
    let (b0, b1) = (3.0 * p / 4.0, p / 8.0);
    let hh = r_maj - r_min;
    let area = (b0 + b1) / 2.0 * hh;
    let rbar = r_min + hh * (b0 + 2.0 * b1) / (3.0 * (b0 + b1));
    let turns = (len - p) / p;
    let want = PI * r_min * r_min * len + area * rbar * TAU * turns;
    let _ = h;
    eprintln!("thread {v} vs {want} rel {:.1e}", rel(v, want));
    assert!(rel(v, want) < 1e-6);
}

#[test]
fn drafted_extrusions_match_the_prismatoid_formula() {
    let a = 5f64.to_radians().tan();
    let h = 20.0;
    let area_at = |p: &Profile, d: f64| {
        let pr = Profile { outer: ploceus_kernel::draft::offset_loop(&p.clone().normalized().outer, d).unwrap(), holes: p.clone().normalized().holes.iter().map(|l| ploceus_kernel::draft::offset_loop(l, d).unwrap()).collect() };
        pr.area()
    };
    let tube = Profile::circle(12.0, "outside").with_hole(circle_loop(v2(0.0, 0.0), 6.0, "bore"));
    for (name, p) in [("box", Profile::rect(40.0, 30.0)), ("rounded", Profile::rounded_rect(40.0, 30.0, 6.0)), ("cylinder", Profile::circle(10.0, "side")), ("slot", Profile::slot(30.0, 10.0)), ("tube", tube)] {
        for taper in [a, -a] {
            let b = extrude_drafted(&Frame::WORLD, &p, h, taper, 0.0, &ExtrudeNames::new("d")).unwrap();
            valid(&b);
            let v = mass_props(&b).volume;
            let want = h / 6.0 * (area_at(&p, 0.0) + 4.0 * area_at(&p, h / 2.0 * taper) + area_at(&p, h * taper));
            eprintln!("{name} taper {taper:+.4}: {v} vs {want} rel {:.1e}", rel(v, want));
            assert!(rel(v, want) < 1e-12, "{name}");
            // Planes stay planes, round sides become cones.
            assert!(b.surfaces.iter().all(|s| matches!(s, ploceus_geom::Surface::Plane { .. } | ploceus_geom::Surface::Cone { .. })));
        }
    }
    // A cylinder drafted is a frustum.
    let b = extrude_drafted(&Frame::WORLD, &Profile::circle(10.0, "side"), h, a, 0.0, &ExtrudeNames::new("d")).unwrap();
    let r1 = 10.0 - h * a;
    let want = PI * h / 3.0 * (100.0 + 10.0 * r1 + r1 * r1);
    assert!(rel(mass_props(&b).volume, want) < 1e-12);
}

/// A closed spline outline extruded: volume = area x height, the area checked against a fine
/// polygon; drilled through, the hole's volume comes off exactly.
#[test]
fn spline_outline_prisms() {
    let pts = [v2(0.0, 0.0), v2(30.0, -4.0), v2(42.0, 12.0), v2(25.0, 30.0), v2(5.0, 22.0)];
    let lp = ploceus_kernel::profile::spline_loop(&pts, "side").unwrap();
    let prof = Profile { outer: lp, holes: vec![] };
    let poly = prof.outer.segs[0].sample(200_000);
    let shoelace: f64 = poly.windows(2).map(|w| w[0].cross(w[1])).sum::<f64>().abs() / 2.0;
    let area = prof.area();
    eprintln!("spline area {area} vs polygon {shoelace} rel {:.1e}", rel(area, shoelace));
    assert!(rel(area, shoelace) < 1e-8);
    let b = extrude(&Frame::WORLD, &prof, 8.0, &ExtrudeNames::new("blob")).unwrap();
    valid(&b);
    let v = mass_props(&b).volume;
    eprintln!("spline prism {v} vs {} rel {:.1e}", area * 8.0, rel(v, area * 8.0));
    assert!(rel(v, area * 8.0) < 1e-12);
    let hole = extrude(&Frame::WORLD.offset(v3(20.0, 10.0, -1.0)), &Profile::circle(4.0, "bore"), 10.0, &ExtrudeNames::new("h")).unwrap();
    let r = boolean(&b, &hole, BoolOp::Subtract).unwrap();
    valid(&r);
    let v = mass_props(&r).volume;
    let want = area * 8.0 - PI * 16.0 * 8.0;
    eprintln!("drilled {v} vs {want} rel {:.1e}", rel(v, want));
    assert!(rel(v, want) < 1e-9);
    // Cut by a slanted plane-sided block: checked by union + intersect = sum.
    let blk = extrude(&Frame::new(v3(26.0, 8.0, -5.0), v3(0.3, 0.1, 1.0), v3(1.0, 0.0, 0.0)), &Profile::rect(20.0, 25.0), 20.0, &ExtrudeNames::new("k")).unwrap();
    let (u, i) = (mass_props(&boolean(&b, &blk, BoolOp::Union).unwrap()).volume, mass_props(&boolean(&b, &blk, BoolOp::Intersect).unwrap()).volume);
    let (va, vb) = (mass_props(&b).volume, mass_props(&blk).volume);
    eprintln!("u + i {} vs {}", u + i, va + vb);
    assert!(rel(u + i, va + vb) < 1e-8);
}

/// A circle among the outlines splits to match the outline next to it, so the side faces
/// of each band meet smoothly (the lines between them carry no crease), here in the band
/// from a rounded square of radius 6 to the circle.
#[test]
fn loft_bands_to_a_circle_meet_smoothly() {
    let f = |z: f64| Frame::WORLD.offset(v3(0.0, 0.0, z));
    let secs = [(Profile::rounded_rect(40.0, 40.0, 4.0), f(0.0)), (Profile::rounded_rect(36.0, 36.0, 6.0), f(12.5)), (Profile::circle(15.0, "side"), f(25.0))];
    let b = loft(&secs, false, &SweepNames::new("l")).unwrap();
    let mut seams = 0;
    for e in 0..b.edges.len() {
        let ed = &b.edges[e];
        let fs = b.edge_faces(EdgeId(e as u32));
        let (p0, p1) = (ed.curve.eval(ed.t0), ed.curve.eval(ed.t1));
        // The lines up the sides of the upper band.
        if fs.len() != 2 || p0.z.min(p1.z) < 12.0 || (p0.z - p1.z).abs() < 1.0 {
            continue;
        }
        seams += 1;
        let (s1, s2) = (b.surface_of(fs[0]), b.surface_of(fs[1]));
        for i in 1..10 {
            let p = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * i as f64 / 10.0);
            let (u1, u2) = (s1.project(p), s2.project(p));
            let d = s1.normal(u1.x, u1.y).dot(s2.normal(u2.x, u2.y)).abs();
            assert!(d > 1.0 - 1e-9, "crease of {:.1e} rad at {p:?}", (2.0 * (1.0 - d)).sqrt());
        }
    }
    assert_eq!(seams, 8);
}

/// An outline carried up a helix keeps its x pointing away from the axis and does not roll.
#[test]
fn a_helix_keeps_the_outline_facing_outward() {
    let (r, pitch, turns) = (20.0, 30.0, 4.0);
    let path = Path::helix(&Frame::WORLD, r, pitch, turns, 6.0).unwrap();
    let c = pitch / TAU;
    for k in 0..=200 {
        // (Asked by where the frame stands: the path's parameter is its own business.)
        let (t0, t1) = path.domain();
        let f = path.frame_at(t0 + (t1 - t0) * k as f64 / 200.0);
        let out = v3(f.origin.x, f.origin.y, 0.0).normalized();
        assert!((v3(f.origin.x, f.origin.y, 0.0).length() - r).abs() < 1e-3);
        assert!(f.x.dot(out) > 1.0 - 1e-5, "x leans {} at z {}", f.x.dot(out), f.origin.z);
        assert!((f.y.z + r / (r * r + c * c).sqrt()).abs() < 1e-3, "y at z {}: {}", f.origin.z, f.y.z);
    }
    let bar = extrude_profile_square(2.0, v2(0.0, 0.0));
    valid(&sweep(&bar, &path, &SweepNames::new("s")).unwrap());
}

/// A bent pipe closed at both ends: a tube with a thinner one cut from inside it. The bore's
/// seam is read from either side of it (0 or a whole turn) as rounding has it, and is still one
/// straight line on the bore.
#[test]
fn a_bore_inside_a_bent_tube_keeps_its_seam() {
    let tube = |r: f64, pts: &[ploceus_geom::Vec3], seam: ploceus_geom::Vec3, name: &str| {
        let path = Path::polyline(pts, &vec![30.0; pts.len()], seam).unwrap();
        sweep(&Profile::circle(r, "side"), &path, &SweepNames::new(name)).unwrap()
    };
    let bends: [(&[ploceus_geom::Vec3], &[ploceus_geom::Vec3]); 3] = [
        (&[v3(0.0, 0.0, 0.0), v3(0.0, 60.0, 0.0), v3(60.0, 60.0, 60.0)], &[v3(0.0, 3.0, 0.0), v3(0.0, 60.0, 0.0), v3(57.0, 60.0, 57.0)]),
        (&[v3(0.0, 0.0, 0.0), v3(0.0, 60.0, 0.0), v3(60.0, 60.0, 0.0)], &[v3(0.0, 3.0, 0.0), v3(0.0, 60.0, 0.0), v3(57.0, 60.0, 0.0)]),
        (
            &[v3(-52.5, -152.0, 370.0), v3(-52.5, -122.0, 386.0), v3(-75.0, -72.0, 395.0), v3(-75.0, 215.0, 395.0), v3(75.0, 215.0, 395.0)],
            &[v3(-52.5, -149.0, 371.6), v3(-52.5, -122.0, 386.0), v3(-75.0, -72.0, 395.0), v3(-75.0, 215.0, 395.0), v3(72.0, 215.0, 395.0)],
        ),
    ];
    // Which side a point of the seam is read from depends on where on the tube the seam is.
    let seams = [v3(-1.0, 0.0, 0.0), v3(1.0, 0.0, 0.0), v3(0.0, 0.0, 1.0), v3(0.0, 0.0, -1.0), v3(1.0, 0.0, 2.0)];
    let mut bad = Vec::new();
    for (k, (outer, inner)) in bends.into_iter().enumerate() {
        for seam in seams {
            let (a, b) = (tube(5.0, outer, seam, "tube"), tube(3.5, inner, seam, "bore"));
            match feature_boolean(&a, &b, BoolOp::Subtract) {
                Ok(pipe) => {
                    valid(&pipe);
                    let want = mass_props(&a).volume - mass_props(&b).volume;
                    assert!(rel(mass_props(&pipe).volume, want) < 1e-9);
                }
                Err(e) => bad.push(format!("bend {k}, seam {seam:?}: {e}")),
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A bar welded across a bent tube of its own size, its ends on the tube's axis (a rack). The
/// tube's straight runs are cylinders, and two equal cylinders meet in two curves that cross.
#[test]
fn a_bar_across_a_bent_tube_of_its_size() {
    let r = 5.0;
    let path = Path::polyline(&[v3(-52.5, -150.0, 370.0), v3(-75.0, -72.0, 395.0), v3(-75.0, 215.0, 395.0), v3(75.0, 215.0, 395.0), v3(75.0, -72.0, 395.0), v3(52.5, -150.0, 370.0)], &[0.0, 30.0, 30.0, 30.0, 30.0, 0.0], v3(0.0, 0.0, 1.0)).unwrap();
    let rail = sweep(&Profile::circle(r, "side"), &path, &SweepNames::new("rail")).unwrap();
    // Half of the equal cylinders' common part (16 r^3 / 3) at each end.
    let ends = 16.0 * r * r * r / 3.0;
    for y in [-20.0, 25.0, 88.0, 151.0] {
        let f = Frame { origin: v3(-75.0, y, 395.0), x: v3(0.0, 1.0, 0.0), y: v3(0.0, 0.0, 1.0), z: v3(1.0, 0.0, 0.0) };
        let bar = extrude(&f, &Profile::circle(r, "side"), 150.0, &ExtrudeNames::new("bar")).unwrap();
        for op in [BoolOp::Union, BoolOp::Subtract] {
            let out = boolean(&rail, &bar, op).unwrap_or_else(|e| panic!("{op:?} at {y}: {}", e.message));
            valid(&out);
            let v = |b: &Body| mass_props(b).volume;
            let want = if op == BoolOp::Union { v(&rail) + v(&bar) - ends } else { v(&rail) - ends };
            assert!(rel(v(&out), want) < 1e-9, "{op:?} at {y}: {} against {want}", v(&out));
        }
    }
}
