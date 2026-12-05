// Copyright 2026 KemonoElite
// SPDX-License-Identifier: GPL-3.0-only

//! Which page scripts run. The scripts themselves are files in the bridge
//! extension (`android/app/src/main/assets/extensions/bridge/scripts/`); the
//! extension asks the core for this list after each page load.

use crate::config::Config;

struct Script {
    file: &'static str,
    enabled: fn(&Config) -> bool,
}

/// `scripts.js` defines helpers the others use, so it goes first.
const SCRIPTS: &[Script] = &[
    Script {
        file: "scripts.js",
        enabled: |_| true,
    },
    Script {
        file: "adblock.js",
        enabled: |c| c.block_ads,
    },
    // This script *disables* pinch-to-zoom, so it runs when zoom is off.
    Script {
        file: "pinch_to_zoom.js",
        enabled: |c| !c.pinch_to_zoom,
    },
];

/// File names of the scripts to run, in order.
pub fn enabled(config: &Config) -> Vec<&'static str> {
    SCRIPTS
        .iter()
        .filter(|s| (s.enabled)(config))
        .map(|s| s.file)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn scripts_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../android/app/src/main/assets/extensions/bridge/scripts")
    }

    #[test]
    fn picks_scripts_from_config() {
        let off = Config {
            pinch_to_zoom: false,
            ..Config::default()
        };
        assert_eq!(
            enabled(&off),
            ["scripts.js", "adblock.js", "pinch_to_zoom.js"]
        );
        let on = Config {
            pinch_to_zoom: true,
            ..Config::default()
        };
        assert_eq!(enabled(&on), ["scripts.js", "adblock.js"]);
    }

    #[test]
    fn the_adblock_script_follows_its_switch() {
        let off = Config {
            block_ads: false,
            pinch_to_zoom: true,
            ..Config::default()
        };
        assert_eq!(enabled(&off), ["scripts.js"]);
    }

    #[test]
    fn every_script_exists_in_the_extension() {
        for s in SCRIPTS {
            assert!(scripts_dir().join(s.file).is_file(), "missing {}", s.file);
        }
    }

    #[test]
    fn the_extension_has_no_unlisted_scripts() {
        for entry in std::fs::read_dir(scripts_dir()).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            assert!(
                SCRIPTS.iter().any(|s| s.file == name),
                "{name} is never run"
            );
        }
    }
}
