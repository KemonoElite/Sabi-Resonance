package io.github.kemonoelite.sabiresonance

import org.json.JSONObject

/**
 * The Rust core (libsabi_core.so). Every decision is made there; this app
 * only carries out the "effects" it returns. See sabi-resonance/src/app.rs.
 */
object Core {
    init {
        System.loadLibrary("sabi_core")
    }

    /** Takes the config as JSON; returns "" or an error message. */
    @JvmStatic
    external fun init(config: String): String

    /** Runs a command; returns `{ value, error?, effects }` as JSON. */
    @JvmStatic
    external fun call(cmd: String, args: String): String

    fun run(cmd: String, args: JSONObject = JSONObject()): JSONObject = JSONObject(call(cmd, args.toString()))

    /** A translated message from the core's string tables. */
    fun text(key: String): String = run("text", JSONObject().put("key", key)).optString("value", key)
}
