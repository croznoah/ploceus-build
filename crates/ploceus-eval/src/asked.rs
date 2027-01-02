//! Which of a design's simulated checks a build solves, and the answers kept from before.
//!
//! What a check of the shapes says is known as soon as the parts are built. One that is simulated
//! (strength, heat, air, motion with momentum) takes from seconds to minutes, so `ploceus build`
//! solves none: it says what each said before, if nothing that answer was worked out from has
//! changed, and else that it is not run. `ploceus test` solves them, all or those it names. How a
//! check is solved is the same whichever way it is asked for.
//!
//! An answer is kept with everything that was looked up for it ([`crate::reads`]), and with the
//! design's loads, joints, hardware and settings whole. It is told again only where all of that
//! would be the same now, by the same program.

use crate::reads::{Dep, Fp, Key};
use crate::{CheckReport, Ev, Model};
use ploceus_lang::ast::{File, Item};
use std::path::PathBuf;

/// Names what is worked out of a design's heat without a check, as if it were one.
pub const HEAT: &str = "heat";

/// Which simulated checks are solved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    All,
    /// Those these words name: a check's own text or the start of it (`safety_factor`,
    /// `safety_factor(arm)`), or a part it is about (`arm`).
    Named(Vec<String>),
    None,
}

/// How a build goes about its simulated checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub solve: Which,
    /// Whether an answer kept from before does for those, where it still holds. (For the others it
    /// always does.)
    pub kept: bool,
}

impl Run {
    /// Every check solved here and now.
    pub fn all() -> Run {
        Run { solve: Which::All, kept: false }
    }
    /// None solved: what is known already.
    pub fn known() -> Run {
        Run { solve: Which::None, kept: true }
    }
    /// Those named (all, where none is), unless they were solved before and still hold.
    pub fn named(words: &[String]) -> Run {
        Run { solve: if words.is_empty() { Which::All } else { Which::Named(words.to_vec()) }, kept: true }
    }
    /// Those named solved here and now, and of the others what is known already.
    pub fn again(words: &[String]) -> Run {
        Run { kept: false, ..Run::named(words) }
    }
    /// Whether it works out how warm everything gets, as told of a design with heat in it and no
    /// check of it: when all is solved, or by the word [`HEAT`].
    pub(crate) fn heat(&self) -> bool {
        match &self.solve {
            Which::All => true,
            Which::None => false,
            Which::Named(words) => words.iter().any(|w| w == HEAT),
        }
    }
    /// Whether it solves this check.
    pub(crate) fn wants(&self, text: &str) -> bool {
        match &self.solve {
            Which::All => true,
            Which::None => false,
            Which::Named(words) => words.iter().any(|w| names(w, text)),
        }
    }
    /// A key of it, for what is kept of whole builds.
    pub(crate) fn key(&self) -> String {
        format!("{self:?}")
    }
}

/// Whether what was typed names this check.
pub fn names(word: &str, check: &str) -> bool {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let (w, c) = (bare(word.trim().trim_start_matches("check ")), bare(check));
    if w.is_empty() {
        return false;
    }
    let part_of = |c: char| c.is_alphanumeric() || matches!(c, '_' | '[' | ']');
    // (`safety` is not `safety_factor`, and `arm` is not `arm_2`.)
    c.match_indices(&w).any(|(i, _)| {
        let after = c[i + w.len()..].chars().next();
        let before = c[..i].chars().next_back();
        (w.ends_with(')') || !after.is_some_and(part_of)) && !before.is_some_and(part_of)
    })
}

thread_local! {
    static NOW: std::cell::RefCell<Run> = const { std::cell::RefCell::new(Run { solve: Which::All, kept: false }) };
}

/// Runs `f`, whose builds on this thread go about their simulated checks like `run`.
pub fn with<R>(run: Run, f: impl FnOnce() -> R) -> R {
    struct Back(Run);
    impl Drop for Back {
        fn drop(&mut self) {
            NOW.set(self.0.clone());
        }
    }
    let _back = Back(NOW.replace(run));
    f()
}

/// Set to `off`, nothing is simulated: for practice runs of an agent, where only the shape is
/// looked at. No answer is made up for a check; it stays without one, and is told so.
pub const SWITCH: &str = "PLOCEUS_SIMULATION";

/// Whether that is so.
pub fn off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| std::env::var(SWITCH).is_ok_and(|v| v == "off"))
}

/// What is said where something would have been simulated.
pub const OFF: &str = "simulation is switched off in this session, so strength, heat and motion cannot be known here. Nothing is wrong with the design or the command, and asking again, for one check or of a stand-in, changes nothing. Leave these checks in the design, size by hand (and by the quick figures of `ploceus build`, where it has any for the shape), and say in your reply that they were not solved";

/// How builds on this thread go about them.
pub(crate) fn now() -> Run {
    if off() {
        return Run::known();
    }
    NOW.with_borrow(Run::clone)
}

/// Begins what is said of a check nobody has solved yet.
pub(crate) const NOT_RUN: &str = "not run";
/// Begins what is said of one solved before something it was worked out from changed.
const STALE: &str = "not run since the design changed; before that it ";

impl CheckReport {
    /// Simulated, and not solved for the design as it is.
    pub fn waits(&self) -> bool {
        self.pass.is_none() && self.look.is_none() && self.detail.starts_with(NOT_RUN)
    }
}

/// The name of a design's simulated check, when it is one: `safety_factor(arm) >= 2`.
pub fn waiting(m: &Model) -> Vec<&CheckReport> {
    m.checks.iter().filter(|c| c.waits()).collect()
}

// ---------------------------------------------------------------------------------------
// Kept answers

/// Answers kept of one check, for as many states of the design.
const KEPT: usize = 12;

/// `{x:?}` without the places in the text: they move when a line above is changed.
fn placeless(x: &impl std::fmt::Debug) -> String {
    let said = format!("{x:?}");
    let (mut out, mut rest) = (String::with_capacity(said.len()), said.as_str());
    while let Some(k) = rest.find("Span {") {
        out.push_str(&rest[..k]);
        rest = rest[k..].find('}').map_or("", |e| &rest[k + e + 1..]);
    }
    out + rest
}

/// What the answers of one phase are kept with besides what each looked up itself.
pub(crate) struct Around {
    key: Key,
    run: Run,
    /// How each part prints, by its place: what a check says of a part goes by it.
    prints: Vec<Key>,
    dir: Option<PathBuf>,
    /// The folder the design is in: whose check of these words it was.
    of: String,
}

impl Around {
    /// (Begins the notes of what the phase reads: [`Around::done`] ends them.)
    pub fn new(ev: &Ev, file: &File, model: &Model) -> Around {
        let mut h = Fp::new("asked");
        h.int(crate::kept::program() as usize);
        // Every line that is no part and no check: loads, heat, hardware, what moves, settings.
        for it in &file.items {
            if !matches!(it, Item::Part(_) | Item::Check { .. } | Item::Require { .. } | Item::Accept { .. } | Item::Group { .. } | Item::Assembly { .. } | Item::Param(_) | Item::Let { .. } | Item::Design { .. } | Item::Component(_)) {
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
        h.str(&placeless(&(&loads, &model.joints, &model.loop_joints, &(&model.welds, &model.glues), &model.printer)));
        h.str(&placeless(&(&model.hardware, &model.precise)));
        let mut endless: Vec<_> = ev.endless.iter().collect();
        endless.sort();
        h.debug(&(endless, &ev.held_loads, &ev.screwed, &ev.one_thing, ev.mounted));
        h.str(&placeless(&ev.bought));
        let prints = (0..ev.parts.len()).map(|i| Fp::new("print").str(&placeless(&model.prints.iter().find(|p| p.part == ev.parts[i].name))).end()).collect();
        ev.reads.begin();
        let of = ev.base_dir.as_ref().map_or_else(String::new, |d| std::fs::canonicalize(d).unwrap_or(d.clone()).display().to_string());
        Around { key: h.end(), run: ev.run.clone(), prints, dir: crate::sim::fea::cache_dir().map(|d| d.join("asked")), of }
    }

    pub fn done(&self, ev: &Ev) {
        ev.reads.end();
    }

    /// The key of what a lookup gives now.
    fn now(&self, ev: &Ev, d: &Dep) -> Key {
        let k = ev.now(d);
        match d {
            Dep::Part(i) => Fp::new("part").key(k).key(self.prints.get(*i).copied().unwrap_or_default()).end(),
            Dep::Parts => self.prints.iter().fold(Fp::new("parts"), |mut h, p| { h.key(*p); h }).key(k).end(),
            _ => k,
        }
    }

    fn file(&self, text: &str) -> Option<PathBuf> {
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
fn short(s: &str) -> String {
    match s.char_indices().nth(110) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.into(),
    }
}

struct Kept {
    around: Key,
    pass: Option<bool>,
    detail: String,
    read: Vec<(Dep, Key)>,
}

fn hex(k: Key) -> String {
    format!("{:016x}{:016x}", k.0, k.1)
}

fn unhex(s: &str) -> Option<Key> {
    Some((u64::from_str_radix(s.get(..16)?, 16).ok()?, u64::from_str_radix(s.get(16..32)?, 16).ok()?))
}

fn dep(d: &Dep) -> String {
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

fn undep(s: &str) -> Option<Dep> {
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
fn line(k: &Kept) -> String {
    let plain = |s: &str| s.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t");
    let read: Vec<String> = k.read.iter().map(|(d, x)| format!("{} {}", hex(*x), plain(&dep(d)))).collect();
    format!("{}\t{}\t{}\t{}\n", hex(k.around), match k.pass { Some(true) => '+', Some(false) => '-', None => '?' }, plain(&k.detail), read.join("\t"))
}

fn unplain(s: &str) -> String {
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

fn read(f: &std::path::Path) -> Vec<Kept> {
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

fn keep(f: &std::path::Path, k: Kept) {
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
