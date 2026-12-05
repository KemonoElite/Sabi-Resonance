// Copyright 2026 KemonoElite
// SPDX-License-Identifier: GPL-3.0-only

//! The two functions Kotlin calls (`io.github.kemonoelite.sabiresonance.Core`).
//!
//! This crate plays the part the `cosmic-applets` binary plays for an
//! applet: it sets up logging and translations, creates the
//! [`sabi_resonance::App`] once, and feeds it messages. The app itself lives
//! in the `sabi-resonance` crate.

use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use sabi_resonance::{App, Flags};
use serde_json::Value;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, OnceLock, PoisonError};

static APP: OnceLock<Mutex<App>> = OnceLock::new();

/// Sends `tracing` output to logcat on Android and to stderr elsewhere.
fn init_logging() {
    use tracing_subscriber::prelude::*;

    let filter = tracing_subscriber::EnvFilter::new(if cfg!(debug_assertions) {
        "info,sabi_core=debug,sabi_resonance=debug"
    } else {
        "warn,sabi_core=info,sabi_resonance=info"
    });

    #[cfg(target_os = "android")]
    let output = paranoid_android::layer("SabiResonance");
    #[cfg(not(target_os = "android"))]
    let output = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(output)
        .try_init();
}

/// Sets up the core once per process: logging, the language, the app.
///
/// # Errors
///
/// A message when `flags` isn't valid [`Flags`] JSON.
pub fn init(flags: &str) -> Result<(), String> {
    let flags: Flags = serde_json::from_str(flags).map_err(|e| format!("bad config: {e}"))?;
    APP.get_or_init(|| {
        init_logging();
        sabi_resonance::localize(&flags.locale);
        tracing::info!(version = %flags.version, locale = %flags.locale, "core started");
        Mutex::new(App::new(flags))
    });
    Ok(())
}

/// Runs one command; the [`sabi_resonance::Reply`] as JSON.
pub fn call(cmd: &str, args: &str) -> String {
    let Some(app) = APP.get() else {
        return error_json("core not initialised");
    };
    // A panic in an earlier call leaves the lock poisoned; the state is
    // still usable, so carry on with it.
    let mut app = app.lock().unwrap_or_else(PoisonError::into_inner);
    let args: Value = serde_json::from_str(args).unwrap_or(Value::Null);
    let reply = app.handle(cmd, args);
    if let Some(error) = &reply.error {
        tracing::warn!("{cmd}: {error}");
    }
    serde_json::to_string(&reply).unwrap_or_else(|e| error_json(&e.to_string()))
}

fn error_json(message: &str) -> String {
    serde_json::json!({ "value": null, "error": message, "effects": [] }).to_string()
}

fn read(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn write(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map_or(std::ptr::null_mut(), JString::into_raw)
}

/// `Core.init(config)`: takes [`Flags`] as JSON; returns `""` on success or
/// an error message.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_kemonoelite_sabiresonance_Core_init<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    config: JString<'local>,
) -> jstring {
    let json = read(&mut env, &config);
    let result = catch_unwind(|| init(&json).err().unwrap_or_default())
        .unwrap_or_else(|_| "core panicked during init".into());
    write(&mut env, &result)
}

/// `Core.call(cmd, args)`: runs a command; returns a
/// [`sabi_resonance::Reply`] as JSON.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_kemonoelite_sabiresonance_Core_call<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    cmd: JString<'local>,
    args: JString<'local>,
) -> jstring {
    let cmd = read(&mut env, &cmd);
    let args = read(&mut env, &args);
    let out = catch_unwind(AssertUnwindSafe(|| call(&cmd, &args)))
        .unwrap_or_else(|_| error_json(&format!("core panicked in {cmd}")));
    write(&mut env, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_before_init_fail_softly_then_work() {
        let r: Value = serde_json::from_str(&call("startup", "{}")).unwrap();
        assert_eq!(r["error"], "core not initialised");
        assert!(init("not json").unwrap_err().starts_with("bad config"));
        let dir = std::env::temp_dir().join(format!("sabi-jni-{}", std::process::id()));
        let flags = serde_json::json!({
            "config_dir": dir,
            "identifier": "io.github.kemonoelite.sabiresonance",
            "version": "0.1.2",
            "locale": "en-US",
        });
        init(&flags.to_string()).unwrap();
        let r: Value =
            serde_json::from_str(&call("classify", r#"{"url":"https://open.spotify.com/"}"#))
                .unwrap();
        assert_eq!(r["value"], "allow");
        // Arguments that aren't JSON are a reply with an error.
        let r: Value = serde_json::from_str(&call("classify", "{")).unwrap();
        assert!(r["error"].as_str().unwrap().contains("bad arguments"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
