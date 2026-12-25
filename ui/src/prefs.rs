//! What Settings › General keeps: one `preferences.json` in Ploceus's settings folder. Read once,
//! asked for anywhere with [`get`], and written as soon as something changes.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::app::ThemeMode;

/// Where the chat is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatPosition {
    /// A card of its own over the design, moved and sized by hand.
    Floating,
    #[default]
    Left,
    Right,
}

/// What a message sent while the agent works does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WhileWorking {
    /// Wait for the turn to end, then go as one of its own.
    Queue,
    /// Join the turn that runs.
    #[default]
    Steer,
}

impl WhileWorking {
    pub fn other(self) -> Self {
        match self {
            Self::Queue => Self::Steer,
            Self::Steer => Self::Queue,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeepAwake {
    #[default]
    Off,
    Working,
    Always,
}

/// The sizes the app can be drawn at, in percent.
pub const SCALES: [u32; 7] = [80, 90, 100, 110, 125, 150, 175];

/// The place among [`SCALES`] of the one nearest `percent`.
pub fn nearest_scale(percent: u32) -> usize {
    (0..SCALES.len()).min_by_key(|i| SCALES[*i].abs_diff(percent)).unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeMode,
    /// How large the app is drawn, in percent of its usual size here ([`crate::app::SCALE`]).
    pub scale: u32,
    pub chat: ChatPosition,
    /// How wide the chat is at the side.
    pub chat_width: f32,
    /// The floating chat: its left and top inside the editor's body, its width and height.
    /// None until it is moved.
    pub chat_float: Option<[f32; 4]>,
    pub while_working: WhileWorking,
    /// When an agent finishes or needs the user, and they are not looking at its chat.
    pub notify: bool,
    pub sounds: bool,
    pub keep_awake: KeepAwake,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Light,
            scale: 100,
            chat: Default::default(),
            chat_width: 392.0,
            chat_float: None,
            while_working: Default::default(),
            notify: true,
            sounds: true,
            keep_awake: Default::default(),
        }
    }
}

fn file() -> Option<PathBuf> {
    crate::app::config_dir().map(|d| d.join("preferences.json"))
}

fn read(p: &Path) -> Prefs {
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn cell() -> &'static Mutex<Prefs> {
    static P: OnceLock<Mutex<Prefs>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(if fixed() { Prefs::default() } else { file().map(|f| read(&f)).unwrap_or_default() }))
}

/// Screenshot scenes and tests always start from the defaults, and keep nothing.
fn fixed() -> bool {
    cfg!(test) || std::env::var_os("PLOCEUS_SCENE").is_some()
}

pub fn get() -> Prefs {
    *cell().lock().unwrap_or_else(|e| e.into_inner())
}

/// Change something, and keep it.
pub fn set(change: impl FnOnce(&mut Prefs)) {
    let before = get();
    hold(change);
    if get() != before {
        keep();
    }
}

/// Change something for now (it is still moving); [`keep`] writes it.
pub fn hold(change: impl FnOnce(&mut Prefs)) {
    change(&mut cell().lock().unwrap_or_else(|e| e.into_inner()));
}

pub fn keep() {
    if fixed() {
        return;
    }
    let p = get();
    if let Some(f) = file()
        && let Err(e) = write(&f, &p)
    {
        eprintln!("[settings] couldn't save {}: {e}", f.display());
    }
}

fn write(f: &Path, p: &Prefs) -> std::io::Result<()> {
    let dir = f.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut t = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut t, p)?;
    t.persist(f).map(|_| ()).map_err(|e| e.error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_and_read_back() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a/preferences.json");
        let p = Prefs { theme: ThemeMode::Dark, scale: 125, chat: ChatPosition::Floating, chat_width: 610.0, chat_float: Some([1.0, 2.0, 400.0, 500.0]), while_working: WhileWorking::Queue, notify: false, keep_awake: KeepAwake::Working, ..Default::default() };
        write(&f, &p).unwrap();
        assert_eq!(read(&f), p);
        // An older or newer file: what it has is kept, the rest is the default.
        std::fs::write(&f, r#"{"chat": "right", "something_new": 3}"#).unwrap();
        assert_eq!(read(&f), Prefs { chat: ChatPosition::Right, ..Default::default() });
        std::fs::write(&f, "not json").unwrap();
        assert_eq!(read(&f), Prefs::default());
        // (Written by hand, it need not be one of those there are.)
        assert_eq!([0, 100, 104, 140, 900].map(|p| SCALES[nearest_scale(p)]), [80, 100, 100, 150, 175]);
    }
}
