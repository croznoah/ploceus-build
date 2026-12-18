//! Ad and tracker blocking with Brave's engine and the EasyList and EasyPrivacy
//! lists (the app downloads them at setup and refreshes them weekly). The
//! compiled engine is cached next to the lists. Until it has loaded, nothing is
//! blocked: browsing never waits on it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};

static ENGINE: RwLock<Option<::adblock::Engine>> = RwLock::new(None);
static ENABLED: AtomicBool = AtomicBool::new(true);
static BLOCKED: AtomicU32 = AtomicU32::new(0);
static PAGE: OnceLock<Mutex<String>> = OnceLock::new();

pub const LISTS: &[&str] = &["easylist.txt", "easyprivacy.txt"];
const CACHE: &str = "engine.dat";

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn blocked() -> u32 {
    BLOCKED.load(Ordering::Relaxed)
}

pub fn reset_count() {
    BLOCKED.store(0, Ordering::Relaxed);
}

/// The page requests come from (filters such as `$third-party` need it).
pub fn set_page(url: &str) {
    *PAGE.get_or_init(Default::default).lock().unwrap() = url.to_string();
}

pub fn should_block(url: &str, kind: &str) -> bool {
    if !enabled() || !url.starts_with("http") {
        return false;
    }
    let Ok(engine) = ENGINE.read() else { return false };
    let Some(engine) = engine.as_ref() else { return false };
    let page = PAGE.get_or_init(Default::default).lock().unwrap().clone();
    let Ok(req) = ::adblock::request::Request::new(url, if page.is_empty() { url } else { &page }, kind, "GET") else { return false };
    let hit = engine.check_network_request(&req).should_block();
    if hit {
        BLOCKED.fetch_add(1, Ordering::Relaxed);
    }
    hit
}

pub fn load_in_background(dir: PathBuf) {
    std::thread::spawn(move || match load(&dir) {
        Ok(engine) => *ENGINE.write().unwrap() = Some(engine),
        Err(e) => crate::log(format!("ad blocker off: {e}")),
    });
}

fn load(dir: &Path) -> Result<::adblock::Engine, String> {
    let newest_list = LISTS
        .iter()
        .filter_map(|l| std::fs::metadata(dir.join(l)).and_then(|m| m.modified()).ok())
        .max()
        .ok_or("no filter lists yet")?;
    let cache = dir.join(CACHE);
    if let Ok(meta) = std::fs::metadata(&cache)
        && meta.modified().is_ok_and(|t| t >= newest_list)
        && let Ok(bytes) = std::fs::read(&cache)
    {
        let mut engine = ::adblock::Engine::default();
        if engine.deserialize(&bytes).is_ok() {
            return Ok(engine);
        }
    }
    let mut set = ::adblock::lists::FilterSet::new(false);
    for list in LISTS {
        if let Ok(text) = std::fs::read_to_string(dir.join(list)) {
            set.add_filter_list(text, ::adblock::lists::ParseOptions::default());
        }
    }
    let engine = ::adblock::Engine::new_with_filter_set(set);
    let tmp = dir.join(format!("{CACHE}.tmp"));
    if std::fs::write(&tmp, engine.serialize()).is_ok() {
        let _ = std::fs::rename(&tmp, &cache);
    }
    Ok(engine)
}
