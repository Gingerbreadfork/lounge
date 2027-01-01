package tv.lounge.feature.home

import android.os.SystemClock
import android.view.KeyCharacterMap
import android.view.KeyEvent as NativeKeyEvent
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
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
import tv.lounge.core.RowSize
import tv.lounge.core.Tile
import tv.lounge.core.TileKind
import tv.lounge.design.Lights
import tv.lounge.design.LoungeTheme

/** What a press and a hold do on a tile, and what a screen reader is offered. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
class TilePressTest {
    @get:Rule val rule = createComposeRule()

    private var presses = 0
    private var menus = 0

    private fun show(tile: Tile) {
        val focus = FocusRequester()
        rule.setContent {
            LoungeTheme {
                TileView(
                    tile = tile,
                    kind = TileKind.COMPACT,
                    size = tileSize(TileKind.COMPACT, RowSize.M),
                    lights = remember { mutableStateOf(Lights.Rested) },
                    rowName = "Your apps",
                    onFocused = { _, _ -> },
                    onClick = { presses++ },
                    onLongPress = { menus++ },
                    focusRequester = focus,
                )
            }
        }
        rule.runOnIdle { focus.requestFocus() }
        rule.waitForIdle()
    }

    /** The Menu key is the hold without the wait. */
    private fun hold() {
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.Menu) }
        rule.waitForIdle()
    }

    @Test
    fun aShortHoldTimeOpensTheMenuBeforeTheTvsOwnWouldHave() {
        holdTimeMs = 300L
        try {
            show(testTile("app:tv.a", "Alpha"))
            rule.onNode(isFocused()).performKeyInput { keyDown(Key.DirectionCenter) }
            rule.mainClock.advanceTimeBy(350)
            rule.runOnIdle { assertEquals(0 to 1, presses to menus) }
            // Letting go after the menu has opened is not a press as well.
            rule.onNode(isFocused()).performKeyInput { keyUp(Key.DirectionCenter) }
            rule.runOnIdle { assertEquals(0 to 1, presses to menus) }
        } finally {
            holdTimeMs = null
        }
    }

    @Test
    fun aLongHoldTimeLeavesAnUnhurriedPressAPress() {
        holdTimeMs = 900L
        try {
            show(testTile("app:tv.a", "Alpha"))
            rule.onNode(isFocused()).performKeyInput { keyDown(Key.DirectionCenter) }
            rule.mainClock.advanceTimeBy(600)
            rule.onNode(isFocused()).performKeyInput { keyUp(Key.DirectionCenter) }
            rule.mainClock.advanceTimeBy(600)
            rule.runOnIdle { assertEquals(1 to 0, presses to menus) }
        } finally {
            holdTimeMs = null
        }
    }

    /** Presses [code] and has its key up arrive cancelled, as when another window takes over in the middle of the press. */
    private fun cancelled(code: Int) {
        val at = SystemClock.uptimeMillis()
        val up = NativeKeyEvent(at, at + 50, NativeKeyEvent.ACTION_UP, code, 0, 0, KeyCharacterMap.VIRTUAL_KEYBOARD, 0, NativeKeyEvent.FLAG_CANCELED)
        rule.onNode(isFocused()).performKeyPress(KeyEvent(NativeKeyEvent(at, at, NativeKeyEvent.ACTION_DOWN, code, 0)))
        rule.onNode(isFocused()).performKeyPress(KeyEvent(up))
        rule.waitForIdle()
    }

    @Test
    fun aPressTheSystemCancelledDoesNothing() {
        show(testTile("app:tv.a", "Alpha"))
        cancelled(NativeKeyEvent.KEYCODE_DPAD_CENTER)
        cancelled(NativeKeyEvent.KEYCODE_MENU)
        rule.runOnIdle { assertEquals(0 to 0, presses to menus) }
        // The next press is one of its own.
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionCenter) }
        rule.runOnIdle { assertEquals(1 to 0, presses to menus) }
    }

    @Test
    fun aHoldOpensTheMenuOfATileThatHasOne() {
        show(testTile("app:tv.a", "Alpha"))
        hold()
        rule.runOnIdle { assertEquals(0 to 1, presses to menus) }
    }

    @Test
    fun aHoldOnATileWithNoMenuIsAPress() {
        holdTimeMs = 300L
        try {
            show(testTile("control:allapps", "All apps", action = "control:allapps"))
            rule.onNode(isFocused()).performKeyInput { keyDown(Key.DirectionCenter) }
            rule.mainClock.advanceTimeBy(350)
            rule.onNode(isFocused()).performKeyInput { keyUp(Key.DirectionCenter) }
            rule.runOnIdle { assertEquals(1 to 0, presses to menus) }
        } finally {
            holdTimeMs = null
        }
    }

    @Test
    fun theMenuKeyDoesNothingOnATileWithNoMenu() {
        show(testTile("control:allapps", "All apps", action = "control:allapps"))
        hold()
        rule.runOnIdle { assertEquals(0 to 0, presses to menus) }
    }

    @Test
    fun aTileThatOpensNothingOffersNoPressToAScreenReader() {
        show(testTile("plugin:weather:now", "18 degrees now", action = ""))
        rule.onNode(isFocused())
            .assert(SemanticsMatcher.keyNotDefined(SemanticsActions.OnClick))
            .assert(SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick))
    }

    @Test
    fun aTileThatOpensSomethingOffersThePress() {
        show(testTile("app:tv.a", "Alpha"))
        rule.onNode(isFocused()).assert(SemanticsMatcher.keyIsDefined(SemanticsActions.OnClick))
    }
}
