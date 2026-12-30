package app.privatebrowser.adapters

import java.io.IOException
import java.io.InputStream
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoWebExecutor
import org.mozilla.geckoview.WebRequest
import org.mozilla.geckoview.WebResponse
import uniffi.pb_ffi.VideoRequestInfo

/** An answer of a server. Close [body]. */
class MediaReply(
    val status: Int,
    private val headers: Map<String, String>,
    val body: InputStream,
) {
    fun header(name: String): String? =
        headers.entries.firstOrNull { it.key.equals(name, ignoreCase = true) }?.value
}

/** Loads one request of a download, without following redirects. */
fun interface MediaSource {
    /** [range] is a `Range` header. Throws [IOException]. */
    suspend fun load(request: VideoRequestInfo, private: Boolean, range: String?): MediaReply
}

/**
 * Loads through Gecko's own network stack, so a site sees the browser it
 * already knows, with the same TLS, proxy and cookie rules.
 */
class MediaLoader(runtime: GeckoRuntime) : MediaSource {
    private val executor = GeckoWebExecutor(runtime)

    override suspend fun load(
        request: VideoRequestInfo,
        private: Boolean,
        range: String?,
    ): MediaReply {
        var reply: MediaReply? = null
        try {
            return withContext(Dispatchers.Main) {
                fetch(request, private, range).also { reply = it }
            }
        } catch (e: CancellationException) {
            reply?.body?.close() // it came too late for anyone to read
            throw e
        }
    }

    private suspend fun fetch(
        request: VideoRequestInfo,
        private: Boolean,
        range: String?,
    ): MediaReply {
        val web = WebRequest.Builder(request.url)
            // A video must not stay in the cache as well.
            .cacheMode(WebRequest.CACHE_MODE_NO_STORE)
            .apply {
                request.referrer?.let(::referrer)
                // Positions in a compressed answer are not those in the file.
                header("Accept-Encoding", "identity")
                range?.let { header("Range", it) }
            }
            .build()
        var flags = GeckoWebExecutor.FETCH_FLAGS_NO_REDIRECTS
        if (!request.cookies) flags = flags or GeckoWebExecutor.FETCH_FLAGS_ANONYMOUS
        if (private) flags = flags or GeckoWebExecutor.FETCH_FLAGS_PRIVATE
        val response = suspendCancellableCoroutine<WebResponse?> { next ->
            executor.fetch(web, flags).accept(
                { response ->
                    next.resume(response) { _, late, _ -> late?.body?.close() }
                },
                // Not the engine's words: they may hold the address.
                { next.resumeWithException(IOException("request failed")) },
            )
        } ?: throw IOException("no response")
        response.setReadTimeoutMillis(READ_MS)
        return MediaReply(
            response.statusCode, response.headers, response.body ?: InputStream.nullInputStream(),
        )
    }

    private companion object {
        const val READ_MS = 20_000L
    }
}
