//! Time and step budgets shared by every solver.
//!
//! A solver takes a `&mut Budget`, calls [`Budget::step`] (or [`Budget::check`]) in its loops,
//! and stops when the budget runs out. Anything it leaves undone goes in with
//! [`Budget::skip`], so the digest can say what was skipped instead of running past the budget
//! silently. The API is deliberately small and stable: `new`, `unlimited`, `with_steps`,
//! `step`, `check`, `exhausted`, `elapsed`, `remaining`, `skip`, `skipped`, `split`.

use std::fmt;
use std::time::{Duration, Instant};

/// Bytes that solves under way have asked for and may not have yet ([`Room`]).
static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Room in memory for one large piece of work, until this is dropped.
pub(crate) struct Room(u64);

impl Room {
    /// `None`: this process may not have so much more, and would be ended for asking. (While other
    /// work has room that it will give back, this waits for it, two minutes at the most.)
    pub(crate) fn of(bytes: u64) -> Option<Room> {
        use std::sync::atomic::Ordering::Relaxed;
        let start = Instant::now();
        loop {
            let before = ASKED.fetch_add(bytes, Relaxed);
            let room = Room(bytes);
            let left = memory_left(bytes);
            if left.is_none_or(|left| before + bytes <= left) {
                return Some(room);
            }
            drop(room);
            if before == 0 || left.is_some_and(|left| bytes > left + before) || start.elapsed() > Duration::from_secs(120) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        ASKED.fetch_sub(self.0, std::sync::atomic::Ordering::Relaxed);
    }
}

/// How much more memory this process may have: what it is limited to (an agent's shell gives each
/// command so much, and a process that asks for more is ended with all it knew), and what the
/// computer has left, less a part of it for everything else that runs there.
/// (For little, not what the computer has left: that moves with whatever else runs, and the way around
/// what there is no room for refines another mesh. The same figures, but by a few percent at a corner.)
fn memory_left(bytes: u64) -> Option<u64> {
    const LITTLE: u64 = 1 << 30;
    // (Linux alone tells it so; elsewhere nothing here limits it.)
    let kb = |text: &str, line: &str| text.lines().find_map(|l| l.strip_prefix(line))?.split_whitespace().next()?.parse::<u64>().ok();
    let own = || {
        let most = kb(&std::fs::read_to_string("/proc/self/limits").ok()?, "Max address space")?;
        Some(most.saturating_sub(1024 * kb(&std::fs::read_to_string("/proc/self/status").ok()?, "VmSize:")?))
    };
    let all = || {
        let m = std::fs::read_to_string("/proc/meminfo").ok()?;
        Some(1024 * kb(&m, "MemAvailable:")?.saturating_sub(kb(&m, "MemTotal:")? / 8))
    };
    // (A container or a service may have been given less than the computer has.)
    let group = || {
        let of = std::fs::read_to_string("/proc/self/cgroup").ok()?;
        let mut dir = std::path::PathBuf::from("/sys/fs/cgroup").join(of.lines().find_map(|l| l.strip_prefix("0::/"))?);
        let mut least: Option<u64> = None;
        loop {
            let n = |f: &str| std::fs::read_to_string(dir.join(f)).ok()?.trim().parse::<u64>().ok();
            // (What it holds of files read is given back when asked for.)
            let files = || std::fs::read_to_string(dir.join("memory.stat")).ok()?.lines().find_map(|l| l.strip_prefix("inactive_file "))?.parse::<u64>().ok();
            if let (Some(most), Some(now)) = (n("memory.max"), n("memory.current")) {
                let left = (most - most / 8).saturating_sub(now.saturating_sub(files().unwrap_or(0)));
                least = Some(least.map_or(left, |l| l.min(left)));
            }
            if !dir.pop() || dir.as_os_str().len() <= "/sys/fs/cgroup".len() {
                return least;
            }
        }
    };
    own().into_iter().chain(all().filter(|_| bytes > LITTLE)).chain(group()).min()
}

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
    fn not_busy_is_said_only_when_it_was_measured() {
        let s = Duration::from_secs;
        let u = |cpu, waited, load| CpuUse { wall: s(4), cpu, waited, load }.busy();
        assert_eq!(u(None, None, None), None);
        assert_eq!(u(Some(s(8)), None, None), None);
        assert_eq!(u(Some(s(1)), None, None), Some(true));
        assert_eq!(u(Some(s(4)), Some(s(0)), None), Some(false));
        assert_eq!(u(Some(s(4)), Some(s(2)), None), Some(true));
        assert_eq!(u(Some(s(4)), None, Some((2.0, 8))), Some(false));
        assert_eq!(u(Some(s(4)), None, Some((20.0, 8))), Some(true));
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

/// How much of the processor a run got: its wall time, the processor time the process used
/// in it, and how long the calling thread sat ready but waiting for a core. Says whether a
/// run that ran out of time did so because the machine was busy or because it was too large
/// for its budget. (macOS does not say how long a thread waited, and Windows neither that nor
/// the load.)
#[derive(Clone, Copy, Debug)]
pub struct CpuClock {
    wall: Instant,
    cpu: Option<Duration>,
    waited: Option<Duration>,
}

/// What [`CpuClock::used`] measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CpuUse {
    pub wall: Duration,
    pub cpu: Option<Duration>,
    pub waited: Option<Duration>,
    /// The machine's load (runnable threads, averaged over the last minute) and its cores.
    pub load: Option<(f64, usize)>,
}

#[cfg(target_os = "linux")]
fn machine_load() -> Option<(f64, usize)> {
    let s = std::fs::read_to_string("/proc/loadavg").ok()?;
    let l: f64 = s.split_whitespace().next()?.parse().ok()?;
    Some((l, std::thread::available_parallelism().ok()?.get()))
}

#[cfg(target_os = "linux")]
fn proc_cpu() -> Option<Duration> {
    let s = std::fs::read_to_string("/proc/self/stat").ok()?;
    // After the command name (which may hold spaces): state is field 3, utime 14, stime 15.
    let rest = &s[s.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    let ticks: u64 = f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
    // USER_HZ is 100 on every Linux ABI.
    Some(Duration::from_millis(ticks * 10))
}

#[cfg(target_os = "macos")]
fn machine_load() -> Option<(f64, usize)> {
    let mut l = [0f64; 1];
    // SAFETY: writes one number into memory we own.
    let got = unsafe { libc::getloadavg(l.as_mut_ptr(), 1) };
    Some((l[0], std::thread::available_parallelism().ok()?.get())).filter(|_| got == 1)
}

#[cfg(target_os = "macos")]
fn proc_cpu() -> Option<Duration> {
    // SAFETY: a struct of plain numbers, written by the call.
    let r = unsafe {
        let mut r: libc::rusage = std::mem::zeroed();
        (libc::getrusage(libc::RUSAGE_SELF, &mut r) == 0).then_some(r)?
    };
    let d = |t: libc::timeval| Duration::from_micros(t.tv_sec as u64 * 1_000_000 + t.tv_usec as u64);
    Some(d(r.ru_utime) + d(r.ru_stime))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn machine_load() -> Option<(f64, usize)> {
    None
}

#[cfg(windows)]
fn proc_cpu() -> Option<Duration> {
    use windows_sys::Win32::{Foundation::FILETIME, System::Threading::{GetCurrentProcess, GetProcessTimes}};
    let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
    let [born, ended, system, user] = &mut t;
    // SAFETY: writes four times into memory we own.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), born, ended, system, user) } != 0;
    // In units of 100 ns.
    let d = |t: &FILETIME| Duration::from_nanos(((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) * 100);
    ok.then(|| d(&t[2]) + d(&t[3]))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn proc_cpu() -> Option<Duration> {
    None
}

/// The processor time this process has used, on all its threads.
pub fn processor_used() -> Option<Duration> {
    proc_cpu()
}

fn thread_waited() -> Option<Duration> {
    let s = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    Some(Duration::from_nanos(s.split_whitespace().nth(1)?.parse().ok()?))
}

impl CpuClock {
    pub fn start() -> CpuClock {
        CpuClock { wall: Instant::now(), cpu: proc_cpu(), waited: thread_waited() }
    }

    pub fn used(&self) -> CpuUse {
        CpuUse {
            wall: self.wall.elapsed(),
            cpu: self.cpu.and_then(|c0| proc_cpu().map(|c| c.saturating_sub(c0))),
            waited: self.waited.and_then(|w0| thread_waited().map(|w| w.saturating_sub(w0))),
            load: machine_load(),
        }
    }
}

impl CpuUse {
    /// Starved of the processor: the process got well under one core over the run, its thread
    /// waited a third of the run for a core, or the machine had a quarter more runnable
    /// threads than cores. "No" only where a wait or the load was measured: processor time
    /// alone (Windows) shows a run that got little of it, not one that shared its cores.
    pub fn busy(&self) -> Option<bool> {
        let w = self.wall.as_secs_f64();
        let starved = self.cpu.map(|c| c.as_secs_f64() < 0.5 * w);
        let queued = self.waited.map(|q| q.as_secs_f64() > 0.3 * w);
        let loaded = self.load.map(|(l, n)| l > 1.25 * n as f64);
        match (starved, queued, loaded) {
            (Some(true), _, _) | (_, Some(true), _) | (_, _, Some(true)) => Some(true),
            (_, None, None) => None,
            _ => Some(false),
        }
    }

    /// The figures, for a message: "1.3 s of processor time in 3.1 s, 1.2 s of it waiting for a core".
    pub fn text(&self) -> String {
        let s = |d: Duration| format!("{:.1} s", d.as_secs_f64());
        let mut t = match self.cpu {
            Some(c) => format!("{} of processor time in {}", s(c), s(self.wall)),
            None => format!("{} of wall time", s(self.wall)),
        };
        if let Some(q) = self.waited.filter(|q| q.as_secs_f64() > 0.05) {
            t += &format!(", {} of it waiting for a core", s(q));
        }
        if let Some((l, n)) = self.load {
            t += &format!(", the machine's load {l:.0} on {n} cores");
        }
        t
    }
}
