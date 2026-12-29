//! What an exported file says of itself: what it is for, which design and version it is from, its
//! parts as they were, and what to do to make it again. It is written into the file, where the format
//! has a place for it that other programs leave alone, and all of them into `exports.json` beside
//! the files. That is only for speed: where it is lost, they are read from the files again. (Nobody's
//! name, address or folder goes in: these files are given away.)

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::assemble::plan::Way;
use crate::icons;

/// What a file is for: a folder in `exports`, in the Files tab.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Printed,
    Cut,
    Bent,
    Machined,
    Molded,
    Cast,
    Hardware,
    Drawings,
    Simulations,
    Whole,
    Zip,
    #[default]
    #[serde(other)]
    Other,
}

impl Kind {
    pub const ALL: [Kind; 12] =
        [Kind::Printed, Kind::Cut, Kind::Bent, Kind::Machined, Kind::Molded, Kind::Cast, Kind::Hardware, Kind::Drawings, Kind::Simulations, Kind::Whole, Kind::Zip, Kind::Other];

    pub fn of(w: Way) -> Kind {
        match w {
            Way::Printed => Kind::Printed,
            Way::Cut => Kind::Cut,
            Way::Bent => Kind::Bent,
            Way::Machined => Kind::Machined,
            Way::Moulded => Kind::Molded,
            Way::Cast => Kind::Cast,
            Way::Hardware => Kind::Hardware,
        }
    }

    /// Its name, which is its folder's too.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Printed => Way::Printed.title(),
            Kind::Cut => Way::Cut.title(),
            Kind::Bent => Way::Bent.title(),
            Kind::Machined => Way::Machined.title(),
            Kind::Molded => Way::Moulded.title(),
            Kind::Cast => Way::Cast.title(),
            Kind::Hardware => Way::Hardware.title(),
            Kind::Drawings => "Drawings",
            Kind::Simulations => "Simulations",
            Kind::Whole => "Whole design",
            Kind::Zip => "To send",
            Kind::Other => "Other",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Kind::Printed => Way::Printed.icon(),
            Kind::Cut => Way::Cut.icon(),
            Kind::Bent => Way::Bent.icon(),
            Kind::Machined => Way::Machined.icon(),
            Kind::Molded => Way::Moulded.icon(),
            Kind::Cast => Way::Cast.icon(),
            Kind::Hardware => Way::Hardware.icon(),
            Kind::Drawings => icons::RULER,
            Kind::Simulations => icons::ACTIVITY,
            Kind::Whole => icons::BOX,
            Kind::Zip => icons::ARCHIVE,
            Kind::Other => icons::FILE,
        }
    }

    /// What a file with no record is taken for: by the folder it is in, or what kind of file it is.
    fn guess(file: &str) -> Kind {
        let folder = file.split_once('/').map(|f| f.0);
        if let Some(k) = Kind::ALL.into_iter().find(|k| folder == Some(k.title())) {
            return k;
        }
        match ext(file).as_str() {
            "3mf" | "stl" | "obj" => Kind::Printed,
            "dxf" => Kind::Cut,
            "step" | "stp" => Kind::Whole,
            "pdf" => Kind::Drawings,
            "csv" => Kind::Hardware,
            "zip" => Kind::Zip,
            "md" if file.contains(" checks ") => Kind::Simulations,
            _ => Kind::Other,
        }
    }
}

/// What a file's name ends with, in small letters.
pub fn ext(file: &str) -> String {
    Path::new(file).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// A part as it was when it was written out, in figures that change with its shape.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Shape {
    pub name: String,
    pub count: usize,
    /// How large it is, mm.
    pub size: [f64; 3],
    /// Its volume, its surface, how many sides it has, and how its corners are spread.
    pub sum: Vec<f64>,
}

impl Shape {
    fn same(&self, o: &Shape) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-3 + 1e-4 * a.abs().max(b.abs());
        self.sum.len() == o.sum.len() && self.size.iter().zip(&o.size).chain(self.sum.iter().zip(&o.sum)).all(|(a, b)| near(*a, *b))
    }
}

/// All that a file depends on: made again of the same, it comes out the same.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stamp {
    pub shapes: Vec<Shape>,
    /// The rest of it: materials, colours, the size of the bed, what is on a list.
    pub also: Vec<String>,
}

/// How a file stands to the design as it is now.
#[derive(Clone, PartialEq, Debug)]
pub enum Stand {
    /// Made again it would be the same.
    Fresh,
    /// What changed, and how.
    Old(String, String),
    /// What it is of is not in the design any more.
    Gone,
    /// It does not say, or the design has not built.
    Unknown,
}

impl Stamp {
    /// Against what it would be `now`.
    pub fn against(&self, now: &Stamp) -> Stand {
        let size = |s: &Shape| s.size.map(|v| crate::assemble::plan::num((v * 10.0).round() / 10.0)).join(" × ");
        let changed: Vec<(&Shape, &Shape)> = self.shapes.iter().filter_map(|s| now.shapes.iter().find(|n| n.name == s.name).filter(|n| !s.same(n)).map(|n| (s, n))).collect();
        let left: Vec<&Shape> = self.shapes.iter().filter(|s| !now.shapes.iter().any(|n| n.name == s.name)).collect();
        let came: Vec<&Shape> = now.shapes.iter().filter(|n| !self.shapes.iter().any(|s| s.name == n.name)).collect();
        let count = |n: usize, one: &str| if n == 1 { one.to_string() } else { format!("{n} parts") };
        if let [(was, is)] = changed[..]
            && left.is_empty()
            && came.is_empty()
        {
            let said = if size(was) == size(is) { "It is as large as before, in another shape.".to_string() } else { format!("It was {} mm, and is {} mm now.", size(was), size(is)) };
            return Stand::Old(format!("{} has changed since", was.name), said);
        }
        if !changed.is_empty() || !left.is_empty() || !came.is_empty() {
            let all: Vec<&Shape> = changed.iter().map(|c| c.0).chain(left.iter().copied()).chain(came.iter().copied()).collect();
            let mut said = vec![];
            for (n, what) in [(changed.len(), "changed"), (came.len(), "new"), (left.len(), "gone")] {
                if n > 0 {
                    said.push(format!("{n} {what}"));
                }
            }
            return Stand::Old(format!("{} changed since", count(all.len(), &format!("{} has", all[0].name)).replace(" parts", " parts have")), format!("{}.", said.join(", ")));
        }
        if let Some((a, b)) = self.shapes.iter().zip(&now.shapes).find(|(a, b)| a.count != b.count) {
            return Stand::Old("There are more or fewer of it since".into(), format!("{} was needed {}, and is {} now.", a.name, times(a.count), times(b.count)));
        }
        if self.also != now.also {
            let what: Vec<&str> = now.also.iter().filter(|a| !self.also.contains(a)).map(String::as_str).filter(|a| a.len() < 60).take(2).collect();
            return Stand::Old("The design has changed since".into(), if what.is_empty() { "What it says is not the same any more.".into() } else { format!("Now: {}.", what.join(", ")) });
        }
        Stand::Fresh
    }
}

fn times(n: usize) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

/// What a file says of itself.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// Where it is in the folder, with `/`. (Not in the file: that may be moved.)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub file: String,
    #[serde(rename = "for")]
    pub kind: Kind,
    /// What makes it again (`assemble::files::Piece`); nothing where only a person can.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub title: String,
    pub note: String,
    /// What whoever makes it asks: what each is called, and it.
    pub facts: Vec<(String, String)>,
    pub design: String,
    /// The version of the design it is from: its first line and its id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<(String, String)>,
    pub stamp: Stamp,
    /// When, in seconds since 1970.
    pub made: i64,
    /// How large the file is: another by the same name is not this one.
    #[serde(skip_serializing_if = "is_zero")]
    pub bytes: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// What the record starts with, in a file.
const TAG: &str = "ploceus:record";

impl Record {
    /// Itself as it goes in a file: in plain letters, for formats that have no others.
    pub fn note(&self) -> String {
        let bare = Record { file: String::new(), bytes: 0, ..self.clone() };
        let mut out = String::new();
        for c in serde_json::to_string(&bare).unwrap_or_default().chars() {
            if c.is_ascii() {
                out.push(c);
            } else {
                c.encode_utf16(&mut [0; 2]).iter().for_each(|u| out += &format!("\\u{u:04x}"));
            }
        }
        out
    }
}

/// Lines of `s`, none longer than some programs read.
fn pieces(s: &str) -> impl Iterator<Item = &str> {
    s.as_bytes().chunks(200).map(|c| std::str::from_utf8(c).expect("plain letters"))
}

/// `data`, a file of the kind `ext`, with `note` in it where that kind has a place for one. (A PDF is
/// written with it.)
pub fn put(ext: &str, mut data: Vec<u8>, note: &str) -> Vec<u8> {
    match ext {
        // Another line of what the file is, which programs show at the most.
        "step" => {
            let start = b"FILE_DESCRIPTION(('Ploceus model'";
            if let Some(at) = find(&data, start) {
                let lines: String = std::iter::once(TAG).chain(pieces(note)).map(|l| format!(",\n'{}'", l.replace('\\', "\\\\").replace('\'', "''"))).collect();
                data.splice(at + start.len()..at + start.len(), lines.into_bytes());
            }
            data
        }
        // Remarks, before anything that is cut.
        "dxf" => {
            let lines: String = std::iter::once(TAG).chain(pieces(note)).map(|l| format!("999\n{l}\n")).collect();
            [lines.into_bytes(), data].concat()
        }
        // The remark of the archive, which is the last thing in it. (A 3MF is one.)
        "3mf" | "zip" => {
            let say = format!("{TAG}{note}");
            if say.len() <= u16::MAX as usize && data.ends_with(&[0, 0]) {
                data.truncate(data.len() - 2);
                data.extend((say.len() as u16).to_le_bytes());
                data.extend(say.bytes());
            }
            data
        }
        _ => data,
    }
}

/// What is in an archive: each file and how large it is.
pub fn inside(data: &[u8]) -> Option<Vec<(String, u64)>> {
    let from = data.len().saturating_sub(u16::MAX as usize + 22);
    let end = data[from..].windows(4).rposition(|w| w == b"PK\x05\x06")? + from;
    let two = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize);
    let four = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
    let (n, mut at) = (two(end + 10)?, four(end + 16)?);
    let mut out = vec![];
    for _ in 0..n {
        if data.get(at..at + 4)? != b"PK\x01\x02" {
            return None;
        }
        let name = two(at + 28)?;
        out.push((String::from_utf8_lossy(data.get(at + 46..at + 46 + name)?).into_owned(), four(at + 24)? as u64));
        at += 46 + name + two(at + 30)? + two(at + 32)?;
    }
    Some(out)
}

/// What is written of it in a file.
pub fn get(ext: &str, data: &[u8]) -> Option<Record> {
    let text = match ext {
        "step" | "stp" => {
            let head = String::from_utf8_lossy(&data[..find(data, b"ENDSEC;")?]);
            let from = head.find(&format!("'{TAG}'"))? + TAG.len() + 2;
            let mut out = String::new();
            let mut rest = head[from..].chars().peekable();
            let mut open = false;
            while let Some(c) = rest.next() {
                match c {
                    '\'' if open && rest.peek() == Some(&'\'') => out.extend(rest.next()),
                    '\'' => open = !open,
                    '\\' if open && rest.peek() == Some(&'\\') => out.extend(rest.next()),
                    c if open => out.push(c),
                    ')' => break,
                    _ => {}
                }
            }
            out
        }
        "dxf" => {
            let head = String::from_utf8_lossy(data);
            let mut lines = head.lines();
            let mut out = String::new();
            let mut on = false;
            while let (Some("999"), Some(l)) = (lines.next().map(str::trim), lines.next()) {
                if on {
                    out += l;
                }
                on |= l == TAG;
            }
            out
        }
        "3mf" | "zip" => {
            let from = data.len().saturating_sub(u16::MAX as usize + 22);
            let at = data[from..].windows(4).rposition(|w| w == b"PK\x05\x06")? + from + 22;
            String::from_utf8_lossy(data.get(at..)?).strip_prefix(TAG)?.to_string()
        }
        "pdf" => {
            let start = b"/Ploceus <FEFF";
            let at = find(data, start)? + start.len();
            let hex: Vec<char> = data[at..].iter().take_while(|b| **b != b'>').map(|b| *b as char).collect();
            let units: Vec<u16> = hex.chunks(4).filter_map(|c| u16::from_str_radix(&c.iter().collect::<String>(), 16).ok()).collect();
            String::from_utf16(&units).ok()?
        }
        _ => return None,
    };
    serde_json::from_str(&text).ok()
}

fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    let first = *what.first()?;
    let mut from = 0;
    while let Some(i) = data[from..].iter().position(|b| *b == first) {
        if data[from + i..].starts_with(what) {
            return Some(from + i);
        }
        from += i + 1;
    }
    None
}

// ---------------------------------------------------------------- the folder

/// A file in the folder.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub rec: Record,
    pub path: PathBuf,
    pub modified: SystemTime,
    /// It says what it is itself (or the index does): it is not only taken for something.
    pub told: bool,
}

impl Entry {
    /// "3MF".
    pub fn format(&self) -> String {
        ext(&self.rec.file).to_uppercase()
    }
}

/// Where the exports of the design at `path` go.
pub fn folder(path: &Path) -> PathBuf {
    path.parent().unwrap_or(Path::new(".")).join("exports")
}

const INDEX: &str = "exports.json";
/// No more files than this are looked at.
const MOST: usize = 2000;
/// A larger one is not opened for what it says of itself.
const LARGE: u64 = 256 << 20;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Index {
    about: String,
    files: Vec<Record>,
}

fn index(dir: &Path) -> Vec<Record> {
    std::fs::read(dir.join(INDEX)).ok().and_then(|b| serde_json::from_slice::<Index>(&b).ok()).unwrap_or_default().files
}

fn walk(dir: &Path, under: &str, deep: usize, out: &mut Vec<(String, std::fs::Metadata)>) {
    let Ok(all) = std::fs::read_dir(dir) else { return };
    for e in all.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // (A link may lead anywhere.)
        let (Ok(kind), false) = (e.file_type(), name.starts_with('.') || out.len() >= MOST) else { continue };
        let at = if under.is_empty() { name.clone() } else { format!("{under}/{name}") };
        if kind.is_dir() && deep > 0 {
            walk(&e.path(), &at, deep - 1, out);
        } else if kind.is_file()
            && at != INDEX
            && let Ok(m) = e.metadata()
        {
            out.push((at, m));
        }
    }
}

/// Every file in `dir`, with what it says of itself, by what it is for and then by name. `was`: what
/// was found the last time, for files that are as they were then.
pub fn scan(dir: &Path, was: &[Entry]) -> Vec<Entry> {
    let known = index(dir);
    let mut files = vec![];
    walk(dir, "", 3, &mut files);
    let mut out: Vec<Entry> = files
        .into_iter()
        .map(|(file, m)| {
            let path = dir.join(&file);
            let modified = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let kept = known.iter().find(|r| r.file == file && r.bytes == m.len()).cloned();
            let own = || (m.len() <= LARGE).then(|| std::fs::read(&path).ok()).flatten().and_then(|d| get(&ext(&file), &d));
            if kept.is_none() && let Some(e) = was.iter().find(|e| e.rec.file == file && e.modified == modified && e.rec.bytes == m.len()) {
                return e.clone();
            }
            let rec = kept.or_else(own);
            let told = rec.is_some();
            let rec = rec.unwrap_or_else(|| Record {
                kind: Kind::guess(&file),
                title: Path::new(&file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                made: modified.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
                ..Default::default()
            });
            Entry { rec: Record { file, bytes: m.len(), ..rec }, path, modified, told }
        })
        .collect();
    let place = |k: Kind| Kind::ALL.iter().position(|o| *o == k);
    out.sort_by(|a, b| (place(a.rec.kind), natural(&a.rec.title), &a.rec.file).cmp(&(place(b.rec.kind), natural(&b.rec.title), &b.rec.file)));
    out
}

/// So that "Bed 10" comes after "Bed 2".
fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out = vec![];
    let mut rest = s;
    while !rest.is_empty() {
        let n = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
        let word = rest[..n].to_lowercase();
        rest = &rest[n..];
        let d = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        out.push((rest[..d].parse().unwrap_or(0), word));
        rest = &rest[d..];
    }
    // (By the word first.)
    out.into_iter().flat_map(|(n, w)| [(0, w), (n, String::new())]).collect()
}

/// Write a file of the folder, whole or not at all.
pub fn write(dir: &Path, file: &str, data: &[u8]) -> Result<(), String> {
    let to = dir.join(file);
    let folder = to.parent().unwrap_or(dir);
    let bad = |e: std::io::Error| format!("Couldn't write {file}: {e}");
    std::fs::create_dir_all(folder).map_err(bad)?;
    let mut t = tempfile::Builder::new().prefix(".export").tempfile_in(folder).map_err(bad)?;
    t.write_all(data).map_err(bad)?;
    // (Such a file is its owner's alone; one that is made in the usual way is not.)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = t.as_file().set_permissions(std::fs::Permissions::from_mode(0o644));
    }
    t.persist(&to).map(|_| ()).map_err(|e| bad(e.error))
}

/// Put what was just written in the index, and take away what it was made in place of: a file of the
/// same thing by another name (a bed that is in another colour now). `over`: things that are not
/// made any more, by the start of their key.
pub fn keep(dir: &Path, new: &[Record], over: &str) -> Result<(), String> {
    let mut all = index(dir);
    let there = |r: &Record| std::fs::metadata(dir.join(&r.file)).is_ok_and(|m| m.is_file() && m.len() == r.bytes);
    all.retain(|r| {
        if new.iter().any(|n| n.file == r.file) || !there(r) {
            return false;
        }
        let again = !r.key.is_empty() && new.iter().any(|n| n.key == r.key);
        let past = !over.is_empty() && r.key.starts_with(over);
        // (It is as this app wrote it: nobody's work is lost.)
        !(again || past) || std::fs::remove_file(dir.join(&r.file)).is_err()
    });
    all.extend(new.iter().cloned());
    all.sort_by(|a, b| a.file.cmp(&b.file));
    let about = "What each file here is for. Ploceus reads it, and makes it again from the files if it is gone.".to_string();
    let data = serde_json::to_vec_pretty(&Index { about, files: all }).map_err(|e| e.to_string())?;
    write(dir, INDEX, &data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Record {
        let shape = Shape { name: "Leg".into(), count: 4, size: [15.7, 70.0, 5.0], sum: vec![4000.0, 2600.5, 9.0] };
        Record {
            kind: Kind::Cut,
            key: "part/leg/dxf".into(),
            title: "Leg’s \\ \"end\" (a) × 2".into(),
            note: "Birch plywood · 5 mm".into(),
            facts: (0..12).map(|i| (format!("Fact {i}"), "it's long enough to go on another line".into())).collect(),
            design: "Walking unicorn 🦄".into(),
            version: Some(("Thicker legs".into(), "4c1f2a9".into())),
            stamp: Stamp { shapes: vec![shape], also: vec!["5 mm".into()] },
            made: 1_800_000_000,
            ..Default::default()
        }
    }

    #[test]
    fn a_file_says_what_it_is_in_every_format() {
        let r = record();
        let note = r.note();
        assert!(note.is_ascii());
        let step = b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Ploceus model'),'2;1');\nENDSEC;\nDATA;\nENDSEC;\n".to_vec();
        let zip = ploceus_kernel::threemf::zip(&[("a.txt", b"a")]);
        for (ext, data) in [("step", step), ("dxf", b"  0\nSECTION\n".to_vec()), ("3mf", zip.clone()), ("zip", zip)] {
            assert_eq!(get(ext, &data), None, "{ext}");
            assert_eq!(get(ext, &put(ext, data, &note)).as_ref(), Some(&r), "{ext}");
        }
        let two = put("zip", ploceus_kernel::threemf::zip(&[("Cut/leg.dxf", b"abc"), ("b", b"")]), &note);
        assert_eq!(inside(&two), Some(vec![("Cut/leg.dxf".into(), 3), ("b".into(), 0)]));
        assert_eq!(get("pdf", &ploceus_drawing::to_pdf_with(&[], "A", Some(&note))), Some(r));
        assert_eq!(get("pdf", &ploceus_drawing::to_pdf(&[], "A")), None);
    }

    #[test]
    fn the_folder_is_read_with_and_without_its_index() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("exports");
        let mut r = record();
        let data = put("dxf", b"  0\nEOF\n".to_vec(), &r.note());
        (r.file, r.bytes) = ("Sheet cut/Leg x4.dxf".into(), data.len() as u64);
        write(&dir, &r.file, &data).unwrap();
        keep(&dir, std::slice::from_ref(&r), "").unwrap();
        write(&dir, "Walking unicorn STL/leg.stl", b"abc").unwrap();
        let all = scan(&dir, &[]);
        assert_eq!(all.iter().map(|e| (e.rec.kind, e.told)).collect::<Vec<_>>(), [(Kind::Printed, false), (Kind::Cut, true)]);
        assert_eq!(all[1].rec, r);
        // Moved, and with the index gone: it still says what it is.
        std::fs::remove_file(dir.join(INDEX)).unwrap();
        std::fs::rename(dir.join(&r.file), dir.join("for the shop.dxf")).unwrap();
        assert_eq!(scan(&dir, &[])[1].rec, Record { file: "for the shop.dxf".into(), ..r });
    }

    #[test]
    fn made_again_it_takes_the_place_of_the_last() {
        let d = tempfile::tempdir().unwrap();
        let bed = |k: usize, color: &str, n: usize| {
            let file = format!("3D printed/Bed {k} {color}.3mf");
            write(d.path(), &file, &vec![1; n]).unwrap();
            Record { file, key: format!("bed/{k}/3mf"), bytes: n as u64, ..Default::default() }
        };
        let there = || { let mut v: Vec<String> = scan(d.path(), &[]).into_iter().map(|e| e.rec.file[11..].to_string()).collect(); v.sort(); v };
        keep(d.path(), &[bed(1, "White", 5), bed(2, "White", 6), bed(3, "White", 7)], "").unwrap();
        keep(d.path(), &[bed(1, "Red", 5)], "").unwrap();
        assert_eq!(there(), ["Bed 1 Red.3mf", "Bed 2 White.3mf", "Bed 3 White.3mf"]);
        // One somebody worked on since is left alone; there are fewer beds now.
        std::fs::write(d.path().join("3D printed/Bed 2 White.3mf"), "their own").unwrap();
        keep(d.path(), &[bed(1, "Red", 5)], "bed/").unwrap();
        assert_eq!(there(), ["Bed 1 Red.3mf", "Bed 2 White.3mf"]);
    }

    #[test]
    fn it_says_what_changed() {
        let s = record().stamp;
        assert_eq!(s.against(&s), Stand::Fresh);
        let with = |f: fn(&mut Stamp)| { let mut n = s.clone(); f(&mut n); s.against(&n) };
        // (The same but for the last digit.)
        assert_eq!(with(|n| n.shapes[0].sum[0] += 1e-5), Stand::Fresh);
        let old = |a: &str, b: &str| Stand::Old(a.into(), b.into());
        assert_eq!(with(|n| n.shapes[0].size[1] = 74.0), old("Leg has changed since", "It was 15.7 × 70 × 5 mm, and is 15.7 × 74 × 5 mm now."));
        assert_eq!(with(|n| n.shapes[0].sum[1] = 2700.0), old("Leg has changed since", "It is as large as before, in another shape."));
        assert_eq!(with(|n| n.shapes.push(Shape { name: "Foot".into(), ..Default::default() })), old("Foot has changed since", "1 new."));
        assert_eq!(with(|n| n.shapes[0].count = 2), old("There are more or fewer of it since", "Leg was needed 4 times, and is twice now."));
        assert_eq!(with(|n| n.also = vec!["6 mm".into()]), old("The design has changed since", "Now: 6 mm."));
    }

    #[test]
    fn ten_comes_after_two() {
        let mut v = ["Bed 10", "Bed 2", "Arm", "bed 1"];
        v.sort_by_key(|s| natural(s));
        assert_eq!(v, ["Arm", "bed 1", "Bed 2", "Bed 10"]);
    }
}
