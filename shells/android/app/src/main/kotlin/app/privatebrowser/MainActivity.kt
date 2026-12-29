package app.privatebrowser

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.LaunchedEffect
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.privatebrowser.ui.BrowserApp

class MainActivity : ComponentActivity() {
    private val browser get() = (application as PrivateBrowserApp).browser

    private val files =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            val data = result.data.takeIf { result.resultCode == Activity.RESULT_OK }
            val clip = data?.clipData
            val uris = if (clip != null) List(clip.itemCount) { clip.getItemAt(it).uri }
            else listOfNotNull(data?.data)
            // Only shared content, never this app's own files.
            browser.page.filesChosen(uris.filter(::isShared))
        }

    private val permissions =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { given ->
            browser.page.systemAnswered(given.isNotEmpty() && given.values.any { it })
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val browser = browser
        browser.page.attach(this, files, permissions)
        browser.page.notice = { browser.notice = Notice(it) }
        browser.page.isPrivate = { id ->
            browser.snapshot.tabs.firstOrNull { it.id == id }?.private ?: true
        }
        browser.start()
        if (savedInstanceState == null) open(intent)
        setContent {
            BrowserApp(browser, ::hidePrivateScreen)
            val full = browser.page.fullScreen
            LaunchedEffect(full) { showSystemBars(!full) }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        open(intent)
    }

    override fun onStart() {
        super.onStart()
        browser.onForeground()
    }

    override fun onStop() {
        super.onStop()
        browser.onBackground()
    }

    override fun onDestroy() {
        browser.page.detach(this)
        if (isFinishing) browser.onExit()
        super.onDestroy()
    }

    private fun open(intent: Intent?) {
        if (intent?.action != Intent.ACTION_VIEW) return
        intent.dataString?.let(browser::openLink)
    }

    private fun isShared(uri: Uri) =
        uri.scheme == "content" && uri.authority?.startsWith(packageName) != true

    /** Private tabs stay out of screenshots and the recent-apps preview. */
    private fun hidePrivateScreen(hide: Boolean) {
        val flag = WindowManager.LayoutParams.FLAG_SECURE
        if (hide) window.addFlags(flag) else window.clearFlags(flag)
    }

    private fun showSystemBars(show: Boolean) {
        val bars = WindowCompat.getInsetsController(window, window.decorView)
        bars.systemBarsBehavior =
            WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        val types = WindowInsetsCompat.Type.systemBars()
        if (show) bars.show(types) else bars.hide(types)
    }
}
