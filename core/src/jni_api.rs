//! The two functions Kotlin calls (`io.github.kemonoelite.sabiresonance.Core`).

use crate::app::{App, Config, Reply};
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::Value;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::OnceLock;

static APP: OnceLock<App> = OnceLock::new();

fn error_json(message: &str) -> String {
    serde_json::json!({ "value": null, "error": message, "effects": [] }).to_string()
}

fn read(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn write(env: &mut JNIEnv, s: String) -> jstring {
    env.new_string(s).map(|j| j.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// Sets up the core once per process. Takes a [`Config`] as JSON; returns
/// `""` on success or an error message.
#[no_mangle]
pub extern "system" fn Java_io_github_kemonoelite_sabiresonance_Core_init<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    config: JString<'local>,
) -> jstring {
    let json = read(&mut env, &config);
    let result = catch_unwind(|| match serde_json::from_str::<Config>(&json) {
        Ok(cfg) => {
            APP.get_or_init(|| App::new(cfg));
            String::new()
        }
        Err(e) => format!("bad config: {e}"),
    })
    .unwrap_or_else(|_| "core panicked during init".into());
    write(&mut env, result)
}

/// Runs a command; returns a [`Reply`] as JSON.
#[no_mangle]
pub extern "system" fn Java_io_github_kemonoelite_sabiresonance_Core_call<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    cmd: JString<'local>,
    args: JString<'local>,
) -> jstring {
    let cmd = read(&mut env, &cmd);
    let args = read(&mut env, &args);
    let out = catch_unwind(AssertUnwindSafe(|| {
        let Some(app) = APP.get() else { return error_json("core not initialised") };
        let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
        let reply: Reply = app.handle(&cmd, args);
        serde_json::to_string(&reply).unwrap_or_else(|e| error_json(&e.to_string()))
    }))
    .unwrap_or_else(|_| error_json(&format!("core panicked in {cmd}")));
    write(&mut env, out)
}
