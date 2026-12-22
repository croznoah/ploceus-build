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
//! - `PLOCEUS_WARM=off` turns it off; `ploceus warm status | stop` shows or ends those running.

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
const COMMANDS: &[&str] = &["build", "inspect", "verify", "render", "probe", "drawing"];

/// Settings a helper can be started with (they are part of its `identity`). With any other
/// `PLOCEUS_…` variable the command runs by itself: those print to the terminal, time or record
/// a run, or turn caches off.
const SETTINGS: &[&str] = &[
    "PLOCEUS_WARM_DIR", "PLOCEUS_NO_HISTORY", "PLOCEUS_HISTORY_DIR", "PLOCEUS_SIM_CACHE", "PLOCEUS_THREADS", "PLOCEUS_FEATURE_BUDGET_S", "PLOCEUS_FIX_BUDGET_MS", "PLOCEUS_ROUND_BUDGET_S",
];

/// This process is itself one that stays (`ploceus mcp`, a helper): it runs commands itself.
static STAYS: AtomicBool = AtomicBool::new(false);

pub fn stays() {
    STAYS.store(true, Ordering::Relaxed);
}

/// Run a command: in the helper when it can be, else here.
pub fn cli(args: Vec<String>, o: &mut String, ew: &mut String) -> ExitCode {
    #[cfg(target_os = "linux")]
    if !STAYS.load(Ordering::Relaxed)
        && args.first().is_some_and(|c| COMMANDS.contains(&c.as_str()))
        && let Some((code, out, err)) = linux::ask(&args)
    {
        o.push_str(&out);
        ew.push_str(&err);
        return ExitCode::from(code);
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
    #[cfg(target_os = "linux")]
    linux::manage(what == "stop");
    #[cfg(not(target_os = "linux"))]
    println!("no helper is kept on this system: every command builds by itself");
    ExitCode::SUCCESS
}

/// The helper itself.
pub fn serve(args: &[String]) -> ExitCode {
    #[cfg(target_os = "linux")]
    if let [socket] = args {
        return linux::serve(std::path::Path::new(socket));
    }
    let _ = args;
    ExitCode::from(2)
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::io::{Read, Write};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, mpsc};

    /// The first byte of a helper's answer.
    const TAKEN: u8 = 1;
    const BUSY: u8 = 0;

    /// The folder of the sockets: made for this user alone, and not used if it is not.
    fn folder() -> Option<PathBuf> {
        let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
        let dir = var("PLOCEUS_WARM_DIR").or_else(|| var("XDG_RUNTIME_DIR").map(|d| d.join("ploceus"))).or_else(|| var("HOME").map(|h| h.join(".cache/ploceus/warm")))?;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).ok()?;
        let m = std::fs::metadata(&dir).ok()?;
        let me = std::fs::metadata("/proc/self").ok()?.uid();
        (m.uid() == me && m.mode() & 0o077 == 0).then_some(dir)
    }

    /// What makes one helper stand for another: the program file, and everything in this
    /// process's surroundings a command's result or files may depend on. `None`: no helper.
    fn identity() -> Option<u64> {
        let mut h = DefaultHasher::new();
        let exe = std::env::current_exe().ok()?;
        let m = std::fs::metadata(&exe).ok()?;
        (exe, m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec()).hash(&mut h);
        let mut vars: Vec<_> = std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("PLOCEUS_") || ["HOME", "XDG_CACHE_HOME", "TMPDIR", "PATH"].iter().any(|n| k == n)).collect();
        if vars.iter().any(|(k, v)| k.to_string_lossy().starts_with("PLOCEUS_") && !SETTINGS.iter().any(|s| k == s) && !(k == "PLOCEUS_WARM" && v != "off")) {
            return None;
        }
        vars.sort();
        vars.hash(&mut h);
        // Files are written with the permissions this process would give them.
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        status.lines().find(|l| l.starts_with("Umask:")).hash(&mut h);
        Some(h.finish())
    }

    fn send(s: &mut UnixStream, parts: &[&[u8]]) -> std::io::Result<()> {
        let mut b = (parts.len() as u32).to_le_bytes().to_vec();
        for p in parts {
            b.extend((p.len() as u32).to_le_bytes());
            b.extend(*p);
        }
        s.write_all(&b)
    }

    fn receive(s: &mut UnixStream) -> std::io::Result<Vec<Vec<u8>>> {
        let mut n = [0u8; 4];
        s.read_exact(&mut n)?;
        let mut out = Vec::new();
        for _ in 0..u32::from_le_bytes(n) {
            s.read_exact(&mut n)?;
            let mut b = Vec::new();
            let len = u32::from_le_bytes(n) as u64;
            if (&mut *s).take(len).read_to_end(&mut b)? as u64 != len {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            out.push(b);
        }
        Ok(out)
    }

    /// Start a helper listening on `socket`, on its own: not ended with this command or its
    /// terminal, and holding none of its files open.
    fn start(socket: &Path) -> Option<UnixStream> {
        use std::process::{Command, Stdio};
        let mut child = Command::new(std::env::current_exe().ok()?)
            .arg(SERVE)
            .arg(socket)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .ok()?;
        for _ in 0..250 {
            std::thread::sleep(Duration::from_millis(2));
            if let Ok(s) = UnixStream::connect(socket) {
                return Some(s);
            }
            // (It ends at once when another command started one at the same moment.)
            if matches!(child.try_wait(), Ok(Some(_))) {
                return UnixStream::connect(socket).ok();
            }
        }
        None
    }

    /// The command's exit code, stdout and stderr from the helper; `None`: run it here.
    pub fn ask(args: &[String]) -> Option<(u8, String, String)> {
        let socket = folder()?.join(format!("{:016x}", identity()?));
        let cwd = std::env::current_dir().ok()?;
        let here = std::fs::metadata(&cwd).ok()?;
        let mut s = UnixStream::connect(&socket).ok().or_else(|| start(&socket))?;
        let place = format!("{} {}", here.dev(), here.ino());
        let mut parts: Vec<&[u8]> = vec![cwd.as_os_str().as_encoded_bytes(), place.as_bytes()];
        parts.extend(args.iter().map(|a| a.as_bytes()));
        send(&mut s, &parts).ok()?;
        // A helper says at once whether it takes the command.
        s.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        let mut first = [BUSY];
        s.read_exact(&mut first).ok()?;
        if first[0] != TAKEN {
            return None;
        }
        s.set_read_timeout(None).ok()?;
        let [code, out, err] = <[Vec<u8>; 3]>::try_from(receive(&mut s).ok()?).ok()?;
        Some((*code.first()?, String::from_utf8(out).ok()?, String::from_utf8(err).ok()?))
    }

    struct Job {
        stream: UnixStream,
        cwd: PathBuf,
        args: Vec<String>,
    }

    /// Read what a command asks. `None`: not something this helper can do.
    fn read_job(mut stream: UnixStream) -> Option<Job> {
        use std::os::unix::ffi::OsStringExt;
        stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        let mut parts = receive(&mut stream).ok()?.into_iter();
        let cwd = PathBuf::from(std::ffi::OsString::from_vec(parts.next()?));
        let place = parts.next()?;
        // The same folder by the same name (a command in a container may see other files).
        let m = std::fs::metadata(&cwd).ok()?;
        if place != format!("{} {}", m.dev(), m.ino()).as_bytes() {
            return None;
        }
        let args = parts.map(String::from_utf8).collect::<Result<Vec<_>, _>>().ok()?;
        stream.set_read_timeout(None).ok()?;
        Some(Job { stream, cwd, args })
    }

    fn memory() -> u64 {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        status.lines().find_map(|l| l.strip_prefix("VmRSS:")?.trim().strip_suffix(" kB")?.trim().parse::<u64>().ok()).unwrap_or(0) * 1024
    }

    pub fn serve(socket: &Path) -> ExitCode {
        stays();
        // Held while this helper lives: one per socket, and a socket left by one that was
        // killed is known to be nobody's.
        let Ok(lock) = std::fs::File::create(socket.with_extension("lock")) else { return ExitCode::FAILURE };
        if lock.try_lock().is_err() {
            return ExitCode::SUCCESS;
        }
        let _ = std::fs::write(socket.with_extension("pid"), std::process::id().to_string());
        let _ = std::fs::remove_file(socket);
        let Ok(listener) = UnixListener::bind(socket) else { return ExitCode::FAILURE };
        let working = Arc::new(AtomicBool::new(false));
        let (give, take) = mpsc::channel::<Job>();
        let busy = working.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                if busy.load(Ordering::Acquire) {
                    let _ = stream.write_all(&[BUSY]);
                    continue;
                }
                let Some(mut job) = read_job(stream) else { continue };
                busy.store(true, Ordering::Release);
                if job.stream.write_all(&[TAKEN]).is_err() {
                    busy.store(false, Ordering::Release);
                    continue;
                }
                if give.send(job).is_err() {
                    break;
                }
            }
        });
        while let Ok(job) = take.recv_timeout(IDLE) {
            let Job { mut stream, cwd, args } = job;
            // A command that is interrupted takes the work with it, as when it did it itself.
            let done = Arc::new(AtomicBool::new(false));
            if let Ok(mut watch) = stream.try_clone() {
                let done = done.clone();
                std::thread::spawn(move || {
                    let _ = watch.read(&mut [0u8]);
                    if !done.load(Ordering::Acquire) {
                        std::process::exit(1);
                    }
                });
            }
            let (mut out, mut err) = (String::new(), String::new());
            let code = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                std::env::set_current_dir(&cwd).ok().map(|_| crate::cli(args, &mut out, &mut err))
            }));
            // (A panic: nothing is answered, and the command meets it again by itself, where it
            // is seen. What is kept here may be half made, so this helper ends.)
            let Ok(Some(code)) = code else { break };
            // `ExitCode` does not say its number.
            let code = (0..=255u8).find(|&c| ExitCode::from(c) == code).unwrap_or(1);
            done.store(true, Ordering::Release);
            let _ = send(&mut stream, &[&[code], out.as_bytes(), err.as_bytes()]);
            let _ = stream.shutdown(std::net::Shutdown::Both);
            let _ = std::env::set_current_dir("/");
            if memory() > MOST_MEMORY {
                break;
            }
            working.store(false, Ordering::Release);
        }
        let _ = std::fs::remove_file(socket);
        let _ = std::fs::remove_file(socket.with_extension("pid"));
        ExitCode::SUCCESS
    }

    /// Show the helpers running, or end them.
    pub fn manage(stop: bool) {
        let mut n = 0;
        for f in folder().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path()) {
            if f.extension().is_none_or(|e| e != "pid") {
                continue;
            }
            // Only a helper holds its lock: a number left by one that was killed may be
            // another program's by now.
            let alive = std::fs::File::open(f.with_extension("lock")).is_ok_and(|l| l.try_lock().is_err());
            let Some(pid) = std::fs::read_to_string(&f).ok().and_then(|p| p.trim().parse::<u32>().ok()).filter(|_| alive) else {
                let _ = std::fs::remove_file(&f);
                continue;
            };
            n += 1;
            let mb = std::fs::read_to_string(format!("/proc/{pid}/status")).ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("VmRSS:")?.trim().strip_suffix(" kB")?.trim().parse::<u64>().ok())).unwrap_or(0) / 1024;
            if stop {
                let asked = std::process::Command::new("kill").arg(pid.to_string()).status().is_ok_and(|s| s.success());
                // Gone when its lock is free: a command run next does not meet one that is ending.
                let ended = asked && (0..500).any(|_| {
                    std::thread::sleep(Duration::from_millis(4));
                    std::fs::File::open(f.with_extension("lock")).is_ok_and(|l| l.try_lock().is_ok())
                });
                println!("{} helper {pid} ({mb} MB)", if ended { "stopped" } else { "could not stop" });
            } else {
                println!("helper {pid}: {mb} MB; ends by itself after {} minutes without a command", IDLE.as_secs() / 60);
            }
        }
        if n == 0 {
            println!("no helper is running");
        }
    }
}
