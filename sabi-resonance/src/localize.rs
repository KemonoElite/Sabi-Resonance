// Copyright 2026 KemonoElite
// SPDX-License-Identifier: GPL-3.0-only

//! Translations, from `i18n/<language>/sabi-resonance.ftl`. Same setup as a
//! cosmic-applets crate, except that the language comes from Android's
//! locale (passed in [`crate::Flags`]) instead of the desktop's `LANG`.

use i18n_embed::{
    DefaultLocalizer, LanguageLoader, Localizer,
    fluent::{FluentLanguageLoader, fluent_language_loader},
};
use rust_embed::RustEmbed;
use std::sync::LazyLock;
use unic_langid::LanguageIdentifier;

#[derive(RustEmbed)]
#[folder = "i18n/"]
struct Localizations;

pub static LANGUAGE_LOADER: LazyLock<FluentLanguageLoader> = LazyLock::new(|| {
    let loader: FluentLanguageLoader = fluent_language_loader!();

    loader
        .load_fallback_language(&Localizations)
        .expect("Error while loading fallback language");

    loader
});

#[macro_export]
macro_rules! fl {
    ($message_id:literal) => {{
        i18n_embed_fl::fl!($crate::localize::LANGUAGE_LOADER, $message_id)
    }};

    ($message_id:literal, $($args:expr),*) => {{
        i18n_embed_fl::fl!($crate::localize::LANGUAGE_LOADER, $message_id, $($args), *)
    }};
}

// Get the `Localizer` to be used for localizing this library.
pub fn localizer() -> Box<dyn Localizer> {
    Box::from(DefaultLocalizer::new(&*LANGUAGE_LOADER, &Localizations))
}

/// Picks the translation for an Android locale (a BCP 47 tag such as `de-AT`
/// or `zh-Hant-TW`; `pt_BR.UTF-8` is understood too). Unknown languages get
/// English.
pub fn localize(locale: &str) {
    let requested = requested_languages(locale);

    if let Err(error) = localizer().select(&requested) {
        tracing::warn!("Error while loading language for Sabi Resonance {error}");
    }
}

/// The languages to ask for, best first.
///
/// Chinese is decided here rather than by language negotiation: the only
/// Chinese translation is Traditional (`zh-TW`), which suits Taiwan, Hong
/// Kong and Macau but not Simplified-Chinese readers, who get English.
fn requested_languages(locale: &str) -> Vec<LanguageIdentifier> {
    let tag = locale
        .split('.')
        .next()
        .unwrap_or_default()
        .replace('_', "-");
    let lower = tag.to_ascii_lowercase();
    let mut parts = lower.split('-');
    let base = parts.next().unwrap_or_default();

    let tag = if base == "zh" {
        if parts.any(|p| matches!(p, "hant" | "tw" | "hk" | "mo")) {
            "zh-TW"
        } else {
            "en"
        }
    } else {
        tag.as_str()
    };

    tag.parse::<LanguageIdentifier>()
        .map(|lang| vec![lang])
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    static LANGUAGE: Mutex<()> = Mutex::new(());

    /// Selects a language for one test. The loader is global, so tests that
    /// read translated text hold this guard and take turns.
    pub(crate) fn language(locale: &str) -> MutexGuard<'static, ()> {
        let guard = LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner);
        localize(locale);
        guard
    }

    pub(crate) fn english() -> MutexGuard<'static, ()> {
        language("en")
    }

    #[test]
    fn picks_the_closest_translation() {
        let key = |locale: &str| {
            let _lang = language(locale);
            crate::fl!("pinch-to-zoom")
        };
        assert_eq!(key("de-AT"), "Mit zwei Fingern zoomen");
        assert_eq!(key("de_DE.UTF-8"), "Mit zwei Fingern zoomen");
        assert_eq!(key("fr-CA"), key("fr"));
        assert_eq!(key("zh-Hant-TW"), "雙指縮放");
        assert_eq!(key("zh-CN"), "Pinch to zoom");
        assert_eq!(key("xx"), "Pinch to zoom");
        assert_eq!(key(""), "Pinch to zoom");
    }

    #[test]
    fn missing_translations_fall_back_to_english() {
        // Arabic has no "Block ads" yet.
        let _ar = language("ar");
        assert_eq!(crate::fl!("block-ads"), "Block ads");
        assert_ne!(crate::fl!("settings"), "Sabi settings");
    }

    #[test]
    fn requested_languages_are_normalised() {
        let lang = |l: &str| {
            requested_languages(l)
                .first()
                .map(ToString::to_string)
                .unwrap_or_default()
        };
        assert_eq!(lang("de-AT"), "de-AT");
        assert_eq!(lang("pt_BR.UTF-8"), "pt-BR");
        assert_eq!(lang("zh-Hant-TW"), "zh-TW");
        assert_eq!(lang("zh-HK"), "zh-TW");
        assert_eq!(lang("zh-CN"), "en");
        assert_eq!(lang("zh-Hans"), "en");
        assert_eq!(lang(""), "");
    }

    #[test]
    fn every_language_only_has_known_messages() {
        let en = Localizations::get("en/sabi-resonance.ftl").expect("English strings");
        let ids = |text: &str| -> Vec<String> {
            text.lines()
                .filter(|l| !l.starts_with('#') && !l.starts_with(' '))
                .filter_map(|l| l.split_once(" = ").map(|(id, _)| id.trim().to_owned()))
                .collect()
        };
        let known = ids(std::str::from_utf8(&en.data).unwrap());
        for file in Localizations::iter() {
            let data = Localizations::get(&file).unwrap().data;
            for id in ids(std::str::from_utf8(&data).unwrap()) {
                assert!(known.contains(&id), "{file} has unknown message {id}");
            }
        }
    }
}
