package tv.lounge.feature.home.kids

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.CoreException
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.KidsStatus
import tv.lounge.feature.home.HomeRig
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.homeOf
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testTile

/** The list of apps children may open keeps what is pressed, in order, and says when the TV could not. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class KidsAppsTest {
    @get:Rule val rule = createComposeRule()

    private val start = homeOf(listOf(testTile("m1")), testRow("one", testTile("a1")))
        .copy(allApps = listOf(testTile("app:tv.cartoons", "Cartoons"), testTile("app:tv.films", "Films")))

    /** A core that lets one app in or out of the list it holds, as the real one does, or refuses. */
    private class KidsCore(first: HomeSnapshot, @Volatile var apps: List<String>) : ShownCore(first) {
        val asked = java.util.concurrent.CopyOnWriteArrayList<Pair<String, Boolean>>()
        /** Whether each save to come is refused, in turn; after these, [full] says. */
        val refused = java.util.concurrent.ConcurrentLinkedQueue<Boolean>()
        @Volatile var full = false
        /** Holds every save until it is opened, for a sheet that is left before the TV has them. */
        @Volatile var gate: java.util.concurrent.CountDownLatch? = null
        override fun kidsStatus() = KidsStatus(false, true, apps, null, null)
        override fun allowKidsApp(`package`: String, allowed: Boolean) {
            gate?.await()
            if (refused.poll() ?: full) throw CoreException.Kids("The TV couldn't save that.")
            asked += `package` to allowed
            apps = (apps - `package`).let { if (allowed) it + `package` else it }
        }
    }

    private fun HomeRig.goTo(row: String) {
        repeat(30) {
            if (focused().orEmpty().startsWith(row)) return
            press(Key.DirectionDown)
        }
        fail("$row is not reached; focus is on ${focused()}")
    }

    private fun appsSheet(core: KidsCore): HomeRig {
        val home = HomeRig(rule, start, shown = core)
        home.press(Key.ButtonSelect)
        for (row in listOf("Kids mode", "Apps")) {
            home.goTo(row)
            home.press(Key.DirectionCenter)
        }
        return home
    }

    /** Presses [keys] one after another with nothing settled between them. */
    private fun quickly(keys: List<Key>) = rule.onRoot().performKeyInput { keys.forEach { pressKey(it) } }

    @Test
    fun aPressChangesTheOneAppInTheListTheTvHoldsThen() {
        val core = KidsCore(start, listOf("tv.cartoons"))
        val home = appsSheet(core)
        // The phone allows another app while the sheet is open.
        core.apps = listOf("tv.cartoons", "tv.phone")
        home.goTo("Films")
        home.press(Key.DirectionCenter)
        home.settle()
        assertEquals(listOf("tv.cartoons", "tv.phone", "tv.films"), core.apps)
    }

    @Test
    fun twoQuickPressesOfOneRowEndWhereTheSecondLeftIt() {
        val core = KidsCore(start, listOf("tv.cartoons"))
        val home = appsSheet(core)
        home.goTo("Films")
        quickly(listOf(Key.DirectionCenter, Key.DirectionCenter))
        home.settle()
        assertEquals(listOf("tv.films" to true, "tv.films" to false), core.asked.toList())
        assertEquals(listOf("tv.cartoons"), core.apps)
        assertTrue(home.focused(), !home.focused().orEmpty().contains("Allowed"))
    }

    @Test
    fun pressesAreKeptThoughTheSheetIsLeftBeforeTheTvHasThem() {
        val core = KidsCore(start, listOf("tv.cartoons", "tv.films"))
        val home = appsSheet(core)
        home.goTo("Cartoons")
        val gate = java.util.concurrent.CountDownLatch(1)
        core.gate = gate
        quickly(listOf(Key.DirectionCenter, Key.DirectionDown, Key.DirectionCenter, Key.Back))
        rule.mainClock.advanceTimeBy(4_000)
        gate.countDown()
        rule.waitUntil(WITHIN_MS) { core.asked.size == 2 }
        assertEquals(emptyList<String>(), core.apps)
    }

    @Test
    fun aPressTheTvCouldNotKeepIsSaidAndUndone() {
        val core = KidsCore(start, listOf("tv.cartoons"))
        val home = appsSheet(core)
        core.full = true
        home.goTo("Films")
        home.press(Key.DirectionCenter)
        home.settle()
        assertTrue(rule.onAllNodesWithText("The TV couldn't save that.").fetchSemanticsNodes().isNotEmpty())
        assertTrue(home.focused(), !home.focused().orEmpty().contains("Allowed"))
    }

    /**
     * Presses Films once for each of [refusals], each save refused or kept as its entry says. The
     * saves are held until every press is made, since one that lands between two presses changes
     * what the next press asks for.
     */
    private fun filmsAfter(vararg refusals: Boolean): Pair<Boolean, Boolean> {
        val core = KidsCore(start, listOf("tv.cartoons"))
        core.refused += refusals.toList()
        val home = appsSheet(core)
        home.goTo("Films")
        val gate = java.util.concurrent.CountDownLatch(1)
        core.gate = gate
        quickly(List(refusals.size) { Key.DirectionCenter })
        gate.countDown()
        home.settle()
        return ("tv.films" in core.apps) to home.focused().orEmpty().contains("Allowed")
    }

    @Test
    fun twoQuickPressesBothRefusedLeaveTheRowAsTheTvHasIt() = assertEquals(false to false, filmsAfter(true, true))

    @Test
    fun aRefusedPressFollowedByTwoThatAreKeptShowsTheAppAllowed() = assertEquals(true to true, filmsAfter(true, false, false))

    @Test
    fun aKeptPressFollowedByARefusedOneShowsTheAppAllowed() = assertEquals(true to true, filmsAfter(false, true))
}
