//! American spelling for what the engine says. Its messages, and the names in its tables, are
//! written in British English, and tests and saved designs go by them: they are turned as they
//! come into the app. What is in backticks is the design's own language, and stays.

use std::borrow::Cow;

/// Parts of words, the longer before what is in them.
const SPELT: [(&str, &str); 57] = [
    ("aluminium", "aluminum"),
    ("analyse", "analyze"),
    ("analysing", "analyzing"),
    ("anodis", "anodiz"),
    ("artefact", "artifact"),
    ("behaviour", "behavior"),
    ("bevelled", "beveled"),
    ("cancelled", "canceled"),
    ("cancelling", "canceling"),
    ("catalogue", "catalog"),
    ("centred", "centered"),
    ("centring", "centering"),
    ("centre", "center"),
    ("channelled", "channeled"),
    ("characteris", "characteriz"),
    ("colour", "color"),
    ("crystallis", "crystalliz"),
    ("draught", "draft"),
    ("favour", "favor"),
    ("fibre", "fiber"),
    ("finalis", "finaliz"),
    ("galvanis", "galvaniz"),
    ("grey", "gray"),
    ("idealis", "idealiz"),
    ("initialis", "initializ"),
    ("judgement", "judgment"),
    ("labelled", "labeled"),
    ("labelling", "labeling"),
    ("levelled", "leveled"),
    ("levelling", "leveling"),
    ("licence", "license"),
    ("manoeuvr", "maneuver"),
    ("maximis", "maximiz"),
    ("minimis", "minimiz"),
    ("metre", "meter"),
    ("modelled", "modeled"),
    ("modelling", "modeling"),
    ("mould", "mold"),
    ("neighbour", "neighbor"),
    ("normalis", "normaliz"),
    ("optimis", "optimiz"),
    ("organis", "organiz"),
    ("plough", "plow"),
    ("polaris", "polariz"),
    ("programme", "program"),
    ("realise", "realize"),
    ("recognis", "recogniz"),
    ("stabilis", "stabiliz"),
    ("standardis", "standardiz"),
    ("sulph", "sulf"),
    ("summaris", "summariz"),
    ("travelled", "traveled"),
    ("travelling", "traveling"),
    ("tyre", "tire"),
    ("vapour", "vapor"),
    ("visualis", "visualiz"),
    ("vulcanis", "vulcaniz"),
];

/// `s` in American spelling.
pub fn american(s: &str) -> Cow<'_, str> {
    american_but(s, |_| false)
}

/// The same, but for the words that are `names`: a part may be called anything.
pub fn american_but(s: &str, names: impl Fn(&str) -> bool) -> Cow<'_, str> {
    let mut out = String::new();
    // What of `s` is in `out` so far.
    let (mut done, mut code, mut from) = (0, false, None);
    for (i, c) in s.char_indices().chain([(s.len(), ' ')]) {
        // (A word with a digit or an underscore in it is a name.)
        if c.is_alphanumeric() || c == '_' {
            from = from.or(Some(i));
            continue;
        }
        if let Some(a) = from.take()
            && !code
            && let word = &s[a..i]
            && !names(word)
            && let Some(new) = respelt(word)
        {
            out.push_str(&s[done..a]);
            out.push_str(&new);
            done = i;
        }
        code ^= c == '`' && i < s.len();
    }
    if done == 0 {
        return Cow::Borrowed(s);
    }
    out.push_str(&s[done..]);
    Cow::Owned(out)
}

fn respelt(word: &str) -> Option<String> {
    if !word.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let low = word.to_ascii_lowercase();
    let (at, old, new) = SPELT.iter().find_map(|(old, new)| low.find(old).map(|at| (at, old, new)))?;
    // ("Minimise" and "minimisation", but not "optimism".)
    if old.ends_with("is") && !["e", "i", "a"].iter().any(|x| low[at + old.len()..].starts_with(x)) {
        return None;
    }
    let (head, tail) = (&word[..at], &word[at + old.len()..]);
    let first = word.as_bytes()[at].is_ascii_uppercase();
    let mid = if word.len() > 1 && word.bytes().all(|b| b.is_ascii_uppercase()) {
        new.to_ascii_uppercase()
    } else if first {
        new[..1].to_ascii_uppercase() + &new[1..]
    } else {
        new.to_string()
    };
    Some(format!("{head}{mid}{tail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_speaks_american_here() {
        for (old, new) in [
            ("Aluminium 6061-T6", "Aluminum 6061-T6"),
            ("its centre of mass is 4 mm from the centreline", "its center of mass is 4 mm from the centerline"),
            ("sizes as modelled at 20 °C", "sizes as modeled at 20 °C"),
            ("Moulding: a grey, anodised part", "Molding: a gray, anodized part"),
            ("two neighbouring walls, off-centred", "two neighboring walls, off-centered"),
            ("GREY", "GRAY"),
            // The design's own words stay.
            ("add `made: moulded` to the moulded part", "add `made: moulded` to the molded part"),
            ("centre_plate is 2 mm from centre2", "centre_plate is 2 mm from centre2"),
            ("nothing to turn: a model, a center, a meter", "nothing to turn: a model, a center, a meter"),
        ] {
            assert_eq!(american(old), new);
        }
        assert_eq!(american_but("centre is 2 mm off centred", |w| w == "centre"), "centre is 2 mm off centered");
    }
}
