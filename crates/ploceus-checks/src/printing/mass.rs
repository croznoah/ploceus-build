//! How much a part weighs as printed, and how much filament it takes (no print time: that
//! needs a slicer).
//!
//! A printed part is a skin over a sparse inside: `walls` lines of the nozzle round its sides,
//! about four layers on its tops and bottoms (faces within 45 degrees of level, lying the way
//! it prints), and `infill` of what is left. The skin is its area times its thickness, at most
//! the whole part (a thin part prints solid).

/// What the estimate assumes (`printer { infill: 15, walls: 2, filament: 1.75 mm }`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recipe {
    /// Fraction of the inside filled, 0..1.
    pub infill: f64,
    /// Lines round the sides.
    pub walls: f64,
    /// Layers on tops and bottoms.
    pub skins: f64,
    /// Filament diameter, mm.
    pub filament: f64,
}

impl Default for Recipe {
    fn default() -> Recipe {
        Recipe { infill: 1.0, walls: 2.0, skins: 4.0, filament: 1.75 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// mm³ of plastic as printed.
    pub volume: f64,
    /// g, solid.
    pub solid: f64,
    /// g, as printed.
    pub printed: f64,
    /// m of filament.
    pub length: f64,
}

/// How wide a printed line is: about an eighth more than the nozzle, mm.
pub fn line(nozzle: f64) -> f64 {
    1.125 * nozzle
}

/// The estimate for a part of `volume` mm³ with `flat` mm² of tops and bottoms and `sides` mm²
/// of other faces, printed with `nozzle` and `layer`, of a material of `density` g/cm³.
pub fn estimate(volume: f64, flat: f64, sides: f64, nozzle: f64, layer: f64, density: f64, r: &Recipe) -> Estimate {
    let line = line(nozzle);
    let skin = (sides * r.walls * line + flat * r.skins * layer).min(volume);
    let printed = skin + r.infill.clamp(0.0, 1.0) * (volume - skin).max(0.0);
    let section = std::f64::consts::PI * (r.filament / 2.0).powi(2);
    Estimate { volume: printed, solid: volume * density / 1000.0, printed: printed * density / 1000.0, length: printed / section / 1000.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_by_hand() {
        // A 20 mm PLA cube: 8000 mm³, tops and bottoms 800 mm², sides 1600 mm².
        let e = estimate(8000.0, 800.0, 1600.0, 0.4, 0.2, 1.24, &Recipe { infill: 0.15, ..Recipe::default() });
        let skin = 1600.0 * 2.0 * 0.45 + 800.0 * 4.0 * 0.2; // 1440 + 640
        let v = skin + 0.15 * (8000.0 - skin);
        assert!((e.volume - v).abs() < 1e-9);
        assert!((e.solid - 9.92).abs() < 1e-9);
        assert!((e.printed - v * 1.24 / 1000.0).abs() < 1e-12);
        let len = v / (std::f64::consts::PI * 0.875 * 0.875) / 1000.0;
        assert!((e.length - len).abs() < 1e-12);
        // Full infill, as long as nothing else is said, prints the solid part.
        let full = estimate(8000.0, 800.0, 1600.0, 0.4, 0.2, 1.24, &Recipe::default());
        assert!((full.printed - full.solid).abs() < 1e-9);
        // A thin plate is all skin: never more than solid.
        let thin = estimate(100.0, 200.0, 40.0, 0.4, 0.2, 1.24, &Recipe { infill: 0.15, ..Recipe::default() });
        assert!((thin.printed - thin.solid).abs() < 1e-9);
    }
}
