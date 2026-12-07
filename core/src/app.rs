//! The app's state and the commands the Android shell and bridge extension send.
//!
//! Every command returns a value for the caller plus a list of [`Effect`]s:
//! things only Android can do (colour the bars, go back, open a link). The
//! Kotlin side carries them out without deciding anything.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::color::{self, Rgba};
use crate::i18n::Strings;
use crate::scripts;
use crate::settings::SettingsStore;
use crate::sync::lock;
use crate::ui::{self, Back, BackAction, Overlay, PageBack, UiEvent};
use crate::urls::{self, Navigation};

/// Opened from the settings footer.
pub const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");

/// What Android tells the core at start-up.
#[derive(Debug, Deserialize)]
pub struct Config {
    /// Where `settings.json` lives.
    pub config_dir: PathBuf,
    pub identifier: String,
    pub version: String,
    /// BCP 47 tag, e.g. `de-DE`.
    #[serde(default)]
    pub locale: String,
}

/// Colour of the system bars until the page says otherwise: the player's own
/// background, so the bars blend in from the first frame.
const DEFAULT_BARS: Rgba = Rgba::opaque(0x12, 0x12, 0x12);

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
    /// send, or empty for GeckoView's own (see `urls::user_agent`).
    UserAgent {
        desktop: bool,
        ua: &'static str,
    },
    Reload,
    GoBack,
    Exit,
    /// Open in another app (browser, mail, the service's own app, …).
    OpenExternal {
        url: String,
    },
    OpenUblock,
    /// Ask Android to stop battery-optimising the app. Sent on the first
    /// launch only.
    RequestBatteryExemption,
    Toast {
        text: String,
    },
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
    fn ok(value: impl Serialize, effects: impl IntoIterator<Item = Effect>) -> Self {
        match serde_json::to_value(value) {
            Ok(value) => Self { value, error: None, effects: effects.into_iter().collect() },
            Err(e) => Self::error(format!("could not encode reply: {e}")),
        }
    }

    fn value(value: impl Serialize) -> Self {
        Self::ok(value, [])
    }

    fn effects(effects: impl IntoIterator<Item = Effect>) -> Self {
        Self::ok(Value::Null, effects)
    }

    const fn error(message: String) -> Self {
        Self { value: Value::Null, error: Some(message), effects: Vec::new() }
    }
}

/// Whether a navigation may load.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    Allow,
    Deny,
}

/// The `startup` command's value.
#[derive(Debug, Serialize)]
struct Startup {
    desktop: bool,
    user_agent: &'static str,
    start: &'static str,
    first_run: bool,
}

/// What changes between commands, behind one lock.
#[derive(Debug, Clone, Copy)]
struct State {
    /// The page's `theme-color`, mirrored onto the system bars.
    theme: Rgba,
    overlay: Overlay,
    /// When the page last said "scrolled to top"; a quick second back press exits.
    exit_armed_at: Option<Instant>,
}

impl Default for State {
    fn default() -> Self {
        Self { theme: DEFAULT_BARS, overlay: Overlay::Closed, exit_armed_at: None }
    }
}

#[derive(Debug)]
pub struct App {
    settings: SettingsStore,
    identifier: String,
    version: String,
    strings: Strings,
    state: Mutex<State>,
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

fn parse_args<T: DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|e| format!("bad arguments: {e}"))
}

impl App {
    pub fn new(cfg: Config) -> Self {
        Self {
            settings: SettingsStore::load(&cfg.config_dir),
            identifier: cfg.identifier,
            version: cfg.version,
            strings: Strings::for_locale(&cfg.locale),
            state: Mutex::default(),
        }
    }

    /// Runs one command. Never panics on bad input; errors come back in the
    /// reply's `error` field.
    pub fn handle(&self, cmd: &str, args: Value) -> Reply {
        let reply = match cmd {
            "startup" => Ok(self.startup()),
            "classify" => parse_args(args).map(|a: UrlArgs| Self::classify(&a.url)),
            "page_started" => Ok(self.page_started()),
            "page_scripts" => Ok(Reply::value(scripts::enabled(self.settings.get()))),
            "settings_open" => Ok(self.settings_open()),
            "settings_event" => parse_args(args).map(|a: EventArgs| self.settings_event(a.event)),
            "back_pressed" => Ok(self.back_pressed()),
            "back_page_result" => {
                parse_args(args).map(|a: PageResultArgs| self.back_page_result(&a.result, a.can_go_back))
            }
            "theme_color" => parse_args(args).map(|a: ColorArgs| self.theme_color(&a.color)),
            // A translated message, for toasts the app shows itself.
            "text" => parse_args(args).map(|a: KeyArgs| Reply::value(self.strings.get(&a.key))),
            _ => Err(format!("unknown command {cmd}")),
        };
        reply.unwrap_or_else(Reply::error)
    }

    /// Lock order: `state` before the settings store, never the other way.
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn bars(&self, state: &State) -> Effect {
        // The settings screen keeps the bars visible even in immersive mode.
        let immersive = self.settings.get().immersive_mode && state.overlay == Overlay::Closed;
        Effect::SystemBars { color: state.theme.to_argb(), light: state.theme.is_light(), immersive }
    }

    /// Changes what's open; returns the bars effect when that changes them.
    fn set_overlay(&self, state: &mut State, next: Overlay) -> Option<Effect> {
        let was = std::mem::replace(&mut state.overlay, next);
        ((was == Overlay::Closed) != (next == Overlay::Closed)).then(|| self.bars(state))
    }

    fn render(&self, overlay: Overlay) -> String {
        ui::Screen {
            settings: self.settings.get(),
            strings: self.strings,
            identifier: &self.identifier,
            version: &self.version,
        }
        .render(overlay)
    }

    /// The first launch opens the sign-in page and asks about battery
    /// optimisation. The flag is saved right away, so a recreated activity
    /// doesn't do either again.
    fn startup(&self) -> Reply {
        let settings = self.settings.get();
        let first_run = !settings.first_run_done;
        let mut effects = vec![self.bars(&self.state())];
        if first_run {
            self.settings.update(|s| s.first_run_done = true);
            effects.push(Effect::RequestBatteryExemption);
        }
        let desktop = settings.desktop_layout;
        let startup =
            Startup { desktop, user_agent: urls::user_agent(desktop), start: urls::start_url(first_run), first_run };
        Reply::ok(startup, effects)
    }

    /// Whether a top-level navigation may load. External links are opened
    /// in another app instead.
    fn classify(url: &str) -> Reply {
        let Ok(parsed) = url::Url::parse(url) else {
            return Reply::value(Verdict::Deny);
        };
        match urls::classify(&parsed) {
            Navigation::Allow => Reply::value(Verdict::Allow),
            Navigation::Block => Reply::value(Verdict::Deny),
            Navigation::OpenExternal(url) => Reply::ok(Verdict::Deny, [Effect::OpenExternal { url }]),
        }
    }

    /// A new page has none of our UI on it yet.
    fn page_started(&self) -> Reply {
        let mut state = self.state();
        state.exit_armed_at = None;
        Reply::effects(self.set_overlay(&mut state, Overlay::Closed))
    }

    fn settings_open(&self) -> Reply {
        let effect = self.set_overlay(&mut self.state(), Overlay::Main);
        Reply::ok(self.render(Overlay::Main), effect)
    }

    /// A tap on the settings screen. Returns the new HTML, or null once closed.
    fn settings_event(&self, event: UiEvent) -> Reply {
        let mut state = self.state();
        let current = state.overlay;
        if current == Overlay::Closed {
            return Reply::value(Value::Null);
        }
        let (next, effect) = match event {
            UiEvent::Toggle { key } => {
                self.settings.update(|s| {
                    s.toggle(&key);
                });
                (current, None)
            }
            UiEvent::Close => (Overlay::Closed, None),
            UiEvent::About => (current, Some(Effect::OpenExternal { url: REPO_URL.to_owned() })),
            UiEvent::Ublock => (current, Some(Effect::OpenUblock)),
            UiEvent::Apply => return self.apply(&mut state),
        };
        let effects: Vec<Effect> = effect.into_iter().chain(self.set_overlay(&mut state, next)).collect();
        drop(state);
        let html = (next != Overlay::Closed).then(|| self.render(next));
        Reply::ok(html, effects)
    }

    /// Closes the settings screen and reloads, so the new user agent, bars
    /// and set of page scripts all take effect.
    fn apply(&self, state: &mut State) -> Reply {
        state.theme = DEFAULT_BARS;
        state.overlay = Overlay::Closed;
        let desktop = self.settings.get().desktop_layout;
        Reply::effects([self.bars(state), Effect::UserAgent { desktop, ua: urls::user_agent(desktop) }, Effect::Reload])
    }

    /// The Android back button, first step. The value goes to the page.
    fn back_pressed(&self) -> Reply {
        let mut state = self.state();
        match ui::back_pressed(state.overlay, state.exit_armed_at, Instant::now()) {
            Back::CloseSettings => Reply::ok(BackAction::CloseSettings, self.set_overlay(&mut state, Overlay::Closed)),
            Back::Page => Reply::value(BackAction::AskPage),
            Back::Exit => Reply::ok(BackAction::Nothing, [Effect::Exit]),
        }
    }

    /// Second step: what the page's `backHandlerNB()` returned.
    fn back_page_result(&self, result: &str, can_go_back: bool) -> Reply {
        let effect = match ui::page_result(result, can_go_back) {
            PageBack::Scrolling => {
                self.state().exit_armed_at = Some(Instant::now());
                None
            }
            PageBack::Exit => Some(Effect::Exit),
            PageBack::History => Some(Effect::GoBack),
            PageBack::Done => None,
        };
        Reply::ok(BackAction::Nothing, effect)
    }

    fn theme_color(&self, color: &str) -> Reply {
        let Some(color) = color::parse(color) else {
            return Reply::value(Value::Null);
        };
        let mut state = self.state();
        if std::mem::replace(&mut state.theme, color) == color {
            return Reply::value(Value::Null);
        }
        Reply::effects([self.bars(&state)])
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn config(dir: &std::path::Path) -> Config {
        Config {
            config_dir: dir.join("config"),
            identifier: "io.github.kemonoelite.sabiresonance".into(),
            version: "0.1.0".into(),
            locale: "en-US".into(),
        }
    }

    fn app() -> (App, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("sabi-core-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        (App::new(config(&dir)), dir)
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
        assert_eq!(r["effects"][0]["color"], json!(DEFAULT_BARS.to_argb()));
        assert_eq!(r["effects"][0]["light"], false);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn first_launch_opens_login_and_asks_about_battery_once() {
        let (a, dir) = app();
        let r = call(&a, "startup", json!({}));
        assert_eq!(r["value"]["first_run"], true);
        assert_eq!(r["value"]["start"], urls::LOGIN_URL);
        let types: Vec<_> =
            r["effects"].as_array().unwrap().iter().map(|e| e["type"].as_str().unwrap().to_owned()).collect();
        assert_eq!(types, ["system_bars", "request_battery_exemption"]);

        // Same process again (the activity was recreated): no second prompt.
        let r = call(&a, "startup", json!({}));
        assert_eq!(r["value"]["start"], urls::HOME_URL);
        assert_eq!(r["effects"].as_array().unwrap().len(), 1);

        // A new process (app closed and reopened): the flag was saved to disk.
        let reopened = App::new(config(&dir));
        let r = call(&reopened, "startup", json!({}));
        assert_eq!(r["value"]["first_run"], false);
        assert_eq!(r["value"]["start"], urls::HOME_URL);
        assert_eq!(r["effects"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn theme_color_from_the_page_replaces_the_default() {
        let (a, _) = app();
        let r = call(&a, "theme_color", json!({"color": "#1db954"}));
        assert_eq!(r["effects"][0]["color"], json!(Rgba::opaque(0x1d, 0xb9, 0x54).to_argb()));
        assert!(call(&a, "theme_color", json!({"color": "#1db954"}))["effects"].as_array().unwrap().is_empty());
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
        assert!(r["value"]
            .as_str()
            .unwrap()
            .contains(r#"data-key="desktop_layout" role="switch" aria-checked="true""#));
        let r = call(&a, "settings_event", json!({"event": {"type": "ublock"}}));
        assert_eq!(r["effects"][0]["type"], "open_ublock");
        // An unknown key changes nothing and doesn't fail.
        let r = call(&a, "settings_event", json!({"event": {"type": "toggle", "key": "no_such_toggle"}}));
        assert!(r["error"].is_null());
        let r = call(&a, "settings_event", json!({"event": {"type": "apply"}}));
        assert!(r["value"].is_null());
        let types: Vec<_> =
            r["effects"].as_array().unwrap().iter().map(|e| e["type"].as_str().unwrap().to_owned()).collect();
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
        let expected = Strings::for_locale("en-US").get("not_supported");
        assert_ne!(expected, "not_supported");
        assert_eq!(call(&a, "text", json!({"key": "not_supported"}))["value"], expected);
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        let (a, _) = app();
        assert!(call(&a, "nope", json!({}))["error"].as_str().unwrap().contains("unknown command"));
        assert!(call(&a, "classify", json!({}))["error"].as_str().unwrap().contains("bad arguments"));
    }
}
