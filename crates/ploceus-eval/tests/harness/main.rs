//! Every integration test of ploceus-eval in one binary: each `tests/<file>.rs` is the module
//! `<file>::` (`cargo test --profile iter -p ploceus-eval <file>::` runs one file). A new file is
//! picked up by itself; a file that needs a process of its own gets a `[[test]]` in the
//! crate's Cargo.toml instead. See docs/agent-dev.md.

ploceus_eval_testmods::test_modules!();
