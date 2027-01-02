//! What holds glued parts, by the word after `with`: what to buy, and how long to hold it.
//!
//! The times are the makers' (docs/adhesive-sources.md). Where none was found the packet is
//! pointed to, and no number is made up.

#[derive(Debug, PartialEq)]
pub enum Form {
    Glue,
    Tape,
    Paste,
}

#[derive(Debug, PartialEq)]
pub struct Kind {
    pub name: &'static str,
    /// Other words for it, and brands that are nothing else.
    also: &'static [&'static str],
    pub form: Form,
    /// What to do once the parts are together.
    pub then: &'static str,
    /// Whether it holds the parts to each other. (Thermal paste does not.)
    pub holds: bool,
}

const PACKET: &str = "Hold it for as long as its packet says.";

const fn glue(name: &'static str, also: &'static [&'static str], then: &'static str) -> Kind {
    Kind { name, also, form: Form::Glue, then, holds: true }
}

const fn tape(name: &'static str, also: &'static [&'static str], then: &'static str) -> Kind {
    Kind { name, also, form: Form::Tape, then, holds: true }
}

/// (One whose name has another's in it is before that: `quick epoxy`, `thermal tape`.)
const KINDS: [Kind; 14] = [
    glue("superglue", &["super glue", "ca glue", "cyanoacrylate", "cyano", "krazy glue"], "Press for 30 seconds, then leave it alone for 5 minutes."),
    glue("quick epoxy", &["5 minute epoxy", "five minute epoxy", "fast epoxy"], PACKET),
    tape("thermal tape", &["thermal adhesive tape", "thermal pad", "thermally conductive tape"], "Press it down hard all over."),
    glue("thermal adhesive", &["thermal epoxy", "thermal glue", "thermal silicone"], PACKET),
    glue("epoxy", &["j-b weld", "jb weld"], "Clamp it and leave it alone for 6 hours. It is at full strength after 24."),
    glue("wood glue", &["titebond", "pva glue", "pva", "white glue", "carpenter's glue"], "Clamp it for an hour, and put no load on it for 24."),
    glue("contact cement", &["contact adhesive", "contact glue"], "Coat both faces, wait 15 to 20 minutes until they are tacky, then press them together. They cannot be moved after that."),
    glue("hot glue", &["hot melt"], "Put them together within 15 seconds and hold for a minute."),
    glue("plastic cement", &["solvent cement", "acrylic cement", "weld-on", "pvc cement", "model cement"], "Hold it still for 3 minutes. It is at full strength after 72 hours."),
    glue("construction adhesive", &["liquid nails", "grab adhesive"], PACKET),
    glue("silicone", &["rtv"], "Press it together and leave it alone for 24 hours."),
    Kind { name: "thermal paste", also: &["thermal grease", "thermal compound", "heat sink paste"], form: Form::Paste, then: "A thin layer all over is enough. It does not hold the parts.", holds: false },
    tape("double-sided tape", &["double sided tape", "foam tape", "vhb", "mounting tape", "adhesive tape", "tape"], "Press it down hard all over. It holds half its strength after 20 minutes, and all of it after 72 hours."),
    glue("glue", &["adhesive"], PACKET),
];

fn plain(s: &str) -> String {
    s.to_lowercase().replace(['_', '-'], " ")
}

/// The kind `words` are, or a product's name says it is (`Gorilla Wood Glue`).
pub fn kind(words: &str) -> Option<&'static Kind> {
    let said = format!(" {} ", plain(words));
    let has = |n: &str| said.contains(&format!(" {} ", plain(n)));
    KINDS.iter().find(|k| has(k.name) || k.also.iter().any(|a| has(a)))
}

/// The one these words name, and nothing more.
pub(crate) fn named(words: &str) -> Option<&'static Kind> {
    let said = plain(words);
    KINDS.iter().find(|k| plain(k.name) == said || k.also.iter().any(|a| plain(a) == said))
}

/// What a design can write, to be listed.
pub(crate) fn names() -> Vec<&'static str> {
    KINDS.iter().map(|k| k.name).filter(|n| *n != "glue").collect()
}

pub(crate) fn near(words: &str) -> Option<&'static str> {
    ploceus_lang::diag::suggest(&plain(words), KINDS.iter().flat_map(|k| std::iter::once(k.name).chain(k.also.iter().copied())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_product_is_of_a_kind() {
        let of = |s: &str| kind(s).map(|k| k.name);
        assert_eq!(of("Titebond III"), Some("wood glue"));
        assert_eq!(of("Gorilla Wood Glue"), Some("wood glue"));
        assert_eq!(of("3M VHB tape 5952"), Some("double-sided tape"));
        assert_eq!(of("thermal tape"), Some("thermal tape"));
        assert_eq!(of("Loctite Super Glue Ultra Gel"), Some("superglue"));
        assert_eq!(of("5 minute epoxy"), Some("quick epoxy"));
        assert_eq!(of("Bondo"), None);
        assert!(named("gorilla wood glue").is_none());
        assert_eq!(near("superglu"), Some("superglue"));
        // (Each is found by its own name.)
        assert!(KINDS.iter().all(|k| kind(k.name) == Some(k)));
    }
}
