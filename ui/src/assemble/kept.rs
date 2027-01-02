//! What a design keeps of the Assembly tab: the things to buy that are ticked off, and how its
//! prints are set up. One `assembly.json` in Ploceus's settings folder, by the design's file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Ticks;

#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// What is there already, of what is bought, and of the tools.
    pub ready: Ticks,
    /// Print it all in one colour: which of `plan::SPOOLS`.
    pub color: Option<usize>,
    /// The bed, if not the design's printer's.
    pub bed: Option<[f64; 2]>,
    /// STL files rather than 3MF.
    pub stl: bool,
    #[serde(skip)]
    of: Option<(PathBuf, Box<Kept>)>,
}

fn file() -> Option<PathBuf> {
    // (Screenshot scenes and tests start from nothing, and keep nothing.)
    if cfg!(test) || std::env::var_os("PLOCEUS_SCENE").is_some() || std::env::var_os("PLOCEUS_SHOT").is_some() {
        return None;
    }
    crate::app::config_dir().map(|d| d.join("assembly.json"))
}

fn read(f: &Path) -> BTreeMap<String, Kept> {
    std::fs::read_to_string(f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

impl Kept {
    /// What `design` kept, when it is not that which is here.
    pub fn load(&mut self, design: &Path) {
        if self.of.as_ref().is_some_and(|o| o.0 == design) {
            return;
        }
        // (One that kept nothing starts from nothing, not from what the last one had.)
        if self.of.is_some() || file().is_some() {
            *self = file().and_then(|f| read(&f).remove(&design.display().to_string())).unwrap_or_default();
        }
        self.of = Some((design.to_path_buf(), Box::new(Kept { of: None, ..self.clone() })));
    }

    /// Write it when it changed.
    pub fn save(&mut self, design: &Path) {
        let now = Kept { of: None, ..self.clone() };
        if self.of.as_ref().is_none_or(|o| o.0 != design || *o.1 == now) {
            return;
        }
        if let Some(f) = file()
            && let Err(e) = write(&f, design, &now)
        {
            eprintln!("[assembly] couldn't save {}: {e}", f.display());
        }
        self.of = Some((design.to_path_buf(), Box::new(now)));
    }
}

fn write(f: &Path, design: &Path, k: &Kept) -> std::io::Result<()> {
    let mut all = read(f);
    let key = design.display().to_string();
    if *k == Kept::default() {
        all.remove(&key);
    } else {
        all.insert(key, k.clone());
    }
    let dir = f.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut t = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut t, &all)?;
    t.persist(f).map(|_| ()).map_err(|e| e.error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_design_keeps_its_own() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a/assembly.json");
        let k = Kept { ready: ["Nut M4".to_string()].into(), color: Some(2), bed: Some([180.0, 180.0]), stl: true, of: None };
        write(&f, Path::new("/x/one.weave"), &k).unwrap();
        write(&f, Path::new("/x/two.weave"), &Kept { stl: true, ..Default::default() }).unwrap();
        assert_eq!(read(&f)["/x/one.weave"], k);
        assert_eq!(read(&f).len(), 2);
        // Back to how it starts: nothing to keep.
        write(&f, Path::new("/x/one.weave"), &Kept::default()).unwrap();
        assert_eq!(read(&f).len(), 1);
    }
}
