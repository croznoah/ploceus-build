//! What the app and the browser process say to each other. One JSON object per
#![allow(dead_code)] // shared with the app; each side uses part of it
//! line: commands on the browser's stdin, events on its stdout. Page pixels do
//! not go through the pipe: the browser writes each frame into a shared memory
//! file and sends a `Frame` event naming it.
//!
//! Shared by both sides: the app includes this file with `#[path]`.

use serde::{Deserialize, Serialize};

/// The Chromium build the browser is compiled against. The app downloads exactly
/// this one at setup: the browser will not load any other.
pub const CEF_VERSION: &str = "158.0.7+g8900448+chromium-158.0.8127.108";
/// The `cef_binary_*_minimal.tar.bz2` archive for each platform, its SHA-1 and size.
pub const CEF_ARCHIVES: &[(&str, &str, &str, u64)] = &[
    ("x86_64-linux", "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_linux64_minimal.tar.bz2", "8254a68ce46a6eff19c76ad964dcab5f5d50b02d", 339832832),
    ("aarch64-linux", "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_linuxarm64_minimal.tar.bz2", "3631929f252895b585ed044fa4c3ee26d1d6727d", 435642106),
    ("aarch64-macos", "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_macosarm64_minimal.tar.bz2", "065a3f6ef3b792f634a000043e66904435a40b9f", 140860980),
    ("x86_64-macos", "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_macosx64_minimal.tar.bz2", "7bbdda4e68b311ad5b62aa163b64e3afbfd870c1", 149281486),
    ("x86_64-windows", "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal.tar.bz2", "2b5634cb982bdac9463a161e009240fcb2601726", 181219954),
    ("aarch64-windows", "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windowsarm64_minimal.tar.bz2", "070e9ff0131b1e973848aebaccf9711ce5491b08", 174242410),
];
pub const CEF_CDN: &str = "https://cef-builds.spotifycdn.com";

/// Environment the app sets for the browser process.
pub const ENV_PROFILE: &str = "PLOCEUS_BROWSER_PROFILE"; // the persistent profile (cookies, cache)
pub const ENV_LISTS: &str = "PLOCEUS_BROWSER_LISTS"; // the folder with the ad block lists
pub const ENV_SHM: &str = "PLOCEUS_BROWSER_SHM"; // where to put frame files
pub const ENV_SIZE: &str = "PLOCEUS_BROWSER_SIZE"; // first view size: "w,h,scale" in points

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Cmd {
    Open { url: String },
    Nav { action: Nav },
    /// The view in points, and how many pixels a point is.
    Resize { w: u32, h: u32, scale: f32 },
    /// Hidden pages stop painting.
    Show { visible: bool },
    Focus { on: bool },
    Mouse { kind: MouseKind, x: i32, y: i32, #[serde(default)] button: Button, #[serde(default)] clicks: i32, #[serde(default)] mods: u32, #[serde(default)] dx: i32, #[serde(default)] dy: i32 },
    /// `vk` is a Windows virtual key code, `native` the platform scan code (0 if
    /// unknown), `ch` the UTF-16 unit for `Char`.
    Key { kind: KeyKind, #[serde(default)] vk: i32, #[serde(default)] native: i32, #[serde(default)] ch: u16, #[serde(default)] mods: u32 },
    /// Insert text at the caret, as typing would (IME commit).
    Text { text: String },
    /// Evaluate a JavaScript expression in the page's main world; the reply is
    /// its value as JSON.
    Eval { id: u64, code: String },
    /// Download a URL with the page's cookies into `path`, through Chromium's own
    /// network stack.
    Fetch { id: u64, url: String, #[serde(default)] referer: String, path: String, max: u64 },
    Adblock { on: bool },
    Quit,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Nav {
    Back,
    Forward,
    Reload,
    Stop,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MouseKind {
    Move,
    Down,
    Up,
    Leave,
    Wheel,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    Down,
    Up,
    Char,
}

/// CEF's event flag bits, for `mods`.
pub mod mods {
    pub const SHIFT: u32 = 1 << 1;
    pub const CTRL: u32 = 1 << 2;
    pub const ALT: u32 = 1 << 3;
    pub const LEFT_BUTTON: u32 = 1 << 4;
    pub const MIDDLE_BUTTON: u32 = 1 << 5;
    pub const RIGHT_BUTTON: u32 = 1 << 6;
    pub const COMMAND: u32 = 1 << 7;
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct PageState {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_back: bool,
    pub can_forward: bool,
    /// HTTP status of the main document, 0 before it answers.
    pub status: i32,
    /// Ads and trackers blocked since this page started loading.
    pub blocked: u32,
    pub adblock: bool,
    /// The last main-frame load error, if any ("ERR_NAME_NOT_RESOLVED").
    pub error: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum Event {
    Ready { cef: String },
    State(PageState),
    /// A new frame is in the shared memory file at `path` (see [`FRAME_HEADER`]).
    Frame { path: String, seq: u64 },
    Cursor { kind: String },
    Eval { id: u64, ok: bool, value: String },
    Fetch { id: u64, ok: bool, status: i32, mime: String, bytes: u64, error: String },
    Log { msg: String },
}

/// Frame files: a 64-byte header, then BGRA pixels, top row first, no padding.
/// Header (little endian): `seq: u64` (odd while the browser writes), `w: u32`,
/// `h: u32` in pixels, `scale: f32`. Readers copy, then check `seq` is unchanged.
pub const FRAME_HEADER: usize = 64;

/// A key on a US keyboard: its Windows virtual key code and its native code
/// on Linux (X11 keycode), Windows (scan code) and macOS (kVK). Pages read
/// `event.code` from the native code.
#[derive(Clone, Copy, Debug)]
pub struct KeyCode {
    pub vk: i32,
    pub native: i32,
}

const KEYS: &[(char, char, i32, i32, i32, i32)] = &[
    ('a', 'A', 0x41, 38, 0x1E, 0x00), ('b', 'B', 0x42, 56, 0x30, 0x0B), ('c', 'C', 0x43, 54, 0x2E, 0x08),
    ('d', 'D', 0x44, 40, 0x20, 0x02), ('e', 'E', 0x45, 26, 0x12, 0x0E), ('f', 'F', 0x46, 41, 0x21, 0x03),
    ('g', 'G', 0x47, 42, 0x22, 0x05), ('h', 'H', 0x48, 43, 0x23, 0x04), ('i', 'I', 0x49, 31, 0x17, 0x22),
    ('j', 'J', 0x4A, 44, 0x24, 0x26), ('k', 'K', 0x4B, 45, 0x25, 0x28), ('l', 'L', 0x4C, 46, 0x26, 0x25),
    ('m', 'M', 0x4D, 58, 0x32, 0x2E), ('n', 'N', 0x4E, 57, 0x31, 0x2D), ('o', 'O', 0x4F, 32, 0x18, 0x1F),
    ('p', 'P', 0x50, 33, 0x19, 0x23), ('q', 'Q', 0x51, 24, 0x10, 0x0C), ('r', 'R', 0x52, 27, 0x13, 0x0F),
    ('s', 'S', 0x53, 39, 0x1F, 0x01), ('t', 'T', 0x54, 28, 0x14, 0x11), ('u', 'U', 0x55, 30, 0x16, 0x20),
    ('v', 'V', 0x56, 55, 0x2F, 0x09), ('w', 'W', 0x57, 25, 0x11, 0x0D), ('x', 'X', 0x58, 53, 0x2D, 0x07),
    ('y', 'Y', 0x59, 29, 0x15, 0x10), ('z', 'Z', 0x5A, 52, 0x2C, 0x06),
    ('1', '!', 0x31, 10, 0x02, 0x12), ('2', '@', 0x32, 11, 0x03, 0x13), ('3', '#', 0x33, 12, 0x04, 0x14),
    ('4', '$', 0x34, 13, 0x05, 0x15), ('5', '%', 0x35, 14, 0x06, 0x17), ('6', '^', 0x36, 15, 0x07, 0x16),
    ('7', '&', 0x37, 16, 0x08, 0x1A), ('8', '*', 0x38, 17, 0x09, 0x1C), ('9', '(', 0x39, 18, 0x0A, 0x19),
    ('0', ')', 0x30, 19, 0x0B, 0x1D), ('-', '_', 0xBD, 20, 0x0C, 0x1B), ('=', '+', 0xBB, 21, 0x0D, 0x18),
    ('[', '{', 0xDB, 34, 0x1A, 0x21), (']', '}', 0xDD, 35, 0x1B, 0x1E), ('\\', '|', 0xDC, 51, 0x2B, 0x2A),
    (';', ':', 0xBA, 47, 0x27, 0x29), ('\'', '"', 0xDE, 48, 0x28, 0x27), ('`', '~', 0xC0, 49, 0x29, 0x32),
    (',', '<', 0xBC, 59, 0x33, 0x2B), ('.', '>', 0xBE, 60, 0x34, 0x2F), ('/', '?', 0xBF, 61, 0x35, 0x2C),
    (' ', ' ', 0x20, 65, 0x39, 0x31),
];

fn native(linux: i32, windows: i32, mac: i32) -> i32 {
    if cfg!(target_os = "macos") {
        mac
    } else if cfg!(windows) {
        windows
    } else {
        linux
    }
}

/// The key that types `c`, and whether Shift is held for it.
pub fn key_for_char(c: char) -> Option<(KeyCode, bool)> {
    KEYS.iter().find(|k| k.0 == c || k.1 == c).map(|k| (KeyCode { vk: k.2, native: native(k.3, k.4, k.5) }, k.1 == c && k.0 != c))
}

pub mod keys {
    use super::{KeyCode, native};
    pub fn enter() -> KeyCode { KeyCode { vk: 0x0D, native: native(36, 0x1C, 0x24) } }
    pub fn shift() -> KeyCode { KeyCode { vk: 0x10, native: native(50, 0x2A, 0x38) } }
    pub fn tab() -> KeyCode { KeyCode { vk: 0x09, native: native(23, 0x0F, 0x30) } }
    pub fn backspace() -> KeyCode { KeyCode { vk: 0x08, native: native(22, 0x0E, 0x33) } }
    pub fn escape() -> KeyCode { KeyCode { vk: 0x1B, native: native(9, 0x01, 0x35) } }
    pub fn delete() -> KeyCode { KeyCode { vk: 0x2E, native: native(119, 0x53, 0x75) } }
    pub fn left() -> KeyCode { KeyCode { vk: 0x25, native: native(113, 0x4B, 0x7B) } }
    pub fn up() -> KeyCode { KeyCode { vk: 0x26, native: native(111, 0x48, 0x7E) } }
    pub fn right() -> KeyCode { KeyCode { vk: 0x27, native: native(114, 0x4D, 0x7C) } }
    pub fn down() -> KeyCode { KeyCode { vk: 0x28, native: native(116, 0x50, 0x7D) } }
    pub fn home() -> KeyCode { KeyCode { vk: 0x24, native: native(110, 0x47, 0x73) } }
    pub fn end() -> KeyCode { KeyCode { vk: 0x23, native: native(115, 0x4F, 0x77) } }
    pub fn page_up() -> KeyCode { KeyCode { vk: 0x21, native: native(112, 0x49, 0x74) } }
    pub fn page_down() -> KeyCode { KeyCode { vk: 0x22, native: native(117, 0x51, 0x79) } }
}
