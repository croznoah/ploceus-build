//! Setting up the research browser. Chromium is too big to ship inside the app,
//! and the agent cannot research without it, so the app fetches it on its own
//! the first time it starts: the CEF build `ploceus-browser` was compiled against,
//! from CEF's CDN, checked against a SHA-1 pinned in `browser/src/proto.rs`. It
//! streams: the archive is unpacked while it downloads. It also fetches the ad
//! block lists, and refreshes them weekly.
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
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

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
}

fn setup() -> &'static Setup {
    static S: OnceLock<Setup> = OnceLock::new();
    S.get_or_init(|| Setup {
        status: Mutex::new(Status::Missing),
        running: AtomicBool::new(false),
        done: AtomicU64::new(0),
        total: AtomicU64::new(0),
        unpacking: AtomicBool::new(false),
        repaint: Mutex::new(None),
    })
}

/// The app's data folder for the browser. `PLOCEUS_BROWSER_HOME` overrides it.
pub fn root() -> PathBuf {
    if let Some(p) = std::env::var_os("PLOCEUS_BROWSER_HOME") {
        return PathBuf::from(p);
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData/Local"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".local/share"))
    };
    base.join("Ploceus").join("browser")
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
    if status() != Status::Ready {
        return Err("The browser is still being set up.".into());
    }
    let shipped = shipped_exe().ok_or("ploceus-browser is missing from the app's folder.")?;
    install_exe(&shipped, &runtime_dir()).map_err(|e| format!("Could not prepare the browser: {e}"))
}

#[cfg(target_os = "linux")]
fn install_exe(shipped: &Path, runtime: &Path) -> std::io::Result<PathBuf> {
    let dest = runtime.join(EXE);
    copy_if_changed(shipped, &dest)?;
    Ok(dest)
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

/// macOS: Chromium wants a bundle with helper apps beside the framework.
#[cfg(target_os = "macos")]
fn install_exe(shipped: &Path, runtime: &Path) -> std::io::Result<PathBuf> {
    const NAME: &str = "Ploceus Browser";
    let app = runtime.join(format!("{NAME}.app/Contents"));
    let frameworks = app.join("Frameworks");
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
    let main = app.join("MacOS").join(NAME);
    copy_if_changed(shipped, &main)?;
    for (i, kind) in ["", " (GPU)", " (Renderer)", " (Plugin)", " (Alerts)"].iter().enumerate() {
        let name = format!("{NAME} Helper{kind}");
        let c = frameworks.join(format!("{name}.app/Contents"));
        std::fs::create_dir_all(c.join("MacOS"))?;
        std::fs::write(c.join("Info.plist"), plist(&name, &format!("build.weave.browser.helper{i}")))?;
        copy_if_changed(shipped, &c.join("MacOS").join(&name))?;
    }
    Ok(main)
}

fn copy_if_changed(src: &Path, dest: &Path) -> std::io::Result<()> {
    let same = |a: &std::fs::Metadata, b: &std::fs::Metadata| a.len() == b.len() && a.modified().ok() <= b.modified().ok();
    if let (Ok(a), Ok(b)) = (std::fs::metadata(src), std::fs::metadata(dest))
        && same(&a, &b)
    {
        return Ok(());
    }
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

/// Called once at startup: checks what is installed and, if Chromium is
/// missing, starts fetching it at once.
pub fn start(ctx: &egui::Context) {
    *setup().repaint.lock().unwrap() = Some(ctx.clone());
    let ready = beside_exe().is_some() || runtime_dir().join(MARKER).is_file();
    if std::env::var_os("PLOCEUS_BROWSER_SETUP_FAKE").is_some() {
        return fake_progress();
    }
    *setup().status.lock().unwrap() = if ready { Status::Ready } else { Status::Missing };
    if !ready {
        install();
    }
    refresh_lists_in_background();
}

/// For the `--browse` test hook: no window, so wait for setup here.
pub fn start_headless() {
    let ready = beside_exe().is_some() || runtime_dir().join(MARKER).is_file();
    *setup().status.lock().unwrap() = if ready { Status::Ready } else { Status::Missing };
    if !ready {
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
            let result = install_runtime();
            let s = setup();
            *s.status.lock().unwrap() = match result {
                Ok(()) => Status::Ready,
                Err(e) => Status::Failed(e),
            };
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
    hash: sha1_smol::Sha1,
}

impl<R: Read> Read for Tally<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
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

fn install_runtime() -> Result<(), String> {
    let key = platform_key().ok_or("This computer's system isn't supported by the browser.")?;
    let &(_, name, sha1, size) = proto::CEF_ARCHIVES.iter().find(|a| a.0 == key).ok_or("No browser build for this system.")?;
    let dest = runtime_dir();
    let partial = dest.with_extension("partial");
    let _ = std::fs::remove_dir_all(&partial);
    std::fs::create_dir_all(&partial).map_err(|e| format!("Could not make {}: {e}", partial.display()))?;
    setup().total.store(size, Ordering::Relaxed);

    let url = format!("{}/{}", proto::CEF_CDN, name.replace('+', "%2B"));
    let agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(20))).timeout_recv_body(Some(Duration::from_secs(60))).build().new_agent();
    let resp = agent.get(&url).call().map_err(|e| format!("Could not download the browser: {e}"))?;
    let body = resp.into_body().into_with_config().limit(size + 1).reader();
    let mut tally = Tally { inner: body, hash: sha1_smol::Sha1::new() };
    setup().unpacking.store(true, Ordering::Relaxed);
    {
        let bz = bzip2::read::BzDecoder::new(&mut tally);
        let mut archive = tar::Archive::new(bz);
        for entry in archive.entries().map_err(|e| format!("Could not read the download: {e}"))? {
            let mut entry = entry.map_err(|e| format!("The download was cut off: {e}"))?;
            let path = entry.path().map_err(|e| e.to_string())?.into_owned();
            let Some(rel) = keep(&path) else { continue };
            let out = partial.join(&rel);
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            entry.unpack(&out).map_err(|e| format!("Could not unpack {}: {e}", rel.display()))?;
        }
    }
    // The tar end may come before the compressed stream's: hash the rest.
    std::io::copy(&mut tally, &mut std::io::sink()).map_err(|e| format!("The download was cut off: {e}"))?;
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

/// Test hook (`PLOCEUS_BROWSER_SETUP_FAKE=1`): show the setup card mid-download.
fn fake_progress() {
    let s = setup();
    s.running.store(true, Ordering::SeqCst);
    s.total.store(339_832_832, Ordering::Relaxed);
    s.done.store(131_000_000, Ordering::Relaxed);
    s.unpacking.store(true, Ordering::Relaxed);
}
