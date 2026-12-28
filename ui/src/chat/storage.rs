//! What the designs' chats take on the disk: how much of it is what, deleting it, and letting go of
//! pictures and files that have grown old (Settings › Agents). All of it is in a design's folder,
//! under `.ploceus`, and nothing else there is touched.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{attachments, pictures};

/// So many, and what they take, in bytes.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct Amount {
    pub(crate) count: usize,
    pub(crate) bytes: u64,
}

impl std::ops::Add for Amount {
    type Output = Amount;
    fn add(self, o: Amount) -> Amount {
        Amount { count: self.count + o.count, bytes: self.bytes + o.bytes }
    }
}

/// What the chats of one folder take.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Usage {
    pub(crate) folder: PathBuf,
    pub(crate) chats: Amount,
    pub(crate) pictures: Amount,
    pub(crate) files: Amount,
    /// When each chat was last used (unix seconds).
    pub(crate) used: Vec<i64>,
}

/// Whether a chat last `used` then goes, when those from `before` do (None: all do). One that does not
/// say when it was used stays.
pub(crate) fn goes(used: Option<i64>, before: Option<i64>) -> bool {
    before.is_none_or(|b| used.is_some_and(|u| u < b))
}

fn entries(dir: PathBuf) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(dir).into_iter().flatten().flatten()
}

fn chat_files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    entries(folder.join(".ploceus")).map(|f| f.path()).filter(|p| p.to_string_lossy().ends_with(".chats.json"))
}

fn picture_files(folder: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    entries(folder.join(pictures::FOLDER)).filter(|f| pictures::ours(&f.file_name().to_string_lossy()))
}

/// (Each file sent is in a folder named after what is in it.)
fn sent_folders(folder: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    entries(folder.join(attachments::KEPT)).filter(|f| f.file_type().is_ok_and(|k| k.is_dir()) && attachments::ours(&format!("{}/a", f.file_name().to_string_lossy())))
}

fn size(f: &std::fs::DirEntry) -> u64 {
    f.metadata().map_or(0, |m| m.len())
}

/// The folders with chats: of these designs, and of those Ploceus made.
pub(crate) fn folders(designs: &[PathBuf]) -> Vec<PathBuf> {
    let made = crate::agent::new_design_folder().parent().map(Path::to_path_buf).into_iter().flat_map(entries).map(|f| f.path());
    let mut seen = HashSet::new();
    designs.iter().filter_map(|d| d.parent().map(Path::to_path_buf)).chain(made).filter_map(|f| std::fs::canonicalize(f).ok()).filter(|f| f.join(".ploceus").is_dir() && seen.insert(f.clone())).collect()
}

/// What each takes that has any.
pub(crate) fn measure(folders: &[PathBuf]) -> Vec<Usage> {
    folders
        .iter()
        .map(|folder| {
            let mut u = Usage { folder: folder.clone(), ..Default::default() };
            for p in chat_files(folder) {
                let text = std::fs::read_to_string(p).unwrap_or_default();
                let all = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["threads"].as_array().cloned()).unwrap_or_default();
                // (A file with no chat left in it is nothing to speak of.)
                if !all.is_empty() {
                    u.chats = u.chats + Amount { count: all.len(), bytes: text.len() as u64 };
                    u.used.extend(all.iter().filter_map(|t| t["used"].as_i64()));
                }
            }
            u.pictures = picture_files(folder).fold(Amount::default(), |a, f| a + Amount { count: 1, bytes: size(&f) });
            u.files = sent_folders(folder).fold(Amount::default(), |a, d| entries(d.path()).fold(a, |a, f| a + Amount { count: 1, bytes: size(&f) }));
            u
        })
        .filter(|u| u.chats.count + u.pictures.count + u.files.count > 0)
        .collect()
}

/// Held while a chat file is written, or read to be written again: what one writes is not lost to
/// the other.
static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn writing() -> std::sync::MutexGuard<'static, ()> {
    WRITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Delete a folder's chats, for good, and their pictures and files. `open`: the chats of these designs
/// are left (the app has them, and wrote them itself).
pub(crate) fn delete(folder: &Path, open: &[PathBuf]) {
    drop_chats(folder, None, open);
    sweep(folder, 0);
}

/// Chats of `folder` last used `before` then go (None: none do), and pictures and files no chat there
/// holds any more after a day (a chat may still be about to name them).
pub(crate) fn tidy(folder: &Path, before: Option<i64>) {
    if before.is_some() {
        drop_chats(folder, before, &[]);
    }
    sweep(folder, DAY);
}

/// The time before which chats were last used that are too old now, as the settings have it.
pub(crate) fn too_old() -> Option<i64> {
    let days = crate::prefs::get().chat_days;
    (days > 0).then(|| crate::agent::unix_now() - days as i64 * DAY as i64)
}

fn drop_chats(folder: &Path, before: Option<i64>, open: &[PathBuf]) {
    let open: Vec<PathBuf> = open.iter().map(|d| crate::app::chats_path(d)).collect();
    for p in chat_files(folder).filter(|p| !open.contains(p)) {
        let _writing = writing();
        if before.is_some() {
            let Some(mut v) = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { continue };
            let Some(all) = v["threads"].as_array_mut() else { continue };
            let was = all.len();
            all.retain(|t| !goes(t["used"].as_i64(), before));
            if all.len() == was {
                continue;
            }
            if !all.is_empty() {
                // (Whole or not at all.)
                let write = || -> std::io::Result<()> {
                    let mut t = tempfile::NamedTempFile::new_in(p.parent().unwrap_or(folder))?;
                    serde_json::to_writer_pretty(&mut t, &v)?;
                    t.persist(&p).map(|_| ()).map_err(|e| e.error)
                };
                if let Err(e) = write() {
                    eprintln!("[chats] can't save {}: {e}", p.display());
                }
                continue;
            }
        }
        let _ = std::fs::remove_file(p);
    }
}

const DAY: u64 = 86400;

/// Pictures and files no chat of `folder` holds go, `unnamed` seconds after they came.
fn sweep(folder: &Path, unnamed: u64) {
    let mut chats = String::new();
    for p in chat_files(folder) {
        match std::fs::read_to_string(p) {
            Ok(text) => chats += &text,
            Err(_) => return,
        }
    }
    let over = |f: &std::fs::DirEntry| {
        let age = f.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).map_or(0, |e| e.as_secs());
        age >= unnamed && !chats.contains(&*f.file_name().to_string_lossy())
    };
    picture_files(folder).filter(over).for_each(|f| drop(std::fs::remove_file(f.path())));
    sent_folders(folder).filter(over).for_each(|f| drop(std::fs::remove_dir_all(f.path())));
}

/// "38 MB".
pub(crate) fn bytes(n: u64) -> String {
    match n as f64 {
        n if n < 1e3 => format!("{n} B"),
        n if n < 1e6 => format!("{:.0} KB", n / 1e3),
        n if n < 1e7 => format!("{:.1} MB", n / 1e6),
        n if n < 1e9 => format!("{:.0} MB", n / 1e6),
        n => format!("{:.1} GB", n / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aged(p: &Path, days: u64) {
        std::fs::File::open(p).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86400)).unwrap();
    }

    /// A folder with a chat that names a picture and a file, `days` old, and one of each it does not name.
    fn folder(days: u64) -> (tempfile::TempDir, [PathBuf; 4]) {
        let dir = tempfile::tempdir().unwrap();
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|c| c.repeat(40));
        let all = [format!("{}/{a}.png", pictures::FOLDER), format!("{}/{b}.png", pictures::FOLDER), format!("{}/{c}", attachments::KEPT), format!("{}/{d}", attachments::KEPT)].map(|p| dir.path().join(p));
        for (n, p) in all.iter().enumerate() {
            std::fs::create_dir_all(if n < 2 { p.parent().unwrap() } else { p }).unwrap();
            let file = if n < 2 { p.clone() } else { p.join("spec.pdf") };
            std::fs::write(&file, vec![0; 1000]).unwrap();
            aged(p, days);
        }
        std::fs::write(dir.path().join("arm.weave"), "").unwrap();
        std::fs::write(dir.path().join(".ploceus/arm.weave.chats.json"), format!(r#"{{"threads": [{{"p": "{a}.png", "f": "{c}/spec.pdf"}}]}}"#)).unwrap();
        std::fs::write(dir.path().join(".ploceus/other.json"), "mine").unwrap();
        std::fs::write(dir.path().join(pictures::FOLDER).join("mine.png"), "mine").unwrap();
        (dir, all)
    }

    #[test]
    #[cfg(unix)]
    fn what_no_chat_names_goes_after_a_day() {
        for (days, left) in [(0, [true; 4]), (30, [true, false, true, false]), (4000, [true, false, true, false])] {
            let (dir, all) = folder(days);
            tidy(dir.path(), None);
            assert_eq!(all.each_ref().map(|p| p.exists()), left, "{days} days");
            assert!(dir.path().join(pictures::FOLDER).join("mine.png").exists());
        }
        // With chats that can't be read nothing is known of what they name.
        let (dir, all) = folder(30);
        std::fs::write(dir.path().join(".ploceus/b.weave.chats.json"), [0xff, 0xfe]).unwrap();
        tidy(dir.path(), None);
        assert!(all.iter().all(|p| p.exists()));
    }

    #[test]
    fn it_is_measured_and_deleted() {
        let (dir, all) = folder(0);
        let me = || measure(&[dir.path().to_path_buf()]);
        let there = || all.each_ref().map(|p| p.exists());
        let chats = |text: String| std::fs::write(dir.path().join(".ploceus/arm.weave.chats.json"), text).unwrap();
        let [a, b, c] = ["a", "b", "c"].map(|c| c.repeat(40));
        chats(format!(r#"{{"version": 1, "threads": [{{"id": 1, "used": 100, "p": "{a}.png", "f": "{c}/spec.pdf"}}, {{"id": 2, "used": 200, "p": "{b}.png"}}, {{"id": 3}}]}}"#));
        let u = me().remove(0);
        assert_eq!((u.chats.count, u.used, u.pictures, u.files), (3, vec![100, 200], Amount { count: 2, bytes: 2000 }, Amount { count: 2, bytes: 2000 }));
        all.iter().for_each(|p| aged(p, 2));
        // None is that old: only what no chat has goes.
        tidy(dir.path(), Some(100));
        assert_eq!((me()[0].chats.count, there()), (3, [true, true, true, false]));
        // One is, and what only it had goes with it.
        tidy(dir.path(), Some(150));
        assert_eq!((me()[0].used.clone(), me()[0].chats.count, there()), (vec![200], 2, [false, true, false, false]));
        // The chats of an open design are the app's to delete.
        delete(dir.path(), &[dir.path().join("arm.weave")]);
        assert_eq!(me()[0].chats.count, 2);
        // What can't be read is not taken for old, and goes with all.
        chats("half".into());
        tidy(dir.path(), Some(i64::MAX));
        assert!(dir.path().join(".ploceus/arm.weave.chats.json").exists());
        delete(dir.path(), &[]);
        assert!(me().is_empty() && !dir.path().join(".ploceus/arm.weave.chats.json").exists());
        for kept in ["arm.weave", ".ploceus/other.json", ".ploceus/pictures/mine.png"] {
            assert!(dir.path().join(kept).exists(), "{kept}");
        }
    }

    #[test]
    fn folders_are_told_once() {
        let (dir, _) = folder(0);
        let bare = tempfile::tempdir().unwrap();
        let found = folders(&[dir.path().join("arm.weave"), dir.path().join("b.weave"), bare.path().join("c.weave")]);
        assert_eq!(found.iter().filter(|f| **f == std::fs::canonicalize(dir.path()).unwrap()).count(), 1);
        assert!(!found.contains(&std::fs::canonicalize(bare.path()).unwrap()));
        assert_eq!([999, 38_400, 2_140_000, 38_000_000, 1_250_000_000].map(bytes), ["999 B", "38 KB", "2.1 MB", "38 MB", "1.2 GB"]);
    }
}
