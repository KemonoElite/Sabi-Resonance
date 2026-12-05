// Copyright 2026 KemonoElite
// SPDX-License-Identifier: GPL-3.0-only

//! The settings screen: the app's `view`.
//!
//! An applet's view builds widgets; this one builds HTML, because the screen
//! is shown over the player's page. Rust renders it and keeps track of what
//! is open; the page only mounts the HTML in a closed shadow root and
//! reports taps (see the bridge extension's `content.js`).

use crate::config::{Config, Toggle};
use crate::fl;
use serde::Deserialize;
use std::fmt::Write;

/// What part of the settings screen is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overlay {
    #[default]
    Closed,
    Main,
}

/// A tap on the settings screen. Matches the `data-event` attributes the
/// view writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    Toggle {
        key: Toggle,
    },
    Close,
    Apply,
    About,
    /// Open uBlock Origin's own settings.
    Ublock,
}

/// Material icon paths (Apache 2.0).
mod icon {
    pub const BACK: &str = "M17.77 3.77 16 2 6 12l10 10 1.77-1.77L9.54 12z";
    pub const FILTER: &str = "M10 18h4v-2h-4v2zM3 6v2h18V6H3zm3 7h12v-2H6v2z";
    pub const ZOOM: &str = "M15.5 14h-.79l-.28-.27A6.47 6.47 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14zm.5-7H9v2H7v1h2v2h1v-2h2V9h-2z";
    pub const DESKTOP: &str = "M21 2H3c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h7v2H8v2h8v-2h-2v-2h7c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zm0 14H3V4h18v12z";
    pub const FULLSCREEN: &str =
        "M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z";
    pub const BLOCK: &str = "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zM4 12c0-4.42 3.58-8 8-8 1.85 0 3.55.63 4.9 1.69L5.69 16.9C4.63 15.55 4 13.85 4 12zm8 8c-1.85 0-3.55-.63-4.9-1.69L18.31 7.1C19.37 8.45 20 10.15 20 12c0 4.42-3.58 8-8 8z";
    pub const BOLT: &str = "M11 21h-1l1-7H7.5c-.88 0-.33-.75-.31-.78C8.48 10.94 10.42 7.54 13.01 3h1l-1 7h3.51c.4 0 .62.19.4.66C12.97 17.55 11 21 11 21z";
}

const CSS: &str = include_str!("../data/settings.css");

/// Everything the screen shows besides the strings.
pub struct Screen<'a> {
    pub config: &'a Config,
    pub identifier: &'a str,
    pub version: &'a str,
}

impl Screen<'_> {
    /// The HTML for `overlay` (empty when closed).
    pub fn view(&self, overlay: Overlay) -> String {
        match overlay {
            Overlay::Closed => String::new(),
            Overlay::Main => self.view_main(),
        }
    }

    fn view_main(&self) -> String {
        let ad_blocking = [
            self.toggle(
                Toggle::BlockAds,
                icon::BLOCK,
                &fl!("block-ads"),
                &fl!("block-ads-desc"),
            ),
            link("ublock", icon::FILTER, &fl!("ublock"), &fl!("ublock-desc")),
        ];
        let display = [
            self.toggle(
                Toggle::PinchToZoom,
                icon::ZOOM,
                &fl!("pinch-to-zoom"),
                &fl!("pinch-to-zoom-desc"),
            ),
            self.toggle(
                Toggle::DesktopLayout,
                icon::DESKTOP,
                &fl!("desktop-layout"),
                &fl!("desktop-layout-desc"),
            ),
            self.toggle(
                Toggle::ImmersiveMode,
                icon::FULLSCREEN,
                &fl!("immersive-mode"),
                &fl!("immersive-mode-desc"),
            ),
        ];

        let mut out = String::new();
        let _ = write!(
            out,
            r#"<style>{CSS}</style><div class="screen"><header><button class="icon-btn" data-event="close" aria-label="{back_label}">{back}</button><h1>{title}</h1></header><main>"#,
            back_label = esc(&fl!("back")),
            back = svg(icon::BACK),
            title = esc(&fl!("settings")),
        );
        for group in [&ad_blocking[..], &display[..]] {
            let _ = write!(out, r#"<div class="group">{}</div>"#, group.concat());
        }
        let _ = write!(
            out,
            r#"<button class="footer" data-event="about">{} | v{}</button></main><button class="fab" data-event="apply">{}<span>{}</span></button></div>"#,
            esc(self.identifier),
            esc(self.version),
            svg(icon::BOLT),
            esc(&fl!("apply")),
        );
        out
    }

    /// A row with a switch.
    fn toggle(&self, toggle: Toggle, icon: &str, title: &str, desc: &str) -> String {
        let on = self.config.is_on(toggle);
        format!(
            r#"<button class="row" data-event="toggle" data-key="{key}" role="switch" aria-checked="{on}">{icon}<span class="txt"><div class="title">{title}</div><div class="sub">{desc}</div></span><span class="switch{cls}"></span></button>"#,
            key = toggle.key(),
            icon = svg(icon),
            title = esc(title),
            desc = esc(desc),
            cls = if on { " on" } else { "" },
        )
    }
}

/// A row that opens something (`data-event`), with no switch.
fn link(event: &str, icon: &str, title: &str, desc: &str) -> String {
    format!(
        r#"<button class="row" data-event="{event}">{icon}<span class="txt"><div class="title">{title}</div><div class="sub">{desc}</div></span></button>"#,
        icon = svg(icon),
        title = esc(title),
        desc = esc(desc),
    )
}

fn svg(path: &str) -> String {
    format!(r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="{path}"/></svg>"#)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localize::tests::english;

    fn screen(config: &Config) -> Screen<'_> {
        Screen {
            config,
            identifier: "id",
            version: "0.1.0",
        }
    }

    #[test]
    fn renders_all_rows() {
        let _en = english();
        let c = Config::default();
        let html = screen(&c).view(Overlay::Main);
        assert_eq!(html.matches(r#"data-event="toggle""#).count(), 4);
        assert!(html.contains("Sabi settings") && html.contains("id | v0.1.0"));
        assert!(html.contains(r#"data-event="ublock""#) && html.contains("uBlock Origin"));
        assert!(html.contains(r#"data-key="desktop_layout" role="switch" aria-checked="false""#));
        // Ad blocking is on out of the box.
        assert!(html.contains(r#"data-key="block_ads" role="switch" aria-checked="true""#));
        assert!(html.contains(r#"aria-label="Back""#));
        assert!(screen(&c).view(Overlay::Closed).is_empty());
    }

    #[test]
    fn switches_follow_the_config() {
        let _en = english();
        let c = Config {
            immersive_mode: true,
            ..Config::default()
        };
        let html = screen(&c).view(Overlay::Main);
        assert!(html.contains(r#"data-key="immersive_mode" role="switch" aria-checked="true""#));
        assert!(html.contains(r#"data-key="pinch_to_zoom" role="switch" aria-checked="false""#));
    }

    #[test]
    fn escapes_text() {
        assert_eq!(
            esc(r#"<a href="x">&'"#),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
    }

    #[test]
    fn events_parse_from_page_json() {
        let e: UiEvent =
            serde_json::from_str(r#"{"type":"toggle","key":"immersive_mode"}"#).unwrap();
        assert_eq!(
            e,
            UiEvent::Toggle {
                key: Toggle::ImmersiveMode
            }
        );
        let e: UiEvent = serde_json::from_str(r#"{"type":"toggle","key":"gone"}"#).unwrap();
        assert_eq!(
            e,
            UiEvent::Toggle {
                key: Toggle::Unknown
            }
        );
        let e: UiEvent = serde_json::from_str(r#"{"type":"ublock"}"#).unwrap();
        assert_eq!(e, UiEvent::Ublock);
    }
}
