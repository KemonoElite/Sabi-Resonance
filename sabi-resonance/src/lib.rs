// Copyright 2026 KemonoElite
// SPDX-License-Identifier: GPL-3.0-only

//! Sabi Resonance's logic, called from the Android app through
//! `sabi-resonance-jni`.
//!
//! Android hosts the web player in `GeckoView` with uBlock Origin and a small
//! bridge extension; everything that decides something lives here. It is
//! built the way a COSMIC applet is: one [`App`] holding the state, a
//! [`Message`] for everything that can happen, and [`App::update`], which
//! changes the state and returns a [`Reply`]: a value for the caller plus
//! the [`Effect`]s only Android can carry out.

mod app;
mod back;
mod color;
mod config;
mod links;
mod localize;
mod scripts;
mod view;

pub use app::{App, Effect, Flags, Message, Reply};
pub use localize::localize;
