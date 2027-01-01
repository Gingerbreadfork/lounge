package tv.lounge.feature.home.kids

import android.app.Application
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import tv.lounge.core.CoreClient
import tv.lounge.core.KidsStatus
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.HomeState
import tv.lounge.feature.home.ShownCore
import tv.lounge.feature.home.settleThreads
import tv.lounge.feature.home.testSnapshot
import tv.lounge.feature.home.testTile
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerSetupOwner

/** An application that has Power Setup, as Lounge's own has. */
class WithPowerSetup : Application(), PowerSetupOwner {
    override val power by lazy { PowerSetup(this) }
}

/** What the kids home looks at by the clock is looked at only while Lounge is in front. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi", application = WithPowerSetup::class)
class KidsInFrontTest {
    @get:Rule val rule = createComposeRule()

    private val owner = object : LifecycleOwner {
        override val lifecycle = LifecycleRegistry.createUnsafe(this)
    }
    private val allowed = "com.kids.shows"
    private val home = testSnapshot().copy(kids = true, allApps = listOf(testTile("app:$allowed")))
    private val asked = AtomicInteger()
    @Volatile private var resetAt: Long? = null
    private val core = object : ShownCore(home) {
        override fun kidsStatus(): KidsStatus {
            asked.incrementAndGet()
            return KidsStatus(true, true, listOf(allowed), resetAt, null)
        }
    }
    private val state = HomeState(tierA = false)
    private val heldLine = "still held closed"

    private fun show() {
        owner.lifecycle.currentState = Lifecycle.State.RESUMED
        val client = CoreClient(core)
        rule.setContent { LoungeTheme { CompositionLocalProvider(LocalLifecycleOwner provides owner) { KidsLayer(state, home, client, {}) {} } } }
        run(1_000)
    }

    /** Runs the clock on by [ms], waiting at each step for what is read off the main thread. */
    private fun run(ms: Long) = repeat((ms / 500).toInt()) {
        rule.mainClock.advanceTimeBy(500)
        rule.settleThreads()
    }

    private fun goBehind() {
        rule.runOnUiThread { owner.lifecycle.currentState = Lifecycle.State.CREATED }
        run(1_000)
    }

    private fun comeForward() {
        rule.runOnUiThread { owner.lifecycle.currentState = Lifecycle.State.RESUMED }
        run(1_000)
    }

    /** Has Android hold the allowed app closed, or let it go. */
    private fun hold(held: Boolean) {
        val info = PackageInfo().apply {
            packageName = allowed
            applicationInfo = ApplicationInfo().apply {
                packageName = allowed
                flags = if (held) ApplicationInfo.FLAG_SUSPENDED else 0
            }
        }
        shadowOf(RuntimeEnvironment.getApplication().packageManager).installPackage(info)
    }

    private fun saysHeld(): Boolean = rule.onAllNodesWithText(heldLine, substring = true).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun howKidsModeStandsIsAskedOnlyInFront() {
        show()
        run(120_000)
        assertTrue("${asked.get()} asked in front", asked.get() >= 4)
        goBehind()
        val before = asked.get()
        run(300_000)
        assertEquals(before, asked.get())
        // Back in front it is asked at once, so a reset begun from a phone meanwhile is told of.
        resetAt = System.currentTimeMillis() + 3_600_000
        comeForward()
        assertEquals(resetAt, state.kidsEndsAt)
    }

    @Test
    fun allowedAppsStillHeldAreLookedForOnlyInFront() {
        hold(true)
        show()
        assertTrue(saysHeld())
        goBehind()
        // Let go while a film plays, which nothing in Lounge looks for until it is in front.
        hold(false)
        run(60_000)
        assertTrue("not looked at behind another app", saysHeld())
        comeForward()
        assertTrue("looked at again in front", !saysHeld())
    }
}
