//! The test helper package of each crate (`ploceus_<crate>_testmods`):
//! `test_modules!()` puts every integration test file of the crate in its one test binary (see
//! tools/testmods/build.rs), and [`timing`] keeps wall-clock tests honest on a busy machine.
//! See docs/agent-dev.md.

include!(concat!(env!("OUT_DIR"), "/mods.rs"));

pub mod timing {
    //! Wall-clock assertions that hold the same bar in a quiet run and do not fail because
    //! other tests (or other builds) are using the cores.
    //!
    //! All tests of a crate share one process and run in parallel, and agents' builds share
    //! the machine: a test thread can get a fraction of a core while it times something.
    //! [`starved`] measures that fraction directly (a fixed spin, wall time against this
    //! thread's CPU time: 1.0 when the thread has a core to itself), and [`limit`] scales a
    //! limit by it. In a quiet run the factor is 1 and the assertion is exactly the old one.

    use std::time::{Duration, Instant};

    /// This thread's CPU time (`None` where it cannot be read finely enough).
    pub fn thread_cpu() -> Option<Duration> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            #[repr(C)]
            struct Timespec {
                sec: i64,
                nsec: i64,
            }
            unsafe extern "C" {
                fn clock_gettime(clock: i32, ts: *mut Timespec) -> i32;
            }
            const CLOCK_THREAD_CPUTIME_ID: i32 = if cfg!(target_os = "macos") { 16 } else { 3 };
            let mut ts = Timespec { sec: 0, nsec: 0 };
            // SAFETY: the call writes one timespec into memory we own.
            if unsafe { clock_gettime(CLOCK_THREAD_CPUTIME_ID, &mut ts) } == 0 {
                return Some(Duration::new(ts.sec as u64, ts.nsec as u32));
            }
        }
        // Windows gives a thread's time in steps of 16 ms, but its cycles exactly: at the rate
        // of the processor's own steady counter.
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetCurrentThread() -> isize;
                fn QueryThreadCycleTime(thread: isize, cycles: *mut u64) -> i32;
            }
            static PER_SECOND: std::sync::LazyLock<f64> = std::sync::LazyLock::new(|| {
                // SAFETY: reads a counter.
                let (t, c) = (Instant::now(), unsafe { std::arch::x86_64::_rdtsc() });
                std::thread::sleep(Duration::from_millis(20));
                (unsafe { std::arch::x86_64::_rdtsc() } - c) as f64 / t.elapsed().as_secs_f64()
            });
            let mut cycles = 0;
            // SAFETY: writes one number into memory we own.
            if unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) } != 0 {
                return Some(Duration::from_secs_f64(cycles as f64 / *PER_SECOND));
            }
        }
        None
    }

    /// How much slower than a core of its own this thread runs right now: wall time over CPU
    /// time of a short fixed spin (about 2 ms of work), the largest of four spins spread over
    /// ~20 ms (load comes in bursts); 1.0 under 1.05 (timer noise) and where CPU time cannot be
    /// read.
    pub fn starved() -> f64 {
        let mut worst = 1.0f64;
        for i in 0..4 {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(4));
            }
            worst = worst.max(spin());
        }
        // Timer noise on a free core: exactly the quiet limit.
        if worst < 1.05 { 1.0 } else { worst }
    }

    fn spin() -> f64 {
        let (Some(c0), t0) = (thread_cpu(), Instant::now()) else { return 1.0 };
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..2_000_000 {
            x = std::hint::black_box(x.rotate_left(7) ^ x.wrapping_mul(0x2545_f491_4f6c_dd1d));
        }
        std::hint::black_box(x);
        let wall = t0.elapsed().as_secs_f64();
        let cpu = thread_cpu().map_or(wall, |c1| (c1 - c0).as_secs_f64());
        if cpu <= 0.0 { 1.0 } else { (wall / cpu).max(1.0) }
    }

    /// `quiet` (the limit on a machine with a core free for this thread) scaled by how starved
    /// this thread is now, measured before and after `took` was timed (the larger of the two).
    pub fn limit(quiet: Duration, before: f64) -> Duration {
        quiet.mul_f64(before.max(starved()))
    }

    /// A limit in any unit (ms, s) scaled like [`limit`]: `quiet` times the larger of
    /// `before` (from [`starved`] just before the timing) and how starved the thread is now.
    pub fn scale(quiet: f64, before: f64) -> f64 {
        quiet * before.max(starved())
    }

    /// Run `f` up to `n` times and keep the fastest: (its result, its wall time). Use it where
    /// a repeat does the same work (a copy placed again, not a first build that fills a cache).
    pub fn best_of<T>(n: usize, mut f: impl FnMut() -> T) -> (T, Duration) {
        let mut best: Option<(T, Duration)> = None;
        for _ in 0..n.max(1) {
            let t = Instant::now();
            let r = f();
            let took = t.elapsed();
            if best.as_ref().is_none_or(|(_, b)| took < *b) {
                best = Some((r, took));
            }
        }
        best.unwrap()
    }

    /// `f` timed against `quiet`: up to `n` tries (best of them), the limit scaled by
    /// [`starved`]. Ok(result, time) when a try was within the limit; Err(message) otherwise.
    pub fn within<T>(quiet: Duration, n: usize, mut f: impl FnMut() -> T) -> Result<(T, Duration), String> {
        let mut last = None;
        for _ in 0..n.max(1) {
            let before = starved();
            let t = Instant::now();
            let r = f();
            let took = t.elapsed();
            let lim = limit(quiet, before);
            if took <= lim {
                return Ok((r, took));
            }
            last = Some((took, lim));
        }
        let (took, lim) = last.unwrap();
        Err(format!("took {took:?} against {quiet:?} on a free core ({lim:?} with this thread's share of the machine), best of {n}"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_free_core_is_not_starved_and_the_limit_is_kept() {
            let s = starved();
            eprintln!("this thread is starved by {s:.2}x");
            assert!(s >= 1.0 && s.is_finite(), "{s}");
            // Never looser than asked when the thread has its core.
            assert!(limit(Duration::from_millis(10), 1.0) >= Duration::from_millis(10));
            assert!(scale(3000.0, 1.0) >= 3000.0 && scale(3000.0, 2.0) >= 6000.0);
            assert_eq!(best_of(3, || 7).0, 7);
            assert!(within(Duration::from_secs(5), 2, || 1).is_ok());
            let slow = within(Duration::from_nanos(1), 2, || std::thread::sleep(Duration::from_millis(2)));
            assert!(slow.unwrap_err().contains("best of 2"));
        }
    }
}
