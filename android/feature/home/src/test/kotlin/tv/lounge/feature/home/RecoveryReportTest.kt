package tv.lounge.feature.home

import android.content.Context
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import tv.lounge.design.LoungeTheme
import tv.lounge.power.PowerSetup
import tv.lounge.update.UpdateManager

/** The code on the recovery screen that opens a report of the failed start. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class RecoveryReportTest {
    @get:Rule val rule = createComposeRule()
    private val context: Context = RuntimeEnvironment.getApplication()
    private val link = "https://github.com/someone/lounge/issues/new?title=Lounge+couldn%27t+start&body=Lounge+1.2.6"

    /** Set once the screen has asked for its report. */
    private val asked = java.util.concurrent.atomic.AtomicBoolean(false)

    private fun show(reason: RecoveryReason, link: String?) {
        val updates = UpdateManager(context, PowerSetup(context), "1.0.0")
        rule.setContent {
            LoungeTheme {
                RecoveryScreen(reason, emptyList(), updates, onTryAgain = {}, onOpenSettings = { true }, onOtherHome = { true }, report = { link.also { asked.set(true) } })
            }
        }
        rule.waitForIdle()
    }

    private fun code() = rule.onAllNodes(hasContentDescription("Report this"))

    /** The code is made off the main thread, so it is waited for. */
    private fun awaitCode() = rule.waitUntil(WITHIN_MS) { code().fetchSemanticsNodes().isNotEmpty() }

    /** Waits until a report was asked for and had time to become a code, then checks that none is shown. */
    private fun assertNoCode(wasAsked: Boolean = true) {
        if (wasAsked) rule.waitUntil(WITHIN_MS) { asked.get() }
        Thread.sleep(500)
        rule.waitForIdle()
        assertEquals(0, code().fetchSemanticsNodes().size)
    }

    @Test
    fun aStartThatFailedOffersACodeAndKeepsFocusOnTryAgain() {
        show(RecoveryReason.Crashed, link)
        awaitCode()
        rule.onNode(hasText("Scan the code with a phone", substring = true)).assertExists()
        rule.onNode(hasText("Try again")).assertIsFocused()
    }

    @Test
    fun aCoreThatDidNotLoadOffersOneToo() {
        show(RecoveryReason.Other, link)
        awaitCode()
    }

    @Test
    fun aFullTvIsNotAskedForAReport() {
        show(RecoveryReason.StorageFull, link)
        assertNoCode(wasAsked = false)
        assertEquals(false, asked.get())
    }

    @Test
    fun noCodeWithoutALink() {
        show(RecoveryReason.Crashed, null)
        assertNoCode()
    }

    @Test
    fun aLinkTooLongForACodeShowsNone() {
        show(RecoveryReason.Crashed, "https://github.com/" + "x".repeat(Qr.MOST_BYTES))
        assertNoCode()
        rule.onNode(hasText("Try again")).assertIsFocused()
    }
}
