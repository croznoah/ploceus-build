//! A part of the design, attached to a message from its page: its shape, its picture, and what the
//! last build knows of it, in words for the agent. While it waits to be sent it is made again
//! when the design is built again.
use super::*;
use crate::data::ModelKind;
use crate::real::Build;

pub(super) struct Shape {
    pub part: String,
    pub model: Arc<ploceus_eval::Model>,
    /// By itself, on nothing: as the view draws it, its colour times how much it covers.
    pub picture: Option<image::RgbaImage>,
    pub note: String,
}

impl Shape {
    /// Its picture as files have it, and the same on a plain ground (for the agent: on nothing, a
    /// white part or a black one may not be told from what is behind it).
    pub fn pictures(&self) -> Option<(image::RgbaImage, image::RgbaImage)> {
        const GROUND: u8 = 214;
        let own = self.picture.as_ref()?;
        let (mut clear, mut solid) = (own.clone(), own.clone());
        for px in clear.pixels_mut() {
            let [r, g, b, a] = px.0;
            px.0 = Color32::from_rgba_premultiplied(r, g, b, a).to_srgba_unmultiplied();
        }
        for px in solid.pixels_mut() {
            let [r, g, b, a] = px.0;
            let over = |c: u8| c.saturating_add((GROUND as u32 * (255 - a as u32) / 255) as u8);
            px.0 = [over(r), over(g), over(b), 255];
        }
        Some((clear, solid))
    }
}

/// `text` names `part`: that word by itself, not within a longer name.
fn names(text: &str, part: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(part).any(|(i, _)| !text[..i].chars().next_back().is_some_and(word) && !text[i + part.len()..].chars().next().is_some_and(word))
}

/// The first `most` characters of it.
fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most { text.into() } else { text.chars().take(most).chain(['…']).collect() }
}

/// What the build's summary says of the part under its own name, and the part it is the same as.
fn block<'a>(digest: &'a str, part: &str) -> (Vec<&'a str>, Option<&'a str>) {
    let mut lines = digest.lines().skip_while(|l| !l.strip_prefix("part ").is_some_and(|r| r.split([' ', ':', '(']).next() == Some(part)));
    let Some(head) = lines.next() else { return (vec![], None) };
    let twin = head.split_once("the same as `").and_then(|(_, r)| r.split_once('`')).map(|(n, _)| n);
    let under = lines.take_while(|l| l.starts_with(' '));
    (std::iter::once(head).chain(under).collect(), twin)
}

/// What there is to know of `part`, for the agent. `src` is the design's file.
pub(super) fn about(b: &Build, part: &str, src: &str, file: &str) -> String {
    use std::fmt::Write;
    const ROWS: usize = 40;
    let mut o = String::new();
    let design = b.design.as_ref().map_or(file, |d| d.0.as_str());
    let _ = writeln!(o, "This is the part `{part}` of the design `{design}` ({file}), which the user picked in the 3D view and attached. \"This\", \"it\" or \"this part\" in their message means it. The file is its exact shape as last built, in mm, where it is in the design; change it in the design, not in that file. The picture shows it by itself, from its front right and above. What the build knows of it:");

    // Where it is written.
    let (parsed, _) = ploceus_lang::parser::parse(src);
    let span = parsed.items.iter().find_map(|i| match i {
        ploceus_lang::ast::Item::Part(p) if p.name.name == part => Some((p.span.start as usize, p.span.end as usize)),
        _ => None,
    });
    if let Some((from, to)) = span
        && let Some(own) = src.get(from..to)
    {
        let first = src[..from].matches('\n').count() + 1;
        let rows: Vec<&str> = own.trim_end().lines().collect();
        let _ = writeln!(o, "\nSource, {file} from line {first}:\n{}", rows[..rows.len().min(ROWS)].join("\n"));
        if rows.len() > ROWS {
            let _ = writeln!(o, "… to line {}", first + rows.len() - 1);
        }
    } else {
        let _ = writeln!(o, "\nIt is not written in {file} itself: it comes from a file that one includes.");
    }

    // Its size, place and features.
    let (own, twin) = block(&b.digest, part);
    let twin = twin.map(|n| block(&b.digest, n).0).unwrap_or_default();
    for lines in [own, twin].iter().filter(|l| !l.is_empty()) {
        let _ = writeln!(o, "\n{}", lines[..lines.len().min(ROWS)].join("\n"));
        if lines.len() > ROWS {
            let _ = writeln!(o, "  … {} more", lines.len() - ROWS);
        }
    }
    let mut facts = vec![];
    if let Some(p) = b.part(part) {
        if p.reference {
            facts.push("a reference: not part of the design, but what it goes on or is for".to_string());
        } else if p.bought {
            facts.push("bought: part of the design, and not made".to_string());
        } else if let Some(of) = p.of {
            facts.push(format!("{}, {}", of.row.name, crate::model_view::menu::made_title(p.made.unwrap_or(of.made))));
        }
        if let Some((g, c)) = p.weighs {
            facts.push(format!("weighs {g:.1} g, centre of mass at ({:.1}, {:.1}, {:.1})", c.x, c.y, c.z));
        }
        if b.prints.iter().any(|x| x.part == part) {
            facts.push(format!("{:.0}% infill{}", b.machine.infill * 100., if b.machine.given.contains(&"infill") { "" } else { " (assumed)" }));
        }
    }
    if !facts.is_empty() {
        let _ = writeln!(o, "\nMade: {}", facts.join("; "));
    }

    // What else names it.
    let mut list = |title: &str, rows: Vec<String>| {
        if !rows.is_empty() {
            let _ = writeln!(o, "\n{title}:\n{}", rows.iter().take(ROWS).map(|r| format!("- {}", short(r, 1500))).collect::<Vec<_>>().join("\n"));
        }
    };
    list("Problems", b.diags.iter().filter(|d| names(&d.message, part)).map(|d| format!("{} {} (line {}): {}", if d.error { "error" } else { "warning" }, d.code, d.line, d.message)).collect());
    let checks = b.checks.iter().filter(|c| !c.text.starts_with("looks(") && (names(&c.text, part) || names(&c.detail, part) || c.with.iter().any(|w| w == part)));
    list("Checks", checks.map(|c| {
        let state = if c.waits { "not run" } else { match c.pass { Some(true) => "pass", Some(false) => "FAIL", None => "no answer" } };
        format!("{state}: {}{}", c.text, if c.detail.is_empty() { String::new() } else { format!(" ({})", c.detail) })
    }).collect());
    list("Strength", b.strength.iter().filter(|s| s.part == part).filter_map(|s| {
        let a = s.answer.as_ref()?;
        let at = a.stress_at;
        Some(format!("load case {}: {:.2} MPa at ({:.1}, {:.1}, {:.1}), {:.1} times under its yield of {:.1} MPa, bends {:.3} mm ({})", if s.case.is_empty() { "of the design" } else { &s.case }, a.stress, at.x, at.y, at.z, a.safety, a.yields, a.deflection, a.tier))
    }).collect());
    list("Hardware", b.hardware.iter().map(|h| &h.line).filter(|l| l.part.as_deref() == Some(part) || l.drawn.iter().chain(l.at.iter().map(|a| &a.0)).chain(l.placed.iter().map(|a| &a.0)).any(|n| n == part)).map(|l| {
        let mut at: Vec<String> = l.at.iter().filter(|a| a.0 == part).map(|a| format!("`{}.{}`", a.0, a.1)).collect();
        at.dedup();
        format!("{} x{}{}", l.words, l.count, if at.is_empty() { String::new() } else { format!(" at {}", at.join(", ")) })
    }).collect());
    // (Its joints, how it prints, the gaps round it. Of a long note, what is said of this part.)
    let (whole, member) = (format!("`{part}`"), format!("`{part}."));
    let said = |s: &str| s.contains(&whole) || s.contains(&member);
    list("Notes", b.digest.lines().filter(|l| l.starts_with("note[") && said(l)).filter_map(|l| {
        let l = l.split_once("] ").map_or(l, |x| x.1);
        if l.chars().count() <= 600 && !l.starts_with("let go: ") {
            return Some(l.to_string());
        }
        let (topic, rest) = l.split_once(": ")?;
        // (Which plate it is on, or that it was not let go, says nothing of the part.)
        if matches!(topic, "plates" | "let go") {
            return None;
        }
        let of_it = |c: &str| {
            if c.chars().count() <= 600 { c.to_string() } else { format!("{}, …", c.split(", ").enumerate().filter(|(i, x)| *i == 0 || said(x)).map(|x| x.1).collect::<Vec<_>>().join(", ")) }
        };
        Some(format!("{topic}: {}", rest.split("; ").filter(|c| said(c)).map(of_it).collect::<Vec<_>>().join("; ")))
    }).collect());
    o.trim_end().to_string()
}

impl ChatState {
    /// `part` is attached to what is being written in `design`'s chat.
    pub(crate) fn holds_part(&self, design: u32, part: &str) -> bool {
        self.drafts.get(&self.draft_key(design)).is_some_and(|d| d.wants(part))
    }

    /// Attach `part` to what is being written, or take it off again. What is written stays as it is.
    pub(crate) fn toggle_part(&mut self, design: u32, part: &str, now: f64) {
        let draft = self.drafts.entry(self.draft_key(design)).or_default();
        if !draft.drop_part(part, now) {
            draft.want(part);
            self.list = false;
            self.shot = true;
        }
    }
}

/// Make the parts attached in the open chat that are not there yet, or are of an older build.
pub(super) fn bring(app: &mut App, ctx: &egui::Context) {
    let Some((design, kind, color, file)) = app.current().map(|p| (p.id, p.model, p.theme, p.file.clone())) else { return };
    let key = app.editor.chat.draft_key(design);
    let due = app.editor.chat.drafts.get(&key).map(|d| d.due(kind)).unwrap_or_default();
    if due.is_empty() || !can(kind) {
        return;
    }
    let Some(b) = crate::real::get(kind) else { return };
    let Some(model) = b.model.clone() else { return };
    let src = app.docs.get(&design).map(|d| d.text.clone()).unwrap_or_default();
    let file = file.and_then(|f| f.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "design.weave".into());
    for part in due {
        let picture = app.renderer.as_mut().zip(app.rs.as_ref()).filter(|_| b.part(&part).is_some()).and_then(|(g, rs)| g.thumbnail_of(rs, kind, color, 256., 2., Some(&part)).0.snapshot(rs));
        let Some(draft) = app.editor.chat.drafts.get_mut(&key) else { return };
        draft.made(&part, kind);
        // (Gone from the design since: it stays as it was attached.)
        if b.part(&part).is_some() {
            let note = about(&b, &part, &src, &file);
            draft.load(ctx, Some(vec![attachments::Source::Part(Box::new(Shape { part, model: model.clone(), picture, note }))]));
        }
    }
}

/// The parts of this build can be attached: it is whole, not only its shapes.
pub(crate) fn can(kind: ModelKind) -> bool {
    crate::real::get(kind).is_some_and(|b| !b.partial && b.model.is_some())
}
