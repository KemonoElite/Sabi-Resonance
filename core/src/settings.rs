//! User settings, saved as JSON in the app's config folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Ask Spotify for its desktop site. Off by default: Spotify's web
    /// player isn't officially supported on phones, and reports say the
    /// desktop site can fail to load in Android browsers.
    pub desktop_layout: bool,
    pub immersive_mode: bool,
    pub pinch_to_zoom: bool,
    /// Spotify-specific ad blocking in the page (see the bridge extension's
    /// `scripts/adblock.js`). On by default. uBlock Origin is separate and
    /// has its own switch in its dashboard.
    pub block_ads: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { desktop_layout: false, immersive_mode: false, pinch_to_zoom: false, block_ads: true }
    }
}

/// The toggles the settings screen can change, by JSON name.
macro_rules! toggles {
    ($($field:ident),* $(,)?) => {
        impl Settings {
            /// Reads one toggle. `None` for an unknown key.
            pub fn get(&self, key: &str) -> Option<bool> {
                match key {
                    $(stringify!($field) => Some(self.$field),)*
                    _ => None,
                }
            }

            /// Sets one toggle. Returns false for an unknown key.
            pub fn set(&mut self, key: &str, value: bool) -> bool {
                match key {
                    $(stringify!($field) => { self.$field = value; true })*
                    _ => false,
                }
            }
        }
    };
}

toggles!(desktop_layout, immersive_mode, pinch_to_zoom, block_ads);

/// Settings plus where they're saved.
pub struct SettingsStore {
    path: PathBuf,
    current: Mutex<Settings>,
}

impl SettingsStore {
    /// Loads `settings.json` from `dir`, falling back to defaults.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("settings.json");
        let current = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { path, current: Mutex::new(current) }
    }

    pub fn get(&self) -> Settings {
        self.current.lock().unwrap().clone()
    }

    /// Changes the settings and saves them right away.
    pub fn update(&self, f: impl FnOnce(&mut Settings)) -> Settings {
        let mut s = self.current.lock().unwrap();
        f(&mut s);
        if let Err(e) = self.save(&s) {
            log::warn!("could not save settings: {e}");
        }
        s.clone()
    }

    fn save(&self, s: &Settings) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
        std::fs::rename(tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_phone_friendly_ones() {
        let s = Settings::default();
        assert!(!s.desktop_layout && !s.immersive_mode && !s.pinch_to_zoom);
    }

    #[test]
    fn ad_blocking_is_on_by_default_and_for_old_settings_files() {
        assert!(Settings::default().block_ads);
        // A settings.json saved before the switch existed gets the default.
        let s: Settings = serde_json::from_str(r#"{"immersive_mode":true}"#).unwrap();
        assert!(s.block_ads);
        let s: Settings = serde_json::from_str(r#"{"block_ads":false}"#).unwrap();
        assert!(!s.block_ads);
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let mut s = Settings::default();
        assert!(s.set("immersive_mode", true) && s.immersive_mode);
        assert_eq!(s.get("immersive_mode"), Some(true));
        assert!(!s.set("nope", true));
        assert_eq!(s.get("nope"), None);
    }

    #[test]
    fn missing_and_old_fields_are_tolerated() {
        let s: Settings = serde_json::from_str(r#"{"immersive_mode":true}"#).unwrap();
        assert!(s.immersive_mode && !s.pinch_to_zoom);
        // A settings.json left by the Facebook version keeps its shared
        // switches and ignores the rest.
        let s: Settings = serde_json::from_str(r#"{"hide_groups":true,"revert_desktop":true,"pinch_to_zoom":true}"#).unwrap();
        assert!(s.pinch_to_zoom && !s.desktop_layout);
    }

    #[test]
    fn saves_and_reloads() {
        let dir = std::env::temp_dir().join(format!("sabi-test-{}", std::process::id()));
        let store = SettingsStore::load(&dir);
        store.update(|s| s.immersive_mode = true);
        assert!(SettingsStore::load(&dir).get().immersive_mode);
        let _ = std::fs::remove_dir_all(dir);
    }
}
