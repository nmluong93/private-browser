package app.privatebrowser

/** The type a saved video gets: its extension and what Android calls it. */
enum class VideoType(val extension: String, val mime: String) {
    MP4("mp4", "video/mp4"),
    WEBM("webm", "video/webm"),
    TS("ts", "video/mp2t"),
    MKV("mkv", "video/x-matroska"),
    MOV("mov", "video/quicktime"),
    THREE_GP("3gp", "video/3gpp"),
    OGV("ogv", "video/ogg"),
    AVI("avi", "video/x-msvideo");

    companion object {
        /**
         * The type of a video file, or null when the server sent something
         * else, such as an error page. Its [contentType] counts more than
         * the name in [url]; most unnamed videos are MP4.
         */
        fun of(contentType: String, url: String): VideoType? {
            val mime = contentType.substringBefore(';').trim().lowercase()
            entries.firstOrNull { it.mime == mime }?.let { return it }
            if (mime.startsWith("text/") || mime.startsWith("image/") || "json" in mime ||
                "mpegurl" in mime || "xml" in mime
            ) return null
            val extension = url.substringBefore('?').substringBefore('#')
                .substringAfterLast('/').substringAfterLast('.', "").lowercase()
            return entries.firstOrNull { it.extension == extension } ?: MP4
        }
    }
}
