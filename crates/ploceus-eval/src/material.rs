//! Materials a part can be made of, with their densities, for mass.
//!
//! Densities are typical handbook values for the bulk material (g/cm³). A printed part with
//! infill below 100 % weighs less: the mass here is the solid part's.

use crate::PartModel;

pub struct Material {
    /// Plain name, as printed on a drawing.
    pub name: &'static str,
    /// g/cm³
    pub density: f64,
    /// Spellings a design may use (compared without case, spaces, `-`, `_` or `+`).
    pub aliases: &'static [&'static str],
    /// More spellings, besides the printed-material table's own.
    pub more: &'static [&'static str],
    /// Its row in the printed-material table (`ploceus_sim::material`), for a material printed
    /// parts are made of: strength along and across the layers, S-N curve, creep. This is the
    /// one table: the density above is that row's.
    pub printed: Option<&'static ploceus_sim::material::PrintedMaterial>,
}

/// Spellings this crate accepts for printed materials beyond the table's own.
const MORE: &[(&str, &[&str])] = &[("TPU", &["flex", "tpe"])];

/// Materials that are not in the printed-material table (no layer data): their density only.
const OTHERS: &[(&str, f64, &[&str])] = &[
    ("HIPS", 1.04, &["hips"]),
    ("Polycarbonate", 1.20, &["pc", "polycarbonate"]),
    ("Polypropylene", 0.90, &["pp", "polypropylene"]),
    ("HDPE", 0.95, &["hdpe", "pe", "polyethylene"]),
    ("Acetal (POM)", 1.41, &["pom", "acetal", "delrin"]),
    ("PEEK", 1.30, &["peek"]),
    ("Acrylic (PMMA)", 1.18, &["acrylic", "pmma", "perspex", "plexiglass"]),
    ("Photopolymer resin", 1.15, &["resin", "sla", "photopolymer", "standardresin"]),
    ("Aluminium 6061", 2.70, &["aluminium", "aluminum", "al", "al6061", "aluminium6061", "aluminum6061", "alu", "6061"]),
    ("Aluminium 7075", 2.81, &["al7075", "aluminium7075", "aluminum7075", "7075"]),
    ("Steel", 7.85, &["steel", "mildsteel", "carbonsteel", "s235", "s355", "1018", "1045"]),
    ("Stainless 304", 8.00, &["stainless", "stainlesssteel", "ss", "ss304", "304", "stainless304", "inox"]),
    ("Stainless 316", 8.00, &["ss316", "316", "stainless316"]),
    ("Brass", 8.50, &["brass", "c360"]),
    ("Copper", 8.96, &["copper", "cu"]),
    ("Titanium Ti-6Al-4V", 4.43, &["titanium", "ti", "ti64", "ti6al4v"]),
    ("Birch plywood", 0.68, &["plywood", "ply", "birchplywood"]),
    ("MDF", 0.75, &["mdf"]),
    ("Pine", 0.50, &["wood", "pine", "softwood"]),
];

/// Every material: the printed-material table's rows first (in its order), then the others.
pub static MATERIALS: std::sync::LazyLock<Vec<Material>> = std::sync::LazyLock::new(|| {
    let mut v: Vec<Material> = ploceus_sim::material::MATERIALS
        .iter()
        .map(|m| Material { name: m.name, density: m.density, aliases: m.aliases, more: MORE.iter().find(|(n, _)| *n == m.name).map_or(&[], |x| x.1), printed: Some(m) })
        .collect();
    v.extend(OTHERS.iter().map(|&(name, density, aliases)| Material { name, density, aliases, more: &[], printed: None }));
    v
});

fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '+').map(|c| c.to_ascii_lowercase()).collect::<String>().replace('+', "plus")
}

/// The material a name stands for, if it is one we know.
pub fn lookup(name: &str) -> Option<&'static Material> {
    let k = key(name);
    MATERIALS.iter().find(|m| key(m.name) == k || m.aliases.iter().chain(m.more).any(|a| key(a) == k))
}

/// The material used for mass when a part names none.
pub const ASSUMED: &str = "PLA (assumed)";

/// Mass of a part in grams, from its body's exact volume, and the material's plain name.
/// A part that names no material is taken as PLA and labelled "PLA (assumed)"; a material we
/// do not know, or a part that did not build, gives `None`.
pub fn mass_of(part: &PartModel) -> Option<(f64, &'static str)> {
    let volume = part.mass_props()?.volume; // mm³
    let (m, name) = match &part.material {
        Some(n) => {
            let m = lookup(n)?;
            (m, m.name)
        }
        None => (lookup("PLA")?, ASSUMED),
    };
    Some((volume * m.density / 1000.0, name))
}

/// What a part weighs, as the simulations take it.
#[derive(Clone, Copy, Debug)]
pub struct Weight {
    pub grams: f64,
    /// Its centre of mass, in the world: a printed part's walls weigh more than its infill.
    pub at: ploceus_geom::Vec3,
    pub material: &'static str,
}

/// The weight of a part standing in the design: a printed one with the walls and infill the
/// printer gives, anything else ([`mass_of`]) solid.
pub fn weight_of(part: &PartModel) -> Option<Weight> {
    let (grams, material) = mass_of(part)?;
    let at = part.mass_props()?.centroid;
    let solid = Weight { grams, at, material };
    let row = lookup(if material == ASSUMED { "PLA" } else { material })?;
    if part.reference || row.printed.is_none() || crate::infill::has_core(part) {
        return Some(solid);
    }
    Some(crate::printing::shell_of(part).map_or(solid, |s| Weight { grams: grams * s.share, at: s.at, material }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_a_pla_cube() {
        assert_eq!(lookup("petg").unwrap().name, "PETG");
        assert_eq!(lookup("Aluminum").unwrap().name, "Aluminium 6061");
        assert_eq!(lookup("PLA+").unwrap().name, "PLA");
        assert!(lookup("unobtainium").is_none());
        let m = crate::evaluate("part cube material PLA {\n  b = box(10, 10, h: 10)\n}\n");
        let (g, name) = mass_of(&m.parts[0]).unwrap();
        assert!((g - 1.24).abs() < 1e-9, "{g}");
        assert_eq!(name, "PLA");
        let m = crate::evaluate("part cube {\n  b = box(10, 10, h: 10)\n}\n");
        assert_eq!(mass_of(&m.parts[0]).unwrap().1, ASSUMED);
        let m = crate::evaluate("part cube material unobtainium {\n  b = box(10, 10, h: 10)\n}\n");
        assert!(mass_of(&m.parts[0]).is_none());
    }
}
