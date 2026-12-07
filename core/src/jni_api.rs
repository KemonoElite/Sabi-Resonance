//! The two functions Kotlin calls (`io.github.kemonoelite.sabiresonance.Core`).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::OnceLock;

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::Value;

use crate::app::{App, Config};

static APP: OnceLock<App> = OnceLock::new();

fn error_json(message: &str) -> String {
    serde_json::json!({ "value": null, "error": message, "effects": [] }).to_string()
}

fn read_string(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn to_jstring(env: &mut JNIEnv, s: String) -> jstring {
    env.new_string(s).map_or(ptr::null_mut(), JString::into_raw)
}

fn init(config_json: &str) -> String {
    match serde_json::from_str::<Config>(config_json) {
        Ok(config) => {
            APP.get_or_init(|| App::new(config));
            String::new()
        }
        Err(e) => format!("bad config: {e}"),
    }
}

fn call(cmd: &str, args_json: &str) -> String {
    let Some(app) = APP.get() else {
        return error_json("core not initialised");
    };
    let args = serde_json::from_str(args_json).unwrap_or(Value::Null);
    serde_json::to_string(&app.handle(cmd, args)).unwrap_or_else(|e| error_json(&e.to_string()))
}

/// Sets up the core once per process. Takes a [`Config`] as JSON; returns
/// `""` on success or an error message.
#[no_mangle]
pub extern "system" fn Java_io_github_kemonoelite_sabiresonance_Core_init<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    config: JString<'local>,
) -> jstring {
    let config = read_string(&mut env, &config);
    let result = catch_unwind(|| init(&config)).unwrap_or_else(|_| "core panicked during init".to_owned());
    to_jstring(&mut env, result)
}

/// Runs a command; returns a [`crate::app::Reply`] as JSON.
#[no_mangle]
pub extern "system" fn Java_io_github_kemonoelite_sabiresonance_Core_call<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    cmd: JString<'local>,
    args: JString<'local>,
) -> jstring {
    let cmd = read_string(&mut env, &cmd);
    let args = read_string(&mut env, &args);
    // The app's shared state sits behind mutexes that recover from poisoning,
    // so it stays usable after a caught panic.
    let reply = catch_unwind(AssertUnwindSafe(|| call(&cmd, &args)))
        .unwrap_or_else(|_| error_json(&format!("core panicked in {cmd}")));
    to_jstring(&mut env, reply)
}
