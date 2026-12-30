package app.privatebrowser.ui

import android.os.Build
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import uniffi.pb_ffi.ThemeKind

/** Spacing and sizes; screens use these, never numbers of their own. */
object Space {
    val small = 8.dp
    val medium = 16.dp
    val large = 24.dp
    val touch = 48.dp
    val badge = 20.dp
}

private val Light = lightColorScheme(
    primary = Color(0xFF00696D),
    secondary = Color(0xFF4A6364),
    tertiary = Color(0xFF4E5F7D),
)
private val Dark = darkColorScheme(
    primary = Color(0xFF4CDADF),
    secondary = Color(0xFFB0CCCD),
    tertiary = Color(0xFFB6C7E9),
)

/** Private tabs are always dark violet, whatever the system theme. */
private val Private = darkColorScheme(
    primary = Color(0xFFD9B9FF),
    onPrimary = Color(0xFF431D6F),
    primaryContainer = Color(0xFF5B3687),
    onPrimaryContainer = Color(0xFFEFDBFF),
    secondaryContainer = Color(0xFF4C4357),
    onSecondaryContainer = Color(0xFFE9DEF8),
    background = Color(0xFF1B1325),
    onBackground = Color(0xFFEADFF3),
    surface = Color(0xFF1B1325),
    onSurface = Color(0xFFEADFF3),
    surfaceVariant = Color(0xFF4A4458),
    onSurfaceVariant = Color(0xFFCCC2DC),
    surfaceContainerLow = Color(0xFF231A2E),
    surfaceContainer = Color(0xFF281E34),
    surfaceContainerHigh = Color(0xFF33283F),
    surfaceContainerHighest = Color(0xFF3E334B),
)

@Composable
fun BrowserTheme(private: Boolean, theme: ThemeKind, content: @Composable () -> Unit) {
    val dark = when (theme) {
        ThemeKind.SYSTEM -> isSystemInDarkTheme()
        ThemeKind.LIGHT -> false
        ThemeKind.DARK -> true
    }
    val window = LocalActivity.current?.window
    // The clock and battery must be readable on the screen's own colors.
    SideEffect {
        if (window == null) return@SideEffect
        val bars = WindowCompat.getInsetsController(window, window.decorView)
        bars.isAppearanceLightStatusBars = !dark && !private
        bars.isAppearanceLightNavigationBars = !dark && !private
    }
    val context = LocalContext.current
    val colors = when {
        private -> Private
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> Dark
        else -> Light
    }
    MaterialTheme(colorScheme = colors, content = content)
}
