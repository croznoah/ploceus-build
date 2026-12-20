//! Time and step budgets shared by every solver.
//!
//! A solver takes a `&mut Budget`, calls [`Budget::step`] (or [`Budget::check`]) in its loops,
//! and stops when the budget runs out. Anything it leaves undone goes in with
//! [`Budget::skip`], so the digest can say what was skipped instead of running past the budget
//! silently. The API is deliberately small and stable: `new`, `unlimited`, `with_steps`,
//! `step`, `check`, `exhausted`, `elapsed`, `remaining`, `skip`, `skipped`, `split`.

use std::fmt;
use std::time::{Duration, Instant};

/// A time limit and/or step limit, the time used so far, and notes on what was skipped.
#[derive(Clone, Debug)]
pub struct Budget {
    start: Instant,
    limit: Option<Duration>,
    step_limit: Option<u64>,
    steps: u64,
    skipped: Vec<String>,
}

/// Returned by [`Budget::check`] when the budget has run out.
#[derive(Clone, Debug, PartialEq)]
pub struct Exhausted {
    pub elapsed: Duration,
    pub limit: Option<Duration>,
    pub steps: u64,
    pub step_limit: Option<u64>,
}

impl fmt::Display for Exhausted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.step_limit, self.limit) {
            (Some(sl), _) if self.steps >= sl => {
                write!(f, "step budget of {sl} ran out after {:.3} s", self.elapsed.as_secs_f64())
            }
            (_, Some(l)) => write!(
                f,
                "time budget of {:.3} s ran out after {:.3} s ({} steps)",
                l.as_secs_f64(),
                self.elapsed.as_secs_f64(),
                self.steps
            ),
            _ => write!(f, "budget ran out after {} steps", self.steps),
        }
    }
}

impl std::error::Error for Exhausted {}

impl Budget {
    /// A budget of `limit` wall time, starting now.
    pub fn new(limit: Duration) -> Budget {
        Budget { start: Instant::now(), limit: Some(limit), step_limit: None, steps: 0, skipped: Vec::new() }
    }

    /// A budget of `ms` milliseconds, starting now.
    pub fn millis(ms: u64) -> Budget {
        Budget::new(Duration::from_millis(ms))
    }

    /// No time or step limit (tests, explicit "run to the end" requests). Skips are still recorded.
    pub fn unlimited() -> Budget {
        Budget { start: Instant::now(), limit: None, step_limit: None, steps: 0, skipped: Vec::new() }
    }

    /// Also stop after `steps` calls to [`Budget::step`]. Deterministic, so tests use it.
    pub fn with_steps(mut self, steps: u64) -> Budget {
        self.step_limit = Some(steps);
        self
    }

    /// Count one unit of work. Returns `true` while the budget still has room.
    #[inline]
    pub fn step(&mut self) -> bool {
        self.steps += 1;
        !self.exhausted()
    }

    /// `Ok` while there is room, otherwise the reason it ran out.
    pub fn check(&self) -> Result<(), Exhausted> {
        if self.exhausted() {
            Err(Exhausted { elapsed: self.elapsed(), limit: self.limit, steps: self.steps, step_limit: self.step_limit })
        } else {
            Ok(())
        }
    }

    /// True once either limit is reached.
    pub fn exhausted(&self) -> bool {
        if let Some(sl) = self.step_limit
            && self.steps >= sl
        {
            return true;
        }
        match self.limit {
            Some(l) => self.start.elapsed() >= l,
            None => false,
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    /// Time left, or `None` for no time limit.
    pub fn remaining(&self) -> Option<Duration> {
        self.limit.map(|l| l.saturating_sub(self.start.elapsed()))
    }

    pub fn limit(&self) -> Option<Duration> {
        self.limit
    }

    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// Record something the solver did not do (for the digest), e.g. "refinement near the hook
    /// root: budget ran out after 2 s".
    pub fn skip(&mut self, note: impl Into<String>) {
        self.skipped.push(note.into());
    }

    pub fn skipped(&self) -> &[String] {
        &self.skipped
    }

    /// Take the skipped notes out (when a result is handed over).
    pub fn take_skipped(&mut self) -> Vec<String> {
        std::mem::take(&mut self.skipped)
    }

    /// A child budget for one stage: `fraction` of the time that is left (and of the steps
    /// left), starting now. Merge its notes back with [`Budget::absorb`].
    pub fn split(&self, fraction: f64) -> Budget {
        let f = fraction.clamp(0.0, 1.0);
        Budget {
            start: Instant::now(),
            limit: self.remaining().map(|r| r.mul_f64(f)),
            step_limit: self.step_limit.map(|sl| (sl.saturating_sub(self.steps) as f64 * f).floor() as u64),
            steps: 0,
            skipped: Vec::new(),
        }
    }

    /// Fold a child budget's steps and skipped notes back into this one.
    pub fn absorb(&mut self, child: Budget) {
        self.steps += child.steps;
        self.skipped.extend(child.skipped);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_limit_is_exact() {
        let mut b = Budget::unlimited().with_steps(3);
        assert!(b.step());
        assert!(b.step());
        assert!(!b.step());
        assert!(b.exhausted());
        let e = b.check().unwrap_err();
        assert_eq!(e.steps, 3);
        assert!(e.to_string().contains("step budget of 3"));
    }

    #[test]
    fn time_limit_runs_out() {
        let b = Budget::new(Duration::ZERO);
        assert!(b.exhausted());
        assert!(b.check().unwrap_err().to_string().contains("time budget"));
        let u = Budget::unlimited();
        assert!(!u.exhausted());
        assert_eq!(u.remaining(), None);
    }

    #[test]
    fn skips_and_split() {
        let mut b = Budget::millis(10_000).with_steps(100);
        for _ in 0..40 {
            b.step();
        }
        let mut c = b.split(0.5);
        assert_eq!(c.step_limit, Some(30));
        assert!(c.remaining().unwrap() <= Duration::from_millis(5_000));
        c.step();
        c.skip("fine pass");
        b.absorb(c);
        assert_eq!(b.steps(), 41);
        assert_eq!(b.skipped(), &["fine pass".to_string()]);
        assert_eq!(b.take_skipped().len(), 1);
        assert!(b.skipped().is_empty());
    }
}
