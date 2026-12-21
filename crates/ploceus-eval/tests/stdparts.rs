//! The standard parts library (`std.raspberry_pi_4b(…)`): every part builds, its key sizes are
//! the ones its source gives (the sources are cited in `crates/ploceus-eval/std/*.weave`), and a
//! case for each board builds with no overlap.

use ploceus_eval::{Model, evaluate, stdparts};
use ploceus_geom::Vec3;
use std::f64::consts::PI;

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

/// Build `part x reference { body = std.<call> }` with no problems at all.
fn part(call: &str) -> Model {
    let src = format!("part x reference {{\n  body = std.{call}\n}}\n");
    let m = evaluate(&src);
    assert!(m.diags.is_empty(), "std.{call}:\n{}", rendered(&m, &src));
    m
}

fn bounds(m: &Model) -> (Vec3, Vec3) {
    m.parts[0].body.as_ref().unwrap().bounds().unwrap()
}

/// The world box a feature occupies (all its copies).
fn ext(m: &Model, feat: &str) -> (Vec3, Vec3) {
    m.parts[0].features.iter().find(|f| f.name == feat).unwrap_or_else(|| panic!("no feature {feat}")).extent.expect("extent")
}

/// Volume of the part just after its first feature.
fn first_volume(m: &Model) -> f64 {
    m.parts[0].features[0].volume.unwrap()
}

fn volume(m: &Model) -> f64 {
    ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume
}

#[track_caller]
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6 * b.abs().max(1.0), "{a} != {b}");
}

/// Size of a feature's box.
fn size(m: &Model, feat: &str) -> Vec3 {
    let (lo, hi) = ext(m, feat);
    hi - lo
}

/// Centre of a feature's box.
fn centre(m: &Model, feat: &str) -> Vec3 {
    let (lo, hi) = ext(m, feat);
    (lo + hi) * 0.5
}

/// Centre-to-centre spacing of holes of diameter `d` at the corners of a rectangle.
fn spacing(m: &Model, feat: &str, d: f64) -> (f64, f64) {
    let s = size(m, feat);
    (s.x - d, s.y - d)
}

#[test]
fn library_reads_cleanly() {
    assert!(stdparts::library_diags().is_empty(), "{}", stdparts::library_diags().join("\n"));
    assert!(stdparts::part_names().len() >= 25);
}

#[test]
fn raspberry_pi_4b() {
    // RP-008343-DS-1: 85 x 56, r 3; holes dia 2.7 on 58 x 49, 3.5 from the left and bottom.
    let m = part("raspberry_pi_4b(pcb_t: 1.4)");
    let b = size(&m, "body");
    close(b.x, 85.0);
    close(b.y, 56.0);
    close(first_volume(&m), (85.0 * 56.0 - (4.0 - PI) * 9.0) * 1.4);
    let (sx, sy) = spacing(&m, "holes", 2.7);
    close(sx, 58.0);
    close(sy, 49.0);
    // Measured from the board's corner (x -42.5, y -28), as on the drawing.
    let (lo, _) = ext(&m, "holes");
    close(lo.x + 1.35 + 42.5, 3.5);
    close(lo.y + 1.35 + 28.0, 3.5);
    let at = |f: &str| {
        let c = centre(&m, f);
        (c.x + 42.5, c.y + 28.0, ext(&m, f).1.z - 1.4)
    };
    close(at("gpio").0, 32.5);
    close(at("gpio").1, 52.5);
    close(at("gpio").2, 8.5);
    close(size(&m, "gpio").x, 20.0 * 2.54);
    close(at("usb_c").0, 11.2);
    close(at("usb_c").2, 3.2);
    close(at("audio").0, 54.0);
    close(at("audio").2, 6.0);
    close(at("ethernet").1, 45.75);
    close(at("ethernet").2, 13.5);
    let (a, b) = ext(&m, "hdmi");
    close(a.x + 0.5 + 42.5, 26.0);
    close(b.x - 0.5 + 42.5, 39.5);
    close(b.z - 1.4, 3.0);
    let (a, b) = ext(&m, "usb_a");
    close(a.y + 0.5 + 28.0, 9.0);
    close(b.y - 0.5 + 28.0, 27.0);
    close(b.z - 1.4, 16.0);
}

#[test]
fn raspberry_pi_5() {
    // RP-008347-DS-1: 85 x 56; holes dia 2.7 on 58 x 49, 3.5 from the left and top edges.
    let m = part("raspberry_pi_5(pcb_t: 1.4)");
    let b = size(&m, "body");
    close(b.x, 85.0);
    close(b.y, 56.0);
    let (sx, sy) = spacing(&m, "holes", 2.7);
    close(sx, 58.0);
    close(sy, 49.0);
    let (lo, hi) = ext(&m, "holes");
    close(lo.x + 1.35 + 42.5, 3.5);
    close(28.0 - (hi.y - 1.35), 3.5);
    close(centre(&m, "gpio").x + 42.5, 32.5);
    close(centre(&m, "usb_c").x + 42.5, 11.2);
    close(ext(&m, "usb_c").1.z - 1.4, 3.2);
    let (a, b) = ext(&m, "hdmi");
    close(a.x + 0.5 + 42.5, 25.8);
    close(b.x - 0.5 + 42.5, 39.2);
    close(b.z - 1.4, 3.4);
    close(centre(&m, "ethernet").y + 28.0, 10.2);
    let (a, b) = ext(&m, "usb_a");
    close(a.y + 0.5 + 28.0, 29.1);
    close(b.y - 0.5 + 28.0, 47.0);
    // Ethernet and USB stand 3 past the board's edge.
    close(b.x, 42.5 + 3.0);
    close(ext(&m, "ethernet").1.x, 42.5 + 3.0);
}

#[test]
fn raspberry_pi_zero_2_w() {
    // RP-008358-DS-1: 65 x 30; holes 3.5 from every edge; connectors from the left edge.
    let m = part("raspberry_pi_zero_2_w(pcb_t: 1.4)");
    let b = size(&m, "body");
    close(b.x, 65.0);
    close(b.y, 30.0);
    let (sx, sy) = spacing(&m, "holes", 1.0);
    close(sx, 58.0);
    close(sy, 23.0);
    close(centre(&m, "gpio").x + 32.5, 32.5);
    close(centre(&m, "gpio").y + 15.0, 26.5);
    close(centre(&m, "hdmi").x + 32.5, 12.4);
    close(centre(&m, "usb").x + 32.5, 41.4);
    close(centre(&m, "power").x + 32.5, 54.0);
}

#[test]
fn raspberry_pi_pico() {
    // Pico datasheet, Fig. 3: 51 x 21 x 1; 4 x dia 2.1 holes 11.4 apart, 2 from the ends;
    // micro-USB 8 wide overhanging by 1.3.
    let m = part("raspberry_pi_pico()");
    let b = size(&m, "body");
    close(b.x, 21.0);
    close(b.y, 51.0);
    close(b.z, 1.0);
    let (sx, sy) = spacing(&m, "holes", 2.1);
    close(sx, 11.4);
    close(sy, 51.0 - 2.0 * 2.0);
    close(size(&m, "usb").x, 8.0);
    close(ext(&m, "usb").1.y, 25.5 + 1.3);
}

#[test]
fn arduino_uno_r3() {
    // A000066 section 5.4: dia 3.2 holes at (15.24, 2.54), (66.04, 17.78), (66.04, 45.72) from
    // the left and top edges, the fourth 50.80 below the top; board 68.6 x 53.4.
    let m = part("arduino_uno_r3(pcb_t: 1.6)");
    let b = size(&m, "body");
    close(b.x, 68.6);
    close(b.y, 53.4);
    let (lo, hi) = ext(&m, "holes");
    close(lo.x + 1.6 + 34.3, 13.97);
    close(hi.x - 1.6 + 34.3, 66.04);
    close(26.7 - (hi.y - 1.6), 2.54);
    close(26.7 - (lo.y + 1.6), 50.80);
}

#[test]
fn arduino_nano() {
    // A000005 section 6: 43.2 x 18 x 1.6; dia 1.8 holes on 40.64 x 15.24.
    let m = part("arduino_nano()");
    let b = size(&m, "body");
    close(b.x, 43.2);
    close(b.y, 18.0);
    close(b.z, 1.6);
    let (sx, sy) = spacing(&m, "holes", 1.8);
    close(sx, 40.64);
    close(sy, 15.24);
}

#[test]
fn nema17() {
    // Nanotec ST4118L1804-A: flange 42.3, 4 x M3 4.5 deep on 31, pilot dia 22 x 2, shaft dia 5
    // reaching 24 from the flange face, body 48.5; corners within dia 54.
    let m = part("nema17()");
    let b = size(&m, "body");
    close(b.x, 42.3);
    close(b.y, 42.3);
    close(b.z, 48.5);
    let (sx, sy) = spacing(&m, "holes", 3.0);
    close(sx, 31.0);
    close(sy, 31.0);
    close(size(&m, "holes").z, 4.5);
    close(size(&m, "pilot").x, 22.0);
    close(size(&m, "pilot").z, 2.0);
    close(size(&m, "shaft").x, 5.0);
    close(ext(&m, "shaft").0.z, -24.0);
    // A corner's ends are on the dia 54 circle.
    let corner = (27.0f64 * 27.0 - 21.15 * 21.15).sqrt();
    let area = 42.3 * 42.3 - 2.0 * (21.15 - corner).powi(2);
    close(first_volume(&m), area * 48.5);
    let m = part("nema17(length: 40)");
    close(size(&m, "body").z, 40.0);
}

#[test]
fn sg90() {
    // Tower Pro SG90: B 22.7, D 12.2, E 32.3, C 27, A 30.3, F 17.
    let m = part("sg90()");
    let (lo, hi) = bounds(&m);
    close(hi.x - lo.x, 32.3);
    close(hi.y - lo.y, 12.2);
    close(hi.z - lo.z, 30.3);
    close(size(&m, "body").x, 22.7);
    close(size(&m, "body").z, 27.0);
    close(ext(&m, "ears").0.z, 17.0);
}

#[test]
fn mg90s() {
    // Tower Pro MG90S: B 22.8, D 12.4, E 32.1, C 28.4, A 32.5, F 18.5.
    let m = part("mg90s()");
    let (lo, hi) = bounds(&m);
    close(hi.x - lo.x, 32.1);
    close(hi.y - lo.y, 12.4);
    close(hi.z - lo.z, 32.5);
    close(size(&m, "body").x, 22.8);
    close(size(&m, "body").z, 28.4);
    close(ext(&m, "ears").0.z, 18.5);
}

#[test]
fn bearing_cell_fans() {
    // SKF 608: 8 x 22 x 7.
    let m = part("bearing_608()");
    close(volume(&m), PI / 4.0 * (22.0f64 * 22.0 - 8.0 * 8.0) * 7.0);
    close(size(&m, "body").z, 7.0);
    // Molicel P28A: dia 18.6 max, 65.2 max.
    let m = part("cell_18650()");
    close(volume(&m), PI / 4.0 * 18.6 * 18.6 * 65.2);
    // Same Sky CFM-40: 40 x 40 x 10.6, dia 4.3 holes on 32.
    let m = part("fan_40x10()");
    let s = size(&m, "body");
    close(s.x, 40.0);
    close(s.z, 10.6);
    let (sx, sy) = spacing(&m, "holes", 4.3);
    close(sx, 32.0);
    close(sy, 32.0);
    // Same Sky CFM-30B: 30 x 30 x 10.5, dia 3 holes on 24.
    let m = part("fan_30x10()");
    let s = size(&m, "body");
    close(s.x, 30.0);
    close(s.z, 10.5);
    let (sx, sy) = spacing(&m, "holes", 3.0);
    close(sx, 24.0);
    close(sy, 24.0);
}

#[test]
fn fasteners() {
    // ISO 4762 Table 1: dk max, k max, s; ISO 4032 Table 1: s, m max; ISO 7380-1 (Fabory): dk, k.
    for (size_word, dk, k) in [("M2", 3.8, 2.0), ("M2.5", 4.5, 2.5), ("M3", 5.5, 3.0), ("M4", 7.0, 4.0), ("M5", 8.5, 5.0)] {
        let m = part(&format!("socket_head_screw({size_word}, l: 10)"));
        close(size(&m, "body").x, dk);
        close(size(&m, "body").z, k);
        close(ext(&m, "shank").0.z, -10.0);
    }
    for (size_word, af, t) in [("M2", 1.5, 1.0), ("M3", 2.5, 1.3), ("M5", 4.0, 2.5)] {
        let m = part(&format!("socket_head_screw({size_word}, l: 10)"));
        close(size(&m, "socket").y, af);
        close(size(&m, "socket").z, t);
    }
    for (size_word, dk, k) in [("M3", 5.7, 1.65), ("M4", 7.6, 2.2), ("M5", 9.5, 2.75)] {
        let m = part(&format!("button_head_screw({size_word}, l: 8)"));
        close(size(&m, "body").x, dk);
        close(size(&m, "body").z, k);
    }
    for (size_word, s, mh) in [("M2", 4.0, 1.6), ("M2.5", 5.0, 2.0), ("M3", 5.5, 2.4), ("M4", 7.0, 3.2), ("M5", 8.0, 4.7)] {
        let m = part(&format!("hex_nut({size_word})"));
        close(size(&m, "body").y, s);
        close(size(&m, "body").z, mh);
    }
}

#[test]
fn placed_parts_move_with_their_features() {
    // A motor hung under a plate, spun: its holes are where the plate's holes go.
    let src = "part motor reference {\n  m = std.nema17() at {x: 10, y: 20, z: 0} spin 90\n}\npart plate material PLA {\n  body  = box(60, 60, h: 4) at {x: 10, y: 20, z: -6}\n  pilot = cut hole(d: 22.4) on body.top at {x: 10, y: 20} through\n  holes = cut hole(M3 clearance) on body.top at motor.holes through\n}\n";
    let m = evaluate(src);
    assert!(m.diags.is_empty(), "{}", rendered(&m, src));
    let plate = &m.parts[1];
    let (lo, hi) = plate.features.iter().find(|f| f.name == "holes").unwrap().extent.unwrap();
    close((lo.x + hi.x) / 2.0, 10.0);
    close((lo.y + hi.y) / 2.0, 20.0);
    close(hi.x - lo.x - 3.4, 31.0);
    // A board stood on a wall: its top faces out of the wall.
    let src = "part wall material PLA {\n  body = box(100, 4, h: 70)\n}\npart pi reference {\n  board = std.raspberry_pi_4b(pcb_t: 1.4) on wall.body.side(-y) at {x: 0, z: 35}\n}\n";
    let m = evaluate(src);
    assert!(m.diags.is_empty(), "{}", rendered(&m, src));
    let (lo, hi) = m.parts[1].body.as_ref().unwrap().bounds().unwrap();
    close(hi.y, -2.0);
    close(hi.y - lo.y, 1.4 + 16.0);
}

#[test]
fn mistakes_are_explained() {
    let m = evaluate("part pi reference {\n  board = std.raspberry_pi_4b()\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0582" && d.message.contains("pcb_t")), "{:?}", m.diags);
    let m = evaluate("part pi reference {\n  board = std.raspbery_pi_4b(pcb_t: 1.4)\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0582" && d.fix.as_deref().is_some_and(|f| f.contains("raspberry_pi_4b"))), "{:?}", m.diags);
    let m = evaluate("part n reference {\n  body = std.hex_nut(M7)\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0582" && d.fix.as_deref().is_some_and(|f| f.contains("M2.5"))), "{:?}", m.diags);
    let m = evaluate("part a material PLA {\n  body = box(10, 10, h: 2)\n  x = add std.hex_nut(M3) on body.top\n}\n");
    assert!(m.errors() > 0);
}

/// A case for a board: a box around it, posts under its holes, openings at its connectors.
fn case(board: &str, l: f64, w: f64, above: f64, post_d: f64, gap: f64, openings: &str) -> String {
    [
        "param wall = 2".to_string(),
        "param floor_t = 2".into(),
        "param post_h = 4".into(),
        "let lift = floor_t + post_h".into(),
        "part brd reference {".into(),
        format!("  board = std.{board} at {{x: 0, y: 0, z: lift}}"),
        "}".into(),
        "part case material PETG {".into(),
        format!("  body   = box({l} + 2 * (wall + {gap}), {w} + 2 * (wall + {gap}), h: lift + {above} + 3)"),
        format!("  cavity = cut pocket(inset: wall, depth: post_h + {above} + 3) on body.top"),
        format!("  posts  = add cylinder(d: {post_d}, h: post_h) on cavity.floor at brd.holes"),
        format!("{openings}}}"),
        String::new(),
    ]
    .join("\n")
}

#[track_caller]
fn builds_clean(src: &str) {
    let m = evaluate(src);
    assert!(m.diags.is_empty(), "{}\n{}", src, rendered(&m, src));
    assert_eq!(m.parts.len(), 2);
}

#[test]
fn a_case_for_each_board() {
    builds_clean(&case(
        "raspberry_pi_4b(pcb_t: 1.4)",
        85.0,
        56.0,
        1.4 + 16.0,
        5.0,
        1.0,
        "  usb_c  = cut box(10, 5) on body.side(-y) at brd.usb_c through wall\n  hdmi   = cut box(8, 5) on body.side(-y) at brd.hdmi through wall\n  audio  = cut hole(d: 7) on body.side(-y) at brd.audio through wall\n  usb_a  = cut box(15, 16) on body.side(+x) at brd.usb_a through wall\n  eth    = cut box(17, 14) on body.side(+x) at brd.ethernet through wall\n",
    ));
    builds_clean(&case(
        "raspberry_pi_5(pcb_t: 1.4)",
        85.0,
        56.0,
        1.4 + 16.0,
        5.0,
        4.0,
        // The drawing gives no Ethernet or USB-A heights: their markers are 1 tall, so these
        // openings are only as tall as the markers allow; measure the board for real ones.
        "  usb_c  = cut box(10, 5) on body.side(-y) at brd.usb_c through wall\n  hdmi   = cut box(8, 5) on body.side(-y) at brd.hdmi through wall\n  usb_a  = cut box(15, 3) on body.side(+x) at brd.usb_a through wall\n  eth    = cut box(17, 3) on body.side(+x) at brd.ethernet through wall\n",
    ));
    builds_clean(&case(
        "raspberry_pi_zero_2_w(pcb_t: 1.4)",
        65.0,
        30.0,
        1.4 + 5.0,
        5.0,
        1.0,
        "  hdmi   = cut box(13, 6) on body.side(-y) at brd.hdmi through wall\n  usb    = cut box(10, 5) on body.side(-y) at brd.usb through wall\n  power  = cut box(10, 5) on body.side(-y) at brd.power through wall\n",
    ));
    builds_clean(&case("raspberry_pi_pico()", 21.0, 51.0, 1.0 + 4.0, 4.0, 2.0, "  usb    = cut box(11, 6) on body.side(+y) at brd.usb through wall\n"));
    builds_clean(&case("arduino_uno_r3(pcb_t: 1.6)", 68.6, 53.4, 1.6 + 12.0, 6.0, 1.0, ""));
    builds_clean(&case("arduino_nano()", 43.2, 18.0, 1.6 + 8.0, 3.0, 1.0, ""));
}
