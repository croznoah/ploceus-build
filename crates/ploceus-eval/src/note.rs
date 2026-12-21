//! A fact the build found or simulated, with its stable code chosen where it is found.
//!
//! Notes used to be plain text, and the digest guessed each one's code from the words it starts
//! with (a note no table knew fell back to `N0999`). Now the code that writes a note names its
//! code ([`Note::new`]): there is no way to make a note without one, so no new note can fall back
//! silently. A `Note` reads as its text (`Deref<Target = str>`), so `n.starts_with(..)`,
//! `format!("{n}")` and `notes.join("\n")` work as they did on strings.

use std::borrow::Borrow;
use std::fmt;
use std::ops::Deref;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Note {
    /// Its stable code (`N0…`, listed in [`crate::codes`]).
    pub code: &'static str,
    pub text: String,
}

impl Note {
    pub fn new(code: &'static str, text: impl Into<String>) -> Note {
        debug_assert!(code.starts_with('N') && code.len() == 5, "a note's code is N plus four digits: {code}");
        Note { code, text: text.into() }
    }

    /// Notes of one kind from texts.
    pub fn all(code: &'static str, texts: impl IntoIterator<Item = String>) -> Vec<Note> {
        texts.into_iter().map(|t| Note::new(code, t)).collect()
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl Deref for Note {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl Borrow<str> for Note {
    fn borrow(&self) -> &str {
        &self.text
    }
}

impl AsRef<str> for Note {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl PartialEq<str> for Note {
    fn eq(&self, o: &str) -> bool {
        self.text == o
    }
}

impl PartialEq<&str> for Note {
    fn eq(&self, o: &&str) -> bool {
        self.text == *o
    }
}

impl PartialEq<String> for Note {
    fn eq(&self, o: &String) -> bool {
        &self.text == o
    }
}

impl From<Note> for String {
    fn from(n: Note) -> String {
        n.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_as_its_text() {
        let ns = vec![Note::new("N0100", "checked: a"), Note::new("N0110", "gaps between parts: b")];
        assert!(ns[0].starts_with("checked:"));
        assert_eq!(ns.join("\n"), "checked: a\ngaps between parts: b");
        assert_eq!(format!("{}", ns[1]), "gaps between parts: b");
        assert_eq!(ns[1].code, "N0110");
    }
}
