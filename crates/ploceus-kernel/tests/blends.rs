//! Fillets and chamfers: exact volumes, valid bodies, named faces.

use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::*;
use std::f64::consts::PI;

fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}
fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams::default());
    assert!(m.is_watertight(), "mesh not watertight");
}
fn vol(b: &Body) -> f64 {
    mass_props(b).volume
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-7 * b.abs().max(1.0), "{a} != {b}");
}
/// Edges between faces tagged `a` and `b` (roles of feature-tags).
fn between(body: &Body, a: &str, b: &str) -> Vec<EdgeId> {
    (0..body.edges.len())
        .map(|i| EdgeId(i as u32))
        .filter(|&e| {
            let fs: Vec<String> = body.edge_faces(e).iter().map(|f| body.faces[f.ix()].tag.to_string()).collect();
            fs.len() == 2 && ((fs[0] == a && fs[1] == b) || (fs[0] == b && fs[1] == a))
        })
        .collect()
}
fn of_face(body: &Body, a: &str) -> Vec<EdgeId> {
    (0..body.edges.len())
        .map(|i| EdgeId(i as u32))
        .filter(|&e| body.edge_faces(e).iter().any(|f| body.faces[f.ix()].tag.to_string() == a))
        .collect()
}

#[test]
fn fillet_one_box_edge() {
    let b = block("box", Vec3::ZERO, 40.0, 20.0, 10.0);
    let es = between(&b, "box.top", "box.side(+y)");
    assert_eq!(es.len(), 1);
    let r = blend(&b, &es, BlendKind::Fillet, 3.0, "round").unwrap();
    valid(&r);
    close(vol(&r), 8000.0 - (9.0 - PI * 9.0 / 4.0) * 40.0);
    assert!(r.has_tag(&Tag::new("round", "face")));
}

#[test]
fn chamfer_one_box_edge() {
    let b = block("box", Vec3::ZERO, 40.0, 20.0, 10.0);
    let es = between(&b, "box.top", "box.side(+y)");
    let r = blend(&b, &es, BlendKind::Chamfer, 2.0, "bevel").unwrap();
    valid(&r);
    close(vol(&r), 8000.0 - 2.0 * 40.0);
}

#[test]
fn chamfer_all_top_edges() {
    let b = block("box", Vec3::ZERO, 40.0, 20.0, 10.0);
    let es = of_face(&b, "box.top");
    assert_eq!(es.len(), 4);
    let r = blend(&b, &es, BlendKind::Chamfer, 1.0, "bevel").unwrap();
    valid(&r);
    // Four prisms of section 1/2 along the sides; at each corner two overlap in a region of
    // volume integral of (1 - z)^2 over [0, 1] = 1/3, counted twice.
    close(vol(&r), 8000.0 - 0.5 * (2.0 * 40.0 + 2.0 * 20.0) + 4.0 / 3.0);
}

#[test]
fn fillet_inside_corner_adds_material() {
    let base = block("base", Vec3::ZERO, 40.0, 30.0, 5.0);
    let wall = block("wall", v3(0.0, 12.5, 5.0), 40.0, 5.0, 20.0);
    let l = boolean(&base, &wall, BoolOp::Union).unwrap();
    let es = between(&l, "base.top", "wall.side(-y)");
    assert_eq!(es.len(), 1);
    let r = blend(&l, &es, BlendKind::Fillet, 4.0, "web").unwrap();
    valid(&r);
    close(vol(&r), vol(&l) + (16.0 - PI * 4.0) * 40.0);
}

#[test]
fn fillet_vertical_edges_like_rounded_box() {
    let b = block("box", Vec3::ZERO, 40.0, 20.0, 10.0);
    let mut es = Vec::new();
    for (a, c) in [("side(+x)", "side(+y)"), ("side(+y)", "side(-x)"), ("side(-x)", "side(-y)"), ("side(-y)", "side(+x)")] {
        es.extend(between(&b, &format!("box.{a}"), &format!("box.{c}")));
    }
    assert_eq!(es.len(), 4);
    let r = blend(&b, &es, BlendKind::Fillet, 5.0, "round").unwrap();
    valid(&r);
    let rb = extrude(&Frame::WORLD, &Profile::rounded_rect(40.0, 20.0, 5.0), 10.0, &ExtrudeNames::new("x")).unwrap();
    close(vol(&r), vol(&rb));
}

fn disk(name: &str, at: Vec3, r: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::circle(r, "side"), h, &ExtrudeNames::new(name)).unwrap()
}

#[test]
fn fillet_top_of_cylinder() {
    let c = disk("post", Vec3::ZERO, 10.0, 20.0);
    let es = between(&c, "post.top", "post.side");
    assert_eq!(es.len(), 1);
    let r = blend(&c, &es, BlendKind::Fillet, 2.0, "round").unwrap();
    valid(&r);
    // Removed: the corner region (4 - pi) revolved at its centroid radius (Pappus).
    let a = 4.0 - PI;
    let xbar = 2.0 * (2.0 / 3.0) / (4.0 - PI); // centroid of the spandrel, measured from the corner
    let removed = a * 2.0 * PI * (10.0 - 2.0 + 2.0 - xbar * 1.0 * 0.0 - (2.0 - (2.0 - 2.0 * 2.0 / (3.0 * (4.0 - PI)) * 2.0 / 2.0)) );
    let _ = (removed, xbar);
    // Exact: spandrel between x in [8, 10] (radius), z in [18, 20], outside the circle of radius 2 at (8, 18).
    // Its first moment about the axis: integral of rho dA.
    let n = 200_000;
    let mut m = 0.0;
    for i in 0..n {
        let x = (i as f64 + 0.5) / n as f64 * 2.0; // 0..2 from the arc centre
        let zt = (4.0 - x * x).max(0.0).sqrt(); // circle height
        m += (8.0 + x) * (2.0 - zt) * (2.0 / n as f64);
    }
    let removed = 2.0 * PI * m;
    assert!((mass_props(&r).volume - (PI * 100.0 * 20.0 - removed)).abs() < 1e-4, "{}", mass_props(&r).volume);
}

#[test]
fn chamfer_hole_mouth() {
    let p = block("plate", Vec3::ZERO, 40.0, 40.0, 10.0);
    let h = disk("hole", v3(0.0, 0.0, -1.0), 3.0, 12.0);
    let p = boolean(&p, &h, BoolOp::Subtract).unwrap();
    let es = between(&p, "plate.top", "hole.side");
    assert_eq!(es.len(), 1);
    let r = blend(&p, &es, BlendKind::Chamfer, 1.0, "csk").unwrap();
    valid(&r);
    // Removed ring: triangle legs 1, 1 at radius 3..4; centroid radius 3 + 1/3.
    let removed = 0.5 * 2.0 * PI * (3.0 + 1.0 / 3.0);
    close(vol(&r), vol(&p) - removed);
}

#[test]
fn fillet_boss_base_adds_material() {
    let p = block("plate", Vec3::ZERO, 40.0, 40.0, 5.0);
    let b = disk("boss", v3(0.0, 0.0, 5.0), 6.0, 8.0);
    let p = boolean(&p, &b, BoolOp::Union).unwrap();
    let es = between(&p, "plate.top", "boss.side");
    assert_eq!(es.len(), 1);
    let r = blend(&p, &es, BlendKind::Fillet, 1.5, "root").unwrap();
    valid(&r);
    assert!(vol(&r) > vol(&p));
}

#[test]
fn fillet_top_loop_of_rounded_box() {
    let b = extrude(&Frame::WORLD, &Profile::rounded_rect(40.0, 30.0, 5.0), 10.0, &ExtrudeNames::new("box")).unwrap();
    let es = of_face(&b, "box.top");
    assert_eq!(es.len(), 8);
    let r = blend(&b, &es, BlendKind::Fillet, 2.0, "round").unwrap();
    valid(&r);
    assert!(vol(&r) < vol(&b));
}

/// Round the vertical edges, then the top outline with the same radius: each corner becomes
/// a sphere octant (the top fillet's sweep round a corner of its own radius).
#[test]
fn rounded_box_corners_of_equal_radius() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let ups: Vec<EdgeId> = (0..b.edges.len())
        .map(|i| EdgeId(i as u32))
        .filter(|&e| matches!(b.edges[e.ix()].curve, ploceus_geom::Curve::Line { dir, .. } if dir.normalized().z.abs() > 0.99))
        .collect();
    let r = 3.0;
    let v = blend(&b, &ups, BlendKind::Fillet, r, "v").unwrap();
    let t = blend(&v, &of_face(&v, "box.top"), BlendKind::Fillet, r, "t").unwrap();
    valid(&t);
    let walls = 40.0 * 30.0 * 20.0 - (4.0 - PI) * r * r * 20.0;
    let lines = (1.0 - PI / 4.0) * r * r * 2.0 * (34.0 + 24.0);
    let corners = 4.0 * (PI * r * r * r / 4.0 - 4.0 / 3.0 * PI * r.powi(3) / 8.0);
    close(vol(&t), walls - lines - corners);
}

/// Every edge of a box in one fillet: a rounded box with sphere-octant corners,
/// (a - 2r)(b - 2r)(c - 2r) + slabs + quarter cylinders + one whole ball.
#[test]
fn fillet_every_edge_of_a_box() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let all: Vec<EdgeId> = (0..b.edges.len()).map(|i| EdgeId(i as u32)).collect();
    let r = 3.0;
    let t = blend(&b, &all, BlendKind::Fillet, r, "r").unwrap();
    valid(&t);
    let (x, y, z) = (34.0, 24.0, 14.0);
    close(vol(&t), x * y * z + 2.0 * r * (x * y + x * z + y * z) + PI * r * r * (x + y + z) + 4.0 / 3.0 * PI * r.powi(3));
}

/// The top outline of a plain box: two fillets meet at each corner over a sharp vertical
/// edge, in a mitre. Each corner's tools overlap by int_0^r (r - sqrt(r^2 - s^2))^2 ds.
#[test]
fn fillet_top_outline_of_a_box_mitres_the_corners() {
    let b = block("box", Vec3::ZERO, 40.0, 30.0, 20.0);
    let r = 2.0f64;
    let t = blend(&b, &of_face(&b, "box.top"), BlendKind::Fillet, r, "t").unwrap();
    valid(&t);
    // = int_0^r (r^2 - 2 r sqrt(r^2 - s^2) + r^2 - s^2) ds = 2 r^3 - pi r^3 / 2 - r^3 / 3
    let overlap = 2.0 * r.powi(3) - PI * r.powi(3) / 2.0 - r.powi(3) / 3.0;
    close(vol(&t), 24000.0 - (1.0 - PI / 4.0) * r * r * 140.0 + 4.0 * overlap);
}

#[test]
fn fillets_that_eat_the_face_between_them_make_a_full_round() {
    // A 4 mm strip with radius 2 on its top edges: the face between them is eaten whole, so
    // the top becomes a half cylinder, and the rounds across the ends mitre into it as on a
    // wider strip (the upright edges stay sharp): over each end, the quarter of a bicylinder
    // of radius 2 (16 r^3 / 3 / 4), the limit of the mitred result as the strip narrows to 2r.
    let b = block("bar", Vec3::ZERO, 30.0, 4.0, 10.0);
    let r = blend(&b, &of_face(&b, "bar.top"), BlendKind::Fillet, 2.0, "round").unwrap();
    valid(&r);
    let mitre_end = 4.0 * 8.0 / 3.0;
    close(vol(&r), 30.0 * 4.0 * 8.0 + PI * 2.0 * 26.0 + 2.0 * mitre_end);
    // No jump from a strip a hair wider, built the ordinary way.
    let wide = block("bar", Vec3::ZERO, 30.0, 4.002, 10.0);
    let rw = blend(&wide, &of_face(&wide, "bar.top"), BlendKind::Fillet, 2.0, "round").unwrap();
    assert!((vol(&rw) - vol(&r)).abs() < 30.0 * 0.002 * 10.0, "{} vs {}", vol(&rw), vol(&r));
    // A square post 2r across: the rounds of both directions touch at a single point at the
    // top. Not resolved yet: refused, never one direction's round passed off as both.
    let post = block("bar", Vec3::ZERO, 4.0, 4.0, 10.0);
    match blend(&post, &of_face(&post, "bar.top"), BlendKind::Fillet, 2.0, "round") {
        Ok(p) => close(vol(&p), 160.0 - 32.0 + 16.0 * 8.0 / 3.0 / 2.0),
        Err(e) => assert!(e.message.contains("zero thickness"), "{}", e.message),
    }
    // Only the long edges: a half cylinder end to end.
    let long: Vec<EdgeId> = [between(&b, "bar.top", "bar.side(+y)"), between(&b, "bar.top", "bar.side(-y)")].concat();
    let r = blend(&b, &long, BlendKind::Fillet, 2.0, "round").unwrap();
    valid(&r);
    close(vol(&r), 30.0 * 4.0 * 8.0 + PI * 2.0 * 30.0);
    // A little narrower: refused, not built as a wrong solid.
    let b = block("bar", Vec3::ZERO, 30.0, 3.9, 10.0);
    assert!(blend(&b, &of_face(&b, "bar.top"), BlendKind::Fillet, 2.0, "round").is_err());
}

/// Rounds that end on a crease between two curved faces: the tool runs on past the end only into
/// open space. An arm's long edges, rounded after its foot was: they end where the foot's rounds
/// begin, which flare out into the plate (the tool ran on through them into it).
#[test]
fn rounds_end_where_the_rounds_of_an_arms_foot_begin() {
    let plate = block("plate", Vec3::ZERO, 20.0, 6.0, 20.0);
    let arm = block("arm", v3(0.0, 33.0, -3.0), 6.0, 60.0, 6.0);
    let hook = boolean(&plate, &arm, BoolOp::Union).unwrap();
    let foot: Vec<EdgeId> = ["arm.side(+x)", "arm.side(-x)", "arm.top"].iter().flat_map(|f| between(&hook, "plate.side(+y)", f)).collect();
    assert_eq!(foot.len(), 3);
    let hook = blend(&hook, &foot, BlendKind::Fillet, 1.0, "root").unwrap();
    let top: Vec<EdgeId> = ["arm.side(+x)", "arm.side(-x)", "arm.side(+y)"].iter().flat_map(|f| between(&hook, "arm.top", f)).collect();
    assert_eq!(top.len(), 3);
    let r = blend(&hook, &top, BlendKind::Fillet, 1.0, "saddle").unwrap();
    valid(&r);
    // Two edges 59 mm long (from the foot's rounds to the tip) and one of 6 mm; at each of the
    // two corners at the tip both cut the integral of (1 - sqrt(1 - s^2))^2 over [0, 1].
    let corner = 1.0 - PI / 2.0 + 2.0 / 3.0;
    close(vol(&r), vol(&hook) - ((1.0 - PI / 4.0) * (2.0 * 59.0 + 6.0) - 2.0 * corner));
}

/// The outline of a mug's handle, rounded: its edges end on the mug, a crease with the handle's
/// rounded corner there (the tool ran on by the mug's own radius, right through it).
#[test]
fn rounds_of_a_handle_end_at_the_mug() {
    let mug = extrude(&Frame::WORLD, &Profile::circle(40.0, "side"), 90.0, &ExtrudeNames::new("mug")).unwrap();
    // 34 x 40 with corners of 8, 10 thick, standing along +y, half in the mug.
    let f = Frame { origin: v3(54.0, -5.0, 45.0), x: v3(0.0, 0.0, 1.0), y: v3(1.0, 0.0, 0.0), z: v3(0.0, 1.0, 0.0) };
    let handle = extrude(&f, &Profile::rounded_rect(40.0, 34.0, 8.0), 10.0, &ExtrudeNames::new("handle")).unwrap();
    let whole = boolean(&mug, &handle, BoolOp::Union).unwrap();
    let r = blend(&whole, &of_face(&whole, "handle.top"), BlendKind::Fillet, 1.0, "grip").unwrap();
    valid(&r);
    // Off the outline: two edges from the mug to the corners, one of 24 mm and two quarter turns;
    // onto the mug's side: 40 mm of the corner a ball of 1 mm leaves against it (0.129 mm^2, by
    // integration). What the rounds share where they end is within the margin.
    let cut = (1.0 - PI / 4.0) * (2.0 * (63.0 - 1575f64.sqrt()) + 24.0 + PI * 7.777);
    let want = 40.0 * 0.129 - cut;
    let got = vol(&r) - vol(&whole);
    assert!((got - want).abs() < 0.5, "{got} for {want}");
    let ((lo, hi), (lo0, hi0)) = (r.bounds().unwrap(), whole.bounds().unwrap());
    assert!(lo.distance(lo0) < 1e-6 && hi.distance(hi0) < 1e-6, "{lo:?} {hi:?}");
}

/// A flat top whose outline turns sharp corners beside a round wall (a disc with ears) and that
/// has a countersunk hole: the outline is bevelled as one, though the hole's wall leans, and the
/// hole's rim by itself, or not at all if it was not picked.
#[test]
fn an_outline_is_bevelled_round_a_countersunk_hole() {
    let cap = boolean(&disk("disc", Vec3::ZERO, 26.0, 8.0), &block("ears", Vec3::ZERO, 63.0, 20.0, 8.0), BoolOp::Union).unwrap();
    let holed = boolean(&cap, &disk("hole", v3(10.0, 0.0, -1.0), 1.7, 10.0), BoolOp::Subtract).unwrap();
    let on_top = |b: &Body| -> Vec<EdgeId> {
        (0..b.edges.len() as u32).map(EdgeId).filter(|e| [b.edges[e.ix()].start, b.edges[e.ix()].end].iter().all(|v| (b.vertices[v.ix()].point.z - 8.0).abs() < 1e-9)).collect()
    };
    let rim = |b: &Body| -> Vec<EdgeId> { on_top(b).into_iter().filter(|e| b.edges[e.ix()].start == b.edges[e.ix()].end).collect() };
    let sunk = blend(&holed, &rim(&holed), BlendKind::Chamfer, 1.45, "sink").unwrap();
    let (all, hole) = (on_top(&sunk), rim(&sunk));
    assert_eq!((all.len(), hole.len()), (9, 1));
    let outline: Vec<EdgeId> = all.iter().copied().filter(|e| !hole.contains(e)).collect();
    let cut = |b: &Body, es: &[EdgeId]| {
        let r = blend(b, es, BlendKind::Chamfer, 0.8, "soft").unwrap_or_else(|e| panic!("{e}"));
        valid(&r);
        (vol(b) - vol(&r), r.faces.len() - b.faces.len())
    };
    let (plain, plain_faces) = cut(&cap, &on_top(&cap));
    let (alone, _) = cut(&sunk, &hole);
    let (round_it, faces) = cut(&sunk, &outline);
    let (both, _) = cut(&sunk, &all);
    assert!((round_it - plain).abs() < 1e-6 && (both - plain - alone).abs() < 1e-6, "{plain} {alone} {round_it} {both}");
    // The hole's own walls stay whole.
    assert_eq!(faces, plain_faces);
}

/// A bar across a round body, off its middle: the crease between them turns back on itself at
/// both ends, where it goes over from one root of its equation to the other. Rounded all the way
/// round, inside (the bar added) and outside (the bar cut).
#[test]
fn a_crease_that_turns_back_is_rounded() {
    let body = disk("body", Vec3::ZERO, 40.0, 90.0);
    for (x, r) in [(46.0, 8.0), (40.0, 8.0), (44.0, 12.0)] {
        let f = Frame { origin: v3(x, -50.0, 45.0), x: v3(0.0, 0.0, 1.0), y: v3(1.0, 0.0, 0.0), z: v3(0.0, 1.0, 0.0) };
        let bar = extrude(&f, &Profile::circle(r, "side"), 100.0, &ExtrudeNames::new("bar")).unwrap();
        for op in [BoolOp::Union, BoolOp::Subtract] {
            let b = boolean(&body, &bar, op).unwrap();
            let es = between(&b, "body.side", "bar.side");
            // Along the crease, what a ball of radius 1 leaves in (or takes off) the corner between
            // the faces' tangent planes: tan(a / 2) - a / 2, `a` the angle between the normals.
            let mut want = 0.0;
            for &e in &es {
                let ed = &b.edges[e.ix()];
                let p = |k: usize| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * 0.5 * (1.0 - (PI * k as f64 / 2000.0).cos()));
                for k in 0..2000 {
                    let m = (p(k) + p(k + 1)) * 0.5;
                    let (n1, n2) = (v3(m.x, m.y, 0.0).normalized(), v3(m.x - x, 0.0, m.z - 45.0).normalized());
                    let c = n1.dot(n2) * if op == BoolOp::Union { 1.0 } else { -1.0 };
                    let a = c.clamp(-1.0, 1.0).acos();
                    want += ((a / 2.0).tan() - a / 2.0) * p(k).distance(p(k + 1));
                }
            }
            // The faces curve away from their tangent planes: the smaller the ball, the less.
            let off = |size: f64| {
                let out = blend(&b, &es, BlendKind::Fillet, size, "round").unwrap_or_else(|e| panic!("{x} {r} {op:?} {size}: {e}"));
                valid(&out);
                (vol(&out) - vol(&b)).abs() / (want * size * size) - 1.0
            };
            let (large, small) = (off(1.0), off(0.2));
            assert!(large.abs() < 0.3 && small.abs() < 0.05 && small.abs() < 0.5 * large.abs(), "{x} {r} {op:?}: {large} and {small}");
        }
    }
}

/// A hole beside a rim leaves less of the top than the blend is wide: it runs out into the hole,
/// and the part is the one the blend made first and the hole cut after it. Something standing
/// there is another matter: the blend would be cut off with a step, and is refused.
#[test]
fn a_blend_runs_out_into_a_hole_beside_it() {
    let b = block("b", Vec3::ZERO, 40.0, 30.0, 12.0);
    for (r, off, from) in [(2.0, 2.6, -1.0), (2.0, 1.5, -1.0), (2.0, 3.0, 4.0), (3.0, 3.4, -1.0)] {
        let hole = disk("h", v3(20.0 - off, 3.0, from), r, 20.0);
        let cut = boolean(&b, &hole, BoolOp::Subtract).unwrap();
        for kind in [BlendKind::Fillet, BlendKind::Chamfer] {
            for size in [1.0, 2.5] {
                let after = blend(&cut, &between(&cut, "b.top", "b.side(+x)"), kind, size, "round").unwrap_or_else(|e| panic!("{r} {off} {from} {kind:?} {size}: {e}"));
                valid(&after);
                let round = blend(&b, &between(&b, "b.top", "b.side(+x)"), kind, size, "round").unwrap();
                let first = boolean(&round, &hole, BoolOp::Subtract).unwrap();
                assert!((vol(&after) - vol(&first)).abs() < 1e-3, "{r} {off} {from} {kind:?} {size}: {} for {}", vol(&after), vol(&first));
            }
        }
    }
    let post = boolean(&b, &disk("h", v3(17.4, 3.0, 5.0), 2.0, 20.0), BoolOp::Union).unwrap();
    assert!(blend(&post, &between(&post, "b.top", "b.side(+x)"), BlendKind::Fillet, 2.5, "round").is_err());
}

/// A screw hole nearer the rim than two chamfers are wide, on a plate whose slots turn sharp
/// corners beside round walls: the two bevels meet in a ridge, as when the hole is countersunk
/// after the plate is chamfered.
#[test]
fn bevels_nearer_than_their_width_meet_in_a_ridge() {
    let plate = block("b", Vec3::ZERO, 40.0, 30.0, 3.0);
    let ring = boolean(&disk("g", v3(0.0, 0.0, -1.0), 10.0, 5.0), &disk("g", v3(0.0, 0.0, -2.0), 7.0, 7.0), BoolOp::Subtract).unwrap();
    let slots = boolean(&ring, &block("bar", v3(0.0, 0.0, -2.0), 30.0, 2.4, 7.0), BoolOp::Subtract).unwrap();
    let plate = boolean(&plate, &slots, BoolOp::Subtract).unwrap();
    let top = |b: &Body| -> Vec<EdgeId> {
        (0..b.edges.len()).map(|i| EdgeId(i as u32)).filter(|&e| b.edge_faces(e).iter().any(|f| b.faces[f.ix()].tag.to_string() == "b.top")).collect()
    };
    let chamfer = |b: &Body| blend(b, &top(b), BlendKind::Chamfer, 0.8, "soft").unwrap();
    for gap in [2.0, 1.5, 1.1, 0.5] {
        let at = v3(16.0, 13.3 - gap, -1.0);
        let hole = disk("s", at, 1.7, 5.0);
        let got = chamfer(&boolean(&plate, &hole, BoolOp::Subtract).unwrap());
        valid(&got);
        assert!(ploceus_kernel::validate::validate(&got).problems.is_empty());
        let ps = [(0.0, 2.2), (1.7, 2.2), (2.5, 3.0), (0.0, 3.0)].map(|(x, y)| ploceus_geom::v2(x, y));
        let segs = (0..4).map(|k| Seg::Line { a: ps[k], b: ps[(k + 1) % 4], role: format!("s{k}") }).collect();
        let cone = Profile { outer: ProfileLoop { segs }, holes: vec![] };
        let sink = revolve(&Frame::WORLD.offset(v3(at.x, at.y, 0.0)), &cone, 2.0 * PI, &RevolveNames::new("sink")).unwrap();
        let after = boolean(&boolean(&chamfer(&plate), &hole, BoolOp::Subtract).unwrap(), &sink, BoolOp::Subtract).unwrap();
        assert!((vol(&got) - vol(&after)).abs() < 2e-3, "{gap}: {} for {}", vol(&got), vol(&after));
    }
}
