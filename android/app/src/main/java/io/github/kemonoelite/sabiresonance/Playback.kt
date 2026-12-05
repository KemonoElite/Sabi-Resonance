package io.github.kemonoelite.sabiresonance

import android.content.Context
import android.os.Handler
import android.os.Looper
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
    /** How long after a play request we wait for the page before asking again. */
    private const val RETRY_MS = 4_000L

    /** How long a play request may go unanswered before we stop waiting for it. */
    private const val RESUME_TIMEOUT_MS = 20_000L

    private val main = Handler(Looper.getMainLooper())

    /** The page has a media session: audio is playing, or paused part-way. */
    var active = false
        private set

    var playing = false
        private set

    /**
     * Play was pressed (notification, lock screen, headset) and the page
     * hasn't started yet. The service holds its CPU and Wi-Fi locks during
     * this too: after a long pause the page has to fetch audio and renew its
     * licence before it can play, and that mustn't stall with the screen off.
     */
    var resuming = false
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
        endResume()
        session = null
        active = false
        playing = false
        title = null
        artist = null
        album = null
        changed()
    }

    fun setPlaying(on: Boolean) {
        val resumed = on && endResume()
        if (playing == on && !resumed) return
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
        endResume()
        session = null
        active = false
        playing = false
        title = null
        artist = null
        album = null
    }

    // ---- Controls (sent to the page) ----------------------------------------

    /**
     * Asks the page to play. If it hasn't started after [RETRY_MS], asks once
     * more (a request that arrives while the page is still waking up can be
     * dropped); after [RESUME_TIMEOUT_MS] it stops waiting.
     */
    fun play() {
        val s = session ?: return
        s.play()
        if (playing) return
        main.removeCallbacks(retryPlay)
        main.removeCallbacks(giveUpResume)
        main.postDelayed(retryPlay, RETRY_MS)
        main.postDelayed(giveUpResume, RESUME_TIMEOUT_MS)
        if (!resuming) {
            resuming = true
            changed()
        }
    }

    fun pause() {
        if (endResume()) changed()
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
        if (endResume()) changed()
        session?.pause()
        session?.stop()
    }

    private val retryPlay = Runnable {
        if (resuming && !playing) session?.play()
    }

    private val giveUpResume = Runnable {
        if (endResume()) changed()
    }

    /** Stops waiting for a play request; true if one was pending. */
    private fun endResume(): Boolean {
        main.removeCallbacks(retryPlay)
        main.removeCallbacks(giveUpResume)
        if (!resuming) return false
        resuming = false
        return true
    }
}

/**
 * Listens to the page's media session (what GeckoView reports when the player
 * starts, pauses or changes track) and keeps [Playback] and the service in
 * step. Set on the session in MainActivity.
 *
 * It also keeps the page's process at high priority for as long as the media
 * session lasts, paused included. Without that, Gecko ranks the page's
 * process by what it is doing: while audio plays it stays in the foreground,
 * but once the player is paused with the app in the background or the screen
 * off, Gecko drops it to its lowest rank and lets Android treat it as cached.
 * Android 14 and later then freeze it about ten seconds later, so a play
 * pressed after a longer pause never reaches the page and the player seems to
 * lock up.
 */
class PlaybackDelegate(
    private val context: Context,
    private val onPlaybackStarted: () -> Unit,
) : GeckoMediaSession.Delegate {
    override fun onActivated(session: GeckoSession, mediaSession: GeckoMediaSession) {
        session.setPriorityHint(GeckoSession.PRIORITY_HIGH)
        Playback.activate(mediaSession)
        PlaybackService.ensureRunning(context)
        onPlaybackStarted()
    }

    override fun onDeactivated(session: GeckoSession, mediaSession: GeckoMediaSession) {
        session.setPriorityHint(GeckoSession.PRIORITY_DEFAULT)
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
        // Again here, in case the page went to another process since the
        // session started (the hint belongs to the page's current process).
        session.setPriorityHint(GeckoSession.PRIORITY_HIGH)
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
