//! The user's display language.
use crate::i18n::Language;
use windows_sys::Win32::System::SystemServices::LANG_CHINESE;

fn language(id: u16) -> Language {
    // PRIMARYLANGID uses the low ten bits, independent of region and script.
    if u32::from(id) & 0x03ff == LANG_CHINESE {
        Language::Zh
    } else {
        Language::En
    }
}

pub fn system_language() -> Language {
    // SAFETY: This API takes no pointers and returns the current user's UI language.
    language(unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() })
}

#[test]
fn chinese_display_languages_and_english_fallback() {
    for id in [0x0804, 0x0404, 0x0c04, 0x1004, 0x1404, 0x7c04] {
        assert_eq!(language(id), Language::Zh);
    }
    for id in [0x0409, 0x0411, 0x040c, 0x041e, 0] {
        assert_eq!(language(id), Language::En);
    }
}
