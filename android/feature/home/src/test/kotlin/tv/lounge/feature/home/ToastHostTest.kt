package tv.lounge.feature.home

import android.os.SystemClock
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LoungeToastHost
import tv.lounge.design.ToastController

/** What the toast host draws of a toast raised while it was not drawing. */
@RunWith(RobolectricTestRunner::class)
class ToastHostTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun aToastWhoseTimePassedBeforeItWasDrawnIsNeverShown() {
        val toasts = ToastController()
        // Raised an hour before the host first draws, as behind a film.
        toasts.show("Lamp switched off", now = SystemClock.elapsedRealtime() - 3_600_000L)
        // Looked at on the first frame, before anything has had time to take the toast away.
        rule.mainClock.autoAdvance = false
        rule.setContent { LoungeTheme { Box(Modifier.fillMaxSize()) { LoungeToastHost(toasts) } } }
        rule.mainClock.advanceTimeByFrame()
        rule.onNodeWithText("Lamp switched off").assertDoesNotExist()
        rule.mainClock.autoAdvance = true
        rule.waitForIdle()
        rule.runOnIdle { assertNull(toasts.current) }
        // One raised now is shown.
        rule.runOnIdle { toasts.show("Saved") }
        rule.waitForIdle()
        rule.onNodeWithText("Saved").assertExists()
    }
}
