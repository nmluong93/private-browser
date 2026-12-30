package app.privatebrowser

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/**
 * Tells Android that the user waits for a download, so the app keeps
 * running in the background until it ends. It does no work itself, and
 * its notification never says what is downloaded.
 */
class DownloadService : Service() {
    private var awake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        current = this
        ServiceCompat.startForeground(
            this, NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
        )
        if ((application as PrivateBrowserApp).browser.videos.running.isEmpty()) {
            stopSelf() // it ended before this began
        } else if (awake == null) {
            awake = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "privatebrowser:download")
                .apply { acquire(LONGEST_MS) }
        }
        return START_NOT_STICKY
    }

    // Android's daily limit: the download goes on while the app is open.
    override fun onTimeout(startId: Int, fgsType: Int) = stopSelf()

    override fun onDestroy() {
        if (current === this) current = null
        awake?.takeIf { it.isHeld }?.release()
        super.onDestroy()
    }

    private fun notification() = NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_download)
        .setContentTitle(getString(R.string.video_notice))
        .setProgress(0, 0, true)
        .setOngoing(true)
        .setContentIntent(
            PendingIntent.getActivity(
                this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
            )
        )
        .build()

    companion object {
        private const val CHANNEL = "downloads"
        private const val NOTIFICATION = 1
        private const val LONGEST_MS = 6 * 60 * 60 * 1000L
        private var current: DownloadService? = null

        fun start(app: Application) {
            app.getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(
                    CHANNEL, app.getString(R.string.downloads), NotificationManager.IMPORTANCE_LOW,
                )
            )
            try {
                ContextCompat.startForegroundService(app, Intent(app, DownloadService::class.java))
            } catch (_: IllegalStateException) {
                // The user just left the app: the download goes on as long
                // as Android lets it.
            }
        }

        /** Before the service has started, it stops by itself. */
        fun stop() {
            current?.stopSelf()
        }
    }
}
