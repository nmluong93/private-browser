package app.privatebrowser

import android.util.AtomicFile
import app.privatebrowser.adapters.replace
import java.io.File
import java.util.concurrent.Executors
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.withContext
import uniffi.pb_ffi.BrowserData
import uniffi.pb_ffi.FileSealer
import uniffi.pb_ffi.PlatformAdapter
import uniffi.pb_ffi.SealedFileKind
import uniffi.pb_ffi.SecureStoreAdapter

/**
 * The encrypted files: history and bookmarks, the session and the settings.
 * Everything runs in order on one background thread, so nothing recorded
 * before a Burn can be written after it (ADR 0020).
 */
class Storage(
    private val dir: File,
    private val secrets: SecureStoreAdapter,
    private val platform: PlatformAdapter,
) {
    private val queue = Executors.newSingleThreadExecutor { Thread(it, "storage") }
        .asCoroutineDispatcher()
    private lateinit var sealer: FileSealer

    /** Null until opened, or when history could not be opened. */
    @Volatile
    var data: BrowserData? = null
        private set

    class Saved(val settings: ByteArray?, val session: ByteArray?, val burnPending: Boolean)

    suspend fun open(): Saved = run {
        dir.mkdirs()
        sealer = FileSealer.open(secrets, platform)
        data = runCatching {
            BrowserData.open(File(dir, "data.db").path, secrets, platform)
        }.getOrNull()
        Saved(
            settings = read(SealedFileKind.SETTINGS),
            session = read(SealedFileKind.SESSION),
            // Burning twice is safe; restoring a burned session is not.
            burnPending = runCatching { data?.burnPending() }.getOrNull() ?: true,
        )
    }

    suspend fun save(kind: SealedFileKind, bytes: ByteArray) = run { write(kind, bytes) }

    /** Run [block] on the storage thread; null if history is unavailable. */
    suspend fun <T> withData(block: (BrowserData) -> T): T? = run { data?.let(block) }

    /**
     * Finish a Burn after the core and the engine did their part. The mark
     * goes only when every step worked; otherwise the next launch retries.
     */
    suspend fun finishBurn(settings: ByteArray, websiteDataCleared: Boolean): Boolean = run {
        // Each step runs even when another failed: erase all that can be.
        val steps = listOf(
            runCatching {
                file(SealedFileKind.SESSION).delete()
                check(!file(SealedFileKind.SESSION).baseFile.exists())
            },
            runCatching { checkNotNull(data).clearHistory() },
            runCatching { write(SealedFileKind.SETTINGS, settings) },
        )
        websiteDataCleared && steps.all { it.isSuccess } &&
            runCatching { checkNotNull(data).finishBurn() }.isSuccess
    }

    private suspend fun <T> run(block: () -> T): T = withContext(queue) { block() }

    private fun read(kind: SealedFileKind): ByteArray? = runCatching {
        // A changed or foreign file counts as missing.
        sealer.unseal(kind, file(kind).readFully())
    }.getOrNull()

    private fun write(kind: SealedFileKind, bytes: ByteArray) =
        file(kind).replace(sealer.seal(kind, bytes))

    private fun file(kind: SealedFileKind) = AtomicFile(
        File(dir, if (kind == SealedFileKind.SESSION) "session.bin" else "settings.bin")
    )
}
