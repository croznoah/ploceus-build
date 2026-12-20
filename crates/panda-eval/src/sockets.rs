//! A held device's own sockets (W0549).
//!
//! A phone in a stand, a tablet on a rest, an earbuds case in a dock: each charges through a
//! socket, and whether a plug can reach it is decided by the design around it. The signal is
//! structural, not the wording of the requirements: a `reference` part that a made part holds
//! (touching it, or within 2 mm) and that is a device with a socket, either by what it is (a
//! library device, `std.phone(…)`, carries its `port`) or, for one modelled by hand, by its
//! name (`part phone reference`). A held device with its `port` modelled is checked on every
//! build (W0545: room for the plug; W0554/W0558: a way out for the cable). One without it is
//! W0549: the socket, and so charging in place, is untested.

use crate::Ev;
use panda_geom::Vec3;
use panda_lang::Diag;
use panda_lang::ast::{File, Item};

/// Name words for devices that charge through a socket. A whole word of the part's name
/// (`phone`, `my_phone`, `iphone15`), or a word that contains one (`smartphone`).
const DEVICES: &[(&str, &str)] = &[
    ("phone", "phone"),
    ("smartphone", "phone"),
    ("iphone", "phone"),
    ("mobile", "phone"),
    ("handset", "phone"),
    ("pixel", "phone"),
    ("galaxy", "phone"),
    ("tablet", "tablet"),
    ("ipad", "tablet"),
    ("kindle", "tablet"),
    ("ereader", "tablet"),
    ("earbuds", "earbuds_case"),
    ("earbud", "earbuds_case"),
    ("airpods", "earbuds_case"),
    ("airpod", "earbuds_case"),
    ("buds", "earbuds_case"),
    ("powerbank", "phone"),
    ("gamepad", "phone"),
];

/// Words that contain a device word but are not one.
const NOT: &[&str] = &["headphone", "headphones", "earphone", "earphones", "microphone", "microphones", "megaphone", "saxophone", "xylophone", "telephone_pole", "mobile_base"];

/// The device a reference part is, by its name: (the word, the library part that models it).
pub fn device_by_name(name: &str) -> Option<(&'static str, &'static str)> {
    let lower = name.to_lowercase();
    let words: Vec<String> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        // `iphone15` → `iphone`
        .map(|w| w.trim_end_matches(|c: char| c.is_ascii_digit()).to_string())
        .collect();
    if NOT.iter().any(|n| lower.contains(n)) {
        return None;
    }
    // "phones" alone is headphones (`part phones reference` on a headphone stand).
    if words.iter().any(|w| w == "phones" || w == "cans") {
        return None;
    }
    for w in &words {
        if let Some(d) = DEVICES.iter().find(|(k, _)| w == k || (k.len() >= 5 && w.contains(k))) {
            return Some(*d);
        }
    }
    // `airpods_case`, `ear_buds`: the two words together.
    let joined: String = words.concat();
    DEVICES.iter().find(|(k, _)| k.len() >= 5 && joined.contains(k)).copied()
}

fn gap(a: &(Vec3, Vec3), b: &(Vec3, Vec3)) -> f64 {
    (0..3).map(|k| (a.0[k] - b.1[k]).max(b.0[k] - a.1[k]).max(0.0)).fold(0.0, f64::max)
}

/// W0549 for each held device with no `port`.
pub(crate) fn unported(ev: &Ev, file: &File) -> Vec<Diag> {
    let made: Vec<(&str, (Vec3, Vec3))> = ev.parts.iter().filter(|p| !p.reference).filter_map(|p| Some((p.name.as_str(), p.body.as_ref()?.bounds()?))).collect();
    let mut out = Vec::new();
    for r in ev.parts.iter().filter(|p| p.reference) {
        let Some(rb) = r.body.as_ref().and_then(|b| b.bounds()) else { continue };
        if r.features.iter().any(|f| f.summary.starts_with("port ")) {
            continue;
        }
        let Some((word, lib)) = device_by_name(&r.name) else { continue };
        // Held: a made part touches it or comes within 2 mm (a reference for scale, off on its
        // own, holds nothing).
        let Some((holder, _)) = made.iter().filter(|(_, b)| gap(b, &rb) <= 2.0).min_by(|a, b| gap(&a.1, &rb).total_cmp(&gap(&b.1, &rb))) else { continue };
        let span = file.items.iter().find_map(|i| if let Item::Part(p) = i && p.name.name == r.name { Some(p.name.span) } else { None }).unwrap_or_default();
        let d = rb.1 - rb.0;
        let mut s = [d.x, d.y, d.z];
        s.sort_by(f64::total_cmp);
        let t = |x: f64| panda_lang::units::trim((x * 10.0).round() / 10.0);
        let example = match lib {
            "earbuds_case" => format!("std.earbuds_case(w: {}, d: {}, h: {})", t(s[2]), t(s[0]), t(s[1])),
            _ => format!("std.{lib}(w: {}, h: {}, t: {})", t(s[1]), t(s[2]), t(s[0])),
        };
        out.push(
            Diag::warning(
                "W0549",
                format!(
                    "`{}` is held by `{holder}` and is {} that charges through a socket, but no `port` is modelled on it: whether a plug fits, whether `{holder}` or the table is in its way and whether its cable gets out are untested, so do not claim it charges in place",
                    r.name,
                    match lib {
                        "earbuds_case" => "an earbuds case",
                        "tablet" => "a tablet",
                        _ if word == "powerbank" => "a power bank",
                        _ => "a phone",
                    }
                ),
                span,
            )
            .path(r.name.clone())
            .fix(format!(
                "make it the library device, which carries its socket, as `{}`'s first line: `body = {example}` (then `on`/`at`/`tilt` as before; `port_x:` if the socket is off-centre); or cut its socket where it really is, `usb = cut port(8.34, 2.56) on <its face>`. The build then checks the plug and its cable every time",
                r.name
            )),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_by_name() {
        assert_eq!(device_by_name("phone").map(|d| d.1), Some("phone"));
        assert_eq!(device_by_name("my_phone").map(|d| d.1), Some("phone"));
        assert_eq!(device_by_name("iPhone15").map(|d| d.1), Some("phone"));
        assert_eq!(device_by_name("smartphone").map(|d| d.1), Some("phone"));
        assert_eq!(device_by_name("ipad_mini").map(|d| d.1), Some("tablet"));
        assert_eq!(device_by_name("airpods_case").map(|d| d.1), Some("earbuds_case"));
        assert_eq!(device_by_name("ear_buds").map(|d| d.1), Some("earbuds_case"));
        assert_eq!(device_by_name("headphones"), None);
        assert_eq!(device_by_name("phones"), None);
        assert_eq!(device_by_name("microphone"), None);
        assert_eq!(device_by_name("board"), None);
        assert_eq!(device_by_name("cable"), None);
        assert_eq!(device_by_name("pen"), None);
    }
}
