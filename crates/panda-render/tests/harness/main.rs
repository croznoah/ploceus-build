//! Every integration test of panda-render in one binary: each `tests/<file>.rs` is the module
//! `<file>::` (`cargo test --profile iter -p panda-render <file>::` runs one file). A new file is
//! picked up by itself; a file that needs a process of its own gets a `[[test]]` in the
//! crate's Cargo.toml instead. See docs/agent-dev.md.

panda_render_testmods::test_modules!();
