package app.privatebrowser

import org.junit.Assert.assertEquals
import org.junit.Test

class VideoTypeTest {
    @Test
    fun the_servers_type_counts_before_the_name() {
        assertEquals(VideoType.WEBM, VideoType.of("video/webm; codecs=vp9", "https://a.example/v.mp4"))
        assertEquals(VideoType.MKV, VideoType.of("application/octet-stream", "https://a.example/v.MKV?a=b.mp4"))
        assertEquals(VideoType.MP4, VideoType.of("", "https://a.example/play"))
    }

    @Test
    fun error_pages_and_manifests_are_not_videos() {
        for (type in listOf("text/html", "image/png", "application/json", "application/x-mpegURL"))
            assertEquals(null, VideoType.of(type, "https://a.example/v.mp4"))
    }
}
