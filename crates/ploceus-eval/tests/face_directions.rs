//! `top` and `bottom` follow the way a feature grows, not the world, and every problem about a
//! face says which way that face points (TODO 5.2).

use ploceus_eval::{Model, digest, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

#[test]
fn top_is_the_end_a_feature_grew_to() {
    // An arm out of the +y side: its top faces +y; a bar laid along +x: its top faces +x; a
    // peg on the arm's top grows along +y too.
    let src = "part p material PLA {\n  body = box(40, 30, h: 10)\n  arm = add box(10, 8, h: 20) on body.side(+y)\n  peg = add cylinder(d: 4, h: 6) on arm.top\n  bar = add box(5, 5, h: 30) at {x: 20, y: 0, z: 5} along +x\n  pin = add cylinder(d: 2, h: 3) on bar.top\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let f = |n: &str| m.parts[0].features.iter().find(|f| f.name == n).unwrap().clone();
    // The peg sits beyond the arm's +y end (y 15 + 20 = 35 to 41), not above it.
    let (lo, hi) = f("peg").extent.unwrap();
    assert!((lo.y - 35.0).abs() < 1e-9 && (hi.y - 41.0).abs() < 1e-9, "{lo:?} {hi:?}");
    let (lo, _) = f("pin").extent.unwrap();
    assert!((lo.x - 50.0).abs() < 1e-9, "{lo:?}");
    // The digest says which way such a face points.
    let d = digest(&m, src, "t.weave");
    assert!(d.contains("on arm.top (facing +y)") && d.contains("on bar.top (facing +x)"), "{d}");
}

#[test]
fn problems_name_the_way_a_face_points() {
    let src = "part p material PLA {\n  body = box(40, 30, h: 10)\n  arm = add box(10, 8, h: 20) on body.side(+y)\n  miss = cut hole(d: 2, depth: 3) on arm.top at {x: 50}\n  nub = add cylinder(d: 3, h: 2) on arm.topp\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    // A misspelt face: the face offered says which way it points.
    assert!(r.contains("did you mean `arm.top`? Its faces: side(-z), side(-x), side(+z), side(+x), top (faces +y) (`arm.top` faces +y)"), "{r}");
    // A cut that misses: the face it was placed on, and which way that is.
    assert!(r.contains("`miss` does not change the part (placed on `arm.top`, which faces +y)"), "{r}");
}

#[test]
fn a_face_named_in_a_message_gets_its_direction() {
    // A load on a face that a later cut removed: the message names `p.b.top`, which faced +x.
    let src = "part p material PLA {\n  a = box(20, 20, h: 10)\n  b = add box(10, 10, h: 5) on a.side(+x)\n  c = cut box(30, 30, h: 2) on b.top\n}\nload 5 N on p.b.top toward -z\nfixed p.a.bottom\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("`p.b.top` faces +x"), "{r}");
    // A face whose name says it already is left alone.
    let src = "part p material PLA {\n  a = box(20, 20, h: 10)\n}\nload 5 N on p.a.side(+x) toward -x\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("W0640") && !r.contains("faces +x)"), "{r}");
}
