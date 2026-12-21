fn main() {
    let path = std::env::args().nth(1).expect("file");
    let src = std::fs::read_to_string(&path).unwrap();
    let m = ploceus_eval::evaluate(&src);
    for p in &m.parts {
        for f in &p.features {
            println!("{:>8.1} ms  {}.{}", f.ms, p.name, f.name);
        }
    }
    println!("{:>8.1} ms  total", m.elapsed_ms);
}
