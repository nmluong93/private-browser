package app.privatebrowser

import app.privatebrowser.adapters.MediaReply
import app.privatebrowser.adapters.MediaSource
import java.io.IOException
import java.io.InputStream
import java.net.MalformedURLException
import java.net.URL
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import javax.crypto.Cipher
import javax.crypto.spec.IvParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import uniffi.pb_ffi.FoundVideoInterface
import uniffi.pb_ffi.PieceInfo
import uniffi.pb_ffi.PlaylistBody
import uniffi.pb_ffi.maxManifestBytes

/** The server refused, so trying again would not help. */
class RefusedException : IOException("refused")

/**
 * Loads the parts of one [video]. The core says how to load each address,
 * and is asked again for every redirect. Runs on a background thread.
 */
internal class VideoFetcher(
    private val source: MediaSource,
    private val video: FoundVideoInterface,
    private val largestManifest: Long = maxManifestBytes().toLong(),
    private val pauseMs: Long = 1_000,
) {
    /** The body now being read; closing it ends a read that hangs. */
    @Volatile
    private var open: InputStream? = null
    private var lastKey: Pair<String, ByteArray>? = null

    fun stop() {
        runCatching { open?.close() }
    }

    /** The answer for [start], and the address that gave it in the end. */
    private suspend fun follow(start: String, range: String?): Pair<String, MediaReply> {
        var next = start
        repeat(MAX_REDIRECTS) {
            val request = video.request(next)
            val reply = source.load(request, video.`private`(), range)
            open = reply.body
            val target = reply.header("Location")
            if (reply.status !in 300..399 || target == null) return request.url to reply
            reply.body.close()
            next = try {
                URL(URL(request.url), target).toString()
            } catch (_: MalformedURLException) {
                throw RefusedException()
            }
        }
        throw RefusedException()
    }

    private fun check(reply: MediaReply) {
        if (reply.status in 200..299) return
        reply.body.close()
        // Too busy or broken for a moment; anything else is an answer.
        if (reply.status in 500..599 || reply.status == 429 || reply.status == 408) {
            throw IOException("server is busy")
        }
        throw RefusedException()
    }

    /** Load a manifest or playlist. */
    suspend fun text(url: String): PlaylistBody = retrying {
        val (from, reply) = follow(url, null)
        check(reply)
        PlaylistBody(from, reply.body.use { it.atMost(largestManifest) })
    }

    /**
     * Load a whole file into [out]; [progress] gets bytes so far and in
     * all (-1 when unknown), and [type] the server's name for its type.
     */
    suspend fun file(
        url: String,
        out: FileChannel,
        type: (String) -> Unit,
        progress: (Long, Long) -> Unit,
    ) = append(url, null, null, out, type, progress)

    /** Append one piece of a stream to [out]. */
    suspend fun piece(piece: PieceInfo, out: FileChannel) {
        val keyUrl = piece.keyUrl
        val start = piece.start?.toLong()
        val length = piece.length?.toLong()
        if (keyUrl == null) return append(piece.url, start, length, out, {}, { _, _ -> })
        val key = lastKey?.takeIf { it.first == keyUrl }?.second ?: key(keyUrl)
        lastKey = keyUrl to key
        val begin = out.position()
        retrying {
            out.truncate(begin)
            val cipher = Cipher.getInstance("AES/CBC/PKCS5Padding")
            cipher.init(
                Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), IvParameterSpec(piece.iv),
            )
            read(piece.url, start ?: 0, length, start != null, {}) { bytes, count, _ ->
                cipher.update(bytes, 0, count)?.let(out::writeAll)
            }
            out.writeAll(
                try {
                    cipher.doFinal()
                } catch (_: java.security.GeneralSecurityException) {
                    throw IOException("piece is damaged")
                }
            )
        }
    }

    private suspend fun key(url: String): ByteArray = retrying {
        val (_, reply) = follow(url, null)
        check(reply)
        reply.body.use { it.atMost(KEY_BYTES) }
            .also { if (it.size.toLong() != KEY_BYTES) throw RefusedException() }
    }

    /** Goes on where it stopped when the connection breaks. */
    private suspend fun append(
        url: String,
        start: Long?,
        length: Long?,
        out: FileChannel,
        type: (String) -> Unit,
        progress: (Long, Long) -> Unit,
    ) {
        val begin = out.position()
        retrying({ out.position() }) {
            val done = out.position() - begin
            read(
                url, (start ?: 0) + done, length?.minus(done), start != null || done > 0, type,
            ) { bytes, count, left ->
                out.writeAll(bytes, count)
                val now = out.position() - begin
                progress(now, if (left < 0) -1 else now + left)
            }
        }
    }

    /**
     * Read [length] bytes from [skip] on; [take] gets them, and how many
     * are left (-1 when unknown).
     */
    private suspend fun read(
        url: String,
        skip: Long,
        length: Long?,
        ranged: Boolean,
        type: (String) -> Unit,
        take: (ByteArray, Int, Long) -> Unit,
    ) {
        if (length != null && length <= 0) return
        val range = if (!ranged) null else "bytes=$skip-" + (length?.let { skip + it - 1 } ?: "")
        val (_, reply) = follow(url, range)
        // Everything had arrived before the connection broke.
        if (reply.status == 416 && length == null && skip > 0) return reply.body.close()
        check(reply)
        type(reply.header("Content-Type").orEmpty())
        reply.body.use { body ->
            // Another part than the one asked for would damage the file.
            val begins = reply.header("Content-Range")?.let(RANGE_START::find)
                ?.groupValues?.get(1)?.toLongOrNull()
            if (reply.status == 206 && begins != null && begins != skip) throw RefusedException()
            // Asked for a part, but the server sent all of it.
            val extra = if (reply.status == 206) 0 else skip
            // Compressed answers are longer than they say.
            val sent = reply.header("Content-Length")?.trim()?.toLongOrNull()
                .takeIf { reply.header("Content-Encoding") == null }
            body.skipExactly(extra)
            var left = length ?: sent?.minus(extra) ?: -1
            val buffer = ByteArray(BUFFER)
            while (left != 0L) {
                currentCoroutineContext().ensureActive()
                val want = if (left < 0) BUFFER else minOf(left, BUFFER.toLong()).toInt()
                val count = body.read(buffer, 0, want)
                if (count < 0) break
                if (left > 0) left -= count
                take(buffer, count, left)
            }
            if (left > 0) throw IOException("connection broke")
        }
    }

    /** Try again a few times; progress, as [mark] shows it, starts over. */
    private suspend fun <T> retrying(mark: () -> Long = { 0 }, work: suspend () -> T): T {
        var failures = 0
        while (true) {
            val before = mark()
            try {
                return work()
            } catch (e: IOException) {
                currentCoroutineContext().ensureActive()
                if (mark() > before) failures = 0
                if (e is RefusedException || isOutOfSpace(e) || ++failures == ATTEMPTS) throw e
                delay(pauseMs * failures * failures)
            }
        }
    }

    private companion object {
        const val MAX_REDIRECTS = 10
        const val ATTEMPTS = 4
        const val BUFFER = 64 * 1024
        const val KEY_BYTES = 16L
        val RANGE_START = Regex("""bytes\s+(\d+)-""", RegexOption.IGNORE_CASE)
    }
}

internal fun isOutOfSpace(error: Throwable): Boolean =
    generateSequence(error) { it.cause }.take(5)
        .any { it is android.system.ErrnoException && it.errno == android.system.OsConstants.ENOSPC }

private fun FileChannel.writeAll(bytes: ByteArray, count: Int = bytes.size) {
    val buffer = ByteBuffer.wrap(bytes, 0, count)
    while (buffer.hasRemaining()) write(buffer)
}

private fun InputStream.skipExactly(count: Long) {
    var left = count
    val buffer = ByteArray(8 * 1024)
    while (left > 0) {
        val read = read(buffer, 0, minOf(left, buffer.size.toLong()).toInt())
        if (read < 0) throw IOException("connection broke")
        left -= read
    }
}

private fun InputStream.atMost(limit: Long): ByteArray {
    val bytes = readNBytesCompat(limit + 1)
    if (bytes.size > limit) throw RefusedException()
    return bytes
}

// InputStream.readNBytes needs a newer Android than the app does.
private fun InputStream.readNBytesCompat(limit: Long): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buffer = ByteArray(16 * 1024)
    while (out.size() < limit) {
        val count = read(buffer, 0, minOf(limit - out.size(), buffer.size.toLong()).toInt())
        if (count < 0) break
        out.write(buffer, 0, count)
    }
    return out.toByteArray()
}
