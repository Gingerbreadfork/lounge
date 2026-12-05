package tv.lounge.feature.home

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.design.LoungeTheme
import tv.lounge.platform.Prefs

/** Setup's first step: OK on a theme chooses it and hands on, so Next is one press away. */
@RunWith(RobolectricTestRunner::class)
class OnboardingLookTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun okOnAThemeHandsOn() {
        val prefs = Prefs(ApplicationProvider.getApplicationContext<android.content.Context>())
        var chosen = 0
        rule.setContent {
            LoungeTheme { Column { StepLook(prefs, Prefs.UiPrefs(), FocusRequester(), onPreview = {}, onChosen = { chosen++ }) } }
        }
        rule.onNode(hasClickAction() and hasAnyDescendant(hasText("House"))).performSemanticsAction(SemanticsActions.OnClick)
        rule.waitForIdle()
        assertEquals(1, chosen)
    }
}
