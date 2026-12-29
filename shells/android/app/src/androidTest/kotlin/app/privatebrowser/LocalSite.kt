package app.privatebrowser

import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread

/** A small web site on the device itself, so tests need no network. */
class LocalSite(private val pages: Map<String, Pair<String, String>>) : AutoCloseable {
    private val socket = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
    val requested = CopyOnWriteArrayList<String>()
    val headers = CopyOnWriteArrayList<String>()
    val address = "http://127.0.0.1:${socket.localPort}"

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
        val lines = client.getInputStream().bufferedReader().lineSequence()
            .takeWhile { it.isNotEmpty() }.toList()
        // A secure handshake is not a request line: hang up, as a site
        // without HTTPS does.
        val path = lines.firstOrNull()?.takeIf { it.startsWith("GET ") }?.split(' ')?.get(1)
            ?: return
        requested += path
        headers += lines
        val (type, body) = pages[path.substringBefore('?')] ?: ("text/plain" to "")
        val bytes = body.toByteArray()
        client.getOutputStream().apply {
            write(
                ("HTTP/1.1 200 OK\r\nContent-Type: $type\r\nContent-Length: ${bytes.size}\r\n" +
                    "Cache-Control: no-store\r\nConnection: close\r\n\r\n").toByteArray()
            )
            write(bytes)
            flush()
        }
    }

    override fun close() = socket.close()
}
