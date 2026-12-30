package de.paulherter.swiftly.music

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
import de.paulherter.swiftly.shared.translated

/**
 * **Keeps the app loading while it is not in front** (the player's `DownloadService`): it holds no download itself, [DownloadHost] does.
 * Every `startForegroundService` needs its own `startForeground`, so the service only ends in `onStartCommand` or when no start is on its way.
 */
class DownloadService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Can throw from Android 14 on, once the day's time for `dataSync` is used up: the download goes on without the service.
        val front = runCatching {
            val card = card(this)
            if (Build.VERSION.SDK_INT >= 29) startForeground(NUMBER, card, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC) else startForeground(NUMBER, card)
        }.onFailure { Log.w(LogTag, "downloads not in the foreground: ${it.javaClass.simpleName}") }.isSuccess
        if (!turn.arrived(front)) { stopForeground(STOP_FOREGROUND_REMOVE); stopSelf(startId) }
        return START_NOT_STICKY
    }

    /**
     * Android 15: six hours a day in the background at most, then the service has to end within seconds. What is left loads while the app
     * lives; the core keeps the queue, and opening the app gives the service new time.
     */
    override fun onTimeout(startId: Int, fgsType: Int) {
        Log.w(LogTag, "downloads: the system's time is used up")
        turn.refused()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    companion object {
        private const val CHANNEL = "downloads"
        private const val NUMBER = 42

        // Main thread only, like the service itself.
        private val turn = ServiceTurn()
        /** Songs on the device and songs chosen; null: how far it is nobody can say. */
        private var share: Pair<Int, Int>? = null

        private fun card(context: Context): Notification {
            context.getSystemService(NotificationManager::class.java)
                .createNotificationChannel(NotificationChannel(CHANNEL, translated("Downloads"), NotificationManager.IMPORTANCE_LOW))
            val open = PendingIntent.getActivity(context, 1, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            return Notification.Builder(context, CHANNEL).setSmallIcon(de.paulherter.swiftly.shared.R.drawable.ic_arrow_circle_down).setContentTitle(translated("Downloads"))
                .setProgress(share?.second ?: 0, share?.first ?: 0, share == null).setContentIntent(open).setOngoing(true).setOnlyAlertOnce(true).build()
        }

        /** Something loads, [done] of [total] songs; or nothing does any more. */
        fun show(context: Context, loads: Boolean, songs: Pair<Int, Int>?) {
            val changed = songs != share
            share = songs
            when (turn.next(loads, changed)) {
                // From the background Android may refuse; the download runs as long as the app lives.
                ServiceTurn.Act.Start -> runCatching { ContextCompat.startForegroundService(context, Intent(context, DownloadService::class.java)) }
                    .onSuccess { turn.started() }
                    .onFailure { Log.w(LogTag, "download service not started: ${it.javaClass.simpleName}"); turn.refused() }
                // Without the permission the system drops the card; the service runs all the same.
                ServiceTurn.Act.Card -> runCatching { context.getSystemService(NotificationManager::class.java).notify(NUMBER, card(context)) }
                ServiceTurn.Act.Stop -> runCatching { context.stopService(Intent(context, DownloadService::class.java)) }
                ServiceTurn.Act.Nothing -> {}
            }
        }

        /** The app came to the front: the system lets the service start again. */
        fun allowed() = turn.allowed()
    }
}

/**
 * **When the service starts and ends**, without Android. Refused once (from the background, or the day's time is used up) it is not
 * asked for again until the app comes to the front: the system would refuse every time.
 */
internal class ServiceTurn {
    enum class Act { Start, Card, Stop, Nothing }

    /** The service should run. */
    private var wished = false
    /** Starts whose `onStartCommand` is still to come: until then nothing may stop the service. */
    private var coming = 0
    private var closed = false

    fun next(loads: Boolean, changed: Boolean): Act = when {
        loads && !wished -> if (closed) Act.Nothing else Act.Start
        loads -> if (changed && coming == 0) Act.Card else Act.Nothing
        wished -> { wished = false; if (coming == 0) Act.Stop else Act.Nothing }
        else -> Act.Nothing
    }

    fun started() { wished = true; coming++ }

    /** `onStartCommand` ran, in the [front] or not. False: the service ends right there. */
    fun arrived(front: Boolean): Boolean {
        if (coming > 0) coming--
        if (!front) refused()
        return wished
    }

    fun refused() { wished = false; closed = true }
    fun allowed() { closed = false }
}
