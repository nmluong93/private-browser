package app.privatebrowser

import android.app.Application
import android.content.ContentResolver
import android.content.ContentUris
import android.content.ContentValues
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.privatebrowser.adapters.MediaSource
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.pb_ffi.BrowserException
import uniffi.pb_ffi.ContainerKind
import uniffi.pb_ffi.FoundVideo
import uniffi.pb_ffi.MediaKindInfo
import uniffi.pb_ffi.PlanInfo
import uniffi.pb_ffi.QualityInfo
import uniffi.pb_ffi.VideoException
import uniffi.pb_ffi.VideoManifest

/** A video the user can save, or [problem]: why not. */
class VideoOffer(
    val video: FoundVideo,
    val manifest: VideoManifest?,
    val problem: Int?,
) {
    /** Best first; empty for a plain file. */
    val qualities: List<QualityInfo> = manifest?.qualities().orEmpty()
}

/**
 * What to show for a player: the streams that [fit] its video, or all when
 * none does; and whether there is no doubt which one it is.
 */
internal fun <T> chooseOffers(all: List<T>, fit: List<Boolean?>): Pair<List<T>, Boolean> {
    val possible = all.filterIndexed { i, _ -> fit[i] != false }
    val sure = possible.size == 1 && fit.count { it == true } == 1
    return possible.ifEmpty { all } to sure
}

/** A download on its way. */
class VideoDownload(val name: String, internal val url: String) {
    /** 0 to 1, or null while the size is unknown. */
    var progress by mutableStateOf<Float?>(null)
        internal set
    var finishing by mutableStateOf(false)
        internal set
    internal lateinit var job: Job
    internal var fetcher: VideoFetcher? = null
}

/**
 * Loads videos and saves them in the phone's Downloads folder. The core
 * finds them and plans each request; this only moves bytes. Main thread
 * only; the work itself runs on background threads.
 */
class VideoDownloads(
    private val app: Application,
    source: () -> MediaSource,
    private val notice: (Int) -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val source by lazy(LazyThreadSafetyMode.NONE, source)
    private val turns = Semaphore(AT_ONCE)

    /** Parts of streams, until they are one file. */
    private val parts = File(app.cacheDir, "video-parts")
    val running = mutableStateListOf<VideoDownload>()

    /** Remove what a download left that was cut off with the app. */
    fun cleanUp() {
        val now = System.currentTimeMillis() / 1000
        val left = parts.listFiles().orEmpty()
        scope.launch(Dispatchers.IO) {
            left.forEach { it.deleteRecursively() }
            deleteUnfinished(before = now)
        }
    }

    /** Delete this app's files in Downloads that never became whole. */
    private fun deleteUnfinished(before: Long) = runCatching {
        val columns = arrayOf(MediaStore.Downloads._ID)
        val where = "${MediaStore.Downloads.IS_PENDING} = 1 AND " +
            "${MediaStore.Downloads.OWNER_PACKAGE_NAME} = ? AND ${MediaStore.Downloads.DATE_ADDED} < ?"
        val values = arrayOf(app.packageName, before.toString())
        val resolver = app.contentResolver
        val all = MediaStore.Downloads.EXTERNAL_CONTENT_URI
        val found = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val query = Bundle().apply {
                putString(ContentResolver.QUERY_ARG_SQL_SELECTION, where)
                putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, values)
                putInt(MediaStore.QUERY_ARG_MATCH_PENDING, MediaStore.MATCH_INCLUDE)
            }
            resolver.query(all, columns, query, null)
        } else {
            @Suppress("DEPRECATION")
            resolver.query(MediaStore.setIncludePending(all), columns, where, values, null)
        }
        found?.use {
            while (it.moveToNext()) {
                resolver.delete(ContentUris.withAppendedId(all, it.getLong(0)), null, null)
            }
        }
    }

    /** Read the manifests of [videos], which the user asked to see. */
    suspend fun offers(videos: List<FoundVideo>): List<VideoOffer> = coroutineScope {
        val all = videos.take(MAX_OFFERS).map { async { offer(it) } }.awaitAll()
        all.filter { one ->
            all.none { it !== one && it.manifest?.lists(one.video) == true }
        }
    }

    /**
     * Those of [videos] that a player with a video of [playerMs] may be
     * showing, and whether it surely is the only one. Else the user chooses.
     */
    suspend fun offersOf(videos: List<FoundVideo>, playerMs: ULong?): Pair<List<VideoOffer>, Boolean> =
        coroutineScope {
            val all = offers(videos)
            val fits = all.map { async { lasts(it, playerMs) } }.awaitAll()
            chooseOffers(all, fits)
        }

    /** Null when that cannot be told. */
    private suspend fun lasts(offer: VideoOffer, playerMs: ULong?): Boolean? {
        // The player itself named this file.
        if (offer.video.kind() == MediaKindInfo.FILE) return true
        val manifest = offer.manifest ?: return null
        if (playerMs == null) return null
        return withContext(Dispatchers.IO) {
            val fetcher = VideoFetcher(source, offer.video)
            try {
                manifest.lasts(playerMs, manifest.playlists(0u).map { fetcher.text(it) })
            } catch (e: Exception) {
                // Not loaded, or an address that the core refuses.
                if (e is CancellationException) throw e
                null
            }
        }
    }

    private suspend fun offer(video: FoundVideo): VideoOffer {
        if (video.kind() == MediaKindInfo.FILE) return VideoOffer(video, null, null)
        return try {
            val manifest = withContext(Dispatchers.IO) {
                val text = VideoFetcher(source, video).text(video.url())
                video.readManifest(text.url, text.body)
            }
            VideoOffer(video, manifest, null)
        } catch (e: Exception) {
            if (e is CancellationException) throw e
            VideoOffer(video, null, if (e is IOException) R.string.video_unreachable else reason(e))
        }
    }

    /** What the file is called: nothing about the page of a private tab. */
    fun name(video: FoundVideo): String =
        video.name().ifEmpty { app.getString(R.string.video_unnamed) }

    /** Save [found] at once if there is nothing to choose or to tell first. */
    fun startSimple(found: List<FoundVideo>): Boolean {
        val file = found.singleOrNull()
            ?.takeIf { it.kind() == MediaKindInfo.FILE && !it.`private`() } ?: return false
        startNow(VideoOffer(file, null, null))
        return true
    }

    /** Save [offer] and say so. A second tap does not save it twice. */
    fun startNow(offer: VideoOffer, quality: Int = 0) {
        if (running.none { it.url == offer.video.url() }) start(offer, quality)
        notice(R.string.download_started)
    }

    /** Save [offer] in the quality at that position of its list. */
    fun start(offer: VideoOffer, quality: Int) {
        val download = VideoDownload(name(offer.video), offer.video.url())
        running += download
        download.job = scope.launch {
            val message = try {
                turns.withPermit {
                    val fetcher = VideoFetcher(source, offer.video)
                    download.fetcher = fetcher
                    withContext(Dispatchers.IO) { save(download, fetcher, offer, quality) }
                }
                R.string.download_done
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                download.job.ensureActive()
                reason(e)
            } finally {
                running -= download
                if (running.isEmpty()) DownloadService.stop()
            }
            notice(message)
        }
        if (download in running) DownloadService.start(app)
    }

    fun cancel(download: VideoDownload) {
        download.job.cancel()
        // A read that waits for the network does not notice otherwise.
        scope.launch(Dispatchers.IO) { download.fetcher?.stop() }
    }

    /** Stop everything and remove what was saved so far (Burn). */
    suspend fun cancelAll() {
        val jobs = running.toList().onEach(::cancel).map { it.job }
        // Burn must not hang on a server that does not answer.
        withTimeoutOrNull(CANCEL_MS) { jobs.joinAll() }
        withContext(Dispatchers.IO) {
            parts.deleteRecursively()
            deleteUnfinished(before = Long.MAX_VALUE)
        }
    }

    private suspend fun save(
        download: VideoDownload,
        fetcher: VideoFetcher,
        offer: VideoOffer,
        quality: Int,
    ) {
        val manifest = offer.manifest ?: return saveFile(download, fetcher, offer.video)
        val lists = manifest.playlists(quality.toUInt()).map { fetcher.text(it) }
        val plan = manifest.plan(quality.toUInt(), lists)
        parts.mkdirs()
        val folder = File(parts, System.nanoTime().toString())
        try {
            folder.mkdir()
            saveStream(download, plan, loadTracks(download, fetcher, plan, folder))
        } finally {
            withContext(NonCancellable) { folder.deleteRecursively() }
        }
    }

    private suspend fun saveFile(
        download: VideoDownload,
        fetcher: VideoFetcher,
        video: FoundVideo,
    ) = store(download.name) { uri ->
        var type: VideoType? = VideoType.MP4
        open(uri).use { out ->
            fetcher.file(
                video.url(), out.channel,
                type = {
                    type = VideoType.of(it, video.url())
                    if (type == null) throw VideoException.Unsupported()
                },
                progress = { now, all ->
                    // Twice per percent is all a bar can show.
                    val next = if (all <= 0) null else (now * STEPS / all) / STEPS.toFloat()
                    if (next != download.progress) download.progress = next
                },
            )
        }
        checkNotNull(type)
    }

    private suspend fun loadTracks(
        download: VideoDownload,
        fetcher: VideoFetcher,
        plan: PlanInfo,
        folder: File,
    ): List<File> {
        val all = plan.tracks.sumOf { it.size }
        var done = 0
        return plan.tracks.mapIndexed { i, pieces ->
            File(folder, "$i").also { file ->
                FileOutputStream(file).use { out ->
                    for (piece in pieces) {
                        fetcher.piece(piece, out.channel)
                        download.progress = ++done / all.toFloat()
                    }
                }
            }
        }
    }

    private suspend fun saveStream(download: VideoDownload, plan: PlanInfo, files: List<File>) {
        download.finishing = true
        val webm = plan.container == ContainerKind.WEB_M
        val job = download.job
        if (plan.oneTimeline) {
            try {
                return store(download.name) { uri ->
                    val out = app.contentResolver.openFileDescriptor(uri, "rw")
                        ?: throw IOException("no file")
                    out.use { Remux.join(files, it.fileDescriptor, webm) { job.ensureActive() } }
                    if (webm) VideoType.WEBM else VideoType.MP4
                }
            } catch (e: IOException) {
                // A codec this phone cannot repack. One track is a video
                // that players read as it is.
                if (files.size > 1 || isOutOfSpace(e)) throw e
            }
        }
        store(download.name) { uri ->
            open(uri).use { out -> files.single().inputStream().use { copy(it, out) } }
            when (plan.container) {
                ContainerKind.MP4 -> VideoType.MP4
                ContainerKind.WEB_M -> VideoType.WEBM
                ContainerKind.TS -> VideoType.TS
            }
        }
    }

    /** Like `copyTo`, but stops when the download is stopped. */
    private suspend fun copy(from: InputStream, to: OutputStream) {
        val buffer = ByteArray(64 * 1024)
        while (true) {
            currentCoroutineContext().ensureActive()
            val count = from.read(buffer)
            if (count < 0) return
            to.write(buffer, 0, count)
        }
    }

    private fun open(uri: Uri): FileOutputStream {
        val file = app.contentResolver.openAssetFileDescriptor(uri, "w")
            ?: throw IOException("no file")
        return file.createOutputStream()
    }

    /**
     * Let [write] fill a new file in Downloads. Other apps see it only once
     * it is whole, and nothing stays when it does not get there.
     */
    private suspend fun store(name: String, write: suspend (Uri) -> VideoType) {
        val resolver = app.contentResolver
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, VideoType.MP4.mime)
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
            ?: throw IOException("no file")
        var whole = false
        try {
            val type = write(uri)
            // Stopped just before the end is stopped too.
            currentCoroutineContext().ensureActive()
            values.clear()
            values.put(MediaStore.Downloads.DISPLAY_NAME, "$name.${type.extension}")
            values.put(MediaStore.Downloads.MIME_TYPE, type.mime)
            values.put(MediaStore.Downloads.IS_PENDING, 0)
            resolver.update(uri, values, null, null)
            whole = true
        } finally {
            if (!whole) withContext(NonCancellable) { resolver.delete(uri, null, null) }
        }
    }

    private fun reason(error: Exception): Int = when {
        error is VideoException.Protected -> R.string.video_protected
        error is VideoException.Live -> R.string.video_live
        error is VideoException || error is BrowserException -> R.string.video_unsupported
        isOutOfSpace(error) -> R.string.video_no_space
        else -> R.string.video_failed
    }

    private companion object {
        const val AT_ONCE = 2
        const val MAX_OFFERS = 12
        const val STEPS = 200
        const val CANCEL_MS = 3_000L
    }
}
