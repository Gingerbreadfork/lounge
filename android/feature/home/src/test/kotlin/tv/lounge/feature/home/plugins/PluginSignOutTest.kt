package tv.lounge.feature.home.plugins

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.CoreClient
import tv.lounge.core.CoreException
import tv.lounge.core.PluginInfo
import tv.lounge.core.PluginSettingInfo
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.homeOf
import tv.lounge.feature.home.sheets.RightSheet

/** A plugin that keeps a sign-in can be signed out on its page, after a second press (DESIGN.md §8). */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class PluginSignOutTest {
    @get:Rule val rule = createComposeRule()

    private val keeps = "The settings stay as they are. A password saved there signs in again."

    /**
     * A TV with one plugin, which is signed out when asked unless it says why not in [refusal].
     * While [held] is set a sign-out waits for it, as on a TV that is busy.
     */
    private class Signing(canSignOut: Boolean, val refusal: String? = null, settings: Int = 0) : ShownCore(homeOf(emptyList())) {
        @Volatile var info = PluginInfo(
            id = "tv.lounge.plex", name = "Plex", version = "1", description = "", publisher = "", publisherName = "", kinds = listOf("content"),
            fetchHosts = emptyList(), selfSignedServers = false, enabled = true, builtIn = true, configured = true, refreshMinutes = 30u,
            lastRefreshMs = System.currentTimeMillis(), lastError = null, ask = null, note = null, items = 12u,
            settings = List(settings) { n ->
                PluginSettingInfo(key = "s$n", label = "Setting $n", kind = "text", required = false, help = null, defaultValue = null, value = "v$n", hasValue = true, options = emptyList())
            },
            forApps = emptyList(), updateAsksToReach = emptyList(), canSignOut = canSignOut,
        )
        val signedOut: MutableList<String> = Collections.synchronizedList(ArrayList())
        @Volatile var held: CountDownLatch? = null

        override fun plugins() = listOf(info)
        override fun watchPlugin(id: String) = Unit
        override fun signOutPlugin(id: String) {
            held?.await(10, TimeUnit.SECONDS)
            refusal?.let { throw CoreException.Plugin(it) }
            signedOut += id
            // The refresh a sign-out brings may be over before the page reads the list again.
            info = info.copy(canSignOut = false, lastRefreshMs = System.currentTimeMillis())
        }
    }

    private val said: MutableList<String> = Collections.synchronizedList(ArrayList())

    private fun show(core: Signing) {
        val client = CoreClient(core)
        rule.setContent {
            LoungeTheme {
                RightSheet(visibleState = MutableTransitionState(true), key = "sheet", depth = 0, onDismiss = {}) { first, _ ->
                    PluginDetailSheet(client, core.info.id, onRemoved = {}, say = { said += it }, onPowerSetup = {}, firstFocus = first)
                }
            }
        }
        rule.waitUntil(WITHIN_MS) { rule.onAllNodesWithText("Refresh now").fetchSemanticsNodes().isNotEmpty() }
        rule.waitForIdle()
    }

    private fun press(key: Key) {
        rule.onNode(isFocused()).performKeyInput { pressKey(key) }
        rule.waitForIdle()
    }

    /** Moves down the page to the row that reads [title]. */
    private fun goTo(title: String) {
        repeat(20) {
            if (rule.onAllNodes(isFocused().and(hasText(title))).fetchSemanticsNodes().isNotEmpty()) return
            press(Key.DirectionDown)
        }
        rule.onNode(isFocused()).assert(hasText(title))
    }

    @Test
    fun aPluginThatKeepsNoSignInHasNoRow() {
        show(Signing(canSignOut = false))
        rule.onAllNodesWithText("Sign out").assertCountEquals(0)
    }

    @Test
    fun theRowAsksOnceMoreThenSignsOutAndSaysSo() {
        val core = Signing(canSignOut = true)
        show(core)
        goTo("Sign out")
        press(Key.DirectionCenter)
        rule.onNode(isFocused()).assert(hasText("Yes, sign out"))
        rule.onNodeWithText(keeps).assertExists()
        assertEquals(emptyList<String>(), core.signedOut)

        press(Key.DirectionCenter)
        rule.waitUntil(WITHIN_MS) { said.isNotEmpty() }
        rule.waitForIdle()
        assertEquals(listOf("tv.lounge.plex"), core.signedOut)
        assertEquals(listOf("Signed out of Plex"), said)
        // The row goes with the sign-in, and focus is on the row that was below it.
        rule.onAllNodesWithText("Sign out").assertCountEquals(0)
        rule.onAllNodesWithText("Yes, sign out").assertCountEquals(0)
        rule.onNode(isFocused()).assert(hasText("Log"))
    }

    @Test
    fun movingOffTheRowTakesTheQuestionBack() {
        val core = Signing(canSignOut = true)
        show(core)
        goTo("Sign out")
        press(Key.DirectionCenter)
        rule.onNode(isFocused()).assert(hasText("Yes, sign out"))
        press(Key.DirectionDown)
        press(Key.DirectionUp)
        rule.onNode(isFocused()).assert(hasText("Sign out"))
        rule.onAllNodesWithText(keeps).assertCountEquals(0)
        assertEquals(emptyList<String>(), core.signedOut)
    }

    @Test
    fun pressesWhileItWorksDoNothingAndMovingOffKeepsFocusWhereItWent() {
        val core = Signing(canSignOut = true)
        show(core)
        goTo("Sign out")
        val held = CountDownLatch(1)
        core.held = held
        press(Key.DirectionCenter)
        press(Key.DirectionCenter)
        // More presses before the TV has answered ask nothing and send nothing.
        press(Key.DirectionCenter)
        press(Key.DirectionCenter)
        rule.onNode(isFocused()).assert(hasText("Sign out"))
        press(Key.DirectionUp)
        rule.onNode(isFocused()).assert(hasText("Refresh now"))
        held.countDown()
        rule.waitUntil(WITHIN_MS) { said.isNotEmpty() }
        rule.waitUntil(WITHIN_MS) { rule.onAllNodesWithText("Sign out").fetchSemanticsNodes().isEmpty() }
        rule.waitForIdle()
        assertEquals(listOf("tv.lounge.plex"), core.signedOut)
        assertEquals(listOf("Signed out of Plex"), said)
        rule.onNode(isFocused()).assert(hasText("Refresh now"))
        // A refresh that was over before the list was read again does not read as still running.
        rule.onAllNodesWithText("Refreshing…").assertCountEquals(0)
    }

    @Test
    fun aRowThatGoesByItselfLeavesFocusOnTheRowBelow() {
        val core = Signing(canSignOut = true)
        show(core)
        goTo("Sign out")
        // Signed out on the phone, or the service ended the sign-in.
        core.info = core.info.copy(canSignOut = false)
        rule.waitUntil(WITHIN_MS) { rule.onAllNodesWithText("Sign out").fetchSemanticsNodes().isEmpty() }
        rule.waitForIdle()
        rule.onNode(isFocused()).assert(hasText("Log"))
        assertEquals(emptyList<String>(), said)
    }

    @Test
    fun theWarningIsInViewOnAPageLongerThanTheScreen() {
        val core = Signing(canSignOut = true, settings = 7)
        show(core)
        goTo("Sign out")
        press(Key.DirectionCenter)
        rule.waitUntil(WITHIN_MS) { rule.onAllNodesWithText(keeps).fetchSemanticsNodes().isNotEmpty() }
        rule.mainClock.advanceTimeBy(1_000)
        rule.waitForIdle()
        // Every line of it, and not only its top edge.
        val warning = rule.onNodeWithText(keeps).assertIsDisplayed().fetchSemanticsNode()
        assertEquals("of ${warning.size.height} px", warning.size.height, warning.boundsInRoot.height.toInt())
    }

    @Test
    fun aSignOutTheTvCouldNotMakeIsSaidAndTheRowStays() {
        val refusal = "The TV couldn't save that. Check it has free space, then try again."
        val core = Signing(canSignOut = true, refusal = refusal)
        show(core)
        goTo("Sign out")
        press(Key.DirectionCenter)
        press(Key.DirectionCenter)
        rule.waitUntil(WITHIN_MS) { said.isNotEmpty() }
        rule.waitForIdle()
        assertEquals(listOf(refusal), said)
        rule.onNode(isFocused()).assert(hasText("Sign out"))
    }
}
