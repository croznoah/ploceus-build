//! Model access: the keys the agent signs in with and the model it runs on.
//!
//! Keys are saved in Ploceus's settings folder (`~/.config/ploceus-build` and the
//! like), one line per file, readable only by the user (0600 on Unix):
//! `claude-token` (a token from `claude setup-token`, or an Anthropic API key) and
//! `openrouter-key` (the file the sidecar reads too). `agent::Session::start` hands
//! them to the sidecar in its environment. Keys are never printed or logged, and
//! never shown again once saved (only where sign-in comes from).
//!
//! The model and effort new messages run on are kept in `agent.json` there.

use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Claude,
    OpenRouter,
}

fn path(k: Key) -> Option<PathBuf> {
    crate::app::config_dir().map(|d| d.join(match k {
        Key::Claude => "claude-token",
        Key::OpenRouter => "openrouter-key",
    }))
}

/// The saved key, if any.
pub fn saved(k: Key) -> Option<String> {
    let text = std::fs::read_to_string(path(k)?).ok()?;
    let key = text.trim();
    (!key.is_empty()).then(|| key.to_string())
}

/// Whether `key` looks like a whole key (pasted in full, no spaces): an error for the user.
pub fn check(key: &str) -> Result<(), &'static str> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Paste a key first.");
    }
    if key.starts_with('•') || key.chars().any(char::is_whitespace) {
        return Err("Paste the full key without spaces.");
    }
    Ok(())
}

/// Save a key (replacing the saved one), readable only by the user.
pub fn save(k: Key, key: &str) -> Result<(), String> {
    check(key).map_err(str::to_string)?;
    save_at(&path(k).ok_or("There is no settings folder to save the key in (HOME is not set).")?, key)
}

fn save_at(p: &std::path::Path, key: &str) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    }
    // Written beside it with its permissions set first, then moved over it.
    let tmp = p.with_extension("new");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let write = |o: &std::fs::OpenOptions| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = o.open(&tmp)?;
        // (In case a leftover file had looser permissions.)
        #[cfg(unix)]
        f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        writeln!(f, "{}", key.trim())?;
        f.sync_all()?;
        std::fs::rename(&tmp, p)
    };
    write(&o).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't save the key in {}: {e}", p.display())
    })
}

/// Forget the saved key.
pub fn forget(k: Key) -> Result<(), String> {
    let Some(p) = path(k) else { return Ok(()) };
    match std::fs::remove_file(&p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Couldn't remove {}: {e}", p.display())),
        _ => Ok(()),
    }
}

/// Where the agent's Claude sign-in comes from, in the sidecar's order (a key saved
/// here first); `None` when nothing signs it in.
pub fn claude_source() -> Option<&'static str> {
    let env = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    if saved(Key::Claude).is_some() {
        return Some("the key saved here");
    }
    if env("CLAUDE_CODE_OAUTH_TOKEN") {
        return Some("CLAUDE_CODE_OAUTH_TOKEN in the environment");
    }
    if env("ANTHROPIC_API_KEY") {
        return Some("ANTHROPIC_API_KEY in the environment");
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)?;
    if std::fs::read_to_string(home.join(".config/ploceus-eval/oauth-token")).is_ok_and(|t| !t.trim().is_empty()) {
        return Some("~/.config/ploceus-eval/oauth-token");
    }
    // The Claude CLI's own login: its credentials file, or (macOS keeps the token in
    // the keychain) the account it records.
    let config = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home.join(".claude"));
    let account = || std::fs::read_to_string(home.join(".claude.json")).is_ok_and(|t| t.contains("\"oauthAccount\""));
    if config.join(".credentials.json").is_file() || account() {
        return Some("your Claude login");
    }
    None
}

/// Where the OpenRouter key comes from; `None` when there is none.
pub fn openrouter_source() -> Option<&'static str> {
    if saved(Key::OpenRouter).is_some() {
        return Some("the key saved here");
    }
    std::env::var_os("OPENROUTER_API_KEY").is_some_and(|v| !v.is_empty()).then_some("OPENROUTER_API_KEY in the environment")
}

/// Give the sidecar the saved keys (they win over the environment's).
pub fn apply(cmd: &mut Command) {
    if let Some(k) = saved(Key::Claude) {
        cmd.env_remove("CLAUDE_CODE_OAUTH_TOKEN").env_remove("ANTHROPIC_API_KEY");
        // `claude setup-token` tokens sign in as the user's subscription; others are API keys.
        cmd.env(if k.starts_with("sk-ant-oat") { "CLAUDE_CODE_OAUTH_TOKEN" } else { "ANTHROPIC_API_KEY" }, k);
    }
    if let Some(k) = saved(Key::OpenRouter) {
        cmd.env("OPENROUTER_API_KEY", k);
    }
}

// ------------------------------------------------------------------ model choice

fn choice_file() -> Option<PathBuf> {
    crate::app::config_dir().map(|d| d.join("agent.json"))
}

/// The saved (model id, effort id) for new messages.
pub fn choice() -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(choice_file()?).ok()?).ok()?;
    Some((v["model"].as_str()?.to_string(), v["effort"].as_str()?.to_string()))
}

pub fn save_choice(model: &str, effort: &str) -> Result<(), String> {
    let p = choice_file().ok_or("There is no settings folder (HOME is not set).")?;
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&p, serde_json::json!({"model": model, "effort": effort}).to_string()).map_err(|e| format!("Couldn't save {}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn keys_are_checked() {
        assert!(super::check("sk-or-v1-abc").is_ok());
        assert!(super::check("  ").is_err());
        assert!(super::check("abc def").is_err());
        assert!(super::check("••••").is_err());
    }

    #[test]
    fn keys_are_private() {
        let dir = std::env::temp_dir().join(format!("ploceus-access-{}", crate::agent::uuid()));
        let p = dir.join("sub/claude-token");
        super::save_at(&p, " sk-ant-oat01-x \n").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "sk-ant-oat01-x\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
