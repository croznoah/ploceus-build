//! Located diagnostics with a concrete fix, rendered like a compiler error.
//! These are written for an LLM to act on in one step: what, where, and what to change.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Span {
        Span { start: start as u32, end: end as u32 }
    }
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start.min(other.start), end: self.end.max(other.end) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diag {
    pub severity: Severity,
    /// Stable code, e.g. "E0101".
    pub code: &'static str,
    /// Feature path the problem belongs to, e.g. "box.nuts", when there is one.
    pub path: Option<String>,
    pub message: String,
    pub span: Span,
    /// Short note shown under the caret.
    pub label: Option<String>,
    pub fix: Option<String>,
    /// For a refusal that came from the kernel: the kernel's record of it in one line (the
    /// operation, the stage that found it, the faces involved and the numbers), shown as
    /// `= kernel: …` under the fix.
    pub kernel: Option<String>,
    /// The failure's signature (operation/stage/kind[entity kinds]): what `ploceus reduce`
    /// keeps the same.
    pub signature: Option<String>,
    /// The whole list a long message shows only the start of, one item per line: printed as
    /// `   - …` lines under the fix, which the digest keeps only when asked for
    /// (`--detail <code or path>`), and given whole in `--json`.
    pub detail: Option<String>,
}

impl Diag {
    pub fn error(code: &'static str, message: impl Into<String>, span: Span) -> Diag {
        Diag { severity: Severity::Error, code, path: None, message: message.into(), span, label: None, fix: None, kernel: None, signature: None, detail: None }
    }
    pub fn warning(code: &'static str, message: impl Into<String>, span: Span) -> Diag {
        Diag { severity: Severity::Warning, ..Diag::error(code, message, span) }
    }
    pub fn label(mut self, l: impl Into<String>) -> Diag {
        self.label = Some(l.into());
        self
    }
    pub fn fix(mut self, f: impl Into<String>) -> Diag {
        self.fix = Some(f.into());
        self
    }
    /// The kernel's record of the failure: its summary line and signature.
    pub fn kernel(mut self, summary: impl Into<String>, signature: impl Into<String>) -> Diag {
        self.kernel = Some(summary.into());
        self.signature = Some(signature.into());
        self
    }
    pub fn detail(mut self, d: impl Into<String>) -> Diag {
        self.detail = Some(d.into());
        self
    }
    pub fn path(mut self, p: impl Into<String>) -> Diag {
        self.path = Some(p.into());
        self
    }

    /// Render against the source, e.g.
    /// ```text
    /// error[E0201] box.posts: unknown argument `dia` for cylinder
    ///   --> enclosure.weave:12:20
    ///    |  posts = add cylinder(dia: 7, h: standoff_h) on cavity.floor
    ///    |                       ^^^ cylinder takes d, r, h
    ///    = fix: write d: 7
    /// ```
    pub fn render(&self, src: &str, file: &str) -> String {
        let (line_no, col, line) = locate(src, self.span.start as usize);
        let kind = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let mut out = format!("{kind}[{}]", self.code);
        if let Some(p) = &self.path {
            out += &format!(" {p}:");
        }
        out += &format!(" {}\n  --> {file}:{line_no}:{}\n", self.message, col + 1);
        let trimmed = line.trim_start();
        let shift = line.len() - trimmed.len();
        out += &format!("   |  {trimmed}\n");
        let width = ((self.span.end - self.span.start) as usize).clamp(1, line.len().saturating_sub(col).max(1));
        let pad = col.saturating_sub(shift);
        out += &format!("   |  {}{}", " ".repeat(pad), "^".repeat(width));
        if let Some(l) = &self.label {
            out += &format!(" {l}");
        }
        out.push('\n');
        if let Some(f) = &self.fix {
            out += &format!("   = {}: {f}\n", fix_label(f));
        }
        if let Some(k) = &self.kernel {
            out += &format!("   = kernel: {k}\n");
        }
        for l in self.detail.iter().flat_map(|d| d.lines()) {
            out += &format!("   - {l}\n");
        }
        out
    }
}

/// What a fix line starts with: `fix` where a change in it was tried on the design, clears the
/// problem and spoils nothing else, `tried` where all that was offered was tried and none clears
/// it, else `idea`, a thing to weigh: nobody has tried it, or it costs what it says.
pub fn fix_label(fix: &str) -> &'static str {
    if fix.starts_with(NOTHING_WORKS) {
        "tried"
    } else if clears(fix) {
        "fix"
    } else {
        "idea"
    }
}

/// Whether something in `fix` was tried, clears the problem and spoils nothing else.
pub fn clears(fix: &str) -> bool {
    let costly = fix.matches(BUT_THEN).count();
    fix.matches("(tried: ").count() > costly || costly == 0 && fix.contains("(built and checked")
}

/// After a change that clears the problem and spoils something else, which it goes on to name.
pub const BUT_THEN: &str = " (tried: it clears this, but then ";

/// How a fix line starts where nothing it offered works.
pub const NOTHING_WORKS: &str = "nothing found that works here: ";

/// (1-based line, 0-based column in bytes, line text without its line ending) of a byte offset.
pub fn locate(src: &str, offset: usize) -> (usize, usize, &str) {
    let offset = offset.min(src.len());
    let line_start = src[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line_end = src[offset..].find('\n').map_or(src.len(), |i| offset + i);
    let line_no = src[..offset].matches('\n').count() + 1;
    (line_no, offset - line_start, src[line_start..line_end].trim_end_matches('\r'))
}

/// Closest candidate by edit distance, for "did you mean" fixes: of several as close the first by the
/// alphabet, since what they come from may have no order of its own.
pub fn suggest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let mut best: Option<(&str, usize)> = None;
    for c in candidates {
        let d = edit_distance(name, c);
        let limit = (name.len().max(c.len()) / 3).max(1);
        if d <= limit && best.is_none_or(|(b, bd)| (d, c) < (bd, b)) {
            best = Some((c, d));
        }
    }
    best.map(|(c, _)| c)
}

/// Edits between two names, a swap of two neighbouring letters (`widht`) counting as one.
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev2: Vec<usize> = Vec::new();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cur[j] = cur[j].min(prev2[j - 2] + 1);
            }
        }
        prev2 = std::mem::replace(&mut prev, cur);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    #[test]
    fn of_two_names_as_close_it_is_always_the_same_one() {
        assert_eq!(super::suggest("side_x", ["side2", "side1"]), Some("side1"));
        assert_eq!(super::suggest("side_x", ["side1", "side2"]), Some("side1"));
    }

    #[test]
    fn a_line_is_quoted_without_a_windows_line_ending() {
        let src = "part a {\r\n  b = boxx(1)\r\n}\r\n";
        assert_eq!(super::locate(src, 16), (2, 6, "  b = boxx(1)"));
        assert_eq!(super::locate(src, src.find("\r\n}").unwrap()), (2, 13, "  b = boxx(1)"));
    }

    #[test]
    fn swapped_letters_are_one_edit() {
        assert_eq!(super::edit_distance("widht", "width"), 1);
        assert_eq!(super::edit_distance("yeild", "yield"), 1);
        assert_eq!(super::edit_distance("abc", "abc"), 0);
        assert_eq!(super::edit_distance("kitten", "sitting"), 3);
        assert_eq!(super::suggest("widht", ["wall", "width"]), Some("width"));
    }
}
