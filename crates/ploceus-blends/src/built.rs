//! Tests of `ploceus-solids` on solids that take a blend or a loft.
#![allow(unused_imports)]

mod dump {
    use crate::capture::RunAgain;
    use crate::dump::*;
    use ploceus_geom::*;
    use crate::topo::*;
    use crate::{BlendKind, BoolOp, ExtrudeNames, MeshParams, Profile, blend, boolean, check, extrude, mass_props, tessellate};
    use ploceus_geom::v3;

    fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
        extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
    }

    /// Saved, loaded and saved again: the same text, a valid body, the same volume to the bit.
    fn round_trip(b: &Body) {
        let text = save(b);
        let back = load(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(save(&back), text);
        assert!(check(&back).is_valid(), "{:?}", check(&back).problems);
        assert_eq!(mass_props(&back).volume.to_bits(), mass_props(b).volume.to_bits());
        assert_eq!(tessellate(&back, &MeshParams::default()).triangles.len(), tessellate(b, &MeshParams::default()).triangles.len());
    }

    #[test]
    fn planes_cylinders_tori_and_sections_round_trip() {
        let a = block("a", v3(0.0, 0.0, 0.0), 30.0, 20.0, 10.0);
        let pin = extrude(&Frame::WORLD.offset(v3(4.0, 0.0, -5.0)), &Profile::circle(4.0, "side"), 30.0, &ExtrudeNames::new("pin")).unwrap();
        let cut = boolean(&a, &pin, BoolOp::Subtract).unwrap();
        let edges: Vec<_> = (0..cut.edges.len() as u32).map(crate::EdgeId).filter(|&e| crate::edge_is_sharp_outside(&cut, e)).take(4).collect();
        let round = blend(&cut, &edges, BlendKind::Fillet, 1.5, "round").unwrap();
        round_trip(&a);
        round_trip(&cut);
        round_trip(&round);
    }

    #[test]
    fn splines_round_trip() {
        let a = block("a", v3(0.0, 0.0, 0.0), 30.0, 20.0, 10.0);
        let pin = extrude(&Frame::WORLD.offset(v3(4.0, 0.0, -5.0)), &Profile::circle(4.0, "side"), 30.0, &ExtrudeNames::new("pin")).unwrap();
        round_trip(&crate::as_splines(&boolean(&a, &pin, BoolOp::Union).unwrap(), true));
    }

    #[test]
    fn a_failed_blend_is_kept_and_fails_the_same_from_its_dump() {
        let a = block("a", v3(0.0, 0.0, 0.0), 10.0, 10.0, 5.0);
        let edges: Vec<_> = (0..a.edges.len() as u32).map(crate::EdgeId).collect();
        crate::capture::start();
        let r = blend(&a, &edges, BlendKind::Fillet, 30.0, "too_big");
        let kept = crate::capture::stop();
        assert!(r.is_err());
        let f = kept.iter().find(|f| f.call.feature() == Some("too_big")).expect("the failed blend is kept");
        assert_eq!(f.call.name(), "blend_sized");
        assert!(f.call.rust().starts_with("blend_sized(&b, &[EdgeId(0), "), "{}", f.call.rust());
        let back: Vec<Body> = f.operands.iter().map(|b| load(&save(b)).unwrap()).collect();
        assert_eq!(f.call.replay(&back).map(|e| e.message), Some(f.error.message.clone()));
    }

    #[test]
    fn a_damaged_file_is_an_error_not_a_panic() {
        let text = save(&block("a", v3(0.0, 0.0, 0.0), 10.0, 10.0, 10.0));
        assert!(load(&text.replace("ploceus-brep 1", "ploceus-brep 2")).is_err());
        assert!(load(&text[..text.len() / 2]).is_err());
        // An index past the end.
        let k = text.find("\nfaces ").unwrap() + 1;
        let first = k + text[k..].find('\n').unwrap() + 1;
        let sp = first + text[first..].find(' ').unwrap();
        let bad = format!("{}99{}", &text[..first], &text[sp..]);
        assert!(load(&bad).unwrap_err().contains("surface 99 out of range"), "{:?}", load(&bad).err());
    }
}

mod ruling {
    use crate::ruling::*;
    use ploceus_geom::*;
    use crate::topo::*;
    use ploceus_geom::{Frame, v3};

    /// A ruled surface from a circle of radius 15 round (0, 0, 0) to the line y = 15 at z = 5:
    /// the plane y = 15 touches it along the ruling from (0, 15, 0) to (0, 15, 5).
    #[test]
    fn plane_touching_a_ruled_loft_along_a_ruling() {
        let sections = vec![
            (crate::profile::Profile::circle(15.0, "side"), Frame::WORLD),
            (crate::profile::Profile::rect(20.0, 30.0), Frame::WORLD.offset(v3(0.0, 0.0, 5.0))),
        ];
        let b = crate::sweep::loft(&sections, false, &crate::sweep::SweepNames::new("b")).unwrap();
        let plane = Surface::Plane { frame: Frame::from_normal(v3(0.0, 15.0, 0.0), v3(0.0, 1.0, 0.0)) };
        let mut found = Vec::new();
        for f in 0..b.faces.len() {
            if let Surface::Spline(sp) = b.surface_of(crate::topo::FaceId(f as u32)) {
                let (u0, u1) = sp.domain_u();
                found.extend(tangent_rulings(&plane, sp, u0, u1));
            }
        }
        assert_eq!(found.len(), 1, "{found:?}");
        let (p0, p1) = found[0];
        let (lo, hi) = if p0.z < p1.z { (p0, p1) } else { (p1, p0) };
        assert!(lo.distance(v3(0.0, 15.0, 0.0)) < 1e-6 && hi.distance(v3(0.0, 15.0, 5.0)) < 1e-6, "{lo:?} {hi:?}");
        // A plane cutting through the loft is not a tangent contact.
        let cut = Surface::Plane { frame: Frame::from_normal(v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 0.0)) };
        for f in 0..b.faces.len() {
            if let Surface::Spline(sp) = b.surface_of(crate::topo::FaceId(f as u32)) {
                let (u0, u1) = sp.domain_u();
                assert!(tangent_rulings(&cut, sp, u0, u1).is_empty());
            }
        }
    }
}
