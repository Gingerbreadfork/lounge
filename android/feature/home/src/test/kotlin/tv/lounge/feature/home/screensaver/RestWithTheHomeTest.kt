package tv.lounge.feature.home.screensaver

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.design.LightState

/** A live background rests under an opaque overlay and whenever the home is not in front. */
@RunWith(RobolectricTestRunner::class)
class RestWithTheHomeTest {
    @get:Rule val rule = createComposeRule()

    private val owner = object : LifecycleOwner {
        override val lifecycle = LifecycleRegistry.createUnsafe(this)
    }
    private val state = LightState()
    private var resting: Boolean? = null

    private fun show(from: Lifecycle.State = Lifecycle.State.RESUMED) {
        owner.lifecycle.currentState = from
        rule.setContent { CompositionLocalProvider(LocalLifecycleOwner provides owner) { RestWithTheHome(state, Unit) { resting = it } } }
        rule.waitForIdle()
    }

    private fun move(vararg to: Lifecycle.State) {
        rule.runOnUiThread { to.forEach { owner.lifecycle.currentState = it } }
        rule.waitForIdle()
    }

    @Test
    fun itRestsWhileAnotherAppIsInFrontAndRunsAgainAfter() {
        show()
        assertEquals(false, resting)
        move(Lifecycle.State.STARTED)
        assertEquals(true, resting)
        move(Lifecycle.State.CREATED)
        assertEquals(true, resting)
        move(Lifecycle.State.RESUMED)
        assertEquals(false, resting)
    }

    @Test
    fun aPauseAndAResumeInOneTurnLeaveItRunning() {
        show()
        // Home pressed on the home pauses and resumes it at once.
        move(Lifecycle.State.STARTED, Lifecycle.State.RESUMED)
        assertEquals(false, resting)
    }

    @Test
    fun anOpaqueOverlayRestsItAndIsKeptThroughATimeAway() {
        show()
        rule.runOnUiThread { state.covered = true }
        rule.waitForIdle()
        assertEquals(true, resting)
        move(Lifecycle.State.STARTED, Lifecycle.State.RESUMED)
        assertEquals(true, resting)
        rule.runOnUiThread { state.covered = false }
        rule.waitForIdle()
        assertEquals(false, resting)
    }

    @Test
    fun theFieldsSleepLeavesItRunning() {
        show()
        // The still field's clock stops a minute after the last key. A chosen scene keeps moving.
        rule.runOnUiThread { state.paused = true }
        rule.waitForIdle()
        assertEquals(false, resting)
    }

    @Test
    fun composedBeforeTheHomeIsInFrontItRestsUntilItIs() {
        show(from = Lifecycle.State.STARTED)
        assertEquals(true, resting)
        move(Lifecycle.State.RESUMED)
        assertEquals(false, resting)
    }
}
