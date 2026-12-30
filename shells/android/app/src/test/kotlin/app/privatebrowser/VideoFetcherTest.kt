package app.privatebrowser

import app.privatebrowser.adapters.MediaReply
import app.privatebrowser.adapters.MediaSource
import java.io.ByteArrayInputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import javax.crypto.Cipher
import javax.crypto.spec.IvParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import uniffi.pb_ffi.FoundVideoInterface
import uniffi.pb_ffi.MediaKindInfo
import uniffi.pb_ffi.PieceInfo
import uniffi.pb_ffi.VideoManifest
import uniffi.pb_ffi.VideoRequestInfo

class VideoFetcherTest {
    private val content = ByteArray(300_000) { (it * 7).toByte() }
    private val asked = ArrayList<Pair<String, String?>>()

    /** The core's side: sends cookies to one host only. */
    private val video = object : FoundVideoInterface {
        override fun host() = "a.example"
        override fun kind() = MediaKindInfo.FILE
        override fun name() = "name"
        override fun `private`() = false
        override fun readManifest(url: String, body: ByteArray): VideoManifest = error("unused")
        override fun request(url: String) = VideoRequestInfo(url, "a.example" in url, null)
        override fun url() = "https://a.example/v"
    }

    private fun fetcher(source: (VideoRequestInfo, String?) -> MediaReply) = VideoFetcher(
        MediaSource { request, _, range ->
            asked += request.url to range
            source(request, range)
        },
        video, largestManifest = 100, pauseMs = 0,
    )

    private fun reply(status: Int, body: InputStream, vararg headers: Pair<String, String>) =
        MediaReply(status, mapOf(*headers), body)

    private fun whole() =
        reply(200, content.inputStream(), "Content-Length" to "${content.size}")

    private fun part(range: String): MediaReply {
        val (from, to) = range.removePrefix("bytes=").split('-')
        val bytes = content.copyOfRange(from.toInt(), to.toIntOrNull()?.plus(1) ?: content.size)
        return reply(206, bytes.inputStream(), "content-length" to "${bytes.size}")
    }

    private fun save(work: suspend (FileOutputStream) -> Unit): ByteArray {
        val file = File.createTempFile("video", null)
        try {
            FileOutputStream(file).use { runBlocking { work(it) } }
            return file.readBytes()
        } finally {
            file.delete()
        }
    }

    private fun file(fetcher: VideoFetcher) =
        save { fetcher.file("https://a.example/v", it.channel, {}, { _, _ -> }) }

    private fun piece(start: Int?, length: Int?, key: String? = null, iv: ByteArray? = null) =
        PieceInfo("https://a.example/v", start?.toULong(), length?.toULong(), key, iv)

    @Test
    fun every_redirect_asks_the_core_again() {
        val cookies = ArrayList<Boolean>()
        val saved = file(
            fetcher { request, _ ->
                cookies += request.cookies
                if (request.url.endsWith("/v")) reply(
                    302, InputStream.nullInputStream(), "location" to "//cdn.example/file?x=1",
                ) else whole()
            }
        )
        assertArrayEquals(content, saved)
        assertEquals("https://cdn.example/file?x=1", asked.last().first)
        assertEquals(listOf(true, false), cookies)
    }

    @Test
    fun endless_redirects_end() {
        val f = fetcher { _, _ -> reply(302, InputStream.nullInputStream(), "Location" to "/v") }
        assertThrows(IOException::class.java) { file(f) }
        assertEquals(10, asked.size)
    }

    @Test
    fun a_redirect_to_no_web_address_is_not_repeated() {
        val f = fetcher { _, _ -> reply(302, InputStream.nullInputStream(), "Location" to "app://x") }
        assertThrows(RefusedException::class.java) { file(f) }
        assertEquals(1, asked.size)
    }

    @Test
    fun a_broken_connection_goes_on_where_it_stopped() {
        val saved = file(
            fetcher { _, range ->
                if (range != null) part(range)
                else reply(
                    200, content.copyOf(100_000).inputStream(),
                    "Content-Length" to "${content.size}",
                )
            }
        )
        assertArrayEquals(content, saved)
        assertEquals(listOf(null, "bytes=100000-"), asked.map { it.second })
    }

    @Test
    fun a_server_without_ranges_still_gives_the_right_part() {
        val f = fetcher { _, _ -> whole() }
        val saved = save { f.piece(piece(1_000, 5_000), it.channel) }
        assertArrayEquals(content.copyOfRange(1_000, 6_000), saved)
        assertEquals("bytes=1000-5999", asked.single().second)
    }

    @Test
    fun a_part_from_another_place_never_reaches_the_file() {
        val f = fetcher { _, _ ->
            reply(206, content.inputStream(), "Content-Range" to "bytes 0-299999/300000")
        }
        assertThrows(RefusedException::class.java) {
            save { f.piece(piece(1_000, 5_000), it.channel) }
        }
    }

    @Test
    fun a_refusal_is_not_repeated_but_a_busy_server_is_asked_again() {
        val refuses = fetcher { _, _ -> reply(403, InputStream.nullInputStream()) }
        assertThrows(RefusedException::class.java) { file(refuses) }
        assertEquals(1, asked.size)
        asked.clear()
        var busy = 2
        val saved = file(
            fetcher { _, _ -> if (busy-- > 0) reply(503, InputStream.nullInputStream()) else whole() }
        )
        assertArrayEquals(content, saved)
        assertEquals(3, asked.size)
    }

    @Test
    fun encrypted_pieces_are_opened_and_the_key_is_loaded_once() {
        val key = ByteArray(16) { it.toByte() }
        val iv = ByteArray(16) { 9 }
        val cipher = Cipher.getInstance("AES/CBC/PKCS5Padding")
        cipher.init(Cipher.ENCRYPT_MODE, SecretKeySpec(key, "AES"), IvParameterSpec(iv))
        val closed = cipher.doFinal(content)
        val f = fetcher { request, _ ->
            reply(200, ByteArrayInputStream(if (request.url.endsWith("/key")) key else closed))
        }
        val one = piece(null, null, "https://a.example/key", iv)
        val saved = save {
            f.piece(one, it.channel)
            f.piece(one, it.channel)
        }
        assertArrayEquals(content + content, saved)
        assertEquals(1, asked.count { it.first.endsWith("/key") })
    }

    @Test
    fun a_manifest_without_end_is_refused() {
        val f = fetcher { _, _ -> whole() }
        assertThrows(RefusedException::class.java) {
            runBlocking { f.text("https://a.example/v") }
        }
    }
}
