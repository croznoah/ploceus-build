//! Words and names more than one crate goes by.

use ploceus_lang::ast::{File, Item};

/// What `check` can measure.
pub const MEASURES: &[&str] = &["visible", "min_wall", "volume", "width", "depth", "height", "bottom", "top", "gap", "tip_angle", "water_held", "moves", "mass", "stackup", "stackup_rss", "clearance", "overhang_area", "printed_mass", "filament", "setups", "flat_length", "flat_width"];

/// 12345.678 -> "12,345.7"
pub fn thousands(v: f64) -> String {
    let neg = v < 0.0;
    let r = (v.abs() * 10.0).round() / 10.0;
    let int = r.trunc() as u64;
    let frac = ((r - r.trunc()) * 10.0).round() as u64;
    let s = int.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if frac > 0 && int < 100_000 {
        out += &format!(".{frac}");
    }
    if neg { format!("-{out}") } else { out }
}

/// `part tube reference soft { … }`.
pub fn is_soft(it: &Item) -> bool {
    matches!(it, Item::Part(p) if p.modifiers.iter().any(|(k, _)| k.name == "soft"))
}

/// The design's parts marked `soft`: what they are pushed into, they give way to.
pub fn soft_parts(file: &File) -> Vec<&str> {
    file.items.iter().filter(|i| is_soft(i)).filter_map(|i| if let Item::Part(p) = i { Some(p.name.name.as_str()) } else { None }).collect()
}

/// A fix ending with this, then `: \`line\``, replaces an earlier feature with that line and
/// drops the refused line: both made in one.
pub const BOTH_LINES: &str = "in place of both lines";
