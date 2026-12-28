//! What is only estimated: these figures have not been held against measured parts, so one that keeps its
//! limit is told as an estimate and is no pass. One that misses it still fails.

use crate::CheckReport;

const ESTIMATED: [&str; 7] = ["airflow", "air_rise", "fatigue", "weld_fatigue", "creep", "wear", "survives_drop"];
/// How the answer of such a check begins (the app and the agent go by it).
pub const ESTIMATE: &str = "not proven: only an estimate, so no pass: ";

fn is_one(text: &str) -> bool {
    let whole = |at: usize| !text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
    ESTIMATED.iter().any(|n| text.match_indices(&format!("{n}(")).any(|(at, _)| whole(at)))
}

/// Whether it is one that keeps its limit: nothing more is to be found out about it.
pub fn kept(c: &CheckReport) -> bool {
    c.pass.is_none() && c.detail.starts_with(ESTIMATE)
}

pub(crate) fn told(c: CheckReport) -> CheckReport {
    match c.pass {
        Some(true) if is_one(&c.text) => CheckReport { pass: None, detail: format!("{ESTIMATE}it keeps the limit. {}", c.detail), ..c },
        Some(false) if is_one(&c.text) => CheckReport { detail: format!("{} (an estimate)", c.detail), ..c },
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str, pass: Option<bool>) -> CheckReport {
        told(CheckReport { text: text.into(), pass, detail: "it is 2".into(), look: None })
    }

    #[test]
    fn an_estimate_never_passes() {
        for n in ESTIMATED {
            let c = of(&format!("{n}(arm) >= 1"), Some(true));
            assert!(kept(&c), "{c:?}");
            assert_eq!(of(&format!("{n}(arm) >= 1"), Some(false)).pass, Some(false));
        }
        assert_eq!(of("weld_safety(arm) >= 1", Some(true)).pass, Some(true));
        assert_eq!(of("stress(creep_arm) <= 1 MPa", Some(true)).pass, Some(true));
        assert_eq!(of("fatigue(arm) >= 1", None).detail, "it is 2");
    }
}
