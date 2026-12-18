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
}

pub const MATERIALS: &[Material] = &[
    Material { name: "PLA", density: 1.24, aliases: &["pla", "plaplus", "pla+"] },
    Material { name: "PETG", density: 1.27, aliases: &["petg", "pet"] },
    Material { name: "ABS", density: 1.04, aliases: &["abs"] },
    Material { name: "ASA", density: 1.07, aliases: &["asa"] },
    Material { name: "HIPS", density: 1.04, aliases: &["hips"] },
    Material { name: "TPU", density: 1.21, aliases: &["tpu", "flex", "tpe"] },
    Material { name: "Nylon PA12", density: 1.01, aliases: &["pa12", "nylon12", "nylon"] },
    Material { name: "Nylon PA6", density: 1.14, aliases: &["pa6", "pa", "nylon6", "pa66", "nylon66"] },
    Material { name: "Polycarbonate", density: 1.20, aliases: &["pc", "polycarbonate"] },
    Material { name: "Polypropylene", density: 0.90, aliases: &["pp", "polypropylene"] },
    Material { name: "HDPE", density: 0.95, aliases: &["hdpe", "pe", "polyethylene"] },
    Material { name: "Acetal (POM)", density: 1.41, aliases: &["pom", "acetal", "delrin"] },
    Material { name: "PEEK", density: 1.30, aliases: &["peek"] },
    Material { name: "Acrylic (PMMA)", density: 1.18, aliases: &["acrylic", "pmma", "perspex", "plexiglass"] },
    Material { name: "Photopolymer resin", density: 1.15, aliases: &["resin", "sla", "photopolymer", "standardresin"] },
    Material { name: "Aluminium 6061", density: 2.70, aliases: &["aluminium", "aluminum", "al", "al6061", "aluminium6061", "aluminum6061", "alu", "6061"] },
    Material { name: "Aluminium 7075", density: 2.81, aliases: &["al7075", "aluminium7075", "aluminum7075", "7075"] },
    Material { name: "Steel", density: 7.85, aliases: &["steel", "mildsteel", "carbonsteel", "s235", "s355", "1018", "1045"] },
    Material { name: "Stainless 304", density: 8.00, aliases: &["stainless", "stainlesssteel", "ss", "ss304", "304", "stainless304", "inox"] },
    Material { name: "Stainless 316", density: 8.00, aliases: &["ss316", "316", "stainless316"] },
    Material { name: "Brass", density: 8.50, aliases: &["brass", "c360"] },
    Material { name: "Copper", density: 8.96, aliases: &["copper", "cu"] },
    Material { name: "Titanium Ti-6Al-4V", density: 4.43, aliases: &["titanium", "ti", "ti64", "ti6al4v"] },
    Material { name: "Birch plywood", density: 0.68, aliases: &["plywood", "ply", "birchplywood"] },
    Material { name: "MDF", density: 0.75, aliases: &["mdf"] },
    Material { name: "Pine", density: 0.50, aliases: &["wood", "pine", "softwood"] },
];

fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '+').map(|c| c.to_ascii_lowercase()).collect::<String>().replace('+', "plus")
}

/// The material a name stands for, if it is one we know.
pub fn lookup(name: &str) -> Option<&'static Material> {
    let k = key(name);
    MATERIALS.iter().find(|m| key(m.name) == k || m.aliases.iter().any(|a| key(a) == k))
}

/// The material used for mass when a part names none.
pub const ASSUMED: &str = "PLA (assumed)";

/// Mass of a part in grams, from its body's exact volume, and the material's plain name.
/// A part that names no material is taken as PLA and labelled "PLA (assumed)"; a material we
/// do not know, or a part that did not build, gives `None`.
pub fn mass_of(part: &PartModel) -> Option<(f64, &'static str)> {
    let body = part.body.as_ref()?;
    let (m, name) = match &part.material {
        Some(n) => {
            let m = lookup(n)?;
            (m, m.name)
        }
        None => (lookup("PLA")?, ASSUMED),
    };
    let volume = panda_kernel::mass_props(body).volume; // mm³
    Some((volume * m.density / 1000.0, name))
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
