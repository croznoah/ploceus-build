//! A design whose requirements are about how it looks must say so in a check.
//!
//! "Cute", "sleek", "a nice gift": no measure tests these, and no second model reviews the
//! picture. What keeps them from being skipped is the design's own list: when its `//`
//! requirement comments (or its `design` title) ask for a look and no `check looks(…)` states
//! it, the build warns (W0599), with the line that asked. Once a `looks` check is there, W0553
//! keeps it a warning until the views have been looked at and written down as `seen:`.
//!
//! Agents restate the request in their own words and drop the adjective ("cute" becomes "cat
//! look: ears, eyes, tail"), so two more signals make it hard to skip: a requirement naming a
//! look as a noun ("rocket look", "look: …", "styled", "themed", "resembles"), and the design's
//! own structure: a figure, with two or more parts or features named for a face or body (ears,
//! eyes, nose, tail, beak, …) that exist only to be seen.

use crate::Model;
use ploceus_lang::ast::{File, Item};
use ploceus_lang::{Diag, Span};

/// Words and phrases that ask for a look, matched as whole words in lower case.
const WORDS: &[&str] = &[
    "cute", "sleek", "pretty", "beautiful", "elegant", "stylish", "aesthetic", "aesthetically", "attractive", "adorable", "charming", "whimsical", "playful", "handsome",
    "gorgeous", "lovely", "minimalist", "decorative", "ornament", "ornamental", "gift", "appearance", "appealing", "vibe", "vibes", "cozy", "cosy", "cool-looking",
    "good-looking", "nice-looking", "friendly-looking", "eye-catching", "fancy", "retro", "futuristic", "sculptural", "kawaii", "chunky", "dainty",
    "distinctive", "iconic", "standout", "fun", "funky", "cheerful", "organic", "boring", "steampunk", "low-poly", "lowpoly", "scandinavian", "nordic", "art-deco",
    "stylised", "stylized",
];
const PHRASES: &[&str] = &[
    "looks like", "look like", "looks nice", "look nice", "looks good", "look good", "looks great", "look great", "looks cool", "look cool", "shaped like", "in the shape of",
    "look and feel", "the look of", "a present", "as a present", "nice present", "birthday present",
    "art deco", "art nouveau", "low poly", "mid-century", "mid century", "reads as a", "read as a", "reads as an", "read as an", "light pattern", "pattern of light", "dots of light", "pattern on the wall", "pattern on the walls", "dotted pattern",
];
/// After "pretty", these make it "quite" ("pretty strong walls"), not a look.
const PRETTY_AS_QUITE: &[&str] = &[
    "much", "strong", "sturdy", "stiff", "rigid", "solid", "tough", "small", "big", "large", "tall", "short", "long", "wide", "narrow", "thin", "thick", "deep", "shallow",
    "tight", "loose", "fast", "quick", "slow", "simple", "easy", "hard", "good", "well", "close", "high", "low", "light", "heavy", "cheap", "standard", "basic", "accurate",
    "precise", "compact", "flat", "important", "common", "sure", "safe", "smooth", "quiet", "low-profile", "robust",
];

/// Words that make a requirement about a look by naming one: "styled", "themed".
const NOUNS: &[&str] = &["styled", "themed", "theme", "resembles", "resemble", "resembling", "figurine", "sculpture", "character", "mascot"];
/// "<x>-shaped" asks for a look ("whale-shaped") unless x is a letter or a plain geometric
/// shape ("L-shaped", "dome-shaped").
const PLAIN_SHAPES: &[&str] = &[
    "box", "cone", "dome", "wedge", "ring", "disc", "disk", "cylinder", "tube", "bowl", "cup", "funnel", "hook", "bar", "rod", "plate", "square", "round", "oval", "rectangle", "rectangular",
    "triangle", "triangular", "hexagon", "hex", "octagon", "cross", "spiral", "helix", "saddle", "channel", "trough", "pyramid", "prism", "sphere", "ball", "egg", "tear", "teardrop", "kidney", "pear", "peanut", "bean", "stadium", "pill", "capsule", "obround", "lozenge", "puck", "drum", "barrel", "arc", "arch", "fork", "fan", "comb", "mushroom",
];
/// Before "look", these make it a verb ("should look down onto the slots").
const LOOK_VERB_BEFORE: &[&str] = &["should", "must", "will", "would", "could", "can", "to", "does", "do", "doesn't", "don't", "not", "may", "might", "and", "or", "i", "you", "we", "they", "it", "please"];
/// After "look", these make it a verb with a direction ("look down at the floor").
const LOOK_VERB_AFTER: &[&str] = &["down", "up", "at", "into", "onto", "through", "out", "over", "toward", "towards", "for", "inside", "under", "around", "straight", "back", "in", "after", "forward", "it", "them", "here", "there", "closely", "carefully"];

/// Names of the parts of a face or body: a design with two or more of these, one of them in
/// [`ONLY_ANATOMY`], is a figure.
const ANATOMY: &[&str] = &[
    "ear", "eye", "nose", "tail", "whisker", "paw", "mouth", "horn", "beak", "snout", "muzzle", "mane", "cheek", "smile", "antenna", "wing", "porthole", "belly", "pupil", "eyebrow", "brow", "tooth", "teeth", "tusk", "trunk", "claw", "fang", "tongue", "nostril", "hoof", "fin_tail", "head_top",
];

/// Anatomy words with no everyday mechanical meaning (a clip has a `mouth` and `teeth`, a
/// drone a `wing` and an `antenna`, a bracket mounting `ears`, a joint a `tongue`).
const ONLY_ANATOMY: &[&str] = &["eye", "nose", "tail", "whisker", "paw", "snout", "muzzle", "mane", "beak", "pupil", "eyebrow", "cheek", "nostril", "belly", "hoof", "tusk", "fang", "smile"];

/// Anatomy words that machine parts have names from too.
const ON_MACHINES: &[&str] = &["ear", "eye", "nose", "tail", "cheek", "mouth", "tongue", "tooth", "teeth"];

/// Parts that only a machine has: what their features are called says nothing of a creature.
const MACHINE_PARTS: &[&str] = &["pawl", "lever", "link", "rack", "pinion", "gear", "ratchet", "latch", "clamp", "crank", "shackle", "carriage", "bracket", "trigger", "slider", "rocker", "linkage", "cam", "hinge", "gate", "door", "lug", "strap", "leaf", "post", "pintle", "hook", "hanger", "clip", "swivel", "turnbuckle"];

/// What a mechanical feature is named for: `ear_pilots` are screw holes, not ears.
const MECHANICAL: &[&str] = &["pilot", "screw", "bolt", "bore", "boss", "mount", "clearance", "relief", "seat", "pin", "gear", "tap", "nut"];

/// The anatomy word a feature or part name is, if any (`ear_l`, `eyes`, `left_ear2`).
fn anatomy(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    if lower.split(|c: char| !c.is_ascii_alphabetic()).any(|w| MECHANICAL.contains(&w.strip_suffix('s').unwrap_or(w))) {
        return None;
    }
    // (A face has one mouth: `mouths` are where slots open.)
    for w in lower.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty() && *w != "mouths") {
        let sing = w.strip_suffix("es").filter(|s| ANATOMY.contains(s)).or_else(|| w.strip_suffix('s')).unwrap_or(w);
        if let Some(a) = ANATOMY.iter().find(|a| **a == w || **a == sing) {
            return Some(a);
        }
    }
    None
}

/// The design is a figure: the distinct anatomy names among its parts and features, with the
/// span of the first (two or more, else none). They are together on one part, or parts of
/// their own: an `eye` on a rod and a `tail` on a lever are how a linkage is named.
pub fn figure(file: &File) -> Option<(Vec<String>, Span)> {
    let mut found: Vec<(&'static str, String, Span)> = Vec::new();
    let mut whole: Vec<&'static str> = Vec::new();
    let (mut on_one, mut most) = (false, 0);
    for i in &file.items {
        let Item::Part(p) = i else { continue };
        if p.modifiers.iter().any(|(k, _)| matches!(k.name.as_str(), "reference" | "bought")) {
            continue;
        }
        // (A pawl with an eye and a tail, a rack with teeth: named for what it is.)
        if p.name.name.split(|c: char| c == '_' || c.is_ascii_digit()).any(|w| MACHINE_PARTS.contains(&w)) {
            continue;
        }
        whole.extend(anatomy(&p.name.name));
        let mut here: Vec<&'static str> = p.features.iter().filter_map(|f| anatomy(&f.name.name)).collect();
        here.sort_unstable();
        here.dedup();
        on_one |= here.len() >= 2;
        most = most.max(here.len());
        let names = std::iter::once((p.name.name.clone(), p.name.span)).chain(p.features.iter().map(|f| (format!("{}.{}", p.name.name, f.name.name), f.name.span)));
        for (n, sp) in names {
            let last = n.rsplit('.').next().unwrap_or(&n).to_string();
            if let Some(a) = anatomy(&last)
                && !found.iter().any(|(b, _, _)| *b == a)
            {
                found.push((a, n, sp));
            }
        }
    }
    // (A shaft has a `tail` and a crank a `nose`: those two alone are a machine.)
    // (So has a clamp with ears, a jaw and a nose.)
    let clamp = found.iter().all(|(a, _, _)| ["nose", "ear"].contains(a)) && whole.is_empty();
    // (And a lifting frame with ears, an eye and, on another part, a finger's nose.)
    let on = |x: &str| found.iter().find(|(a, _, _)| *a == x).map(|(_, n, _)| n.split('.').next().unwrap_or(n).to_string());
    let clamp = clamp || whole.is_empty() && found.iter().all(|(a, _, _)| ["nose", "ear", "eye"].contains(a)) && on("nose").zip(on("eye")).is_some_and(|(n, e)| n != e);
    let shafts = clamp || found.iter().all(|(a, _, _)| ["nose", "tail", "tooth", "teeth", "tongue", "mouth"].contains(a));
    // (An eye that takes a pin, with nothing else only a creature has.)
    let shafts = shafts || !found.iter().any(|(a, _, _)| *a != "eye" && ONLY_ANATOMY.contains(a)) && !found.iter().any(|(a, _, _)| ["ear", "mouth", "wing", "horn", "antenna", "brow", "claw"].contains(a));
    // (With screws and bolts in it, and no part with more than two such names: a latch has ears,
    // cheeks and an eye, a seeder's housing ears and a tail.)
    let shafts = shafts || whole.iter().all(|w| *w == "cheek") && most <= 2 && found.iter().all(|(a, _, _)| ON_MACHINES.contains(a)) && file.items.iter().any(|i| matches!(i, Item::Hardware { .. }));
    (found.len() >= 2 && !shafts && (on_one || !whole.is_empty()) && found.iter().any(|(a, _, _)| ONLY_ANATOMY.contains(a))).then(|| (found.iter().map(|(_, n, _)| n.clone()).collect(), found[0].2))
}

/// The first words of `line` that ask for a look, if any.
pub fn asks_for_look(line: &str) -> Option<&'static str> {
    let l = line.to_lowercase();
    // Whole words only: "a present" is not in "a presentation".
    let bounded = |p: &str| {
        l.match_indices(p).any(|(i, _)| {
            let before = l[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
            let after = l[i + p.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
            before && after
        })
    };
    if let Some(p) = PHRASES.iter().find(|p| bounded(p)) {
        return Some(p);
    }
    let words: Vec<&str> = l.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'').filter(|w| !w.is_empty()).collect();
    let hit = words.iter().enumerate().find_map(|(i, w)| {
        let hit = WORDS.iter().find(|x| *x == w).copied()?;
        // "pretty strong walls" is about strength.
        if hit == "pretty" && words.get(i + 1).is_some_and(|n| PRETTY_AS_QUITE.contains(n)) {
            return None;
        }
        Some(hit)
    });
    if hit.is_some() {
        return hit;
    }
    if let Some(n) = words.iter().find_map(|w| NOUNS.iter().find(|x| *x == w).copied()) {
        return Some(n);
    }
    if words.iter().any(|w| w.strip_suffix("-shaped").is_some_and(|x| x.len() >= 3 && !PLAIN_SHAPES.contains(&x))) {
        return Some("-shaped");
    }
    // "look" as a noun: "cat look: ears, eyes", "a rocket look", "look: soft and round".
    words.iter().enumerate().find_map(|(i, w)| {
        if *w != "look" {
            return None;
        }
        let before = i.checked_sub(1).and_then(|k| words.get(k)).copied();
        let after = words.get(i + 1).copied();
        let colon = l.match_indices("look").any(|(j, _)| l[j + 4..].trim_start().starts_with(':'));
        if colon {
            return Some("look");
        }
        if after.is_some_and(|a| LOOK_VERB_AFTER.contains(&a)) {
            return None;
        }
        if before.is_none_or(|b| LOOK_VERB_BEFORE.contains(&b)) {
            // "should look professional", "to look less boring": how it looks, said as a verb.
            return (matches!(before, Some("should" | "must" | "to" | "will" | "would")) && after.is_some()).then_some("look");
        }
        Some("look")
    })
}

/// W0599: the requirements ask for a look, no `check looks(…)` says what it is.
pub(crate) fn unstated(src: &str, model: &Model, file: &File) -> Option<Diag> {
    if model.checks.iter().any(|c| c.look.is_some() || c.text.trim_start().starts_with("looks(")) {
        return None;
    }
    asked(src, file).map(|(span, message)| {
        Diag::warning("W0599", message, span)
            .fix("write the look as the plain shapes someone would see in each view, `check looks(\"front: …; side: …\")`; render it in studio style (and silhouette, for the outline), and once you have looked, add what each view shows as `seen:`. Give parts a real filament colour where colour is part of the look (`part body material PLA color \"galaxy black\" {`)")
    })
}

/// Where the design asks for a look, and the message: a requirement line (or the title) that
/// asks for one, else the figure its own parts make. Needs only the text and its parse, so it
/// can be run over many designs.
pub fn asked(src: &str, file: &File) -> Option<(Span, String)> {
    if let Some(r) = said(src) {
        return Some(r);
    }
    let (names, span) = figure(file)?;
    let shown: Vec<String> = names.iter().take(4).map(|n| format!("`{n}`")).collect();
    Some((span, format!("the design is a figure ({}): how it looks is part of what it must do, but no `check looks(…)` says what it is, so nothing holds the design to it", shown.join(", "))))
}

fn said(src: &str) -> Option<(Span, String)> {
    let mut at = 0usize;
    for line in src.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let t = line.trim_start();
        // The requirements are the list at the top: once the parts start, a comment is a note
        // on the modelling ("looks like the lid needs more room"), not something asked for.
        if t.starts_with("part ") {
            break;
        }
        let said = if let Some(c) = t.strip_prefix("//") {
            c
        } else if t.starts_with("design ") {
            // `design kitten "A cute kitten for a desk"`: the title.
            t.split_once('"').map_or("", |(_, rest)| rest)
        } else {
            continue;
        };
        let Some(word) = asks_for_look(said) else { continue };
        // ("-shaped" is part of a word: say which.)
        let word = if word == "-shaped" { said.split(|c: char| c.is_whitespace() || matches!(c, '"' | ',' | '.' | '(' | ')')).find(|w| w.to_lowercase().ends_with(word)).unwrap_or(word) } else { word };
        let lead = line.len() - t.len();
        let span = Span::new(start + lead, start + line.trim_end().len());
        let quoted: String = said.trim().trim_end_matches('"').chars().take(80).collect();
        return Some((span, format!("the design's own words at the top ask for a look (\"{quoted}\": \"{word}\"), but no `check looks(…)` says what it is, so nothing holds the design to it")));
    }
    None
}

/// For a design with a look to meet (a `check looks`, or W0599): each made part's outline from
/// the front, the right and the top as numbers, so the shape that reads at a glance is in the
/// digest, not only in a picture. Up to three parts, the largest first.
pub(crate) fn outline_notes(ev: &crate::Ev, model: &Model) -> Vec<crate::note::Note> {
    let wanted = model.checks.iter().any(|c| c.look.is_some()) || ev.diags.iter().any(|d| d.code == "W0599");
    if !wanted {
        return vec![];
    }
    let mut parts: Vec<(&crate::PartModel, f64)> = ev.parts.iter().enumerate().filter(|(_, p)| !p.given).filter_map(|(i, p)| Some((p, ev.parts.bounds(i).map(|(lo, hi)| (hi - lo).length())?))).collect();
    parts.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out = Vec::new();
    for (p, _) in parts.into_iter().take(3) {
        let Some(b) = p.body.as_ref() else { continue };
        let mesh = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.25, max_angle: 0.35 });
        let pos: Vec<[f64; 3]> = mesh.positions.iter().map(|q| [q.x, q.y, q.z]).collect();
        let views = [("front", [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), ("right", [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]), ("top", [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])];
        let said: Vec<String> = views
            .iter()
            .filter_map(|(name, r, u)| ploceus_render::outline::of_mesh(&pos, &mesh.triangles, *r, *u, 96).map(|s| format!("{name} {}", ploceus_render::outline::describe(&s))))
            .collect();
        if !said.is_empty() {
            out.push(crate::note::Note::new("N0112", format!("outline: `{}` {}. The outline is what reads at a glance: compare it with the look (`ploceus render --style silhouette` draws it, with a light line where one shape passes in front of another)", p.name, said.join("; "))));
        }
    }
    out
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
        assert_eq!(asks_for_look("pretty strong walls please, it holds a kettle"), None);
        assert_eq!(asks_for_look("a pretty little planter"), Some("pretty"));
        assert_eq!(asks_for_look("a stand for a presentation clicker"), None);
        assert!(asks_for_look("a nice present for my sister").is_some());
        assert!(asks_for_look("give it as a present").is_some());
        // A look named as a noun, restated by the agent.
        assert_eq!(asks_for_look("cat look: ears, eyes, nose, tail"), Some("look"));
        assert_eq!(asks_for_look("rocket look: tapered nose, 4 fins"), Some("look"));
        assert_eq!(asks_for_look("soft rounded look"), Some("look"));
        assert_eq!(asks_for_look("reads as a rocket (nose cone, porthole, fins)"), Some("reads as a"));
        assert_eq!(asks_for_look("the solver would read as across the plies"), None);
        assert_eq!(asks_for_look("distinctive: a sweeping swan-neck profile"), Some("distinctive"));
        // "look" as a verb is not one.
        assert_eq!(asks_for_look("the lid should look down onto the slots"), None);
        assert_eq!(asks_for_look("look at the clearance under the lid"), None);
        assert_eq!(asks_for_look("cameras look through the slot"), None);
        // Unseen phrasings (verifier): styles, "-shaped", "fun", "should look <adjective>".
        for l in ["a fun desk buddy for my kid", "modern Scandinavian style pen cup", "art deco lamp shade", "organic flowing shape", "a whale-shaped soap dish", "I want it to look less boring", "low-poly fox planter", "should look professional on my desk"] {
            assert!(asks_for_look(l).is_some(), "{l}");
        }
        for l in ["an L-shaped bracket", "a dome-shaped lid", "a holder that looks after my keys", "you can look it up in the datasheet", "keep it compact; looks do not matter", "toothbrush holder for 4 brushes", "press-fit style pegs"] {
            assert_eq!(asks_for_look(l), None, "{l}");
        }
    }

    #[test]
    fn figures_by_their_parts() {
        let (f, _) = ploceus_lang::parser::parse("part cat material PLA {\n  body = box(40, 30, h: 20)\n  ear_l = add box(5, 5, h: 8) on body.top\n  eyes = cut hole(d: 4, depth: 1) on body.side(-y) at [{x: -8, z: 12}, {x: 8, z: 12}]\n}\n");
        let (names, _) = figure(&f).expect("a figure");
        assert_eq!(names, ["cat.ear_l", "cat.eyes"]);
        // A pawl's eye and tail are a machine's; a cat that has a lever in it is still a cat.
        let pawl = "part hold_pawl material PLA {\n  body = box(40, 12, h: 6)\n  eye = add cylinder(d: 12, h: 6) on body.top\n  tail = add box(20, 4, h: 6) on body.top\n}\n";
        assert!(figure(&ploceus_lang::parser::parse(pawl).0).is_none());
        assert!(figure(&ploceus_lang::parser::parse(&format!("{pawl}part cat material PLA {{\n  body = box(40, 30, h: 20)\n  ears = add box(5, 5, h: 8) on body.top\n  tail = add box(5, 5, h: 8) on body.top\n}}\n")).0).is_some());
        // One such name is not a figure (a "nose" on a pliers holder), nor are reference parts.
        let (f, _) = ploceus_lang::parser::parse("part holder material PLA {\n  body = box(40, 30, h: 20)\n  nose = cut box(10, 10, h: 5) on body.top\n}\npart cat reference {\n  ears = box(5, 5, h: 8)\n  tail = add box(5, 5, h: 8) on ears.top\n}\n");
        assert!(figure(&f).is_none());
        // Mechanical names that are also anatomy: a clip's mouth and teeth, a drone's wing and
        // antenna, a bracket's mounting ears and a tongue. Not figures.
        for src in [
            "part clip material PLA {\n  body = box(20, 12, h: 15)\n  mouth = cut box(6, 12, h: 8) on body.top\n  teeth = add box(1, 12, h: 1) on mouth.bottom\n}\n",
            "part arm material PLA {\n  body = box(120, 14, h: 8)\n  wing = add box(30, 40, h: 3) on body.top\n  antenna = cut hole(d: 3, depth: 8) on body.top\n}\n",
            "part mount material PLA {\n  body = box(60, 14, h: 8)\n  ears = add box(80, 14, h: 3)\n  tongue = add box(10, 4, h: 6) on body.top\n}\n",
        ] {
            let (f, _) = ploceus_lang::parser::parse(src);
            assert!(figure(&f).is_none(), "{src}");
        }
    }
}
