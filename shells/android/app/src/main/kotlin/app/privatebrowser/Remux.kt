package app.privatebrowser

import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import java.io.File
import java.io.FileDescriptor
import java.io.FileInputStream
import java.io.IOException
import java.nio.ByteBuffer

/**
 * Puts the tracks of a downloaded stream into one ordinary file, without
 * touching picture or sound. Android's own media parsers read the files, in
 * a process of their own. Their reader of transport streams leaves out the
 * one picture stored last: it waits for the next to know where that ends.
 */
internal object Remux {
    private const val FIRST_BUFFER = 1024 * 1024
    private const val LARGEST_SAMPLE = 64L * 1024 * 1024
    private const val PROBED = 64

    private class Input(val extractor: MediaExtractor) {
        /** Track in the extractor to track in the new file. */
        val tracks = HashMap<Int, Int>()

        /** Those tracks of the new file that hold AAC sound. */
        val sound = HashSet<Int>()
    }

    /**
     * [files] hold the picture (and maybe sound), then separate sound.
     * [goOn] is asked now and then. Throws when Android cannot read or
     * write the codecs.
     */
    fun join(files: List<File>, out: FileDescriptor, webm: Boolean, goOn: () -> Unit) {
        val inputs = ArrayList<Input>()
        var muxer: MediaMuxer? = null
        try {
            files.forEach { inputs += Input(open(it)) }
            val format = if (webm) MediaMuxer.OutputFormat.MUXER_OUTPUT_WEBM
            else MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4
            val to = MediaMuxer(out, format).also { muxer = it }
            choose(inputs.first(), "video/", to)
            choose(inputs.last(), "audio/", to)
            if (inputs.first().tracks.isEmpty()) throw IOException("no picture")
            // Streams rarely start at zero, and files should.
            val start = files.zip(inputs).minOf { (file, input) -> firstTime(file, input) }
            to.start()
            copy(inputs, to, start, goOn)
            to.stop()
        } catch (e: IllegalStateException) {
            throw IOException("cannot be repacked", e)
        } catch (e: IllegalArgumentException) {
            throw IOException("cannot be repacked", e)
        } finally {
            muxer?.release()
            inputs.forEach { it.extractor.release() }
        }
    }

    private fun open(file: File) = MediaExtractor().apply {
        try {
            FileInputStream(file).use { setDataSource(it.fd) }
        } catch (e: IOException) {
            release()
            throw e
        }
    }

    private fun choose(input: Input, kind: String, muxer: MediaMuxer) {
        val extractor = input.extractor
        for (track in 0 until extractor.trackCount) {
            val format = extractor.getTrackFormat(track)
            if (format.getString(MediaFormat.KEY_MIME)?.startsWith(kind) != true) continue
            if (format.containsKey(MediaFormat.KEY_ROTATION)) {
                muxer.setOrientationHint(format.getInteger(MediaFormat.KEY_ROTATION))
            }
            val to = muxer.addTrack(format)
            input.tracks[track] = to
            if (format.getString(MediaFormat.KEY_MIME) == MediaFormat.MIMETYPE_AUDIO_AAC) {
                input.sound += to
            }
            extractor.selectTrack(track)
            return
        }
    }

    /** The earliest time shown: pictures are not stored in that order. */
    private fun firstTime(file: File, input: Input): Long {
        val probe = open(file)
        try {
            input.tracks.keys.forEach(probe::selectTrack)
            var first = Long.MAX_VALUE
            repeat(PROBED) {
                if (probe.sampleTrackIndex < 0) return@repeat
                first = minOf(first, probe.sampleTime)
                probe.advance()
            }
            return first
        } finally {
            probe.release()
        }
    }

    private fun copy(inputs: List<Input>, muxer: MediaMuxer, start: Long, goOn: () -> Unit) {
        var buffer = ByteBuffer.allocateDirect(FIRST_BUFFER)
        val info = MediaCodec.BufferInfo()
        while (true) {
            goOn()
            // Side by side, so that a player finds sound near its picture.
            val input = inputs.filter { it.extractor.sampleTrackIndex >= 0 }
                .minByOrNull { it.extractor.sampleTime } ?: return
            val extractor = input.extractor
            val size = extractor.sampleSize
            if (size > LARGEST_SAMPLE) throw IOException("sample is too large")
            if (size > buffer.capacity()) buffer = ByteBuffer.allocateDirect(size.toInt())
            val count = extractor.readSampleData(buffer, 0)
            val key = extractor.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0
            val track = input.tracks.getValue(extractor.sampleTrackIndex)
            info.set(
                0, count, extractor.sampleTime - start,
                if (key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0,
            )
            if (count > 0 && info.presentationTimeUs >= 0) {
                if (track in input.sound && Adts.isIn(buffer, count)) {
                    writeFrames(muxer, track, buffer, info)
                } else {
                    muxer.writeSampleData(track, buffer, info)
                }
            }
            extractor.advance()
        }
    }

    /** Write the packet of AAC frames in [buffer] as a sample per frame. */
    private fun writeFrames(
        muxer: MediaMuxer, track: Int, buffer: ByteBuffer, packet: MediaCodec.BufferInfo,
    ) {
        val frames = Adts.frames(buffer, packet.size) ?: throw IOException("sound is damaged")
        val info = MediaCodec.BufferInfo()
        var after = 0.0
        for (frame in frames) {
            val time = packet.presentationTimeUs + after.toLong()
            info.set(frame.offset, frame.size, time, packet.flags)
            muxer.writeSampleData(track, buffer, info)
            after += frame.durationUs
        }
    }
}
