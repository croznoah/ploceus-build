//! Which of a design's simulated checks a build solves, and the answers kept from before.
//!
//! What a check of the shapes says is known as soon as the parts are built. One that is simulated
//! (strength, heat, air, motion with momentum) takes from seconds to minutes, so `ploceus build`
//! solves none: it says what each said before, if nothing that answer was worked out from has
//! changed, and else that it is not run. `ploceus test` solves them, all or those it names. How a
//! check is solved is the same whichever way it is asked for.
//!
//! An answer is kept with everything that was looked up for it ([`crate::reads`]), and with the
//! design's loads, joints, hardware and settings whole. It is told again only where all of that
//! would be the same now, by the same program.

use crate::CheckReport;

/// Names what is worked out of a design's heat without a check, as if it were one.
pub const HEAT: &str = "heat";

/// Which simulated checks are solved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    All,
    /// Those these words name: a check's own text or the start of it (`safety_factor`,
    /// `safety_factor(arm)`), or a part it is about (`arm`).
    Named(Vec<String>),
    None,
}

/// How a build goes about its simulated checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub solve: Which,
    /// Whether an answer kept from before does for those, where it still holds. (For the others it
    /// always does.)
    pub kept: bool,
}

impl Run {
    /// Every check solved here and now.
    pub fn all() -> Run {
        Run { solve: Which::All, kept: false }
    }
    /// None solved: what is known already.
    pub fn known() -> Run {
        Run { solve: Which::None, kept: true }
    }
    /// Those named (all, where none is), unless they were solved before and still hold.
    pub fn named(words: &[String]) -> Run {
        Run { solve: if words.is_empty() { Which::All } else { Which::Named(words.to_vec()) }, kept: true }
    }
    /// Those named solved here and now, and of the others what is known already.
    pub fn again(words: &[String]) -> Run {
        Run { kept: false, ..Run::named(words) }
    }
    /// Whether it works out how warm everything gets, as told of a design with heat in it and no
    /// check of it: when all is solved, or by the word [`HEAT`].
    pub fn heat(&self) -> bool {
        match &self.solve {
            Which::All => true,
            Which::None => false,
            Which::Named(words) => words.iter().any(|w| w == HEAT),
        }
    }
    /// Whether it solves this check.
    pub fn wants(&self, text: &str) -> bool {
        match &self.solve {
            Which::All => true,
            Which::None => false,
            Which::Named(words) => words.iter().any(|w| names(w, text)),
        }
    }
    /// A key of it, for what is kept of whole builds.
    pub fn key(&self) -> String {
        format!("{self:?}")
    }
}

/// Whether what was typed names this check.
pub fn names(word: &str, check: &str) -> bool {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let (w, c) = (bare(word.trim().trim_start_matches("check ")), bare(check));
    if w.is_empty() {
        return false;
    }
    let part_of = |c: char| c.is_alphanumeric() || matches!(c, '_' | '[' | ']');
    // (`safety` is not `safety_factor`, and `arm` is not `arm_2`.)
    c.match_indices(&w).any(|(i, _)| {
        let after = c[i + w.len()..].chars().next();
        let before = c[..i].chars().next_back();
        (w.ends_with(')') || !after.is_some_and(part_of)) && !before.is_some_and(part_of)
    })
}

thread_local! {
    static NOW: std::cell::RefCell<Run> = const { std::cell::RefCell::new(Run { solve: Which::All, kept: false }) };
}

/// Runs `f`, whose builds on this thread go about their simulated checks like `run`.
pub fn with<R>(run: Run, f: impl FnOnce() -> R) -> R {
    struct Back(Run);
    impl Drop for Back {
        fn drop(&mut self) {
            NOW.set(self.0.clone());
        }
    }
    let _back = Back(NOW.replace(run));
    f()
}

/// How builds on this thread go about them.
pub fn now() -> Run {
    NOW.with_borrow(Run::clone)
}

/// Begins what is said of a check nobody has solved yet.
pub const NOT_RUN: &str = "not run";
impl CheckReport {
    /// Simulated, and not solved for the design as it is.
    pub fn waits(&self) -> bool {
        self.pass.is_none() && self.look.is_none() && self.detail.starts_with(NOT_RUN)
    }
}

// ---------------------------------------------------------------------------------------
// Kept answers

