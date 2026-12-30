package app.privatebrowser

import android.content.Context
import android.os.Bundle
import android.util.Log
import androidx.annotation.OptIn
import org.mozilla.geckoview.ExperimentalGeckoViewApi
import org.mozilla.geckoview.ContentBlocking
import org.mozilla.geckoview.GeckoPreferenceController
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoRuntimeSettings

/**
 * Gecko with everything off that would contact a server the user did not
 * ask for (docs/network-requests.md). There is no telemetry delegate and no
 * crash handler, so Gecko reports nothing.
 */
@OptIn(ExperimentalGeckoViewApi::class)
internal fun createRuntime(context: Context): GeckoRuntime {
    val blocking = ContentBlocking.Settings.Builder()
        // Safe Browsing downloads lists from Google.
        .safeBrowsing(ContentBlocking.SafeBrowsing.NONE)
        .safeBrowsingProviders()
        .cookieBehavior(ContentBlocking.CookieBehavior.ACCEPT_FIRST_PARTY_AND_ISOLATE_OTHERS)
        .build()
    val settings = GeckoRuntimeSettings.Builder()
        .contentBlocking(blocking)
        // Remote Settings (services.mozilla.com): Gecko's own off switch.
        .extras(Bundle().apply { putString("env0", "MOZ_REMOTE_SETTINGS_DISABLED=1") })
        .aboutConfigEnabled(false)
        .consoleOutput(false)
        .debugLogging(false)
        .remoteDebuggingEnabled(false)
        .extensionsWebAPIEnabled(false)
        .globalPrivacyControlEnabled(true)
        .build()
        .setFingerprintingProtection(true)
        .setFingerprintingProtectionPrivateBrowsing(true)
    val runtime = GeckoRuntime.create(context, settings)
    QUIET_PREFS.forEach { (name, value) ->
        val set = when (value) {
            is Boolean -> GeckoPreferenceController.setGeckoPref(
                name, value, GeckoPreferenceController.PREF_BRANCH_USER,
            )
            is Int -> GeckoPreferenceController.setGeckoPref(
                name, value, GeckoPreferenceController.PREF_BRANCH_USER,
            )
            else -> GeckoPreferenceController.setGeckoPref(
                name, value.toString(), GeckoPreferenceController.PREF_BRANCH_USER,
            )
        }
        // The name is ours, so logging it gives nothing away.
        set.exceptionally<Void> { Log.w("Runtime", "pref not set: $name"); null }
    }
    return runtime
}

/** Gecko's own background requests, off. */
private val QUIET_PREFS: Map<String, Any> = mapOf(
    "network.captive-portal-service.enabled" to false,
    "network.connectivity-service.enabled" to false,
    // Guessing the next page tells its server about it before the user does.
    "network.dns.disablePrefetch" to true,
    "network.prefetch-next" to false,
    "network.predictor.enabled" to false,
    "network.http.speculative-parallel-limit" to 0,
    "browser.region.network.url" to "",
    "extensions.getAddons.cache.enabled" to false,
    "extensions.update.enabled" to false,
    "extensions.systemAddon.update.enabled" to false,
    "media.gmp-manager.updateEnabled" to false,
    "dom.push.connection.enabled" to false,
    // WebRTC must not show local addresses to pages.
    "media.peerconnection.ice.default_address_only" to true,
)
