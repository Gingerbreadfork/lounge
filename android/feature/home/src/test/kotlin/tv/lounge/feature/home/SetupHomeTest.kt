package tv.lounge.feature.home

import android.content.ComponentName
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.provider.Settings
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import tv.lounge.core.TileKind
import tv.lounge.platform.Prefs
import tv.lounge.platform.RemoteButtonKeys

/** Gives this TV a screen named [name] in [owner] that answers [action]. */
internal fun tvHasScreen(action: String, name: String, owner: String = "com.android.tv.settings", category: String? = null) {
    val packages = shadowOf(RuntimeEnvironment.getApplication().packageManager)
    packages.addOrUpdateActivity(ActivityInfo().apply { packageName = owner; this.name = name; exported = true })
    packages.addIntentFilterForActivity(
        ComponentName(owner, name),
        IntentFilter(action).apply {
            addCategory(Intent.CATEGORY_DEFAULT)
            category?.let { addCategory(it) }
        },
    )
}

internal fun loungeIsTheHome() =
    tvHasScreen(Intent.ACTION_MAIN, "tv.lounge.launcher.MainActivity", owner = RuntimeEnvironment.getApplication().packageName, category = Intent.CATEGORY_HOME)

/** Setup's step for becoming the home, on TVs with and without a way for Power Setup, and what its last step says of Home. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class SetupHomeTest {
    @get:Rule val rule = createComposeRule()

    /** A remote has no touch, and a button takes focus only without it. */
    @Before fun withARemote() = InstrumentationRegistry.getInstrumentation().setInTouchMode(false)

    @After fun keyServiceOff() = RemoteButtonKeys.serviceOn(null)

    private fun setup(step: Int, homeButton: Boolean = false, seen: Boolean = false): HomeRig {
        val prefs = Prefs.UiPrefs(loaded = true, onboardingStep = step, homeButton = homeButton, homeButtonSeen = seen)
        val home = HomeRig(rule, homeOf(emptyList(), testRow("apps", testTile("app:tv.a", "Alpha"), kind = TileKind.APP_BANNER)), prefs)
        home.settle()
        return home
    }

    private fun shows(text: String) = rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty()

    private fun HomeRig.assertOn(text: String) = assertTrue("focus is on ${focused()}", focused().orEmpty().contains(text))

    @Test
    fun aTvWithNoWayToUsbDebuggingStartsOnTheOtherWays() {
        val home = setup(step = 2)
        home.assertOn("Other ways")
        home.assertOn("the Home button can open Lounge")
        home.press(Key.Enter)
        home.assertOn("Let Lounge do it")
        assertTrue(shows("Or let Home open Lounge"))
        home.press(Key.Back)
        home.assertOn("Other ways")
    }

    @Test
    fun backFromTheGuideReturnsToTheRowThatOpenedIt() {
        tvHasScreen(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS, "DevelopmentActivity")
        val home = setup(step = 2)
        home.assertOn("Turn on USB debugging first")
        home.press(Key.DirectionDown)
        home.press(Key.Enter)
        home.assertOn("Let Lounge do it")
        home.press(Key.Back)
        home.assertOn("Other ways")
    }

    @Test
    fun okSaysSoWhereDeveloperOptionsCannotBeOpened() {
        shadowOf(RuntimeEnvironment.getApplication()).checkActivities(true)
        val home = setup(step = 2)
        home.press(Key.DirectionUp)
        home.assertOn("Turn on USB debugging first")
        home.press(Key.Enter)
        assertTrue(shows("Look for them in the TV's settings"))
    }

    @Test
    fun withHomeOpeningLoungeTheStepIsDone() {
        val home = setup(step = 2)
        home.press(Key.Enter)
        RemoteButtonKeys.serviceOn {}
        home.prefs = home.prefs.copy(homeButton = true)
        home.settle()
        assertTrue(shows("Press Home to try it"))
        home.press(Key.Back)
        home.assertOn("Home opens Lounge")
        home.assertOn("Press Home to try it")
        home.prefs = home.prefs.copy(homeButtonSeen = true)
        home.settle()
        assertTrue(shows("Home opens Lounge on this TV"))
        home.press(Key.Enter)
        home.press(Key.Back)
        home.assertOn("Next")
    }

    @Test
    fun homePressedInTheGuideComesBackToTheStep() {
        val home = setup(step = 2)
        home.press(Key.Enter)
        home.assertOn("Let Lounge do it")
        home.platform.goHome()
        // Setup never makes way for the home meanwhile.
        rule.mainClock.advanceTimeBy(700)
        rule.waitForIdle()
        assertTrue(shows("Make it your home screen"))
        home.settle()
        home.assertOn("Other ways")
        home.press(Key.Back)
        assertTrue(shows("What may Lounge see?"))
    }

    @Test
    fun theLastStepSaysHowToComeBackToALoungeThatIsNotTheHome() {
        val home = setup(step = 4)
        home.assertOn("Start")
        assertTrue(shows("among the TV's apps"))
        RemoteButtonKeys.serviceOn {}
        home.prefs = home.prefs.copy(homeButton = true)
        home.settle()
        assertTrue(shows("among the TV's apps"))
        home.prefs = home.prefs.copy(homeButtonSeen = true)
        home.settle()
        assertTrue(shows("Press Home any time"))
        RemoteButtonKeys.serviceOn(null)
        home.settle()
        assertTrue(shows("among the TV's apps"))
    }

    @Test
    fun theLastStepOfALoungeThatIsTheHomeSaysToPressHome() {
        loungeIsTheHome()
        setup(step = 4)
        assertTrue(shows("Press Home any time"))
        assertEquals(false, shows("among the TV's apps"))
    }
}
