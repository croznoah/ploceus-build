//! What the helper asks of the system, on Linux and macOS.

use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub type Stream = UnixStream;

pub fn connect(socket: &Path) -> std::io::Result<Stream> {
    UnixStream::connect(socket)
}

pub fn listen(socket: &Path) -> std::io::Result<UnixListener> {
    UnixListener::bind(socket)
}

/// Whether a socket can have this path: the system keeps room for about a hundred bytes.
pub fn can_name(socket: &Path) -> bool {
    std::os::unix::net::SocketAddr::from_pathname(socket).is_ok()
}

/// Where the sockets go when nothing says.
pub fn usual_folder() -> Option<PathBuf> {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    var("XDG_RUNTIME_DIR").map(|d| d.join("ploceus")).or_else(|| var("HOME").map(|h| h.join(".cache/ploceus/warm")))
}

/// Settings of the system a command's result or files may depend on, for telling helpers apart.
pub const SURROUNDINGS: &[&str] = &["HOME", "XDG_CACHE_HOME", "TMPDIR", "PATH"];

/// Make the folder if it is not there. Whether only this user can open it.
pub fn private(dir: &Path) -> bool {
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
    // SAFETY: it only returns a number.
    let me = unsafe { libc::getuid() };
    std::fs::metadata(dir).is_ok_and(|m| m.is_dir() && m.uid() == me && m.mode() & 0o077 == 0)
}

/// Which file or folder it is, whatever it is called.
pub fn file_id(p: &Path) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    Some(format!("{} {}", m.dev(), m.ino()))
}

/// The permissions this process leaves off the files it makes.
pub fn file_rights() -> u32 {
    // SAFETY: two calls that only swap a number. There is no way to read it alone; asked before
    // the command does anything, no other thread is making files.
    unsafe {
        let mask = libc::umask(0o077);
        libc::umask(mask);
        mask as u32
    }
}

/// A path as sent by `as_encoded_bytes`.
pub fn path(bytes: Vec<u8>) -> Option<PathBuf> {
    let p = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    (!p.as_os_str().as_bytes().is_empty()).then_some(p)
}

pub struct Started(Child);

impl Started {
    pub fn ended(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(Some(_)))
    }
}

/// Start `ploceus <serve> <socket>` on its own: Ctrl-C and a closed terminal end the command,
/// not this.
pub fn start(serve: &str, socket: &Path) -> Option<Started> {
    let mut c = Command::new(std::env::current_exe().ok()?);
    c.arg(serve).arg(socket).current_dir("/").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c.process_group(0).spawn().ok().map(Started)
}

pub fn end(pid: u32) -> bool {
    // SAFETY: a signal to another process touches no memory here.
    i32::try_from(pid).is_ok_and(|p| p > 0 && unsafe { libc::kill(p, libc::SIGTERM) } == 0)
}

/// The memory a process of this user holds, in bytes (0: not known).
#[cfg(target_os = "linux")]
pub fn memory(pid: u32) -> u64 {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    status.lines().find_map(|l| l.strip_prefix("VmRSS:")?.trim().strip_suffix(" kB")?.trim().parse::<u64>().ok()).unwrap_or(0) * 1024
}

/// The memory a process of this user holds, in bytes (0: not known).
#[cfg(target_os = "macos")]
pub fn memory(pid: u32) -> u64 {
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the struct is plain numbers, so zeros are a value of it, and the system is told
    // its size and writes no more than that.
    unsafe {
        let mut t: libc::proc_taskinfo = std::mem::zeroed();
        let got = libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTASKINFO, 0, (&raw mut t).cast(), size);
        if got == size { t.pti_resident_size } else { 0 }
    }
}
