//! The digest of an example using units, a printer, loads and variants, word for word: what
//! the agent reads must not drift unnoticed. Run with `UPDATE_GOLDEN=1` to rewrite it after an
//! intended change, and read the diff.

use ploceus_eval::{digest, evaluate_in};
use std::path::Path;

fn normalized(d: &str) -> String {
    // The build time is the only thing that changes from run to run.
    d.lines()
        .map(|l| match l.strip_prefix("built in ").and_then(|r| r.split_once(" ms")) {
            Some((_, rest)) => format!("built in N ms{rest}"),
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

#[test]
fn loaded_bracket_digest_is_as_recorded() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("examples/loaded_bracket.weave");
    let src = std::fs::read_to_string(&path).unwrap();
    let m = evaluate_in(&src, path.parent());
    let got = normalized(&digest(&m, &src, "loaded_bracket.weave"));
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/loaded_bracket.digest");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&golden, &got).unwrap();
    }
    let want = std::fs::read_to_string(&golden).expect("run with UPDATE_GOLDEN=1 to record it");
    assert_eq!(got, want, "the digest changed; if intended, rerun with UPDATE_GOLDEN=1 and read the diff");
}
