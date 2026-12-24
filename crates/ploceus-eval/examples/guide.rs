//! Print a design's build guide: `cargo run -p ploceus-eval --example guide -- design.weave`.
use ploceus_eval::guide::Item;

fn main() {
    for path in std::env::args().skip(1) {
        let p = std::path::Path::new(&path);
        let src = std::fs::read_to_string(p).unwrap();
        let m = ploceus_eval::evaluate_in(&src, p.parent());
        let t = std::time::Instant::now();
        let g = ploceus_eval::guide::guide(&m, 3000.0);
        println!("== {path}: {} errors, {} parts, {:.0} ms", m.errors(), m.parts.len(), t.elapsed().as_secs_f64() * 1e3);
        for (i, s) in g.stages.iter().enumerate() {
            println!("{}. {}\n   {}{}", i + 1, s.label, s.text, s.stuck.as_ref().map(|t| format!("\n   STUCK: {t}")).unwrap_or_default());
            for (k, v) in s.views.iter().enumerate() {
                let what: Vec<String> = s.pieces.iter().filter(|p| p.turn == k).map(|p| match p.item {
                    Item::Part(i) => m.parts[i].name.clone(),
                    Item::Bought(l, n) => format!("{}#{n}", m.hardware[l].words),
                    Item::Nut(l, n) => format!("nut of {}#{n}", m.hardware[l].words),
                }).collect();
                let from = |a: &str, b: &str, x: f64| if x > 0.0 { a.to_string() } else { b.to_string() };
                println!("   - seen from {} {} {}: {}", from("back", "front", v.y), from("right", "left", v.x), from("above", "below", v.z), what.join(", "));
            }
        }
    }
}
