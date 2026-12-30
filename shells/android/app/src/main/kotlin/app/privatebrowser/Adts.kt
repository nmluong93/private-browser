package app.privatebrowser

import java.nio.ByteBuffer

/**
 * Sound in a transport stream comes as AAC frames with a header each
 * (ADTS), and Android hands out a whole packet of them as one sample. In an
 * MP4 file each frame is a sample of its own, without the header.
 */
internal object Adts {
    /** One frame without its header: where in the sample, and how long it plays. */
    data class Frame(val offset: Int, val size: Int, val durationUs: Double)

    private const val HEADER = 7
    private const val CHECKSUM = 2
    private const val SAMPLES = 1024
    private val RATES = intArrayOf(
        96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025,
        8_000, 7_350,
    )

    /** Whether [sample] starts with a header. No bare AAC frame does. */
    fun isIn(sample: ByteBuffer, size: Int): Boolean =
        size >= 2 && sample.byte(0) == 0xFF && sample.byte(1) and 0xF6 == 0xF0

    /** The frames of [sample], or null when it is not whole frames throughout. */
    fun frames(sample: ByteBuffer, size: Int): List<Frame>? {
        val found = ArrayList<Frame>()
        var at = 0
        while (at < size) {
            if (size - at < HEADER) return null
            val b = IntArray(HEADER) { sample.byte(at + it) }
            if (b[0] != 0xFF || b[1] and 0xF6 != 0xF0) return null
            val rate = RATES.getOrNull(b[2] shr 2 and 0xF) ?: return null
            // Several blocks under one header: allowed, but nobody sends it.
            if (b[6] and 3 != 0) return null
            val header = if (b[1] and 1 == 1) HEADER else HEADER + CHECKSUM
            val length = (b[3] and 3 shl 11) or (b[4] shl 3) or (b[5] shr 5)
            if (length <= header || length > size - at) return null
            found += Frame(at + header, length - header, SAMPLES * 1e6 / rate)
            at += length
        }
        return found
    }

    private fun ByteBuffer.byte(at: Int) = get(at).toInt() and 0xFF
}
