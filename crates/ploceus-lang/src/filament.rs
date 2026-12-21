//! Filament colours a part can be drawn in by name: `part lid color "galaxy black" {`.
//!
//! The names are the plain colour names filament is sold under; the hex is how the filament
//! looks printed, under daylight (sparkle and silk sheen are not drawn). A name is matched
//! without case, spaces, `-` or `_`; a near miss gets a "did you mean".

/// (name, `#rrggbb`).
pub const FILAMENTS: &[(&str, &str)] = &[
    ("galaxy black", "#26262b"),
    ("jet black", "#161617"),
    ("matte black", "#202020"),
    ("charcoal grey", "#3b3d40"),
    ("space grey", "#5a5e64"),
    ("galaxy silver", "#9ea2a6"),
    ("silver", "#aeb2b6"),
    ("light grey", "#c4c6c8"),
    ("signal white", "#f1f1ec"),
    ("ivory white", "#ece3cc"),
    ("natural", "#e4dfcf"),
    ("bone white", "#e3d9c2"),
    ("signal red", "#c62028"),
    ("lipstick red", "#a91530"),
    ("burgundy", "#6e1d2b"),
    ("orange", "#f06a1d"),
    ("prusa orange", "#fa6831"),
    ("terracotta", "#bf6440"),
    ("sunflower yellow", "#f5c117"),
    ("lemon yellow", "#f2e14a"),
    ("gold", "#c8a23c"),
    ("copper", "#b4693a"),
    ("bronze", "#8a6a3b"),
    ("wood", "#b48a5c"),
    ("chocolate brown", "#563827"),
    ("lime green", "#7bc143"),
    ("mint green", "#93d6b8"),
    ("forest green", "#2f6a3a"),
    ("olive green", "#5e6b33"),
    ("army green", "#4b5320"),
    ("teal", "#1d8a8a"),
    ("sky blue", "#79b6e4"),
    ("azure blue", "#2f7fc2"),
    ("royal blue", "#2446a4"),
    ("navy blue", "#1e2a52"),
    ("galaxy purple", "#4b2e6e"),
    ("purple", "#6a3d9f"),
    ("lavender", "#b5a3d8"),
    ("pastel pink", "#f2b4c8"),
    ("pink", "#ef8db2"),
    ("magenta", "#c3207b"),
];

fn key(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, ' ' | '-' | '_')).flat_map(char::to_lowercase).collect()
}

/// The hex of a filament colour name (`"Galaxy Black"`, `"galaxy-black"`).
pub fn lookup(name: &str) -> Option<&'static str> {
    let k = key(name);
    FILAMENTS.iter().find(|(n, _)| key(n) == k).map(|(_, h)| *h)
}

/// The name of a filament colour by its hex (`"#26262b"` -> `"galaxy black"`).
pub fn name_of(hex: &str) -> Option<&'static str> {
    let h = hex.trim().to_ascii_lowercase();
    FILAMENTS.iter().find(|(_, x)| *x == h).map(|(n, _)| *n)
}

/// The closest filament name to a misspelt one, if it is close (a few letters off).
pub fn closest(name: &str) -> Option<&'static str> {
    let k = key(name);
    let (best, d) = FILAMENTS.iter().map(|(n, _)| (*n, distance(&k, &key(n)))).min_by_key(|x| x.1)?;
    (d <= 2.max(k.len() / 4)).then_some(best)
}

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut prev = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let cur = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(prev + usize::from(a[i - 1] != b[j - 1]));
            prev = cur;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_hexes_and_near_misses() {
        assert_eq!(lookup("galaxy black"), Some("#26262b"));
        assert_eq!(lookup("Galaxy-Black"), Some("#26262b"));
        assert_eq!(name_of("#26262B"), Some("galaxy black"));
        assert_eq!(lookup("galaxy blak"), None);
        assert_eq!(closest("galaxy blak"), Some("galaxy black"));
        assert_eq!(closest("sky bleu"), Some("sky blue"));
        assert_eq!(closest("tartan"), None);
        // Every entry is a valid hex and every name is unique.
        for (i, (n, h)) in FILAMENTS.iter().enumerate() {
            assert!(h.len() == 7 && h.starts_with('#') && h[1..].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{n}: {h}");
            assert!(FILAMENTS[..i].iter().all(|(m, x)| key(m) != key(n) && x != h), "{n} repeats");
        }
    }
}
