//! The app's side of the research browser: starts `ploceus-browser` when the
//! agent or the Browser tab first needs it, talks to it (see
//! `browser/src/proto.rs`), keeps its latest page state and frame, and stops it
//! again when nobody has used it for a while, to give the memory back. Its
//! profile is on disk, so cookies and sign-ins survive the stop.
//!
//! Safe to use from any thread: the UI draws from it, the agent's tools block
//! on it from their own thread.

use crate::browser_proto::{self as proto, Cmd, Event, PageState};
use crate::browser_setup;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

/// Stop the browser after this long with nobody using it.
const IDLE_STOP: Duration = Duration::from_secs(10 * 60);

/// `PLOCEUS_BROWSER_IDLE_S` shortens the idle stop, for testing.
fn idle_stop() -> Duration {
    std::env::var("PLOCEUS_BROWSER_IDLE_S").ok().and_then(|v| v.parse().ok()).map(Duration::from_secs_f64).unwrap_or(IDLE_STOP)
}
/// The agent counts as looking at the page for this long after its last call.
const AGENT_ACTIVE: Duration = Duration::from_secs(60);

#[allow(dead_code)]
pub enum Reply {
    Eval(Result<String, String>),
    Fetch { ok: bool, status: i32, mime: String, bytes: u64, error: String },
}

/// A frame from the browser, RGBA.
#[allow(dead_code)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub scale: f32,
    pub seq: u64,
    pub rgba: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<PageState>,
    cursor: Mutex<String>,
    frame: Mutex<Option<Arc<Frame>>>,
    frame_seq: AtomicU64,
    replies: Mutex<HashMap<u64, mpsc::Sender<Reply>>>,
    ready: Mutex<bool>,
    ready_cv: Condvar,
    alive: AtomicBool,
    ctx: Mutex<Option<egui::Context>>,
    /// Why the last start failed, or the browser died.
    error: Mutex<Option<String>>,
    /// What the browser itself said was wrong as it started.
    problem: Mutex<Option<String>>,
}

impl Shared {
    fn repaint(&self) {
        if let Some(ctx) = self.ctx.lock().unwrap().as_ref() {
            ctx.request_repaint();
        }
    }
}

struct Process {
    child: Child,
    stdin: ChildStdin,
    shared: Arc<Shared>,
}

pub struct Engine {
    proc: Mutex<Option<Process>>,
    shared: Mutex<Arc<Shared>>,
    next_id: AtomicU64,
    /// The view size the page is laid out for (points) and the pixel scale.
    view: Mutex<(u32, u32, f32)>,
    adblock: AtomicBool,
    last_panel: Mutex<Option<Instant>>,
    last_agent: Mutex<Option<Instant>>,
    visible: AtomicBool,
    /// The page to come back to after an idle stop.
    resume_url: Mutex<String>,
}

pub fn engine() -> &'static Engine {
    static E: OnceLock<Engine> = OnceLock::new();
    E.get_or_init(|| {
        std::thread::Builder::new().name("browser-keeper".into()).spawn(keeper).ok();
        Engine {
            proc: Mutex::new(None),
            shared: Mutex::new(Arc::new(Shared::default())),
            next_id: AtomicU64::new(1),
            view: Mutex::new((1280, 860, 1.0)),
            adblock: AtomicBool::new(true),
            last_panel: Mutex::new(None),
            last_agent: Mutex::new(None),
            visible: AtomicBool::new(false),
            resume_url: Mutex::new(String::new()),
        }
    })
}

/// Shows or hides the page as people look away, and stops the browser when
/// it has sat unused.
fn keeper() {
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let e = engine();
        if !e.running() {
            continue;
        }
        let since = |m: &Mutex<Option<Instant>>| m.lock().unwrap().map(|t| t.elapsed());
        let panel = since(&e.last_panel);
        let agent = since(&e.last_agent);
        let visible = panel.is_some_and(|d| d < Duration::from_millis(1500)) || agent.is_some_and(|d| d < AGENT_ACTIVE);
        if e.visible.swap(visible, Ordering::Relaxed) != visible {
            e.send(Cmd::Show { visible });
        }
        let idle = [panel, agent].into_iter().flatten().min().is_none_or(|d| d > idle_stop());
        if idle {
            let url = e.state().url;
            if url.starts_with("http") {
                *e.resume_url.lock().unwrap() = url;
            }
            e.stop();
        }
    }
}

impl Engine {
    pub fn set_context(&self, ctx: &egui::Context) {
        *self.shared().ctx.lock().unwrap() = Some(ctx.clone());
    }

    fn shared(&self) -> Arc<Shared> {
        self.shared.lock().unwrap().clone()
    }

    pub fn running(&self) -> bool {
        self.proc.lock().unwrap().is_some() && self.shared().alive.load(Ordering::Relaxed)
    }

    pub fn ready(&self) -> bool {
        self.running() && *self.shared().ready.lock().unwrap()
    }

    /// Why the browser could not start, or why it stopped unexpectedly.
    pub fn error(&self) -> Option<String> {
        self.shared().error.lock().unwrap().clone()
    }

    pub fn state(&self) -> PageState {
        self.shared().state.lock().unwrap().clone()
    }

    pub fn cursor(&self) -> String {
        self.shared().cursor.lock().unwrap().clone()
    }

    pub fn frame(&self) -> Option<Arc<Frame>> {
        self.shared().frame.lock().unwrap().clone()
    }

    pub fn frame_seq(&self) -> u64 {
        self.shared().frame_seq.load(Ordering::Relaxed)
    }

    /// The page the browser was on before an idle stop.
    pub fn resume_url(&self) -> String {
        self.resume_url.lock().unwrap().clone()
    }

    pub fn touch_panel(&self) {
        *self.last_panel.lock().unwrap() = Some(Instant::now());
    }

    /// The agent has used the browser this run.
    pub fn agent_used(&self) -> bool {
        self.last_agent.lock().unwrap().is_some()
    }

    pub fn touch_agent(&self) {
        *self.last_agent.lock().unwrap() = Some(Instant::now());
        if !self.visible.swap(true, Ordering::Relaxed) {
            self.send(Cmd::Show { visible: true });
        }
    }

    /// Start the browser if it is not running. Does not wait for it.
    pub fn start(&self) -> Result<(), String> {
        let mut slot = self.proc.lock().unwrap();
        if slot.is_some() && self.shared().alive.load(Ordering::Relaxed) {
            return Ok(());
        }
        if let Some(mut old) = slot.take() {
            let _ = old.child.kill();
            let _ = old.child.wait();
        }
        // Starting counts as a use, so the idle stop counts from here.
        *self.last_agent.lock().unwrap() = Some(Instant::now());
        let exe = browser_setup::browser_exe()?;
        let shared = Arc::new(Shared { ctx: Mutex::new(self.shared().ctx.lock().unwrap().clone()), ..Default::default() });
        let (w, h, scale) = *self.view.lock().unwrap();
        let mut cmd = Command::new(&exe);
        cmd.env(proto::ENV_PROFILE, browser_setup::profile_dir())
            .env(proto::ENV_LISTS, browser_setup::lists_dir())
            .env(proto::ENV_SIZE, format!("{w},{h},{scale}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(if cfg!(target_os = "linux") { Stdio::piped() } else { Stdio::null() });
        #[cfg(target_os = "linux")]
        cmd.env("LD_LIBRARY_PATH", browser_setup::libraries());
        if let Some(dir) = exe.parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| {
            let msg = format!("Could not start the browser: {e}");
            *self.shared().error.lock().unwrap() = Some(msg.clone());
            msg
        })?;
        let stdin = child.stdin.take().ok_or("no pipe to the browser")?;
        let stdout = child.stdout.take().ok_or("no pipe from the browser")?;
        shared.alive.store(true, Ordering::SeqCst);
        *self.shared.lock().unwrap() = shared.clone();
        if let Some(stderr) = child.stderr.take() {
            let shared = shared.clone();
            let read = move || {
                for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                    if let Some(p) = start_problem(&String::from_utf8_lossy(&line)) {
                        *shared.problem.lock().unwrap() = Some(p);
                    }
                }
            };
            std::thread::Builder::new().name("browser-stderr".into()).spawn(read).map_err(|e| e.to_string())?;
        }
        let reader_shared = shared.clone();
        std::thread::Builder::new().name("browser-events".into()).spawn(move || read_events(stdout, reader_shared)).map_err(|e| e.to_string())?;
        *slot = Some(Process { child, stdin, shared });
        drop(slot);
        self.visible.store(true, Ordering::Relaxed);
        if !self.adblock.load(Ordering::Relaxed) {
            self.send(Cmd::Adblock { on: false });
        }
        Ok(())
    }

    /// Start the browser if needed and wait until it can take commands.
    pub fn start_and_wait(&self, timeout: Duration) -> Result<(), String> {
        self.start()?;
        let shared = self.shared();
        let ready = shared.ready.lock().unwrap();
        let (ready, _) = shared.ready_cv.wait_timeout_while(ready, timeout, |r| !*r && shared.alive.load(Ordering::Relaxed)).unwrap();
        if *ready {
            Ok(())
        } else {
            Err(self.error().unwrap_or_else(|| "The browser did not start in time.".into()))
        }
    }

    pub fn stop(&self) {
        let Some(mut p) = self.proc.lock().unwrap().take() else { return };
        let _ = writeln!(p.stdin, "{}", serde_json::to_string(&Cmd::Quit).unwrap());
        let _ = p.stdin.flush();
        drop(p.stdin);
        p.shared.alive.store(false, Ordering::SeqCst);
        // Give Chromium a moment to close its profile cleanly, off this thread.
        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until {
                if let Ok(Some(_)) = p.child.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = p.child.kill();
            let _ = p.child.wait();
        });
        self.shared().repaint();
    }

    /// Send a command. Dropped if the browser is not running.
    pub fn send(&self, cmd: Cmd) {
        let mut slot = self.proc.lock().unwrap();
        let Some(p) = slot.as_mut() else { return };
        let line = serde_json::to_string(&cmd).unwrap();
        if writeln!(p.stdin, "{line}").and_then(|_| p.stdin.flush()).is_err() {
            p.shared.alive.store(false, Ordering::SeqCst);
        }
    }

    pub fn open(&self, url: &str) -> Result<(), String> {
        self.start()?;
        self.send(Cmd::Open { url: url.to_string() });
        Ok(())
    }

    /// The view the page is laid out for. Sent only when it changes.
    pub fn resize(&self, w: u32, h: u32, scale: f32) {
        let mut v = self.view.lock().unwrap();
        if *v == (w, h, scale) {
            return;
        }
        *v = (w, h, scale);
        drop(v);
        self.send(Cmd::Resize { w, h, scale });
    }

    pub fn set_adblock(&self, on: bool) {
        self.adblock.store(on, Ordering::Relaxed);
        self.send(Cmd::Adblock { on });
        self.shared().state.lock().unwrap().adblock = on;
    }

    pub fn adblock(&self) -> bool {
        self.adblock.load(Ordering::Relaxed)
    }

    fn request(&self, make: impl FnOnce(u64) -> Cmd, timeout: Duration) -> Result<Reply, String> {
        if !self.ready() {
            return Err("The browser is not running.".into());
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        let shared = self.shared();
        shared.replies.lock().unwrap().insert(id, tx);
        self.send(make(id));
        let out = rx.recv_timeout(timeout).map_err(|_| "The page did not answer in time.".to_string());
        shared.replies.lock().unwrap().remove(&id);
        out
    }

    /// Evaluate a JavaScript expression in the page; its value as JSON.
    pub fn eval(&self, code: &str, timeout: Duration) -> Result<String, String> {
        match self.request(|id| Cmd::Eval { id, code: code.to_string() }, timeout)? {
            Reply::Eval(r) => r,
            Reply::Fetch { .. } => Err("unexpected reply".into()),
        }
    }

    /// Download with the browser's cookies and network stack.
    pub fn fetch(&self, url: &str, referer: &str, path: &std::path::Path, max: u64, timeout: Duration) -> Result<(String, u64), String> {
        let reply = self.request(|id| Cmd::Fetch { id, url: url.into(), referer: referer.into(), path: path.to_string_lossy().into_owned(), max }, timeout)?;
        match reply {
            Reply::Fetch { ok: true, mime, bytes, .. } => Ok((mime, bytes)),
            Reply::Fetch { error, .. } => Err(error),
            Reply::Eval(_) => Err("unexpected reply".into()),
        }
    }
}

/// What a line the browser printed says is wrong with this computer's setup (Linux).
fn start_problem(line: &str) -> Option<String> {
    if let Some((_, rest)) = line.split_once("error while loading shared libraries: ") {
        let lib = rest.split(':').next().unwrap_or(rest);
        return Some(format!("The browser needs {lib}, which is not installed on this computer."));
    }
    line.contains("No usable sandbox").then(|| "This system does not let the browser start its sandbox. Installing Ploceus from the .deb package allows it.".into())
}

fn read_events(stdout: std::process::ChildStdout, shared: Arc<Shared>) {
    let mut frames = FrameReader::default();
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        let Ok(ev) = serde_json::from_str::<Event>(&line) else { continue };
        match ev {
            Event::Ready { .. } => {
                *shared.ready.lock().unwrap() = true;
                *shared.error.lock().unwrap() = None;
                shared.ready_cv.notify_all();
                shared.repaint();
            }
            Event::State(s) => {
                *shared.state.lock().unwrap() = s;
                shared.repaint();
            }
            Event::Frame { path, seq } => {
                if let Some(f) = frames.read(&path, seq) {
                    *shared.frame.lock().unwrap() = Some(Arc::new(f));
                    shared.frame_seq.fetch_add(1, Ordering::Relaxed);
                    shared.repaint();
                }
            }
            Event::Cursor { kind } => *shared.cursor.lock().unwrap() = kind,
            Event::Eval { id, ok, value } => {
                if let Some(tx) = shared.replies.lock().unwrap().remove(&id) {
                    let _ = tx.send(Reply::Eval(if ok { Ok(value) } else { Err(value) }));
                }
            }
            Event::Fetch { id, ok, status, mime, bytes, error } => {
                if let Some(tx) = shared.replies.lock().unwrap().remove(&id) {
                    let _ = tx.send(Reply::Fetch { ok, status, mime, bytes, error });
                }
            }
            Event::Log { msg } => eprintln!("[browser] {msg}"),
        }
    }
    // The browser is gone: stopped, or crashed.
    let was_alive = shared.alive.swap(false, Ordering::SeqCst);
    if was_alive {
        if !*shared.ready.lock().unwrap() {
            std::thread::sleep(Duration::from_millis(200)); // its last words come on another pipe
        }
        let why = shared.problem.lock().unwrap().take();
        *shared.error.lock().unwrap() = Some(why.unwrap_or_else(|| "The browser stopped unexpectedly.".into()));
    }
    *shared.ready.lock().unwrap() = false;
    shared.ready_cv.notify_all();
    shared.replies.lock().unwrap().clear();
    shared.state.lock().unwrap().loading = false;
    shared.repaint();
}

/// Copies frames out of the browser's shared memory file.
#[derive(Default)]
struct FrameReader {
    map: Option<(String, memmap2::Mmap)>,
    last: u64,
}

impl FrameReader {
    fn read(&mut self, path: &str, seq: u64) -> Option<Frame> {
        if self.map.as_ref().is_none_or(|m| m.0 != path) {
            let file = std::fs::File::open(path).ok()?;
            let map = unsafe { memmap2::Mmap::map(&file).ok()? };
            self.map = Some((path.to_string(), map));
            self.last = 0;
        }
        let map = &self.map.as_ref()?.1;
        if map.len() < proto::FRAME_HEADER || seq <= self.last {
            return None;
        }
        let counter = unsafe { &*(map.as_ptr() as *const std::sync::atomic::AtomicU64) };
        let before = counter.load(Ordering::Acquire);
        if before % 2 == 1 {
            return None; // mid-write: the next event brings it
        }
        let w = u32::from_le_bytes(map[8..12].try_into().ok()?) as usize;
        let h = u32::from_le_bytes(map[12..16].try_into().ok()?) as usize;
        let scale = f32::from_le_bytes(map[16..20].try_into().ok()?);
        let n = w * h * 4;
        if w == 0 || h == 0 || map.len() < proto::FRAME_HEADER + n {
            return None;
        }
        let mut rgba = map[proto::FRAME_HEADER..proto::FRAME_HEADER + n].to_vec();
        if counter.load(Ordering::Acquire) != before {
            return None;
        }
        for px in rgba.chunks_exact_mut(4) {
            px.swap(0, 2); // BGRA -> RGBA
        }
        self.last = before;
        Some(Frame { w, h, scale, seq: before, rgba })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_that_cannot_start_says_what_is_missing() {
        let said = "/opt/ploceus/ploceus-browser: error while loading shared libraries: libnss3.so: cannot open shared object file: No such file or directory";
        assert_eq!(start_problem(said).as_deref(), Some("The browser needs libnss3.so, which is not installed on this computer."));
        assert!(start_problem("[1:1:FATAL:zygote_host_impl_linux.cc(128)] No usable sandbox! If you are running on Ubuntu 23.10+").is_some());
        assert_eq!(start_problem("[1:1:WARNING:x.cc(1)] something else"), None);
    }
}
