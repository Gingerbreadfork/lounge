package tv.lounge.feature.home.plugins

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.CoreClient
import tv.lounge.core.PluginInfo
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.homeOf
import tv.lounge.feature.home.settleThreads
import tv.lounge.feature.home.sheets.SheetMemory

/** A plugin's page reads its own plugin and keeps up with changes made elsewhere. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class PluginPageReadsTest {
    @get:Rule val rule = createComposeRule()

    private fun plugin(id: String, enabled: Boolean = true, error: String? = null) = PluginInfo(
        id = id, name = "Plugin $id", version = "1", description = "", publisher = "", publisherName = "", kinds = emptyList(), fetchHosts = emptyList(),
        selfSignedServers = false, enabled = enabled, builtIn = true, configured = true, refreshMinutes = 60u, lastRefreshMs = 1L, lastError = error,
        ask = null, note = null, items = 0u, settings = emptyList(), forApps = emptyList(), updateAsksToReach = emptyList(),
    )

    /** A TV with three plugins that counts how it is asked about them. */
    private class Counting(@Volatile var list: List<PluginInfo>) : ShownCore(homeOf(emptyList())) {
        val whole = AtomicInteger()
        val alone = AtomicInteger()
        override fun plugins(): List<PluginInfo> {
            whole.incrementAndGet()
            return list
        }
        override fun plugin(id: String): PluginInfo? {
            alone.incrementAndGet()
            return list.firstOrNull { it.id == id }
        }
        override fun watchPlugin(id: String) = Unit
    }

    private val core = Counting(listOf(plugin("one"), plugin("two"), plugin("three")))
    private val memory = SheetMemory().apply { plugins = core.list }

    private fun open() {
        val client = CoreClient(core)
        rule.setContent { LoungeTheme { Column { PluginDetailSheet(client, "one", onRemoved = {}, say = {}, onPowerSetup = {}, firstFocus = FocusRequester(), memory = memory) } } }
        shows("Refresh now")
    }

    /** Runs the page's clock on until it says [text], which a read off the main thread brings a moment later. */
    private fun shows(text: String) = rule.waitUntil(WITHIN_MS) {
        rule.mainClock.advanceTimeBy(500)
        rule.onAllNodesWithText(text, substring = true, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
    }

    @Test
    fun thePageReadsItsOwnPluginAndNotEveryOne() {
        open()
        repeat(40) {
            rule.mainClock.advanceTimeBy(500)
            rule.settleThreads()
        }
        assertEquals(0, core.whole.get())
        assertTrue("${core.alone.get()} reads", core.alone.get() >= 3)
    }

    @Test
    fun aChangeMadeElsewhereShowsOnThePageAndInTheListBehind() {
        open()
        // Turned off from the phone, and another plugin changed too.
        core.list = listOf(plugin("one", enabled = false), plugin("two", error = "no answer"), plugin("three"))
        shows("Off")
        assertEquals(listOf(false, true, true), memory.plugins!!.map { it.enabled })
        // The page keeps to its own plugin, and the list reads the others when it is opened.
        assertEquals(null, memory.plugins!![1].lastError)
        // Removed from the phone, it goes from the page and from the list.
        core.list = core.list.drop(1)
        shows("no longer installed")
        assertEquals(listOf("two", "three"), memory.plugins!!.map { it.id })
    }

    @Test
    fun aPageOpenedWithNoListReadLeavesTheListUnread() {
        memory.plugins = null
        open()
        assertEquals(null, memory.plugins)
    }
}
