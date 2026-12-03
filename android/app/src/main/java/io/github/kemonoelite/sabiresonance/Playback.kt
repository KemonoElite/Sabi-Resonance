package io.github.kemonoelite.sabiresonance

import android.content.Context
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.MediaSession as GeckoMediaSession

/**
 * What the player page is playing right now, and the controls for it.
 *
 * [PlaybackDelegate] fills this in from GeckoView's media-session events;
 * [PlaybackService] reads it for its notification and calls the controls when
 * a button is pressed. Main thread only.
 */
object Playback {
    /** The page has a media session: audio is playing, or paused part-way. */
    var active = false
        private set

    var playing = false
        private set

    var title: String? = null
        private set

    var artist: String? = null
        private set

    var album: String? = null
        private set

    /** Set by the service while it runs; called after every change. */
    var listener: (() -> Unit)? = null

    /** GeckoView's side of the session, used to send controls to the page. */
    private var session: GeckoMediaSession? = null

    fun activate(session: GeckoMediaSession) {
        this.session = session
        active = true
        changed()
    }

    fun deactivate() {
        session = null
        active = false
        playing = false
        title = null
        artist = null
        album = null
        changed()
    }

    fun setPlaying(on: Boolean) {
        if (playing == on) return
        playing = on
        changed()
    }

    fun setMetadata(title: String?, artist: String?, album: String?) {
        this.title = title?.takeIf { it.isNotBlank() }
        this.artist = artist?.takeIf { it.isNotBlank() }
        this.album = album?.takeIf { it.isNotBlank() }
        changed()
    }

    /** Tells the service to redraw its notification. */
    fun changed() {
        listener?.invoke()
    }

    /** Forgets everything without telling anyone (the activity is going away). */
    fun reset() {
        session = null
        active = false
        playing = false
        title = null
        artist = null
        album = null
    }

    // ---- Controls (sent to the page) ----------------------------------------

    fun play() {
        session?.play()
    }

    fun pause() {
        session?.pause()
    }

    fun next() {
        session?.nextTrack()
    }

    fun previous() {
        session?.previousTrack()
    }

    /** Pauses, then ends the media session; pausing first covers pages that ignore "stop". */
    fun stop() {
        session?.pause()
        session?.stop()
    }
}

/**
 * Listens to the page's media session (what GeckoView reports when the player
 * starts, pauses or changes track) and keeps [Playback] and the service in
 * step. Set on the session in MainActivity.
 */
class PlaybackDelegate(
    private val context: Context,
    private val onPlaybackStarted: () -> Unit,
) : GeckoMediaSession.Delegate {
    override fun onActivated(session: GeckoSession, mediaSession: GeckoMediaSession) {
        Playback.activate(mediaSession)
        PlaybackService.ensureRunning(context)
        onPlaybackStarted()
    }

    override fun onDeactivated(session: GeckoSession, mediaSession: GeckoMediaSession) {
        Playback.deactivate()
    }

    override fun onMetadata(
        session: GeckoSession,
        mediaSession: GeckoMediaSession,
        meta: GeckoMediaSession.Metadata,
    ) {
        Playback.setMetadata(meta.title, meta.artist, meta.album)
    }

    override fun onPlay(session: GeckoSession, mediaSession: GeckoMediaSession) {
        Playback.setPlaying(true)
        // The service may have been stopped from its notification while the
        // media session stayed open; playing again brings it back.
        PlaybackService.ensureRunning(context)
    }

    override fun onPause(session: GeckoSession, mediaSession: GeckoMediaSession) {
        Playback.setPlaying(false)
    }

    override fun onStop(session: GeckoSession, mediaSession: GeckoMediaSession) {
        Playback.setPlaying(false)
    }
}
