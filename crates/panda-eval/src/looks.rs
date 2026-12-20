//! A design whose requirements are about how it looks must say so in a check.
//!
//! "Cute", "sleek", "a nice gift": no measure tests these, and no second model reviews the
//! picture. What keeps them from being skipped is the design's own list: when its `//`
//! requirement comments (or its `design` title) ask for a look and no `check looks(…)` states
//! it, the build warns (W0599), with the line that asked. Once a `looks` check is there, W0553
//! keeps it a warning until the views have been looked at and written down as `seen:`.

use crate::Model;
use panda_lang::{Diag, Span};

/// Words and phrases that ask for a look, matched as whole words in lower case.
const WORDS: &[&str] = &[
    "cute", "sleek", "pretty", "beautiful", "elegant", "stylish", "aesthetic", "aesthetically", "attractive", "adorable", "charming", "whimsical", "playful", "handsome",
    "gorgeous", "lovely", "minimalist", "decorative", "ornament", "ornamental", "gift", "appearance", "appealing", "vibe", "vibes", "cozy", "cosy", "cool-looking",
    "good-looking", "nice-looking", "friendly-looking", "eye-catching", "fancy", "retro", "futuristic", "sculptural", "kawaii", "chunky", "dainty",
];
const PHRASES: &[&str] = &["looks like", "look like", "looks nice", "look nice", "looks good", "look good", "looks great", "look great", "looks cool", "look cool", "shaped like", "in the shape of", "look and feel", "the look of"];

/// The first words of `line` that ask for a look, if any.
pub fn asks_for_look(line: &str) -> Option<&'static str> {
    let l = line.to_lowercase();
    if let Some(p) = PHRASES.iter().find(|p| l.contains(*p)) {
        return Some(p);
    }
    l.split(|c: char| !c.is_alphanumeric() && c != '-').find_map(|w| WORDS.iter().find(|x| **x == w).copied())
}

/// W0599: the requirements ask for a look, no `check looks(…)` says what it is.
pub(crate) fn unstated(src: &str, model: &Model) -> Option<Diag> {
    if model.checks.iter().any(|c| c.look.is_some() || c.text.trim_start().starts_with("looks(")) {
        return None;
    }
    let mut at = 0usize;
    for line in src.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let t = line.trim_start();
        let said = if let Some(c) = t.strip_prefix("//") {
            c
        } else if t.starts_with("design ") {
            // `design kitten "A cute kitten for a desk"`: the title.
            t.split_once('"').map_or("", |(_, rest)| rest)
        } else {
            continue;
        };
        let Some(word) = asks_for_look(said) else { continue };
        let lead = line.len() - t.len();
        let span = Span::new(start + lead, start + line.trim_end().len());
        let quoted: String = said.trim().trim_end_matches('"').chars().take(80).collect();
        return Some(
            Diag::warning(
                "W0599",
                format!("the requirements ask for a look (\"{quoted}\": \"{word}\"), but no `check looks(…)` says what it is, so nothing holds the design to it"),
                span,
            )
            .fix("write the look as the plain shapes someone would see in each view, `check looks(\"front: …; side: …\")`; render it in studio style, and once you have looked, add what each view shows as `seen:`. Give parts a real filament colour where colour is part of the look (`part body color \"galaxy black\" {`)"),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_ask_for_a_look() {
        assert_eq!(asks_for_look("A cute desk buddy"), Some("cute"));
        assert_eq!(asks_for_look("should look like a little whale"), Some("look like"));
        assert_eq!(asks_for_look("a nice GIFT for my mum"), Some("gift"));
        // Not appearance.
        assert_eq!(asks_for_look("holds a 75 mm phone, cable exits at the back"), None);
        assert_eq!(asks_for_look("the slot must look straight down at the floor"), None);
        assert_eq!(asks_for_look("screws: M3 countersunk"), None);
    }
}
