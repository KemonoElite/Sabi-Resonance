//! The app's state and the commands the Android shell and the bridge
//! extension send. Every command returns a value for the caller plus a list
//! of [`Effect`]s: things only Android can do (save a file, colour the bars,
//! go back). The Kotlin side carries them out without deciding anything.

use crate::color::{self, Rgba};
use crate::i18n::Strings;
use crate::scripts;
use crate::settings::SettingsStore;
use crate::ui::{self, Back, BackAction, Overlay, PageBack, UiEvent};
use crate::urls::{self, Navigation};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

/// Where the app's own repo lives (settings footer).
pub const REPO_URL: &str = "https://github.com/KemonoElite/sabi-resonance";

/// What Android tells the core at start-up.
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    /// For settings.json.
    pub config_dir: PathBuf,
    pub identifier: String,
    pub version: String,
    /// BCP 47 tag, e.g. `de-DE`.
    #[serde(default)]
    pub locale: String,
}

/// Colour of the system bars until the page says otherwise: the player's own
/// background, so the bars blend in from the first frame.
const DEFAULT_BARS: Rgba = Rgba { r: 0x12, g: 0x12, b: 0x12, a: 255 };

/// Something for the Android side to do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    /// Colour behind the status/navigation bars; hide them when immersive.
    SystemBars { color: i32, light: bool, immersive: bool },
    /// Switch between the mobile and desktop site. `ua` is the user agent to
    /// send, or empty for GeckoView's own (see `urls::user_agent`).
    UserAgent { desktop: bool, ua: String },
    Reload,
    GoBack,
    Exit,
    /// Open in another app (browser, mail, the service's own app, …).
    OpenExternal { url: String },
    /// Show uBlock Origin's dashboard.
    OpenUblock,
    /// Ask Android to stop battery-optimising the app (the system's "Let the
    /// app always run in the background?" prompt). Sent on the first launch only.
    RequestBatteryExemption,
    Toast { text: String },
}

/// The answer to one command.
#[derive(Debug, Serialize)]
pub struct Reply {
    pub value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub effects: Vec<Effect>,
}

impl Reply {
    fn ok(value: impl Serialize, effects: Vec<Effect>) -> Self {
        Reply { value: serde_json::to_value(value).unwrap_or(Value::Null), error: None, effects }
    }

    fn error(message: impl Into<String>) -> Self {
        Reply { value: Value::Null, error: Some(message.into()), effects: Vec::new() }
    }
}

pub struct App {
    settings: SettingsStore,
    identifier: String,
    version: String,
    strings: Strings,
    /// The page's `theme-color`, mirrored onto the system bars.
    theme: Mutex<Rgba>,
    overlay: Mutex<Overlay>,
    /// When the page last said "scrolled to top"; a quick second back press exits.
    exit_armed_at: Mutex<Option<Instant>>,
}

#[derive(Deserialize)]
struct UrlArgs {
    url: String,
}

#[derive(Deserialize)]
struct KeyArgs {
    key: String,
}

#[derive(Deserialize)]
struct EventArgs {
    event: UiEvent,
}

#[derive(Deserialize)]
struct PageResultArgs {
    result: String,
    #[serde(default)]
    can_go_back: bool,
}

#[derive(Deserialize)]
struct ColorArgs {
    color: String,
}

fn args<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("bad arguments: {e}"))
}

impl App {
    pub fn new(cfg: Config) -> Self {
        App {
            settings: SettingsStore::load(&cfg.config_dir),
            identifier: cfg.identifier,
            version: cfg.version,
            strings: Strings::for_locale(&cfg.locale),
            theme: Mutex::new(DEFAULT_BARS),
            overlay: Mutex::new(Overlay::Closed),
            exit_armed_at: Mutex::new(None),
        }
    }

    /// Runs one command. Never panics on bad input; errors come back in
    /// [`Reply::error`].
    pub fn handle(&self, cmd: &str, a: Value) -> Reply {
        let result = match cmd {
            "startup" => Ok(self.startup()),
            "classify" => args::<UrlArgs>(a).map(|a| self.classify(&a.url)),
            "page_started" => Ok(self.page_started()),
            "page_scripts" => Ok(Reply::ok(scripts::enabled(&self.settings.get()), vec![])),
            "settings_open" => Ok(self.settings_open()),
            "settings_event" => args::<EventArgs>(a).map(|a| self.settings_event(a.event)),
            "back_pressed" => Ok(self.back_pressed()),
            "back_page_result" => args::<PageResultArgs>(a).map(|a| self.back_page_result(&a.result, a.can_go_back)),
            "theme_color" => args::<ColorArgs>(a).map(|a| self.theme_color(&a.color)),
            // A translated message, for toasts the app shows itself.
            "text" => args::<KeyArgs>(a).map(|a| Reply::ok(self.t(&a.key), vec![])),
            _ => Err(format!("unknown command {cmd}")),
        };
        result.unwrap_or_else(Reply::error)
    }

    fn t(&self, key: &str) -> String {
        self.strings.get(key).to_owned()
    }

    fn overlay(&self) -> Overlay {
        *self.overlay.lock().unwrap()
    }

    fn bars(&self) -> Effect {
        let theme = *self.theme.lock().unwrap();
        // The settings screen keeps the bars visible even in immersive mode.
        let immersive = self.settings.get().immersive_mode && self.overlay() == Overlay::Closed;
        Effect::SystemBars { color: theme.to_argb(), light: theme.is_light(), immersive }
    }

    /// Changes what's open; returns the bars effect when that changes them.
    fn set_overlay(&self, next: Overlay) -> Vec<Effect> {
        let was = std::mem::replace(&mut *self.overlay.lock().unwrap(), next);
        if (was == Overlay::Closed) != (next == Overlay::Closed) { vec![self.bars()] } else { vec![] }
    }

    fn render(&self, overlay: Overlay) -> String {
        let settings = self.settings.get();
        ui::Screen {
            settings: &settings,
            strings: self.strings,
            identifier: &self.identifier,
            version: &self.version,
        }
        .render(overlay)
    }

    fn startup(&self) -> Reply {
        let settings = self.settings.get();
        let desktop = settings.desktop_layout;
        let first_run = !settings.first_run_done;
        let mut effects = vec![self.bars()];
        if first_run {
            // First launch after install: open the sign-in page and ask about
            // battery optimisation. Saved right away, so later launches (and a
            // recreated activity) open the player's home page and don't ask again.
            self.settings.update(|s| s.first_run_done = true);
            effects.push(Effect::RequestBatteryExemption);
        }
        Reply::ok(
            json!({
                "desktop": desktop,
                "user_agent": urls::user_agent(desktop),
                "start": urls::start_url(first_run),
                "first_run": first_run,
            }),
            effects,
        )
    }

    /// Whether a top-level navigation may load. External links are opened
    /// in another app instead.
    fn classify(&self, url: &str) -> Reply {
        let Ok(parsed) = url::Url::parse(url) else {
            return Reply::ok("deny", vec![]);
        };
        match urls::classify(&parsed) {
            Navigation::Allow => Reply::ok("allow", vec![]),
            Navigation::Block => Reply::ok("deny", vec![]),
            Navigation::OpenExternal(link) => Reply::ok("deny", vec![Effect::OpenExternal { url: link }]),
        }
    }

    /// A new page has none of our UI on it yet.
    fn page_started(&self) -> Reply {
        *self.exit_armed_at.lock().unwrap() = None;
        Reply::ok(Value::Null, self.set_overlay(Overlay::Closed))
    }

    fn settings_open(&self) -> Reply {
        let effects = self.set_overlay(Overlay::Main);
        Reply::ok(self.render(Overlay::Main), effects)
    }

    /// A tap on the settings screen. Returns the new HTML, or null to close it.
    fn settings_event(&self, event: UiEvent) -> Reply {
        let overlay = self.overlay();
        if overlay == Overlay::Closed {
            return Reply::ok(Value::Null, vec![]);
        }
        let mut effects = Vec::new();
        let next = match event {
            UiEvent::Toggle { key } => {
                self.settings.update(|s| {
                    if let Some(on) = s.get(&key) {
                        s.set(&key, !on);
                    }
                });
                overlay
            }
            UiEvent::Close => Overlay::Closed,
            UiEvent::About => {
                effects.push(Effect::OpenExternal { url: REPO_URL.into() });
                overlay
            }
            UiEvent::Ublock => {
                effects.push(Effect::OpenUblock);
                overlay
            }
            UiEvent::Apply => {
                // New user agent and bars, then reload so the new set of
                // page scripts runs.
                *self.theme.lock().unwrap() = DEFAULT_BARS;
                effects.extend(self.set_overlay(Overlay::Closed));
                effects.retain(|e| !matches!(e, Effect::SystemBars { .. }));
                effects.push(self.bars());
                let desktop = self.settings.get().desktop_layout;
                effects.push(Effect::UserAgent { desktop, ua: urls::user_agent(desktop).to_owned() });
                effects.push(Effect::Reload);
                return Reply::ok(Value::Null, effects);
            }
        };
        effects.extend(self.set_overlay(next));
        let html = (next != Overlay::Closed).then(|| self.render(next));
        Reply::ok(html, effects)
    }

    /// The Android back button, first step. The value goes to the page.
    fn back_pressed(&self) -> Reply {
        let armed = *self.exit_armed_at.lock().unwrap();
        match ui::back_pressed(self.overlay(), armed, Instant::now()) {
            Back::Show(Overlay::Closed) => Reply::ok(BackAction::CloseSettings, self.set_overlay(Overlay::Closed)),
            Back::Show(next) => {
                let effects = self.set_overlay(next);
                Reply::ok(BackAction::Render { html: self.render(next) }, effects)
            }
            Back::Page => Reply::ok(BackAction::AskPage, vec![]),
            Back::Exit => Reply::ok(BackAction::Nothing, vec![Effect::Exit]),
        }
    }

    /// Second step: what the page's `backHandlerNB()` returned.
    fn back_page_result(&self, result: &str, can_go_back: bool) -> Reply {
        let effects = match ui::page_result(result, can_go_back) {
            PageBack::Scrolling => {
                *self.exit_armed_at.lock().unwrap() = Some(Instant::now());
                vec![]
            }
            PageBack::Exit => vec![Effect::Exit],
            PageBack::History => vec![Effect::GoBack],
            PageBack::Done => vec![],
        };
        Reply::ok(BackAction::Nothing, effects)
    }

    fn theme_color(&self, color: &str) -> Reply {
        let Some(c) = color::parse(color) else { return Reply::ok(Value::Null, vec![]) };
        let changed = std::mem::replace(&mut *self.theme.lock().unwrap(), c) != c;
        Reply::ok(Value::Null, if changed { vec![self.bars()] } else { vec![] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (App, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "sabi-core-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = Config {
            config_dir: dir.join("config"),
            identifier: "io.github.kemonoelite.sabiresonance".into(),
            version: "0.1.0".into(),
            locale: "en-US".into(),
        };
        (App::new(cfg), dir)
    }

    fn call(app: &App, cmd: &str, a: Value) -> Value {
        serde_json::to_value(app.handle(cmd, a)).unwrap()
    }

    #[test]
    fn startup_opens_home_with_dark_bars() {
        let (a, dir) = app();
        // The first launch has its own test; get past it.
        call(&a, "startup", json!({}));
        let r = call(&a, "startup", json!({}));
        assert_eq!(r["value"]["start"], "https://open.spotify.com/");
        assert_eq!(r["value"]["first_run"], false);
        assert_eq!(r["value"]["desktop"], false);
        assert_eq!(r["value"]["user_agent"], "");
        assert_eq!(r["effects"].as_array().unwrap().len(), 1);
        assert_eq!(r["effects"][0]["type"], "system_bars");
        assert_eq!(r["effects"][0]["color"], json!(0xFF121212u32 as i32));
        assert_eq!(r["effects"][0]["light"], false);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn first_launch_opens_login_and_asks_about_battery_once() {
        let (a, dir) = app();
        let r = call(&a, "startup", json!({}));
        assert_eq!(r["value"]["first_run"], true);
        assert_eq!(r["value"]["start"], urls::LOGIN_URL);
        let types: Vec<_> = r["effects"].as_array().unwrap().iter().map(|e| e["type"].as_str().unwrap().to_owned()).collect();
        assert_eq!(types, ["system_bars", "request_battery_exemption"]);

        // Same process again (the activity was recreated): no second prompt.
        let r = call(&a, "startup", json!({}));
        assert_eq!(r["value"]["start"], urls::HOME_URL);
        assert_eq!(r["effects"].as_array().unwrap().len(), 1);

        // A new process (app closed and reopened): the flag was saved to disk.
        let cfg = Config {
            config_dir: dir.join("config"),
            identifier: "io.github.kemonoelite.sabiresonance".into(),
            version: "0.1.0".into(),
            locale: "en-US".into(),
        };
        let reopened = App::new(cfg);
        let r = serde_json::to_value(reopened.handle("startup", json!({}))).unwrap();
        assert_eq!(r["value"]["first_run"], false);
        assert_eq!(r["value"]["start"], urls::HOME_URL);
        assert_eq!(r["effects"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn theme_color_from_the_page_replaces_the_default() {
        let (a, _) = app();
        let r = call(&a, "theme_color", json!({"color": "#1db954"}));
        assert_eq!(r["effects"][0]["color"], json!(0xFF1DB954u32 as i32));
        // Same colour again: nothing to do.
        assert!(call(&a, "theme_color", json!({"color": "#1db954"}))["effects"].as_array().unwrap().is_empty());
        // Rubbish is ignored.
        assert!(call(&a, "theme_color", json!({"color": "null"}))["effects"].as_array().unwrap().is_empty());
    }

    #[test]
    fn classify_links() {
        let (a, _) = app();
        assert_eq!(call(&a, "classify", json!({"url": "https://open.spotify.com/track/1"}))["value"], "allow");
        assert_eq!(call(&a, "classify", json!({"url": "https://m.facebook.com/x"}))["value"], "allow"); // sign-in
        let r = call(&a, "classify", json!({"url": "https://example.com/?a=1&utm_source=x"}));
        assert_eq!(r["value"], "deny");
        assert_eq!(r["effects"][0], json!({"type": "open_external", "url": "https://example.com/?a=1"}));
        assert_eq!(call(&a, "classify", json!({"url": "blob:https://open.spotify.com/1"}))["value"], "deny");
    }

    #[test]
    fn settings_flow_and_apply() {
        let (a, _) = app();
        let r = call(&a, "settings_open", json!({}));
        assert!(r["value"].as_str().unwrap().contains("data-event=\"ublock\""));
        let r = call(&a, "settings_event", json!({"event": {"type": "toggle", "key": "desktop_layout"}}));
        assert!(r["value"].as_str().unwrap().contains(r#"data-key="desktop_layout" role="switch" aria-checked="true""#));
        let r = call(&a, "settings_event", json!({"event": {"type": "ublock"}}));
        assert_eq!(r["effects"][0]["type"], "open_ublock");
        // An unknown key changes nothing and doesn't fail.
        let r = call(&a, "settings_event", json!({"event": {"type": "toggle", "key": "no_such_toggle"}}));
        assert!(r["error"].is_null());
        let r = call(&a, "settings_event", json!({"event": {"type": "apply"}}));
        assert!(r["value"].is_null());
        let types: Vec<_> = r["effects"].as_array().unwrap().iter().map(|e| e["type"].as_str().unwrap().to_owned()).collect();
        assert_eq!(types, ["system_bars", "user_agent", "reload"]);
        assert_eq!(r["effects"][1]["desktop"], true);
        assert_eq!(r["effects"][1]["ua"], "");
    }

    #[test]
    fn removed_commands_are_unknown() {
        let (a, _) = app();
        for cmd in ["save_media", "copy_image"] {
            assert!(call(&a, cmd, json!({}))["error"].as_str().unwrap().contains("unknown command"), "{cmd}");
        }
    }

    #[test]
    fn back_button_flow() {
        let (a, _) = app();
        call(&a, "settings_open", json!({}));
        assert_eq!(call(&a, "back_pressed", json!({}))["value"]["do"], "close_settings");
        assert_eq!(call(&a, "back_pressed", json!({}))["value"]["do"], "ask_page");
        let r = call(&a, "back_page_result", json!({"result": "false", "can_go_back": true}));
        assert_eq!(r["effects"][0]["type"], "go_back");
        // The page closed a dialog of its own: nothing else to do.
        let r = call(&a, "back_page_result", json!({"result": "true", "can_go_back": true}));
        assert!(r["effects"].as_array().unwrap().is_empty());
        // No history left: leave the app.
        let r = call(&a, "back_page_result", json!({"result": "false", "can_go_back": false}));
        assert_eq!(r["effects"][0]["type"], "exit");
    }

    #[test]
    fn page_scripts_follow_settings() {
        let (a, _) = app();
        let files = call(&a, "page_scripts", json!({}))["value"].clone();
        assert_eq!(files, json!(["scripts.js", "stall_guard.js", "adblock.js", "pinch_to_zoom.js"]));
        call(&a, "settings_open", json!({}));
        call(&a, "settings_event", json!({"event": {"type": "toggle", "key": "pinch_to_zoom"}}));
        let files = call(&a, "page_scripts", json!({}))["value"].clone();
        assert_eq!(files, json!(["scripts.js", "stall_guard.js", "adblock.js"]));
        // Switching ad blocking off drops its script from the next page load.
        call(&a, "settings_event", json!({"event": {"type": "toggle", "key": "block_ads"}}));
        let files = call(&a, "page_scripts", json!({}))["value"].clone();
        assert_eq!(files, json!(["scripts.js", "stall_guard.js"]));
    }

    #[test]
    fn text_is_translated() {
        let (a, _) = app();
        assert_eq!(call(&a, "text", json!({"key": "not_supported"}))["value"], a.t("not_supported"));
        assert_ne!(a.t("not_supported"), "not_supported");
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        let (a, _) = app();
        assert!(call(&a, "nope", json!({}))["error"].as_str().unwrap().contains("unknown command"));
        assert!(call(&a, "classify", json!({}))["error"].as_str().unwrap().contains("bad arguments"));
    }
}
