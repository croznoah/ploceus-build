//! Edits by name: change a design without rewriting its file (`ploceus edit`, and the MCP `edit`
//! tool). An agent names what to change (`box.cavity`, a param, `check:min_wall`, `line:12`) and
//! how (replace, insert after or before, append to a block, delete, rename, set a value); the
//! parser's spans say exactly which text that is, so everything else in the file, comments and
//! layout included, stays byte for byte as it was.
//!
//! An edit that would break the file is refused, and the file is left alone: text that does not
//! parse, a rename to a name already taken, a delete of something other lines still use (they
//! are listed), a name that is not there (with a did-you-mean and what is there).

use ploceus_lang::Span;
use ploceus_lang::lexer::{Tok, Token, lex};
use ploceus_lang::ast::{Clause, Expr, ExprKind, Feature, FeatureOp, File, Going, Group, Ident, Item};

/// One edit.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Put `text` where the target is (a feature's line keeps its trailing comment).
    Replace { target: String, text: String },
    /// New line(s) after the target, at its indentation.
    InsertAfter { target: String, text: String },
    /// New line(s) before the target, at its indentation.
    InsertBefore { target: String, text: String },
    /// New line(s) at the end of a block: a part, component, assembly, loadcase, sketch,
    /// `printer` or variant.
    Append { target: String, text: String },
    /// Remove the target's lines.
    Delete { target: String },
    /// A new name for a feature, param, let, part, component, sketch, loadcase or variant,
    /// with every reference to it updated.
    Rename { target: String, to: String },
    /// A new value: a param or let (`wall`), a named argument of a feature's shape
    /// (`box.base.h`), or a field of `printer` or a variant (`printer.nozzle`, `small.width`).
    Set { target: String, value: String },
}

pub const OPS: &[&str] = &["replace", "insert-after", "insert-before", "append", "delete", "rename", "set"];

impl Op {
    /// An edit from its op word, target and text (the new text, the new name or the value).
    pub fn new(op: &str, target: &str, text: Option<&str>) -> Result<Op, String> {
        let target = target.trim().to_string();
        if target.is_empty() {
            return Err(format!("`{op}` needs a target: a feature (`box.cavity`), a param, `check:<words of the check>` or `line:<n>`"));
        }
        let shown = target.clone();
        let need = |what: &str| text.map(str::to_string).ok_or_else(|| format!("`{op} {shown}` needs {what}"));
        let norm = op.trim().to_ascii_lowercase().replace('_', "-");
        Ok(match norm.as_str() {
            "replace" => Op::Replace { target, text: need("the new text")? },
            "insert-after" | "insert" | "after" => Op::InsertAfter { target, text: need("the text to insert")? },
            "insert-before" | "before" => Op::InsertBefore { target, text: need("the text to insert")? },
            "append" | "add" => Op::Append { target, text: need("the text to append")? },
            "delete" | "remove" => Op::Delete { target },
            "rename" => Op::Rename { target, to: need("the new name")?.trim().to_string() },
            "set" => Op::Set { target, value: need("the value")?.trim().to_string() },
            _ => {
                let near = ploceus_lang::diag::suggest(&norm, OPS.iter().copied());
                let dym = near.map_or(String::new(), |n| format!("did you mean `{n}`? "));
                return Err(format!("no edit `{op}`: {dym}edits are {}", OPS.join(", ")));
            }
        })
    }

    fn target(&self) -> &str {
        match self {
            Op::Replace { target, .. }
            | Op::InsertAfter { target, .. }
            | Op::InsertBefore { target, .. }
            | Op::Append { target, .. }
            | Op::Delete { target }
            | Op::Rename { target, .. }
            | Op::Set { target, .. } => target,
        }
    }
}

/// What a target names.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// A feature of a part (or a component): its owner's name.
    Feature { owner: String, component: bool },
    Param,
    Let,
    Part,
    Component,
    Sketch,
    Loadcase,
    Variant,
    Material,
    Printer,
    Motion,
    Assembly,
    /// A `motion` line, by the part it moves.
    Joint,
    /// A check, require, hardware, load, use or include line (by its words or number).
    Line(&'static str),
    /// A line of the file by its number.
    RawLine,
}

#[derive(Clone, Debug)]
struct Target {
    kind: Kind,
    /// The name it has (for a feature, the feature's own name).
    name: String,
    /// The text it is.
    span: Span,
    /// Its name as written where it is defined (renames start here).
    name_span: Option<Span>,
}

impl Target {
    fn shown(&self) -> String {
        match &self.kind {
            Kind::Feature { owner, .. } => format!("`{owner}.{}`", self.name),
            Kind::Line(k) => format!("{k} `{}`", self.name),
            Kind::RawLine => format!("line {}", self.name),
            k => format!("{} `{}`", format!("{k:?}").to_lowercase(), self.name),
        }
    }
}

/// The result of applying edits: the new source and one line per edit saying what changed.
pub struct Applied {
    pub src: String,
    pub said: Vec<String>,
}

/// Apply `ops` in order to `src`. Each is found by name in the source as the one before left
/// it. Any refusal refuses them all (the caller keeps the file as it was).
pub fn apply(src: &str, ops: &[Op], dir: Option<&std::path::Path>) -> Result<Applied, String> {
    let (_, before) = ploceus_lang::parser::parse(src);
    let before_resolve = resolve_errors(src, dir);
    let mut cur = src.to_string();
    let mut said = Vec::new();
    for (k, op) in ops.iter().enumerate() {
        let (next, what) = apply_one(&cur, op).map_err(|e| if ops.len() > 1 { format!("edit {} of {}: {e}", k + 1, ops.len()) } else { e })?;
        let (_, diags) = ploceus_lang::parser::parse(&next);
        if diags.len() > before.len() {
            let shown: Vec<String> = diags.iter().take(3).map(|d| d.render(&next, "the edited file")).collect();
            return Err(format!("{what} would leave the file unreadable, so nothing was changed:\n{}", shown.join("")));
        }
        if matches!(op, Op::Rename { .. }) {
            let after = resolve_errors(&next, dir);
            if after > before_resolve {
                let (diags, sources) = crate::check_in(&next, dir);
                let shown: Vec<String> = diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).take(3).map(|d| sources.render(d, &next, "the edited file")).collect();
                return Err(format!("{what} would leave names that no longer resolve, so nothing was changed:\n{}", shown.join("")));
            }
        }
        said.push(what);
        cur = next;
    }
    // A file written with CRLF line ends keeps them on the lines the edits put in.
    let n = src.matches('\n').count();
    if n > 0 && src.matches("\r\n").count() == n {
        cur = cur.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    Ok(Applied { src: cur, said })
}

/// What goes when something is deleted together with all that needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cleared {
    /// The design without them.
    pub src: String,
    /// The other features and parts that went, as `part.feature` or `part`, in the order they are
    /// written.
    pub with: Vec<String>,
    /// How many other lines went: checks, screws and mates of what is gone.
    pub lines: usize,
}

/// Delete `target` (a feature or a part) and everything that stands on it: the features built on
/// its sides, those built on them, and the checks, hardware and mates that name any of them. What
/// needs it and cannot go by itself (a `let` other things use) refuses it all.
pub fn clear(src: &str, target: &str) -> Result<Cleared, String> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let first = find(src, &file, target)?;
    if !matches!(first.kind, Kind::Feature { .. } | Kind::Part) {
        return Err(format!("{} is not a feature or a part", first.shown()));
    }
    let all = targets(src, &file);
    let holds = |s: Span, t: Span| s.start <= t.start && t.end <= s.end;
    let of = |t: &Target| match &t.kind {
        Kind::Feature { owner, .. } => format!("{owner}.{}", t.name),
        _ => t.name.clone(),
    };
    let mut gone = vec![first.clone()];
    let mut lines: Vec<Span> = vec![];
    let mut next = 0;
    while let Some(t) = gone.get(next).cloned() {
        next += 1;
        for (at, who) in references(src, &file, &t) {
            if gone.iter().any(|g| holds(g.span, at)) || lines.iter().any(|l| holds(*l, at)) {
                continue;
            }
            if let Some(f) = all.iter().find(|f| matches!(f.kind, Kind::Feature { .. }) && holds(f.span, at)) {
                gone.push(f.clone());
            } else if let Some(j) = all.iter().find(|j| j.kind == Kind::Joint && holds(j.span, at)) {
                lines.push(j.span);
            } else if let Some(i) = file.items.iter().find(|i| line_kind(i).is_some() && holds(i.span(), at)) {
                lines.push(i.span());
            } else {
                return Err(format!("{} is used by {who}", t.shown()));
            }
        }
        // (A warning weighed and kept is of what it names.)
        let me = of(&t);
        lines.extend(file.items.iter().filter_map(|i| match i {
            Item::Accept { path: Some(p), span, .. } if p.name == me || p.name.strip_prefix(&me).is_some_and(|r| r.starts_with('.')) => Some(*span),
            _ => None,
        }));
    }
    let mut spans: Vec<Span> = gone.iter().map(|t| t.span).chain(lines.iter().copied()).collect();
    spans.sort_by_key(|s| std::cmp::Reverse(s.start));
    spans.dedup();
    let mut out = src.to_string();
    for s in &spans {
        out = without(&out, *s);
    }
    for t in gone.iter().filter(|t| t.kind == Kind::Part) {
        out = unstep(&ungroup(&out, &t.name), &t.name);
    }
    let mut with: Vec<&Target> = gone[1..].iter().collect();
    with.sort_by_key(|t| t.span.start);
    Ok(Cleared { src: out, with: with.into_iter().map(of).collect(), lines: spans.len() - gone.len() })
}

/// Where the design's groups name a part: the group, and its name there.
fn grouped<'a>(file: &'a File, part: &'a str) -> impl Iterator<Item = (Span, &'a Ident)> {
    groups(file).flat_map(move |g| g.parts.iter().filter(move |p| p.name == part).map(move |p| (g.span, p)))
}

/// All the groups of a file, each after the one it is written in.
fn groups(file: &File) -> impl Iterator<Item = &Group> {
    file.items.iter().filter_map(|i| if let Item::Group(g) = i { Some(g) } else { None }).flat_map(Group::all)
}

/// `src` with a part that is gone taken out of its group. (A group with nothing left in it goes.)
fn ungroup(src: &str, part: &str) -> String {
    let (file, _) = ploceus_lang::parser::parse(src);
    let Some((group, name)) = grouped(&file, part).next() else { return src.to_string() };
    // (And the one that is in, where that is all it has.)
    let empty = |g: &&Group| g.parts.len() + g.groups.len() == 1;
    let mut bare = groups(&file).find(|g| g.span == group).filter(empty);
    while let Some(up) = bare.and_then(|b| groups(&file).find(|g| g.groups.iter().any(|i| i.span == b.span))).filter(empty) {
        bare = Some(up);
    }
    if let Some(g) = bare {
        return without(src, g.span);
    }
    unlisted(src, name.span)
}

/// `src` without one name of a list with commas.
fn unlisted(src: &str, name: Span) -> String {
    let (from, to) = (name.start as usize, name.end as usize);
    let line = line_bounds(src, name);
    // With the comma after it, or the one before the last.
    let after = &src[to..];
    let blank = |c: char| c == ' ' || c == '\t';
    let next = after.trim_start_matches(blank);
    let (from, to) = match next.strip_prefix(',') {
        Some(rest) => (from, src.len() - rest.trim_start_matches(blank).len()),
        None => {
            let before = src[..from].trim_end();
            (if before.ends_with(',') { before.len() - 1 } else { from }, to)
        }
    };
    // (A line it had to itself goes too.)
    if from >= line.0 && src[line.0..from].trim().is_empty() && only_comment(&src[to.min(line.1)..line.1]) {
        let end = if src[line.1..].starts_with('\n') { line.1 + 1 } else { line.1 };
        return format!("{}{}", &src[..line.0], &src[end..]);
    }
    format!("{}{}", &src[..from], &src[to..])
}

/// The steps of the design's assembly that name a part, and its name there.
fn goes_in<'a>(file: &'a File, part: &str) -> Vec<(&'a Going, &'a Ident)> {
    fn look<'a>(of: &'a [Going], part: &str, out: &mut Vec<(&'a Going, &'a Ident)>) {
        for l in of {
            match l {
                Going::Step { goes, .. } => out.extend(goes.iter().filter(|g| g.name == part).map(|g| (l, g))),
                Going::Make { lines, .. } => look(lines, part, out),
                Going::Check { .. } => {}
            }
        }
    }
    let mut out = vec![];
    for i in &file.items {
        if let Item::Assembly { lines, .. } = i {
            look(lines, part, &mut out);
        }
    }
    out
}

/// `src` with a part that is gone taken out of the assembly. (A step of nothing else goes.)
fn unstep(src: &str, part: &str) -> String {
    let (file, _) = ploceus_lang::parser::parse(src);
    match goes_in(&file, part).first() {
        Some((Going::Step { goes, span, .. }, _)) if goes.len() == 1 => without(src, *span),
        Some((_, name)) => unlisted(src, name.span),
        None => src.to_string(),
    }
}

/// `src` without the lines of `span`, or without only that where there is more on them.
fn without(src: &str, span: Span) -> String {
    let (start, end) = line_bounds(src, span);
    if src[start..span.start as usize].trim().is_empty() && only_comment(&src[span.end as usize..end]) {
        let end = if src[end..].starts_with('\n') { end + 1 } else { end };
        return format!("{}{}", &src[..start], &src[end..]);
    }
    splice(src, span, "")
}

fn resolve_errors(src: &str, dir: Option<&std::path::Path>) -> usize {
    let (diags, _) = crate::check_in(src, dir);
    diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).count()
}

fn apply_one(src: &str, op: &Op) -> Result<(String, String), String> {
    let (file, _) = ploceus_lang::parser::parse(src);
    if let Op::Set { target, value } = op {
        return set(src, &file, target, value);
    }
    let t = find(src, &file, op.target())?;
    let line_no = |at: u32| src[..at as usize].matches('\n').count() + 1;
    let at_line = format!("line {}", line_no(t.span.start));
    match op {
        Op::Replace { text, .. } => {
            let text = text.trim_end_matches('\n');
            // A feature given without its name keeps `name   = ` as written (its alignment).
            let span = match (&t.kind, t.name_span) {
                (Kind::Feature { .. }, Some(ns)) if !names_itself(text) => {
                    let after = &src[ns.end as usize..t.span.end as usize];
                    let eq = after.find('=').map_or(0, |i| i + 1);
                    let ws = after[eq..].len() - after[eq..].trim_start().len();
                    Span::new(ns.end as usize + eq + ws, t.span.end as usize)
                }
                _ => t.span,
            };
            let text = if span == t.span { replacement(&t, text, src) } else { text.trim_start().to_string() };
            let text = reindent(&text, &indent_of(src, t.span.start));
            Ok((splice(src, span, &text), format!("replaced {} ({at_line})", t.shown())))
        }
        Op::InsertAfter { text, .. } => {
            let (_, end) = line_bounds(src, t.span);
            let ind = indent_of(src, t.span.start);
            let body = indented(text, &ind);
            let mut out = src.to_string();
            out.insert_str(end, &format!("\n{body}"));
            Ok((out, format!("inserted {} after {} (line {})", count_lines(text), t.shown(), line_no(end as u32) + 1)))
        }
        Op::InsertBefore { text, .. } => {
            let (start, _) = line_bounds(src, t.span);
            let ind = indent_of(src, t.span.start);
            let body = indented(text, &ind);
            let mut out = src.to_string();
            out.insert_str(start, &format!("{body}\n"));
            Ok((out, format!("inserted {} before {} (line {})", count_lines(text), t.shown(), line_no(start as u32))))
        }
        Op::Append { text, .. } => {
            let close = block_close(src, &t).ok_or_else(|| format!("{} is not a block with lines in braces: `append` adds lines to a part, component, assembly, loadcase, sketch, printer or variant; use `insert-after` for a line", t.shown()))?;
            let ind = block_inner_indent(src, &t, close);
            let body = indented(text, &ind);
            // After the last line inside the block (or after the opening brace when empty).
            let before = &src[..close];
            let at = before.trim_end_matches([' ', '\t']).len();
            let mut out = src.to_string();
            if before[..at].ends_with('\n') {
                out.insert_str(at, &format!("{body}\n"));
            } else {
                out.insert_str(at, &format!("\n{body}\n"));
                // Keep the closing brace at the block's own indentation.
                let ws = &src[at..close];
                if ws.is_empty() {
                    let closing = indent_of(src, t.span.start);
                    out.insert_str(at + body.len() + 2, &closing);
                }
            }
            Ok((out, format!("appended {} to {} (line {})", count_lines(text), t.shown(), line_no(at as u32) + 1)))
        }
        Op::Delete { .. } => {
            let refs = references(src, &file, &t);
            let outside: Vec<&(Span, String)> = refs.iter().filter(|(s, _)| !(s.start >= t.span.start && s.end <= t.span.end)).collect();
            if !outside.is_empty() {
                let mut users: Vec<String> = outside.iter().map(|(s, who)| format!("{who} (line {})", line_no(s.start))).collect();
                users.dedup();
                return Err(format!(
                    "{} is still used by {}: deleting it would break them, so nothing was changed. Change or delete those first (or `replace` {} instead)",
                    t.shown(),
                    users.join(", "),
                    t.shown()
                ));
            }
            let mut out = without(src, t.span);
            if t.kind == Kind::Part {
                out = unstep(&ungroup(&out, &t.name), &t.name);
            }
            Ok((out, format!("deleted {} ({at_line})", t.shown())))
        }
        Op::Rename { to, .. } => {
            let Some(ns) = t.name_span else {
                return Err(format!("{} has no name to change", t.shown()));
            };
            if !is_ident(to) {
                return Err(format!("`{to}` is not a name: use letters, digits and `_`, starting with a letter"));
            }
            // (`part peg[i]`: one of what its loop makes.)
            if let Some(w) = src.get(ns.start as usize..ns.end as usize).filter(|w| *w != t.name) {
                return Err(format!("{} is one of the parts `{w}` that a `for` makes, all named by that line {}: change the name there and where it is used, `replace` or by hand", t.shown(), line_no(ns.start)));
            }
            if matches!(t.kind, Kind::Param | Kind::Let) && ploceus_lang::resolve::BUILTINS.contains(&to.as_str()) && !ploceus_lang::resolve::ONLY_CALLED.contains(&to.as_str()) {
                return Err(format!("`{to}` is a built-in name: pick another"));
            }
            if to == &t.name {
                return Err(format!("{} is already called `{to}`", t.shown()));
            }
            if let Some(clash) = taken(&file, &t, to) {
                return Err(format!("`{to}` is already {clash}: pick another name"));
            }
            let mut spans: Vec<Span> = references(src, &file, &t).into_iter().map(|(s, _)| s).collect();
            if t.kind == Kind::Part {
                spans.extend(grouped(&file, &t.name).map(|(_, p)| p.span));
                spans.extend(goes_in(&file, &t.name).into_iter().map(|(_, p)| p.span));
            }
            let n_refs = spans.len();
            spans.push(ns);
            spans.sort_by_key(|s| std::cmp::Reverse(s.start));
            spans.dedup();
            let mut out = src.to_string();
            for s in &spans {
                out.replace_range(s.start as usize..s.end as usize, to);
            }
            let mut lines: Vec<usize> = spans.iter().map(|s| line_no(s.start)).collect();
            lines.sort();
            lines.dedup();
            let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            Ok((out, format!("renamed {} to `{to}`: {n_refs} reference{} updated (lines {})", t.shown(), if n_refs == 1 { "" } else { "s" }, lines.join(", "))))
        }
        Op::Set { .. } => unreachable!("set is applied above"),
    }
}

/// The text a `replace` puts in: a feature given without its name keeps it (`cut pocket(…)`
/// replaces `cavity = …` as `cavity = cut pocket(…)`), a param or let given only its value keeps
/// its keyword and name.
/// Text that starts `name =` (a whole feature line, not only what follows the `=`).
fn names_itself(t: &str) -> bool {
    let t = t.trim_start();
    let id: String = t.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    !id.is_empty() && t[id.len()..].trim_start().starts_with('=') && !t[id.len()..].trim_start().starts_with("==")
}

fn replacement(t: &Target, text: &str, _src: &str) -> String {
    let text = text.trim_start();
    let named = names_itself;
    match t.kind {
        Kind::Feature { .. } if !named(text) => format!("{} = {text}", t.name),
        Kind::Param if !text.starts_with("param ") => {
            if named(text) { format!("param {text}") } else { format!("param {} = {text}", t.name) }
        }
        Kind::Let if !text.starts_with("let ") => {
            if named(text) { format!("let {text}") } else { format!("let {} = {text}", t.name) }
        }
        Kind::Line("check") if !text.starts_with("check ") => format!("check {text}"),
        Kind::Line("require") if !text.starts_with("require ") => format!("require {text}"),
        _ => text.to_string(),
    }
}

// ------------------------------------------------------------------ finding a target

/// Find what `target` names. Forms: `part.feature`, a bare name (a param, let, part, component,
/// sketch, loadcase, variant, or a feature whose name only one part has), `printer`,
/// `assembly`, `motion`, `motion.<part>` (its line there), `check:<words>` or `check:<n>` (also
/// `require:`, `hardware:`, `load:`, `use:`, `include:`), `line:<n>`.
fn find(src: &str, file: &File, target: &str) -> Result<Target, String> {
    let target = target.trim().trim_matches('`');
    if let Some((kw, rest)) = target.split_once(':').or_else(|| target.split_once(' ').filter(|(k, _)| LINE_KINDS.contains(k) || *k == "line")) {
        let kw = kw.trim();
        let rest = rest.trim().trim_matches('"');
        if kw == "line" {
            return raw_line(src, rest);
        }
        if let Some(k) = LINE_KINDS.iter().find(|k| **k == kw) {
            return line_item(src, file, k, rest);
        }
    }
    let all = targets(src, file);
    if let Some((owner, feat)) = target.split_once('.') {
        if owner == "motion" {
            if let Some(t) = all.iter().find(|t| t.kind == Kind::Joint && t.name == feat) {
                return Ok(t.clone());
            }
        } else if let Some(t) = all.iter().find(|t| matches!(&t.kind, Kind::Feature { owner: o, .. } if o == owner) && t.name == feat) {
            return Ok(t.clone());
        }
        // A name that is not a feature: `small.width` (a variant's field) is for `set`.
        return Err(not_found(target, &all));
    }
    let hits: Vec<&Target> = all.iter().filter(|t| t.name == target && !matches!(t.kind, Kind::Feature { .. } | Kind::Joint)).collect();
    if let [t] = hits.as_slice() {
        return Ok((*t).clone());
    }
    if hits.len() > 1 {
        let what: Vec<String> = hits.iter().map(|t| t.shown()).collect();
        return Err(format!("`{target}` names {}: say which", what.join(" and ")));
    }
    let feats: Vec<&Target> = all.iter().filter(|t| t.name == target && matches!(t.kind, Kind::Feature { .. })).collect();
    match feats.as_slice() {
        [t] => Ok((*t).clone()),
        [] => Err(not_found(target, &all)),
        many => {
            let what: Vec<String> = many.iter().map(|t| t.shown()).collect();
            Err(format!("`{target}` is a feature of more than one part: name it with its part, {}", what.join(" or ")))
        }
    }
}

const LINE_KINDS: &[&str] = &["check", "require", "hardware", "weld", "glue", "group", "datum", "tolerance", "finish", "load", "pressure", "torque", "fixed", "rests", "gravity", "heat", "ambient", "fan", "contact", "use", "include"];

fn not_found(target: &str, all: &[Target]) -> String {
    let names: Vec<String> = all
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Line(_) | Kind::RawLine))
        .map(|t| match &t.kind {
            Kind::Feature { owner, .. } => format!("{owner}.{}", t.name),
            Kind::Joint => format!("motion.{}", t.name),
            _ => t.name.clone(),
        })
        .collect();
    let near = ploceus_lang::diag::suggest(target, names.iter().map(String::as_str))
        .or_else(|| {
            // `cavity` for `box.cavty`: the feature part alone.
            let last = target.rsplit('.').next()?;
            let hit = ploceus_lang::diag::suggest(last, all.iter().filter(|t| matches!(t.kind, Kind::Feature { .. })).map(|t| t.name.as_str()))?;
            names.iter().find(|n| n.ends_with(&format!(".{hit}")) || *n == hit).map(String::as_str)
        });
    let dym = near.map_or(String::new(), |n| format!("did you mean `{n}`? "));
    let mut shown: Vec<&str> = names.iter().map(String::as_str).take(24).collect();
    if names.len() > 24 {
        shown.push("…");
    }
    format!(
        "no `{target}` in the design: {dym}Name a feature as `part.feature`, or a param, let, part, component, sketch, loadcase or variant by its name; a check as `check:<words in it>`, any line as `line:<n>`. There are: {}",
        shown.join(", ")
    )
}

/// Everything addressable by name.
fn targets(src: &str, file: &File) -> Vec<Target> {
    let mut out = Vec::new();
    let feat = |f: &Feature, owner: &str, component: bool| Target { kind: Kind::Feature { owner: owner.to_string(), component }, name: f.name.name.clone(), span: f.span, name_span: Some(f.name.span) };
    for it in &file.items {
        match it {
            Item::Param(p) => out.push(Target { kind: Kind::Param, name: p.name.name.clone(), span: p.span, name_span: Some(p.name.span) }),
            Item::Let { name, span, .. } => out.push(Target { kind: Kind::Let, name: name.name.clone(), span: *span, name_span: Some(name.span) }),
            Item::Part(p) => {
                out.push(Target { kind: Kind::Part, name: p.name.name.clone(), span: p.span, name_span: Some(p.name.span) });
                out.extend(p.features.iter().map(|f| feat(f, &p.name.name, false)));
            }
            Item::Component(c) => {
                out.push(Target { kind: Kind::Component, name: c.name.name.clone(), span: c.span, name_span: Some(c.name.span) });
                out.extend(c.features.iter().map(|f| feat(f, &c.name.name, true)));
            }
            Item::Sketch { name, span, .. } => out.push(Target { kind: Kind::Sketch, name: name.name.clone(), span: *span, name_span: Some(name.span) }),
            Item::Loads { case: Some(c), span, .. } => out.push(Target { kind: Kind::Loadcase, name: c.name.clone(), span: *span, name_span: Some(c.span) }),
            Item::Settings { kind, name, span, .. } => match name {
                Some(n) => out.push(Target { kind: if kind.name == "material" { Kind::Material } else { Kind::Variant }, name: n.name.clone(), span: *span, name_span: Some(n.span) }),
                None => out.push(Target { kind: Kind::Printer, name: kind.name.clone(), span: *span, name_span: None }),
            },
            Item::Motion { lines, span } => {
                out.push(Target { kind: Kind::Motion, name: "motion".into(), span: *span, name_span: None });
                for l in lines {
                    out.push(Target { kind: Kind::Joint, name: l.subject.name.clone(), span: l.span, name_span: None });
                }
            }
            Item::Assembly { span, .. } => out.push(Target { kind: Kind::Assembly, name: "assembly".into(), span: *span, name_span: None }),
            _ => {}
        }
    }
    let _ = src;
    out
}

/// The kind word a line item starts with.
fn line_kind(it: &Item) -> Option<&'static str> {
    Some(match it {
        Item::Check { .. } => "check",
        Item::Require { .. } => "require",
        Item::Hardware { .. } => "hardware",
        Item::Weld { .. } => "weld",
        Item::Glue { .. } => "glue",
        Item::Group { .. } => "group",
        Item::Precise { kind, .. } => match kind.name.as_str() {
            "datum" => "datum",
            "finish" => "finish",
            _ => "tolerance",
        },
        Item::Use { .. } => "use",
        Item::Include { .. } => "include",
        Item::Loads { case: None, lines, .. } => match lines.first().map(|l| l.kind.name.as_str()) {
            Some("load") => "load",
            Some("pressure") => "pressure",
            Some("torque") => "torque",
            Some("fixed") => "fixed",
        Some("rests") => "rests",
            Some("gravity") => "gravity",
            Some("heat") => "heat",
            Some("ambient") => "ambient",
            Some("fan") => "fan",
            _ => "load",
        },
        _ => return None,
    })
}

/// A check (or other line) by its words or its number among lines of its kind (1-based).
fn line_item(src: &str, file: &File, kind: &'static str, words: &str) -> Result<Target, String> {
    // `load:` also finds pressure, torque, fixed and gravity lines.
    let loads = ["load", "pressure", "torque", "fixed", "rests", "gravity"];
    let of_kind: Vec<(&Item, &'static str)> = file
        .items
        .iter()
        .filter_map(|it| line_kind(it).map(|k| (it, k)))
        .filter(|(_, k)| *k == kind || (kind == "load" && loads.contains(k)))
        .collect();
    let text = |it: &Item| src[it.span().start as usize..it.span().end as usize].to_string();
    let mk = |it: &Item, k: &'static str| Target { kind: Kind::Line(k), name: one_line(&text(it)), span: it.span(), name_span: None };
    if of_kind.is_empty() {
        return Err(format!("the design has no {kind} lines"));
    }
    if let Ok(n) = words.parse::<usize>() {
        return of_kind.get(n.wrapping_sub(1)).map(|(it, k)| mk(it, k)).ok_or_else(|| format!("there {} {} {kind} line{}, so no {kind} {n}", if of_kind.len() == 1 { "is" } else { "are" }, of_kind.len(), if of_kind.len() == 1 { "" } else { "s" }));
    }
    let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let want = squash(words);
    let hits: Vec<&(&Item, &'static str)> = of_kind.iter().filter(|(it, _)| squash(&text(it)).contains(&want)).collect();
    let list = || of_kind.iter().enumerate().map(|(i, (it, _))| format!("{}: `{}`", i + 1, one_line(&text(it)))).collect::<Vec<_>>().join("; ");
    match hits.as_slice() {
        [(it, k)] => Ok(mk(it, k)),
        [] => Err(format!("no {kind} line has `{words}` in it. The {kind} lines are {}", list())),
        _ => Err(format!("`{words}` is in {} {kind} lines: give more of the line, or its number ({kind}:2). They are {}", hits.len(), list())),
    }
}

fn raw_line(src: &str, n: &str) -> Result<Target, String> {
    let total = src.lines().count();
    let n: usize = n.parse().map_err(|_| format!("`line:{n}` takes a line number (1 to {total})"))?;
    if n == 0 || n > total {
        return Err(format!("the file has {total} lines, so no line {n}"));
    }
    let start: usize = src.split_inclusive('\n').take(n - 1).map(str::len).sum();
    let line = src[start..].lines().next().unwrap_or("");
    let lead = line.len() - line.trim_start().len();
    let span = Span::new(start + lead, start + line.trim_end().len());
    Ok(Target { kind: Kind::RawLine, name: n.to_string(), span, name_span: None })
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ------------------------------------------------------------------ references

/// Every place `t`'s name is used, with who uses it (`box.holes`, `check …`, …).
fn references(src: &str, file: &File, t: &Target) -> Vec<(Span, String)> {
    let mut out: Vec<(Span, String)> = Vec::new();
    let name = t.name.as_str();
    let t_kind = &t.kind;
    // A called name is a shape or function (`box(…)` with a part `box`, `hole = cut hole(…)`), not this.
    let mut called: Vec<Span> = Vec::new();
    each_expr(file, &mut |e, _| {
        if let ExprKind::Call { callee, .. } = &e.kind {
            called.push(callee.span);
        }
    });
    match &t.kind {
        Kind::Feature { owner, component } => {
            each_expr(file, &mut |e, scope| {
                // `owner.name…` anywhere.
                if let ExprKind::Field { base, field } = &e.kind
                    && matches!(&base.kind, ExprKind::Name(b) if b == owner)
                    && field.name == name
                {
                    out.push((field.span, scope.who()));
                }
                // `name…` inside its own part (a bare feature name is the part's own).
                if scope.owner() == Some(owner.as_str()) && scope.is_component() == *component && matches!(&e.kind, ExprKind::Name(n) if n == name) && !called.contains(&e.span) {
                    out.push((e.span, scope.who()));
                }
            });
        }
        Kind::Param | Kind::Let | Kind::Part | Kind::Sketch => {
            each_expr(file, &mut |e, scope| {
                if let ExprKind::Name(n) = &e.kind
                    && n == name
                    && !scope.shadows(name)
                    // (What a function of the design's own stands for is all where its call is.)
                    // (An outline of its own is called as a shape is: `let side = polygon(…)`, `side(h: 3)`.)
                    && (!called.contains(&e.span) || src.get(e.span.start as usize..e.span.end as usize) != Some(name) || matches!(t.kind, Kind::Let | Kind::Sketch) && !crate::names::is_shape(name))
                {
                    out.push((e.span, scope.who()));
                }
            });
            if t.kind == Kind::Param {
                // A variant's fields are the params it changes.
                for it in &file.items {
                    if let Item::Settings { kind, name: Some(v), fields, .. } = it
                        && kind.name != "material"
                    {
                        for (k, _) in fields.iter().filter(|(k, _)| k.name == name) {
                            out.push((k.span, format!("variant `{}`", v.name)));
                        }
                    }
                }
            }
            if t.kind == Kind::Part {
                // `pose: "lid=110, arm=45"`: joint values by part name, inside a string.
                each_expr(file, &mut |e, scope| {
                    if let ExprKind::Call { args, .. } = &e.kind {
                        for a in args.iter().filter(|a| a.name.as_ref().is_some_and(|n| n.name == "pose")) {
                            if matches!(a.value.kind, ExprKind::Str(_)) {
                                out.extend(pose_keys(src, a.value.span, name).into_iter().map(|s| (s, scope.who())));
                            }
                        }
                    }
                });
                for it in &file.items {
                    if let Item::Motion { lines, .. } = it {
                        for l in lines.iter().filter(|l| l.subject.name == name) {
                            out.push((l.subject.span, format!("the motion line of `{name}`")));
                        }
                    }
                }
            }
        }
        Kind::Component => {
            each_expr(file, &mut |e, scope| {
                if let ExprKind::Call { callee, .. } = &e.kind
                    && matches!(&callee.kind, ExprKind::Name(n) if n == name)
                {
                    out.push((callee.span, scope.who()));
                }
            });
        }
        Kind::Loadcase | Kind::Variant => {
            // `case: drop` in checks; a variant has no references by name.
            each_expr(file, &mut |e, scope| {
                if let ExprKind::Call { args, .. } = &e.kind {
                    for a in args.iter().filter(|a| a.name.as_ref().is_some_and(|n| n.name == "case" || n.name == "variant")) {
                        if matches!(&a.value.kind, ExprKind::Name(n) if n == name) {
                            out.push((a.value.span, scope.who()));
                        }
                        // `case: "drop"` (the evaluator reads a quoted name too): inside the quotes.
                        if matches!(&a.value.kind, ExprKind::Str(n) if n == name) {
                            let (s, e) = (a.value.span.start as usize, a.value.span.end as usize);
                            if let Some(i) = src.get(s..e).and_then(|t| t.find(name)) {
                                out.push((Span::new(s + i, s + i + name.len()), scope.who()));
                            }
                        }
                    }
                }
            });
        }
        _ => {}
    }
    // A call of the design's own function is parsed as what it stands for, all of it where the call
    // is: the name is where it is written, in the call's brackets or in the function itself.
    let there = |t: &[Token], from: usize, in_call: bool| -> Vec<Span> {
        (0..t.len())
            .filter(|&k| {
                let sym = |i: Option<usize>, s: &'static str| i.and_then(|i| t.get(i)).is_some_and(|x| x.tok == Tok::Sym(s));
                let dot = sym(k.checked_sub(1), ".");
                matches!(&t[k].tok, Tok::Ident(n) if n == name)
                    && match t_kind {
                        Kind::Feature { owner, .. } if dot => k > 1 && matches!(&t[k - 2].tok, Tok::Ident(o) if o == owner),
                        Kind::Component => sym(Some(k + 1), "("),
                        // (Bare in a function, it is of whichever part calls it.)
                        Kind::Feature { .. } if !in_call => false,
                        _ => !dot && !sym(Some(k + 1), ":") && !sym(Some(k + 1), "("),
                    }
            })
            .map(|k| Span::new(from + t[k].span.start as usize, from + t[k].span.end as usize))
            .collect()
    };
    if ploceus_lang::function::any(src) {
        let mut own = Vec::new();
        out.retain(|(s, who)| {
            let (a, b) = (s.start as usize, s.end as usize);
            let Some(text) = src.get(a..b).filter(|x| *x != name) else { return true };
            // (`pose: "lid=110"`, `case: "drop"`: found inside their quotes above.)
            own.extend(lex(text).map(|t| there(&t, a, true)).unwrap_or_default().into_iter().map(|s| (s, who.clone())));
            false
        });
        let global = matches!(t.kind, Kind::Param | Kind::Let | Kind::Part | Kind::Sketch | Kind::Component) || matches!(t.kind, Kind::Feature { component: false, .. });
        for (names, words) in ploceus_lang::function::written(src).into_iter().filter(|_| global) {
            if !names.iter().any(|n| n == name) {
                own.extend(there(&words, 0, false).into_iter().map(|s| (s, "a function".to_string())));
            }
        }
        out.extend(own);
    }
    // A name inside the item itself (a feature that names itself) is not a reference.
    if let Some(ns) = t.name_span {
        out.retain(|(s, _)| *s != ns);
    }
    out.sort_by_key(|(s, _)| s.start);
    out.dedup_by_key(|(s, _)| s.start);
    let _ = src;
    out
}

/// The spans of `name` used as a joint's key in a `pose: "lid=110, arm=45"` string whose literal
/// (quotes included) is at `lit`.
fn pose_keys(src: &str, lit: Span, name: &str) -> Vec<Span> {
    let (s, e) = (lit.start as usize, lit.end as usize);
    let Some(text) = src.get(s..e) else { return Vec::new() };
    let mut out = Vec::new();
    let mut at = 0;
    for item in text.split(',') {
        if let Some(eq) = item.find('=') {
            let key = &item[..eq];
            let lead = key.len() - key.trim_start_matches(|c: char| c.is_whitespace() || c == '"').len();
            if key[lead..].trim_end() == name {
                out.push(Span::new(s + at + lead, s + at + lead + name.len()));
            }
        }
        at += item.len() + 1;
    }
    out
}

/// Where an expression is.
#[derive(Clone)]
enum Scope<'a> {
    Top(&'a str),
    Part(&'a str, &'a str),
    Component(&'a str, &'a str, Vec<&'a str>),
    Sketch(&'a str, Vec<&'a str>),
}

impl Scope<'_> {
    fn owner(&self) -> Option<&str> {
        match self {
            Scope::Part(p, _) | Scope::Component(p, _, _) => Some(p),
            _ => None,
        }
    }
    fn is_component(&self) -> bool {
        matches!(self, Scope::Component(..))
    }
    /// A component's own parameter or a sketch's own point hides a top-level name.
    fn shadows(&self, name: &str) -> bool {
        match self {
            Scope::Component(_, _, locals) | Scope::Sketch(_, locals) => locals.contains(&name),
            _ => false,
        }
    }
    fn who(&self) -> String {
        match self {
            Scope::Top(w) => w.to_string(),
            Scope::Part(p, f) | Scope::Component(p, f, _) => format!("`{p}.{f}`"),
            Scope::Sketch(s, _) => format!("sketch `{s}`"),
        }
    }
}

/// Visit every expression of the file (every sub-expression too) with where it is.
fn each_expr<'a>(file: &'a File, f: &mut dyn FnMut(&'a Expr, &Scope<'a>)) {
    fn walk<'a>(e: &'a Expr, s: &Scope<'a>, f: &mut dyn FnMut(&'a Expr, &Scope<'a>)) {
        f(e, s);
        match &e.kind {
            ExprKind::Field { base, .. } => walk(base, s, f),
            ExprKind::Call { callee, args } => {
                walk(callee, s, f);
                for a in args {
                    walk(&a.value, s, f);
                }
            }
            ExprKind::Index { base, index } => {
                walk(base, s, f);
                walk(index, s, f);
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                walk(lhs, s, f);
                walk(rhs, s, f);
            }
            ExprKind::Neg(x) => walk(x, s, f),
            ExprKind::Range { lo, hi } => {
                walk(lo, s, f);
                walk(hi, s, f);
            }
            ExprKind::Record(fs) => {
                for (_, x) in fs {
                    walk(x, s, f);
                }
            }
            ExprKind::List(xs) => {
                for x in xs {
                    walk(x, s, f);
                }
            }
            ExprKind::For { lo, hi, body, .. } => {
                walk(lo, s, f);
                if let Some(hi) = hi {
                    walk(hi, s, f);
                }
                walk(body, s, f);
            }
            ExprKind::Num { .. } | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Name(_) | ExprKind::Words(_) => {}
        }
    }
    fn clauses<'a>(cs: &'a [Clause], s: &Scope<'a>, f: &mut dyn FnMut(&'a Expr, &Scope<'a>)) {
        for c in cs {
            // Words, not names (as the resolver reads them): `through wall`, `along outward`.
            let word = |v: &Expr, ws: &[&str]| matches!(&v.kind, ExprKind::Name(n) if ws.contains(&n.as_str()));
            let keyword = c.value.as_ref().is_some_and(|v| (c.kw.name == "through" && word(v, &["wall"])) || (matches!(c.kw.name.as_str(), "along" | "spin") && word(v, &["outward", "inward"])));
            if keyword {
                continue;
            }
            if let Some(v) = &c.value {
                walk(v, s, f);
            }
        }
    }
    fn feature<'a>(ft: &'a Feature, s: &Scope<'a>, f: &mut dyn FnMut(&'a Expr, &Scope<'a>)) {
        match &ft.op {
            FeatureOp::Shape { shape, clauses: cs, .. } => {
                walk(shape, s, f);
                clauses(cs, s, f);
            }
            FeatureOp::Dress { edges, size, clauses: cs, .. } => {
                walk(edges, s, f);
                walk(size, s, f);
                clauses(cs, s, f);
            }
        }
    }
    for it in &file.items {
        match it {
            Item::Param(p) => {
                let s = Scope::Top("param");
                walk(&p.value, &s, f);
                if let Some((lo, hi)) = &p.range {
                    walk(lo, &s, f);
                    walk(hi, &s, f);
                }
                p.choices.iter().for_each(|c| walk(c, &s, f));
            }
            Item::Let { value, .. } => walk(value, &Scope::Top("a let"), f),
            Item::Part(p) => {
                for ft in &p.features {
                    feature(ft, &Scope::Part(&p.name.name, &ft.name.name), f);
                }
            }
            Item::Component(c) => {
                let columns = c.catalog.iter().flat_map(|k| &k.columns).map(|n| n.name.as_str());
                let locals: Vec<&str> = c.params.iter().map(|(n, _)| n.name.as_str()).chain(columns).collect();
                for (_, d) in &c.params {
                    if let Some(d) = d {
                        walk(d, &Scope::Top("a component's default"), f);
                    }
                }
                for ft in &c.features {
                    feature(ft, &Scope::Component(&c.name.name, &ft.name.name, locals.clone()), f);
                }
            }
            Item::Motion { lines, .. } => {
                for l in lines {
                    clauses(&l.clauses, &Scope::Top("the motion block"), f);
                }
            }
            Item::Check { expr, .. } => walk(expr, &Scope::Top("a check"), f),
            Item::Require { expr, .. } => walk(expr, &Scope::Top("a require"), f),
            Item::Hardware { clauses: cs, .. } => clauses(cs, &Scope::Top("a hardware line"), f),
            Item::Weld { a, b, size, on, .. } => {
                for e in [Some(a), Some(b), size.as_ref(), on.as_ref()].into_iter().flatten() {
                    walk(e, &Scope::Top("a weld"), f);
                }
            }
            Item::Glue { a, b, takes, .. } => {
                for e in [Some(a), Some(b), takes.as_ref()].into_iter().flatten() {
                    walk(e, &Scope::Top("a glue line"), f);
                }
            }
            Item::Precise { of, value, .. } => {
                for e in [Some(of), value.as_ref()].into_iter().flatten() {
                    walk(e, &Scope::Top("a tolerance"), f);
                }
            }
            Item::Include { args, clauses: cs, .. } => {
                // Its args are named after the included file's params; their values are ours.
                for a in args {
                    walk(&a.value, &Scope::Top("an include"), f);
                }
                clauses(cs, &Scope::Top("an include"), f);
            }
            Item::Sketch { name, lines, .. } => {
                let locals: Vec<&str> = lines.iter().filter_map(|(n, _)| n.as_ref().map(|n| n.name.as_str())).collect();
                let s = Scope::Sketch(&name.name, locals);
                for (_, e) in lines {
                    walk(e, &s, f);
                }
            }
            Item::Settings { fields, .. } => {
                for (_, e) in fields {
                    walk(e, &Scope::Top("a settings block"), f);
                }
            }
            Item::Loads { lines, .. } => {
                for l in lines {
                    let s = Scope::Top("a load line");
                    if let Some(v) = &l.value {
                        walk(v, &s, f);
                    }
                    clauses(&l.clauses, &s, f);
                }
            }
            Item::Design { .. } | Item::Use { .. } | Item::Accept { .. } | Item::Group { .. } | Item::Assembly { .. } => {}
        }
    }
}

/// What already has the name `to` where `t` lives, if anything.
fn taken(file: &File, t: &Target, to: &str) -> Option<String> {
    match &t.kind {
        Kind::Feature { owner, .. } => {
            let feats = file.items.iter().find_map(|it| match it {
                Item::Part(p) if &p.name.name == owner => Some(&p.features),
                Item::Component(c) if &c.name.name == owner => Some(&c.features),
                _ => None,
            })?;
            if feats.iter().any(|f| f.name.name == to) {
                return Some(format!("a feature of `{owner}`"));
            }
            top_name(file, to).filter(|k| k == "a param" || k == "a let").map(|k| format!("{k} (a feature cannot share a param's name)"))
        }
        _ => top_name(file, to),
    }
}

fn top_name(file: &File, to: &str) -> Option<String> {
    file.items.iter().find_map(|it| {
        let (k, n) = match it {
            Item::Param(p) => ("a param", &p.name.name),
            Item::Let { name, .. } => ("a let", &name.name),
            Item::Part(p) => ("a part", &p.name.name),
            Item::Component(c) => ("a component", &c.name.name),
            Item::Sketch { name, .. } => ("a sketch", &name.name),
            Item::Loads { case: Some(c), .. } => ("a loadcase", &c.name),
            Item::Settings { kind, name: Some(n), .. } => (if kind.name == "material" { "a material" } else { "a variant" }, &n.name),
            _ => return None,
        };
        (n == to).then(|| k.to_string())
    })
}

// ------------------------------------------------------------------ set

fn set(src: &str, file: &File, target: &str, value: &str) -> Result<(String, String), String> {
    let line_no = |at: u32| src[..at as usize].matches('\n').count() + 1;
    let target = target.trim().trim_matches('`');
    let done = |span: Span, what: String| {
        let old = src[span.start as usize..span.end as usize].to_string();
        Ok((splice(src, span, value), format!("set {what} from `{}` to `{value}` (line {})", one_line(&old), line_no(span.start))))
    };
    let parts: Vec<&str> = target.split('.').collect();
    match parts.as_slice() {
        [name] => {
            for it in &file.items {
                match it {
                    Item::Param(p) if p.name.name == *name => return done(p.value.span, format!("`{name}`")),
                    Item::Let { name: n, value: v, .. } if n.name == *name => return done(v.span, format!("`{name}`")),
                    _ => {}
                }
            }
        }
        [block, field] => {
            for it in &file.items {
                if let Item::Settings { kind, name, fields, .. } = it {
                    let called = name.as_ref().map_or(kind.name.as_str(), |n| n.name.as_str());
                    if called == *block {
                        return match fields.iter().find(|(k, _)| k.name == *field) {
                            Some((_, e)) => done(e.span, format!("`{block}.{field}`")),
                            None => {
                                let have: Vec<&str> = fields.iter().map(|(k, _)| k.name.as_str()).collect();
                                Err(format!("`{block}` has no `{field}`: it has {}. Add one with `replace {block}` or `append {block} \"{field}: {value}\"`", have.join(", ")))
                            }
                        };
                    }
                }
            }
            // `part.feature` alone: the feature's size (a fillet, chamfer or shell).
            if let Ok(t) = find(src, file, target)
                && let Some(f) = feature_of(file, &t)
            {
                if let FeatureOp::Dress { size, .. } = &f.op {
                    return done(size.span, format!("the size of {}", t.shown()));
                }
                return Err(format!("{} has no single value to set: set one of its arguments (`{target}.<arg>`), or `replace` it", t.shown()));
            }
        }
        _ => {}
    }
    // `part.feature.arg`, or `feature.arg` when one part has that feature.
    let feature_arg = match parts.as_slice() {
        [owner, feat, arg] => Some((format!("{owner}.{feat}"), *arg)),
        [feat, arg] => find(src, file, feat).ok().filter(|t| matches!(t.kind, Kind::Feature { .. })).map(|_| (feat.to_string(), *arg)),
        _ => None,
    };
    if let Some((path, arg)) = feature_arg {
        {
            let t = find(src, file, &path)?;
            let (owner, feat) = match &t.kind {
                Kind::Feature { owner, .. } => (owner.clone(), t.name.clone()),
                _ => unreachable!(),
            };
            let f = feature_of(file, &t).ok_or_else(|| format!("{} is not a feature", t.shown()))?;
            let mut args: Vec<(&str, Span)> = Vec::new();
            if let FeatureOp::Shape { shape, .. } = &f.op
                && let ExprKind::Call { args: a, .. } = &shape.kind
            {
                args.extend(a.iter().filter_map(|a| a.name.as_ref().map(|n| (n.name.as_str(), a.value.span))));
            }
            if let FeatureOp::Dress { size, .. } = &f.op
                && matches!(arg, "size" | "r" | "t")
            {
                args.push((arg, size.span));
            }
            return match args.iter().find(|(n, _)| *n == arg) {
                Some((_, s)) => done(*s, format!("`{owner}.{feat}` {arg}:")),
                None => {
                    let have: Vec<&str> = args.iter().map(|(n, _)| *n).collect();
                    let near = ploceus_lang::diag::suggest(arg, have.iter().copied()).map_or(String::new(), |n| format!("did you mean `{owner}.{feat}.{n}`? "));
                    Err(format!(
                        "`{owner}.{feat}` has no named argument `{arg}`: {near}it has {}. To add one, `replace {owner}.{feat}` with the whole line",
                        if have.is_empty() { "none".to_string() } else { have.join(", ") }
                    ))
                }
            };
        }
    }
    let mut names: Vec<String> = Vec::new();
    for it in &file.items {
        match it {
            Item::Param(p) => names.push(p.name.name.clone()),
            Item::Let { name, .. } => names.push(name.name.clone()),
            Item::Settings { kind, name, fields, .. } => {
                let called = name.as_ref().map_or(kind.name.as_str(), |n| n.name.as_str());
                names.extend(fields.iter().map(|(k, _)| format!("{called}.{}", k.name)));
            }
            _ => {}
        }
    }
    let near = ploceus_lang::diag::suggest(target, names.iter().map(String::as_str)).map_or(String::new(), |n| format!("did you mean `{n}`? "));
    Err(format!(
        "nothing called `{target}` to set: {near}`set` takes a param or let (`wall`), a feature's named argument (`box.base.h`), a fillet's size (`box.round`), or a printer or variant field (`printer.nozzle`). Params and fields here: {}",
        if names.is_empty() { "none".into() } else { names.join(", ") }
    ))
}

fn feature_of<'a>(file: &'a File, t: &Target) -> Option<&'a Feature> {
    let Kind::Feature { owner, .. } = &t.kind else { return None };
    file.items.iter().find_map(|it| match it {
        Item::Part(p) if &p.name.name == owner => p.features.iter().find(|f| f.name.name == t.name),
        Item::Component(c) if &c.name.name == owner => c.features.iter().find(|f| f.name.name == t.name),
        _ => None,
    })
}

// ------------------------------------------------------------------ text

fn splice(src: &str, span: Span, text: &str) -> String {
    format!("{}{}{}", &src[..span.start as usize], text, &src[span.end as usize..])
}

/// The start of the first line and the end of the last line (before its newline) of `span`.
fn line_bounds(src: &str, span: Span) -> (usize, usize) {
    let start = src[..span.start as usize].rfind('\n').map_or(0, |i| i + 1);
    let end = src[span.end as usize..].find('\n').map_or(src.len(), |i| span.end as usize + i);
    (start, end)
}

fn indent_of(src: &str, at: u32) -> String {
    let start = src[..at as usize].rfind('\n').map_or(0, |i| i + 1);
    src[start..].chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

/// Lines of new text at an indentation: each line keeps its own indentation past the least one.
fn indented(text: &str, ind: &str) -> String {
    let text = text.trim_matches('\n');
    let least = text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
    text.lines().map(|l| if l.trim().is_empty() { String::new() } else { format!("{ind}{}", &l[least.min(l.len() - l.trim_start().len())..]) }).collect::<Vec<_>>().join("\n")
}

/// Replacement text: its first line goes where the old text started; later lines get the
/// target's indentation.
fn reindent(text: &str, ind: &str) -> String {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("").trim_start().to_string();
    let rest: Vec<&str> = lines.collect();
    if rest.is_empty() {
        return first;
    }
    format!("{first}\n{}", indented(&rest.join("\n"), ind))
}

fn only_comment(s: &str) -> bool {
    let t = s.trim();
    t.is_empty() || t.starts_with("//")
}

fn count_lines(text: &str) -> String {
    let n = text.trim_matches('\n').lines().count();
    if n == 1 { "1 line".into() } else { format!("{n} lines") }
}

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && c.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The `}` closing a block target.
fn block_close(src: &str, t: &Target) -> Option<usize> {
    if !matches!(t.kind, Kind::Part | Kind::Component | Kind::Motion | Kind::Assembly | Kind::Loadcase | Kind::Sketch | Kind::Printer | Kind::Variant | Kind::Material) {
        return None;
    }
    let text = &src[t.span.start as usize..t.span.end as usize];
    text.trim_end().ends_with('}').then(|| t.span.start as usize + text.trim_end().len() - 1)
}

/// The indentation of a block's lines (its last line's, or its own plus two spaces).
fn block_inner_indent(src: &str, t: &Target, close: usize) -> String {
    let inner = &src[t.span.start as usize..close];
    let lines: Vec<&str> = inner.lines().skip(1).collect();
    if let Some(last) = lines.into_iter().rev().find(|l| !l.trim().is_empty() && !l.trim_start().starts_with("//")) {
        return last.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    }
    format!("{}  ", indent_of(src, t.span.start))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "\
design box_demo \"A box\"

param wall = 2 in 1.6..4   // the walls
param h = 20
let outer = size(40 + 2*wall, 30)

part box material PETG {
  body   = rounded_box(outer, h: h, r: 3)   // the shell
  cavity = cut pocket(inset: wall, depth: h - 2, r: 1) on body.top
  holes  = cut hole(d: 3) on cavity.floor at corners(20, 10) through
  round  = fillet body.bottom.edges 1
}

part lid material PLA {
  plate = rounded_plate(outer, t: 2, r: 3) at {x: 0, y: 0, z: h}
  pins  = add cylinder(d: 2, h: 2) on plate.bottom at corners(20, 10)
}

check min_wall(box) >= 1.6
check gap(lid, box.cavity) >= 0
";

    fn ok(ops: &[Op]) -> Applied {
        apply(SRC, ops, None).unwrap_or_else(|e| panic!("{e}"))
    }

    fn op(o: &str, t: &str, x: Option<&str>) -> Op {
        Op::new(o, t, x).unwrap()
    }

    #[test]
    fn replace_keeps_name_comment_and_everything_else() {
        let a = ok(&[op("replace", "box.body", Some("rounded_box(outer, h: h, r: 5)"))]);
        assert_eq!(a.src, SRC.replace("rounded_box(outer, h: h, r: 3)", "rounded_box(outer, h: h, r: 5)"));
        assert!(a.said[0].starts_with("replaced `box.body` (line 8)"), "{:?}", a.said);
        // Given whole, the line is what was given (its trailing comment stays).
        let b = ok(&[op("replace", "box.body", Some("body = box(50, 40, h: h)"))]);
        assert!(b.src.contains("\n  body = box(50, 40, h: h)   // the shell\n"), "{}", b.src);
    }

    #[test]
    fn insert_after_and_before_take_the_indentation() {
        let a = ok(&[op("insert-after", "box.cavity", Some("ribs = add rib() between cavity.floor and cavity.side(-y)"))]);
        assert!(a.src.contains("on body.top\n  ribs = add rib() between cavity.floor and cavity.side(-y)\n  holes"), "{}", a.src);
        let b = ok(&[op("insert-before", "wall", Some("param t = 1"))]);
        assert!(b.src.contains("\nparam t = 1\nparam wall = 2"), "{}", b.src);
    }

    #[test]
    fn append_adds_a_last_line_to_a_part() {
        let a = ok(&[op("append", "lid", Some("edge = chamfer plate.top.edges 0.5"))]);
        assert!(a.src.contains("corners(20, 10)\n  edge = chamfer plate.top.edges 0.5\n}"), "{}", a.src);
    }

    #[test]
    fn delete_removes_the_whole_line_but_refuses_what_is_used() {
        let a = ok(&[op("delete", "box.round", None)]);
        assert!(!a.src.contains("round  = fillet"), "{}", a.src);
        assert!(a.src.contains("through\n}\n"), "{}", a.src);
        let e = apply(SRC, &[op("delete", "box.cavity", None)], None).err().unwrap();
        assert!(e.contains("still used by `box.holes` (line 10), a check (line 20)"), "{e}");
        let c = ok(&[op("delete", "check:min_wall", None)]);
        assert!(!c.src.contains("min_wall") && c.src.contains("check gap"), "{}", c.src);
    }

    #[test]
    fn rename_updates_every_reference() {
        let a = ok(&[op("rename", "box.cavity", Some("pocket"))]);
        assert!(a.src.contains("  pocket = cut pocket(") && a.src.contains("on pocket.floor") && a.src.contains("gap(lid, box.pocket)"), "{}", a.src);
        assert!(a.said[0].contains("2 references"), "{:?}", a.said);
        let b = ok(&[op("rename", "wall", Some("wall_t"))]);
        assert_eq!(b.src.matches("wall_t").count(), 3, "{}", b.src);
        assert!(b.src.contains("min_wall(box)"), "only whole names change: {}", b.src);
        let c = ok(&[op("rename", "box", Some("shell"))]);
        assert!(c.src.contains("part shell material") && c.src.contains("min_wall(shell)") && c.src.contains("gap(lid, shell.cavity)"), "{}", c.src);
        assert!(c.src.contains("body   = rounded_box"), "{}", c.src);
    }

    #[test]
    fn a_feature_named_as_its_shape_is_renamed_and_the_shape_is_not() {
        let src = "part a {\n  b = box(20, 20, h: 5)\n  hole = cut hole(d: 3) on b.top through\n  c = chamfer hole.edges 0.5\n}\n";
        let a = apply(src, &[op("rename", "a.hole", Some("bore"))], None).unwrap_or_else(|e| panic!("{e}")).src;
        assert_eq!(a, src.replace("  hole =", "  bore =").replace("hole.edges", "bore.edges"));
        // An outline of the design's own is called by its name too.
        let src = "let side = polygon([0, 0], [20, 0], [0, 9])\npart a {\n  b = side(h: 4)\n}\n";
        let a = apply(src, &[op("rename", "side", Some("flank"))], None).unwrap_or_else(|e| panic!("{e}")).src;
        assert_eq!(a, src.replace("side", "flank"));
    }

    #[test]
    fn rename_refuses_a_name_that_is_taken() {
        let e = apply(SRC, &[op("rename", "box.cavity", Some("holes"))], None).err().unwrap();
        assert!(e.contains("already a feature of `box`"), "{e}");
        let e = apply(SRC, &[op("rename", "box.cavity", Some("wall"))], None).err().unwrap();
        assert!(e.contains("a param"), "{e}");
        let e = apply(SRC, &[op("rename", "h", Some("2x"))], None).err().unwrap();
        assert!(e.contains("not a name"), "{e}");
    }

    #[test]
    fn set_changes_a_value_only() {
        let a = ok(&[op("set", "wall", Some("2.4"))]);
        assert!(a.src.contains("param wall = 2.4 in 1.6..4   // the walls"), "{}", a.src);
        let b = ok(&[op("set", "box.cavity.depth", Some("h - 3"))]);
        assert!(b.src.contains("depth: h - 3, r: 1"), "{}", b.src);
        let c = ok(&[op("set", "box.round", Some("1.5"))]);
        assert!(c.src.contains("fillet body.bottom.edges 1.5"), "{}", c.src);
        let e = apply(SRC, &[op("set", "box.cavity.dpth", Some("3"))], None).err().unwrap();
        assert!(e.contains("did you mean `box.cavity.depth`"), "{e}");
    }

    #[test]
    fn unknown_names_get_a_did_you_mean() {
        let e = apply(SRC, &[op("replace", "box.cavty", Some("x"))], None).err().unwrap();
        assert!(e.contains("did you mean `box.cavity`"), "{e}");
        let e = apply(SRC, &[op("delete", "plat", None)], None).err().unwrap();
        assert!(e.contains("did you mean `lid.plate`"), "{e}");
        let e = Op::new("renmae", "x", Some("y")).err().unwrap();
        assert!(e.contains("did you mean `rename`"), "{e}");
    }

    #[test]
    fn a_bare_feature_name_works_when_only_one_part_has_it() {
        let a = ok(&[op("set", "plate.t", Some("3"))]);
        assert!(a.src.contains("rounded_plate(outer, t: 3, r: 3)"), "{}", a.src);
        let a = ok(&[op("replace", "pins", Some("add cylinder(d: 2.5, h: 2) on plate.bottom at corners(20, 10)"))]);
        assert!(a.src.contains("  pins  = add cylinder(d: 2.5, h: 2) on plate.bottom"), "{}", a.src);
    }

    #[test]
    fn text_that_does_not_parse_is_refused_and_nothing_changes() {
        let e = apply(SRC, &[op("replace", "box.holes", Some("cut hole(d: 3 on"))], None).err().unwrap();
        assert!(e.contains("unreadable"), "{e}");
        // Several edits are all or nothing.
        let e = apply(SRC, &[op("set", "wall", Some("3")), op("delete", "nothing_here", None)], None).err().unwrap();
        assert!(e.starts_with("edit 2 of 2"), "{e}");
    }

    #[test]
    fn checks_and_lines_by_words_or_number() {
        let a = ok(&[op("replace", "check:gap", Some("gap(lid, box.cavity) >= 0.2"))]);
        assert!(a.src.contains("check gap(lid, box.cavity) >= 0.2\n"), "{}", a.src);
        let b = ok(&[op("replace", "check:1", Some("check min_wall(box) >= 2"))]);
        assert!(b.src.contains("check min_wall(box) >= 2\n"), "{}", b.src);
        let c = ok(&[op("replace", "line:4", Some("param h = 25"))]);
        assert!(c.src.contains("\nparam h = 25\n"), "{}", c.src);
        let e = apply(SRC, &[op("delete", "check:volume", None)], None).err().unwrap();
        assert!(e.contains("1: `check min_wall(box) >= 1.6`"), "{e}");
    }

    #[test]
    fn what_stands_on_a_thing_goes_with_it() {
        let src = "design t \"t\"\npart a material PLA {\n  body = box(40, 30, h: 20)\n  posts = add cylinder(d: 6, h: 5) on body.top at corners(20, 20) // four\n  pilots = cut hole(d: 2, depth: 4) on posts.top\n  window = cut box(5, 5) on body.top through\n}\naccept W0752 a.posts \"fine\"\ncheck volume(a.pilots) > 1\ncheck mass(a) < 90\n";
        let c = clear(src, "a.posts").unwrap();
        assert_eq!((c.with, c.lines), (vec!["a.pilots".to_string()], 2));
        assert_eq!(c.src, "design t \"t\"\npart a material PLA {\n  body = box(40, 30, h: 20)\n  window = cut box(5, 5) on body.top through\n}\ncheck mass(a) < 90\n");
        assert_eq!(clear(src, "a.window").unwrap().with, Vec::<String>::new());
        assert_eq!(clear(src, "a.body").unwrap().with, ["a.posts", "a.pilots", "a.window"]);
        // A value others are worked out from is not to go by itself.
        assert!(clear(&src.replace("design t \"t\"\n", "let w = size(a.posts)\n"), "a.posts").is_err());
        assert_eq!(clear(src, "a").unwrap().src, "design t \"t\"\n");
    }

    #[test]
    fn edits_compose_in_order() {
        let a = ok(&[op("rename", "box.cavity", Some("pocket")), op("set", "box.pocket.r", Some("2")), op("insert-after", "box.pocket", Some("vent = cut slot(10, 3) on body.side(-x) through wall"))]);
        assert!(a.src.contains("pocket = cut pocket(inset: wall, depth: h - 2, r: 2) on body.top\n  vent = cut slot"), "{}", a.src);
        assert_eq!(a.said.len(), 3);
    }

    /// A call of the design's own function was swallowed whole by a rename of what is in it.
    #[test]
    fn a_rename_reaches_into_the_designs_own_functions() {
        let src = "let sq(v, t: gap) = v * v + gap\nlet gap = 2\nlet a = 3\nlet hook(w) = box(w, a, 5) on base.slab.top\nlet z = sq(gap * (a + 1)) - sq(a)\npart base material PLA { slab = box(sq(a), 50, 5) }\npart arm material PLA { h = hook(a) }\n";
        let to = |target: &str, name: &str| apply(src, &[Op::Rename { target: target.into(), to: name.into() }], None).unwrap_or_else(|e| panic!("{e}")).src;
        assert_eq!(to("a", "side"), src.replace("let a =", "let side =").replace("(w, a, 5)", "(w, side, 5)").replace("(a + 1)", "(side + 1)").replace("(a)", "(side)"));
        assert_eq!(to("gap", "room"), src.replace("gap", "room"));
        assert_eq!(to("base", "foot"), src.replace("base", "foot"));
        assert_eq!(to("base.slab", "plate"), src.replace("slab", "plate"));
        // Its own names are its own.
        let own = "let f(a) = a * 2\nlet a = 3\npart p material PLA { b = box(f(a), f(a: 4), 5) }\n";
        let b = apply(own, &[Op::Rename { target: "a".into(), to: "n".into() }], None).unwrap_or_else(|e| panic!("{e}")).src;
        assert_eq!(b, own.replace("let a", "let n").replace("f(a),", "f(n),"));
    }

    /// Every example: each part, part feature, param and let renamed and renamed back gives the
    /// file back byte for byte, and no rename is refused (names still resolve after each).
    /// Two builds check that a rename changes nothing built.
    #[test]
    fn renames_round_trip_on_every_example() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "weave")).collect();
        files.sort();
        let mut renamed = 0;
        for f in &files {
            let src = std::fs::read_to_string(f).unwrap();
            let (file, diags) = ploceus_lang::parser::parse(&src);
            assert!(diags.is_empty(), "{}", f.display());
            let names: Vec<String> = targets(&src, &file)
                .into_iter()
                .filter_map(|t| match &t.kind {
                    Kind::Feature { owner, component: false } => Some(format!("{owner}.{}", t.name)),
                    Kind::Param | Kind::Let | Kind::Part => Some(t.name.clone()),
                    _ => None,
                })
                .collect();
            for n in &names {
                let to = "zz_renamed";
                let a = match apply(&src, &[Op::Rename { target: n.clone(), to: to.into() }], f.parent()) {
                    // (`part peg[i]`: its loop names it.)
                    Err(e) if e.contains("that a `for` makes") => continue,
                    a => a.unwrap_or_else(|e| panic!("{}: rename {n}: {e}", f.display())),
                };
                let back_target = match n.split_once('.') {
                    Some((p, _)) => format!("{p}.{to}"),
                    None => to.to_string(),
                };
                let back_name = n.rsplit('.').next().unwrap();
                let b = apply(&a.src, &[Op::Rename { target: back_target, to: back_name.into() }], f.parent()).unwrap_or_else(|e| panic!("{}: rename back {n}: {e}", f.display()));
                assert_eq!(b.src, src, "{}: {n} did not round-trip", f.display());
                renamed += 1;
            }
        }
        assert!(renamed > 150, "only {renamed} renames");
        // Built, a renamed design is the same design.
        for (f, ops) in [("sensor_box.weave", vec![("box", "shell"), ("wall", "wall_t")]), ("hinged_box.weave", vec![("box", "shell")])] {
            let path = root.join(f);
            let src = std::fs::read_to_string(&path).unwrap();
            let ops: Vec<Op> = ops.iter().map(|(t, to)| Op::Rename { target: t.to_string(), to: to.to_string() }).collect();
            let a = apply(&src, &ops, path.parent()).unwrap();
            let (m0, m1) = (crate::evaluate_in(&src, path.parent()), crate::evaluate_in(&a.src, path.parent()));
            assert_eq!(m0.errors(), m1.errors(), "{f}");
            let vols = |m: &crate::Model| m.parts.iter().map(|p| p.mass_props().map_or(0.0, |x| (x.volume * 1e3).round())).collect::<Vec<_>>();
            assert_eq!(vols(&m0), vols(&m1), "{f}");
        }
    }

    #[test]
    fn rename_follows_names_inside_strings() {
        // A joint's part named in a `pose:` string, a load case quoted in `case:`.
        let src = "part box material PLA {\n  b = box(70, 50, h: 30)\n}\npart lid material PLA {\n  l = box(70, 50, h: 4) at {x: 0, y: 0, z: 30}\n}\nmotion {\n  lid hinge -x at {x: 0, y: 25, z: 34} range [0, 110]\n}\nloadcase drop {\n  load 10 N on lid.l.top toward -z\n}\ncheck tip_angle(box, pose: \"lid=110\") >= 15 deg\ncheck tip_angle(box, pose: \"lid = 60\", case: \"drop\") >= 10 deg\n";
        let a = apply(src, &[Op::Rename { target: "lid".into(), to: "cover".into() }], None).unwrap_or_else(|e| panic!("{e}"));
        assert!(a.src.contains("pose: \"cover=110\"") && a.src.contains("pose: \"cover = 60\""), "{}", a.src);
        assert!(!a.src.contains("lid"), "{}", a.src);
        let b = apply(src, &[Op::Rename { target: "drop".into(), to: "fall".into() }], None).unwrap_or_else(|e| panic!("{e}"));
        assert!(b.src.contains("case: \"fall\"") && b.src.contains("loadcase fall"), "{}", b.src);
        // And back, byte for byte.
        let c = apply(&a.src, &[Op::Rename { target: "cover".into(), to: "lid".into() }], None).unwrap();
        assert_eq!(c.src, src);
    }

    #[test]
    fn crlf_files_keep_crlf_on_new_lines() {
        let src = "param w = 20\r\npart p material PLA {\r\n  body = box(w, 10, h: 5)   // base\r\n}\r\n";
        let a = apply(src, &[Op::InsertAfter { target: "p.body".into(), text: "rim = add box(4, 4, h: 2) on body.top\ncap = add box(2, 2, h: 2) on rim.top".into() }, Op::Append { target: "p".into(), text: "ch = chamfer body.bottom.edges 0.4".into() }], None).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(a.src.matches('\n').count(), a.src.matches("\r\n").count(), "{:?}", a.src);
        assert_eq!(a.src, "param w = 20\r\npart p material PLA {\r\n  body = box(w, 10, h: 5)   // base\r\n  rim = add box(4, 4, h: 2) on body.top\r\n  cap = add box(2, 2, h: 2) on rim.top\r\n  ch = chamfer body.bottom.edges 0.4\r\n}\r\n");
    }
}
