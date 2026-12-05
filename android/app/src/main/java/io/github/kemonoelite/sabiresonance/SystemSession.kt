package io.github.kemonoelite.sabiresonance

import android.content.Context
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState

/**
 * The app's one Android media session: what the lock screen, the
 * notification, headset and Bluetooth buttons, and Android Auto see and
 * control. It mirrors [Playback], and every button on it goes back to the
 * page through [Playback].
 *
 * It lives as long as the app's process, not as long as one service, because
 * two services use it: [PlaybackService] (the notification) and
 * [CarBrowserService] (Android Auto), and Android Auto can connect while
 * nothing is playing. It is only *active* (taking media buttons, shown by the
 * system) while the page has a media session of its own. Main thread only.
 */
object SystemSession {
    private const val TAG = "SabiResonance"

    /** The page's media session can't move to a position, so only these. */
    private const val ACTIONS = PlaybackState.ACTION_PLAY or
        PlaybackState.ACTION_PAUSE or
        PlaybackState.ACTION_PLAY_PAUSE or
        PlaybackState.ACTION_SKIP_TO_NEXT or
        PlaybackState.ACTION_SKIP_TO_PREVIOUS or
        PlaybackState.ACTION_STOP or
        PlaybackState.ACTION_PLAY_FROM_MEDIA_ID

    private var session: MediaSession? = null
    private var appContext: Context? = null

    /** The session, made on first use. */
    fun get(context: Context): MediaSession {
        session?.let { return it }
        val app = context.applicationContext
        appContext = app
        val s = MediaSession(app, TAG).apply {
            setCallback(
                object : MediaSession.Callback() {
                    override fun onPlay() = Playback.play()
                    override fun onPause() = Playback.pause()
                    override fun onSkipToNext() = Playback.next()
                    override fun onSkipToPrevious() = Playback.previous()
                    override fun onStop() = PlaybackService.quit()

                    // Android Auto's "now playing" entry (see CarBrowserService).
                    override fun onPlayFromMediaId(mediaId: String?, extras: android.os.Bundle?) = Playback.play()
                },
            )
        }
        session = s
        Playback.addListener(::sync)
        sync()
        return s
    }

    /** Brings the session in line with [Playback]. */
    fun sync() {
        val s = session ?: return
        val app = appContext ?: return

        val meta = MediaMetadata.Builder()
        Playback.title?.let { meta.putString(MediaMetadata.METADATA_KEY_TITLE, it) }
        Playback.artist?.let { meta.putString(MediaMetadata.METADATA_KEY_ARTIST, it) }
        Playback.album?.let { meta.putString(MediaMetadata.METADATA_KEY_ALBUM, it) }
        // The cover: the lock screen, the media controls and the car show this one.
        Playback.artwork?.let {
            meta.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it)
            meta.putBitmap(MediaMetadata.METADATA_KEY_ART, it)
        }
        s.setMetadata(meta.build())

        val state = PlaybackState.Builder().setActions(ACTIONS)
        when {
            Playback.active -> state.setState(
                if (Playback.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                // The page doesn't tell us the position, so no seek bar.
                PlaybackState.PLAYBACK_POSITION_UNKNOWN,
                if (Playback.playing) 1f else 0f,
            )
            // Between tracks the page's session can drop for a moment; the
            // service is still up then, so just show "paused".
            PlaybackService.running -> state.setState(PlaybackState.STATE_PAUSED, PlaybackState.PLAYBACK_POSITION_UNKNOWN, 0f)
            // Nothing to control: the player lives in the app's page on the
            // phone, so the car can only say where to start it.
            else -> state
                .setActions(0)
                .setState(PlaybackState.STATE_ERROR, PlaybackState.PLAYBACK_POSITION_UNKNOWN, 0f)
                .setErrorMessage(PlaybackState.ERROR_CODE_APP_ERROR, app.getString(R.string.car_start_on_phone))
        }
        s.setPlaybackState(state.build())

        // Active only while there is something to control, so an idle app
        // doesn't take the headset's play button from other players.
        s.isActive = Playback.active || PlaybackService.running
    }
}
