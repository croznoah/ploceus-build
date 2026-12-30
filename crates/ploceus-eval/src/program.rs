//! Which source this program is built of. In a file of its own: the number changes with every edit to
//! any crate an answer is worked out with, and what is compiled with it is compiled again then.

/// Tells the crates below (`kept::program`).
#[inline(never)]
pub fn tell() {
    crate::kept::set_program(env!("PLOCEUS_ANSWERS_OF").parse().expect("the build script writes a number"));
}
