//! The settings screen and the back button.
//!
//! Rust renders the screen as HTML and keeps track of what is open; the page
//! only mounts the HTML and reports taps (see the bridge extension's
//! `content.js`).

use crate::i18n::Strings;
use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::time::{Duration, Instant};

/// What part of the settings screen is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overlay {
    #[default]
    Closed,
    Main,
}

/// A tap on the settings screen. Matches the `data-event` attributes below.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    Toggle { key: String },
    Close,
    Apply,
    About,
    /// Open uBlock Origin's own settings.
    Ublock,
}

/// What the page should do after a back press.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum BackAction {
    Render { html: String },
    CloseSettings,
    /// Run the page's `backHandlerNB()` and report the result.
    AskPage,
    Nothing,
}

/// A second press within this time of "scrolled to top" exits.
pub const EXIT_WINDOW: Duration = Duration::from_millis(800);

/// What Rust should do in response to a back press.
#[derive(Debug, PartialEq, Eq)]
pub enum Back {
    Show(Overlay),
    Page,
    Exit,
}

/// First step of a back press: close the settings screen if it's open.
pub fn back_pressed(overlay: Overlay, exit_armed_at: Option<Instant>, now: Instant) -> Back {
    match overlay {
        Overlay::Main => Back::Show(Overlay::Closed),
        Overlay::Closed if exit_armed_at.is_some_and(|t| now.duration_since(t) < EXIT_WINDOW) => Back::Exit,
        Overlay::Closed => Back::Page,
    }
}

/// What the page's `backHandlerNB()` said.
#[derive(Debug, PartialEq, Eq)]
pub enum PageBack {
    /// It handled the press and wants a quick second press to exit; arm exit.
    Scrolling,
    Exit,
    /// It didn't handle it: go back in history, or exit if there's none.
    History,
    Done,
}

pub fn page_result(result: &str, can_go_back: bool) -> PageBack {
    match result {
        "exit" => PageBack::Exit,
        "scrolling" => PageBack::Scrolling,
        "false" | "" if can_go_back => PageBack::History,
        "false" | "" => PageBack::Exit,
        _ => PageBack::Done,
    }
}

// ---- Rendering ---------------------------------------------------------

/// Material icon paths (Apache 2.0).
mod icon {
    pub const BACK: &str = "M17.77 3.77 16 2 6 12l10 10 1.77-1.77L9.54 12z";
    pub const FILTER: &str = "M10 18h4v-2h-4v2zM3 6v2h18V6H3zm3 7h12v-2H6v2z";
    pub const ZOOM: &str = "M15.5 14h-.79l-.28-.27A6.47 6.47 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14zm.5-7H9v2H7v1h2v2h1v-2h2V9h-2z";
    pub const DESKTOP: &str = "M21 2H3c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h7v2H8v2h8v-2h-2v-2h7c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zm0 14H3V4h18v12z";
    pub const FULLSCREEN: &str = "M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z";
    pub const BLOCK: &str = "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zM4 12c0-4.42 3.58-8 8-8 1.85 0 3.55.63 4.9 1.69L5.69 16.9C4.63 15.55 4 13.85 4 12zm8 8c-1.85 0-3.55-.63-4.9-1.69L18.31 7.1C19.37 8.45 20 10.15 20 12c0 4.42-3.58 8-8 8z";
    pub const BOLT: &str = "M11 21h-1l1-7H7.5c-.88 0-.33-.75-.31-.78C8.48 10.94 10.42 7.54 13.01 3h1l-1 7h3.51c.4 0 .62.19.4.66C12.97 17.55 11 21 11 21z";
}

const CSS: &str = include_str!("../ui/settings.css");

enum Item {
    Toggle { key: &'static str, icon: &'static str, title: &'static str, sub: &'static str },
    /// A row that opens something (`data-event`), with no switch.
    Link { event: &'static str, icon: &'static str, title: &'static str, sub: &'static str },
}

const MAIN: &[&[Item]] = &[
    &[
        Item::Toggle { key: "block_ads", icon: icon::BLOCK, title: "block_ads_title", sub: "block_ads_sub" },
        Item::Link { event: "ublock", icon: icon::FILTER, title: "ublock_title", sub: "ublock_sub" },
    ],
    &[
        Item::Toggle { key: "pinch_to_zoom", icon: icon::ZOOM, title: "pinch_to_zoom_title", sub: "use_two_fingers_to_zoom_in_or_out" },
        Item::Toggle { key: "desktop_layout", icon: icon::DESKTOP, title: "desktop_layout_title", sub: "force_desktop_layout_may_not_be_suitable_for_smaller_display" },
        Item::Toggle { key: "immersive_mode", icon: icon::FULLSCREEN, title: "immersive_mode_title", sub: "hide_system_bars_for_a_fullscreen_experience" },
    ],
];

/// Everything the screen shows.
pub struct Screen<'a> {
    pub settings: &'a Settings,
    pub strings: Strings,
    pub identifier: &'a str,
    pub version: &'a str,
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn svg(path: &str) -> String {
    format!(r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="{path}"/></svg>"#)
}

impl Screen<'_> {
    fn t(&self, key: &str) -> String {
        esc(self.strings.get(key))
    }

    fn toggle_row(&self, out: &mut String, key: &str, icon: &str, title: &str, sub: &str) {
        let on = self.settings.get(key).unwrap_or(false);
        let _ = write!(
            out,
            r#"<button class="row" data-event="toggle" data-key="{key}" role="switch" aria-checked="{on}">{icon}<span class="txt"><div class="title">{title}</div><div class="sub">{sub}</div></span><span class="switch{cls}"></span></button>"#,
            icon = svg(icon),
            title = self.t(title),
            sub = self.t(sub),
            cls = if on { " on" } else { "" },
        );
    }

    /// The HTML for `overlay` (empty when closed).
    pub fn render(&self, overlay: Overlay) -> String {
        if overlay == Overlay::Closed {
            return String::new();
        }
        let mut out = format!(
            r#"<style>{CSS}</style><div class="screen"><header><button class="icon-btn" data-event="close" aria-label="Back">{back}</button><h1>{title}</h1></header><main>"#,
            back = svg(icon::BACK),
            title = self.t("sabi_settings"),
        );
        for group in MAIN {
            out.push_str(r#"<div class="group">"#);
            for item in *group {
                match item {
                    Item::Toggle { key, icon, title, sub } => self.toggle_row(&mut out, key, icon, title, sub),
                    Item::Link { event, icon, title, sub } => {
                        let _ = write!(
                            out,
                            r#"<button class="row" data-event="{event}">{}<span class="txt"><div class="title">{}</div><div class="sub">{}</div></span></button>"#,
                            svg(icon),
                            self.t(title),
                            self.t(sub),
                        );
                    }
                }
            }
            out.push_str("</div>");
        }
        let _ = write!(
            out,
            r#"<button class="footer" data-event="about">{} | v{}</button></main><button class="fab" data-event="apply">{}<span>{}</span></button>"#,
            esc(self.identifier),
            esc(self.version),
            svg(icon::BOLT),
            self.t("apply_immediately"),
        );
        out.push_str("</div>");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(settings: &Settings) -> Screen<'_> {
        Screen { settings, strings: Strings::for_locale("en"), identifier: "id", version: "0.1.0" }
    }

    #[test]
    fn renders_all_rows() {
        let s = Settings::default();
        let html = screen(&s).render(Overlay::Main);
        assert_eq!(html.matches(r#"data-event="toggle""#).count(), 4);
        assert!(html.contains("Sabi settings") && html.contains("id | v0.1.0"));
        assert!(html.contains(r#"data-event="ublock""#) && html.contains("uBlock Origin"));
        assert!(html.contains(r#"data-key="desktop_layout" role="switch" aria-checked="false""#));
        // Ad blocking is on out of the box.
        assert!(html.contains(r#"data-key="block_ads" role="switch" aria-checked="true""#));
        assert!(screen(&s).render(Overlay::Closed).is_empty());
    }

    #[test]
    fn switches_follow_the_settings() {
        let s = Settings { immersive_mode: true, ..Default::default() };
        let html = screen(&s).render(Overlay::Main);
        assert!(html.contains(r#"data-key="immersive_mode" role="switch" aria-checked="true""#));
        assert!(html.contains(r#"data-key="pinch_to_zoom" role="switch" aria-checked="false""#));
    }

    #[test]
    fn nothing_from_the_facebook_version_is_left() {
        let html = screen(&Settings::default()).render(Overlay::Main);
        for gone in ["reels", "stories", "sponsored", "AMOLED", "Facebook", "close_feed", "open_feed"] {
            assert!(!html.contains(gone), "{gone}");
        }
    }

    #[test]
    fn escapes_text() {
        assert_eq!(esc(r#"<a href="x">&'"#), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;");
    }

    #[test]
    fn back_closes_settings_then_asks_page() {
        let now = Instant::now();
        assert_eq!(back_pressed(Overlay::Main, None, now), Back::Show(Overlay::Closed));
        assert_eq!(back_pressed(Overlay::Closed, None, now), Back::Page);
    }

    #[test]
    fn second_press_soon_after_scrolling_exits() {
        let t = Instant::now();
        assert_eq!(back_pressed(Overlay::Closed, Some(t), t + Duration::from_millis(300)), Back::Exit);
        assert_eq!(back_pressed(Overlay::Closed, Some(t), t + Duration::from_millis(900)), Back::Page);
    }

    #[test]
    fn page_results() {
        assert_eq!(page_result("false", true), PageBack::History);
        assert_eq!(page_result("false", false), PageBack::Exit);
        assert_eq!(page_result("exit", true), PageBack::Exit);
        assert_eq!(page_result("scrolling", true), PageBack::Scrolling);
        assert_eq!(page_result("true", true), PageBack::Done);
    }

    #[test]
    fn events_parse_from_page_json() {
        let e: UiEvent = serde_json::from_str(r#"{"type":"toggle","key":"immersive_mode"}"#).unwrap();
        assert_eq!(e, UiEvent::Toggle { key: "immersive_mode".into() });
        let e: UiEvent = serde_json::from_str(r#"{"type":"ublock"}"#).unwrap();
        assert_eq!(e, UiEvent::Ublock);
    }
}
