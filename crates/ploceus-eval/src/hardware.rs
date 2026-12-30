//! Bought things ([`ploceus_checks::hardware`]), and the bodies they are drawn and weighed as: each
//! is built from a small design of its own.

pub use ploceus_checks::hardware::*;
use crate::Model;
use ploceus_geom::Vec3;
use ploceus_kernel::Body;

/// The bought things as solids where they go, each with the part it is in, to draw them: those
/// the catalogue can build.
pub fn drawn(model: &Model) -> Vec<(String, Body)> {
    let sets = model.hardware.iter().flat_map(|l| l.design.as_ref().map(|d| (d, &l.placed)).into_iter().chain(l.nuts.as_ref().map(|n| (&n.0, &n.1)))).filter(|s| !s.1.is_empty());
    sets.flat_map(|(design, places)| {
        let own = crate::evaluate(design);
        let bodies: Vec<Body> = own.parts.into_iter().filter_map(|p| p.body).collect();
        places.iter().flat_map(|(part, f)| bodies.iter().map(|b| (part.clone(), b.placed(f))).collect::<Vec<_>>()).collect::<Vec<_>>()
    })
    .collect()
}

/// What the bought things weigh, and where, by the part each is in: from the solids that draw
/// them. One that is drawn as a part weighs as that.
pub fn weighed(model: &Model) -> Vec<(String, crate::material::Weight)> {
    let mut out = Vec::new();
    for l in model.hardware.iter().filter(|l| l.part.is_none()) {
        let sets = l.design.as_ref().map(|d| (d, &l.placed, density(&l.kind))).into_iter().chain(l.nuts.as_ref().map(|n| (&n.0, &n.1, 7.85)));
        for (design, places, rho) in sets.filter(|s| !s.1.is_empty()) {
            let own: Vec<(f64, Vec3)> = crate::evaluate(design).parts.iter().filter_map(|p| p.mass_props()).map(|m| (m.volume, m.centroid)).collect();
            for (part, f) in places {
                out.extend(own.iter().map(|(v, c)| (part.clone(), crate::material::Weight { grams: v / 1000.0 * rho, at: f.to_world(*c), material: "bought" })));
            }
        }
    }
    out
}
