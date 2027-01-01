package tv.lounge.feature.home.sheets

import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.ResolveInfo
import androidx.activity.ComponentActivity
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import java.io.File
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.about.UpdatesSheet
import tv.lounge.feature.home.settings.HomeRoleSheet
import tv.lounge.feature.home.words
import tv.lounge.platform.HomeStanding
import tv.lounge.power.PowerSetup
import tv.lounge.update.InstallPath
import tv.lounge.update.Release
import tv.lounge.update.UpdateManager
import tv.lounge.update.UpdateState
import tv.lounge.update.Version

@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
class SheetFocusTest {
    @get:Rule val rule = createAndroidComposeRule<ComponentActivity>()

    private fun show(content: @Composable (FocusRequester) -> Unit) {
        rule.setContent { LoungeTheme { RightSheet(MutableTransitionState(true), "sheet", 0, {}) { first, _ -> content(first) } } }
        rule.waitForIdle()
    }

    private fun focused(): String {
        rule.mainClock.advanceTimeBy(500)
        rule.waitForIdle()
        return rule.onAllNodes(isFocused(), useUnmergedTree = true).fetchSemanticsNodes().joinToString { it.words() }
    }

    @Test
    fun aSheetThatClosesLeavesFocusWhereItWent() {
        val opener = FocusRequester()
        val open = MutableTransitionState(true)
        @Composable fun Named(name: String, focus: FocusRequester) = Box(Modifier.size(80.dp).focusRequester(focus).semantics { contentDescription = name }.focusable())
        rule.setContent {
            LoungeTheme {
                Column {
                    Named("first", remember { FocusRequester() })
                    Named("opener", opener)
                }
                RightSheet(open, "sheet", 0, {}) { first, _ -> Named("row", first) }
            }
        }
        assertEquals("row", focused())
        // Focus is given back before the sheet has been drawn as closing.
        rule.runOnUiThread {
            opener.requestFocus()
            open.targetState = false
        }
        assertEquals("opener", focused())
    }

    @Test
    fun rowsThatComeLateStillOpenWithOneLit() {
        var read by mutableStateOf(false)
        show { first -> if (read) SheetRow(LoungeIcons.Phone, "Late row", {}, focusRequester = first) }
        // Longer than the sheet asks for its first row frame by frame.
        repeat(4) { focused() }
        read = true
        assertTrue(focused(), focused().startsWith("Late row"))
    }

    @Test
    fun aLateRowThatTakesFocusItselfKeepsIt() {
        var read by mutableStateOf(false)
        val own = FocusRequester()
        show { first ->
            if (read) {
                SheetRow(LoungeIcons.Phone, "First row", {}, focusRequester = first)
                SheetRow(LoungeIcons.Phone, "Chosen row", {}, focusRequester = own)
                LaunchedEffect(Unit) { own.requestFocus() }
            }
        }
        repeat(4) { focused() }
        read = true
        repeat(3) { assertTrue(focused(), focused().startsWith("Chosen row")) }
    }

    @Test
    fun rowsThatGoAndComeBackLateAreLitAgain() {
        var read by mutableStateOf(true)
        show { first -> if (read) SheetRow(LoungeIcons.Phone, "Only row", {}, focusRequester = first) }
        assertTrue(focused(), focused().startsWith("Only row"))
        read = false
        repeat(4) { focused() }
        read = true
        assertTrue(focused(), focused().startsWith("Only row"))
    }

    @Test
    fun okStepsThroughWhatLoungeDoesAboutNewVersions() {
        val context = rule.activity.applicationContext
        val updates = UpdateManager(context, PowerSetup(context), "1.0.0")
        show { UpdatesSheet(updates, {}, it) }
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionDown) }
        for (value in listOf("Install by itself", "Tell me first", "Off", "Install by itself")) {
            assertTrue(focused(), focused().startsWith("New versions") && focused().contains(value))
            rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionCenter) }
        }
    }

    @Test
    fun theRowThatGetsAnUpdateKeepsFocusToTheInstall() {
        val context = rule.activity.applicationContext
        val updates = UpdateManager(context, PowerSetup(context), "1.0.0")
        @Suppress("UNCHECKED_CAST")
        val state = UpdateManager::class.java.getDeclaredField("_state").apply { isAccessible = true }.get(updates) as MutableStateFlow<UpdateState>
        val release = Release(Version.parse("9.0.0")!!, "v9.0.0", "lounge.apk", "http://x", 10, "", null, "", "")
        state.value = UpdateState.Available(release)
        show { UpdatesSheet(updates, {}, it) }
        repeat(2) { rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionDown) } }
        assertTrue(focused(), focused().startsWith("Get Lounge 9.0.0"))
        state.value = UpdateState.Downloading(release, 0.1f)
        assertTrue(focused(), focused().contains("10"))
        state.value = UpdateState.Ready(release, File("x"), "", InstallPath.Confirm)
        assertTrue(focused(), focused().startsWith("Install Lounge 9.0.0"))
        // Beside another home screen Android may keep Lounge closed after it, which the row says. As the home it comes back.
        assertTrue(focused(), focused().contains("open it again"))
        shadowOf(context.packageManager).addResolveInfoForIntent(
            Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME),
            ResolveInfo().apply { activityInfo = ActivityInfo().apply { packageName = context.packageName; name = "Home" } },
        )
        state.value = UpdateState.Installing(release)
        assertTrue(focused(), focused().startsWith("Installing Lounge 9.0.0") && !focused().contains("open it again"))
        // With nothing left to do the row goes, and the sheet's first row takes focus.
        state.value = UpdateState.UpToDate(1L)
        assertTrue(focused(), focused().startsWith("Lounge 1.0.0"))
    }

    @Test
    fun takingTheHomeScreenLeavesFocusOnTheSheetsFirstRow() {
        var home by mutableStateOf(false)
        show { HomeRoleSheet(home, "tv.lounge", true, emptyList(), emptyList(), {}, {}, HomeStanding.Off, {}, {}, {}, it) }
        assertTrue(focused(), focused().startsWith("Do it now"))
        home = true
        assertTrue(focused(), focused().startsWith("Check again"))
    }

    @Test
    fun aRowIsOneItemThatSaysAllItsWords() {
        show { SheetRow(LoungeIcons.Phone, "Phone companion", {}, value = "On", subtitle = "A page on your phone", focusRequester = it) }
        focused()
        rule.onNode(isFocused()).assertTextContains("Phone companion").assertTextContains("A page on your phone").assertTextContains("On")
    }
}
