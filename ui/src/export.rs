//! Export ▸ STL, 3MF, STEP, Drawing and Parts list: the same files `ploceus build --stl/--3mf/--step` writes,
//! and the sheets of `ploceus drawing` as one PDF, made from the editor's text on a worker thread. They go in an
//! `exports` folder beside the design, named after it; the toast says where.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use ploceus_kernel::step::{StepPart, write_step};
use ploceus_kernel::threemf::{ThreeMfPart, write_3mf};
use ploceus_kernel::{MeshParams, tessellate_clean};

/// The formats the kernel writes: name, icon and what it is for.
pub const FORMATS: [(&str, &str, &str); 5] = [
    ("STL", crate::icons::BOX, "For printing, one file per part"),
    ("3MF", crate::icons::LAYERS, "One slicer plate with every part"),
    ("STEP", crate::icons::FILE_BOX, "Exact solids for any CAD tool"),
    ("Drawing", crate::icons::RULER, "Dimensioned PDF, a page per part"),
    ("Parts list", crate::icons::FILE_TEXT, "What to buy, as a spreadsheet"),
];

/// How many of [`FORMATS`] are of the model itself; the menu sets the rest apart.
pub const MODELS: usize = 3;

/// The app's colour for a part without `color "#…"` (as the CLI writes it).
const DEFAULT: [f64; 3] = [0x4a as f64 / 255.0, 0x6f as f64 / 255.0, 0xa1 as f64 / 255.0];

/// An export running: what it says when it ends (Ok: the toast's text).
pub struct Job {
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
        .name("ploceus-export".into())
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(format, &src, &path))).unwrap_or_else(|_| Err("the exporter crashed".into()));
            let _ = tx.send(r);
            c.request_repaint();
        })
        .expect("spawn export thread");
    Job { rx }
}

/// What a design's files are called: its title (as the app shows it), else its name, else what
/// its file or folder is called; without what a file name cannot hold.
pub fn name(design: Option<&(String, Option<String>)>, path: &Path) -> String {
    let title = design.map(|(name, title)| title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| name.replace('_', " ")));
    let clean = |s: String| {
        let s: String = s.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        // A long one (some titles are a sentence) ends at a comma, or a whole word.
        let most = s.char_indices().nth(60).map_or(s.len(), |(i, _)| i);
        let end = if most == s.len() { most } else { s[..most].rfind(", ").or_else(|| s[..most].rfind(' ')).unwrap_or(most) };
        s[..end].trim_matches(['.', ',', ' ']).to_string()
    };
    [title, Some(crate::home::file_title(path))].into_iter().flatten().map(clean).find(|s| !s.is_empty()).unwrap_or_else(|| "design".into())
}

fn run(format: &str, src: &str, path: &Path) -> Result<String, String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let model = ploceus_eval::evaluate_in(src, Some(dir));
    let errors = model.errors();
    if errors > 0 {
        return Err(format!("Not exported: the build has {errors} error{}, so what failed would be missing. Fix it first.", if errors == 1 { "" } else { "s" }));
    }
    let title = name(model.design.as_ref(), path);
    let out = dir.join("exports");
    let folder = || std::fs::create_dir_all(&out).map_err(|e| format!("Cannot create {}: {e}", out.display()));
    if format == "Parts list" {
        if model.hardware.is_empty() {
            return Err("Nothing to list: this design buys no hardware".into());
        }
        folder()?;
        let f = out.join(format!("{title} parts.csv"));
        std::fs::write(&f, ploceus_eval::hardware::csv(&model)).map_err(|e| format!("Cannot write {}: {e}", f.display()))?;
        return Ok(format!("Exported the parts list to {}", f.display()));
    }
    // Reference parts stand for things that already exist: not printed, not exported.
    let parts: Vec<(&str, &ploceus_kernel::Body, [f64; 3])> = model
        .parts
        .iter()
        .filter(|p| !p.reference)
        .filter_map(|p| Some((p.name.as_str(), p.body.as_ref()?, p.color.as_deref().and_then(hex).unwrap_or(DEFAULT))))
        .collect();
    if parts.is_empty() {
        return Err("Nothing to export: no printed part built".into());
    }
    let name = title;
    folder()?;
    let n = parts.len();
    let s = if n == 1 { "" } else { "s" };
    match format {
        "STL" => {
            let folder = out.join(format!("{name} STL"));
            std::fs::create_dir_all(&folder).map_err(|e| format!("Cannot create {}: {e}", folder.display()))?;
            for (part, body, _) in &parts {
                let mesh = tessellate_clean(body, &MeshParams::default());
                let f = folder.join(format!("{part}.stl"));
                std::fs::File::create(&f).and_then(|mut w| ploceus_kernel::stl::write_stl(&mesh, part, &mut w)).map_err(|e| format!("Cannot write {}: {e}", f.display()))?;
            }
            Ok(format!("Exported {n} STL file{s} to {}", folder.display()))
        }
        "3MF" => {
            let f = out.join(format!("{name}.3mf"));
            // Finer than the display mesh: what the printer gets.
            let params = MeshParams { chord_tol: 0.005, max_angle: 0.1 };
            let meshes: Vec<_> = parts.iter().map(|(_, b, _)| tessellate_clean(b, &params)).collect();
            let tp: Vec<ThreeMfPart> = parts.iter().zip(&meshes).map(|(&(name, _, colour), mesh)| ThreeMfPart { name, mesh, colour }).collect();
            std::fs::File::create(&f).and_then(|mut w| write_3mf(&tp, &mut w)).map_err(|e| format!("Cannot write {}: {e}", f.display()))?;
            Ok(format!("Exported {n} part{s} to {}", f.display()))
        }
        "STEP" => {
            let f = out.join(format!("{name}.step"));
            let sp: Vec<StepPart> = parts.iter().map(|&(name, body, c)| StepPart { name, body, colour: Some(c) }).collect();
            let design = model.design.as_ref().map_or("assembly", |d| d.0.as_str());
            std::fs::File::create(&f).and_then(|mut w| write_step(design, &sp, &mut w)).map_err(|e| format!("Cannot write {}: {e}", f.display()))?;
            Ok(format!("Exported {n} part{s} to {}", f.display()))
        }
        "Drawing" => {
            use ploceus_drawing::{Options, Sheet, drawing, drawn, to_pdf};
            let day = crate::agent::Local::at(crate::agent::unix_now());
            let date = format!("{:04}-{:02}-{:02}", day.year, day.month, day.day);
            let parts = drawn(&model);
            let mut sheets = vec![];
            for (i, p) in parts.iter().enumerate() {
                let sheet = Options { sheet: Sheet::A4, date: date.clone(), page: (i + 1, parts.len()) };
                sheets.push(drawing(&model, p, &sheet).ok_or_else(|| format!("Cannot draw {}", p.name))?);
            }
            let f = out.join(format!("{name}.pdf"));
            std::fs::write(&f, to_pdf(&sheets, &name)).map_err(|e| format!("Cannot write {}: {e}", f.display()))?;
            Ok(format!("Exported {n} drawing{s} to {}", f.display()))
        }
        other => Err(format!("{other} is not a format Ploceus writes")),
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
    fn files_are_named_after_the_design() {
        let name = |d: Option<(&str, Option<&str>)>, p: &str| super::name(d.map(|(n, t)| (n.to_string(), t.map(Into::into))).as_ref(), std::path::Path::new(p));
        assert_eq!(name(Some(("box", Some("Trinket box: 70/50 mm."))), "/a/design.weave"), "Trinket box 70 50 mm");
        assert_eq!(name(Some(("hinged_box", None)), "/a/design.weave"), "hinged box");
        assert_eq!(name(Some(("b", Some("Wall bracket for a 2 kg planter, in three widths, with its loads for the simulation"))), "/a/b.weave"), "Wall bracket for a 2 kg planter, in three widths");
        assert_eq!(name(Some(("b", Some(&"nine char ".repeat(9)))), "/a/b.weave"), "nine char nine char nine char nine char nine char nine char");
        assert_eq!(name(None, "/a/bird_feeder/design.weave"), "bird feeder");
        assert_eq!(name(Some(("x", Some("??"))), "/a/wall-hook.weave"), "wall hook");
    }

    #[test]
    fn writes_each_format() {
        let dir = std::env::temp_dir().join(format!("ploceus-export-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cube.weave");
        let src = "design cube \"A 1/2in cube\"\npart cube {\n  body = box(10, 10, 10)\n}\n".to_string();
        let two = format!("{src}part other {{\n  body = box(5, 5, 5) at {{x: 30}}\n}}\nhardware 608 bearing x2\n");
        for (f, ..) in super::FORMATS {
            for (src, buys) in [(&src, false), (&two, true)] {
                let r = super::run(f, src, &path);
                assert_eq!(r.is_ok(), buys || f != "Parts list", "{f}: {r:?}");
            }
        }
        let list = std::fs::read_to_string(dir.join("exports/A 1 2in cube parts.csv")).unwrap();
        assert!(list.contains("Ball bearing 608") && list.lines().any(|l| l.starts_with("buy,2,")), "{list}");
        for f in ["A 1 2in cube STL/cube.stl", "A 1 2in cube.3mf", "A 1 2in cube.step", "A 1 2in cube.pdf"] {
            assert!(dir.join("exports").join(f).exists(), "{f}");
        }
        assert!(super::run("STL", "part x {\n  body = nope(1)\n}\n", &path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
