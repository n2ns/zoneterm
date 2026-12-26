//! The user's display language.
use crate::i18n::Language;
use std::ffi::{CStr, c_char, c_void};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFLocaleCopyPreferredLanguages() -> *const c_void;
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFStringGetCString(
        string: *const c_void,
        buffer: *mut c_char,
        size: isize,
        encoding: u32,
    ) -> u8;
    fn CFRelease(object: *const c_void);
}

const UTF8: u32 = 0x0800_0100;

// A BCP 47 tag such as zh-Hans-SG. Chinese in any script or region counts.
fn language(tag: &str) -> Language {
    if tag == "zh" || tag.starts_with("zh-") {
        Language::Zh
    } else {
        Language::En
    }
}

/// The first language in System Settings › General › Language & Region.
pub fn system_language() -> Language {
    let mut buffer = [0 as c_char; 64];
    // SAFETY: The array is owned here and released once. Its first element is a CFString
    // borrowed from the array, copied into a local buffer before the release.
    let found = unsafe {
        let languages = CFLocaleCopyPreferredLanguages();
        if languages.is_null() {
            return Language::En;
        }
        let found = CFArrayGetCount(languages) > 0
            && CFStringGetCString(
                CFArrayGetValueAtIndex(languages, 0),
                buffer.as_mut_ptr(),
                buffer.len() as isize,
                UTF8,
            ) != 0;
        CFRelease(languages);
        found
    };
    if !found {
        return Language::En;
    }
    // SAFETY: CFStringGetCString succeeded, so the buffer holds a NUL-terminated string.
    let tag = unsafe { CStr::from_ptr(buffer.as_ptr()) };
    language(&tag.to_string_lossy())
}

/// The `LANG` for local shells when ZoneTerm itself has no locale, as when it starts from the Dock.
/// The system Bash then treats input as US-ASCII. This is the value that `/etc/zprofile` sets
/// for zsh, or one that older systems have.
pub fn shell_lang() -> Option<&'static str> {
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().any(set) {
        None
    } else if std::path::Path::new("/usr/share/locale/C.UTF-8").exists() {
        Some("C.UTF-8")
    } else {
        Some("en_US.UTF-8")
    }
}

#[test]
fn chinese_display_languages_and_english_fallback() {
    for tag in ["zh", "zh-Hans", "zh-Hans-SG", "zh-Hant-TW", "zh-HK"] {
        assert_eq!(language(tag), Language::Zh);
    }
    for tag in ["en", "en-SG", "ja-JP", "zhuang", ""] {
        assert_eq!(language(tag), Language::En);
    }
}
