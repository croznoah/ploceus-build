//! Drives plugged into the computer, and copying files to one: into a folder named after the design,
//! and written out before it is said to be safe to unplug.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, PartialEq, Debug)]
pub struct Drive {
    pub name: String,
    /// What the system knows it by ("/dev/sdb1"). Nothing for a pretend one.
    pub device: String,
    /// Where it is in the file system, if it is yet.
    pub mount: Option<PathBuf>,
    /// Bytes.
    pub free: Option<u64>,
}

/// The drives that are plugged in and can be written to. (It asks the system: not for the window's
/// thread.)
pub fn drives() -> Vec<Drive> {
    // A folder in place of a drive, to try it without one.
    if let Some(d) = std::env::var_os("PLOCEUS_USB").map(PathBuf::from) {
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return if d.is_dir() { vec![Drive { name, device: String::new(), free: free(&d), mount: Some(d) }] } else { vec![] };
    }
    system::drives()
}

/// Room left on what `at` is on.
#[cfg(unix)]
fn free(at: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(at.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: a path that ends, and room for what is said of it.
    let ok = unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0;
    #[allow(clippy::unnecessary_cast)]
    (ok && s.f_flag as u64 & libc::ST_RDONLY as u64 == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
}

#[cfg(not(unix))]
fn free(_: &Path) -> Option<u64> {
    None
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;

    /// What udev knows of a device: `E:ID_FS_LABEL=…`.
    fn known(dev: &str) -> Vec<(String, String)> {
        let text = std::fs::read_to_string(format!("/run/udev/data/b{dev}")).unwrap_or_default();
        text.lines().filter_map(|l| l.strip_prefix("E:")?.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect()
    }

    /// `\040` in a table of the kernel's is a space.
    pub(super) fn plain(s: &str) -> String {
        let b = s.as_bytes();
        let (mut out, mut i) = (vec![], 0);
        while i < b.len() {
            let code = (b[i] == b'\\').then(|| s.get(i + 1..i + 4)).flatten().and_then(|o| u8::from_str_radix(o, 8).ok());
            out.push(code.unwrap_or(b[i]));
            i += if code.is_some() { 4 } else { 1 };
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// Where each device is mounted: "8:17" and the folder.
    pub(super) fn mounts(table: &str) -> Vec<(String, PathBuf)> {
        table.lines().filter_map(|l| {
            let mut w = l.split(' ').skip(2);
            Some((w.next()?.to_string(), PathBuf::from(plain(w.nth(1)?))))
        }).collect()
    }

    pub fn drives() -> Vec<Drive> {
        let mounted = mounts(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default());
        let line = |p: PathBuf| std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default();
        let mut out = vec![];
        for disk in std::fs::read_dir("/sys/block").into_iter().flatten().flatten() {
            let at = disk.path();
            let usb = std::fs::canonicalize(&at).is_ok_and(|p| p.to_string_lossy().contains("/usb"));
            if !usb || line(at.join("size")).parse::<u64>().unwrap_or(0) == 0 {
                continue;
            }
            let model = line(at.join("device/model"));
            // Its partitions, or all of it when it has none.
            let mut of: Vec<PathBuf> = std::fs::read_dir(&at).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("partition").exists()).collect();
            of.sort();
            if of.is_empty() {
                of.push(at.clone());
            }
            let dev = |p: &PathBuf| line(p.join("dev"));
            // (Nor the disk this computer runs from, where that is a USB one.)
            let ours = |p: &Path| p == Path::new("/") || p.starts_with("/home") || p.starts_with("/boot") || p.starts_with("/usr") || p.starts_with("/var");
            if of.iter().any(|p| mounted.iter().any(|m| m.0 == dev(p) && ours(&m.1))) {
                continue;
            }
            for p in of {
                let said = known(&dev(&p));
                let get = |k: &str| said.iter().find(|s| s.0 == k).map(|s| s.1.clone());
                let mount = mounted.iter().find(|m| m.0 == dev(&p)).map(|m| m.1.clone());
                // (One to start computers from, and what has no files.)
                let boots = get("ID_PART_ENTRY_TYPE").is_some_and(|t| t == "c12a7328-f81f-11d2-ba4b-00a0c93ec93b" || t == "0xef");
                if boots || mount.is_none() && get("ID_FS_USAGE").as_deref() != Some("filesystem") {
                    continue;
                }
                let room = mount.as_deref().map(free);
                if room == Some(None) {
                    continue;
                }
                let name = get("ID_FS_LABEL_ENC").map(|l| unhex(&l)).or_else(|| get("ID_FS_LABEL")).filter(|l| !l.trim().is_empty()).unwrap_or_else(|| if model.is_empty() { "USB drive".into() } else { model.clone() });
                out.push(Drive { name, device: format!("/dev/{}", p.file_name().unwrap_or_default().to_string_lossy()), mount, free: room.flatten() });
            }
        }
        out
    }

    /// `\x20` in udev's words is a space.
    fn unhex(s: &str) -> String {
        let mut out = vec![];
        let mut rest = s;
        while let Some(i) = rest.find("\\x") {
            out.extend(rest[..i].bytes());
            match rest.get(i + 2..i + 4).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(b) => out.push(b),
                None => out.push(b'?'),
            }
            rest = rest.get(i + 4..).unwrap_or("");
        }
        out.extend(rest.bytes());
        String::from_utf8_lossy(&out).into_owned()
    }

    fn udisks(what: &str, device: &str) -> Result<(), String> {
        let out = std::process::Command::new("udisksctl").args([what, "--no-user-interaction", "-b", device]).output().map_err(|e| e.to_string())?;
        if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
    }

    pub fn mount(d: &Drive) -> Result<PathBuf, String> {
        udisks("mount", &d.device)?;
        drives().into_iter().find(|x| x.device == d.device).and_then(|x| x.mount).ok_or_else(|| "it did not open".into())
    }

    pub fn eject(d: &Drive, _: &Path) -> bool {
        udisks("unmount", &d.device).is_ok()
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;

    pub fn drives() -> Vec<Drive> {
        let mut out = vec![];
        for e in std::fs::read_dir("/Volumes").into_iter().flatten().flatten() {
            let at = e.path();
            let Ok(said) = std::process::Command::new("diskutil").arg("info").arg(&at).output() else { continue };
            let said = String::from_utf8_lossy(&said.stdout).into_owned();
            let get = |k: &str| said.lines().find_map(|l| l.trim().strip_prefix(k)?.strip_prefix(':').map(|v| v.trim().to_string())).unwrap_or_default();
            let (free, device) = (free(&at), get("Device Node"));
            if get("Protocol") == "USB" && free.is_some() {
                out.push(Drive { name: e.file_name().to_string_lossy().into_owned(), device, mount: Some(at), free });
            }
        }
        out
    }

    pub fn mount(d: &Drive) -> Result<PathBuf, String> {
        d.mount.clone().ok_or_else(|| "it did not open".into())
    }

    pub fn eject(_: &Drive, at: &Path) -> bool {
        std::process::Command::new("diskutil").arg("eject").arg(at).output().is_ok_and(|o| o.status.success())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod system {
    use super::*;

    pub fn drives() -> Vec<Drive> {
        vec![]
    }

    pub fn mount(_: &Drive) -> Result<PathBuf, String> {
        Err("it did not open".into())
    }

    pub fn eject(_: &Drive, _: &Path) -> bool {
        false
    }
}

/// How far a copy is.
#[derive(Clone, PartialEq, Debug)]
pub enum At {
    /// The file it is on, and how much of that is there, 0..1.
    File(usize, f32),
    /// All is copied, and is being written out.
    Last,
    /// Done: it may be unplugged now, or has to be ejected first.
    Done { safe: bool },
    Stopped,
    Failed(String),
}

pub struct Copy {
    pub to: Drive,
    pub folder: String,
    /// The files, by where they are in the design's exports.
    pub files: Vec<String>,
    at: Arc<Mutex<At>>,
    stop: Arc<AtomicBool>,
}

impl Copy {
    /// Copy `files` (each with its path) to `to`, in a folder called `folder`.
    pub fn start(ctx: &egui::Context, to: Drive, folder: String, files: Vec<(String, PathBuf)>) -> Copy {
        let (at, stop) = (Arc::new(Mutex::new(At::File(0, 0.0))), Arc::new(AtomicBool::new(false)));
        let c = Copy { to: to.clone(), folder: folder.clone(), files: files.iter().map(|f| f.0.clone()).collect(), at: at.clone(), stop: stop.clone() };
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("ploceus-usb".into()).spawn(move || {
            let say = |a: At| {
                *at.lock().unwrap_or_else(|e| e.into_inner()) = a;
                ctx.request_repaint();
            };
            let end = run(&to, &folder, &files, &say, &stop).unwrap_or_else(At::Failed);
            say(end);
        });
        c
    }

    pub fn at(&self) -> At {
        self.at.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn run(to: &Drive, folder: &str, files: &[(String, PathBuf)], say: &dyn Fn(At), stop: &AtomicBool) -> Result<At, String> {
    let root = match &to.mount {
        Some(m) => m.clone(),
        None => system::mount(to).map_err(|e| format!("{} could not be opened: {e}", to.name))?,
    };
    let why = |file: &str, e: std::io::Error| match e.kind() {
        std::io::ErrorKind::StorageFull => format!("{} is full", to.name),
        std::io::ErrorKind::ReadOnlyFilesystem | std::io::ErrorKind::PermissionDenied => format!("{} can't be written to", to.name),
        _ if !root.is_dir() => format!("{} was unplugged", to.name),
        _ => format!("{file} could not be copied: {e}"),
    };
    for (i, (file, from)) in files.iter().enumerate() {
        say(At::File(i, 0.0));
        let dest = root.join(folder).join(file);
        let part = dest.with_file_name(format!(".{}.part", dest.file_name().unwrap_or_default().to_string_lossy()));
        let done = (|| -> std::io::Result<bool> {
            std::fs::create_dir_all(dest.parent().unwrap_or(&root))?;
            let mut src = std::fs::File::open(from)?;
            let all = src.metadata()?.len().max(1);
            let mut out = std::fs::File::create(&part)?;
            let (mut buf, mut got) = (vec![0u8; 1 << 20], 0u64);
            loop {
                if stop.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                let n = src.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                got += n as u64;
                say(At::File(i, got as f32 / all as f32));
            }
            // (It is there when it is on the drive, not in the computer's memory.)
            out.sync_all()?;
            drop(out);
            std::fs::rename(&part, &dest)?;
            Ok(true)
        })();
        match done {
            Ok(true) => {}
            Ok(false) => {
                let _ = std::fs::remove_file(&part);
                return Ok(At::Stopped);
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                return Err(why(file, e));
            }
        }
    }
    say(At::Last);
    #[cfg(unix)]
    if let Ok(f) = std::fs::File::open(root.join(folder)) {
        let _ = f.sync_all();
    }
    Ok(At::Done { safe: to.device.is_empty() || system::eject(to, &root) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_copied_in_folders_and_over_the_last_ones() {
        let d = tempfile::tempdir().unwrap();
        let (from, stick) = (d.path().join("a.3mf"), d.path().join("stick"));
        std::fs::create_dir(&stick).unwrap();
        let to = Drive { name: "stick".into(), device: String::new(), mount: Some(stick.clone()), free: None };
        for text in ["one", "two"] {
            std::fs::write(&from, text).unwrap();
            let seen = Mutex::new(vec![]);
            let end = run(&to, "Unicorn", &[("3D printed/a.3mf".into(), from.clone())], &|a| seen.lock().unwrap().push(a), &AtomicBool::new(false));
            assert_eq!(end, Ok(At::Done { safe: true }));
            assert_eq!(*seen.lock().unwrap(), [At::File(0, 0.0), At::File(0, 1.0), At::Last]);
            assert_eq!(std::fs::read_to_string(stick.join("Unicorn/3D printed/a.3mf")).unwrap(), text);
        }
        // Stopped, or without the file, nothing half done is left.
        assert_eq!(run(&to, "B", &[("a.3mf".into(), from.clone())], &|_| {}, &AtomicBool::new(true)), Ok(At::Stopped));
        assert!(run(&to, "B", &[("b.3mf".into(), d.path().join("none"))], &|_| {}, &AtomicBool::new(false)).is_err());
        assert_eq!(std::fs::read_dir(stick.join("B")).unwrap().count(), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_table_of_mounts_is_read() {
        let table = "36 35 98:0 / / rw,noatime shared:1 - ext4 /dev/root rw\n90 35 8:17 / /run/media/me/My\\040Stick rw - vfat /dev/sdb1 rw\n";
        assert_eq!(system::mounts(table), [("98:0".to_string(), PathBuf::from("/")), ("8:17".to_string(), PathBuf::from("/run/media/me/My Stick"))]);
    }
}
