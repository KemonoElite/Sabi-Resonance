package io.github.kemonoelite.sabiresonance

import android.content.Context
import android.util.Log
import org.json.JSONObject
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoRuntimeSettings
import org.mozilla.geckoview.WebExtension
import java.util.Locale

/**
 * One GeckoView engine per app, with its two built-in extensions:
 *  - the bridge (assets/extensions/bridge), Sabi Resonance's own;
 *  - uBlock Origin (assets/extensions/ublock, downloaded by CI).
 *
 * Created from the activity, never from Application.onCreate: GeckoView
 * runs pages in extra processes that also create the Application.
 */
object Gecko {
    private const val TAG = "SabiResonance"
    const val UBLOCK_ID = "uBlock0@raymondhill.net"

    private var runtime: GeckoRuntime? = null

    /** The bridge extension, once installed (null if that failed). */
    var bridge: WebExtension? = null
        private set
    /** Why the bridge failed to install, if it did. */
    var bridgeError: String? = null
        private set

    /** uBlock Origin, once installed (null if it isn't in this build). */
    var ublock: WebExtension? = null
        private set
    /** Why uBlock Origin failed to install, if it did. */
    var ublockError: String? = null
        private set

    // Pages must load only after both extensions are installed: an extension
    // installed later doesn't reach a page that's already open, and the player
    // is one long-lived page, so the bridge would never run.
    private var waiting = 2
    private val readyCallbacks = mutableListOf<() -> Unit>()

    /** Runs [fn] on the main thread once both extensions are installed (or failed). */
    fun whenReady(fn: () -> Unit) {
        if (waiting == 0) fn() else readyCallbacks += fn
    }

    private fun settled() {
        if (waiting == 0 || --waiting > 0) return
        val callbacks = readyCallbacks.toList()
        readyCallbacks.clear()
        callbacks.forEach { it() }
    }

    fun runtime(context: Context): GeckoRuntime {
        runtime?.let { return it }
        val app = context.applicationContext
        initCore(app)
        val settings = GeckoRuntimeSettings.Builder()
            .consoleOutput(BuildConfig.DEBUG)
            .aboutConfigEnabled(BuildConfig.DEBUG)
            .build()
        val rt = GeckoRuntime.create(app, settings)
        val controller = rt.webExtensionController
        // installBuiltIn (not ensureBuiltIn): always the bridge from this APK.
        controller.installBuiltIn("resource://android/assets/extensions/bridge/").accept(
            { ext ->
                bridge = ext
                Log.i(TAG, "bridge extension ready")
                settled()
            },
            { e ->
                bridgeError = e?.message ?: e?.toString() ?: "unknown error"
                Log.e(TAG, "bridge extension failed", e)
                settled()
            },
        )
        // ensureBuiltIn keeps uBlock Origin's settings and filter lists.
        controller.ensureBuiltIn("resource://android/assets/extensions/ublock/", UBLOCK_ID).accept(
            { ext ->
                ublock = ext
                Log.i(TAG, "uBlock Origin ready: ${ext?.metaData?.version}")
                settled()
            },
            { e ->
                ublockError = e?.message ?: e?.toString() ?: "unknown error"
                Log.e(TAG, "uBlock Origin failed", e)
                settled()
            },
        )
        runtime = rt
        return rt
    }

    private fun initCore(context: Context) {
        val json = JSONObject()
            .put("config_dir", context.filesDir.absolutePath)
            .put("identifier", context.packageName)
            .put("version", BuildConfig.VERSION_NAME)
            .put("locale", Locale.getDefault().toLanguageTag())
        val error = Core.init(json.toString())
        if (error.isNotEmpty()) Log.e(TAG, "core: $error")
    }
}
