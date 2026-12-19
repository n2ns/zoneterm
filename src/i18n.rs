use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguagePreference {
    En,
    Zh,
    #[default]
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    En,
    Zh,
}

#[cfg(windows)]
pub use crate::platform::locale::system_language;

#[cfg(not(windows))]
pub fn system_language() -> Language {
    Language::En
}

// The UI and background WSL workers share one application language.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_language(preference: LanguagePreference) {
    let language = match preference {
        LanguagePreference::System => system_language(),
        LanguagePreference::Zh => Language::Zh,
        LanguagePreference::En => Language::En,
    };
    ENGLISH.store(language == Language::En, Ordering::Relaxed);
}

pub fn language() -> Language {
    if ENGLISH.load(Ordering::Relaxed) {
        Language::En
    } else {
        Language::Zh
    }
}

// Keep both translations at the call site and type-check both format strings.
#[macro_export]
macro_rules! tr {
    ($zh:literal, $en:literal $(,)?) => {
        match $crate::i18n::language() {
            $crate::i18n::Language::Zh => $zh,
            $crate::i18n::Language::En => $en,
        }
    };
}

#[macro_export]
macro_rules! tr_fmt {
    ($zh:literal, $en:literal $(, $($args:tt)*)?) => {
        match $crate::i18n::language() {
            $crate::i18n::Language::Zh => format!($zh $(, $($args)*)?),
            $crate::i18n::Language::En => format!($en $(, $($args)*)?),
        }
    };
}

#[test]
fn language_preference_preserves_saved_choices() {
    for (tag, choice) in [
        ("zh", LanguagePreference::Zh),
        ("en", LanguagePreference::En),
        ("system", LanguagePreference::System),
    ] {
        let saved = serde_json::json!(tag);
        assert_eq!(serde_json::to_value(choice).unwrap(), saved);
        assert_eq!(
            serde_json::from_value::<LanguagePreference>(saved).unwrap(),
            choice
        );
    }
}
