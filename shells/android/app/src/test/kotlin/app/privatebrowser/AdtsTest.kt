package app.privatebrowser

import java.nio.ByteBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AdtsTest {
    /** A frame at 44.1 kHz with [size] bytes of sound. */
    private fun frame(size: Int, checksum: Boolean = false): ByteArray {
        val header = if (checksum) 9 else 7
        val length = size + header
        val bytes = ByteArray(length) { 0x21 }
        bytes[0] = 0xFF.toByte()
        bytes[1] = (if (checksum) 0xF0 else 0xF1).toByte()
        bytes[2] = (1 shl 6 or (4 shl 2)).toByte()
        bytes[3] = (0x40 or (length shr 11)).toByte()
        bytes[4] = (length shr 3).toByte()
        bytes[5] = (length and 7 shl 5 or 0x1F).toByte()
        bytes[6] = 0xFC.toByte()
        return bytes
    }

    private fun frames(bytes: ByteArray) = Adts.frames(ByteBuffer.wrap(bytes), bytes.size)

    @Test
    fun regression_a_packet_of_frames_is_taken_apart() {
        val found = checkNotNull(frames(frame(100) + frame(3_000) + frame(5, checksum = true)))
        assertEquals(listOf(7 to 100, 114 to 3_000, 3_123 to 5), found.map { it.offset to it.size })
        assertEquals(1024 / 44_100.0 * 1e6, found[0].durationUs, 0.01)
    }

    @Test
    fun damaged_packets_are_refused() {
        val whole = frame(100)
        assertNull(frames(whole.copyOf(50)))
        assertNull(frames(whole + byteArrayOf(1, 2, 3)))
        assertNull(frames(whole + ByteArray(20)))
        // A length of nothing must not go round forever.
        val empty = frame(100).also { it[3] = 0x40; it[4] = 0; it[5] = 0x1F }
        assertNull(frames(empty))
        val unknownRate = frame(100).also { it[2] = 0x7C }
        assertNull(frames(unknownRate))
    }

    @Test
    fun bare_sound_is_left_alone() {
        val bare = byteArrayOf(0x21, 0x10, 0x05)
        assertFalse(Adts.isIn(ByteBuffer.wrap(bare), bare.size))
        assertFalse(Adts.isIn(ByteBuffer.wrap(bare), 0))
        assertTrue(Adts.isIn(ByteBuffer.wrap(frame(4)), 11))
    }
}
