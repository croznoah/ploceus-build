//! The shared memory file each frame is written to (layout in `proto.rs`).
//! The app maps the same file and copies a frame out when it hears of it.

use crate::proto::FRAME_HEADER;
use memmap2::MmapMut;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub struct FrameFile {
    dir: PathBuf,
    generation: u32,
    current: Option<(PathBuf, File, MmapMut)>,
    seq: u64,
}

impl FrameFile {
    pub fn new() -> Self {
        let dir = std::env::var_os(crate::proto::ENV_SHM).map(PathBuf::from).unwrap_or_else(default_dir);
        Self { dir, generation: 0, current: None, seq: 0 }
    }

    pub fn path(&self) -> &Path {
        self.current.as_ref().map(|c| c.0.as_path()).unwrap_or(Path::new(""))
    }

    /// Write one frame; returns its sequence number. A frame that does not fit
    /// moves to a new, larger file (the event names the file each time).
    pub fn write(&mut self, w: u32, h: u32, scale: f32, bgra: &[u8]) -> std::io::Result<u64> {
        let need = FRAME_HEADER + bgra.len();
        if self.current.as_ref().is_none_or(|c| c.2.len() < need) {
            self.grow(need + need / 4)?;
        }
        let (_, _, map) = self.current.as_mut().unwrap();
        let seq = unsafe { &*(map.as_ptr() as *const AtomicU64) };
        // Odd while writing; readers retry or wait for the next frame.
        self.seq += 1;
        seq.store(self.seq, Ordering::Release);
        map[8..12].copy_from_slice(&w.to_le_bytes());
        map[12..16].copy_from_slice(&h.to_le_bytes());
        map[16..20].copy_from_slice(&scale.to_le_bytes());
        map[FRAME_HEADER..need].copy_from_slice(bgra);
        self.seq += 1;
        seq.store(self.seq, Ordering::Release);
        Ok(self.seq)
    }

    fn grow(&mut self, len: usize) -> std::io::Result<()> {
        self.remove_current();
        std::fs::create_dir_all(&self.dir)?;
        self.generation += 1;
        let path = self.dir.join(format!("ploceus-browser-{}-{}.frame", std::process::id(), self.generation));
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path)?;
        file.set_len(len as u64)?;
        let map = unsafe { MmapMut::map_mut(&file)? };
        // A fresh file restarts at seq 0; the app compares paths as well.
        self.seq = 0;
        self.current = Some((path, file, map));
        Ok(())
    }

    fn remove_current(&mut self) {
        if let Some((path, file, map)) = self.current.take() {
            drop(map);
            drop(file);
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Drop for FrameFile {
    fn drop(&mut self) {
        self.remove_current();
    }
}

/// Memory-backed where the system has it (Linux /dev/shm), else the temp folder.
fn default_dir() -> PathBuf {
    let shm = Path::new("/dev/shm");
    if cfg!(target_os = "linux") && shm.is_dir() {
        shm.to_path_buf()
    } else {
        std::env::temp_dir()
    }
}
