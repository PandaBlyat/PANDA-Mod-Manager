use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A stable identifier for a mod inside the library.
///
/// Format: lowercase ASCII alphanumerics, `-`, `_`. 1-64 chars. No path
/// separators, no leading/trailing dashes. We pin this hard so mod ids can
/// double as filesystem directory names without escaping headaches.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModId(String);

impl ModId {
    pub fn new(s: impl Into<String>) -> Result<Self> {
        let s = s.into();
        if s.is_empty() || s.len() > 64 {
            return Err(Error::InvalidModId(s));
        }
        if s.starts_with('-') || s.ends_with('-') {
            return Err(Error::InvalidModId(s));
        }
        let ok = s
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        if !ok {
            return Err(Error::InvalidModId(s));
        }
        Ok(Self(s))
    }

    /// Best-effort: derive a mod id from a free-form name (e.g. an archive
    /// file name). Falls back to a generic id if nothing usable remains.
    pub fn from_name_lossy(name: &str) -> Self {
        let mut out = String::with_capacity(name.len());
        let mut last_dash = true;
        for c in name.chars() {
            let mapped = if c.is_ascii_alphanumeric() {
                Some(c.to_ascii_lowercase())
            } else if matches!(c, ' ' | '-' | '_' | '.') {
                Some('-')
            } else {
                None
            };
            if let Some(m) = mapped {
                if m == '-' {
                    if !last_dash {
                        out.push('-');
                        last_dash = true;
                    }
                } else {
                    out.push(m);
                    last_dash = false;
                }
            }
        }
        let trimmed = out.trim_matches('-');
        let candidate = if trimmed.is_empty() {
            "mod".to_string()
        } else {
            trimmed.chars().take(64).collect()
        };
        // Re-trim in case truncation left a trailing dash.
        let candidate = candidate.trim_end_matches('-').to_string();
        let candidate = if candidate.is_empty() {
            "mod".to_string()
        } else {
            candidate
        };
        Self(candidate)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ModId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_ids() {
        for s in ["foo", "foo-bar", "mod_42", "a", "abc123"] {
            ModId::new(s).expect(s);
        }
    }

    #[test]
    fn rejects_invalid_ids() {
        for s in ["", "Foo", "foo bar", "-foo", "foo-", "foo/bar", "../etc"] {
            assert!(ModId::new(s).is_err(), "should reject {s:?}");
        }
    }

    #[test]
    fn lossy_from_name_handles_typical_inputs() {
        assert_eq!(
            ModId::from_name_lossy("BaS Weapon Pack v1.2").as_str(),
            "bas-weapon-pack-v1-2"
        );
        assert_eq!(ModId::from_name_lossy("---").as_str(), "mod");
        assert_eq!(ModId::from_name_lossy("").as_str(), "mod");
        assert_eq!(
            ModId::from_name_lossy("Anomaly_Magazines_REDUX").as_str(),
            "anomaly-magazines-redux"
        );
    }
}
