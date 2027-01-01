package tv.lounge.feature.home.settings

import android.provider.Settings
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performSemanticsAction
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.tvHasScreen
import tv.lounge.platform.HomeStanding
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerAction
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus

private const val SETTINGS_STUB = "com.android.tv.settings.EmptyStubActivity"

/** The guide to becoming the home offers what can work on this TV, and the row for a lost home always leads to it. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h4000dp-land-mdpi")
class HomeRoleSheetTest {
    @get:Rule val rule = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val makeHome = PowerAction("home_role", "Make Lounge the home screen", "", "cmd package set-home-activity")
    private val turnOff = PowerAction("home_off_tv.own", "Turn TV Home off", "", "pm disable-user tv.own")

    private fun guide(vararg takeHome: PowerAction) {
        rule.setContent {
            LoungeTheme {
                Column {
                    HomeRoleSheet(
                        isDefaultHome = false, packageName = "tv.lounge.launcher", powerReady = false, takeHome = takeHome.toList(), homesOff = emptyList(),
                        onDoItNow = {}, onPowerSetup = {}, homeButton = HomeStanding.Off, onHomeButton = {}, onRecheck = {}, say = {}, firstFocus = FocusRequester(),
                    )
                }
            }
        }
        rule.waitForIdle()
    }

    private fun top(text: String): Float? =
        rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().firstOrNull()?.boundsInRoot?.top

    @Test
    fun theComputerIsTheLastWay() {
        tvHasScreen(Settings.ACTION_HOME_SETTINGS, "tv.vendor.HomeActivity")
        guide(makeHome)
        val ways = listOf("Let Lounge do it", "Or let Home open Lounge", "Or choose it in the TV's settings", "Or let Android ask", "Or from a computer, once").map { top(it)!! }
        assertEquals(ways.sorted(), ways)
    }

    @Test
    fun aRealScreenForTheHomeIsOneOfTheWays() {
        tvHasScreen(Settings.ACTION_HOME_SETTINGS, "tv.vendor.HomeActivity")
        guide(makeHome)
        assertTrue(top("closes at once") != null)
        rule.onNode(hasClickAction() and hasText("Or choose it in the TV's settings")).performSemanticsAction(SemanticsActions.OnClick)
        assertEquals(Settings.ACTION_HOME_SETTINGS, shadowOf(app).nextStartedActivity?.action)
    }

    @Test
    fun theEmptyPageOfAndroidTvIsNotOffered() {
        tvHasScreen(Settings.ACTION_HOME_SETTINGS, SETTINGS_STUB)
        guide(makeHome)
        assertNull(top("Or choose it in the TV's settings"))
    }

    @Test
    fun theTvsScreenIsNotOfferedWhereItsOwnHomeComesFirst() {
        tvHasScreen(Settings.ACTION_HOME_SETTINGS, "tv.vendor.HomeActivity")
        guide(makeHome, turnOff)
        assertNull(top("Or choose it in the TV's settings"))
    }

    @Test
    fun aLostHomeLeadsToTheGuideAndNeverStraightToTheTvsScreen() {
        tvHasScreen(Settings.ACTION_HOME_SETTINGS, SETTINGS_STUB)
        val prefs = Prefs(app)
        runBlocking { prefs.noteHolds(isHome = true, powerReady = false) }
        val watch = HoldWatch(app, prefs, PowerSetup(app)) { null }
        var guided = 0
        val said = mutableListOf<String>()
        rule.setContent {
            LoungeTheme {
                CompositionLocalProvider(LocalHoldWatch provides watch) {
                    Column {
                        HoldRows(
                            isDefaultHome = false, powerStatus = PowerStatus.NotPaired, onRecheckHome = { guided++ }, onPowerSetup = {}, say = { said += it },
                            homeFocus = null, buttonsFocus = null, powerFocus = null,
                        )
                    }
                }
            }
        }
        rule.waitUntil(WITHIN_MS) { top("Changed") != null }
        rule.onNode(hasClickAction() and hasText("Default home screen")).performSemanticsAction(SemanticsActions.OnClick)
        rule.mainClock.advanceTimeBy(2_000)
        rule.waitForIdle()
        assertEquals(1, guided)
        assertEquals(emptyList<String>(), said)
        assertNull(shadowOf(app).nextStartedActivity)
    }
}
