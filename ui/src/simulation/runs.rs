//! Per-design archive. A short first line indexes each saved run without
//! deserializing its mesh. Only the selected surface is retained on the GPU.
use super::*;
use field::Field;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Run {
    pub id: u128,
    pub revision: String,
    pub part: String,
    pub case: String,
    pub peaks: [f32; 2],
    /// Which way the engine worked it out (see [`ENGINE`]).
    #[serde(default)]
    pub engine: u32,
}
/// Moves on when the engine's answers for the same design change. (2: walls and infill; 3: solved until the answer settles.)
pub const ENGINE: u32 = 3;
impl Run {
    pub fn of_heat(revision: &str, case: &str, field: &Field) -> Run {
        Run { id: now(), revision: revision.into(), part: String::new(), case: case.into(), peaks: field.range.map(|r| r.1), engine: ENGINE }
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
        if header != *self || !field.valid() {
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
    /// Its colours: as they were saved, where they were, else solved. Asked for twice at once (the
    /// load is left and come back to before it is done), the second waits for the first.
    pub fn solve(model: &ploceus_eval::Model, part: String, case: String, dir: &Path, revision: String) -> Result<Self, String> {
        type Of = (PathBuf, String, String, String);
        static UNDER_WAY: std::sync::Mutex<Vec<(Of, Arc<std::sync::Mutex<()>>)>> = std::sync::Mutex::new(Vec::new());
        let of = (dir.to_owned(), revision.clone(), part.clone(), case.clone());
        let turn = {
            let mut all = UNDER_WAY.lock().unwrap_or_else(|e| e.into_inner());
            all.retain(|x| Arc::strong_count(&x.1) > 1);
            match all.iter().find(|x| x.0 == of) {
                Some(x) => x.1.clone(),
                None => {
                    let new = Arc::<std::sync::Mutex<()>>::default();
                    all.push((of, new.clone()));
                    new
                }
            }
        };
        let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(run) = Archive::read(dir.to_owned(), &revision).latest(&part, &case)
            && let Ok(saved) = Self::restore(run.clone(), dir)
        {
            return Ok(saved);
        }
        let field = Field::solve(model, &part, &case)?;
        let run = Run { id: now(), engine: ENGINE, revision, part, case, peaks: field.range.map(|r| r.1) };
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
    fn what_was_saved_is_not_solved_again() {
        let dir = std::env::temp_dir().join(format!("ploceus-saved-{}-{}", std::process::id(), now()));
        let node = |pos| field::Node { pos, displacement: Vec3::ZERO, values: [1., 0.] };
        let f = Field { nodes: [Vec3::ZERO, Vec3::X, Vec3::Y].map(node).into(), triangles: vec![[0, 1, 2]], range: [(1., 1.), (0., 0.)], ..Default::default() };
        let run = Run { id: 7, revision: "a".into(), part: "arm".into(), case: "lean".into(), peaks: [1., 0.], engine: ENGINE };
        run.save(&dir, &f).unwrap();
        // (A design with no such part: solving it would fail.)
        let none = ploceus_eval::evaluate("design d \"d\"");
        let of = |case: &str, revision: &str| Snapshot::solve(&none, "arm".into(), case.into(), &dir, revision.into());
        assert_eq!(of("lean", "a").map(|s| s.run).unwrap(), run);
        assert!(of("lean", "b").is_err() && of("knock", "a").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saved_surface_reopens_and_different_revisions_stay_separate() {
        let dir =
            std::env::temp_dir().join(format!("ploceus-study-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        let model = ploceus_eval::evaluate(include_str!("../../../examples/cantilever_hook.weave"));
        let snapshot = Snapshot::solve(&model, "hook".into(), "main".into(), &dir, "a".into()).unwrap();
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
