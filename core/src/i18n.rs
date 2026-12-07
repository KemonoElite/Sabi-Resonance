//! Translations from `i18n/strings.json`. The language follows the device.

use std::collections::HashMap;
use std::sync::OnceLock;

type Table = HashMap<String, String>;

fn all() -> &'static HashMap<String, Table> {
    static ALL: OnceLock<HashMap<String, Table>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("../i18n/strings.json")).unwrap_or_else(|e| {
            log::error!("strings.json is invalid: {e}");
            HashMap::new()
        })
    })
}

fn empty() -> &'static Table {
    static EMPTY: OnceLock<Table> = OnceLock::new();
    EMPTY.get_or_init(Table::new)
}

/// The strings for one language, falling back to English.
#[derive(Debug, Clone, Copy)]
pub struct Strings {
    lang: &'static Table,
    en: &'static Table,
}

impl Strings {
    /// Picks the closest language to a BCP 47 tag (`de-AT`, `zh-Hant-TW`,
    /// `pt_BR.UTF-8`).
    pub fn for_locale(tag: &str) -> Self {
        let all = all();
        let en = all.get("en").unwrap_or_else(|| empty());
        let tag = tag.split('.').next().unwrap_or_default().replace('_', "-").to_ascii_lowercase();
        let mut subtags = tag.split('-');
        let base = subtags.next().unwrap_or_default();
        let traditional_chinese = base == "zh" && subtags.any(|p| matches!(p, "tw" | "hk" | "mo" | "hant"));
        let lang = all.get(if traditional_chinese { "zh-TW" } else { base });
        Self { lang: lang.unwrap_or(en), en }
    }

    /// The text for `key`; the key itself if it has no translation at all.
    pub fn get<'a>(&self, key: &'a str) -> &'a str {
        self.lang.get(key).or_else(|| self.en.get(key)).map_or(key, String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_json_has_english() {
        assert!(all().get("en").is_some_and(|en| !en.is_empty()));
    }

    #[test]
    fn picks_languages() {
        assert_eq!(Strings::for_locale("de-AT").get("ok"), "OK");
        assert_eq!(Strings::for_locale("de_DE.UTF-8").get("sabi_settings"), "Sabi-Einstellungen");
        let key = "pinch_to_zoom_title";
        assert_eq!(Strings::for_locale("fr").get(key), Strings::for_locale("fr-CA").get(key));
        assert_ne!(Strings::for_locale("zh-TW").get(key), "Pinch to zoom");
        assert_eq!(Strings::for_locale("zh-Hant-HK").get(key), Strings::for_locale("zh-TW").get(key));
        assert_eq!(Strings::for_locale("zh-CN").get(key), "Pinch to zoom");
        assert_eq!(Strings::for_locale("xx").get(key), "Pinch to zoom");
    }

    #[test]
    fn falls_back_to_english_then_key() {
        assert_eq!(Strings::for_locale("en").get("no_such_key"), "no_such_key");
    }

    #[test]
    fn every_language_has_valid_keys() {
        let en = &all()["en"];
        for (lang, table) in all() {
            for key in table.keys() {
                assert!(en.contains_key(key), "{lang} has unknown key {key}");
            }
        }
    }
}
