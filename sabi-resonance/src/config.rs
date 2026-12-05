// Copyright 2026 KemonoElite
// SPDX-License-Identifier: GPL-3.0-only

//! The user's settings, saved as `settings.json` in the app's files folder.
//! Plays the part `cosmic-config` plays for an applet.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Config {
    /// Ask for the desktop site. Off by default: the web player isn't
    /// officially supported on phones, and reports say the desktop site can
    /// fail to load in Android browsers.
    pub desktop_layout: bool,
    pub immersive_mode: bool,
    pub pinch_to_zoom: bool,
    /// Player-specific ad blocking (the bridge extension's `shields.js`,
    /// which blocks requests, and `scripts/adblock.js`, which works in the
    /// page). On by default. uBlock Origin is separate and has its own switch
    /// in its dashboard.
    pub block_ads: bool,
    /// False until the first launch has been handled (sign-in page opened,
    /// battery-optimisation prompt shown). Not a [`Toggle`], so the settings
    /// screen never shows it.
    pub first_run_done: bool,
}

impl Default for Config {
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

/// The switches on the settings screen, by their JSON name (`data-key`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Toggle {
    BlockAds,
    PinchToZoom,
    DesktopLayout,
    ImmersiveMode,
    /// A key this version doesn't have: changes nothing.
    #[serde(other)]
    Unknown,
}

impl Toggle {
    /// The name the page uses for it.
    pub fn key(self) -> &'static str {
        match self {
            Self::BlockAds => "block_ads",
            Self::PinchToZoom => "pinch_to_zoom",
            Self::DesktopLayout => "desktop_layout",
            Self::ImmersiveMode => "immersive_mode",
            Self::Unknown => "",
        }
    }
}

impl Config {
    fn field(&mut self, toggle: Toggle) -> Option<&mut bool> {
        match toggle {
            Toggle::BlockAds => Some(&mut self.block_ads),
            Toggle::PinchToZoom => Some(&mut self.pinch_to_zoom),
            Toggle::DesktopLayout => Some(&mut self.desktop_layout),
            Toggle::ImmersiveMode => Some(&mut self.immersive_mode),
            Toggle::Unknown => None,
        }
    }

    pub fn is_on(&self, toggle: Toggle) -> bool {
        match toggle {
            Toggle::BlockAds => self.block_ads,
            Toggle::PinchToZoom => self.pinch_to_zoom,
            Toggle::DesktopLayout => self.desktop_layout,
            Toggle::ImmersiveMode => self.immersive_mode,
            Toggle::Unknown => false,
        }
    }

    /// Flips one switch. Returns false for [`Toggle::Unknown`].
    pub fn toggle(&mut self, toggle: Toggle) -> bool {
        self.field(toggle).map(|on| *on = !*on).is_some()
    }
}

/// Where the config is saved.
#[derive(Debug, Clone)]
pub struct ConfigFile {
    path: PathBuf,
}

impl ConfigFile {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("settings.json"),
        }
    }

    /// The saved config, or the defaults when there is none or it can't be
    /// read. Keys that aren't there get their default; unknown keys are
    /// ignored.
    pub fn load(&self) -> Config {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Writes the config, replacing the file in one step.
    pub fn save(&self, config: &Config) {
        if let Err(error) = self.write(config) {
            tracing::warn!("could not save settings: {error}");
        }
    }

    fn write(&self, config: &Config) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(config)?)?;
        std::fs::rename(tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_phone_friendly_ones() {
        let c = Config::default();
        assert!(!c.desktop_layout && !c.immersive_mode && !c.pinch_to_zoom);
    }

    #[test]
    fn ad_blocking_is_on_by_default_and_for_old_settings_files() {
        assert!(Config::default().block_ads);
        // A settings.json saved before the switch existed gets the default.
        let c: Config = serde_json::from_str(r#"{"immersive_mode":true}"#).unwrap();
        assert!(c.block_ads);
        let c: Config = serde_json::from_str(r#"{"block_ads":false}"#).unwrap();
        assert!(!c.block_ads);
    }

    #[test]
    fn toggles_flip_their_field_and_unknown_ones_nothing() {
        let mut c = Config::default();
        assert!(c.toggle(Toggle::ImmersiveMode) && c.immersive_mode);
        assert!(c.is_on(Toggle::ImmersiveMode));
        assert!(!c.toggle(Toggle::Unknown));
        assert!(!c.is_on(Toggle::Unknown));
        assert_eq!(
            c,
            Config {
                immersive_mode: true,
                ..Config::default()
            }
        );
    }

    #[test]
    fn toggle_names_match_the_config_file() {
        for t in [
            Toggle::BlockAds,
            Toggle::PinchToZoom,
            Toggle::DesktopLayout,
            Toggle::ImmersiveMode,
        ] {
            let parsed: Toggle = serde_json::from_value(serde_json::json!(t.key())).unwrap();
            assert_eq!(parsed, t);
            let json = serde_json::to_value(Config::default()).unwrap();
            assert!(json.get(t.key()).is_some(), "{}", t.key());
        }
        let unknown: Toggle = serde_json::from_str(r#""no_such_toggle""#).unwrap();
        assert_eq!(unknown, Toggle::Unknown);
    }

    #[test]
    fn missing_and_old_fields_are_tolerated() {
        let c: Config = serde_json::from_str(r#"{"immersive_mode":true}"#).unwrap();
        assert!(c.immersive_mode && !c.pinch_to_zoom);
        // A settings.json with keys this version no longer has keeps its
        // shared switches and ignores the rest.
        let c: Config =
            serde_json::from_str(r#"{"old_key_a":true,"old_key_b":true,"pinch_to_zoom":true}"#)
                .unwrap();
        assert!(c.pinch_to_zoom && !c.desktop_layout);
    }

    #[test]
    fn saves_and_reloads() {
        let dir = std::env::temp_dir().join(format!("sabi-config-{}", std::process::id()));
        let file = ConfigFile::new(&dir);
        file.save(&Config {
            immersive_mode: true,
            ..Config::default()
        });
        assert!(ConfigFile::new(&dir).load().immersive_mode);
        let _ = std::fs::remove_dir_all(dir);
    }
}
