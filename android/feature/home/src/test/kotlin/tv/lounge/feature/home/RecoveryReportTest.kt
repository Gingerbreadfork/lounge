package tv.lounge.feature.home

import android.content.Context
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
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

    private fun show(reason: RecoveryReason, report: (suspend () -> String?)?) {
        val updates = UpdateManager(context, PowerSetup(context), "1.0.0")
        rule.setContent {
            LoungeTheme {
                RecoveryScreen(reason, emptyList(), updates, onTryAgain = {}, onOpenSettings = { true }, onOtherHome = { true }, report = report)
            }
        }
        rule.waitForIdle()
    }

    @Test
    fun aStartThatFailedOffersACodeAndKeepsFocusOnTryAgain() {
        show(RecoveryReason.Crashed) { link }
        rule.onNode(hasContentDescription("Report this")).assertExists()
        rule.onNode(hasText("Scan the code with a phone", substring = true)).assertExists()
        rule.onNode(hasText("Try again")).assertIsFocused()
    }

    @Test
    fun aCoreThatDidNotLoadOffersOneToo() {
        show(RecoveryReason.Other) { link }
        rule.onNode(hasContentDescription("Report this")).assertExists()
    }

    @Test
    fun aFullTvIsNotAskedForAReport() {
        show(RecoveryReason.StorageFull) { link }
        rule.onNode(hasContentDescription("Report this")).assertDoesNotExist()
    }

    @Test
    fun noCodeWithoutALinkOrWithOneTooLongToCarry() {
        show(RecoveryReason.Crashed) { null }
        rule.onNode(hasContentDescription("Report this")).assertDoesNotExist()
    }

    @Test
    fun aLinkTooLongForACodeShowsNone() {
        show(RecoveryReason.Crashed) { "https://github.com/" + "x".repeat(Qr.MOST_BYTES) }
        rule.onNode(hasContentDescription("Report this")).assertDoesNotExist()
        rule.onNode(hasText("Try again")).assertIsFocused()
    }
}
