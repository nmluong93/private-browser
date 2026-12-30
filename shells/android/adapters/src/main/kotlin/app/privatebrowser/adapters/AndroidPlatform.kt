package app.privatebrowser.adapters

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import java.security.SecureRandom
import java.util.concurrent.atomic.AtomicLong
import uniffi.pb_ffi.PlatformAdapter

/** `PlatformPort` on Android. */
class AndroidPlatform(private val context: Context) : PlatformAdapter {
    private val random = SecureRandom()
    private val lastTime = AtomicLong(0)

    override fun dataDir(): String = context.noBackupFilesDir.absolutePath

    override fun isOnline(): Boolean {
        val manager = context.getSystemService(ConnectivityManager::class.java)
        return manager.getNetworkCapabilities(manager.activeNetwork)
            ?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
    }

    // The contract wants time that never goes backwards within a process,
    // even when the user or the network changes the clock.
    override fun nowUnixMs(): ULong =
        lastTime.accumulateAndGet(System.currentTimeMillis(), ::maxOf).toULong()

    override fun randomBytes(len: UInt): ByteArray =
        ByteArray(len.toInt()).also(random::nextBytes)
}
