package io.github.kemonoelite.sabiresonance

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/**
 * Keeps the app alive while audio plays, so Android doesn't pause or kill the
 * player when the app leaves the screen.
 *
 * The player itself is the web page in GeckoView; this service doesn't play
 * anything. It is a foreground service of the media-playback type, and it
 *  - shows the media notification (track, artist, previous / play-pause /
 *    next / stop), which also puts controls on the lock screen;
 *  - owns an Android media session, so headset and Bluetooth buttons work;
 *  - holds a CPU and a Wi-Fi lock while audio plays, and while a play
 *    request is on its way to the page, so streaming (and resuming after a
 *    long pause) doesn't stall with the screen off.
 * Everything it shows comes from [Playback]; every button goes back to the
 * page through it.
 *
 * It starts when the page begins playing (see [PlaybackDelegate]) and stops
 * from the notification's Stop button, when the page's media session has been
 * gone for [IDLE_MS], or when the activity is destroyed.
 */
class PlaybackService : Service() {
    private lateinit var session: MediaSession
    private val main = Handler(Looper.getMainLooper())
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    /** Ends the service once the page's media session has stayed gone. */
    private val stopWhenIdle = Runnable { stopSelf() }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.playback_channel), NotificationManager.IMPORTANCE_LOW)
                .apply { setShowBadge(false) },
        )
        session = MediaSession(this, TAG).apply {
            // Lock screen, headset and Bluetooth buttons arrive here.
            setCallback(
                object : MediaSession.Callback() {
                    override fun onPlay() = Playback.play()
                    override fun onPause() = Playback.pause()
                    override fun onSkipToNext() = Playback.next()
                    override fun onSkipToPrevious() = Playback.previous()
                    override fun onStop() = quit()
                },
            )
            isActive = true
        }
        running = true
        Playback.listener = ::update
        // Must reach startForeground within seconds of startForegroundService.
        update()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_PLAY_PAUSE -> if (Playback.playing) Playback.pause() else Playback.play()
            ACTION_NEXT -> Playback.next()
            ACTION_PREVIOUS -> Playback.previous()
            ACTION_STOP -> {
                quit()
                return START_NOT_STICKY
            }
        }
        update()
        // Not sticky: if Android kills the process the page is gone too, so a
        // restarted service would have nothing to keep alive.
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        running = false
        Playback.listener = null
        main.removeCallbacksAndMessages(null)
        holdLocks(false)
        session.isActive = false
        session.release()
        super.onDestroy()
    }

    /** Stops the audio and takes the notification away. */
    private fun quit() {
        Playback.stop()
        stopSelf()
    }

    /** Brings the media session, the notification and the locks in line with [Playback]. */
    private fun update() {
        val playing = Playback.playing

        val meta = MediaMetadata.Builder()
        Playback.title?.let { meta.putString(MediaMetadata.METADATA_KEY_TITLE, it) }
        Playback.artist?.let { meta.putString(MediaMetadata.METADATA_KEY_ARTIST, it) }
        Playback.album?.let { meta.putString(MediaMetadata.METADATA_KEY_ALBUM, it) }
        session.setMetadata(meta.build())
        session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(SESSION_ACTIONS)
                // The page doesn't tell us the position, so no seek bar.
                .setState(
                    if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                    PlaybackState.PLAYBACK_POSITION_UNKNOWN,
                    if (playing) 1f else 0f,
                )
                .build(),
        )

        try {
            // Also how the notification is updated: calling it again replaces it.
            ServiceCompat.startForeground(
                this,
                NOTIFICATION_ID,
                notification(playing),
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK,
            )
        } catch (t: Throwable) {
            // Android refused (started from the background, or a missing permission).
            Log.w(TAG, "could not go to the foreground", t)
            stopSelf()
            return
        }

        holdLocks(playing || Playback.resuming)

        // The page's media session can drop for a moment between tracks, so
        // don't stop at once: only when it has stayed gone.
        main.removeCallbacks(stopWhenIdle)
        if (!Playback.active) main.postDelayed(stopWhenIdle, IDLE_MS)
    }

    private fun notification(playing: Boolean): Notification {
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val playPause = if (playing) {
            action(R.drawable.ic_pause, R.string.playback_pause, ACTION_PLAY_PAUSE)
        } else {
            action(R.drawable.ic_play, R.string.playback_play, ACTION_PLAY_PAUSE)
        }
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(Playback.title ?: getString(R.string.app_name))
            .setContentText(Playback.artist ?: getString(if (playing) R.string.playback_playing else R.string.playback_paused))
            .setContentIntent(open)
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOnlyAlertOnce(true)
            .setOngoing(true)
            .setShowWhen(false)
            .addAction(action(R.drawable.ic_skip_previous, R.string.playback_previous, ACTION_PREVIOUS))
            .addAction(playPause)
            .addAction(action(R.drawable.ic_skip_next, R.string.playback_next, ACTION_NEXT))
            .addAction(action(R.drawable.ic_stop, R.string.playback_stop, ACTION_STOP))
            .setStyle(
                Notification.MediaStyle()
                    .setMediaSession(session.sessionToken)
                    .setShowActionsInCompactView(0, 1, 2),
            )
            .build()
    }

    private fun action(icon: Int, label: Int, name: String): Notification.Action {
        val intent = PendingIntent.getService(
            this,
            0,
            Intent(this, PlaybackService::class.java).setAction(name),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Action.Builder(Icon.createWithResource(this, icon), getString(label), intent).build()
    }

    /**
     * A CPU lock and a Wi-Fi lock while audio is playing (or about to), so the
     * stream keeps flowing with the screen off. Released as soon as it pauses.
     */
    @SuppressLint("WakelockTimeout")
    private fun holdLocks(hold: Boolean) {
        if (hold) {
            if (wakeLock == null) {
                wakeLock = getSystemService(PowerManager::class.java)
                    ?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, LOCK_TAG)
                    ?.apply {
                        setReferenceCounted(false)
                        acquire()
                    }
            }
            if (wifiLock == null) {
                wifiLock = applicationContext.getSystemService(WifiManager::class.java)
                    ?.createWifiLock(wifiLockMode(), LOCK_TAG)
                    ?.apply {
                        setReferenceCounted(false)
                        acquire()
                    }
            }
        } else {
            wakeLock?.takeIf { it.isHeld }?.release()
            wakeLock = null
            wifiLock?.takeIf { it.isHeld }?.release()
            wifiLock = null
        }
    }

    @Suppress("DEPRECATION")
    private fun wifiLockMode(): Int =
        if (Build.VERSION.SDK_INT >= 34) WifiManager.WIFI_MODE_FULL_LOW_LATENCY else WifiManager.WIFI_MODE_FULL_HIGH_PERF

    companion object {
        private const val TAG = "SabiResonance"
        private const val CHANNEL = "playback"
        private const val NOTIFICATION_ID = 1
        private const val LOCK_TAG = "SabiResonance:playback"

        /** How long the page's media session may stay gone before the service stops. */
        private const val IDLE_MS = 15_000L

        private const val ACTION_PLAY_PAUSE = "io.github.kemonoelite.sabiresonance.PLAY_PAUSE"
        private const val ACTION_NEXT = "io.github.kemonoelite.sabiresonance.NEXT"
        private const val ACTION_PREVIOUS = "io.github.kemonoelite.sabiresonance.PREVIOUS"
        private const val ACTION_STOP = "io.github.kemonoelite.sabiresonance.STOP"

        private const val SESSION_ACTIONS = PlaybackState.ACTION_PLAY or
            PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE or
            PlaybackState.ACTION_SKIP_TO_NEXT or
            PlaybackState.ACTION_SKIP_TO_PREVIOUS or
            PlaybackState.ACTION_STOP

        /** Whether the service is up. Main thread only. */
        var running = false
            private set

        /**
         * Starts the service unless it is already running. Android only allows
         * this while the app is on screen, which is when the player starts;
         * if it refuses, playback carries on without the service.
         */
        fun ensureRunning(context: Context) {
            if (running) return
            try {
                ContextCompat.startForegroundService(context, Intent(context, PlaybackService::class.java))
            } catch (t: Throwable) {
                Log.w(TAG, "could not start the playback service", t)
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, PlaybackService::class.java))
        }
    }
}
