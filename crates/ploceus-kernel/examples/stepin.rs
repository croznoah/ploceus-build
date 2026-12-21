fn main() {
    let p = std::env::args().nth(1).unwrap();
    let t = std::fs::read_to_string(&p).unwrap();
    let t0 = std::time::Instant::now();
    match ploceus_kernel::step_read::read_step(&t) {
        Ok(b) => {
            let m = ploceus_kernel::mass_props(&b.body);
            println!("{} solids, {} faces, volume {:.9}, {:?} ms {:.1}", b.solids, b.body.faces.len(), m.volume, b.body.bounds(), t0.elapsed().as_secs_f64() * 1e3);
            let r = ploceus_kernel::check::check(&b.body);
            if !r.is_valid() {
                println!("invalid: {:?}", r.problems);
            }
            for h in &b.healed {
                println!("healed: {h}");
            }
            println!("colours: {:?}", b.colours);
        }
        Err(e) => println!("error: {e}"),
    }
}
