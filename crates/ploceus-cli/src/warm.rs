//! A build kept warm between commands. `ploceus build` is a new process every time, so what the
//! last one worked out (the rebuild cache, `ploceus_eval::cache`) would be lost with it. The
//! first command starts a helper: this same program, in the background, which runs the command
//! and stays, so the next command after an edit works out again only what the edit reaches.
//!
//! The helper is an extra, never needed. A command runs in its own process, as if there were no
//! helper, when there is none and none can be started, when it is busy with another command,
//! when it does not see the same folder, or when it stops half way. What it prints is the same
//! either way.
//!
//! - One helper per program file and settings (`identity`): a newly built `ploceus`, or other
//!   `PLOCEUS_…` variables, never get answers from another's helper.
//! - It listens on a socket in a folder only its user can open.
//! - It ends by itself: after [`IDLE`] without a command, after growing past [`MOST_MEMORY`], or
//!   when the command it is running is interrupted.
//! - `helper` is what the helper does; what it asks of the system is in `sys_unix` (Linux and
//!   macOS) and `sys_windows`. Another system needs a file with the same functions; without one
//!   every command builds by itself.
//! - `PLOCEUS_WARM=off` turns it off; `ploceus warm status | stop` shows or ends those running.

// (Where there is no helper, its settings are read by nothing.)
#![cfg_attr(not(any(target_os = "linux", target_os = "macos", windows)), allow(dead_code))]

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod helper;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[cfg_attr(unix, path = "warm/sys_unix.rs")]
#[cfg_attr(windows, path = "warm/sys_windows.rs")]
mod sys;

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long a helper waits for the next command before it ends.
const IDLE: Duration = Duration::from_secs(15 * 60);
/// A helper holding more memory than this after a command ends (bytes).
const MOST_MEMORY: u64 = 3 << 30;
/// How the helper is started; not a command for people.
pub const SERVE: &str = "__warm";

/// The commands worth a helper: those that build a design.
const COMMANDS: &[&str] = &["build", "render", "probe", "drawing"];

/// Settings a helper can be started with (they are part of its `identity`). With any other
/// `PLOCEUS_…` variable the command runs by itself: those print to the terminal, time or record
/// a run, or turn caches off.
const SETTINGS: &[&str] = &[
    "PLOCEUS_WARM_DIR", "PLOCEUS_SIMULATION", "PLOCEUS_NO_HISTORY", "PLOCEUS_HISTORY_DIR", "PLOCEUS_SIM_CACHE", "PLOCEUS_THREADS", "PLOCEUS_FEATURE_BUDGET_S", "PLOCEUS_FIX_BUDGET_MS", "PLOCEUS_ROUND_BUDGET_S",
];

/// This process is itself one that stays (`ploceus mcp`, a helper): it runs commands itself.
static STAYS: AtomicBool = AtomicBool::new(false);

pub fn stays() {
    STAYS.store(true, Ordering::Relaxed);
}

/// Run a command: in the helper when it can be, else here.
pub fn cli(args: Vec<String>, o: &mut String, ew: &mut String) -> ExitCode {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    if !STAYS.load(Ordering::Relaxed)
        && args.first().is_some_and(|c| COMMANDS.contains(&c.as_str()))
        && let Some((code, out, err)) = helper::ask(&args)
    {
        o.push_str(&out);
        ew.push_str(&err);
        return ExitCode::from(code);
    }
    if !STAYS.load(Ordering::Relaxed) {
        let a = args.clone();
        // (The app shows what the agent's commands simulate.)
        let _telling = std::env::var_os("PLOCEUS_RUNNING").map(|d| ploceus_eval::running::tell(std::path::Path::new(&d)));
        return crate::limit::watched(&a, || crate::cli(args, o, ew));
    }
    crate::cli(args, o, ew)
}

/// `ploceus warm status | stop`.
pub fn command(args: &[String]) -> ExitCode {
    let what = args.first().map_or("status", String::as_str);
    if !matches!(what, "status" | "stop") {
        eprintln!("usage: ploceus warm [status|stop]");
        return ExitCode::from(2);
    }
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    helper::manage(what == "stop");
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    println!("no helper is kept on this system: every command builds by itself");
    ExitCode::SUCCESS
}

/// The helper itself.
pub fn serve(args: &[String]) -> ExitCode {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    if let [socket] = args {
        return helper::serve(std::path::Path::new(socket));
    }
    let _ = args;
    ExitCode::from(2)
}
