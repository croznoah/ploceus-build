//! `ploceus build --step out.step` and `--3mf out.3mf`: exact STEP for other CAD tools, 3MF
//! meshes for slicers. Reference parts are left out unless `--with-reference` is given.
//!
//! A 3MF is written ready to slice: every part in its print pose (`print: -y`, `print: auto`,
//! or as modelled), laid out on the printer's bed, with its material and colour. Parts that do
//! not fit one plate go on more, one file per plate (`out.3mf`, `out-plate2.3mf`, …). Each part
//! is checked first: one solid (`single_solid`) and a closed, manifold mesh. `--as-modelled`
//! writes the parts where they are in the assembly instead (STEP always is).

use ploceus_eval::printing::{PartPrint, layout, pose::Rot};
use ploceus_eval::{Model, PartModel};
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::step::{StepPart, write_step};
use ploceus_kernel::threemf::{ThreeMfPart, write_3mf_with};
use ploceus_kernel::{Mesh, MeshParams, tessellate_clean};

/// The app's colour for a part without `color "#…"` (#4a6fa1), so a part has the same colour
/// in the app, a STEP file and a 3MF.
const DEFAULT: [f64; 3] = [0x4a as f64 / 255.0, 0x6f as f64 / 255.0, 0xa1 as f64 / 255.0];
const GRAY: [f64; 3] = [0.60, 0.63, 0.67];

/// The mesh the printer gets: finer than the display mesh.
pub const PRINT_MESH: MeshParams = MeshParams { chord_tol: 0.005, max_angle: 0.1 };

/// `mesh` (in the model's coordinates) turned by `rot` and moved so its lowest point is on
/// the bed and its footprint starts at (`x`, `y`).
pub fn placed(mesh: &Mesh, rot: Rot, x: f64, y: f64) -> Mesh {
    let mut out = mesh.clone();
    for p in &mut out.positions {
        *p = rot.apply(*p);
    }
    let lo = out.positions.iter().fold(v3(f64::MAX, f64::MAX, f64::MAX), |a, p| v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)));
    let shift = v3(x, y, 0.0) - lo;
    for p in &mut out.positions {
        *p = *p + shift;
    }
    out
}

/// A part's mesh alone in its print pose, its footprint centred on the origin (for STL).
pub fn alone(model: &Model, part: &PartModel, mesh: &Mesh) -> Mesh {
    let Some(pp) = model.prints.iter().find(|x| x.part == part.name) else { return mesh.clone() };
    let m = placed(mesh, pp.rot(), 0.0, 0.0);
    let hi = m.positions.iter().fold(Vec3::ZERO, |a, p| v3(a.x.max(p.x), a.y.max(p.y), a.z.max(p.z)));
    placed(&m, Rot::IDENTITY, -hi.x / 2.0, -hi.y / 2.0)
}

/// One part on a plate, ready to write.
pub struct OnPlate {
    pub plate: usize,
    pub name: String,
    pub mesh: Mesh,
    pub colour: [f64; 3],
    pub material: String,
}

/// The made parts laid out on the bed in their print poses (parts given as `(index, mesh)`).
pub fn plates(model: &Model, parts: &[(usize, Mesh)]) -> Vec<OnPlate> {
    let pps: Vec<Option<&PartPrint>> = parts.iter().map(|(i, _)| model.prints.iter().find(|x| x.part == model.parts[*i].name)).collect();
    // Footprints in pose, from the export mesh itself.
    let posed: Vec<Mesh> = parts.iter().zip(&pps).map(|((_, m), pp)| placed(m, pp.map_or(Rot::IDENTITY, |p| p.rot()), 0.0, 0.0)).collect();
    let sizes: Vec<[f64; 2]> = posed
        .iter()
        .map(|m| {
            let hi = m.positions.iter().fold(Vec3::ZERO, |a, p| v3(a.x.max(p.x), a.y.max(p.y), a.z.max(p.z)));
            [hi.x, hi.y]
        })
        .collect();
    let spots = layout::pack(&sizes, [model.printer.bed[0], model.printer.bed[1]]);
    let mut out = Vec::new();
    for (k, s) in spots.iter().enumerate() {
        let (i, _) = &parts[k];
        let p = &model.parts[*i];
        let rot = if s.turned { Rot::IDENTITY.turned() } else { Rot::IDENTITY };
        out.push(OnPlate {
            plate: s.plate,
            name: p.name.clone(),
            mesh: placed(&posed[k], rot, s.x, s.y),
            colour: p.color.as_deref().and_then(hex).unwrap_or(DEFAULT),
            material: pps[k].map_or_else(|| ploceus_eval::printing::material_of(p, &model.printer), |pp| pp.material.clone()),
        });
    }
    out
}

/// Write the files the arguments ask for. Err is a usage or I/O problem; Ok(true) when a part
/// was left out because its solid or mesh is broken (see `gate`).
pub fn run(model: &Model, args: &[String]) -> Result<bool, String> {
    let opt = |flag: &str| -> Result<Option<String>, String> {
        match args.iter().position(|a| a == flag) {
            None => Ok(None),
            Some(i) => args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().map(Some).ok_or(format!("{flag} needs a file name")),
        }
    };
    let (step, three) = (opt("--step")?, opt("--3mf")?);
    if step.is_none() && three.is_none() {
        return Ok(false);
    }
    let allow = crate::gate::allowed(args);
    let as_modelled = args.iter().any(|a| a == "--as-modelled");
    let mut left_out = false;
    let with_ref = args.iter().any(|a| a == "--with-reference");
    let mut parts = Vec::new();
    for (i, p) in model.parts.iter().enumerate() {
        let Some(b) = &p.body else { continue };
        let colour = match &p.color {
            Some(c) => hex(c).unwrap_or(DEFAULT),
            None if p.reference => GRAY,
            None => DEFAULT,
        };
        if p.reference && !with_ref {
            println!("skipped {} (reference part; --with-reference includes it)", p.name);
            continue;
        }
        parts.push((i, p.name.as_str(), b, colour));
    }
    if parts.is_empty() {
        return Err("no part built to export".into());
    }
    if let Some(path) = step {
        let mut sp: Vec<StepPart> = Vec::new();
        for &(_, name, body, c) in &parts {
            match crate::gate::body_ok(name, body, allow) {
                Ok(w) => {
                    if let Some(w) = w {
                        eprintln!("{w}");
                    }
                    sp.push(StepPart { name, body, colour: Some(c) });
                }
                Err(e) => {
                    eprintln!("{e}");
                    left_out = true;
                }
            }
        }
        // Nothing left to write: say so and go on to the other files (each is checked alone).
        if sp.is_empty() {
            eprintln!("{path} not written: no part could be exported");
        } else {
            let design = model.design.as_ref().map_or("assembly", |d| d.0.as_str());
            std::fs::File::create(&path).and_then(|mut f| write_step(design, &sp, &mut f)).map_err(|e| format!("cannot write {path}: {e}"))?;
            println!("wrote {path} (STEP, {} part{})", sp.len(), if sp.len() == 1 { "" } else { "s" });
        }
    }
    if let Some(path) = three {
        // A part with a lattice or gyroid core carries it in its mesh (the B-rep keeps only
        // the outside).
        let meshes: Vec<_> = parts.iter().map(|(i, _, b, _)| ploceus_eval::infill::with_core(&model.parts[*i], tessellate_clean(b, &PRINT_MESH), 4_000_000)).collect();
        let mut ok: Vec<(usize, Mesh, [f64; 3])> = Vec::new();
        for (&(i, name, body, colour), mesh) in parts.iter().zip(meshes) {
            let solids = model.parts[i].topology().map_or(1, |t| t.solids);
            // Reference parts are not printed: only checked as meshes.
            let single = if model.parts[i].reference { Ok(None) } else { crate::gate::single_ok(name, solids, allow) };
            match single.and_then(|w| crate::gate::mesh_ok(name, body, &mesh, allow).map(|v| w.or(v))) {
                Ok(w) => {
                    if let Some(w) = w {
                        eprintln!("{w}");
                    }
                    ok.push((i, mesh, colour));
                }
                Err(e) => {
                    eprintln!("{e}");
                    left_out = true;
                }
            }
        }
        if ok.is_empty() {
            eprintln!("{path} not written: no part could be exported");
            return Ok(true);
        }
        // Reference parts stay where they are modelled; so does everything with --as-modelled.
        let laid: Vec<OnPlate> = if as_modelled || ok.iter().any(|(i, _, _)| model.parts[*i].reference) {
            if !as_modelled {
                println!("reference parts included: parts written where they are modelled, not laid out on the bed");
            }
            ok.iter().map(|(i, m, c)| OnPlate { plate: 0, name: model.parts[*i].name.clone(), mesh: m.clone(), colour: *c, material: model.parts[*i].material.clone().or_else(|| model.printer.material.clone()).unwrap_or_default() }).collect()
        } else {
            let colours: Vec<[f64; 3]> = ok.iter().map(|x| x.2).collect();
            let mut v = plates(model, &ok.into_iter().map(|(i, m, _)| (i, m)).collect::<Vec<_>>());
            for (p, c) in v.iter_mut().zip(colours) {
                p.colour = c;
            }
            v
        };
        let n_plates = laid.iter().map(|p| p.plate + 1).max().unwrap_or(1);
        for k in 0..n_plates {
            let here: Vec<&OnPlate> = laid.iter().filter(|p| p.plate == k).collect();
            let tp: Vec<ThreeMfPart> = here.iter().map(|p| ThreeMfPart { name: &p.name, mesh: &p.mesh, colour: p.colour }).collect();
            let mats: Vec<&str> = here.iter().map(|p| p.material.as_str()).collect();
            let file = plate_path(&path, k);
            std::fs::File::create(&file).and_then(|mut f| write_3mf_with(&tp, &mats, &mut f)).map_err(|e| format!("cannot write {file}: {e}"))?;
            let tris: usize = tp.iter().map(|p| p.mesh.triangles.len()).sum();
            let how = if as_modelled { "as modelled".to_string() } else if n_plates > 1 { format!("plate {} of {n_plates}, in print pose", k + 1) } else { format!("laid out on the {} bed in print pose", model.printer.bed_text()) };
            println!("wrote {file} (3MF, {how}: {}; {tris} triangles)", here.iter().map(|p| format!("{} {}", p.name, p.material)).collect::<Vec<_>>().join(", "));
        }
    }
    Ok(left_out)
}

/// `out.3mf` for the first plate, `out-plate2.3mf` for the second, …
pub fn plate_path(path: &str, k: usize) -> String {
    if k == 0 {
        return path.to_string();
    }
    match path.strip_suffix(".3mf") {
        Some(stem) => format!("{stem}-plate{}.3mf", k + 1),
        None => format!("{path}-plate{}", k + 1),
    }
}

/// `#rrggbb` as sRGB in 0..1.
fn hex(c: &str) -> Option<[f64; 3]> {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).ok()?;
    Some([(v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff].map(|b| b as f64 / 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plate_files_are_numbered() {
        assert_eq!(plate_path("out.3mf", 0), "out.3mf");
        assert_eq!(plate_path("out.3mf", 1), "out-plate2.3mf");
        assert_eq!(plate_path("dir/x", 2), "dir/x-plate3");
    }
}
