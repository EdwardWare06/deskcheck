//! The registry of supported programming languages, embedded at build time
//! from `languages.toml`.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Language {
    pub id: String,
    pub name: String,
    /// Monaco editor language id.
    pub monaco: String,
    pub extension: String,
    pub main_file: String,
    pub image: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub compile: Option<Vec<String>>,
    pub run: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    language: Vec<Language>,
}

static REGISTRY: OnceLock<Vec<Language>> = OnceLock::new();

/// Every supported language, in registry order.
pub fn languages() -> &'static [Language] {
    REGISTRY.get_or_init(|| {
        let registry: Registry = toml::from_str(include_str!("languages.toml"))
            .expect("embedded languages.toml is valid (checked by tests)");
        registry.language
    })
}

pub fn language(id: &str) -> Option<&'static Language> {
    languages().iter().find(|l| l.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn registry_parses_and_ids_are_unique() {
        let langs = languages();
        assert!(langs.len() >= 10);
        let ids: HashSet<_> = langs.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids.len(), langs.len(), "duplicate language id");
    }

    #[test]
    fn main_file_matches_extension() {
        for l in languages() {
            assert!(
                l.main_file.ends_with(&format!(".{}", l.extension)),
                "{}: main_file {} does not end in .{}",
                l.id,
                l.main_file,
                l.extension
            );
            assert!(!l.run.is_empty(), "{}: empty run command", l.id);
        }
    }

    #[test]
    fn required_languages_present() {
        for id in ["c", "cpp", "csharp", "java", "python", "rust"] {
            assert!(language(id).is_some(), "missing {id}");
        }
    }
}
