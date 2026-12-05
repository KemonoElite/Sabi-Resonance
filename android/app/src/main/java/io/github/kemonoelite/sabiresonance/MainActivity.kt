package io.github.kemonoelite.sabiresonance

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import org.json.JSONObject
import org.mozilla.geckoview.AllowOrDeny
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSession.NavigationDelegate.LoadRequest
import org.mozilla.geckoview.GeckoSession.PermissionDelegate.ContentPermission
import org.mozilla.geckoview.GeckoSessionSettings
import org.mozilla.geckoview.GeckoView
import org.mozilla.geckoview.WebExtension
import java.util.concurrent.Executors

/**
 * The web player in GeckoView. Asks the Rust core what to do at every
 * step and runs the effects it returns (see Effects).
 */
class MainActivity : ComponentActivity() {
    lateinit var session: GeckoSession
        private set

    private lateinit var container: FrameLayout
    private lateinit var geckoView: GeckoView
    private lateinit var effects: Effects
    private lateinit var prompts: Prompts

    private val worker = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())

    private var canGoBack = false
    private var fullScreen = false
    /** The bridge on the current page (null on pages without it). */
    private var port: WebExtension.Port? = null

    // Android 13+ hides the playback notification (and its lock-screen
    // controls) until the user allows notifications. Asked once, when the
    // player first starts playing (see askForNotifications).
    private val notificationPermission =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { Playback.changed() }
    private var askedForNotifications = false

    private var barColor = Color.BLACK
    private var lightBars = false
    private var immersive = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        effects = Effects(this)
        prompts = Prompts(this)

        // Edge to edge; the padding keeps the page clear of the status bar,
        // navigation bar and keyboard, and shows the page's theme colour.
        WindowCompat.setDecorFitsSystemWindows(window, false)
        container = FrameLayout(this)
        geckoView = GeckoView(this)
        container.addView(geckoView, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        setContentView(container)
        ViewCompat.setOnApplyWindowInsetsListener(container) { v, insets ->
            val sys = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            if (immersive || fullScreen) v.setPadding(0, 0, 0, ime.bottom)
            else v.setPadding(sys.left, sys.top, sys.right, maxOf(sys.bottom, ime.bottom))
            WindowInsetsCompat.CONSUMED
        }

        val runtime = Gecko.runtime(this)
        val start = Core.run("startup")
        val desktop = start.optJSONObject("value")?.optBoolean("desktop") ?: false
        val userAgent = start.optJSONObject("value")?.optString("user_agent").orEmpty()
        session = GeckoSession(
            GeckoSessionSettings.Builder()
                .userAgentMode(if (desktop) GeckoSessionSettings.USER_AGENT_MODE_DESKTOP else GeckoSessionSettings.USER_AGENT_MODE_MOBILE)
                .viewportMode(if (desktop) GeckoSessionSettings.VIEWPORT_MODE_DESKTOP else GeckoSessionSettings.VIEWPORT_MODE_MOBILE)
                .apply { if (userAgent.isNotEmpty()) userAgentOverride(userAgent) }
                .build(),
        )
        session.navigationDelegate = navigation
        session.progressDelegate = progress
        session.contentDelegate = content
        session.permissionDelegate = permissions
        session.promptDelegate = prompts
        // Keeps the app alive and shows the media notification while it plays.
        session.setMediaSessionDelegate(PlaybackDelegate(applicationContext) { askForNotifications() })
        session.open(runtime)
        geckoView.setSession(session)

        effects.run(start)
        if (intent?.action == ACTION_SETTINGS) settingsWanted = true

        // Load only once the extensions are in, so the bridge reaches the page.
        // The sign-in page on the first launch after install, the player's home
        // page after that (the core decides); a player link wins over both.
        val startUrl = start.optJSONObject("value")?.optString("start")?.takeIf { it.isNotEmpty() }
            ?: "https://open.spotify.com/"
        val first = linkFrom(intent) ?: startUrl
        var loaded = false
        var attached = false
        fun attachBridge() {
            val ext = Gecko.bridge ?: return
            if (attached) return
            attached = true
            session.webExtensionController.setMessageDelegate(ext, bridge, NATIVE_APP)
        }
        fun load() {
            if (loaded || isDestroyed) return
            loaded = true
            attachBridge()
            session.loadUri(first)
        }
        Gecko.whenReady {
            if (isDestroyed) return@whenReady
            if (Gecko.bridge == null) {
                effects.toast("Sabi Resonance: bridge extension failed: ${Gecko.bridgeError ?: "unknown error"}")
            }
            // Without this, a missing or broken uBlock Origin is invisible:
            // the player just shows ads.
            if (Gecko.ublock == null) {
                effects.toast("Sabi Resonance: uBlock Origin failed to load: ${Gecko.ublockError ?: "not in this build"}")
            }
            if (!loaded) {
                load()
            } else if (!attached && Gecko.bridge != null) {
                // Loaded early (see below); reload so the bridge reaches the page.
                attachBridge()
                session.reload()
            }
        }
        // Don't leave the screen blank if an install hangs.
        main.postDelayed({ load() }, 10_000)

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = back()
        })
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        linkFrom(intent)?.let { session.loadUri(it) }
        if (intent.action == ACTION_SETTINGS) openSettings()
    }

    override fun onDestroy() {
        // The player lives in this activity's session, so without it there is
        // nothing left to keep alive. Android Auto may still be connected, so
        // tell it (and the lock screen) that nothing is playing now.
        Playback.reset()
        Playback.changed()
        PlaybackService.stop(this)
        session.close()
        super.onDestroy()
    }

    /**
     * Leaves the app. While audio is playing the app goes to the background
     * and keeps playing (the service is holding it); otherwise it closes.
     */
    fun leave() {
        if (Playback.playing) moveTaskToBack(true) else finishAffinity()
    }

    private fun askForNotifications() {
        if (Build.VERSION.SDK_INT < 33 || askedForNotifications) return
        askedForNotifications = true
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return
        notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    /** A player link Sabi Resonance was opened with. */
    private fun linkFrom(intent: Intent?): String? {
        val url = intent?.takeIf { it.action == Intent.ACTION_VIEW }?.dataString ?: return null
        return url.takeIf { Core.run("classify", JSONObject().put("url", it)).optString("value") == "allow" }
    }

    // ---- What the core asks for -------------------------------------------

    fun setBars(color: Int, light: Boolean, immersive: Boolean) {
        barColor = color
        lightBars = light
        this.immersive = immersive
        applyBars()
    }

    private fun applyBars() {
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        if (immersive || fullScreen) {
            controller.hide(WindowInsetsCompat.Type.systemBars())
            controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        } else {
            controller.show(WindowInsetsCompat.Type.systemBars())
            controller.isAppearanceLightStatusBars = lightBars
            controller.isAppearanceLightNavigationBars = lightBars
        }
        container.setBackgroundColor(if (fullScreen) Color.BLACK else barColor)
        ViewCompat.requestApplyInsets(container)
    }

    fun setDesktop(desktop: Boolean, userAgent: String) {
        session.settings.setUserAgentOverride(userAgent.ifEmpty { null })
        session.settings.userAgentMode =
            if (desktop) GeckoSessionSettings.USER_AGENT_MODE_DESKTOP else GeckoSessionSettings.USER_AGENT_MODE_MOBILE
        session.settings.viewportMode =
            if (desktop) GeckoSessionSettings.VIEWPORT_MODE_DESKTOP else GeckoSessionSettings.VIEWPORT_MODE_MOBILE
    }

    // ---- Settings from the launcher shortcut --------------------------------

    private var pageUrl = ""
    private var warnedNoBridge = false

    /** Set when the settings shortcut arrives before the page is ready. */
    private var settingsWanted = false

    /**
     * Opens Sabi's settings without the page's gear button: the launcher
     * shortcut ("Sabi settings") works on every page.
     */
    private fun openSettings() {
        val p = port
        if (p == null) {
            settingsWanted = true
            return
        }
        settingsWanted = false
        val reply = Core.run("settings_open")
        effects.run(reply)
        val html = reply.optString("value")
        if (html.isEmpty()) return
        p.postMessage(
            JSONObject().put("event", "back").put("action", JSONObject().put("do", "render").put("html", html)),
        )
    }

    // ---- Back button --------------------------------------------------------

    private fun back() {
        if (fullScreen) {
            session.exitFullScreen()
            return
        }
        val reply = Core.run("back_pressed")
        effects.run(reply)
        val action = reply.optJSONObject("value") ?: return
        if (action.optString("do") == "nothing") return
        val p = port
        if (p == null) {
            // No bridge on this page (an error page, say): plain back.
            if (canGoBack) session.goBack() else leave()
            return
        }
        p.postMessage(JSONObject().put("event", "back").put("action", action))
    }

    // ---- The bridge extension ----------------------------------------------

    private val bridge = object : WebExtension.MessageDelegate {
        // One-off messages (runtime.sendNativeMessage). The bridge uses the
        // port below; this stays for anything that still sends this way.
        override fun onMessage(nativeApp: String, message: Any, sender: WebExtension.MessageSender): GeckoResult<Any>? {
            val msg = message as? JSONObject ?: return null
            val result = GeckoResult<Any>()
            handle(msg) { reply -> result.complete(reply) }
            return result
        }

        override fun onConnect(p: WebExtension.Port) {
            port = p
            if (settingsWanted) main.post { openSettings() }
            p.setDelegate(object : WebExtension.PortDelegate {
                override fun onPortMessage(message: Any, port: WebExtension.Port) {
                    val msg = message as? JSONObject ?: return
                    val id = msg.opt("id")
                    handle(msg) { reply ->
                        if (id != null) port.postMessage(JSONObject().put("id", id).put("reply", reply))
                    }
                }

                override fun onDisconnect(port: WebExtension.Port) {
                    if (this@MainActivity.port === port) this@MainActivity.port = null
                }
            })
        }
    }

    /** Runs one bridge request through the core; [done] gets the reply on the main thread. */
    private fun handle(msg: JSONObject, done: (JSONObject) -> Unit) {
        val cmd = msg.optString("cmd")
        val args = msg.optJSONObject("args") ?: JSONObject()
        if (cmd == "log") {
            // Problems in the page side; shown while Sabi Resonance is new.
            val text = "${args.optString("where")}: ${args.optString("message")}"
            Log.w(TAG, "bridge: $text")
            effects.toast("Sabi Resonance: $text")
            done(JSONObject())
            return
        }
        if (cmd == "back_page_result") args.put("can_go_back", canGoBack)
        // Off the UI thread, so a slow core call never freezes the page.
        worker.execute {
            val reply = Core.run(cmd, args)
            main.post {
                effects.run(reply)
                done(reply)
            }
        }
    }

    // ---- GeckoView delegates -----------------------------------------------

    private val navigation = object : GeckoSession.NavigationDelegate {
        override fun onLoadRequest(session: GeckoSession, request: LoadRequest): GeckoResult<AllowOrDeny> {
            val reply = Core.run("classify", JSONObject().put("url", request.uri))
            effects.run(reply)
            return GeckoResult.fromValue(if (reply.optString("value") == "allow") AllowOrDeny.ALLOW else AllowOrDeny.DENY)
        }

        override fun onCanGoBack(session: GeckoSession, canGoBack: Boolean) {
            this@MainActivity.canGoBack = canGoBack
        }
    }

    private val progress = object : GeckoSession.ProgressDelegate {
        override fun onPageStart(session: GeckoSession, url: String) {
            pageUrl = url
            effects.run(Core.run("page_started"))
        }

        override fun onPageStop(session: GeckoSession, success: Boolean) {
            // The bridge connects as soon as a player page starts; if it
            // hasn't by the time the page finishes, the settings screen
            // can't work. Say so once, so it's not a silent failure.
            val onPlayer = Regex("^https://([a-z0-9-]+\\.)?spotify\\.com/").containsMatchIn(pageUrl)
            if (success && onPlayer && port == null && !warnedNoBridge) {
                warnedNoBridge = true
                effects.toast("Sabi Resonance: the page bridge isn't running, so the settings screen won't work")
            }
        }
    }

    private val content = object : GeckoSession.ContentDelegate {
        override fun onFullScreen(session: GeckoSession, fullScreen: Boolean) {
            this@MainActivity.fullScreen = fullScreen
            applyBars()
        }

        override fun onCrash(session: GeckoSession) = recreate()

        override fun onKill(session: GeckoSession) = recreate()
    }

    private val permissions = object : GeckoSession.PermissionDelegate {
        // Let the player play with sound, and use DRM: the player's streams are
        // Widevine-protected, so without PERMISSION_MEDIA_KEY_SYSTEM_ACCESS
        // nothing plays. Refuse everything else (notifications, location, …).
        override fun onContentPermissionRequest(session: GeckoSession, perm: ContentPermission): GeckoResult<Int> {
            val allow = perm.permission == GeckoSession.PermissionDelegate.PERMISSION_AUTOPLAY_AUDIBLE ||
                perm.permission == GeckoSession.PermissionDelegate.PERMISSION_AUTOPLAY_INAUDIBLE ||
                perm.permission == GeckoSession.PermissionDelegate.PERMISSION_MEDIA_KEY_SYSTEM_ACCESS
            return GeckoResult.fromValue(if (allow) ContentPermission.VALUE_ALLOW else ContentPermission.VALUE_DENY)
        }
    }

    companion object {
        private const val TAG = "SabiResonance"
        /** Must match browser.runtime.sendNativeMessage("sabi", …) in the bridge. */
        const val NATIVE_APP = "sabi"
        const val ACTION_SETTINGS = "io.github.kemonoelite.sabiresonance.SETTINGS"
    }
}
