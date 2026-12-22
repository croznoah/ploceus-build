//! What the helper asks of the system, on Windows: the same functions as `sys_unix`.
//!
//! - There is no private socket in Rust's library here, so it listens on this computer's own
//!   address (127.0.0.1), which other users of the computer can reach too. The "socket" file
//!   holds the port and two secrets: the command proves it can read that file, and so does the
//!   helper, before anything else is said. The folder it is in opens to this user alone.
//! - A program that is running cannot be replaced, so the helper runs from a copy of
//!   `ploceus.exe`: a new version can be built or installed over the first while it runs.
//! - A command run as administrator has a helper and a folder of its own: another program of the
//!   same user, not an administrator, must not be able to ask that one for anything.

use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HANDLE, LocalFree, WAIT_OBJECT_0};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, GetAce, GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, FILE_FLAG_BACKUP_SEMANTICS, GetFileInformationByHandle};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CreateProcessW, DETACHED_PROCESS, GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};

pub type Stream = TcpStream;

/// A half of what is in the socket file: what the command says, and what the helper answers.
type Secret = [u8; 32];

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn refused(why: &str) -> Error {
    Error::new(ErrorKind::PermissionDenied, why.to_string())
}

fn same(a: &Secret, b: &Secret) -> bool {
    // (All of it is looked at, so how long it takes says nothing.)
    a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn connect(socket: &Path) -> Result<Stream> {
    let b = std::fs::read(socket)?;
    if b.len() != 66 {
        return Err(refused("not a helper's file"));
    }
    let (mine, its): (Secret, Secret) = (b[2..34].try_into().unwrap(), b[34..].try_into().unwrap());
    // (Nobody there, as when the helper was killed: Windows tries for two seconds.)
    let mut s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, u16::from_le_bytes([b[0], b[1]])).into(), Duration::from_millis(200))?;
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(1)))?;
    s.write_all(&mine)?;
    let mut said: Secret = [0; 32];
    s.read_exact(&mut said)?;
    if same(&said, &its) { Ok(s) } else { Err(refused("not the helper")) }
}

pub struct Listener {
    tcp: TcpListener,
    theirs: Secret,
    mine: Secret,
}

pub fn listen(socket: &Path) -> Result<Listener> {
    let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut both = [0u8; 64];
    // SAFETY: fills the 64 bytes given.
    if unsafe { BCryptGenRandom(null_mut(), both.as_mut_ptr(), 64, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } != 0 {
        return Err(refused("no random numbers"));
    }
    let mut b = tcp.local_addr()?.port().to_le_bytes().to_vec();
    b.extend(both);
    // Whole or not there: a command may be looking for it.
    let part = socket.with_extension("new");
    std::fs::write(&part, &b)?;
    std::fs::rename(&part, socket)?;
    Ok(Listener { tcp, theirs: both[..32].try_into().unwrap(), mine: both[32..].try_into().unwrap() })
}

impl Listener {
    /// Those who could read the socket file; the others are hung up on.
    pub fn incoming(&self) -> impl Iterator<Item = Result<Stream>> + '_ {
        self.tcp.incoming().map(|s| {
            let mut s = s?;
            s.set_nodelay(true)?;
            s.set_read_timeout(Some(Duration::from_secs(1)))?;
            let mut said: Secret = [0; 32];
            s.read_exact(&mut said)?;
            if !same(&said, &self.theirs) {
                return Err(refused("not one of ours"));
            }
            s.write_all(&self.mine)?;
            Ok(s)
        })
    }
}

/// Whether a socket can have this path: here it is an ordinary file.
pub fn can_name(_socket: &Path) -> bool {
    true
}

/// Where the sockets go when nothing says: the user's own folder for such things.
pub fn usual_folder() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(local).join("ploceus").join(if file_rights() == 1 { "warm-admin" } else { "warm" }))
}

/// Settings of the system a command's result or files may depend on, for telling helpers apart.
pub const SURROUNDINGS: &[&str] = &["HOME", "USERPROFILE", "LOCALAPPDATA", "TEMP", "TMP", "PATH"];

/// What is asked about this process's token, in a buffer aligned for any answer. `size` is the
/// answer's most bytes, up to 512 (for a plain number Windows takes nothing but its exact size).
fn token(what: i32, size: usize) -> Option<Vec<u64>> {
    let mut t: HANDLE = null_mut();
    // SAFETY: `t` is ours to write; the handle got is closed when `_t` goes.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) } == 0 {
        return None;
    }
    // SAFETY: an open handle nobody else has.
    let _t = unsafe { OwnedHandle::from_raw_handle(t) };
    let (mut b, mut n) = (vec![0u64; 64], 0u32);
    // SAFETY: writes at most the 512 bytes of `b`.
    (unsafe { GetTokenInformation(t, what, b.as_mut_ptr().cast(), size.min(512) as u32, &mut n) } != 0).then_some(b)
}

fn sid_text(sid: PSID) -> Option<String> {
    let mut p: *mut u16 = null_mut();
    // SAFETY: `sid` comes from the system; the text it makes ends in a zero and is freed here.
    unsafe {
        if sid.is_null() || ConvertSidToStringSidW(sid, &mut p) == 0 {
            return None;
        }
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        let s = String::from_utf16(std::slice::from_raw_parts(p, n)).ok();
        LocalFree(p.cast());
        s
    }
}

/// 1 as administrator, else 0 (not known: 2). Files are made with this process's rights.
pub fn file_rights() -> u32 {
    // SAFETY: the answer to `TokenElevation` is this struct.
    token(TokenElevation, size_of::<TOKEN_ELEVATION>()).map_or(2, |b| (unsafe { (*b.as_ptr().cast::<TOKEN_ELEVATION>()).TokenIsElevated } != 0) as u32)
}

/// Make the folder if it is not there. Whether only this user (and the system and its
/// administrators) can open it; as administrator, only those.
pub fn private(dir: &Path) -> bool {
    make_private(dir).unwrap_or(false)
}

fn make_private(dir: &Path) -> Option<bool> {
    const SYSTEM: &str = "S-1-5-18";
    const ADMINS: &str = "S-1-5-32-544";
    let user = token(TokenUser, 512)?;
    // SAFETY: the answer to `TokenUser` is this struct, pointing into the same buffer.
    let me = sid_text(unsafe { (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid })?;
    let owner = match file_rights() {
        0 => me,
        1 => ADMINS.to_string(),
        _ => return None,
    };
    if !dir.is_dir() {
        std::fs::create_dir_all(dir.parent()?).ok()?;
        let rights = wide(format!("O:{owner}D:P(A;OICI;FA;;;{SYSTEM})(A;OICI;FA;;;{ADMINS})(A;OICI;FA;;;{owner})"));
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: the text ends in a zero; what is made of it is freed below.
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(rights.as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) == 0 {
                return None;
            }
            let a = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
            // (Failing where another command made it a moment ago: looked at below all the same.)
            CreateDirectoryW(wide(dir).as_ptr(), &a);
            LocalFree(sd);
        }
    }
    let (mut own, mut list, mut sd): (PSID, *mut ACL, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut(), null_mut());
    // SAFETY: the three are ours to write; `own` and `list` point into `sd`, freed at the end.
    unsafe {
        if GetNamedSecurityInfoW(wide(dir).as_ptr(), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, &mut own, null_mut(), &mut list, null_mut(), &mut sd) != ERROR_SUCCESS {
            return None;
        }
        let ours = |sid: PSID| sid_text(sid).is_some_and(|s| s == owner || s == SYSTEM || s == ADMINS);
        // (No list at all: open to everybody.)
        let ok = ours(own)
            && !list.is_null()
            && (0..(*list).AceCount as u32).all(|i| {
                let mut ace = null_mut();
                if GetAce(list, i, &mut ace) == 0 {
                    return false;
                }
                match (*ace.cast::<ACE_HEADER>()).AceType {
                    0 => ours((&raw mut (*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart).cast()),
                    1 => true, // one that denies
                    _ => false,
                }
            });
        LocalFree(sd);
        Some(ok)
    }
}

/// Which file or folder it is, whatever it is called.
pub fn file_id(p: &Path) -> Option<String> {
    let f = std::fs::OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(p).ok()?;
    // SAFETY: an open file, and a struct of plain numbers that is ours to write.
    unsafe {
        let mut i: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        (GetFileInformationByHandle(f.as_raw_handle(), &mut i) != 0).then(|| format!("{} {} {}", i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow))
    }
}

/// A path as sent by `as_encoded_bytes`: UTF-8, except names no other program could show.
pub fn path(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().filter(|s| !s.is_empty()).map(PathBuf::from)
}

pub struct Started(OwnedHandle);

impl Started {
    pub fn ended(&mut self) -> bool {
        // SAFETY: a process handle of ours; asks without waiting.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) == WAIT_OBJECT_0 }
    }
}

/// Start `ploceus <serve> <socket>` on its own: no console (so no Ctrl-C and no window), and
/// none of this command's files. `std::process` would pass on whatever this command was given,
/// and a program reading its output through a pipe would wait for the helper to end.
pub fn start(serve: &str, socket: &Path) -> Option<Started> {
    // The copy it runs from, and none left by other versions (those running stay: Windows
    // does not delete a running program).
    let exe = socket.with_extension("exe");
    for f in std::fs::read_dir(socket.parent()?).ok()?.flatten().map(|e| e.path()) {
        if f.extension().is_some_and(|e| e == "exe" || e == "part") && f != exe {
            let _ = std::fs::remove_file(f);
        }
    }
    if !exe.is_file() {
        let part = socket.with_extension(format!("{}.part", std::process::id()));
        std::fs::copy(std::env::current_exe().ok()?, &part).ok()?;
        if std::fs::rename(&part, &exe).is_err() {
            let _ = std::fs::remove_file(&part);
        }
    }
    let mut line = wide(format!("\"{}\" {serve} \"{}\"", exe.to_str()?, socket.to_str()?));
    let (program, root) = (wide(&exe), wide(exe.ancestors().last()?));
    let run = |line: &mut Vec<u16>, more: u32| {
        // SAFETY: plain structs for which zeros are values; every text ends in a zero and
        // outlives the call; the two handles it gives are ours.
        unsafe {
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = size_of::<STARTUPINFOW>() as u32;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            if CreateProcessW(program.as_ptr(), line.as_mut_ptr(), null(), null(), 0, DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | more, null(), root.as_ptr(), &si, &mut pi) == 0 {
                return None;
            }
            drop(OwnedHandle::from_raw_handle(pi.hThread));
            Some(Started(OwnedHandle::from_raw_handle(pi.hProcess)))
        }
    };
    // Out of the group of processes this command is in, where that is allowed: whoever waits
    // for the whole group is not to wait for the helper.
    run(&mut line, CREATE_BREAKAWAY_FROM_JOB).or_else(|| run(&mut line, 0))
}

fn process(pid: u32, rights: u32) -> Option<OwnedHandle> {
    // SAFETY: the handle it gives is ours.
    unsafe {
        let h = OpenProcess(rights, 0, pid);
        (!h.is_null()).then(|| OwnedHandle::from_raw_handle(h))
    }
}

pub fn end(pid: u32) -> bool {
    // SAFETY: a process handle of ours, open for this.
    process(pid, PROCESS_TERMINATE).is_some_and(|p| unsafe { TerminateProcess(p.as_raw_handle(), 1) } != 0)
}

/// The memory a process of this user holds, in bytes (0: not known).
pub fn memory(pid: u32) -> u64 {
    let Some(p) = process(pid, PROCESS_QUERY_LIMITED_INFORMATION) else { return 0 };
    // SAFETY: a struct of plain numbers, ours to write, with its size.
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        m.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(p.as_raw_handle(), &mut m, m.cb) == 0 { 0 } else { m.WorkingSetSize as u64 }
    }
}
