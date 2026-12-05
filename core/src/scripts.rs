//! Which page scripts run. The scripts themselves are files in the bridge
//! extension (`android/app/src/main/assets/extensions/bridge/scripts/`); the
//! extension asks the core for this list after each page load.

use crate::settings::Settings;

struct Script {
    file: &'static str,
    enabled: fn(&Settings) -> bool,
}

/// `scripts.js` defines helpers the others use, so it goes first.
const SCRIPTS: &[Script] = &[
    Script { file: "scripts.js", enabled: |_| true },
    // Unsticks a player that says it's playing but doesn't move (always on).
    Script { file: "stall_guard.js", enabled: |_| true },
    Script { file: "adblock.js", enabled: |s| s.block_ads },
    // This script *disables* pinch-to-zoom, so it runs when zoom is off.
    Script { file: "pinch_to_zoom.js", enabled: |s| !s.pinch_to_zoom },
];

/// File names of the scripts to run, in order.
pub fn enabled(settings: &Settings) -> Vec<&'static str> {
    SCRIPTS.iter().filter(|s| (s.enabled)(settings)).map(|s| s.file).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn picks_scripts_from_settings() {
        let off = Settings { pinch_to_zoom: false, ..Default::default() };
        assert_eq!(enabled(&off), ["scripts.js", "stall_guard.js", "adblock.js", "pinch_to_zoom.js"]);
        let on = Settings { pinch_to_zoom: true, ..Default::default() };
        assert_eq!(enabled(&on), ["scripts.js", "stall_guard.js", "adblock.js"]);
    }

    #[test]
    fn the_adblock_script_follows_its_switch() {
        let off = Settings { block_ads: false, pinch_to_zoom: true, ..Default::default() };
        assert_eq!(enabled(&off), ["scripts.js", "stall_guard.js"]);
    }

    #[test]
    fn every_script_exists_in_the_extension() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../android/app/src/main/assets/extensions/bridge/scripts");
        for s in SCRIPTS {
            assert!(dir.join(s.file).is_file(), "missing {}", s.file);
        }
    }

    #[test]
    fn the_extension_has_no_unlisted_scripts() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../android/app/src/main/assets/extensions/bridge/scripts");
        for entry in std::fs::read_dir(dir).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            assert!(SCRIPTS.iter().any(|s| s.file == name), "{name} is never run");
        }
    }
}
