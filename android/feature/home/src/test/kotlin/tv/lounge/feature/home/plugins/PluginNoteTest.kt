package tv.lounge.feature.home.plugins

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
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

/** What a plugin says of a refresh that worked is on its page, under how the refresh went (DESIGN.md §8). */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class PluginNoteTest {
    @get:Rule val rule = createComposeRule()

    private val said = "So many channels leave no room for the guide."

    private fun show(note: String?) {
        val info = PluginInfo(
            id = "tv.lounge.iptv", name = "IPTV playlist", version = "1", description = "", publisher = "", publisherName = "", kinds = listOf("epg"),
            fetchHosts = emptyList(), selfSignedServers = false, enabled = true, builtIn = true, configured = true, refreshMinutes = 60u,
            lastRefreshMs = System.currentTimeMillis(), lastError = null, ask = null, note = note, items = 2_000u, settings = emptyList(),
            forApps = emptyList(), updateAsksToReach = emptyList(),
        )
        val core = CoreClient(object : ShownCore(homeOf(emptyList())) {
            override fun plugins() = listOf(info)
            override fun watchPlugin(id: String) = Unit
        })
        rule.setContent { LoungeTheme { Column { PluginDetailSheet(core, info.id, onRemoved = {}, say = {}, onPowerSetup = {}, firstFocus = FocusRequester()) } } }
        rule.waitUntil(WITHIN_MS) { rule.onAllNodesWithText("items, refreshed", substring = true).fetchSemanticsNodes().isNotEmpty() }
    }

    @Test
    fun aNoteIsShownUnderTheStatus() {
        show(said)
        rule.onNodeWithText(said).assertExists()
    }

    @Test
    fun withoutOneThereIsNoLine() {
        show(null)
        rule.onAllNodesWithText(said).assertCountEquals(0)
    }
}
