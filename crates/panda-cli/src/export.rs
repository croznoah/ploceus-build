//! `panda build --step out.step` and `--3mf out.3mf`: exact STEP for other CAD tools, 3MF
//! meshes for slicers. Reference parts are left out unless `--with-reference` is given.

use panda_eval::Model;
use panda_kernel::step::{StepPart, write_step};
use panda_kernel::threemf::{ThreeMfPart, write_3mf};
use panda_kernel::{MeshParams, tessellate};

/// The viewer's palette, so a part has the same colour in a render, a STEP file and a 3MF.
const PALETTE: [[f64; 3]; 5] = [[0.36, 0.55, 0.80], [0.85, 0.55, 0.30], [0.45, 0.72, 0.45], [0.75, 0.45, 0.70], [0.30, 0.64, 0.64]];
const GRAY: [f64; 3] = [0.60, 0.63, 0.67];

/// Write the files the arguments ask for. Err is a usage or I/O problem.
pub fn run(model: &Model, args: &[String]) -> Result<(), String> {
    let opt = |flag: &str| -> Result<Option<String>, String> {
        match args.iter().position(|a| a == flag) {
            None => Ok(None),
            Some(i) => args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().map(Some).ok_or(format!("{flag} needs a file name")),
        }
    };
    let (step, three) = (opt("--step")?, opt("--3mf")?);
    if step.is_none() && three.is_none() {
        return Ok(());
    }
    let with_ref = args.iter().any(|a| a == "--with-reference");
    let mut k = 0;
    let mut parts = Vec::new();
    for p in &model.parts {
        let Some(b) = &p.body else { continue };
        let colour = if p.reference {
            GRAY
        } else {
            k += 1;
            PALETTE[(k - 1) % PALETTE.len()]
        };
        if p.reference && !with_ref {
            println!("skipped {} (reference part; --with-reference includes it)", p.name);
            continue;
        }
        parts.push((p.name.as_str(), b, colour));
    }
    if parts.is_empty() {
        return Err("no part built to export".into());
    }
    if let Some(path) = step {
        let sp: Vec<StepPart> = parts.iter().map(|&(name, body, c)| StepPart { name, body, colour: Some(c) }).collect();
        let design = model.design.as_ref().map_or("assembly", |d| d.0.as_str());
        std::fs::File::create(&path).and_then(|mut f| write_step(design, &sp, &mut f)).map_err(|e| format!("cannot write {path}: {e}"))?;
        println!("wrote {path} (STEP, {} part{})", sp.len(), if sp.len() == 1 { "" } else { "s" });
    }
    if let Some(path) = three {
        // Finer than the display mesh: what the printer gets.
        let params = MeshParams { chord_tol: 0.005, max_angle: 0.1 };
        let meshes: Vec<_> = parts.iter().map(|(_, b, _)| tessellate(b, &params)).collect();
        let tp: Vec<ThreeMfPart> = parts.iter().zip(&meshes).map(|(&(name, _, colour), mesh)| ThreeMfPart { name, mesh, colour }).collect();
        std::fs::File::create(&path).and_then(|mut f| write_3mf(&tp, &mut f)).map_err(|e| format!("cannot write {path}: {e}"))?;
        let tris: usize = meshes.iter().map(|m| m.triangles.len()).sum();
        println!("wrote {path} (3MF, {} part{}, {tris} triangles)", tp.len(), if tp.len() == 1 { "" } else { "s" });
    }
    Ok(())
}
