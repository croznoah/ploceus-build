//! `fillet outside` on an extruded profile rounds its outlines whole and lists what it leaves
//! sharp, longest first; a round that would leave a fin is not kept.
//! (Own test binary: it sets PLOCEUS_ROUND_BUDGET_S, which every build in the process reads, so
//! a loaded machine does not send these designs down the time-budget fallback.)

use ploceus_eval::{DigestOpts, Model, evaluate};

fn build(src: &str) -> Model {
    // Generous: these tests are about what is rounded, not about time.
    unsafe { std::env::set_var("PLOCEUS_ROUND_BUDGET_S", "120") };
    evaluate(src)
}

fn w0524(m: &Model) -> &ploceus_lang::Diag {
    m.diags.iter().find(|d| d.code == "W0524").expect("W0524")
}

/// A side profile with a spline top extruded along +y (the u26 whale). All at once the rounds
/// met in zero thickness at the near-flat corner [-52, 10], and that one failure set aside the
/// whole -y cap outline, the upright edges and the spline's top edges: 11 edges left sharp, the
/// part's silhouette among them, all labelled `between shell.side(1) and shell.bottom`. Both cap
/// outlines round whole, as `fillet shell.top.edges 10` rounds one; only creases between two
/// side faces may be left, each listed with its own faces.
#[test]
fn an_extruded_profile_rounds_both_cap_outlines() {
    let src = "part body material PLA {\n  shell = polygon([-46, 0], [70, 0, 10], [86, 16, 8], [86, 70], spline([80, 88], [66, 96], [25, 101], [-20, 94], [-50, 70], [-62, 45], [-58, 22]), [-52, 10], h: 50) at {x: 0, y: -25, z: 0} along +y\n  soft  = fillet outside 10\n}\n";
    let m = build(src);
    let r = ploceus_eval::digest(&m, src, "whale.weave");
    assert_eq!(m.errors(), 0, "{r}");
    let b = m.parts[0].body.as_ref().expect("body");
    let caps: Vec<String> = (0..b.edges.len() as u32)
        .map(ploceus_kernel::EdgeId)
        .filter(|&e| ploceus_kernel::edge_is_sharp_outside(b, e))
        .map(|e| b.edge_faces(e).iter().map(|f| b.faces[f.ix()].tag.to_string()).collect::<Vec<_>>().join("/"))
        .filter(|t| t.contains("shell.top") || t.contains("shell.bottom"))
        .collect();
    assert!(caps.is_empty(), "cap outline edges left sharp: {caps:?}\n{r}");
    // Whatever is left sharp is listed, by its own two faces, all of them side faces.
    if let Some(w) = m.diags.iter().find(|d| d.code == "W0524") {
        assert!(!w.message.contains("shell.top") && !w.message.contains("shell.bottom"), "{}", w.message);
        let n: usize = w.message.split(' ').next().and_then(|t| t.parse().ok()).expect("a count");
        assert!(n <= 3, "{}", w.message);
    }
    // Symmetric part, symmetric result: as much taken off each side of y = 0.
    let (lo, hi) = b.bounds().expect("bounds");
    assert!((lo.y + hi.y).abs() < 1e-6, "{lo:?} {hi:?}");
}

/// A notch 3 mm past an open-top well, beside a curved top (the u26 pin slot). The notch's
/// upright edges were rounded at 2.5, and the round's end ran out on the curved top in a strip
/// 0.5 mm wide beside a slit: a 0 mm wall (W0530, min_wall 0 mm), and the round was kept. Now
/// the notch's upright edges round cleanly, and it is the short edge along the notch's back, half a
/// millimetre from the outline's round, that is left: a round there cuts into that one and leaves
/// a sharp ridge. So with the rim beside the notch: stopped where the edge goes on round the
/// notch's rounded corner, it leaves a horn (1.1 mm thick). Those edges are left sharp and
/// listed, saying why and where, and no thin wall is left.
#[test]
fn a_round_that_leaves_a_fin_is_not_kept() {
    let src = "part body material PLA {\n  shell  = polygon([-60, 0], [80, 0], [80, 70], spline([25, 101], [-20, 94]), [-60, 60], h: 50) at {x: 0, y: -25, z: 0} along +y\n  well_o = cut box(x: 70, y: 23, z: 80) at {x: 0, y: 0, z: 50}\n  pin_l  = cut box(x: 6.5, y: 29, z: 80) at {x: 0, y: 0, z: 50}\n  soft   = fillet outside 10\n}\ncheck min_wall(body) >= 1.6\n";
    let m = build(src);
    let r = ploceus_eval::digest(&m, src, "notch.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert!(!m.diags.iter().any(|d| d.code == "W0530"), "{r}");
    assert!(m.checks.iter().all(|c| c.pass != Some(false)), "{r}");
    assert!(r.contains("fillet 10 on outside"), "{r}");
    let w = w0524(&m);
    let all = format!("{}\n{}", w.message, w.detail.as_deref().unwrap_or(""));
    assert!(all.contains("leaves a sharp ridge where it cuts into the round beside it"), "{all}");
    assert!(all.contains("leaves a horn where it stops"), "{all}");
    // The outline's rounds are whole: nothing cut into them where the notch is.
    let b = m.parts[0].body.as_ref().expect("body");
    let height = |x: f64| ploceus_kernel::ray_hits(b, ploceus_geom::v3(x, 19.0, 200.0), ploceus_geom::v3(0.0, 0.0, -1.0)).iter().map(|h| 200.0 - h.0).fold(0.0, f64::max);
    assert!((height(0.0) - (height(-4.0) + height(4.0)) / 2.0).abs() < 0.3, "{} {} {}", height(-4.0), height(0.0), height(4.0));
}

/// W0524 with many groups: the longest edges lead the short form, its headline gives the
/// longest, and the whole list is there on asking (`--detail W0524`, `--json`), not cut off at
/// four with "…".
#[test]
fn edges_left_sharp_are_listed_longest_first_and_in_full_on_asking() {
    let src = "part body material PLA {\n  shell  = polygon([-60, 0], [80, 0], [80, 70], spline([25, 101], [-20, 94]), [-60, 60], h: 50) at {x: 0, y: -25, z: 0} along +y\n  well_o = cut box(x: 70, y: 23, z: 80) at {x: 0, y: 0, z: 50}\n  pin_l  = cut box(x: 6.5, y: 29, z: 80) at {x: 0, y: 0, z: 50}\n  soft   = fillet outside 10\n}\n";
    let m = build(src);
    let w = w0524(&m);
    let long = |t: &str| -> Vec<f64> { t.split(" mm long").filter_map(|a| a.rsplit(' ').next()?.parse::<f64>().ok()).collect() };
    let shown = long(&w.message);
    assert_eq!(shown.len(), 4, "{}", w.message);
    assert!(shown.windows(2).all(|p| p[0] >= p[1]), "not longest first: {}", w.message);
    assert!(w.message.contains("(the longest ") && w.message.contains("more group"), "{}", w.message);
    let detail = w.detail.as_deref().expect("the whole list");
    let all = long(detail);
    assert!(all.len() > 4 && all.windows(2).all(|p| p[0] >= p[1]), "{detail}");
    let left: usize = w.message.split(' ').next().and_then(|t| t.parse().ok()).expect("a count");
    let counted: usize = detail.lines().filter_map(|l| l.split(' ').next()?.parse::<usize>().ok()).sum();
    assert_eq!(counted, left, "{detail}");
    // The digest: the list only when asked for.
    let full = ploceus_eval::digest(&m, src, "notch.weave");
    let short = ploceus_eval::budget::summarise(&full, &DigestOpts::default());
    assert!(!short.contains("\n   - "), "{short}");
    let asked = ploceus_eval::budget::summarise(&full, &DigestOpts { detail: vec!["W0524".into()], ..DigestOpts::default() });
    assert_eq!(asked.matches("\n   - ").count(), detail.lines().count(), "{asked}");
    // --json: the finding carries it.
    let json = ploceus_eval::json_with(&m, src, "notch.weave");
    assert!(json.contains("\"detail\":[\""), "{json}");
}

/// Sharp outside edges of `m`'s first part that lie on a cap of `feat` (`<feat>.top` or
/// `<feat>.bottom`), by their faces.
fn cap_edges_left_sharp(m: &Model, feat: &str) -> Vec<String> {
    let b = m.parts[0].body.as_ref().expect("body");
    (0..b.edges.len() as u32)
        .map(ploceus_kernel::EdgeId)
        .filter(|&e| ploceus_kernel::edge_is_sharp_outside(b, e))
        .map(|e| b.edge_faces(e).iter().map(|f| b.faces[f.ix()].tag.to_string()).collect::<Vec<_>>().join("/"))
        .filter(|t| t.contains(&format!("{feat}.top")) || t.contains(&format!("{feat}.bottom")))
        .collect()
}

/// The same profile with an open-top well cut into it (as the whale's roll well is): the
/// outlines rounded whole were both caps, but the well's rim, a third outline, would not round,
/// and that one failure threw the caps' rounds away, so the silhouette was left sharp again.
/// The caps are kept; the rim goes with the rest.
#[test]
fn a_profile_with_an_open_well_still_rounds_its_cap_outlines() {
    let src = "part body material PLA {\n  shell  = polygon([-46, 0], [70, 0, 10], [86, 16, 8], [86, 70], spline([80, 88], [66, 96], [25, 101], [-20, 94], [-50, 70], [-62, 45], [-58, 22]), [-52, 10], h: 50) at {x: 0, y: -25, z: 0} along +y\n  well   = cut cylinder(d: 70, h: 23) at {x: 0, y: -11.5, z: 50} along +y\n  well_o = cut box(x: 70, y: 23, z: 80) at {x: 0, y: 0, z: 50}\n  soft   = fillet outside 10\n}\n";
    let m = build(src);
    let r = ploceus_eval::digest(&m, src, "well.weave");
    assert_eq!(m.errors(), 0, "{r}");
    let caps = cap_edges_left_sharp(&m, "shell");
    assert!(caps.is_empty(), "cap outline edges left sharp: {caps:?}\n{r}");
}

/// A plate profile with a groove across its bottom: the outlines in the order they were tried
/// (by edge count alone) rounded one cap and the groove's rim, and the second cap then failed,
/// so both caps were left sharp. The longest go first; both caps round.
#[test]
fn a_grooved_profile_rounds_both_caps() {
    let src = "part body material PLA {\n  plate = polygon([0, 0], [100, 0], [100, 10], spline([70, 40], [40, 110]), [0, 120], h: 30) at {x: 0, y: -15, z: 0} along +y\n  groove = cut box(x: 40, y: 4, z: 20) at {x: 50, y: 0, z: 0}\n  soft = fillet outside 5\n}\n";
    let m = build(src);
    let r = ploceus_eval::digest(&m, src, "bookend.weave");
    assert_eq!(m.errors(), 0, "{r}");
    let caps = cap_edges_left_sharp(&m, "plate");
    assert!(caps.is_empty(), "cap outline edges left sharp: {caps:?}\n{r}");
}

/// Where a whole outline is left sharp because its round met in zero thickness at one corner,
/// each of its edges said "no room: the rounds on either side would meet", which on a 227 mm
/// edge of a 50 mm thick part reads as false: the agent accepted it. It says where they meet.
#[test]
fn an_outline_left_sharp_for_zero_thickness_says_where() {
    let src = "part body material PLA {\n  shell = polygon([-46, 0], [70, 0, 10], [86, 16, 8], [86, 70], spline([80, 88], [66, 96], [25, 101], [-20, 94], [-50, 70], [-62, 45], [-58, 22]), [-52, 10], h: 50) at {x: 0, y: -25, z: 0} along +y\n  eye_l = cut cylinder(d: 6, h: 1.5) on shell.bottom at {x: 58, z: 76}\n  eye_r = cut cylinder(d: 6, h: 1.5) on shell.top at {x: 58, z: 76}\n  soft  = fillet outside 10\n}\n";
    let m = build(src);
    let w = w0524(&m);
    let all = format!("{}\n{}", w.message, w.detail.as_deref().unwrap_or(""));
    assert!(!all.contains("no room: the rounds on either side would meet"), "{all}");
    for l in all.lines().filter(|l| l.contains("would meet")) {
        assert!(l.contains("no room near ("), "{l}");
    }
}
