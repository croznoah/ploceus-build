//! Export ▸ STL, 3MF, STEP, DXF and Drawing: every file there is of that kind, written on a worker
//! thread by what the Assembly tab exports with (`assemble::files`), into `exports` beside the design.

use std::path::Path;
use std::sync::{Arc, mpsc};

use ploceus_kernel::step::{StepPart, write_step};
use ploceus_kernel::{MeshParams, tessellate_clean};

use crate::app::App;
pub use crate::assemble::files::{Done, Format, Want};
use crate::assemble::files::Order;
use crate::assemble::kept::Kept;
use crate::assemble::plan;
use crate::real::Build;

/// What the menu offers of a whole design: name, icon and what it is for.
pub const FORMATS: [(&str, &str, &str, Format); 5] = [
    ("STL", crate::icons::BOX, "For printing, one file per part", Format::Stl),
    ("3MF", crate::icons::LAYERS, "Printed parts laid out on their beds", Format::ThreeMf),
    ("STEP", crate::icons::FILE_BOX, "Exact solids for any CAD tool", Format::Step),
    ("DXF", crate::icons::SCISSORS, "Flat patterns of sheet parts, to cut", Format::Dxf),
    ("Drawing", crate::icons::RULER, "Dimensioned PDF, a page per part", Format::Drawing),
];

/// How many of [`FORMATS`] are of the model itself; the menu sets the rest apart.
pub const MODELS: usize = 4;

/// The app's colour for a part without `color "#…"` (as the CLI writes it).
const DEFAULT: [f64; 3] = [0x4a as f64 / 255.0, 0x6f as f64 / 255.0, 0xa1 as f64 / 255.0];

/// An export running: what it wrote when it ends.
pub struct Job {
    rx: mpsc::Receiver<Result<Done, String>>,
    /// The design it is of.
    pub design: u32,
    /// The keys of the files that it makes again.
    pub again: Vec<String>,
}

impl Job {
    /// Write files on a thread of their own.
    pub fn start(ctx: &egui::Context, design: u32, write: impl FnOnce() -> Result<Done, String> + Send + 'static) -> Job {
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        std::thread::Builder::new()
            .name("ploceus-export".into())
            .spawn(move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(write)).unwrap_or_else(|_| Err("the exporter crashed".into()));
                let _ = tx.send(r);
                c.request_repaint();
            })
            .expect("spawn export thread");
        Job { rx, design, again: vec![] }
    }

    pub fn poll(&self) -> Option<Result<Done, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("the export stopped".into())),
        }
    }
}

/// Write what is wanted of a build of the design at `path`, wherever in the app that is asked for.
pub fn write(b: Arc<Build>, want: Want, kept: &Kept, theme: egui::Color32, path: &Path) -> Result<Done, String> {
    if b.errors > 0 {
        return Err(format!("Not exported: the build has {} error{}, so what failed would be missing. Fix it first.", b.errors, if b.errors == 1 { "" } else { "s" }));
    }
    let plan = plan::make(&b).filter(|p| !p.groups.is_empty()).ok_or("Nothing to export: no part is made here")?;
    Order::of(want, b, &plan, kept, theme).write(path)
}

/// Start exporting `want` of the open design `id`, unless one runs. True when it began.
pub fn begin(app: &mut App, ctx: &egui::Context, id: u32, want: Want) -> bool {
    if app.editor.export.is_some() {
        app.notify("An export is still running".into());
        return false;
    }
    let theme = app.projects.iter().find(|p| p.id == id).map_or(egui::Color32::GRAY, |p| p.theme);
    let Some(d) = app.docs.get(&id) else {
        app.notify("Nothing to export yet: this design has no file. Ploceus writes design.weave when it first builds it.".into());
        return false;
    };
    let (text, path) = (d.text.clone(), d.path.clone());
    // (What is on the screen, unless the text has moved on from that.)
    let shown = d.latest.clone().filter(|b| !b.partial && b.model.is_some() && d.building().is_none() && d.settled());
    let kept = app.editor.assemble.kept(&path).clone();
    let again = if let Want::Again(keys) = &want { keys.clone() } else { vec![] };
    let job = Job::start(ctx, id, move || {
        let b = shown.unwrap_or_else(|| Arc::new(crate::real::build(&text, &path)));
        write(b, want, &kept, theme, &path)
    });
    app.editor.export = Some(Job { again, ..job });
    true
}

/// What a design's files are called: its title (as the app shows it), else its name, else what
/// its file or folder is called; without what a file name cannot hold.
pub fn name(design: Option<&(String, Option<String>)>, path: &Path) -> String {
    let title = design.map(|(name, title)| title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| name.replace('_', " ")));
    [title, Some(crate::home::file_title(path))].into_iter().flatten().map(|s| clean(&s)).find(|s| !s.is_empty()).unwrap_or_else(|| "design".into())
}

/// Text as part of a file's name.
pub fn clean(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    // A long one (some titles are a sentence) ends at a comma, or a whole word.
    let most = s.char_indices().nth(60).map_or(s.len(), |(i, _)| i);
    let end = if most == s.len() { most } else { s[..most].rfind(", ").or_else(|| s[..most].rfind(' ')).unwrap_or(most) };
    s[..end].trim_matches(['.', ',', ' ']).to_string()
}

/// One part of a build as a file: exact, or where that can't be written as triangles. What such a
/// file's name ends with, and what is in it.
pub(crate) fn part_file(model: &ploceus_eval::Model, part: &str) -> Result<(&'static str, Vec<u8>), String> {
    let p = model.parts.iter().find(|p| p.name == part);
    let Some((p, body)) = p.and_then(|p| Some((p, p.body.as_ref()?))) else { return Err(format!("{} was not built", part.replace('_', " "))) };
    let mut out = vec![];
    let colour = Some(p.color.as_deref().and_then(hex).unwrap_or(DEFAULT));
    if write_step(part, &[StepPart { name: part, body, colour }], &mut out).is_ok() {
        return Ok(("step", out));
    }
    out.clear();
    ploceus_kernel::stl::write_stl(&tessellate_clean(body, &MeshParams::default()), part, &mut out).map_err(|e| format!("Couldn't attach {} — {e}", part.replace('_', " ")))?;
    Ok(("stl", out))
}

/// `#rrggbb` as sRGB in 0..1.
fn hex(c: &str) -> Option<[f64; 3]> {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).ok()?;
    Some([(v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff].map(|b| b as f64 / 255.0))
}

#[cfg(test)]
mod tests {
    use crate::assemble::files::{Format, Want};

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
    fn each_format_of_the_menu_has_its_files() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("cube.weave");
        let src = "design cube \"A 1/2in cube\"\npart cube material PLA {\n  body = box(10, 10, 10)\n}\n";
        let bent = "design cube \"A 1/2in cube\"\npart strap material al5052 made: sheet {\n  b = box(80, 20, h: 2)\n  c = bend(90 deg, toward: +z, r: 3, at: 10)\n}\npart post material al6061 made: machined {\n  b = box(10, 10, h: 20) at {x: 60, y: 0, z: 0}\n}\n";
        let run = |src: &str, f: Format| {
            let b = std::sync::Arc::new(crate::real::build(src, &path));
            super::write(b, Want::Every(f), &Default::default(), egui::Color32::GRAY, &path).map(|d| d.files.iter().map(|f| f.file.clone()).collect::<Vec<_>>())
        };
        assert_eq!(run(src, Format::Stl).unwrap(), ["3D printed/Cube.stl"]);
        assert_eq!(run(src, Format::Step).unwrap(), ["Whole design/Assembly.step"]);
        assert_eq!(run(src, Format::Drawing).unwrap(), ["Drawings/All drawings.pdf"]);
        assert!(run(src, Format::ThreeMf).unwrap()[0].starts_with("3D printed/Bed 1"));
        assert!(run(src, Format::Dxf).unwrap_err().starts_with("Nothing to export as DXF"));
        assert_eq!(run(bent, Format::Dxf).unwrap(), ["Sheet bent/Strap.dxf"]);
        assert!(run("part x material PLA {\n  body = nope(1)\n}\n", Format::Stl).unwrap_err().starts_with("Not exported"));
    }
}
