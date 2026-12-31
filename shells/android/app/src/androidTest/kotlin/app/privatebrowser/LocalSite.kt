package app.privatebrowser

import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread

/** A small web site on the device itself, so tests need no network. */
class LocalSite(
    private val pages: Map<String, Pair<String, String>>,
    private val files: (String) -> Pair<String, ByteArray>? = { null },
    private val moved: Map<String, String> = emptyMap(),
    host: String = HOST,
    private val caching: String = "no-store",
) : AutoCloseable {
    private val socket = ServerSocket(0, 50, InetAddress.getByName(host))
    val requested = CopyOnWriteArrayList<String>()
    val headers = CopyOnWriteArrayList<String>()
    val address = "http://$host:${socket.localPort}"

    init {
        thread(isDaemon = true) {
            while (!socket.isClosed) {
                val client = runCatching { socket.accept() }.getOrNull() ?: break
                thread(isDaemon = true) { runCatching { client.use(::answer) } }
            }
        }
    }

    private fun answer(client: java.net.Socket) {
        client.soTimeout = 5_000
        val input = client.getInputStream().buffered()
        // A secure handshake: hang up at once, as a site without HTTPS
        // does. The engine tries several times, so waiting adds up.
        input.mark(1)
        if (input.read() == TLS_HANDSHAKE) return
        input.reset()
        val lines = input.bufferedReader().lineSequence()
            .takeWhile { it.isNotEmpty() }.toList()
        val path = lines.firstOrNull()?.takeIf { it.startsWith("GET ") }?.split(' ')?.get(1)
            ?: return
        requested += path
        headers += lines
        val name = path.substringBefore('?')
        moved[name]?.let { target ->
            client.getOutputStream().write(
                ("HTTP/1.1 302 Found\r\nLocation: $target\r\nContent-Length: 0\r\n" +
                    "Connection: close\r\n\r\n").toByteArray()
            )
            return
        }
        val (type, bytes) = files(name)
            ?: pages[name]?.let { (type, body) -> type to body.toByteArray() }
            ?: ("text/plain" to ByteArray(0))
        client.getOutputStream().apply {
            write(
                ("HTTP/1.1 200 OK\r\nContent-Type: $type\r\nContent-Length: ${bytes.size}\r\n" +
                    "Cache-Control: $caching\r\nConnection: close\r\n\r\n").toByteArray()
            )
            write(bytes)
            flush()
        }
    }

    override fun close() = socket.close()

    private companion object {
        // Still this device. EasyList turns part of its hiding off on
        // 127.0.0.1 itself.
        const val HOST = "127.0.0.2"
        const val TLS_HANDSHAKE = 0x16
    }
}
