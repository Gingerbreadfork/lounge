package tv.lounge.feature.home

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The rows follow the Stage as it lowers and shuts, also after the Stage has been off and is shown again. */
@RunWith(RobolectricTestRunner::class)
class StageRowsTest {
    @get:Rule val rule = createComposeRule()

    private val state = HomeState()
    private val stageShown = mutableStateOf(true)
    private val away = mutableStateOf(false)

    /** Publishes a height as the Stage's slot does: 800 dp open, 200 dp lowered. */
    @Composable
    private fun Slot() {
        val height = animateDpAsState(if (state.stageExpanded) 800.dp else 200.dp, tween(100), label = "height")
        SideEffect { state.stageHeight = height }
    }

    /** Publishes how far the band has shut, as the home does while the Stage is shown. */
    @Composable
    private fun Rise() {
        val rise = animateFloatAsState(if (away.value) 1f else 0f, tween(100), label = "rise")
        SideEffect { state.bandRise = rise }
    }

    /** A layer moved as the home moves its rows, with both publishers there only while the Stage is shown. */
    private fun show() {
        rule.setContent {
            Box(Modifier.fillMaxSize()) {
                val collapsedPx = with(LocalDensity.current) { 200.dp.toPx() }
                val stageHidden = !stageShown.value
                if (!stageHidden) Rise()
                Box(
                    Modifier
                        .size(100.dp)
                        .graphicsLayer { translationY = if (stageHidden) -collapsedPx else state.rowsOffset(this, collapsedPx) },
                ) {
                    Box(Modifier.size(10.dp).testTag("rows"))
                }
                if (!stageHidden) Slot()
            }
        }
    }

    /** Where the rows have come to rest, in dp below their place under a shut band. */
    private fun rowsAt(): Float {
        rule.waitForIdle()
        return rule.onNodeWithTag("rows").fetchSemanticsNode().positionInRoot.y / rule.density.density
    }

    @Test
    fun homeKeepsThePlaceOfSomeoneWhoWasHereLately() {
        val left = 1_000_000L
        state.lastKeyAt = left
        // A wrong app opened after a long while of browsing, and Home pressed at once.
        assertTrue(state.homeKeepsPlace(left + 20_000))
        // A second Home soon after the first counts from the first.
        assertTrue(state.homeKeepsPlace(left + 20_000 + HOME_KEEPS_PLACE_MS))
        // Home after a film starts over.
        assertFalse(state.homeKeepsPlace(left + 3 * HOME_KEEPS_PLACE_MS))
    }

    @Test
    fun theRowsRiseAsTheStageLowersAndAgainAsItsBandShuts() {
        state.region = FocusRegion.Stage
        show()
        assertEquals(600f, rowsAt(), 1f)
        state.region = FocusRegion.Rows
        assertEquals(0f, rowsAt(), 1f)
        away.value = true
        assertEquals(-200f, rowsAt(), 1f)
        away.value = false
        state.region = FocusRegion.Stage
        assertEquals(600f, rowsAt(), 1f)
    }

    @Test
    fun theRowsFollowAStageTurnedOffAndOnAgain() {
        state.region = FocusRegion.TopBar
        show()
        stageShown.value = false
        assertEquals(-200f, rowsAt(), 1f)
        stageShown.value = true
        assertEquals(600f, rowsAt(), 1f)
        state.region = FocusRegion.Rows
        assertEquals(0f, rowsAt(), 1f)
        away.value = true
        assertEquals(-200f, rowsAt(), 1f)
    }

    @Test
    fun theRowsFollowAStageTurnedOnFromTheRows() {
        state.region = FocusRegion.Rows
        show()
        stageShown.value = false
        assertEquals(-200f, rowsAt(), 1f)
        stageShown.value = true
        assertEquals(0f, rowsAt(), 1f)
        state.region = FocusRegion.Stage
        assertEquals(600f, rowsAt(), 1f)
    }
}
