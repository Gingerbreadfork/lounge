package tv.lounge.feature.home

import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.LayoutDirection
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.design.InLanguage

/** Lounge has no language read from right to left, so on a TV set to one its English is laid out as English. */
@RunWith(RobolectricTestRunner::class)
class LayoutDirectionTest {
    @get:Rule val rule = createComposeRule()

    private fun direction(): LayoutDirection {
        lateinit var direction: LayoutDirection
        rule.setContent { InLanguage(null) { direction = LocalLayoutDirection.current } }
        rule.waitForIdle()
        return direction
    }

    @Test @Config(qualifiers = "ar-ldrtl")
    fun aTvInArabic() = assertEquals(LayoutDirection.Ltr, direction())

    @Test @Config(qualifiers = "de")
    fun aTvInGerman() = assertEquals(LayoutDirection.Ltr, direction())
}
