//! The model and effort new messages run on, kept in `agent.json` in Ploceus's settings folder
//! (`~/.config/ploceus-build` and the like).

use std::path::PathBuf;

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
