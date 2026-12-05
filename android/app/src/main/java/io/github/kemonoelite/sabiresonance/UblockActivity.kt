package io.github.kemonoelite.sabiresonance

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import org.mozilla.geckoview.AllowOrDeny
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSession.NavigationDelegate.LoadRequest
import org.mozilla.geckoview.GeckoView

/** uBlock Origin's own settings (its dashboard), opened from Sabi's settings. */
class UblockActivity : ComponentActivity() {
    private lateinit var session: GeckoSession
    private var canGoBack = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val runtime = Gecko.runtime(this)
        val page = Gecko.ublock?.metaData?.optionsPageUrl
        if (page == null) {
            Toast.makeText(this, "uBlock Origin isn't available in this build", Toast.LENGTH_LONG).show()
            finish()
            return
        }
        session = GeckoSession()
        session.navigationDelegate = object : GeckoSession.NavigationDelegate {
            // uBlock's own pages load here; web links open in the browser.
            override fun onLoadRequest(session: GeckoSession, request: LoadRequest): GeckoResult<AllowOrDeny> {
                val uri = request.uri
                if (uri.startsWith("moz-extension:") || uri.startsWith("about:")) return GeckoResult.fromValue(AllowOrDeny.ALLOW)
                runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(uri))) }
                return GeckoResult.fromValue(AllowOrDeny.DENY)
            }

            override fun onCanGoBack(session: GeckoSession, canGoBack: Boolean) {
                this@UblockActivity.canGoBack = canGoBack
            }
        }
        session.promptDelegate = Prompts(this)
        session.open(runtime)
        val view = GeckoView(this)
        view.setSession(session)
        // Keep clear of the status/navigation bars and keyboard (Android 15
        // always draws apps edge to edge).
        val container = FrameLayout(this)
        container.addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        ViewCompat.setOnApplyWindowInsetsListener(container) { v, insets ->
            val sys = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime())
            v.setPadding(sys.left, sys.top, sys.right, sys.bottom)
            WindowInsetsCompat.CONSUMED
        }
        setContentView(container)
        session.loadUri(page)

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (canGoBack) session.goBack() else finish()
            }
        })
    }

    override fun onDestroy() {
        if (::session.isInitialized) session.close()
        super.onDestroy()
    }
}
