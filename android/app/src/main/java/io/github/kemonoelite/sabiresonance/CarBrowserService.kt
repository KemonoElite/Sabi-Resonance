package io.github.kemonoelite.sabiresonance

import android.graphics.Bitmap
import android.media.MediaDescription
import android.media.browse.MediaBrowser.MediaItem
import android.os.Bundle
import android.os.Process
import android.service.media.MediaBrowserService

/**
 * What Android Auto connects to. A media app shows up in the car through a
 * service like this one; the car then shows the app's media session
 * ([SystemSession]) on its screen, with the cover and the controls, and
 * steering-wheel buttons reach the page.
 *
 * The player is the web page in the app on the phone, so the car can't start
 * it or browse your library: the list holds one entry, the track that is
 * playing (or paused), and tapping it resumes. When nothing is playing the
 * car says to start something on the phone (see [SystemSession.sync]).
 *
 * Only Android Auto, Android Automotive's media centre, the Google
 * assistant, the system and this app may connect (see [mayConnect]).
 */
class CarBrowserService : MediaBrowserService() {
    /** What the list showed last; the car is told to reload only when it changes. */
    private var shown: List<Any?> = emptyList()

    /** Kept, so the same function is removed as was added. */
    private val follow: () -> Unit = { refresh() }

    override fun onCreate() {
        super.onCreate()
        sessionToken = SystemSession.get(this).sessionToken
        Playback.addListener(follow)
    }

    override fun onDestroy() {
        Playback.removeListener(follow)
        super.onDestroy()
    }

    override fun onGetRoot(clientPackageName: String, clientUid: Int, rootHints: Bundle?): BrowserRoot? {
        if (!mayConnect(clientPackageName, clientUid)) return null
        // Android's "resume" card after a restart asks for a recent item to
        // replay. There is none to offer: the player has to be opened first.
        if (rootHints?.getBoolean(BrowserRoot.EXTRA_RECENT) == true) return null
        return BrowserRoot(ROOT, null)
    }

    override fun onLoadChildren(parentId: String, result: Result<MutableList<MediaItem>>) {
        if (parentId != ROOT || !Playback.active) {
            result.sendResult(mutableListOf())
            return
        }
        val description = MediaDescription.Builder()
            .setMediaId(NOW_PLAYING)
            .setTitle(Playback.title ?: getString(R.string.car_now_playing))
            .setSubtitle(Playback.artist)
            .setDescription(Playback.album)
            .setIconBitmap(Playback.artwork?.let(::thumbnail))
            .build()
        result.sendResult(mutableListOf(MediaItem(description, MediaItem.FLAG_PLAYABLE)))
    }

    /** Tells the car to reload the list when what it shows has changed. */
    private fun refresh() {
        val now = listOf(Playback.active, Playback.title, Playback.artist, Playback.album, Playback.artwork)
        if (now == shown) return
        shown = now
        notifyChildrenChanged(ROOT)
    }

    private fun mayConnect(packageName: String, uid: Int): Boolean =
        uid == Process.myUid() || uid == Process.SYSTEM_UID || packageName in TRUSTED

    /**
     * A small copy of the cover for the list. Everything sent to the car
     * crosses a process boundary with a size limit, so not the full 512 px
     * cover; the car's now-playing screen gets that from the media session.
     */
    private fun thumbnail(cover: Bitmap): Bitmap =
        if (cover.width <= THUMB_PX && cover.height <= THUMB_PX) {
            cover
        } else {
            Bitmap.createScaledBitmap(cover, THUMB_PX, THUMB_PX, true)
        }

    companion object {
        private const val ROOT = "root"
        private const val NOW_PLAYING = "now_playing"
        private const val THUMB_PX = 192

        /** Who else may connect: the car, the assistant, and the system's media controls. */
        private val TRUSTED = setOf(
            "com.google.android.projection.gearhead", // Android Auto
            "com.google.android.carassistant", // Google Assistant in cars
            "com.google.android.googlequicksearchbox", // Google app / Assistant
            "com.android.car.media", // Android Automotive OS media centre
            "com.android.systemui", // the phone's own media controls
        )
    }
}
