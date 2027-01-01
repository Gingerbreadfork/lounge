package tv.lounge.feature.home.screensaver

import android.os.SystemClock
import android.view.KeyEvent as NativeKeyEvent
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performKeyPress
import androidx.compose.ui.test.pressKey
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.design.LoungeTheme

/** Which keys close the screensaver's full preview. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
class AmbientPreviewTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun thePressThatOpenedThePreviewDoesNotCloseIt() {
        var closed = 0
        rule.setContent { LoungeTheme { AmbientPreviewKeys { closed++ } } }
        rule.waitForIdle()
        // OK was held a little long on the row: its repeats and its release arrive here.
        val at = SystemClock.uptimeMillis()
        val code = NativeKeyEvent.KEYCODE_DPAD_CENTER
        rule.onNode(isFocused()).performKeyPress(KeyEvent(NativeKeyEvent(at, at + 500, NativeKeyEvent.ACTION_DOWN, code, 1)))
        rule.onNode(isFocused()).performKeyPress(KeyEvent(NativeKeyEvent(at, at + 550, NativeKeyEvent.ACTION_DOWN, code, 2)))
        rule.onNode(isFocused()).performKeyPress(KeyEvent(NativeKeyEvent(at, at + 600, NativeKeyEvent.ACTION_UP, code, 0)))
        rule.runOnIdle { assertEquals(0, closed) }
        // Volume is the TV's own, and any other key closes it.
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.VolumeUp) }
        rule.runOnIdle { assertEquals(0, closed) }
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionLeft) }
        rule.runOnIdle { assertEquals(1, closed) }
    }
}
