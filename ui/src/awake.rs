//! Keeping the computer from going to sleep (Settings › General › Keep awake). Only sleep: the
//! screen still turns off, and closing the lid still does what it always does.
//!
//! - Linux: a `systemd-inhibit` lock, held by a process that ends with this one.
//! - macOS: `caffeinate`, which does the same.
//! - Windows: the thread's execution state.

#[cfg(not(windows))]
use std::process::{Child, Command, Stdio};

#[derive(Default)]
pub struct Awake {
    #[cfg(not(windows))]
    held: Option<Child>,
    on: bool,
}

impl Awake {
    /// Hold the computer awake, or let go. Called every frame; an error is said once.
    pub fn set(&mut self, on: bool) -> Result<(), String> {
        #[cfg(not(windows))]
        if self.on && on && self.held.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
            self.held = None;
            return Err("Couldn't keep the computer awake: this system refused.".into());
        }
        if on == self.on {
            return Ok(());
        }
        self.on = on;
        self.hold(on)
    }

    #[cfg(not(windows))]
    fn hold(&mut self, on: bool) -> Result<(), String> {
        if let Some(mut c) = self.held.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if on {
            let c = command(std::process::id()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            self.held = Some(c.map_err(|e| format!("Couldn't keep the computer awake: {e}"))?);
        }
        Ok(())
    }

    #[cfg(windows)]
    fn hold(&mut self, on: bool) -> Result<(), String> {
        use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
        // SAFETY: only sets a flag of this (the window's) thread.
        let was = unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
        if was == 0 { Err("Couldn't keep the computer awake: Windows refused.".into()) } else { Ok(()) }
    }
}

#[cfg(not(windows))]
impl Drop for Awake {
    fn drop(&mut self) {
        let _ = self.hold(false);
    }
}

#[cfg(target_os = "macos")]
fn command(pid: u32) -> Command {
    let mut c = Command::new("caffeinate");
    c.args(["-i", "-w", &pid.to_string()]);
    c
}

/// (`exec`, so that ending it ends the lock: `systemd-inhibit` holds it while what it runs does,
/// and that ends by itself with this process, however this one goes.)
#[cfg(all(unix, not(target_os = "macos")))]
fn command(pid: u32) -> Command {
    let mut c = Command::new("systemd-inhibit");
    c.args(["--what=sleep:idle", "--who=Ploceus", "--why=An agent is working", "--mode=block", "tail", &format!("--pid={pid}"), "-f", "/dev/null"]);
    c
}
