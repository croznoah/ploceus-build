//! Faces of a part that are judged for what they are, not as its walls and corners.

use crate::PartModel;

/// Faces of a part that are judged for what they are, not as its walls and corners.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub feature: String,
    /// Inside a component, what the names of its faces begin with ("grip." of `knob.grip.flank`);
    /// `None`: every face of the feature.
    pub inner: Option<String>,
    pub kind: Marked,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Marked {
    /// Not judged: threads, which a tap or die cuts, and lettering, which is engraved.
    Skip,
    /// Relief on a face: a knurl is rolled or cut in one go, and none of them is a wall.
    Texture,
}

impl Mark {
    /// Whether it is of a face of `feature` whose name begins `at` (with its dot, or nothing).
    pub fn of(&self, feature: &str, at: &str) -> bool {
        self.feature == feature && self.inner.as_deref().is_none_or(|p| if p.is_empty() { at.is_empty() } else { at.starts_with(p) })
    }
}

pub fn marks(pm: &PartModel) -> Vec<Mark> {
    let own = |feature: &str, kind| Mark { feature: feature.to_string(), inner: None, kind };
    let textured = |s: &str| crate::texture::NAMES.iter().any(|n| s.strip_prefix(n).is_some_and(|r| r.starts_with(' ')));
    let lines = pm.features.iter().filter_map(|f| match &f.summary {
        s if s.starts_with("text \"") => Some(own(&f.name, Marked::Skip)),
        s if textured(s) => Some(own(&f.name, Marked::Texture)),
        _ => None,
    });
    pm.threads.iter().map(|t| own(&t.feature, Marked::Skip)).chain(lines).chain(pm.marks.iter().cloned()).collect()
}

/// The marks of a component, by the names its faces have where it is used: those of its `first`
/// feature are plain, the others begin with their own feature's.
pub fn inside(pm: &PartModel, first: &str) -> Vec<Mark> {
    let named = |m: Mark| {
        let rest = m.inner.unwrap_or_default();
        Mark { inner: Some(if m.feature == first { rest } else { format!("{}.{rest}", m.feature) }), feature: String::new(), kind: m.kind }
    };
    marks(pm).into_iter().map(named).collect()
}
