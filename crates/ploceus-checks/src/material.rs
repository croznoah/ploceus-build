//! Materials ([`ploceus_parts::material`]), and what a part of one weighs as it is made.

pub use ploceus_parts::material::*;
use crate::PartModel;

/// The weight of a part standing in the design: a printed one with the walls and infill the
/// printer gives, anything else ([`mass_of`]) solid.
pub fn weight_of(part: &PartModel) -> Option<Weight> {
    let (grams, material) = mass_of(part)?;
    let at = part.mass_props()?.centroid;
    let solid = Weight { grams, at, material };
    if part.weighs.is_none()
        && let Some(c) = crate::infill::core_of(part)
        && let Some(v) = part.mass_props().map(|m| m.volume)
    {
        return Some(Weight { grams: grams * (1.0 - c.void_volume / v.max(1e-9)).clamp(0.0, 1.0), at, material });
    }
    if part.given || part.weighs.is_some() || !is_printed(part) {
        return Some(solid);
    }
    Some(crate::printing::shell_of(part).map_or(solid, |s| Weight { grams: grams * s.share, at: s.at, material }))
}
