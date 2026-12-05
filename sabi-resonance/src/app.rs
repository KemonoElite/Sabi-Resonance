// Copyright 2026 KemonoElite
// SPDX-License-Identifier: GPL-3.0-only

//! The app's state, the [`Message`]s the Android shell and the bridge
//! extension send, and [`App::update`].
//!
//! Every message gets a [`Reply`]: a value for the caller plus a list of
//! [`Effect`]s, things only Android can do (open a link, colour the bars, go
//! back). The Kotlin side carries them out without deciding anything, the
//! way an applet's `Task`s are carried out by the runtime.

use crate::back::{self, Back, BackAction, PageBack};
use crate::color::{self, Rgba};
use crate::config::{Config, ConfigFile};
use crate::links::{self, Navigation};
use crate::localize::LANGUAGE_LOADER;
use crate::scripts;
use crate::view::{Overlay, Screen, UiEvent};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Instant;

/// Where the app's own repo lives (settings footer).
pub const REPO_URL: &str = "https://github.com/KemonoElite/sabi-resonance";

/// Colour of the system bars until the page says otherwise: the player's own
/// background, so the bars blend in from the first frame.
const DEFAULT_BARS: Rgba = Rgba::opaque(0x12, 0x12, 0x12);

/// What Android tells the core at start-up.
#[derive(Debug, Clone, Deserialize)]
pub struct Flags {
    /// Where `settings.json` lives.
    pub config_dir: PathBuf,
    pub identifier: String,
    pub version: String,
    /// BCP 47 tag, e.g. `de-DE`.
    #[serde(default)]
    pub locale: String,
}

/// Something that happened, from the Android shell or the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// The activity started; returns where to go and how.
    Startup,
    /// May this top-level navigation load? Links to other sites are opened
    /// in another app instead.
    Classify {
        url: String,
    },
    /// A new page started loading; it has none of our UI on it yet.
    PageStarted,
    /// Which page scripts the bridge should run.
    PageScripts,
    SettingsOpen,
    /// A tap on the settings screen. Returns the new HTML, or null to close it.
    SettingsEvent(UiEvent),
    /// The Android back button, first step. The value goes to the page.
    BackPressed,
    /// Second step: what the page's `backHandlerNB()` returned.
    BackPageResult {
        result: String,
        can_go_back: bool,
    },
    /// The page's `theme-color`, mirrored onto the system bars.
    ThemeColor(String),
    /// A translated message, for toasts the app shows itself.
    Text {
        key: String,
    },
}

impl Message {
    /// Reads a message as it comes over JNI: a command name and its
    /// arguments as JSON.
    ///
    /// # Errors
    ///
    /// An unknown command, or arguments that don't fit it.
    pub fn parse(cmd: &str, args: Value) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Link {
            url: String,
        }
        #[derive(Deserialize)]
        struct Event {
            event: UiEvent,
        }
        #[derive(Deserialize)]
        struct PageResult {
            result: String,
            #[serde(default)]
            can_go_back: bool,
        }
        #[derive(Deserialize)]
        struct Color {
            color: String,
        }
        #[derive(Deserialize)]
        struct Key {
            key: String,
        }

        fn fields<T: DeserializeOwned>(v: Value) -> Result<T, String> {
            serde_json::from_value(v).map_err(|e| format!("bad arguments: {e}"))
        }

        Ok(match cmd {
            "startup" => Self::Startup,
            "classify" => Self::Classify {
                url: fields::<Link>(args)?.url,
            },
            "page_started" => Self::PageStarted,
            "page_scripts" => Self::PageScripts,
            "settings_open" => Self::SettingsOpen,
            "settings_event" => Self::SettingsEvent(fields::<Event>(args)?.event),
            "back_pressed" => Self::BackPressed,
            "back_page_result" => {
                let a = fields::<PageResult>(args)?;
                Self::BackPageResult {
                    result: a.result,
                    can_go_back: a.can_go_back,
                }
            }
            "theme_color" => Self::ThemeColor(fields::<Color>(args)?.color),
            "text" => Self::Text {
                key: fields::<Key>(args)?.key,
            },
            _ => return Err(format!("unknown command {cmd}")),
        })
    }
}

/// Something for the Android side to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    /// Colour behind the status/navigation bars; hide them when immersive.
    SystemBars {
        color: i32,
        light: bool,
        immersive: bool,
    },
    /// Switch between the mobile and desktop site. `ua` is the user agent to
    /// send, or empty for `GeckoView`'s own (see `links::user_agent`).
    UserAgent {
        desktop: bool,
        ua: String,
    },
    Reload,
    GoBack,
    Exit,
    /// Open in another app (browser, mail, the service's own app, …).
    OpenExternal {
        url: String,
    },
    /// Show uBlock Origin's dashboard.
    OpenUblock,
    /// Ask Android to stop battery-optimising the app (the system's "Let the
    /// app always run in the background?" prompt). Sent on the first launch
    /// only.
    RequestBatteryExemption,
    Toast {
        text: String,
    },
}

/// The answer to one message.
#[derive(Debug, Serialize)]
pub struct Reply {
    pub value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub effects: Vec<Effect>,
}

impl Reply {
    fn ok(value: impl Serialize, effects: Vec<Effect>) -> Self {
        Self {
            value: serde_json::to_value(value).unwrap_or(Value::Null),
            error: None,
            effects,
        }
    }

    fn none(effects: Vec<Effect>) -> Self {
        Self::ok(Value::Null, effects)
    }

    /// A failed message.
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            value: Value::Null,
            error: Some(message.into()),
            effects: Vec::new(),
        }
    }
}

/// What [`Message::Startup`] returns.
#[derive(Debug, Serialize)]
struct Launch {
    desktop: bool,
    user_agent: &'static str,
    start: &'static str,
    first_run: bool,
}

pub struct App {
    config_file: ConfigFile,
    config: Config,
    identifier: String,
    version: String,
    /// The page's `theme-color`, mirrored onto the system bars.
    theme: Rgba,
    overlay: Overlay,
    /// When the page last said "scrolled to top"; a quick second back press
    /// exits.
    exit_armed_at: Option<Instant>,
}

impl App {
    /// Loads the saved config. The language is chosen separately, with
    /// [`crate::localize`].
    #[must_use]
    pub fn new(flags: Flags) -> Self {
        let config_file = ConfigFile::new(&flags.config_dir);
        Self {
            config: config_file.load(),
            config_file,
            identifier: flags.identifier,
            version: flags.version,
            theme: DEFAULT_BARS,
            overlay: Overlay::Closed,
            exit_armed_at: None,
        }
    }

    /// Parses and runs one message as it comes over JNI. Never panics on bad
    /// input; errors come back in [`Reply::error`].
    pub fn handle(&mut self, cmd: &str, args: Value) -> Reply {
        match Message::parse(cmd, args) {
            Ok(message) => self.update(message),
            Err(error) => Reply::error(error),
        }
    }

    pub fn update(&mut self, message: Message) -> Reply {
        match message {
            Message::Startup => self.startup(),

            Message::Classify { url } => {
                let Ok(url) = url::Url::parse(&url) else {
                    return Reply::ok("deny", vec![]);
                };
                match links::classify(&url) {
                    Navigation::Allow => Reply::ok("allow", vec![]),
                    Navigation::Block => Reply::ok("deny", vec![]),
                    Navigation::OpenExternal(url) => {
                        Reply::ok("deny", vec![Effect::OpenExternal { url }])
                    }
                }
            }

            Message::PageStarted => {
                self.exit_armed_at = None;
                Reply::none(self.set_overlay(Overlay::Closed))
            }

            Message::PageScripts => Reply::ok(scripts::enabled(&self.config), vec![]),

            Message::SettingsOpen => {
                let effects = self.set_overlay(Overlay::Main);
                Reply::ok(self.view(), effects)
            }

            Message::SettingsEvent(event) => self.settings_event(event),

            Message::BackPressed => {
                match back::pressed(self.overlay, self.exit_armed_at, Instant::now()) {
                    Back::Show(Overlay::Closed) => {
                        let effects = self.set_overlay(Overlay::Closed);
                        Reply::ok(BackAction::CloseSettings, effects)
                    }
                    Back::Show(next) => {
                        let effects = self.set_overlay(next);
                        Reply::ok(BackAction::Render { html: self.view() }, effects)
                    }
                    Back::Page => Reply::ok(BackAction::AskPage, vec![]),
                    Back::Exit => Reply::ok(BackAction::Nothing, vec![Effect::Exit]),
                }
            }

            Message::BackPageResult {
                result,
                can_go_back,
            } => {
                let effects = match back::page_result(&result, can_go_back) {
                    PageBack::Scrolling => {
                        self.exit_armed_at = Some(Instant::now());
                        vec![]
                    }
                    PageBack::Exit => vec![Effect::Exit],
                    PageBack::History => vec![Effect::GoBack],
                    PageBack::Done => vec![],
                };
                Reply::ok(BackAction::Nothing, effects)
            }

            Message::ThemeColor(color) => {
                let Some(color) = color::parse(&color) else {
                    return Reply::none(vec![]);
                };
                if std::mem::replace(&mut self.theme, color) == color {
                    Reply::none(vec![])
                } else {
                    Reply::none(vec![self.bars()])
                }
            }

            Message::Text { key } => Reply::ok(text(&key), vec![]),
        }
    }

    fn startup(&mut self) -> Reply {
        let first_run = !self.config.first_run_done;
        let mut effects = vec![self.bars()];
        if first_run {
            // First launch after install: open the sign-in page and ask about
            // battery optimisation. Saved right away, so later launches (and a
            // recreated activity) open the player's home page and don't ask
            // again.
            self.update_config(|c| c.first_run_done = true);
            effects.push(Effect::RequestBatteryExemption);
        }
        let desktop = self.config.desktop_layout;
        Reply::ok(
            Launch {
                desktop,
                user_agent: links::user_agent(desktop),
                start: links::start_url(first_run),
                first_run,
            },
            effects,
        )
    }

    fn settings_event(&mut self, event: UiEvent) -> Reply {
        if self.overlay == Overlay::Closed {
            return Reply::none(vec![]);
        }
        let mut effects = Vec::new();
        let next = match event {
            UiEvent::Toggle { key } => {
                self.update_config(|c| {
                    c.toggle(key);
                });
                self.overlay
            }
            UiEvent::Close => Overlay::Closed,
            UiEvent::About => {
                effects.push(Effect::OpenExternal {
                    url: REPO_URL.into(),
                });
                self.overlay
            }
            UiEvent::Ublock => {
                effects.push(Effect::OpenUblock);
                self.overlay
            }
            UiEvent::Apply => {
                // New user agent and bars, then reload so the new set of
                // page scripts runs.
                self.theme = DEFAULT_BARS;
                self.overlay = Overlay::Closed;
                let desktop = self.config.desktop_layout;
                return Reply::none(vec![
                    self.bars(),
                    Effect::UserAgent {
                        desktop,
                        ua: links::user_agent(desktop).to_owned(),
                    },
                    Effect::Reload,
                ]);
            }
        };
        effects.extend(self.set_overlay(next));
        let html = (next != Overlay::Closed).then(|| self.view());
        Reply::ok(html, effects)
    }

    /// The settings screen as it is now.
    fn view(&self) -> String {
        Screen {
            config: &self.config,
            identifier: &self.identifier,
            version: &self.version,
        }
        .view(self.overlay)
    }

    /// Changes the config and saves it right away.
    fn update_config(&mut self, f: impl FnOnce(&mut Config)) {
        f(&mut self.config);
        self.config_file.save(&self.config);
    }

    fn bars(&self) -> Effect {
        // The settings screen keeps the bars visible even in immersive mode.
        let immersive = self.config.immersive_mode && self.overlay == Overlay::Closed;
        Effect::SystemBars {
            color: self.theme.to_argb(),
            light: self.theme.is_light(),
            immersive,
        }
    }

    /// Changes what's open; returns the bars effect when that changes them.
    fn set_overlay(&mut self, next: Overlay) -> Vec<Effect> {
        let was = std::mem::replace(&mut self.overlay, next);
        if (was == Overlay::Closed) == (next == Overlay::Closed) {
            vec![]
        } else {
            vec![self.bars()]
        }
    }
}

/// A translated message by id. The Android side still uses the old
/// `snake_case` names (`not_supported`), so `_` reads as `-`. Unknown ids
/// come back unchanged.
fn text(key: &str) -> String {
    let id = key.replace('_', "-");
    if LANGUAGE_LOADER.has(&id) {
        LANGUAGE_LOADER.get(&id)
    } else {
        key.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localize::tests::english;
    use serde_json::json;

    fn flags(dir: &std::path::Path) -> Flags {
        Flags {
            config_dir: dir.join("config"),
            identifier: "io.github.kemonoelite.sabiresonance".into(),
            version: "0.1.0".into(),
            locale: "en-US".into(),
        }
    }

    fn app() -> (App, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "sabi-resonance-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        (App::new(flags(&dir)), dir)
    }

    fn call(app: &mut App, cmd: &str, a: Value) -> Value {
        serde_json::to_value(app.handle(cmd, a)).unwrap()
    }

    fn types(reply: &Value) -> Vec<String> {
        reply["effects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["type"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    #[allow(clippy::cast_possible_wrap)]
    fn startup_opens_home_with_dark_bars() {
        let (mut a, dir) = app();
        // The first launch has its own test; get past it.
        call(&mut a, "startup", json!({}));
        let r = call(&mut a, "startup", json!({}));
        assert_eq!(r["value"]["start"], "https://open.spotify.com/");
        assert_eq!(r["value"]["first_run"], false);
        assert_eq!(r["value"]["desktop"], false);
        assert_eq!(r["value"]["user_agent"], "");
        assert_eq!(types(&r), ["system_bars"]);
        assert_eq!(r["effects"][0]["color"], json!(0xFF12_1212_u32 as i32));
        assert_eq!(r["effects"][0]["light"], false);
        assert!(r.get("error").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn first_launch_opens_login_and_asks_about_battery_once() {
        let (mut a, dir) = app();
        let r = call(&mut a, "startup", json!({}));
        assert_eq!(r["value"]["first_run"], true);
        assert_eq!(r["value"]["start"], links::LOGIN_URL);
        assert_eq!(types(&r), ["system_bars", "request_battery_exemption"]);

        // Same process again (the activity was recreated): no second prompt.
        let r = call(&mut a, "startup", json!({}));
        assert_eq!(r["value"]["start"], links::HOME_URL);
        assert_eq!(types(&r), ["system_bars"]);

        // A new process (app closed and reopened): the flag was saved to disk.
        let mut reopened = App::new(flags(&dir));
        let r = call(&mut reopened, "startup", json!({}));
        assert_eq!(r["value"]["first_run"], false);
        assert_eq!(r["value"]["start"], links::HOME_URL);
        assert_eq!(types(&r), ["system_bars"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[allow(clippy::cast_possible_wrap)]
    fn theme_color_from_the_page_replaces_the_default() {
        let (mut a, _) = app();
        let r = call(&mut a, "theme_color", json!({"color": "#1db954"}));
        assert_eq!(r["effects"][0]["color"], json!(0xFF1D_B954_u32 as i32));
        // Same colour again: nothing to do.
        let r = call(&mut a, "theme_color", json!({"color": "#1db954"}));
        assert!(types(&r).is_empty());
        // Rubbish is ignored.
        let r = call(&mut a, "theme_color", json!({"color": "null"}));
        assert!(types(&r).is_empty());
    }

    #[test]
    fn classify_links() {
        let (mut a, _) = app();
        let classify = |a: &mut App, url: &str| call(a, "classify", json!({ "url": url }));
        assert_eq!(
            classify(&mut a, "https://open.spotify.com/track/1")["value"],
            "allow"
        );
        // A sign-in provider.
        assert_eq!(
            classify(&mut a, "https://m.facebook.com/x")["value"],
            "allow"
        );
        let r = classify(&mut a, "https://example.com/?a=1&utm_source=x");
        assert_eq!(r["value"], "deny");
        assert_eq!(
            r["effects"][0],
            json!({"type": "open_external", "url": "https://example.com/?a=1"})
        );
        assert_eq!(
            classify(&mut a, "blob:https://open.spotify.com/1")["value"],
            "deny"
        );
        assert_eq!(classify(&mut a, "not a url")["value"], "deny");
    }

    #[test]
    fn settings_flow_and_apply() {
        let _en = english();
        let (mut a, _) = app();
        let r = call(&mut a, "settings_open", json!({}));
        assert!(
            r["value"]
                .as_str()
                .unwrap()
                .contains("data-event=\"ublock\"")
        );
        let r = call(
            &mut a,
            "settings_event",
            json!({"event": {"type": "toggle", "key": "desktop_layout"}}),
        );
        assert!(
            r["value"]
                .as_str()
                .unwrap()
                .contains(r#"data-key="desktop_layout" role="switch" aria-checked="true""#)
        );
        let r = call(
            &mut a,
            "settings_event",
            json!({"event": {"type": "ublock"}}),
        );
        assert_eq!(types(&r), ["open_ublock"]);
        // An unknown key changes nothing and doesn't fail.
        let r = call(
            &mut a,
            "settings_event",
            json!({"event": {"type": "toggle", "key": "no_such_toggle"}}),
        );
        assert!(r["error"].is_null());
        let r = call(
            &mut a,
            "settings_event",
            json!({"event": {"type": "apply"}}),
        );
        assert!(r["value"].is_null());
        assert_eq!(types(&r), ["system_bars", "user_agent", "reload"]);
        assert_eq!(r["effects"][1]["desktop"], true);
        assert_eq!(r["effects"][1]["ua"], "");
        // Closed now: further taps do nothing.
        let r = call(
            &mut a,
            "settings_event",
            json!({"event": {"type": "about"}}),
        );
        assert!(r["value"].is_null() && types(&r).is_empty());
    }

    #[test]
    fn settings_keep_the_bars_visible_in_immersive_mode() {
        let (mut a, _) = app();
        a.update_config(|c| c.immersive_mode = true);
        let r = call(&mut a, "settings_open", json!({}));
        assert_eq!(r["effects"][0]["immersive"], false);
        let r = call(
            &mut a,
            "settings_event",
            json!({"event": {"type": "close"}}),
        );
        assert!(r["value"].is_null());
        assert_eq!(r["effects"][0]["immersive"], true);
    }

    #[test]
    fn removed_commands_are_unknown() {
        let (mut a, _) = app();
        for cmd in ["save_media", "copy_image"] {
            let r = call(&mut a, cmd, json!({}));
            assert!(
                r["error"].as_str().unwrap().contains("unknown command"),
                "{cmd}"
            );
        }
    }

    #[test]
    fn back_button_flow() {
        let (mut a, _) = app();
        call(&mut a, "settings_open", json!({}));
        assert_eq!(
            call(&mut a, "back_pressed", json!({}))["value"]["do"],
            "close_settings"
        );
        assert_eq!(
            call(&mut a, "back_pressed", json!({}))["value"]["do"],
            "ask_page"
        );
        let r = call(
            &mut a,
            "back_page_result",
            json!({"result": "false", "can_go_back": true}),
        );
        assert_eq!(types(&r), ["go_back"]);
        // The page closed a dialog of its own: nothing else to do.
        let r = call(
            &mut a,
            "back_page_result",
            json!({"result": "true", "can_go_back": true}),
        );
        assert!(types(&r).is_empty());
        // No history left: leave the app.
        let r = call(
            &mut a,
            "back_page_result",
            json!({"result": "false", "can_go_back": false}),
        );
        assert_eq!(types(&r), ["exit"]);
        // Scrolled to the top, then a quick second press: exit.
        call(&mut a, "back_page_result", json!({"result": "scrolling"}));
        let r = call(&mut a, "back_pressed", json!({}));
        assert_eq!(r["value"]["do"], "nothing");
        assert_eq!(types(&r), ["exit"]);
    }

    #[test]
    fn page_scripts_follow_the_config() {
        let (mut a, _) = app();
        let scripts = |a: &mut App| call(a, "page_scripts", json!({}))["value"].clone();
        assert_eq!(
            scripts(&mut a),
            json!(["scripts.js", "adblock.js", "pinch_to_zoom.js"])
        );
        call(&mut a, "settings_open", json!({}));
        let toggle = |a: &mut App, key: &str| {
            call(
                a,
                "settings_event",
                json!({"event": {"type": "toggle", "key": key}}),
            )
        };
        toggle(&mut a, "pinch_to_zoom");
        assert_eq!(scripts(&mut a), json!(["scripts.js", "adblock.js"]));
        // Switching ad blocking off drops its script from the next page load.
        toggle(&mut a, "block_ads");
        assert_eq!(scripts(&mut a), json!(["scripts.js"]));
    }

    #[test]
    fn text_is_translated() {
        let _en = english();
        let (mut a, _) = app();
        assert_eq!(
            call(&mut a, "text", json!({"key": "not_supported"}))["value"],
            "Not supported"
        );
        assert_eq!(
            call(&mut a, "text", json!({"key": "not-supported"}))["value"],
            "Not supported"
        );
        assert_eq!(
            call(&mut a, "text", json!({"key": "nope"}))["value"],
            "nope"
        );
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        let (mut a, _) = app();
        let r = call(&mut a, "nope", json!({}));
        assert!(r["error"].as_str().unwrap().contains("unknown command"));
        let r = call(&mut a, "classify", json!({}));
        assert!(r["error"].as_str().unwrap().contains("bad arguments"));
        let r = call(&mut a, "classify", Value::Null);
        assert!(r["error"].as_str().unwrap().contains("bad arguments"));
    }
}
