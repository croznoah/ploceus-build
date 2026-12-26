//! Per-design archive. A short first line indexes each saved run without
//! deserializing its mesh. Only the selected surface is retained on the GPU.
use super::*;
use field::Field;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Run {
    pub id: u128,
    pub revision: String,
    pub part: String,
    pub case: String,
    pub fine: bool,
    pub peaks: [f32; 2],
    /// Which way the engine worked it out (see [`ENGINE`]).
    #[serde(default)]
    pub engine: u32,
}
/// Moves on when the engine's answers for the same design change. (2: walls and infill.)
pub const ENGINE: u32 = 2;
impl Run {
    pub fn of_heat(revision: &str, case: &str, field: &Field) -> Run {
        Run { id: now(), revision: revision.into(), part: String::new(), case: case.into(), fine: false, peaks: field.range.map(|r| r.1), engine: ENGINE }
    }
    /// It says what the design of `revision` is like now.
    pub fn holds_for(&self, revision: &str) -> bool {
        self.revision == revision && self.engine == ENGINE
    }
    fn path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.run", self.id))
    }
    fn save(&self, dir: &Path, field: &Field) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let path = self.path(dir);
        let tmp = path.with_extension("tmp");
        let mut w = BufWriter::new(fs::File::create_new(&tmp)?);
        serde_json::to_writer(&mut w, self)?;
        writeln!(w)?;
        serde_json::to_writer(&mut w, field)?;
        w.flush()?;
        drop(w);
        fs::rename(tmp, path)
    }
    fn load(&self, dir: &Path) -> io::Result<Field> {
        let data = fs::read(self.path(dir))?;
        let mut lines = data.splitn(2, |b| *b == b'\n');
        let header: Run = serde_json::from_slice(lines.next().unwrap_or_default())?;
        let field: Field = serde_json::from_slice(lines.next().unwrap_or_default())?;
        if header != *self || !field.valid() || field.fine != self.fine {
            return Err(io::Error::other("Invalid simulation snapshot"));
        }
        Ok(field)
    }
}
fn now() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
}
pub fn pretty(name: &str) -> String {
    let mut label = name.replace('_', " ");
    if let Some(first) = label.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    label
}

#[derive(Default)]
pub struct Archive {
    pub entries: Vec<Run>,
    pub dir: PathBuf,
    pub revision: String,
}
impl Archive {
    pub fn open(file: &Path, revision: &str) -> Self {
        let path = file.canonicalize().unwrap_or_else(|_| file.to_owned());
        let key = sha1_smol::Sha1::from(path.as_os_str().as_encoded_bytes()).digest().to_string();
        let dir = crate::app::config_dir().unwrap_or_else(std::env::temp_dir).join("simulation-v1").join(key);
        Self::read(dir, revision)
    }
    fn read(dir: PathBuf, revision: &str) -> Self {
        let mut entries: Vec<Run> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                if path.extension()? != "run" {
                    return None;
                }
                let mut line = String::new();
                BufReader::new(fs::File::open(&path).ok()?).read_line(&mut line).ok()?;
                let run: Run = serde_json::from_str(&line).ok()?;
                (run.path(&dir) == path).then_some(run)
            })
            .collect();
        entries.sort_by_key(|r| std::cmp::Reverse(r.id));
        Self { entries, dir, revision: revision.into() }
    }
    pub fn latest(&self, part: &str, case: &str) -> Option<&Run> {
        self.entries.iter().find(|r| r.holds_for(&self.revision) && r.part == part && r.case == case)
    }
}

pub struct Snapshot {
    pub run: Run,
    pub field: Field,
    pub warning: Option<String>,
}
impl Snapshot {
    pub fn solve(model: &ploceus_eval::Model, part: String, case: String, fine: bool, dir: &Path, revision: String) -> Result<Self, String> {
        // (A part too thin for the quick solve says so: only the finer one has its colours.)
        let (field, fine) = match Field::solve(model, &part, &case, fine) {
            Err(e) if !fine && e.contains("`fine: true`") => (Field::solve(model, &part, &case, true)?, true),
            r => (r?, fine),
        };
        let run = Run { id: now(), engine: ENGINE, revision, part, case, fine, peaks: field.range.map(|r| r.1) };
        let warning = run.save(dir, &field).err().map(|e| format!("Run could not be saved · {e}"));
        Ok(Self { field, run, warning })
    }
    pub fn restore(run: Run, dir: &Path) -> Result<Self, String> {
        let field = run.load(dir).map_err(|e| format!("Could not open saved run · {e}"))?;
        Ok(Self { run, field, warning: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_surface_reopens_and_different_revisions_stay_separate() {
        let dir =
            std::env::temp_dir().join(format!("ploceus-study-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        let model = ploceus_eval::evaluate(include_str!("../../../examples/cantilever_hook.weave"));
        let snapshot = Snapshot::solve(&model, "hook".into(), "main".into(), false, &dir, "a".into()).unwrap();
        assert!(snapshot.warning.is_none());
        let mut next = snapshot.run.clone();
        next.id += 1;
        next.revision = "b".into();
        next.save(&dir, &snapshot.field).unwrap();
        let archive = Archive::read(dir.clone(), "a");
        assert_eq!(archive.entries[0], next);
        assert!(archive.latest("hook", "other").is_none());
        let saved = archive.latest("hook", "main").unwrap();
        assert_eq!(*saved, snapshot.run);
        let loaded = saved.load(&dir).unwrap();
        assert_eq!(loaded.range, snapshot.field.range);
        assert_eq!(loaded.peak(1, 1.), snapshot.field.peak(1, 1.));
        fs::write(next.path(&dir), b"broken").unwrap();
        assert!(next.load(&dir).is_err());
        assert_eq!(Archive::read(dir.clone(), "b").entries.len(), 1);
        // One from an engine that worked it out another way is not this design's any more.
        let old = Run { id: next.id + 1, engine: 0, ..snapshot.run.clone() };
        old.save(&dir, &snapshot.field).unwrap();
        let archive = Archive::read(dir.clone(), "a");
        assert_eq!((archive.entries.len(), archive.latest("hook", "main")), (2, Some(&snapshot.run)));
        fs::remove_dir_all(dir).unwrap();
    }
}
