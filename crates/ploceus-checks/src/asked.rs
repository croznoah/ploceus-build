//! Which simulated checks are solved ([`ploceus_parts::asked`]), and the answers kept of them.

pub use ploceus_parts::asked::*;
use crate::reads::{Dep, Fp, Key};
use crate::{CheckReport, Ev, Model};
use ploceus_lang::ast::{File, Item};
use std::path::PathBuf;

const STALE: &str = "not run since the design changed; before that it ";

/// The name of a design's simulated check, when it is one: `safety_factor(arm) >= 2`.
pub fn waiting(m: &Model) -> Vec<&CheckReport> {
    m.checks.iter().filter(|c| c.waits()).collect()
}

/// Answers kept of one check, for as many states of the design.
pub const KEPT: usize = 12;

/// `{x:?}` without the places in the text: they move when a line above is changed.
pub fn placeless(x: &impl std::fmt::Debug) -> String {
    let said = format!("{x:?}");
    let (mut out, mut rest) = (String::with_capacity(said.len()), said.as_str());
    while let Some(k) = rest.find("Span {") {
        out.push_str(&rest[..k]);
        rest = rest[k..].find('}').map_or("", |e| &rest[k + e + 1..]);
    }
    out + rest
}

/// What the answers of one phase are kept with besides what each looked up itself.
pub struct Around {
    pub key: Key,
    pub run: Run,
    /// How each part prints, by its place: what a check says of a part goes by it.
    pub prints: Vec<Key>,
    pub dir: Option<PathBuf>,
    /// The folder the design is in: whose check of these words it was.
    pub of: String,
}

impl Around {
    /// (Begins the notes of what the phase reads: [`Around::done`] ends them.)
    pub fn new(ev: &Ev, file: &File, model: &Model) -> Around {
        let mut h = Fp::new("asked");
        h.int(crate::kept::program() as usize);
        // Every line that is no part and no check: loads, heat, hardware, the assembly, settings.
        for it in &file.items {
            if !matches!(it, Item::Part(_) | Item::Check { .. } | Item::Require { .. } | Item::Accept { .. } | Item::Param(_) | Item::Let { .. } | Item::Design { .. } | Item::Component(_)) {
                h.str(&placeless(it));
            }
        }
        // What they were read as, and what the build found out about how the parts hold together.
        // (A push given by how far it goes is the same push before its force is worked out.)
        let mut loads = model.loads.clone();
        for c in &mut loads {
            c.refused = None;
            c.loads.iter_mut().filter(|l| l.moved.is_some()).for_each(|l| l.magnitude = 0.0);
        }
        h.str(&placeless(&(&loads, &model.joints, &model.loop_joints, &model.welds, &model.printer)));
        h.str(&placeless(&(&model.hardware, &model.precise)));
        let mut endless: Vec<_> = ev.endless.iter().collect();
        endless.sort();
        h.debug(&(endless, &ev.held_loads, &ev.screwed, &ev.one_thing, ev.mounted));
        h.str(&placeless(&ev.bought));
        let prints = (0..ev.parts.len()).map(|i| Fp::new("print").str(&placeless(&model.prints.iter().find(|p| p.part == ev.parts[i].name))).end()).collect();
        ev.reads.begin();
        let of = ev.base_dir.as_ref().map_or_else(String::new, |d| std::fs::canonicalize(d).unwrap_or(d.clone()).display().to_string());
        Around { key: h.end(), run: ev.run.clone(), prints, dir: crate::kept::cache_dir().map(|d| d.join("asked")), of }
    }

    pub fn done(&self, ev: &Ev) {
        ev.reads.end();
    }

    /// The key of what a lookup gives now.
    pub fn now(&self, ev: &Ev, d: &Dep) -> Key {
        let k = ev.now(d);
        match d {
            Dep::Part(i) => Fp::new("part").key(k).key(self.prints.get(*i).copied().unwrap_or_default()).end(),
            Dep::Parts => self.prints.iter().fold(Fp::new("parts"), |mut h, p| { h.key(*p); h }).key(k).end(),
            _ => k,
        }
    }

    pub fn file(&self, text: &str) -> Option<PathBuf> {
        let k = Fp::new("check").str(&self.of).str(text).end();
        Some(self.dir.as_ref()?.join(format!("{:016x}{:016x}", k.0, k.1)))
    }

    /// What is said of the check without solving it: the kept answer, where it still holds, or that
    /// it is not run. `None`: it is to be solved.
    pub fn known(&self, ev: &Ev, text: &str) -> Option<CheckReport> {
        let kept = if self.run.kept || !self.run.wants(text) { self.file(text).map(|f| read(&f)).unwrap_or_default() } else { Vec::new() };
        let said = |pass, detail| Some(CheckReport { text: text.into(), pass, detail, look: None });
        if let Some(k) = kept.iter().rev().find(|k| k.around == self.key && k.read.iter().all(|(d, was)| self.now(ev, d) == *was)) {
            return said(k.pass, k.detail.clone());
        }
        if self.run.wants(text) {
            return None;
        }
        let before = |k: &Kept| format!("{STALE}{}: {}", match k.pass { Some(true) => "passed", Some(false) => "FAILED", None => "had no answer" }, short(&k.detail));
        said(None, kept.last().map_or(NOT_RUN.into(), before))
    }

    /// The check was solved: `r`, with the warnings that came with it.
    /// (`also`: what was looked up for it elsewhere than in `ev`.)
    pub fn keep(&self, ev: &Ev, r: &CheckReport, warned: &[ploceus_lang::Diag], also: Vec<Dep>) {
        // (Work done ahead is on a design that is not all there yet: the build itself keeps what it says.)
        if ploceus_kernel::par::is_spare() {
            return;
        }
        crate::running::answered(r);
        // (One that was stopped is no answer to keep.)
        if r.detail.contains("did not finish within its budget") || r.detail.contains("processor time") {
            return;
        }
        let Some(f) = self.file(&r.text) else { return };
        let mut detail = r.detail.clone();
        for w in warned {
            detail += &format!("; {}: {}", w.code, w.message);
        }
        // (What the checks before it in this build looked up is its own too: what they found is
        // used again without being looked up again.)
        let read: Vec<(Dep, Key)> = ev.reads.so_far().into_iter().chain(also).map(|d| (self.now(ev, &d), d)).map(|(k, d)| (d, k)).collect();
        // (Every check looks up the part it is about: with no notes, nothing would tell when it changed.)
        if !read.iter().any(|(d, _)| matches!(d, Dep::Part(_) | Dep::Parts)) {
            return;
        }
        keep(&f, Kept { around: self.key, pass: r.pass, detail, read });
    }
}

/// The first of what was said, for one line.
pub fn short(s: &str) -> String {
    match s.char_indices().nth(110) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.into(),
    }
}

pub struct Kept {
    pub around: Key,
    pub pass: Option<bool>,
    pub detail: String,
    pub read: Vec<(Dep, Key)>,
}

pub fn hex(k: Key) -> String {
    format!("{:016x}{:016x}", k.0, k.1)
}

pub fn unhex(s: &str) -> Option<Key> {
    Some((u64::from_str_radix(s.get(..16)?, 16).ok()?, u64::from_str_radix(s.get(16..32)?, 16).ok()?))
}

pub fn dep(d: &Dep) -> String {
    match d {
        Dep::Var(n) => format!("v{n}"),
        Dep::Vars => "V".into(),
        Dep::Name(n) => format!("n{n}"),
        Dep::Names => "N".into(),
        Dep::Comp(n) => format!("c{n}"),
        Dep::Part(i) => format!("p{i}"),
        Dep::Count => "#".into(),
        Dep::Parts => "P".into(),
        Dep::File(p) => format!("f{}", p.display()),
        Dep::Text => "T".into(),
    }
}

pub fn undep(s: &str) -> Option<Dep> {
    let rest = || s[1..].to_string();
    Some(match s.chars().next()? {
        'v' => Dep::Var(rest()),
        'V' => Dep::Vars,
        'n' => Dep::Name(rest()),
        'N' => Dep::Names,
        'c' => Dep::Comp(rest()),
        'p' => Dep::Part(s[1..].parse().ok()?),
        '#' => Dep::Count,
        'P' => Dep::Parts,
        'f' => Dep::File(rest().into()),
        'T' => Dep::Text,
        _ => return None,
    })
}

/// One answer to a line: what it is kept with, whether it passed, what it looked up, what it says.
pub fn line(k: &Kept) -> String {
    let plain = |s: &str| s.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t");
    let read: Vec<String> = k.read.iter().map(|(d, x)| format!("{} {}", hex(*x), plain(&dep(d)))).collect();
    format!("{}\t{}\t{}\t{}\n", hex(k.around), match k.pass { Some(true) => '+', Some(false) => '-', None => '?' }, plain(&k.detail), read.join("\t"))
}

pub fn unplain(s: &str) -> String {
    let (mut out, mut it) = (String::new(), s.chars());
    while let Some(c) = it.next() {
        match (c, c == '\\') {
            (_, true) => match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(x) => out.push(x),
                None => {}
            },
            (c, _) => out.push(c),
        }
    }
    out
}

pub fn read(f: &std::path::Path) -> Vec<Kept> {
    let Ok(s) = std::fs::read_to_string(f) else { return Vec::new() };
    let one = |l: &str| {
        let mut it = l.split('\t');
        let around = unhex(it.next()?)?;
        let pass = match it.next()? {
            "+" => Some(true),
            "-" => Some(false),
            "?" => None,
            _ => return None,
        };
        let detail = unplain(it.next()?);
        // (One lookup that cannot be read, and it is not known whether the answer still holds.)
        let read = it.filter(|x| !x.is_empty()).map(|x| Some((undep(&unplain(x.get(33..)?))?, unhex(x)?))).collect::<Option<Vec<_>>>()?;
        Some(Kept { around, pass, detail, read })
    };
    s.lines().filter_map(one).collect()
}

pub fn keep(f: &std::path::Path, k: Kept) {
    let mut all = read(f);
    all.retain(|x| x.around != k.around || x.read != k.read);
    all.push(k);
    let from = all.len().saturating_sub(KEPT);
    let said: String = all[from..].iter().map(line).collect();
    // (Whole or not at all: another command may be reading it.)
    let part = f.with_extension(format!("part{}", std::process::id()));
    let _ = f.parent().map(std::fs::create_dir_all);
    if std::fs::write(&part, said).is_ok() {
        let _ = std::fs::rename(&part, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_names_a_check_whole() {
        let c = "safety_factor(arm, case: lean) >= 2";
        for w in ["safety_factor", "arm", "safety_factor(arm", "check safety_factor(arm, case: lean) >= 2", "lean", "safety_factor( arm,case:lean )"] {
            assert!(names(w, c), "{w}");
        }
        for w in ["safety", "factor", "ar", "arms", "", "stress"] {
            assert!(!names(w, c), "{w}");
        }
        assert!(!names("arm", "stress(arm_2) <= 3 MPa") && names("arm[1]", "stress(arm[1]) <= 3 MPa") && !names("arm", "stress(arm[1]) <= 3 MPa"));
    }

    #[test]
    fn an_answer_is_read_as_it_was_kept() {
        let k = Kept { around: (1, u64::MAX), pass: None, detail: "a\tb\\n\nc".into(), read: vec![(Dep::Var("w\td".into()), (3, 4)), (Dep::Parts, (5, 6)), (Dep::Part(12), (7, 8))] };
        let f = std::env::temp_dir().join(format!("ploceus_asked_{}", std::process::id()));
        std::fs::write(&f, line(&k)).unwrap();
        let got = read(&f);
        let _ = std::fs::remove_file(&f);
        assert_eq!(got.len(), 1);
        assert!(got[0].around == k.around && got[0].pass == k.pass && got[0].detail == k.detail && got[0].read == k.read);
    }
}
