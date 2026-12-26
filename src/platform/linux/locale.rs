//! The user's display language.
use crate::i18n::Language;

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// The language of messages, by the rules of gettext: the first locale that is set applies,
/// and `LANGUAGE` overrides it unless it is the C locale.
fn language(variable: impl Fn(&str) -> Option<String>) -> Language {
    let Some(locale) = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(&variable)
    else {
        return Language::En;
    };
    // A locale such as zh_CN.UTF-8. Chinese in any region counts.
    let code = |locale: &str| {
        let end = locale.find(['_', '.', '@']).unwrap_or(locale.len());
        locale[..end].to_owned()
    };
    let base = code(&locale);
    if matches!(base.as_str(), "C" | "POSIX") {
        return Language::En;
    }
    let first = variable("LANGUAGE")
        .and_then(|list| list.split(':').find(|item| !item.is_empty()).map(code));
    if first.unwrap_or(base) == "zh" {
        Language::Zh
    } else {
        Language::En
    }
}

pub fn system_language() -> Language {
    language(variable)
}

/// The `LANG` for local shells when ZoneTerm itself has no locale, so that they do not treat input
/// as ASCII.
pub fn shell_lang() -> Option<&'static str> {
    let set = |name| variable(name).is_some();
    (!["LC_ALL", "LC_CTYPE", "LANG"].into_iter().any(set)).then_some("C.UTF-8")
}

#[test]
fn chinese_locales_and_english_fallback() {
    let detect = |set: &[(&str, &str)]| {
        language(|name| {
            let found = set.iter().find(|(key, _)| *key == name)?;
            Some(found.1.to_owned())
        })
    };
    for lang in ["zh_CN.UTF-8", "zh_TW", "zh_HK.UTF-8@hans", "zh"] {
        assert_eq!(detect(&[("LANG", lang)]), Language::Zh);
    }
    for lang in ["en_US.UTF-8", "C.UTF-8", "POSIX", "ja_JP.UTF-8", "zhuang"] {
        assert_eq!(detect(&[("LANG", lang)]), Language::En);
    }
    assert_eq!(detect(&[]), Language::En);
    let english = ("LC_ALL", "en_US.UTF-8");
    assert_eq!(detect(&[english, ("LANG", "zh_CN.UTF-8")]), Language::En);
    assert_eq!(detect(&[english, ("LANGUAGE", "zh_CN:en")]), Language::Zh);
    assert_eq!(
        detect(&[("LANG", "C.UTF-8"), ("LANGUAGE", "zh_CN")]),
        Language::En
    );
}
