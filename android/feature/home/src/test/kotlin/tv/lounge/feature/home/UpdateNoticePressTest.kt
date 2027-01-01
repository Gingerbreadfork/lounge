package tv.lounge.feature.home

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.junit4.v2.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import tv.lounge.core.UpdateNotice

/** The notices of a new version at the top of the home: what each opens, and where focus goes once it has gone. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class UpdateNoticePressTest {
    @get:Rule val rule = createComposeRule()

    private val stage = listOf(testTile("m1"), testTile("m2"))
    private val apps = testRow("one", testTile("a1"), testTile("a2"))

    /** The home with focus on a notice whose press asks for [command]. */
    private fun onNotice(command: String): HomeRig {
        val home = HomeRig(rule, homeOf(stage, testRow("notice:x", testTile("notice:x", title = "The notice", action = "control:$command")), apps))
        home.press(Key.DirectionDown)
        assertTrue("${home.focused()}", home.focused()!!.contains("The notice"))
        home.press(Key.DirectionCenter)
        assertEquals(listOf("control:$command"), home.shown.performed.toList())
        // The core hands the press on to Android's side.
        rule.runOnUiThread { home.platform.control(command) }
        home.settle()
        return home
    }

    @Test
    fun anUpdateIsSaidUntilItsNotesAreOpened() {
        val kept = RuntimeEnvironment.getApplication().getSharedPreferences("updates", 0)
        kept.edit().putString("seen_version", "0.9.0").commit()
        val home = HomeRig(rule, homeOf(stage, apps))
        assertEquals(UpdateNotice.Installed("1.0.0"), home.shown.notice)
        home.prefs = home.prefs.copy(notesSeen = "1.0.0")
        home.settle()
        assertNull(home.shown.notice)
    }

    @Test
    fun aFirstInstallSaysNothing() = assertNull(HomeRig(rule, homeOf(stage, apps)).shown.notice)

    @Test
    fun aNewVersionOpensUpdatesAndBackReturnsToTheNotice() {
        val home = onNotice("updates")
        assertTrue("${home.focused()}", home.focused()!!.contains("Lounge 1.0.0"))
        home.press(Key.Back)
        assertTrue("${home.focused()}", home.focused()!!.contains("The notice"))
    }

    @Test
    fun whatIsNewOpensAndFocusIsOnTheHomeOnceItsNoticeHasGone() {
        val home = onNotice("whatsnew")
        assertTrue("${home.focused()}", !home.focused()!!.contains("The notice"))
        home.show(homeOf(stage, apps))
        home.press(Key.Back)
        assertTrue("${home.focused()}", home.focused()!!.endsWith("a1"))
    }
}
