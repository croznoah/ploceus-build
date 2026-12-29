//! A new design while the agent still writes it: the parts whose text is whole are built and shown
//! as they come. Nothing is asked of them (no checks, no motion), and nothing is written to disk;
//! the file's own build takes over once there is one.

use std::path::PathBuf;
use std::sync::mpsc;

use crate::data::ModelKind;
use crate::real::{self, Build};

/// What one design shows of a file being written.
pub struct Draft {
    /// What it showed before, for when nothing comes of it.
    pub before: ModelKind,
    /// What is shown of it, once a part is there.
    pub shown: Option<ModelKind>,
    /// When it began, and when each of its parts came.
    pub since: f64,
    pub came: Vec<(&'static str, f64)>,
    /// Since when nobody works on it any more.
    pub idle: Option<f64>,
    /// How much of the text the last build was of.
    built: usize,
    file: String,
    job: Option<mpsc::Receiver<Build>>,
}

impl Draft {
    pub fn new(before: ModelKind, now: f64) -> Self {
        Self { before, shown: None, since: now, came: vec![], idle: None, built: 0, file: String::new(), job: None }
    }

    /// Build what is whole of `text`, if there is more of it than was built, and take in what was.
    /// True when there is something new to show.
    pub fn step(&mut self, ctx: &egui::Context, file: &str, text: &str, folder: Option<PathBuf>, now: f64) -> bool {
        let new = self.take(now);
        if self.file != file {
            (self.file, self.built) = (file.to_string(), 0);
        }
        let ready = whole(text);
        if self.job.is_none() && ready.len() > self.built {
            self.built = ready.len();
            let (tx, rx) = mpsc::channel();
            let (src, ctx) = (ready.to_string(), ctx.clone());
            let ran = std::thread::Builder::new().name("ploceus-draft".into()).spawn(move || {
                // (Half a design may be wrong in ways a whole one is not: then this says nothing.)
                if let Ok(b) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| real::sketch(&src, folder.as_deref()))) {
                    let _ = tx.send(b);
                }
                ctx.request_repaint();
            });
            self.job = ran.is_ok().then_some(rx);
        }
        new
    }

    /// Take in a build that is done: true when it is to be shown.
    pub fn take(&mut self, now: f64) -> bool {
        let Some(rx) = &self.job else { return false };
        let b = match rx.try_recv() {
            Ok(b) => b,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.job = None;
                return false;
            }
        };
        self.job = None;
        // (A line further down may break a part for a moment: what there is stays.)
        let had = self.shown.and_then(real::get).map_or(0, |b| b.parts.len());
        if b.parts.is_empty() || b.parts.len() < had {
            return false;
        }
        for p in &b.parts {
            if !self.came.iter().any(|c| c.0 == p.name) {
                self.came.push((p.name, now));
            }
        }
        self.shown = Some(real::register(b));
        true
    }
}

/// The start of a design's text up to where its last whole `{…}` ends.
fn whole(text: &str) -> &str {
    let (mut depth, mut end) = (0i32, 0);
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '/' if chars.peek().is_some_and(|n| n.1 == '/') => {
                for (_, c) in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                // (To the end of the line at most: inches are written `3/4"`.)
                let mut ahead = chars.clone();
                let close = ahead.by_ref().take_while(|n| n.1 != '\n').position(|n| n.1 == '"');
                if let Some(n) = close {
                    for _ in 0..=n {
                        chars.next();
                    }
                }
            }
            '{' | '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = i + 1;
                }
            }
            _ => {}
        }
    }
    &text[..end]
}

/// The design file a shell command writes in itself (`cat > design.weave <<'E'`), the last of them,
/// and what there is of its text. (Not a rough shape tried out in a folder for that.)
pub fn in_command(command: &str) -> Option<(&str, &str)> {
    let mut found = None;
    let mut at = 0;
    let mut lines = command.split_inclusive('\n');
    while let Some(line) = lines.next() {
        at += line.len();
        let Some((_, tag)) = line.split_once("<<") else { continue };
        let tag = tag.trim_start_matches('-').trim_start().split([' ', '\n', '>', ';', '|']).next().unwrap_or_default().trim_matches(['\'', '"']);
        if tag.is_empty() || !line.ends_with('\n') {
            continue;
        }
        let from = at;
        let mut to = at;
        for l in lines.by_ref() {
            at += l.len();
            if l.trim_end() == tag {
                break;
            }
            to = at;
        }
        let file = line.split([' ', '>', '<', ';', '\n']).map(|w| w.trim_matches(['\'', '"'])).find(|w| w.ends_with(".weave"));
        let adds = line.contains(">>");
        if let Some(f) = file.filter(|f| !adds && of_design(f)) {
            found = Some((f, &command[from..to]));
        }
    }
    found
}

/// Whether a file is one of the design, and not in a folder for trying things.
pub fn of_design(file: &str) -> bool {
    !file.starts_with("/tmp/") && !file.split('/').rev().skip(1).any(|d| matches!(d, "scratch" | "concepts" | "tmp" | "test" | "tests"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_built_up_to_its_last_whole_part() {
        let a = "design d \"a { b\"\nparam w = 3/4\" // it's {\npart a {\n  b = box(1, [2, 3], h: 1) at {x: 1}\n}";
        assert_eq!(whole(&format!("{a}\npart b {{\n  c = box(1")), a);
        assert_eq!(whole(a), a);
        assert_eq!(whole("design d \"d\"\npart a {\n  b = box(1, 1, h: 1) at {x: 1}\n"), "");
    }

    #[test]
    fn the_design_a_command_writes_is_found_while_it_is_written() {
        assert_eq!(in_command("mkdir -p a; cat > design.weave <<'E'\npart a {\n}\npart"), Some(("design.weave", "part a {\n}\npart")));
        assert_eq!(in_command("cat <<EOF > \"x/lid.weave\"\npart a {}\nEOF\nploceus build x/lid.weave"), Some(("x/lid.weave", "part a {}\n")));
        for no in ["cat > scratch/a.weave <<'E'\npart a {}\n", "cat > note.md <<'E'\n", "cat > design.weave <<'E", "ploceus build a.weave", "cat >> design.weave <<'E'\npart b {}\n"] {
            assert_eq!(in_command(no), None, "{no}");
        }
    }

    #[test]
    fn parts_come_as_they_are_written() {
        let ctx = egui::Context::default();
        let text = "design d \"d\"\nparam w = 20\npart a material PLA { b = box(w, w, h: 5) }\npart b material PLA { b = box(w, w, h: 5) at {z: 5} }\ncheck height(a) == 5\n";
        let mut d = Draft::new(ModelKind::Empty, 0.0);
        let mut parts = vec![];
        for n in [40, text.find("part b").unwrap() + 9, text.len()] {
            d.step(&ctx, "design.weave", &text[..n], None, n as f64);
            for _ in 0..500 {
                if d.job.is_none() || d.take(n as f64) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            parts.push(d.shown.and_then(real::get).map_or(0, |b| b.parts.len()));
        }
        assert_eq!(parts, [0, 1, 2]);
        assert!(d.came[0].1 < d.came[1].1);
        let b = d.shown.and_then(real::get).unwrap();
        assert!(b.partial && b.checks.is_empty());
    }
}
