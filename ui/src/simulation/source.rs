//! What the Checks tab reads off the lines of a design's source.

/// How much, as written: in `load 2 kg at bracket.lip.top toward -z`, "2 kg".
pub fn amount(line: &str) -> Option<&str> {
    let (kind, rest) = line.split_once(char::is_whitespace)?;
    if !matches!(kind, "load" | "pressure" | "torque") {
        return None;
    }
    let end = [" at ", " on "].iter().filter_map(|w| rest.find(w)).min()?;
    Some(rest[..end].trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_lang::parser::parse;

    #[test]
    fn finds_how_much_a_load_line_says() {
        assert_eq!(amount("load 20 N at hook.tip toward -z \"bag\""), Some("20 N"));
        assert_eq!(amount("pressure 0.2 MPa on tank.inside"), Some("0.2 MPa"));
        assert_eq!(amount("fixed a.b"), None);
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
