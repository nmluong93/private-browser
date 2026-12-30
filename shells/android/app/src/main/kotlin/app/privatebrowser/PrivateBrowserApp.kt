package app.privatebrowser

import android.app.Application

class PrivateBrowserApp : Application() {
    // Gecko's content processes run this class too: only the activity
    // starts the browser.
    val browser by lazy { Browser(this) }

    @Suppress("DEPRECATION")
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level == TRIM_MEMORY_RUNNING_CRITICAL || level >= TRIM_MEMORY_MODERATE) {
            browser.onMemoryPressure()
        }
    }

    override fun onLowMemory() {
        super.onLowMemory()
        browser.onMemoryPressure()
    }
}
