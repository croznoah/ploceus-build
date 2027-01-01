//! Advisory measurements, never engineering failures.
use crate::view::Part;

/// The parts whose form is worth a line: the three largest, not each pin.
pub fn worth_telling<'a>(parts: &'a [Part<'a>]) -> Vec<&'a Part<'a>> {
    let size = |p: &Part| p.body.bounds().map_or(0.0, |(lo, hi)| (hi - lo).length());
    let mut out: Vec<&Part> = parts.iter().collect();
    out.sort_by(|a, b| size(b).total_cmp(&size(a)));
    let most = out.first().map_or(0.0, |p| size(p));
    out.retain(|p| size(p) > 0.3 * most);
    out.truncate(3);
    out
}

pub fn observations(part: &Part) -> String {
    let b = part.body;
    let (lo, hi) = b.bounds().unwrap_or_default();
    let span = hi - lo;
    let mass = ploceus_kernel::mass_props(b);
    let fill = 100.0 * mass.volume / (span.x * span.y * span.z).max(1e-12);
    let largest = (0..b.faces.len())
        .map(|i| ploceus_kernel::FaceId(i as u32))
        .filter(|&f| matches!(b.surface_of(f), ploceus_geom::Surface::Plane { .. }))
        .map(|f| ploceus_kernel::face_area_centroid(b, f).0)
        .fold(0.0, f64::max);
    let centre = 100.0 * (mass.centroid.z - lo.z) / span.z.max(1e-12);
    let [front, right, top] = crate::view::coverage(b);
    let [of, or, ot] = crate::view::outlines(b);
    let outline = |s: Option<ploceus_render::outline::Stats>| s.map_or("nothing".to_string(), |s| ploceus_render::outline::describe(&s));
    let shape = format!(" Outline (the silhouette's shape): front {}; right {}; top {}.", outline(of), outline(or), outline(ot));
    format!(
        "Form (advisory) {}: {:.1} cm³ solid, {:.1}% of axis-aligned box, volume centroid {:.0}% up, largest planar face {:.0} mm². Approx. silhouette fill front/right/top {front:.0}/{right:.0}/{top:.0}%.{shape}",
        part.name,
        mass.volume / 1000.0,
        fill,
        centre,
        largest
    )
}

// The binary carries the examples so packaged apps and isolated evaluation
// workspaces have the same references without granting access to other files.
macro_rules! study {
    ($name:literal, $tags:literal) => {
        ($name, $tags, include_str!(concat!("../../../examples/designs/", $name, ".weave")))
    };
}
const STUDIES: &[(&str, &str, &str)] = &[
    study!("island", "dock charging charger nightstand earbuds phone terrace draft recessed tray"),
    study!("ribbon", "stand holder phone tablet dock charging support cantilever folded profile polygon"),
    study!("arc", "bracket lightweight shelf mount support web spline profile"),
    study!("bridge", "handle grip ergonomic rail pull sweep mounting"),
    study!("fin", "pen brush rest organizer desk wave spline grooves rack"),
    study!("kitten", "cat cute animal character phone stand ears screen charging"),
    study!("lantern", "lamp lampshade shade light diffuser loft waist hollow"),
    study!("pebble", "dish tray bowl keys catchall jewelry revolve curved"),
    study!("pod", "electronics enclosure sensor lid case housing box remote seam fillet"),
    study!("spool", "knob dial grip ergonomic wheel turned revolve"),
    study!("sprout", "cat cute animal character toy planter succulent pot silhouette polygon"),
    study!("terrace", "charging dock earbuds nightstand phone charger cable sockets upright dual"),
    study!("vent", "vent electronics grille panel cover enclosure pattern slots"),
    study!("vessel", "vase pot planter cup pencil holder container loft shell"),
];

/// The two best matches of the query.
pub fn references(query: &str) -> Vec<&'static str> {
    let words: std::collections::HashSet<_> =
        query.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.trim_end_matches('s').to_owned()).collect();
    let mut ranked = STUDIES.to_vec();
    // Weight rare cues (cat, cantilever) above ubiquitous ones (phone).
    let matches = |tags: &str, word: &str| tags.split_whitespace().any(|w| w.trim_end_matches('s') == word);
    ranked.sort_by_cached_key(|(name, tags, _)| {
        let score: usize =
            words.iter().filter(|word| matches(tags, word)).map(|word| STUDIES.len() / STUDIES.iter().filter(|(_, tags, _)| matches(tags, word)).count()).sum();
        std::cmp::Reverse(5 * STUDIES.len() * usize::from(words.contains(*name)) + score)
    });
    ranked.iter().take(2).map(|t| t.2).collect()
}

/// How `closeness` begins where no example shares a word with the question.
pub const NONE: &str = "None of the examples is like that";

/// The examples there are, by the words each is found by.
pub fn listed() -> String {
    let all: Vec<String> = STUDIES.iter().map(|(n, tags, _)| format!("  {n}: {}\n", tags.split_whitespace().take(5).collect::<Vec<_>>().join(", "))).collect();
    format!("There are these, each with its source (`ploceus inspire vase`):\n{}", all.concat())
}

/// Which words of the question each of its two examples was picked by, or that none was.
pub fn closeness(query: &str) -> String {
    let words: Vec<String> = query.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(|w| w.trim_end_matches('s').to_owned()).collect();
    let by = |src: &str| -> Vec<&String> {
        let (name, tags) = STUDIES.iter().find(|t| t.2 == src).map_or(("", ""), |t| (t.0, t.1));
        words.iter().filter(|w| *w == name || tags.split_whitespace().any(|t| t.trim_end_matches('s') == w.as_str())).collect()
    };
    let picked: Vec<String> = references(query)
        .iter()
        .zip(["A", "B"])
        .map(|(src, n)| match by(src).as_slice() {
            [] => format!("{n} by nothing"),
            some => format!("{n} by {}", some.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(", ")),
        })
        .collect();
    if picked.iter().all(|p| p.ends_with("nothing")) {
        format!("{NONE}, so draw it from what was asked.\n")
    } else {
        format!("Picked by the words they share with the question: {}. There are {} examples in all, so one word may be all that is alike.\n", picked.join(", "), STUDIES.len())
    }
}

/// Accept a compact, single-part study without relaxing the file grammar.
/// Restrict brace repair to the outer block so {x: ...} stays intact.
fn sketch(source: &str) -> String {
    let src = source.trim();
    if let Some((head, body)) = src.split_once('{')
        && head.starts_with("part ")
        && !head.contains('\n')
        && let Some(body) = body.strip_suffix('}')
        && !body.contains("part ")
        && !body.contains("//")
    {
        if !body.trim_start_matches([' ', '\t']).starts_with('\n') {
            let lines = body.trim().lines().map(|line| line.trim_start()).collect::<Vec<_>>();
            return format!("{}{{\n  {}\n}}\n", head, lines.join("\n  "));
        }
    }
    format!("{src}\n")
}

/// The caller supplies evaluated models so file-based comparisons can resolve
/// includes relative to each file. Inline concepts have no working directory.
pub fn board(models: &[ploceus_eval::Model]) -> Vec<u8> {
    let cols: Vec<_> = models
        .iter()
        .map(|m| m.parts.iter().filter(|p| !p.given).filter_map(|p| Some(Part { name: &p.name, body: p.body.as_ref()?, reference: false, color: Part::rgb(p.color.as_deref()), bought: false })).collect())
        .collect();
    crate::view::board(&cols).to_png()
}

pub fn studies(sources: &[&str], show_code: bool) -> (String, Vec<u8>) {
    use std::fmt::Write;
    let mut report =
        String::from("Columns fit independently. Studio, front and right outlines. Form studies only. Verify all interfaces in the final design.\n");
    let models: Vec<_> = sources
        .iter()
        .enumerate()
        .map(|(i, src)| {
            let fixed = sketch(src);
            let src = if show_code { *src } else { fixed.as_str() };
            let m = ploceus_eval::evaluate(src);
            let _ = writeln!(report, "{}:", ["A", "B", "C"][i]);
            if show_code {
                let _ = writeln!(report, "{src}");
            }
            if m.errors() > 0 {
                let _ = writeln!(report, "{}", ploceus_eval::digest(&m, src, "concept.weave"));
            }
            m
        })
        .collect();
    (report, board(&models))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_builds_cleanly() {
        for &(name, _, src) in STUDIES {
            let m = ploceus_eval::evaluate(src);
            assert!(m.diags.is_empty() && m.parts.iter().filter(|p| !p.given).count() == 1 && m.checks.iter().all(|c| c.pass == Some(true) || c.look.is_some()), "{}", ploceus_eval::digest(&m, src, name));
        }
        assert!(references("cute cat planter")[0].contains("part sprout"));
        assert!(references("cat phone stand")[0].contains("part kitten"));
        assert!(references("charging dock")[0].contains("part island"));
    }

    #[test]
    fn compact_studies_keep_placement_braces() {
        let src = sketch("part a material PLA { base = box(40,40,h: 6)\n rest = add cylinder(d: 15,h: 12) on base.top at {x: 4} }");
        let m = ploceus_eval::evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", ploceus_eval::digest(&m, &src, "a"));
        let part = Part { name: "a", body: m.parts[0].body.as_ref().unwrap(), reference: false, color: None, bought: false };
        assert!(observations(&part).contains("axis-aligned"));
        let png = board(&[ploceus_eval::evaluate(&src), m]);
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 920);
    }

    #[test]
    fn occupancy_is_advisory() {
        let m = ploceus_eval::evaluate("part p material PLA {\n  base = box(10,20,h: 30)\n}\n");
        let part = Part { name: "p", body: m.parts[0].body.as_ref().unwrap(), reference: false, color: None, bought: false };
        let obs = observations(&part);
        assert!(obs.contains("100.0%") && obs.contains("600 mm²") && obs.contains("100/100/100%") && obs.contains("50% up"), "{obs}");
        assert!(m.diags.is_empty());
    }
}
