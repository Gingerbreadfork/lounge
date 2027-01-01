package tv.lounge.feature.home.settings

import android.os.Build
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.util.ReflectionHelpers
import tv.lounge.core.CoreClient
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.homeOf
import tv.lounge.power.ACCESS_LOCAL_NETWORK

/** The home network, which Android 17 keeps from apps until someone allows it. */
@RunWith(RobolectricTestRunner::class)
class HomeNetworkTest {
    @get:Rule val rule = createComposeRule()

    private val android = Build.VERSION.SDK_INT
    private val core = ShownCore(homeOf(emptyList()))

    private fun on(sdk: Int) = ReflectionHelpers.setStaticField(Build.VERSION::class.java, "SDK_INT", sdk)

    @After
    fun back() {
        on(android)
        homeNetworkOffered = false
    }

    private fun show(needs: Boolean) {
        rule.setContent { LoungeTheme { HomeNetworkRow(needs, CoreClient(core), {}, {}) } }
        rule.waitForIdle()
    }

    private fun shown() = rule.onAllNodes(hasText("Home network")).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun androidAsksByItselfAndTheRowStaysOnceAllowed() {
        on(37)
        show(needs = true)
        rule.waitUntil(WITHIN_MS) { core.performed.isNotEmpty() }
        assertEquals(listOf("permission:home_network"), core.performed.toList())
        rule.onNode(hasText("Not allowed")).assertExists()
        shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(ACCESS_LOCAL_NETWORK)
        rule.mainClock.advanceTimeBy(3_000)
        rule.onNode(hasText("Home network")).assertExists()
        rule.onNode(hasText("On")).assertExists()
    }

    @Test
    fun nothingIsAskedForWhatStaysOffTheHomeNetwork() {
        on(37)
        show(needs = false)
        assertFalse(shown())
        assertTrue(Access.HomeNetwork in Access.asked)
    }

    @Test
    fun anOlderAndroidIsNeverAsked() {
        on(36)
        show(needs = true)
        assertFalse(shown())
        assertFalse(Access.HomeNetwork in Access.asked)
        assertTrue(core.performed.isEmpty())
    }
}
