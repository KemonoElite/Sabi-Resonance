// Copyright 2026 KemonoElite
// SPDX-License-Identifier: GPL-3.0-only

//! The Android back button. A press takes two steps: [`pressed`] decides
//! whether Rust handles it (close the settings screen, or exit on a quick
//! second press) or the page is asked; [`page_result`] reads the page's
//! answer.

use crate::view::Overlay;
use serde::Serialize;
use std::time::{Duration, Instant};

/// What the page should do after a back press.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum BackAction {
    Render {
        html: String,
    },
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
pub fn pressed(overlay: Overlay, exit_armed_at: Option<Instant>, now: Instant) -> Back {
    match overlay {
        Overlay::Main => Back::Show(Overlay::Closed),
        Overlay::Closed if exit_armed_at.is_some_and(|t| now.duration_since(t) < EXIT_WINDOW) => {
            Back::Exit
        }
        Overlay::Closed => Back::Page,
    }
}

/// What the page's `backHandlerNB()` said.
#[derive(Debug, PartialEq, Eq)]
pub enum PageBack {
    /// It handled the press and wants a quick second press to exit; arm exit.
    Scrolling,
    Exit,
    /// It didn't handle it: go back in history.
    History,
    Done,
}

pub fn page_result(result: &str, can_go_back: bool) -> PageBack {
    match result {
        "scrolling" => PageBack::Scrolling,
        "false" | "" if can_go_back => PageBack::History,
        // Asked to leave, or nothing left to go back to.
        "exit" | "false" | "" => PageBack::Exit,
        _ => PageBack::Done,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_closes_settings_then_asks_page() {
        let now = Instant::now();
        assert_eq!(
            pressed(Overlay::Main, None, now),
            Back::Show(Overlay::Closed)
        );
        assert_eq!(pressed(Overlay::Closed, None, now), Back::Page);
    }

    #[test]
    fn second_press_soon_after_scrolling_exits() {
        let t = Instant::now();
        assert_eq!(
            pressed(Overlay::Closed, Some(t), t + Duration::from_millis(300)),
            Back::Exit
        );
        assert_eq!(
            pressed(Overlay::Closed, Some(t), t + Duration::from_millis(900)),
            Back::Page
        );
    }

    #[test]
    fn page_results() {
        assert_eq!(page_result("false", true), PageBack::History);
        assert_eq!(page_result("false", false), PageBack::Exit);
        assert_eq!(page_result("exit", true), PageBack::Exit);
        assert_eq!(page_result("scrolling", true), PageBack::Scrolling);
        assert_eq!(page_result("true", true), PageBack::Done);
    }
}
