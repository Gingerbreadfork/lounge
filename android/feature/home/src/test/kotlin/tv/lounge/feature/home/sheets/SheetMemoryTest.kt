package tv.lounge.feature.home.sheets

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.pressKey
import java.util.concurrent.CountDownLatch
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.CoreClient
import tv.lounge.core.PluginInfo
import tv.lounge.core.PluginSettingInfo
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.HomeRig
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.homeOf
import tv.lounge.feature.home.plugins.PluginDetailSheet
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testTile

/** Settings opens on what was last read, says nothing of what it has not read, and agrees with the sheets it opens. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class SheetMemoryTest {
    @get:Rule val rule = createComposeRule()

    /** A core whose list of plugins can be held back, as a busy one holds it. */
    private class SlowCore(@Volatile var list: List<PluginInfo>) : ShownCore(homeOf(listOf(testTile("m1")), testRow("one", testTile("a1")))) {
        @Volatile private var gate = CountDownLatch(0)
        fun hold() { gate = CountDownLatch(1) }
        fun letGo() = gate.countDown()
        override fun plugins(): List<PluginInfo> {
            gate.await()
            return list
        }
        override fun watchPlugin(id: String) = Unit
    }

    private fun plugin(id: String, enabled: Boolean, settings: List<PluginSettingInfo> = emptyList()) = PluginInfo(
        id = id, name = id, version = "1", description = "", publisher = "", publisherName = "", kinds = emptyList(), fetchHosts = emptyList(),
        selfSignedServers = false, enabled = enabled, builtIn = true, configured = true, refreshMinutes = 60u, lastRefreshMs = null, lastError = null,
        ask = null, note = null, items = 0u, settings = settings, forApps = emptyList(), updateAsksToReach = emptyList(),
    )

    private val core = SlowCore(listOf(plugin("one", true), plugin("two", true), plugin("three", false)))

    @After fun letGo() = core.letGo()

    /** Runs the clock on without waiting for what is held back. */
    private fun run() = repeat(25) {
        rule.mainClock.advanceTimeBy(48)
        rule.waitForIdle()
    }

    private fun openSettings() {
        rule.onNode(hasClickAction() and hasContentDescription("Settings")).performSemanticsAction(SemanticsActions.OnClick)
        run()
    }

    private fun press(key: Key) {
        rule.onRoot().performKeyInput { pressKey(key) }
        run()
    }

    private fun says(text: String, times: Int = 1) = rule.onAllNodesWithText(text, useUnmergedTree = true).assertCountEquals(times)

    @Test
    fun theCountIsBlankUntilKnownAndThereAtOnceTheNextTime() {
        val home = HomeRig(rule, core.snapshot(), shown = core)
        core.hold()
        openSettings()
        says("Plugins")
        says("None on", 0)
        core.letGo()
        home.settle()
        says("2 on")
        press(Key.Back)
        says("2 on", 0)
        core.hold()
        openSettings()
        says("2 on")
    }

    @Test
    fun aChangeMadeInPluginsIsCountedOnTheWayBack() {
        val home = HomeRig(rule, core.snapshot(), shown = core)
        openSettings()
        home.settle()
        rule.onNode(hasClickAction() and hasText("Plugins")).performSemanticsAction(SemanticsActions.OnClick)
        home.settle()
        core.list = core.list.map { it.copy(enabled = true) }
        repeat(3) { home.settle() }
        core.hold()
        press(Key.Back)
        says("3 on")
        assertTrue("${home.focused()}", home.focused()!!.contains("Plugins"))
    }

    @Test
    fun aPluginsPageShowsASettingAsItIsNow() {
        fun server(address: String) = PluginSettingInfo(
            key = "server", label = "Server", kind = "text", required = true, help = null, defaultValue = null, hasValue = true, value = address,
            options = emptyList(), min = null, max = null,
        )
        core.list = listOf(plugin("one", true, listOf(server("http://new"))))
        val memory = SheetMemory().apply { plugins = listOf(plugin("one", true, listOf(server("http://old")))) }
        rule.setContent { LoungeTheme { Column { PluginDetailSheet(CoreClient(core), "one", onRemoved = {}, say = {}, onPowerSetup = {}, firstFocus = FocusRequester(), memory = memory) } } }
        rule.waitUntil(WITHIN_MS) { rule.onAllNodesWithText("http://new", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() }
        says("http://old", 0)
    }

    @Test
    fun aReadThatBeganBeforeAChangeIsMadeAgain() {
        val memory = SheetMemory()
        val began = CountDownLatch(1)
        val goOn = CountDownLatch(1)
        var reads = 0
        var found: Int? = null
        rule.setContent {
            LaunchedEffect(Unit) {
                found = memory.settled {
                    began.countDown()
                    goOn.await()
                    ++reads
                }
            }
        }
        began.await()
        rule.runOnUiThread { memory.edited() }
        goOn.countDown()
        rule.waitUntil(WITHIN_MS) { found != null }
        assertEquals(2, found)
    }
}
