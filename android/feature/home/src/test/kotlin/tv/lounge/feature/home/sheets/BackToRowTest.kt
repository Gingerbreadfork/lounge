package tv.lounge.feature.home.sheets

import android.content.ComponentName
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.junit4.v2.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import tv.lounge.core.HomeSnapshot
import tv.lounge.core.KidsStatus
import tv.lounge.feature.home.HomeRig
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.homeOf
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testTile

/** Back from what a sheet's row opened lands on that row, in the sheets for Kids mode and for becoming the home. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class BackToRowTest {
    @get:Rule val rule = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val cartoons = testTile("app:tv.cartoons", "Cartoons")
    private val start = homeOf(listOf(testTile("m1")), testRow("one", testTile("a1"))).copy(allApps = listOf(cartoons))

    /** A core that keeps the apps and the code Kids mode is given. */
    private class KidsCore(first: HomeSnapshot, private var apps: List<String>, private var code: Boolean) : ShownCore(first) {
        override fun kidsStatus() = KidsStatus(false, code, apps, null, null)
        override fun allowKidsApp(`package`: String, allowed: Boolean) {
            apps = (apps - `package`).let { if (allowed) it + `package` else it }
        }
        override fun setKidsCode(code: String) { this.code = true }
    }

    private fun HomeRig.goTo(row: String) {
        repeat(30) {
            if (focused().orEmpty().startsWith(row)) return
            press(Key.DirectionDown)
        }
        fail("$row is not reached; focus is on ${focused()}")
    }

    /** Opens Settings and, from it, [rows], each from the sheet before it. */
    private fun HomeRig.open(vararg rows: String): HomeRig {
        press(Key.ButtonSelect)
        for (row in rows) {
            goTo(row)
            press(Key.DirectionCenter)
        }
        return this
    }

    private fun kids(apps: List<String>, code: Boolean) = HomeRig(rule, start, shown = KidsCore(start, apps, code)).open("Kids mode")

    /** Opens what [row] opens and goes Back from it. */
    private fun HomeRig.thereAndBack(row: String) {
        goTo(row)
        press(Key.DirectionCenter)
        assertTrue("$row opens nothing", !focused().orEmpty().startsWith(row))
        press(Key.Back)
        assertTrue("Back from what $row opened lands on ${focused()}", focused().orEmpty().startsWith(row))
    }

    private fun HomeRig.choosesCode() {
        repeat(2) { listOf(Key.DirectionUp, Key.DirectionUp, Key.DirectionDown, Key.DirectionLeft).forEach(::press) }
    }

    @Test
    fun eachRowOfASetUpKidsModeIsComeBackTo() {
        val home = kids(listOf("tv.cartoons"), code = true)
        for (row in listOf("Apps", "Code", "Connect Power Setup")) home.thereAndBack(row)
    }

    @Test
    fun startIsComeBackToFromWhatItSaysIsMissing() {
        val home = kids(emptyList(), code = false)
        for (row in listOf("Apps", "Code", "Start Kids mode")) home.thereAndBack(row)
    }

    @Test
    fun startLeadsThroughWhatIsMissingAndBackToItself() {
        val home = kids(emptyList(), code = false)
        home.goTo("Start Kids mode")
        home.press(Key.DirectionCenter)
        assertTrue(home.focused(), home.focused()!!.startsWith("Cartoons"))
        home.press(Key.DirectionCenter)
        home.press(Key.Back)
        assertTrue(home.focused(), home.focused()!!.startsWith("Start Kids mode"))
        home.press(Key.DirectionCenter)
        home.choosesCode()
        assertTrue(home.focused(), home.focused()!!.startsWith("Start Kids mode"))
    }

    @Test
    fun aCodeJustChosenLeadsOnToStart() {
        val home = kids(listOf("tv.cartoons"), code = false)
        home.goTo("Code")
        home.press(Key.DirectionCenter)
        home.choosesCode()
        assertTrue(home.focused(), home.focused()!!.startsWith("Start Kids mode"))
    }

    @Test
    fun eachRowOfTheGuideToBecomingTheHomeIsComeBackTo() {
        val home = HomeRig(rule, start).open("Access", "Default home")
        for (row in listOf("Let Lounge do it", "Or let Home open Lounge")) home.thereAndBack(row)
    }

    private fun homeScreen(pkg: String, on: Boolean) {
        val pm = shadowOf(app.packageManager)
        val info = ApplicationInfo().apply { packageName = pkg; name = pkg; enabled = on }
        if (pkg != app.packageName) pm.installPackage(PackageInfo().apply { packageName = pkg; applicationInfo = info })
        pm.addOrUpdateActivity(ActivityInfo().apply { packageName = pkg; name = "$pkg.Home"; applicationInfo = info })
        pm.addIntentFilterForActivity(ComponentName(pkg, "$pkg.Home"), IntentFilter(Intent.ACTION_MAIN).apply { addCategory(Intent.CATEGORY_HOME); addCategory(Intent.CATEGORY_DEFAULT) })
    }

    @Test
    fun theWayToTurnAnotherHomeBackOnIsComeBackTo() {
        homeScreen(app.packageName, on = true)
        homeScreen("tv.own", on = false)
        val home = HomeRig(rule, start).open("Access", "Default home")
        assertEquals("Check again", home.focused())
        home.thereAndBack("Turn it back on")
    }
}
