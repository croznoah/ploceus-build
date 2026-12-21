//! Export ▸ STL, 3MF and STEP: the same files `panda build --stl/--3mf/--step` writes, made
//! from the editor's text on a worker thread. They go in an `exports` folder beside the
//! design; the toast says where.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use panda_kernel::step::{StepPart, write_step};
use panda_kernel::threemf::{ThreeMfPart, write_3mf};
use panda_kernel::{MeshParams, tessellate};

/// The formats the kernel writes: name, icon and what it is for.
pub const FORMATS: [(&str, &str, &str); 3] = [
    ("STL", crate::icons::BOX, "For printing, one file per part"),
    ("3MF", crate::icons::LAYERS, "One slicer plate with every part"),
    ("STEP", crate::icons::FILE_BOX, "Exact solids for any CAD tool"),
];

/// The app's colour for a part without `color "#…"` (as the CLI writes it).
const DEFAULT: [f64; 3] = [0x4a as f64 / 255.0, 0x6f as f64 / 255.0, 0xa1 as f64 / 255.0];

/// An export running: what it says when it ends (Ok: the toast's text).
pub struct Job {
    pub format: &'static str,
    rx: mpsc::Receiver<Result<String, String>>,
}

impl Job {
    pub fn poll(&self) -> Option<Result<String, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("the export stopped".into())),
        }
    }
}

/// Start exporting `src` (the design at `path`) as `format` (one of [`FORMATS`]).
pub fn start(ctx: &egui::Context, format: &'static str, src: String, path: PathBuf) -> Job {
    let (tx, rx) = mpsc::channel();
    let c = ctx.clone();
    std::thread::Builder::new()
        .name("panda-export".into())
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(format, &src, &path))).unwrap_or_else(|_| Err("the exporter crashed".into()));
            let _ = tx.send(r);
            c.request_repaint();
        })
        .expect("spawn export thread");
    Job { format, rx }
}

fn run(format: &str, src: &str, path: &Path) -> Result<String, String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "design".into());
    let model = panda_eval::evaluate_in(src, Some(dir));
    let errors = model.errors();
    if errors > 0 {
        return Err(format!("Not exported: the build has {errors} error{}, so what failed would be missing. Fix it first.", if errors == 1 { "" } else { "s" }));
    }
    // Reference parts stand for things that already exist: not printed, not exported.
    let parts: Vec<(&str, &panda_kernel::Body, [f64; 3])> = model
        .parts
        .iter()
        .filter(|p| !p.reference)
        .filter_map(|p| Some((p.name.as_str(), p.body.as_ref()?, p.color.as_deref().and_then(hex).unwrap_or(DEFAULT))))
        .collect();
    if parts.is_empty() {
        return Err("Nothing to export: no printed part built".into());
    }
    let out = dir.join("exports");
    std::fs::create_dir_all(&out).map_err(|e| format!("Cannot create {}: {e}", out.display()))?;
    let n = parts.len();
    let s = if n == 1 { "" } else { "s" };
    match format {
        "STL" => {
            let folder = out.join(format!("{stem}-stl"));
            std::fs::create_dir_all(&folder).map_err(|e| format!("Cannot create {}: {e}", folder.display()))?;
            for (name, body, _) in &parts {
                let mesh = tessellate(body, &MeshParams::default());
                let f = folder.join(format!("{name}.stl"));
                std::fs::File::create(&f).and_then(|mut w| panda_kernel::stl::write_stl(&mesh, name, &mut w)).map_err(|e| format!("Cannot write {}: {e}", f.display()))?;
            }
            Ok(format!("Exported {n} STL file{s} to {}", folder.display()))
        }
        "3MF" => {
            let f = out.join(format!("{stem}.3mf"));
            // Finer than the display mesh: what the printer gets.
            let params = MeshParams { chord_tol: 0.005, max_angle: 0.1 };
            let meshes: Vec<_> = parts.iter().map(|(_, b, _)| tessellate(b, &params)).collect();
            let tp: Vec<ThreeMfPart> = parts.iter().zip(&meshes).map(|(&(name, _, colour), mesh)| ThreeMfPart { name, mesh, colour }).collect();
            std::fs::File::create(&f).and_then(|mut w| write_3mf(&tp, &mut w)).map_err(|e| format!("Cannot write {}: {e}", f.display()))?;
            Ok(format!("Exported {n} part{s} to {}", f.display()))
        }
        "STEP" => {
            let f = out.join(format!("{stem}.step"));
            let sp: Vec<StepPart> = parts.iter().map(|&(name, body, c)| StepPart { name, body, colour: Some(c) }).collect();
            let design = model.design.as_ref().map_or("assembly", |d| d.0.as_str());
            std::fs::File::create(&f).and_then(|mut w| write_step(design, &sp, &mut w)).map_err(|e| format!("Cannot write {}: {e}", f.display()))?;
            Ok(format!("Exported {n} part{s} to {}", f.display()))
        }
        other => Err(format!("{other} is not a format Panda writes")),
    }
}

/// `#rrggbb` as sRGB in 0..1.
fn hex(c: &str) -> Option<[f64; 3]> {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).ok()?;
    Some([(v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff].map(|b| b as f64 / 255.0))
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_each_format() {
        let dir = std::env::temp_dir().join(format!("panda-export-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cube.panda");
        let src = "part cube {\n  body = box(10, 10, 10)\n}\n";
        for f in ["STL", "3MF", "STEP"] {
            let r = super::run(f, src, &path);
            assert!(r.is_ok(), "{f}: {r:?}");
        }
        assert!(dir.join("exports/cube-stl/cube.stl").exists());
        assert!(dir.join("exports/cube.3mf").exists());
        assert!(dir.join("exports/cube.step").exists());
        assert!(super::run("STL", "part x {\n  body = nope(1)\n}\n", &path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
