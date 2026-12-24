//! Print a design's build guide: `cargo run -p ploceus-eval --example guide -- design.weave`.
fn main() {
    for path in std::env::args().skip(1) {
        let p = std::path::Path::new(&path);
        let src = std::fs::read_to_string(p).unwrap();
        let m = ploceus_eval::evaluate_in(&src, p.parent());
        let t = std::time::Instant::now();
        let g = ploceus_eval::guide::guide(&m, 3000.0);
        println!("== {path}: {} errors, {} parts, {:.0} ms", m.errors(), m.parts.len(), t.elapsed().as_secs_f64() * 1e3);
        for (i, s) in g.stages.iter().enumerate() {
            println!("{}. [{}] {}\n   {}\n   {} pieces, view ({:.1} {:.1} {:.1}){}", i + 1, s.label, s.title, s.text, s.pieces.len(), s.view.x, s.view.y, s.view.z, s.stuck.as_ref().map(|t| format!("\n   STUCK: {t}")).unwrap_or_default());
        }
    }
}
