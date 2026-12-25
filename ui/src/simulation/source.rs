//! Edits the Checks tab makes to the design's source, as a range to replace and what goes
//! there. Lines are found in the text as it is now, never by a build's old positions alone.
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

#[cfg(test)]
mod tests {
    use super::*;
    const SRC: &str = include_str!("../../../examples/loaded_bracket.weave");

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
    fn catches_a_typing_slip_before_writing_it() {
        let k = SRC.find("2 kg at").unwrap();
        assert!(parses(SRC, &(k..k + 4, "3 kg".into())).is_ok());
        assert!(parses(SRC, &(k..k + 4, "3 kg)".into())).is_err());
    }

    #[test]
    fn every_material_offered_is_one_the_build_knows() {
        for m in ploceus_eval::material::all() {
            let w = m.word();
            assert_eq!(ploceus_eval::material::lookup(w.trim_matches('"')).map(|x| x.name), Some(m.name), "{w}");
            assert!(parse(&format!("part a material {w} {{ b = box(1, 1, 1) }}")).1.is_empty(), "{w}");
        }
    }
}
