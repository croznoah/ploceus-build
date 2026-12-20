//! `panda build --step out.step` and `--3mf out.3mf`: exact STEP for other CAD tools, 3MF
//! meshes for slicers. Reference parts are left out unless `--with-reference` is given.

use panda_eval::Model;
use panda_kernel::step::{StepPart, write_step};
use panda_kernel::threemf::{ThreeMfPart, write_3mf};
use panda_kernel::{MeshParams, tessellate};

/// The app's colour for a part without `color "#…"` (#4a6fa1), so a part has the same colour
/// in the app, a STEP file and a 3MF.
const DEFAULT: [f64; 3] = [0x4a as f64 / 255.0, 0x6f as f64 / 255.0, 0xa1 as f64 / 255.0];
const GRAY: [f64; 3] = [0.60, 0.63, 0.67];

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
    let mut left_out = false;
    let with_ref = args.iter().any(|a| a == "--with-reference");
    let mut parts = Vec::new();
    for p in &model.parts {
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
        parts.push((p.name.as_str(), b, colour, p));
    }
    if parts.is_empty() {
        return Err("no part built to export".into());
    }
    if let Some(path) = step {
        let mut sp: Vec<StepPart> = Vec::new();
        for &(name, body, c, _) in &parts {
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
        // Finer than the display mesh: what the printer gets.
        let params = MeshParams { chord_tol: 0.005, max_angle: 0.1 };
        // A part with a lattice or gyroid core carries it in its mesh (the B-rep keeps only
        // the outside).
        let meshes: Vec<_> = parts.iter().map(|(_, b, _, p)| panda_eval::infill::with_core(p, tessellate(b, &params), 12_000_000)).collect();
        let mut tp: Vec<ThreeMfPart> = Vec::new();
        for (&(name, body, colour, _), mesh) in parts.iter().zip(&meshes) {
            match crate::gate::mesh_ok(name, body, mesh, allow) {
                Ok(w) => {
                    if let Some(w) = w {
                        eprintln!("{w}");
                    }
                    tp.push(ThreeMfPart { name, mesh, colour });
                }
                Err(e) => {
                    eprintln!("{e}");
                    left_out = true;
                }
            }
        }
        if tp.is_empty() {
            eprintln!("{path} not written: no part could be exported");
            return Ok(true);
        }
        std::fs::File::create(&path).and_then(|mut f| write_3mf(&tp, &mut f)).map_err(|e| format!("cannot write {path}: {e}"))?;
        let tris: usize = tp.iter().map(|p| p.mesh.triangles.len()).sum();
        println!("wrote {path} (3MF, {} part{}, {tris} triangles)", tp.len(), if tp.len() == 1 { "" } else { "s" });
    }
    Ok(left_out)
}

/// `#rrggbb` as sRGB in 0..1.
fn hex(c: &str) -> Option<[f64; 3]> {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).ok()?;
    Some([(v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff].map(|b| b as f64 / 255.0))
}
