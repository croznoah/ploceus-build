//! Setting up the research browser. Chromium is too big to ship inside the app, so
//! it is fetched the first time an agent (or the user, in the Browser tab) needs
//! it, never before: the CEF build `ploceus-browser` was compiled against, from
//! CEF's CDN, checked against a SHA-1 pinned in `browser/src/proto.rs`. It
//! streams: the archive is unpacked while it downloads. The ad block lists come
//! with it, and are refreshed weekly from then on.
//!
//! Where things live (`root`, see [`root`]):
//! - `runtime/<cef version>/`: Chromium and a copy of `ploceus-browser` beside it
//!   (on macOS, a `Ploceus Browser.app` bundle with its helper apps);
//! - `profile/`: the browser's own profile: cookies and cache survive restarts;
//! - `lists/`: EasyList, EasyPrivacy and the compiled blocker.
//!
//! A development build that has Chromium beside the executable (what
//! `cargo build -p ploceus-browser` leaves in target/) uses it and downloads nothing.

use crate::browser_proto as proto;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not checked yet, or nothing installed and not started.
    Missing,
    Installing { done: u64, total: u64, unpacking: bool },
    Failed(String),
    Ready,
}

struct Setup {
    status: Mutex<Status>,
    running: AtomicBool,
    done: AtomicU64,
    total: AtomicU64,
    unpacking: AtomicBool,
    repaint: Mutex<Option<egui::Context>>,
    /// The chats whose agents asked for it, and what the user said there.
    asked: Mutex<HashMap<String, Answer>>,
    /// What the agent of each wanted to look up.
    wanted: Mutex<HashMap<String, String>>,
    /// There is no window to ask in: install without.
    unasked: AtomicBool,
    /// Held while the files are put in place or removed.
    disk: Mutex<()>,
    /// What it takes on disk, once worked out.
    size: Mutex<Option<u64>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Answer {
    Asked,
    /// `owed`: its agent ended its turn for this and is to be told when it is installed.
    Yes { owed: bool },
    /// Not now, until the user's next message there. `told`: the agent knows.
    No { told: bool },
}

/// What a chat shows of the browser.
#[derive(Clone, PartialEq, Debug)]
pub enum Card {
    Ask,
    Installing { done: u64, total: u64 },
    Failed(String),
}

/// What an agent and the Browser tab are told by a build made without `ploceus-browser`.
pub const NOT_INCLUDED: &str = "This build of Ploceus has no research browser.";

fn setup() -> &'static Setup {
    static S: OnceLock<Setup> = OnceLock::new();
    S.get_or_init(|| Setup {
        status: Mutex::new(Status::Missing),
        running: AtomicBool::new(false),
        done: AtomicU64::new(0),
        total: AtomicU64::new(0),
        unpacking: AtomicBool::new(false),
        repaint: Mutex::new(None),
        asked: Mutex::new(HashMap::new()),
        wanted: Mutex::new(HashMap::new()),
        unasked: AtomicBool::new(false),
        disk: Mutex::new(()),
        size: Mutex::new(None),
    })
}

/// The app's data folder for the browser. `PLOCEUS_BROWSER_HOME` overrides it.
pub fn root() -> PathBuf {
    std::env::var_os("PLOCEUS_BROWSER_HOME").map_or_else(|| data().join("browser"), PathBuf::from)
}

/// The app's data folder.
pub fn data() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData/Local"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".local/share"))
    };
    base.join("Ploceus")
}

pub fn profile_dir() -> PathBuf {
    root().join("profile")
}

pub fn lists_dir() -> PathBuf {
    root().join("lists")
}

fn runtime_dir() -> PathBuf {
    root().join("runtime").join(proto::CEF_VERSION.split('+').next().unwrap_or(proto::CEF_VERSION))
}

const MARKER: &str = "ploceus-runtime.json";

#[cfg(target_os = "linux")]
const LIBCEF: &str = "libcef.so";
#[cfg(windows)]
const LIBCEF: &str = "libcef.dll";
#[cfg(target_os = "macos")]
const LIBCEF: &str = "Chromium Embedded Framework.framework";

const EXE: &str = if cfg!(windows) { "ploceus-browser.exe" } else { "ploceus-browser" };

/// The `ploceus-browser` that ships beside the app's executable.
fn shipped_exe() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join(EXE);
    p.is_file().then_some(p)
}

/// Chromium beside the executable: a development build, or a package that
/// carries it. Nothing to download then.
fn beside_exe() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    (!cfg!(target_os = "macos") && dir.join(LIBCEF).exists() && dir.join(EXE).is_file()).then_some(dir)
}

/// The executable to start for the browser, once Chromium is in place. The
/// installed runtime gets a fresh copy of the shipped `ploceus-browser` whenever
/// the app's own copy changed (an app update).
pub fn browser_exe() -> Result<PathBuf, String> {
    if let Some(dir) = beside_exe() {
        // Windows: sandboxed when the launcher can be made here (dev builds).
        #[cfg(windows)]
        if let Some(dll) = shipped_dll()
            && let Ok(exe) = sandbox_launcher(&dll, &dir)
        {
            return Ok(exe);
        }
        return Ok(dir.join(EXE));
    }
    match status() {
        Status::Ready => {}
        Status::Installing { .. } => return Err("The browser is still being installed.".into()),
        _ if !included() => return Err(NOT_INCLUDED.into()),
        _ => return Err("The browser is not installed yet.".into()),
    }
    let shipped = shipped_exe().ok_or("ploceus-browser is missing from the app's folder.")?;
    install_exe(&shipped, &runtime_dir()).map_err(|e| format!("Could not prepare the browser: {e}"))
}

/// Linux: the shipped program runs where it is, and finds Chromium by [`libraries`]. (Ubuntu
/// lets a program make Chromium's sandbox by its path, and the package's is one only root can
/// change: see `linux/apparmor`.)
#[cfg(target_os = "linux")]
fn install_exe(shipped: &Path, _runtime: &Path) -> std::io::Result<PathBuf> {
    Ok(shipped.to_path_buf())
}

/// The folder with Chromium's libraries, for the loader.
#[cfg(target_os = "linux")]
pub fn libraries() -> PathBuf {
    beside_exe().unwrap_or_else(runtime_dir)
}

/// Windows: Chromium's sandbox needs CEF's own launcher. `bootstrap.exe`,
/// renamed `ploceus_browser.exe`, sets the sandbox up and loads
/// `ploceus_browser.dll` (the browser, built as a library) from its folder. If
/// the app shipped no DLL, the plain executable runs unsandboxed.
#[cfg(windows)]
fn install_exe(shipped: &Path, runtime: &Path) -> std::io::Result<PathBuf> {
    if let Some(dll) = shipped_dll()
        && let Ok(exe) = sandbox_launcher(&dll, runtime)
    {
        return Ok(exe);
    }
    let dest = runtime.join(EXE);
    copy_if_changed(shipped, &dest)?;
    Ok(dest)
}

#[cfg(windows)]
const DLL: &str = "ploceus_browser.dll";

/// The browser library beside the app's executable.
#[cfg(windows)]
fn shipped_dll() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join(DLL);
    p.is_file().then_some(p)
}

/// Puts `bootstrap.exe` as `ploceus_browser.exe` beside the DLL in `dir`.
#[cfg(windows)]
fn sandbox_launcher(dll: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let bootstrap = dir.join("bootstrap.exe");
    if !bootstrap.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "bootstrap.exe"));
    }
    if dll.parent() != Some(dir) {
        copy_if_changed(dll, &dir.join(DLL))?;
    }
    let exe = dir.join(DLL.replace(".dll", ".exe"));
    copy_if_changed(&bootstrap, &exe)?;
    Ok(exe)
}

/// macOS: Chromium wants a bundle with helper apps beside the framework, and its sandbox lets
/// them read only that bundle. It is put together here and then signed here: the shipped
/// program's own signature does not cover the bundle, so macOS would call it "damaged".
#[cfg(target_os = "macos")]
fn install_exe(shipped: &Path, runtime: &Path) -> std::io::Result<PathBuf> {
    const NAME: &str = "Ploceus Browser";
    let bundle = runtime.join(format!("{NAME}.app"));
    let app = bundle.join("Contents");
    let frameworks = app.join("Frameworks");
    let main = app.join("MacOS").join(NAME);
    // Which program the bundle was made and signed from; written last.
    let stamp = runtime.join("bundle-of");
    let meta = std::fs::metadata(shipped)?;
    let from = format!("{} {:?}", meta.len(), meta.modified()?);
    if main.is_file() && std::fs::read_to_string(&stamp).is_ok_and(|s| s == from) {
        return Ok(main);
    }
    let _ = std::fs::remove_file(&stamp);
    std::fs::create_dir_all(app.join("MacOS"))?;
    std::fs::create_dir_all(&frameworks)?;
    let fw = frameworks.join(LIBCEF);
    if !fw.exists() {
        std::fs::rename(runtime.join(LIBCEF), &fw)?;
    }
    let plist = |exe: &str, id: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\
<key>CFBundleExecutable</key><string>{exe}</string><key>CFBundleIdentifier</key><string>{id}</string>\
<key>CFBundleName</key><string>{exe}</string><key>CFBundlePackageType</key><string>APPL</string>\
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string><key>CFBundleVersion</key><string>1</string>\
<key>LSUIElement</key><string>1</string><key>LSMinimumSystemVersion</key><string>11.0</string>\
<key>LSEnvironment</key><dict><key>MallocNanoZone</key><string>0</string></dict>\
<key>NSSupportsAutomaticGraphicsSwitching</key><true/></dict></plist>\n"
        )
    };
    std::fs::write(app.join("Info.plist"), plist(NAME, "build.weave.browser"))?;
    copy_new(shipped, &main)?;
    // Signed from the inside out.
    let mut sign = vec![fw];
    for (i, kind) in ["", " (GPU)", " (Renderer)", " (Plugin)", " (Alerts)"].iter().enumerate() {
        let name = format!("{NAME} Helper{kind}");
        let c = frameworks.join(format!("{name}.app/Contents"));
        std::fs::create_dir_all(c.join("MacOS"))?;
        std::fs::write(c.join("Info.plist"), plist(&name, &format!("build.weave.browser.helper{i}")))?;
        copy_new(shipped, &c.join("MacOS").join(&name))?;
        sign.push(frameworks.join(format!("{name}.app")));
    }
    sign.push(bundle);
    for part in &sign {
        let out = std::process::Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(part).output()?;
        if !out.status.success() {
            return Err(std::io::Error::other(format!("codesign: {}", String::from_utf8_lossy(&out.stderr).trim())));
        }
    }
    std::fs::write(&stamp, from)?;
    Ok(main)
}

#[cfg(windows)]
fn copy_if_changed(src: &Path, dest: &Path) -> std::io::Result<()> {
    let same = |a: &std::fs::Metadata, b: &std::fs::Metadata| a.len() == b.len() && a.modified().ok() <= b.modified().ok();
    if let (Ok(a), Ok(b)) = (std::fs::metadata(src), std::fs::metadata(dest))
        && same(&a, &b)
    {
        return Ok(());
    }
    copy_new(src, dest)
}

/// Copy as a new file, so a program that is running keeps its own.
#[cfg(not(target_os = "linux"))]
fn copy_new(src: &Path, dest: &Path) -> std::io::Result<()> {
    let tmp = dest.with_extension("new");
    std::fs::copy(src, &tmp)?;
    std::fs::rename(&tmp, dest)
}

pub fn status() -> Status {
    let s = setup();
    if s.running.load(Ordering::Relaxed) {
        return Status::Installing { done: s.done.load(Ordering::Relaxed), total: s.total.load(Ordering::Relaxed), unpacking: s.unpacking.load(Ordering::Relaxed) };
    }
    s.status.lock().unwrap().clone()
}

/// Whether this build came with `ploceus-browser`. Without it Chromium is no use.
pub fn included() -> bool {
    beside_exe().is_some() || shipped_exe().is_some()
}

/// The size of the download on this system, in MB.
pub fn download_mb() -> Option<u64> {
    let key = platform_key()?;
    proto::CEF_ARCHIVES.iter().find(|a| a.0 == key).map(|a| (a.3 as f64 / 1e6).round() as u64)
}

/// Called once at startup: checks what is installed. Downloads nothing but newer ad
/// block lists for a browser that is there.
pub fn start(ctx: &egui::Context) {
    *setup().repaint.lock().unwrap() = Some(ctx.clone());
    if let Ok(how) = std::env::var("PLOCEUS_BROWSER_SETUP_FAKE") {
        return fake(&how);
    }
    if check() {
        refresh_lists_in_background();
    }
}

/// Look for Chromium on disk.
fn check() -> bool {
    let ready = beside_exe().is_some() || runtime_dir().join(MARKER).is_file();
    *setup().status.lock().unwrap() = if ready { Status::Ready } else { Status::Missing };
    ready
}

/// For an agent's call that needs the browser, for `what` (a search, or an address). If it is not there, the user is asked in `chat`
/// and the agent is told to end its turn: their answer starts the next one (`due`). Without a
/// window it installs, and the call waits up to `max`. Err is what to tell the agent, and
/// whether something failed.
pub fn ensure(chat: &str, what: &str, max: Duration) -> Result<(), (String, bool)> {
    if status() == Status::Ready {
        return Ok(());
    }
    if !included() {
        return Err((format!("{NOT_INCLUDED} Go on without the web, and tell the user what you could not look up."), true));
    }
    if setup().unasked.load(Ordering::Relaxed) {
        return install_and_wait(max);
    }
    setup().wanted.lock().unwrap().insert(chat.to_string(), what.trim().to_string());
    ask(chat).map_err(|why| (why.into(), false))
}

/// Ask in `chat`, unless the user has said. Err is what to tell the agent.
fn ask(chat: &str) -> Result<(), &'static str> {
    let mut asked = setup().asked.lock().unwrap();
    let was = asked.get(chat).copied();
    if matches!(was, Some(Answer::No { .. })) {
        return Err("The user chose not to install the browser now. Do not ask for it again this turn. Go on without the web, and tell them what you could not look up.");
    }
    let (now, tell) = match (status(), was) {
        (Status::Ready, _) => return Ok(()),
        (Status::Installing { .. }, _) => (Answer::Yes { owed: true }, "The browser is being installed. End your turn now, without other work: a message comes when it is ready, and you go on from there."),
        (Status::Failed(_), Some(Answer::Yes { .. })) => (Answer::Yes { owed: true }, "The browser could not be installed. The user sees why and can try again. End your turn now, without other work: their answer comes as the next message."),
        _ => (Answer::Asked, "The browser is not installed. The user is being asked in the chat whether to install it. End your turn now, without other work, saying in one sentence what you need to look up: their answer comes as the next message."),
    };
    asked.insert(chat.to_string(), now);
    drop(asked);
    repaint();
    Err(tell)
}

fn install_and_wait(max: Duration) -> Result<(), (String, bool)> {
    let until = Instant::now() + max;
    install();
    loop {
        match status() {
            Status::Ready => return Ok(()),
            Status::Failed(e) => {
                return Err((format!("The browser could not be installed: {e} Go on without the web if you can, and tell the user what you could not look up."), true));
            }
            Status::Installing { done, total, .. } if Instant::now() >= until => {
                let mb = |b: u64| (b as f64 / 1e6).round() as u64;
                return Err((format!("The browser is being installed ({} of {} MB), which happens once. Make the same call again now to go on waiting for it.", mb(done), mb(total)), false));
            }
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// The user's answer in `chat`. A yes installs it.
pub fn decide(chat: &str, yes: bool) {
    let answer = if yes { Answer::Yes { owed: true } } else { Answer::No { told: false } };
    setup().asked.lock().unwrap().insert(chat.to_string(), answer);
    if yes {
        install();
    }
}

/// A chat whose agent can go on now, and whether it has the browser. Given until `told`.
pub fn due() -> Option<(String, bool)> {
    let ready = status() == Status::Ready;
    setup().asked.lock().unwrap().iter().find_map(|(chat, a)| match a {
        Answer::No { told: false } => Some((chat.clone(), false)),
        Answer::Asked | Answer::Yes { owed: true } if ready => Some((chat.clone(), true)),
        _ => None,
    })
}

/// The agent of `chat` was told what `due` gave.
pub fn told(chat: &str, has: bool) {
    let mut asked = setup().asked.lock().unwrap();
    if has {
        asked.remove(chat);
    } else {
        asked.insert(chat.to_string(), Answer::No { told: true });
    }
}

/// The user said something else in `chat`: the question goes, and an install under way no
/// longer starts a turn there (unless the agent asks again).
pub fn new_message(chat: &str) {
    let mut asked = setup().asked.lock().unwrap();
    match asked.get_mut(chat) {
        Some(Answer::Yes { owed }) if matches!(status(), Status::Installing { .. }) => *owed = false,
        _ => {
            asked.remove(chat);
        }
    }
}

/// What to show of the browser in `chat`, if its agent asked for it.
pub fn card(chat: &str) -> Option<Card> {
    let answer = {
        let asked = setup().asked.lock().unwrap();
        *asked.get(chat).or_else(|| asked.get("*"))?
    };
    match (answer, status()) {
        (Answer::No { .. }, _) | (_, Status::Ready) => None,
        (_, Status::Installing { done, total, .. }) => Some(Card::Installing { done, total }),
        (Answer::Asked, _) => Some(Card::Ask),
        (_, Status::Failed(e)) => Some(Card::Failed(e)),
        (_, Status::Missing) => None,
    }
}

/// What the agent of `chat` wanted the browser for.
pub fn wanted(chat: &str) -> String {
    let wanted = setup().wanted.lock().unwrap();
    wanted.get(chat).or_else(|| wanted.get("*")).cloned().unwrap_or_default()
}

/// Whether it was installed by the app, so that it can be removed (a development build has its
/// own beside it).
pub fn removable() -> bool {
    beside_exe().is_none() && status() == Status::Ready
}

/// What it takes on disk, in MB.
pub fn installed_mb() -> u64 {
    fn of(dir: &Path) -> u64 {
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => of(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        }).sum()
    }
    (*setup().size.lock().unwrap().get_or_insert_with(|| of(&runtime_dir()) + of(&lists_dir())) as f64 / 1e6).round() as u64
}

/// Stop the browser and delete it, but for its profile (the user's sign-ins).
pub fn remove() {
    if !removable() {
        return;
    }
    *setup().status.lock().unwrap() = Status::Missing;
    std::thread::Builder::new()
        .name("browser-remove".into())
        .spawn(|| {
            let _disk = setup().disk.lock().unwrap();
            crate::browser_engine::engine().stop();
            // First what says it is whole, so that half of one is never used.
            if std::fs::remove_file(runtime_dir().join(MARKER)).is_err() {
                check();
            } else {
                // (Windows keeps the files of a program that is still closing.)
                for _ in 0..20 {
                    if std::fs::remove_dir_all(root().join("runtime")).is_ok() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
                let _ = std::fs::remove_dir_all(lists_dir());
            }
            repaint();
        })
        .ok();
}

/// Without a window (`--tools-server`): what is installed, and leave to install the rest.
pub fn start_unasked() {
    setup().unasked.store(true, Ordering::Relaxed);
    check();
}

/// For the `--browse` test hook: no window, so wait for setup here.
pub fn start_headless() {
    if !check() {
        install();
        let mut shown = 0;
        while setup().running.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(500));
            let mb = setup().done.load(Ordering::Relaxed) / 1_000_000;
            if mb >= shown + 20 {
                shown = mb;
                eprintln!("setting up the browser: {mb} / {} MB", setup().total.load(Ordering::Relaxed) / 1_000_000);
            }
        }
        eprintln!("browser setup: {:?}", status());
    }
    refresh_lists();
}

/// Start (or retry) the download.
pub fn install() {
    let s = setup();
    if s.running.swap(true, Ordering::SeqCst) {
        return;
    }
    s.done.store(0, Ordering::Relaxed);
    s.total.store(0, Ordering::Relaxed);
    s.unpacking.store(false, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("browser-setup".into())
        .spawn(|| {
            let _disk = setup().disk.lock().unwrap();
            // The lists come meanwhile, for the browser's first start.
            let lists = std::thread::spawn(refresh_lists);
            let result = install_runtime();
            let _ = lists.join();
            let s = setup();
            *s.status.lock().unwrap() = match result {
                Ok(()) => Status::Ready,
                Err(e) => Status::Failed(format!("{}.", e.trim_end_matches('.'))),
            };
            *s.size.lock().unwrap() = None;
            s.running.store(false, Ordering::SeqCst);
            repaint();
        })
        .ok();
}

fn repaint() {
    if let Some(ctx) = setup().repaint.lock().unwrap().as_ref() {
        ctx.request_repaint();
    }
}

fn platform_key() -> Option<&'static str> {
    Some(match (std::env::consts::ARCH, std::env::consts::OS) {
        ("x86_64", "linux") => "x86_64-linux",
        ("aarch64", "linux") => "aarch64-linux",
        ("aarch64", "macos") => "aarch64-macos",
        ("x86_64", "macos") => "x86_64-macos",
        ("x86_64", "windows") => "x86_64-windows",
        ("aarch64", "windows") => "aarch64-windows",
        _ => return None,
    })
}

/// Bytes read from the download: counted for the progress bar and hashed.
struct Tally<R> {
    inner: R,
    /// Why the download stopped short: what reads it says only that it could not go on.
    cut: std::rc::Rc<std::cell::RefCell<Option<String>>>,
    hash: sha1_smol::Sha1,
}

impl<R: Read> Read for Tally<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf).inspect_err(|e| *self.cut.borrow_mut() = Some(root_cause(e)))?;
        self.hash.update(&buf[..n]);
        let s = setup();
        s.done.fetch_add(n as u64, Ordering::Relaxed);
        // About ten repaints a second while downloading is plenty.
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        if now.saturating_sub(LAST.load(Ordering::Relaxed)) > 100 {
            LAST.store(now, Ordering::Relaxed);
            repaint();
        }
        Ok(n)
    }
}

/// What an error comes down to, without the paths and steps around it.
fn root_cause(e: &(dyn std::error::Error + 'static)) -> String {
    let mut e = e;
    while let Some(under) = e.source() {
        e = under;
    }
    e.to_string()
}

fn install_runtime() -> Result<(), String> {
    let key = platform_key().ok_or("This computer's system isn't supported by the browser.")?;
    let &(_, name, sha1, size) = proto::CEF_ARCHIVES.iter().find(|a| a.0 == key).ok_or("No browser build for this system.")?;
    let dest = runtime_dir();
    let partial = dest.with_extension("partial");
    let _ = std::fs::remove_dir_all(&partial);
    std::fs::create_dir_all(&partial).map_err(|e| format!("Could not make {}: {e}", partial.display()))?;
    setup().total.store(size, Ordering::Relaxed);

    let url = format!("{}/{}", proto::CEF_CDN, name.replace('+', "%2B"));
    // (A minute with nothing coming, not a minute for all of it.)
    let agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(20))).timeout_per_read(Some(Duration::from_secs(60))).build().new_agent();
    let resp = agent.get(&url).call().map_err(|e| format!("Could not download the browser: {e}"))?;
    let body = resp.into_body().into_with_config().limit(size + 1).reader();
    let cut = std::rc::Rc::<std::cell::RefCell<Option<String>>>::default();
    let went_wrong = |e: &std::io::Error| match cut.borrow().as_ref() {
        Some(why) => {
            eprintln!("[browser] the download stopped: {why}");
            "The connection was lost during the download".into()
        }
        None => format!("Could not unpack the download: {}", root_cause(e)),
    };
    let mut tally = Tally { inner: body, cut: cut.clone(), hash: sha1_smol::Sha1::new() };
    setup().unpacking.store(true, Ordering::Relaxed);
    {
        let bz = bzip2::read::BzDecoder::new(&mut tally);
        let mut archive = tar::Archive::new(bz);
        for entry in archive.entries().map_err(|e| went_wrong(&e))? {
            let mut entry = entry.map_err(|e| went_wrong(&e))?;
            let path = entry.path().map_err(|e| e.to_string())?.into_owned();
            let Some(rel) = keep(&path) else { continue };
            let out = partial.join(&rel);
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            entry.unpack(&out).map_err(|e| went_wrong(&e))?;
        }
    }
    // The tar end may come before the compressed stream's: hash the rest.
    std::io::copy(&mut tally, &mut std::io::sink()).map_err(|e| went_wrong(&e))?;
    if tally.hash.digest().to_string() != sha1 {
        let _ = std::fs::remove_dir_all(&partial);
        return Err("The download was damaged (checksum mismatch). Try again.".into());
    }
    #[cfg(target_os = "linux")]
    strip_debug(&partial.join(LIBCEF));

    std::fs::write(partial.join(MARKER), format!("{{\"cef\":\"{}\",\"archive\":\"{name}\",\"sha1\":\"{sha1}\"}}\n", proto::CEF_VERSION)).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&partial, &dest).map_err(|e| format!("Could not finish setup: {e}"))?;
    // Older runtimes are no longer used.
    if let Ok(dir) = std::fs::read_dir(root().join("runtime")) {
        for e in dir.flatten() {
            if e.path() != dest {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    Ok(())
}

/// Where an archive member goes in the runtime folder, if it is needed at all.
/// `cef_binary_*/Release/x` and `cef_binary_*/Resources/x` both land at `x`;
/// headers, sources, tools, static libraries and the setuid sandbox helper
/// (Linux uses its namespace sandbox instead) are left out.
fn keep(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components().skip(1);
    let top = parts.next()?.as_os_str().to_str()?;
    if top != "Release" && top != "Resources" {
        return None;
    }
    let rel: PathBuf = parts.collect();
    let name = rel.file_name()?.to_str()?;
    // Not needed: Linux's setuid sandbox helper (the namespace sandbox does
    // without), link libraries, debug symbols, and the console sandbox launcher
    // (`bootstrap.exe`, the windowed one, is kept for Windows' sandbox).
    let skip = name == "chrome-sandbox" || name.ends_with(".lib") || name.starts_with("cef_sandbox") || name == "bootstrapc.exe" || name.ends_with(".pdb");
    (!skip && !rel.as_os_str().is_empty()).then_some(rel)
}

/// Linux: libcef.so carries ~900 MB of debug info nobody here reads. Drop it
/// when binutils is around; otherwise keep the file as it is.
#[cfg(target_os = "linux")]
fn strip_debug(lib: &Path) {
    let tmp = lib.with_extension("so.stripped");
    let ok = std::process::Command::new("strip").arg("--strip-debug").arg("-o").arg(&tmp).arg(lib).status().is_ok_and(|s| s.success());
    if ok && std::fs::rename(&tmp, lib).is_ok() {
        return;
    }
    let _ = std::fs::remove_file(&tmp);
}

/// The ad block lists, fetched when missing or older than a week. The browser
/// compiles them on its next start.
fn refresh_lists_in_background() {
    std::thread::Builder::new().name("adblock-lists".into()).spawn(refresh_lists).ok();
}

fn refresh_lists() {
            let dir = lists_dir();
            let _ = std::fs::create_dir_all(&dir);
            for (name, url) in [("easylist.txt", "https://easylist.to/easylist/easylist.txt"), ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt")] {
                let path = dir.join(name);
                let fresh = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < Duration::from_secs(7 * 24 * 3600));
                if fresh {
                    continue;
                }
                let text = ureq::get(url).call().ok().and_then(|r| r.into_body().with_config().limit(20_000_000).read_to_string().ok());
                // A list that does not look like one is not saved.
                if let Some(text) = text.filter(|t| t.starts_with("[Adblock") || t.lines().take(5).any(|l| l.starts_with('!'))) {
                    let tmp = path.with_extension("tmp");
                    if std::fs::File::create(&tmp).and_then(|mut f| f.write_all(text.as_bytes())).is_ok() {
                        let _ = std::fs::rename(&tmp, &path);
                    }
                }
            }
}

/// Test hook (`PLOCEUS_BROWSER_SETUP_FAKE=1`, `ask` or `failed`): show every chat the install
/// mid-download, before it, or after it failed. `ask:words` has the agent look those up.
fn fake(how: &str) {
    let (how, wanted) = how.split_once(':').unwrap_or((how, "608 bearing dimensions"));
    let s = setup();
    let answer = if how == "ask" { Answer::Asked } else { Answer::Yes { owed: true } };
    s.asked.lock().unwrap().insert("*".into(), answer);
    s.wanted.lock().unwrap().insert("*".into(), wanted.into());
    if how == "ask" {
        return;
    }
    if how == "failed" {
        *s.status.lock().unwrap() = Status::Failed("Could not download the browser: connection timed out".into());
        return;
    }
    s.running.store(true, Ordering::SeqCst);
    s.total.store(339_832_832, Ordering::Relaxed);
    s.done.store(131_000_000, Ordering::Relaxed);
    s.unpacking.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_is_asked_and_its_agent_goes_on_with_the_answer() {
        let answer = |chat: &str| setup().asked.lock().unwrap().get(chat).copied();
        assert!(ask("t/no").unwrap_err().contains("End your turn"));
        assert_eq!(card("t/no"), Some(Card::Ask));
        assert_eq!(due(), None);
        decide("t/no", false);
        assert_eq!((card("t/no"), due()), (None, Some(("t/no".into(), false))));
        told("t/no", false);
        // Not asked again until the user says something.
        assert!(ask("t/no").unwrap_err().contains("chose not to install"));
        assert_eq!(due(), None);
        new_message("t/no");
        assert!(ask("t/no").unwrap_err().contains("being asked"));
        // Another message instead of an answer takes the question away.
        new_message("t/no");
        assert_eq!((card("t/no"), answer("t/no")), (None, None));
        assert_eq!(card("t/other"), None);
        assert_eq!(status(), Status::Missing);
    }
}
