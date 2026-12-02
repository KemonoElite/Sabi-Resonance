//! Sabi Resonance's core, called from the Android app over JNI.
//!
//! Android hosts Spotify's web player in GeckoView with uBlock Origin and a
//! small bridge extension; everything that decides something lives here. The
//! interface is one call, `command + JSON arguments → JSON reply`, see
//! [`app::App`].

pub mod app;
mod color;
mod i18n;
mod jni_api;
mod scripts;
mod settings;
mod ui;
mod urls;
