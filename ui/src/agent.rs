//! Ploceus's agent: the user's own Claude Code, Codex or Antigravity, run by a sidecar
//! process (`ui/agent/ploceus_agent.py`) that the app talks to in JSON lines over its
//! stdin and stdout. The chat (`chat.rs`) starts one per chat and turns its stream
//! into the transcript.
//!
//! Setup: the SDK lives in a venv of the app's own, made on first use under the
//! app's data folder (`~/.local/share/Ploceus/agent/venv`, `~/Library/Application
//! Support/Ploceus/agent/venv`, `%LOCALAPPDATA%\Ploceus\agent\venv`) from
//! `ui/agent/requirements.txt`, never in the system Python. The CLIs are the ones the
//! user installed (`providers.rs`).
//!
//! Where things are found (each can be overridden for a packaged app):
//! - the sidecar script: `PLOCEUS_AGENT_SCRIPT`, else `agent/ploceus_agent.py` beside the
//!   executable, else this source tree's `ui/agent/`;
//! - the kit (system prompt and skills the agent is tested with): `PLOCEUS_KIT`, else
//!   `kit/` beside the executable, else the source tree's `agent-eval/kit`;
//! - `ploceus` (for the agent's shell): `PLOCEUS_BIN`, else beside the
//!   executable, else the source tree's `target/release/ploceus`, else on PATH;
//! - Python for the venv: `PLOCEUS_PYTHON`, else `python3` (or `python`).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

/// The agent's data folder (`PLOCEUS_AGENT_HOME` overrides it).
pub fn root() -> PathBuf {
    if let Some(p) = std::env::var_os("PLOCEUS_AGENT_HOME") {
        return PathBuf::from(p);
    }
    crate::browser_setup::root().parent().map(|p| p.join("agent")).unwrap_or_else(|| PathBuf::from("agent"))
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf))
}

/// This source tree (ui/..), for development builds.
fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(Path::to_path_buf).unwrap_or_default()
}

fn find(var: &str, beside: &str, dev: PathBuf) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(var) {
        return Some(PathBuf::from(p));
    }
    if let Some(p) = exe_dir().map(|d| d.join(beside)).filter(|p| p.exists()) {
        return Some(p);
    }
    dev.exists().then_some(dev)
}

pub fn script() -> Option<PathBuf> {
    find("PLOCEUS_AGENT_SCRIPT", "agent/ploceus_agent.py", repo().join("ui/agent/ploceus_agent.py"))
}

fn requirements() -> Option<PathBuf> {
    script().map(|s| s.with_file_name("requirements.txt")).filter(|p| p.exists())
}

pub fn kit() -> Option<PathBuf> {
    find("PLOCEUS_KIT", "kit", repo().join("agent-eval/kit"))
}

pub fn ploceus() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ploceus.exe" } else { "ploceus" };
    if let Some(p) = find("PLOCEUS_BIN", exe, repo().join("target/release").join(exe)) {
        return Some(p);
    }
    std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join(exe)).find(|p| p.is_file()))
}

fn venv_python() -> PathBuf {
    let v = root().join("venv");
    if cfg!(windows) { v.join("Scripts").join("python.exe") } else { v.join("bin").join("python") }
}

// ------------------------------------------------------------------ setup

#[derive(Clone, Debug, PartialEq)]
pub enum Setup {
    /// Not set up (or not checked yet).
    Missing,
    Installing(String),
    Failed(String),
    Ready,
}

fn setup_state() -> &'static Mutex<Option<Setup>> {
    static S: OnceLock<Mutex<Option<Setup>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

/// The venv's marker: the requirements it was made from.
fn marker() -> PathBuf {
    root().join("venv").join("ploceus-requirements.txt")
}

fn installed() -> bool {
    let Some(req) = requirements() else { return false };
    venv_python().exists() && std::fs::read(marker()).ok() == std::fs::read(req).ok()
}

pub fn setup() -> Setup {
    let mut s = setup_state().lock().unwrap();
    if s.is_none() {
        *s = Some(if installed() { Setup::Ready } else { Setup::Missing });
    }
    s.clone().unwrap()
}

/// Make the venv and install the SDK in it, on a thread (once; again after a failure).
pub fn ensure_setup(ctx: &egui::Context) {
    {
        let mut s = setup_state().lock().unwrap();
        match s.clone().unwrap_or(Setup::Missing) {
            Setup::Ready | Setup::Installing(_) => return,
            _ => *s = Some(Setup::Installing("Setting up Ploceus's agent".into())),
        }
    }
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("agent-setup".into())
        .spawn(move || {
            let r = install();
            *setup_state().lock().unwrap() = Some(match r {
                Ok(()) => Setup::Ready,
                Err(e) => Setup::Failed(e),
            });
            ctx.request_repaint();
        })
        .expect("spawn agent setup");
}

fn install() -> Result<(), String> {
    let req = requirements().ok_or("Ploceus's agent is missing: its requirements.txt was not found next to ploceus_agent.py.")?;
    let venv = root().join("venv");
    if !venv_python().exists() {
        std::fs::create_dir_all(root()).map_err(|e| format!("Couldn't create {}: {e}", root().display()))?;
        let py = python().ok_or("Ploceus's agent needs Python 3.10 or newer, and none was found. Install Python, or set PLOCEUS_PYTHON.")?;
        run(Command::new(py).args(["-m", "venv"]).arg(&venv), "make the agent's Python environment")?;
    }
    run(
        Command::new(venv_python()).args(["-m", "pip", "install", "--disable-pip-version-check", "-q", "-r"]).arg(&req),
        "set up the agent's Python packages",
    )?;
    std::fs::copy(&req, marker()).map_err(|e| e.to_string())?;
    Ok(())
}

fn python() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PLOCEUS_PYTHON") {
        return Some(PathBuf::from(p));
    }
    ["python3", "python"].iter().map(PathBuf::from).find(|p| {
        Command::new(p)
            .args(["-c", "import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    let o = cmd.stdin(Stdio::null()).output().map_err(|e| format!("Couldn't {what}: {e}"))?;
    if o.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&o.stderr);
    let tail: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).collect();
    Err(format!("Couldn't {what}: {}", tail[tail.len().saturating_sub(3)..].join(" ")))
}

// ------------------------------------------------------------------ the sidecar

/// One sidecar process: lines in, events out.
pub struct Session {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    rx: mpsc::Receiver<Value>,
    gone: bool,
}

/// Where the agent's commands note what they simulate, for the chat to show (`chat/sims.rs`): a
/// folder of this run of the app.
pub fn running() -> &'static Path {
    static DIR: std::sync::LazyLock<PathBuf> = std::sync::LazyLock::new(|| {
        let dir = std::env::var_os("PLOCEUS_RUNNING").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join(format!("ploceus-running-{}", std::process::id())));
        let _ = std::fs::create_dir_all(&dir);
        dir
    });
    &DIR
}

impl Session {
    /// Start the sidecar (the venv must be set up). Errors are for the user.
    pub fn start(ctx: &egui::Context) -> Result<Session, String> {
        let script = script().ok_or("Ploceus's agent is missing: ploceus_agent.py was not found (set PLOCEUS_AGENT_SCRIPT).")?;
        let kit = kit().ok_or("Ploceus's agent is missing its kit (system prompt and skills): set PLOCEUS_KIT to agent-eval/kit.")?;
        let ploceus = ploceus().ok_or("Ploceus's agent needs the `ploceus` program: build it (cargo build --release) or set PLOCEUS_BIN.")?;
        let home = root();
        let log = std::fs::OpenOptions::new().create(true).append(true).open(home.join("sidecar.log")).map(Stdio::from).unwrap_or_else(|_| Stdio::null());
        let mut cmd = Command::new(venv_python());
        if let Some(f) = crate::endpoint::file() {
            cmd.env("PLOCEUS_ENDPOINT", f);
        }
        cmd.env("PLOCEUS_RUNNING", running());
        // The app's own agent tools (browser, pictures): `agent_tools.rs`.
        if let Some(tools) = crate::agent_tools::server() {
            cmd.env("PLOCEUS_TOOLS_URL", &tools.url).env("PLOCEUS_TOOLS_TOKEN", &tools.token);
        }
        let mut child = cmd
            .arg("-u")
            .arg(&script)
            .arg("--ploceus")
            .arg(&ploceus)
            .arg("--kit")
            .arg(&kit)
            .arg("--home")
            .arg(&home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .map_err(|e| format!("Couldn't start Ploceus's agent: {e}"))?;
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("agent-reader".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        if tx.send(v).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }
                ctx.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        Ok(Session { stdin: child.stdin.take(), child: Some(child), rx, gone: false })
    }

    pub fn send(&mut self, v: &Value) -> bool {
        let Some(stdin) = &mut self.stdin else { return false };
        let ok = writeln!(stdin, "{v}").and_then(|_| stdin.flush()).is_ok();
        if !ok {
            self.stdin = None;
        }
        ok
    }

    /// Events since the last poll; the process ending shows as `{"type": "exit"}` once.
    pub fn poll(&mut self) -> Vec<Value> {
        let mut out = vec![];
        loop {
            match self.rx.try_recv() {
                Ok(v) => out.push(v),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if !self.gone {
                        self.gone = true;
                        let code = self.child.as_mut().and_then(|c| c.try_wait().ok().flatten()).and_then(|s| s.code());
                        out.push(serde_json::json!({"type": "exit", "code": code}));
                    }
                    break;
                }
            }
        }
        out
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Ask it to disconnect (which ends the CLI), then make sure it is gone.
        self.send(&serde_json::json!({"type": "quit"}));
        self.stdin = None;
        let Some(mut child) = self.child.take() else { return };
        std::thread::spawn(move || {
            for _ in 0..30 {
                if child.try_wait().ok().flatten().is_some() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

/// A random UUID (v4 layout) for a message, so the agent can say which ones it took in.
pub fn uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut words = [0u64; 2];
    for (i, w) in words.iter_mut().enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        h.write_usize(i);
        *w = h.finish();
    }
    let b: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut b: [u8; 16] = b.try_into().unwrap();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// A new folder for a design that has no file yet: `~/Documents/Ploceus/<date>-<id>`,
/// dated in local time (`PLOCEUS_DESIGNS` overrides the parent).
pub fn new_design_folder() -> PathBuf {
    let base = std::env::var_os("PLOCEUS_DESIGNS").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
        home.join("Documents").join("Ploceus")
    });
    let t = Local::at(unix_now());
    let tag = &uuid()[..6];
    base.join(format!("{:04}-{:02}-{:02}-{tag}", t.year, t.month, t.day))
}

/// Whether a design's folder is a git repository of its own, which what is done to it is
/// committed to. A design Ploceus made gets one here; the user's own folders are left as they are.
pub fn kept_in_git(folder: &Path) -> Result<bool, String> {
    use crate::vcs::{Repo, init, status};
    match status(folder) {
        Repo::Own => Ok(true),
        Repo::None if new_design_folder().parent().is_some_and(|base| folder.starts_with(std::fs::canonicalize(base).unwrap_or(base.into()))) => init(folder, None).map(|_| true).map_err(|e| e.to_string()),
        _ => Ok(false),
    }
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A moment in local time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    /// 0 is Sunday.
    pub weekday: u32,
    /// Days since 1970-01-01 in local time (to compare dates).
    pub days: i64,
}

impl Local {
    #[cfg(unix)]
    pub fn at(unix: i64) -> Local {
        let t = unix as libc::time_t;
        // SAFETY: localtime_r only writes the tm we pass it.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let ok = !unsafe { libc::localtime_r(&t, &mut tm) }.is_null();
        if !ok {
            return Local::utc(unix);
        }
        let offset = tm.tm_gmtoff;
        Local {
            year: tm.tm_year + 1900,
            month: tm.tm_mon as u32 + 1,
            day: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            minute: tm.tm_min as u32,
            weekday: tm.tm_wday as u32,
            days: (unix + offset).div_euclid(86400),
        }
    }

    #[cfg(windows)]
    pub fn at(unix: i64) -> Local {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
        // The offset now, applied to `unix` (close enough for chat timestamps).
        // SAFETY: both only write the SYSTEMTIME we pass.
        let (mut l, mut u): (SYSTEMTIME, SYSTEMTIME) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
        unsafe {
            GetLocalTime(&mut l);
            GetSystemTime(&mut u);
        }
        let secs = |s: &SYSTEMTIME| days_from_civil(s.wYear as i64, s.wMonth as u32, s.wDay as u32) * 86400 + s.wHour as i64 * 3600 + s.wMinute as i64 * 60;
        let offset = ((secs(&l) - secs(&u)) as f64 / 60.0).round() as i64 * 60;
        let mut t = Local::utc(unix + offset);
        t.days = (unix + offset).div_euclid(86400);
        t
    }

    #[cfg(not(any(unix, windows)))]
    pub fn at(unix: i64) -> Local {
        Local::utc(unix)
    }

    fn utc(unix: i64) -> Local {
        let days = unix.div_euclid(86400);
        let secs = unix.rem_euclid(86400);
        let (y, m, d) = civil(days);
        Local { year: y as i32, month: m, day: d, hour: (secs / 3600) as u32, minute: (secs / 60 % 60) as u32, weekday: (days + 4).rem_euclid(7) as u32, days }
    }

    /// "3:58 PM".
    pub fn clock(&self) -> String {
        let h = if self.hour % 12 == 0 { 12 } else { self.hour % 12 };
        format!("{h}:{:02} {}", self.minute, if self.hour < 12 { "AM" } else { "PM" })
    }
}

#[cfg(windows)]
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Days since 1970-01-01 to a (year, month, day) date (Howard Hinnant's algorithm).
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_and_ids() {
        assert_eq!(super::civil(0), (1970, 1, 1));
        assert_eq!(super::civil(20_805), (2026, 12, 18));
        let u = super::Local::utc(1_797_642_000); // 2026-12-19 01:00 UTC, a Saturday
        assert_eq!((u.year, u.month, u.day, u.hour, u.weekday), (2026, 12, 19, 1, 6));
        assert_eq!(super::Local { hour: 0, minute: 5, ..u }.clock(), "12:05 AM");
        let u = super::uuid();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert_ne!(u, super::uuid());
    }
}
