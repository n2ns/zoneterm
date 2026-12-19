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
fn windows_language(id: u16) -> Language {
    use windows_sys::Win32::System::SystemServices::LANG_CHINESE;

    // PRIMARYLANGID uses the low ten bits, independent of region and script.
    if u32::from(id) & 0x03ff == LANG_CHINESE {
        Language::Zh
    } else {
        Language::En
    }
}

#[cfg(windows)]
pub fn system_language() -> Language {
    // SAFETY: This API takes no pointers and returns the current user's UI language.
    windows_language(unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() })
}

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

#[cfg(windows)]
#[test]
fn chinese_display_languages_and_english_fallback() {
    for id in [0x0804, 0x0404, 0x0c04, 0x1004, 0x1404, 0x7c04] {
        assert_eq!(windows_language(id), Language::Zh);
    }
    for id in [0x0409, 0x0411, 0x040c, 0x041e, 0] {
        assert_eq!(windows_language(id), Language::En);
    }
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
