//! The model and effort new messages run on, and the models used lately, kept in `agent.json` in
//! Ploceus's settings folder (`~/.config/ploceus-build` and the like).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Choice {
    /// "<provider>:<model>".
    pub model: String,
    /// "default" (the CLI's own), or "low" to "max".
    pub effort: String,
    /// Models messages were sent with, the latest first.
    #[serde(default)]
    pub recent: Vec<String>,
}

fn choice_file() -> Option<PathBuf> {
    crate::app::config_dir().map(|d| d.join("agent.json"))
}

pub fn choice() -> Option<Choice> {
    serde_json::from_str(&std::fs::read_to_string(choice_file()?).ok()?).ok()
}

pub fn save_choice(c: &Choice) -> Result<(), String> {
    let p = choice_file().ok_or("There is no settings folder (HOME is not set).")?;
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&p, serde_json::to_string(c).unwrap_or_default()).map_err(|e| format!("Couldn't save {}: {e}", p.display()))
}
