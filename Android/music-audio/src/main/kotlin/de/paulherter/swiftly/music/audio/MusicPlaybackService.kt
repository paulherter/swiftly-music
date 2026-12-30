package de.paulherter.swiftly.music.audio

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.content.ContextCompat

/**
 * Keeps the app playing in the background and shows the card ([MusicPlaybackHost.notification]). Every start calls
 * `startForeground`, even one that ends right away: Android kills an app whose service was started with
 * `startForegroundService` and ends without it. So the service only ever ends in `onStartCommand` or when no start is on its way.
 */
class MusicPlaybackService : Service() {
    /** `startForeground` succeeded and nothing has ended it since. */
    private var front = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val host = host
        getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel(CHANNEL, host?.channelName ?: getString(R.string.music_channel), NotificationManager.IMPORTANCE_LOW))
        val card = host?.notification(CHANNEL)
            ?: Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.music_note).build()
        front = runCatching {
            if (Build.VERSION.SDK_INT >= 29) startForeground(NUMBER, card, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
            else startForeground(NUMBER, card)
        }.onFailure { Log.w(SystemTracks.TAG, "not in the foreground: ${it.javaClass.simpleName}") }.isSuccess
        if (intent?.action == null) { if (coming > 0) coming-- } else host?.pressed(intent.action)
        if (!front || host?.wanted != true || !wished) { front = false; stopForeground(STOP_FOREGROUND_REMOVE); stopSelf(startId) }
        host?.serviceReady()
        return START_NOT_STICKY
    }

    /** The app was swiped away: a paused player goes with it, music plays on. */
    override fun onTaskRemoved(rootIntent: Intent?) { host?.taskRemoved() }

    override fun onCreate() { super.onCreate(); running = this }
    override fun onDestroy() { if (running === this) running = null; super.onDestroy() }

    companion object {
        internal const val PLAY = "de.paulherter.swiftly.music.PLAY"
        internal const val PAUSE = "de.paulherter.swiftly.music.PAUSE"
        internal const val NEXT = "de.paulherter.swiftly.music.NEXT"
        internal const val PREVIOUS = "de.paulherter.swiftly.music.PREVIOUS"
        private const val CHANNEL = "music"
        private const val NUMBER = 41

        // Main thread only, like the service itself.
        internal var host: MusicPlaybackHost? = null
        private var running: MusicPlaybackService? = null
        /** The service should run. */
        private var wished = false
        /** Starts whose `onStartCommand` is still to come. */
        private var coming = 0

        /** Shows the changed card, without starting anything. */
        @SuppressLint("NotificationPermission") // The card of a media session needs none.
        internal fun update(context: Context) {
            val card = host?.notification(CHANNEL) ?: return
            context.getSystemService(NotificationManager::class.java).notify(NUMBER, card)
        }

        /** For playing: makes sure the service is in the foreground and says so with [MusicPlaybackHost.serviceReady]. */
        internal fun enter(context: Context) {
            // Already there: a second start could be refused in the background.
            if (running?.front == true) { update(context); host?.serviceReady(); return }
            // From the background Android may refuse (not after a media key); the sound goes on either way.
            runCatching { ContextCompat.startForegroundService(context, Intent(context, MusicPlaybackService::class.java)) }
                .onSuccess { wished = true; coming++ }
                .onFailure { Log.w(SystemTracks.TAG, "service not started: ${it.javaClass.simpleName}"); host?.serviceReady() }
        }

        /** Leaves the foreground; `keepCard` lets the card stay until it is swiped away. */
        internal fun leave(context: Context, keepCard: Boolean) {
            if (keepCard) {
                if (coming == 0) running?.let { it.front = false; it.stopForeground(Service.STOP_FOREGROUND_DETACH) }
                return
            }
            wished = false
            running?.front = false
            if (coming == 0) runCatching { context.stopService(Intent(context, MusicPlaybackService::class.java)) }
            context.getSystemService(NotificationManager::class.java).cancel(NUMBER)
        }

        internal fun press(context: Context, action: String): PendingIntent =
            PendingIntent.getForegroundService(context, 0, Intent(context, MusicPlaybackService::class.java).setAction(action),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }
}
