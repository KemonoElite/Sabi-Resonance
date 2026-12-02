package io.github.kemonoelite.sabiresonance

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.util.Log
import android.widget.Toast
import org.json.JSONObject

/**
 * Carries out the effects in a core reply (see `Effect` in core/src/app.rs).
 * Nothing here decides anything; it only does what Android alone can do.
 */
class Effects(private val activity: MainActivity) {
    fun run(reply: JSONObject) {
        reply.optString("error").takeIf { it.isNotEmpty() }?.let { Log.w(TAG, "core: $it") }
        val list = reply.optJSONArray("effects") ?: return
        for (i in 0 until list.length()) {
            val e = list.optJSONObject(i) ?: continue
            try {
                apply(e)
            } catch (t: Throwable) {
                Log.e(TAG, "effect ${e.optString("type")} failed", t)
            }
        }
    }

    private fun apply(e: JSONObject) {
        when (e.optString("type")) {
            "system_bars" -> activity.setBars(e.getInt("color"), e.getBoolean("light"), e.getBoolean("immersive"))
            "user_agent" -> activity.setDesktop(e.getBoolean("desktop"), e.optString("ua"))
            "reload" -> activity.session.reload()
            "go_back" -> activity.session.goBack()
            "exit" -> activity.finishAffinity()
            "open_external" -> openExternal(e.getString("url"))
            "open_ublock" -> activity.startActivity(Intent(activity, UblockActivity::class.java))
            "toast" -> toast(e.getString("text"))
            else -> Log.w(TAG, "unknown effect: $e")
        }
    }

    fun toast(text: String) = Toast.makeText(activity, text, Toast.LENGTH_SHORT).show()

    private fun openExternal(url: String) {
        try {
            activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (e: ActivityNotFoundException) {
            toast(Core.text("not_supported"))
        }
    }

    companion object {
        private const val TAG = "SabiResonance"
    }
}
