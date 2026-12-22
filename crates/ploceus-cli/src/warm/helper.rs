//! The helper and the command that asks it: see the parent module.

use super::sys::{self, Stream};
use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

/// The first byte of a helper's answer.
const TAKEN: u8 = 1;
const BUSY: u8 = 0;

/// The folder of the sockets: made for this user alone, and not used if it is not.
fn folder() -> Option<PathBuf> {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = var("PLOCEUS_WARM_DIR").or_else(|| var("XDG_RUNTIME_DIR").map(|d| d.join("ploceus"))).or_else(|| var("HOME").map(|h| h.join(".cache/ploceus/warm")))?;
    sys::private(&dir).then_some(dir)
}

/// What makes one helper stand for another: the program file, and everything in this
/// process's surroundings a command's result or files may depend on. `None`: no helper.
fn identity() -> Option<u64> {
    let mut h = DefaultHasher::new();
    let exe = std::env::current_exe().ok()?;
    let m = std::fs::metadata(&exe).ok()?;
    (exe, sys::file_id(&m), m.len(), m.modified().ok()?).hash(&mut h);
    let mut vars: Vec<_> = std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("PLOCEUS_") || ["HOME", "XDG_CACHE_HOME", "TMPDIR", "PATH"].iter().any(|n| k == n)).collect();
    if vars.iter().any(|(k, v)| k.to_string_lossy().starts_with("PLOCEUS_") && !SETTINGS.iter().any(|s| k == s) && !(k == "PLOCEUS_WARM" && v != "off")) {
        return None;
    }
    vars.sort();
    vars.hash(&mut h);
    // Files are written with the permissions this process would give them.
    sys::file_rights().hash(&mut h);
    Some(h.finish())
}

fn send(s: &mut Stream, parts: &[&[u8]]) -> std::io::Result<()> {
    let mut b = (parts.len() as u32).to_le_bytes().to_vec();
    for p in parts {
        b.extend((p.len() as u32).to_le_bytes());
        b.extend(*p);
    }
    s.write_all(&b)
}

fn receive(s: &mut Stream) -> std::io::Result<Vec<Vec<u8>>> {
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
fn start(socket: &Path) -> Option<Stream> {
    use std::process::{Command, Stdio};
    let mut c = Command::new(std::env::current_exe().ok()?);
    c.arg(SERVE).arg(socket).current_dir("/").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = sys::detached(&mut c).spawn().ok()?;
    for _ in 0..250 {
        std::thread::sleep(Duration::from_millis(2));
        if let Ok(s) = sys::connect(socket) {
            return Some(s);
        }
        // (It ends at once when another command started one at the same moment.)
        if matches!(child.try_wait(), Ok(Some(_))) {
            return sys::connect(socket).ok();
        }
    }
    None
}

/// The command's exit code, stdout and stderr from the helper; `None`: run it here.
pub fn ask(args: &[String]) -> Option<(u8, String, String)> {
    let socket = folder()?.join(format!("{:016x}", identity()?));
    if !sys::can_name(&socket) {
        return None;
    }
    let cwd = std::env::current_dir().ok()?;
    let here = std::fs::metadata(&cwd).ok()?;
    let mut s = sys::connect(&socket).ok().or_else(|| start(&socket))?;
    let place = sys::file_id(&here);
    let mut parts: Vec<&[u8]> = vec![cwd.as_os_str().as_encoded_bytes(), place.as_bytes()];
    parts.extend(args.iter().map(|a| a.as_bytes()));
    // A helper says at once whether it takes the command.
    s.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    send(&mut s, &parts).ok()?;
    let mut first = [BUSY];
    s.read_exact(&mut first).ok()?;
    if first[0] != TAKEN {
        return None;
    }
    // (Refused on macOS when the helper has answered and closed already: all is here to read.)
    let _ = s.set_read_timeout(None);
    let [code, out, err] = <[Vec<u8>; 3]>::try_from(receive(&mut s).ok()?).ok()?;
    Some((*code.first()?, String::from_utf8(out).ok()?, String::from_utf8(err).ok()?))
}

struct Job {
    stream: Stream,
    cwd: PathBuf,
    args: Vec<String>,
}

/// Read what a command asks. `None`: not something this helper can do.
fn read_job(mut stream: Stream) -> Option<Job> {
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    let mut parts = receive(&mut stream).ok()?.into_iter();
    let cwd = sys::path(parts.next()?)?;
    let place = parts.next()?;
    // The same folder by the same name (a command in a container may see other files).
    let m = std::fs::metadata(&cwd).ok()?;
    if place != sys::file_id(&m).as_bytes() {
        return None;
    }
    let args = parts.map(String::from_utf8).collect::<Result<Vec<_>, _>>().ok()?;
    stream.set_read_timeout(None).ok()?;
    Some(Job { stream, cwd, args })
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
    let Ok(listener) = sys::listen(socket) else { return ExitCode::FAILURE };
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
        if sys::memory(std::process::id()) > MOST_MEMORY {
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
        let mb = sys::memory(pid) >> 20;
        if stop {
            let asked = sys::end(pid);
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
