//! One shape for every result the build reports: refusals and warnings (from the evaluator and
//! the checks after the build), `check` lines, and the facts it measured or simulated (notes).
//!
//! A [`Finding`] has a stable code (listed in [`crate::codes`]), a level, where it happens (part,
//! feature, face, the file and line, a point in the world), the message and the fix. The digest
//! prints each one as `level[CODE] where: message`, then the location and `= fix:`; `--json`
//! gives them in full. Agents learn this one shape for everything the build says.

use crate::{CheckReport, Model};
use panda_lang::diag::{Diag, Severity, locate};

/// How a result went: refused, warned, a check's outcome, or a fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// Not built: what failed is missing from the design.
    Error,
    /// Built, but probably not what was meant.
    Warning,
    /// A `check` that does not hold.
    Fail,
    /// A `check` that holds.
    Pass,
    /// A `check` that could not be measured (why is in the message).
    Skip,
    /// A look goal, judged in the picture.
    Look,
    /// A fact the build found or simulated.
    Note,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Fail => "FAIL",
            Level::Pass => "pass",
            Level::Skip => "skip",
            Level::Look => "look",
            Level::Note => "note",
        }
    }
    /// Something the agent must act on.
    pub fn is_problem(self) -> bool {
        matches!(self, Level::Error | Level::Warning | Level::Fail)
    }
}

/// Where a result happens; every field is optional, and filled when the build knows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Where {
    pub part: Option<String>,
    pub feature: Option<String>,
    /// A face, as written in the language (`body.side(+x)`).
    pub face: Option<String>,
    /// The file and 1-based line and column of the line that caused it.
    pub file: Option<String>,
    pub line: Option<usize>,
    pub col: Option<usize>,
    /// A point in the world (mm) where it happens.
    pub point: Option<[f64; 3]>,
}

impl Where {
    /// `box.vents`, `box`, or empty.
    pub fn path(&self) -> String {
        match (&self.part, &self.feature) {
            (Some(p), Some(f)) => format!("{p}.{f}"),
            (Some(p), None) => p.clone(),
            (None, Some(f)) => f.clone(),
            (None, None) => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub code: &'static str,
    pub level: Level,
    pub at: Where,
    pub message: String,
    pub fix: Option<String>,
}

impl Finding {
    /// The one-line head every result shares: `level[CODE] where: message`.
    pub fn head(&self) -> String {
        let path = self.at.path();
        if path.is_empty() || self.message.contains(&format!("`{path}`")) {
            format!("{}[{}] {}", self.level.as_str(), self.code, self.message)
        } else {
            format!("{}[{}] {path}: {}", self.level.as_str(), self.code, self.message)
        }
    }

    /// The whole result as text: the head, then where it is and the fix, one per line.
    pub fn render(&self) -> String {
        let mut o = self.head();
        o.push('\n');
        if let (Some(f), Some(l)) = (&self.at.file, self.at.line) {
            o += &format!("  --> {f}:{l}:{}\n", self.at.col.unwrap_or(1));
        }
        if let Some(fix) = &self.fix {
            o += &format!("   = fix: {fix}\n");
        }
        o
    }
}

/// Every result of a build, in the order the digest shows them: errors, warnings, checks, notes.
pub fn findings(m: &Model, src: &str, file: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for sev in [Severity::Error, Severity::Warning] {
        for d in m.diags.iter().filter(|d| d.severity == sev) {
            out.push(from_diag(m, d, src, file));
        }
    }
    out.extend(m.checks.iter().map(from_check));
    let parts: Vec<&str> = m.parts.iter().map(|p| p.name.as_str()).collect();
    out.extend(m.notes.iter().map(|n| {
        let mut f = from_note(n);
        f.at.part = ticks(n).find_map(|t| parts.iter().find(|p| **p == t.split('.').next().unwrap_or(t)).map(|p| p.to_string()));
        f
    }));
    out
}

/// A refusal or warning as a finding: nothing of it is lost (the code, path, message, fix and
/// the line it is on), and a point it names is picked out.
pub fn from_diag(m: &Model, d: &Diag, src: &str, file: &str) -> Finding {
    let (part, feature) = match &d.path {
        Some(p) => match p.split_once('.') {
            Some((a, b)) => (Some(a.to_string()), Some(b.to_string())),
            None => (Some(p.clone()), None),
        },
        None => (None, None),
    };
    let (fname, text, off) = match m.sources.file_of(d.span) {
        Some(f) => (f.path.clone(), f.text.as_str(), (d.span.start - f.base) as usize),
        None => (file.to_string(), src, d.span.start as usize),
    };
    let (line, col, _) = locate(text, off);
    Finding {
        code: d.code,
        level: if d.severity == Severity::Error { Level::Error } else { Level::Warning },
        at: Where { part, feature, face: face_in(&d.message), file: Some(fname), line: Some(line), col: Some(col + 1), point: point_in(&d.message) },
        message: d.message.clone(),
        fix: d.fix.clone(),
    }
}

/// A `check` line's result as a finding.
pub fn from_check(c: &CheckReport) -> Finding {
    let level = match c.pass {
        _ if c.look.is_some() => Level::Look,
        Some(true) => Level::Pass,
        Some(false) => Level::Fail,
        None => Level::Skip,
    };
    // A failed check may end its detail with what to change (`…; fix: …`).
    let (detail, fix) = match c.detail.split_once("; fix: ") {
        Some((d, f)) if c.pass == Some(false) => (d.to_string(), Some(f.to_string())),
        _ => (c.detail.clone(), None),
    };
    let message = if detail.is_empty() { c.text.clone() } else { format!("{}  ({})", c.text, detail) };
    let target = first_arg(&c.text);
    let (part, feature) = match target.as_deref().and_then(|t| t.split_once('.')) {
        Some((p, f)) => (Some(p.to_string()), Some(f.split('.').next().unwrap_or(f).to_string())),
        None => (target, None),
    };
    Finding { code: check_code(&c.text), level, at: Where { part, feature, point: point_in(&c.detail), ..Where::default() }, message, fix }
}

/// A fact (a note) as a finding: its code by what it is about, and the point it names. (The
/// part it is about is filled in by [`findings`], which knows the parts' names.)
pub fn from_note(n: &str) -> Finding {
    Finding { code: note_code(n), level: Level::Note, at: Where { point: point_in(n), ..Where::default() }, message: n.to_string(), fix: None }
}

/// The names in backticks in a text.
fn ticks(s: &str) -> impl Iterator<Item = &str> {
    s.split('`').skip(1).step_by(2)
}

/// The code of a `check` line, by the check or measure it uses.
pub fn check_code(text: &str) -> &'static str {
    let t = text.trim();
    let name: String = t.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    let called = t[name.len()..].trim_start().starts_with('(');
    if !called {
        return "C0001";
    }
    match name.as_str() {
        "single_solid" => "C0101",
        "fits_bed" => "C0102",
        "plugs_in" => "C0103",
        "installs_over" => "C0120",
        "lands" => "C0104",
        "looks" => "C0105",
        "meshes" => "C0150",
        "min_wall" => "C0201",
        "gap" => "C0202",
        "volume" => "C0203",
        "width" => "C0204",
        "depth" => "C0205",
        "height" => "C0206",
        "top" => "C0207",
        "bottom" => "C0208",
        "visible" => "C0209",
        "tip_angle" => "C0210",
        "water_held" => "C0211",
        "moves" => "C0212",
        "mass" => "C0213",
        "stackup" | "stackup_rss" => "C0214",
        "assembles" => "C0110",
        "assembly_order" => "C0111",
        "clearance" => "C0217",
        "seated" => "C0106",
        "latched" => "C0107",
        "deflection" => "C0301",
        "stress" => "C0302",
        "safety_factor" => "C0303",
        "buckling" => "C0304",
        "fatigue" => "C0305",
        "creep" => "C0306",
        "snap_strain" => "C0307",
        "hinge_strain" => "C0308",
        "pullout" => "C0309",
        "strip_torque" => "C0310",
        "bearing" => "C0311",
        "overhang_area" => "C0218",
        "printed_mass" => "C0215",
        "filament" => "C0216",
        "printable" => "C0108",
        "min" | "max" | "abs" | "sqrt" => "C0001",
        other => crate::physics::check_code(other).unwrap_or("C0999"),
    }
}

/// The code of a note, by the words it starts with.
pub fn note_code(n: &str) -> &'static str {
    const BY_START: &[(&str, &str)] = &[
        ("checked:", "N0100"),
        ("hollows with nothing modelled in them", "N0101"),
        ("stands on the table", "N0102"),
        ("printer:", "N0103"),
        ("print:", "N0604"),
        ("material:", "N0602"),
        ("plates:", "N0603"),
        ("gaps between parts:", "N0110"),
        ("sharp outside edges", "N0111"),
        ("outline:", "N0112"),
        ("screws:", "N0200"),
        ("hardware:", "N0201"),
        ("bill of materials:", "N0202"),
        ("threads ", "N0203"),
        ("motion:", "N0300"),
        ("snaps:", "N0301"),
        ("snap hooks:", "N0307"),
        ("cable:", "N0308"),
        ("print in place:", "N0302"),
        ("gears:", "N0650"),
        ("springs:", "N0651"),
        ("hinges:", "N0652"),
        ("flexures:", "N0653"),
        ("infill:", "N0654"),
        ("comes apart:", "N0655"),
        ("drops:", "N0303"),
        ("dropped:", "N0304"),
        ("stability:", "N0305"),
        ("wheels:", "N0306"),
        ("mate:", "N0310"),
        ("mechanism:", "N0311"),
        ("sketch ", "N0400"),
        ("downstream:", "N0500"),
        ("recovery:", "N0501"),
        ("structural:", "N0600"),
        ("stress concentration:", "N0601"),
    ];
    BY_START.iter().find(|(s, _)| n.starts_with(s)).map(|(_, c)| *c).or_else(|| crate::physics::note_code(n)).unwrap_or("N0999")
}

/// A face the message names as one: "face `body.top`" (or "`body.top` was split").
fn face_in(s: &str) -> Option<String> {
    let tick = |i: usize| {
        let after = &s[i..];
        let b = after.find('`')?;
        let t = &after[..b];
        (t.contains('.') && !t.contains(' ')).then(|| t.to_string())
    };
    if let Some(i) = s.find("face `") {
        return tick(i + 6);
    }
    let i = s.find('`')?;
    let t = tick(i + 1)?;
    s[i + 1 + t.len() + 1..].starts_with(" was split").then_some(t)
}

/// The first argument of a check (`min_wall(box, lid) >= 2` → `box`).
fn first_arg(text: &str) -> Option<String> {
    let open = text.find('(')?;
    let arg: String = text[open + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.')).collect();
    (!arg.is_empty() && arg.chars().next().is_some_and(|c| c.is_ascii_alphabetic())).then_some(arg)
}

/// The first point written `(x, y, z)` in a text.
pub fn point_in(s: &str) -> Option<[f64; 3]> {
    let mut rest = s;
    while let Some(a) = rest.find('(') {
        let after = &rest[a + 1..];
        if let Some(b) = after.find(')') {
            let nums: Vec<Option<f64>> = after[..b].split(',').map(|x| x.trim().parse::<f64>().ok()).collect();
            if nums.len() == 3 && nums.iter().all(Option::is_some) {
                return Some([nums[0].unwrap(), nums[1].unwrap(), nums[2].unwrap()]);
            }
        }
        rest = after;
    }
    None
}

/// The findings as a JSON array.
pub fn json(fs: &[Finding]) -> String {
    let s = |t: &str| {
        let mut o = String::from("\"");
        for c in t.chars() {
            match c {
                '"' => o += "\\\"",
                '\\' => o += "\\\\",
                '\n' => o += "\\n",
                c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
                c => o.push(c),
            }
        }
        o + "\""
    };
    let opt = |v: &Option<String>| v.as_deref().map_or("null".to_string(), s);
    let items: Vec<String> = fs
        .iter()
        .map(|f| {
            format!(
                "{{\"code\":{},\"level\":{},\"part\":{},\"feature\":{},\"face\":{},\"file\":{},\"line\":{},\"col\":{},\"at\":{},\"message\":{},\"fix\":{}}}",
                s(f.code),
                s(f.level.as_str()),
                opt(&f.at.part),
                opt(&f.at.feature),
                opt(&f.at.face),
                opt(&f.at.file),
                f.at.line.map_or("null".into(), |l| l.to_string()),
                f.at.col.map_or("null".into(), |l| l.to_string()),
                f.at.point.map_or("null".into(), |p| format!("[{},{},{}]", p[0], p[1], p[2])),
                s(&f.message),
                opt(&f.fix)
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}
