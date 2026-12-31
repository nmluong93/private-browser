package app.privatebrowser.ui

import android.annotation.SuppressLint
import android.content.Context
import android.view.MotionEvent
import android.view.ViewConfiguration
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import org.mozilla.geckoview.GeckoView
import org.mozilla.geckoview.PanZoomController
import org.mozilla.geckoview.PanZoomController.InputResultDetail

/** The reload indicator of one tab. */
@OptIn(ExperimentalMaterial3Api::class)
internal class PullToReload(private val scope: CoroutineScope) {
    val state = PullToRefreshState()

    /** Let go far enough, until the page has loaded again. */
    var reloading by mutableStateOf(false)
        private set

    /** Nothing is drawn, or kept on screen, while nobody pulls. */
    val visible by derivedStateOf { reloading || state.distanceFraction > 0f }

    fun pull(fraction: Float) {
        scope.launch { state.snapTo(fraction) }
    }

    fun letGo(reload: Boolean) {
        reloading = reload
        scope.launch { if (reload) state.animateToThreshold() else state.animateToHidden() }
    }
}

@Composable
internal fun rememberPullToReload(tab: ULong?): PullToReload {
    val scope = rememberCoroutineScope()
    return remember(tab) { PullToReload(scope) }
}

/** Material's own indicator. It comes down over the page, which stays still. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PullIndicator(pull: PullToReload, loading: Boolean, modifier: Modifier) {
    LaunchedEffect(pull, pull.reloading, loading) {
        if (pull.reloading && !loading) pull.letGo(reload = false)
    }
    if (!pull.visible) return
    PullToRefreshDefaults.Indicator(
        state = pull.state,
        isRefreshing = pull.reloading,
        // The progress bar already tells a screen reader that the page loads.
        modifier = modifier.clearAndSetSemantics {},
    )
}

/** The page, which can be pulled down while [canPull]. */
@SuppressLint("ViewConstructor") // only made in code
internal class PageView(context: Context, threshold: Float) : GeckoView(context) {
    private val gesture = PullGesture(
        slop = ViewConfiguration.get(context).scaledTouchSlop.toFloat(),
        threshold = threshold,
        holdMs = ViewConfiguration.getLongPressTimeout().toLong(),
    )

    /** The page was told that this touch is over; the rest is not for it. */
    private var taken = false

    var canPull = false
    var onPull: (Float) -> Unit = {}

    /** The finger is up: whether to reload, or it was called off. */
    var onLetGo: (Boolean) -> Unit = {}

    // Clicks are the page's: Gecko finds them in the touches it gets.
    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) return onDown(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_MOVE -> {
                gesture.move(event.x, event.y, event.eventTime)
                if (gesture.pulling) {
                    if (!taken) takeFromPage(event)
                    onPull(gesture.fraction)
                }
            }
            MotionEvent.ACTION_UP -> finish(gesture.fraction >= 1f)
            // A second finger zooms, and never pulls.
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_CANCEL -> finish(false)
        }
        return taken || super.onTouchEvent(event)
    }

    /** Another page comes into this view. */
    fun callOff() = finish(false)

    private fun onDown(event: MotionEvent): Boolean {
        taken = false
        gesture.end()
        if (!canPull || session == null) return super.onTouchEvent(event)
        val touch = event.eventTime
        gesture.down(event.x, event.y, touch)
        onTouchEventForDetailResult(event).accept(
            { if (gesture.startedAt == touch) gesture.atTop = it?.leavesPullingToUs() == true },
            {}, // no answer: the page keeps the touch
        )
        return true
    }

    private fun takeFromPage(event: MotionEvent) {
        taken = true
        val cancel = MotionEvent.obtain(event)
        cancel.action = MotionEvent.ACTION_CANCEL
        super.onTouchEvent(cancel)
        cancel.recycle()
    }

    private fun finish(reload: Boolean) {
        if (gesture.pulling) onLetGo(reload)
        gesture.end()
    }
}

/**
 * At its top, not handled by the page's own scripts or a part that scrolls
 * by itself, and not on a page that turned this off (`overscroll-behavior`).
 */
private fun InputResultDetail.leavesPullingToUs() =
    handledResult() != PanZoomController.INPUT_RESULT_HANDLED_CONTENT &&
        handledResult() != PanZoomController.INPUT_RESULT_IGNORED &&
        scrollableDirections() and PanZoomController.SCROLLABLE_FLAG_TOP == 0 &&
        overscrollDirections() and PanZoomController.OVERSCROLL_FLAG_VERTICAL != 0
