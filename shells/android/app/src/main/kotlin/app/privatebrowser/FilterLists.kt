package app.privatebrowser

import android.content.res.AssetManager

/**
 * The filter lists shipped in the app. The build downloads them at a fixed
 * revision and checks their hashes; the app's signature covers them here.
 */
object FilterLists {
    private const val DANGEROUS = "dangerous-sites.bin"
    private const val DIR = "filters"
    private const val COOKIE_BANNERS = "-cookies.txt"

    /** The phishing and malware sites, for `SiteGuard::load` (ADR 0032). */
    fun dangerousSites(assets: AssetManager): ByteArray =
        assets.open(DANGEROUS).use { it.readBytes() }

    fun load(assets: AssetManager, cookieBanners: Boolean): List<String> {
        val names = assets.list(DIR).orEmpty().filter {
            it.endsWith(".txt") && (cookieBanners || !it.endsWith(COOKIE_BANNERS))
        }
        check(names.isNotEmpty()) { "no filter lists in the app" }
        return names.sorted().map { name ->
            assets.open("$DIR/$name").bufferedReader().use { it.readText() }
        }
    }
}
