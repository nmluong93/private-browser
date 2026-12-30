package app.privatebrowser.ui

import android.view.inputmethod.EditorInfo
import android.widget.EditText
import androidx.compose.runtime.Composable
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.PlatformTextInputMethodRequest

/**
 * Asks the keyboard not to remember what is typed in [content]: addresses,
 * searches and words looked for on a page.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun NoLearning(content: @Composable () -> Unit) = InterceptPlatformTextInput(
    { request, next -> next.startInputMethod(NoLearningRequest(request)) },
    content,
)

private class NoLearningRequest(private val request: PlatformTextInputMethodRequest) :
    PlatformTextInputMethodRequest {
    override fun createInputConnection(outAttributes: EditorInfo) =
        request.createInputConnection(outAttributes).also {
            outAttributes.imeOptions =
                outAttributes.imeOptions or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        }
}

/** The same for a plain Android text field. */
internal fun EditText.withoutLearning() = apply {
    imeOptions = imeOptions or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
}
