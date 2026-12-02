//! Translations, from `i18n/strings.json` (converted from the original
//! strings.xml files). The language follows the device.

use std::collections::HashMap;
use std::sync::OnceLock;

type Table = HashMap<String, String>;

fn all() -> &'static HashMap<String, Table> {
    static ALL: OnceLock<HashMap<String, Table>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("../i18n/strings.json")).expect("valid strings.json")
    })
}

/// The strings for one language, falling back to English.
#[derive(Clone, Copy)]
pub struct Strings {
    lang: &'static Table,
    en: &'static Table,
}

impl Strings {
    /// Picks the closest language to a BCP 47 tag (`de-AT`, `zh-Hant-TW`,
    /// `pt_BR.UTF-8`).
    pub fn for_locale(tag: &str) -> Self {
        let all = all();
        let en = &all["en"];
        let tag = tag.split('.').next().unwrap_or("").replace('_', "-").to_ascii_lowercase();
        let base = tag.split('-').next().unwrap_or("");
        let lang = if base == "zh" && ["tw", "hk", "mo", "hant"].iter().any(|r| tag.split('-').any(|p| p == *r)) {
            all.get("zh-TW")
        } else {
            all.get(base)
        };
        Self { lang: lang.unwrap_or(en), en }
    }

    /// The text for `key`; the key itself if it has no translation at all.
    pub fn get<'a>(&self, key: &'a str) -> &'a str
    where
        'static: 'a,
    {
        self.lang
            .get(key)
            .or_else(|| self.en.get(key))
            .map(String::as_str)
            .unwrap_or(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_languages() {
        assert_eq!(Strings::for_locale("de-AT").get("ok"), "OK");
        assert_eq!(Strings::for_locale("de_DE.UTF-8").get("sabi_settings"), "Sabi-Einstellungen");
        let key = "pinch_to_zoom_title";
        assert_eq!(Strings::for_locale("fr").get(key), Strings::for_locale("fr-CA").get(key));
        assert_ne!(Strings::for_locale("zh-TW").get(key), "Pinch to zoom");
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
