//! `PLOCEUS_ANSWERS_OF`: a number for the source of everything an answer is worked out with. What is
//! kept of answers on disk goes by it, so the command line and the app tell each other's.

use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { sources(&p, out) } else { out.push(p) }
    }
}

fn main() {
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let mut files = Vec::new();
    for c in ["ploceus-geom", "ploceus-solids", "ploceus-blends", "ploceus-kernel", "ploceus-lang", "ploceus-sim", "ploceus-parts", "ploceus-checks", "ploceus-studies", "ploceus-eval"] {
        let dir = here.parent().unwrap().join(c);
        for of in [dir.join("src"), dir.join("std"), dir.join("Cargo.toml")] {
            if of.exists() {
                println!("cargo::rerun-if-changed={}", of.display());
            }
            if of.is_dir() { sources(&of, &mut files) } else if of.is_file() { files.push(of) }
        }
    }
    // (In an order of their own, and with the names they have among the crates.)
    let name = |p: &Path| p.strip_prefix(here.parent().unwrap()).unwrap_or(p).to_string_lossy().replace('\\', "/");
    files.sort_by_key(|p| name(p));
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| {
        for b in bytes.iter().filter(|b| **b != b'\r') {
            h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3);
        }
        h = (h ^ 0xff).wrapping_mul(0x100_0000_01b3);
    };
    for f in &files {
        eat(name(f).as_bytes());
        eat(&std::fs::read(f).unwrap_or_default());
    }
    println!("cargo::rustc-env=PLOCEUS_ANSWERS_OF={h}");
}
