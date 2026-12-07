//! User settings, saved as JSON in the app's config folder.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::sync::lock;

#[expect(clippy::struct_excessive_bools, reason = "each field is an independent user switch")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Ask for the desktop site. Off by default: the web player isn't
    /// officially supported on phones, and the desktop site can fail to load
    /// in Android browsers.
    pub desktop_layout: bool,
    pub immersive_mode: bool,
    pub pinch_to_zoom: bool,
    /// The player-specific ad blocking in the bridge extension (`shields.js`
    /// and `scripts/adblock.js`). uBlock Origin has its own switch.
    pub block_ads: bool,
    /// Set once the first launch has been handled. Not a user switch, so it
    /// is left out of `toggles!`.
    pub first_run_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            desktop_layout: false,
            immersive_mode: false,
            pinch_to_zoom: false,
            block_ads: true,
            first_run_done: false,
        }
    }
}

/// The switches the settings screen can change, by JSON name.
macro_rules! toggles {
    ($($field:ident),* $(,)?) => {
        impl Settings {
            /// Reads one switch; `None` for an unknown key.
            pub fn get(&self, key: &str) -> Option<bool> {
                match key {
                    $(stringify!($field) => Some(self.$field),)*
                    _ => None,
                }
            }

            /// Flips one switch; `false` for an unknown key.
            pub fn toggle(&mut self, key: &str) -> bool {
                match key {
                    $(stringify!($field) => { self.$field = !self.$field; true })*
                    _ => false,
                }
            }
        }
    };
}

toggles!(desktop_layout, immersive_mode, pinch_to_zoom, block_ads);

/// Settings plus where they're saved.
#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
    current: Mutex<Settings>,
}

impl SettingsStore {
    /// Loads `settings.json` from `dir`, falling back to defaults.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("settings.json");
        let current =
            std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Self { path, current: Mutex::new(current) }
    }

    pub fn get(&self) -> Settings {
        *lock(&self.current)
    }

    /// Changes the settings and saves them right away.
    pub fn update(&self, f: impl FnOnce(&mut Settings)) {
        let mut settings = lock(&self.current);
        f(&mut settings);
        if let Err(e) = self.save(*settings) {
            log::warn!("could not save settings: {e}");
        }
    }

    /// Writes to a temporary file first so a crash can't leave a half-written
    /// `settings.json`.
    fn save(&self, settings: Settings) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&settings)?)?;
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
        let saved_before_the_switch: Settings = serde_json::from_str(r#"{"immersive_mode":true}"#).unwrap();
        assert!(saved_before_the_switch.block_ads);
        let s: Settings = serde_json::from_str(r#"{"block_ads":false}"#).unwrap();
        assert!(!s.block_ads);
    }

    #[test]
    fn toggle_flips_known_keys() {
        let mut s = Settings::default();
        assert!(s.toggle("immersive_mode"));
        assert_eq!(s.get("immersive_mode"), Some(true));
        assert!(s.toggle("immersive_mode"));
        assert_eq!(s.get("immersive_mode"), Some(false));
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let mut s = Settings::default();
        assert!(!s.toggle("nope"));
        assert_eq!(s.get("nope"), None);
        assert!(!s.toggle("first_run_done"));
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn missing_and_removed_fields_are_tolerated() {
        let s: Settings = serde_json::from_str(r#"{"immersive_mode":true}"#).unwrap();
        assert!(s.immersive_mode && !s.pinch_to_zoom);
        let s: Settings = serde_json::from_str(r#"{"old_key_a":true,"old_key_b":true,"pinch_to_zoom":true}"#).unwrap();
        assert!(s.pinch_to_zoom && !s.desktop_layout);
    }

    #[test]
    fn saves_and_reloads() {
        let dir = std::env::temp_dir().join(format!("sabi-settings-test-{}", std::process::id()));
        let store = SettingsStore::load(&dir);
        store.update(|s| s.immersive_mode = true);
        assert!(SettingsStore::load(&dir).get().immersive_mode);
        let _ = std::fs::remove_dir_all(dir);
    }
}
