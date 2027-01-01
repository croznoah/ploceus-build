//! A command that is about to be stopped says what it knows. An agent's shell limits each call
//! to so much processor time (`RLIMIT_CPU`) and the system ends a process that passes it at
//! once, so a long build used to print nothing at all.
//!
//! While a command runs, a thread looks a few times a second at the time used. Shortly before
//! the limit, or when asked to end (SIGTERM), it prints `ploceus_eval::progress::report` and
//! ends the process with [`STOPPED`]. A command that finishes in time prints what it always did.
//!
//! `ploceus test --time 10m` is such a limit on the clock.
//!
//! Only on Linux and macOS, only for a command this process runs itself (not in the warm helper, nor
//! what the helper does for it), and only where there is a limit (the thread costs a build about
//! 1.5%) or the command is one that can take long: `test`, `sweep`, `optimize`.

/// The exit code of a command stopped before its end, as `timeout` has it.
#[cfg(unix)]
const STOPPED: i32 = 124;

#[cfg(not(unix))]
pub fn watched<R>(_: &[String], f: impl FnOnce() -> R) -> R {
    f()
}

#[cfg(unix)]
pub use here::watched;

#[cfg(unix)]
mod here {
    use super::STOPPED;
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, mpsc};
    use std::time::{Duration, Instant};

    /// Asked to end.
    static ASKED: AtomicBool = AtomicBool::new(false);
    /// Whether the command is over; held by whichever of the two has the last word.
    static OVER: Mutex<bool> = Mutex::new(false);

    /// How often the thread looks.
    const LOOK: Duration = Duration::from_millis(50);
    /// How long before the limit to stop (seconds on the clock at the rate it uses the processor:
    /// several threads use a second of it many times a second), with enough left to tell.
    const TELLING: f64 = 0.7;
    /// How long making the digest may take before the rest is told without it.
    const PATIENCE: Duration = Duration::from_secs(2);

    /// Processor time this process has used, on every thread (seconds).
    fn used() -> f64 {
        // SAFETY: it fills in the struct it is given.
        let r = unsafe {
            let mut r: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut r);
            r
        };
        let s = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 * 1e-6;
        s(r.ru_utime) + s(r.ru_stime)
    }

    /// The processor time this process may use (seconds), if it is limited.
    fn limit() -> Option<f64> {
        // SAFETY: it fills in the struct it is given.
        let r = unsafe {
            let mut r: libc::rlimit = std::mem::zeroed();
            (libc::getrlimit(libc::RLIMIT_CPU, &mut r) == 0).then_some(r)
        }?;
        (r.rlim_cur != libc::RLIM_INFINITY).then_some(r.rlim_cur as f64)
    }

    extern "C" fn asked(_: libc::c_int) {
        ASKED.store(true, Ordering::Relaxed);
    }

    /// Run a command; if it comes to its limit first, print what is known and end the process.
    pub fn watched<R>(args: &[String], f: impl FnOnce() -> R) -> R {
        let name = args.first().map_or("", String::as_str);
        let (limit, tests) = (limit(), name == "test");
        // (What it says is wrong with it is said by the command.)
        let time = args.iter().position(|a| a == "--time").filter(|_| tests).and_then(|i| crate::explore::time(args.get(i + 1)?).ok());
        if limit.is_none() && !matches!(name, "test" | "sweep" | "optimize") {
            return f();
        }
        if limit.is_some() || !tests {
            ploceus_kernel::times::follow();
        }
        if let Some(limit) = limit {
            ploceus_eval::sim::set_processor_limit(limit);
        }
        // SAFETY: the handler only sets a flag.
        unsafe { libc::signal(libc::SIGTERM, asked as extern "C" fn(libc::c_int) as libc::sighandler_t) };
        let args = args.to_vec();
        let start = Instant::now();
        let watch = move || {
            let (mut before, mut rate) = ((Instant::now(), used()), 0.0f64);
            loop {
                std::thread::sleep(LOOK);
                let cpu = used();
                let took = before.0.elapsed().as_secs_f64();
                // How fast it goes: the fastest lately, so a pause does not hide it.
                rate = ((cpu - before.1) / took.max(1e-3)).max(rate * 0.95);
                before = (Instant::now(), cpu);
                let near = limit.filter(|limit| cpu >= limit - (rate * TELLING).max(0.5).min(limit * 0.3));
                let late = time.filter(|t| start.elapsed() >= *t);
                if near.is_none() && late.is_none() && !ASKED.load(Ordering::Relaxed) {
                    continue;
                }
                let secs = |s: f64| format!("{} s", ploceus_lang::units::trim(if s < 10.0 { (s * 10.0).round() / 10.0 } else { s.round() }));
                let clock = secs(start.elapsed().as_secs_f64());
                let why = if let Some(limit) = near {
                    format!("after {} of processor time ({clock} on the clock): the limit here is {}, and every thread counts towards it", secs(cpu), secs(limit))
                } else if late.is_some() {
                    format!("after {clock}, the `--time` it was given")
                } else {
                    format!("from outside after {clock}")
                };
                let over = OVER.lock().unwrap_or_else(|e| e.into_inner());
                if *over {
                    return;
                }
                let (tx, rx) = mpsc::channel();
                let a = args.clone();
                std::thread::spawn(move || tell(&a, &why, &|text| drop(tx.send(text))));
                let mut out = std::io::stdout();
                let until = Instant::now() + PATIENCE;
                while let Ok(text) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
                }
                // SAFETY: the process ends here; the threads still working have nothing to save.
                unsafe { libc::_exit(STOPPED) }
            }
        };
        let _ = std::thread::Builder::new().name("limit".into()).spawn(watch);
        let r = f();
        *OVER.lock().unwrap_or_else(|e| e.into_inner()) = true;
        r
    }

    /// The report, a piece at a time: with the digest so far for a command that builds one design.
    fn tell(args: &[String], why: &str, say: &dyn Fn(String)) {
        if args.first().is_some_and(|c| c == "test") {
            let file = args.get(1).map_or("", String::as_str);
            return say(ploceus_eval::digest::tested_so_far(&ploceus_eval::running::now(), why, file));
        }
        let builds = args.first().is_some_and(|c| matches!(c.as_str(), "build" | "render"));
        let src = args.get(1).filter(|_| builds && !args.iter().any(|a| a == "--json")).and_then(|p| Some((p, std::fs::read_to_string(p).ok()?)));
        match &src {
            Some((path, src)) => {
                let name = std::path::Path::new(path).file_name().map_or(path.to_string(), |n| n.to_string_lossy().into_owned());
                let opts = ploceus_eval::DigestOpts::default();
                let (first, digest) = ploceus_eval::progress::report(why, Some((src, &name, &opts)));
                say(first);
                say(digest());
            }
            None => say(ploceus_eval::progress::report(why, None).0),
        }
    }
}
