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

/// A body's sizes along its own axes: square to its largest flat face and the largest flat face
/// square to that (a box-like device, however it leans), else its points' principal axes.
fn own_sizes(b: &panda_kernel::Body) -> [f64; 3] {
    let m = panda_kernel::tessellate(b, &panda_kernel::MeshParams { chord_tol: 0.2, max_angle: 0.5 });
    let extent = |ax: Vec3| {
        let (lo, hi) = m.positions.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.dot(ax)), hi.max(p.dot(ax))));
        hi - lo
    };
    let mut flats: Vec<(f64, Vec3)> = (0..b.faces.len())
        .map(|i| panda_kernel::FaceId(i as u32))
        .filter_map(|f| match b.surface_of(f) {
            panda_geom::Surface::Plane { frame } => Some((panda_kernel::face_area_centroid(b, f).0, frame.z)),
            _ => None,
        })
        .collect();
    flats.sort_by(|a, b| b.0.total_cmp(&a.0));
    if let Some(&(_, n1)) = flats.first()
        && let Some(&(_, n2)) = flats.iter().find(|(_, n)| n.dot(n1).abs() < 1e-3)
    {
        let n3 = n1.cross(n2).normalized();
        return [extent(n1), extent(n2), extent(n3)];
    }
    let n = m.positions.len().max(1) as f64;
    let c = m.positions.iter().fold(Vec3::ZERO, |a, p| a + *p) * (1.0 / n);
    let mut a = [[0.0f64; 3]; 3];
    for p in &m.positions {
        let d = *p - c;
        let d = [d.x, d.y, d.z];
        for i in 0..3 {
            for j in 0..3 {
                a[i][j] += d[i] * d[j];
            }
        }
    }
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..30 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-12 {
                continue;
            }
            let th = 0.5 * (2.0 * a[p][q]).atan2(a[q][q] - a[p][p]);
            let (cs, sn) = (th.cos(), th.sin());
            for k in 0..3 {
                let (akp, akq) = (a[k][p], a[k][q]);
                a[k][p] = cs * akp - sn * akq;
                a[k][q] = sn * akp + cs * akq;
            }
            for k in 0..3 {
                let (apk, aqk) = (a[p][k], a[q][k]);
                a[p][k] = cs * apk - sn * aqk;
                a[q][k] = sn * apk + cs * aqk;
            }
            for row in v.iter_mut() {
                let (vp, vq) = (row[p], row[q]);
                row[p] = cs * vp - sn * vq;
                row[q] = sn * vp + cs * vq;
            }
        }
    }
    [0, 1, 2].map(|k| extent(panda_geom::v3(v[0][k], v[1][k], v[2][k])))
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
        // Its own sizes, along its own axes (a phone leaning in a stand is not its world box).
        let mut s = r.body.as_ref().map(own_sizes).unwrap_or([0.0; 3]);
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
