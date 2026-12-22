//! The custom endpoint: OpenRouter, a company gateway or a model server on this computer, run
//! through Claude Code or Codex (`ui/agent/providers/endpoint.py`). Kept in `endpoint.json` in
//! Ploceus's settings folder, readable only by the user, since it holds the endpoint's key. The
//! sidecar is told where the file is, not what is in it; the key is never printed or shown again.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Endpoint {
    pub url: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub models: Vec<String>,
    /// "claude" or "codex": the program that does the work.
    #[serde(default)]
    pub via: String,
}

pub const OPENROUTER: &str = "https://openrouter.ai/api";

pub fn file() -> Option<PathBuf> {
    crate::app::config_dir().map(|d| d.join("endpoint.json"))
}

pub fn load() -> Option<Endpoint> {
    serde_json::from_str(&std::fs::read_to_string(file()?).ok()?).ok()
}

pub fn remove() -> Result<(), String> {
    let Some(p) = file() else { return Ok(()) };
    match std::fs::remove_file(&p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Couldn't remove {}: {e}", p.display())),
        _ => Ok(()),
    }
}

pub fn save(e: &Endpoint) -> Result<(), String> {
    save_at(&file().ok_or("There is no settings folder to save it in (HOME is not set).")?, e)
}

fn save_at(p: &Path, e: &Endpoint) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("Couldn't save {}: {e}", p.display());
    let dir = p.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(fail)?;
    // A new file beside it, the user's alone from the start (as tempfile makes them), moved over it.
    let mut f = tempfile::NamedTempFile::new_in(dir).map_err(fail)?;
    serde_json::to_writer(&mut f, e).map_err(|e| fail(e.into()))?;
    f.as_file().sync_all().map_err(fail)?;
    f.persist(p).map(|_| ()).map_err(|e| fail(e.error))
}

/// "https://host:port" of an address: what a key belongs to.
fn origin(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    format!("{scheme}://{}", rest.split(['/', '?', '#']).next().unwrap_or("")).to_lowercase()
}

/// Whether the address is on this computer or its own network, where plain http is usual.
fn nearby(url: &str) -> bool {
    let origin = origin(url);
    let host = origin.split_once("://").map_or("", |(_, h)| h);
    let host = if let Some(v6) = host.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { host.split(':').next().unwrap_or("") };
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(a)) => a.is_loopback() || a.is_private() || a.is_link_local(),
        Ok(std::net::IpAddr::V6(a)) => a.is_loopback(),
        Err(_) => host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local"),
    }
}

/// What was typed, as an endpoint, or what is wrong with it. An empty key keeps the saved one, but
/// only for the same address: a key is never sent to another.
pub fn read(url: &str, key: &str, models: &str, via: &str, saved: Option<&Endpoint>) -> Result<Endpoint, &'static str> {
    let (mut url, key) = (url.trim().trim_end_matches('/').to_string(), key.trim());
    if url.is_empty() {
        return Err("Enter the endpoint's address.");
    }
    if !url.contains("://") {
        url = format!("{}://{url}", if nearby(&format!("http://{url}")) { "http" } else { "https" });
    }
    let host = origin(&url);
    if url.chars().any(char::is_whitespace) || url.contains('@') || !(host.starts_with("https://") || host.starts_with("http://")) || host.ends_with(['/', ':']) {
        return Err("That doesn't look like a web address.");
    }
    if host.starts_with("http://") && !nearby(&url) {
        return Err("Use an https:// address, so the key and your designs are encrypted on the way.");
    }
    if key.chars().any(char::is_whitespace) {
        return Err("Paste the full key, without spaces.");
    }
    let key = match saved {
        Some(s) if key.is_empty() && origin(&s.url) == host => s.key.clone(),
        _ => key.to_string(),
    };
    let models = models.split([',', '\n', ' ']).map(str::trim).filter(|m| !m.is_empty()).map(String::from).collect();
    Ok(Endpoint { url, key, models, via: via.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_stays_with_its_address() {
        let e = read("https://openrouter.ai/api/", " k1 ", "a/b:free, c/d", "claude", None).unwrap();
        assert_eq!((e.url.as_str(), e.key.as_str(), e.models.len()), ("https://openrouter.ai/api", "k1", 2));
        assert_eq!(read("https://OpenRouter.ai/api/v1", "", "", "codex", Some(&e)).unwrap().key, "k1");
        assert_eq!(read("https://openrouter.ai.evil.com/api", "", "", "claude", Some(&e)).unwrap().key, "");
        assert_eq!(read("http://localhost:1", "", "", "claude", Some(&e)).unwrap().key, "");
    }

    #[test]
    fn plain_http_is_for_nearby_only() {
        for ok in ["http://localhost:11434", "localhost:1234/v1", "http://192.168.1.5:8000", "http://[::1]:80", "http://box.local", "example.com/v1"] {
            assert!(read(ok, "", "", "claude", None).is_ok(), "{ok}");
        }
        assert_eq!(read("localhost:1234", "", "", "", None).unwrap().url, "http://localhost:1234");
        assert_eq!(read("example.com", "", "", "", None).unwrap().url, "https://example.com");
        for bad in ["http://example.com", "http://localhost.evil.com", "http://127.0.0.1.evil.com", "http://localhost@evil.com", "ftp://x", "https://", "", "a b"] {
            assert!(read(bad, "", "", "claude", None).is_err(), "{bad}");
        }
    }

    #[test]
    fn it_is_saved_for_the_user_alone() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub/endpoint.json");
        let e = Endpoint { url: "https://x".into(), key: "k".into(), models: vec!["m".into()], via: "codex".into() };
        save_at(&p, &e).unwrap();
        save_at(&p, &e).unwrap();
        assert_eq!(serde_json::from_str::<Endpoint>(&std::fs::read_to_string(&p).unwrap()).unwrap(), e);
        assert_eq!(std::fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&p).unwrap().permissions()) & 0o777, 0o600);
    }
}
