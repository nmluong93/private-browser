package app.privatebrowser

/** A safe file name for a download; the site's own words are not trusted. */
object DownloadName {
    private const val MAX = 120
    private val fileNameField = Regex("""filename="?([^";]+)"?""", RegexOption.IGNORE_CASE)

    fun from(contentDisposition: String?, url: String): String {
        val named = contentDisposition?.take(4096)
            ?.let { fileNameField.find(it)?.groupValues?.get(1) }
        val raw = named ?: url.substringBefore('?').substringBefore('#')
            .substringAfter("://").substringAfterLast('/', "")
        val clean = raw.substringAfterLast('/').substringAfterLast('\\')
            .filter { it.isLetterOrDigit() || it in " ._-()" }
            .trim(' ', '.')
        // Keep the end: it holds the type.
        return clean.takeLast(MAX).ifEmpty { "download" }
    }
}
