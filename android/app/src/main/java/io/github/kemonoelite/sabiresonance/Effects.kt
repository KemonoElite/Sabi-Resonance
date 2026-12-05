package io.github.kemonoelite.sabiresonance

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.os.PowerManager
import android.provider.Settings
import android.util.Log
import android.widget.Toast
import org.json.JSONObject

/**
 * Carries out the effects in a core reply (see `Effect` in sabi-resonance/src/app.rs).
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
            "exit" -> activity.leave()
            "open_external" -> openExternal(e.getString("url"))
            "open_ublock" -> activity.startActivity(Intent(activity, UblockActivity::class.java))
            "request_battery_exemption" -> requestBatteryExemption()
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

    /**
     * Shows Android's "Let Sabi Resonance always run in the background?"
     * prompt, unless battery optimisation is already off for the app. If this
     * device has no such prompt, opens the battery-optimisation list instead.
     * (Needs REQUEST_IGNORE_BATTERY_OPTIMIZATIONS in the manifest.)
     */
    @SuppressLint("BatteryLife")
    private fun requestBatteryExemption() {
        val power = activity.getSystemService(PowerManager::class.java)
        if (power?.isIgnoringBatteryOptimizations(activity.packageName) == true) return
        try {
            activity.startActivity(
                Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${activity.packageName}")),
            )
        } catch (noPrompt: ActivityNotFoundException) {
            try {
                activity.startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
            } catch (noList: ActivityNotFoundException) {
                Log.w(TAG, "no battery optimisation screen on this device", noList)
            }
        }
    }

    companion object {
        private const val TAG = "SabiResonance"
    }
}
