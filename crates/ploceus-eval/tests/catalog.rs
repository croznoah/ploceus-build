//! The hardware catalogue (`std/*.weave`): every entry reads, builds in every size, and gives
//! what holes and hardware lines take from it.

use ploceus_eval::catalog::{self, Entry, Item};
use ploceus_eval::{Model, evaluate};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Run `f` on every item, on all cores; what it returns, in order.
fn each<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let out = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                while let i = next.fetch_add(1, Ordering::Relaxed)
                    && i < items.len()
                {
                    let r = f(&items[i]);
                    out.lock().unwrap().push((i, r));
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}

/// Every entry in every size (one of each that takes any size).
fn all() -> Vec<Item<'static>> {
    catalog::entries().iter().flat_map(|e: &Entry| (0..e.sizes.len().max(1)).map(move |i| Item::shown(e, Some(i)).unwrap_or_else(|| panic!("{} {:?} is not read by its own name", e.name, e.sizes.get(i))))).collect()
}

fn problems(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

#[test]
fn the_index_agrees_with_the_parser() {
    let p = catalog::library_problems();
    assert!(p.is_empty(), "{}", p.join("\n"));
}

/// The sizes of a table to build: all of them, or `few` spread over it from first to last.
fn some(few: usize) -> Vec<Item<'static>> {
    // `PLOCEUS_ENTRY=magnet` while working on one entry's lines.
    let one = std::env::var("PLOCEUS_ENTRY").ok();
    let mut out = Vec::new();
    for e in catalog::entries().iter().filter(|e| one.as_ref().is_none_or(|n| e.name.contains(n.as_str()))) {
        let n = e.sizes.len().max(1);
        let mut at: Vec<usize> = (0..n.min(few)).map(|i| if n <= few { i } else { i * (n - 1) / (few - 1) }).collect();
        at.dedup();
        out.extend(at.into_iter().filter_map(|i| Item::shown(e, Some(i))));
    }
    out
}

#[test]
fn sizes_across_every_table_build() {
    builds(&some(16));
}

/// Half a minute: for a change to the library's tables or shapes.
#[test]
#[ignore = "builds all seven thousand"]
fn every_size_builds() {
    builds(&some(usize::MAX));
}

fn builds(items: &[Item<'static>]) {
    let bad: Vec<(String, String)> = each(items, |it| {
        // Written out in the design, so a warning about one of its lines is seen (a cut that
        // misses); then as the library's, which is how it is used.
        let src = it.written_out();
        let mut m = evaluate(&src);
        // A gap between a lever and its body, or a thin neck, is how the thing is: it is not printed.
        m.diags.retain(|d| !matches!(d.code, "W0516" | "W0526"));
        let ends = it.row.is_none_or(|r| r == 0 || r + 1 == it.entry.sizes.len());
        if m.diags.is_empty() && ends {
            m = evaluate(&it.design());
        }
        let solid = m.parts.first().and_then(|p| p.body.as_ref()).is_some_and(|b| b.bounds().is_some());
        // Every feature with a material of its own is there to be seen in it.
        let unseen: Vec<String> = it.entry.look().into_iter().map(|l| l.0).filter(|f| !f.is_empty() && ends && solid && !m.parts[0].body.as_ref().unwrap().faces.iter().any(|x| x.tag.feature.rsplit('.').any(|t| t == f))).collect();
        // What reaches below its own z = 0 hangs from the face its hole is in; the rest stands in it.
        let goes_in = it.number("hole").or(it.number("hex")).is_some();
        let below = solid && m.parts[0].body.as_ref().unwrap().bounds().unwrap().0.z < -1e-6;
        let seated = !goes_in || !below || it.word("sits").is_some() || it.entry.kind == "screw";
        (!m.diags.is_empty() || !solid || !unseen.is_empty() || !seated).then(|| (it.entry.name.clone(), format!("{} (unseen: {unseen:?}, seated: {seated})\n{}", it.call(), problems(&m, &src))))
    })
    .into_iter()
    .flatten()
    .collect();
    // One of each entry is enough to see what is wrong with it.
    let mut shown: Vec<&(String, String)> = bad.iter().collect();
    shown.dedup_by_key(|b| b.0.clone());
    let shown: Vec<&str> = shown.iter().map(|b| b.1.as_str()).collect();
    assert!(bad.is_empty(), "{} of {} do not build cleanly:\n{}", bad.len(), items.len(), shown.join("\n"));
}

#[test]
fn every_size_is_named_sourced_and_says_what_it_needs() {
    let mut names = Vec::new();
    for it in all() {
        let e = it.entry;
        let what = it.call();
        assert!(!e.kind.is_empty() && e.group() != "Other" && !it.words().is_empty(), "{what}: kind, group and words");
        assert!(e.look().iter().all(|(f, _)| f.is_empty() || e.catalog().title.is_empty() || e.text.contains(&format!("  {f} "))), "{what}: `look` names its features");
        assert!(e.look().iter().all(|(_, m)| catalog::material(m).is_some()), "{what}: a material `look` does not know: {:?}", e.look());
        if e.text.contains("\n  usual:") {
            let row = Item::shown(e, None).and_then(|i| i.row).unwrap();
            assert!(e.text.contains(&format!("\n  usual: \"{}\"", e.sizes[row])), "{what}: `usual` is one of its sizes");
        }
        // Its own words lead back to it.
        let words: Vec<String> = it.words().split_whitespace().map(str::to_string).collect();
        match catalog::find(&words, &[]) {
            Ok(got) => assert_eq!((got.entry.name.as_str(), got.row), (e.name.as_str(), it.row), "`{}`", it.words()),
            Err(_) => panic!("`{}` finds nothing", it.words()),
        }
        for f in ["hole", "depth", "hex"] {
            if e.text.contains(&format!("\n  {f}:")) {
                assert!(it.number(f).is_some_and(|x| x > 0.0), "{what}: `{f}` does not work out");
            }
        }
        if e.text.contains("\n  cutout:") {
            assert!(it.cutout().is_some_and(|c| c.0 > 0.0 && c.1 > 0.0) || it.cutout_d().is_some_and(|d| d > 0.0), "{what}: `cutout` does not work out");
        }
        let need: &[&str] = match e.kind.as_str() {
            "screw" => &["d", "l", "pitch"],
            "nut" => &["d", "flats", "height"],
            "insert" => &["d", "l", "od"],
            _ => &[],
        };
        assert!(need.iter().all(|n| it.value(n).is_some()), "{what}: a {} needs {need:?}", e.kind);
        names.push(e.name.clone());
    }
    names.dedup();
    let n = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), n, "two entries have one name");
}

const PLATE: &str = "part plate material PLA {
  body  = box(120, 80, h: 12)
  brg   = cut hole(608 bearing) on body.top at {x: -40, y: 20}
  mag   = cut hole(6x3 magnet) on body.top at {x: -10, y: 20}
  ins   = cut hole(M3x5.7 heat-set insert) on body.top at {x: 10, y: 20}
  nut   = cut hex(M5) on body.top at {x: 30, y: 20}
  small = cut hole(d: 21, depth: 7) on body.top at {x: -40, y: -20}
  big   = cut hole(d: 8, depth: 3) on body.top at {x: -10, y: -20}
  low   = cut hole(d: 4, depth: 3) on body.top at {x: 10, y: -20}
  panel = cut cutout(IEC inlet) on body.top at {x: 40, y: -15} through
}
";

fn plate(hardware: &str) -> Model {
    evaluate(&format!("{PLATE}{hardware}\n"))
}

fn codes(m: &Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}

fn floor(m: &Model, feature: &str) -> f64 {
    m.parts[0].features.iter().find(|f| f.name == feature).unwrap().extent.unwrap().0.z
}

/// A hole that names a bought thing is the size and depth the thing needs.
#[test]
fn holes_are_cut_for_what_goes_in_them() {
    let m = plate("");
    assert!(codes(&m).is_empty(), "{:?}", m.diags);
    let d = |f: &str| {
        let (lo, hi) = m.parts[0].features.iter().find(|x| x.name == f).unwrap().extent.unwrap();
        ((hi.x - lo.x) * 1000.0).round() / 1000.0
    };
    assert_eq!((d("brg"), floor(&m, "brg")), (22.0, 5.0));
    assert_eq!((d("mag"), floor(&m, "mag")), (6.2, 9.0));
    // The insert, and 1 mm under it for melted plastic.
    assert_eq!(d("ins"), 4.0);
    assert!((floor(&m, "ins") - (12.0 - 6.7)).abs() < 1e-9);
    // An M5 nut is 4.7 high at most (ISO 4032).
    assert!(floor(&m, "nut") <= 12.0 - 4.7);
}

#[test]
fn a_bought_thing_is_checked_against_its_hole() {
    let clean = plate("hardware 608 bearing x1 at plate.brg\nhardware 6x3 magnet x1 at plate.mag\nhardware M3x5.7 heat-set insert x1 at plate.ins\nhardware M5 hex nut x1 at plate.nut");
    assert!(codes(&clean).is_empty(), "{:?}", clean.diags);
    for (line, code) in [
        ("608 bearing x1 at plate.small", "W0588"),
        ("6x3 magnet x1 at plate.big", "W0588"),
        ("M3x5.7 heat-set insert x1 at plate.low", "W0589"),
        ("flux capacitor x1", "W0587"),
        ("609999 bearing x1", "W0587"),
    ] {
        assert_eq!(codes(&plate(&format!("hardware {line}"))), [code], "{line}");
    }
    // In quotes it is the design's own business.
    assert!(codes(&plate("hardware \"flux capacitor\" x1")).is_empty());
}

/// Where each thing sits: a bearing on its seat's floor, an insert level with the face.
#[test]
fn hardware_sits_where_its_hole_puts_it() {
    let m = plate("hardware 608 bearing x1 at plate.brg\nhardware M3x5.7 heat-set insert x1 at plate.ins\nhardware \"glue\" x1");
    let z = |i: usize| (m.hardware[i].placed[0].1.origin.z * 1e6).round() / 1e6;
    assert_eq!(m.hardware[0].title.as_deref(), Some("Ball bearing 608"));
    assert_eq!(z(0), 5.0);
    let ins = evaluate(m.hardware[1].design.as_ref().unwrap());
    let top = ins.parts[0].body.as_ref().unwrap().bounds().unwrap().1.z;
    assert!((z(1) + top - 12.0).abs() < 1e-6, "its top at {}", z(1) + top);
    assert!(m.hardware[2].design.is_none() && m.hardware[2].placed.is_empty());
}

#[test]
fn everyday_names_find_the_thing() {
    for (words, call) in [
        ("608ZZ bearing", "ball_bearing(\"608\")"),
        ("6204-2RS bearing", "ball_bearing(\"6204\")"),
        ("SG90", "sg90()"),
        ("AA battery", "battery(\"AA\")"),
        ("550 dc motor", "dc_motor_ring(\"RS-550PC/VC\")"),
        ("5015 blower", "blower_fan(\"50x15\")"),
        ("4010 fan", "fan(\"40x10\")"),
        ("nema 17", "nema17()"),
        ("raspberry pi 4", "raspberry_pi_4b(pcb_t: 1.6)"),
        ("MGN12H", "mgn_block(\"MGN12H\")"),
        ("LM8UU", "linear_bearing(\"LM8UU\")"),
        ("M3x12", "socket_head_screw(\"M3\", l: 12)"),
        ("M5 nut", "hex_nut(\"M5\")"),
    ] {
        let given: Vec<String> = words.split(' ').map(str::to_string).collect();
        match catalog::find(&given, &[]) {
            Ok(it) => assert_eq!(it.call(), call, "{words}"),
            Err(_) => panic!("`{words}` finds nothing"),
        }
    }
}

/// A design's own `catalog` works as the library's do: in a hole, in a hardware line, as a part.
#[test]
fn a_design_has_entries_of_its_own() {
    let own = "catalog knob \"Volume knob\" @\"measured\" {
  kind:  knob
  hole:  shank + 0.2
  depth: 5
  sizes: [d, shank]
  \"small\": [12, 6]
  \"large\": [20, 8]
  cap  = cylinder(d: d, h: 8)
  post = add cylinder(d: shank, h: 5) on cap.bottom
}
part panel material PLA {
  body = box(60, 40, h: 8)
  seat = cut hole(large volume knob) on body.top
}
part k reference { cap = knob(large) at {x: 0, y: 0, z: 8} }
hardware large volume knob x1 at panel.seat
";
    let m = evaluate(own);
    assert!(m.diags.is_empty(), "{}", problems(&m, own));
    let seat = m.parts[0].features.iter().find(|f| f.name == "seat").unwrap().extent.unwrap();
    assert!((seat.1.x - seat.0.x - 8.2).abs() < 1e-9 && (seat.0.z - 3.0).abs() < 1e-9);
    assert!(m.hardware.iter().any(|l| l.title.as_deref() == Some("Volume knob large") && l.at.len() == 1));
}

#[test]
fn sizes_are_said_with_their_units() {
    let it = Item::sized(catalog::named("ball_bearing").unwrap(), "608").unwrap();
    assert_eq!(catalog::spec(&it.dims(), ", "), "diameter 8, outside 22, width 7 mm, load 3650 N, static load 1370 N");
}

/// A value may be called `floor` (a box's floor thickness): the rounding functions are
/// `round_down` and `round_up`.
#[test]
fn rounding_leaves_everyday_names_free() {
    let m = evaluate("let floor = 0.3 / 0.1\nlet ceil = 2.1\npart p material PLA {\n  body = box(10 * round_down(floor), 10 * round_up(ceil), h: floor)\n}\n");
    assert!(m.diags.is_empty(), "{:?}", m.diags);
    let (lo, hi) = m.parts[0].body.as_ref().unwrap().bounds().unwrap();
    assert_eq!((hi.x - lo.x, hi.y - lo.y), (30.0, 30.0));
}

/// A size the catalogue has not is answered with those nearest to it.
#[test]
fn a_size_that_is_not_there_names_the_nearest() {
    let words: Vec<String> = "2.5x25 din 2098 spring".split(' ').map(str::to_string).collect();
    let Err(ploceus_eval::catalog::Miss::Size(_, sizes)) = ploceus_eval::catalog::find(&words, &[]) else { panic!("found, or not known at all") };
    assert!(sizes.len() > 24 && sizes[..5].iter().all(|s| s.starts_with("2.5x2")), "{:?}", &sizes[..5]);
}
