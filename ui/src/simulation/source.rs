//! Edits the Checks tab makes to the design's source, as a range to replace and what goes
//! there. Lines are found in the text as it is now, never by a build's old positions alone.
use ploceus_lang::parser::parse;
use std::ops::Range;

pub type Edit = (Range<usize>, String);

/// How much, as written: in `load 2 kg at bracket.lip.top toward -z`, "2 kg".
pub fn amount(line: &str) -> Option<&str> {
    let (kind, rest) = line.split_once(char::is_whitespace)?;
    if !matches!(kind, "load" | "pressure" | "torque") {
        return None;
    }
    let end = [" at ", " on "].iter().filter_map(|w| rest.find(w)).min()?;
    Some(rest[..end].trim())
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
    fn finds_how_much_a_load_line_says() {
        assert_eq!(amount("load 20 N at hook.tip toward -z \"bag\""), Some("20 N"));
        assert_eq!(amount("pressure 0.2 MPa on tank.inside"), Some("0.2 MPa"));
        assert_eq!(amount("fixed a.b"), None);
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
