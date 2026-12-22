//! Edits the Checks tab makes to the design's source, as a range to replace and what goes
//! there. Lines are found in the text as it is now, never by a build's old positions alone.
use ploceus_lang::ast::{Expr, Ident, Item, Part};
use ploceus_lang::parser::parse;
use std::ops::Range;

pub type Edit = (Range<usize>, String);

/// In `load 2 kg at bracket.lip.top toward -z`: where the amount and the place are.
pub fn load_ranges(line: &str) -> Option<(Range<usize>, Range<usize>)> {
    let kind = line.find(char::is_whitespace)?;
    if !matches!(&line[..kind], "load" | "pressure" | "torque") {
        return None;
    }
    let (at, word) = [" at ", " on "].iter().filter_map(|w| line[kind..].find(w).map(|i| (kind + i, w.len()))).min()?;
    let start = at + word;
    let end = [" toward ", " around ", " cycles:", " for:", " \"", "//"].iter().filter_map(|w| line[start..].find(w).map(|i| start + i)).min().unwrap_or(line.len());
    Some((trimmed(line, kind..at), trimmed(line, start..end)))
}

fn trimmed(s: &str, r: Range<usize>) -> Range<usize> {
    let part = &s[r.clone()];
    let start = r.start + part.len() - part.trim_start().len();
    start..start + part.trim().len()
}

/// The line a build read at `start`, if the text still has it there.
pub fn still_there(src: &str, start: usize, line: &str) -> bool {
    src.get(start..start + line.len()) == Some(line)
}

/// Whether the text still parses with these edits made (so a typing slip is caught before it
/// is written).
pub fn parses(src: &str, (range, new): &Edit) -> Result<(), String> {
    let mut next = src.to_string();
    next.replace_range(range.clone(), new);
    let before = parse(src).1.len();
    match parse(&next).1.into_iter().nth(before) {
        Some(d) => Err(d.message),
        None => Ok(()),
    }
}

fn header<'a>(items: &'a [Item], part: &str) -> Option<&'a Part> {
    items.iter().find_map(|i| match i {
        Item::Part(p) if p.name.name == part => Some(p),
        _ => None,
    })
}

/// Whether `part` is written in this file (one from another file is changed there).
pub fn has_part(src: &str, part: &str) -> bool {
    header(&parse(src).0.items, part).is_some()
}

/// Set (or with `None` drop) `material PETG` or `print: -x` in a part's first line.
pub fn part_word(src: &str, part: &str, key: &str, value: Option<&str>) -> Option<Edit> {
    let (file, _) = parse(src);
    let p = header(&file.items, part)?;
    let old: Option<&(Ident, Option<Ident>)> = p.modifiers.iter().find(|(k, _)| k.name == key);
    let written = |v: &str| if key == "material" { format!("material {v}") } else { format!("{key}: {v}") };
    match (old, value) {
        (Some((k, v)), new) => {
            let end = v.as_ref().map_or(k.span.end, |v| v.span.end) as usize;
            let start = k.span.start as usize;
            Some(match new {
                Some(v) => (start..end, written(v)),
                // With the space before it.
                None => (src[..start].trim_end().len()..end, String::new()),
            })
        }
        (None, Some(v)) => {
            let end = p.name.span.end as usize;
            Some((end..end, format!(" {}", written(v))))
        }
        (None, None) => None,
    }
}

/// Set a value of the `printer { … }` block, adding the value or the block when missing.
pub fn printer_value(src: &str, key: &str, value: &str) -> Edit {
    let (file, _) = parse(src);
    let block = file.items.iter().find_map(|i| match i {
        Item::Settings { kind, fields, span, .. } if kind.name == "printer" => Some((fields, *span)),
        _ => None,
    });
    if let Some((fields, span)) = block {
        let old: Option<&(Ident, Expr)> = fields.iter().find(|(k, _)| k.name == key);
        if let Some((_, e)) = old {
            return (e.span.start as usize..e.span.end as usize, value.into());
        }
        if let Some(open) = src[span.start as usize..].find('{') {
            let at = span.start as usize + open + 1;
            let comma = if fields.is_empty() { " " } else { "," };
            return (at..at, format!(" {key}: {value}{comma}"));
        }
    }
    let sep = if src.is_empty() || src.ends_with('\n') { "" } else { "\n" };
    (src.len()..src.len(), format!("{sep}printer {{ {key}: {value} }}\n"))
}

/// A material's name as the language reads it: one word.
pub fn material_word(m: &ploceus_eval::material::Material) -> &str {
    if m.name.chars().all(|c| c.is_ascii_alphanumeric()) { m.name } else { m.aliases.first().copied().unwrap_or(m.name) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SRC: &str = include_str!("../../../examples/loaded_bracket.weave");

    fn apply(src: &str, (r, new): Edit) -> String {
        let mut s = src.to_string();
        s.replace_range(r, &new);
        assert!(parse(&s).1.is_empty(), "does not parse:\n{s}");
        s
    }

    #[test]
    fn finds_the_parts_of_a_load_line() {
        let l = "load 20 N at hook.tip toward -z \"bag\"";
        let (v, on) = load_ranges(l).unwrap();
        assert_eq!((&l[v], &l[on]), ("20 N", "hook.tip"));
        let l = "pressure 0.2 MPa on tank.inside";
        let (v, on) = load_ranges(l).unwrap();
        assert_eq!((&l[v], &l[on]), ("0.2 MPa", "tank.inside"));
        let l = "load 5 N at clip.tip cycles: 10000 for: 1 year";
        assert_eq!(&l[load_ranges(l).unwrap().1], "clip.tip");
        assert!(load_ranges("fixed a.b").is_none());
    }

    #[test]
    fn edits_the_part_and_the_printer_in_place() {
        let s = apply(SRC, part_word(SRC, "bracket", "print", Some("-x")).unwrap());
        assert!(s.contains("part bracket print: -x {"));
        let s = apply(&s, part_word(&s, "bracket", "material", Some("PLA")).unwrap());
        assert!(s.contains("part bracket material PLA print: -x {"));
        let s = apply(&s, part_word(&s, "bracket", "material", Some("ASA")).unwrap());
        let s = apply(&s, part_word(&s, "bracket", "print", None).unwrap());
        assert!(s.contains("part bracket material ASA {"), "{s}");
        let s = apply(&s, printer_value(&s, "infill", "40"));
        let s = apply(&s, printer_value(&s, "infill", "25"));
        assert!(s.contains("infill: 25,") && !s.contains("40,"));
        assert!(apply("part a { b = box(1, 1, 1) }", printer_value("part a { b = box(1, 1, 1) }", "walls", "3")).ends_with("\nprinter { walls: 3 }\n"));
        assert!(part_word(SRC, "nobody", "print", Some("-x")).is_none());
    }

    #[test]
    fn catches_a_typing_slip_before_writing_it() {
        let k = SRC.find("2 kg at").unwrap();
        assert!(parses(SRC, &(k..k + 4, "3 kg".into())).is_ok());
        assert!(parses(SRC, &(k..k + 4, "3 kg)".into())).is_err());
    }

    #[test]
    fn every_material_offered_is_one_the_build_knows() {
        for m in ploceus_eval::material::MATERIALS.iter() {
            let w = material_word(m);
            assert_eq!(ploceus_eval::material::lookup(w).map(|x| x.name), Some(m.name), "{w}");
            assert!(parse(&format!("part a material {w} {{ b = box(1, 1, 1) }}")).1.is_empty(), "{w}");
        }
    }
}
