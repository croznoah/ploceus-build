//! STEP and 3MF export: the structure of what is written (closed loops, every edge used
//! twice in opposite directions, the right entities for each surface and curve).
//!
//! These check the files' structure; `agent-eval/tools/export_oracle.py` checks them against
//! a real CAD kernel. Set PLOCEUS_EXPORT_DIR to also write each body here as `<name>.step` with
//! its exact volume in `<name>.vol`, then run the oracle on that directory.

use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::step::{StepPart, step_string};
use ploceus_kernel::threemf::{ThreeMfPart, model_xml, write_3mf};
use ploceus_kernel::*;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}
fn cyl(name: &str, frame: Frame, r: f64, h: f64) -> Body {
    extrude(&frame, &Profile::circle(r, "side"), h, &ExtrudeNames::new(name)).unwrap()
}

/// Entities by id: (type, the #references in order, the last logical .T./.F.).
struct Parsed {
    ents: HashMap<usize, (String, Vec<usize>, Option<bool>)>,
}

impl Parsed {
    fn new(s: &str) -> Parsed {
        assert!(s.starts_with("ISO-10303-21;") && s.trim_end().ends_with("END-ISO-10303-21;"));
        let mut ents = HashMap::new();
        for line in s.lines().filter(|l| l.starts_with('#')) {
            let (id, rest) = line.split_once(" = ").unwrap();
            let id: usize = id[1..].parse().unwrap();
            assert!(rest.ends_with(';'), "{line}");
            let ty: String = rest.chars().take_while(|c| c.is_ascii_uppercase() || *c == '_' || c.is_ascii_digit()).collect();
            let mut refs = Vec::new();
            let mut it = rest.char_indices().peekable();
            while let Some((i, c)) = it.next() {
                if c == '#' {
                    let n: String = rest[i + 1..].chars().take_while(char::is_ascii_digit).collect();
                    refs.push(n.parse().unwrap());
                }
            }
            let logical = rest.rfind(".T.").max(rest.rfind(".F.")).map(|i| &rest[i..i + 3] == ".T.");
            assert!(ents.insert(id, (ty, refs, logical)).is_none());
        }
        // Every reference resolves.
        for (ty, refs, _) in ents.values() {
            for r in refs {
                assert!(ents.contains_key(r), "{ty} refers to missing #{r}");
            }
        }
        Parsed { ents }
    }
    fn count(&self, ty: &str) -> usize {
        self.ents.values().filter(|e| e.0 == ty).count()
    }
    fn ids(&self, ty: &str) -> Vec<usize> {
        let mut v: Vec<usize> = self.ents.iter().filter(|(_, e)| e.0 == ty).map(|(&i, _)| i).collect();
        v.sort();
        v
    }
    /// Start and end vertex of an oriented edge.
    fn ends(&self, oe: usize) -> (usize, usize) {
        let (ty, refs, fwd) = &self.ents[&oe];
        assert_eq!(ty, "ORIENTED_EDGE");
        let ec = &self.ents[&refs[0]];
        assert_eq!(ec.0, "EDGE_CURVE");
        let (a, b) = (ec.1[0], ec.1[1]);
        if fwd.unwrap() { (a, b) } else { (b, a) }
    }
    /// Loops close, and each edge is used exactly twice, once each way.
    fn check_topology(&self) {
        for l in self.ids("EDGE_LOOP") {
            let oes = &self.ents[&l].1;
            for k in 0..oes.len() {
                let (_, end) = self.ends(oes[k]);
                let (start, _) = self.ends(oes[(k + 1) % oes.len()]);
                assert_eq!(end, start, "loop #{l} is not closed");
            }
        }
        let mut uses: HashMap<usize, Vec<bool>> = HashMap::new();
        for oe in self.ids("ORIENTED_EDGE") {
            let (_, refs, fwd) = &self.ents[&oe];
            uses.entry(refs[0]).or_default().push(fwd.unwrap());
        }
        for ec in self.ids("EDGE_CURVE") {
            let u = uses.get(&ec).cloned().unwrap_or_default();
            assert!(u.len() == 2 && u[0] != u[1], "edge #{ec} used {u:?}");
        }
    }
}

fn export(name: &str, body: &Body) -> Parsed {
    let s = step_string("test", &[StepPart { name, body, colour: Some([0.4, 0.5, 0.8]) }]);
    if let Ok(dir) = std::env::var("PLOCEUS_EXPORT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(format!("{dir}/{name}.step"), &s).unwrap();
        std::fs::write(format!("{dir}/{name}.vol"), format!("{}", mass_props(body).volume)).unwrap();
    }
    let p = Parsed::new(&s);
    p.check_topology();
    assert_eq!(p.count("CLOSED_SHELL"), body.shells.len());
    p
}

#[test]
fn box_is_six_planes() {
    let p = export("box", &block("b", Vec3::ZERO, 20.0, 10.0, 5.0));
    for (ty, n) in [
        ("MANIFOLD_SOLID_BREP", 1),
        ("ADVANCED_FACE", 6),
        ("PLANE", 6),
        ("EDGE_LOOP", 6),
        ("EDGE_CURVE", 12),
        ("LINE", 12),
        ("ORIENTED_EDGE", 24),
        ("VERTEX_POINT", 8),
        ("PRODUCT", 1),
        ("STYLED_ITEM", 1),
    ] {
        assert_eq!(p.count(ty), n, "{ty}");
    }
}

#[test]
fn plate_with_a_hole_has_a_cylinder_and_an_inner_loop() {
    let plate = block("p", Vec3::ZERO, 30.0, 20.0, 4.0);
    let hole = cyl("h", Frame::WORLD.offset(v3(0.0, 0.0, -1.0)), 3.0, 6.0);
    let b = boolean(&plate, &hole, BoolOp::Subtract).unwrap();
    let p = export("plate_hole", &b);
    assert_eq!(p.count("CYLINDRICAL_SURFACE"), 1);
    assert!(p.count("CIRCLE") >= 2);
    // Top and bottom have two bounds each (outside and the hole).
    let faces_with_two = p.ids("ADVANCED_FACE").iter().filter(|f| p.ents[f].1.len() == 3).count();
    assert_eq!(faces_with_two, 2);
    // The bore's face uses its seam twice.
    assert_eq!(p.count("ADVANCED_FACE"), 7);
}

#[test]
fn whole_torus_gets_seams() {
    let c = Profile { outer: circle_loop(v2(10.0, 0.0), 2.0, "tube"), holes: vec![] };
    let b = revolve(&Frame::WORLD, &c, TAU, &RevolveNames::new("o")).unwrap();
    let p = export("torus", &b);
    assert_eq!(p.count("TOROIDAL_SURFACE"), 1);
    assert_eq!(p.count("ADVANCED_FACE"), b.faces.len());
    assert!(p.count("EDGE_CURVE") >= 2);
}

#[test]
fn ball_and_drilled_ball() {
    let r = 8.0;
    let segs = vec![
        Seg::Arc { c: v2(0.0, 0.0), r, a0: -PI / 2.0, sweep: PI, role: "ball".into() },
        Seg::Line { a: v2(0.0, r), b: v2(0.0, -r), role: "axis".into() },
    ];
    let ball = revolve(&Frame::WORLD, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, TAU, &RevolveNames::new("b")).unwrap();
    let p = export("ball", &ball);
    assert!(p.count("SPHERICAL_SURFACE") >= 1);
    // Off-centre cross hole: section curves where the cylinder meets the sphere.
    let side = cyl("s", Frame::new(v3(-10.0, 0.0, 3.0), Vec3::X, Vec3::Y), 1.5, 20.0);
    let drilled = boolean(&ball, &side, BoolOp::Subtract).unwrap();
    let p = export("ball_drilled", &drilled);
    assert!(p.count("SPHERICAL_SURFACE") >= 1 && p.count("CYLINDRICAL_SURFACE") >= 1);
    assert!(p.count("B_SPLINE_CURVE_WITH_KNOTS") >= 2);
}

#[test]
fn cross_drilled_shaft_has_fitted_section_curves() {
    let shaft = cyl("shaft", Frame::WORLD, 10.0, 40.0);
    let drill = cyl("drill", Frame::from_normal(v3(-15.0, 0.0, 20.0), Vec3::X), 3.0, 30.0);
    let b = boolean(&shaft, &drill, BoolOp::Subtract).unwrap();
    let p = export("cross_drilled", &b);
    assert!(p.count("B_SPLINE_CURVE_WITH_KNOTS") >= 2);
    // Equal cylinders crossing: loops that touch themselves are split.
    let a = cyl("a", Frame::WORLD, 5.0, 40.0);
    let c = cyl("c", Frame::from_normal(v3(-20.0, 0.0, 20.0), Vec3::X), 5.0, 40.0);
    export("steinmetz_cross", &boolean(&a, &c, BoolOp::Union).unwrap());
}

#[test]
fn cone_with_negative_half_angle() {
    // A countersink-like cone opening downward, and one opening upward.
    let poly = |pts: &[(f64, f64)]| {
        let n = pts.len();
        let segs = (0..n)
            .map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % n].0, pts[(i + 1) % n].1), role: format!("s{i}") })
            .collect();
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    };
    let up = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (6.0, 0.0), (3.0, 5.0), (0.0, 5.0)]), TAU, &RevolveNames::new("u")).unwrap();
    let down = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (3.0, 0.0), (6.0, 5.0), (0.0, 5.0)]), TAU, &RevolveNames::new("d")).unwrap();
    for (name, b) in [("cone_up", up), ("cone_down", down)] {
        let p = export(name, &b);
        assert_eq!(p.count("CONICAL_SURFACE"), 1);
        // STEP wants a positive semi-angle and radius.
        let s = step_string("test", &[StepPart { name, body: &b, colour: None }]);
        let line = s.lines().find(|l| l.contains("CONICAL_SURFACE(")).unwrap();
        let nums: Vec<f64> = line.trim_end_matches(");").rsplit(',').take(2).map(|x| x.parse().unwrap()).collect();
        assert!(nums[0] > 0.0 && nums[0] < PI / 2.0 && nums[1] >= 0.0, "{line}");
    }
}

#[test]
fn sealed_hollow_is_a_void() {
    let outer = block("o", Vec3::ZERO, 20.0, 20.0, 20.0);
    let inner = block("i", v3(0.0, 0.0, 5.0), 10.0, 10.0, 10.0);
    let b = boolean(&outer, &inner, BoolOp::Subtract).unwrap();
    assert_eq!(b.shells.len(), 2);
    let p = export("void", &b);
    assert_eq!(p.count("BREP_WITH_VOIDS"), 1);
    assert_eq!(p.count("ORIENTED_CLOSED_SHELL"), 1);
    assert_eq!(p.count("MANIFOLD_SOLID_BREP"), 0);
}

#[test]
fn several_parts_make_an_assembly() {
    let a = block("a", Vec3::ZERO, 10.0, 10.0, 10.0);
    let b = block("b", v3(20.0, 0.0, 0.0), 10.0, 10.0, 10.0);
    let s = step_string("test", &[
        StepPart { name: "base", body: &a, colour: None },
        StepPart { name: "lid's", body: &b, colour: None },
    ]);
    let p = Parsed::new(&s);
    p.check_topology();
    assert_eq!(p.count("PRODUCT"), 3);
    assert_eq!(p.count("NEXT_ASSEMBLY_USAGE_OCCURRENCE"), 2);
    assert_eq!(p.count("MANIFOLD_SOLID_BREP"), 2);
    assert!(s.contains("PRODUCT('lid''s','lid''s'"));
}

#[test]
fn three_mf_package() {
    let b = block("b", Vec3::ZERO, 20.0, 10.0, 5.0);
    let mesh = tessellate(&b, &MeshParams::default());
    let parts = [ThreeMfPart { name: "box", mesh: &mesh, colour: [0.36, 0.55, 0.8] }];
    let xml = model_xml(&parts);
    assert!(xml.contains("unit=\"millimeter\"") && xml.contains("name=\"box\"") && xml.contains("displaycolor=\"#5C8CCCFF\""));
    assert_eq!(xml.matches("<triangle ").count(), mesh.triangles.len());
    let mut zip = Vec::new();
    write_3mf(&parts, &mut zip).unwrap();
    assert_eq!(&zip[..4], b"PK\x03\x04");
    let end = zip.len() - 22;
    assert_eq!(&zip[end..end + 4], b"PK\x05\x06");
    assert_eq!(u16::from_le_bytes([zip[end + 10], zip[end + 11]]), 3);
    for name in ["[Content_Types].xml", "_rels/.rels", "3D/3dmodel.model"] {
        assert!(zip.windows(name.len()).any(|w| w == name.as_bytes()), "{name}");
    }
}

fn round_bar(f: &Frame, r: f64, h: f64, name: &str) -> Body {
    extrude(f, &Profile { outer: circle_loop(v2(0.0, 0.0), r, "side"), holes: vec![] }, h, &ExtrudeNames::new(name)).unwrap()
}

/// A hole across a bar and pins leaning out of it: two curved faces meeting at a sharp corner,
/// whose triangles, each a sag off its own surface, passed through each other by hundredths of a
/// millimetre. The mesh written out is made finer there until they do not.
#[test]
fn a_mesh_to_write_has_no_triangles_through_each_other() {
    let bar = round_bar(&Frame::WORLD, 4.0, 10.0, "bar");
    let mut needed = 0;
    // (The largest nearly as wide as the bar: its hole's edge runs along the bar's sides.)
    for k in 0..12 {
        let r = if k < 8 { 1.0 + 0.25 * k as f64 } else { 3.6 + 0.1 * (k - 8) as f64 };
        let across = Frame::new(v3(-10.0, 0.0, 3.0), v3(1.0, 0.0, 0.1 * (k % 3) as f64), v3(0.0, 1.0, 0.0));
        let b = boolean(&bar, &round_bar(&across, r, 24.0, "hole"), if k % 8 < 6 { BoolOp::Subtract } else { BoolOp::Union }).unwrap();
        for (tol, max_angle) in [(0.01, 0.2), (0.02, 0.3), (0.05, 0.5), (0.1, 0.5)] {
            let p = MeshParams { chord_tol: tol, max_angle };
            needed += usize::from(!validate_mesh(&tessellate(&b, &p), Some(&b)).is_valid());
            let v = validate_mesh(&tessellate_clean(&b, &p), Some(&b));
            assert!(v.is_valid(), "hole {r} at {tol}: {:?}", v.problems);
        }
    }
    assert!(needed > 0, "no mesh here crosses itself before it is made finer: the test shows nothing");
}
