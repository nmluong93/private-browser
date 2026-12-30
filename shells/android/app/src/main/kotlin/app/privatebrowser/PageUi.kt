package app.privatebrowser

import android.content.ActivityNotFoundException
import android.content.ContentResolver
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultLauncher
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.privatebrowser.adapters.PageHost
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.mozilla.geckoview.WebResponse

/** A question the browser asks on a page's behalf. */
sealed interface Ask {
    class Link(val url: String, val private: Boolean) : Ask

    /** A private page's link that another app would open. */
    class OtherApp(val url: String) : Ask

    class Download(val name: String, val response: WebResponse) : Ask

    class Permission(
        val site: String,
        val what: uniffi.pb_ffi.PermissionKind,
        val answer: (uniffi.pb_ffi.PermissionAnswerKind) -> Unit,
    ) : Ask
}

/** Links pages to the visible activity: dialogs, files, downloads. */
class PageUi : PageHost {
    val prompts = PagePrompts(this)
    private val main = CoroutineScope(Dispatchers.Main)
    var activity: ComponentActivity? = null
        private set
    private var pickFiles: ActivityResultLauncher<Intent>? = null
    private var askSystem: ActivityResultLauncher<Array<String>>? = null
    private var onFiles: ((List<Uri>) -> Unit)? = null
    private var onSystemAnswer: ((Boolean) -> Unit)? = null

    private class Running(val response: WebResponse, val resolver: ContentResolver) {
        /** Where it is saved, once that is known. */
        @Volatile
        var file: Uri? = null
    }

    private val downloads = HashMap<Job, Running>()

    var fullScreen by mutableStateOf(false)
    var ask by mutableStateOf<Ask?>(null)

    /** The tab whose find bar is open. */
    var findOpen by mutableStateOf<ULong?>(null)
    var notice: ((Int) -> Unit)? = null
    var isPrivate: (ULong) -> Boolean = { true }

    fun attach(
        activity: ComponentActivity,
        files: ActivityResultLauncher<Intent>,
        permissions: ActivityResultLauncher<Array<String>>,
    ) {
        this.activity = activity
        pickFiles = files
        askSystem = permissions
    }

    fun detach(activity: ComponentActivity) {
        if (this.activity !== activity) return
        this.activity = null
        pickFiles = null
        askSystem = null
        filesChosen(emptyList())
        systemAnswered(false)
        cancelAsk()
    }

    /** Close the open question without a yes. */
    fun cancelAsk() {
        val open = ask
        ask = null
        when (open) {
            is Ask.Permission -> open.answer(uniffi.pb_ffi.PermissionAnswerKind.NOT_NOW)
            is Ask.Download -> open.response.body?.close()
            else -> Unit
        }
    }

    override fun onFullScreen(tab: ULong, fullScreen: Boolean) {
        this.fullScreen = fullScreen
    }

    override fun onLinkLongPress(tab: ULong, url: String) {
        if (url.startsWith("https://") || url.startsWith("http://")) {
            cancelAsk()
            ask = Ask.Link(url, isPrivate(tab))
        }
    }

    override fun onDownload(tab: ULong, response: WebResponse) {
        cancelAsk()
        ask = Ask.Download(fileName(response), response)
    }

    fun chooseFiles(intent: Intent, done: (List<Uri>) -> Unit) {
        val launcher = pickFiles ?: return done(emptyList())
        onFiles = done
        try {
            launcher.launch(intent)
        } catch (_: ActivityNotFoundException) {
            filesChosen(emptyList())
        }
    }

    fun filesChosen(uris: List<Uri>) {
        val done = onFiles
        onFiles = null
        done?.invoke(uris)
    }

    fun askSystem(permissions: Array<String>, done: (Boolean) -> Unit) {
        val launcher = askSystem ?: return done(false)
        onSystemAnswer = done
        launcher.launch(permissions)
    }

    fun systemAnswered(granted: Boolean) {
        val done = onSystemAnswer
        onSystemAnswer = null
        done?.invoke(granted)
    }

    /** Other apps keep what they are given, so a private tab asks first. */
    fun onExternalLink(tab: ULong, url: String) {
        if (!isPrivate(tab)) return openExternally(url)
        cancelAsk()
        ask = Ask.OtherApp(url)
    }

    fun openExternally(url: String) {
        if (Uri.parse(url).scheme?.lowercase() !in EXTERNAL_SCHEMES) return
        try {
            activity?.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        } catch (_: ActivityNotFoundException) {
            notice?.invoke(R.string.error_no_app)
        }
    }

    fun share(url: String) {
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
        activity?.startActivity(Intent.createChooser(send, null))
    }

    /** Save the file in the phone's Downloads folder. */
    fun download(ask: Ask.Download) {
        val resolver = activity?.applicationContext?.contentResolver ?: return
        notice?.invoke(R.string.download_started)
        val running = Running(ask.response, resolver)
        val job = main.launch {
            val saved = withContext(Dispatchers.IO) {
                val values = ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, ask.name)
                    put(MediaStore.Downloads.IS_PENDING, 1)
                }
                val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                    ?: return@withContext false
                running.file = uri
                val copied = runCatching {
                    checkNotNull(ask.response.body).use { from ->
                        checkNotNull(resolver.openOutputStream(uri)).use { from.copyTo(it) }
                    }
                    values.clear()
                    values.put(MediaStore.Downloads.IS_PENDING, 0)
                    resolver.update(uri, values, null, null)
                }
                if (copied.isFailure) resolver.delete(uri, null, null)
                copied.isSuccess
            }
            notice?.invoke(if (saved) R.string.download_done else R.string.download_failed)
        }
        downloads[job] = running
        job.invokeOnCompletion { main.launch { downloads.remove(job) } }
    }

    /** Stop every download and delete what it has saved so far. */
    suspend fun cancelDownloads() {
        val running = downloads.toMap()
        if (running.isEmpty()) return
        // Copying ends with an error once its source is closed.
        withContext(Dispatchers.IO) {
            running.values.forEach { runCatching { it.response.body?.close() } }
            deleteUnfinished(running.values)
        }
        withTimeoutOrNull(CANCEL_MS) { running.keys.joinAll() }
        // One that had only just begun, and does not end by itself.
        withContext(Dispatchers.IO) { deleteUnfinished(running.values) }
    }

    private fun deleteUnfinished(running: Collection<Running>) {
        val unfinished = "${MediaStore.Downloads.IS_PENDING} = 1"
        for (download in running) {
            val file = download.file ?: continue
            runCatching { download.resolver.delete(file, unfinished, null) }
        }
    }

    private fun fileName(response: WebResponse): String =
        DownloadName.from(response.headers["Content-Disposition"], response.uri)

    private companion object {
        /** Leaving must not hang on a download that does not end. */
        const val CANCEL_MS = 3_000L
        val EXTERNAL_SCHEMES = setOf("tel", "mailto", "sms")
    }
}
